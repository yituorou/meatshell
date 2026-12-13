//! A folder of this machine handed to the remote desktop as a disk.
//!
//! RDP has no drag-and-drop channel: the desktop is a picture, and a drop on
//! that picture reaches this process, never the far side. What the protocol
//! does have is drive redirection (RDPDR, [MS-RDPEFS]): the client announces a
//! filesystem device and then serves the remote side's open / read / write /
//! directory requests against a local directory. The far side sees it in
//! Explorer next to `C:`, and dragging between it and the remote desktop is an
//! ordinary file move that Windows performs — which is as close to "drag a file
//! in and out" as RDP gets, and it works in both directions without this
//! process being involved in the transfer.
//!
//! So the two halves of the feature are:
//!
//! * the tab, which accepts a drop on the desktop picture and copies what was
//!   dropped into the shared folder (`stage`), where the far side sees it at
//!   once — a drop stands in for the drag the protocol cannot carry;
//! * the far side, which writes into that same folder whatever the user drags
//!   out of the remote desktop, so it appears here as a normal local file.
//!
//! The folder is per session and kept between connections: a file the far side
//! left there is still there after a reconnect. Its path is reported to the
//! user by `src/app/file_drop.rs` when a drop lands on it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The folder shared with each running tab, keyed by tab id.
///
/// Process-global rather than a field of the RDP host: the drop handler is
/// wired before the host exists and only needs "which folder does this tab
/// share", not the session behind it. Entries are dropped when the tab closes.
static SHARED: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();

fn shared() -> &'static Mutex<HashMap<String, PathBuf>> {
    SHARED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The folder for one host, created on first use.
///
/// `<data dir>/rdp-share/<host>-<port>`: one folder per target, so two sessions
/// to different machines never see each other's files. `None` when it cannot be
/// created — a read-only data directory — in which case the tab connects
/// without drive redirection rather than failing.
pub(crate) fn dir_for(host: &str, port: u16) -> Option<PathBuf> {
    let dir = crate::config::data_dir()
        .join("rdp-share")
        .join(format!("{}-{port}", folder_name(host)));
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Remember which folder a tab shares, so a drop on its picture knows where to
/// put the files.
pub(crate) fn register(tab_id: &str, dir: &Path) {
    if let Ok(mut map) = shared().lock() {
        map.insert(tab_id.to_owned(), dir.to_path_buf());
    }
}

/// The tab is gone (or reconnecting to another host).
pub(crate) fn unregister(tab_id: &str) {
    if let Ok(mut map) = shared().lock() {
        map.remove(tab_id);
    }
}

/// The folder a tab shares, when drive redirection is on for it.
pub(crate) fn dir_of(tab_id: &str) -> Option<PathBuf> {
    shared().lock().ok()?.get(tab_id).cloned()
}

/// Copy what was dropped into the shared folder, and answer where it landed.
///
/// Names are kept as they are unless one is already taken, in which case
/// Explorer's own convention is used (`report.txt` → `report (2).txt`), so a
/// second drop of the same file does not silently replace the first one. A
/// directory is copied recursively. Errors carry the name that failed, because
/// the caller only has one line of text to report them on.
pub(crate) fn stage(paths: &[PathBuf], dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut landed = Vec::with_capacity(paths.len());
    for path in paths {
        let Some(name) = path.file_name() else {
            continue;
        };
        let target = free_name(dir, name);
        let result = if path.is_dir() {
            copy_tree(path, &target)
        } else {
            std::fs::copy(path, &target).map(|_| ()).map_err(Into::into)
        };
        match result {
            Ok(()) => landed.push(target),
            Err(error) => {
                return Err(format!("{}: {error}", name.to_string_lossy()));
            }
        }
    }
    Ok(landed)
}

/// A name `dir` does not hold yet, following Explorer's `name (2).ext` scheme.
fn free_name(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    // `file_stem` on "a.tar.gz" is "a.tar", so the counter lands before the
    // last dot — which is what Explorer shows for the same file.
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = Path::new(name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 2.. {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!("a free name always exists below 2^64")
}

/// Recursively copy `from` to `to`; a directory the drop brought along keeps
/// its contents and its permissions (the executable bit of a script matters
/// when the far side runs it).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_symlink() {
            // A link is copied as a link: the far side resolving it would reach
            // a path this machine may not share, and on Windows it would not
            // resolve at all.
            #[cfg(unix)]
            {
                let destination = std::fs::read_link(entry.path())?;
                let _ = std::os::unix::fs::symlink(destination, &target);
            }
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// A host name usable as a folder name: `[` and `]` are legal in a Windows
/// host name but not on every filesystem, and `:` / `\` separate a port or a
/// domain, so they cannot appear in a path component.
fn folder_name(host: &str) -> String {
    let mut out = String::with_capacity(host.len());
    for c in host.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
            out.push(c.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "rdp".to_owned()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway directory that deletes itself, so a failed test leaves
    /// nothing behind on the machine running it.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "meatshell-share-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_second_drop_of_the_same_name_does_not_replace_the_first() {
        let temp = TempDir::new("collide");
        let source = temp.0.join("report.txt");
        std::fs::write(&source, b"first").expect("source");
        let share = temp.0.join("share");
        std::fs::create_dir_all(&share).expect("share");

        let landed = stage(std::slice::from_ref(&source), &share).expect("first");
        assert_eq!(landed[0], share.join("report.txt"));
        let landed = stage(std::slice::from_ref(&source), &share).expect("second");
        assert_eq!(landed[0], share.join("report (2).txt"));
        assert_eq!(
            std::fs::read(share.join("report.txt")).expect("first still there"),
            b"first"
        );
    }

    #[test]
    fn a_dropped_folder_keeps_its_contents() {
        let temp = TempDir::new("folder");
        let folder = temp.0.join("project");
        std::fs::create_dir_all(folder.join("src")).expect("nested");
        std::fs::write(folder.join("src/main.rs"), b"fn main() {}").expect("file");
        let share = temp.0.join("share");
        std::fs::create_dir_all(&share).expect("share");

        let landed = stage(&[folder], &share).expect("staged");
        assert_eq!(landed, vec![share.join("project")]);
        assert_eq!(
            std::fs::read_to_string(share.join("project/src/main.rs")).expect("copied"),
            "fn main() {}"
        );
    }

    #[test]
    fn a_host_name_becomes_a_path_component() {
        assert_eq!(folder_name("192.168.1.74"), "192.168.1.74");
        assert_eq!(folder_name("WIN-SERVER"), "win-server");
        assert_eq!(folder_name("fe80::1"), "fe80__1");
        assert_eq!(folder_name(""), "rdp");
    }
}
