//! Settings → Local shells / AI agents with editable built-in launchers
//! (#612): the built-in list shows an edited and a removed row, and the form
//! switches to "Save changes" while one is being edited.
//!
//! Set `MEATSHELL_LAUNCHER_QA_DIR` to also write the frames as PNGs.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::ComponentHandle;

slint::slint! {
    import { InterfacePanel, BuiltinLauncherInfo } from "../ui/interface_panel.slint";
    import { Theme } from "../ui/theme.slint";
    export { }

    export component LauncherFixture inherits Window {
        preferred-width: 980px; preferred-height: 1300px;
        in property <string> page: "shells";
        in property <bool> editing: false;
        init => {
            Theme.dark = true;
            Theme.wallpaper-active = false;
            Theme.immersive = false;
        }
        background: Theme.bg-root;
        InterfacePanel {
            width: 100%; height: 100%;
            start-page: root.page;
            lang-en: true;
            is-windows: true;
            builtin-shells: [
                { id: "system:powershell", name: "PowerShell", detail: "powershell", hidden: false, edited: false },
                { id: "system:cmd", name: "CMD", detail: "cmd", hidden: true, edited: false },
                { id: "system:pwsh", name: "pwsh", detail: "C:\\Program Files\\PowerShell\\7\\pwsh.exe -NoLogo  ·  D:\\work", hidden: false, edited: true },
            ];
            builtin-agents: [
                { id: "agent:claude", name: "Claude Code", detail: "& 'C:\\Users\\me\\.local\\bin\\claude.exe'  ·  D:\\repo", hidden: false, edited: true },
                { id: "agent:codex", name: "Codex", detail: "& 'C:\\Users\\me\\AppData\\Roaming\\npm\\codex.cmd'", hidden: true, edited: false },
            ];
            shell-edit-id: root.editing ? "system:pwsh" : "";
            shell-edit-builtin: root.editing;
            shell-new-name: root.editing ? "pwsh" : "";
            agent-edit-id: root.editing ? "agent:claude" : "";
            agent-edit-builtin: root.editing;
            agent-new-name: root.editing ? "Claude Code" : "";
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
    let Ok(dir) = std::env::var("MEATSHELL_LAUNCHER_QA_DIR") else {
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

/// How far down the content pane draws bright (text-like) pixels.
fn content_bottom(pixels: &[slint::Rgb8Pixel], w: u32, h: u32) -> u32 {
    let bright = |p: slint::Rgb8Pixel| p.r as u32 + p.g as u32 + p.b as u32 > 450;
    (0..h)
        .rev()
        .find(|&y| (w / 3..w).any(|x| bright(pixels[(y * w + x) as usize])))
        .unwrap_or(0)
}

#[test]
fn launcher_pages_list_builtin_rows_and_edit_them_in_the_form() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
        let ui = LauncherFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(980, 1300));

        for page in ["shells", "agents"] {
            let mut bottoms = Vec::new();
            for editing in [false, true] {
                ui.set_page(page.into());
                ui.set_editing(editing);
                let (pixels, w, h) = frame(&window);
                let state = if editing { "editing" } else { "list" };
                snapshot(&pixels, w, h, &format!("launchers-{page}-{state}.png"));
                let bottom = content_bottom(&pixels, w, h);
                assert!(bottom > 400, "{page}/{state}: page drew almost nothing");
                bottoms.push(bottom);
            }
            // The edit hint line pushes the page down.
            assert!(bottoms[1] > bottoms[0], "{page}: no edit hint while editing");
        }
    })
    .join()
    .unwrap();
}
