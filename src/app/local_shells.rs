//! Extra local shells next to the built-in PowerShell / CMD / WSL entries.
//!
//! * Detected (#533, #538): PowerShell 7 (`pwsh`), Nushell (`nu`) and, on
//!   Windows, Git Bash are listed automatically when installed.
//! * User-defined (#538): Settings → Local shells takes a name, a program,
//!   optional arguments and an optional start folder, for any other shell
//!   (MSYS2 zsh, fish, Cygwin bash, …).
//!
//! Both appear in the "system" group of Quick connect and in the tab bar's
//! launch menu. The program is started directly as the tab's shell; unlike a
//! custom agent nothing is wrapped in PowerShell.
//!
//! Built-in and detected shells can be edited or removed too (#612). The
//! change is stored on top of detection (`LauncherOverride`), and Settings'
//! "Re-scan & reset" forgets it and detects again.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::config::{ConfigStore, CustomShell, LauncherOverride, Session};

use slint::ComponentHandle as _;

use super::agents::{find_program, search_dirs};
use super::session_models::builtin_local_session;

/// Detected shells: `system:<key>`.
const ID_PREFIX: &str = "system:";
/// User-defined shells: `system:custom:<config id>`.
const CUSTOM_ID_PREFIX: &str = "system:custom:";

#[cfg(windows)]
const EXTENSIONS: &[&str] = &[".exe"];
#[cfg(not(windows))]
const EXTENSIONS: &[&str] = &[""];

/// Result of the last detection pass, shared by every window. Filled off the
/// UI thread together with the agent CLIs (see `agents::wire_agent_launchers`)
/// and again by "Re-scan & reset". `None` until the first pass has finished.
static DETECTED: RwLock<Option<Vec<DetectedShell>>> = RwLock::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DetectedShell {
    pub key: &'static str,
    pub name: &'static str,
    pub path: PathBuf,
}

/// The last detection result, or `None` before the first pass.
fn detected() -> Option<Vec<DetectedShell>> {
    DETECTED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Detect now and keep the result (blocking; call off the UI thread).
pub(super) fn rescan() -> Vec<DetectedShell> {
    let shells = detect_shells();
    *DETECTED.write().unwrap_or_else(|e| e.into_inner()) = Some(shells.clone());
    shells
}

/// Detect unless a pass has already run (blocking; call off the UI thread).
pub(super) fn detect_once() -> Vec<DetectedShell> {
    detected().unwrap_or_else(rescan)
}

/// Every known extra shell installed here, in menu order.
pub(super) fn detect_shells() -> Vec<DetectedShell> {
    let path_dirs = search_dirs();
    let mut out = Vec::new();
    if let Some(path) = find_pwsh(&path_dirs) {
        out.push(DetectedShell {
            key: "pwsh",
            name: "PowerShell 7",
            path,
        });
    }
    #[cfg(windows)]
    if let Some(path) = find_git_bash(&path_dirs) {
        out.push(DetectedShell {
            key: "gitbash",
            name: "Git Bash",
            path,
        });
    }
    if let Some(path) = find_nu(&path_dirs) {
        out.push(DetectedShell {
            key: "nu",
            name: "Nushell",
            path,
        });
    }
    // On Unix the login shell is already listed as the built-in entry; don't
    // list it a second time if it happens to be pwsh or nu.
    #[cfg(not(windows))]
    if let Some(login) = std::env::var_os("SHELL").map(PathBuf::from) {
        let same = |p: &Path| {
            std::fs::canonicalize(p).ok() == std::fs::canonicalize(&login).ok()
        };
        out.retain(|shell| !same(&shell.path));
    }
    out
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home_dir() -> Option<PathBuf> {
    env_dir("USERPROFILE").or_else(|| env_dir("HOME"))
}

/// PowerShell 7: PATH first (the installer adds it), then the default
/// install folders, so a pwsh installed after meatshell started is found too.
fn find_pwsh(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut dirs = path_dirs.to_vec();
    #[cfg(windows)]
    {
        for base in ["ProgramFiles", "ProgramW6432"] {
            if let Some(pf) = env_dir(base) {
                dirs.push(pf.join("PowerShell").join("7"));
                dirs.push(pf.join("PowerShell").join("7-preview"));
            }
        }
        if let Some(home) = home_dir() {
            dirs.push(home.join(".dotnet").join("tools"));
        }
    }
    #[cfg(not(windows))]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/opt/microsoft/powershell/7"));
    }
    find_program("pwsh", &dirs, EXTENSIONS)
}

/// Nushell: PATH (winget / scoop / cargo put it there), then the MSI's and
/// cargo's default folders.
fn find_nu(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut dirs = path_dirs.to_vec();
    #[cfg(windows)]
    {
        if let Some(pf) = env_dir("ProgramFiles") {
            dirs.push(pf.join("nu").join("bin"));
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            dirs.push(local.join("Programs").join("nu").join("bin"));
        }
    }
    if let Some(home) = home_dir() {
        dirs.push(home.join(".cargo").join("bin"));
    }
    #[cfg(not(windows))]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    find_program("nu", &dirs, EXTENSIONS)
}

/// Git for Windows' bash. Deliberately NOT a PATH lookup of `bash`, which on
/// most machines is `System32\bash.exe` (the WSL launcher). Instead: the
/// Git install that owns `git.exe` on PATH, then the default install folders.
#[cfg(windows)]
fn find_git_bash(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(git) = find_program("git", path_dirs, EXTENSIONS) {
        // <root>\cmd\git.exe, <root>\bin\git.exe or <root>\mingw64\bin\git.exe
        let mut dir = git.parent().map(Path::to_path_buf);
        for _ in 0..3 {
            let Some(d) = dir else { break };
            roots.push(d.clone());
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    for base in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(pf) = env_dir(base) {
            roots.push(pf.join("Git"));
        }
    }
    if let Some(local) = env_dir("LOCALAPPDATA") {
        roots.push(local.join("Programs").join("Git"));
    }
    git_bash_in(&roots)
}

/// `<root>\bin\bash.exe` for the first root that has it.
#[cfg(any(windows, test))]
fn git_bash_in(roots: &[PathBuf]) -> Option<PathBuf> {
    roots
        .iter()
        .map(|root| root.join("bin").join("bash.exe"))
        .find(|p| p.is_file())
}

/// Arguments each detected shell starts with.
fn detected_args(key: &str) -> Vec<String> {
    match key {
        "pwsh" => crate::terminal::local::pwsh_shell_args(),
        // A login shell reads ~/.bash_profile like Git's own "Git Bash" link.
        "gitbash" => vec!["--login".to_string(), "-i".to_string()],
        _ => Vec::new(),
    }
}

/// The program's own name, for the Quick connect subtitle.
///
/// Both separators are honoured on every platform: the path is typed or pasted
/// by hand, so a Windows path can show up in a build where `Path` only knows
/// `/` — and taking that whole string as the name is what put
/// `C:\msys64\usr\bin\zsh` under the row instead of `zsh`.
fn program_stem(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

fn shell_session(id: &str, name: &str, program: String, args: Vec<String>) -> Session {
    // `host` is only the Quick connect subtitle for these rows; the program
    // itself comes from `local_program`.
    let mut session = builtin_local_session(id, name, &program_stem(&program));
    session.local_program = program;
    session.local_args = args;
    session
}

fn detected_session(shell: &DetectedShell) -> Session {
    shell_session(
        &format!("{ID_PREFIX}{}", shell.key),
        shell.name,
        shell.path.to_string_lossy().into_owned(),
        detected_args(shell.key),
    )
}

fn custom_session(shell: &CustomShell) -> Session {
    let mut session = shell_session(
        &format!("{CUSTOM_ID_PREFIX}{}", shell.id),
        &shell.name,
        shell.program.clone(),
        crate::terminal::local::split_args(&shell.args),
    );
    session.local_working_dir = shell.directory.clone();
    session
}

/// Detected (once detection has finished) then user-defined shells, as
/// detected: `session_models::system_shell_sessions` applies the user's
/// changes to the whole "system" group.
pub(super) fn shell_sessions(store: &ConfigStore) -> Vec<Session> {
    detected()
        .unwrap_or_default()
        .iter()
        .map(detected_session)
        .chain(store.custom_shells().iter().map(custom_session))
        .collect()
}

/// Shells the user may edit or remove in place (#612): everything in the
/// "system" group except their own shells and WSL profiles, which have
/// their own lists.
pub(super) fn is_builtin_shell(id: &str) -> bool {
    id.starts_with(ID_PREFIX) && !id.starts_with(CUSTOM_ID_PREFIX) && !id.starts_with("system:wsl:")
}

fn apply_shell_override(session: &mut Session, change: &LauncherOverride) {
    if let Some(name) = &change.name {
        session.name = name.clone();
    }
    if let Some(program) = &change.program {
        session.local_program = program.clone();
        session.host = program_stem(program);
    }
    if let Some(args) = &change.args {
        session.local_args = crate::terminal::local::split_args(args);
    }
    if let Some(dir) = &change.directory {
        session.local_working_dir = dir.clone();
    }
}

/// The "system" group as the user sees it: built-in and detected shells with
/// their changes applied and the removed ones left out (#612).
pub(super) fn with_overrides(store: &ConfigStore, sessions: Vec<Session>) -> Vec<Session> {
    sessions
        .into_iter()
        .filter_map(|mut session| {
            if is_builtin_shell(&session.id) {
                if let Some(change) = store.launcher_override(&session.id) {
                    if change.hidden {
                        return None;
                    }
                    apply_shell_override(&mut session, change);
                }
            }
            Some(session)
        })
        .collect()
}

/// Built-in and detected shells before any change, in menu order.
fn builtin_shell_defaults(store: &ConfigStore) -> Vec<Session> {
    let mut sessions = super::session_models::builtin_local_sessions(store.wsl_profiles());
    sessions.extend(detected().unwrap_or_default().iter().map(detected_session));
    sessions.retain(|s| is_builtin_shell(&s.id));
    sessions
}

/// Arguments as one editable line; `split_args` reads it back. An argument
/// with spaces or quotes is wrapped in double quotes.
fn args_text(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(char::is_whitespace) || arg.contains('"') {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The change that turns `default` into what the form holds. A field equal
/// to the default is not stored, so it keeps following detection; a blank
/// name or program means "the default".
fn shell_override_from_form(
    default: &Session,
    hidden: bool,
    name: &str,
    program: &str,
    args: &str,
    directory: &str,
) -> LauncherOverride {
    let name = name.trim();
    let program = program.trim().trim_matches('"');
    let (args, directory) = (args.trim(), directory.trim());
    LauncherOverride {
        hidden,
        name: (!name.is_empty() && name != default.name).then(|| name.to_string()),
        program: (!program.is_empty() && program != default.local_program)
            .then(|| program.to_string()),
        args: (args != args_text(&default.local_args)).then(|| args.to_string()),
        directory: (directory != default.local_working_dir).then(|| directory.to_string()),
    }
}

/// One-line summary for a Settings row: program (or the built-in's name for
/// it), arguments and start folder.
fn shell_detail(session: &Session) -> String {
    let mut detail = if session.local_program.is_empty() {
        session.host.clone()
    } else {
        session.local_program.clone()
    };
    if !session.local_args.is_empty() && !session.local_program.is_empty() {
        detail.push(' ');
        detail.push_str(&args_text(&session.local_args));
    }
    if !session.local_working_dir.is_empty() {
        detail.push_str("  ·  ");
        detail.push_str(&session.local_working_dir);
    }
    detail
}

/// Settings → Local shells' built-in list: every built-in and detected shell,
/// the removed ones too (so they can be restored).
fn builtin_shell_rows(store: &ConfigStore) -> Vec<super::BuiltinLauncherInfo> {
    builtin_shell_defaults(store)
        .into_iter()
        .map(|mut session| {
            let change = store.launcher_override(&session.id).cloned().unwrap_or_default();
            apply_shell_override(&mut session, &change);
            super::BuiltinLauncherInfo {
                id: session.id.clone().into(),
                name: session.name.clone().into(),
                detail: shell_detail(&session).into(),
                hidden: change.hidden,
                edited: change.name.is_some()
                    || change.program.is_some()
                    || change.args.is_some()
                    || change.directory.is_some(),
            }
        })
        .collect()
}

/// Fill the Local shells form with shell `id` for editing. False for an
/// unknown id.
pub(super) fn load_shell_form(w: &super::AppWindow, store: &ConfigStore, id: &str) -> bool {
    let (name, program, args, directory, builtin) = if let Some(custom_id) =
        id.strip_prefix(CUSTOM_ID_PREFIX)
    {
        let Some(shell) = store.custom_shells().iter().find(|s| s.id == custom_id) else {
            return false;
        };
        (shell.name.clone(), shell.program.clone(), shell.args.clone(), shell.directory.clone(), false)
    } else {
        let Some(mut session) = builtin_shell_defaults(store).into_iter().find(|s| s.id == id) else {
            return false;
        };
        if let Some(change) = store.launcher_override(id) {
            apply_shell_override(&mut session, change);
        }
        let args = args_text(&session.local_args);
        (session.name, session.local_program, args, session.local_working_dir, true)
    };
    w.set_shell_new_name(name.into());
    w.set_shell_new_program(program.into());
    w.set_shell_new_args(args.into());
    w.set_shell_new_directory(directory.into());
    w.set_shell_edit_builtin(builtin);
    w.set_shell_edit_id(id.into());
    true
}

/// Save the Local shells form over shell `id`. False when nothing was saved.
fn save_shell_form(
    store: &mut ConfigStore,
    id: &str,
    name: &str,
    program: &str,
    args: &str,
    directory: &str,
) -> bool {
    if let Some(custom_id) = id.strip_prefix(CUSTOM_ID_PREFIX) {
        return store.update_custom_shell(custom_id, name, program, args, directory);
    }
    let Some(default) = builtin_shell_defaults(store).into_iter().find(|s| s.id == id) else {
        return false;
    };
    let hidden = store.launcher_override(id).is_some_and(|c| c.hidden);
    let change = shell_override_from_form(&default, hidden, name, program, args, directory);
    store.set_launcher_override(id, change);
    true
}

/// Push the Settings → Local shells list into one window.
pub(super) fn refresh_settings(w: &super::AppWindow, store: &ConfigStore) {
    let rows: Vec<super::CustomShellInfo> = store
        .custom_shells()
        .iter()
        .map(|shell| super::CustomShellInfo {
            id: shell.id.clone().into(),
            name: shell.name.clone().into(),
            program: shell.program.clone().into(),
            args: shell.args.clone().into(),
            directory: shell.directory.clone().into(),
        })
        .collect();
    w.set_custom_shells(slint::ModelRc::new(slint::VecModel::from(rows)));
    w.set_builtin_shells(slint::ModelRc::new(slint::VecModel::from(builtin_shell_rows(store))));
}

/// Back to an empty "add a shell" form.
pub(super) fn clear_shell_form(w: &super::AppWindow) {
    w.set_shell_new_name("".into());
    w.set_shell_new_program("".into());
    w.set_shell_new_args("".into());
    w.set_shell_new_directory("".into());
    w.set_shell_edit_id("".into());
    w.set_shell_edit_builtin(false);
}

/// Settings → Local shells callbacks of one window. Lists are refreshed by
/// the config broadcast → `refresh-agent-launchers`, like custom agents.
pub(super) fn wire_custom_shells(ctx: &super::WinCtx) {
    let window = &ctx.window;
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_add_custom_shell(move |name, program, args, directory| {
            let added = {
                let mut s = store.borrow_mut();
                let added = s.add_custom_shell(&name, &program, &args, &directory);
                if added {
                    let _ = s.save();
                }
                added
            };
            if added {
                if let Some(w) = weak.upgrade() {
                    clear_shell_form(&w);
                }
                registry.broadcast_config_changed();
            }
        });
    }
    {
        let weak = window.as_weak();
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_update_shell(move |id, name, program, args, directory| {
            let saved = {
                let mut s = store.borrow_mut();
                let saved = save_shell_form(&mut s, &id, &name, &program, &args, &directory);
                if saved {
                    let _ = s.save();
                }
                saved
            };
            if saved {
                if let Some(w) = weak.upgrade() {
                    clear_shell_form(&w);
                }
                registry.broadcast_config_changed();
            }
        });
    }
    {
        let store = ctx.store.clone();
        let registry = ctx.registry.clone();
        window.on_remove_custom_shell(move |id| {
            {
                let mut s = store.borrow_mut();
                s.remove_custom_shell(&id);
                let _ = s.save();
            }
            registry.broadcast_config_changed();
        });
    }
    {
        let weak = window.as_weak();
        window.on_pick_shell_program(move || {
            let mut dialog = super::DialogOwner::of_weak(&weak).file();
            if cfg!(windows) {
                dialog = dialog.add_filter("Programs", &["exe", "cmd", "bat", "com"]);
            }
            if let Some(file) = dialog.pick_file() {
                if let Some(w) = weak.upgrade() {
                    let path = file.to_string_lossy().to_string();
                    if w.get_shell_new_name().trim().is_empty() {
                        w.set_shell_new_name(program_stem(&path).into());
                    }
                    w.set_shell_new_program(path.into());
                }
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_pick_shell_directory(move || {
            if let Some(folder) = super::DialogOwner::of_weak(&weak).file().pick_folder() {
                if let Some(w) = weak.upgrade() {
                    w.set_shell_new_directory(folder.to_string_lossy().to_string().into());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_shell_starts_its_program_directly_with_split_args() {
        let shell = CustomShell {
            id: "abc".into(),
            name: "MSYS2 zsh".into(),
            program: r"C:\msys64\usr\bin\zsh.exe".into(),
            args: r#"-l -i --rcs "C:\My Files\zshrc""#.into(),
            directory: r"D:\Projects".into(),
        };
        let s = custom_session(&shell);
        assert_eq!(s.id, "system:custom:abc");
        assert_eq!(s.group, "system");
        assert_eq!(s.host, "zsh");
        assert_eq!(s.local_program, r"C:\msys64\usr\bin\zsh.exe");
        assert_eq!(s.local_args, ["-l", "-i", "--rcs", r"C:\My Files\zshrc"]);
        assert_eq!(s.local_working_dir, r"D:\Projects");
    }

    #[test]
    fn detected_shells_get_their_start_arguments() {
        let pwsh = detected_session(&DetectedShell {
            key: "pwsh",
            name: "PowerShell 7",
            path: PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"),
        });
        assert_eq!(pwsh.id, "system:pwsh");
        assert_eq!(pwsh.local_args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        assert!(pwsh.local_args[3].contains("UTF8Encoding"));
        let nu = detected_session(&DetectedShell {
            key: "nu",
            name: "Nushell",
            path: PathBuf::from("/usr/bin/nu"),
        });
        assert!(nu.local_args.is_empty());
        assert_eq!(detected_args("gitbash"), ["--login", "-i"]);
    }

    fn pwsh_default() -> Session {
        detected_session(&DetectedShell {
            key: "pwsh",
            name: "PowerShell 7",
            path: PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"),
        })
    }

    /// #612: an untouched form stores nothing, so the shell keeps following
    /// detection; only the fields the user changed are kept.
    #[test]
    fn unchanged_fields_are_not_stored() {
        let default = pwsh_default();
        let args = args_text(&default.local_args);
        let untouched = shell_override_from_form(
            &default,
            false,
            &default.name,
            &default.local_program,
            &args,
            "",
        );
        assert!(untouched.is_empty(), "{untouched:?}");
        // Blank name / program mean "the default", not "nothing".
        assert!(shell_override_from_form(&default, false, " ", " ", &args, "").is_empty());

        let renamed = shell_override_from_form(&default, false, "pwsh", "", &args, r"D:\work");
        assert_eq!(renamed.name.as_deref(), Some("pwsh"));
        assert_eq!(renamed.program, None);
        assert_eq!(renamed.args, None);
        assert_eq!(renamed.directory.as_deref(), Some(r"D:\work"));
    }

    /// The long pwsh -Command script survives the trip through the form.
    #[test]
    fn default_arguments_round_trip_through_the_form() {
        let default = pwsh_default();
        let line = args_text(&default.local_args);
        assert_eq!(crate::terminal::local::split_args(&line), default.local_args);
    }

    #[test]
    fn overrides_rename_retarget_and_hide_builtin_shells_only() {
        let mut store = crate::config::fixture_store(std::env::temp_dir().join("ms-612-shells.json"), Vec::new());
        let custom = CustomShell {
            id: "abc".into(),
            name: "zsh".into(),
            program: "/usr/bin/zsh".into(),
            args: String::new(),
            directory: String::new(),
        };
        store.set_launcher_override(
            "system:pwsh",
            LauncherOverride {
                name: Some("pwsh".into()),
                program: Some(r"D:\tools\pwsh.exe".into()),
                args: Some("-NoLogo".into()),
                ..Default::default()
            },
        );
        store.set_launcher_override(
            "system:nu",
            LauncherOverride { hidden: true, ..Default::default() },
        );
        // Ids outside the built-in set are never changed or hidden here.
        store.set_launcher_override(
            "system:custom:abc",
            LauncherOverride { hidden: true, ..Default::default() },
        );
        let nu = detected_session(&DetectedShell {
            key: "nu",
            name: "Nushell",
            path: PathBuf::from("/usr/bin/nu"),
        });
        let sessions = with_overrides(&store, vec![pwsh_default(), nu, custom_session(&custom)]);
        let ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["system:pwsh", "system:custom:abc"]);
        assert_eq!(sessions[0].name, "pwsh");
        assert_eq!(sessions[0].local_program, r"D:\tools\pwsh.exe");
        assert_eq!(sessions[0].host, "pwsh");
        assert_eq!(sessions[0].local_args, ["-NoLogo"]);
    }

    #[test]
    fn wsl_profiles_and_custom_shells_are_not_builtin() {
        assert!(is_builtin_shell("system:powershell"));
        assert!(is_builtin_shell("system:wsl"));
        assert!(is_builtin_shell("system:pwsh"));
        assert!(!is_builtin_shell("system:wsl:1234"));
        assert!(!is_builtin_shell("system:custom:abc"));
        assert!(!is_builtin_shell("agent:claude"));
    }

    #[test]
    fn git_bash_is_found_under_a_git_root_not_via_path_bash() {
        let tmp = std::env::temp_dir().join(format!("ms-gitbash-{}", std::process::id()));
        let root = tmp.join("Git");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("bash.exe"), b"").unwrap();
        let found = git_bash_in(&[tmp.join("Nope"), root.join("cmd"), root.clone()]);
        assert_eq!(found, Some(root.join("bin").join("bash.exe")));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
