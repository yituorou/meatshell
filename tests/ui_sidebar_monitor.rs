//! What the monitor panel shows for a remote desktop (#558).
//!
//! An RDP tab has no CPU, memory or disk figures to report — there is nothing on
//! the far side to ask — so the panel swaps the system rows for the session's own
//! telemetry and drops the disk list. That list is what normally absorbs the
//! panel's slack: with it gone, the two sparklines must not grow into the empty
//! space, which is the kind of layout mistake that still compiles and still
//! paints *something*.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::WindowAdapter;
use slint::{ModelRc, Rgb8Pixel, VecModel};

const W: usize = 260;
const H: usize = 760;
const HISTORY: usize = 60;

slint::slint! {
    import { Sidebar } from "../ui/sidebar.slint";
    import { Theme } from "../ui/theme.slint";
    import "../ui/fonts/MaterialIcons-Regular.ttf";

    export component MonitorFixture inherits Window {
        width: 260px;
        height: 760px;
        background: Theme.card-bg;
        in property <string> resource-title;
        in property <bool> remote-session: false;
        in property <string> resolution;
        in property <string> fps;
        in property <[float]> hist;

        Sidebar {
            width: parent.width;
            height: parent.height;
            conn-state: 1;
            connection-state: "rdp 192.168.64.4:3389";
            conn-host: "192.168.64.4";
            resource-title: root.resource-title;
            remote-session: root.remote-session;
            session-resolution: root.resolution;
            session-fps: root.fps;
            net-top-up: "3.2 KB/s";
            net-top-down: "42.1 KB/s";
            net-top-history: root.hist;
            net-top-label: root.remote-session ? "会话带宽" : "";
            net-bot-up: "30.0 KB/s";
            net-bot-down: "30.8 KB/s";
            net-bot-history: root.hist;
            app-version: "0.8.5";
            disks: [];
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

fn history() -> ModelRc<f32> {
    let values: Vec<f32> = (0..HISTORY)
        .map(|i| ((i as f32 * 0.7).sin() * 0.5 + 0.5).clamp(0.0, 1.0))
        .collect();
    ModelRc::from(std::rc::Rc::new(VecModel::from(values)))
}

fn fixture(remote: bool) -> (std::rc::Rc<MinimalSoftwareWindow>, MonitorFixture) {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
    let ui = MonitorFixture::new().unwrap();
    window.set_size(slint::PhysicalSize::new(W as u32, H as u32));
    ui.set_resource_title("远程会话".into());
    ui.set_remote_session(remote);
    ui.set_resolution("1374 × 1040".into());
    ui.set_fps("58 fps".into());
    ui.set_hist(history());
    (window, ui)
}

fn render(window: &MinimalSoftwareWindow) -> Vec<Rgb8Pixel> {
    let mut pixels = vec![Rgb8Pixel::default(); W * H];
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    window.draw_if_needed(|r| {
        let _ = r.render(&mut pixels, W);
    });
    pixels
}

/// Write a frame for eyeballing; a no-op unless the caller asked for it.
fn save_png(name: &str, pixels: &[Rgb8Pixel]) {
    let Ok(dir) = std::env::var("MEATSHELL_MONITOR_QA_DIR") else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut rgb = Vec::with_capacity(W * H * 3);
    for pixel in pixels {
        rgb.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
    }
    let _ = image::save_buffer(
        std::path::Path::new(&dir).join(name),
        &rgb,
        W as u32,
        H as u32,
        image::ColorType::Rgb8,
    );
}

/// The panel's own fill, taken as whatever covers most of the area: the window
/// behind it is a different colour, so a corner pixel would call every row
/// "painted" and prove nothing.
fn background(pixels: &[Rgb8Pixel]) -> Rgb8Pixel {
    let mut counts: std::collections::HashMap<(u8, u8, u8), usize> = std::collections::HashMap::new();
    for pixel in pixels {
        *counts.entry((pixel.r, pixel.g, pixel.b)).or_default() += 1;
    }
    let (r, g, b) = counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(color, _)| color)
        .unwrap_or((0, 0, 0));
    Rgb8Pixel { r, g, b }
}

/// Rows that have anything but background on them.
fn inked_rows(pixels: &[Rgb8Pixel]) -> Vec<usize> {
    let background = background(pixels);
    // Skip the card's own border: it paints on every row and would make the
    // whole panel look "inked".
    (0..H)
        .filter(|y| {
            (14..W - 14).any(|x| {
                let p = &pixels[y * W + x];
                p.r != background.r || p.g != background.g || p.b != background.b
            })
        })
        .collect()
}

/// The sparklines are what the slack used to stretch: with the disk list gone,
/// the panel must keep them at their own height and leave the rest empty. A
/// stretched graph is not a crash — it just looks wrong, which is exactly the
/// kind of thing only a rendered check catches.
#[test]
fn a_remote_desktop_panel_leaves_the_slack_empty() {
    let (window, _ui) = fixture(true);
    let pixels = render(&window);
    save_png("monitor-rdp.png", &pixels);

    let rows = inked_rows(&pixels);
    assert!(rows.len() > 40, "the panel painted almost nothing: {rows:?}");
    // The version string sits at the very bottom, so the run to look for is the
    // empty band between it and the graphs above.
    let mut longest = 0;
    let mut run = 0;
    for y in 0..H {
        if rows.contains(&y) {
            run = 0;
        } else {
            run += 1;
            longest = longest.max(run);
        }
    }
    assert!(
        longest >= H / 3,
        "no empty band left on the panel (longest {longest} rows of {H}): the \
         graphs grew into the space the disk list used to take"
    );
}

/// The same panel on an SSH tab keeps its normal rows — this is a smoke test
/// that the fixture still paints a resource panel at all.
#[test]
fn an_ssh_panel_still_has_its_resource_rows() {
    let (window, _ui) = fixture(false);
    let pixels = render(&window);
    save_png("monitor-ssh.png", &pixels);
    assert!(
        inked_rows(&pixels).len() > 40,
        "the resource panel painted almost nothing"
    );
}
