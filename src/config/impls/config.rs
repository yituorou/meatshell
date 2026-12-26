//! Session / application configuration.
//!
//! Persists a simple JSON file in the app's data directory. Resolution is
//! **portable-first** (#141): a `config/` folder next to the executable is
//! preferred so the whole app can ride along on a USB stick and never litters
//! the user profile. When the executable lives somewhere read-only (a
//! system-wide install under Program Files / `/usr`), it falls back to the
//! per-user OS config dir (e.g. `%APPDATA%/meatshell`, `~/.config/meatshell`),
//! which is also where every pre-0.4.15 version stored its data — so existing
//! installs keep working untouched. See [`data_dir`].
//!
//! A macOS `.app` bundle is never treated as portable (#587): writing into
//! `Contents/MacOS/` breaks the bundle's code signature (`ipc.sock` is a
//! resource type the seal rejects) and every upgrade replaces the bundle, so
//! data there would be lost. A bundled build always uses
//! `~/Library/Application Support/dev.meatshell.meatshell`.
//!
//! ## Password encryption
//!
//! Passwords are **not** stored in plaintext.  On first launch a random
//! 256-bit key is written to `secret.key` in the same config directory
//! (mode `0600` on Unix).  Every non-empty password is then encrypted with
//! **ChaCha20-Poly1305** (a random 96-bit nonce per value) and stored as
//!
//! ```text
//! enc:v1:<base64url(nonce_12_bytes || ciphertext)>
//! ```
//!
//! Legacy plaintext passwords (from older installs) are left untouched in
//! memory and silently re-encrypted the next time the config is saved.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit},
    ChaCha20Poly1305,
};
use directories::ProjectDirs;
use rand::rngs::OsRng;
#[cfg(test)]
use uuid::Uuid;

use super::structs::*;

#[path = "import.rs"]
mod import;
#[path = "backup.rs"]
mod backup;
pub(crate) use backup::*;

// ── Data directory resolution (portable-first, #141) ──────────────────────────
//
// All user data — sessions.json, secret.key, known_hosts, error.log — lives in
// ONE directory resolved here, and `errlog` / `known_hosts` route through it too.

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static PINNED_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The single directory holding all user data (sessions, encryption key,
/// known_hosts, error.log). Resolved once and cached; any one-time migration
/// from the legacy per-user dir runs exactly once.
///
/// Portable-first: prefers a `config/` folder beside the executable, falling
/// back to the per-user OS config dir when the exe dir is read-only (#141).
pub fn data_dir() -> PathBuf {
    DATA_DIR.get_or_init(resolve_data_dir).clone()
}

/// Directory for diagnostic logs (`error.log`). Kept *separate* from the config
/// dir so logs don't clutter user data: portable-first → a `log/` folder beside
/// the executable (a sibling of `config/`). On Windows, the fallback is
/// `%APPDATA%/meatshell/meatshell/log/log`, outside the config directory
/// (#log-dir).
pub fn log_dir() -> PathBuf {
    if let Some(dir) = PINNED_DATA_DIR.get() {
        let log = dir.join("log");
        let _ = fs::create_dir_all(&log);
        return log;
    }
    // Portable: <exe_dir>/log, sibling of the portable config/ folder.
    if let Some(parent) = portable_base_dir() {
        let log = parent.join("log");
        if fs::create_dir_all(&log).is_ok() && dir_is_writable(&log) {
            return log;
        }
    }
    // Resolve independently from portable configuration storage.
    let dir = user_log_dir();
    let _ = fs::create_dir_all(&dir);
    dir
}

fn user_log_dir() -> PathBuf {
    let config = legacy_data_dir().unwrap_or_else(|| std::env::temp_dir().join("meatshell"));
    user_log_dir_from_config(&config, cfg!(target_os = "windows"))
}

fn user_log_dir_from_config(config: &Path, windows: bool) -> PathBuf {
    if windows {
        if let Some(base) = config.parent() {
            return base.join("log").join("log");
        }
    }
    config.join("log")
}

/// Pre-0.4.15 location: the per-user OS config dir
/// (`%APPDATA%/meatshell`, `~/.config/meatshell`, …).
fn legacy_data_dir() -> Option<PathBuf> {
    ProjectDirs::from("dev", "meatshell", "meatshell").map(|d| d.config_dir().to_path_buf())
}

/// Portable location: a `config/` folder beside the executable.
fn portable_data_dir() -> Option<PathBuf> {
    Some(portable_base_dir()?.join("config"))
}

/// The folder a portable install keeps `config/` and `log/` in: the
/// executable's own folder, except inside a macOS `.app` bundle, which must
/// stay read-only (#587).
fn portable_base_dir() -> Option<PathBuf> {
    let exe = installed_exe()?;
    if app_bundle_of(&exe).is_some() {
        return None;
    }
    Some(exe.parent()?.to_path_buf())
}

/// The executable's real location, with symlinks resolved (#588). Started
/// through a link such as `/usr/local/bin/meatshell` (a common way to put
/// `meatshell mcp serve` on PATH), `current_exe` can report the link itself;
/// every path derived from it would then point at a second, stale profile
/// beside the link instead of the installation's own one.
fn installed_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(resolve_exe_link(&exe).unwrap_or(exe))
}

#[cfg(not(windows))]
fn resolve_exe_link(exe: &Path) -> Option<PathBuf> {
    exe.canonicalize().ok()
}

/// Windows canonical paths come back in `\\?\` form; keep the plain
/// drive-letter form the rest of the app prints and compares. Anything else
/// (a UNC share) keeps the path as launched.
#[cfg(windows)]
fn resolve_exe_link(exe: &Path) -> Option<PathBuf> {
    let real = exe.canonicalize().ok()?;
    let plain = real.to_str()?.strip_prefix(r"\\?\")?;
    let bytes = plain.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    Some(PathBuf::from(plain))
}

/// The data dir when it was chosen implicitly (no `--data-dir`,
/// `MEATSHELL_DATA_DIR` or sidecar). Automation reports it so an MCP client
/// can tell which profile it is reading (#588); an explicitly selected
/// profile, which the HTTP transport always uses, is not echoed back.
pub fn implicit_data_dir() -> Option<PathBuf> {
    PINNED_DATA_DIR.get().is_none().then(data_dir)
}

/// The `.app` bundle an executable at `<bundle>.app/Contents/MacOS/<exe>`
/// belongs to.
fn app_bundle_of(exe: &Path) -> Option<&Path> {
    exe.parent()
        .filter(|dir| dir.file_name().is_some_and(|n| n == "MacOS"))
        .and_then(Path::parent)
        .filter(|dir| dir.file_name().is_some_and(|n| n == "Contents"))
        .and_then(Path::parent)
        .filter(|dir| dir.extension().is_some_and(|ext| ext == "app"))
}

/// True when `path` is inside some `<name>.app/Contents/` tree.
fn is_inside_app_bundle(path: &Path) -> bool {
    path.ancestors().any(|dir| {
        dir.extension().is_some_and(|ext| ext == "app") && path.starts_with(dir.join("Contents"))
    })
}

/// Builds before #587 kept their data in `<bundle>.app/Contents/MacOS/config`.
/// If that folder still exists, carry its data over to the per-user dir: the
/// whole profile when the per-user dir has no `sessions.json` yet, and any
/// `known_hosts` entries it lacks (the old mirror only copied `known_hosts`
/// when sessions were saved). The bundle copy is left in place, untouched.
fn migrate_from_app_bundle(bundle_config: &Path, user_dir: &Path) {
    if !bundle_config.is_dir() || bundle_config == user_dir {
        return;
    }
    let _ = fs::create_dir_all(user_dir);
    restore_user_backup_if_needed(user_dir, bundle_config);
    merge_known_hosts(&bundle_config.join("known_hosts"), &user_dir.join("known_hosts"));
}

/// Append to `dst` every line of `src` it does not already contain.
fn merge_known_hosts(src: &Path, dst: &Path) {
    let Ok(incoming) = fs::read_to_string(src) else {
        return;
    };
    let existing = fs::read_to_string(dst).unwrap_or_default();
    let known: std::collections::HashSet<&str> = existing.lines().map(str::trim).collect();
    let missing: Vec<&str> = incoming
        .lines()
        .filter(|line| !line.trim().is_empty() && !known.contains(line.trim()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let mut merged = existing;
    if !merged.is_empty() && !merged.ends_with('\n') {
        merged.push('\n');
    }
    for line in &missing {
        merged.push_str(line);
        merged.push('\n');
    }
    match fs::write(dst, merged) {
        Ok(()) => tracing::info!(
            "merged {} known_hosts entries from {}",
            missing.len(),
            src.display()
        ),
        Err(e) => tracing::warn!("failed to merge {} into {}: {e}", src.display(), dst.display()),
    }
}

/// Startup diagnostics for a data dir that cannot work well (#587).
fn warn_if_unsuitable(dir: &Path) {
    if is_inside_app_bundle(dir) {
        tracing::warn!(
            "data dir {} is inside an .app bundle: writing there breaks code signing and an upgrade replaces it",
            dir.display()
        );
    } else if !dir_is_writable(dir) {
        tracing::warn!("data dir {} is not writable; settings and sessions cannot be saved", dir.display());
    } else if PINNED_DATA_DIR.get().is_none() && is_on_search_path(dir) {
        tracing::warn!(
            "data dir {} sits in a folder on PATH: package managers may clean it up, and an app installed elsewhere keeps a separate profile",
            dir.display()
        );
    }
}

/// True when the folder holding `dir` (the portable install folder) is one of
/// the `PATH` entries, like `/usr/local/bin` (#588).
fn is_on_search_path(dir: &Path) -> bool {
    let Some(parent) = dir.parent() else {
        return false;
    };
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    path_list_contains(&path, parent)
}

fn path_list_contains(path_var: &std::ffi::OsStr, folder: &Path) -> bool {
    let same = |a: &Path, b: &Path| {
        a == b
            || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
    };
    std::env::split_paths(path_var).any(|entry| !entry.as_os_str().is_empty() && same(&entry, folder))
}

/// True only if we can actually create and write a file in `dir` — Program Files
/// and other system locations can reject writes even when the dir appears to
/// exist, so a real write probe is the reliable test.
fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".write_probe_{}", std::process::id()));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn resolve_data_dir() -> PathBuf {
    let dir = resolve_data_dir_inner();
    warn_if_unsuitable(&dir);
    dir
}

fn resolve_data_dir_inner() -> PathBuf {
    if let Some(dir) = PINNED_DATA_DIR.get() {
        return dir.clone();
    }
    let legacy = legacy_data_dir();

    // A bundled macOS build skips the portable dir entirely (see
    // `portable_base_dir`); pick up what an older build left in the bundle.
    if let (Some(exe), Some(user_dir)) = (installed_exe(), legacy.as_ref()) {
        if let Some(exe_dir) = app_bundle_of(&exe).and(exe.parent()) {
            migrate_from_app_bundle(&exe_dir.join("config"), user_dir);
        }
    }

    if let Some(portable) = portable_data_dir() {
        // Already a portable install → keep using it (nothing to migrate).
        if portable.exists() && dir_is_writable(&portable) {
            return portable;
        }
        // Otherwise try to claim the portable dir. This succeeds only where the
        // exe directory is writable (i.e. not a Program Files / system install),
        // which is exactly when portable mode makes sense.
        if fs::create_dir_all(&portable).is_ok() && dir_is_writable(&portable) {
            if let Some(ref legacy) = legacy {
                migrate_legacy(legacy, &portable);
            }
            return portable;
        }
    }

    // Fall back to the legacy per-user dir (also the pre-0.4.15 location). Last
    // resort: a temp dir, so the app still launches if neither is available.
    let dir = legacy.unwrap_or_else(|| std::env::temp_dir().join("meatshell"));
    let _ = fs::create_dir_all(&dir);
    dir
}

/// On the first launch that lands on the portable dir, copy user data over from
/// the legacy per-user dir so upgrading users keep their saved sessions. The
/// originals are left in place (copy, not move) as a safety net, and existing
/// destination files are never overwritten (#141).
fn migrate_legacy(legacy: &Path, portable: &Path) {
    if legacy == portable {
        return;
    }
    for name in ["sessions.json", "secret.key", "known_hosts"] {
        let src = legacy.join(name);
        let dst = portable.join(name);
        if src.exists() && !dst.exists() {
            match fs::copy(&src, &dst) {
                Ok(_) => {
                    // Keep the key owner-only on Unix (copy preserves bytes, not
                    // necessarily the mode).
                    #[cfg(unix)]
                    if name == "secret.key" {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o600));
                    }
                    tracing::info!(
                        "migrated {name} to portable config dir {}",
                        portable.display()
                    );
                }
                Err(e) => tracing::warn!(
                    "data migration: failed to copy {} → {}: {e}",
                    src.display(),
                    dst.display()
                ),
            }
        }
    }
}

fn sessions_file_has_connections(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<ConfigFile>(&raw)
        .map(|cfg| !cfg.sessions.is_empty())
        .unwrap_or(false)
}

fn restore_user_backup_if_needed(primary_dir: &Path, backup_dir: &Path) {
    if primary_dir == backup_dir {
        return;
    }
    let primary_sessions = primary_dir.join("sessions.json");
    let backup_sessions = backup_dir.join("sessions.json");
    if primary_sessions.exists()
        || !sessions_file_has_connections(&backup_sessions)
    {
        return;
    }
    let _ = fs::create_dir_all(primary_dir);
    for name in ["sessions.json", "secret.key", "known_hosts"] {
        let src = backup_dir.join(name);
        let dst = primary_dir.join(name);
        if src.exists() {
            match fs::copy(&src, &dst) {
                Ok(_) => {
                    #[cfg(unix)]
                    if name == "secret.key" {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o600));
                    }
                    tracing::info!(
                        "restored {name} from user config backup {}",
                        backup_dir.display()
                    );
                }
                Err(e) => tracing::warn!(
                    "failed to restore {} from {} to {}: {e}",
                    name,
                    src.display(),
                    dst.display()
                ),
            }
        }
    }
}

fn normalize_hex_color(value: &str) -> Option<String> {
    let digits = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", digits.to_ascii_uppercase()))
}

/// How many working folders per agent launcher are kept for the picker.
const AGENT_DIRECTORY_HISTORY: usize = 8;

/// A brand-new config (no file yet, or the old one was corrupt). Seeds the
/// new-user default layout (#new-user-defaults): ms wallpaper, welcome page as
/// a left sidebar, resource panel docked right, 60% wallpaper transparency, and
/// marks the migration done so it isn't re-applied.
fn fresh_config() -> ConfigFile {
    ConfigFile {
        wallpaper: "builtin:ms".to_string(),
        welcome_as_sidebar: true,
        sidebar_dock: "right".to_string(),
        wallpaper_overlay: DEFAULT_WALLPAPER_OVERLAY,
        defaults_rev: DEFAULTS_REV,
        ..ConfigFile::default()
    }
}

/// One-time push of the new default layout to *existing* users — but only for
/// each item they're still leaving at the old default, so deliberate choices are
/// never clobbered. Runs once (gated by `defaults_rev`); returns whether anything
/// changed so the caller can persist it. (#new-user-defaults)
fn migrate_defaults(cfg: &mut ConfigFile) -> bool {
    if cfg.defaults_rev >= DEFAULTS_REV {
        return false;
    }
    // rev 1: miku / welcome-as-sidebar / right-docked resources / wallpaper overlay.
    if cfg.defaults_rev < 1 {
        // Old default wallpaper → miku. A custom path, "none" (""), or any other
        // built-in means the user chose it, so leave it.
        if cfg.wallpaper == "builtin:tech" {
            cfg.wallpaper = "builtin:miku".to_string();
        }
        // Overlay still unset -> current default.
        if cfg.wallpaper_overlay <= 0.0 {
            cfg.wallpaper_overlay = DEFAULT_WALLPAPER_OVERLAY;
        }
        // Never enabled the welcome sidebar → enable it.
        if !cfg.welcome_as_sidebar {
            cfg.welcome_as_sidebar = true;
        }
        // Never moved the resource panel (empty = the old left default) → right.
        if cfg.sidebar_dock.trim().is_empty() {
            cfg.sidebar_dock = "right".to_string();
        }
    }
    // rev 2: settings show wallpaper transparency, while rev 1 accidentally
    // stored the default as panel alpha 0.38, so it displayed as ~62%.
    if cfg.defaults_rev < 2
        && (cfg.wallpaper_overlay - PREVIOUS_DEFAULT_WALLPAPER_TRANSPARENCY).abs() < 0.005
    {
        cfg.wallpaper_overlay = DEFAULT_WALLPAPER_OVERLAY;
    }
    // rev 3: users still on the very first default move to the current one;
    // every custom slider value is preserved.
    if cfg.defaults_rev < 3
        && (cfg.wallpaper_overlay - PREVIOUS_DEFAULT_WALLPAPER_OVERLAY).abs() < 0.005
    {
        cfg.wallpaper_overlay = DEFAULT_WALLPAPER_OVERLAY;
    }
    // rev 4: the separate "backdrop layer opacity" slider was the one that
    // actually changed how strongly the wallpaper showed, so carry its value
    // into the single wallpaper-transparency setting (which now drives every
    // window/page) and retire the field.
    if cfg.defaults_rev < 4 {
        cfg.wallpaper_overlay = cfg
            .wallpaper_gap_dim
            .map(|v| v.clamp(0.0, 1.0))
            .unwrap_or(DEFAULT_WALLPAPER_OVERLAY);
        cfg.wallpaper_gap_dim = None;
    }
    cfg.defaults_rev = DEFAULTS_REV;
    true
}

fn normalize_highlight_color(color: &str) -> &'static str {
    match color {
        "yellow" => "yellow",
        "green" => "green",
        "cyan" => "cyan",
        "magenta" => "magenta",
        "gray" => "gray",
        _ => "red",
    }
}

/// Remove duplicate entries in place, keeping the *last* (most recent)
/// occurrence of each and preserving relative order (#113). The list is capped
/// at 200, so the quadratic scan is trivial.
fn dedup_keep_last(items: &mut Vec<String>) {
    let mut i = 0;
    while i < items.len() {
        if items[i + 1..].contains(&items[i]) {
            items.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Canonical form of a Quick Connect label colour (#561): `#rgb` or
/// `#rrggbb` (any case, surrounding blanks ignored) → lowercase `#rrggbb`.
/// Anything else is rejected, so a hand-edited config can never feed the UI
/// an unparsable colour.
pub(crate) fn normalize_label_color(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => Some(format!("#{}", hex.to_ascii_lowercase())),
        3 => Some(
            hex.chars()
                .flat_map(|c| [c, c])
                .collect::<String>()
                .to_ascii_lowercase(),
        )
        .map(|hex| format!("#{hex}")),
        _ => None,
    }
}

/// Display-only session groups that must never be persisted as user folders.
/// `default` maps to an empty group; `system` is owned by built-in local shells.
/// A nested path is judged by its top folder, so nothing can be filed under
/// `system/…` either (#590).
pub(crate) fn is_reserved_session_group(name: &str) -> bool {
    let top = name.split(GROUP_SEPARATOR).next().unwrap_or("").trim();
    top.eq_ignore_ascii_case("default") || top.eq_ignore_ascii_case("system")
}

// ── Nested session groups (#590) ─────────────────────────────────────────
// A group is a path: "Project/dev" is the folder "dev" inside "Project". The
// `group` field keeps its old meaning for flat names, so configs written
// before #590 need no migration, and a parent folder exists implicitly as
// soon as anything is filed beneath it.

pub(crate) const GROUP_SEPARATOR: char = '/';

/// Canonical form of a group path: segments trimmed, empty ones dropped
/// (" a // b " → "a/b"). Zero-width padding is trimmed too, so an imported
/// name such as "\u{200b}" becomes empty and is filtered out instead of
/// rendering as a nameless folder row (#647).
pub(crate) fn normalize_group_path(raw: &str) -> String {
    raw.split(GROUP_SEPARATOR)
        .map(|segment| segment.trim_matches(is_group_padding))
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whitespace plus the invisible characters external exports pad names with:
/// zero-width space/joiners, word joiner, the bidi marks and the BOM.
fn is_group_padding(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
}

/// "a/b/c" → Some("a/b"); a top-level folder has no parent.
pub(crate) fn group_parent(path: &str) -> Option<&str> {
    path.rfind(GROUP_SEPARATOR).map(|i| &path[..i])
}

/// "a/b/c" → "c".
pub(crate) fn group_leaf(path: &str) -> &str {
    path.rsplit(GROUP_SEPARATOR).next().unwrap_or(path)
}

/// Nesting level: 0 for a top-level folder.
pub(crate) fn group_depth(path: &str) -> usize {
    path.matches(GROUP_SEPARATOR).count()
}

/// `path` is `root` itself or lies anywhere beneath it.
pub(crate) fn group_in_subtree(path: &str, root: &str) -> bool {
    path == root
        || (path.len() > root.len()
            && path.starts_with(root)
            && path[root.len()..].starts_with(GROUP_SEPARATOR))
}

/// Proper ancestors, nearest first: "a/b/c" → "a/b", "a".
pub(crate) fn group_ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(group_parent(path), |p| group_parent(p))
}

/// Tree order: compare segment by segment, case-insensitively, so a folder
/// always sorts directly above its own subfolders ("a" < "a/b" < "a-x").
///
/// A folder the user moved by hand (#654) ranks by its place in the saved order
/// at its own level; the rest follow alphabetically.
fn group_sort_key(
    path: &str,
    ranks: &std::collections::HashMap<&str, usize>,
) -> Vec<(usize, String)> {
    let mut end = 0;
    path.split(GROUP_SEPARATOR)
        .map(|segment| {
            end += segment.len();
            let rank = ranks.get(&path[..end]).copied().unwrap_or(usize::MAX);
            end += GROUP_SEPARATOR.len_utf8();
            (rank, segment.to_lowercase())
        })
        .collect()
}

/// Named display groups: explicit folders ∪ the groups sessions are filed
/// under, with reserved names and ungrouped excluded, de-duplicated and
/// sorted by the user's own `order`, then case-insensitively. The single source of truth for group display
/// order — shared by the welcome list, drag-reorder target finding and the
/// group dropdown; if these ever drift, drop targets and rendered rows
/// disagree (#41).
///
/// Nested paths (#590) bring their ancestors along — "a/b" alone lists "a"
/// then "a/b" — and the order is tree order (see `group_sort_key`).
pub(crate) fn named_display_groups(
    explicit: &[String],
    sessions: &[Session],
    order: &[String],
) -> Vec<String> {
    let leaves = explicit.iter().cloned().chain(
        sessions
            .iter()
            .filter(|session| !session.group.is_empty())
            .map(|session| session.group.clone()),
    );
    let mut named: Vec<String> = Vec::new();
    for group in leaves {
        if is_reserved_session_group(group.trim()) || group.trim().is_empty() {
            continue;
        }
        named.extend(group_ancestors(&group).map(str::to_string));
        named.push(group);
    }
    let ranks = order.iter().enumerate().map(|(i, g)| (g.as_str(), i)).collect();
    named.sort_by_cached_key(|group| (group_sort_key(group, &ranks), group.clone()));
    named.dedup();
    named
}

/// Bring every stored group path to canonical form (#590): sessions, explicit
/// folders, the collapsed list and folder colours. Hand-edited or imported
/// configs may carry " a / b "; the display compares paths exactly.
fn normalize_session_group_paths(cfg: &mut ConfigFile) -> bool {
    let mut changed = false;
    let mut fix = |value: &mut String| {
        let normalized = normalize_group_path(value);
        if *value != normalized {
            *value = normalized;
            changed = true;
        }
    };
    for session in &mut cfg.sessions {
        fix(&mut session.group);
    }
    for group in &mut cfg.groups {
        fix(group);
    }
    if let Some(groups) = &mut cfg.collapsed_session_groups {
        for group in groups.iter_mut() {
            fix(group);
        }
    }
    for group in &mut cfg.session_group_order {
        fix(group);
    }
    let colors = std::mem::take(&mut cfg.session_group_colors);
    for (group, color) in colors {
        let mut key = group;
        fix(&mut key);
        if !key.is_empty() {
            cfg.session_group_colors.insert(key, color);
        }
    }
    let before = cfg.groups.len();
    cfg.groups.retain(|group| !group.is_empty());
    cfg.groups.dedup();
    changed |= cfg.groups.len() != before;
    changed
}

/// Repair configurations created before #316/#324, when the Move-to menu exposed
/// the built-in `system` group as a destination for saved server sessions.
fn normalize_reserved_session_groups(cfg: &mut ConfigFile) -> bool {
    let old_group_count = cfg.groups.len();
    cfg.groups
        .retain(|group| !is_reserved_session_group(group.trim()));
    let mut changed = cfg.groups.len() != old_group_count;
    for session in &mut cfg.sessions {
        if is_reserved_session_group(session.group.trim()) {
            session.group.clear();
            changed = true;
        }
    }
    changed
}

#[cfg(any(target_os = "macos", test))]
fn normalize_macos_renderer_mode(mode: &str) -> &'static str {
    match mode {
        "femtovg" => "femtovg",
        "skia" => "skia",
        _ => "software",
    }
}

impl ConfigStore {
    /// The prefix that marks an encrypted password blob in sessions.json.
    const ENC_PREFIX: &'static str = "enc:v1:";

    /// Marks a password encrypted with the **portable export key** (issue #46).
    const EXPORT_PREFIX: &'static str = "enc:exp:v1:";

    /// Fixed 32-byte key for portable exports. Baked into the binary so an
    /// exported file decrypts on any machine. Obfuscation only — see `ExportFile`.
    const EXPORT_KEY: [u8; 32] = *b"meatshell.export.portable.key.01";

    // ── Encryption helpers ────────────────────────────────────────────────

    /// Encrypt `plaintext` with ChaCha20-Poly1305 and return
    /// `"enc:v1:<base64url(nonce_12_bytes || ciphertext)>"`.
    fn encrypt(key: &[u8; 32], plaintext: &str) -> Result<String> {
        let cipher = ChaCha20Poly1305::new(key.into());
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng); // 12 random bytes
        let ciphertext = cipher
            .encrypt(&nonce, plaintext.as_bytes())
            .map_err(|e| anyhow::anyhow!("password encrypt error: {e}"))?;
        let mut blob = nonce.to_vec();
        blob.extend_from_slice(&ciphertext);
        Ok(format!(
            "{}{}",
            Self::ENC_PREFIX,
            URL_SAFE_NO_PAD.encode(&blob)
        ))
    }

    /// Try to decrypt a value produced by [`Self::encrypt`].
    /// Returns `None` if the string is not an encrypted blob (e.g. a legacy
    /// plaintext value, an empty string, or a tampered/corrupt blob).
    fn try_decrypt(key: &[u8; 32], s: &str) -> Option<String> {
        let b64 = s.strip_prefix(Self::ENC_PREFIX)?;
        let blob = URL_SAFE_NO_PAD.decode(b64).ok()?;
        if blob.len() < 12 {
            return None;
        }
        let (nonce_bytes, ciphertext) = blob.split_at(12);
        let cipher = ChaCha20Poly1305::new(key.into());
        let nonce = chacha20poly1305::Nonce::from_slice(nonce_bytes);
        let plain = cipher.decrypt(nonce, ciphertext).ok()?;
        String::from_utf8(plain).ok()
    }

    /// Decode readable local ciphertext and mark the result as plaintext. Keep
    /// undecodable existing blobs unchanged so an unrelated save cannot destroy
    /// them. Imported blobs are handled more strictly by the import validator.
    fn decrypt_local_secrets(key: &[u8; 32], cfg: &mut ConfigFile) {
        for session in &mut cfg.sessions {
            if let Some(plain) = Self::try_decrypt(key, session.password.as_str()) {
                session.password = Secret::new(plain);
            }
            if let Some(plain) = Self::try_decrypt(key, session.private_key_inline.as_str()) {
                session.private_key_inline = Secret::new(plain);
            }
            for trigger in &mut session.triggers {
                if let Some(plain) = Self::try_decrypt(key, trigger.response.as_str()) {
                    trigger.response = Secret::new(plain);
                }
            }
        }
        for credential in &mut cfg.credentials {
            if let Some(plain) = Self::try_decrypt(key, credential.password.as_str()) {
                credential.password = Secret::new(plain);
            }
            if let Some(plain) = Self::try_decrypt(key, credential.private_key_inline.as_str()) {
                credential.private_key_inline = Secret::new(plain);
            }
        }
        if let Some(plain) = Self::try_decrypt(key, cfg.webdav_password.as_str()) {
            cfg.webdav_password = Secret::new(plain);
        }
        if let Some(plain) = Self::try_decrypt(key, cfg.proxy_url.as_str()) {
            cfg.proxy_url = Secret::new(plain);
        }
    }

    /// Fill every linked session's login from its saved credential (#526).
    fn apply_all_credentials(cfg: &mut ConfigFile) {
        let credentials = std::mem::take(&mut cfg.credentials);
        for session in &mut cfg.sessions {
            crate::config::apply_linked_credential(&credentials, session);
        }
        cfg.credentials = credentials;
    }

    // ── Key file management ───────────────────────────────────────────────

    /// Load the 32-byte key from `<config_dir>/secret.key`, or generate and
    /// persist a fresh one.  On Unix the key file is created with mode `0600`
    /// so other local accounts cannot read it.  On Windows files in `%APPDATA%`
    /// are already restricted to the owning user by default ACLs.
    fn load_or_create_key(config_dir: &Path) -> Result<[u8; 32]> {
        use rand::RngCore as _;
        let key_path = config_dir.join("secret.key");

        if key_path.exists() {
            let bytes = fs::read(&key_path)
                .with_context(|| format!("failed to read {}", key_path.display()))?;
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
            anyhow::bail!("secret.key has wrong length; refusing to replace the encryption key");
        }

        if fs::read_to_string(config_dir.join("sessions.json"))
            .map(|raw| raw.contains(Self::ENC_PREFIX)).unwrap_or(false) {
            anyhow::bail!("secret.key is missing for encrypted configuration; restore the matching key");
        }
        let mut key = [0u8; 32];
        OsRng.fill_bytes(&mut key);
        fs::write(&key_path, &key)
            .with_context(|| format!("failed to write {}", key_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600))
                .with_context(|| format!("failed to set permissions on {}", key_path.display()))?;
        }
        tracing::info!("generated new encryption key at {}", key_path.display());
        Ok(key)
    }

    // ── Public API ────────────────────────────────────────────────────────

    /// Load (or initialise) the config file. Malformed existing data is never
    /// replaced by an empty profile; report the error and preserve the original.
    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        let config_dir = path
            .parent()
            .context("config path has no parent directory")?
            .to_path_buf();

        fs::create_dir_all(&config_dir)
            .with_context(|| format!("failed to create config dir {}", config_dir.display()))?;

        let load_lock = lock_config(&path)?;
        // An explicitly selected profile must not import or overwrite a different
        // portable installation's shared legacy backup (including test profiles).
        let backup_dir = if PINNED_DATA_DIR.get().is_some() { None } else {
            legacy_data_dir().filter(|dir| dir != &config_dir)
        };
        if let Some(ref backup) = backup_dir {
            restore_user_backup_if_needed(&config_dir, backup);
        }

        let key = Self::load_or_create_key(&config_dir)?;

        let mut migrated = false;
        let cache = if path.exists() {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            match serde_json::from_str::<ConfigFile>(&raw) {
                Ok(mut cfg) => {
                    // Give legacy port forwards a stable id so the runtime can
                    // start/stop them individually.
                    for session in &mut cfg.sessions {
                        for forward in &mut session.forwards {
                            if forward.id.is_empty() {
                                forward.id = uuid::Uuid::new_v4().to_string();
                                migrated = true;
                            }
                        }
                    }
                    Self::decrypt_local_secrets(&key, &mut cfg);
                    Self::apply_all_credentials(&mut cfg);
                    // Clean up any duplicate history accumulated before #113,
                    // keeping the last (most recent) occurrence of each command.
                    dedup_keep_last(&mut cfg.command_history);
                    // `system` and `default` are display-only group names. Older
                    // builds allowed moving saved servers into `system`, creating
                    // a duplicate empty-menu folder (#316, #324).
                    migrated |= normalize_session_group_paths(&mut cfg);
                    migrated |= normalize_reserved_session_groups(&mut cfg);
                    // One-time push of the new default layout to existing users
                    // (only for items they never changed). (#new-user-defaults)
                    migrated |= migrate_defaults(&mut cfg);
                    cfg
                }
                Err(err) => {
                    return Err(err).context("configuration is invalid; original sessions.json preserved");
                }
            }
        } else {
            fresh_config()
        };

        let disk_snapshot = std::cell::RefCell::new(read_config_snapshot(&path)?);
        let store = Self {
            path,
            disk_snapshot,
            backup_dir,
            cache,
            key,
        };
        drop(load_lock);
        store.apply_ssh_keepalive();
        store.apply_proxy_settings();
        store.apply_external_editor();
        // Persist the migration so it runs exactly once (and so a later opt-out —
        // e.g. turning the welcome sidebar back off — isn't reverted next launch).
        if migrated {
            if let Err(e) = store.save() {
                tracing::warn!("failed to persist default-layout migration: {e:#}");
            }
        }
        Ok(store)
    }

    fn config_path() -> Result<PathBuf> {
        Ok(data_dir().join("sessions.json"))
    }

    pub fn sessions(&self) -> &[Session] {
        &self.cache.sessions
    }

    /// Drag-to-reorder a saved session (`dir < 0` = up). The stored Vec order
    /// is the display order within a group (same convention as quick commands).
    /// Same-group hops swap neighbours; when there is no same-group neighbour
    /// the hop crosses the group boundary instead: the session moves into the
    /// nearest visible display group along `dir`, landing at that group's
    /// boundary (first member moving down, last moving up). Returns whether
    /// anything changed.
    pub fn reorder_session(&mut self, id: &str, dir: isize) -> bool {
        // Display group of a session: ungrouped (and reserved names) render
        // under "default"; everything else under its own group. Mirrors
        // build_session_rows in src/app/session_models.rs.
        fn display_group(session: &Session) -> String {
            if session.group.is_empty() || is_reserved_session_group(session.group.trim()) {
                "default".to_string()
            } else {
                session.group.clone()
            }
        }

        let Some(idx) = self.cache.sessions.iter().position(|s| s.id == id) else {
            return false;
        };
        let group = display_group(&self.cache.sessions[idx]);

        // Same-group neighbour in stored (= display) order → plain swap.
        let same_group_target = {
            let sessions = &self.cache.sessions;
            if dir < 0 {
                (0..idx)
                    .rev()
                    .find(|&i| display_group(&sessions[i]) == group)
            } else {
                (idx + 1..sessions.len()).find(|&i| display_group(&sessions[i]) == group)
            }
        };
        if let Some(target) = same_group_target {
            self.cache.sessions.swap(idx, target);
            return true;
        }

        // Cross-group hop. Display order: "default" first (only when ungrouped
        // sessions exist), then named groups — explicit folders ∪ sessions'
        // groups — in display order. Collapsed groups are skipped: their rows
        // are hidden, so a card must never land inside one.
        let Some(collapsed_groups) = self.cache.collapsed_session_groups.clone() else {
            // Mirrors build_session_rows: no collapse list = everything
            // collapsed, so no visible target group can exist.
            return false;
        };
        // A folder inside a collapsed folder is hidden as well (#590).
        let is_collapsed = |name: &str| {
            std::iter::once(name)
                .chain(group_ancestors(name))
                .any(|folder| collapsed_groups.iter().any(|g| g == folder))
        };

        let mut display: Vec<String> = Vec::new();
        if self
            .cache
            .sessions
            .iter()
            .any(|s| display_group(s) == "default")
        {
            display.push("default".to_string());
        }
        display.extend(named_display_groups(
            &self.cache.groups,
            &self.cache.sessions,
            &self.cache.session_group_order,
        ));

        let Some(pos) = display.iter().position(|g| g == &group) else {
            return false;
        };
        let target_group = if dir < 0 {
            (0..pos).rev().find(|&i| !is_collapsed(&display[i]))
        } else {
            (pos + 1..display.len()).find(|&i| !is_collapsed(&display[i]))
        }
        .map(|i| display[i].clone());
        let Some(target_group) = target_group else {
            return false;
        };

        let source_group = self.cache.sessions[idx].group.clone();
        let mut moved = self.cache.sessions.remove(idx);
        moved.group = if target_group == "default" {
            String::new()
        } else {
            target_group.clone()
        };
        let insert_at = {
            let members: Vec<usize> = self
                .cache
                .sessions
                .iter()
                .enumerate()
                .filter(|(_, s)| display_group(s) == target_group)
                .map(|(i, _)| i)
                .collect();
            if members.is_empty() {
                idx.min(self.cache.sessions.len())
            } else if dir < 0 {
                members[members.len() - 1] + 1
            } else {
                members[0]
            }
        };
        self.cache.sessions.insert(insert_at, moved);

        // A named source group that just lost its last member would vanish
        // from the list (changing the row count mid-drag, which drops the
        // dragging row's pointer grab); keep it as an empty folder. Register
        // it in `groups` directly rather than via add_group: the folder was
        // visibly expanded during the drag, and add_group would collapse it.
        if group != "default"
            && !self.cache.sessions.iter().any(|s| s.group == source_group)
            && !self.cache.groups.iter().any(|g| g == &source_group)
        {
            self.cache.groups.push(source_group);
        }
        true
    }

    pub fn upsert(&mut self, mut session: Session) {
        for forward in &mut session.forwards {
            if forward.id.is_empty() {
                forward.id = uuid::Uuid::new_v4().to_string();
            }
        }
        // Canonical nested path (#590): " a / b " and "a/b" are one folder.
        session.group = normalize_group_path(&session.group);
        if is_reserved_session_group(session.group.trim()) {
            session.group.clear();
        }
        crate::config::apply_linked_credential(&self.cache.credentials, &mut session);
        if let Some(existing) = self.cache.sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            self.cache.sessions.push(session);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.cache.sessions.retain(|s| s.id != id);
        self.cache.sftp_places.remove(id);
    }

    /// SFTP bookmarks / recent folders saved for a session (#500).
    pub fn sftp_places(&self, session_id: &str) -> crate::config::SftpPlaces {
        self.cache
            .sftp_places
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Edit a session's SFTP places; empty entries are dropped so the config
    /// only carries sessions that actually have something saved.
    pub fn update_sftp_places<R>(
        &mut self,
        session_id: &str,
        f: impl FnOnce(&mut crate::config::SftpPlaces) -> R,
    ) -> R {
        let places = self
            .cache
            .sftp_places
            .entry(session_id.to_string())
            .or_default();
        let out = f(places);
        if places.is_empty() {
            self.cache.sftp_places.remove(session_id);
        }
        out
    }

    pub fn get(&self, id: &str) -> Option<&Session> {
        self.cache.sessions.iter().find(|s| s.id == id)
    }

    // ── Saved credentials (#526) ──────────────────────────────────────────

    pub fn credentials(&self) -> &[Credential] {
        &self.cache.credentials
    }

    pub fn credential(&self, id: &str) -> Option<&Credential> {
        self.cache.credentials.iter().find(|c| c.id == id)
    }

    /// Fill a session's login from its linked credential, as `upsert` does.
    /// For drafts that are tested before they are saved.
    pub fn apply_credential(&self, session: &mut Session) {
        crate::config::apply_linked_credential(&self.cache.credentials, session);
    }

    /// Number of saved sessions that log in with credential `id`.
    pub fn credential_usage(&self, id: &str) -> usize {
        self.cache
            .sessions
            .iter()
            .filter(|s| s.credential_id == id)
            .count()
    }

    /// Add or replace a credential, then push the new login into every
    /// session that uses it. Blank names are rejected.
    pub fn upsert_credential(&mut self, mut credential: Credential) -> bool {
        credential.name = credential.name.trim().to_string();
        credential.user = credential.user.trim().to_string();
        if credential.name.is_empty() {
            return false;
        }
        if credential.auth != AuthMethod::Key {
            credential.private_key_path.clear();
            credential.private_key_inline = Secret::default();
        }
        if let Some(existing) = self.cache.credentials.iter_mut().find(|c| c.id == credential.id) {
            *existing = credential;
        } else {
            self.cache.credentials.push(credential);
        }
        Self::apply_all_credentials(&mut self.cache);
        true
    }

    /// Delete a credential. Sessions that used it keep a copy of the login as
    /// their own, so nothing stops working.
    pub fn remove_credential(&mut self, id: &str) {
        self.cache.credentials.retain(|c| c.id != id);
        for session in &mut self.cache.sessions {
            if session.credential_id == id {
                session.credential_id.clear();
            }
        }
    }

    pub fn download_dir(&self) -> &str {
        &self.cache.download_dir
    }

    pub fn set_download_dir(&mut self, dir: String) {
        self.cache.download_dir = dir;
    }

    /// UI language code ("zh" default / "en").
    pub fn language(&self) -> &str {
        if self.cache.language.is_empty() {
            "zh"
        } else {
            &self.cache.language
        }
    }

    pub fn set_language(&mut self, lang: String) {
        self.cache.language = lang;
    }

    /// Theme preference: "system" (default) | "dark" | "light".
    pub fn theme_pref(&self) -> &str {
        if self.cache.theme_pref.is_empty() {
            "system"
        } else {
            &self.cache.theme_pref
        }
    }

    pub fn set_theme_pref(&mut self, pref: String) {
        self.cache.theme_pref = pref;
    }

    /// Renderer preference for the current platform.
    #[cfg(target_os = "macos")]
    pub fn renderer_mode(&self) -> &str {
        normalize_macos_renderer_mode(&self.cache.renderer_mode)
    }

    /// Missing and invalid Windows values deliberately use software so upgrades
    /// preserve the high-DPI/VM compatibility from #224.
    #[cfg(target_os = "windows")]
    pub fn renderer_mode(&self) -> &str {
        match self.cache.renderer_mode.as_str() {
            "auto" => "auto",
            "gpu" => "gpu",
            _ => "software",
        }
    }

    #[cfg(target_os = "macos")]
    pub fn set_renderer_mode(&mut self, mode: String) {
        self.cache.renderer_mode = normalize_macos_renderer_mode(&mode).into();
    }

    /// Linux previously used Slint's automatic renderer selection and had no
    /// settings entry. Keep that behaviour for existing configurations.
    #[cfg(target_os = "linux")]
    pub fn renderer_mode(&self) -> &str {
        match self.cache.renderer_mode.as_str() {
            "gpu" => "gpu",
            "software" => "software",
            _ => "auto",
        }
    }

    #[cfg(target_os = "windows")]
    pub fn set_renderer_mode(&mut self, mode: String) {
        self.cache.renderer_mode = match mode.as_str() {
            "auto" => "auto".into(),
            "gpu" => "gpu".into(),
            _ => "software".into(),
        };
    }

    #[cfg(target_os = "linux")]
    pub fn set_renderer_mode(&mut self, mode: String) {
        self.cache.renderer_mode = match mode.as_str() {
            "gpu" => "gpu".into(),
            "software" => "software".into(),
            _ => "auto".into(),
        };
    }

    /// Terminal font family ("" = built-in default).
    pub fn font_family(&self) -> &str {
        &self.cache.font_family
    }

    pub fn set_font_family(&mut self, family: String) {
        self.cache.font_family = family;
    }

    /// Terminal font size in px (falls back to 13 when unset).
    pub fn font_size(&self) -> u32 {
        if self.cache.font_size == 0 {
            13
        } else {
            self.cache.font_size
        }
    }

    pub fn set_font_size(&mut self, size: u32) {
        self.cache.font_size = size.clamp(8, 32);
    }

    pub fn terminal_line_spacing(&self) -> f32 {
        let value = self.cache.terminal_line_spacing;
        if value <= 0.0 {
            1.0
        } else {
            value.clamp(0.8, 1.5)
        }
    }

    pub fn set_terminal_line_spacing(&mut self, value: f32) {
        self.cache.terminal_line_spacing = value.clamp(0.8, 1.5);
    }

    pub fn paste_confirm_enabled(&self) -> bool {
        !self.cache.paste_confirm_disabled
    }

    pub fn right_click_copy(&self) -> bool {
        self.cache.right_click_copy
    }

    pub fn set_right_click_copy(&mut self, enabled: bool) {
        self.cache.right_click_copy = enabled;
    }
    pub fn osc52_clipboard_enabled(&self) -> bool {
        !self.cache.osc52_clipboard_disabled
    }
    pub fn set_osc52_clipboard_enabled(&mut self, enabled: bool) {
        self.cache.osc52_clipboard_disabled = !enabled;
    }

    pub fn set_paste_confirm_enabled(&mut self, enabled: bool) {
        self.cache.paste_confirm_disabled = !enabled;
    }

    pub fn extra_paste_shortcuts_enabled(&self) -> bool {
        !self.cache.extra_paste_shortcuts_disabled
    }

    pub fn prompt_hint_enabled(&self) -> bool {
        !self.cache.prompt_hint_disabled
    }

    pub fn set_prompt_hint_enabled(&mut self, enabled: bool) {
        self.cache.prompt_hint_disabled = !enabled;
    }

    pub fn set_extra_paste_shortcuts_enabled(&mut self, enabled: bool) {
        self.cache.extra_paste_shortcuts_disabled = !enabled;
    }

    /// Customised shortcut overrides (action id → chord string).
    pub fn keybindings(&self) -> &std::collections::BTreeMap<String, String> {
        &self.cache.keybindings
    }

    /// Set (`Some`) or drop back to the default (`None`) one action's chord.
    pub fn set_keybinding(&mut self, action: &str, chord: Option<String>) {
        match chord {
            Some(c) => {
                self.cache.keybindings.insert(action.to_string(), c);
            }
            None => {
                self.cache.keybindings.remove(action);
            }
        }
    }

    pub fn reset_keybindings(&mut self) {
        self.cache.keybindings.clear();
    }

    pub fn editor_embedded(&self) -> bool {
        self.cache.editor_embedded
    }

    /// External editor for "Edit with external editor" (#553): (program, args).
    pub fn external_editor(&self) -> (&str, &str) {
        (&self.cache.external_editor, &self.cache.external_editor_args)
    }

    /// Store the external editor and use it for files opened from now on.
    pub fn set_external_editor(&mut self, program: &str, args: &str) {
        let program = program.trim().trim_matches('"').trim();
        self.cache.external_editor = program.to_string();
        self.cache.external_editor_args = if program.is_empty() {
            String::new()
        } else {
            args.trim().to_string()
        };
        self.apply_external_editor();
    }

    fn apply_external_editor(&self) {
        crate::sftp::set_external_editor(&self.cache.external_editor, &self.cache.external_editor_args);
    }

    pub fn set_editor_embedded(&mut self, embedded: bool) {
        self.cache.editor_embedded = embedded;
    }

    pub fn zen_mode(&self) -> bool {
        self.cache.zen_mode
    }

    pub fn set_zen_mode(&mut self, enabled: bool) {
        self.cache.zen_mode = enabled;
    }

    /// Force regular terminal text to render with a bold face (#262).
    pub fn terminal_bold(&self) -> bool {
        self.cache.terminal_bold
    }

    pub fn set_terminal_bold(&mut self, bold: bool) {
        self.cache.terminal_bold = bold;
    }

    /// Selected terminal insertion cursor shape. Legacy and invalid values use
    /// the existing block cursor so upgrades preserve the current appearance.
    pub fn terminal_cursor_style(&self) -> &str {
        match self.cache.terminal_cursor_style.as_str() {
            "bar" => "bar",
            "underline" => "underline",
            _ => "block",
        }
    }

    pub fn set_terminal_cursor_style(&mut self, style: String) {
        self.cache.terminal_cursor_style = match style.as_str() {
            "bar" => "bar".into(),
            "underline" => "underline".into(),
            _ => "block".into(),
        };
    }

    pub fn terminal_cursor_color(&self) -> &str {
        if normalize_hex_color(&self.cache.terminal_cursor_color).is_some() {
            &self.cache.terminal_cursor_color
        } else {
            ""
        }
    }

    pub fn set_terminal_cursor_color(&mut self, color: &str) -> bool {
        let Some(normalized) = normalize_hex_color(color) else {
            return false;
        };
        self.cache.terminal_cursor_color = normalized;
        true
    }

    /// Whether client-side highlighting of otherwise unstyled output is active.
    pub fn output_highlight_enabled(&self) -> bool {
        !self.cache.output_highlight_disabled
    }

    pub fn set_output_highlight_enabled(&mut self, enabled: bool) {
        self.cache.output_highlight_disabled = !enabled;
    }

    pub fn json_format_output(&self) -> bool {
        !self.cache.json_format_disabled
    }

    pub fn set_json_format_output(&mut self, enabled: bool) {
        self.cache.json_format_disabled = !enabled;
    }

    /// Global default for session logging (#265).
    pub fn session_log_enabled(&self) -> bool {
        self.cache.session_log_enabled
    }

    pub fn set_session_log_enabled(&mut self, enabled: bool) {
        self.cache.session_log_enabled = enabled;
    }

    /// Custom session-log folder as configured ("" = default location).
    pub fn session_log_dir_setting(&self) -> &str {
        &self.cache.session_log_dir
    }

    pub fn set_session_log_dir(&mut self, dir: String) {
        self.cache.session_log_dir = dir.trim().to_string();
    }

    /// Folder session logs are written to: the custom folder, or
    /// `<log dir>/sessions` beside `error.log`.
    pub fn session_log_dir(&self) -> PathBuf {
        let custom = self.cache.session_log_dir.trim();
        if custom.is_empty() {
            log_dir().join("sessions")
        } else {
            PathBuf::from(custom)
        }
    }

    /// Selected built-in rule set. Unknown values safely fall back to the
    /// conservative log-level preset for forward/backward compatibility.
    pub fn output_highlight_preset(&self) -> &str {
        match self.cache.output_highlight_preset.as_str() {
            "devops" => "devops",
            _ => "log",
        }
    }

    pub fn set_output_highlight_preset(&mut self, preset: String) {
        self.cache.output_highlight_preset = match preset.as_str() {
            "devops" => "devops".to_string(),
            _ => "log".to_string(),
        };
    }

    pub fn output_highlight_rules(&self) -> &[OutputHighlightRule] {
        &self.cache.output_highlight_rules
    }

    pub fn add_output_highlight_rule(&mut self, mut rule: OutputHighlightRule) {
        rule.pattern = rule.pattern.trim().to_string();
        rule.color = normalize_highlight_color(&rule.color).to_string();
        self.cache.output_highlight_rules.push(rule);
    }

    pub fn remove_output_highlight_rule(&mut self, index: usize) {
        if index < self.cache.output_highlight_rules.len() {
            self.cache.output_highlight_rules.remove(index);
        }
    }

    pub fn set_output_highlight_rule_enabled(&mut self, index: usize, enabled: bool) {
        if let Some(rule) = self.cache.output_highlight_rules.get_mut(index) {
            rule.enabled = enabled;
        }
    }

    /// Global UI scale in percent (#100). Defaults to 100.
    pub fn ui_scale(&self) -> u32 {
        if self.cache.ui_scale == 0 {
            100
        } else {
            self.cache.ui_scale
        }
    }

    pub fn set_ui_scale(&mut self, percent: u32) {
        self.cache.ui_scale = percent.clamp(80, 200);
    }

    /// Immersive wallpaper id ("" = none).
    pub fn wallpaper(&self) -> &str {
        &self.cache.wallpaper
    }

    pub fn set_wallpaper(&mut self, id: impl Into<String>) {
        self.cache.wallpaper = id.into();
    }

    /// Whether the SFTP panel follows the terminal's cd (default true).
    pub fn sftp_follow_cd(&self) -> bool {
        !self.cache.sftp_no_follow_cd
    }

    pub fn set_sftp_follow_cd(&mut self, follow: bool) {
        self.cache.sftp_no_follow_cd = !follow;
    }

    /// Whether the quick-command bar under the terminal is hidden.
    pub fn cmd_bar_hidden(&self) -> bool {
        self.cache.hide_cmd_bar
    }

    pub fn set_cmd_bar_hidden(&mut self, hidden: bool) {
        self.cache.hide_cmd_bar = hidden;
    }

    /// Saved quick commands (#55).
    pub fn quick_commands(&self) -> &[QuickCommand] {
        &self.cache.quick_commands
    }

    pub fn set_quick_commands(&mut self, mut cmds: Vec<QuickCommand>) {
        for c in &mut cmds {
            c.group = QuickCommand::normalize_group(&c.group);
        }
        self.cache.quick_commands = cmds;
    }

    pub fn wsl_profiles(&self) -> &[WslProfile] {
        &self.cache.wsl_profiles
    }

    pub fn add_wsl_profile(&mut self, name: String, distribution: String, directory: String) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.cache.wsl_profiles.push(WslProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            distribution: distribution.trim().to_string(),
            directory: match directory.trim() {
                "" => "~".to_string(),
                value => value.to_string(),
            },
        });
    }

    pub fn remove_wsl_profile(&mut self, id: &str) {
        self.cache.wsl_profiles.retain(|profile| profile.id != id);
    }

    pub fn custom_agents(&self) -> &[CustomAgent] {
        &self.cache.custom_agents
    }

    /// Folder agent launchers start in (#629); empty means the user's home.
    pub fn agent_directory(&self) -> &str {
        &self.cache.agent_directory
    }

    pub fn set_agent_directory(&mut self, dir: &str) {
        self.cache.agent_directory = dir.trim().to_string();
    }

    /// Working folders picked for one agent launcher, newest first.
    pub fn agent_directories(&self, id: &str) -> &[String] {
        self.cache
            .agent_directories
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Remember `dir` as the agent's latest working folder: newest first, no
    /// duplicates, and only the most recent [`AGENT_DIRECTORY_HISTORY`] kept so
    /// the picker stays short.
    pub fn record_agent_directory(&mut self, id: &str, dir: &str) {
        let dir = dir.trim();
        if dir.is_empty() {
            return;
        }
        let list = self
            .cache
            .agent_directories
            .entry(id.to_string())
            .or_default();
        list.retain(|entry| entry != dir);
        list.insert(0, dir.to_string());
        list.truncate(AGENT_DIRECTORY_HISTORY);
    }

    /// Every agent's recorded folders (agent id → newest-first folders). Used
    /// by Settings › AI agents so the modal's records can be seen and managed
    /// there too (#616 follow-up).
    pub fn agent_folder_records(&self) -> Vec<(String, Vec<String>)> {
        self.cache
            .agent_directories
            .iter()
            .filter(|(_, dirs)| !dirs.is_empty())
            .map(|(id, dirs)| (id.clone(), dirs.clone()))
            .collect()
    }

    /// Drop one recorded folder for `id`; an empty list removes the agent's
    /// record entirely.
    pub fn remove_agent_directory(&mut self, id: &str, dir: &str) {
        if let Some(list) = self.cache.agent_directories.get_mut(id) {
            list.retain(|entry| entry != dir);
            if list.is_empty() {
                self.cache.agent_directories.remove(id);
            }
        }
    }

    /// Drop every recorded folder for `id`.
    pub fn clear_agent_directories(&mut self, id: &str) {
        self.cache.agent_directories.remove(id);
    }

    /// Add a user-defined agent launcher (#427). Returns false (and adds
    /// nothing) when the name or command is blank.
    pub fn add_custom_agent(&mut self, name: &str, command: &str, directory: &str) -> bool {
        let (name, command) = (name.trim(), command.trim());
        if name.is_empty() || command.is_empty() {
            return false;
        }
        self.cache.custom_agents.push(CustomAgent {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            command: command.to_string(),
            directory: directory.trim().to_string(),
        });
        true
    }

    pub fn remove_custom_agent(&mut self, id: &str) {
        self.cache.custom_agents.retain(|agent| agent.id != id);
    }

    pub fn custom_shells(&self) -> &[CustomShell] {
        &self.cache.custom_shells
    }

    /// Add a user-defined local shell (#538). Returns false (and adds nothing)
    /// when the name or program is blank.
    pub fn add_custom_shell(&mut self, name: &str, program: &str, args: &str, directory: &str) -> bool {
        let (name, program) = (name.trim(), program.trim().trim_matches('"'));
        if name.is_empty() || program.is_empty() {
            return false;
        }
        self.cache.custom_shells.push(CustomShell {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            program: program.to_string(),
            args: args.trim().to_string(),
            directory: directory.trim().to_string(),
        });
        true
    }

    pub fn remove_custom_shell(&mut self, id: &str) {
        self.cache.custom_shells.retain(|shell| shell.id != id);
    }

    /// Edit a user-defined shell (#612). Same rules as adding one: false (and
    /// nothing changed) for a blank name or program, or an unknown id.
    pub fn update_custom_shell(
        &mut self,
        id: &str,
        name: &str,
        program: &str,
        args: &str,
        directory: &str,
    ) -> bool {
        let (name, program) = (name.trim(), program.trim().trim_matches('"'));
        if name.is_empty() || program.is_empty() {
            return false;
        }
        let Some(shell) = self.cache.custom_shells.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        shell.name = name.to_string();
        shell.program = program.to_string();
        shell.args = args.trim().to_string();
        shell.directory = directory.trim().to_string();
        true
    }

    /// Edit a user-defined agent (#612); false for a blank name or command, or
    /// an unknown id.
    pub fn update_custom_agent(&mut self, id: &str, name: &str, command: &str, directory: &str) -> bool {
        let (name, command) = (name.trim(), command.trim());
        if name.is_empty() || command.is_empty() {
            return false;
        }
        let Some(agent) = self.cache.custom_agents.iter_mut().find(|a| a.id == id) else {
            return false;
        };
        agent.name = name.to_string();
        agent.command = command.to_string();
        agent.directory = directory.trim().to_string();
        true
    }

    /// The user's change to a built-in or detected launcher (#612), if any.
    pub fn launcher_override(&self, id: &str) -> Option<&LauncherOverride> {
        self.cache.launcher_overrides.get(id)
    }

    /// Store `change` for launcher `id`; an empty change restores the original.
    pub fn set_launcher_override(&mut self, id: &str, change: LauncherOverride) {
        if change.is_empty() {
            self.cache.launcher_overrides.remove(id);
        } else {
            self.cache.launcher_overrides.insert(id.to_string(), change);
        }
    }

    /// Forget every change to launchers whose id starts with `prefix`
    /// (`system:` or `agent:`): Settings' "Re-scan & reset" (#612).
    pub fn clear_launcher_overrides(&mut self, prefix: &str) {
        self.cache.launcher_overrides.retain(|id, _| !id.starts_with(prefix));
    }

    pub fn quick_panel_open(&self) -> bool {
        self.cache.quick_panel_open
    }

    pub fn quick_commands_as_sidebar(&self) -> bool {
        self.cache.quick_commands_as_sidebar
    }

    pub fn set_quick_commands_as_sidebar(&mut self, enabled: bool) {
        self.cache.quick_commands_as_sidebar = enabled;
        if !enabled {
            self.cache.quick_panel_open = false;
        }
    }

    pub fn set_quick_panel_open(&mut self, open: bool) {
        self.cache.quick_panel_open = open;
    }

    pub fn quick_panel_collapsed(&self) -> bool {
        self.cache.quick_panel_collapsed
    }

    pub fn set_quick_panel_collapsed(&mut self, collapsed: bool) {
        self.cache.quick_panel_collapsed = collapsed;
    }

    pub fn quick_panel_width(&self) -> f32 {
        let width = self.cache.quick_panel_width;
        if width <= 0.0 {
            default_quick_panel_width()
        } else {
            width
        }
    }

    pub fn set_quick_panel_width(&mut self, width: f32) {
        self.cache.quick_panel_width = width;
    }

    pub fn quick_panel_height(&self) -> f32 {
        let height = self.cache.quick_panel_height;
        if height <= 0.0 {
            default_quick_panel_height()
        } else {
            height
        }
    }

    pub fn set_quick_panel_height(&mut self, height: f32) {
        self.cache.quick_panel_height = height;
    }

    pub fn quick_panel_dock(&self) -> String {
        match self.cache.quick_panel_dock.trim() {
            "left" | "right" | "top" | "bottom" => self.cache.quick_panel_dock.clone(),
            _ => "right".into(),
        }
    }

    pub fn set_quick_panel_dock(&mut self, dock: String) {
        self.cache.quick_panel_dock = dock;
    }

    /// Explicit quick-command groups (#55) — parallels [`groups`](Self::groups).
    pub fn quick_groups(&self) -> &[String] {
        &self.cache.quick_groups
    }

    /// Create an empty quick-command group. Ignores blank, "default", duplicates.
    pub fn add_quick_group(&mut self, name: String) {
        let n = name.trim().to_string();
        if n.is_empty() || n.eq_ignore_ascii_case("default") {
            return;
        }
        if !self.cache.quick_groups.iter().any(|g| g == &n) {
            self.cache.quick_groups.push(n);
        }
    }

    /// Delete a quick-command group; any command still in it falls back to
    /// ungrouped (the UI only offers delete on empty groups, but clear defensively).
    pub fn remove_quick_group(&mut self, name: &str) {
        self.cache.quick_groups.retain(|g| g != name);
        for c in &mut self.cache.quick_commands {
            if c.group == name {
                c.group.clear();
            }
        }
    }

    /// Rename a quick-command group, moving its commands along. No-op for
    /// blank / "default".
    pub fn rename_quick_group(&mut self, old: &str, new: String) {
        let n = new.trim().to_string();
        if n.is_empty() || n.eq_ignore_ascii_case("default") || n == old {
            return;
        }
        for g in &mut self.cache.quick_groups {
            if g == old {
                *g = n.clone();
            }
        }
        for c in &mut self.cache.quick_commands {
            if c.group == old {
                c.group = n.clone();
            }
        }
        self.cache.quick_groups.sort();
        self.cache.quick_groups.dedup();
    }

    /// Update one quick command in place by index (#55).
    pub fn update_quick_command(&mut self, index: usize, mut cmd: QuickCommand) {
        cmd.group = QuickCommand::normalize_group(&cmd.group);
        if let Some(slot) = self.cache.quick_commands.get_mut(index) {
            *slot = cmd;
        }
    }

    /// Recent command-box history, oldest first (#55).
    pub fn command_history(&self) -> &[String] {
        &self.cache.command_history
    }

    /// Append a command to the history: skips blanks, de-duplicates globally so
    /// each command appears once, and re-appends at the end so the most-recently
    /// used command is always last. Capped so it can't grow without bound (#113).
    pub fn push_command_history(&mut self, cmd: String) {
        if cmd.trim().is_empty() {
            return;
        }
        // Drop any earlier occurrence, then push → no duplicates and "last used"
        // moves to the end (bash `HISTCONTROL=erasedups` semantics).
        self.cache.command_history.retain(|c| c != &cmd);
        const CAP: usize = 200;
        self.cache.command_history.push(cmd);
        let len = self.cache.command_history.len();
        if len > CAP {
            self.cache.command_history.drain(0..len - CAP);
        }
    }

    /// Remove a single command-history entry by storage index (#96).
    pub fn remove_command_history(&mut self, index: usize) {
        if index < self.cache.command_history.len() {
            self.cache.command_history.remove(index);
        }
    }

    /// Collapse the resource sidebar on startup (default false) (#78).
    pub fn collapse_sidebar_default(&self) -> bool {
        self.cache.collapse_sidebar_default
    }

    pub fn set_collapse_sidebar_default(&mut self, v: bool) {
        self.cache.collapse_sidebar_default = v;
    }

    /// Persisted sidebar width in logical px. Falls back to the default when the
    /// stored value is unset/zero (e.g. a config created via `Default`).
    pub fn sidebar_width(&self) -> f32 {
        let w = self.cache.sidebar_width;
        if w <= 0.0 {
            default_sidebar_width()
        } else {
            w
        }
    }

    pub fn set_sidebar_width(&mut self, v: f32) {
        self.cache.sidebar_width = v;
    }

    /// Resource / SFTP panel docking geometry, persisted across restarts (#dock).
    /// Sizes fall back to their defaults when unset/zero; docks fall back to a
    /// sensible edge when the stored string is empty.
    pub fn sidebar_height(&self) -> f32 {
        let h = self.cache.sidebar_height;
        if h <= 0.0 {
            default_sidebar_height()
        } else {
            h
        }
    }
    pub fn set_sidebar_height(&mut self, v: f32) {
        self.cache.sidebar_height = v;
    }
    pub fn sidebar_dock(&self) -> String {
        let d = self.cache.sidebar_dock.trim();
        if d.is_empty() {
            "left".into()
        } else {
            d.to_string()
        }
    }
    pub fn set_sidebar_dock(&mut self, v: String) {
        self.cache.sidebar_dock = v;
    }
    pub fn sidebar_collapsed(&self) -> Option<bool> {
        self.cache.sidebar_collapsed
    }
    pub fn set_sidebar_collapsed(&mut self, v: bool) {
        self.cache.sidebar_collapsed = Some(v);
    }
    pub fn welcome_as_sidebar(&self) -> bool {
        self.cache.welcome_as_sidebar
    }
    pub fn set_welcome_as_sidebar(&mut self, v: bool) {
        self.cache.welcome_as_sidebar = v;
    }
    pub fn welcome_sidebar_width(&self) -> f32 {
        let w = self.cache.welcome_sidebar_width;
        if w <= 0.0 {
            240.0
        } else {
            w
        }
    }
    pub fn set_welcome_sidebar_width(&mut self, v: f32) {
        self.cache.welcome_sidebar_width = v;
    }
    pub fn welcome_sidebar_dock(&self) -> String {
        let d = self.cache.welcome_sidebar_dock.trim();
        if d.is_empty() {
            "left".into()
        } else {
            d.to_string()
        }
    }
    pub fn set_welcome_sidebar_dock(&mut self, v: String) {
        self.cache.welcome_sidebar_dock = v;
    }
    pub fn welcome_collapsed(&self) -> Option<bool> {
        self.cache.welcome_collapsed
    }
    pub fn set_welcome_collapsed(&mut self, v: bool) {
        self.cache.welcome_collapsed = Some(v);
    }
    /// Whether the startup new-version check is enabled (#184).
    pub fn update_check_enabled(&self) -> bool {
        !self.cache.update_check_disabled
    }
    pub fn set_update_check_enabled(&mut self, enabled: bool) {
        self.cache.update_check_disabled = !enabled;
    }
    /// Update download mirrors; the built-in list until the user edits it.
    /// Desktop only: headless builds have no `update` module.
    #[cfg(not(feature = "headless"))]
    pub fn update_mirrors(&self) -> Vec<String> {
        self.cache.update_mirrors.clone().unwrap_or_else(|| {
            crate::update::mirror::DEFAULT_MIRRORS
                .iter()
                .map(|s| s.to_string())
                .collect()
        })
    }
    /// `None` restores the built-in list.
    pub fn set_update_mirrors(&mut self, mirrors: Option<Vec<String>>) {
        self.cache.update_mirrors = mirrors;
    }
    /// The picked download source (`""` = GitHub); `None` = fastest, automatically.
    pub fn update_mirror_choice(&self) -> Option<String> {
        self.cache.update_mirror_choice.clone()
    }
    pub fn set_update_mirror_choice(&mut self, choice: Option<String>) {
        self.cache.update_mirror_choice = choice;
    }
    pub fn mcp_enabled(&self) -> bool {
        self.cache.mcp_enabled
    }
    pub fn set_mcp_enabled(&mut self, enabled: bool) {
        self.cache.mcp_enabled = enabled;
    }
    pub fn mcp_use_saved_credentials(&self) -> bool {
        self.cache.mcp_use_saved_credentials
    }
    pub fn set_mcp_use_saved_credentials(&mut self, enabled: bool) {
        self.cache.mcp_use_saved_credentials = enabled;
    }
    pub fn mcp_allow_commands(&self) -> bool {
        self.cache.mcp_allow_commands
    }
    pub fn set_mcp_allow_commands(&mut self, enabled: bool) {
        self.cache.mcp_allow_commands = enabled;
    }
    pub fn mcp_allow_file_transfers(&self) -> bool {
        self.cache.mcp_allow_file_transfers
    }
    pub fn set_mcp_allow_file_transfers(&mut self, enabled: bool) {
        self.cache.mcp_allow_file_transfers = enabled;
    }
    pub fn mcp_allow_sudo(&self) -> bool {
        self.cache.mcp_allow_sudo
    }
    pub fn set_mcp_allow_sudo(&mut self, enabled: bool) {
        self.cache.mcp_allow_sudo = enabled;
    }
    pub fn mcp_audit_enabled(&self) -> bool {
        !self.cache.mcp_audit_disabled
    }
    pub fn set_mcp_audit_enabled(&mut self, enabled: bool) {
        self.cache.mcp_audit_disabled = !enabled;
    }
    /// Where automation operations are audited (#614): beside sessions.json,
    /// so `--data-dir` / MEATSHELL_DATA_DIR profiles keep separate logs.
    pub fn audit_log_path(&self) -> PathBuf {
        self.path.with_file_name("mcp-audit.jsonl")
    }
    /// Background opacity shared by every page/window over a wallpaper. The
    /// settings slider shows it as transparency (0 = wallpaper fully visible,
    /// 1 = fully covered).
    pub fn wallpaper_overlay(&self) -> f32 {
        self.cache.wallpaper_overlay.clamp(0.0, 1.0)
    }
    pub fn set_wallpaper_overlay(&mut self, v: f32) {
        self.cache.wallpaper_overlay = v.clamp(0.0, 1.0);
    }
    /// Panel opacity a wallpaper display mode starts from: transparency 20%
    /// for "transparency", 60% for frosted glass.
    pub fn wallpaper_mode_overlay(frost: bool) -> f32 {
        1.0 - if frost {
            FROSTED_MODE_WALLPAPER_TRANSPARENCY
        } else {
            TRANSPARENT_MODE_WALLPAPER_TRANSPARENCY
        }
    }
    /// Panel layout: false = rounded floating cards with gaps (default),
    /// true = square flush panels divided by 1px lines.
    pub fn flat_panels(&self) -> bool {
        self.cache.flat_panels
    }
    pub fn set_flat_panels(&mut self, flat: bool) {
        self.cache.flat_panels = flat;
    }
    /// Keep dialogs, menus, dropdowns and editors opaque over a wallpaper.
    pub fn opaque_popups(&self) -> bool {
        self.cache.opaque_popups
    }
    pub fn set_opaque_popups(&mut self, on: bool) {
        self.cache.opaque_popups = on;
    }
    /// Colour theme preset id; "" = the default MeatShell palette.
    pub fn color_theme(&self) -> &str {
        &self.cache.color_theme
    }
    pub fn set_color_theme(&mut self, id: impl Into<String>) {
        self.cache.color_theme = id.into();
    }
    /// `#RRGGBB` of the custom colour theme ("" = not set yet).
    pub fn color_theme_custom(&self) -> &str {
        &self.cache.color_theme_custom
    }
    pub fn set_color_theme_custom(&mut self, hex: impl Into<String>) {
        self.cache.color_theme_custom = hex.into();
    }
    /// Whether a wallpaper recolours the interface (on by default).
    pub fn immersive_colors(&self) -> bool {
        !self.cache.immersive_colors_disabled
    }
    pub fn set_immersive_colors(&mut self, on: bool) {
        self.cache.immersive_colors_disabled = !on;
    }
    /// Whether the wallpaper display mode is "frosted-glass" (default is
    /// "transparency", which keeps the wallpaper sharp).
    pub fn wallpaper_frost(&self) -> bool {
        self.cache.wallpaper_display_mode == "frosted-glass"
    }
    pub fn set_wallpaper_frost(&mut self, on: bool) {
        self.cache.wallpaper_display_mode = if on { "frosted-glass".into() } else { String::new() };
    }
    /// Terminal colour scheme id for dark (`dark == true`) or light mode;
    /// "" = the default MeatShell terminal colours.
    pub fn terminal_scheme(&self, dark: bool) -> &str {
        if dark {
            &self.cache.terminal_scheme_dark
        } else {
            &self.cache.terminal_scheme_light
        }
    }
    pub fn set_terminal_scheme(&mut self, dark: bool, id: impl Into<String>) {
        if dark {
            self.cache.terminal_scheme_dark = id.into();
        } else {
            self.cache.terminal_scheme_light = id.into();
        }
    }
    pub fn panel_font(&self) -> u32 {
        if self.cache.panel_font == 0 {
            100
        } else {
            self.cache.panel_font
        }
    }
    pub fn set_panel_font(&mut self, percent: u32) {
        self.cache.panel_font = percent.clamp(80, 160);
    }
    /// SSH keepalive on/off (Settings › Connection, #515). On by default.
    pub fn ssh_keepalive_enabled(&self) -> bool {
        !self.cache.ssh_keepalive_disabled
    }
    /// Seconds of server silence before a keepalive is sent.
    pub fn ssh_keepalive_interval(&self) -> u32 {
        let (lo, hi) = crate::ssh::KEEPALIVE_INTERVAL_RANGE;
        match self.cache.ssh_keepalive_interval {
            0 => crate::ssh::KEEPALIVE_DEFAULT_INTERVAL,
            v => v.clamp(lo, hi),
        }
    }
    /// Unanswered keepalives before a connection counts as dead.
    pub fn ssh_keepalive_max(&self) -> u32 {
        let (lo, hi) = crate::ssh::KEEPALIVE_MAX_RANGE;
        match self.cache.ssh_keepalive_max {
            0 => crate::ssh::KEEPALIVE_DEFAULT_MAX,
            v => v.clamp(lo, hi),
        }
    }
    /// Store the keepalive setting and apply it to connections opened from
    /// now on (existing connections keep the values they were opened with).
    pub fn set_ssh_keepalive(&mut self, enabled: bool, interval_secs: u32, max_missed: u32) {
        let (lo, hi) = crate::ssh::KEEPALIVE_INTERVAL_RANGE;
        self.cache.ssh_keepalive_disabled = !enabled;
        self.cache.ssh_keepalive_interval = interval_secs.clamp(lo, hi);
        let (lo, hi) = crate::ssh::KEEPALIVE_MAX_RANGE;
        self.cache.ssh_keepalive_max = max_missed.clamp(lo, hi);
        self.apply_ssh_keepalive();
    }
    /// Push the saved keepalive into the SSH layer. Called on load so the
    /// GUI, `meatshell mcp serve` and automation all use the saved value.
    fn apply_ssh_keepalive(&self) {
        crate::ssh::set_keepalive(
            self.ssh_keepalive_enabled(),
            self.ssh_keepalive_interval(),
            self.ssh_keepalive_max(),
        );
    }
    /// Outbound SSH / SFTP / Telnet proxy mode (#667): "env" (default),
    /// "direct" or "custom".
    pub fn proxy_mode(&self) -> &str {
        match self.cache.proxy_mode.as_str() {
            "direct" => "direct",
            "custom" => "custom",
            _ => "env",
        }
    }
    /// Global outbound proxy URL for `proxy_mode = "custom"`.
    pub fn proxy_url(&self) -> &str {
        self.cache.proxy_url.as_str()
    }
    /// Saved bypass list merged with `NO_PROXY` (see `proxy_bypassed`).
    pub fn proxy_no_proxy(&self) -> &str {
        &self.cache.proxy_no_proxy
    }
    /// Store the outbound proxy settings and push them to the SSH layer;
    /// connections opened from now on use them (#667).
    pub fn set_proxy_settings(&mut self, mode: &str, url: &str, no_proxy: &str) {
        let mode = match mode.trim() {
            "direct" => "direct",
            "custom" => "custom",
            _ => "env",
        };
        self.cache.proxy_mode = mode.to_string();
        self.cache.proxy_url = Secret::new(url.trim().to_string());
        self.cache.proxy_no_proxy = no_proxy.trim().to_string();
        self.apply_proxy_settings();
    }
    /// Push the saved proxy settings into the SSH layer. Called on load so the
    /// GUI, `meatshell mcp serve` and automation all use the saved values.
    fn apply_proxy_settings(&self) {
        crate::ssh::set_proxy_settings(
            self.proxy_mode(),
            self.proxy_url(),
            self.proxy_no_proxy(),
        );
    }
    pub fn sftp_panel_width(&self) -> f32 {
        let w = self.cache.sftp_panel_width;
        if w <= 0.0 {
            default_sftp_width()
        } else {
            w
        }
    }
    pub fn set_sftp_panel_width(&mut self, v: f32) {
        self.cache.sftp_panel_width = v;
    }
    pub fn sftp_panel_height(&self) -> f32 {
        let h = self.cache.sftp_panel_height;
        if h <= 0.0 {
            default_sftp_height()
        } else {
            h
        }
    }
    pub fn set_sftp_panel_height(&mut self, v: f32) {
        self.cache.sftp_panel_height = v;
    }
    pub fn sftp_tree_width(&self) -> f32 {
        let width = self.cache.sftp_tree_width;
        if width <= 0.0 {
            default_sftp_tree_width()
        } else {
            width.clamp(120.0, 420.0)
        }
    }
    pub fn set_sftp_tree_width(&mut self, width: f32) {
        self.cache.sftp_tree_width = width.clamp(120.0, 420.0);
    }
    pub fn sftp_visible_columns(&self) -> Vec<String> {
        const COLUMNS: &[&str] = &[
            "name",
            "type",
            "size",
            "modified",
            "permissions",
            "owner",
            "group",
        ];
        if self.cache.sftp_visible_columns.is_empty() {
            return COLUMNS.iter().map(|column| (*column).to_string()).collect();
        }
        let mut columns: Vec<String> = self
            .cache
            .sftp_visible_columns
            .iter()
            .filter(|column| COLUMNS.contains(&column.as_str()))
            .cloned()
            .collect();
        if !columns.iter().any(|column| column == "name") {
            columns.insert(0, "name".to_string());
        }
        columns
    }
    pub fn set_sftp_visible_columns(&mut self, columns: Vec<String>) {
        let allowed = [
            "name",
            "type",
            "size",
            "modified",
            "permissions",
            "owner",
            "group",
        ];
        let mut normalized: Vec<String> = columns
            .into_iter()
            .filter(|column| allowed.contains(&column.as_str()))
            .collect();
        normalized.dedup();
        if !normalized.iter().any(|column| column == "name") {
            normalized.insert(0, "name".to_string());
        }
        self.cache.sftp_visible_columns = normalized;
    }
    /// Whether the SFTP panel opens in the split (local/remote) view (#532).
    pub fn sftp_split_enabled(&self) -> bool {
        self.cache.sftp_split_enabled
    }
    pub fn set_sftp_split_enabled(&mut self, enabled: bool) {
        self.cache.sftp_split_enabled = enabled;
    }
    /// Last local folder the split view showed ("" = use the home folder).
    pub fn sftp_local_dir(&self) -> String {
        let dir = self.cache.sftp_local_dir.trim();
        if dir.is_empty() || !std::path::Path::new(dir).is_absolute() {
            String::new()
        } else {
            dir.to_string()
        }
    }
    pub fn set_sftp_local_dir(&mut self, dir: &str) {
        let dir = dir.trim();
        if dir.is_empty() || !std::path::Path::new(dir).is_absolute() {
            self.cache.sftp_local_dir.clear();
        } else {
            self.cache.sftp_local_dir = dir.to_string();
        }
    }
    /// Local half of the split view as a share of the panel width. 0.0 keeps
    /// the even split; anything else is held to 20–80% so neither pane can be
    /// squeezed away on a narrow dock.
    pub fn sftp_local_split(&self) -> f32 {
        let ratio = self.cache.sftp_local_split;
        if ratio > 0.0 {
            ratio.clamp(0.2, 0.8)
        } else {
            0.0
        }
    }
    pub fn set_sftp_local_split(&mut self, ratio: f32) {
        self.cache.sftp_local_split = if ratio > 0.0 {
            ratio.clamp(0.2, 0.8)
        } else {
            0.0
        };
    }
    /// Local folder bookmarks / recent folders for the split view (#532).
    pub fn local_places(&self) -> crate::config::LocalPlaces {
        self.cache.local_places.normalized()
    }
    /// Local pane: show entries the OS marks hidden / system.
    pub fn sftp_local_show_hidden(&self) -> bool {
        self.cache.sftp_local_show_hidden
    }
    pub fn set_sftp_local_show_hidden(&mut self, show: bool) {
        self.cache.sftp_local_show_hidden = show;
    }
    /// Local pane sort column ("" = folders first, natural name order).
    pub fn sftp_local_sort_key(&self) -> String {
        let key = self.cache.sftp_local_sort_key.trim();
        match key {
            "name" | "size" | "modified" | "type" => key.to_string(),
            _ => String::new(),
        }
    }
    pub fn set_sftp_local_sort_key(&mut self, key: &str) {
        self.cache.sftp_local_sort_key = match key.trim() {
            "name" | "size" | "modified" | "type" => key.trim().to_string(),
            _ => String::new(),
        };
        if self.cache.sftp_local_sort_key.is_empty() {
            self.cache.sftp_local_sort_dir = 0;
        }
    }
    /// 0 = default order, 1 = ascending, -1 = descending.
    pub fn sftp_local_sort_dir(&self) -> i32 {
        if self.sftp_local_sort_key().is_empty() {
            0
        } else {
            self.cache.sftp_local_sort_dir.clamp(-1, 1)
        }
    }
    pub fn set_sftp_local_sort_dir(&mut self, dir: i32) {
        self.cache.sftp_local_sort_dir = dir.clamp(-1, 1);
    }    /// Edit the local places; empty entries are dropped so the config only
    /// carries a `local_places` object when something is actually saved.
    pub fn update_local_places<R>(
        &mut self,
        f: impl FnOnce(&mut crate::config::LocalPlaces) -> R,
    ) -> R {
        let places = &mut self.cache.local_places;
        let out = f(places);
        if places.is_empty() {
            self.cache.local_places = Default::default();
        }
        out
    }
    /// Recently opened connections, most recent first.
    pub fn recent_connections(&self) -> Vec<crate::config::RecentConnection> {
        crate::config::normalized_recent_connections(&self.cache.recent_connections)
    }
    /// Remember that session `id` was just opened.
    pub fn record_connection(&mut self, id: &str) {
        let mut list = self.recent_connections();
        crate::config::record_recent_connection(&mut list, id, chrono::Utc::now().timestamp());
        self.cache.recent_connections = list;
    }
    /// Forget one session from the recent list.
    pub fn remove_recent_connection(&mut self, id: &str) {
        self.cache.recent_connections.retain(|entry| entry.id != id);
    }
    pub fn clear_recent_connections(&mut self) {
        self.cache.recent_connections.clear();
    }
    pub fn sftp_dock(&self) -> String {
        let d = self.cache.sftp_dock.trim();
        if d.is_empty() {
            "bottom".into()
        } else {
            d.to_string()
        }
    }
    pub fn set_sftp_dock(&mut self, v: String) {
        self.cache.sftp_dock = v;
    }
    /// Last window size in logical px; `(0,0)` means unset (use the default).
    pub fn window_size(&self) -> (f32, f32) {
        (self.cache.window_width, self.cache.window_height)
    }
    pub fn set_window_size(&mut self, w: f32, h: f32) {
        self.cache.window_width = w;
        self.cache.window_height = h;
    }

    pub fn auto_collapse_home(&self) -> bool {
        self.cache.auto_collapse_home
    }

    pub fn set_auto_collapse_home(&mut self, v: bool) {
        self.cache.auto_collapse_home = v;
    }

    /// Collapse the SFTP panel on startup (default false) (#78).
    pub fn collapse_sftp_default(&self) -> bool {
        self.cache.collapse_sftp_default
    }

    pub fn set_collapse_sftp_default(&mut self, v: bool) {
        self.cache.collapse_sftp_default = v;
    }

    /// Mirror SFTP uploads to other sessions while session-sync is on (default
    /// false). Only has effect when the session-sync toggle is on.
    pub fn sync_upload(&self) -> bool {
        self.cache.sync_upload
    }

    pub fn set_sync_upload(&mut self, v: bool) {
        self.cache.sync_upload = v;
    }

    pub fn webdav_enabled(&self) -> bool {
        self.cache.webdav_enabled
    }

    pub fn webdav_url(&self) -> &str {
        &self.cache.webdav_url
    }

    pub fn webdav_username(&self) -> &str {
        &self.cache.webdav_username
    }

    pub fn webdav_password(&self) -> &str {
        self.cache.webdav_password.as_str()
    }

    pub fn webdav_remote_path(&self) -> &str {
        if self.cache.webdav_remote_path.trim().is_empty() {
            "meatshell-connections.json"
        } else {
            &self.cache.webdav_remote_path
        }
    }

    pub fn webdav_accept_invalid_certs(&self) -> bool {
        self.cache.webdav_accept_invalid_certs
    }

    pub fn set_webdav_settings(
        &mut self,
        enabled: bool,
        url: String,
        username: String,
        password: String,
        remote_path: String,
        accept_invalid_certs: bool,
    ) {
        self.cache.webdav_enabled = enabled;
        self.cache.webdav_url = url.trim().trim_end_matches('/').to_string();
        self.cache.webdav_username = username.trim().to_string();
        self.cache.webdav_password = Secret::new(password);
        self.cache.webdav_remote_path = if remote_path.trim().is_empty() {
            "meatshell-connections.json".to_string()
        } else {
            remote_path.trim().trim_start_matches('/').to_string()
        };
        self.cache.webdav_accept_invalid_certs = accept_invalid_certs;
    }

    /// Per-edge stacks of simultaneously-expanded docked panels (#dock-stack).
    /// The stored value is sanitised (unknown kinds dropped, repeated kinds
    /// collapsed, ratios renormalised to sum to 1) before it is handed out.
    pub fn dock_stacks(&self) -> Vec<DockEdgeSer> {
        let mut out: Vec<DockEdgeSer> = Vec::new();
        // A panel can only occupy one edge: the first edge a kind appears in
        // wins across the whole store, so a corrupt config with the same panel
        // on two edges cannot hide it from both.
        let mut seen: std::collections::HashSet<String> = Default::default();
        for e in self
            .cache
            .dock_stacks
            .iter()
            .cloned()
            .filter_map(sanitize_edge)
        {
            let mut edge = e;
            edge.slots.retain(|s| seen.insert(s.kind.clone()));
            if edge.slots.len() >= 2 {
                out.push(edge);
            }
        }
        out
    }

    pub fn set_dock_stacks(&mut self, stacks: Vec<DockEdgeSer>) {
        self.cache.dock_stacks = stacks.into_iter().filter_map(sanitize_edge).collect();
    }

    /// Whether each download prompts for a save location (default false) (#87).
    pub fn download_always_ask(&self) -> bool {
        self.cache.download_always_ask
    }

    pub fn set_download_always_ask(&mut self, ask: bool) {
        self.cache.download_always_ask = ask;
    }

    pub fn download_resume(&self) -> bool {
        self.cache.download_resume
    }

    pub fn set_download_resume(&mut self, enabled: bool) {
        self.cache.download_resume = enabled;
    }

    // ── Session groups / folders (#41) ────────────────────────────────────

    /// Explicit groups (empty folders included). "default" is implicit.
    pub fn groups(&self) -> &[String] {
        &self.cache.groups
    }

    pub fn collapsed_session_groups(&self) -> Option<&[String]> {
        self.cache.collapsed_session_groups.as_deref()
    }

    /// Remember a Quick Connect folder's open/closed state. On the first
    /// interaction, materialise the default-collapsed state for every existing
    /// folder so expanding one folder does not accidentally expand the rest.
    pub fn set_session_group_collapsed(&mut self, name: &str, collapsed: bool) {
        if self.cache.collapsed_session_groups.is_none() {
            // Built-in groups: local shells, and the detected agent CLIs (#427).
            let mut groups = vec!["system".to_string(), "agents".to_string()];
            if self
                .cache
                .sessions
                .iter()
                .any(|session| session.group.is_empty())
            {
                groups.push("default".to_string());
            }
            // Every displayed folder, implicit parents of nested ones included.
            groups.extend(named_display_groups(&self.cache.groups, &self.cache.sessions, &[]));
            groups.sort();
            groups.dedup();
            self.cache.collapsed_session_groups = Some(groups);
        }

        let groups = self.cache.collapsed_session_groups.as_mut().unwrap();
        groups.retain(|group| group != name);
        if collapsed {
            groups.push(name.to_string());
            groups.sort();
            groups.dedup();
        }
    }

    /// Whether a user group already exists, including groups inferred from
    /// sessions that were created before explicit group records were added.
    ///
    /// Nested paths (#590) are compared in canonical form, and a parent that
    /// exists only because something is filed beneath it counts too.
    pub fn session_group_exists(&self, name: &str) -> bool {
        let target = normalize_group_path(name);
        if target.is_empty() {
            return false;
        }
        named_display_groups(&self.cache.groups, &self.cache.sessions, &[])
            .iter()
            .any(|group| group.eq_ignore_ascii_case(&target))
    }

    /// Create an empty group. Ignores blank/reserved names and duplicates.
    pub fn add_group(&mut self, name: String) {
        let n = normalize_group_path(&name);
        if n.is_empty() || is_reserved_session_group(&n) || self.session_group_exists(&n) {
            return;
        }
        self.cache.groups.push(n.clone());
        if let Some(groups) = &mut self.cache.collapsed_session_groups {
            groups.push(n);
            groups.sort();
            groups.dedup();
        }
    }

    /// Delete a group. Any session still in it falls back to ungrouped — the UI
    /// only offers delete on empty groups, but we clear sessions defensively.
    pub fn remove_group(&mut self, name: &str) {
        if is_reserved_session_group(name.trim()) {
            return;
        }
        // The whole subtree goes with it (#590): the UI only offers delete
        // when no session is filed anywhere beneath the folder.
        self.cache.groups.retain(|g| !group_in_subtree(g, name));
        if let Some(groups) = &mut self.cache.collapsed_session_groups {
            groups.retain(|group| !group_in_subtree(group, name));
        }
        self.cache
            .session_group_colors
            .retain(|group, _| !group_in_subtree(group, name));
        self.cache
            .session_group_order
            .retain(|group| !group_in_subtree(group, name));
        for s in &mut self.cache.sessions {
            if group_in_subtree(&s.group, name) {
                s.group.clear();
            }
        }
    }

    /// Rename a group, moving its sessions along. No-op for reserved names.
    ///
    /// `new` is a full path, so a rename can also re-parent the folder; the
    /// whole subtree moves with it — subfolders, sessions, open/closed state
    /// and colours (#590). A folder cannot be moved into itself.
    pub fn rename_group(&mut self, old: &str, new: String) {
        let n = normalize_group_path(&new);
        if n.is_empty()
            || is_reserved_session_group(old.trim())
            || is_reserved_session_group(&n)
            || n == old
            || group_in_subtree(&n, old)
            || (!n.eq_ignore_ascii_case(old) && self.session_group_exists(&n))
        {
            return;
        }
        let remap = |path: &mut String| {
            if group_in_subtree(path, old) {
                *path = format!("{n}{}", &path[old.len()..]);
            }
        };
        for g in &mut self.cache.groups {
            remap(g);
        }
        for s in &mut self.cache.sessions {
            remap(&mut s.group);
        }
        if let Some(groups) = &mut self.cache.collapsed_session_groups {
            for group in groups.iter_mut() {
                remap(group);
            }
            groups.sort();
            groups.dedup();
        }
        for group in &mut self.cache.session_group_order {
            remap(group);
        }
        // The folder keeps its colour under the new name (#561), and so does
        // every subfolder.
        let colors = std::mem::take(&mut self.cache.session_group_colors);
        for (mut group, color) in colors {
            remap(&mut group);
            self.cache.session_group_colors.insert(group, color);
        }
        self.cache.groups.sort();
        self.cache.groups.dedup();
    }

    /// Folders moved by hand, in display order (#654).
    pub fn session_group_order(&self) -> &[String] {
        &self.cache.session_group_order
    }

    /// Move a folder one place up (`dir < 0`) or down among the folders of the
    /// same parent; its subfolders come along. Returns whether it moved.
    pub fn move_session_group(&mut self, name: &str, dir: isize) -> bool {
        let mut siblings = named_display_groups(
            &self.cache.groups,
            &self.cache.sessions,
            &self.cache.session_group_order,
        );
        siblings.retain(|group| group_parent(group) == group_parent(name));
        let Some(from) = siblings.iter().position(|group| group == name) else {
            return false;
        };
        let to = if dir < 0 { from.checked_sub(1) } else { Some(from + 1) };
        let Some(to) = to.filter(|&to| to < siblings.len()) else {
            return false;
        };
        siblings.swap(from, to);
        // Pin the whole level, so the neighbours keep the places they had.
        self.cache
            .session_group_order
            .retain(|group| !siblings.contains(group));
        self.cache.session_group_order.extend(siblings);
        true
    }

    // ── Quick Connect label colours (#561) ────────────────────────────────

    /// Folder colour by display group name ("default" = ungrouped).
    pub fn session_group_colors(&self) -> &std::collections::BTreeMap<String, String> {
        &self.cache.session_group_colors
    }

    /// Set or clear (blank / invalid → clear) a folder's label colour.
    pub fn set_session_group_color(&mut self, group: &str, color: &str) {
        let group = group.trim();
        if group.is_empty() {
            return;
        }
        // Ungrouped sessions display under "default", whatever its casing.
        let key = if group.eq_ignore_ascii_case("default") {
            "default".to_string()
        } else {
            normalize_group_path(group)
        };
        match normalize_label_color(color) {
            Some(color) => {
                self.cache.session_group_colors.insert(key, color);
            }
            None => {
                self.cache.session_group_colors.remove(&key);
            }
        }
    }

    /// Set or clear (blank / invalid → clear) a saved session's label colour.
    /// Returns false when no saved session has that id.
    pub fn set_session_color(&mut self, id: &str, color: &str) -> bool {
        let color = normalize_label_color(color).unwrap_or_default();
        match self.cache.sessions.iter_mut().find(|session| session.id == id) {
            Some(session) => {
                session.color = color;
                true
            }
            None => false,
        }
    }

    pub fn save(&self) -> Result<()> {
        let _lock = lock_config(&self.path)?;
        if read_config_snapshot(&self.path)? != *self.disk_snapshot.borrow() {
            anyhow::bail!("Configuration changed in another process; reload before saving. Existing connections were preserved.");
        }
        // Build a disk copy where every non-empty password is encrypted.
        let mut disk = self.cache.clone();
        for credential in &mut disk.credentials {
            if !credential.password.is_empty() && !credential.password.is_local_ciphertext() {
                let enc = Self::encrypt(&self.key, credential.password.as_str())?;
                credential.password = Secret::new(enc);
            }
            if !credential.private_key_inline.is_empty()
                && !credential.private_key_inline.is_local_ciphertext()
            {
                let enc = Self::encrypt(&self.key, credential.private_key_inline.as_str())?;
                credential.private_key_inline = Secret::new(enc);
            }
        }
        for session in &mut disk.sessions {
            // A linked session's secrets live in its credential (#526); keep
            // only one copy on disk. Load fills them back in.
            if !session.credential_id.is_empty() {
                session.password = Secret::default();
                session.private_key_inline = Secret::default();
            }
            if !session.password.is_empty()
                && !session.password.is_local_ciphertext()
            {
                let enc = Self::encrypt(&self.key, session.password.as_str())?;
                session.password = Secret::new(enc);
            }
            if !session.private_key_inline.is_empty()
                && !session.private_key_inline.is_local_ciphertext()
            {
                let enc = Self::encrypt(&self.key, session.private_key_inline.as_str())?;
                session.private_key_inline = Secret::new(enc);
            }
            for trigger in &mut session.triggers {
                if !trigger.response.is_empty()
                    && !trigger.response.is_local_ciphertext()
                {
                    let enc = Self::encrypt(&self.key, trigger.response.as_str())?;
                    trigger.response = Secret::new(enc);
                }
            }
        }
        if !disk.webdav_password.is_empty()
            && !disk.webdav_password.is_local_ciphertext()
        {
            let enc = Self::encrypt(&self.key, disk.webdav_password.as_str())?;
            disk.webdav_password = Secret::new(enc);
        }
        if !disk.proxy_url.is_empty() && !disk.proxy_url.is_local_ciphertext() {
            let enc = Self::encrypt(&self.key, disk.proxy_url.as_str())?;
            disk.proxy_url = Secret::new(enc);
        }
        let raw = serde_json::to_string_pretty(&disk)?;
        // Write to a sibling temp file then rename — cheap atomicity.
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, &raw).with_context(|| format!("failed to write {}", tmp.display()))?;
        // Restrict to owner-only before publishing (#34): sessions.json holds
        // (encrypted) credentials, so it shouldn't be world-readable. Set 0600
        // on the temp file so the permission is already in place at rename.
        // Windows %APPDATA% is owner-restricted by default ACLs — no-op there.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
                .with_context(|| format!("failed to set permissions on {}", tmp.display()))?;
        }
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("failed to finalise {}", self.path.display()))?;
        *self.disk_snapshot.borrow_mut() = Some(raw.clone());
        self.sync_backup(&raw);
        Ok(())
    }

    fn sync_backup(&self, raw: &str) {
        let Some(backup_dir) = &self.backup_dir else {
            return;
        };
        if let Err(e) = fs::create_dir_all(backup_dir) {
            tracing::warn!(
                "failed to create user config backup dir {}: {e}",
                backup_dir.display()
            );
            return;
        }

        let backup_sessions = backup_dir.join("sessions.json");
        let tmp = backup_sessions.with_extension("json.tmp");
        if let Err(e) = fs::write(&tmp, raw) {
            tracing::warn!("failed to write {}: {e}", tmp.display());
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        if let Err(e) = fs::rename(&tmp, &backup_sessions) {
            tracing::warn!("failed to finalise {}: {e}", backup_sessions.display());
        }

        if let Some(config_dir) = self.path.parent() {
            for name in ["secret.key", "known_hosts"] {
                let src = config_dir.join(name);
                let dst = backup_dir.join(name);
                if src.exists() {
                    if let Err(e) = fs::copy(&src, &dst) {
                        tracing::warn!(
                            "failed to sync {} to user config backup {}: {e}",
                            src.display(),
                            dst.display()
                        );
                    }
                    #[cfg(unix)]
                    if name == "secret.key" {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o600));
                    }
                }
            }
        }
    }

    // ── Portable export / import (issue #46) ──────────────────────────────

    /// Encrypt a password with the portable export key → `"enc:exp:v1:<b64>"`.
    fn encrypt_export(plaintext: &str) -> Result<String> {
        let cipher = ChaCha20Poly1305::new((&Self::EXPORT_KEY).into());
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ciphertext = cipher
            .encrypt(&nonce, plaintext.as_bytes())
            .map_err(|e| anyhow::anyhow!("export encrypt error: {e}"))?;
        let mut blob = nonce.to_vec();
        blob.extend_from_slice(&ciphertext);
        Ok(format!(
            "{}{}",
            Self::EXPORT_PREFIX,
            URL_SAFE_NO_PAD.encode(&blob)
        ))
    }

    /// Decrypt a value produced by [`Self::encrypt_export`]; `None` if it isn't one.
    fn decrypt_export(s: &str) -> Option<String> {
        let b64 = s.strip_prefix(Self::EXPORT_PREFIX)?;
        let blob = URL_SAFE_NO_PAD.decode(b64).ok()?;
        if blob.len() < 12 {
            return None;
        }
        let (nonce_bytes, ciphertext) = blob.split_at(12);
        let cipher = ChaCha20Poly1305::new((&Self::EXPORT_KEY).into());
        let nonce = chacha20poly1305::Nonce::from_slice(nonce_bytes);
        let plain = cipher.decrypt(nonce, ciphertext).ok()?;
        String::from_utf8(plain).ok()
    }

    /// Export all sessions to a portable JSON file. Passwords are re-encrypted
    /// with the built-in export key; everything else stays plaintext so the
    /// file is human-readable and editable. Returns the number of sessions.
    pub fn export_json(&self) -> Result<(String, usize)> {
        let mut out = ExportFile {
            meatshell_export: 1,
            sessions: self.cache.sessions.clone(),
        };
        for s in &mut out.sessions {
            // `cache` holds plaintext passwords; obfuscate with the export key.
            if !s.password.is_empty() {
                let enc = Self::encrypt_export(s.password.as_str())?;
                s.password = Secret::new(enc);
            }
            if !s.private_key_inline.is_empty() {
                let enc = Self::encrypt_export(s.private_key_inline.as_str())?;
                s.private_key_inline = Secret::new(enc);
            }
            for trigger in &mut s.triggers {
                if !trigger.response.is_empty() {
                    let enc = Self::encrypt_export(trigger.response.as_str())?;
                    trigger.response = Secret::new(enc);
                }
            }
            // `last_used` is machine-local noise — don't carry it across.
            s.last_used = None;
            // Saved credentials stay on this machine (#526); the session
            // already holds its own copy of the login, so it stands alone.
            s.credential_id.clear();
        }
        Ok((serde_json::to_string_pretty(&out)?, out.sessions.len()))
    }

    /// Export all sessions to a portable JSON file. Passwords are re-encrypted
    /// with the built-in export key; everything else stays plaintext so the
    /// file is human-readable and editable. Returns the number of sessions.
    pub fn export_to(&self, path: &Path) -> Result<usize> {
        let (raw, count) = self.export_json()?;
        fs::write(path, raw).with_context(|| format!("failed to write {}", path.display()))?;
        Ok(count)
    }
}

/// Isolated fixture for controller tests; never resolves the user's profile.
#[cfg(test)]
pub(crate) fn fixture_store(path: PathBuf, sessions: Vec<Session>) -> ConfigStore {
    let mut store = tests::temp_store();
    store.path = path;
    store.cache.sessions = sessions;
    store
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp_store() -> ConfigStore {
        let path = std::env::temp_dir().join(format!("ms-test-{}.json", Uuid::new_v4()));
        ConfigStore {
            path,
            backup_dir: None,
            disk_snapshot: std::cell::RefCell::new(None),
            cache: ConfigFile::default(),
            key: [7u8; 32],
        }
    }

    #[test]
    fn right_click_copy_is_opt_in_and_persists_without_disabling_paste_confirmation() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(!store.right_click_copy());
        store.set_right_click_copy(true);
        store.save().unwrap();
        let disk: ConfigFile = serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert!(disk.right_click_copy);
        assert!(!disk.paste_confirm_disabled);
        store.set_right_click_copy(false);
        store.save().unwrap();
        let disk: ConfigFile = serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert!(!disk.right_click_copy);
        let _ = std::fs::remove_file(&store.path);
    }


    #[test]
    fn wallpaper_modes_preset_the_transparency_slider() {
        let mut store = temp_store();
        // The slider shows round((1 - overlay) * 100) percent.
        let shown = |overlay: f32| ((1.0 - overlay) * 100.0).round() as i32;
        store.set_wallpaper_overlay(ConfigStore::wallpaper_mode_overlay(false));
        assert_eq!(shown(store.wallpaper_overlay()), 20);
        store.set_wallpaper_overlay(ConfigStore::wallpaper_mode_overlay(true));
        assert_eq!(shown(store.wallpaper_overlay()), 60);
    }

    #[test]
    fn issue_590_group_paths_normalize_and_relate() {
        assert_eq!(normalize_group_path(" a / /b/ "), "a/b");
        assert_eq!(normalize_group_path("///"), "");
        assert_eq!(group_parent("a/b/c"), Some("a/b"));
        assert_eq!(group_parent("a"), None);
        assert_eq!(group_leaf("a/b/c"), "c");
        assert_eq!(group_depth("a/b/c"), 2);
        assert_eq!(group_ancestors("a/b/c").collect::<Vec<_>>(), ["a/b", "a"]);
        assert!(group_in_subtree("a/b", "a"));
        assert!(group_in_subtree("a", "a"));
        assert!(!group_in_subtree("ab", "a"), "a sibling with a shared prefix is not a child");
        assert!(is_reserved_session_group("System/x"));
        assert!(!is_reserved_session_group("prod/system"));
    }

    #[test]
    fn issue_590_display_groups_add_parents_in_tree_order() {
        let mut s = sample_session("db");
        s.group = "a/b".into();
        let explicit = vec!["b".to_string(), "a-x".to_string(), "A/c/d".to_string()];
        assert_eq!(
            named_display_groups(&explicit, &[s], &[]),
            ["A", "a", "a/b", "A/c", "A/c/d", "a-x", "b"]
        );
    }

    #[test]
    fn issue_590_rename_moves_the_whole_subtree() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        let mut s = sample_session("db");
        s.group = "proj/dev".into();
        store.cache.sessions.push(s);
        store.cache.groups = vec!["proj".into(), "proj/test".into(), "projx".into()];
        store.cache.collapsed_session_groups = Some(vec!["proj/test".into()]);
        store.set_session_group_color("proj/dev", "#30a46c");

        // Into its own subtree: refused.
        store.rename_group("proj", "proj/inner".into());
        assert_eq!(store.cache.sessions[0].group, "proj/dev");

        store.rename_group("proj", " app ".into());
        assert_eq!(store.cache.sessions[0].group, "app/dev");
        assert_eq!(store.cache.groups, ["app", "app/test", "projx"]);
        assert_eq!(store.collapsed_session_groups().unwrap(), ["app/test"]);
        assert!(store.session_group_colors().contains_key("app/dev"));
        assert!(store.session_group_exists("APP/DEV"));
        // The implicit parent of a nested folder counts as existing.
        store.cache.groups.clear();
        assert!(store.session_group_exists("app"));
    }

    #[test]
    fn issue_590_remove_takes_the_subtree_and_load_normalizes_paths() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        store.cache.groups = vec!["a".into(), "a/b".into(), "a/b/c".into(), "ab".into()];
        store.set_session_group_color("a/b/c", "#3e63dd");
        store.remove_group("a/b");
        assert_eq!(store.cache.groups, ["a", "ab"]);
        assert!(store.session_group_colors().is_empty());

        let mut s = sample_session("web");
        s.group = " prod / web ".into();
        store.upsert(s);
        assert_eq!(store.cache.sessions[0].group, "prod/web");

        let mut cfg = ConfigFile {
            groups: vec![" x / y ".into(), "x/y".into()],
            collapsed_session_groups: Some(vec!["x /y".into()]),
            ..ConfigFile::default()
        };
        assert!(normalize_session_group_paths(&mut cfg));
        assert_eq!(cfg.groups, ["x/y"]);
        assert_eq!(cfg.collapsed_session_groups.unwrap(), ["x/y"]);
    }

    #[test]
    fn issue_654_folders_move_among_their_siblings_and_keep_the_order() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        store.cache.groups = ["a", "b", "b/x", "b/y", "b/z", "c"].map(String::from).to_vec();
        let shown = |store: &ConfigStore| {
            named_display_groups(store.groups(), store.sessions(), store.session_group_order())
        };

        assert!(store.move_session_group("b/z", -1));
        assert_eq!(shown(&store), ["a", "b", "b/x", "b/z", "b/y", "c"]);
        // A folder takes its subfolders along, and never leaves its parent.
        assert!(store.move_session_group("b", -1));
        assert_eq!(shown(&store), ["b", "b/x", "b/z", "b/y", "a", "c"]);
        assert!(!store.move_session_group("b", -1));
        assert!(!store.move_session_group("b/y", 1));
        assert!(!store.move_session_group("missing", 1));

        // New folders go last; a rename keeps its place, a delete frees it.
        store.add_group("b/a".into());
        store.rename_group("b", "q".into());
        assert_eq!(shown(&store), ["q", "q/x", "q/z", "q/y", "q/a", "a", "c"]);
        store.remove_group("q");
        assert_eq!(store.session_group_order(), ["a", "c"]);
    }

    #[test]
    fn issue_647_invisible_folder_names_are_dropped() {
        assert_eq!(normalize_group_path("\u{200b}"), "");
        assert_eq!(normalize_group_path("\u{feff} \u{200c}"), "");
        assert_eq!(normalize_group_path(" 公司\u{200b} "), "公司");
        assert_eq!(normalize_group_path("a\u{200b}/ b "), "a/b");
    }

    #[test]
    fn issue_590_reorder_skips_folders_inside_collapsed_parents() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        let mut top = sample_session("top");
        top.group = "a".into();
        let mut hidden = sample_session("hidden");
        hidden.group = "b/inner".into();
        let mut open = sample_session("open");
        open.group = "c".into();
        let top_id = top.id.clone();
        store.cache.sessions = vec![top, hidden, open];
        // "b" is closed, so "b/inner" is hidden even though it is open itself.
        store.cache.collapsed_session_groups = Some(vec!["b".into()]);
        assert!(store.reorder_session(&top_id, 1));
        let moved = store.cache.sessions.iter().find(|s| s.id == top_id).unwrap();
        assert_eq!(moved.group, "c");
    }

    #[test]
    fn issue_561_label_colors_normalize_and_reject_junk() {
        assert_eq!(normalize_label_color("#E5484D").as_deref(), Some("#e5484d"));
        assert_eq!(normalize_label_color("  #abc ").as_deref(), Some("#aabbcc"));
        assert_eq!(normalize_label_color(""), None);
        assert_eq!(normalize_label_color("e5484d"), None);
        assert_eq!(normalize_label_color("#e5484"), None);
        assert_eq!(normalize_label_color("#gggggg"), None);
        assert_eq!(normalize_label_color("red"), None);
    }

    #[test]
    fn issue_561_session_and_group_colors_persist_and_follow_renames() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        let mut session = sample_session("web");
        session.group = "prod".into();
        let id = session.id.clone();
        store.cache.sessions.push(session);
        store.cache.groups.push("prod".into());

        assert!(store.set_session_color(&id, "#3E63DD"));
        assert!(!store.set_session_color("missing", "#3e63dd"));
        store.set_session_group_color("prod", "#30a46c");
        store.set_session_group_color("Default", "#e5484d");
        store.set_session_group_color("bogus", "not-a-colour");
        assert_eq!(store.cache.sessions[0].color, "#3e63dd");
        assert_eq!(store.session_group_colors().get("prod").map(String::as_str), Some("#30a46c"));
        assert_eq!(store.session_group_colors().get("default").map(String::as_str), Some("#e5484d"));
        assert!(!store.session_group_colors().contains_key("bogus"));

        store.save().unwrap();
        let disk: ConfigFile =
            serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert_eq!(disk.sessions[0].color, "#3e63dd");
        assert_eq!(disk.session_group_colors.len(), 2);

        // A rename carries the colour; deleting the folder drops it.
        store.rename_group("prod", "production".into());
        assert!(!store.session_group_colors().contains_key("prod"));
        assert_eq!(
            store.session_group_colors().get("production").map(String::as_str),
            Some("#30a46c")
        );
        store.remove_group("production");
        assert!(!store.session_group_colors().contains_key("production"));

        // Clearing: blank removes the colour, and an uncoloured session writes
        // no `color` key at all, so old configs stay byte-for-byte stable.
        assert!(store.set_session_color(&id, ""));
        store.set_session_group_color("default", "");
        assert!(store.session_group_colors().is_empty());
        let json = serde_json::to_string(&store.cache).unwrap();
        assert!(!json.contains("\"color\""));
        assert!(!json.contains("session_group_colors"));
        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn prompt_hint_defaults_enabled_and_persists_opt_out() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.prompt_hint_enabled());
        store.set_prompt_hint_enabled(false);
        store.save().unwrap();
        let disk: ConfigFile =
            serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert!(disk.prompt_hint_disabled);
        store.set_prompt_hint_enabled(true);
        store.save().unwrap();
        let disk: ConfigFile =
            serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert!(!disk.prompt_hint_disabled);
        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn terminal_cursor_style_defaults_and_validates() {
        let mut store = temp_store();
        assert_eq!(store.terminal_cursor_style(), "block");

        store.set_terminal_cursor_style("bar".into());
        assert_eq!(store.terminal_cursor_style(), "bar");
        store.set_terminal_cursor_style("underline".into());
        assert_eq!(store.terminal_cursor_style(), "underline");
        store.set_terminal_cursor_style("unexpected".into());
        assert_eq!(store.terminal_cursor_style(), "block");

        store.cache = serde_json::from_str("{}").expect("legacy config must deserialize");
        assert_eq!(store.terminal_cursor_style(), "block");
    }

    #[test]
    fn sftp_visible_columns_keep_name_and_ignore_unknown_values() {
        let mut store = temp_store();
        store.set_sftp_visible_columns(vec!["owner".into(), "unknown".into(), "owner".into()]);
        assert_eq!(
            store.sftp_visible_columns(),
            vec!["name".to_string(), "owner".to_string()]
        );
    }

    #[test]
    fn missing_sftp_columns_use_the_current_default() {
        let store = temp_store();
        assert_eq!(store.sftp_visible_columns().len(), 7);
    }

    #[test]
    fn split_view_state_round_trips_and_is_validated() {        let mut store = temp_store();
        // Legacy configs have no split-view state: closed, home folder, even.
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(!store.sftp_split_enabled());
        assert_eq!(store.sftp_local_dir(), "");
        assert_eq!(store.sftp_local_split(), 0.0);

        let dir = std::env::temp_dir().join("meatshell-split-test");
        let shown = dir.to_string_lossy().to_string();

        store.set_sftp_split_enabled(true);
        store.set_sftp_local_dir(&shown);
        store.set_sftp_local_split(0.35);
        assert!(store.sftp_split_enabled());
        assert_eq!(store.sftp_local_dir(), shown);

        // A ratio that would squeeze a pane away is held to 20–80%.
        store.set_sftp_local_split(0.99);
        assert_eq!(store.sftp_local_split(), 0.8);
        store.set_sftp_local_split(0.35);

        // Relative / blank paths are not remembered at all.
        store.set_sftp_local_dir("relative/dir");
        assert_eq!(store.sftp_local_dir(), "");
        store.set_sftp_local_dir(&shown);

        // Round-trips through the on-disk JSON.
        let json = serde_json::to_string(&store.cache).unwrap();
        let back: ConfigFile = serde_json::from_str(&json).unwrap();
        assert!(back.sftp_split_enabled);
        assert_eq!(back.sftp_local_dir, shown);
        assert_eq!(back.sftp_local_split, 0.35);

        // 0.0 means "back to the even split".
        store.set_sftp_local_split(0.0);
        assert_eq!(store.sftp_local_split(), 0.0);
    }

    #[test]
    fn local_places_are_machine_wide_and_validated() {        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.local_places().is_empty());

        let dir = std::env::temp_dir().join("meatshell-local-places");
        let shown = dir.to_string_lossy().to_string();
        store.update_local_places(|places| {
            assert!(places.toggle_bookmark(&shown));
            places.record_visit(&shown);
        });
        assert_eq!(store.local_places().bookmarks, [shown.clone()]);
        assert_eq!(store.local_places().recent, [shown.clone()]);

        // Round-trips through the on-disk JSON, and stays after other sessions
        // come and go (it is not keyed by session id).
        let json = serde_json::to_string(&store.cache).unwrap();
        let back: ConfigFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.local_places.bookmarks, [shown.clone()]);

        // Removing the last entry drops the object from the config.
        store.update_local_places(|places| {
            places.remove_bookmark(&shown);
            places.clear_recent();
        });
        assert!(store.local_places().is_empty());
        assert!(!serde_json::to_string(&store.cache)
            .unwrap()
            .contains("local_places"));
    }

    #[test]
    fn local_list_options_round_trip_and_validate() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        // Defaults: hidden entries stay hidden, folders first by name.
        assert!(!store.sftp_local_show_hidden());
        assert_eq!(store.sftp_local_sort_key(), "");
        assert_eq!(store.sftp_local_sort_dir(), 0);

        store.set_sftp_local_show_hidden(true);
        store.set_sftp_local_sort_key("modified");
        store.set_sftp_local_sort_dir(-1);
        assert!(store.sftp_local_show_hidden());
        assert_eq!(store.sftp_local_sort_key(), "modified");
        assert_eq!(store.sftp_local_sort_dir(), -1);

        // Unknown columns fall back to the default order, and a cleared column
        // clears the direction too.
        store.set_sftp_local_sort_key("permissions");
        assert_eq!(store.sftp_local_sort_key(), "");
        assert_eq!(store.sftp_local_sort_dir(), 0);
        store.set_sftp_local_sort_dir(5);
        assert_eq!(store.sftp_local_sort_dir(), 0);

        store.set_sftp_local_sort_key("size");
        store.set_sftp_local_sort_dir(7);
        assert_eq!(store.sftp_local_sort_dir(), 1);

        let json = serde_json::to_string(&store.cache).unwrap();
        let back: ConfigFile = serde_json::from_str(&json).unwrap();
        assert!(back.sftp_local_show_hidden);
        assert_eq!(back.sftp_local_sort_key, "size");
        assert_eq!(back.sftp_local_sort_dir, 1);
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn renderer_mode_preserves_compatibility_default_and_validates() {
        let mut store = temp_store();
        assert_eq!(store.renderer_mode(), "software");

        store.set_renderer_mode("auto".into());
        assert_eq!(store.renderer_mode(), "auto");
        store.set_renderer_mode("gpu".into());
        assert_eq!(store.renderer_mode(), "gpu");
        store.set_renderer_mode("unexpected".into());
        assert_eq!(store.renderer_mode(), "software");

        store.cache = serde_json::from_str("{}").expect("legacy config must deserialize");
        assert_eq!(store.renderer_mode(), "software");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn renderer_mode_preserves_linux_automatic_default_and_validates() {
        let mut store = temp_store();
        assert_eq!(store.renderer_mode(), "auto");

        store.set_renderer_mode("gpu".into());
        assert_eq!(store.renderer_mode(), "gpu");
        store.set_renderer_mode("software".into());
        assert_eq!(store.renderer_mode(), "software");
        store.set_renderer_mode("unexpected".into());
        assert_eq!(store.renderer_mode(), "auto");

        store.cache = serde_json::from_str("{}").expect("legacy config must deserialize");
        assert_eq!(store.renderer_mode(), "auto");
    }

    #[test]
    fn quick_connect_groups_default_collapsed_and_remember_expansion() {
        let mut store = temp_store();
        store.cache.groups = vec!["production".into(), "staging".into()];
        store.cache.sessions.push(Session {
            group: "production".into(),
            ..sample_session("server")
        });

        assert!(store.collapsed_session_groups().is_none());
        store.set_session_group_collapsed("production", false);

        let collapsed = store.collapsed_session_groups().unwrap();
        assert!(!collapsed.iter().any(|group| group == "production"));
        assert!(collapsed.iter().any(|group| group == "staging"));
        assert!(collapsed.iter().any(|group| group == "system"));

        store.set_session_group_collapsed("production", true);
        assert!(store
            .collapsed_session_groups()
            .unwrap()
            .iter()
            .any(|group| group == "production"));
    }

    /// Display order for these tests: default(d1, d2), alpha(a1), beta(b1, b2)
    /// — "default" first, named groups alphabetically, stored Vec order
    /// matching display order.
    fn reorder_store() -> ConfigStore {
        let mut store = temp_store();
        store.cache.sessions = vec![
            sample_session("d1"),
            sample_session("d2"),
            Session {
                group: "alpha".into(),
                ..sample_session("a1")
            },
            Session {
                group: "beta".into(),
                ..sample_session("b1")
            },
            Session {
                group: "beta".into(),
                ..sample_session("b2")
            },
        ];
        // Empty collapse list = every group expanded.
        store.cache.collapsed_session_groups = Some(Vec::new());
        store
    }

    fn id_of(store: &ConfigStore, name: &str) -> String {
        store
            .sessions()
            .iter()
            .find(|s| s.name == name)
            .expect("session present")
            .id
            .clone()
    }

    fn order_of(store: &ConfigStore) -> Vec<(String, String)> {
        store
            .sessions()
            .iter()
            .map(|s| (s.name.clone(), s.group.clone()))
            .collect()
    }

    #[test]
    fn reorder_session_swaps_same_group_neighbours() {
        let mut store = reorder_store();
        assert!(store.reorder_session(&id_of(&store, "d1"), 1));
        assert_eq!(
            order_of(&store)[..2],
            [("d2".into(), "".into()), ("d1".into(), "".into())]
        );
    }

    #[test]
    fn reorder_session_hops_down_into_next_group_at_its_top() {
        let mut store = reorder_store();
        assert!(store.reorder_session(&id_of(&store, "d2"), 1));
        assert_eq!(
            order_of(&store)[1..4],
            [
                ("d2".into(), "alpha".into()),
                ("a1".into(), "alpha".into()),
                ("b1".into(), "beta".into()),
            ]
        );
    }

    #[test]
    fn reorder_session_hops_up_into_previous_group_at_its_bottom() {
        let mut store = reorder_store();
        assert!(store.reorder_session(&id_of(&store, "a1"), -1));
        assert_eq!(
            order_of(&store)[..3],
            [
                ("d1".into(), "".into()),
                ("d2".into(), "".into()),
                ("a1".into(), "".into()),
            ]
        );
    }

    #[test]
    fn reorder_session_skips_collapsed_groups() {
        let mut store = reorder_store();
        store.set_session_group_collapsed("alpha", true);
        assert!(store.reorder_session(&id_of(&store, "d2"), 1));
        assert_eq!(
            order_of(&store)[1..4],
            [
                ("a1".into(), "alpha".into()),
                ("d2".into(), "beta".into()),
                ("b1".into(), "beta".into()),
            ]
        );
    }

    #[test]
    fn reorder_session_lands_in_empty_explicit_folder() {
        let mut store = reorder_store();
        store.cache.groups.push("gamma".into());
        assert!(store.reorder_session(&id_of(&store, "b2"), 1));
        let last = store.sessions().iter().find(|s| s.name == "b2").unwrap();
        assert_eq!(last.group, "gamma");
    }

    #[test]
    fn reorder_session_keeps_emptied_implicit_group_as_folder() {
        let mut store = reorder_store();
        assert!(store.reorder_session(&id_of(&store, "a1"), 1));
        assert_eq!(
            store
                .sessions()
                .iter()
                .find(|s| s.name == "a1")
                .unwrap()
                .group,
            "beta"
        );
        assert!(store.groups().iter().any(|g| g == "alpha"));
    }

    #[test]
    fn reorder_session_no_op_at_list_edges() {
        let mut store = reorder_store();
        assert!(!store.reorder_session(&id_of(&store, "d1"), -1));
        assert!(!store.reorder_session(&id_of(&store, "b2"), 1));
        assert_eq!(order_of(&store).len(), 5);
    }

    #[test]
    fn reorder_session_cross_group_needs_a_collapse_list() {
        let mut store = reorder_store();
        store.cache.collapsed_session_groups = None;
        // Same-group hops still work ...
        assert!(store.reorder_session(&id_of(&store, "d1"), 1));
        // ... but crossing a boundary does not: no list means every group
        // renders collapsed (mirrors build_session_rows).
        assert!(!store.reorder_session(&id_of(&store, "b2"), 1));
    }

    #[test]
    fn issue_316_reserved_system_groups_are_repaired_and_rejected() {
        let mut system_session = sample_session("misfiled");
        system_session.group = "system".into();
        system_session.password = Secret::default();
        let mut default_session = sample_session("legacy-default");
        default_session.group = "Default".into();
        let mut cfg = ConfigFile {
            sessions: vec![system_session, default_session],
            groups: vec![
                "system".into(),
                "System".into(),
                "default".into(),
                "prod".into(),
            ],
            collapsed_session_groups: Some(vec!["system".into(), "prod".into()]),
            ..ConfigFile::default()
        };

        assert!(normalize_reserved_session_groups(&mut cfg));
        assert_eq!(cfg.groups, ["prod"]);
        assert!(cfg.sessions.iter().all(|session| session.group.is_empty()));
        assert!(cfg.sessions[0].password.is_empty());
        // The built-in system folder's collapse preference is display state,
        // not a user-created group, so normalization must preserve it.
        assert_eq!(
            cfg.collapsed_session_groups.as_deref(),
            Some(["system".to_string(), "prod".to_string()].as_slice())
        );

        let mut store = temp_store();
        store.add_group("system".into());
        store.add_group("DEFAULT".into());
        store.add_group("prod".into());
        store.rename_group("prod", "System".into());
        assert_eq!(store.groups(), ["prod"]);

        let mut session = sample_session("server");
        session.group = "SYSTEM".into();
        let id = session.id.clone();
        store.upsert(session);
        assert_eq!(store.get(&id).unwrap().group, "");
    }

    #[test]
    fn session_group_names_are_unique_case_insensitively() {
        let mut store = temp_store();
        store.add_group("Production".into());
        store.add_group("production".into());
        assert_eq!(store.groups(), ["Production"]);
        assert!(store.session_group_exists(" PRODUCTION "));

        let mut session = sample_session("staging-server");
        session.group = "Staging".into();
        store.upsert(session);
        assert!(store.session_group_exists("staging"));

        store.rename_group("Production", "STAGING".into());
        assert_eq!(store.groups(), ["Production"]);

        // Changing only the spelling/case of the same group remains valid.
        store.rename_group("Production", "production".into());
        assert_eq!(store.groups(), ["production"]);
    }

    #[test]
    fn macos_renderer_mode_defaults_to_cpu_and_preserves_gpu_choices() {
        assert_eq!(normalize_macos_renderer_mode(""), "software");
        assert_eq!(normalize_macos_renderer_mode("software"), "software");
        assert_eq!(normalize_macos_renderer_mode("femtovg"), "femtovg");
        assert_eq!(normalize_macos_renderer_mode("skia"), "skia");
        assert_eq!(normalize_macos_renderer_mode("unexpected"), "software");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn renderer_mode_uses_macos_backends_and_validates() {
        let mut store = temp_store();
        assert_eq!(store.renderer_mode(), "software");

        store.set_renderer_mode("skia".into());
        assert_eq!(store.renderer_mode(), "skia");
        store.set_renderer_mode("femtovg".into());
        assert_eq!(store.renderer_mode(), "femtovg");
        store.set_renderer_mode("software".into());
        assert_eq!(store.renderer_mode(), "software");
        store.set_renderer_mode("unexpected".into());
        assert_eq!(store.renderer_mode(), "software");

        store.cache = serde_json::from_str("{}").expect("legacy config must deserialize");
        assert_eq!(store.renderer_mode(), "software");
    }

    #[test]
    fn terminal_cursor_color_normalizes_and_rejects_invalid_values() {
        let mut store = temp_store();
        assert_eq!(store.terminal_cursor_color(), "");

        assert!(store.set_terminal_cursor_color("#1a2B3c"));
        assert_eq!(store.terminal_cursor_color(), "#1A2B3C");
        assert!(store.set_terminal_cursor_color("abcdef"));
        assert_eq!(store.terminal_cursor_color(), "#ABCDEF");

        assert!(!store.set_terminal_cursor_color("#12345"));
        assert_eq!(store.terminal_cursor_color(), "#ABCDEF");
        assert!(!store.set_terminal_cursor_color("#GG0000"));
        assert_eq!(store.terminal_cursor_color(), "#ABCDEF");
    }

    fn sample_session(name: &str) -> Session {
        Session {
            name: name.into(),
            host: "192.168.100.2".into(),
            port: 22,
            user: "root".into(),
            ..Session::new_empty()
        }
    }

    #[test]
    fn restores_and_syncs_user_config_backup() {
        let base = std::env::temp_dir().join(format!("ms-backup-{}", Uuid::new_v4()));
        let primary = base.join("portable");
        let backup = base.join("user");
        std::fs::create_dir_all(&primary).unwrap();
        std::fs::create_dir_all(&backup).unwrap();

        let backup_cfg = ConfigFile {
            sessions: vec![sample_session("saved")],
            ..ConfigFile::default()
        };
        std::fs::write(
            backup.join("sessions.json"),
            serde_json::to_string_pretty(&backup_cfg).unwrap(),
        )
        .unwrap();
        std::fs::write(backup.join("secret.key"), [9u8; 32]).unwrap();

        restore_user_backup_if_needed(&primary, &backup);
        assert!(sessions_file_has_connections(
            &primary.join("sessions.json")
        ));
        assert_eq!(
            std::fs::read(primary.join("secret.key")).unwrap(),
            [9u8; 32]
        );

        let store = ConfigStore {
            path: primary.join("sessions.json"),
            backup_dir: Some(backup.clone()),
            disk_snapshot: std::cell::RefCell::new(read_config_snapshot(&primary.join("sessions.json")).unwrap()),
            cache: ConfigFile {
                sessions: vec![sample_session("new")],
                ..ConfigFile::default()
            },
            key: [7u8; 32],
        };
        std::fs::write(primary.join("secret.key"), [7u8; 32]).unwrap();
        store.save().unwrap();

        let raw = std::fs::read_to_string(backup.join("sessions.json")).unwrap();
        let cfg: ConfigFile = serde_json::from_str(&raw).unwrap();
        assert_eq!(cfg.sessions.len(), 1);
        assert_eq!(cfg.sessions[0].name, "new");
        assert_eq!(std::fs::read(backup.join("secret.key")).unwrap(), [7u8; 32]);

        let _ = std::fs::remove_dir_all(base);
    }

    /// The folder picker's history: per agent, newest first, no duplicates,
    /// bounded, and written to disk for the next launch.
    #[test]
    fn agent_folders_are_remembered_per_agent_and_persisted() {
        let mut store = temp_store();
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.agent_directories("agent:claude").is_empty());

        store.record_agent_directory("agent:claude", "/w/one");
        store.record_agent_directory("agent:claude", "/w/two");
        // Picking an old folder again moves it to the front, no duplicate.
        store.record_agent_directory("agent:claude", "/w/one");
        assert_eq!(
            store.agent_directories("agent:claude").to_vec(),
            vec!["/w/one", "/w/two"]
        );
        // Other agents keep their own list; blank folders are ignored.
        store.record_agent_directory("agent:codex", "/w/three");
        store.record_agent_directory("agent:codex", "   ");
        assert_eq!(
            store.agent_directories("agent:codex").to_vec(),
            vec!["/w/three"]
        );
        assert_eq!(store.agent_directories("agent:claude").len(), 2);

        // Only the most recent few are kept, so the picker stays short.
        for i in 0..12 {
            store.record_agent_directory("agent:claude", &format!("/w/{i}"));
        }
        let kept = store.agent_directories("agent:claude").to_vec();
        assert_eq!(kept.len(), 8);
        assert_eq!(kept[0], "/w/11");
        assert_eq!(kept[7], "/w/4");

        store.save().unwrap();
        let raw = std::fs::read_to_string(&store.path).unwrap();
        let disk: ConfigFile = serde_json::from_str(&raw).unwrap();
        assert_eq!(disk.agent_directories["agent:claude"], kept);
        assert_eq!(
            disk.agent_directories["agent:codex"],
            vec!["/w/three".to_string()]
        );

        // Settings lists the same records and can prune them; removing the
        // last folder drops the agent's entry.
        let records = store.agent_folder_records();
        assert_eq!(records.len(), 2);
        store.remove_agent_directory("agent:claude", "/w/11");
        assert_eq!(store.agent_directories("agent:claude").len(), 7);
        store.remove_agent_directory("agent:codex", "/w/three");
        assert!(store.agent_directories("agent:codex").is_empty());
        assert_eq!(store.agent_folder_records().len(), 1);
        store.clear_agent_directories("agent:claude");
        assert!(store.agent_folder_records().is_empty());

        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn wallpaper_defaults_to_ms_but_keeps_explicit_choice() {
        // Fresh install (no file).
        let fresh = fresh_config();
        assert_eq!(fresh.wallpaper, "builtin:ms");
        assert!((fresh.wallpaper_overlay - DEFAULT_WALLPAPER_OVERLAY).abs() < f32::EPSILON);
        // User upgrading from before the feature: JSON without the key.
        let cfg: ConfigFile = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.wallpaper, "builtin:tech");
        // An explicit "无"/none (stored as "") is preserved, not re-defaulted.
        let cfg: ConfigFile = serde_json::from_str(r#"{"wallpaper":""}"#).unwrap();
        assert_eq!(cfg.wallpaper, "");
        // A custom choice is preserved.
        let cfg: ConfigFile = serde_json::from_str(r#"{"wallpaper":"builtin:light"}"#).unwrap();
        assert_eq!(cfg.wallpaper, "builtin:light");

        let mut cfg = ConfigFile {
            wallpaper: "builtin:miku".to_string(),
            defaults_rev: DEFAULTS_REV,
            ..ConfigFile::default()
        };
        assert!(!migrate_defaults(&mut cfg));
        assert_eq!(cfg.wallpaper, "builtin:miku");
    }

    #[test]
    fn wallpaper_transparency_absorbs_the_backdrop_slider() {
        // Any pre-rev-4 config ends up on the single shared background opacity:
        // the old backdrop-layer value when there was one, the current default
        // otherwise, so the wallpaper keeps looking the way it did.
        let mut old_default = ConfigFile {
            wallpaper_overlay: PREVIOUS_DEFAULT_WALLPAPER_OVERLAY,
            defaults_rev: 2,
            ..ConfigFile::default()
        };
        assert!(migrate_defaults(&mut old_default));
        assert!((old_default.wallpaper_overlay - DEFAULT_WALLPAPER_OVERLAY).abs() < f32::EPSILON);

        let mut with_backdrop = ConfigFile {
            wallpaper_overlay: 0.70,
            wallpaper_gap_dim: Some(0.2),
            defaults_rev: 3,
            ..ConfigFile::default()
        };
        assert!(migrate_defaults(&mut with_backdrop));
        assert!((with_backdrop.wallpaper_overlay - 0.2).abs() < f32::EPSILON);
        assert!(with_backdrop.wallpaper_gap_dim.is_none());
    }

    #[test]
    fn outbound_proxy_settings_round_trip_and_encrypt_at_rest() {
        let mut store = temp_store();
        // Legacy / fresh configs default to following the environment.
        assert_eq!(store.proxy_mode(), "env");
        assert_eq!(store.proxy_url(), "");
        assert_eq!(store.proxy_no_proxy(), "");

        store.set_proxy_settings(
            "custom",
            " socks5://user:secret@127.0.0.1:1080 ",
            " 10.*, .corp.example ",
        );
        assert_eq!(store.proxy_mode(), "custom");
        assert_eq!(store.proxy_url(), "socks5://user:secret@127.0.0.1:1080");
        assert_eq!(store.proxy_no_proxy(), "10.*, .corp.example");

        store.set_proxy_settings("direct", "socks5://127.0.0.1:1080", "");
        assert_eq!(store.proxy_mode(), "direct");
        // Unknown modes normalize to the legacy default.
        store.set_proxy_settings("bogus", "", "");
        assert_eq!(store.proxy_mode(), "env");

        store.set_proxy_settings(
            "custom",
            "socks5://user:secret@127.0.0.1:1080",
            "10.*, 172.16.0.0/12",
        );
        store.save().unwrap();
        let raw = fs::read_to_string(&store.path).unwrap();
        assert!(!raw.contains("secret"), "proxy credentials must be encrypted at rest");
        let mut disk: ConfigFile = serde_json::from_str(&raw).unwrap();
        assert_eq!(disk.proxy_mode, "custom");
        assert_eq!(disk.proxy_no_proxy, "10.*, 172.16.0.0/12");
        assert!(disk.proxy_url.as_str().starts_with(ConfigStore::ENC_PREFIX));
        ConfigStore::decrypt_local_secrets(&store.key, &mut disk);
        assert_eq!(disk.proxy_url.as_str(), "socks5://user:secret@127.0.0.1:1080");
        // Do not leave the process-wide proxy settings pointing at the fixture.
        store.set_proxy_settings("env", "", "");
        let _ = fs::remove_file(&store.path);
    }

    #[test]
    fn output_highlight_defaults_and_preset_validation() {
        let mut store = temp_store();
        assert!(store.output_highlight_enabled());
        assert!(store.json_format_output());
        assert_eq!(store.output_highlight_preset(), "log");

        store.set_output_highlight_enabled(false);
        store.set_output_highlight_preset("devops".to_string());
        assert!(!store.output_highlight_enabled());
        store.set_json_format_output(false);
        assert!(!store.json_format_output());
        assert_eq!(store.output_highlight_preset(), "devops");

        store.set_output_highlight_preset("future-preset".to_string());
        assert_eq!(store.output_highlight_preset(), "log");

        store.add_output_highlight_rule(OutputHighlightRule {
            pattern: "  connection refused  ".to_string(),
            regex: false,
            case_sensitive: false,
            whole_line: true,
            color: "unknown".to_string(),
            enabled: true,
        });
        assert_eq!(store.output_highlight_rules().len(), 1);
        assert_eq!(
            store.output_highlight_rules()[0].pattern,
            "connection refused"
        );
        assert_eq!(store.output_highlight_rules()[0].color, "red");
        store.set_output_highlight_rule_enabled(0, false);
        assert!(!store.output_highlight_rules()[0].enabled);
        store.remove_output_highlight_rule(0);
        assert!(store.output_highlight_rules().is_empty());

        // An older settings file without either field retains the feature that
        // shipped in the previous version: enabled with the log preset.
        let legacy: ConfigFile = serde_json::from_str("{}").unwrap();
        store.cache = legacy;
        assert!(store.output_highlight_enabled());
        assert_eq!(store.output_highlight_preset(), "log");
    }

    #[test]
    fn saved_password_encrypts_and_decrypts_without_changes() {
        let mut store = temp_store();
        let password = "p@ss word!^&*中文";
        store.cache.sessions.push(Session {
            name: "windows-password".into(),
            host: "192.168.100.2".into(),
            port: 22,
            user: "root".into(),
            password: Secret::new(password),
            ..Session::new_empty()
        });

        store.save().unwrap();
        let raw = std::fs::read_to_string(&store.path).unwrap();
        assert!(!raw.contains(password));
        let disk: ConfigFile = serde_json::from_str(&raw).unwrap();
        let encrypted = disk.sessions[0].password.as_str();
        assert!(encrypted.starts_with(ConfigStore::ENC_PREFIX));
        assert_eq!(
            ConfigStore::try_decrypt(&store.key, encrypted).as_deref(),
            Some(password)
        );

        let _ = std::fs::remove_file(&store.path);
    }

    fn credential_fixture(store: &mut ConfigStore) -> (String, String, String) {
        let credential = Credential {
            name: "lab".into(),
            user: "deploy".into(),
            password: Secret::new("shared-secret"),
            ..Credential::new_empty()
        };
        let id = credential.id.clone();
        assert!(store.upsert_credential(credential));
        let mut ids = Vec::new();
        for host in ["10.0.0.1", "10.0.0.2"] {
            let session = Session {
                host: host.into(),
                credential_id: id.clone(),
                ..Session::new_empty()
            };
            ids.push(session.id.clone());
            store.upsert(session);
        }
        (id, ids[0].clone(), ids[1].clone())
    }

    /// Read `store`'s file back the way `load` does.
    fn reload(store: &ConfigStore) -> ConfigFile {
        let raw = std::fs::read_to_string(&store.path).unwrap();
        let mut cfg: ConfigFile = serde_json::from_str(&raw).unwrap();
        ConfigStore::decrypt_local_secrets(&store.key, &mut cfg);
        ConfigStore::apply_all_credentials(&mut cfg);
        cfg
    }

    #[test]
    fn issue_526_linked_sessions_share_one_encrypted_copy_of_the_login() {
        let mut store = temp_store();
        let (_, a, _) = credential_fixture(&mut store);
        assert_eq!(store.get(&a).unwrap().user, "deploy");
        assert_eq!(store.get(&a).unwrap().password.as_str(), "shared-secret");

        store.save().unwrap();
        let raw = std::fs::read_to_string(&store.path).unwrap();
        assert!(!raw.contains("shared-secret"));
        let disk: ConfigFile = serde_json::from_str(&raw).unwrap();
        assert!(disk.credentials[0].password.as_str().starts_with(ConfigStore::ENC_PREFIX));
        assert!(disk.sessions.iter().all(|s| s.password.is_empty()));

        let loaded = reload(&store);
        assert!(loaded
            .sessions
            .iter()
            .all(|s| s.user == "deploy" && s.password.as_str() == "shared-secret"));
        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn issue_526_editing_a_credential_updates_every_session_using_it() {
        let mut store = temp_store();
        let (id, a, b) = credential_fixture(&mut store);
        let mut own = Session::new_empty();
        own.password = Secret::new("own-secret");
        let own_id = own.id.clone();
        store.upsert(own);

        let mut rotated = store.credential(&id).unwrap().clone();
        rotated.password = Secret::new("rotated");
        rotated.user = "ops".into();
        assert!(store.upsert_credential(rotated));
        for session in [&a, &b] {
            let session = store.get(session).unwrap();
            assert_eq!((session.user.as_str(), session.password.as_str()), ("ops", "rotated"));
        }
        assert_eq!(store.get(&own_id).unwrap().password.as_str(), "own-secret");
        assert_eq!(store.credential_usage(&id), 2);
    }

    #[test]
    fn issue_526_deleting_a_credential_leaves_sessions_with_their_own_copy() {
        let mut store = temp_store();
        let (id, a, _) = credential_fixture(&mut store);
        store.remove_credential(&id);
        let session = store.get(&a).unwrap();
        assert!(session.credential_id.is_empty());
        assert_eq!(session.password.as_str(), "shared-secret");

        store.save().unwrap();
        let loaded = reload(&store);
        assert!(loaded.credentials.is_empty());
        assert!(loaded.sessions.iter().all(|s| s.password.as_str() == "shared-secret"));
        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn issue_526_export_is_self_contained_and_import_never_links() {
        let mut a = temp_store();
        credential_fixture(&mut a);
        let (export, count) = a.export_json().unwrap();
        assert_eq!(count, 2);
        assert!(!export.contains("credential_id"));
        assert!(!export.contains("shared-secret"));

        let mut b = temp_store();
        assert_eq!(b.import_json(&export).unwrap(), (2, 0));
        assert!(b.credentials().is_empty());
        assert!(b
            .sessions()
            .iter()
            .all(|s| s.credential_id.is_empty() && s.password.as_str() == "shared-secret"));
        let _ = std::fs::remove_file(&b.path);
    }

    #[test]
    fn export_import_roundtrip_preserves_password() {
        let mut a = temp_store();
        a.cache.sessions.push(Session {
            name: "pve".into(),
            host: "192.168.100.2".into(),
            port: 22,
            user: "root".into(),
            password: Secret::new("s3cr3t"),
            ..Session::new_empty()
        });

        let export_path = std::env::temp_dir().join(format!("ms-exp-{}.json", Uuid::new_v4()));
        assert_eq!(a.export_to(&export_path).unwrap(), 1);

        // The file keeps host/user plaintext but the password is obfuscated.
        let raw = std::fs::read_to_string(&export_path).unwrap();
        assert!(raw.contains("192.168.100.2"));
        assert!(raw.contains(ConfigStore::EXPORT_PREFIX));
        assert!(!raw.contains("s3cr3t"));

        // Importing into a fresh store recovers the plaintext password.
        let mut b = temp_store();
        assert_eq!(b.import_from(&export_path).unwrap(), (1, 0));
        assert_eq!(b.cache.sessions.len(), 1);
        assert_eq!(b.cache.sessions[0].password.as_str(), "s3cr3t");
        assert_eq!(b.cache.sessions[0].host, "192.168.100.2");

        // Re-importing the same file skips the duplicate.
        assert_eq!(b.import_from(&export_path).unwrap(), (0, 1));

        let _ = std::fs::remove_file(&export_path);
        let _ = std::fs::remove_file(&a.path);
        let _ = std::fs::remove_file(&b.path);
    }

    #[test]
    fn imports_finalshell_export_and_reencrypts_password_at_rest() {
        let mut store = temp_store();
        let raw = r#"{
            "conection_type": 100,
            "name": "FinalShell host",
            "host": "192.0.2.20",
            "port": 22,
            "user_name": "operator",
            "password": "AwcLDRETFx1OXQgZJNatCplesw+x/P04",
            "authentication_type": 1,
            "terminal_encoding": "UTF-8"
        }"#;

        assert_eq!(store.import_json(raw).unwrap(), (1, 0));
        let session = &store.cache.sessions[0];
        assert_eq!(session.host, "192.0.2.20");
        assert_eq!(session.user, "operator");
        assert_eq!(session.password.as_str(), "meatshell-test");

        let saved = std::fs::read_to_string(&store.path).unwrap();
        assert!(!saved.contains("meatshell-test"));
        let disk: ConfigFile = serde_json::from_str(&saved).unwrap();
        assert!(disk.sessions[0]
            .password
            .as_str()
            .starts_with(ConfigStore::ENC_PREFIX));

        let _ = std::fs::remove_file(&store.path);
    }

    #[test]
    fn issue_500_sftp_places_are_per_session_pruned_and_persisted() {
        let mut store = temp_store();
        // Legacy configs have no places.
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.sftp_places("a").is_empty());

        assert!(store.update_sftp_places("a", |p| p.toggle_bookmark("/var/log/")));
        store.update_sftp_places("a", |p| p.record_visit("/etc"));
        store.update_sftp_places("b", |p| p.record_visit("/srv"));
        assert_eq!(store.sftp_places("a").bookmarks, ["/var/log"]);
        assert_eq!(store.sftp_places("b").recent, ["/srv"]);

        // Emptied entries are dropped rather than left as `{}` in the file.
        store.update_sftp_places("b", |p| p.clear_recent());
        assert!(!store.cache.sftp_places.contains_key("b"));

        // Round-trips through the on-disk JSON.
        let json = serde_json::to_string(&store.cache).unwrap();
        let back: ConfigFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.sftp_places.get("a").unwrap().recent, ["/etc"]);

        // Deleting the session deletes its places.
        store.remove("a");
        assert!(store.sftp_places("a").is_empty());
    }

    #[test]
    fn issue_300_interface_defaults_and_ranges_are_safe() {
        let mut store = temp_store();

        // Legacy configs keep the safe confirmation and familiar paste aliases.
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.paste_confirm_enabled());
        assert!(store.extra_paste_shortcuts_enabled());
        assert!(!store.zen_mode());
        assert_eq!(store.terminal_line_spacing(), 1.0);

        store.set_terminal_line_spacing(0.1);
        assert_eq!(store.terminal_line_spacing(), 0.8);
        store.set_terminal_line_spacing(9.0);
        assert_eq!(store.terminal_line_spacing(), 1.5);

        store.set_paste_confirm_enabled(false);
        store.set_extra_paste_shortcuts_enabled(false);
        store.set_zen_mode(true);
        assert!(!store.paste_confirm_enabled());
        assert!(!store.extra_paste_shortcuts_enabled());
        assert!(store.zen_mode());
    }

    #[test]
    fn issue_515_ssh_keepalive_defaults_on_and_clamps() {
        let mut store = temp_store();
        // Configs written before #515 keep the 30 s / 3 keepalive from #160.
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(store.ssh_keepalive_enabled());
        assert_eq!(store.ssh_keepalive_interval(), 30);
        assert_eq!(store.ssh_keepalive_max(), 3);

        store.set_ssh_keepalive(false, 1, 0);
        assert!(!store.ssh_keepalive_enabled());
        assert_eq!(store.ssh_keepalive_interval(), 5);
        assert_eq!(store.ssh_keepalive_max(), 2);
        store.set_ssh_keepalive(true, 9_999, 99);
        assert_eq!(store.ssh_keepalive_interval(), 300);
        assert_eq!(store.ssh_keepalive_max(), 10);

        // The setter also updates the process-wide SSH setting; put it back.
        store.set_ssh_keepalive(true, 30, 3);
    }

    #[test]
    fn issue_494_editor_embedded_defaults_off_and_round_trips() {
        let mut store = temp_store();
        // Existing configs keep the detached editor window.
        store.cache = serde_json::from_str("{}").unwrap();
        assert!(!store.editor_embedded());

        store.set_editor_embedded(true);
        let json = serde_json::to_string(&store.cache).unwrap();
        store.cache = serde_json::from_str(&json).unwrap();
        assert!(store.editor_embedded());
    }

    #[test]
    fn reorder_session_swaps_same_group_siblings_only() {
        let mut store = temp_store();
        let mk = |id: &str, group: &str| Session {
            id: id.into(),
            name: id.into(),
            group: group.into(),
            ..Session::new_empty()
        };
        store.cache.sessions = vec![mk("a", ""), mk("x", "ops"), mk("b", ""), mk("c", "")];

        // Moving "c" up swaps it with the nearest ungrouped sibling ("b"),
        // leaving the grouped session in between untouched.
        assert!(store.reorder_session("c", -1));
        assert_eq!(
            store
                .sessions()
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "x", "c", "b"]
        );
        // "a" is already the first ungrouped session; "x" is alone in its
        // group; unknown ids are no-ops.
        assert!(!store.reorder_session("a", -1));
        assert!(!store.reorder_session("x", 1));
        assert!(!store.reorder_session("nope", 1));
    }
}

#[cfg(test)]
mod log_path_tests {
    use super::*;

    #[test]
    fn windows_user_logs_are_outside_config() {
        let base = Path::new("profile").join("meatshell").join("meatshell");
        assert_eq!(
            user_log_dir_from_config(&base.join("config"), true),
            base.join("log").join("log")
        );
    }

    #[test]
    fn unix_user_log_path_is_unchanged() {
        let config = Path::new("home/.config/meatshell");
        assert_eq!(user_log_dir_from_config(config, false), config.join("log"));
    }
}

#[cfg(test)]
mod exe_link_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ms-link-{tag}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_executable_resolves_to_its_installation() {
        let install = temp_dir("install");
        let bin = temp_dir("bin");
        let exe = install.join("meatshell");
        fs::write(&exe, b"").unwrap();
        let link = bin.join("meatshell");
        std::os::unix::fs::symlink(&exe, &link).unwrap();

        let real = resolve_exe_link(&link).unwrap();
        assert_eq!(real, exe.canonicalize().unwrap());
        assert_eq!(real.parent().unwrap().join("config"), install.canonicalize().unwrap().join("config"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_resolution_keeps_the_plain_drive_form() {
        let dir = temp_dir("plain");
        let exe = dir.join("meatshell.exe");
        fs::write(&exe, b"").unwrap();
        let real = resolve_exe_link(&exe).unwrap();
        assert!(!real.to_string_lossy().starts_with(r"\\?\"), "{}", real.display());
        assert!(real.ends_with("meatshell.exe"));
    }

    #[test]
    fn a_missing_executable_is_not_resolved() {
        assert!(resolve_exe_link(&temp_dir("gone").join("no-such-exe")).is_none());
    }

    #[test]
    fn detects_a_profile_folder_on_path() {
        let bin = temp_dir("onpath");
        let other = temp_dir("offpath");
        let path = std::env::join_paths([other.clone(), bin.clone()]).unwrap();
        assert!(path_list_contains(&path, &bin));
        let only_other = std::env::join_paths([other.clone()]).unwrap();
        assert!(!path_list_contains(&only_other, &bin));
        assert!(!path_list_contains(std::ffi::OsStr::new(""), &bin));
    }
}

#[cfg(test)]
mod app_bundle_tests {
    use super::*;

    #[test]
    fn recognises_the_executable_of_a_macos_bundle() {
        let exe = Path::new("/Applications/meatshell.app/Contents/MacOS/meatshell");
        assert_eq!(app_bundle_of(exe), Some(Path::new("/Applications/meatshell.app")));
    }

    #[test]
    fn plain_and_lookalike_folders_are_not_bundles() {
        for exe in [
            "/opt/meatshell/meatshell",
            "/Users/me/meatshell/MacOS/meatshell",
            "/Users/me/Contents/MacOS/meatshell",
            "/Users/me/meatshell.app/meatshell",
            "/Users/me/meatshell.app/Contents/meatshell",
        ] {
            assert_eq!(app_bundle_of(Path::new(exe)), None, "{exe}");
        }
    }

    #[test]
    fn detects_paths_inside_a_bundle() {
        assert!(is_inside_app_bundle(Path::new("/Applications/meatshell.app/Contents/MacOS/config")));
        assert!(!is_inside_app_bundle(Path::new(
            "/Users/me/Library/Application Support/dev.meatshell.meatshell"
        )));
        assert!(!is_inside_app_bundle(Path::new("/Users/me/notes.app.d/config")));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ms-bundle-{tag}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_profile(dir: &Path, session: &str) {
        let cfg = ConfigFile {
            sessions: vec![Session {
                name: session.into(),
                host: "192.168.100.2".into(),
                port: 22,
                user: "root".into(),
                ..Session::new_empty()
            }],
            ..ConfigFile::default()
        };
        fs::write(dir.join("sessions.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        fs::write(dir.join("secret.key"), [7u8; 32]).unwrap();
    }

    #[test]
    fn moves_a_bundle_profile_into_an_empty_user_dir() {
        let bundle = temp_dir("src");
        let user = temp_dir("dst").join("dev.meatshell.meatshell");
        write_profile(&bundle, "from bundle");
        fs::write(bundle.join("known_hosts"), "a ssh-ed25519 AAA\n").unwrap();

        migrate_from_app_bundle(&bundle, &user);

        assert!(sessions_file_has_connections(&user.join("sessions.json")));
        assert_eq!(fs::read(user.join("secret.key")).unwrap(), [7u8; 32]);
        assert_eq!(fs::read_to_string(user.join("known_hosts")).unwrap(), "a ssh-ed25519 AAA\n");
        assert!(bundle.join("sessions.json").exists(), "the bundle copy is left alone");
    }

    #[test]
    fn keeps_existing_user_sessions_and_merges_missing_known_hosts() {
        let bundle = temp_dir("src");
        let user = temp_dir("dst");
        write_profile(&bundle, "from bundle");
        write_profile(&user, "already here");
        fs::write(user.join("known_hosts"), "a ssh-ed25519 AAA").unwrap();
        fs::write(bundle.join("known_hosts"), "a ssh-ed25519 AAA\nb ssh-ed25519 BBB\n\n").unwrap();

        migrate_from_app_bundle(&bundle, &user);

        let raw = fs::read_to_string(user.join("sessions.json")).unwrap();
        assert!(raw.contains("already here") && !raw.contains("from bundle"));
        assert_eq!(
            fs::read_to_string(user.join("known_hosts")).unwrap(),
            "a ssh-ed25519 AAA\nb ssh-ed25519 BBB\n"
        );
    }

    #[test]
    fn a_missing_bundle_config_changes_nothing() {
        let user = temp_dir("dst").join("profile");
        migrate_from_app_bundle(&user.with_file_name("no-such-config"), &user);
        assert!(!user.exists());
    }
}


/// Explicit profile selection must happen before logging resolves its paths.
/// CLI overrides the environment, then a managed installation's sidecar.
pub fn configure_profile(args: &mut Vec<String>) -> Result<()> {
    let mut selected = None;
    while let Some(index) = args.iter().position(|arg| arg == "--data-dir") {
        if selected.is_some() || index + 1 >= args.len() {
            anyhow::bail!("--data-dir requires exactly one absolute directory");
        }
        args.remove(index);
        selected = Some(PathBuf::from(args.remove(index)));
    }
    if selected.is_none() {
        selected = std::env::var_os("MEATSHELL_DATA_DIR").map(PathBuf::from);
    }
    if selected.is_none() {
        // Beside the real installation, not beside a symlink to it (#588).
        let exe = installed_exe().context("cannot locate the executable")?;
        let marker = exe.parent().context("executable has no parent")?.join("data-dir.txt");
        match fs::read_to_string(&marker) {
            Ok(path) => selected = Some(PathBuf::from(path.trim())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("cannot read profile sidecar"),
        }
    }
    if let Some(path) = selected {
        if !path.is_absolute() {
            anyhow::bail!("profile directory must be absolute");
        }
        fs::create_dir_all(&path).context("cannot create selected profile directory")?;
        let path = path.canonicalize().context("cannot resolve selected profile")?;
        PINNED_DATA_DIR.set(path).map_err(|_| anyhow::anyhow!("profile already selected"))?;
    }
    Ok(())
}

/// The OS releases this lock even after a crash. Keep the file on disk so
/// concurrent processes always lock the same inode/file object.
fn lock_config(path: &Path) -> Result<fs::File> {
    let file = fs::OpenOptions::new().read(true).write(true).create(true)
        .open(path.with_extension("json.lock"))?;
    fs2::FileExt::lock_exclusive(&file).context("cannot lock configuration")?;
    Ok(file)
}

fn read_config_snapshot(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).context("cannot read configuration revision"),
    }
}

#[cfg(test)]
mod profile_safety_tests {
    use super::*;

    #[test]
    fn stale_writer_cannot_erase_new_connections() {
        let dir = std::env::temp_dir().join(format!("ms-stale-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut current = ConfigStore {
            path: dir.join("sessions.json"), backup_dir: None,
            cache: ConfigFile::default(), key: [1; 32],
            disk_snapshot: std::cell::RefCell::new(None),
        };
        current.cache.sessions.push(Session::new_empty());
        current.save().unwrap();
        let stale = ConfigStore {
            path: current.path.clone(), backup_dir: None,
            cache: current.cache.clone(), key: current.key,
            disk_snapshot: std::cell::RefCell::new(current.disk_snapshot.borrow().clone()),
        };
        current.cache.sessions.push(Session::new_empty());
        current.save().unwrap();
        let newest = fs::read_to_string(&current.path).unwrap();
        assert!(stale.save().unwrap_err().to_string().contains("another process"));
        assert_eq!(fs::read_to_string(&current.path).unwrap(), newest);
        current.save().unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_or_invalid_key_is_never_replaced_for_encrypted_data() {
        let dir = std::env::temp_dir().join(format!("ms-key-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("sessions.json"), r#"{"password":"enc:v1:fixture"}"#).unwrap();
        assert!(ConfigStore::load_or_create_key(&dir).is_err());
        assert!(!dir.join("secret.key").exists());
        fs::write(dir.join("secret.key"), b"broken").unwrap();
        assert!(ConfigStore::load_or_create_key(&dir).is_err());
        assert_eq!(fs::read(dir.join("secret.key")).unwrap(), b"broken");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn explicit_empty_or_corrupt_profile_does_not_restore_unrelated_backup() {
        let dir = std::env::temp_dir().join(format!("ms-restore-{}", Uuid::new_v4()));
        let backup = dir.join("backup");
        fs::create_dir_all(&backup).unwrap();
        let cfg = ConfigFile { sessions: vec![Session::new_empty()], ..ConfigFile::default() };
        fs::write(backup.join("sessions.json"), serde_json::to_string(&cfg).unwrap()).unwrap();
        for raw in [r#"{"sessions":[]}"#, "{invalid"] {
            fs::write(dir.join("sessions.json"), raw).unwrap();
            restore_user_backup_if_needed(&dir, &backup);
            assert_eq!(fs::read_to_string(dir.join("sessions.json")).unwrap(), raw);
        }
        let _ = fs::remove_dir_all(dir);
    }
}
