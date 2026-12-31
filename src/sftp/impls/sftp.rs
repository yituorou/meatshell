//! SFTP subsystem worker.
//!
//! Each terminal tab that spawns an SSH shell also spawns a *separate* SSH
//! connection for SFTP. This keeps the shell PTY completely unblocked: large
//! file transfers cannot stall readline or vim.
//!
//! The public API is a simple command channel (`SftpHandle::commands`) that
//! accepts `SftpCommand` messages. Results and status updates are pushed back
//! via the shared `UnboundedSender<SessionEvent>` that already exists for the
//! terminal tab.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

use anyhow::{anyhow, Context, Result};
use futures::stream::{FuturesUnordered, StreamExt};
use russh::client::{self, Handler};
use russh::keys::key::PrivateKeyWithHashAlg;
use russh::keys::PublicKeyOrCertificate;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::{RawSftpSession, SftpSession};
use russh_sftp::protocol::{FileAttributes, OpenFlags, StatusCode};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::config::{AuthMethod, Session};
use crate::i18n::{is_en, t};
use crate::ssh::{format_mtime, format_size, RemoteEntry, RemoteTreeNode, SessionEvent};

use super::elevation::Elevation;
use super::transfer::{
    numbered_name, DownloadConflict, DragReport, OpenWith, SftpCommand, SftpHandle, UploadConflict,
};

impl SftpHandle {
    pub fn list_dir(&self, path: String) {
        let _ = self.commands.send(SftpCommand::ListDir(path));
    }
    /// Path completion: folders in `path`, without navigating the panel.
    pub fn peek_dir(&self, path: String) {
        let _ = self.commands.send(SftpCommand::PeekDir(path));
    }
    /// Command-bar path picker: every entry in `path`, without navigating the
    /// panel (#251).
    pub fn peek_entries(&self, path: String) {
        let _ = self.commands.send(SftpCommand::PeekEntries(path));
    }
    pub fn refresh_dir(&self, path: String) {
        let _ = self.commands.send(SftpCommand::RefreshDir(path));
    }
    pub fn download(
        &self,
        remote: String,
        local_dir: String,
        conflict: DownloadConflict,
        resume: bool,
    ) {
        let _ = self.commands.send(SftpCommand::Download {
            remote,
            local_dir,
            conflict,
            resume,
        });
    }
    pub fn download_archive(&self, remote_dir: String, names: Vec<String>, local_dir: String) {
        let _ = self.commands.send(SftpCommand::DownloadArchive {
            remote_dir,
            names,
            local_dir,
        });
    }
    /// Dual-pane download: copy `remotes` directly into `local_dir`.
    pub fn download_into(
        &self,
        remotes: Vec<String>,
        local_dir: String,
        conflict: DownloadConflict,
        resume: bool,
    ) {
        let _ = self.commands.send(SftpCommand::DownloadInto {
            remotes,
            local_dir,
            conflict,
            resume,
        });
    }
    pub fn cancel_transfer(&self, id: String) {
        let _ = self.commands.send(SftpCommand::CancelTransfer(id));
    }
    pub fn upload(&self, local: PathBuf, remote_dir: String, conflict: UploadConflict) {
        let _ = self.commands.send(SftpCommand::Upload {
            local,
            remote_dir,
            cleanup_after: None,
            conflict,
        });
    }
    pub fn copy_to(
        &self,
        remotes: Vec<String>,
        target: UnboundedSender<SftpCommand>,
        target_dir: String,
    ) {
        let _ = self.commands.send(SftpCommand::CopyTo {
            remotes,
            target,
            target_dir,
        });
    }
    /// Paste remote entries back into this session's `target_dir` (#611).
    pub fn copy_within(&self, remotes: Vec<String>, target_dir: String) {
        let _ = self.commands.send(SftpCommand::CopyWithin {
            remotes,
            target_dir,
        });
    }
    /// Move remote entries into `dir` — a remote row dropped on a folder (#611).
    pub fn move_into(&self, paths: Vec<String>, dir: String) {
        let _ = self.commands.send(SftpCommand::MoveInto { paths, dir });
    }
    pub fn toggle_tree_node(&self, path: String) {
        let _ = self.commands.send(SftpCommand::ToggleTreeNode(path));
    }
    pub fn delete(&self, path: String) {
        let _ = self.commands.send(SftpCommand::Delete(path));
    }
    pub fn open_temp(&self, remote: String, edit: bool) {
        let _ = self.commands.send(SftpCommand::OpenTemp { remote, edit, with: OpenWith::Default });
    }
    /// Open / edit with a program picked for this file only, or (Windows)
    /// chosen in the system "Open with" dialog (#553).
    pub fn open_temp_with(&self, remote: String, edit: bool, with: OpenWith) {
        let _ = self.commands.send(SftpCommand::OpenTemp { remote, edit, with });
    }
    pub fn rename(&self, from: String, to: String) {
        let _ = self.commands.send(SftpCommand::Rename { from, to });
    }
    pub fn chmod(&self, path: String, mode: u32) {
        let _ = self.commands.send(SftpCommand::Chmod { path, mode });
    }
    pub fn mkdir(&self, path: String) {
        let _ = self.commands.send(SftpCommand::MkDir(path));
    }
    pub fn touch(&self, path: String) {
        let _ = self.commands.send(SftpCommand::TouchFile(path));
    }
    pub fn read_text(&self, remote: String, edit: bool) {
        let _ = self.commands.send(SftpCommand::ReadText { remote, edit });
    }
    /// Double-click on a file: edit it if it is text, else download (#493).
    pub fn open_or_download(&self, remote: String) {
        let _ = self.commands.send(SftpCommand::OpenOrDownload { remote });
    }
    pub fn write_text(&self, remote: String, content: String) {
        let _ = self
            .commands
            .send(SftpCommand::WriteText { remote, content });
    }
    pub fn close(&self) {
        let _ = self.commands.send(SftpCommand::Close);
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn chmod_attributes(mode: u32) -> FileAttributes {
    FileAttributes {
        permissions: Some(mode),
        ..FileAttributes::empty()
    }
}

/// Spawn an SFTP worker on the Tokio runtime.
///
/// The worker opens its own SSH connection to the same server, authenticates,
/// and requests the `sftp` subsystem. Events (directory listings, progress,
/// errors) are sent back via `events`, which is the same sender used by the
/// terminal's shell session.
/// Turn an SFTP-worker failure into a status-bar message.
///
/// SFTP runs on its own SSH connection, fully separate from the shell PTY, so
/// when it can't connect the terminal keeps working — we just surface why in the
/// SFTP panel. The common bastion/jump-host case is "shell is allowed but the
/// `sftp` subsystem is not", which shows up as a failed subsystem request /
/// channel / handshake (or an explicit "permission denied"). For that family we
/// give a plain-language hint instead of the raw russh error (#190).
fn friendly_sftp_error(err: &anyhow::Error) -> String {
    // SFTP privileges problems (#438) already say what to fix.
    if let Some(elevation) = err
        .chain()
        .find_map(|e| e.downcast_ref::<super::elevation::ElevationError>())
    {
        return elevation.to_string();
    }
    let chain = err
        .chain()
        .map(|e| e.to_string().to_lowercase())
        .collect::<Vec<_>>()
        .join(" | ");
    let permission_like = [
        "subsystem",      // server refused the `sftp` subsystem request
        "sftp channel",   // channel_open_session refused
        "sftp handshake", // subsystem opened but no SFTP server behind it
        "permission",
        "denied",
        "prohibited", // "administratively prohibited"
        "not allowed",
    ]
    .iter()
    .any(|k| chain.contains(k));
    if permission_like {
        // Routers such as OpenWrt ship without an SFTP server until
        // `openssh-sftp-server` is installed, which shows up as a refused
        // subsystem request; name the fix so the user is not left guessing (#645).
        t(
            "SFTP 不可用：请检查访问权限，或服务器未安装 SFTP 服务（OpenWrt 等需安装 openssh-sftp-server）",
            "SFTP unavailable — check permissions, or the server has no SFTP service installed (on OpenWrt install openssh-sftp-server)",
        )
        .to_string()
    } else {
        format!("{}: {err:#}", t("SFTP 错误", "SFTP error"))
    }
}

pub fn spawn_sftp(
    runtime: &tokio::runtime::Handle,
    session: Session,
    jump: Vec<Session>,
    events: UnboundedSender<SessionEvent>,
) -> SftpHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let self_tx = cmd_tx.clone();
    let events_err = events.clone();
    let join = runtime.spawn(crate::ssh::inherit_automation_cancellation(async move {
        if let Err(err) = run_sftp(session, jump, cmd_rx, self_tx, events).await {
            let _ = events_err.send(SessionEvent::SftpStatus(friendly_sftp_error(&err)));
        }
    }));
    SftpHandle {
        commands: cmd_tx,
        join,
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Tree state helpers
// ---------------------------------------------------------------------------

/// Recursively build the flat node list from tree state (DFS pre-order).
fn build_tree_nodes(
    path: &str,
    depth: u32,
    expanded: &std::collections::HashSet<String>,
    tree_dirs: &std::collections::HashMap<String, Vec<(String, String)>>,
    nodes: &mut Vec<RemoteTreeNode>,
) {
    let name = if path == "/" {
        "/".to_string()
    } else {
        path.rsplit('/').next().unwrap_or(path).to_string()
    };
    let children = tree_dirs.get(path);
    let has_children = children.map(|c| !c.is_empty()).unwrap_or(true);
    let is_expanded = expanded.contains(path);
    nodes.push(RemoteTreeNode {
        path: path.to_string(),
        name,
        depth,
        expanded: is_expanded,
        has_children,
    });
    if is_expanded {
        if let Some(ch) = children {
            for (_, child_path) in ch {
                build_tree_nodes(child_path, depth + 1, expanded, tree_dirs, nodes);
            }
        }
    }
}

/// Rebuild the flat tree node list from the current cache and push it to the UI.
fn emit_tree(
    tree_dirs: &std::collections::HashMap<String, Vec<(String, String)>>,
    tree_expanded: &std::collections::HashSet<String>,
    events: &UnboundedSender<SessionEvent>,
) {
    let mut nodes = Vec::new();
    build_tree_nodes("/", 0, tree_expanded, tree_dirs, &mut nodes);
    let _ = events.send(SessionEvent::SftpTreeUpdate(nodes));
}

/// Re-fetch a directory's sub-directories into the tree cache, but only if that
/// directory is already known to the tree (root or previously expanded) — so a
/// mutation under a collapsed/unknown branch doesn't graft unrelated nodes in.
/// This is how create/delete/rename keep the left tree in sync without a
/// reconnect (#189).
async fn sync_tree_dir(
    sftp: &SftpSession,
    dir: &str,
    tree_dirs: &mut std::collections::HashMap<String, Vec<(String, String)>>,
) {
    if tree_dirs.contains_key(dir) {
        let dirs = list_dirs_only_impl(sftp, dir).await.unwrap_or_default();
        tree_dirs.insert(dir.to_string(), dirs);
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

async fn run_sftp(
    session: Session,
    jump: Vec<Session>,
    mut commands: UnboundedReceiver<SftpCommand>,
    self_tx: UnboundedSender<SftpCommand>,
    events: UnboundedSender<SessionEvent>,
) -> Result<()> {
    let _ = events.send(SessionEvent::SftpStatus(
        t("SFTP 连接中...", "SFTP connecting...").into(),
    ));

    // Open a dedicated SSH connection for SFTP.
    let mut config = client::Config {
        // Match the shell connection's algorithm set so SFTP reaches the same
        // legacy servers (#172) instead of failing with "No common algorithm".
        preferred: russh::Preferred {
            kex: std::borrow::Cow::Borrowed(crate::ssh::COMPAT_KEX),
            cipher: std::borrow::Cow::Borrowed(crate::ssh::COMPAT_CIPHER),
            mac: std::borrow::Cow::Borrowed(crate::ssh::COMPAT_MAC),
            ..russh::Preferred::DEFAULT
        },
        ..<_>::default()
    };
    // Keep the idle SFTP connection alive (#160). Without a keepalive, an idle
    // SFTP connection (no file ops for a while) gets silently dropped by
    // NAT / firewall / server idle timeouts; afterwards every operation fails
    // ("folder read failed"). Uses the same setting as the terminal (#515).
    crate::ssh::apply_keepalive(&mut config);
    let config = Arc::new(config);

    let addr = format!("{}:{}", session.host, session.port);
    // Isolate external-editor files by connection and keep the server in the
    // visible local filename. Different hosts (or concurrent edit sessions)
    // can therefore open the same remote basename without sharing one temp
    // file or editor document (#318).
    let external_edit_prefix = sanitize_filename(&session.host);
    let external_edit_dir = std::env::temp_dir().join("meatshell").join(format!(
        "{}-{}-{}",
        external_edit_prefix,
        session.port,
        Uuid::new_v4()
    ));
    // Keep the jump-host connection alive for the whole SFTP session — the
    // direct-tcpip tunnel rides on it (#211). Declared here so it lives to the
    // end of the function; `_`-prefixed so it isn't flagged unused.
    let mut _jump_keepalive;
    // Tunnel through an SSH jump host (#211), the same proxy as the shell (#7),
    // or connect directly.
    let mut handle = match jump.as_slice() {
        j if !j.is_empty() => {
            let (h, jh) = crate::ssh::connect_target_via_jump(
                j,
                &session.host,
                session.port,
                config.clone(),
                sftp_handler(&session, &events),
                &events,
            )
            .await
            .with_context(|| format!("sftp connect {} via jump failed", addr))?;
            _jump_keepalive = jh;
            h
        }
        _ => {
            _jump_keepalive = Vec::new();
            crate::ssh::connect_direct_ssh(
                &session,
                config.clone(),
                sftp_handler(&session, &events),
                &events,
            )
            .await?
        }
    };

    // Resolve missing username/password (shares the shell's prompt; the UI
    // de-dupes by session id so SFTP doesn't prompt a second time) (#110).
    let (user, password) = match crate::ssh::resolve_credentials(&session, &events).await {
        Some(c) => c,
        None => return Err(anyhow!(t("已取消登录", "login cancelled"))),
    };

    // --- Authenticate (same method as the shell session) -------------------
    let authed = match session.auth {
        AuthMethod::Password => {
            let mut ok = crate::ssh::network_stage(
                &format!(
                    "SFTP password authentication at {}:{}",
                    session.host, session.port
                ),
                handle.authenticate_password(&user, password.as_str()),
            )
            .await?
            .success();
            if !ok {
                // Match the shell session's fallback: russh can hang if a second
                // auth method is attempted on the same failed handle, so reconnect
                // before trying keyboard-interactive (#86, #186).
                crate::ssh::disconnect_ssh(&handle, "authentication fallback").await;
                handle = match jump.as_slice() {
                    j if !j.is_empty() => {
                        let (h, jh) = crate::ssh::connect_target_via_jump(
                            j,
                            &session.host,
                            session.port,
                            config.clone(),
                            sftp_handler(&session, &events),
                            &events,
                        )
                        .await
                        .with_context(|| format!("sftp reconnect {} via jump failed", addr))?;
                        _jump_keepalive = jh;
                        h
                    }
                    _ => {
                        _jump_keepalive = Vec::new();
                        crate::ssh::connect_direct_ssh(
                            &session,
                            config.clone(),
                            sftp_handler(&session, &events),
                            &events,
                        )
                        .await?
                    }
                };
                ok = crate::ssh::keyboard_interactive_auth(
                    &mut handle,
                    &user,
                    password.as_str(),
                    &session.id,
                    &session.host,
                    &events,
                )
                .await
                .context("sftp keyboard-interactive auth failed")?;
            }
            ok
        }
        AuthMethod::KeyboardInteractive => crate::ssh::keyboard_interactive_auth(
            &mut handle,
            &user,
            password.as_str(),
            &session.id,
            &session.host,
            &events,
        )
        .await
        .context("sftp keyboard-interactive auth failed")?,
        AuthMethod::Key => {
            // An encrypted private key needs its passphrase; reuse the session's
            // password field for it (empty = unencrypted), exactly like the shell
            // session does — otherwise a passphrase-protected key authenticates the
            // shell but fails SFTP with "the key is encrypted" (#133).
            let pass = password.as_str();
            let keypair = crate::ssh::load_session_private_key(&session, pass)?;
            let hash = crate::ssh::rsa_hash(&handle, keypair.algorithm().is_rsa()).await;
            let key_with_hash = PrivateKeyWithHashAlg::new(Arc::new(keypair), hash);
            crate::ssh::network_stage(
                &format!(
                    "SFTP public-key authentication at {}:{}",
                    session.host, session.port
                ),
                handle.authenticate_publickey(&user, key_with_hash),
            )
            .await?
            .success()
        }
        // Its own connection, so the agent signs (and may ask) again (#528).
        AuthMethod::Agent => crate::ssh::agent_auth(&mut handle, &user, &session, &events).await?,
    };

    if !authed {
        return Err(anyhow!(t("SFTP 认证失败", "SFTP authentication failed")));
    }

    // --- Decide who SFTP works as (#438) ----------------------------------
    // Login user via the `sftp` subsystem by default; root via sudo, or a
    // custom SFTP server command, when the session asks for it.
    let elevation = Elevation::resolve(&handle, &session, password.as_str()).await?;

    // --- Open the SFTP channel ---------------------------------------------
    let stream = crate::ssh::network_stage(
        &format!("open SFTP channel at {}:{}", session.host, session.port),
        elevation.open_stream(&handle),
    )
    .await?;
    let sftp = crate::ssh::network_stage(
        &format!("SFTP handshake at {}:{}", session.host, session.port),
        SftpSession::new(stream),
    )
    .await
    .map_err(|err| {
        if elevation.is_custom() {
            tracing::warn!("sftp handshake over custom server failed: {err:#}");
            elevation.handshake_error()
        } else {
            err
        }
    })?;
    if !elevation.label().is_empty() {
        tracing::info!(
            "sftp {}:{} opened{}",
            session.host,
            session.port,
            elevation.label()
        );
    }
    // Share the session + connection so transfers can run on their own task,
    // leaving the command loop free to list/switch directories meanwhile (#116-2).
    let sftp = std::sync::Arc::new(sftp);
    let source = format!("{}\0{}\0{}\0{}", session.id, addr, user, elevation.label());
    let handle = std::sync::Arc::new(SftpLink::new(handle, elevation, source));

    // Owner/group names live for the whole SFTP connection so every listing
    // after the first can paint names without another `getent` round-trip.
    let owner_cache: SharedOwnerCache = Arc::new(Mutex::new(OwnerNameCache::default()));
    // Kick off a full passwd/group dump immediately — it overlaps the first
    // read_dir / tree walk so names are usually ready before the first paint.
    let (names_ready_tx, names_ready_rx) = tokio::sync::watch::channel(false);
    {
        let handle = handle.clone();
        let owner_cache = owner_cache.clone();
        tokio::spawn(async move {
            prefetch_all_owner_names(&handle, &owner_cache).await;
            let _ = names_ready_tx.send(true);
        });
    }

    // Per-transfer cancel flags, keyed by transfer id. A download task registers
    // its flag here; a CancelTransfer command flips it; the task removes it on
    // exit (#100 cancel download).
    let cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    // Resolve the home directory and do an initial listing.
    let home = sftp
        .canonicalize(".")
        .await
        .unwrap_or_else(|_| "/".to_string());
    let _ = events.send(SessionEvent::SftpStatus(format!(
        "{} {}...",
        t("SFTP 加载", "SFTP loading"),
        home
    )));
    match list_dir_impl(&sftp, &home).await {
        Ok(entries) => {
            // Prefer painting names with the listing: wait briefly for the
            // connect-time full getent dump that started above.
            wait_owner_prefetch(&names_ready_rx, Duration::from_secs(3)).await;
            let mut entries = entries;
            let need = owner_cache.lock().unwrap().apply(&mut entries);
            let _ = events.send(SessionEvent::SftpEntries {
                path: home.clone(),
                entries: entries.clone(),
            });
            // Defer any remaining remote name lookup so directory-tree init can
            // run first; the command loop's EnrichEntries repaints with names.
            if !need.is_complete() {
                let _ = self_tx.send(SftpCommand::EnrichEntries {
                    path: home.clone(),
                    entries,
                });
            }
            let _ = events.send(SessionEvent::SftpStatus(home.clone()));
        }
        Err(e) => {
            let _ = events.send(SessionEvent::SftpError(list_error_msg(&home, &e)));
        }
    }

    // --- Directory tree initialization -------------------------------------
    // tree_dirs: path -> [(child_name, child_full_path)] for directories only
    // tree_expanded: set of paths currently shown as expanded
    let mut tree_dirs: std::collections::HashMap<String, Vec<(String, String)>> =
        std::collections::HashMap::new();
    let mut tree_expanded: std::collections::HashSet<String> = std::collections::HashSet::new();

    // Fetch root "/" subdirs, then expand path down to home.
    let root_dirs = list_dirs_only_impl(&sftp, "/").await.unwrap_or_default();
    tree_dirs.insert("/".to_string(), root_dirs);
    tree_expanded.insert("/".to_string());

    // Walk each path segment from "/" toward home, expanding as we go.
    if home != "/" {
        let mut current = "/".to_string();
        for segment in home.trim_start_matches('/').split('/') {
            if segment.is_empty() {
                continue;
            }
            let child = format!("{}/{}", current.trim_end_matches('/'), segment);
            // Only expand if this child appeared in the parent listing.
            let found = tree_dirs
                .get(&current)
                .map(|c| c.iter().any(|(_, p)| p == &child))
                .unwrap_or(false);
            if !found {
                break;
            }
            let dirs = list_dirs_only_impl(&sftp, &child).await.unwrap_or_default();
            tree_dirs.insert(child.clone(), dirs);
            tree_expanded.insert(child.clone());
            current = child;
        }
    }
    {
        let mut nodes = Vec::new();
        build_tree_nodes("/", 0, &tree_expanded, &tree_dirs, &mut nodes);
        let _ = events.send(SessionEvent::SftpTreeUpdate(nodes));
    }

    // Own every transfer task. Dropping/aborting the worker cancels transfers
    // too, rather than leaving detached writes alive after an MCP cancellation.
    let mut transfers = tokio::task::JoinSet::new();

    // --- Command loop -------------------------------------------------------
    loop {
        let cmd = tokio::select! {
            command = commands.recv() => match command { Some(command) => command, None => break },
            _ = transfers.join_next(), if !transfers.is_empty() => continue,
        };
        match cmd {
            SftpCommand::Close => break,

            SftpCommand::EnrichEntries { path, entries } => {
                let (entries, _) = enrich_entries_with_owners(&handle, &owner_cache, entries).await;
                // Repaint when any name is available — the deferred home listing
                // already painted with numbers/placeholders.
                if entries.iter().any(|entry| entry.owner.is_some() || entry.group.is_some()) {
                    let _ = events.send(SessionEvent::SftpEntries { path, entries });
                }
            }

            SftpCommand::ListDir(path) => {
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("加载", "Loading"),
                    path
                )));
                match list_dir_impl(&sftp, &path).await {
                    Ok(entries) => {
                        publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, path.clone(), entries)
                            .await;
                        let _ = events.send(SessionEvent::SftpStatus(path));
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpError(list_error_msg(&path, &e)));
                    }
                }
            }

            // Path completion: folder names only. No navigation, status line or
            // tree round-trip — the panel must stay exactly where it is.
            SftpCommand::PeekDir(path) => {
                let names = match list_dir_impl(&sftp, &path).await {
                    Ok(entries) => entries
                        .into_iter()
                        .filter(|entry| entry.is_dir)
                        .map(|entry| entry.name)
                        .collect(),
                    Err(_) => Vec::new(),
                };
                let _ = events.send(SessionEvent::SftpDirPeek { path, names });
            }

            // Command-bar path picker (#251): the whole folder, sorted the way
            // the picker shows it — folders first, then by name.
            SftpCommand::PeekEntries(path) => {
                let mut entries = match list_dir_impl(&sftp, &path).await {
                    Ok(entries) => entries,
                    Err(_) => Vec::new(),
                };
                entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
                let _ = events.send(SessionEvent::SftpPickerEntries { path, entries });
            }

            SftpCommand::RefreshDir(path) => {
                // File panel — same as ListDir.
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("加载", "Loading"),
                    path
                )));
                match list_dir_impl(&sftp, &path).await {
                    Ok(entries) => {
                        publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, path.clone(), entries)
                            .await;
                        let _ = events.send(SessionEvent::SftpStatus(path.clone()));
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpError(list_error_msg(&path, &e)));
                    }
                }
                // Tree — re-fetch every currently-expanded directory so deleted /
                // created folders sync without a reconnect (#189). Stale entries
                // whose parent no longer lists them are simply never walked by
                // build_tree_nodes, so they drop out on the rebuild.
                let expanded: Vec<String> = tree_expanded.iter().cloned().collect();
                for dir in expanded {
                    let dirs = list_dirs_only_impl(&sftp, &dir).await.unwrap_or_default();
                    tree_dirs.insert(dir, dirs);
                }
                emit_tree(&tree_dirs, &tree_expanded, &events);
            }

            SftpCommand::ToggleTreeNode(path) => {
                if tree_expanded.contains(&path) {
                    // Collapse this node and all descendants.
                    let prefix = format!("{}/", path.trim_end_matches('/'));
                    tree_expanded.retain(|p| p != &path && !p.starts_with(&prefix));
                } else {
                    // Expand: fetch children if not yet cached.
                    if !tree_dirs.contains_key(&path) {
                        let dirs = list_dirs_only_impl(&sftp, &path).await.unwrap_or_default();
                        tree_dirs.insert(path.clone(), dirs);
                    }
                    tree_expanded.insert(path.clone());
                }
                let mut nodes = Vec::new();
                build_tree_nodes("/", 0, &tree_expanded, &tree_dirs, &mut nodes);
                let _ = events.send(SessionEvent::SftpTreeUpdate(nodes));
            }

            SftpCommand::Download {
                remote,
                local_dir,
                conflict,
                resume,
            } => {
                // Run on its own task so the command loop stays free to list /
                // switch directories during the transfer (#116-2).
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                // Register a cancel flag up-front under the file id, so a
                // CancelTransfer arriving mid-download can flip it (#100).
                let file_id = Uuid::new_v4().to_string();
                let cancel = Arc::new(AtomicBool::new(false));
                cancels
                    .lock()
                    .unwrap()
                    .insert(file_id.clone(), cancel.clone());
                let cancels_done = cancels.clone();
                transfers.spawn(async move {
                    // A directory target → recursively mirror the whole tree (#50).
                    let is_dir = sftp
                        .metadata(&remote)
                        .await
                        .ok()
                        .map(|m| (m.permissions.unwrap_or(0) & 0o170_000) == 0o040_000)
                        .unwrap_or(false);
                    if is_dir {
                        let dirname = base_name(&remote);
                        // #100.3: an empty folder downloads nothing — just say so
                        // rather than silently creating an empty local directory.
                        let empty = list_dir_impl(&sftp, &remote)
                            .await
                            .map(|e| e.is_empty())
                            .unwrap_or(false);
                        if empty {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {}",
                                t("空文件夹", "Empty folder"),
                                dirname
                            )));
                            return;
                        }
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{} {}/...",
                            t("下载文件夹", "Downloading folder"),
                            dirname
                        )));
                        match download_dir(
                            &sftp,
                            &handle,
                            &remote,
                            &local_dir,
                            &events,
                            &cancels_done,
                            resume,
                        )
                        .await
                        {
                            Ok(outcome) => {
                                let _ = events.send(SessionEvent::SftpStatus(
                                    batch_status_text(&outcome, &dirname, false),
                                ));
                            }
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("下载失败", "Download failed")
                                )));
                            }
                        }
                    } else {
                        // Sanitize the server-supplied name before it touches the local
                        // filesystem (#26): a malicious server could otherwise craft a
                        // name with traversal, shell-special chars or a Windows reserved
                        // device name to write outside the chosen dir or hit a device.
                        let filename = sanitize_filename(&base_name(&remote));
                        let requested = download_target_path(&remote, &local_dir);
                        let local_path = match conflict {
                            DownloadConflict::Replace => requested,
                            DownloadConflict::KeepBoth => available_download_path(&requested),
                        };
                        let local_path_text = local_path.to_string_lossy().to_string();
                        let id = file_id.clone();
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{} {}...",
                            t("下载", "Downloading"),
                            filename
                        )));
                        match download_impl(
                            &handle,
                            &remote,
                            &local_path_text,
                            &filename,
                            &id,
                            &events,
                            &cancel,
                            false,
                            resume,
                        )
                        .await
                        {
                            Ok(true) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}",
                                    t("下载完成", "Downloaded"),
                                    filename
                                )));
                            }
                            Ok(false) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}",
                                    t("已取消", "Cancelled"),
                                    filename
                                )));
                            }
                            Err(e) => {
                                emit_transfer(
                                    &events,
                                    &id,
                                    &filename,
                                    false,
                                    0,
                                    0,
                                    2,
                                    &e.to_string(),
                                );
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("下载失败", "Download failed")
                                )));
                            }
                        }
                    }
                    // Let a dual-pane local browser refresh if it shows this dir.
                    let _ = events.send(SessionEvent::LocalFilesChanged {
                        path: local_dir.clone(),
                    });
                    cancels_done.lock().unwrap().remove(&file_id);
                });
            }

            SftpCommand::DownloadInto {
                remotes,
                local_dir,
                conflict,
                resume,
            } => {
                // Dual-pane "← 下载": pre-enumerate every selected entry (folders
                // expand into per-file jobs), reveal the whole queue in the
                // transfer panel, then run the jobs concurrently through the
                // shared batch scheduler (no remote tar — the user expects plain
                // files, not an archive).
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                let cancels_done = cancels.clone();
                transfers.spawn(async move {
                    let mut jobs = Vec::new();
                    // Entries whose metadata/listing failed before a job existed.
                    let mut enumerate_failed = 0usize;
                    for remote in &remotes {
                        let is_dir = sftp
                            .metadata(remote)
                            .await
                            .ok()
                            .map(|m| (m.permissions.unwrap_or(0) & 0o170_000) == 0o040_000)
                            .unwrap_or(false);
                        if is_dir {
                            let root_name = sanitize_filename(&base_name(remote));
                            let root_local =
                                format!("{}/{}", local_dir.trim_end_matches('/'), root_name);
                            if let Err(e) =
                                collect_download_jobs(&sftp, remote, &root_local, &mut jobs).await
                            {
                                enumerate_failed += 1;
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("下载失败", "Download failed")
                                )));
                            }
                        } else {
                            // The server controls the name, so sanitize it before
                            // it becomes a local path (#26). Resolve KeepBoth
                            // names during enumeration so concurrent jobs can't
                            // race for the same `(n)` filename.
                            let filename = sanitize_filename(&base_name(remote));
                            let requested = download_target_path(remote, &local_dir);
                            let local_path = match conflict {
                                DownloadConflict::Replace => requested,
                                DownloadConflict::KeepBoth => {
                                    available_download_path(&requested)
                                }
                            };
                            jobs.push(TransferJob {
                                id: Uuid::new_v4().to_string(),
                                display_name: filename,
                                cancel: Arc::new(AtomicBool::new(false)),
                                source: TransferSource::Download {
                                    remote: remote.clone(),
                                    local: local_path.to_string_lossy().into_owned(),
                                },
                            });
                        }
                    }
                    let single_name = if remotes.len() == 1 {
                        sanitize_filename(&base_name(&remotes[0]))
                    } else {
                        String::new()
                    };
                    let mut outcome = run_transfer_batch(
                        jobs,
                        &cancels_done,
                        &events,
                        &handle,
                        BatchKind::Download { resume },
                    )
                    .await;
                    outcome.failed += enumerate_failed;
                    if outcome.total() > 0 {
                        let _ = events.send(SessionEvent::SftpStatus(batch_status_text(
                            &outcome,
                            &single_name,
                            false,
                        )));
                    }
                    // Let the local pane pick up the new files.
                    let _ = events.send(SessionEvent::LocalFilesChanged {
                        path: local_dir.clone(),
                    });
                });
            }

            SftpCommand::DownloadArchive {
                remote_dir,
                names,
                local_dir,
            } => {
                // #100: multi-select download. Instead of N concurrent transfers
                // (which raced and dropped files), tar everything into ONE archive
                // on the remote, pull that single file, then delete the temp.
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                // Register a cancel flag up-front so CancelTransfer can flip it (#100).
                let id = Uuid::new_v4().to_string();
                let cancel = Arc::new(AtomicBool::new(false));
                cancels.lock().unwrap().insert(id.clone(), cancel.clone());
                let cancels_done = cancels.clone();
                transfers.spawn(async move {
                    let n = names.len();
                    let tmp = format!("/tmp/meatshell-{}.tar", Uuid::new_v4());
                    // Name the archive after the first item's stem, per the user:
                    // 11.txt → "11等文件.tar". Sanitize since names come from the server.
                    let first = names.first().map(|s| s.as_str()).unwrap_or("download");
                    let stem = first
                        .rsplit_once('.')
                        .map(|(a, _)| a)
                        .filter(|a| !a.is_empty())
                        .unwrap_or(first);
                    let arc_name =
                        sanitize_filename(&format!("{}{}.tar", stem, t("等文件", "-and-more")));
                    let local_path = format!("{}/{}", local_dir.trim_end_matches('/'), arc_name);
                    let _ = events.send(SessionEvent::SftpStatus(format!(
                        "{} {} {}...",
                        t("打包下载", "Archiving"),
                        n,
                        t("项", "items")
                    )));
                    // Show a "preparing" row in the transfer panel right away so a
                    // big selection isn't a silent wait while tar runs (#100). The
                    // download then reuses this same id, so the row turns into the
                    // live progress bar once bytes start flowing.
                    emit_transfer(&events, &id, &arc_name, false, 0, 0, 3, "");
                    // Plain tar (no gzip): the user prefers speed over a smaller file.
                    // Server-supplied names are untrusted → quote every argument.
                    // Preserve symlinks instead of dereferencing them. Following a
                    // server-controlled link could archive files outside the selected
                    // directory tree (for example, a link into /etc).
                    let mut cmd =
                        format!("tar -cf {} -C {}", sh_quote(&tmp), sh_quote(&remote_dir));
                    for nm in &names {
                        cmd.push(' ');
                        cmd.push_str(&sh_quote(nm));
                    }
                    let _ = &sftp; // listing session kept alive; transfer uses `handle`
                    let res: Result<bool> = async {
                        let st = handle
                            .elevation
                            .exec_shell(&handle.handle, &cmd)
                            .await
                            .context("tar on remote")?;
                        if st != 0 {
                            return Err(anyhow!(t("远端 tar 打包失败", "remote tar failed")));
                        }
                        download_impl(&handle, &tmp, &local_path, &arc_name, &id, &events, &cancel, false, false)
                            .await
                    }
                    .await;
                    // Best-effort cleanup of the remote temp tar — success, failure
                    // or cancel all reach here, so no junk is left on the server (#100).
                    let _ = handle
                        .elevation
                        .exec_shell(&handle.handle, &format!("rm -f {}", sh_quote(&tmp)))
                        .await;
                    match res {
                        Ok(true) => {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {}",
                                t("下载完成", "Downloaded"),
                                arc_name
                            )));
                        }
                        Ok(false) => {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {}",
                                t("已取消", "Cancelled"),
                                arc_name
                            )));
                        }
                        Err(e) => {
                            emit_transfer(&events, &id, &arc_name, false, 0, 0, 2, &e.to_string());
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {e}",
                                t("下载失败", "Download failed")
                            )));
                        }
                    }
                    // The archive landed in `local_dir`; refresh a local pane
                    // showing that folder (dual-pane view).
                    let _ = events.send(SessionEvent::LocalFilesChanged {
                        path: local_dir.clone(),
                    });
                    cancels_done.lock().unwrap().remove(&id);
                });
            }

            SftpCommand::CancelTransfer(id) => {
                if let Some(flag) = cancels.lock().unwrap().get(&id) {
                    flag.store(true, Ordering::Relaxed);
                }
            }

            SftpCommand::Upload {
                local,
                remote_dir,
                cleanup_after,
                conflict,
            } => {
                // Run on its own task so the command loop stays free to list /
                // switch directories during the transfer (#116-2).
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                let owner_cache = owner_cache.clone();
                let names_ready_rx = names_ready_rx.clone();
                // Register a cancel flag up-front under the file id so a
                // CancelTransfer arriving mid-upload can flip it (#100).
                let up_id = Uuid::new_v4().to_string();
                let cancel = Arc::new(AtomicBool::new(false));
                cancels
                    .lock()
                    .unwrap()
                    .insert(up_id.clone(), cancel.clone());
                let cancels_done = cancels.clone();
                transfers.spawn(async move {
                    // A directory source → recursively upload the whole tree (#50).
                    let is_dir = tokio::fs::metadata(&local)
                        .await
                        .map(|m| m.is_dir())
                        .unwrap_or(false);
                    if is_dir {
                        let dirname = match local_file_name_utf8(&local) {
                            Ok(name) => name,
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("上传失败", "Upload failed")
                                )));
                                if let Some(path) = cleanup_after.as_deref() {
                                    cleanup_import_path(path).await;
                                }
                                cancels_done.lock().unwrap().remove(&up_id);
                                return;
                            }
                        };
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{} {}/...",
                            t("上传文件夹", "Uploading folder"),
                            dirname
                        )));
                        // "Keep both" uploads under a free folder name instead of
                        // merging into the existing one.
                        let remote_name = match conflict {
                            UploadConflict::Replace => dirname.clone(),
                            UploadConflict::KeepBoth => {
                                available_remote_name(&sftp, &remote_dir, &dirname).await
                            }
                        };
                        let target = format!(
                            "{}/{}",
                            remote_dir.trim_end_matches('/'),
                            remote_name
                        );
                        let existed = sftp.metadata(&target).await.is_ok();
                        let res = upload_dir(
                            &handle,
                            &sftp,
                            &local,
                            &remote_dir,
                            &remote_name,
                            &events,
                            &cancels_done,
                        )
                        .await;
                        if let Ok(entries) = list_dir_impl(&sftp, &remote_dir).await {
                            publish_dir_entries(
                                &handle,
                                &owner_cache,
                                &names_ready_rx,
                                &events,
                                remote_dir.clone(),
                                entries,
                            )
                            .await;
                        }
                        match res {
                            Ok(outcome) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}{}",
                                    batch_status_text(&outcome, &remote_name, true),
                                    if existed {
                                        t("（已覆盖）", " (overwritten)")
                                    } else {
                                        ""
                                    }
                                )));
                            }
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("上传失败", "Upload failed")
                                )));
                            }
                        }
                    } else {
                        let filename = match local_file_name_utf8(&local) {
                            Ok(name) => name,
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("上传失败", "Upload failed")
                                )));
                                if let Some(path) = cleanup_after.as_deref() {
                                    cleanup_import_path(path).await;
                                }
                                cancels_done.lock().unwrap().remove(&up_id);
                                return;
                            }
                        };
                        // "Keep both" uploads under a free name instead of
                        // overwriting the existing file.
                        let remote_name = match conflict {
                            UploadConflict::Replace => filename.clone(),
                            UploadConflict::KeepBoth => {
                                available_remote_name(&sftp, &remote_dir, &filename).await
                            }
                        };
                        let remote_path =
                            format!("{}/{}", remote_dir.trim_end_matches('/'), remote_name);
                        let existed = sftp.metadata(&remote_path).await.is_ok();
                        let id = up_id.clone();
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{} {}...",
                            t("上传", "Uploading"),
                            remote_name
                        )));
                        match upload_pipelined(
                            &handle,
                            &local,
                            &remote_path,
                            &remote_name,
                            &id,
                            &events,
                            &cancel,
                            false,
                        )
                        .await
                        {
                            Ok(true) => {
                                if let Ok(entries) = list_dir_impl(&sftp, &remote_dir).await {
                                    publish_dir_entries(
                                        &handle,
                                        &owner_cache,
                                        &names_ready_rx,
                                        &events,
                                        remote_dir.clone(),
                                        entries,
                                    )
                                    .await;
                                }
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}{}",
                                    t("上传完成", "Uploaded"),
                                    remote_name,
                                    if existed {
                                        t("（已覆盖）", " (overwritten)")
                                    } else {
                                        ""
                                    }
                                )));
                            }
                            Ok(false) => {
                                // Refresh the listing so the removed partial file disappears.
                                if let Ok(entries) = list_dir_impl(&sftp, &remote_dir).await {
                                    publish_dir_entries(
                                        &handle,
                                        &owner_cache,
                                        &names_ready_rx,
                                        &events,
                                        remote_dir.clone(),
                                        entries,
                                    )
                                    .await;
                                }
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}",
                                    t("已取消", "Cancelled"),
                                    filename
                                )));
                            }
                            Err(e) => {
                                emit_transfer(
                                    &events,
                                    &id,
                                    &filename,
                                    true,
                                    0,
                                    0,
                                    2,
                                    &e.to_string(),
                                );
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("上传失败", "Upload failed")
                                )));
                            }
                        }
                    }
                    if let Some(path) = cleanup_after.as_deref() {
                        cleanup_import_path(path).await;
                    }
                    cancels_done.lock().unwrap().remove(&up_id);
                });
            }

            SftpCommand::UploadEdited { local, remote } => {
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                let owner_cache = owner_cache.clone();
                let names_ready_rx = names_ready_rx.clone();
                transfers.spawn(async move {
                    let filename = base_name(&remote);
                    let remote_dir = parent_dir(&remote);
                    let id = Uuid::new_v4().to_string();
                    let no_cancel = Arc::new(AtomicBool::new(false));
                    let result = upload_pipelined(
                        &handle, &local, &remote, &filename, &id, &events, &no_cancel, false,
                    )
                    .await;
                    match result {
                        Ok(true) => {
                            if let Ok(entries) = list_dir_impl(&sftp, &remote_dir).await {
                                publish_dir_entries(
                                    &handle,
                                    &owner_cache,
                                    &names_ready_rx,
                                    &events,
                                    remote_dir,
                                    entries,
                                )
                                .await;
                            }
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {}",
                                t("已上传修改", "Re-uploaded changes"),
                                filename
                            )));
                        }
                        Ok(false) => {}
                        Err(e) => {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {e}",
                                t("上传修改失败", "Failed to re-upload changes")
                            )));
                        }
                    }
                });
            }

            SftpCommand::CopyTo {
                remotes,
                target,
                target_dir,
            } => {
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                let cancels_done = cancels.clone();
                transfers.spawn(async move {
                    let label = format!("{} {}", remotes.len(), t("项", "items"));
                    let _ = events.send(SessionEvent::SftpStatus(format!(
                        "{} {}...",
                        t("复制到其他会话", "Copying to another session"),
                        label
                    )));
                    for remote in remotes {
                        match stage_remote_for_copy(
                            &sftp,
                            &handle,
                            &remote,
                            &events,
                            &cancels_done,
                        )
                        .await
                        {
                            Ok((local, cleanup_root)) => {
                                let _ = target.send(SftpCommand::Upload {
                                    local,
                                    remote_dir: target_dir.clone(),
                                    cleanup_after: Some(cleanup_root),
                                    // Copying between sessions replaces by design:
                                    // the user picked "copy here", not "ask me".
                                    conflict: UploadConflict::Replace,
                                });
                            }
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("复制失败", "Copy failed")
                                )));
                            }
                        }
                    }
                });
            }

            SftpCommand::CopyWithin {
                remotes,
                target_dir,
            } => {
                // Paste of remote entries into the same session (#611). Shares
                // CopyTo's staging so folders travel as folders; KeepBoth makes a
                // paste next to the original a duplicate instead of an overwrite.
                let sftp = sftp.clone();
                let handle = handle.clone();
                let events = events.clone();
                let cancels_done = cancels.clone();
                let commands = self_tx.clone();
                transfers.spawn(async move {
                    let _ = events.send(SessionEvent::SftpStatus(format!(
                        "{} {} {}...",
                        t("复制", "Copying"),
                        remotes.len(),
                        t("项", "items")
                    )));
                    for remote in remotes {
                        match stage_remote_for_copy(
                            &sftp,
                            &handle,
                            &remote,
                            &events,
                            &cancels_done,
                        )
                        .await
                        {
                            Ok((local, cleanup_root)) => {
                                let _ = commands.send(SftpCommand::Upload {
                                    local,
                                    remote_dir: target_dir.clone(),
                                    cleanup_after: Some(cleanup_root),
                                    conflict: UploadConflict::KeepBoth,
                                });
                            }
                            Err(e) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {e}",
                                    t("复制失败", "Copy failed")
                                )));
                            }
                        }
                    }
                });
            }

            SftpCommand::MoveInto { paths, dir } => {
                // A remote row dropped on a folder (#611). `rename` is the move
                // primitive; a name already taken at the destination is refused
                // instead of overwritten, because SFTP servers disagree on
                // whether `rename` may clobber (OpenSSH fails, others replace).
                let dir = {
                    let trimmed = dir.trim_end_matches('/');
                    if trimmed.is_empty() {
                        "/".to_string()
                    } else {
                        trimmed.to_string()
                    }
                };
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {} {}...",
                    t("移动", "Moving"),
                    paths.len(),
                    t("项", "items")
                )));
                let mut moved = 0usize;
                let mut failed: Vec<String> = Vec::new();
                let mut refresh: Option<String> = None;
                for path in &paths {
                    let Some(dest) = move_destination(path, &dir) else {
                        // Already there, or dropped on itself / its own child.
                        continue;
                    };
                    let name = base_name(path);
                    if sftp.metadata(&dest).await.is_ok() {
                        failed.push(format!("{name} ({})", t("目标已存在", "already exists")));
                        continue;
                    }
                    match sftp.rename(path, &dest).await {
                        Ok(_) => {
                            moved += 1;
                            refresh.get_or_insert_with(|| parent_dir(path));
                            // Same tree hygiene as delete (#189): a moved folder
                            // takes its cached descendants along, so they are
                            // dropped here and re-listed under the new parent.
                            let prefix = format!("{}/", path.trim_end_matches('/'));
                            tree_dirs.retain(|p, _| p != path && !p.starts_with(&prefix));
                            tree_expanded.retain(|p| p != path && !p.starts_with(&prefix));
                        }
                        Err(e) => failed.push(format!("{name} ({e})")),
                    }
                }
                if moved > 0 {
                    let mut parents: Vec<String> = paths.iter().map(|p| parent_dir(p)).collect();
                    parents.push(dir.clone());
                    parents.sort();
                    parents.dedup();
                    for p in &parents {
                        sync_tree_dir(&sftp, p, &mut tree_dirs).await;
                    }
                    emit_tree(&tree_dirs, &tree_expanded, &events);
                }
                if let Some(refresh) = refresh {
                    if let Ok(entries) = list_dir_impl(&sftp, &refresh).await {
                        publish_dir_entries(
                            &handle,
                            &owner_cache,
                            &names_ready_rx,
                            &events,
                            refresh,
                            entries,
                        )
                        .await;
                    }
                }
                let done = format!("{} {} {}", t("已移动", "Moved"), moved, t("项", "items"));
                let _ = events.send(SessionEvent::SftpStatus(if failed.is_empty() {
                    done
                } else {
                    format!("{done}: {}", failed.join("; "))
                }));
            }

            SftpCommand::Delete(path) => {
                let filename = base_name(&path);
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("删除", "Deleting"),
                    filename
                )));
                // Directories are removed recursively (a plain remove_dir only
                // works on an empty dir, so an uploaded folder couldn't be
                // deleted); files via remove_file.
                let is_dir = sftp
                    .metadata(&path)
                    .await
                    .ok()
                    .map(|m| (m.permissions.unwrap_or(0) & 0o170_000) == 0o040_000)
                    .unwrap_or(false);
                let res: Result<()> = if is_dir {
                    remove_dir_recursive(&sftp, &path).await
                } else {
                    sftp.remove_file(&path)
                        .await
                        .map(|_| ())
                        .map_err(|e| anyhow::anyhow!("{e}"))
                };
                match res {
                    Ok(_) => {
                        let parent = parent_dir(&path);
                        if let Ok(entries) = list_dir_impl(&sftp, &parent).await {
                            publish_dir_entries(
                                &handle,
                                &owner_cache,
                                &names_ready_rx,
                                &events,
                                parent.clone(),
                                entries,
                            )
                            .await;
                        }
                        // Keep the left directory tree in sync (#189): drop the
                        // deleted folder and any cached descendants, then re-list
                        // the parent's sub-dirs so the deleted node disappears
                        // without needing a reconnect.
                        let prefix = format!("{}/", path.trim_end_matches('/'));
                        tree_dirs.retain(|p, _| p != &path && !p.starts_with(&prefix));
                        tree_expanded.retain(|p| p != &path && !p.starts_with(&prefix));
                        sync_tree_dir(&sftp, &parent, &mut tree_dirs).await;
                        emit_tree(&tree_dirs, &tree_expanded, &events);
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {}",
                            t("已删除", "Deleted"),
                            filename
                        )));
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e}",
                            t("删除失败", "Delete failed")
                        )));
                    }
                }
            }

            SftpCommand::Rename { from, to } => {
                let refresh = parent_dir(&from);
                match sftp.rename(&from, &to).await {
                    Ok(_) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {}",
                            t("已重命名", "Renamed"),
                            base_name(&to)
                        )));
                        // Sync the left tree (#189): drop the old name + cached
                        // descendants, then re-list both the source and the
                        // destination parent (rename can also move across dirs).
                        let prefix = format!("{}/", from.trim_end_matches('/'));
                        tree_dirs.retain(|p, _| p != &from && !p.starts_with(&prefix));
                        tree_expanded.retain(|p| p != &from && !p.starts_with(&prefix));
                        sync_tree_dir(&sftp, &refresh, &mut tree_dirs).await;
                        let to_parent = parent_dir(&to);
                        if to_parent != refresh {
                            sync_tree_dir(&sftp, &to_parent, &mut tree_dirs).await;
                        }
                        emit_tree(&tree_dirs, &tree_expanded, &events);
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e}",
                            t("重命名失败", "Rename failed")
                        )));
                    }
                }
                if let Ok(entries) = list_dir_impl(&sftp, &refresh).await {
                    publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, refresh, entries).await;
                }
            }

            SftpCommand::Chmod { path, mode } => {
                let refresh = parent_dir(&path);
                let attrs = chmod_attributes(mode);
                match sftp.set_metadata(&path, attrs).await {
                    Ok(_) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {} → {:o}",
                            t("已修改权限", "Permissions changed"),
                            base_name(&path),
                            mode
                        )));
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e}",
                            t("修改权限失败", "chmod failed")
                        )));
                    }
                }
                if let Ok(entries) = list_dir_impl(&sftp, &refresh).await {
                    publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, refresh, entries).await;
                }
            }

            SftpCommand::MkDir(path) => {
                let refresh = parent_dir(&path);
                match sftp.create_dir(&path).await {
                    Ok(_) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {}",
                            t("已新建文件夹", "Folder created"),
                            base_name(&path)
                        )));
                        // Show the new folder in the left tree too (#189).
                        sync_tree_dir(&sftp, &refresh, &mut tree_dirs).await;
                        emit_tree(&tree_dirs, &tree_expanded, &events);
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e}",
                            t("新建文件夹失败", "Create folder failed")
                        )));
                    }
                }
                if let Ok(entries) = list_dir_impl(&sftp, &refresh).await {
                    publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, refresh, entries).await;
                }
            }

            SftpCommand::TouchFile(path) => {
                let refresh = parent_dir(&path);
                // create() truncates if the file exists, so refuse to clobber.
                let exists = sftp.metadata(&path).await.is_ok();
                if exists {
                    let _ = events.send(SessionEvent::SftpStatus(format!(
                        "{}: {}",
                        t("文件已存在", "File already exists"),
                        base_name(&path)
                    )));
                } else {
                    match sftp.create(&path).await {
                        Ok(_) => {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {}",
                                t("已新建文件", "File created"),
                                base_name(&path)
                            )));
                        }
                        Err(e) => {
                            let _ = events.send(SessionEvent::SftpStatus(format!(
                                "{}: {e}",
                                t("新建文件失败", "Create file failed")
                            )));
                        }
                    }
                }
                if let Ok(entries) = list_dir_impl(&sftp, &refresh).await {
                    publish_dir_entries(&handle, &owner_cache, &names_ready_rx, &events, refresh, entries).await;
                }
            }

            SftpCommand::OpenTemp { remote, edit, with } => {
                // Sanitize the remote-controlled name before it becomes a local
                // file path that we later hand to the OS "open" call.
                let filename = sanitize_filename(&base_name(&remote));
                let tmp_dir = external_edit_dir.clone();
                let _ = tokio::fs::create_dir_all(&tmp_dir).await;
                let local = tmp_dir.join(external_edit_local_name(
                    &external_edit_prefix,
                    &filename,
                    &Uuid::new_v4().to_string(),
                ));
                let local_str = local.to_string_lossy().to_string();
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("打开", "Opening"),
                    filename
                )));
                let xid = Uuid::new_v4().to_string();
                let no_cancel = Arc::new(AtomicBool::new(false));
                match download_impl(
                    &handle, &remote, &local_str, &filename, &xid, &events, &no_cancel, false, false,
                )
                .await
                {
                    Ok(_) => {
                        // A program picked in the menu wins; otherwise viewing
                        // uses the OS default app and editing the editor chosen
                        // in Settings › SFTP when set (#553).
                        let launched = match &with {
                            OpenWith::Program(program) => launch_editor(program, "", &local_str)
                                .map(|_| true)
                                .map_err(|error| format!("{program}: {error}")),
                            OpenWith::Choose => choose_and_open(local_str.clone()).await,
                            OpenWith::Default if edit => edit_with_editor(&local_str).map(|_| true),
                            OpenWith::Default => {
                                open_with_os(&local_str);
                                Ok(true)
                            }
                        };
                        match launched {
                            // Cancelled in the "Open with" dialog: nothing opened.
                            Ok(false) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}",
                                    t("已取消打开", "Open cancelled"),
                                    filename
                                )));
                                let _ = tokio::fs::remove_file(&local_str).await;
                            }
                            Ok(true) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {}",
                                    if edit {
                                        t("已打开编辑", "Opened for editing")
                                    } else {
                                        t("已打开", "Opened")
                                    },
                                    filename
                                )));
                                if edit {
                                    spawn_edit_watcher(self_tx.clone(), local_str, remote.clone());
                                }
                            }
                            Err(error) => {
                                let _ = events.send(SessionEvent::SftpStatus(format!(
                                    "{}: {error}",
                                    if with != OpenWith::Default {
                                        t("无法启动所选程序", "Couldn't start the chosen program")
                                    } else {
                                        t(
                                            "无法启动外部编辑器（请在 设置 › SFTP 中检查）",
                                            "Couldn't start the external editor (check Settings › SFTP)",
                                        )
                                    }
                                )));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e}",
                            t("打开失败", "Open failed")
                        )));
                    }
                }
            }
            SftpCommand::ReadText { remote, edit } => {
                let name = base_name(&remote);
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("打开", "Opening"),
                    name
                )));
                let (content, error) = match read_text_guarded(&sftp, &remote).await {
                    Ok(text) => (text, String::new()),
                    Err(msg) => (String::new(), msg),
                };
                let _ = events.send(SessionEvent::SftpFileText {
                    path: remote,
                    name,
                    content,
                    edit,
                    error,
                });
            }
            SftpCommand::OpenOrDownload { remote } => {
                let name = base_name(&remote);
                let _ = events.send(SessionEvent::SftpStatus(format!(
                    "{} {}...",
                    t("打开", "Opening"),
                    name
                )));
                // Same checks as "Edit": anything the built-in editor would
                // refuse (binary, not UTF-8, too large, unreadable) is
                // downloaded instead, without an error message.
                match read_text_guarded(&sftp, &remote).await {
                    Ok(content) => {
                        let _ = events.send(SessionEvent::SftpFileText {
                            path: remote,
                            name,
                            content,
                            edit: true,
                            error: String::new(),
                        });
                    }
                    Err(reason) => {
                        tracing::debug!("double-click {remote}: not opened as text ({reason})");
                        let _ = events.send(SessionEvent::SftpDownloadInstead { path: remote });
                    }
                }
            }
            SftpCommand::WriteText { remote, content } => {
                let name = base_name(&remote);
                match write_text_file(&sftp, &remote, &content).await {
                    Ok(_) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {}",
                            t("已保存", "Saved"),
                            name
                        )));
                    }
                    Err(e) => {
                        let _ = events.send(SessionEvent::SftpStatus(format!(
                            "{}: {e:#}",
                            t("保存失败", "Save failed")
                        )));
                    }
                }
            }
            // Clipboard image / file paste into the terminal (#605). Own task,
            // so a large file never stalls the panel.
            SftpCommand::PutPaste { name, bytes, reply } => {
                let sftp = sftp.clone();
                let home = home.clone();
                transfers.spawn(async move {
                    let result = put_paste(&sftp, &home, &name, &bytes)
                        .await
                        .map_err(|e| format!("{e:#}"));
                    let _ = reply.send(result);
                });
            }
            // Drag-out to the OS file manager (#504). Both run on their own
            // task so the panel keeps listing while Explorer copies.
            SftpCommand::WalkForExport { roots, reply } => {
                let sftp = sftp.clone();
                transfers.spawn(async move {
                    let result = walk_for_export(&sftp, &roots)
                        .await
                        .map_err(|e| format!("{e:#}"));
                    let _ = reply.send(result);
                });
            }
            SftpCommand::StreamFile { remote, chunks, progress } => {
                // One Transfers row per drag; its Cancel button flips this flag.
                cancels
                    .lock()
                    .unwrap()
                    .entry(progress.id.clone())
                    .or_insert_with(|| progress.cancel.clone());
                progress.emit_progress(&events, true);
                let handle = handle.clone();
                let events = events.clone();
                transfers.spawn(async move {
                    if let Err(e) =
                        stream_file_impl(&handle, &remote, &chunks, &progress, &events).await
                    {
                        let message = format!("{e:#}");
                        if !progress.cancel.load(Ordering::Relaxed) {
                            progress.fail(format!("{}: {message}", base_name(&remote)));
                        }
                        let _ = chunks.send(Err(message)).await;
                    }
                });
            }
            SftpCommand::FinishDragTransfer(progress) => {
                cancels.lock().unwrap().remove(&progress.id);
                progress.emit_final(&events);
            }
        }
    }

    transfers.abort_all();
    while transfers.join_next().await.is_some() {}
    crate::ssh::disconnect_ssh(&handle, "bye").await;
    Ok(())
}

/// Upper bounds for one drag-out (#504), so dropping `/` by accident cannot
/// make the walk run (and the UI wait) forever.
const MAX_EXPORT_ENTRIES: usize = 50_000;
const MAX_EXPORT_DEPTH: usize = 64;

/// Stat the dragged `roots` and walk folders depth-first, returning every
/// folder before its contents. Relative paths start at each root's own name.
async fn walk_for_export(
    sftp: &SftpSession,
    roots: &[String],
) -> Result<Vec<super::transfer::ExportEntry>> {
    use super::transfer::ExportEntry;
    let is_dir = |perms: Option<u32>| (perms.unwrap_or(0) & 0o170_000) == 0o040_000;
    let mut out = Vec::new();
    for root in roots {
        let meta = sftp
            .metadata(root)
            .await
            .with_context(|| format!("stat {root}"))?;
        let name = base_name(root);
        let root_is_dir = is_dir(meta.permissions);
        out.push(ExportEntry {
            remote: root.clone(),
            relative: name.clone(),
            is_dir: root_is_dir,
            size: if root_is_dir { 0 } else { meta.size.unwrap_or(0) },
            mtime: meta.mtime.unwrap_or(0) as u64,
        });
        if !root_is_dir {
            continue;
        }
        let mut stack = vec![(root.clone(), name, 1usize)];
        while let Some((dir, rel, depth)) = stack.pop() {
            if depth > MAX_EXPORT_DEPTH {
                anyhow::bail!("{dir}: {}", t("目录层级过深", "folder nesting is too deep"));
            }
            let mut children = list_dir_impl(sftp, &dir)
                .await
                .with_context(|| format!("list {dir}"))?;
            // Stable, readable order in Explorer's progress dialog.
            children.sort_by(|a, b| a.name.cmp(&b.name));
            for child in children {
                if out.len() >= MAX_EXPORT_ENTRIES {
                    anyhow::bail!(
                        "{} ({MAX_EXPORT_ENTRIES}+)",
                        t("文件数量过多", "too many files")
                    );
                }
                let child_rel = format!("{rel}/{}", child.name);
                out.push(ExportEntry {
                    remote: child.full_path.clone(),
                    relative: child_rel.clone(),
                    is_dir: child.is_dir,
                    size: if child.is_dir { 0 } else { child.size },
                    mtime: child.modified as u64,
                });
                if child.is_dir {
                    stack.push((child.full_path, child_rel, depth + 1));
                }
            }
        }
    }
    Ok(out)
}

/// Transfer state codes understood by the Transfers panel.
const TRANSFER_ACTIVE: u8 = 0;
const TRANSFER_DONE: u8 = 1;
const TRANSFER_FAILED: u8 = 2;
const TRANSFER_CANCELLED: u8 = 4;

impl super::transfer::DragTransfer {
    /// Bytes to show as an in-progress row, or `None` when nothing should be
    /// emitted (finished already, or throttled to one update per 150 ms).
    #[cfg(test)]
    pub(crate) fn progress_update(&self, force: bool) -> Option<u64> {
        let mut report = self.report.lock().unwrap();
        self.progress_update_locked(&mut report, force)
    }

    fn progress_update_locked(&self, report: &mut DragReport, force: bool) -> Option<u64> {
        if report.finished {
            return None;
        }
        let now = Instant::now();
        if !force
            && report
                .last_emit
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(150))
        {
            return None;
        }
        report.last_emit = Some(now);
        report.started = true;
        Some(self.done.load(Ordering::Relaxed))
    }

    /// The row's final `(state, bytes, message)`, once. `None` if the drag
    /// never transferred anything (no row was created) or already finished.
    #[cfg(test)]
    pub(crate) fn final_update(&self) -> Option<(u8, u64, String)> {
        let mut report = self.report.lock().unwrap();
        self.final_update_locked(&mut report)
    }

    fn final_update_locked(&self, report: &mut DragReport) -> Option<(u8, u64, String)> {
        if report.finished {
            return None;
        }
        report.finished = true;
        if !report.started {
            return None;
        }
        let done = self.done.load(Ordering::Relaxed);
        Some(if let Some(error) = &report.error {
            (TRANSFER_FAILED, done, error.clone())
        } else if self.cancel.load(Ordering::Relaxed) || self.interrupted.load(Ordering::Relaxed) {
            (TRANSFER_CANCELLED, done, String::new())
        } else {
            (TRANSFER_DONE, self.total.max(done), String::new())
        })
    }

    /// Remember the first failure; it decides the final row.
    pub(crate) fn fail(&self, message: String) {
        let mut report = self.report.lock().unwrap();
        if report.error.is_none() {
            report.error = Some(message);
        }
    }

    fn emit_progress(&self, events: &UnboundedSender<SessionEvent>, force: bool) {
        // Keep snapshots and synchronous sends ordered across concurrent files.
        let mut report = self.report.lock().unwrap();
        if let Some(done) = self.progress_update_locked(&mut report, force) {
            emit_transfer(events, &self.id, &self.name, false, done, self.total, TRANSFER_ACTIVE, "");
        }
    }

    fn emit_final(&self, events: &UnboundedSender<SessionEvent>) {
        let mut report = self.report.lock().unwrap();
        if let Some((state, done, message)) = self.final_update_locked(&mut report) {
            emit_transfer(events, &self.id, &self.name, false, done, self.total, state, &message);
        }
    }
}

/// Stream `remote` into `chunks` in file order over a dedicated SFTP
/// channel, keeping up to ~1 MB of READ requests in flight like
/// `download_impl`. Delivered bytes count toward the drag's Transfers row.
/// Stops when the receiver goes away (Explorer cancelled) or the row's
/// Cancel button is pressed.
async fn stream_file_impl(
    handle: &SftpLink,
    remote: &str,
    chunks: &tokio::sync::mpsc::Sender<std::result::Result<Vec<u8>, String>>,
    progress: &super::transfer::DragTransfer,
    events: &UnboundedSender<SessionEvent>,
) -> Result<()> {
    use futures::stream::FuturesOrdered;

    const CHUNK: usize = 32 * 1024;
    const MAX_INFLIGHT: usize = 32;

    // Drag-out files share the per-connection channel budget too (#554). The
    // drag has one Transfers row for all its files, so queueing stays silent.
    let Some(_slot) = wait_for_slot(&handle.transfer_slots, &progress.cancel, || {}, || {}).await
    else {
        return Err(anyhow!("{}", t("已取消", "Cancelled")));
    };
    let stream = handle
        .elevation
        .open_stream(&handle.handle)
        .await
        .context("open sftp channel")?;
    let raw = Arc::new(RawSftpSession::new(stream));
    raw.init().await.context("sftp handshake")?;
    let total = raw
        .stat(remote)
        .await
        .ok()
        .and_then(|a| a.attrs.size)
        .unwrap_or(0);
    let fhandle = raw
        .open(remote, OpenFlags::READ, FileAttributes::default())
        .await
        .with_context(|| format!("open remote {remote}"))?
        .handle;

    // Fixed-size reads in order. When the size is unknown (or the file grew),
    // keep reading past `total` until a short/empty read signals EOF.
    let mut next_off = 0u64;
    let mut eof = false;
    let mut inflight = FuturesOrdered::new();
    loop {
        while !eof && inflight.len() < MAX_INFLIGHT && (total == 0 || next_off < total) {
            let off = next_off;
            let want = if total == 0 {
                CHUNK
            } else {
                ((total - off) as usize).min(CHUNK)
            };
            next_off += want as u64;
            let raw = raw.clone();
            let h = fhandle.clone();
            inflight.push_back(async move {
                let mut data = Vec::with_capacity(want);
                let mut o = off;
                let end = off + want as u64;
                while o < end {
                    match raw.read(h.clone(), o, (end - o) as u32).await {
                        Ok(d) if d.data.is_empty() => break,
                        Ok(d) => {
                            o += d.data.len() as u64;
                            data.extend_from_slice(&d.data);
                        }
                        Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                        Err(e) => return Err(anyhow!("read remote: {e}")),
                    }
                }
                Ok::<(Vec<u8>, bool), anyhow::Error>((data, (o - off) < want as u64))
            });
            // Unknown size: one request at a time is enough to find EOF.
            if total == 0 {
                break;
            }
        }
        if progress.cancel.load(Ordering::Relaxed) {
            let _ = raw.close(fhandle).await;
            anyhow::bail!("{}", t("已取消", "Cancelled"));
        }
        let Some(result) = inflight.next().await else { break };
        let (data, short) = result?;
        let n = data.len() as u64;
        if !data.is_empty() {
            if chunks.send(Ok(data)).await.is_err() {
                // Receiver dropped: Explorer cancelled or skipped this file.
                progress.interrupted.store(true, Ordering::Relaxed);
                break;
            }
            progress.done.fetch_add(n, Ordering::Relaxed);
            progress.emit_progress(events, false);
        }
        if short {
            eof = true;
            if inflight.is_empty() {
                break;
            }
        }
    }
    let _ = raw.close(fhandle).await;
    Ok(())
}

const MAX_BUILTIN_EDITOR_BYTES: usize = 512 * 1024;
const MAX_BUILTIN_EDITOR_LINES: usize = 10_000;
const MAX_BUILTIN_EDITOR_LINE_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum EditorTextRejection {
    TooLarge,
    TooManyLines,
    LineTooLong,
    Binary,
    InvalidUtf8,
}

/// Control characters other than tab / LF / CR (and DEL): the file is binary.
fn has_control_bytes(bytes: &[u8]) -> bool {
    bytes.iter().any(|&byte| {
        (byte < 0x20 && byte != b'\t' && byte != b'\n' && byte != b'\r') || byte == 0x7f
    })
}

fn validate_editor_text(bytes: Vec<u8>) -> std::result::Result<String, EditorTextRejection> {
    if bytes.len() > MAX_BUILTIN_EDITOR_BYTES {
        return Err(EditorTextRejection::TooLarge);
    }
    if has_control_bytes(&bytes) {
        return Err(EditorTextRejection::Binary);
    }

    let text = String::from_utf8(bytes).map_err(|_| EditorTextRejection::InvalidUtf8)?;
    let mut line_count = 1usize;
    let mut line_bytes = 0usize;
    for byte in text.bytes() {
        if byte == b'\n' {
            line_count += 1;
            line_bytes = 0;
            if line_count > MAX_BUILTIN_EDITOR_LINES {
                return Err(EditorTextRejection::TooManyLines);
            }
        } else {
            line_bytes += 1;
            if line_bytes > MAX_BUILTIN_EDITOR_LINE_BYTES {
                return Err(EditorTextRejection::LineTooLong);
            }
        }
    }
    Ok(text)
}

fn editor_rejection_message(rejection: EditorTextRejection) -> String {
    match rejection {
        EditorTextRejection::TooLarge => t(
            "文件过大,无法在内置编辑器中打开(上限 512 KB),请使用外部打开/编辑或下载",
            "Too large for the built-in editor (512 KB limit); open/edit externally or download it instead",
        ),
        EditorTextRejection::TooManyLines => t(
            "文本过大(超过 10,000 行),无法在内置编辑器中打开,请使用外部打开/编辑或下载",
            "Text too large (over 10,000 lines) for the built-in editor; open/edit externally or download it instead",
        ),
        EditorTextRejection::LineTooLong => t(
            "文件包含过长的单行,无法在内置编辑器中安全打开,请使用外部打开/编辑或下载",
            "Contains a line too long for the built-in editor; open/edit externally or download it instead",
        ),
        EditorTextRejection::Binary => t(
            "包含控制字符(疑似二进制),无法以文本打开,请下载查看",
            "Contains control characters (likely binary); download it instead",
        ),
        EditorTextRejection::InvalidUtf8 => {
            t("非 UTF-8 文本,无法打开", "Not UTF-8 text; cannot open")
        }
    }
    .into()
}

/// Read a remote file as UTF-8 text for the built-in editor, rejecting content
/// that would make Slint eagerly lay out an unsafe amount of text (#70, #331).
/// Returns the text on success or a human-readable error message on failure.
async fn read_text_guarded(
    sftp: &SftpSession,
    remote: &str,
) -> std::result::Result<String, String> {
    use tokio::io::AsyncReadExt;
    let size = sftp
        .metadata(remote)
        .await
        .ok()
        .and_then(|m| m.size)
        .unwrap_or(0);
    if size > MAX_BUILTIN_EDITOR_BYTES as u64 {
        return Err(editor_rejection_message(EditorTextRejection::TooLarge));
    }
    let f = sftp
        .open(remote)
        .await
        .map_err(|e| format!("{}: {e}", t("打开失败", "Open failed")))?;
    // Metadata may be missing or stale. Read at most one byte past the limit so
    // an untrusted remote file can never make this path allocate without bound.
    let mut bytes = Vec::with_capacity((size as usize).min(MAX_BUILTIN_EDITOR_BYTES));
    let mut reader = f.take(MAX_BUILTIN_EDITOR_BYTES as u64 + 1);
    let mut chunk = [0u8; 8192];
    let mut lines = 1usize;
    loop {
        let count = reader.read(&mut chunk).await
            .map_err(|e| format!("{}: {e}", t("读取失败", "Read failed")))?;
        if count == 0 {
            break;
        }
        // Binary files usually show it in the first chunk: stop reading
        // instead of pulling up to 512 KB first (matters for #493, where every
        // double-clicked file is tried as text before it is downloaded).
        if has_control_bytes(&chunk[..count]) {
            return Err(editor_rejection_message(EditorTextRejection::Binary));
        }
        lines += chunk[..count].iter().filter(|&&byte| byte == b'\n').count();
        if lines > MAX_BUILTIN_EDITOR_LINES {
            return Err(editor_rejection_message(EditorTextRejection::TooManyLines));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    validate_editor_text(bytes).map_err(editor_rejection_message)
}

/// Remote folder for pasted clipboard content (#605), under the home so it
/// stays private: screenshots can hold anything, and /tmp is shared.
pub(crate) fn paste_dir(home: &str) -> String {
    format!("{}/.cache/meatshell/paste", home.trim_end_matches('/'))
}

/// Pastes older than this are removed when the next one arrives.
const PASTE_KEEP_SECS: u64 = 7 * 24 * 60 * 60;

/// Write one pasted file into the paste folder (0700) as `name` (0600) and
/// return its absolute path.
async fn put_paste(sftp: &SftpSession, home: &str, name: &str, bytes: &[u8]) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        anyhow::bail!("invalid paste name {name}");
    }
    let dir = paste_dir(home);
    let home = home.trim_end_matches('/');
    for folder in [format!("{home}/.cache"), format!("{home}/.cache/meatshell"), dir.clone()] {
        // Already existing is the normal case; a real failure shows up below.
        let _ = sftp.create_dir(&folder).await;
    }
    let _ = sftp.set_metadata(&dir, chmod_attributes(0o700)).await;
    prune_old_pastes(sftp, &dir).await;

    let path = format!("{dir}/{name}");
    let mut file = sftp
        .create(&path)
        .await
        .with_context(|| format!("create {path}"))?;
    // Owner-only before any content lands in it.
    let _ = sftp.set_metadata(&path, chmod_attributes(0o600)).await;
    file.write_all(bytes).await.context("write pasted file")?;
    file.flush().await.context("flush pasted file")?;
    let _ = file.shutdown().await;
    Ok(path)
}

/// Remove pastes past `PASTE_KEEP_SECS`; only files this feature names.
async fn prune_old_pastes(sftp: &SftpSession, dir: &str) {
    let Ok(entries) = sftp.read_dir(dir).await else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for entry in entries {
        let name = entry.file_name();
        if !name.starts_with("paste-") {
            continue;
        }
        let modified = entry.metadata().mtime.unwrap_or(0) as u64;
        if modified > 0 && now.saturating_sub(modified) > PASTE_KEEP_SECS {
            let _ = sftp.remove_file(format!("{dir}/{name}")).await;
        }
    }
}

/// Overwrite a remote file with the given text (CREATE | WRITE | TRUNCATE).
async fn write_text_file(sftp: &SftpSession, remote: &str, content: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut f = sftp
        .create(remote)
        .await
        .with_context(|| format!("create remote {remote}"))?;
    f.write_all(content.as_bytes())
        .await
        .context("write remote file")?;
    f.flush().await.context("flush remote file")?;
    let _ = f.shutdown().await;
    Ok(())
}

/// File name component of a path.  Handles both remote (`/`) and local Windows
/// (`\`) separators, so uploading `C:\…\frp.tar.gz` yields `frp.tar.gz` rather
/// than the whole path (which previously became the remote file name).
fn base_name(path: &str) -> String {
    let sep = |c: char| c == '/' || c == '\\';
    path.trim_end_matches(sep)
        .rsplit(sep)
        .next()
        .unwrap_or(path)
        .to_string()
}

fn local_file_name_utf8(path: &Path) -> Result<String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .ok_or_else(|| anyhow!("local file name is not valid UTF-8: {}", path.display()))
}

/// Single-quote a string for safe interpolation into a remote `/bin/sh`
/// command. Remote names come from the *server's* listing and are therefore
/// untrusted — without quoting, a crafted name like `; rm -rf ~` would run.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

async fn exec_remote_output(
    handle: &client::Handle<SftpClientHandler>,
    cmd: &str,
) -> Result<(u32, String)> {
    let mut ch = handle
        .channel_open_session()
        .await
        .context("open owner lookup channel")?;
    ch.exec(true, cmd.as_bytes())
        .await
        .context("execute owner lookup")?;
    let mut output = Vec::new();
    let mut status = 0u32;
    while let Some(msg) = ch.wait().await {
        match msg {
            russh::ChannelMsg::Data { data }
            | russh::ChannelMsg::ExtendedData { data, .. } => output.extend_from_slice(&data),
            russh::ChannelMsg::ExitStatus { exit_status } => status = exit_status,
            russh::ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok((status, String::from_utf8_lossy(&output).into_owned()))
}

/// Parent directory of a remote path ("/a/b" → "/a", "/a" → "/").
fn parent_dir(path: &str) -> String {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(i) => p[..i].to_string(),
    }
}

/// Where moving `path` into the folder `dir` puts it (#611). `None` when the
/// entry already lives in that folder, or when `dir` is the entry itself or
/// inside it — dropping a folder on its own child is not a move.
fn move_destination(path: &str, dir: &str) -> Option<String> {
    let dir = dir.trim_end_matches('/');
    let dir = if dir.is_empty() { "/" } else { dir };
    let path = path.trim_end_matches('/');
    let name = base_name(path);
    if parent_dir(path) == dir || path == dir {
        return None;
    }
    if let Some(rest) = dir.strip_prefix(path) {
        if rest.starts_with('/') {
            return None;
        }
    }
    Some(if dir == "/" {
        format!("/{name}")
    } else {
        format!("{dir}/{name}")
    })
}

/// Open a local file with the OS default application.
///
/// Security: we must NOT route the path through a shell.  The previous
/// `cmd /C start "" <path>` let cmd.exe re-parse the path, so a remote file name
/// containing shell metacharacters (`&` `|` `>` `<` `^` …) — e.g. `foo&calc.exe`
/// — could inject and run arbitrary commands when the user opened it.  We call
/// `ShellExecuteW` directly instead: it treats the path as one opaque string, so
/// no shell parsing happens.  (`xdg-open` on Unix already takes a single argv
/// argument and never invokes a shell.)
#[cfg(windows)]
pub(crate) fn open_with_os(path: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    let to_wide = |s: &str| -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let op = to_wide("open");
    let file = to_wide(path);
    unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        );
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn open_with_os(path: &str) {
    let _ = std::process::Command::new("open").arg(path).spawn();
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub(crate) fn open_with_os(path: &str) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// External editor chosen in Settings › SFTP (#553): program + argument line.
/// Empty program = edit with the OS default app, as before.
static EXTERNAL_EDITOR: std::sync::RwLock<(String, String)> =
    std::sync::RwLock::new((String::new(), String::new()));

/// Set by the config store on load and whenever the setting changes.
pub(crate) fn set_external_editor(program: &str, args: &str) {
    if let Ok(mut editor) = EXTERNAL_EDITOR.write() {
        *editor = (program.to_string(), args.to_string());
    }
}

/// The argv for opening `file` in `program`: the argument line split like a
/// command line, with `{file}` replaced by the path; without `{file}` the path
/// is appended as the last argument.
fn editor_argv(args: &str, file: &str) -> Vec<String> {
    let mut argv = crate::terminal::args::split_args(args);
    let mut placed = false;
    for arg in &mut argv {
        if arg.contains("{file}") {
            *arg = arg.replace("{file}", file);
            placed = true;
        }
    }
    if !placed {
        argv.push(file.to_string());
    }
    argv
}

/// Start `program` on `file` directly — never through a shell, so a remote
/// file name can't inject commands. On macOS an `.app` bundle is started
/// with `open -a`.
pub(crate) fn launch_editor(program: &str, args: &str, file: &str) -> std::io::Result<()> {
    let argv = editor_argv(args, file);
    #[cfg(target_os = "macos")]
    if program.trim_end_matches('/').ends_with(".app") {
        let mut command = std::process::Command::new("open");
        command.arg("-a").arg(program).arg(file);
        let extra: Vec<_> = argv.iter().filter(|a| a.as_str() != file).collect();
        if !extra.is_empty() {
            command.arg("--args").args(extra);
        }
        return command.spawn().map(|_| ());
    }
    std::process::Command::new(program).args(&argv).spawn().map(|_| ())
}

/// Open a downloaded copy for editing: in the editor chosen in Settings, else
/// with the OS default app. A configured editor that fails to start is an
/// error — never a fallback to the file association, which on Windows *runs*
/// `.js` / `.vbs` files instead of opening them (#553).
fn edit_with_editor(path: &str) -> Result<(), String> {
    let (program, args) = EXTERNAL_EDITOR
        .read()
        .map(|editor| editor.clone())
        .unwrap_or_default();
    if program.trim().is_empty() {
        open_with_os(path);
        return Ok(());
    }
    launch_editor(program.trim(), &args, path).map_err(|error| format!("{program}: {error}"))
}

/// "Choose program…" on Windows (#553): ask with the system "Open with"
/// dialog for `path`. It lists the apps registered for the file's extension
/// (and "look for another app"), then opens the file in the one picked.
/// `Ok(false)` = the user cancelled.
async fn choose_and_open(path: String) -> Result<bool, String> {
    #[cfg(windows)]
    {
        // Shell dialogs need a single-threaded COM apartment; a thread of its
        // own also keeps the modal dialog from blocking this SFTP worker.
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(open_with_dialog(&path));
        });
        rx.await.map_err(|_| "the Open with dialog stopped unexpectedly".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("the system Open with dialog is only available on Windows".to_string())
    }
}

#[cfg(windows)]
fn open_with_dialog(path: &str) -> Result<bool, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct OpenAsInfo {
        file: *const u16,
        class: *const u16,
        flags: u32,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHOpenWithDialog(hwnd_parent: isize, info: *const OpenAsInfo) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut core::ffi::c_void, co_init: u32) -> i32;
        fn CoUninitialize();
    }
    // Open the file in the chosen app; never offer "always use this app", so
    // picking an editor here doesn't change the system file association.
    const OAIF_EXEC: u32 = 0x4;
    const OAIF_HIDE_REGISTRATION: u32 = 0x20;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const HRESULT_ERROR_CANCELLED: i32 = 0x8007_04C7_u32 as i32;
    let file: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let info = OpenAsInfo {
        file: file.as_ptr(),
        class: std::ptr::null(),
        flags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    // SAFETY: `info` and `file` outlive the (modal, synchronous) call, and
    // every successful CoInitializeEx is balanced by CoUninitialize.
    unsafe {
        let init = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        let result = SHOpenWithDialog(0, &info);
        if init >= 0 {
            CoUninitialize();
        }
        match result {
            0 => Ok(true),
            HRESULT_ERROR_CANCELLED => Ok(false),
            other => Err(format!("Open with dialog failed (0x{:08X})", other as u32)),
        }
    }
}

#[cfg(test)]
mod transfer_slot_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[tokio::test]
    async fn a_free_slot_is_taken_without_queueing() {
        let slots = Arc::new(tokio::sync::Semaphore::new(MAX_PARALLEL_TRANSFERS));
        let queued = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let mut held = Vec::new();
        for _ in 0..MAX_PARALLEL_TRANSFERS {
            let permit = wait_for_slot(&slots, &cancel, || { queued.fetch_add(1, Ordering::SeqCst); }, || {}).await;
            held.push(permit.expect("a free slot"));
        }
        assert_eq!(queued.load(Ordering::SeqCst), 0);
        assert_eq!(slots.available_permits(), 0);
    }

    #[tokio::test]
    async fn extra_transfers_wait_their_turn_instead_of_failing() {
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let busy = slots.clone().try_acquire_owned().unwrap();
        let queued = Arc::new(AtomicUsize::new(0));
        let waiter = {
            let (slots, queued) = (slots.clone(), queued.clone());
            tokio::spawn(async move {
                let cancel = AtomicBool::new(false);
                wait_for_slot(&slots, &cancel, || { queued.fetch_add(1, Ordering::SeqCst); }, || {})
                    .await
                    .is_some()
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(queued.load(Ordering::SeqCst), 1, "shown as Queued");
        assert!(!waiter.is_finished(), "still waiting while the slot is busy");
        drop(busy);
        assert!(waiter.await.unwrap(), "starts once a slot frees up");
    }

    #[tokio::test]
    async fn a_queued_transfer_can_be_cancelled() {
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let _busy = slots.clone().try_acquire_owned().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicUsize::new(0));
        let waiter = {
            let (slots, cancel, cancelled) = (slots.clone(), cancel.clone(), cancelled.clone());
            tokio::spawn(async move {
                wait_for_slot(&slots, &cancel, || {}, || { cancelled.fetch_add(1, Ordering::SeqCst); })
                    .await
                    .is_none()
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.store(true, Ordering::SeqCst);
        assert!(waiter.await.unwrap(), "gave up the place in the queue");
        assert_eq!(cancelled.load(Ordering::SeqCst), 1);
        assert_eq!(slots.available_permits(), 0, "the running transfer keeps its slot");
    }
}

#[cfg(test)]
mod transfer_batch_tests {
    use super::*;
    use tokio::sync::mpsc;

    fn upload_job(id: &str) -> TransferJob {
        TransferJob {
            id: id.to_string(),
            display_name: format!("{id}.txt"),
            cancel: Arc::new(AtomicBool::new(false)),
            source: TransferSource::Upload {
                local: PathBuf::from(format!("{id}.txt")),
                remote: format!("/remote/{id}.txt"),
            },
        }
    }

    fn transfer_states(rx: &mut mpsc::UnboundedReceiver<SessionEvent>) -> Vec<u8> {
        let mut states = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let SessionEvent::SftpTransfer { state, .. } = event {
                states.push(state);
            }
        }
        states
    }

    #[tokio::test]
    async fn registration_reveals_the_whole_queue_and_tally_isolates_failures() {
        let cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let jobs = vec![
            upload_job("ok1"),
            upload_job("bad"),
            upload_job("stop"),
            upload_job("ok2"),
        ];

        // Up-front registration: every job is cancellable and has a Queued row
        // before any per-file transfer runs.
        register_queued_jobs(&jobs, &cancels, &tx, true);
        assert_eq!(cancels.lock().unwrap().len(), 4);
        let queued: Vec<_> = transfer_states(&mut rx);
        assert_eq!(queued, vec![3, 3, 3, 3]);

        // Results fold in independently; a failure never aborts the rest.
        let mut outcome = BatchOutcome::default();
        tally_job_result(&mut outcome, &jobs[0], Ok(true), &tx, true);
        tally_job_result(
            &mut outcome,
            &jobs[1],
            Err(anyhow!("disk on fire")),
            &tx,
            true,
        );
        tally_job_result(&mut outcome, &jobs[2], Ok(false), &tx, true);
        tally_job_result(&mut outcome, &jobs[3], Ok(true), &tx, true);
        assert_eq!(
            outcome,
            BatchOutcome {
                ok: 2,
                failed: 1,
                cancelled: 1
            }
        );
        let states = transfer_states(&mut rx);
        assert_eq!(states.iter().filter(|s| **s == 2).count(), 1, "failure gets a failed row");
        assert!(!states.iter().any(|s| *s == 1), "success rows belong to the pipelined impl");

        // End-of-job cleanup leaves the registry empty.
        for job in &jobs {
            cancels.lock().unwrap().remove(&job.id);
        }
        assert!(cancels.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_empty_batch_registers_nothing() {
        let cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        register_queued_jobs(&[], &cancels, &tx, true);
        assert!(cancels.lock().unwrap().is_empty());
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn upload_enumeration_lists_relative_paths_and_all_dirs() {
        let root = std::env::temp_dir().join(format!("meatshell-upload-enum-{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("sub/inner")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("a.txt"), b"a").unwrap();
        std::fs::write(root.join("sub/b.txt"), b"b").unwrap();
        std::fs::write(root.join("sub/inner/c.txt"), b"c").unwrap();

        let plan = enumerate_upload_jobs(&root, "/remote/root").await.unwrap();

        let mut displays: Vec<_> = plan.jobs.iter().map(|j| j.display_name.clone()).collect();
        displays.sort();
        assert_eq!(
            displays,
            vec![
                "a.txt".to_string(),
                "sub/b.txt".to_string(),
                "sub/inner/c.txt".to_string()
            ]
        );
        for expected in [
            "/remote/root",
            "/remote/root/sub",
            "/remote/root/sub/inner",
            "/remote/root/empty",
        ] {
            assert!(
                plan.remote_dirs.contains(&expected.to_string()),
                "missing mirrored dir {expected}"
            );
        }
        for job in &plan.jobs {
            match &job.source {
                TransferSource::Upload { local, remote } => {
                    assert!(local.is_file());
                    assert!(remote.starts_with("/remote/root/"));
                }
                other => panic!("upload enumeration only yields upload jobs, got {other:?}"),
            }
        }

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn upload_enumeration_skips_symlinks() {
        let root =
            std::env::temp_dir().join(format!("meatshell-upload-symlink-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("real.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("real.txt"), root.join("link.txt")).unwrap();

        let plan = enumerate_upload_jobs(&root, "/remote/root").await.unwrap();

        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.jobs[0].display_name, "real.txt");

        std::fs::remove_dir_all(&root).unwrap();
    }

    fn remote_entry(name: &str, full_path: &str, is_dir: bool) -> RemoteEntry {
        RemoteEntry {
            name: name.to_string(),
            full_path: full_path.to_string(),
            is_dir,
            size: if is_dir { 0 } else { 1 },
            modified: 0,
            mode: 0,
            permissions_mode: 0,
            uid: None,
            gid: None,
            owner: None,
            group: None,
            file_type: if is_dir { "directory" } else { "file" }.to_string(),
        }
    }

    #[test]
    fn download_listing_expands_into_jobs_and_child_dirs() {
        let entries = vec![
            remote_entry("a.txt", "/r/a.txt", false),
            remote_entry("sub", "/r/sub", true),
        ];

        let mut jobs = Vec::new();
        let children = expand_download_listing(&entries, "/local/r", "", &mut jobs);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].display_name, "a.txt");
        match &jobs[0].source {
            TransferSource::Download { remote, local } => {
                assert_eq!(remote, "/r/a.txt");
                assert_eq!(local, "/local/r/a.txt");
            }
            other => panic!("expected download job, got {other:?}"),
        }
        assert_eq!(
            children,
            vec![(
                "/r/sub".to_string(),
                "/local/r/sub".to_string(),
                "sub".to_string()
            )]
        );

        // A non-empty prefix is prepended to display names and child prefixes.
        let mut nested = Vec::new();
        let nested_children =
            expand_download_listing(&entries, "/local/r/sub", "sub", &mut nested);
        assert_eq!(nested[0].display_name, "sub/a.txt");
        assert_eq!(nested_children[0].2, "sub/sub");
    }

    #[test]
    fn batch_status_text_covers_every_outcome_shape() {
        let name = "dir";
        assert_eq!(
            batch_status_text(
                &BatchOutcome {
                    ok: 3,
                    failed: 0,
                    cancelled: 0
                },
                name,
                true
            ),
            format!("{}: {name}（3 {}）", t("上传完成", "Uploaded"), t("项", "items"))
        );
        assert_eq!(
            batch_status_text(
                &BatchOutcome {
                    ok: 1,
                    failed: 0,
                    cancelled: 0
                },
                "one.txt",
                false
            ),
            format!("{}: one.txt", t("下载完成", "Downloaded"))
        );
        let mixed = batch_status_text(
            &BatchOutcome {
                ok: 2,
                failed: 1,
                cancelled: 1,
            },
            name,
            true,
        );
        assert!(mixed.contains(&format!("1/4 {}", t("项", "items"))));
        assert!(mixed.contains(t("已取消", "Cancelled")));
    }
}

#[cfg(test)]
mod external_editor_tests {
    use super::editor_argv;

    #[test]
    fn the_file_is_appended_unless_placed_with_a_placeholder() {
        assert_eq!(editor_argv("", "C:/t/a.js"), ["C:/t/a.js"]);
        assert_eq!(editor_argv("-n --wait", "a.js"), ["-n", "--wait", "a.js"]);
        assert_eq!(editor_argv("-multiInst \"{file}\" -n1", "a b.js"), ["-multiInst", "a b.js", "-n1"]);
        assert_eq!(editor_argv("--goto={file}:1", "a.js"), ["--goto=a.js:1"]);
    }

    #[test]
    fn a_missing_editor_is_an_error_not_a_fallback() {
        let missing = std::env::temp_dir().join("meatshell-no-such-editor-553.exe");
        let result = super::launch_editor(missing.to_str().unwrap(), "", "a.js");
        assert!(result.is_err());
    }

    #[test]
    fn an_existing_editor_is_started_with_the_file() {
        // A harmless stand-in editor that exits at once.
        #[cfg(windows)]
        let (program, args) = ("cmd.exe", "/c exit 0 {file}");
        #[cfg(not(windows))]
        let (program, args) = ("true", "");
        assert!(super::launch_editor(program, args, "a.js").is_ok());
    }

    #[test]
    fn a_file_name_stays_one_argument() {
        // Spaces and shell characters in a (sanitised) name never split it.
        let argv = editor_argv("-r", "my file & more.js");
        assert_eq!(argv, ["-r", "my file & more.js"]);
    }
}

/// Make a remote-supplied file name safe to use as a *local* file name (for
/// both downloads and temp files): drops path separators (defence-in-depth
/// against traversal), replaces characters invalid on Windows or special to
/// shells with `_`, trims surrounding whitespace and Windows' trailing dots,
/// and neutralises reserved device names (CON, NUL, COM1…).  Normal names
/// (letters, digits, `.`, `-`, `_`, Unicode) pass through; Unix dotfiles keep
/// their leading dot.  Falls back to `file` when nothing usable remains.
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' | '&' | '^' | '%' | '!' | '`'
            | '$' | '\'' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    // Drop leading whitespace and trailing dots/spaces (Windows strips the
    // latter silently). A leading dot is preserved so `.bashrc` survives.
    let trimmed = cleaned.trim_start_matches(' ').trim_end_matches([' ', '.']);
    if trimmed.is_empty() {
        return "file".to_string();
    }
    // Windows reserved device names are reserved case-insensitively and even
    // with an extension ("CON.txt" still opens the console). A download named
    // after one could read/write a device instead of a file, so prefix `_`.
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    let reserved = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn external_edit_local_name(host: &str, filename: &str, unique: &str) -> String {
    format!(
        "{}_{}_{}",
        sanitize_filename(host),
        sanitize_filename(unique),
        sanitize_filename(filename)
    )
}

pub(crate) fn download_target_path(remote: &str, local_dir: &str) -> PathBuf {
    Path::new(local_dir).join(sanitize_filename(&base_name(remote)))
}

pub(crate) fn available_download_path(requested: &Path) -> PathBuf {
    if !requested.exists() {
        return requested.to_path_buf();
    }
    let parent = requested.parent().unwrap_or_else(|| Path::new(""));
    let stem = requested
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("download");
    let extension = requested.extension().and_then(|value| value.to_str());
    for suffix in 1usize.. {
        let name = match extension {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!("an unused download filename suffix must exist")
}

/// Watch a downloaded temp file and re-upload it to the remote whenever it
/// changes on disk (the "edit" flow).  Re-upload is routed back through the
/// worker's own command channel.  Stops when the channel closes or after a
/// generous idle window.
fn spawn_edit_watcher(self_tx: UnboundedSender<SftpCommand>, local: String, remote: String) {
    tokio::spawn(async move {
        let mtime = |p: &str| std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
        let mut last = mtime(&local);
        // ~40 min of 2s polls; also exits early once the worker is gone.
        for _ in 0..1200 {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            if self_tx.is_closed() {
                break;
            }
            let cur = mtime(&local);
            if cur.is_some() && cur != last {
                last = cur;
                let _ = self_tx.send(SftpCommand::UploadEdited {
                    local: PathBuf::from(&local),
                    remote: remote.clone(),
                });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// SFTP helpers
// ---------------------------------------------------------------------------

async fn cleanup_import_path(path: &Path) {
    let res = match tokio::fs::metadata(path).await {
        Ok(meta) if meta.is_dir() => tokio::fs::remove_dir_all(path).await,
        Ok(_) => tokio::fs::remove_file(path).await,
        Err(_) => Ok(()),
    };
    if let Err(e) = res {
        tracing::debug!("failed to clean temporary SFTP copy {:?}: {e}", path);
    }
}

async fn stage_remote_for_copy(
    sftp: &SftpSession,
    handle: &SftpLink,
    remote: &str,
    events: &UnboundedSender<SessionEvent>,
    cancels: &Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
) -> Result<(PathBuf, PathBuf)> {
    let cleanup_root =
        std::env::temp_dir().join(format!("meatshell-remote-copy-{}", Uuid::new_v4()));
    tokio::fs::create_dir_all(&cleanup_root)
        .await
        .with_context(|| format!("failed to create temp dir {}", cleanup_root.display()))?;

    let name = sanitize_filename(&base_name(remote));
    let local_path = cleanup_root.join(&name);
    let local_parent = cleanup_root.to_string_lossy().to_string();
    let is_dir = sftp
        .metadata(remote)
        .await
        .ok()
        .map(|m| (m.permissions.unwrap_or(0) & 0o170_000) == 0o040_000)
        .unwrap_or(false);
    let no_cancel = Arc::new(AtomicBool::new(false));
    let id = Uuid::new_v4().to_string();

    if is_dir {
        tokio::fs::create_dir_all(&local_path)
            .await
            .with_context(|| format!("failed to create temp dir {}", local_path.display()))?;
        let empty = list_dir_impl(sftp, remote)
            .await
            .map(|entries| entries.is_empty())
            .unwrap_or(false);
        if !empty {
            // A staging copy must be complete before it is forwarded to the
            // target session: batch failures/cancels are errors here, not tallies.
            let outcome =
                download_dir(sftp, handle, remote, &local_parent, events, cancels, false).await?;
            if outcome.failed > 0 || outcome.cancelled > 0 {
                anyhow::bail!(
                    "folder copy incomplete: {} failed, {} cancelled",
                    outcome.failed,
                    outcome.cancelled
                );
            }
        }
    } else {
        let local = local_path.to_string_lossy().to_string();
        download_impl(handle, remote, &local, &name, &id, events, &no_cancel, false, false).await?;
    }

    Ok((local_path, cleanup_root))
}

/// A friendlier message for a failed directory listing, calling out the common
/// permission-denied case explicitly rather than dumping the raw error (#112).
fn list_error_msg(path: &str, e: &impl std::fmt::Display) -> String {
    let raw = e.to_string();
    let low = raw.to_lowercase();
    if low.contains("permission") || low.contains("denied") {
        format!("{}: {}", t("权限不足,无法访问", "Permission denied"), path)
    } else {
        format!("{} {}: {}", t("无法访问", "Cannot open"), path, raw)
    }
}

async fn list_dir_impl(sftp: &SftpSession, path: &str) -> Result<Vec<RemoteEntry>> {
    let raw = sftp
        .read_dir(path)
        .await
        .with_context(|| format!("read_dir {path} failed"))?;

    let mut entries: Vec<RemoteEntry> = raw
        .into_iter()
        .filter(|e| {
            let n = e.file_name();
            n != "." && n != ".."
        })
        .map(|e| {
            let name = e.file_name().to_string();
            let full_path = format!("{}/{}", path.trim_end_matches('/'), name);
            let meta = e.metadata();
            // Determine if entry is a directory via Unix permission bits.
            let permissions = meta.permissions.unwrap_or(0);
            let is_dir = (permissions & 0o170_000) == 0o040_000;
            let size = meta.size.unwrap_or(0);
            let modified = meta.mtime.unwrap_or(0);
            RemoteEntry {
                name,
                full_path,
                is_dir,
                size,
                modified,
                mode: permissions & 0o7777,
                permissions_mode: permissions,
                uid: meta.uid,
                gid: meta.gid,
                owner: None,
                group: None,
                file_type: crate::ssh::file_type_from_mode(permissions).to_string(),
            }
        })
        .collect();

    // Sort: directories first, then files; both groups alphabetically.
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(entries)
}

/// Per-SFTP-connection cache of `uid`/`gid` → account name.
///
/// SFTP listings only carry numeric IDs. Resolving them costs a remote `getent`
/// round-trip, so the first paint of a directory used to flash raw numbers and
/// only later flip to names. A full passwd/group dump is prefetched at connect;
/// this cache is filled from that dump (and later targeted lookups) and
/// consulted on every listing in the same connection, so warm IDs paint as
/// names immediately. Unknown IDs stay blank in the UI rather than showing
/// raw numbers.
type SharedOwnerCache = Arc<Mutex<OwnerNameCache>>;

#[derive(Debug, Default)]
struct OwnerNameCache {
    owners: HashMap<u32, String>,
    groups: HashMap<u32, String>,
    /// IDs `getent` answered for with "no such account" (e.g. NFS zombie UIDs).
    /// Later listings skip the remote lookup for these instead of retrying.
    owner_miss: HashSet<u32>,
    group_miss: HashSet<u32>,
    /// A full `getent passwd` / `getent group` dump has been absorbed. After
    /// that, any ID not in the maps is a real miss and never needs `getent`.
    full_lookup_done: bool,
}

/// IDs still needing a remote lookup after the cache was consulted.
#[derive(Debug, Default)]
struct OwnerLookupNeed {
    uids: Vec<u32>,
    gids: Vec<u32>,
}

impl OwnerLookupNeed {
    fn is_complete(&self) -> bool {
        self.uids.is_empty() && self.gids.is_empty()
    }
}

impl OwnerNameCache {
    /// Fill `entry.owner` / `entry.group` from the cache. Unknown IDs are
    /// collected into the returned need-list; misses (and any ID after a full
    /// passwd dump) count as already resolved — the UI leaves those cells blank
    /// and does not trigger `getent`.
    fn apply(&self, entries: &mut [RemoteEntry]) -> OwnerLookupNeed {
        let mut need_uids = std::collections::BTreeSet::new();
        let mut need_gids = std::collections::BTreeSet::new();
        for entry in entries.iter_mut() {
            if let Some(uid) = entry.uid {
                if let Some(name) = self.owners.get(&uid) {
                    entry.owner = Some(name.clone());
                } else if !self.owner_miss.contains(&uid) && !self.full_lookup_done {
                    need_uids.insert(uid);
                }
            }
            if let Some(gid) = entry.gid {
                if let Some(name) = self.groups.get(&gid) {
                    entry.group = Some(name.clone());
                } else if !self.group_miss.contains(&gid) && !self.full_lookup_done {
                    need_gids.insert(gid);
                }
            }
        }
        OwnerLookupNeed {
            uids: need_uids.into_iter().collect(),
            gids: need_gids.into_iter().collect(),
        }
    }

    /// Store a successful targeted `getent` parse. Requested IDs with no name
    /// become misses so later listings skip the remote lookup for them. Callers
    /// must **not** absorb a failed/timeout lookup — that would permanently pin
    /// blanks for IDs that simply had not been resolved yet.
    fn absorb_resolved(
        &mut self,
        need: &OwnerLookupNeed,
        owners: HashMap<u32, String>,
        groups: HashMap<u32, String>,
    ) {
        for (id, name) in owners {
            self.owner_miss.remove(&id);
            self.owners.insert(id, name);
        }
        for (id, name) in groups {
            self.group_miss.remove(&id);
            self.groups.insert(id, name);
        }
        for &uid in &need.uids {
            if !self.owners.contains_key(&uid) {
                self.owner_miss.insert(uid);
            }
        }
        for &gid in &need.gids {
            if !self.groups.contains_key(&gid) {
                self.group_miss.insert(gid);
            }
        }
    }

    /// Store a full passwd/group dump from the connect-time prefetch. After
    /// this, IDs absent from the maps are treated as misses (no more `getent`).
    fn absorb_full_lookup(&mut self, owners: HashMap<u32, String>, groups: HashMap<u32, String>) {
        for (id, name) in owners {
            self.owner_miss.remove(&id);
            self.owners.insert(id, name);
        }
        for (id, name) in groups {
            self.group_miss.remove(&id);
            self.groups.insert(id, name);
        }
        self.full_lookup_done = true;
    }
}

/// Split `getent passwd` / `getent group` output (see `resolve_owner_names`)
/// into id → name maps.
fn parse_owner_lookup_output(output: &str) -> (HashMap<u32, String>, HashMap<u32, String>) {
    let mut owners = HashMap::new();
    let mut groups = HashMap::new();
    let mut in_groups = false;
    for line in output.lines() {
        if line == "--MEATSHELL-GROUPS--" {
            in_groups = true;
            continue;
        }
        let fields: Vec<&str> = line.split(':').collect();
        if in_groups {
            if let Some((id, name)) = fields
                .get(2)
                .and_then(|id| id.parse::<u32>().ok())
                .zip(fields.first().copied())
            {
                groups.insert(id, name.to_string());
            }
        } else if let Some((id, name)) = fields
            .get(2)
            .and_then(|id| id.parse::<u32>().ok())
            .zip(fields.first().copied())
        {
            owners.insert(id, name.to_string());
        }
    }
    (owners, groups)
}

/// Fill owner/group names on `entries`: cache first, remote `getent` only for
/// IDs this connection has never seen. Returns the entries and whether the
/// remote lookup produced any new names (i.e. the caller should repaint).
async fn enrich_entries_with_owners(
    handle: &client::Handle<SftpClientHandler>,
    cache: &SharedOwnerCache,
    mut entries: Vec<RemoteEntry>,
) -> (Vec<RemoteEntry>, bool) {
    let need = cache.lock().unwrap().apply(&mut entries);
    if need.is_complete() {
        // Warm cache (or nothing to resolve): names are already in place.
        return (entries, false);
    }
    match resolve_owner_names(handle, &need.uids, &need.gids).await {
        OwnerLookup::Failed => (entries, false),
        OwnerLookup::Parsed { owners, groups } => {
            let gained = !owners.is_empty() || !groups.is_empty();
            {
                let mut cache = cache.lock().unwrap();
                cache.absorb_resolved(&need, owners, groups);
                cache.apply(&mut entries);
            }
            (entries, gained)
        }
    }
}

/// Wait briefly for the connect-time full passwd/group dump so the first
/// listing can paint names instead of blanks. No-op once the dump has landed
/// (or after `max` elapsed — the listing then paints blanks and fills in later).
async fn wait_owner_prefetch(ready: &tokio::sync::watch::Receiver<bool>, max: Duration) {
    if *ready.borrow() {
        return;
    }
    let mut ready = ready.clone();
    let _ = tokio::time::timeout(max, ready.wait_for(|done| *done)).await;
}

/// Dump the entire remote passwd + group tables into `cache` (best-effort).
/// Runs at SFTP connect, overlapping the first `read_dir`, so names are usually
/// ready before the first paint. On timeout / missing `getent` the cache is
/// left untouched and later listings fall back to targeted per-ID lookups.
async fn prefetch_all_owner_names(
    handle: &client::Handle<SftpClientHandler>,
    cache: &SharedOwnerCache,
) {
    // No id arguments → getent prints the whole database. `command -v getent
    // || exit 127` keeps a host without getent from marking the dump done
    // with an empty map (which would blank every owner until reconnect).
    let command = "command -v getent >/dev/null 2>&1 || exit 127; \
getent passwd 2>/dev/null; printf '\\n--MEATSHELL-GROUPS--\\n'; getent group 2>/dev/null";
    let Ok(Ok((status, output))) = tokio::time::timeout(
        Duration::from_secs(5),
        exec_remote_output(handle, command),
    )
    .await
    else {
        return;
    };
    if status == 127 {
        return;
    }
    let (owners, groups) = parse_owner_lookup_output(&output);
    cache.lock().unwrap().absorb_full_lookup(owners, groups);
}

/// Publish a directory listing to the UI with owner names filled in.
///
/// Prefetch hit / warm cache → a single `SftpEntries` paint already carrying
/// names. Otherwise the first paint leaves owner/group blank (never raw uid/gid)
/// and a second paint lands once `getent` returns.
async fn publish_dir_entries(
    handle: &client::Handle<SftpClientHandler>,
    cache: &SharedOwnerCache,
    names_ready: &tokio::sync::watch::Receiver<bool>,
    events: &UnboundedSender<SessionEvent>,
    path: String,
    entries: Vec<RemoteEntry>,
) {
    wait_owner_prefetch(names_ready, Duration::from_millis(1500)).await;
    let mut entries = entries;
    let need = cache.lock().unwrap().apply(&mut entries);
    if need.is_complete() {
        let _ = events.send(SessionEvent::SftpEntries { path, entries });
        return;
    }
    let _ = events.send(SessionEvent::SftpEntries {
        path: path.clone(),
        entries: entries.clone(),
    });
    let (entries, gained) = enrich_entries_with_owners(handle, cache, entries).await;
    if gained {
        let _ = events.send(SessionEvent::SftpEntries { path, entries });
    }
}

enum OwnerLookup {
    /// `getent` produced parseable output. IDs missing from the maps are real
    /// "no such account" answers and may be negative-cached.
    Parsed {
        owners: HashMap<u32, String>,
        groups: HashMap<u32, String>,
    },
    /// Timeout or transport failure — must not write misses.
    Failed,
}

async fn resolve_owner_names(
    handle: &client::Handle<SftpClientHandler>,
    uids: &[u32],
    gids: &[u32],
) -> OwnerLookup {
    let mut uid_args: Vec<String> = uids.iter().map(u32::to_string).collect();
    uid_args.sort();
    uid_args.dedup();
    let mut gid_args: Vec<String> = gids.iter().map(u32::to_string).collect();
    gid_args.sort();
    gid_args.dedup();
    if uid_args.is_empty() && gid_args.is_empty() {
        return OwnerLookup::Parsed {
            owners: HashMap::new(),
            groups: HashMap::new(),
        };
    }

    // IDs are parsed as u32 above, so interpolating them cannot introduce shell
    // syntax. A single getent invocation handles all files in the directory.
    // `command -v getent || exit 127` keeps a host without getent from looking
    // like "every uid is a zombie" (which would negative-cache the whole map).
    let passwd = if uid_args.is_empty() {
        "true".to_string()
    } else {
        format!("getent passwd {} 2>/dev/null", uid_args.join(" "))
    };
    let group = if gid_args.is_empty() {
        "true".to_string()
    } else {
        format!("getent group {} 2>/dev/null", gid_args.join(" "))
    };
    let command = format!(
        "command -v getent >/dev/null 2>&1 || exit 127; {passwd}; printf '\\n--MEATSHELL-GROUPS--\\n'; {group}"
    );
    let Ok(Ok((status, output))) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        exec_remote_output(handle, &command),
    )
    .await
    else {
        return OwnerLookup::Failed;
    };
    if status == 127 {
        return OwnerLookup::Failed;
    }
    let (owners, groups) = parse_owner_lookup_output(&output);
    OwnerLookup::Parsed { owners, groups }
}

/// List only the subdirectories of `path` (no files). Used to build the tree.
async fn list_dirs_only_impl(sftp: &SftpSession, path: &str) -> Result<Vec<(String, String)>> {
    let entries = list_dir_impl(sftp, path).await?;
    Ok(entries
        .into_iter()
        .filter(|e| e.is_dir)
        .map(|e| (e.name, e.full_path))
        .collect())
}

/// Emit a transfer-progress event.
fn emit_transfer(
    events: &UnboundedSender<SessionEvent>,
    id: &str,
    name: &str,
    is_upload: bool,
    transferred: u64,
    total: u64,
    state: u8,
    msg: &str,
) {
    let _ = events.send(SessionEvent::SftpTransfer {
        id: id.to_string(),
        name: name.to_string(),
        is_upload,
        transferred,
        total,
        sampled_at: Some(Instant::now()),
        state,
        msg: msg.to_string(),
    });
}

/// A short SFTP reply is legal. Only a full block can advance a download.
async fn read_download_block(
    raw: &RawSftpSession,
    handle: &str,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(length);
    while data.len() < length {
        let pos = offset + data.len() as u64;
        let remaining = length - data.len();
        let reply = raw
            .read(handle, pos, remaining as u32)
            .await
            .context("read remote")?;
        anyhow::ensure!(
            !reply.data.is_empty() && reply.data.len() <= remaining,
            "invalid SFTP read at offset {pos}"
        );
        data.extend_from_slice(&reply.data);
    }
    Ok(data)
}

/// Download a remote file over a dedicated, *pipelined* raw SFTP channel.
///
/// The high-level reader issues one READ and waits for the reply before the
/// next, so throughput is capped by the round-trip time (slow on any latent
/// link). Here we keep many READ requests in flight at once, each tagged with
/// its absolute offset. Write replies in request order to avoid holes.
///
/// Returns `Ok(true)` when the whole file was written, or `Ok(false)` if the
/// transfer was cancelled. Resumable downloads retain only a contiguous prefix.
async fn download_impl(
    handle: &SftpLink,
    remote: &str,
    local: &str,
    name: &str,
    id: &str,
    events: &UnboundedSender<SessionEvent>,
    cancel: &Arc<AtomicBool>,
    already_queued: bool,
    resume: bool,
) -> Result<bool> {
    // At most MAX_PARALLEL_TRANSFERS channels at once; the rest wait (#554).
    // Folder batches already emitted their Queued rows during enumeration.
    let Some(_slot) = (if already_queued {
        handle.acquire_slot(cancel).await
    } else {
        handle.transfer_slot(events, id, name, false, cancel).await
    }) else {
        return Ok(false);
    };
    let stream = handle
        .elevation
        .open_stream(&handle.handle)
        .await
        .context("open sftp download channel")?;
    let raw = RawSftpSession::new(stream);
    raw.init().await.context("sftp download handshake")?;

    download_stream(
        &raw, &handle.source, remote, local, name, id, events, cancel, resume,
    )
    .await
}

async fn download_stream(
    raw: &RawSftpSession,
    source: &str,
    remote: &str,
    local: &str,
    name: &str,
    id: &str,
    events: &UnboundedSender<SessionEvent>,
    cancel: &AtomicBool,
    resume: bool,
) -> Result<bool> {
    use tokio::io::AsyncWriteExt;

    const CHUNK: usize = 32 * 1024;
    const MAX_INFLIGHT: usize = 32; // ~1 MB outstanding hides the RTT

    let attrs = raw.stat(remote).await.ok().map(|reply| reply.attrs);
    let total = attrs.as_ref().and_then(|a| a.size).unwrap_or(0);
    let mtime = attrs.and_then(|a| a.mtime);
    let fhandle = raw
        .open(remote, OpenFlags::READ, FileAttributes::default())
        .await
        .with_context(|| format!("open remote {remote}"))?
        .handle;
    let partial = super::partial::path(local, source, remote, total, mtime, resume);
    let (mut local_file, mut done) = if let Some(path) = &partial {
        super::partial::open(path, total).await?
    } else {
        let file = tokio::fs::File::create(local)
            .await
            .with_context(|| format!("create local {local}"))?;
        (file, 0)
    };
    if done > 0 {
        let start = done.saturating_sub(CHUNK as u64);
        let tail = read_download_block(raw, &fhandle, start, (done - start) as usize).await?;
        done = super::partial::verify_tail(&mut local_file, start, &tail).await?;
    }
    emit_transfer(events, id, name, false, done, total, 0, "");
    let mut last = Instant::now();
    let mut err: Option<anyhow::Error> = None;
    let mut cancelled = false;

    if total > 0 {
        let mut next_off = done;
        // Read concurrently but commit in order, so length is a safe restart offset.
        let mut inflight = futures::stream::FuturesOrdered::new();
        loop {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
            }
            // Top up the pipeline with fresh READ requests.
            while !cancelled && err.is_none() && next_off < total && inflight.len() < MAX_INFLIGHT {
                let off = next_off;
                let want = (total - off).min(CHUNK as u64) as usize;
                next_off += want as u64;
                inflight.push_back(read_download_block(raw, &fhandle, off, want));
            }
            if inflight.is_empty() {
                break;
            }
            match inflight.next().await {
                Some(Ok(data)) if err.is_none() && !cancelled => {
                    if let Err(e) = local_file.write_all(&data).await {
                        err = Some(anyhow!("write local: {e}"));
                    } else {
                        done += data.len() as u64;
                    }
                    if last.elapsed() >= Duration::from_millis(150) {
                        last = Instant::now();
                        emit_transfer(events, id, name, false, done, total, 0, "");
                    }
                }
                Some(Err(e)) if err.is_none() && !cancelled => err = Some(e),
                _ => {}
            }
            if (cancelled || err.is_some()) && inflight.is_empty() {
                break;
            }
        }
    } else {
        // Unknown / zero size: serial drain until EOF (rare; keeps correctness).
        let mut off = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            match raw.read(fhandle.clone(), off, CHUNK as u32).await {
                Ok(d) => {
                    if d.data.is_empty() {
                        break;
                    }
                    local_file
                        .write_all(&d.data)
                        .await
                        .context("write local file")?;
                    off += d.data.len() as u64;
                    done += d.data.len() as u64;
                    if last.elapsed() >= Duration::from_millis(150) {
                        last = Instant::now();
                        emit_transfer(events, id, name, false, done, done, 0, "");
                    }
                }
                Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                Err(e) => {
                    err = Some(anyhow!("read remote: {e}"));
                    break;
                }
            }
        }
    }

    let _ = raw.close(fhandle).await;
    // Tokio may still have the last write in flight. Finish it before releasing
    // the lock so an immediate retry sees the complete prefix.
    local_file.flush().await.context("flush local file")?;
    cancelled |= cancel.load(Ordering::Relaxed);
    if partial.is_some() && err.is_none() && !cancelled {
        let current = raw.stat(remote).await.context("check download source")?.attrs;
        cancelled |= cancel.load(Ordering::Relaxed);
        anyhow::ensure!(
            current.size == Some(total) && current.mtime == mtime,
            "remote file changed during download"
        );
    }

    if let Some(e) = err {
        drop(local_file);
        if partial.is_none() {
            let _ = tokio::fs::remove_file(local).await;
        }
        return Err(e);
    }
    if cancelled {
        drop(local_file);
        if partial.is_none() {
            let _ = tokio::fs::remove_file(local).await;
        }
        emit_transfer(
            events,
            id,
            name,
            false,
            done,
            total,
            4,
            t("已取消", "Cancelled"),
        );
        return Ok(false);
    }
    if let Some(path) = partial {
        tokio::fs::rename(path, local)
            .await
            .context("finish resumed download")?;
    }
    emit_transfer(events, id, name, false, done, total.max(done), 1, "");
    Ok(true)
}

#[cfg(test)]
#[path = "resume_tests.rs"]
mod resume_tests;

/// One file-sized unit of a pre-enumerated folder transfer. Every job gets a
/// transfer-panel row ("Queued") before any bytes move, so the panel shows the
/// whole queue instead of revealing files one by one as serial transfers start.
struct TransferJob {
    id: String,
    /// Path relative to the transfer root, `/`-joined (`subdir/a.txt`); a
    /// top-level file shows its bare name.
    display_name: String,
    cancel: Arc<AtomicBool>,
    source: TransferSource,
}

#[derive(Debug)]
enum TransferSource {
    /// Local file → remote absolute path.
    Upload { local: PathBuf, remote: String },
    /// Remote absolute path → local file.
    Download { remote: String, local: String },
}
/// Per-batch tallies for the status line shown once every job has settled.
#[derive(Default, Debug, PartialEq, Eq)]
struct BatchOutcome {
    ok: usize,
    failed: usize,
    cancelled: usize,
}

impl BatchOutcome {
    fn total(&self) -> usize {
        self.ok + self.failed + self.cancelled
    }
}

/// Which pipelined per-file implementation a batch drives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BatchKind {
    Upload,
    Download { resume: bool },
}

/// Register every job for cancellation and reveal the whole queue in the
/// transfer panel before any bytes move.
fn register_queued_jobs(
    jobs: &[TransferJob],
    cancels: &Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    events: &UnboundedSender<SessionEvent>,
    is_upload: bool,
) {
    for job in jobs {
        cancels
            .lock()
            .unwrap()
            .insert(job.id.clone(), job.cancel.clone());
        emit_transfer(
            events,
            &job.id,
            &job.display_name,
            is_upload,
            0,
            0,
            3,
            t("排队等待中", "Queued"),
        );
    }
}

/// Fold one settled job into the batch tally and emit the terminal failed-row
/// event. The pipelined impls emit their own progress/success/cancel events
/// but return `Err` without emitting a failure row, so the batch owns that.
fn tally_job_result(
    outcome: &mut BatchOutcome,
    job: &TransferJob,
    result: Result<bool>,
    events: &UnboundedSender<SessionEvent>,
    is_upload: bool,
) {
    match result {
        Ok(true) => outcome.ok += 1,
        Ok(false) => outcome.cancelled += 1,
        Err(e) => {
            outcome.failed += 1;
            emit_transfer(
                events,
                &job.id,
                &job.display_name,
                is_upload,
                0,
                0,
                2,
                &e.to_string(),
            );
        }
    }
}

/// Run pre-enumerated transfer jobs concurrently, bounded by the connection's
/// `transfer_slots` semaphore. Every job is registered for cancellation and
/// shows a Queued row before it starts; failures are isolated and tallied, not
/// propagated, so one bad file never abandons the remaining queue.
async fn run_transfer_batch(
    jobs: Vec<TransferJob>,
    cancels: &Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    events: &UnboundedSender<SessionEvent>,
    handle: &SftpLink,
    kind: BatchKind,
) -> BatchOutcome {
    let is_upload = kind == BatchKind::Upload;
    register_queued_jobs(&jobs, cancels, events, is_upload);

    // All futures exist at once, but each blocks on the fair transfer-slots
    // semaphore inside the pipelined impl, so actual channel concurrency stays
    // capped at MAX_PARALLEL_TRANSFERS.
    let mut pending: FuturesUnordered<_> = jobs
        .iter()
        .map(|job| async move {
            let result = match (kind, &job.source) {
                (BatchKind::Upload, TransferSource::Upload { local, remote }) => {
                    upload_pipelined(
                        handle,
                        local,
                        remote,
                        &job.display_name,
                        &job.id,
                        events,
                        &job.cancel,
                        true,
                    )
                    .await
                }
                (BatchKind::Download { resume }, TransferSource::Download { remote, local }) => {
                    download_impl(
                        handle,
                        remote,
                        local,
                        &job.display_name,
                        &job.id,
                        events,
                        &job.cancel,
                        true,
                        resume,
                    )
                    .await
                }
                _ => unreachable!("job source does not match its batch kind"),
            };
            (job, result)
        })
        .collect();

    let mut outcome = BatchOutcome::default();
    while let Some((job, result)) = pending.next().await {
        cancels.lock().unwrap().remove(&job.id);
        tally_job_result(&mut outcome, job, result, events, is_upload);
    }
    outcome
}

/// Status-line summary once a folder batch settles. `name` is the root's own
/// name, used on the all-success paths.
fn batch_status_text(outcome: &BatchOutcome, name: &str, is_upload: bool) -> String {
    let done_word = if is_upload {
        t("上传完成", "Uploaded")
    } else {
        t("下载完成", "Downloaded")
    };
    let fail_word = if is_upload {
        t("上传失败", "Upload failed")
    } else {
        t("下载失败", "Download failed")
    };
    let items = t("项", "items");
    let sep = if is_en() { ", " } else { "，" };
    let (open, close) = if is_en() { (" (", ")") } else { ("（", "）") };
    if outcome.failed > 0 {
        let mut text = format!("{fail_word}: {}/{} {items}", outcome.failed, outcome.total());
        if outcome.cancelled > 0 {
            text.push_str(&format!(
                "{sep}{} {} {items}",
                t("已取消", "Cancelled"),
                outcome.cancelled
            ));
        }
        text
    } else if outcome.cancelled > 0 {
        format!(
            "{}: {}/{} {items}",
            t("已取消", "Cancelled"),
            outcome.cancelled,
            outcome.total()
        )
    } else if outcome.total() == 1 {
        format!("{done_word}: {name}")
    } else {
        format!("{done_word}: {name}{open}{} {items}{close}", outcome.ok)
    }
}

/// Turn one listed remote directory into download jobs and child-directory
/// stack entries. Pure (no SFTP / filesystem I/O) so folder expansion is unit
/// testable with synthetic entries. Names are sanitized (#26) before becoming
/// local paths.
fn expand_download_listing(
    entries: &[RemoteEntry],
    ldir: &str,
    prefix: &str,
    jobs: &mut Vec<TransferJob>,
) -> Vec<(String, String, String)> {
    let mut child_dirs = Vec::new();
    for entry in entries {
        let name = sanitize_filename(&entry.name);
        let lchild = format!("{}/{}", ldir, name);
        let display = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.is_dir {
            child_dirs.push((entry.full_path.clone(), lchild, display));
        } else {
            jobs.push(TransferJob {
                id: Uuid::new_v4().to_string(),
                display_name: display,
                cancel: Arc::new(AtomicBool::new(false)),
                source: TransferSource::Download {
                    remote: entry.full_path.clone(),
                    local: lchild,
                },
            });
        }
    }
    child_dirs
}

/// Enumerate a remote directory tree into download jobs, mirroring every
/// directory to a sanitized local name (#26) so a hostile server can't escape
/// the chosen folder.
async fn collect_download_jobs(
    sftp: &SftpSession,
    remote_root: &str,
    local_root: &str,
    jobs: &mut Vec<TransferJob>,
) -> Result<()> {
    tokio::fs::create_dir_all(local_root)
        .await
        .with_context(|| format!("create local dir {local_root}"))?;
    // (remote dir, local dir, display prefix relative to the transfer root).
    let mut stack = vec![(
        remote_root.trim_end_matches('/').to_string(),
        local_root.to_string(),
        String::new(),
    )];
    while let Some((rdir, ldir, prefix)) = stack.pop() {
        let entries = list_dir_impl(sftp, &rdir).await?;
        stack.extend(expand_download_listing(&entries, &ldir, &prefix, jobs));
    }
    Ok(())
}

/// Recursively download a remote directory tree under `local_parent` (#50).
/// Files are pre-enumerated into queued jobs and then run concurrently through
/// the shared batch scheduler (capped by `transfer_slots`).
async fn download_dir(
    sftp: &SftpSession,
    handle: &SftpLink,
    remote_root: &str,
    local_parent: &str,
    events: &UnboundedSender<SessionEvent>,
    cancels: &Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    resume: bool,
) -> Result<BatchOutcome> {
    let root_name = sanitize_filename(&base_name(remote_root));
    let root_local = format!("{}/{}", local_parent.trim_end_matches('/'), root_name);
    let mut jobs = Vec::new();
    collect_download_jobs(sftp, remote_root, &root_local, &mut jobs).await?;
    let outcome =
        run_transfer_batch(jobs, cancels, events, handle, BatchKind::Download { resume }).await;
    Ok(outcome)
}

/// Recursively remove a remote directory tree (#50 follow-up).
///
/// A plain `remove_dir` only deletes an *empty* directory, so deleting an
/// uploaded folder failed. We BFS to discover every sub-directory (deleting
/// files as we go), then rmdir them deepest-first.
async fn remove_dir_recursive(sftp: &SftpSession, root: &str) -> Result<()> {
    let mut all_dirs = vec![root.trim_end_matches('/').to_string()];
    let mut i = 0;
    while i < all_dirs.len() {
        let d = all_dirs[i].clone();
        i += 1;
        for entry in list_dir_impl(sftp, &d).await? {
            if entry.is_dir {
                all_dirs.push(entry.full_path);
            } else {
                sftp.remove_file(&entry.full_path)
                    .await
                    .map_err(|e| anyhow::anyhow!("remove file {}: {e}", entry.full_path))?;
            }
        }
    }
    // BFS discovered parents before children, so reversing gives deepest-first.
    for d in all_dirs.iter().rev() {
        sftp.remove_dir(d)
            .await
            .map_err(|e| anyhow::anyhow!("remove dir {d}: {e}"))?;
    }
    Ok(())
}

/// Recursively upload a local directory tree into `remote_parent` (#50).
///
/// Iterative work-stack: mirror each local dir to the remote (create_dir, whose
/// "already exists" error is ignored), then upload its files with the pipelined
/// path. Symlinks and other special files are skipped.
/// First remote name that does not exist yet in `dir`: the name itself when it
/// is free, otherwise `name (1)`, `name (2)`, … (the "keep both" upload policy).
async fn available_remote_name(sftp: &SftpSession, dir: &str, name: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let mut candidate = name.to_string();
    for n in 1..=99u32 {
        if sftp.metadata(&format!("{dir}/{candidate}")).await.is_err() {
            return candidate;
        }
        candidate = numbered_name(name, n);
    }
    candidate
}

/// Pre-enumerated local tree: the file jobs and every remote directory that
/// must exist before their uploads start.
struct UploadPlan {
    jobs: Vec<TransferJob>,
    remote_dirs: Vec<String>,
}

/// Walk a local directory tree without touching SFTP, producing one upload
/// job per regular file and the mirror list of remote directories. Symlinks
/// and other special files are skipped, matching the previous serial
/// implementation. Display names are relative to the transfer root
/// (`subdir/a.txt`; a top-level file shows its bare name).
async fn enumerate_upload_jobs(local_root: &Path, remote_root: &str) -> Result<UploadPlan> {
    let mut jobs = Vec::new();
    let mut remote_dirs = vec![remote_root.to_string()];
    // (local dir, remote dir, display prefix relative to the transfer root).
    let mut stack = vec![(local_root.to_path_buf(), remote_root.to_string(), String::new())];
    while let Some((ldir, rdir, prefix)) = stack.pop() {
        let mut rd = tokio::fs::read_dir(&ldir)
            .await
            .with_context(|| format!("read local dir {}", ldir.display()))?;
        while let Some(entry) = rd.next_entry().await.context("read dir entry")? {
            let lpath = entry.path();
            let name = local_file_name_utf8(&lpath)?;
            let rchild = format!("{}/{}", rdir, name);
            let display = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let ft = entry.file_type().await.context("file type")?;
            if ft.is_dir() {
                remote_dirs.push(rchild.clone());
                stack.push((lpath, rchild, display));
            } else if ft.is_file() {
                jobs.push(TransferJob {
                    id: Uuid::new_v4().to_string(),
                    display_name: display,
                    cancel: Arc::new(AtomicBool::new(false)),
                    source: TransferSource::Upload {
                        local: lpath,
                        remote: rchild,
                    },
                });
            }
        }
    }
    Ok(UploadPlan { jobs, remote_dirs })
}

/// Recursively upload a local directory tree. Files are pre-enumerated into
/// queued jobs (each gets a panel row before any bytes move) and then run
/// concurrently through the shared batch scheduler, capped by
/// `transfer_slots`. Remote directories are created first so every queued
/// upload's parent already exists.
async fn upload_dir(
    handle: &SftpLink,
    sftp: &SftpSession,
    local_root: &Path,
    remote_parent: &str,
    remote_name: &str,
    events: &UnboundedSender<SessionEvent>,
    cancels: &Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
) -> Result<BatchOutcome> {
    let remote_root = format!("{}/{}", remote_parent.trim_end_matches('/'), remote_name);
    let plan = enumerate_upload_jobs(local_root, &remote_root).await?;
    // Best-effort mkdir; an error usually just means the dir already exists.
    for dir in &plan.remote_dirs {
        let _ = sftp.create_dir(dir).await;
    }
    let outcome =
        run_transfer_batch(plan.jobs, cancels, events, handle, BatchKind::Upload).await;
    Ok(outcome)
}

/// Pipelined SFTP upload (#16).
///
/// The high-level `SftpSession`/`File` writes one chunk and waits for the
/// server's ack before sending the next, so throughput is capped by the
/// round-trip time (~15x slower than scp on a latent link).  Here we open a
/// dedicated raw SFTP channel and keep many WRITE requests in flight at once
/// (each tagged with its absolute offset, so out-of-order completion is fine),
/// which hides the latency and brings us within a single order of magnitude of
/// native scp.
async fn upload_pipelined(
    handle: &SftpLink,
    local: &Path,
    remote: &str,
    name: &str,
    id: &str,
    events: &UnboundedSender<SessionEvent>,
    cancel: &Arc<AtomicBool>,
    already_queued: bool,
) -> Result<bool> {
    use tokio::io::AsyncReadExt;

    const CHUNK: usize = 32 * 1024; // safe SFTP write size
    const MAX_INFLIGHT: usize = 32; // ~1 MB of outstanding writes hides the RTT

    // At most MAX_PARALLEL_TRANSFERS channels at once; the rest wait (#554).
    // Folder batches already emitted their Queued rows during enumeration.
    let Some(_slot) = (if already_queued {
        handle.acquire_slot(cancel).await
    } else {
        handle.transfer_slot(events, id, name, true, cancel).await
    }) else {
        return Ok(false);
    };
    let total = tokio::fs::metadata(local)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mut local_file = tokio::fs::File::open(local)
        .await
        .with_context(|| format!("open local {}", local.display()))?;

    // Dedicated raw SFTP channel for the transfer (keeps the browse session
    // responsive and lets us issue concurrent WRITE requests).
    let stream = handle
        .elevation
        .open_stream(&handle.handle)
        .await
        .context("open sftp upload channel")?;
    let raw = Arc::new(RawSftpSession::new(stream));
    raw.init().await.context("sftp upload handshake")?;

    let fhandle = raw
        .open(
            remote,
            OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::TRUNCATE,
            FileAttributes::default(),
        )
        .await
        .with_context(|| format!("create remote {remote}"))?
        .handle;

    emit_transfer(events, id, name, true, 0, total, 0, "");

    let mut offset: u64 = 0;
    let mut done: u64 = 0;
    let mut last = Instant::now();
    let mut eof = false;
    let mut err: Option<anyhow::Error> = None;
    let mut cancelled = false;
    let mut inflight = FuturesUnordered::new();

    while !eof || !inflight.is_empty() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            eof = true; // stop reading more; drain what's in flight
        }
        // Top up the pipeline with fresh WRITE requests.
        while !eof && inflight.len() < MAX_INFLIGHT {
            let mut buf = vec![0u8; CHUNK];
            match local_file.read(&mut buf).await {
                Ok(0) => eof = true,
                Ok(n) => {
                    buf.truncate(n);
                    let off = offset;
                    offset += n as u64;
                    let raw2 = raw.clone();
                    let h = fhandle.clone();
                    inflight.push(async move { raw2.write(h, off, buf).await.map(|_| n as u64) });
                }
                Err(e) => {
                    err = Some(anyhow!("read local file: {e}"));
                    eof = true;
                }
            }
        }
        match inflight.next().await {
            Some(Ok(n)) => {
                done += n;
                if last.elapsed() >= Duration::from_millis(150) {
                    last = Instant::now();
                    emit_transfer(events, id, name, true, done, total, 0, "");
                }
            }
            Some(Err(e)) => {
                err = Some(anyhow!("write remote file: {e}"));
                eof = true; // stop reading more
            }
            None => {}
        }
        if err.is_some() {
            break;
        }
    }

    let _ = raw.close(fhandle).await;
    if let Some(e) = err {
        // Drop the partial remote file so a failed upload leaves no junk.
        let _ = raw.remove(remote).await;
        return Err(e);
    }
    if cancelled {
        // Remove the half-written remote file on cancel (#100).
        let _ = raw.remove(remote).await;
        emit_transfer(
            events,
            id,
            name,
            true,
            done,
            total,
            4,
            t("已取消", "Cancelled"),
        );
        return Ok(false);
    }
    emit_transfer(events, id, name, true, done, total.max(done), 1, "");
    Ok(true)
}

// ---------------------------------------------------------------------------
// russh client handler — verifies the host key against known_hosts, reusing the
// shell session's prompt path (#109-5). The UI de-duplicates by host:port, so a
// fresh host confirmed for the shell won't prompt again for SFTP.
// ---------------------------------------------------------------------------

struct SftpClientHandler {
    host: String,
    port: u16,
    events: UnboundedSender<SessionEvent>,
    host_key_wait: crate::ssh::HostKeyWait,
}

/// The SFTP connection plus how its SFTP channels are opened (#438). Derefs to
/// the SSH handle, so helpers that only run plain commands take it as is.
struct SftpLink {
    source: String,
    handle: client::Handle<SftpClientHandler>,
    elevation: Elevation,
    /// One permit per transfer that may run at once (#554); see
    /// `MAX_PARALLEL_TRANSFERS`. Tokio's semaphore is fair, so files start in
    /// the order they were queued.
    transfer_slots: Arc<tokio::sync::Semaphore>,
}

/// Transfers that may run at once on one SFTP connection (#554). Each file
/// opens its own SFTP channel, and servers cap the channels per connection
/// (OpenSSH `MaxSessions`, default 10, also used by the browse channel and
/// remote commands). Uploading many files at once opened one channel per file,
/// so the extra ones failed with "open sftp upload channel"; now they wait.
const MAX_PARALLEL_TRANSFERS: usize = 4;

impl SftpLink {
    fn new(handle: client::Handle<SftpClientHandler>, elevation: Elevation, source: String) -> Self {
        Self {
            source,
            handle,
            elevation,
            transfer_slots: Arc::new(tokio::sync::Semaphore::new(MAX_PARALLEL_TRANSFERS)),
        }
    }

    /// Wait for a free transfer slot, held until the returned permit drops.
    /// A file that has to wait shows "Queued" in the transfer panel and can
    /// still be cancelled there: `None` = cancelled while queued (the row is
    /// then marked cancelled).
    async fn transfer_slot(
        &self,
        events: &UnboundedSender<SessionEvent>,
        id: &str,
        name: &str,
        is_upload: bool,
        cancel: &AtomicBool,
    ) -> Option<tokio::sync::OwnedSemaphorePermit> {
        wait_for_slot(&self.transfer_slots, cancel, || {
            emit_transfer(events, id, name, is_upload, 0, 0, 3, t("排队等待中", "Queued"));
        }, || {
            emit_transfer(events, id, name, is_upload, 0, 0, 4, t("已取消", "Cancelled"));
        })
        .await
    }

    /// Wait for a transfer slot without emitting panel events. Folder batches
    /// show every Queued row up front during pre-enumeration, so their per-file
    /// waits must not re-emit (or flash a Cancelled row for a batch cancel).
    async fn acquire_slot(
        &self,
        cancel: &AtomicBool,
    ) -> Option<tokio::sync::OwnedSemaphorePermit> {
        wait_for_slot(&self.transfer_slots, cancel, || {}, || {}).await
    }
}

/// Take a permit from `slots`, calling `queued` once if it has to wait and
/// `cancelled` if `cancel` is set while waiting (then `None`).
async fn wait_for_slot(
    slots: &Arc<tokio::sync::Semaphore>,
    cancel: &AtomicBool,
    queued: impl FnOnce(),
    cancelled: impl FnOnce(),
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    if let Ok(permit) = slots.clone().try_acquire_owned() {
        return Some(permit);
    }
    queued();
    let acquire = slots.clone().acquire_owned();
    tokio::pin!(acquire);
    loop {
        tokio::select! {
            permit = &mut acquire => return permit.ok(),
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if cancel.load(Ordering::Relaxed) {
                    cancelled();
                    return None;
                }
            }
        }
    }
}

impl std::ops::Deref for SftpLink {
    type Target = client::Handle<SftpClientHandler>;

    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl crate::ssh::HandshakeHandler for SftpClientHandler {
    fn host_key_wait(&self) -> &crate::ssh::HostKeyWait {
        &self.host_key_wait
    }
}

fn sftp_handler(session: &Session, events: &UnboundedSender<SessionEvent>) -> SftpClientHandler {
    SftpClientHandler {
        host: session.host.clone(),
        port: session.port,
        events: events.clone(),
        host_key_wait: crate::ssh::HostKeyWait::default(),
    }
}

impl Handler for SftpClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Certificates cannot be matched against known_hosts; see the client
        // handler for the same decision.
        let PublicKeyOrCertificate::PublicKey { key, .. } = server_public_key else {
            tracing::warn!(
                host = %self.host,
                port = self.port,
                "SSH server presented a host certificate; only plain host keys are supported"
            );
            return Ok(false);
        };
        Ok(
            crate::ssh::verify_host_key(
                &self.host,
                self.port,
                key,
                &self.events,
                &self.host_key_wait,
            )
            .await,
        )
    }

    async fn data(
        &mut self,
        _channel: russh::ChannelId,
        _data: &[u8],
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

// Keep format helpers and RemoteTreeNode imports live.
const _: fn() = || {
    let _ = format_size(0);
    let _ = format_mtime(0);
    let _: RemoteTreeNode;
};

#[cfg(test)]
mod transfer_event_tests {
    use super::*;
    use crate::sftp::DragTransfer;

    #[test]
    fn concurrent_drag_events_stay_ordered_through_completion() {
        let progress = DragTransfer::new("drag".into(), "files".into(), 66);
        let (events, mut received) = mpsc::unbounded_channel();
        let ready = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                let (progress, events, ready) = (&progress, &events, &ready);
                scope.spawn(move || {
                    progress.done.fetch_add(1, Ordering::Relaxed);
                    progress.emit_progress(events, true);
                    ready.wait();
                    for _ in 0..32 {
                        progress.done.fetch_add(1, Ordering::Relaxed);
                        progress.emit_progress(events, true);
                    }
                });
            }
            ready.wait();
            progress.emit_final(&events);
        });
        progress.emit_final(&events);
        progress.emit_progress(&events, true);

        let samples: Vec<_> = std::iter::from_fn(|| received.try_recv().ok())
            .map(|event| match event {
                SessionEvent::SftpTransfer { state, transferred, sampled_at, .. } =>
                    (state, transferred, sampled_at.expect("SFTP source time")),
                _ => panic!("unexpected event"),
            })
            .collect();
        assert!(samples.len() >= 3);
        assert_eq!(samples.last().unwrap().0, TRANSFER_DONE);
        assert!(samples[..samples.len() - 1].iter().all(|s| s.0 == TRANSFER_ACTIVE));
        assert!(samples.windows(2).all(|s| s[0].1 <= s[1].1 && s[0].2 <= s[1].2));
    }
}

#[cfg(test)]
mod move_into_tests {
    use super::move_destination;

    #[test]
    fn moving_into_a_sibling_folder_keeps_the_name() {
        assert_eq!(
            move_destination("/home/me/a.txt", "/home/me/logs"),
            Some("/home/me/logs/a.txt".into())
        );
        assert_eq!(
            move_destination("/home/me/logs", "/home/me/archive/2026"),
            Some("/home/me/archive/2026/logs".into())
        );
        // A trailing slash on the folder (breadcrumbs, typed paths) is fine.
        assert_eq!(
            move_destination("/srv/a.txt", "/srv/b/"),
            Some("/srv/b/a.txt".into())
        );
        // The root as the destination.
        assert_eq!(move_destination("/srv/a.txt", "/"), Some("/a.txt".into()));
    }

    #[test]
    fn dropping_where_the_entry_already_is_is_a_no_op() {
        assert_eq!(move_destination("/home/me/a.txt", "/home/me"), None);
        assert_eq!(move_destination("/home/me/a.txt", "/home/me/"), None);
        assert_eq!(move_destination("/a.txt", "/"), None);
    }

    #[test]
    fn a_folder_cannot_be_dropped_on_itself_or_a_descendant() {
        assert_eq!(move_destination("/home/me/logs", "/home/me/logs"), None);
        assert_eq!(move_destination("/home/me/logs", "/home/me/logs/old"), None);
        // A name that merely starts with the same letters is a different folder.
        assert_eq!(
            move_destination("/home/me/logs", "/home/me/logs-old"),
            Some("/home/me/logs-old/logs".into())
        );
    }
}

#[cfg(test)]
mod sanitize_tests {
    use super::{
        available_download_path, chmod_attributes, download_target_path, external_edit_local_name,
        sanitize_filename, validate_editor_text, EditorTextRejection,
        MAX_BUILTIN_EDITOR_BYTES, MAX_BUILTIN_EDITOR_LINES, MAX_BUILTIN_EDITOR_LINE_BYTES,
    };

    #[test]
    fn plain_names_pass_through() {
        assert_eq!(sanitize_filename("report.txt"), "report.txt");
        assert_eq!(sanitize_filename("my-file_v2.tar.gz"), "my-file_v2.tar.gz");
        assert_eq!(sanitize_filename("数据.csv"), "数据.csv");
        // Unix dotfiles keep their leading dot.
        assert_eq!(sanitize_filename(".bashrc"), ".bashrc");
    }

    #[test]
    fn strips_path_separators_and_traversal() {
        // base_name already strips dirs, but sanitize is defence-in-depth: the
        // result must never keep a separator that could escape the target dir.
        assert_eq!(sanitize_filename("a/b\\c"), "a_b_c");
        let traversal = sanitize_filename("../../etc/passwd");
        assert!(!traversal.contains('/') && !traversal.contains('\\'));
        let win = sanitize_filename("..\\..\\Windows\\System32");
        assert!(!win.contains('/') && !win.contains('\\'));
    }

    #[test]
    fn replaces_shell_and_windows_special_chars() {
        assert_eq!(sanitize_filename("foo&calc.exe"), "foo_calc.exe");
        assert_eq!(sanitize_filename("a|b>c<d:e?f*g"), "a_b_c_d_e_f_g");
        assert_eq!(sanitize_filename("$(whoami)"), "_(whoami)");
        assert_eq!(sanitize_filename("a`b'c"), "a_b_c");
    }

    #[test]
    fn trims_whitespace_and_trailing_dots() {
        assert_eq!(sanitize_filename("   spaced.txt  "), "spaced.txt");
        assert_eq!(sanitize_filename("name..."), "name");
        // control chars become underscores, not trimmed
        assert_eq!(sanitize_filename("a\tb"), "a_b");
    }

    #[test]
    fn neutralises_windows_reserved_device_names() {
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("nul"), "_nul");
        assert_eq!(sanitize_filename("COM1"), "_COM1");
        assert_eq!(sanitize_filename("LPT9.txt"), "_LPT9.txt"); // reserved even with ext
        assert_eq!(sanitize_filename("Aux.log"), "_Aux.log");
        // Not reserved: a name that merely starts with the same letters.
        assert_eq!(sanitize_filename("console.txt"), "console.txt");
        assert_eq!(sanitize_filename("COM10"), "COM10");
    }

    #[test]
    fn empty_or_all_bad_falls_back() {
        assert_eq!(sanitize_filename(""), "file");
        assert_eq!(sanitize_filename("   "), "file");
        assert_eq!(sanitize_filename("..."), "file");
    }

    #[test]
    fn external_edits_include_the_host_in_the_local_name() {
        assert_eq!(
            external_edit_local_name("192.168.1.10", "nginx.conf", "edit-1"),
            "192.168.1.10_edit-1_nginx.conf"
        );
        assert_ne!(
            external_edit_local_name("server-a", "nginx.conf", "edit-1"),
            external_edit_local_name("server-b", "nginx.conf", "edit-1")
        );
        assert_ne!(
            external_edit_local_name("server-a", "nginx.conf", "edit-1"),
            external_edit_local_name("server-a", "nginx.conf", "edit-2")
        );
    }

    #[test]
    fn keep_both_uses_the_first_available_numbered_name() {
        let dir = std::env::temp_dir().join(format!("meatshell-download-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let requested = download_target_path("/remote/report.txt", dir.to_str().unwrap());
        std::fs::write(&requested, b"old").unwrap();
        std::fs::write(dir.join("report (1).txt"), b"older").unwrap();

        assert_eq!(available_download_path(&requested), dir.join("report (2).txt"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chmod_attributes_do_not_reset_file_size_or_timestamps() {
        let attrs = chmod_attributes(0o640);
        assert_eq!(attrs.permissions, Some(0o640));
        assert_eq!(attrs.size, None);
        assert_eq!(attrs.atime, None);
        assert_eq!(attrs.mtime, None);
    }

    #[test]
    fn double_click_text_detection_keeps_text_and_rejects_binaries() {
        // #493: the same check decides between "open in editor" and "download".
        for text in [
            "plain\n",
            "tabs\tand\r\nCRLF",
            "中文 UTF-8 ✓\n",
            "#!/bin/sh\necho hi\n",
            "",
        ] {
            assert!(!super::has_control_bytes(text.as_bytes()), "{text:?}");
            assert_eq!(validate_editor_text(text.as_bytes().to_vec()), Ok(text.to_string()));
        }
        for binary in [
            &b"\x89PNG\r\n\x1a\n"[..],
            &b"\x7fELF\x02\x01"[..],
            &b"PK\x03\x04"[..],
            &b"text\0with nul"[..],
        ] {
            assert!(super::has_control_bytes(binary), "{binary:?}");
            assert_eq!(
                validate_editor_text(binary.to_vec()),
                Err(EditorTextRejection::Binary)
            );
        }
        // GBK text has no control bytes but is not UTF-8: downloaded, not garbled.
        let gbk = vec![0xc4, 0xe3, 0xba, 0xc3];
        assert!(!super::has_control_bytes(&gbk));
        assert_eq!(
            validate_editor_text(gbk),
            Err(EditorTextRejection::InvalidUtf8)
        );
    }

    #[test]
    fn editor_rejects_content_over_the_safe_byte_limit() {
        let bytes = vec![b'a'; MAX_BUILTIN_EDITOR_BYTES + 1];
        assert_eq!(
            validate_editor_text(bytes),
            Err(EditorTextRejection::TooLarge)
        );
    }

    #[test]
    fn editor_rejects_pathological_text_layouts() {
        let lines = vec![b'\n'; MAX_BUILTIN_EDITOR_LINES];
        assert_eq!(
            validate_editor_text(lines),
            Err(EditorTextRejection::TooManyLines)
        );
        let line = vec![b'a'; MAX_BUILTIN_EDITOR_LINE_BYTES + 1];
        assert_eq!(
            validate_editor_text(line),
            Err(EditorTextRejection::LineTooLong)
        );
    }

    #[test]
    fn editor_line_limit_is_ten_thousand_including_trailing_empty_line() {
        for newline in ["\n", "\r\n"] {
            let exact = newline.repeat(9_999);
            assert_eq!(validate_editor_text(exact.as_bytes().to_vec()), Ok(exact.clone()));
            let over = format!("{exact}{newline}");
            assert_eq!(validate_editor_text(over.into_bytes()),
                Err(EditorTextRejection::TooManyLines));
        }
    }

    #[test]
    fn editor_accepts_regular_utf8_text_within_limits() {
        assert_eq!(
            validate_editor_text("第一行\nsecond line\n".as_bytes().to_vec()),
            Ok("第一行\nsecond line\n".into())
        );
    }
}

#[cfg(test)]
mod owner_cache_tests {
    use super::*;

    fn entry(uid: Option<u32>, gid: Option<u32>) -> RemoteEntry {
        RemoteEntry {
            name: "f".into(),
            full_path: "/f".into(),
            is_dir: false,
            size: 0,
            modified: 0,
            mode: 0o644,
            permissions_mode: 0o100644,
            uid,
            gid,
            owner: None,
            group: None,
            file_type: "file".into(),
        }
    }

    #[test]
    fn apply_fills_names_from_cache_and_reports_complete() {
        let mut cache = OwnerNameCache::default();
        cache.owners.insert(1000, "www-data".into());
        cache.groups.insert(1000, "www-data".into());

        let mut entries = vec![entry(Some(1000), Some(1000))];
        let need = cache.apply(&mut entries);

        assert!(need.is_complete());
        assert_eq!(entries[0].owner.as_deref(), Some("www-data"));
        assert_eq!(entries[0].group.as_deref(), Some("www-data"));
    }

    #[test]
    fn apply_requests_only_unknown_ids() {
        let mut cache = OwnerNameCache::default();
        cache.owners.insert(0, "root".into());

        let mut entries = vec![entry(Some(0), Some(33)), entry(Some(1000), Some(33))];
        let need = cache.apply(&mut entries);

        assert!(!need.is_complete());
        assert_eq!(need.uids, vec![1000]);
        assert_eq!(need.gids, vec![33]);
        assert_eq!(entries[0].owner.as_deref(), Some("root"));
        assert_eq!(entries[0].group.as_deref(), None);
        assert_eq!(entries[1].owner.as_deref(), None);
    }

    #[test]
    fn miss_counts_as_resolved_so_getent_is_skipped() {
        let mut cache = OwnerNameCache::default();
        cache.owner_miss.insert(4242);
        cache.group_miss.insert(4242);

        let mut entries = vec![entry(Some(4242), Some(4242))];
        let need = cache.apply(&mut entries);

        assert!(need.is_complete());
        assert_eq!(entries[0].owner, None);
        assert_eq!(entries[0].group, None);
    }

    #[test]
    fn full_lookup_treats_unknown_ids_as_blanks_without_remote() {
        let mut cache = OwnerNameCache::default();
        cache.absorb_full_lookup(
            HashMap::from([(0, "root".to_string())]),
            HashMap::from([(0, "root".to_string())]),
        );

        let mut entries = vec![entry(Some(0), Some(0)), entry(Some(9999), Some(9999))];
        let need = cache.apply(&mut entries);

        // 0 resolves from the dump; 9999 is a real miss after a full dump and
        // must NOT queue another getent (UI stays blank).
        assert!(need.is_complete());
        assert_eq!(entries[0].owner.as_deref(), Some("root"));
        assert_eq!(entries[1].owner, None);
        assert_eq!(entries[1].group, None);
    }

    #[test]
    fn absorb_resolved_stores_names_and_negative_caches_missing_ids() {
        let mut cache = OwnerNameCache::default();
        let need = OwnerLookupNeed {
            uids: vec![0, 9999],
            gids: vec![0, 9999],
        };
        let mut owners = HashMap::new();
        owners.insert(0, "root".to_string());
        let mut groups = HashMap::new();
        groups.insert(0, "root".to_string());
        cache.absorb_resolved(&need, owners, groups);

        assert_eq!(cache.owners.get(&0).map(String::as_str), Some("root"));
        assert!(cache.owner_miss.contains(&9999));
        assert_eq!(cache.groups.get(&0).map(String::as_str), Some("root"));
        assert!(cache.group_miss.contains(&9999));

        let mut entries = vec![entry(Some(0), Some(0)), entry(Some(9999), Some(9999))];
        let need = cache.apply(&mut entries);
        assert!(need.is_complete());
    }

    #[test]
    fn absorb_replaces_miss_when_name_appears_later() {
        let mut cache = OwnerNameCache::default();
        cache.owner_miss.insert(7);
        cache.absorb_resolved(
            &OwnerLookupNeed {
                uids: vec![7],
                gids: vec![],
            },
            HashMap::from([(7, "alice".to_string())]),
            HashMap::new(),
        );
        assert!(!cache.owner_miss.contains(&7));
        assert_eq!(cache.owners.get(&7).map(String::as_str), Some("alice"));
    }

    #[test]
    fn failed_lookup_shape_does_not_mark_miss_via_empty_absorb() {
        // Documented contract: callers must not absorb a failed lookup. A
        // successful parse with zero names for a requested id *does* mark miss.
        let mut cache = OwnerNameCache::default();
        cache.absorb_resolved(
            &OwnerLookupNeed {
                uids: vec![5],
                gids: vec![],
            },
            HashMap::new(),
            HashMap::new(),
        );
        assert!(cache.owner_miss.contains(&5));
    }

    #[test]
    fn parse_owner_lookup_output_splits_passwd_and_group() {
        let output = "\
root:x:0:0:root:/root:/bin/bash
www-data:x:33:33:www-data:/var/www:/usr/sbin/nologin
--MEATSHELL-GROUPS--
root:x:0:
www-data:x:33:
";
        let (owners, groups) = parse_owner_lookup_output(output);
        assert_eq!(owners.get(&0).map(String::as_str), Some("root"));
        assert_eq!(owners.get(&33).map(String::as_str), Some("www-data"));
        assert_eq!(groups.get(&0).map(String::as_str), Some("root"));
        assert_eq!(groups.get(&33).map(String::as_str), Some("www-data"));
    }

    #[test]
    fn parse_owner_lookup_output_ignores_malformed_lines() {
        let output = "\
not-a-passwd-line
ghost:x:notanumber:0:a:b:c
--MEATSHELL-GROUPS--
also-bad
";
        let (owners, groups) = parse_owner_lookup_output(output);
        assert!(owners.is_empty());
        assert!(groups.is_empty());
    }

    #[test]
    fn second_apply_after_absorb_needs_no_remote_lookup() {
        // Simulates the warm path: first listing discovers 1000, later listings
        // must return `is_complete` so publish paints names in one shot.
        let mut cache = OwnerNameCache::default();
        let mut first = vec![entry(Some(1000), Some(1000))];
        let need = cache.apply(&mut first);
        assert!(!need.is_complete());
        cache.absorb_resolved(
            &need,
            HashMap::from([(1000, "alice".to_string())]),
            HashMap::from([(1000, "staff".to_string())]),
        );
        cache.apply(&mut first);
        assert_eq!(first[0].owner.as_deref(), Some("alice"));
        assert_eq!(first[0].group.as_deref(), Some("staff"));

        let mut second = vec![entry(Some(1000), Some(1000)), entry(Some(1000), Some(1000))];
        let need = cache.apply(&mut second);
        assert!(need.is_complete());
        assert!(second.iter().all(|e| e.owner.as_deref() == Some("alice")));
    }
}

#[cfg(test)]
mod sftp_error_hint_tests {
    use super::friendly_sftp_error;

    /// #645: a router without an SFTP server (OpenWrt's default) refuses the
    /// subsystem; the hint names the package to install instead of only
    /// talking about permissions.
    #[test]
    fn a_refused_subsystem_names_the_sftp_server_package() {
        let err = anyhow::anyhow!("failed to request subsystem sftp: administratively prohibited");
        let message = friendly_sftp_error(&err);
        assert!(
            message.contains("openssh-sftp-server"),
            "unexpected hint: {message}"
        );
    }
}
