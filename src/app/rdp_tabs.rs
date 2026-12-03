//! RDP sessions as tabs (#558).
//!
//! meatshell does not speak RDP itself: the account is still handed to the
//! system client (`mstsc` / FreeRDP), which keeps painting the desktop in its
//! own window. What used to be missing is the bookkeeping around it — the
//! session opened a window and left nothing behind, so it could not be found
//! again from the tab strip, its exit was invisible, and closing meatshell left
//! the desktop window behind.
//!
//! A tab now owns the client: it joins the pane layout like any other tab,
//! shows a card with the endpoint, the account, the client and the state, and
//! hangs the client up when it is closed. The desktop window itself stays a
//! native window of the system client — embedding those pixels would mean
//! re-parenting another application's window, which is a different (and far
//! riskier) change.

use super::*;

/// Card states, mirrored by `RdpTabState.state` in `ui/rdp_view.slint`.
pub(super) const STATE_RUNNING: i32 = 0;
pub(super) const STATE_EXITED: i32 = 1;
pub(super) const STATE_FAILED: i32 = 2;

/// How often the waiter thread asks whether the desktop window is gone.
/// A desktop session lives for minutes, so a quarter second of latency in the
/// card is invisible; polling (instead of `wait`) is what keeps `kill` usable
/// from the UI thread while the wait is outstanding.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

/// One RDP tab's client process. `generation` lets a late waiter notice that
/// the tab reconnected in the meantime and must not report the old exit.
struct Live {
    child: Arc<Mutex<std::process::Child>>,
    generation: u64,
}

/// RDP clients started by one window, keyed by tab id (UUIDs, so unique across
/// windows too).
///
/// `Arc<Mutex<…>>` rather than `Rc<RefCell<…>>`: the waiter threads (one per
/// live client) have to read the generation and drop the entry themselves, and
/// a Slint event-loop closure may not capture an `Rc`.
#[derive(Default)]
pub(super) struct RdpHost {
    live: HashMap<String, Live>,
    /// The saved session each tab was opened from, so "reconnect" does not have
    /// to look it up again (it may have been edited or deleted since).
    sessions: HashMap<String, Session>,
    generation: u64,
}

impl RdpHost {
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }
}

/// Lock the host, ignoring poisoning: a panicked waiter must not take the tab's
/// controls down with it.
fn lock(host: &Arc<Mutex<RdpHost>>) -> std::sync::MutexGuard<'_, RdpHost> {
    host.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Closing a window drops the host, which must not leave desktop windows
/// behind (nor the clients' zombies).
impl Drop for RdpHost {
    fn drop(&mut self) {
        for (_, live) in self.live.drain() {
            if let Ok(mut child) = live.child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// Register the card's callbacks. Called once per window.
pub(super) fn wire(window: &AppWindow, host: Arc<Mutex<RdpHost>>) {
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
}

/// Show the card for a freshly opened tab and start its client. The tab itself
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
            status: t("正在启动远程桌面…", "Starting the remote desktop…").into(),
            detail: String::new().into(),
            state: STATE_RUNNING,
        },
    );
    start(win, host, tab_id);
}

/// Start (or restart) the client for a tab that already exists.
pub(super) fn start(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let Some(session) = lock(host).sessions.get(tab_id).cloned() else {
        return;
    };
    // One desktop per tab: a second connect replaces the first instead of
    // stacking windows that fight over the same session (#511).
    stop_child(host, tab_id);
    update_row(win, tab_id, |row| {
        row.state = STATE_RUNNING;
        row.status = t("正在启动远程桌面…", "Starting the remote desktop…").into();
        row.detail = String::new().into();
    });
    set_tab_connected(win, tab_id, true);

    match crate::rdp::spawn(&session) {
        Ok(client) => {
            let (generation, client_name, target) = {
                let mut host = lock(host);
                let generation = host.next_generation();
                host.live.insert(
                    tab_id.to_string(),
                    Live {
                        child: Arc::new(Mutex::new(client.child)),
                        generation,
                    },
                );
                (generation, client.client, client.target)
            };
            update_row(win, tab_id, |row| {
                row.state = STATE_RUNNING;
                row.client = client_name.into();
                row.status = t("远程桌面运行中", "Remote desktop running").into();
                row.detail = String::new().into();
            });
            tracing::info!("rdp: started {target} for tab {tab_id} via {client_name}");
            watch_client(win.as_weak(), host.clone(), tab_id.to_string(), generation);
        }
        Err(error) => {
            tracing::warn!("rdp: {error}");
            update_row(win, tab_id, |row| {
                row.state = STATE_FAILED;
                row.status = t("无法启动远程桌面", "Could not start the remote desktop").into();
                row.detail = error.clone().into();
            });
            set_tab_connected(win, tab_id, false);
        }
    }
}

/// Hang the client up but keep the tab, so it can reconnect with one click.
pub(super) fn disconnect(win: &AppWindow, host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let running = lock(host).live.contains_key(tab_id);
    if running {
        stop_child(host, tab_id);
        update_row(win, tab_id, |row| {
            row.state = STATE_EXITED;
            row.status = t("远程桌面已断开", "Remote desktop disconnected").into();
            row.detail = t("已手动断开", "Disconnected from the tab").into();
        });
    }
    set_tab_connected(win, tab_id, false);
}

/// Tab closed: forget the session and hang the client up.
pub(super) fn forget(host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    stop_child(host, tab_id);
    let mut host = lock(host);
    host.sessions.remove(tab_id);
    host.live.remove(tab_id);
}

/// Window closing: hang every client up now instead of waiting for the last
/// callback to be dropped with the window.
pub(super) fn shutdown(host: &Arc<Mutex<RdpHost>>) {
    let live: Vec<Live> = lock(host).live.drain().map(|(_, live)| live).collect();
    for live in live {
        if let Ok(mut child) = live.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    lock(host).sessions.clear();
}

fn stop_child(host: &Arc<Mutex<RdpHost>>, tab_id: &str) {
    let live = lock(host).live.remove(tab_id);
    if let Some(live) = live {
        if let Ok(mut child) = live.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Wait for the client to exit, then report it on the card. Runs off the UI
/// thread; a full stderr pipe is already being drained by `rdp::spawn`.
fn watch_client(
    weak: slint::Weak<AppWindow>,
    host: Arc<Mutex<RdpHost>>,
    tab_id: String,
    generation: u64,
) {
    std::thread::spawn(move || {
        let status = loop {
            let polled = lock(&host)
                .live
                .get(&tab_id)
                .map(|live| Arc::clone(&live.child));
            let Some(child) = polled else {
                return; // disconnected or replaced; nothing left to watch
            };
            let exit = match child.lock() {
                Ok(mut child) => child.try_wait(),
                Err(_) => return,
            };
            match exit {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(POLL_INTERVAL),
                Err(error) => {
                    tracing::warn!("rdp: cannot poll the client for {tab_id}: {error}");
                    return;
                }
            }
        };
        let code = status.code();
        let clean = code == Some(0);
        let detail = match code {
            Some(code) => format!("{} {code}", t("退出码", "exit code")),
            None => t("进程被终止", "the process was terminated").to_string(),
        };
        let _ = slint::invoke_from_event_loop(move || {
            let Some(win) = weak.upgrade() else {
                return;
            };
            // A reconnect bumped the generation; that waiter owns the card now.
            {
                let mut host = lock(&host);
                let current = host.live.get(&tab_id).map(|live| live.generation);
                if current != Some(generation) {
                    return;
                }
                host.live.remove(&tab_id);
            }
            update_row(&win, &tab_id, |row| {
                row.state = if clean { STATE_EXITED } else { STATE_FAILED };
                row.status = if clean {
                    t("远程桌面已关闭", "Remote desktop closed").into()
                } else {
                    t("远程桌面异常退出", "The remote desktop exited unexpectedly").into()
                };
                row.detail = detail.clone().into();
            });
            set_tab_connected(&win, &tab_id, false);
        });
    });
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

fn update_row(win: &AppWindow, tab_id: &str, mutate: impl Fn(&mut RdpTabState)) {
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
