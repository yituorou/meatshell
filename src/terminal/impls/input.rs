use crate::terminal::TermBuffers;
use super::key_caps::KeyCaps;
#[cfg(any(target_os = "windows", test))]
use super::state::CtrlKeySide;

/// Normalize clipboard line endings to the single CR byte expected for Enter
/// by a terminal, including inside bracketed-paste payloads.
pub(crate) fn normalize_pasted_newlines(text: &str) -> String {
    text.replace("\r\n", "\r").replace('\n', "\r")
}

/// Encode a terminal mouse event for the PTY using the encoding the remote
/// application requested (X10 / SGR) — so btop, htop, mc and other mouse-aware
/// TUI apps get click/drag/wheel events (see #terminal-mouse).
///
/// `btn` follows the xterm conventions (see [`mouse_report_code`]):
///   0/1/2    = left / middle / right button press,
///   32/33/34 = motion with left / middle / right held (button + 32),
///   35       = motion with no button held (any-event mode only),
///   64/65    = wheel up / down.
/// `release` marks a button-release event (only meaningful for `btn` 0–2):
/// X10 cannot say which button was released and always reports `3`, SGR keeps
/// the button code and ends the report with a lowercase `m`.
///
/// Coordinates are 1-based grid cells clamped to the screen, matching how the
/// remote draws its UI. `cols`/`rows` are the *screen* dimensions (not the
/// visible viewport) so the report always points at the same cell the program
/// rendered.
pub(crate) fn encode_mouse_event(
    btn: u8,
    release: bool,
    col: i32,
    row: i32,
    cols: u16,
    rows: u16,
    encoding: vt100::MouseProtocolEncoding,
) -> Vec<u8> {
    let c = (col.clamp(0, cols.saturating_sub(1) as i32) as u16 + 1).clamp(1, 223);
    let r = (row.clamp(0, rows.saturating_sub(1) as i32) as u16 + 1).clamp(1, 223);
    match encoding {
        vt100::MouseProtocolEncoding::Sgr => {
            let final_byte = if release { b'm' } else { b'M' };
            format!("\x1b[<{btn};{c};{r}{}", final_byte as char).into_bytes()
        }
        _ => {
            let code = if release { 3 } else { btn as u16 };
            let cb = code + 32;
            vec![0x1b, b'[', b'M', cb as u8, (c + 32) as u8, (r + 32) as u8]
        }
    }
}

/// The xterm button code for one pointer event from the terminal view, or
/// `None` when the tracking mode the remote asked for does not report it.
///
/// `kind`: 0 = press, 1 = release, 2 = motion while a button is held.
/// `button`: 0 = left, 1 = middle, 2 = right.
///
/// Motion with a button held is `button + 32` — a left drag is `32`. `35` is
/// motion with *no* button and must never be sent for a drag: micro, Pi and
/// other TUIs read it as hover and drop the drag (#615). Motion is only
/// reported in button-event (`?1002`) and any-event (`?1003`) modes, and
/// X10 compatibility mode (`?9`) reports presses only.
pub(crate) fn mouse_report_code(
    kind: i32,
    button: i32,
    mode: vt100::MouseProtocolMode,
) -> Option<(u8, bool)> {
    use vt100::MouseProtocolMode as Mode;
    let button = button.clamp(0, 2) as u8;
    match (kind, mode) {
        (_, Mode::None) => None,
        (0, _) => Some((button, false)),
        (1, Mode::Press) => None,
        (1, _) => Some((button, true)),
        (2, Mode::ButtonMotion | Mode::AnyMotion) => Some((button + 32, false)),
        _ => None,
    }
}

/// Encode a command-bar submission and return the optional non-empty history
/// entry separately. An empty bar still represents an Enter key press (#307),
/// but must not add a blank command to persistent history.
pub(crate) fn encode_command_bar_input(command: &str) -> (Option<String>, Vec<u8>) {
    let command = command.trim_end().to_string();
    let mut bytes = command.clone().into_bytes();
    bytes.push(b'\n');
    let history = (!command.is_empty()).then_some(command);
    (history, bytes)
}

/// Same submission for one specific session, adapting to what the program on
/// the other end negotiated: when it turned on bracketed paste, the command
/// travels as a single paste payload followed by Enter. A multi-line command
/// then cannot be executed line by line halfway through, and the shell sees
/// the same thing it would see from a paste into the terminal. When the mode
/// is off, this is the plain form above.
pub(crate) fn encode_command_bar_input_for(
    command: &str,
    bracketed: bool,
) -> (Option<String>, Vec<u8>) {
    let trimmed = command.trim_end();
    if !bracketed || trimmed.is_empty() {
        return encode_command_bar_input(command);
    }
    let mut bytes = encode_pasted_text(trimmed, true);
    bytes.push(b'\r');
    (Some(trimmed.to_string()), bytes)
}

pub(crate) fn encode_pasted_text(text: &str, bracketed: bool) -> Vec<u8> {
    let normalized = normalize_pasted_newlines(text);
    if !bracketed {
        return normalized.into_bytes();
    }

    // Do not allow pasted content to forge the bracketed-paste terminator or
    // inject Ctrl+C while the remote application is accepting the payload.
    let filtered = normalized.replace(['\x1b', '\x03'], "");
    let mut bytes = Vec::with_capacity(filtered.len() + 12);
    bytes.extend_from_slice(b"\x1b[200~");
    bytes.extend_from_slice(filtered.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~");
    bytes
}

pub(crate) fn terminal_uses_bracketed_paste(bufs: &TermBuffers, tab_id: &str) -> bool {
    let buffer = bufs
        .lock()
        .ok()
        .and_then(|buffers| buffers.get(tab_id).cloned());
    buffer
        .and_then(|buffer| {
            buffer
                .lock()
                .ok()
                .map(|buffer| buffer.parser.screen().bracketed_paste())
        })
        .unwrap_or(false)
}

pub(crate) fn paste_requires_large_review(text: &str) -> bool {
    const COMPACT_CHAR_LIMIT: usize = 600;
    const COMPACT_LINE_LIMIT: usize = 12;
    let bytes = text.as_bytes();
    let mut lines = 1usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                lines += 1;
                if bytes.get(index + 1) == Some(&b'\n') {
                    index += 1;
                }
            }
            b'\n' => lines += 1,
            _ => {}
        }
        index += 1;
    }
    text.chars().count() > COMPACT_CHAR_LIMIT || lines > COMPACT_LINE_LIMIT
}

/// Bounds for the paste-confirm preview string.
///
/// Slint's software renderer stores glyph geometry in i16 (slint#12985 /
/// #12994). Binding a multi-thousand-line clipboard payload to the confirm
/// dialog's `Text` laid out coordinates past ±32767 and panicked. The full
/// paste stays in Rust until the user confirms; only this bounded preview
/// enters the UI tree (#434).
pub(crate) fn build_paste_preview(text: &str) -> String {
    const MAX_LINES: usize = 48;
    const MAX_LINE_CHARS: usize = 240;
    const MAX_CHARS: usize = 6 * 1024;
    const NOTICE_RESERVE: usize = 120;
    const ELLIPSIS: &str = "…";

    if text.is_empty() {
        return String::new();
    }

    let total_lines = text.lines().count();
    let total_chars = text.chars().count();

    let mut out = String::new();
    let mut taken = 0usize;
    let mut truncated = false;

    for line in text.lines() {
        if taken >= MAX_LINES {
            truncated = true;
            break;
        }

        let mut display = String::new();
        let mut n = 0usize;
        for ch in line.chars() {
            if n >= MAX_LINE_CHARS {
                display.push_str(ELLIPSIS);
                truncated = true;
                break;
            }
            display.push(ch);
            n += 1;
        }

        if out.chars().count() + display.chars().count() + 1 + NOTICE_RESERVE > MAX_CHARS {
            truncated = true;
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&display);
        taken += 1;
    }

    if truncated || taken < total_lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!(
            "{}{taken}/{total_lines}{}{total_chars}{}",
            crate::i18n::t(
                "…（预览已截断：显示 ",
                "… (preview truncated: showing ",
            ),
            crate::i18n::t(" 行，共 ", " lines, "),
            crate::i18n::t(
                " 字符；确认后粘贴完整内容）",
                " chars; confirming pastes the full content)",
            ),
        ));
    }

    out
}

/// Full payload for an open multi-line paste review. Keyed by tab so a
/// confirm for the wrong session cannot steal another tab's clipboard.
pub(crate) type PendingPaste = std::sync::Mutex<Option<(String /* tab_id */, String /* full */)>>;

/// Store the full clipboard text and return the bounded UI preview (#434).
///
/// Callers must only put the returned preview into Slint. The full text stays
/// here until [`take_pending_paste`] on confirm.
pub(crate) fn store_pending_paste(
    pending: &PendingPaste,
    tab_id: String,
    full_text: String,
) -> String {
    let preview = build_paste_preview(&full_text);
    if let Ok(mut slot) = pending.lock() {
        *slot = Some((tab_id, full_text));
    }
    preview
}

/// Take the full paste for `tab_id` (confirm). Returns `None` when empty or
/// when the pending payload belongs to a different tab.
pub(crate) fn take_pending_paste(pending: &PendingPaste, tab_id: &str) -> Option<String> {
    let mut slot = pending.lock().ok()?;
    match slot.as_ref() {
        Some((pending_tab, _)) if pending_tab == tab_id => slot.take().map(|(_, text)| text),
        _ => None,
    }
}

/// Drop any pending full paste (cancel / replace).
pub(crate) fn clear_pending_paste(pending: &PendingPaste) {
    if let Ok(mut slot) = pending.lock() {
        *slot = None;
    }
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_process_ctrl_release(
    state: i_slint_backend_winit::winit::event::ElementState,
    logical_key: &i_slint_backend_winit::winit::keyboard::Key,
    physical_key: &i_slint_backend_winit::winit::keyboard::PhysicalKey,
) -> Option<CtrlKeySide> {
    use i_slint_backend_winit::winit::event::ElementState;
    use i_slint_backend_winit::winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

    if state != ElementState::Released || !matches!(logical_key, Key::Named(NamedKey::Process)) {
        return None;
    }

    match physical_key {
        PhysicalKey::Code(KeyCode::ControlLeft) => Some(CtrlKeySide::Left),
        PhysicalKey::Code(KeyCode::ControlRight) => Some(CtrlKeySide::Right),
        _ => None,
    }
}

pub(crate) fn should_drop_bare_ctrl_marker(
    key: &str,
    ctrl: bool,
    workaround: bool,
) -> bool {
    workaround
        && ctrl
        && matches!(
            key.chars().collect::<Vec<_>>().as_slice(),
            ['\u{0011}'] | ['\u{0016}']
        )
}

/// Slint/winit may deliver Ctrl+C either as ETX with `ctrl=true` or as the
/// already-translated ETX byte after the modifier flag has been cleared.
/// In both forms it is a real terminal interrupt and must reach the PTY.
pub(crate) fn is_terminal_interrupt(key: &str) -> bool {
    key == "\u{0003}"
}

#[cfg(target_os = "linux")]
pub(crate) fn bare_ctrl_marker_workaround_enabled() -> bool {
    // Slint/winit can expose a physical Control press as U+0011 or U+0016 on
    // Linux. This was first observed on Debian (#274) and is now confirmed on
    // Fedora as well (#369), so it is a backend/platform behaviour rather than
    // a distribution-specific quirk. The final letter event still generates
    // genuine Ctrl+Q/Ctrl+V bytes through `key_to_pty_bytes`.
    true
}

#[cfg(target_os = "macos")]
pub(crate) fn bare_ctrl_marker_workaround_enabled() -> bool {
    // Some macOS 26.5 devices repeat U+0017 while physical Control is held.
    // Without filtering it, nano receives Ctrl+W (search) before Ctrl+X (#312).
    true
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn bare_ctrl_marker_workaround_enabled() -> bool {
    false
}

/// Shift+Tab must reach the PTY as CBT / back-tab (`ESC [ Z`), which is what
/// xterm sends and what TUIs (Pi Agent, vim, fzf, readline menus…) bind.
/// Slint delivers it either as `Key.Backtab` (U+0019) or as a plain `"\t"`
/// with the shift flag set. Without this, the former was dropped by the IME
/// C0-marker filter and the latter was sent as a bare Tab, losing Shift.
/// Ctrl+Shift+Tab is handled earlier (tab cycling), and Ctrl+Y (U+0019 with
/// ctrl=true) must keep producing 0x19, so `ctrl` excludes this path.
pub(crate) fn is_back_tab(key: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
    !ctrl && !alt && shift && (key == "\u{0019}" || key == "\t")
}

pub(crate) const BACK_TAB_BYTES: &[u8] = b"\x1b[Z";

/// xterm's encoding of a special key pressed with modifiers (#542):
/// `CSI 1 ; m X` for cursor keys, Home/End and F1–F4, `CSI n ; m ~` for the
/// tilde keys, where m = 1 + Shift(1) + Alt(2) + Ctrl(4). Shift+Left used to
/// arrive as a plain Left, so TUIs such as Codex could not tell them apart
/// (and Ctrl/Alt+arrow word jumps were lost the same way). Modified cursor
/// keys always use the CSI form, also in application-cursor mode, as xterm
/// does. `None` for keys without a modified form or with no modifier held.
fn modified_special_key(
    key: &str,
    shift: bool,
    alt: bool,
    ctrl: bool,
    modes: &KeyModes<'_>,
) -> Option<Vec<u8>> {
    let m = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    if m == 1 {
        return None;
    }
    // Shift-only chords that the terminal description names itself (kLFT,
    // kRIT, kHOM, kEND, kDC) go out exactly as the connected system's
    // terminfo says, rather than as a guessed xterm sequence.
    if shift && !alt && !ctrl {
        let caps = modes.caps;
        let advertised = match key {
            "\u{F702}" => caps.shift_left.as_ref(),
            "\u{F703}" => caps.shift_right.as_ref(),
            "\u{F729}" => caps.shift_home.as_ref(),
            "\u{F72B}" => caps.shift_end.as_ref(),
            "\u{007F}" | "\u{F728}" => caps.shift_delete.as_ref(),
            _ => None,
        };
        if let Some(sequence) = advertised {
            return Some(sequence.clone());
        }
    }
    // A shell prompt that has not negotiated extended keys edits with
    // readline's meta bindings (ESC b/f word motion, ESC d kill-word); no
    // terminfo has a capability naming Alt+arrow. A TUI on the alternate
    // screen, or a program that enabled modifyOtherKeys, asked for xterm's
    // modified form instead.
    if !modes.alt_screen && !modes.extended_keys && !shift {
        match (key, alt, ctrl) {
            ("\u{F702}", true, false) => return Some(b"\x1bb".to_vec()),
            ("\u{F703}", true, false) => return Some(b"\x1bf".to_vec()),
            ("\u{007F}" | "\u{F728}", true, false) => return Some(b"\x1bd".to_vec()),
            _ => {}
        }
    }
    let letter = |final_byte: char| format!("\x1b[1;{m}{final_byte}").into_bytes();
    let tilde = |number: u8| format!("\x1b[{number};{m}~").into_bytes();
    Some(match key {
        "\u{F700}" => letter('A'),
        "\u{F701}" => letter('B'),
        "\u{F702}" => letter('D'),
        "\u{F703}" => letter('C'),
        "\u{F729}" => letter('H'),
        "\u{F72B}" => letter('F'),
        "\u{F704}" => letter('P'),
        "\u{F705}" => letter('Q'),
        "\u{F706}" => letter('R'),
        "\u{F707}" => letter('S'),
        "\u{F72C}" => tilde(5),
        "\u{F72D}" => tilde(6),
        "\u{007F}" | "\u{F728}" => tilde(3),
        "\u{F708}" => tilde(15),
        "\u{F709}" => tilde(17),
        "\u{F70A}" => tilde(18),
        "\u{F70B}" => tilde(19),
        "\u{F70C}" => tilde(20),
        "\u{F70D}" => tilde(21),
        "\u{F70E}" => tilde(23),
        "\u{F70F}" => tilde(24),
        _ => return None,
    })
}

/// Standard (non-application) form of a cursor key. terminfo records the
/// keypad-transmit sequence for cursor keys — xterm's `ESC O A` — while
/// DECCKM picks between that and the CSI form at run time; the two differ
/// only by that leading `O`.
fn normal_cursor_form(sequence: &[u8]) -> Vec<u8> {
    if sequence.len() == 3 && sequence[0] == 0x1b && sequence[1] == b'O' {
        return vec![0x1b, b'[', sequence[2]];
    }
    sequence.to_vec()
}

/// Unmodified special keys, taking their bytes from the terminal description
/// the session announces (Home/End, PgUp/PgDn, Delete/Insert, F1–F12). For
/// cursor keys the terminfo entry supplies the application form and DECCKM
/// picks between it and the standard CSI form.
fn special_key(key: &str, modes: &KeyModes<'_>) -> Option<Vec<u8>> {
    let caps = modes.caps;
    let cursor = |cap: &Option<Vec<u8>>, normal: &[u8], application: &[u8]| -> Option<Vec<u8>> {
        Some(match (modes.app_cursor, cap) {
            (true, Some(sequence)) => sequence.clone(),
            (false, Some(sequence)) => normal_cursor_form(sequence),
            (true, None) => application.to_vec(),
            (false, None) => normal.to_vec(),
        })
    };
    let function = |index: usize, fallback: &[u8]| -> Option<Vec<u8>> {
        Some(caps.function[index].clone().unwrap_or_else(|| fallback.to_vec()))
    };
    match key {
        "\u{F700}" => cursor(&caps.up, b"\x1b[A", b"\x1bOA"),
        "\u{F701}" => cursor(&caps.down, b"\x1b[B", b"\x1bOB"),
        "\u{F702}" => cursor(&caps.left, b"\x1b[D", b"\x1bOD"),
        "\u{F703}" => cursor(&caps.right, b"\x1b[C", b"\x1bOC"),
        "\u{F729}" => cursor(&caps.home, b"\x1b[H", b"\x1bOH"),
        "\u{F72B}" => cursor(&caps.end, b"\x1b[F", b"\x1bOF"),
        "\u{F72C}" => Some(caps.page_up.clone().unwrap_or_else(|| b"\x1b[5~".to_vec())),
        "\u{F72D}" => Some(caps.page_down.clone().unwrap_or_else(|| b"\x1b[6~".to_vec())),
        "\u{007F}" | "\u{F728}" => Some(caps.delete.clone().unwrap_or_else(|| b"\x1b[3~".to_vec())),
        "\u{F704}" => function(0, b"\x1bOP"),
        "\u{F705}" => function(1, b"\x1bOQ"),
        "\u{F706}" => function(2, b"\x1bOR"),
        "\u{F707}" => function(3, b"\x1bOS"),
        "\u{F708}" => function(4, b"\x1b[15~"),
        "\u{F709}" => function(5, b"\x1b[17~"),
        "\u{F70A}" => function(6, b"\x1b[18~"),
        "\u{F70B}" => function(7, b"\x1b[19~"),
        "\u{F70C}" => function(8, b"\x1b[20~"),
        "\u{F70D}" => function(9, b"\x1b[21~"),
        "\u{F70E}" => function(10, b"\x1b[23~"),
        "\u{F70F}" => function(11, b"\x1b[24~"),
        _ => None,
    }
}

/// What the terminal state says about how to encode a chord.
pub(crate) struct KeyModes<'a> {
    /// DECCKM: the program switched the cursor keys to application mode.
    pub(crate) app_cursor: bool,
    /// The program is on the alternate screen (vim, less, tmux…): it parses
    /// xterm's modified-key sequences itself.
    pub(crate) alt_screen: bool,
    /// The program enabled xterm's modifyOtherKeys (`CSI > 4 ; n m`, n > 0):
    /// it asked for extended modified-key sequences.
    pub(crate) extended_keys: bool,
    /// Key sequences the session's announced `TERM` advertises in terminfo.
    pub(crate) caps: &'a KeyCaps,
}

/// Encode a key with the built-in xterm-256color profile and no negotiated
/// terminal state. Kept for callers that only have DECCKM to go on.
/// Production inputs use `key_to_pty_bytes_with_modes`; this simpler form is
/// still exercised by the unit tests below.
#[allow(dead_code)]
pub(crate) fn key_to_pty_bytes(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    app_cursor: bool,
) -> Vec<u8> {
    let caps = crate::terminal::xterm_key_caps();
    key_to_pty_bytes_with_modes(
        key,
        ctrl,
        alt,
        shift,
        &KeyModes {
            app_cursor,
            alt_screen: false,
            extended_keys: false,
            caps: &caps,
        },
    )
}

pub(crate) fn key_to_pty_bytes_with_modes(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    modes: &KeyModes<'_>,
) -> Vec<u8> {
    if let Some(sequence) = modified_special_key(key, shift, alt, ctrl, modes) {
        return sequence;
    }
    if let Some(sequence) = special_key(key, modes) {
        return sequence;
    }
    // Backspace: Alt+Backspace is the readline "delete word backward" chord
    // and must arrive as ESC DEL like in xterm / GNOME Terminal — without the
    // ESC prefix it deleted a single character. Ctrl+Backspace is the plain
    // ^H byte, which is what the shells expect from that chord.
    if key == "\u{0008}" {
        return match (alt, ctrl) {
            (true, false) => vec![0x1b, 0x7f],
            (false, true) => vec![0x08],
            _ => vec![0x7f],
        };
    }
    // Enter: CR alone. Alt+Enter is meta-enter (ESC CR), not a bare LF; with
    // Ctrl held it stays LF (Ctrl+J).
    if key == "\n" {
        if alt && !ctrl {
            return vec![0x1b, 0x0d];
        }
        if !ctrl {
            return vec![0x0d];
        }
    }
    if key.is_empty() {
        return Vec::new();
    }

    if let Some(character) = key.chars().next() {
        let codepoint = character as u32;
        if key.chars().count() == 1 && !ctrl && (0x10..=0x18).contains(&codepoint) {
            return Vec::new();
        }
    }

    if ctrl {
        if let Some(character) = key.chars().next() {
            let codepoint = character as u32;
            if key.chars().count() == 1 && (0x01..=0x1f).contains(&codepoint) {
                return vec![codepoint as u8];
            }
        }
        if let Some(character) = key.chars().next() {
            if key.chars().count() == 1 {
                let upper = character.to_ascii_uppercase() as u8;
                let control = match upper {
                    b'A'..=b'Z' => Some(upper - b'A' + 1),
                    b'[' => Some(0x1b),
                    b'\\' => Some(0x1c),
                    b']' => Some(0x1d),
                    b'^' => Some(0x1e),
                    b'_' => Some(0x1f),
                    b'@' => Some(0x00),
                    // Ctrl+Space is NUL (emacs mark, readline set-mark) and
                    // Ctrl+/ is US (readline undo), same as xterm / VTE.
                    b' ' => Some(0x00),
                    b'/' => Some(0x1f),
                    _ => None,
                };
                if let Some(byte) = control {
                    // Alt+Ctrl+letter keeps the ESC prefix: without it the
                    // chord arrived as the plain Ctrl byte and alt was lost.
                    return if alt { vec![0x1b, byte] } else { vec![byte] };
                }
            }
        }
    }

    if key
        .chars()
        .any(|character| (0xE000..=0xF8FF).contains(&(character as u32)))
    {
        return Vec::new();
    }
    if alt && !ctrl {
        let mut bytes = vec![0x1b];
        bytes.extend_from_slice(key.as_bytes());
        return bytes;
    }
    key.as_bytes().to_vec()
}

#[cfg(windows)]
pub(crate) fn c0_letter_key_down(codepoint: u32) -> bool {
    if !(0x01..=0x1a).contains(&codepoint) {
        return true;
    }
    let virtual_key = (codepoint + 0x40) as i32;
    #[allow(non_snake_case)]
    extern "system" {
        fn GetKeyState(nVirtKey: i32) -> i16;
    }
    unsafe { (GetKeyState(virtual_key) as u16) & 0x8000 != 0 }
}

#[cfg(test)]
mod key_encoding_tests {
    use super::*;

    #[test]
    fn alt_backspace_is_escape_del() {
        // Readline deletes the word before the cursor on ESC DEL; dropping
        // the prefix turned Alt+Backspace into a plain one-character delete.
        assert_eq!(key_to_pty_bytes("\u{0008}", false, true, false, false), b"\x1b\x7f");
        assert_eq!(key_to_pty_bytes("\u{0008}", false, false, false, false), b"\x7f");
        assert_eq!(key_to_pty_bytes("\u{0008}", true, false, false, false), b"\x08");
        assert_eq!(key_to_pty_bytes("\u{0008}", false, false, true, false), b"\x7f");
    }

    #[test]
    fn alt_enter_is_meta_enter_and_ctrl_enter_is_lf() {
        assert_eq!(key_to_pty_bytes("\n", false, true, false, false), b"\x1b\r");
        assert_eq!(key_to_pty_bytes("\n", false, false, false, false), b"\r");
        assert_eq!(key_to_pty_bytes("\n", true, false, false, false), b"\n");
    }

    #[test]
    fn ctrl_space_and_ctrl_slash_match_xterm() {
        assert_eq!(key_to_pty_bytes(" ", true, false, false, false), vec![0x00]);
        assert_eq!(key_to_pty_bytes("/", true, false, false, false), vec![0x1f]);
        assert_eq!(key_to_pty_bytes(" ", false, false, false, false), b" ");
    }

    #[test]
    fn ctrl_alt_letter_keeps_the_escape_prefix() {
        assert_eq!(key_to_pty_bytes("a", true, true, false, false), b"\x1b\x01");
        assert_eq!(key_to_pty_bytes("a", true, false, false, false), vec![0x01]);
        assert_eq!(key_to_pty_bytes("a", false, true, false, false), b"\x1ba");
    }
}

#[cfg(test)]
mod back_tab_tests {
    use super::*;

    #[test]
    fn slint_backtab_key_is_back_tab() {
        assert!(is_back_tab("\u{0019}", false, false, true));
    }

    #[test]
    fn shift_tab_text_is_back_tab() {
        assert!(is_back_tab("\t", false, false, true));
    }

    #[test]
    fn plain_tab_is_not_back_tab() {
        assert!(!is_back_tab("\t", false, false, false));
        assert_eq!(key_to_pty_bytes("\t", false, false, false, false), vec![0x09]);
    }

    #[test]
    fn modified_arrows_and_editing_keys_keep_their_modifiers() {
        // #542: Shift+Left used to be sent as a plain Left.
        let k = |key: &str, ctrl, alt, shift, app| key_to_pty_bytes(key, ctrl, alt, shift, app);
        assert_eq!(k("\u{F702}", false, false, true, false), b"\x1b[1;2D");
        assert_eq!(k("\u{F703}", false, false, true, true), b"\x1b[1;2C", "CSI form in app-cursor mode");
        assert_eq!(k("\u{F702}", true, false, false, false), b"\x1b[1;5D");
        assert_eq!(k("\u{F700}", false, true, false, false), b"\x1b[1;3A");
        assert_eq!(k("\u{F701}", true, false, true, false), b"\x1b[1;6B");
        assert_eq!(k("\u{F729}", false, false, true, false), b"\x1b[1;2H");
        assert_eq!(k("\u{F72B}", false, false, true, false), b"\x1b[1;2F");
        assert_eq!(k("\u{F728}", false, false, true, false), b"\x1b[3;2~");
        assert_eq!(k("\u{F72C}", true, false, false, false), b"\x1b[5;5~");
        assert_eq!(k("\u{F704}", false, false, true, false), b"\x1b[1;2P");
        assert_eq!(k("\u{F708}", true, false, false, false), b"\x1b[15;5~");
        // Unmodified keys are unchanged.
        assert_eq!(k("\u{F702}", false, false, false, false), b"\x1b[D");
        assert_eq!(k("\u{F702}", false, false, false, true), b"\x1bOD");
        assert_eq!(k("\u{F728}", false, false, false, false), b"\x1b[3~");
        // Shift on ordinary text does not change the bytes.
        assert_eq!(k("A", false, false, true, false), b"A");
    }

    #[test]
    fn ctrl_y_still_sends_em() {
        assert!(!is_back_tab("\u{0019}", true, false, false));
        assert!(!is_back_tab("\u{0019}", true, false, true));
        assert_eq!(key_to_pty_bytes("\u{0019}", true, false, false, false), vec![0x19]);
    }

    #[test]
    fn back_tab_sequence_is_cbt() {
        assert_eq!(BACK_TAB_BYTES, b"\x1b[Z");
    }
}

#[cfg(test)]
mod adaptive_key_tests {
    use super::*;
    use crate::terminal::key_caps::KeyCaps;

    fn xterm() -> KeyCaps {
        KeyCaps::xterm()
    }

    fn modes<'a>(
        caps: &'a KeyCaps,
        app_cursor: bool,
        alt_screen: bool,
        extended_keys: bool,
    ) -> KeyModes<'a> {
        KeyModes {
            app_cursor,
            alt_screen,
            extended_keys,
            caps,
        }
    }

    #[test]
    fn option_arrows_use_readline_meta_keys_at_a_plain_prompt() {
        // No program negotiated extended keys and nothing is on the alternate
        // screen: zsh/bash emacs mode binds ESC b / ESC f / ESC d, and
        // xterm-256color's terminfo has no capability for Alt+arrow, so the
        // xterm CSI form (`ESC [ 1 ; 3 D`) would be typed literally as `;3D`.
        let caps = xterm();
        let shell = modes(&caps, false, false, false);
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F702}", false, true, false, &shell),
            b"\x1bb"
        );
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F703}", false, true, false, &shell),
            b"\x1bf"
        );
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{007F}", false, true, false, &shell),
            b"\x1bd"
        );
    }

    #[test]
    fn option_arrows_keep_the_xterm_form_for_a_tui_or_negotiated_program() {
        let caps = xterm();
        let alt = modes(&caps, false, true, false);
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F702}", false, true, false, &alt),
            b"\x1b[1;3D"
        );
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F703}", false, true, false, &alt),
            b"\x1b[1;3C"
        );
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{007F}", false, true, false, &alt),
            b"\x1b[3;3~"
        );
        // modifyOtherKeys (`CSI > 4 ; n m`) says the same thing off the
        // alternate screen.
        let negotiated = modes(&caps, false, false, true);
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F702}", false, true, false, &negotiated),
            b"\x1b[1;3D"
        );
        // Ctrl+Left keeps its modifier in both worlds: it was fine before and
        // some shells bind it.
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F702}", true, false, false, &modes(&caps, false, false, false)),
            b"\x1b[1;5D"
        );
    }

    #[test]
    fn home_and_end_follow_the_advertised_terminfo_entry() {
        let caps = xterm();
        let normal = modes(&caps, false, false, false);
        // xterm-256color advertises khome = ESC O H, whose standard form is
        // ESC [ H; DECCKM selects between the two.
        assert_eq!(key_to_pty_bytes_with_modes("\u{F729}", false, false, false, &normal), b"\x1b[H");
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F729}", false, false, false, &modes(&caps, true, false, false)),
            b"\x1bOH"
        );
        // A linux-console entry (khome = ESC [ 1 ~) is used as it stands.
        let mut linux = xterm();
        linux.home = Some(b"\x1b[1~".to_vec());
        linux.end = Some(b"\x1b[4~".to_vec());
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F729}", false, false, false, &modes(&linux, false, false, false)),
            b"\x1b[1~"
        );
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F72B}", false, false, false, &modes(&linux, true, false, false)),
            b"\x1b[4~"
        );
        // An entry that does not define khome falls back to xterm's pair.
        let mut bare = xterm();
        bare.home = None;
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F729}", false, false, false, &modes(&bare, false, false, false)),
            b"\x1b[H"
        );
    }

    #[test]
    fn shift_chords_come_from_the_terminfo_entry_when_it_has_them() {
        let mut caps = xterm();
        caps.shift_left = Some(b"\x1b[1;2D".to_vec());
        caps.shift_right = Some(b"\x1b[1;2C".to_vec());
        let m = modes(&caps, false, false, false);
        assert_eq!(key_to_pty_bytes_with_modes("\u{F702}", false, false, true, &m), b"\x1b[1;2D");
        assert_eq!(key_to_pty_bytes_with_modes("\u{F703}", false, false, true, &m), b"\x1b[1;2C");
        // A terminal whose terminfo does not name kLFT still gets the xterm
        // Shift+Left form rather than a plain Left.
        let mut bare = xterm();
        bare.shift_left = None;
        assert_eq!(
            key_to_pty_bytes_with_modes("\u{F702}", false, false, true, &modes(&bare, false, false, false)),
            b"\x1b[1;2D"
        );
    }

    #[test]
    fn function_and_editing_keys_use_the_advertised_entry() {
        let mut caps = xterm();
        caps.function[0] = Some(b"\x1b[[A".to_vec()); // linux console F1
        caps.delete = Some(b"\x1b[P".to_vec());
        caps.page_up = Some(b"\x1b[I".to_vec());
        let m = modes(&caps, false, false, false);
        assert_eq!(key_to_pty_bytes_with_modes("\u{F704}", false, false, false, &m), b"\x1b[[A");
        assert_eq!(key_to_pty_bytes_with_modes("\u{F728}", false, false, false, &m), b"\x1b[P");
        assert_eq!(key_to_pty_bytes_with_modes("\u{F72C}", false, false, false, &m), b"\x1b[I");
        // Missing capabilities fall back to xterm's sequences.
        let bare = xterm();
        let m = modes(&bare, false, false, false);
        assert_eq!(key_to_pty_bytes_with_modes("\u{F704}", false, false, false, &m), b"\x1bOP");
        assert_eq!(key_to_pty_bytes_with_modes("\u{F70F}", false, false, false, &m), b"\x1b[24~");
    }
}

#[cfg(test)]
mod mouse_encoding_tests {
    use super::*;

    #[test]
    fn x10_left_press() {
        // Left press (0) at cell (1,1) → Cb=32+0=32 → ESC [ M sp ! !
        let bytes = encode_mouse_event(0, false, 0, 0, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 32, 33, 33]);
    }

    #[test]
    fn x10_left_release() {
        // Release adds 3 to the button code → Cb=32+3=35.
        let bytes = encode_mouse_event(0, true, 0, 0, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 35, 33, 33]);
    }

    #[test]
    fn x10_second_column_and_row() {
        // Cell (1,2) → Cx=33+... wait 2 → 34; row 1 → 33.
        let bytes = encode_mouse_event(0, false, 1, 0, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 32, 34, 33]);
    }

    #[test]
    fn sgr_left_press() {
        let bytes = encode_mouse_event(0, false, 0, 0, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<0;1;1M");
    }

    #[test]
    fn sgr_left_release_uses_lowercase_m() {
        let bytes = encode_mouse_event(0, true, 0, 0, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<0;1;1m");
    }

    #[test]
    fn x10_wheel() {
        let bytes = encode_mouse_event(64, false, 5, 3, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 64 + 32, 5 + 1 + 32, 3 + 1 + 32]);
    }

    #[test]
    fn sgr_wheel() {
        let bytes = encode_mouse_event(64, false, 5, 3, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<64;6;4M");
    }

    #[test]
    fn coordinates_clamped_to_screen() {
        // Negative / out-of-range columns clamp into the grid.
        let bytes = encode_mouse_event(0, false, -5, 999, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<0;1;24M");
    }

    #[test]
    fn x10_drag_motion() {
        let bytes = encode_mouse_event(32, false, 2, 2, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 32 + 32, 2 + 1 + 32, 2 + 1 + 32]);
    }

    #[test]
    fn x10_release_is_always_code_3() {
        // X10 has no way to say which button went up.
        let bytes = encode_mouse_event(2, true, 0, 0, 80, 24, vt100::MouseProtocolEncoding::Default);
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 3 + 32, 33, 33]);
    }

    #[test]
    fn left_drag_reports_32_not_35() {
        // #615: `printf '\e[?1000h\e[?1002h\e[?1006h'` then a left drag.
        use vt100::MouseProtocolMode as Mode;
        assert_eq!(mouse_report_code(0, 0, Mode::ButtonMotion), Some((0, false)));
        let (btn, release) = mouse_report_code(2, 0, Mode::ButtonMotion).unwrap();
        assert_eq!((btn, release), (32, false));
        let bytes = encode_mouse_event(btn, release, 5, 37, 80, 40, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<32;6;38M");
        assert_eq!(mouse_report_code(2, 2, Mode::AnyMotion), Some((34, false)));
    }

    #[test]
    fn sgr_release_after_drag_uses_lowercase_m() {
        use vt100::MouseProtocolMode as Mode;
        let (btn, release) = mouse_report_code(1, 0, Mode::ButtonMotion).unwrap();
        let bytes = encode_mouse_event(btn, release, 33, 37, 80, 40, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<0;34;38m");
    }

    #[test]
    fn modes_without_motion_drop_drag_events() {
        use vt100::MouseProtocolMode as Mode;
        // ?1000 reports press and release but no motion; ?9 presses only.
        assert_eq!(mouse_report_code(2, 0, Mode::PressRelease), None);
        assert_eq!(mouse_report_code(1, 0, Mode::PressRelease), Some((0, true)));
        assert_eq!(mouse_report_code(1, 0, Mode::Press), None);
        assert_eq!(mouse_report_code(2, 0, Mode::Press), None);
        assert_eq!(mouse_report_code(0, 0, Mode::None), None);
    }

    #[test]
    fn right_click_reaches_mouse_tracking_programs() {
        // #603: Herdr (?1000/?1002 + ?1006) never saw a right-click, because
        // the view opened its own menu instead. Press and release both go out.
        use vt100::MouseProtocolMode as Mode;
        let (btn, release) = mouse_report_code(0, 2, Mode::ButtonMotion).unwrap();
        let bytes = encode_mouse_event(btn, release, 4, 2, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<2;5;3M");
        let (btn, release) = mouse_report_code(1, 2, Mode::ButtonMotion).unwrap();
        let bytes = encode_mouse_event(btn, release, 4, 2, 80, 24, vt100::MouseProtocolEncoding::Sgr);
        assert_eq!(bytes, b"\x1b[<2;5;3m");
        // A middle press is button 1.
        assert_eq!(mouse_report_code(0, 1, Mode::PressRelease), Some((1, false)));
    }
}
