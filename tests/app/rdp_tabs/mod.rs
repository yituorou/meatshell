//! RDP tabs (#558): the tab <-> card bookkeeping that `on_connect_session`
//! relies on.
//!
//! Ssh-style sessions have a terminal state to hang assertions on; an RDP tab
//! has a row in `AppWindow.rdp-tabs` and a status dot on its strip entry. Both
//! are driven from `rdp_tabs`, so they are exercised here without starting a
//! real remote desktop: a session with an empty host is rejected before any
//! process is spawned, which is exactly the "client could not start" path.
use super::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};

struct Backend(Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>);

impl slint::platform::Platform for Backend {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.0.borrow_mut().push(window.clone());
        Ok(window)
    }
}

/// A window with just the two models an RDP tab touches.
fn window() -> AppWindow {
    let windows = Rc::new(RefCell::new(Vec::new()));
    let _ = slint::platform::set_platform(Box::new(Backend(windows.clone())));
    let ui = AppWindow::new().unwrap();
    let tabs: Rc<VecModel<TabInfo>> = Rc::new(VecModel::default());
    tabs.push(TabInfo {
        id: "welcome".into(),
        title: "New tab".into(),
        title_len: 7,
        kind: "welcome".into(),
        connected: false,
        local: false,
    });
    ui.set_tabs(ModelRc::from(tabs));
    let cards: Rc<VecModel<RdpTabState>> = Rc::new(VecModel::default());
    ui.set_rdp_tabs(ModelRc::from(cards));
    ui
}

fn cards(ui: &AppWindow) -> Vec<RdpTabState> {
    ui.get_rdp_tabs()
        .as_any()
        .downcast_ref::<VecModel<RdpTabState>>()
        .unwrap()
        .iter()
        .collect()
}

fn tabs(ui: &AppWindow) -> Vec<TabInfo> {
    ui.get_tabs()
        .as_any()
        .downcast_ref::<VecModel<TabInfo>>()
        .unwrap()
        .iter()
        .collect()
}

fn add_tab(ui: &AppWindow, id: &str) {
    let model = ui.get_tabs();
    let tabs = model.as_any().downcast_ref::<VecModel<TabInfo>>().unwrap();
    tabs.push(TabInfo {
        id: id.into(),
        title: "Windows box".into(),
        title_len: 11,
        kind: "rdp".into(),
        connected: true,
        local: false,
    });
}

fn session(host: &str) -> Session {
    let mut session = Session::new_empty();
    session.kind = SessionKind::Rdp;
    session.name = "Windows box".into();
    session.host = host.into();
    session.port = 3389;
    session
}

/// No client could be started: the card says so, the strip dot goes amber, and
/// nothing pretends a desktop is running.
#[test]
fn a_session_that_cannot_start_lands_in_a_failed_card() {
    let ui = window();
    add_tab(&ui, "rdp-1");
    let host = Arc::new(Mutex::new(RdpHost::default()));

    // An empty host is rejected before any process exists.
    rdp_tabs::open(&ui, &host, "rdp-1", &session(""));

    let cards = cards(&ui);
    assert_eq!(cards.len(), 1, "one card per RDP tab");
    assert_eq!(cards[0].id.as_str(), "rdp-1");
    assert_eq!(cards[0].state, rdp_tabs::STATE_FAILED);
    assert!(
        !cards[0].detail.is_empty(),
        "the card must carry a reason, got {:?}",
        cards[0].status
    );
    // The card still knows what it was pointed at.
    assert_eq!(cards[0].target.as_str(), ":3389");
    assert!(!tabs(&ui)[1].connected, "the strip dot must go amber");
}

/// Closing the tab drops both the card and the remembered session, so a later
/// "reconnect" cannot resurrect it.
#[test]
fn forgetting_a_tab_removes_its_card_and_its_session() {
    let ui = window();
    add_tab(&ui, "rdp-2");
    let host = Arc::new(Mutex::new(RdpHost::default()));
    rdp_tabs::open(&ui, &host, "rdp-2", &session(""));

    rdp_tabs::forget(&host, "rdp-2");
    rdp_tabs::remove_row(&ui, "rdp-2");

    assert!(cards(&ui).is_empty(), "the card must not outlive its tab");
    // Reconnecting a forgotten tab is a no-op rather than a panic or a new row.
    rdp_tabs::start(&ui, &host, "rdp-2");
    assert!(cards(&ui).is_empty());
}

/// "Disconnect" on a tab whose client never started must not invent an error
/// state change — and must leave the dot amber.
#[test]
fn disconnecting_an_absent_client_is_harmless() {
    let ui = window();
    add_tab(&ui, "rdp-3");
    let host = Arc::new(Mutex::new(RdpHost::default()));
    rdp_tabs::open(&ui, &host, "rdp-3", &session(""));

    rdp_tabs::disconnect(&ui, &host, "rdp-3");
    let cards = cards(&ui);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].state, rdp_tabs::STATE_FAILED);
    assert!(!tabs(&ui)[1].connected);
}

/// A remote desktop carries no CPU, memory or disk figures — there is nothing
/// on the far side to ask, no agent to run — so the monitor panel has to report
/// the session itself. Four zeros dressed up as measurements are worse than no
/// panel at all.
#[test]
fn an_rdp_tab_reports_the_session_instead_of_empty_system_figures() {
    let ui = window();
    let statuses: TabStatuses = Arc::new(Mutex::new(HashMap::new()));
    statuses.lock().unwrap().insert(
        "rdp-1".to_string(),
        TabStatus {
            host: "rdp 10.0.0.2:3389".to_string(),
            state: 1,
            is_rdp: true,
            resolution: "1374 × 1040".to_string(),
            fps: 58.4,
            // One stream, so the "interface" has no name.
            net: vec![(String::new(), 12_345, 678)],
            ..Default::default()
        },
    );
    let local: LocalSnap = Arc::new(Mutex::new(SystemSnapshot::default()));
    let hist: NetHist = Arc::new(Mutex::new(vec![0.0; NET_HISTORY_LEN]));
    ui.set_active_tab_id("rdp-1".into());
    sidebar::refresh_sidebar(&ui, &statuses, &local, &hist);

    assert!(ui.get_remote_session(), "the panel must switch to the session");
    assert_eq!(ui.get_session_resolution(), "1374 × 1040");
    assert_eq!(ui.get_session_fps(), "58 fps");
    assert_eq!(ui.get_net_top_down(), format_bytes_per_sec(12_345));
    assert_eq!(ui.get_net_top_up(), format_bytes_per_sec(678));
    assert!(
        !ui.get_net_top_label().is_empty(),
        "the top graph is the stream now, and has to say so"
    );
    // Nothing on the far side can be listed, and there is nothing to pick
    // between on one stream.
    assert_eq!(ui.get_disks().row_count(), 0);
    assert!(!ui.get_net_show_selector());
    assert!(!ui.get_proc_available());
    assert!(!ui.get_system_info_available());
}

/// Visiting a desktop must not leave the ordinary panel switched off: an SSH
/// tab still has CPU, memory and a disk list to show.
#[test]
fn leaving_the_desktop_restores_the_resource_panel() {
    let ui = window();
    let statuses: TabStatuses = Arc::new(Mutex::new(HashMap::new()));
    {
        let mut map = statuses.lock().unwrap();
        map.insert(
            "rdp-1".to_string(),
            TabStatus {
                host: "rdp 10.0.0.2:3389".to_string(),
                state: 1,
                is_rdp: true,
                resolution: "1374 × 1040".to_string(),
                ..Default::default()
            },
        );
        map.insert(
            "term-1".to_string(),
            TabStatus {
                host: "root@10.0.0.3".to_string(),
                state: 1,
                cpu: 0.25,
                mem_used_kib: 512,
                mem_total_kib: 1024,
                net: vec![("eth0".to_string(), 100, 200)],
                ..Default::default()
            },
        );
    }
    let local: LocalSnap = Arc::new(Mutex::new(SystemSnapshot::default()));
    let hist: NetHist = Arc::new(Mutex::new(vec![0.0; NET_HISTORY_LEN]));

    ui.set_active_tab_id("rdp-1".into());
    sidebar::refresh_sidebar(&ui, &statuses, &local, &hist);
    assert!(ui.get_remote_session());

    ui.set_active_tab_id("term-1".into());
    sidebar::refresh_sidebar(&ui, &statuses, &local, &hist);
    assert!(!ui.get_remote_session(), "the session panel is for desktops only");
    assert!(ui.get_net_top_label().is_empty());
    assert!(ui.get_net_show_selector(), "an SSH host does have interfaces");
    assert!((ui.get_cpu_percent() - 0.25).abs() < 1e-6);
    assert!((ui.get_mem_percent() - 0.5).abs() < 1e-6);
}

/// A card for a desktop that is up: running, live, with a picture and a
/// desktop geometry to paint it at.
fn running_card(ui: &AppWindow, id: &str) -> RdpTabState {
    add_tab(ui, id);
    let host = Arc::new(Mutex::new(RdpHost::default()));
    // An empty host fails at once, which is the cheapest way to get a row.
    rdp_tabs::open(ui, &host, id, &session(""));
    let mut row = cards(ui)[0].clone();
    row.state = rdp_tabs::STATE_RUNNING;
    row.live = true;
    row.status = "Remote desktop running".into();
    row.detail = String::new().into();
    row.remote_width = 1374;
    row.remote_height = 1040;
    row.desk_x = 138;
    row.desk_y = 121;
    row.desk_width = 1096;
    row.desk_height = 801;
    row.screen =
        slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(3, 2));
    row
}

/// The far side can end a session on its own — a logoff, or the desktop being
/// closed. Nothing breaks, so there is no error to report, but the tab must
/// stop claiming the desktop is running: it was showing a live session over a
/// connection that no longer exists.
#[test]
fn a_desktop_closed_by_the_server_stops_looking_live() {
    let ui = window();
    let mut row = running_card(&ui, "rdp-7");

    assert!(rdp_tabs::end_row(&mut row), "a running card has to be ended");

    assert_eq!(row.state, rdp_tabs::STATE_EXITED);
    assert!(
        !row.live,
        "a card that still says live paints a desktop that is gone: {:?}",
        row.status
    );
    assert!(
        row.screen.size().width == 0,
        "the last picture cannot outlive the session it came from"
    );
    assert_eq!(
        (row.desk_width, row.desk_height),
        (0, 0),
        "a stale desktop rectangle would keep mapping input onto a dead screen"
    );
    assert_ne!(row.status.as_str(), "Remote desktop running");
    assert!(
        !row.detail.is_empty(),
        "the card has to say why the session is over"
    );
}

/// The same event can arrive right after the user hit "disconnect", which has
/// already put its own words on the card. Whichever lands second must not
/// rewrite the other — the user's click is the more specific account.
#[test]
fn a_card_that_already_ended_is_left_alone() {
    let ui = window();
    let mut row = running_card(&ui, "rdp-8");
    row.state = rdp_tabs::STATE_EXITED;
    row.status = "Remote desktop disconnected".into();
    row.detail = "Disconnected from the tab".into();

    assert!(!rdp_tabs::end_row(&mut row), "nothing was left to end");

    assert_eq!(row.state, rdp_tabs::STATE_EXITED);
    assert_eq!(row.status.as_str(), "Remote desktop disconnected");
    assert_eq!(row.detail.as_str(), "Disconnected from the tab");
}

/// The tab owns the pointer: it draws the far side's bitmap at the mouse
/// position, shows the system arrow when the far side asks for the default
/// pointer, and draws nothing when the desktop hid it. Leaving the OS arrow on
/// top of a drawn pointer shows two cursors that drift apart once the desktop
/// is scaled; dropping the system arrow instead left a Windows desktop with no
/// pointer to move at all (#625).
#[test]
fn the_pointer_follows_what_the_far_side_asked_for() {
    let ui = window();
    let mut row = running_card(&ui, "rdp-9");
    assert_eq!(
        row.pointer_kind,
        rdp_tabs::POINTER_SYSTEM,
        "a fresh card shows the system arrow"
    );

    rdp_tabs::apply_pointer(
        &mut row,
        &crate::rdp_live::Pointer::Bitmap(crate::rdp_live::PointerBitmap {
            width: 2,
            height: 1,
            hotspot_x: 1,
            hotspot_y: 0,
            pixels: vec![0xff; 8],
        }),
    );
    assert_eq!(
        row.pointer_kind,
        rdp_tabs::POINTER_BITMAP,
        "a pointer bitmap did not become the tab's own pointer"
    );
    assert_eq!((row.pointer_w, row.pointer_h), (2, 1));
    assert_eq!(
        (row.pointer_hot_x, row.pointer_hot_y),
        (1, 0),
        "the hotspot is what anchors the arrow to the mouse"
    );
    assert!(
        row.pointer_image.size().width > 0,
        "the bitmap never became an image to draw"
    );

    rdp_tabs::apply_pointer(&mut row, &crate::rdp_live::Pointer::Hidden);
    assert_eq!(row.pointer_kind, rdp_tabs::POINTER_HIDDEN);
    assert_eq!(
        row.pointer_w, 0,
        "a hidden pointer left the previous bitmap on screen"
    );

    rdp_tabs::apply_pointer(&mut row, &crate::rdp_live::Pointer::System);
    assert_eq!(
        row.pointer_kind,
        rdp_tabs::POINTER_SYSTEM,
        "the default pointer the far side asked for was dropped, leaving no cursor"
    );
}

/// A burst of repaints announces more frames than the window can show, and each
/// announcement costs a full-frame copy plus a texture upload. Only one may be
/// in flight: the rest would queue up showing pictures that are already stale by
/// the time they reach the screen, which is exactly the lag that makes a fast
/// remote desktop feel slow.
#[test]
fn a_burst_of_frames_keeps_only_one_publish_in_flight() {
    let slot = std::sync::atomic::AtomicBool::new(false);
    assert!(
        rdp_tabs::claim_publish(&slot),
        "the first frame of a burst was not allowed to publish"
    );
    assert!(
        !rdp_tabs::claim_publish(&slot),
        "a second publish was queued behind the first"
    );
    assert!(
        !rdp_tabs::claim_publish(&slot),
        "the queue kept growing while a publish was still in flight"
    );

    // Publishing gave the slot back, so the next change can be shown.
    slot.store(false, std::sync::atomic::Ordering::Release);
    assert!(
        rdp_tabs::claim_publish(&slot),
        "the frame after a publish never went out"
    );
}

/// #673: IME commits arrive as one string (e.g. "你好"), not as key presses.
/// Every character becomes its own down/up text pair, in order, and the
/// release half of the same call sends nothing.
#[test]
fn an_ime_commit_sends_each_character_once_in_order() {
    let chars = |inputs: Vec<crate::rdp_live::Input>| -> Vec<(char, bool)> {
        inputs
            .iter()
            .map(|input| match input {
                crate::rdp_live::Input::Text { ch, down } => (*ch, *down),
                _ => panic!("expected a text input"),
            })
            .collect()
    };
    assert_eq!(
        chars(rdp_tabs::text_inputs("你好", true, 0)),
        vec![('你', true), ('你', false), ('好', true), ('好', false)]
    );
    assert!(rdp_tabs::text_inputs("你好", false, 0).is_empty());
    // A single key is unchanged: one text event per press / release.
    assert_eq!(chars(rdp_tabs::text_inputs("a", true, 0)), vec![('a', true)]);
    assert_eq!(chars(rdp_tabs::text_inputs("a", false, 0)), vec![('a', false)]);
}
