//! Appearance skins must follow light/dark mode.
//!
//! The three skins replace the frosted wallpaper material with their own
//! surfaces, but each surface still has to answer to `Theme.dark`: a dark
//! window with a near-white card is the bug this guards against. The fixture
//! paints the four surfaces the app actually uses (bg-root, bg-panel,
//! bg-panel-alt, card-bg) for every skin in both modes and checks the rendered
//! luminance, so a hard-coded light gradient added to a skin fails here.
//!
//! Set `MEATSHELL_SKIN_QA_DIR` to also write the frames as PNGs.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::ComponentHandle;

slint::slint! {
    import { Theme } from "../ui/theme.slint";
    export { }

    export component SkinFixture inherits Window {
        preferred-width: 640px; preferred-height: 400px;
        in property <int> skin: 0;
        in property <bool> dark: true;
        init => {
            Theme.skin = root.skin;
            Theme.dark = root.dark;
            // A skin is wallpaper-independent; keep the frost out of the way.
            Theme.wallpaper-active = false;
            Theme.immersive = false;
        }
        changed skin => { Theme.skin = root.skin; }
        changed dark => { Theme.dark = root.dark; }
        background: Theme.bg-root;

        // 2 × 2 swatches, 300 × 170 each, 12px apart.
        Rectangle {
            x: 12px; y: 12px; width: 300px; height: 170px;
            background: Theme.bg-panel;
            Text { x: 8px; y: 8px; text: "panel"; color: Theme.text-primary; font-size: 12px; }
        }
        Rectangle {
            x: 324px; y: 12px; width: 300px; height: 170px;
            background: Theme.bg-panel-alt;
            Text { x: 8px; y: 8px; text: "panel-alt"; color: Theme.text-primary; font-size: 12px; }
        }
        Rectangle {
            x: 12px; y: 194px; width: 300px; height: 170px;
            background: Theme.card-bg;
            Text { x: 8px; y: 8px; text: "card"; color: Theme.text-primary; font-size: 12px; }
        }
        Rectangle {
            x: 324px; y: 194px; width: 300px; height: 170px;
            background: Theme.bg-elevated;
            Text { x: 8px; y: 8px; text: "elevated"; color: Theme.text-primary; font-size: 12px; }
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

/// Relative luminance of the pixel at (x, y), 0 = black, 1 = white.
fn luma(pixels: &[slint::Rgb8Pixel], w: u32, x: u32, y: u32) -> f32 {
    let p = pixels[(y * w + x) as usize];
    (0.2126 * p.r as f32 + 0.7152 * p.g as f32 + 0.0722 * p.b as f32) / 255.0
}

fn snapshot(pixels: &[slint::Rgb8Pixel], w: u32, h: u32, name: &str) {
    let Ok(dir) = std::env::var("MEATSHELL_SKIN_QA_DIR") else {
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

const SKINS: [(i32, &str); 4] = [
    (0, "classic"),
    (1, "signal-room"),
    (3, "liquid-chrome"),
    (2, "aurora-ink"),
];

#[test]
fn skin_surfaces_follow_light_and_dark_mode() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
        let ui = SkinFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(640, 400));

        for (skin, name) in SKINS {
            for dark in [true, false] {
                ui.set_skin(skin);
                ui.set_dark(dark);
                let (pixels, w, h) = frame(&window);
                let mode = if dark { "dark" } else { "light" };
                snapshot(&pixels, w, h, &format!("{name}-{mode}.png"));

                // Sample points are inside the label-free lower half of each
                // swatch, away from the text that sits in its top-left corner.
                let surfaces = [
                    ("bg-panel", 160, 100),
                    ("bg-panel-alt", 472, 100),
                    ("card-bg", 160, 282),
                    ("bg-elevated", 472, 282),
                ];
                for (surface, x, y) in surfaces {
                    let l = luma(&pixels, w, x, y);
                    if dark {
                        assert!(
                            l < 0.45,
                            "{name}/{mode}: {surface} is too bright for dark mode (luma {l:.2})"
                        );
                    } else {
                        assert!(
                            l > 0.45,
                            "{name}/{mode}: {surface} is too dark for light mode (luma {l:.2})"
                        );
                    }
                }
                // The window background is the surface any inner area (dialogs,
                // editors, list rows) inherits, so it has to follow too.
                let root_l = luma(&pixels, w, 632, 4);
                assert!(
                    if dark { root_l < 0.40 } else { root_l > 0.45 },
                    "{name}/{mode}: bg-root luma {root_l:.2} does not match the mode"
                );
            }
        }
    })
    .join()
    .unwrap();
}
