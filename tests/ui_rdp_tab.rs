//! What an RDP tab (#558) paints.
//!
//! The card is laid out with absolute sizes inside the pane, so a wrong parent
//! size, a missing import or a zero-height layout still compiles and silently
//! renders nothing. The production `RdpView` is therefore rendered head-lessly
//! and its pixels measured, the same way `ui_auth_picker.rs` does it.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::WindowAdapter;
use slint::{Rgb8Pixel, SharedString};

slint::slint! {
    import { RdpView, RdpTabState } from "../ui/rdp_view.slint";
    import { Theme } from "../ui/theme.slint";
    import "../ui/fonts/MaterialIcons-Regular.ttf";

    export component RdpFixture inherits Window {
        width: 760px;
        height: 460px;
        background: Theme.term-bg;
        in property <RdpTabState> info;
        in-out property <int> reconnects: 0;
        in-out property <int> disconnects: 0;
        RdpView {
            width: parent.width;
            height: parent.height;
            info: root.info;
            reconnect => { root.reconnects += 1; }
            disconnect => { root.disconnects += 1; }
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

const W: usize = 760;
const H: usize = 460;

type Rect = (usize, usize, usize, usize); // left, top, right, bottom

fn grown(found: Option<Rect>, x: usize, y: usize) -> Option<Rect> {
    Some(match found {
        None => (x, y, x, y),
        Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
    })
}

/// Bounding box of everything that is not the pane background.
fn card_bbox(pixels: &[Rgb8Pixel]) -> Option<Rect> {
    let bg = pixels[2 * W + 2];
    let mut found = None;
    for y in 0..H {
        for x in 0..W {
            let p = &pixels[y * W + x];
            if p.r != bg.r || p.g != bg.g || p.b != bg.b {
                found = grown(found, x, y);
            }
        }
    }
    found
}

fn differ(a: &[Rgb8Pixel], b: &[Rgb8Pixel]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(p, q)| p.r != q.r || p.g != q.g || p.b != q.b)
        .count()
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
    let Ok(dir) = std::env::var("MEATSHELL_RDP_QA_DIR") else {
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

fn state(state: i32, status: &str, detail: &str) -> RdpTabState {
    RdpTabState {
        id: SharedString::from("rdp-1"),
        target: SharedString::from("192.168.1.10:3389"),
        account: SharedString::from("CONTOSO\\alice"),
        client: SharedString::from(if state == 0 { "mstsc" } else { "" }),
        status: SharedString::from(status),
        detail: SharedString::from(detail),
        state,
    }
}

fn fixture(info: RdpTabState) -> (std::rc::Rc<MinimalSoftwareWindow>, RdpFixture) {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
    let ui = RdpFixture::new().unwrap();
    window.set_size(slint::PhysicalSize::new(W as u32, H as u32));
    ui.set_info(info);
    (window, ui)
}

/// The card is centred and keeps its 460px cap, so it never spans the whole
/// terminal area (which is what a missing width/height would look like). Its
/// height hugs the content instead of reserving a fixed box.
#[test]
fn the_session_card_paints_centred_and_sized() {
    let (window, _ui) = fixture(state(
        0,
        "Remote desktop running",
        "",
    ));
    let pixels = render(&window);
    save_png("rdp-card-running.png", &pixels);
    let (left, top, right, bottom) = card_bbox(&pixels).expect("the card paints something");
    let width = right - left + 1;
    let height = bottom - top + 1;
    assert!(
        (458..=462).contains(&width),
        "card width {width} is not the 460px cap"
    );
    // A one-line status card: icon, status, buttons, footnote and the four
    // 10px gaps. Anything near the old 220px box means the height went back to
    // being reserved rather than computed.
    assert!(
        (165..=200).contains(&height),
        "a card without a detail line should hug its content, got {height}px"
    );
    let centre = (left + right) / 2;
    assert!(
        centre.abs_diff(W / 2) <= 3,
        "card centre {centre} is not the window centre {}",
        W / 2
    );
}

/// The state line and the detail line are real: a failed client says something
/// the running one does not, so the two frames must differ — and the extra
/// wrapped line makes the card taller rather than being clipped.
#[test]
fn a_failed_client_paints_its_reason() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let running = render(&window);
    ui.set_info(state(
        2,
        "Could not start the remote desktop",
        "no FreeRDP client found; install freerdp3-x11 first",
    ));
    let failed = render(&window);
    save_png("rdp-card-failed.png", &failed);
    assert!(
        differ(&running, &failed) > 200,
        "the failed card is indistinguishable from the running one"
    );
    let (_, rt, _, rb) = card_bbox(&running).expect("running card");
    let (_, ft, _, fb) = card_bbox(&failed).expect("failed card");
    let (running_h, failed_h) = (rb - rt + 1, fb - ft + 1);
    assert!(
        failed_h > running_h,
        "the detail line must make the card taller ({failed_h} vs {running_h})"
    );
    // The error line is below the state line, so the lower half of the card
    // must change too — not just the status dot's colour.
    let mut lower = 0;
    for y in 200..380 {
        for x in 150..610 {
            let (p, q) = (&running[y * W + x], &failed[y * W + x]);
            if p.r != q.r || p.g != q.g || p.b != q.b {
                lower += 1;
            }
        }
    }
    assert!(lower > 100, "the detail line did not paint ({lower} px)");
}
