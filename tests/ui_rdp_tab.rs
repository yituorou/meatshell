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
        // What reached the client: a hover move is easy to lose on the way.
        in-out property <int> moves: 0;
        in-out property <int> last-x: -1;
        in-out property <int> last-y: -1;
        in-out property <int> presses: 0;
        // Whether the tab is showing its own cursor, read back from the view.
        out property <bool> system-cursor: view.system-cursor;
        view := RdpView {
            width: parent.width;
            height: parent.height;
            info: root.info;
            reconnect => { root.reconnects += 1; }
            disconnect => { root.disconnects += 1; }
            pointer-moved(x, y, _buttons) => {
                root.moves += 1;
                root.last-x = x;
                root.last-y = y;
            }
            pointer-pressed(x, y, _buttons) => {
                root.presses += 1;
                root.last-x = x;
                root.last-y = y;
            }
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
        // No desktop yet: the card is what the tab has to say.
        screen: slint::Image::default(),
        live: false,
        remote_width: 0,
        remote_height: 0,
        desk_x: 0,
        desk_y: 0,
        desk_width: 0,
        desk_height: 0,
        pointer_kind: 2, // the system arrow, until the far side says otherwise
        pointer_image: slint::Image::default(),
        pointer_w: 0,
        pointer_h: 0,
        pointer_hot_x: 0,
        pointer_hot_y: 0,
        note: SharedString::default(),
        capture_keys: true,
    }
}

/// A pointer bitmap the tab is asked to draw: an opaque red square, so it can
/// be told apart from the desktop under it.
fn fake_pointer(size: u32) -> slint::Image {
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
    for pixel in buffer.make_mut_slice() {
        *pixel = slint::Rgba8Pixel {
            r: 0xe0,
            g: 0x20,
            b: 0x20,
            a: 0xff,
        };
    }
    slint::Image::from_rgba8(buffer)
}

/// A recognisable "desktop": a solid colour with a band across the top, so a
/// painted frame can be told apart from the pane background and from the card.
fn fake_desktop(width: u32, height: u32) -> slint::Image {
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    for (y, row) in buffer.make_mut_slice().chunks_mut(width as usize).enumerate() {
        let colour = if y < height as usize / 8 {
            [0x2b, 0x8c, 0x3e, 0xff] // a green title bar
        } else {
            [0x1d, 0x3a, 0x6b, 0xff] // a blue desktop
        };
        for pixel in row {
            *pixel = slint::Rgba8Pixel {
                r: colour[0],
                g: colour[1],
                b: colour[2],
                a: colour[3],
            };
        }
    }
    slint::Image::from_rgba8(buffer)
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
        (150..=200).contains(&height),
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

/// The desktop is painted *inside* the tab. A live session carrying a frame must
/// fill the pane with it, letterboxed to the frame's aspect ratio, and the card
/// must be gone — the whole point of #558 is that no separate window is needed.
#[test]
fn a_live_session_paints_the_desktop_in_the_tab() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let with_card = render(&window);

    // 1000x700 in a 760x460 pane: stretched to fill it, so there is no strip of
    // window background anywhere along the edges.
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(1000, 700);
    info.live = true;
    info.remote_width = 1000;
    info.remote_height = 700;
    ui.set_info(info);
    let desktop = render(&window);
    save_png("rdp-desktop-live.png", &desktop);

    assert!(
        differ(&with_card, &desktop) > 100_000,
        "the desktop did not replace the card"
    );

    let at = |x: usize, y: usize| {
        let p = &desktop[y * W + x];
        (p.r, p.g, p.b)
    };
    let (mid_x, mid_y) = (W / 2, H / 2);
    assert_eq!(
        at(mid_x, mid_y),
        (0x1d, 0x3a, 0x6b),
        "the middle of the tab is not the remote desktop"
    );
    assert_eq!(
        at(mid_x, 12),
        (0x2b, 0x8c, 0x3e),
        "the top of the frame is not the desktop's title band"
    );
    // The far edge is the desktop's own edge, not a black bar: filling the tab
    // is what keeps a resize from looking like a letterboxed video.
    assert_ne!(at(1, mid_y), (0x00, 0x00, 0x00), "the left edge is a black bar");
    assert_ne!(at(W - 2, mid_y), (0x00, 0x00, 0x00), "the right edge is a black bar");
    assert_ne!(at(mid_x, 1), (0x00, 0x00, 0x00), "the top edge is a black bar");
    assert_ne!(at(mid_x, H - 2), (0x00, 0x00, 0x00), "the bottom edge is a black bar");
}

/// Whatever shape the pane has, the desktop fills it — no bars, in any
/// direction. The frame the tab holds is often not the pane's shape: while the
/// server is still switching resolution it has the previous aspect ratio, and a
/// shrink leaves it wider or taller than the tab.
#[test]
fn a_frame_of_any_shape_fills_the_pane() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    for (width, height) in [(300, 1400), (2400, 200), (1, 1), (760, 460)] {
        let mut info = state(0, "Remote desktop running", "");
        info.screen = fake_desktop(width, height);
        info.live = true;
        info.remote_width = width as i32;
        info.remote_height = height as i32;
        ui.set_info(info);
        let pixels = render(&window);

        let edge = |x: usize, y: usize| {
            let p = &pixels[y * W + x];
            (p.r, p.g, p.b)
        };
        for (x, y, what) in [
            (1, 1, "top-left"),
            (W - 2, 1, "top-right"),
            (1, H - 2, "bottom-left"),
            (W - 2, H - 2, "bottom-right"),
            (W / 2, 1, "top"),
            (W / 2, H - 2, "bottom"),
            (1, H / 2, "left"),
            (W - 2, H / 2, "right"),
        ] {
            assert_ne!(
                edge(x, y),
                (0x00, 0x00, 0x00),
                "a {width}x{height} frame left a black bar at the {what} of the pane"
            );
        }
    }
}

/// A server that keeps its own screen size and centres it inside the frame it
/// was asked for pads the rest with black (xrdp does). The client cuts that
/// padding off before the frame reaches the tab, so what the tab has is a
/// desktop plus the place it sat at — and it must still fill the pane, with the
/// pointer mapped back into frame coordinates, which is where the server counts
/// from.
#[test]
fn a_desktop_cut_out_of_a_padded_frame_fills_the_pane() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    // Frame 1000x700, desktop 800x560 at (100, 70).
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(800, 560);
    info.live = true;
    info.remote_width = 1000;
    info.remote_height = 700;
    info.desk_x = 100;
    info.desk_y = 70;
    info.desk_width = 800;
    info.desk_height = 560;
    ui.set_info(info);
    let pixels = render(&window);
    save_png("rdp-desktop-padded.png", &pixels);

    let edge = |x: usize, y: usize| {
        let p = &pixels[y * W + x];
        (p.r, p.g, p.b)
    };
    for (x, y, what) in [
        (1, 1, "top-left"),
        (W - 2, 1, "top-right"),
        (1, H - 2, "bottom-left"),
        (W - 2, H - 2, "bottom-right"),
    ] {
        assert_ne!(
            edge(x, y),
            (0x00, 0x00, 0x00),
            "the frame's own padding came back as a black corner at the {what}"
        );
    }

    window.dispatch_event(slint::platform::WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(W as f32 / 2.0, H as f32 / 2.0),
    });
    assert!(
        (ui.get_last_x() - 500).abs() <= 2 && (ui.get_last_y() - 350).abs() <= 2,
        "centre mapped to ({}, {}) instead of the desktop centre (500, 350)",
        ui.get_last_x(),
        ui.get_last_y()
    );
}

/// The pointer is mapped through the picture, not through the size the tab was
/// last *told* the desktop has. A desktop whose resolution changed behind the
/// tab's back (a display switched on the remote machine, a resize the server
/// applied without restarting the sequence) leaves an announcement that no
/// longer describes the pixels — mapping through it aimed every click at a
/// desktop that was not there, which reads as "the mouse stopped clicking".
#[test]
fn a_click_is_mapped_through_the_picture_not_the_announced_size() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    // 800x560 of picture, still announced as 1000x700: the announcement is the
    // stale one, so the centre of the pane has to be the centre of the picture.
    info.screen = fake_desktop(800, 560);
    info.live = true;
    info.remote_width = 1000;
    info.remote_height = 700;
    ui.set_info(info);
    render(&window);

    window.dispatch_event(slint::platform::WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(W as f32 / 2.0, H as f32 / 2.0),
    });
    assert!(
        (ui.get_last_x() - 400).abs() <= 2 && (ui.get_last_y() - 280).abs() <= 2,
        "centre mapped to ({}, {}) instead of the picture centre (400, 280)",
        ui.get_last_x(),
        ui.get_last_y()
    );
}

/// Dragging is a press, then moves, then a release: a desktop icon is moved by
/// holding the button and moving. The moves have to keep arriving while the
/// button is down — anything that grabs the pointer (a gesture handler, a focus
/// change) turns them into a cancel, and the drag dies right after the press.
#[test]
fn a_drag_keeps_sending_moves_while_the_button_is_held() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(800, 560);
    info.live = true;
    info.remote_width = 800;
    info.remote_height = 560;
    ui.set_info(info);
    render(&window);

    let press = |x: f32, y: f32| {
        window.dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(x, y),
            button: slint::platform::PointerEventButton::Left,
        });
    };
    let drag_to = |x: f32, y: f32| {
        window.dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
    };

    press(380.0, 280.0);
    assert_eq!(ui.get_presses(), 1, "the press never reached the client");
    let (from_x, from_y) = (ui.get_last_x(), ui.get_last_y());

    drag_to(400.0, 300.0);
    assert_eq!(ui.get_moves(), 1, "the drag stopped after the press");
    drag_to(420.0, 320.0);
    assert_eq!(ui.get_moves(), 2, "the second drag move was dropped");
    let (to_x, to_y) = (ui.get_last_x(), ui.get_last_y());
    assert!(
        to_x > from_x && to_y > from_y,
        "the drag moved from ({from_x}, {from_y}) to ({to_x}, {to_y})"
    );

    window.dispatch_event(slint::platform::WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(420.0, 320.0),
        button: slint::platform::PointerEventButton::Left,
    });
}

/// Moving the pointer over the desktop has to reach the client, in remote
/// coordinates, without a button held: `TouchArea.moved` only fires while one
/// is, which left the remote cursor parked wherever the last click put it.
#[test]
fn a_hover_move_reaches_the_client_in_remote_coordinates() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    // 400x300 in a 760x460 pane, fitted with `cover`: one uniform 1.9x scale,
    // the frame centred, 55px cropped off the top and bottom. No bars, and no
    // squash — the two axes no longer get their own scale.
    info.screen = fake_desktop(400, 300);
    info.live = true;
    info.remote_width = 400;
    info.remote_height = 300;
    ui.set_info(info);
    render(&window);

    let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
    let move_to = |x: f32, y: f32| {
        window.dispatch_event(slint::platform::WindowEvent::PointerMoved { position: at(x, y) });
    };

    // Dead centre of the pane is the centre of the remote desktop.
    move_to(W as f32 / 2.0, H as f32 / 2.0);
    assert_eq!(ui.get_moves(), 1, "a hover move never left the component");
    assert!(
        (ui.get_last_x() - 200).abs() <= 2 && (ui.get_last_y() - 150).abs() <= 2,
        "centre mapped to ({}, {}), expected roughly (200, 150)",
        ui.get_last_x(),
        ui.get_last_y()
    );

    // Every move is forwarded, not only the first one after a click.
    move_to(4.0, 4.0);
    assert_eq!(ui.get_moves(), 2, "a second hover move was dropped");
    // 4 pane pixels is remote pixel 4/1.9 ≈ 2 across. Vertically the 55px crop
    // puts it at (4 + 55) / 1.9 ≈ 31 down — a stretched frame would say 3.
    assert!(
        (ui.get_last_x() - 2).abs() <= 1 && (ui.get_last_y() - 31).abs() <= 2,
        "the top-left of the pane mapped to ({}, {}), expected roughly (2, 31)",
        ui.get_last_x(),
        ui.get_last_y()
    );
}

/// A frame arriving while the server is still switching resolution has the old
/// aspect ratio. It fills the pane at its *own* ratio — cropped, not squashed —
/// so the moment the new frame lands is a smooth zoom instead of the desktop
/// visibly changing shape. 400x300 in 760x460 is one 1.9x scale with 55px
/// cropped off the top and bottom.
#[test]
fn a_frame_of_the_old_aspect_ratio_is_cropped_not_squashed() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(400, 300);
    info.live = true;
    info.remote_width = 400;
    info.remote_height = 300;
    ui.set_info(info);
    let pixels = render(&window);
    save_png("rdp-desktop-cover.png", &pixels);

    let colour = |x: usize, y: usize| {
        let p = &pixels[y * W + x];
        (p.r, p.g, p.b)
    };
    // The fake desktop's green band is 300/8 = 37 rows tall. At 1.9x with 55px
    // cropped off the top it shows in the first ~15 pane rows. Under the old
    // per-axis stretch it reached down to ~57 rows.
    assert_eq!(
        colour(W / 2, 4),
        (0x2b, 0x8c, 0x3e),
        "the title band is missing"
    );
    assert_eq!(
        colour(W / 2, 30),
        (0x1d, 0x3a, 0x6b),
        "the desktop was stretched on the vertical axis instead of cropped"
    );
    // Cover never leaves a bar, even where the crop is largest.
    for (x, y, what) in [
        (1, 1, "top-left"),
        (W - 2, H - 2, "bottom-right"),
        (W / 2, H - 2, "bottom"),
    ] {
        assert_ne!(colour(x, y), (0x00, 0x00, 0x00), "a black bar at the {what}");
    }
}

/// Exactly one cursor is on screen, and who owns it is the far side's call: the
/// system arrow when it asked for the default pointer, nothing while the tab
/// paints the pointer it was sent, nothing while the desktop hid it. Showing
/// both gives two arrows that drift apart once the desktop is scaled; showing
/// neither is what left a Windows desktop with no pointer at all (#625).
#[test]
fn the_tab_keeps_its_own_cursor_only_while_the_far_side_draws_none() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(800, 560);
    info.live = true;
    info.remote_width = 800;
    info.remote_height = 560;

    // The default pointer: the far side draws nothing, so the tab must.
    info.pointer_kind = 2;
    ui.set_info(info.clone());
    render(&window);
    assert!(
        ui.get_system_cursor(),
        "the default pointer the far side asked for is not shown, so the desktop has no cursor"
    );

    // Its own bitmap: the OS arrow would sit on top of it.
    info.pointer_kind = 1;
    ui.set_info(info.clone());
    render(&window);
    assert!(
        !ui.get_system_cursor(),
        "the OS arrow stayed on top of the pointer the tab draws itself"
    );

    // Hidden by the far side: no cursor at all.
    info.pointer_kind = 0;
    ui.set_info(info);
    render(&window);
    assert!(
        !ui.get_system_cursor(),
        "a pointer the desktop hid came back as the OS arrow"
    );
}

/// The tab draws the far side's pointer at the mouse position, so it is under
/// the mouse on the very next frame instead of waiting for the desktop to
/// repaint — the pointer only travelled when the far side redrew, which is what
/// "the mouse almost cannot move" was (#625).
#[test]
fn the_far_side_pointer_follows_the_mouse() {
    let (window, ui) = fixture(state(0, "Remote desktop running", ""));
    let mut info = state(0, "Remote desktop running", "");
    info.screen = fake_desktop(800, 560);
    info.live = true;
    info.remote_width = 800;
    info.remote_height = 560;
    info.pointer_kind = 1;
    info.pointer_image = fake_pointer(8);
    info.pointer_w = 8;
    info.pointer_h = 8;
    ui.set_info(info);
    render(&window);

    let move_to = |x: f32, y: f32| {
        window.dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
        render(&window)
    };
    // The pointer is drawn at its own scale (cover) and its hotspot, so look a
    // little around the mouse rather than at one exact pixel.
    let red_near = |pixels: &[Rgb8Pixel], cx: usize, cy: usize| {
        let rows = cy.saturating_sub(2)..(cy + 12).min(H);
        let columns = cx.saturating_sub(2)..(cx + 12).min(W);
        rows.into_iter().any(|y| {
            columns.clone().any(|x| {
                let p = &pixels[y * W + x];
                p.r > 180 && p.g < 80 && p.b < 80
            })
        })
    };

    let first = move_to(120.0, 120.0);
    assert!(
        red_near(&first, 120, 120),
        "the pointer the far side sent is not drawn under the mouse"
    );
    assert!(
        !red_near(&first, 400, 300),
        "a second pointer was drawn where the mouse is not"
    );

    let second = move_to(400.0, 300.0);
    assert!(
        red_near(&second, 400, 300),
        "the pointer did not follow the mouse to its new position"
    );
    assert!(
        !red_near(&second, 120, 120),
        "the pointer was left behind at its old position"
    );
}
