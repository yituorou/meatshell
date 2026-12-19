//! Settings → Backup & restore (#604) renders in its three states: the export
//! form with the passphrase fields, and a loaded restore preview that is still
//! locked and has conflicts. Guards the page against layout breakage (every
//! state must draw text on the panel, and the restore state must be taller
//! than the idle one).
//!
//! Set `MEATSHELL_BACKUP_QA_DIR` to also write the frames as PNGs.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::ComponentHandle;

slint::slint! {
    import { InterfacePanel } from "../ui/interface_panel.slint";
    import { Theme } from "../ui/theme.slint";
    export { }

    export component BackupFixture inherits Window {
        preferred-width: 980px; preferred-height: 1100px;
        in property <bool> en: true;
        in property <bool> secrets: false;
        in property <bool> loaded: false;
        init => {
            Theme.dark = true;
            Theme.wallpaper-active = false;
            Theme.immersive = false;
        }
        background: Theme.bg-root;
        InterfacePanel {
            width: 100%; height: 100%;
            start-page: "backup";
            lang-en: root.en;
            backup-inventory: root.en
                ? "This profile has 12 connections, 3 groups, 2 saved logins and 5 quick commands."
                : "当前共有 12 个连接、3 个分组、2 个已保存身份、5 条快捷命令。";
            backup-secrets: root.secrets;
            restore-loaded: root.loaded;
            restore-locked: root.loaded;
            restore-conflicts: root.loaded ? 3 : 0;
            restore-preview: "Backup from 2026-12-19 14:30 · MeatShell 0.8.9\nConnections: 4 new, 1 conflicting, 7 unchanged\nQuick commands: 0 new, 1 conflicting, 4 unchanged\nPreferences: differ from yours (conflict)\nPasswords and keys: encrypted; unlock with the passphrase to restore them\nConflicts: prod-db, deploy";
            backup-status: root.loaded ? "" : "backup saved: D:\\backups\\meatshell-backup-20261219.json";
        }
    }
}

struct Backend(std::rc::Rc<MinimalSoftwareWindow>);
impl slint::platform::Platform for Backend {
    fn create_window_adapter(
        &self,
    ) -> Result<std::rc::Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn frame(window: &MinimalSoftwareWindow) -> (Vec<slint::Rgb8Pixel>, u32, u32) {
    let s = window.size();
    let (w, h) = (s.width, s.height);
    let mut pixels = vec![slint::Rgb8Pixel::default(); (w * h) as usize];
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, w as usize);
    });
    (pixels, w, h)
}

fn snapshot(pixels: &[slint::Rgb8Pixel], w: u32, h: u32, name: &str) {
    let Ok(dir) = std::env::var("MEATSHELL_BACKUP_QA_DIR") else {
        return;
    };
    let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    std::fs::create_dir_all(&dir).unwrap();
    image::save_buffer(
        std::path::Path::new(&dir).join(name),
        &bytes,
        w,
        h,
        image::ColorType::Rgb8,
    )
    .unwrap();
}

/// Lowest row (from the top) that still has a bright, text-like pixel in the
/// content pane, i.e. how far down the page draws.
fn content_bottom(pixels: &[slint::Rgb8Pixel], w: u32, h: u32) -> u32 {
    let bright = |p: slint::Rgb8Pixel| p.r as u32 + p.g as u32 + p.b as u32 > 450;
    (0..h)
        .rev()
        .find(|&y| (w / 3..w).any(|x| bright(pixels[(y * w + x) as usize])))
        .unwrap_or(0)
}

#[test]
fn backup_page_renders_export_and_restore_states() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
        let ui = BackupFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(980, 1100));

        let mut bottoms = Vec::new();
        for (en, lang) in [(true, "en"), (false, "zh")] {
            for (secrets, loaded, state) in [
                (false, false, "idle"),
                (true, false, "secrets"),
                (false, true, "restore"),
            ] {
                ui.set_en(en);
                ui.set_secrets(secrets);
                ui.set_loaded(loaded);
                let (pixels, w, h) = frame(&window);
                snapshot(&pixels, w, h, &format!("backup-{lang}-{state}.png"));
                let bottom = content_bottom(&pixels, w, h);
                assert!(bottom > 200, "{lang}/{state}: page drew almost nothing");
                bottoms.push((lang, state, bottom));
            }
        }
        for lang in ["en", "zh"] {
            let at = |state| {
                bottoms
                    .iter()
                    .find(|b| b.0 == lang && b.1 == state)
                    .unwrap()
                    .2
            };
            assert!(
                at("secrets") > at("idle"),
                "{lang}: passphrase fields did not appear"
            );
            assert!(
                at("restore") > at("idle"),
                "{lang}: restore preview did not appear"
            );
        }
    })
    .join()
    .unwrap();
}
