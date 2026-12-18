//! A partial download is always a contiguous prefix, never a sparse file.
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

pub(super) fn path(
    local: &str,
    source: &str,
    remote: &str,
    total: u64,
    mtime: Option<u32>,
    resume: bool,
) -> Option<PathBuf> {
    if !resume || total == 0 {
        return None;
    }
    let target = Path::new(local);
    let name = target.file_name()?.to_str()?;
    let key = format!("{source}\0{remote}\0{name}\0{total}\0{}", mtime?);
    let hash = Sha256::digest(key.as_bytes());
    Some(target.with_file_name(format!(".meatshell-{hash:x}.filepart")))
}

pub(super) async fn open(path: &Path, total: u64) -> Result<(File, u64)> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    options.mode(0o600);
    if let Ok(meta) = fs::symlink_metadata(path).await {
        ensure!(meta.is_file(), "invalid partial download path");
    }
    let file = options.open(path).await?.into_std().await;
    file.try_lock().context("lock partial download")?;
    let meta = file.metadata()?;
    #[cfg(unix)]
    ensure!(
        std::os::unix::fs::MetadataExt::nlink(&meta) == 1,
        "linked partial download"
    );
    let mut file = File::from_std(file);
    if meta.len() > total {
        file.set_len(0).await?;
    }
    let offset = file.seek(std::io::SeekFrom::End(0)).await?;
    Ok((file, offset))
}

/// Compare the last block before appending, including on a retry after rename failed.
pub(super) async fn verify_tail(file: &mut File, offset: u64, remote: &[u8]) -> Result<u64> {
    file.seek(std::io::SeekFrom::Start(offset)).await?;
    let mut local = vec![0; remote.len()];
    file.read_exact(&mut local).await?;
    if local == remote {
        return Ok(offset + remote.len() as u64);
    }
    file.set_len(0).await?;
    file.rewind().await?;
    Ok(0)
}

/// Block until nothing holds the file's lock any more.
///
/// A tokio file handle closes on the blocking pool when it is dropped, so an
/// advisory lock can outlive the call that took it by a moment — a re-open
/// straight afterwards was refused with "lock partial download", which only
/// showed up when the whole suite was running and the pool was busy. The
/// probe is a plain `std` file on purpose: dropping that closes the handle
/// (and releases the lock) before this returns.
#[cfg(test)]
pub(super) fn wait_until_unlocked(path: &std::path::Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Ok(probe) = std::fs::File::open(path) {
            if probe.try_lock().is_ok() {
                return;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the partial download stayed locked"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    #[test]
    fn only_reuse_matching_sources() {
        let key = path("file", "session", "/a", 10, Some(1), true).unwrap();
        for other in [
            path("file", "session", "/a", 10, Some(1), false),
            path("file", "session", "/a", 10, None, true),
            path("file", "session", "/a", 0, Some(1), true),
            path("file", "other", "/a", 10, Some(1), true),
            path("file", "session", "/b", 10, Some(1), true),
            path("file", "session", "/a", 11, Some(1), true),
            path("file", "session", "/a", 10, Some(2), true),
            path("copy", "session", "/a", 10, Some(1), true),
        ] {
            assert_ne!(Some(&key), other.as_ref());
        }
    }

    #[tokio::test]
    async fn retry_appends_only_after_verification() -> Result<()> {
        let dest = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let part = dest.with_extension("filepart");
        fs::write(&dest, b"old").await?;
        fs::write(&part, b"abc").await?;
        let (mut file, done) = open(&part, 6).await?;
        assert_eq!(done, 3);
        assert!(open(&part, 6).await.is_err());
        assert_eq!(verify_tail(&mut file, 1, b"bc").await?, 3);
        file.write_all(b"def").await?;
        file.flush().await?;
        assert_eq!(fs::read(&dest).await?, b"old");
        fs::rename(&part, &dest).await?;
        drop(file);
        wait_until_unlocked(&dest);
        assert_eq!(fs::read(&dest).await?, b"abcdef");
        let (mut file, done) = open(&dest, 6).await?;
        assert_eq!(done, 6);
        assert_eq!(verify_tail(&mut file, 4, b"zz").await?, 0);
        assert_eq!(file.metadata().await?.len(), 0);
        drop(file);
        fs::remove_file(dest).await?;
        Ok(())
    }
}
