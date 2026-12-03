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
