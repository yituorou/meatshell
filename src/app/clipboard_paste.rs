//! Pasting non-text clipboard content into a terminal (#605).
//!
//! AI coding agents on a remote host (Claude Code, Codex, omp, pi, …) attach
//! an image when given its file path, but a remote terminal cannot carry the
//! image itself. When the clipboard holds a picture (a screenshot) or files
//! copied in the file manager, and no text, the content is uploaded over the
//! tab's SFTP connection into a private folder and the remote path is pasted
//! instead. Local shell tabs get a local temp file. Works the same inside
//! tmux: only the path is typed.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use tokio::sync::mpsc::UnboundedSender;

use crate::sftp::SftpCommand;

/// Largest single file pasted this way.
pub(super) const MAX_PASTE_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// Most files pasted at once.
pub(super) const MAX_PASTE_FILES: usize = 10;
/// How long one upload may take before the paste gives up.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Where pasted content has to end up for the program in this tab to read it.
pub(super) enum PasteTarget {
    /// The tab's SFTP worker, on the remote host.
    Remote(UnboundedSender<SftpCommand>),
    /// A local shell: a file on this machine.
    Local,
}

/// Non-text clipboard content that can become file paths.
pub(super) enum ClipboardPayload {
    /// A picture (screenshot, "Copy image"), already PNG-encoded.
    Image(Vec<u8>),
    /// Files copied in Explorer / Finder / a file manager.
    Files(Vec<PathBuf>),
}

impl ClipboardPayload {
    pub(super) fn is_image(&self) -> bool {
        matches!(self, ClipboardPayload::Image(_))
    }
}

/// Copied files win over an image: Explorer offers both for a copied picture
/// file, and the original file keeps its name and format.
pub(super) fn read_clipboard_payload(clipboard: &mut arboard::Clipboard) -> Option<ClipboardPayload> {
    let files: Vec<PathBuf> = clipboard
        .get()
        .file_list()
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.is_file())
        .collect();
    if !files.is_empty() {
        return Some(ClipboardPayload::Files(files));
    }
    let image = clipboard.get_image().ok()?;
    encode_png(image.width, image.height, image.bytes.into_owned())
        .ok()
        .map(ClipboardPayload::Image)
}

/// RGBA pixels from the clipboard → PNG file bytes.
pub(super) fn encode_png(width: usize, height: usize, rgba: Vec<u8>) -> Result<Vec<u8>> {
    let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .ok_or_else(|| anyhow!("clipboard image has an unexpected size"))?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .context("encode clipboard image as PNG")?;
    Ok(png.into_inner())
}

/// `paste-20261205-211530-a1b2.png`, or `…-a1b2-report.pdf` for a copied
/// file: unique, sortable, and free of characters a shell would interpret.
pub(super) fn paste_file_name(original: Option<&str>) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let tag: String = uuid::Uuid::new_v4().simple().to_string()[..4].to_string();
    match original {
        Some(name) => format!("paste-{stamp}-{tag}-{}", sanitize_name(name)),
        None => format!("paste-{stamp}-{tag}.png"),
    }
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_start_matches('.');
    // Keep the extension when shortening: agents decide by it.
    if cleaned.chars().count() <= 80 {
        return if cleaned.is_empty() { "file".into() } else { cleaned.to_string() };
    }
    let (stem, ext) = match cleaned.rfind('.') {
        Some(dot) if cleaned.len() - dot <= 10 => (&cleaned[..dot], &cleaned[dot..]),
        _ => (cleaned, ""),
    };
    format!("{}{ext}", &stem[..stem.len().min(70)])
}

/// Store the payload where the tab's program can read it and return the
/// paths to type, in order.
pub(super) fn store_payload(target: &PasteTarget, payload: ClipboardPayload) -> Result<Vec<String>> {
    let items: Vec<(String, Vec<u8>)> = match payload {
        ClipboardPayload::Image(png) => vec![(paste_file_name(None), png)],
        ClipboardPayload::Files(files) => {
            if files.len() > MAX_PASTE_FILES {
                return Err(anyhow!("at most {MAX_PASTE_FILES} files can be pasted at once"));
            }
            files
                .iter()
                .map(|path| read_limited(path))
                .collect::<Result<Vec<_>>>()?
        }
    };
    items
        .into_iter()
        .map(|(name, bytes)| match target {
            PasteTarget::Remote(sftp) => upload(sftp, name, bytes),
            PasteTarget::Local => save_local(&name, &bytes),
        })
        .collect()
}

fn read_limited(path: &Path) -> Result<(String, Vec<u8>)> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("read {}", path.display()))?
        .len();
    if size > MAX_PASTE_FILE_BYTES {
        return Err(anyhow!(
            "{} is larger than {} MB",
            path.display(),
            MAX_PASTE_FILE_BYTES / 1024 / 1024
        ));
    }
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    Ok((paste_file_name(Some(name)), bytes))
}

fn upload(sftp: &UnboundedSender<SftpCommand>, name: String, bytes: Vec<u8>) -> Result<String> {
    let (reply, answer) = mpsc::channel();
    sftp.send(SftpCommand::PutPaste { name, bytes, reply })
        .map_err(|_| anyhow!("the SFTP connection is closed"))?;
    match answer.recv_timeout(UPLOAD_TIMEOUT) {
        Ok(result) => result.map_err(|e| anyhow!(e)),
        Err(_) => Err(anyhow!("upload timed out")),
    }
}

fn save_local(name: &str, bytes: &[u8]) -> Result<String> {
    let dir = std::env::temp_dir().join("meatshell-paste");
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// The text typed into the terminal: paths separated by spaces, each quoted
/// only when it needs to be (remote paths never do: the names are generated).
pub(super) fn paths_to_paste(paths: &[String], local: bool) -> String {
    paths
        .iter()
        .map(|path| {
            let plain = path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | ':'));
            if plain {
                path.clone()
            } else if local && cfg!(windows) {
                format!("\"{path}\"")
            } else {
                format!("'{}'", path.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trips_clipboard_pixels() {
        let rgba = vec![255, 0, 0, 255, 0, 255, 0, 128];
        let png = encode_png(2, 1, rgba).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(back.dimensions(), (2, 1));
        assert_eq!(back.get_pixel(1, 0).0, [0, 255, 0, 128]);
        assert!(encode_png(3, 3, vec![0; 4]).is_err(), "size mismatch");
    }

    #[test]
    fn names_are_unique_safe_and_keep_extensions() {
        let image = paste_file_name(None);
        assert!(image.starts_with("paste-") && image.ends_with(".png"), "{image}");
        assert_ne!(paste_file_name(None), paste_file_name(None));
        let file = paste_file_name(Some("my report (final).PDF"));
        assert!(file.ends_with("-my_report__final_.PDF"), "{file}");
        assert!(!paste_file_name(Some("../../etc/passwd")).contains('/'));
        assert_eq!(sanitize_name(".bashrc"), "bashrc");
        let long = sanitize_name(&format!("{}.png", "a".repeat(200)));
        assert!(long.ends_with(".png") && long.len() <= 80, "{long}");
    }

    #[test]
    fn pasted_paths_are_quoted_only_when_needed() {
        let remote = vec![
            "/home/jeff/.cache/meatshell/paste/paste-1.png".to_string(),
            "/home/jeff/it's here.png".to_string(),
        ];
        assert_eq!(
            paths_to_paste(&remote, false),
            r"/home/jeff/.cache/meatshell/paste/paste-1.png '/home/jeff/it'\''s here.png'"
        );
    }
}
