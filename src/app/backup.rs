//! Settings → Backup & restore (#604): export the profile to one file or to
//! WebDAV, and restore it with a preview of what will change.
//!
//! Key derivation, file and network I/O run on a worker thread. Results come
//! back through `upgrade_in_event_loop`; a loaded backup is handed over in
//! `INCOMING` and picked up by the window's `backup-worker-done` callback, which
//! owns the window's pending restore.

use super::*;

use crate::config::{build_backup, BackupPreview, BackupScope, LoadedBackup, DEFAULT_KDF};
use zeroize::Zeroizing;

/// File name used next to the WebDAV connections file.
const WEBDAV_BACKUP_NAME: &str = "meatshell-backup.json";
const MAX_BACKUP_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// A backup the worker produced, and an error to show if it failed. The
/// backup comes back even on a failed unlock so the user can try again.
type Incoming = (Option<LoadedBackup>, Option<String>);

thread_local! {
    static INCOMING: RefCell<Option<Incoming>> = const { RefCell::new(None) };
}

fn hand_over(weak: slint::Weak<AppWindow>, incoming: Incoming) {
    let _ = weak.upgrade_in_event_loop(move |w| {
        INCOMING.with(|slot| *slot.borrow_mut() = Some(incoming));
        w.invoke_backup_worker_done();
    });
}

/// Where the backup lives on the user's WebDAV server: beside the connections
/// file the WebDAV page already points at.
pub(super) fn webdav_backup_location(url: &str, remote_path: &str) -> (String, String) {
    let base = url.trim().trim_end_matches('/');
    if base.ends_with(".json") {
        let dir = base.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(base);
        return (dir.to_string(), WEBDAV_BACKUP_NAME.to_string());
    }
    let remote = remote_path.trim().trim_start_matches('/');
    match remote.rsplit_once('/') {
        Some((dir, _)) => (base.to_string(), format!("{dir}/{WEBDAV_BACKUP_NAME}")),
        None => (base.to_string(), WEBDAV_BACKUP_NAME.to_string()),
    }
}

struct WebDav {
    url: String,
    remote: String,
    username: String,
    password: Zeroizing<String>,
    accept_invalid_certs: bool,
}

fn webdav_target(store: &ConfigStore) -> std::result::Result<WebDav, String> {
    if !store.webdav_enabled() || store.webdav_url().trim().is_empty() {
        return Err(t(
            "请先在「WebDAV」页填写并启用 WebDAV",
            "set up and enable WebDAV on the WebDAV page first",
        )
        .to_string());
    }
    let (url, remote) = webdav_backup_location(store.webdav_url(), store.webdav_remote_path());
    Ok(WebDav {
        url,
        remote,
        username: store.webdav_username().to_string(),
        password: Zeroizing::new(store.webdav_password().to_string()),
        accept_invalid_certs: store.webdav_accept_invalid_certs(),
    })
}

fn inventory_text(store: &ConfigStore) -> String {
    let inv = store.backup_inventory();
    if crate::i18n::is_en() {
        format!(
            "This profile has {} connections, {} groups, {} saved logins and {} quick commands.",
            inv.sessions, inv.groups, inv.credentials, inv.quick_commands
        )
    } else {
        format!(
            "当前共有 {} 个连接、{} 个分组、{} 个已保存身份、{} 条快捷命令。",
            inv.sessions, inv.groups, inv.credentials, inv.quick_commands
        )
    }
}

fn scope_from(w: &AppWindow) -> BackupScope {
    BackupScope {
        connections: w.get_backup_connections(),
        credentials: w.get_backup_credentials(),
        quick_commands: w.get_backup_quick(),
        preferences: w.get_backup_prefs(),
        secrets: w.get_backup_secrets(),
    }
}

/// Check the form on the UI thread so mistakes show at once.
fn export_inputs(
    w: &AppWindow,
) -> std::result::Result<(BackupScope, Option<Zeroizing<String>>), String> {
    let scope = scope_from(w);
    if !(scope.connections || scope.credentials || scope.quick_commands || scope.preferences) {
        return Err(t(
            "请至少选择一项要备份的内容",
            "choose at least one kind of data to back up",
        )
        .into());
    }
    if !scope.secrets {
        return Ok((scope, None));
    }
    let first = Zeroizing::new(w.get_backup_passphrase().to_string());
    let second = Zeroizing::new(w.get_backup_passphrase2().to_string());
    if first.chars().count() < crate::config::MIN_PASSPHRASE_CHARS {
        return Err(t(
            "口令至少 8 个字符",
            "the passphrase needs at least 8 characters",
        )
        .into());
    }
    if *first != *second {
        return Err(t("两次输入的口令不一致", "the passphrases do not match").into());
    }
    Ok((scope, Some(first)))
}

fn counts_line(label: &str, c: crate::config::ItemCounts) -> String {
    if crate::i18n::is_en() {
        format!(
            "{label}: {} new, {} conflicting, {} unchanged",
            c.new, c.conflict, c.unchanged
        )
    } else {
        format!(
            "{label}：新增 {}，冲突 {}，相同 {}",
            c.new, c.conflict, c.unchanged
        )
    }
}

fn preview_text(p: &BackupPreview) -> String {
    let en = crate::i18n::is_en();
    let mut lines = Vec::new();
    let created = chrono::DateTime::parse_from_rfc3339(&p.created_at)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| p.created_at.clone());
    lines.push(if en {
        format!("Backup from {created} · MeatShell {}", p.app_version)
    } else {
        format!("备份时间 {created} · MeatShell {}", p.app_version)
    });
    if p.scope.connections {
        lines.push(counts_line(t("连接", "Connections"), p.sessions));
    }
    if p.scope.credentials {
        lines.push(counts_line(t("已保存身份", "Saved logins"), p.credentials));
    }
    if p.scope.quick_commands {
        lines.push(counts_line(
            t("快捷命令", "Quick commands"),
            p.quick_commands,
        ));
    }
    if p.new_groups > 0 {
        lines.push(if en {
            format!("Groups: {} new", p.new_groups)
        } else {
            format!("分组：新增 {}", p.new_groups)
        });
    }
    if p.scope.preferences {
        lines.push(
            if p.preferences_differ {
                t(
                    "偏好设置：与当前不同（冲突）",
                    "Preferences: differ from yours (conflict)",
                )
            } else {
                t("偏好设置：与当前相同", "Preferences: same as yours")
            }
            .to_string(),
        );
    }
    lines.push(
        if !p.scope.secrets {
            t(
                "密码与私钥：备份中未包含，本机已有的会保留",
                "Passwords and keys: not in this backup; the ones on this computer are kept",
            )
        } else if p.secrets_locked {
            t(
                "密码与私钥：已加密，输入口令解锁后才会恢复",
                "Passwords and keys: encrypted; unlock with the passphrase to restore them",
            )
        } else {
            t(
                "密码与私钥：已解锁，将一并恢复",
                "Passwords and keys: unlocked and will be restored",
            )
        }
        .to_string(),
    );
    if !p.conflict_names.is_empty() {
        const SHOWN: usize = 8;
        let mut names = p
            .conflict_names
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("、");
        if p.conflict_names.len() > SHOWN {
            names.push_str(&if en {
                format!(" and {} more", p.conflict_names.len() - SHOWN)
            } else {
                format!(" 等 {} 项", p.conflict_names.len())
            });
        }
        lines.push(if en {
            format!("Conflicts: {names}")
        } else {
            format!("冲突项：{names}")
        });
    }
    lines.join("\n")
}

fn show_preview(w: &AppWindow, store: &ConfigStore, backup: &LoadedBackup) {
    match store.preview_backup(backup) {
        Ok(preview) => {
            w.set_restore_loaded(true);
            w.set_restore_locked(preview.secrets_locked);
            w.set_restore_conflicts(preview.conflicts() as i32);
            w.set_restore_preview(preview_text(&preview).into());
        }
        Err(e) => {
            w.set_restore_loaded(false);
            w.set_backup_status(format!("{}: {e}", t("无法读取备份", "cannot read backup")).into());
        }
    }
}

fn clear_restore(w: &AppWindow) {
    w.set_restore_loaded(false);
    w.set_restore_locked(false);
    w.set_restore_conflicts(0);
    w.set_restore_preview(SharedString::new());
    w.set_restore_passphrase(SharedString::new());
    w.set_restore_overwrite(false);
}

fn read_backup_file(path: &std::path::Path) -> Result<String> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_BACKUP_FILE_BYTES {
        anyhow::bail!("not a backup file, or larger than 32 MiB");
    }
    let bytes = std::fs::read(path)?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("backup file must be UTF-8 JSON"))
}

fn write_backup_file(path: &std::path::Path, raw: &str) -> Result<()> {
    std::fs::write(path, raw)?;
    // The file may hold sealed secrets and always holds hosts and users.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub(super) fn wire_backup(ctx: &WinCtx) {
    let WinCtx {
        store,
        registry,
        window,
        ..
    } = ctx;
    let pending: Rc<RefCell<Option<LoadedBackup>>> = Rc::new(RefCell::new(None));

    window.set_backup_inventory(inventory_text(&store.borrow()).into());
    {
        let weak = window.as_weak();
        let store = store.clone();
        window.on_backup_page_opened(move || {
            if let Some(w) = weak.upgrade() {
                w.set_backup_inventory(inventory_text(&store.borrow()).into());
            }
        });
    }

    // Export to a file.
    {
        let weak = window.as_weak();
        let store = store.clone();
        window.on_backup_export_file(move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_backup_busy() {
                return;
            }
            let (scope, passphrase) = match export_inputs(&w) {
                Ok(inputs) => inputs,
                Err(msg) => return w.set_backup_status(msg.into()),
            };
            let name = format!(
                "meatshell-backup-{}.json",
                chrono::Local::now().format("%Y%m%d")
            );
            let Some(path) = DialogOwner::of_weak(&weak)
                .file()
                .set_file_name(&name)
                .add_filter("JSON", &["json"])
                .save_file()
            else {
                return;
            };
            let config = store.borrow().backup_source();
            w.set_backup_busy(true);
            w.set_backup_status(t("正在生成备份…", "creating backup…").into());
            let weak = weak.clone();
            std::thread::spawn(move || {
                let res = build_backup(
                    &config,
                    scope,
                    passphrase.as_deref().map(String::as_str),
                    DEFAULT_KDF,
                )
                .and_then(|raw| write_backup_file(&path, &raw));
                drop(config);
                let (msg, ok) = match res {
                    Ok(()) => (
                        format!("{}: {}", t("备份已保存", "backup saved"), path.display()),
                        true,
                    ),
                    Err(e) => (format!("{}: {e}", t("备份失败", "backup failed")), false),
                };
                let _ = weak.upgrade_in_event_loop(move |w| finish_export(&w, msg, ok));
            });
        });
    }

    // Export to WebDAV.
    {
        let weak = window.as_weak();
        let store = store.clone();
        window.on_backup_export_webdav(move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_backup_busy() {
                return;
            }
            let (scope, passphrase) = match export_inputs(&w) {
                Ok(inputs) => inputs,
                Err(msg) => return w.set_backup_status(msg.into()),
            };
            let dav = match webdav_target(&store.borrow()) {
                Ok(dav) => dav,
                Err(msg) => return w.set_backup_status(msg.into()),
            };
            let config = store.borrow().backup_source();
            w.set_backup_busy(true);
            w.set_backup_status(t("正在上传备份…", "uploading backup…").into());
            let weak = weak.clone();
            std::thread::spawn(move || {
                let res = build_backup(
                    &config,
                    scope,
                    passphrase.as_deref().map(String::as_str),
                    DEFAULT_KDF,
                )
                .and_then(|raw| {
                    webdav_put_json(
                        &dav.url,
                        &dav.remote,
                        &dav.username,
                        &dav.password,
                        dav.accept_invalid_certs,
                        raw,
                    )
                });
                drop(config);
                let (msg, ok) = match res {
                    Ok(()) => (
                        format!("{}: {}", t("备份已上传", "backup uploaded"), dav.remote),
                        true,
                    ),
                    Err(e) => (format!("{}: {e}", t("上传失败", "upload failed")), false),
                };
                let _ = weak.upgrade_in_event_loop(move |w| finish_export(&w, msg, ok));
            });
        });
    }

    // Load a backup from a file.
    {
        let weak = window.as_weak();
        window.on_restore_open_file(move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_backup_busy() {
                return;
            }
            let Some(path) = DialogOwner::of_weak(&weak)
                .file()
                .add_filter("JSON", &["json"])
                .pick_file()
            else {
                return;
            };
            w.set_backup_busy(true);
            w.set_backup_status(t("正在读取备份…", "reading backup…").into());
            let weak = weak.clone();
            std::thread::spawn(move || {
                let res = read_backup_file(&path).and_then(|raw| LoadedBackup::parse(&raw));
                hand_over(
                    weak,
                    match res {
                        Ok(backup) => (Some(backup), None),
                        Err(e) => (
                            None,
                            Some(format!("{}: {e}", t("无法读取备份", "cannot read backup"))),
                        ),
                    },
                );
            });
        });
    }

    // Load a backup from WebDAV.
    {
        let weak = window.as_weak();
        let store = store.clone();
        window.on_restore_from_webdav(move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_backup_busy() {
                return;
            }
            let dav = match webdav_target(&store.borrow()) {
                Ok(dav) => dav,
                Err(msg) => return w.set_backup_status(msg.into()),
            };
            w.set_backup_busy(true);
            w.set_backup_status(t("正在下载备份…", "downloading backup…").into());
            let weak = weak.clone();
            std::thread::spawn(move || {
                let res = webdav_get_json(
                    &dav.url,
                    &dav.remote,
                    &dav.username,
                    &dav.password,
                    dav.accept_invalid_certs,
                )
                .and_then(|raw| LoadedBackup::parse(&raw));
                hand_over(
                    weak,
                    match res {
                        Ok(backup) => (Some(backup), None),
                        Err(e) => (
                            None,
                            Some(format!("{}: {e}", t("下载失败", "download failed"))),
                        ),
                    },
                );
            });
        });
    }

    // A worker finished loading or unlocking.
    {
        let weak = window.as_weak();
        let store = store.clone();
        let pending = pending.clone();
        window.on_backup_worker_done(move || {
            let Some(w) = weak.upgrade() else { return };
            let Some((backup, error)) = INCOMING.with(|slot| slot.borrow_mut().take()) else {
                return;
            };
            w.set_backup_busy(false);
            w.set_backup_status(error.unwrap_or_default().into());
            match backup {
                Some(backup) => {
                    show_preview(&w, &store.borrow(), &backup);
                    *pending.borrow_mut() = Some(backup);
                }
                None => {
                    *pending.borrow_mut() = None;
                    clear_restore(&w);
                }
            }
        });
    }

    // Unlock the backup's secrets (slow key derivation: off the UI thread).
    {
        let weak = window.as_weak();
        let pending = pending.clone();
        window.on_restore_unlock(move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_backup_busy() {
                return;
            }
            let Some(mut backup) = pending.borrow_mut().take() else {
                return;
            };
            let passphrase = Zeroizing::new(w.get_restore_passphrase().to_string());
            w.set_restore_passphrase(SharedString::new());
            w.set_backup_busy(true);
            w.set_backup_status(t("正在解锁…", "unlocking…").into());
            let weak = weak.clone();
            std::thread::spawn(move || {
                let error = backup
                    .unlock(&passphrase)
                    .err()
                    .map(|e| format!("{}: {e}", t("解锁失败", "unlock failed")));
                hand_over(weak, (Some(backup), error));
            });
        });
    }

    // Restore what the preview showed.
    {
        let weak = window.as_weak();
        let store = store.clone();
        let registry = registry.clone();
        let pending = pending.clone();
        window.on_restore_apply(move |overwrite: bool| {
            let Some(w) = weak.upgrade() else { return };
            let Some(backup) = pending.borrow_mut().take() else {
                return;
            };
            let res = store.borrow_mut().restore_backup(&backup, overwrite);
            match res {
                Ok(summary) => {
                    clear_restore(&w);
                    let mut msg = if crate::i18n::is_en() {
                        format!(
                            "Restored: {} added, {} overwritten, {} kept as they were",
                            summary.added, summary.overwritten, summary.kept
                        )
                    } else {
                        format!(
                            "已恢复：新增 {}，覆盖 {}，保留 {}",
                            summary.added, summary.overwritten, summary.kept
                        )
                    };
                    if summary.preferences_restored {
                        msg.push_str(t(
                            "。部分偏好设置需重启 MeatShell 后生效",
                            ". Some preferences take effect after restarting MeatShell",
                        ));
                    }
                    w.set_backup_status(msg.into());
                    w.set_backup_inventory(inventory_text(&store.borrow()).into());
                    // Sessions, theme and most settings, in every window.
                    registry.broadcast_config_changed();
                    super::credentials::refresh_settings(&w, &store.borrow());
                    w.set_quick_commands(quick_cmd_model(
                        &store.borrow(),
                        &std::collections::HashSet::new(),
                    ));
                }
                Err(e) => {
                    // Nothing changed; the preview stays so the user can retry.
                    w.set_backup_status(format!("{}: {e}", t("恢复失败", "restore failed")).into());
                    *pending.borrow_mut() = Some(backup);
                }
            }
        });
    }

    {
        let weak = window.as_weak();
        let pending = pending.clone();
        window.on_restore_cancel(move || {
            *pending.borrow_mut() = None;
            if let Some(w) = weak.upgrade() {
                clear_restore(&w);
                w.set_backup_status(SharedString::new());
            }
        });
    }
}

fn finish_export(w: &AppWindow, msg: String, ok: bool) {
    w.set_backup_busy(false);
    w.set_backup_status(msg.into());
    if ok {
        w.set_backup_passphrase(SharedString::new());
        w.set_backup_passphrase2(SharedString::new());
    }
}

#[cfg(test)]
mod tests {
    use super::webdav_backup_location;

    #[test]
    fn webdav_backup_sits_next_to_the_connections_file() {
        assert_eq!(
            webdav_backup_location("https://nas:5006/all/", "meatshell-connections.json"),
            (
                "https://nas:5006/all".into(),
                "meatshell-backup.json".into()
            )
        );
        assert_eq!(
            webdav_backup_location("https://nas:5006", "all/meatshell-connections.json"),
            (
                "https://nas:5006".into(),
                "all/meatshell-backup.json".into()
            )
        );
        assert_eq!(
            webdav_backup_location("https://dav.example.invalid/x/conn.json", ""),
            (
                "https://dav.example.invalid/x".into(),
                "meatshell-backup.json".into()
            )
        );
    }
}
