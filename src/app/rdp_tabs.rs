//! RDP sessions as tabs (#558).
//!
//! meatshell speaks RDP itself (`crate::rdp_live`), so the desktop is painted
//! inside the tab: the tab owns the session thread, pushes decoded frames into a
//! Slint image, and forwards pointer and keyboard input back. Closing the tab
//! drops the session, which closes the connection — a remote desktop can no
//! longer outlive the tab it belongs to.
//!
//! The external client (`mstsc`, FreeRDP) is still one click away for servers
//! this client cannot handle; that path opens a window of its own, deliberately.

use super::*;
use crate::rdp_live::{self, Frame, Input};
use ironrdp_pdu::input::mouse::PointerFlags;

/// How far the pane may drift from the desktop before it is worth resizing:
/// the desktop's own size moves the surrounding chrome by a few pixels, and
/// chasing that would reconnect (or repaint) in a loop.
const RESIZE_SLACK: i32 = 16;

/// Card states, mirrored by `RdpTabState.state` in `ui/rdp_view.slint`.
pub(super) const STATE_RUNNING: i32 = 0;
pub(super) const STATE_EXITED: i32 = 1;
pub(super) const STATE_FAILED: i32 = 2;

/// Who draws the pointer, mirrored by `RdpTabState.pointer-kind` in
/// `ui/rdp_view.slint`. The tab draws the far side's pointer itself, so it is
/// the one moving it: a pointer composited into the frame only moved when the
/// desktop repainted (#625).
pub(super) const POINTER_HIDDEN: i32 = 0;
pub(super) const POINTER_BITMAP: i32 = 1;
pub(super) const POINTER_SYSTEM: i32 = 2;

/// One RDP tab's session thread. `generation` lets a late event notice that the
/// tab reconnected in the meantime and must not report the old session.
struct LiveSession {
    session: rdp_live::Live,
    generation: u64,
}

impl LiveSession {
    fn meter(&self) -> Arc<rdp_live::Meter> {
        self.session.meter()
    }
}

/// RDP sessions started by one window, keyed by tab id (UUIDs, so unique across
/// windows too).
///
/// `Arc<Mutex<…>>` rather than `Rc<RefCell<…>>`: the session thread and the
/// frame callback run outside the UI thread, and a Slint event-loop closure may
/// not capture an `Rc`.
#[derive(Default)]
pub(super) struct RdpHost {
    live: HashMap<String, LiveSession>,
    /// The saved session each tab was opened from, so "reconnect" does not have
    /// to look it up again (it may have been edited or deleted since).
    sessions: HashMap<String, Session>,
    /// How big each tab's pane is, in the remote desktop's own pixels. Reported
    /// by the view as it is laid out, and used both as the size a session is
    /// opened at and as the size it is resized to.
    panes: HashMap<String, (u16, u16)>,
    /// Where the monitor panel reads its per-tab numbers from. Attached once the
    /// window has created it; tabs opened before that simply have no panel to
    /// feed yet.
    statuses: Option<TabStatuses>,
    /// The counters as they were at the previous sample, per tab. Rates come
    /// from the delta, so the previous reading has to be kept somewhere.
    samples: HashMap<String, Sample>,
    generation: u64,
}

impl RdpHost {
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }
}

/// Lock the host, ignoring poisoning: a panicked session must not take the
/// tab's controls down with it.
fn lock(host: &Arc<Mutex<RdpHost>>) -> std::sync::MutexGuard<'_, RdpHost> {
    host.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Closing a window drops the host, which drops every session's input channel.
/// The session thread notices on its next poll and closes the connection.
impl Drop for RdpHost {
    fn drop(&mut self) {
        self.live.clear();
        self.sessions.clear();
        self.panes.clear();
        self.samples.clear();
    }
}

/// Hand the host the store the monitor panel reads.
///
/// The window creates its tab statuses after the RDP callbacks are wired, so
/// the store arrives here rather than through `wire`.
pub(super) fn attach_statuses(host: &Arc<Mutex<RdpHost>>, statuses: TabStatuses) {
    lock(host).statuses = Some(statuses);
}

/// Register the tab's callbacks. Called once per window.
pub(super) fn wire(window: &AppWindow, host: Arc<Mutex<RdpHost>>) {
    // Where the pointer is and which buttons are held, per tab: RDP wants the
    // full mask on every move, so a drag keeps the button flags on the wire,
    // and a gesture that ends off the tab still needs a position to release at.
    let held: Arc<Mutex<HashMap<String, Pointer>>> = Arc::new(Mutex::new(HashMap::new()));
    // How far each tab has scrolled since the last whole notch.
    let scrolled: Arc<Mutex<HashMap<String, Scroll>>> = Arc::new(Mutex::new(HashMap::new()));

    {
        let weak = window.as_weak();
        let host = host.clone();
        window.on_rdp_reconnect(move |tab_id: SharedString| {
            if let Some(w) = weak.upgrade() {
                start(&w, &host, tab_id.as_str());
            }
        });
    }
    {
        let weak = window.as_weak();
        let host = host.clone();
        window.on_rdp_disconnect(move |tab_id: SharedString| {
            if let Some(w) = weak.upgrade() {
                disconnect(&w, &host, tab_id.as_str());
            }
        });
    }
    {
        let host = host.clone();
        let held = held.clone();
        window.on_rdp_pointer_moved(move |tab_id: SharedString, x: i32, y: i32, _buttons: i32| {
            let (x, y) = pointer_position(x, y);
            let holding = {
                let mut held = match held.lock() {
                    Ok(held) => held,
                    Err(_) => return,
                };
                let pointer = held.entry(tab_id.to_string()).or_default();
                pointer.x = x;
                pointer.y = y;
                pointer.buttons
            };
            if holding != 0 {
                tracing::debug!("rdp: drag ({x}, {y}) holding {holding:#06x}");
            }
            send_input(
                &host,
                tab_id.as_str(),
                Input::Pointer {
                    x,
                    y,
                    // MOVE and nothing else. xrdp reads the flags one bit at a
                    // time (`xrdp_wm_process_input_mouse`): a button bit with
                    // DOWN is a press, the same bit *without* DOWN is a release
                    // — so tagging a move with the button being held told the
                    // server to let go of it, and a drag ended one pixel after
                    // it started. The far side remembers the press until it
                    // sees the release, which is what mstsc and FreeRDP rely on
                    // too: their moves carry PTRFLAGS_MOVE alone.
                    buttons: PointerFlags::MOVE,
                },
            );
        });
    }
    {
        let host = host.clone();
        let held = held.clone();
        let weak = window.as_weak();
        window.on_rdp_pointer_pressed(move |tab_id: SharedString, x: i32, y: i32, buttons: i32| {
            let bits = u16::try_from(buttons).unwrap_or(0);
            let (x, y) = pointer_position(x, y);
            if let Ok(mut held) = held.lock() {
                let pointer = held.entry(tab_id.to_string()).or_default();
                pointer.buttons |= bits;
                pointer.x = x;
                pointer.y = y;
            }
            // What the click was mapped through, so a land-nowhere report can be
            // read against the desktop the tab actually believed in.
            let geometry = weak.upgrade().and_then(|win| geometry(&win, tab_id.as_str()));
            tracing::debug!("rdp: press ({x}, {y}) {bits:#06x} {geometry:?}");
            send_input(
                &host,
                tab_id.as_str(),
                Input::Pointer {
                    x,
                    y,
                    // DOWN says "this is a press". Without it the server only
                    // moves the pointer and the button stays where it was.
                    buttons: PointerFlags::DOWN | PointerFlags::from_bits_retain(bits),
                },
            );
        });
    }
    {
        let host = host.clone();
        let held = held.clone();
        window.on_rdp_pointer_released(move |tab_id: SharedString, x: i32, y: i32, buttons: i32| {
            let bits = u16::try_from(buttons).unwrap_or(0);
            let (x, y) = pointer_position(x, y);
            if let Ok(mut held) = held.lock() {
                let pointer = held.entry(tab_id.to_string()).or_default();
                pointer.buttons &= !bits;
                pointer.x = x;
                pointer.y = y;
            }
            tracing::debug!("rdp: release ({x}, {y}) {bits:#06x}");
            send_input(
                &host,
                tab_id.as_str(),
                Input::Pointer {
                    x,
                    y,
                    // The released button's bit, without DOWN and without MOVE:
                    // that combination is what the server reads as "button up".
                    buttons: PointerFlags::from_bits_retain(bits),
                },
            );
        });
    }
    {
        // The pointer left the tab while a button was held, so no release is
        // coming. Send one at the last known position, otherwise the server
        // keeps dragging — that is the ghost selection rectangle all over
        // again.
        let host = host.clone();
        let held = held.clone();
        window.on_rdp_pointer_cancelled(move |tab_id: SharedString| {
            let stuck = {
                let mut held = match held.lock() {
                    Ok(held) => held,
                    Err(_) => return,
                };
                let pointer = held.entry(tab_id.to_string()).or_default();
                let stuck = *pointer;
                pointer.buttons = 0;
                stuck
            };
            if stuck.buttons == 0 {
                return;
            }
            tracing::debug!("rdp: pointer left the tab while {:#06x} was held", stuck.buttons);
            send_input(
                &host,
                tab_id.as_str(),
                Input::Pointer {
                    x: stuck.x,
                    y: stuck.y,
                    buttons: PointerFlags::from_bits_retain(stuck.buttons),
                },
            );
        });
    }
    {
        let host = host.clone();
        let scrolled = scrolled.clone();
        window.on_rdp_wheel(move |tab_id: SharedString, x: i32, y: i32, dx: f32, dy: f32| {
            let (x, y) = pointer_position(x, y);
            // Whether this is a wheel or a trackpad is decided by the deltas
            // themselves (see `Scroll`), so neither the platform nor a setting
            // has to be asked.
            let (across, down) = {
                let mut scrolled = match scrolled.lock() {
                    Ok(scrolled) => scrolled,
                    Err(_) => return,
                };
                scrolled.entry(tab_id.to_string()).or_default().take(dx, dy)
            };
            for (units, horizontal) in [(across, true), (down, false)] {
                if units == 0 {
                    continue;
                }
                send_input(
                    &host,
                    tab_id.as_str(),
                    Input::Wheel {
                        x,
                        y,
                        // A single event is a handful of notches at most; the
                        // cap keeps a wild delta from wrapping the field.
                        units: units.unsigned_abs().clamp(1, 120) as i16,
                        // For the vertical wheel "up" is up; for the horizontal
                        // one the same bit means right.
                        up: units > 0,
                        horizontal,
                    },
                );
            }
        });
    }
    {
        let host = host.clone();
        let held = held.clone();
        window.on_rdp_zoom(move |tab_id: SharedString, x: i32, y: i32, steps: i32| {
            let (x, y) = pointer_position(x, y);
            let units = i16::try_from(steps.abs()).unwrap_or(1).max(1);
            send_input(
                &host,
                tab_id.as_str(),
                Input::Zoom { x, y, units, zoom_in: steps > 0 },
            );
            // Keep the client-side pointer where the fingers are, so the zoom
            // lands under them rather than wherever the last move left it.
            if let Ok(mut held) = held.lock() {
                let pointer = held.entry(tab_id.to_string()).or_default();
                pointer.x = x;
                pointer.y = y;
            }
        });
    }
    {
        let host = host.clone();
        window.on_rdp_key_text(move |tab_id: SharedString, text: SharedString, down: bool, modifiers: i32| {
            for input in text_inputs(text.as_str(), down, modifiers) {
                send_input(&host, tab_id.as_str(), input);
            }
        });
    }
    {
        let host = host.clone();
        window.on_rdp_key_special(move |tab_id: SharedString, id: i32, down: bool| {
            if let Some((code, extended)) = special_key(id) {
                send_input(&host, tab_id.as_str(), Input::Scan { code, extended, down });
            }
        });
    }
    {
        // The desktop follows the tab. Resizing on every layout pass would make
        // dragging a window edge send a resolution change per pixel, so the size
        // is remembered at once (a session opened a moment later starts at the
        // right size) but only applied after the drag settles.
        let weak = window.as_weak();
        let host = host.clone();
        let settle = Rc::new(slint::Timer::default());
        window.on_rdp_resize(move |tab_id: SharedString, width: i32, height: i32| {
            let scale = weak
                .upgrade()
                .map(|win| f64::from(win.window().scale_factor()))
                .unwrap_or(1.0);
            let size = pane_size(width, height, scale);
            tracing::debug!("rdp: pane {tab_id} {width}x{height} -> {size:?}");
            lock(&host).panes.insert(tab_id.to_string(), size);

            let host = host.clone();
            let weak = weak.clone();
            let tab_id = tab_id.to_string();
            settle.start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(250),
                move || {
                    let Some(win) = weak.upgrade() else { return };
                    apply_pane_size(&win, &host, &tab_id);
                },
            );
        });
    }
}

/// Move the session to the size its pane has, once the layout has settled.
///
/// The desktop is resized on the far side, over the Display Control channel, so
/// the session — and everything running in it — stays exactly as it is. A change
/// under [`RESIZE_SLACK`] is ignored: the desktop's own size nudges the chrome
/// around it by a few pixels, and chasing that would repaint the desktop in a
/// loop.
fn apply_pane_size(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let Some((width, height)) = lock(host).panes.get(tab_id).copied() else {
        return;
    };
    // Not connected yet: the session opens at the pane size anyway.
    let Some(current) = remote_size(win, tab_id) else {
        return;
    };
    if is_close(current, (i32::from(width), i32::from(height))) {
        return;
    }
    send_input(host, tab_id, Input::Resize { width, height });
}

/// Whether two desktop sizes are close enough that renegotiating them would
/// cost a logon (or a full repaint) for nothing.
fn is_close(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() <= RESIZE_SLACK && (a.1 - b.1).abs() <= RESIZE_SLACK
}

/// The desktop size, in remote pixels, that a pane of this logical size wants.
///
/// The pane is measured in logical points; the desktop is measured in pixels,
/// so a hidpi screen asks for twice the resolution — text then stays sharp
/// instead of being upscaled by the renderer.
fn pane_size(width: i32, height: i32, scale: f64) -> (u16, u16) {
    let side = |value: i32| {
        let scaled = (f64::from(value.max(0)) * scale).round();
        scaled.clamp(f64::from(crate::rdp::MIN_DESKTOP_SIDE), 8192.0) as u16
    };
    (side(width), side(height))
}

fn send_input(host: &Arc<Mutex<RdpHost>>, tab_id: &str, input: Input) {
    if let Some(live) = lock(host).live.get(tab_id) {
        live.session.send(input);
    }
}

/// Where the pointer is, and which buttons are still down.
#[derive(Clone, Copy, Default)]
struct Pointer {
    buttons: u16,
    x: u16,
    y: u16,
}

/// Scrolling since the last whole notch.
///
/// Slint turns one wheel notch into 60 logical pixels and a trackpad into
/// whatever the fingers did — 1.4px here, 27px there. Sending one RDP wheel
/// event per UI event therefore turns a two-finger scroll into a burst of
/// dozens of notches, and a single notch of a real wheel into 60 of them. The
/// deltas themselves say which device is in use, so that is what is detected:
/// whole multiples of a notch come from a wheel and are forwarded as they
/// arrive, anything else is a precision device and its remainder is carried
/// over to the next event.
#[derive(Clone, Copy, Default)]
struct Scroll {
    x: f32,
    y: f32,
    /// Set by the first fractional delta: from then on nothing is rounded away.
    precise: bool,
}

/// What Slint calls one notch (the winit backend multiplies line deltas by 60).
const NOTCH: f32 = 60.0;

impl Scroll {
    /// Whole notches this delta is worth, positive meaning up / right.
    fn take(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        let notched = dx % NOTCH == 0.0 && dy % NOTCH == 0.0 && (dx != 0.0 || dy != 0.0);
        if notched {
            // A wheel mouse: one event, one notch, no carry-over that would
            // make the next notch lurch.
            return (
                (-dx / NOTCH).round() as i32,
                (-dy / NOTCH).round() as i32,
            );
        }
        self.precise = true;
        self.x += dx;
        self.y += dy;
        // `trunc` keeps the fraction for next time; rounding here would lose
        // up to half a notch per event and make slow scrolling stall.
        let across = (self.x / NOTCH).trunc();
        let down = (self.y / NOTCH).trunc();
        self.x -= across * NOTCH;
        self.y -= down * NOTCH;
        (-(across as i32), -(down as i32))
    }
}

/// Remote coordinates for a position Slint reported, kept inside the range the
/// protocol allows.
fn pointer_position(x: i32, y: i32) -> (u16, u16) {
    (
        clamp(i16::try_from(x).unwrap_or(0), 0),
        clamp(i16::try_from(y).unwrap_or(0), 0),
    )
}

/// Keep a pointer coordinate inside the range the protocol allows.
fn clamp(value: i16, fallback: i16) -> u16 {
    if value < 0 {
        fallback as u16
    } else {
        value as u16
    }
}

/// Turn typed text into RDP events.
///
/// Plain text goes as a Unicode event, which is layout independent and is what
/// makes CJK input work. A chord (Ctrl/Alt held) cannot be expressed that way,
/// so it is replayed with the letter's US scan code between synthesized
/// modifier presses.
pub(super) fn text_inputs(text: &str, down: bool, modifiers: i32) -> Vec<Input> {
    let ctrl = modifiers & 1 != 0;
    let alt = modifiers & 2 != 0;
    let Some(ch) = text.chars().next() else {
        return Vec::new();
    };

    // More than one character is an IME commit (or a paste): every character
    // is its own text event pair, in order. The call comes once for the down
    // half and once for the release half, so only the first emits (#673).
    if !ctrl && !alt && text.chars().nth(1).is_some() {
        let mut events = Vec::new();
        if down {
            for ch in text.chars() {
                events.push(Input::Text { ch, down: true });
                events.push(Input::Text { ch, down: false });
            }
        }
        return events;
    }

    if (ctrl || alt) && !ch.is_control() {
        let Some((code, extended)) = scan_for_char(ch) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        if down {
            if ctrl {
                events.push(Input::Scan { code: 0x1D, extended: false, down: true });
            }
            if alt {
                events.push(Input::Scan { code: 0x38, extended: false, down: true });
            }
            events.push(Input::Scan { code, extended, down: true });
        } else {
            events.push(Input::Scan { code, extended, down: false });
            if alt {
                events.push(Input::Scan { code: 0x38, extended: false, down: false });
            }
            if ctrl {
                events.push(Input::Scan { code: 0x1D, extended: false, down: false });
            }
        }
        return events;
    }

    vec![Input::Text { ch, down }]
}

/// US layout scan codes, enough for shortcuts (`Ctrl+C`, `Alt+F4`, …).
fn scan_for_char(ch: char) -> Option<(u8, bool)> {
    let lower = ch.to_ascii_lowercase();
    let code = match lower {
        '1' => 0x02, '2' => 0x03, '3' => 0x04, '4' => 0x05, '5' => 0x06,
        '6' => 0x07, '7' => 0x08, '8' => 0x09, '9' => 0x0A, '0' => 0x0B,
        'q' => 0x10, 'w' => 0x11, 'e' => 0x12, 'r' => 0x13, 't' => 0x14,
        'y' => 0x15, 'u' => 0x16, 'i' => 0x17, 'o' => 0x18, 'p' => 0x19,
        'a' => 0x1E, 's' => 0x1F, 'd' => 0x20, 'f' => 0x21, 'g' => 0x22,
        'h' => 0x23, 'j' => 0x24, 'k' => 0x25, 'l' => 0x26,
        'z' => 0x2C, 'x' => 0x2D, 'c' => 0x2E, 'v' => 0x2F, 'b' => 0x30,
        'n' => 0x31, 'm' => 0x32,
        ' ' => 0x39,
        _ => return None,
    };
    Some((code, false))
}

/// Named keys, by the id `ui/rdp_view.slint` sends.
fn special_key(id: i32) -> Option<(u8, bool)> {
    Some(match id {
        1 => (0x1C, false),  // Enter
        2 => (0x0E, false),  // Backspace
        3 => (0x0F, false),  // Tab
        4 => (0x01, false),  // Escape
        5 => (0x53, true),   // Delete
        6 => (0x52, true),   // Insert
        7 => (0x47, true),   // Home
        8 => (0x4F, true),   // End
        9 => (0x49, true),   // PageUp
        10 => (0x51, true),  // PageDown
        11 => (0x4B, true),  // Left
        12 => (0x48, true),  // Up
        13 => (0x4D, true),  // Right
        14 => (0x50, true),  // Down
        15 => (0x39, false), // Space
        16..=25 => (0x3B + (id as u8 - 16), false), // F1..F10
        26 => (0x57, false), // F11
        27 => (0x58, false), // F12
        _ => return None,
    })
}

/// Show the card for a freshly opened tab and start its session. The tab itself
/// (layout, strip entry) is created by `on_connect_session`.
pub(super) fn open(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str, session: &Session) {
    let (target, account) = crate::rdp::labels(session);
    lock(host)
        .sessions
        .insert(tab_id.to_string(), session.clone());
    push_row(
        win,
        RdpTabState {
            id: tab_id.into(),
            target: target.into(),
            account: account.into(),
            client: String::new().into(),
            status: t("正在连接…", "Connecting…").into(),
            detail: String::new().into(),
            state: STATE_RUNNING,
            screen: slint::Image::default(),
            live: false,
            remote_width: 0,
            remote_height: 0,
            desk_x: 0,
            desk_y: 0,
            desk_width: 0,
            desk_height: 0,
            // Until the far side says otherwise, the tab shows its own arrow:
            // a desktop with no cursor at all is unusable, and the first
            // pointer update arrives long after the first frame (#625).
            pointer_kind: POINTER_SYSTEM,
            pointer_image: slint::Image::default(),
            pointer_w: 0,
            pointer_h: 0,
            capture_keys: session.rdp_capture_keys,
            pointer_hot_x: 0,
            pointer_hot_y: 0,
            note: String::new().into(),
        },
    );
    // A session that cannot even be described is rejected here rather than one
    // turn later: the card is already on screen, and "connecting" would be a
    // lie about a session that was never going to start. Only the connect
    // itself waits — the desktop size comes from the tab's layout.
    if let Err(message) = live_config(tab_id, session, None) {
        fail(win, tab_id, message);
        return;
    }
    // The session is opened at the size of the tab, and the tab only has one
    // after it has been laid out — so the connect waits a turn. Until then the
    // card says "connecting", which is what the tab is doing anyway.
    let weak = win.as_weak();
    let deferred_host = host.clone();
    let deferred_tab = tab_id.to_string();
    slint::Timer::single_shot(std::time::Duration::from_millis(40), move || {
        if let Some(win) = weak.upgrade() {
            start(&win, &deferred_host, &deferred_tab);
        }
    });
}

/// Start (or restart) the session for a tab that already exists.
pub(super) fn start(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let Some(session) = lock(host).sessions.get(tab_id).cloned() else {
        return;
    };
    // One desktop per tab: reconnecting replaces the previous session instead of
    // stacking two of them on the same server (#511).
    stop(host, tab_id);
    update_row(win, tab_id, |row| {
        row.state = STATE_RUNNING;
        row.live = false;
        row.screen = slint::Image::default();
        forget_desktop(row);
        forget_pointer(row);
        row.status = t("正在连接…", "Connecting…").into();
        row.detail = String::new().into();
    });
    set_tab_connected(win, tab_id, false);
    // The panel goes back to "connecting" with the session: the last run's
    // frame rate and throughput belong to a connection that no longer exists.
    note_status(host, tab_id, |status| {
        status.state = 0;
        status.fps = 0.0;
        status.resolution = String::new();
        status.net.clear();
        status.net_hist.clear();
    });

    // A session opened from a tab that has already been laid out starts at the
    // size of its pane, so the desktop is right on the first frame instead of
    // being renegotiated a moment later.
    let pane = lock(host).panes.get(tab_id).copied();
    let config = match live_config(tab_id, &session, pane) {
        Ok(config) => config,
        Err(message) => {
            fail(win, tab_id, message);
            return;
        }
    };
    // Drops on this tab's picture are copied here, and the far side reads the
    // same folder through RDPDR (`src/rdp_share.rs`).
    match config.share.as_deref() {
        Some(dir) => crate::rdp_share::register(tab_id, dir),
        None => crate::rdp_share::unregister(tab_id),
    }

    let generation = lock(host).next_generation();
    let frame = Arc::new(Mutex::new(Frame::default()));
    let weak = win.as_weak();
    let sink_host = host.clone();
    let sink_tab = tab_id.to_string();
    let sink_frame = frame.clone();
    // One publish at a time. The worker announces a frame as often as the far
    // side finishes a repaint, which during a drag or a scroll is far more
    // often than the window redraws; each announcement costs a full-frame copy
    // and a texture upload, and queueing them up turns a fast desktop into a
    // lagging one that is showing stale pictures. The pixels are read when the
    // publish runs, so a skipped announcement loses nothing: the next one
    // carries everything that changed in the meantime.
    let publish_in_flight = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let sink_in_flight = publish_in_flight.clone();
    let session_thread = rdp_live::connect(config, frame, move |event| {
        if matches!(event, rdp_live::Event::Frame) && !claim_publish(&sink_in_flight) {
            return;
        }
        let weak = weak.clone();
        let host = sink_host.clone();
        let tab_id = sink_tab.clone();
        let frame = sink_frame.clone();
        // Held until the closure is done — including the paths that give up
        // because the window or the tab is gone — so a dropped publish can
        // never leave the slot taken and freeze the picture.
        let claim = PublishClaim::of(&event, &sink_in_flight);
        let _ = slint::invoke_from_event_loop(move || {
            let _claim = claim;
            let Some(win) = weak.upgrade() else { return };
            if !current_generation(&host, &tab_id, generation) {
                return;
            }
            match event {
                rdp_live::Event::Connected { width, height } => {
                    update_row(&win, &tab_id, |row| {
                        row.live = true;
                        row.remote_width = i32::from(width);
                        row.remote_height = i32::from(height);
                        forget_desktop(row);
                        row.state = STATE_RUNNING;
                        row.status = t("远程桌面运行中", "Remote desktop running").into();
                        row.detail = String::new().into();
                    });
                    set_tab_connected(&win, &tab_id, true);
                    note_status(&host, &tab_id, |status| {
                        status.state = 1;
                        status.resolution = format!("{width} × {height}");
                    });
                    // The pane is usually laid out after the session starts, so
                    // the size it reported was too late for the first connect:
                    // ask for it now, so the desktop is not letterboxed.
                    let pane = lock(&host).panes.get(&tab_id).copied();
                    if let Some((pane_width, pane_height)) = pane {
                        let current = (i32::from(width), i32::from(height));
                        if !is_close(current, (i32::from(pane_width), i32::from(pane_height))) {
                            send_input(
                                &host,
                                &tab_id,
                                Input::Resize {
                                    width: pane_width,
                                    height: pane_height,
                                },
                            );
                        }
                    }
                }
                rdp_live::Event::Frame => publish_frame(&win, &tab_id, &frame),
                // The far side changed the pointer: either a bitmap to draw at
                // the mouse position, or its own default arrow, or nothing at
                // all (#625).
                rdp_live::Event::Pointer(pointer) => {
                    update_row(&win, &tab_id, |row| apply_pointer(row, &pointer));
                }
                // The server adopted the size asked for, so the tab scales the
                // frame 1:1 from now on.
                rdp_live::Event::Resized { width, height } => {
                    update_row(&win, &tab_id, |row| {
                        row.remote_width = i32::from(width);
                        row.remote_height = i32::from(height);
                        forget_desktop(row);
                    });
                    note_status(&host, &tab_id, |status| {
                        status.resolution = format!("{width} × {height}");
                    });
                }
                rdp_live::Event::Exited => {
                    tracing::info!("rdp: tab {tab_id} ended by the server");
                    // The worker is done, so nothing will sample it again:
                    // dropping the session stops the panel from reporting a
                    // bandwidth that no longer exists.
                    lock(&host).live.remove(&tab_id);
                    note_status(&host, &tab_id, |status| {
                        status.state = 2;
                        status.fps = 0.0;
                    });
                    let mut ended = false;
                    update_row(&win, &tab_id, |row| ended = end_row(row));
                    if ended {
                        set_tab_connected(&win, &tab_id, false);
                    }
                }
                rdp_live::Event::Failed(message) => {
                    tracing::warn!("rdp: tab {tab_id} failed — {message}");
                    lock(&host).live.remove(&tab_id);
                    note_status(&host, &tab_id, |status| status.state = 2);
                    fail(&win, &tab_id, message);
                }
            }
        });
    });

    lock(host).live.insert(
        tab_id.to_string(),
        LiveSession {
            session: session_thread,
            generation,
        },
    );
    // The first sample only records the counters; rates start on the next tick.
    lock(host).samples.remove(tab_id);
}

/// Stop the session behind a tab, leaving the tab (and its card) in place.
fn stop(host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    // Dropping the `Live` closes the input channel; the session thread sees it
    // on its next poll and hangs up.
    let mut host = lock(host);
    host.live.remove(tab_id);
    host.samples.remove(tab_id);
    // The shared folder stays on disk (a file the far side left there is still
    // wanted after a reconnect) but the tab no longer points at it, so a drop
    // on a dead picture is refused instead of quietly filling the folder.
    crate::rdp_share::unregister(tab_id);
    // Dropping the clipboard bridge on the UI thread is what puts the pasteboard
    // back and clears any remote-file placeholder this session published.
    crate::rdp_clip::close(tab_id);
}

/// The counters at the previous tick, so a rate can be taken from the delta.
#[derive(Clone, Copy)]
struct Sample {
    at: std::time::Instant,
    bytes_in: u64,
    bytes_out: u64,
    frames: u64,
}

/// Feed the monitor panel from the live sessions, once per sampler tick.
///
/// Called from the window's own 1 Hz sampler rather than a timer of its own:
/// `slint::Timer` is a UI-thread handle and this host is shared with the
/// session threads, so the only thread-safe thing to keep here is plain
/// numbers.
pub(super) fn sample_sessions(host: &Arc<Mutex<RdpHost>>) {
    let running: Vec<(String, Arc<rdp_live::Meter>)> = {
        let host = lock(host);
        host.live
            .iter()
            .map(|(tab_id, session)| (tab_id.clone(), session.meter()))
            .collect()
    };
    for (tab_id, meter) in running {
        let at = std::time::Instant::now();
        let now = Sample {
            at,
            bytes_in: meter.bytes_in(),
            bytes_out: meter.bytes_out(),
            frames: meter.frames(),
        };
        // The first tick after a (re)connect has nothing to compare against.
        let Some(previous) = lock(host).samples.insert(tab_id.clone(), now) else {
            continue;
        };
        let seconds = at.duration_since(previous.at).as_secs_f32().max(0.001);
        let per_second = |total: u64, before: u64| total.saturating_sub(before) as f32 / seconds;
        let (rx, tx, fps) = (
            per_second(now.bytes_in, previous.bytes_in),
            per_second(now.bytes_out, previous.bytes_out),
            per_second(now.frames, previous.frames),
        );
        note_status(host, &tab_id, |status| {
            status.fps = fps;
            // One stream: the graph has a single series, on both directions.
            status.net = vec![(String::new(), rx as u64, tx as u64)];
            push_ring(&mut status.net_hist, rx + tx);
        });
    }
}

/// Edit one tab's entry in the store the monitor panel reads, if it exists.
fn note_status(host: &Arc<Mutex<RdpHost>>, tab_id: &str, write: impl FnOnce(&mut TabStatus)) {
    let statuses = lock(host).statuses.clone();
    let Some(statuses) = statuses else { return };
    let Ok(mut map) = statuses.lock() else { return };
    if let Some(status) = map.get_mut(tab_id) {
        write(status);
    }
}

fn current_generation(host: &Arc<Mutex<RdpHost>>, tab_id: &str, generation: u64) -> bool {
    lock(host)
        .live
        .get(tab_id)
        .is_some_and(|live| live.generation == generation)
        // A failed connect never registered a session; the error still belongs
        // to this tab, so let it through.
        || !lock(host).live.contains_key(tab_id)
}

/// Copy the current frame out of the shared buffer and hand it to the tab.
fn publish_frame(win: &AppWindow, tab_id: &str, frame: &Arc<Mutex<Frame>>) {
    let Ok(frame) = frame.lock() else { return };
    if frame.width == 0 || frame.height == 0 {
        return;
    }
    let (width, height) = (usize::from(frame.width), usize::from(frame.height));
    // The server may have padded the frame around the real desktop. What the
    // tab shows is the desktop, not the frame, so cut the padding off here:
    // otherwise the black comes back as a border inside the pane at every
    // window size, which is exactly what the stretch was meant to avoid.
    let desktop = desktop_in(width, height, &frame.pixels);
    let image = match desktop {
        Some(rect) => cut_out(&frame.pixels, width, rect),
        None => slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
            &frame.pixels,
            u32::from(frame.width),
            u32::from(frame.height),
        )),
    };
    let (frame_width, frame_height) = (frame.width, frame.height);
    drop(frame);
    // The desktop's size is what this very frame holds — not what the far side
    // announced. A resize the session sequence never acknowledged (a server that
    // answered a display-control request by resizing quietly, or one whose own
    // display changed) leaves the announced size behind the pixels, and the
    // pointer is mapped through that size: every click after such a change
    // landed where the picture was not (#647).
    let (shown_width, shown_height) = match desktop {
        Some((_, _, w, h)) => (w as i32, h as i32),
        None => (i32::from(frame_width), i32::from(frame_height)),
    };
    update_row(win, tab_id, |row| {
        if row.remote_width != shown_width || row.remote_height != shown_height {
            tracing::debug!(
                "rdp: tab {tab_id} shows a {shown_width}x{shown_height} desktop \
                 (frame {width}x{height}, free of padding: {})",
                desktop.is_none()
            );
            row.remote_width = shown_width;
            row.remote_height = shown_height;
        }
        row.screen = image.clone();
        row.live = true;
        // Zero when the frame was already all desktop, in which case the slint
        // side falls back to the frame's own size.
        row.desk_x = desktop.map_or(0, |(x, ..)| x as i32);
        row.desk_y = desktop.map_or(0, |(_, y, ..)| y as i32);
        row.desk_width = desktop.map_or(0, |(_, _, w, _)| w as i32);
        row.desk_height = desktop.map_or(0, |(_, _, _, h)| h as i32);
    });
}

/// Take the frame-publish slot, or report that a publish is already in flight.
///
/// A frame announcement is a request to *show the current buffer*, not a
/// picture of its own, so while one is queued the next ones are redundant: by
/// the time the queued publish runs, the buffer holds whatever the skipped
/// announcements would have shown, and later changes come with the one after.
pub(super) fn claim_publish(slot: &std::sync::atomic::AtomicBool) -> bool {
    use std::sync::atomic::Ordering;
    slot.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// Holds the frame-publish slot for as long as the publish is alive.
///
/// Released on every way out — including the paths that give up because the
/// window or the tab has gone — so a dropped publish cannot leave the slot
/// taken and freeze the picture.
struct PublishClaim(Option<Arc<std::sync::atomic::AtomicBool>>);

impl PublishClaim {
    /// Only a frame announcement takes the slot; every other event has nothing
    /// to give back.
    fn of(event: &rdp_live::Event, slot: &Arc<std::sync::atomic::AtomicBool>) -> Self {
        match event {
            rdp_live::Event::Frame => Self(Some(slot.clone())),
            _ => Self(None),
        }
    }
}

impl Drop for PublishClaim {
    fn drop(&mut self) {
        if let Some(slot) = &self.0 {
            slot.store(false, std::sync::atomic::Ordering::Release);
        }
    }
}

/// Forget where the desktop sat in the frame: a new session, or a frame of a
/// different shape, answers that question again.
fn forget_desktop(row: &mut RdpTabState) {
    row.desk_x = 0;
    row.desk_y = 0;
    row.desk_width = 0;
    row.desk_height = 0;
}

/// Drop whatever pointer the last session left on the tab: a new one starts out
/// showing the system arrow until it says otherwise, or the tab would come up
/// with a pointer the far side never sent.
fn forget_pointer(row: &mut RdpTabState) {
    row.pointer_kind = POINTER_SYSTEM;
    row.pointer_image = slint::Image::default();
    row.pointer_w = 0;
    row.pointer_h = 0;
    row.pointer_hot_x = 0;
    row.pointer_hot_y = 0;
}

/// Take the pointer the session just handed over.
///
/// The tab owns the pointer: it draws the far side's bitmap at the mouse
/// position, or shows the system arrow when the far side asks for it, or
/// nothing at all when the desktop hid it. Whatever was drawn before goes
/// first — a stale arrow left over from the previous shape is exactly the
/// "ghost cursor" a desktop cannot afford.
pub(super) fn apply_pointer(row: &mut RdpTabState, pointer: &rdp_live::Pointer) {
    let (kind, image, size, hotspot) = match pointer {
        rdp_live::Pointer::Hidden => (POINTER_HIDDEN, slint::Image::default(), (0, 0), (0, 0)),
        rdp_live::Pointer::System => (POINTER_SYSTEM, slint::Image::default(), (0, 0), (0, 0)),
        rdp_live::Pointer::Bitmap(bitmap) => {
            let hotspot = (i32::from(bitmap.hotspot_x), i32::from(bitmap.hotspot_y));
            let size = (i32::from(bitmap.width), i32::from(bitmap.height));
            (POINTER_BITMAP, pointer_image(bitmap), size, hotspot)
        }
    };
    row.pointer_kind = kind;
    row.pointer_image = image;
    row.pointer_w = size.0;
    row.pointer_h = size.1;
    row.pointer_hot_x = hotspot.0;
    row.pointer_hot_y = hotspot.1;
}

/// The far side's pointer as an image the tab can draw.
///
/// An empty or malformed bitmap becomes an empty image, which the view draws as
/// nothing — better than a cursor-sized smear of transparent pixels.
fn pointer_image(bitmap: &rdp_live::PointerBitmap) -> slint::Image {
    let (width, height) = (usize::from(bitmap.width), usize::from(bitmap.height));
    if width == 0 || height == 0 || bitmap.pixels.len() < width * height * 4 {
        return slint::Image::default();
    }
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
        u32::try_from(width).unwrap_or(0),
        u32::try_from(height).unwrap_or(0),
    );
    let stride = width * 4;
    for (y, row) in buffer.make_mut_slice().chunks_mut(width).enumerate() {
        let from = y * stride;
        for (x, pixel) in row.iter_mut().enumerate() {
            let at = from + x * 4;
            *pixel = slint::Rgba8Pixel {
                r: bitmap.pixels[at],
                g: bitmap.pixels[at + 1],
                b: bitmap.pixels[at + 2],
                a: bitmap.pixels[at + 3],
            };
        }
    }
    slint::Image::from_rgba8(buffer)
}

/// The desktop inside a frame, in frame pixels, as `(x, y, width, height)`.
///
/// A server that cannot give its session the size that was asked for keeps its
/// own and centres it in the frame it did hand out, filling the rest with black
/// — xrdp does this whenever its X screen is fixed at the size it started with.
/// `None` when the frame is already all desktop, which is the ordinary case and
/// costs one row of probes to find out.
fn desktop_in(width: usize, height: usize, pixels: &[u8]) -> Option<(usize, usize, usize, usize)> {
    // Below this share of the frame the dark area is more likely a dark picture
    // than padding, and zooming into it would be worse than the bars.
    const KEEP: f64 = 0.25;
    if width < 8 || height < 8 || pixels.len() < width * height * 4 {
        return None;
    }
    // JPEG-free RGBA from the decoder, so a black pixel is exactly black; the
    // slack is for a desktop that ends on a very dark pixel of its own.
    let lit = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        pixels[at] > 8 || pixels[at + 1] > 8 || pixels[at + 2] > 8
    };
    let row_lit = |y: usize| (0..width).step_by(2).any(|x| lit(x, y));
    let column_lit = |x: usize, top: usize, bottom: usize| {
        (top..=bottom).step_by(2).any(|y| lit(x, y))
    };

    let mut top = 0;
    while top < height && !row_lit(top) {
        top += 1;
    }
    // Nothing lit anywhere: a black picture, not padding around one.
    if top == height {
        return None;
    }
    let mut bottom = height - 1;
    while bottom > top && !row_lit(bottom) {
        bottom -= 1;
    }
    let mut left = 0;
    while left < width && !column_lit(left, top, bottom) {
        left += 1;
    }
    if left == width {
        return None;
    }
    let mut right = width - 1;
    while right > left && !column_lit(right, top, bottom) {
        right -= 1;
    }

    let (found_width, found_height) = (right - left + 1, bottom - top + 1);
    // The whole frame, give or take the odd dark pixel on an edge.
    if left <= 1 && top <= 1 && found_width + 2 >= width && found_height + 2 >= height {
        return None;
    }
    if (found_width as f64) < width as f64 * KEEP || (found_height as f64) < height as f64 * KEEP {
        return None;
    }
    // Padding is what is left over when the desktop is centred, so it evens out
    // on both sides. A dark picture with a lit corner — a terminal on a black
    // background, which is most of them — is not centred, and cutting into that
    // would zoom a corner of it up to the whole pane.
    //
    // The tolerance has to be tight: 5% of a tall frame is 79px, which let a
    // frame with 54 black rows along the top only pass as "centred" — cutting
    // them off shifted every pointer coordinate by those 54 rows.
    let slack = |side: usize| (side / 50).max(4);
    if left.abs_diff(width - 1 - right) > slack(width)
        || top.abs_diff(height - 1 - bottom) > slack(height)
    {
        return None;
    }
    Some((left, top, found_width, found_height))
}

/// One rectangle of a frame as an image the tab can stretch to its own size.
fn cut_out(pixels: &[u8], frame_width: usize, (x, y, width, height): (usize, usize, usize, usize)) -> slint::Image {
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
        u32::try_from(width).unwrap_or(1),
        u32::try_from(height).unwrap_or(1),
    );
    let out = buffer.make_mut_bytes();
    let (from_stride, row_bytes) = (frame_width * 4, width * 4);
    for line in 0..height {
        let start = (y + line) * from_stride + x * 4;
        out[line * row_bytes..(line + 1) * row_bytes]
            .copy_from_slice(&pixels[start..start + row_bytes]);
    }
    slint::Image::from_rgba8(buffer)
}

/// Hang the session up but keep the tab, so it can reconnect with one click.
pub(super) fn disconnect(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let running = lock(host).live.remove(tab_id).is_some();
    lock(host).samples.remove(tab_id);
    if running {
        note_status(host, tab_id, |status| {
            status.state = 2;
            status.fps = 0.0;
        });
        update_row(win, tab_id, |row| {
            row.state = STATE_EXITED;
            row.live = false;
            row.screen = slint::Image::default();
            forget_desktop(row);
            row.status = t("远程桌面已断开", "Remote desktop disconnected").into();
            row.detail = t("已手动断开", "Disconnected from the tab").into();
        });
    }
    set_tab_connected(win, tab_id, false);
}

/// Tab closed: forget the session and hang up.
pub(super) fn forget(host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    stop(host, tab_id);
    let mut host = lock(host);
    host.sessions.remove(tab_id);
    host.live.remove(tab_id);
    host.panes.remove(tab_id);
}

/// Window closing: hang every session up now instead of waiting for the last
/// callback to be dropped with the window.
pub(super) fn shutdown(host: &Arc<Mutex<RdpHost>>) {
    let mut host = lock(host);
    host.live.clear();
    host.sessions.clear();
    host.panes.clear();
    host.samples.clear();
}

fn fail(win: &AppWindow, tab_id: &str, message: String) {
    update_row(win, tab_id, |row| {
        row.state = STATE_FAILED;
        row.live = false;
        row.screen = slint::Image::default();
        row.status = t("无法连接远程桌面", "Could not connect to the remote desktop").into();
        row.detail = message.clone().into();
    });
    set_tab_connected(win, tab_id, false);
}

/// Show a session the far side ended, and say whether the row was still there
/// to be ended.
///
/// Anything but a running card is left alone: a session the user disconnected
/// already says so, and the worker's last word — which can arrive in the same
/// instant as the click — must not rewrite it. Returns `false` when nothing was
/// changed, so the caller knows not to touch the strip either.
pub(super) fn end_row(row: &mut RdpTabState) -> bool {
    if row.state != STATE_RUNNING {
        return false;
    }
    row.state = STATE_EXITED;
    row.live = false;
    row.screen = slint::Image::default();
    forget_desktop(row);
    row.status = t("远程桌面已结束", "Remote desktop ended").into();
    row.detail = t("服务端结束了会话", "The server ended the session").into();
    true
}

/// The session settings the in-app client needs.
fn live_config(
    tab_id: &str,
    session: &Session,
    pane: Option<(u16, u16)>,
) -> Result<rdp_live::Config, String> {
    let host = session.host.trim();
    if host.is_empty() {
        return Err(t("主机地址为空", "host is empty").to_string());
    }
    let (user, implied_domain) = crate::rdp::split_user_domain(session.user.trim());
    let domain = if session.rdp_domain.trim().is_empty() {
        implied_domain
    } else {
        session.rdp_domain.trim().to_string()
    };
    let port = if session.port == 0 {
        crate::rdp::RDP_DEFAULT_PORT
    } else {
        session.port
    };
    Ok(rdp_live::Config {
        host: host.to_string(),
        port,
        // The folder the far side sees as a disk. One per host, so a session
        // to another machine never shows the files of this one; `None` when it
        // cannot be created, and the session then simply has no extra drive.
        share: crate::rdp_share::dir_for(host, port),
        // The clipboard channel. It is also the only way a file can leave the
        // remote window: the remote's file drag publishes the list on the
        // clipboard, and the platform backend turns it into local URLs whose
        // bytes Finder pulls on demand (`src/rdp_clip.rs`).
        clipboard: crate::rdp_clip::open(tab_id),
        user,
        domain,
        password: session.password.as_str().to_string(),
        width: pane
            .map_or(session.rdp_width, |(width, _)| width)
            .max(crate::rdp::MIN_DESKTOP_SIDE),
        height: pane
            .map_or(session.rdp_height, |(_, height)| height)
            .max(crate::rdp::MIN_DESKTOP_SIDE),
    })
}

/// Card rows live in `AppWindow.rdp-tabs`; drawn by `ui/rdp_view.slint`.
fn push_row(win: &AppWindow, row: RdpTabState) {
    let model = win.get_rdp_tabs();
    if let Some(model) = model.as_any().downcast_ref::<VecModel<RdpTabState>>() {
        model.push(row);
    }
}

/// Tab closed: the card goes away with it.
pub(super) fn remove_row(win: &AppWindow, tab_id: &str) {
    let model = win.get_rdp_tabs();
    let Some(model) = model.as_any().downcast_ref::<VecModel<RdpTabState>>() else {
        return;
    };
    for i in 0..model.row_count() {
        if model
            .row_data(i)
            .is_some_and(|row| row.id.as_str() == tab_id)
        {
            model.remove(i);
            return;
        }
    }
}

/// The desktop size the tab is currently showing, if any frame has arrived.
fn remote_size(win: &AppWindow, tab_id: &str) -> Option<(i32, i32)> {
    let model = win.get_rdp_tabs();
    let model = model.as_any().downcast_ref::<VecModel<RdpTabState>>()?;
    for i in 0..model.row_count() {
        let row = model.row_data(i)?;
        if row.id.as_str() == tab_id {
            return (row.remote_width > 0 && row.remote_height > 0)
                .then_some((row.remote_width, row.remote_height));
        }
    }
    None
}

/// Everything the click mapping is built from, for the log: the size the tab
/// believes the desktop has, and the part of the frame it was cut out of.
fn geometry(win: &AppWindow, tab_id: &str) -> Option<(i32, i32, i32, i32, i32, i32)> {
    let model = win.get_rdp_tabs();
    let model = model.as_any().downcast_ref::<VecModel<RdpTabState>>()?;
    for i in 0..model.row_count() {
        let row = model.row_data(i)?;
        if row.id.as_str() == tab_id {
            return Some((
                row.remote_width,
                row.remote_height,
                row.desk_x,
                row.desk_y,
                row.desk_width,
                row.desk_height,
            ));
        }
    }
    None
}

/// Say one line over the desktop for a few seconds.
///
/// Used by the drop handler: a file dropped on the picture is copied into the
/// shared folder, and the far side — not this window — is where it shows up,
/// so without a line here the drop looks like it did nothing.
pub(super) fn note_over_desktop(win: &AppWindow, tab_id: &str, message: String) {
    update_row(win, tab_id, |row| row.note = message.as_str().into());
    let weak = win.as_weak();
    let tab = tab_id.to_owned();
    slint::Timer::single_shot(std::time::Duration::from_secs(4), move || {
        let Some(win) = weak.upgrade() else {
            return;
        };
        // Only clear the line this call put there: a later drop may have
        // replaced it in the meantime, and that one has its own timer.
        update_row(&win, &tab, |row| {
            if row.note.as_str() == message {
                row.note = String::new().into();
            }
        });
    });
}

fn update_row(win: &AppWindow, tab_id: &str, mut mutate: impl FnMut(&mut RdpTabState)) {
    let model = win.get_rdp_tabs();
    let Some(model) = model.as_any().downcast_ref::<VecModel<RdpTabState>>() else {
        return;
    };
    for i in 0..model.row_count() {
        let Some(mut row) = model.row_data(i) else {
            continue;
        };
        if row.id.as_str() == tab_id {
            mutate(&mut row);
            model.set_row_data(i, row);
            return;
        }
    }
}

/// Flip the tab's status dot. The strip renders per-pane snapshots, so both the
/// window model and every pane's copy have to be updated (as session events do).
fn set_tab_connected(win: &AppWindow, tab_id: &str, connected: bool) {
    let apply = |model: &VecModel<TabInfo>| {
        for i in 0..model.row_count() {
            if let Some(mut row) = model.row_data(i) {
                if row.id.as_str() == tab_id {
                    if row.connected != connected {
                        row.connected = connected;
                        model.set_row_data(i, row);
                    }
                    return;
                }
            }
        }
    };
    if let Some(model) = win
        .get_tabs()
        .as_any()
        .downcast_ref::<VecModel<TabInfo>>()
    {
        apply(model);
    }
    if let Some(panes) = win
        .get_panes()
        .as_any()
        .downcast_ref::<VecModel<PaneInfo>>()
    {
        for i in 0..panes.row_count() {
            let Some(pane) = panes.row_data(i) else {
                continue;
            };
            if let Some(tabs) = pane.tabs.as_any().downcast_ref::<VecModel<TabInfo>>() {
                apply(tabs);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{desktop_in, is_close, pane_size, Scroll, NOTCH};

    /// A wheel mouse sends one whole notch per event: it must come out as one,
    /// not as sixty.
    #[test]
    fn a_wheel_notch_is_one_notch() {
        let mut scroll = Scroll::default();
        assert_eq!(scroll.take(0.0, NOTCH), (0, -1), "a notch down is -1");
        assert_eq!(scroll.take(0.0, -NOTCH), (0, 1), "a notch up is +1");
        // Two notches in one event (fast flick of a wheel) stay two.
        assert_eq!(scroll.take(0.0, 2.0 * NOTCH), (0, -2));
    }

    /// A trackpad sends fractions of a notch; dropping them made slow scrolling
    /// jump, and sending every event as a notch made it fly.
    #[test]
    fn a_trackpad_scroll_is_added_up() {
        let mut scroll = Scroll::default();
        // 10px events: nothing is sent until a whole notch has accumulated.
        for _ in 0..5 {
            assert_eq!(scroll.take(0.0, 10.0), (0, 0));
        }
        assert_eq!(scroll.take(0.0, 10.0), (0, -1), "60px makes one notch");
        // The remainder carries over instead of being rounded away.
        assert_eq!(scroll.take(0.0, 10.0), (0, 0));
        assert_eq!(scroll.take(0.0, 50.0), (0, -1));
    }

    /// The pane is measured in points, the desktop in pixels: on a hidpi screen
    /// the same pane has to ask for twice the resolution, or the frame is
    /// upscaled and every glyph is soft.
    #[test]
    fn a_pane_on_a_hidpi_screen_asks_for_physical_pixels() {
        assert_eq!(pane_size(1200, 800, 2.0), (2400, 1600));
        assert_eq!(pane_size(1200, 800, 1.0), (1200, 800));
    }

    /// A pane that has barely been laid out is not a desktop the protocol would
    /// accept, so the minimum is asked for instead.
    #[test]
    fn a_tiny_pane_asks_for_the_smallest_desktop() {
        assert_eq!(pane_size(10, 3, 1.0), (200, 200));
        assert_eq!(pane_size(0, 0, 1.0), (200, 200));
    }

    /// The desktop's own size moves the chrome around it by a few pixels;
    /// resizing for that would repaint the desktop in a loop.
    #[test]
    fn a_small_drift_is_not_worth_a_resize() {
        assert!(is_close((1280, 800), (1290, 808)));
        assert!(!is_close((1280, 800), (1300, 800)));
        assert!(!is_close((1280, 800), (1280, 830)));
    }

    /// Horizontal two-finger scrolling is a different RDP flag, so it must not
    /// be folded into the vertical total.
    #[test]
    fn horizontal_scrolling_keeps_its_own_total() {
        let mut scroll = Scroll::default();
        assert_eq!(scroll.take(NOTCH, 0.0), (-1, 0), "fingers right scroll left");
        assert_eq!(scroll.take(0.0, NOTCH), (0, -1), "the two axes are separate");
    }

    /// A frame painted to its edge is the desktop: nothing to cut off.
    #[test]
    fn a_frame_painted_to_its_edge_is_all_desktop() {
        let (width, height) = (64, 48);
        let pixels = vec![0x40u8; width * height * 4];
        assert_eq!(desktop_in(width, height, &pixels), None);
    }

    /// xrdp hands out the frame it was asked for but keeps its own X screen and
    /// centres it, padding the rest with black. That padding is what showed up
    /// as a black border inside the tab, so it is cut off here.
    #[test]
    fn the_desktop_is_cut_out_of_the_padding_around_it() {
        let (width, height) = (120, 90);
        let (left, top, right, bottom) = (15, 10, 104, 79);
        let mut pixels = vec![0u8; width * height * 4];
        for y in top..=bottom {
            for x in left..=right {
                let at = (y * width + x) * 4;
                pixels[at..at + 4].copy_from_slice(&[0x20, 0x30, 0x40, 0xff]);
            }
        }
        assert_eq!(
            desktop_in(width, height, &pixels),
            Some((left, top, right - left + 1, bottom - top + 1))
        );
    }

    /// A dark picture is not padding: cutting a 20x20 patch out of a 200x200
    /// black screen would zoom it up to something unrecognisable.
    #[test]
    fn a_mostly_dark_frame_is_left_alone() {
        let (width, height) = (200, 200);
        let mut pixels = vec![0u8; width * height * 4];
        for y in 90..110 {
            for x in 90..110 {
                let at = (y * width + x) * 4;
                pixels[at..at + 4].copy_from_slice(&[0x10, 0x10, 0x10, 0xff]);
            }
        }
        assert_eq!(desktop_in(width, height, &pixels), None);
    }

    /// A terminal on a black background lights up the top-left corner and most
    /// of the width. It is big enough to pass the share test, but it is not
    /// centred, so it is not padding and must not be cut out of.
    #[test]
    fn a_dark_picture_off_to_one_side_is_not_padding() {
        let (width, height) = (200, 200);
        let mut pixels = vec![0u8; width * height * 4];
        for y in 10..60 {
            for x in 4..190 {
                let at = (y * width + x) * 4;
                pixels[at..at + 4].copy_from_slice(&[0x60, 0x60, 0x60, 0xff]);
            }
        }
        assert_eq!(desktop_in(width, height, &pixels), None);
    }

    /// A black band along one edge is not centring. Seen for real: a frame with
    /// 54 black rows on top passed the old 5% symmetry test and got cut, which
    /// then shifted every pointer coordinate by those 54 rows.
    #[test]
    fn a_band_along_one_edge_is_not_padding() {
        let (width, height) = (400, 800);
        let mut pixels = vec![0x70u8; width * height * 4];
        for y in 0..28 {
            for x in 0..width {
                let at = (y * width + x) * 4;
                pixels[at..at + 4].copy_from_slice(&[0, 0, 0, 0xff]);
            }
        }
        assert_eq!(desktop_in(width, height, &pixels), None);
    }
}
