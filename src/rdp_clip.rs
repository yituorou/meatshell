//! Clipboard for the embedded session (MS-RDPECLIP).
//!
//! The embedded session had no clipboard channel at all, so nothing could be
//! copied between the two sides — and a remote file could not be pulled out
//! either. That last part is not a drag-and-drop feature of the protocol: RDP
//! has no cross-window drag channel. Every client that appears to drag a file
//! out of the remote window does it through the clipboard: the remote's drag
//! also puts the file list on the clipboard, the client turns that into local
//! file URLs, and the local drag carries those URLs while the bytes are fetched
//! on demand. So the channel comes first; the gesture can only exist on top.
//!
//! Two halves, on two threads:
//!
//! * [`Bridge`] lives on the UI thread, where the OS clipboard may be touched.
//!   It owns the platform backend's event loop ([`Bridge::poll`]) — on macOS
//!   `MacClipboard`, which publishes remote files as sparse local URLs that
//!   Finder fills in when it reads them, and offers local files to the remote
//!   with `FileGroupDescriptorW`.
//! * The session thread owns the `CLIPRDR` channel itself. Everything the
//!   backend wants to send arrives as a [`ClipboardMessage`] on the receiver the
//!   bridge hands over in [`Link`], and the session turns each one into the
//!   matching `CLIPRDR` PDU.
//!
//! macOS keeps pasteboard access, file-reader registration and the bridge's own
//! destruction on the main thread, which is where the UI lives, so the split
//! above is also what keeps the backend sound.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use ironrdp_cliprdr::backend::{ClipboardMessage, ClipboardMessageProxy, CliprdrBackendFactory};

/// The plumbing that travels from the UI thread to the session thread.
///
/// The backend is built per `CLIPRDR` channel, and building it on the UI thread
/// would hand the session thread an object whose platform half belongs to the
/// main thread, so only the factory travels: the session builds its own backend.
// The session thread reads both fields, but only on macOS/Linux — on Windows
// `open()` always returns `None`, so the fields are never read there.
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) struct Link {
    pub(crate) factory: Box<dyn CliprdrBackendFactory + Send>,
    pub(crate) messages: Receiver<ClipboardMessage>,
}

impl core::fmt::Debug for Link {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("clipboard::Link").finish_non_exhaustive()
    }
}

/// Routes messages the platform backend produces towards the session thread.
///
/// The proxy is called from the UI thread, the receiver is drained by the
/// session thread; the channel is the hand-off, so neither waits for the other.
/// The sender is held behind a lock because a reconnect needs a fresh pair and
/// the platform backend keeps the proxy it was built with.
#[derive(Debug)]
struct Proxy(Arc<Mutex<Sender<ClipboardMessage>>>);

impl ClipboardMessageProxy for Proxy {
    fn send_clipboard_message(&self, message: ClipboardMessage) {
        // A closed channel means the session is gone, and a clipboard event
        // with nobody to deliver it to is not an error.
        if let Ok(sender) = self.0.lock() {
            let _ = sender.send(message);
        }
    }
}

/// The UI-thread half: the platform clipboard, polled from the event loop.
pub(crate) struct Bridge {
    #[cfg(target_os = "macos")]
    mac: ironrdp_cliprdr_native::MacClipboard,
    #[cfg(target_os = "linux")]
    linux: ironrdp_cliprdr_native::LinuxClipboard,
    route: Arc<Mutex<Sender<ClipboardMessage>>>,
}

impl Bridge {
    /// Open the platform clipboard. Must run on the UI thread.
    pub(crate) fn new() -> Result<Self, String> {
        let (sender, _) = mpsc::channel();
        let route = Arc::new(Mutex::new(sender));
        let proxy = Proxy(route.clone());
        #[cfg(target_os = "macos")]
        let mac = ironrdp_cliprdr_native::MacClipboard::new(proxy)
            .map_err(|error| format!("clipboard: {error}"))?;
        #[cfg(target_os = "linux")]
        let linux = ironrdp_cliprdr_native::LinuxClipboard::new(proxy)
            .map_err(|error| format!("clipboard: {error}"))?;
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = proxy;
            return Err("the embedded clipboard is macOS/Linux only".to_string());
        }
        #[allow(unreachable_code)]
        Ok(Self {
            #[cfg(target_os = "macos")]
            mac,
            #[cfg(target_os = "linux")]
            linux,
            route,
        })
    }

    /// A factory plus a receiver, for one connection.
    ///
    /// Each connection gets its own channel: the receiver is owned by the
    /// session thread that drains it, and a reconnect must not inherit the old
    /// one, so the proxy's sender is swapped for the new pair.
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(unused_variables))]
    pub(crate) fn link(&self) -> Option<Link> {
        let (sender, messages) = mpsc::channel();
        match self.route.lock() {
            Ok(mut route) => *route = sender,
            Err(_) => return None,
        }
        #[cfg(target_os = "macos")]
        let factory = self.mac.backend_factory();
        #[cfg(target_os = "linux")]
        let factory = self.linux.backend_factory();
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let factory = return None;
        #[allow(unreachable_code)]
        Some(Link { factory, messages })
    }

    /// Handle whatever the clipboard and the remote asked for. UI thread only.
    ///
    /// Only the macOS backend is driven from here: `LinuxClipboard` runs its
    /// own clipboard thread and has nothing to poll.
    pub(crate) fn poll(&mut self) {
        #[cfg(target_os = "macos")]
        self.mac.poll();
    }

    /// Whether a short poll interval is worthwhile right now.
    pub(crate) fn needs_poll(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            return self.mac.needs_poll();
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
}

thread_local! {
    /// One bridge per tab, UI thread only: the platform clipboard objects must
    /// be created, polled and dropped here.
    static BRIDGES: std::cell::RefCell<std::collections::HashMap<String, Bridge>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    /// The poll loop. Started with the first bridge and left running: an empty
    /// map makes a tick nearly free, and a stopped timer would need restarting
    /// on every reconnect.
    static POLL: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
}

/// Open (or reuse) the clipboard for a tab and hand the session its end.
///
/// Called on the UI thread when a session starts. A reconnect gets a fresh
/// [`Link`] from the same bridge: the platform side is unchanged, only the
/// queue the new session drains is new.
pub(crate) fn open(tab_id: &str) -> Option<Link> {
    ensure_polling();
    BRIDGES.with(|all| {
        let mut all = all.borrow_mut();
        if !all.contains_key(tab_id) {
            match Bridge::new() {
                Ok(bridge) => {
                    all.insert(tab_id.to_string(), bridge);
                }
                Err(error) => {
                    tracing::info!("rdp: clipboard off for this session — {error}");
                    return None;
                }
            }
        }
        all.get(tab_id).and_then(Bridge::link)
    })
}

/// Release a tab's clipboard. Must run on the UI thread; dropping the bridge
/// here is what unregisters the platform clipboard and clears its placeholders.
pub(crate) fn close(tab_id: &str) {
    BRIDGES.with(|all| {
        all.borrow_mut().remove(tab_id);
    });
}

fn ensure_polling() {
    POLL.with(|slot| {
        if slot.borrow().is_some() {
            return;
        }
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(100),
            poll_all,
        );
        *slot.borrow_mut() = Some(timer);
    });
}

/// Give every live clipboard its slice of the event loop.
///
/// 100 ms is the slow end IronRDP's macOS backend asks for: a paste it is
/// waiting on (a Finder read of a remote file) is answered on the next tick,
/// which is below what a person notices.
fn poll_all() {
    BRIDGES.with(|all| {
        for bridge in all.borrow_mut().values_mut() {
            bridge.poll();
            if bridge.needs_poll() {
                // Nothing to change here: the next 100 ms tick is soon enough
                // for a paste, and a tighter loop would only burn the UI
                // thread while a large file streams.
            }
        }
    });
}
