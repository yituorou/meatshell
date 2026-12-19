//! One-click launchers for coding-agent CLIs (#427).
//!
//! Like Warp's new-tab menu: the "⌄" next to each pane's "+" lists the local
//! shells and every known agent CLI found on this machine. Picking an agent
//! opens a local terminal tab (PowerShell on Windows, the login shell
//! elsewhere) that starts it; the shell stays open after the agent exits.
//! The same agents are listed in an "agents" group in Quick connect.
//! Detection only looks for executables; nothing is installed or configured.
//! Agents meatshell does not know about can be added by hand under
//! Settings → AI agents (a name, a command and an optional start folder).
//! Detected agents can be edited or removed there too (#612): the change is
//! stored on top of detection, and "Re-scan & reset" forgets it.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::RwLock;

use crate::config::{ConfigStore, CustomAgent, LauncherOverride, Session};

use slint::ComponentHandle as _;

use super::session_models::builtin_local_session;

/// Session-id prefix for agent launchers, next to the `system:` built-ins.
pub(super) const AGENT_ID_PREFIX: &str = "agent:";
/// User-defined agents: `agent:custom:<config id>`.
const CUSTOM_ID_PREFIX: &str = "agent:custom:";

/// Built-in Quick connect group holding the detected agents. Like "system" it
/// is generated and not saved to config; its entries are edited in Settings →
/// AI agents, not in Quick connect.
pub(super) const AGENTS_GROUP: &str = "agents";

/// Result of the last detection pass, shared by every window. `None` until
/// the first pass has finished; "Re-scan & reset" runs it again.
static DETECTED: RwLock<Option<Vec<DetectedAgent>>> = RwLock::new(None);

fn detected() -> Option<Vec<DetectedAgent>> {
    DETECTED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Detect now and keep the result (blocking; call off the UI thread).
fn rescan_agents() -> Vec<DetectedAgent> {
    let agents = detect_agents();
    *DETECTED.write().unwrap_or_else(|e| e.into_inner()) = Some(agents.clone());
    agents
}

pub(super) struct AgentSpec {
    /// Stable id suffix (`agent:<key>`).
    pub key: &'static str,
    /// Button and tab title.
    pub name: &'static str,
    /// Executable name without extension.
    pub program: &'static str,
}

/// Known agent CLIs, in button order.
pub(super) const AGENTS: &[AgentSpec] = &[
    AgentSpec {
        key: "claude",
        name: "Claude Code",
        program: "claude",
    },
    AgentSpec {
        key: "codex",
        name: "Codex",
        program: "codex",
    },
    AgentSpec {
        key: "gemini",
        name: "Gemini CLI",
        program: "gemini",
    },
    AgentSpec {
        key: "qwen",
        name: "Qwen Code",
        program: "qwen",
    },
    AgentSpec {
        key: "copilot",
        name: "Copilot CLI",
        program: "copilot",
    },
    AgentSpec {
        key: "opencode",
        name: "OpenCode",
        program: "opencode",
    },
    AgentSpec {
        key: "kimi",
        name: "Kimi CLI",
        program: "kimi",
    },
    AgentSpec {
        key: "cursor",
        name: "Cursor CLI",
        program: "cursor-agent",
    },
    AgentSpec {
        key: "codebuddy",
        name: "CodeBuddy",
        program: "codebuddy",
    },
    AgentSpec {
        key: "iflow",
        name: "iFlow CLI",
        program: "iflow",
    },
    AgentSpec {
        key: "crush",
        name: "Crush",
        program: "crush",
    },
    AgentSpec {
        key: "aider",
        name: "Aider",
        program: "aider",
    },
];

/// Extensions tried in order on Windows. A native `.exe` (Claude Code's own
/// installer) wins over npm's `.cmd` shim; `.ps1` shims are skipped because
/// the default execution policy refuses to run them.
#[cfg(windows)]
const EXTENSIONS: &[&str] = &[".exe", ".com", ".cmd", ".bat"];
#[cfg(not(windows))]
const EXTENSIONS: &[&str] = &[""];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DetectedAgent {
    pub key: &'static str,
    pub name: &'static str,
    pub path: PathBuf,
}

/// Every known agent installed on this machine, in `AGENTS` order.
pub(super) fn detect_agents() -> Vec<DetectedAgent> {
    let dirs = search_dirs();
    AGENTS
        .iter()
        .filter_map(|spec| {
            find_program(spec.program, &dirs, EXTENSIONS).map(|path| DetectedAgent {
                key: spec.key,
                name: spec.name,
                path,
            })
        })
        .collect()
}

/// The local session an `agent:…` id opens, or `None` when the id is not an
/// agent launcher, the custom agent was removed, or a detected agent is no
/// longer installed. Detected programs are resolved again on every click, so
/// an agent installed or removed after meatshell started is handled correctly.
pub(super) fn agent_session(store: &ConfigStore, id: &str) -> Option<Session> {
    let start = store.agent_directory();
    if let Some(custom_id) = id.strip_prefix(CUSTOM_ID_PREFIX) {
        return store
            .custom_agents()
            .iter()
            .find(|agent| agent.id == custom_id)
            .map(|agent| custom_agent_session(agent, start));
    }
    let change = store.launcher_override(id);
    if change.is_some_and(|c| c.hidden) {
        return None;
    }
    let spec = agent_spec(id)?;
    let path = find_program(spec.program, &search_dirs(), EXTENSIONS)?;
    let mut session = agent_session_for(spec, &path, start);
    if let Some(change) = change {
        apply_agent_override(&mut session, change);
    }
    Some(session)
}

fn apply_agent_override(session: &mut Session, change: &LauncherOverride) {
    if let Some(name) = &change.name {
        session.name = name.clone();
    }
    if let Some(command) = &change.program {
        session.local_command = command.clone();
        session.note = program_label(command);
    }
    if let Some(dir) = &change.directory {
        session.local_working_dir = dir.clone();
    }
}

/// Detected agents before any change, in `AGENTS` order.
fn builtin_agent_defaults(store: &ConfigStore) -> Vec<Session> {
    let start = store.agent_directory();
    detected()
        .unwrap_or_default()
        .iter()
        .filter_map(|agent| {
            AGENTS
                .iter()
                .find(|spec| spec.key == agent.key)
                .map(|spec| agent_session_for(spec, &agent.path, start))
        })
        .collect()
}

/// The change that turns `default` into what the form holds; fields equal
/// to the default are not stored. A blank name or command means the default.
fn agent_override_from_form(
    default: &Session,
    hidden: bool,
    name: &str,
    command: &str,
    directory: &str,
) -> LauncherOverride {
    let (name, command, directory) = (name.trim(), command.trim(), directory.trim());
    LauncherOverride {
        hidden,
        name: (!name.is_empty() && name != default.name).then(|| name.to_string()),
        program: (!command.is_empty() && command != default.local_command)
            .then(|| command.to_string()),
        args: None,
        directory: (directory != default.local_working_dir).then(|| directory.to_string()),
    }
}

/// Settings → AI agents' built-in list: every detected agent, the removed
/// ones too.
fn builtin_agent_rows(store: &ConfigStore) -> Vec<super::BuiltinLauncherInfo> {
    builtin_agent_defaults(store)
        .into_iter()
        .map(|mut session| {
            let change = store.launcher_override(&session.id).cloned().unwrap_or_default();
            apply_agent_override(&mut session, &change);
            let mut detail = session.local_command.clone();
            if !session.local_working_dir.is_empty() {
                detail.push_str("  ·  ");
                detail.push_str(&session.local_working_dir);
            }
            super::BuiltinLauncherInfo {
                id: session.id.clone().into(),
                name: session.name.clone().into(),
                detail: detail.into(),
                hidden: change.hidden,
                edited: change.name.is_some() || change.program.is_some() || change.directory.is_some(),
            }
        })
        .collect()
}

/// Fill the AI agents form with agent `id` for editing. False for an
/// unknown id.
fn load_agent_form(w: &super::AppWindow, store: &ConfigStore, id: &str) -> bool {
    let (name, command, directory, builtin) =
        if let Some(custom_id) = id.strip_prefix(CUSTOM_ID_PREFIX) {
            let Some(agent) = store.custom_agents().iter().find(|a| a.id == custom_id) else {
                return false;
            };
            (agent.name.clone(), agent.command.clone(), agent.directory.clone(), false)
        } else {
            let Some(mut session) = builtin_agent_defaults(store).into_iter().find(|s| s.id == id)
            else {
                return false;
            };
            if let Some(change) = store.launcher_override(id) {
                apply_agent_override(&mut session, change);
            }
            (session.name, session.local_command, session.local_working_dir, true)
        };
    w.set_agent_new_name(name.into());
    w.set_agent_new_command(command.into());
    w.set_agent_new_directory(directory.into());
    w.set_agent_edit_builtin(builtin);
    w.set_agent_edit_id(id.into());
    true
}

/// Save the AI agents form over agent `id`. False when nothing was saved.
fn save_agent_form(store: &mut ConfigStore, id: &str, name: &str, command: &str, directory: &str) -> bool {
    if let Some(custom_id) = id.strip_prefix(CUSTOM_ID_PREFIX) {
        return store.update_custom_agent(custom_id, name, command, directory);
    }
    let Some(default) = builtin_agent_defaults(store).into_iter().find(|s| s.id == id) else {
        return false;
    };
    let hidden = store.launcher_override(id).is_some_and(|c| c.hidden);
    store.set_launcher_override(id, agent_override_from_form(&default, hidden, name, command, directory));
    true
}

fn clear_agent_form(w: &super::AppWindow) {
    w.set_agent_new_name("".into());
    w.set_agent_new_command("".into());
    w.set_agent_new_directory("".into());
    w.set_agent_edit_id("".into());
    w.set_agent_edit_builtin(false);
}

/// Display name of an `agent:…` id, whether or not it is installed.
pub(super) fn agent_name(store: &ConfigStore, id: &str) -> Option<String> {
    if let Some(custom_id) = id.strip_prefix(CUSTOM_ID_PREFIX) {
        return store
            .custom_agents()
            .iter()
            .find(|agent| agent.id == custom_id)
            .map(|agent| agent.name.clone());
    }
    // An edited name (#612) is what the user sees everywhere else.
    if let Some(name) = store.launcher_override(id).and_then(|c| c.name.clone()) {
        return Some(name);
    }
    agent_spec(id).map(|spec| spec.name.to_string())
}

fn agent_spec(id: &str) -> Option<&'static AgentSpec> {
    let key = id.strip_prefix(AGENT_ID_PREFIX)?;
    AGENTS.iter().find(|spec| spec.key == key)
}

/// Whether `id` launches a detected agent (not a user-defined one). Those
/// clicks ask for the working folder first; custom agents keep their own
/// configured folder and the local shells open in their fixed place.
pub(super) fn is_detected_agent(id: &str) -> bool {
    id.starts_with(AGENT_ID_PREFIX) && !id.starts_with(CUSTOM_ID_PREFIX)
}

/// Fill a window's working-folder picker for the detected agent `id` and open
/// it. `history` is that agent's recent folders, newest first; the preselected
/// folder is the last one used, else the Settings → AI agents default, else the
/// home folder (an empty path).
pub(super) fn open_directory_picker(w: &super::AppWindow, store: &ConfigStore, id: &str) {
    let history = store.agent_directories(id);
    // No history yet: the folder set for this agent in Settings (#612), else
    // the default for every agent.
    let edited = store.launcher_override(id).and_then(|c| c.directory.as_deref());
    let current = history
        .first()
        .map(String::as_str)
        .or(edited)
        .unwrap_or_else(|| store.agent_directory())
        .to_string();
    w.set_agent_dir_agent(agent_name(store, id).unwrap_or_default().into());
    w.set_agent_dir_history(slint::ModelRc::new(slint::VecModel::from(
        history
            .iter()
            .map(|dir| slint::SharedString::from(dir.as_str()))
            .collect::<Vec<_>>(),
    )));
    w.set_agent_dir_current(current.into());
    w.set_agent_dir_open(true);
}

/// Local shell session in the "agents" group that runs `command` (a command
/// line in the hosting shell's syntax). `label` is the Quick connect subtitle.
fn agent_shell_session(id: &str, name: &str, command: String, label: String) -> Session {
    #[cfg(windows)]
    let host = "powershell";
    #[cfg(not(windows))]
    let host = "shell";
    let mut session = builtin_local_session(id, name, host);
    session.group = AGENTS_GROUP.to_string();
    session.local_command = command;
    // Generated sessions are never opened in the session editor, so the note
    // field carries the Quick connect subtitle (the program, not the shell).
    session.note = label;
    session
}

/// `start` is the folder from Settings → AI agents (#629). Empty leaves the
/// session's working directory unset, so the shell opens in the user's home —
/// the behaviour every agent had before the setting existed.
fn agent_session_for(spec: &AgentSpec, path: &Path, start: &str) -> Session {
    let path_text = path.to_string_lossy();
    // Call the resolved path, never the bare name: PowerShell would otherwise
    // prefer npm's `.ps1` shim, which the default execution policy blocks.
    #[cfg(windows)]
    let command = format!("& {}", crate::terminal::local::powershell_quote(&path_text));
    #[cfg(not(windows))]
    let command = crate::terminal::local::sh_quote(&path_text);
    let label = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut session = agent_shell_session(
        &format!("{AGENT_ID_PREFIX}{}", spec.key),
        spec.name,
        command,
        label,
    );
    session.local_working_dir = start.trim().to_string();
    session
}

/// Program name for a command line's Quick connect subtitle: the first word,
/// or the quoted path (`"C:/My Tools/x.exe" -y`, PowerShell's `& '…'`),
/// without folder or extension.
fn program_label(command: &str) -> String {
    let line = command.trim().trim_start_matches('&').trim_start();
    let program = match line.chars().next() {
        Some(quote @ ('"' | '\'')) => line[1..].split(quote).next().unwrap_or_default(),
        _ => line.split_whitespace().next().unwrap_or_default(),
    };
    Path::new(program)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_string())
}

/// A user-defined agent (#427). Its own start folder wins; a blank one follows
/// the same Settings default as the detected agents (#629).
fn custom_agent_session(agent: &CustomAgent, start: &str) -> Session {
    let mut session = agent_shell_session(
        &format!("{CUSTOM_ID_PREFIX}{}", agent.id),
        &agent.name,
        agent.command.clone(),
        program_label(&agent.command),
    );
    session.local_working_dir = if agent.directory.trim().is_empty() {
        start.trim().to_string()
    } else {
        agent.directory.clone()
    };
    session
}

/// Every agent launcher, in menu and Quick connect order: the detected agents
/// (empty until the first detection pass has finished), then the custom ones.
pub(super) fn agent_sessions(store: &ConfigStore) -> Vec<Session> {
    let start = store.agent_directory();
    // The user's changes applied, the removed ones left out (#612).
    let detected = builtin_agent_defaults(store).into_iter().filter_map(|mut session| {
        if let Some(change) = store.launcher_override(&session.id) {
            if change.hidden {
                return None;
            }
            apply_agent_override(&mut session, change);
        }
        Some(session)
    });
    detected
        .chain(
            store
                .custom_agents()
                .iter()
                .map(|agent| custom_agent_session(agent, start)),
        )
        .collect()
}

/// `PATH`, then the usual per-user install locations. The fallbacks cover an
/// agent installed after meatshell started (Windows processes keep the PATH
/// they were launched with) and macOS apps opened from Finder, which get a
/// minimal PATH.
pub(super) fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(home) = &home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = &home {
            dirs.push(home.join(".npm-global").join("bin"));
            dirs.push(home.join(".cargo").join("bin"));
        }
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

/// First `dir/program<ext>` that is an executable file. Directories are
/// searched in order and every extension is tried per directory, matching how
/// shells resolve commands.
pub(super) fn find_program(
    program: &str,
    dirs: &[PathBuf],
    extensions: &[&str],
) -> Option<PathBuf> {
    dirs.iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| {
            extensions.iter().map(move |ext| {
                let mut name = OsString::from(program);
                name.push(ext);
                dir.join(name)
            })
        })
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Wire the agent launchers of one window: the tab bar's launch menu, the
/// Quick connect "agents" group and the Settings → AI agents page. Detection
/// touches the filesystem for every PATH entry, so the first window runs it
/// off the UI thread and never delays startup; later windows reuse the result.
pub(super) fn wire_agent_launchers(
    ctx: &super::WinCtx,
    sessions_model: &Rc<slint::VecModel<super::SessionInfo>>,
) {
    let window = &ctx.window;

    // Rebuild everything that lists agents in this window.
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let sessions_model = sessions_model.clone();
        window.on_refresh_agent_launchers(move || {
            let Some(w) = weak.upgrade() else { return };
            refresh(&w, &weak, &store, &sessions_model);
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_add_custom_agent(move |name, command, directory| {
            let added = {
                let mut s = store.borrow_mut();
                let added = s.add_custom_agent(&name, &command, &directory);
                if added {
                    let _ = s.save();
                }
                added
            };
            if added {
                if let Some(w) = weak.upgrade() {
                    w.set_agent_new_name("".into());
                    w.set_agent_new_command("".into());
                    w.set_agent_new_directory("".into());
                }
                // Every window (this one included) refreshes from the store.
                registry.broadcast_config_changed();
            }
        });
    }
    {
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_remove_custom_agent(move |id| {
            {
                let mut s = store.borrow_mut();
                s.remove_custom_agent(&id);
                let _ = s.save();
            }
            registry.broadcast_config_changed();
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_update_agent(move |id, name, command, directory| {
            let saved = {
                let mut s = store.borrow_mut();
                let saved = save_agent_form(&mut s, &id, &name, &command, &directory);
                if saved {
                    let _ = s.save();
                }
                saved
            };
            if saved {
                if let Some(w) = weak.upgrade() {
                    clear_agent_form(&w);
                }
                registry.broadcast_config_changed();
            }
        });
    }
    wire_launcher_editing(ctx);
    {
        let weak = window.as_weak();
        window.on_pick_agent_directory(move || {
            if let Some(folder) = super::DialogOwner::of_weak(&weak).file().pick_folder() {
                if let Some(w) = weak.upgrade() {
                    w.set_agent_new_directory(folder.to_string_lossy().to_string().into());
                }
            }
        });
    }
    // The folder every launcher starts in (#629). Saved immediately, like the
    // per-agent start folder above, and broadcast so the other windows show it
    // too; the launchers themselves read it on their next click.
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_pick_agent_default_directory(move || {
            let Some(folder) = super::DialogOwner::of_weak(&weak).file().pick_folder() else {
                return;
            };
            let dir = folder.to_string_lossy().to_string();
            {
                let mut s = store.borrow_mut();
                s.set_agent_directory(&dir);
                let _ = s.save();
            }
            if let Some(w) = weak.upgrade() {
                w.set_agent_directory(dir.into());
            }
            registry.broadcast_config_changed();
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_clear_agent_default_directory(move || {
            {
                let mut s = store.borrow_mut();
                s.set_agent_directory("");
                let _ = s.save();
            }
            if let Some(w) = weak.upgrade() {
                w.set_agent_directory("".into());
            }
            registry.broadcast_config_changed();
        });
    }
    // Settings › AI agents shows the folders the launch popup recorded and can
    // prune them; the popup reads the same store, so both sides stay in sync.
    {
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_remove_agent_folder_record(move |id, dir| {
            {
                let mut s = store.borrow_mut();
                s.remove_agent_directory(&id, &dir);
                let _ = s.save();
            }
            registry.broadcast_config_changed();
        });
    }
    {
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_clear_agent_folder_records(move |id| {
            {
                let mut s = store.borrow_mut();
                s.clear_agent_directories(&id);
                let _ = s.save();
            }
            registry.broadcast_config_changed();
        });
    }
    // A custom agent added or removed in any window reaches every window via
    // the config broadcast, whose listener (listen_for_config_changes) calls
    // refresh-agent-launchers. The registry keeps one listener per window, so
    // this module must not register its own.

    window.invoke_refresh_agent_launchers();
    if detected().is_some() {
        return;
    }
    let weak = window.as_weak();
    let spawned = std::thread::Builder::new()
        .name("agent-detect".into())
        .spawn(move || {
            // Extra local shells (#533, #538) share this off-thread pass.
            let shells = super::local_shells::detect_once();
            tracing::info!(
                "local shells detected: {}",
                shells.iter().map(|s| s.name).collect::<Vec<_>>().join(", ")
            );
            let agents = detected().unwrap_or_else(rescan_agents);
            tracing::info!(
                "agent launchers detected: {}",
                agents.iter().map(|a| a.name).collect::<Vec<_>>().join(", ")
            );
            let _ = weak.upgrade_in_event_loop(|w| w.invoke_refresh_agent_launchers());
        });
    if let Err(err) = spawned {
        tracing::warn!("agent detection thread failed to start: {err}");
    }
}

/// Shared by Settings → Local shells and → AI agents (#612): load any
/// launcher into its page's form, remove / restore a built-in one, and
/// "Re-scan & reset" a page's built-in list.
fn wire_launcher_editing(ctx: &super::WinCtx) {
    let window = &ctx.window;
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        window.on_edit_launcher(move |id| {
            let Some(w) = weak.upgrade() else { return };
            let store = store.borrow();
            if id.starts_with(AGENT_ID_PREFIX) {
                load_agent_form(&w, &store, &id);
            } else {
                super::local_shells::load_shell_form(&w, &store, &id);
            }
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_set_launcher_hidden(move |id, hidden| {
            if !(is_detected_agent(&id) || super::local_shells::is_builtin_shell(&id)) {
                return;
            }
            {
                let mut s = store.borrow_mut();
                let mut change = s.launcher_override(&id).cloned().unwrap_or_default();
                change.hidden = hidden;
                s.set_launcher_override(&id, change);
                let _ = s.save();
            }
            // Removing the launcher being edited ends the edit.
            if let Some(w) = weak.upgrade() {
                if hidden && w.get_shell_edit_id() == id {
                    super::local_shells::clear_shell_form(&w);
                }
                if hidden && w.get_agent_edit_id() == id {
                    clear_agent_form(&w);
                }
            }
            registry.broadcast_config_changed();
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_reset_launchers(move |kind| {
            let Some(w) = weak.upgrade() else { return };
            if w.get_launchers_scanning() {
                return;
            }
            let agents = kind == "agents";
            {
                let mut s = store.borrow_mut();
                s.clear_launcher_overrides(if agents { AGENT_ID_PREFIX } else { "system:" });
                let _ = s.save();
            }
            if agents && w.get_agent_edit_builtin() {
                clear_agent_form(&w);
            }
            if !agents && w.get_shell_edit_builtin() {
                super::local_shells::clear_shell_form(&w);
            }
            registry.broadcast_config_changed();
            // Detection walks every PATH entry: off the UI thread.
            w.set_launchers_scanning(true);
            let weak = weak.clone();
            let spawned = std::thread::Builder::new()
                .name("launcher-rescan".into())
                .spawn(move || {
                    if agents {
                        rescan_agents();
                    } else {
                        super::local_shells::rescan();
                    }
                    let _ = weak.upgrade_in_event_loop(|w| {
                        w.set_launchers_scanning(false);
                        w.invoke_launchers_rescanned();
                    });
                });
            if let Err(err) = spawned {
                tracing::warn!("launcher re-scan thread failed to start: {err}");
                w.set_launchers_scanning(false);
            }
        });
    }
    // The new detection result reaches every window, this one included.
    {
        let registry = ctx.registry.clone();
        window.on_launchers_rescanned(move || registry.broadcast_config_changed());
    }
}

fn refresh(
    w: &super::AppWindow,
    weak: &slint::Weak<super::AppWindow>,
    store: &Rc<RefCell<ConfigStore>>,
    sessions_model: &slint::VecModel<super::SessionInfo>,
) {
    let store = store.borrow();
    let menu: Vec<super::LaunchItem> = agent_sessions(&store)
        .into_iter()
        .map(|session| super::LaunchItem {
            id: session.id.into(),
            name: session.name.into(),
        })
        .collect();
    w.set_agents(slint::ModelRc::new(slint::VecModel::from(menu)));
    let custom: Vec<super::CustomAgentInfo> = store
        .custom_agents()
        .iter()
        .map(|agent| super::CustomAgentInfo {
            id: agent.id.clone().into(),
            name: agent.name.clone().into(),
            command: agent.command.clone().into(),
            directory: agent.directory.clone().into(),
        })
        .collect();
    w.set_custom_agents(slint::ModelRc::new(slint::VecModel::from(custom)));
    let folder_records: Vec<super::AgentFolderRecordInfo> = store
        .agent_folder_records()
        .into_iter()
        .map(|(id, dirs)| super::AgentFolderRecordInfo {
            name: agent_name(&store, &id)
                .unwrap_or_else(|| id.trim_start_matches("agent:").to_string())
                .into(),
            id: id.into(),
            directories: slint::ModelRc::new(slint::VecModel::from(
                dirs.into_iter()
                    .map(slint::SharedString::from)
                    .collect::<Vec<_>>(),
            )),
        })
        .collect();
    w.set_agent_folder_records(slint::ModelRc::new(slint::VecModel::from(
        folder_records,
    )));
    w.set_builtin_agents(slint::ModelRc::new(slint::VecModel::from(builtin_agent_rows(&store))));
    w.set_agent_directory(store.agent_directory().into());
    // Detected and user-defined local shells (#533, #538) live in the same
    // launch menu / Quick connect lists, so refresh them on the same signal.
    w.set_launch_shells(super::launch_shell_model(&store));
    super::local_shells::refresh_settings(w, &store);
    super::credentials::refresh_settings(w, &store);
    super::sync_sessions_for_window(weak, &store, sessions_model);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch_executable(path: &Path) {
        std::fs::write(path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn earlier_directory_wins_and_extensions_are_tried_in_order() {
        let root = std::env::temp_dir().join(format!("meatshell-agents-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        touch_executable(&first.join("codex.cmd"));
        touch_executable(&first.join("codex.exe"));
        touch_executable(&second.join("codex.exe"));

        let dirs = vec![PathBuf::new(), first.clone(), second.clone()];
        assert_eq!(
            find_program("codex", &dirs, &[".exe", ".cmd"]),
            Some(first.join("codex.exe"))
        );
        assert_eq!(
            find_program("codex", &dirs, &[".cmd", ".exe"]),
            Some(first.join("codex.cmd"))
        );
        assert_eq!(find_program("gemini", &dirs, &[".exe", ".cmd"]), None);
        // A directory with the program's name is not a match.
        std::fs::create_dir_all(second.join("qwen.exe")).unwrap();
        assert_eq!(find_program("qwen", &dirs, &[".exe"]), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_files_are_skipped() {
        let dir = std::env::temp_dir().join(format!("meatshell-agents-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("claude"), b"").unwrap();
        assert_eq!(find_program("claude", &[dir.clone()], &[""]), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent_ids_map_to_local_sessions_running_the_program() {
        let spec = agent_spec("agent:claude").unwrap();
        let path = PathBuf::from("/opt/agents/claude");
        let session = agent_session_for(spec, &path, "");
        assert_eq!(session.id, "agent:claude");
        assert_eq!(session.name, "Claude Code");
        assert_eq!(session.kind, crate::config::SessionKind::Local);
        assert_eq!(session.group, AGENTS_GROUP);
        assert_eq!(session.note, "claude");
        #[cfg(windows)]
        assert_eq!(session.local_command, "& '/opt/agents/claude'");
        #[cfg(not(windows))]
        assert_eq!(session.local_command, "'/opt/agents/claude'");

        assert!(agent_spec("agent:unknown").is_none());
        assert!(agent_spec("system:powershell").is_none());
        assert!(agent_spec("agent:custom:claude").is_none());
    }

    /// Only detected agents ask for a folder; custom agents keep their own and
    /// the local shells open in their fixed place.
    #[test]
    fn only_detected_agents_prompt_for_a_working_folder() {
        assert!(is_detected_agent("agent:claude"));
        assert!(is_detected_agent("agent:cursor"));
        assert!(!is_detected_agent("agent:custom:42"));
        assert!(!is_detected_agent("system:shell"));
        assert!(!is_detected_agent("saved-session"));
    }

    #[test]
    fn custom_agents_run_their_command_line_in_their_folder() {
        let agent = CustomAgent {
            id: "42".into(),
            name: "My agent".into(),
            command: r#""C:/Tools/My Agent/agent.exe" --fast"#.into(),
            directory: r"D:\work".into(),
        };
        let session = custom_agent_session(&agent, "");
        assert_eq!(session.id, "agent:custom:42");
        assert_eq!(session.name, "My agent");
        assert_eq!(session.group, AGENTS_GROUP);
        assert_eq!(session.local_command, agent.command);
        assert_eq!(session.local_working_dir, r"D:\work");
        assert_eq!(session.note, "agent");
    }

    #[test]
    fn program_label_finds_the_program_in_a_command_line() {
        assert_eq!(program_label("claude --model opus"), "claude");
        assert_eq!(program_label("npx -y @scope/agent"), "npx");
        assert_eq!(
            program_label(r#""C:/Tools/My Agent/agent.exe" --fast"#),
            "agent"
        );
        assert_eq!(program_label("& 'C:/npm/codex.cmd'"), "codex");
        assert_eq!(program_label("/opt/bin/qwen"), "qwen");
    }

    /// #612: an untouched form stores nothing; a changed command and folder
    /// are applied to the detected agent, and a removed one is left out.
    #[test]
    fn detected_agents_can_be_edited_and_removed() {
        let spec = agent_spec("agent:claude").unwrap();
        let default = agent_session_for(spec, &PathBuf::from("/opt/agents/claude"), "");
        let untouched =
            agent_override_from_form(&default, false, &default.name, &default.local_command, "");
        assert!(untouched.is_empty(), "{untouched:?}");
        assert!(agent_override_from_form(&default, false, "", "  ", "").is_empty());

        let change = agent_override_from_form(
            &default,
            false,
            "Claude",
            "claude --model opus",
            r"D:\repo",
        );
        let mut session = default.clone();
        apply_agent_override(&mut session, &change);
        assert_eq!(session.name, "Claude");
        assert_eq!(session.local_command, "claude --model opus");
        assert_eq!(session.note, "claude");
        assert_eq!(session.local_working_dir, r"D:\repo");

        assert!(is_detected_agent("agent:claude"));
        assert!(!is_detected_agent("agent:custom:42"));
        assert!(!is_detected_agent("system:pwsh"));
    }

    #[test]
    fn agent_keys_are_unique() {
        let mut keys: Vec<_> = AGENTS.iter().map(|spec| spec.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), AGENTS.len());
    }

    /// #629: an agent used to open in the user's home folder with no way to
    /// change it. The Settings folder is what the session is started in, and an
    /// empty setting keeps the old behaviour (the shell's own default).
    #[test]
    fn the_settings_folder_is_where_a_detected_agent_starts() {
        let spec = agent_spec("agent:claude").unwrap();
        let path = PathBuf::from("/opt/agents/claude");

        let configured = agent_session_for(spec, &path, r"D:\Projects\app");
        assert_eq!(configured.local_working_dir, r"D:\Projects\app");

        let unset = agent_session_for(spec, &path, "  ");
        assert_eq!(unset.local_working_dir, "");

        // The command line is untouched: only the directory moved.
        assert_eq!(configured.local_command, unset.local_command);
    }

    /// A custom agent's own folder wins; a blank one follows the same default,
    /// so adding an agent with no folder does not drop the user back into home.
    #[test]
    fn a_custom_agents_own_folder_wins_over_the_settings_one() {
        let own = CustomAgent {
            id: "42".into(),
            name: "Mine".into(),
            command: "mine".into(),
            directory: r"D:\work".into(),
        };
        assert_eq!(
            custom_agent_session(&own, r"D:\Projects").local_working_dir,
            r"D:\work"
        );

        let blank = CustomAgent {
            directory: String::new(),
            ..own
        };
        assert_eq!(
            custom_agent_session(&blank, r"D:\Projects").local_working_dir,
            r"D:\Projects"
        );
    }
}
