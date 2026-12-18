//! Keyboard capabilities from the terminal description the session announces.
//!
//! A terminal client and the programs on the far side meet at `TERM`: the
//! session tells the server which terminal type it is, and the programs there
//! look that name up in their terminfo database to learn which byte sequence
//! each key sends. Hardcoding an xterm table in the client drifts from that
//! contract on anything else (a `linux` console, `vt100`, `screen`, a custom
//! `TERM`), so the key encoder asks the compiled terminfo entry instead. The
//! lookup happens on the local system, cached per terminal type; when the
//! database or the entry is missing the built-in xterm-256color values are
//! used, which is what the client has always sent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Key sequences a terminfo entry advertises. `None` means the entry does not
/// define that key, and the encoder falls back to xterm's standard sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyCaps {
    pub(crate) up: Option<Vec<u8>>,
    pub(crate) down: Option<Vec<u8>>,
    pub(crate) left: Option<Vec<u8>>,
    pub(crate) right: Option<Vec<u8>>,
    pub(crate) home: Option<Vec<u8>>,
    pub(crate) end: Option<Vec<u8>>,
    pub(crate) page_up: Option<Vec<u8>>,
    pub(crate) page_down: Option<Vec<u8>>,
    pub(crate) delete: Option<Vec<u8>>,
    pub(crate) insert: Option<Vec<u8>>,
    /// F1 through F12.
    pub(crate) function: [Option<Vec<u8>>; 12],
    /// Shift-modified navigation keys (kLFT, kRIT, kHOM, kEND, kDC). These are
    /// the modifier chords terminfo actually names, so they need no guessing.
    pub(crate) shift_left: Option<Vec<u8>>,
    pub(crate) shift_right: Option<Vec<u8>>,
    pub(crate) shift_home: Option<Vec<u8>>,
    pub(crate) shift_end: Option<Vec<u8>>,
    pub(crate) shift_delete: Option<Vec<u8>>,
}

/// String-capability indices from the terminfo ABI (`term.h`): the compiled
/// format stores strings by position, not by name.
const CAP_KDCH1: usize = 59;
const CAP_KCUD1: usize = 61;
const CAP_KCU1: usize = 87;
const CAP_KF1: usize = 66;
const CAP_KF10: usize = 67;
const CAP_KF2: usize = 68;
const CAP_KF3: usize = 69;
const CAP_KF4: usize = 70;
const CAP_KF5: usize = 71;
const CAP_KF6: usize = 72;
const CAP_KF7: usize = 73;
const CAP_KF8: usize = 74;
const CAP_KF9: usize = 75;
const CAP_KHOME: usize = 76;
const CAP_KICH1: usize = 77;
const CAP_KCUB1: usize = 79;
const CAP_KNP: usize = 81;
const CAP_KPP: usize = 82;
const CAP_KCUF1: usize = 83;
const CAP_KEND: usize = 164;
const CAP_KDC: usize = 191;
const CAP_KEND_SHIFT: usize = 194;
const CAP_KHOM_SHIFT: usize = 199;
const CAP_KLFT: usize = 201;
const CAP_KRIT: usize = 210;
const CAP_KF11: usize = 216;
const CAP_KF12: usize = 217;

impl KeyCaps {
    /// The built-in xterm-256color profile: the sequences this client sent
    /// before terminfo lookup existed. Also the fallback when there is no
    /// terminfo database (Windows) or the entry is missing.
    pub(crate) fn xterm() -> KeyCaps {
        KeyCaps {
            up: Some(b"\x1bOA".to_vec()),
            down: Some(b"\x1bOB".to_vec()),
            left: Some(b"\x1bOD".to_vec()),
            right: Some(b"\x1bOC".to_vec()),
            home: Some(b"\x1bOH".to_vec()),
            end: Some(b"\x1bOF".to_vec()),
            page_up: Some(b"\x1b[5~".to_vec()),
            page_down: Some(b"\x1b[6~".to_vec()),
            delete: Some(b"\x1b[3~".to_vec()),
            insert: Some(b"\x1b[2~".to_vec()),
            function: [
                Some(b"\x1bOP".to_vec()),
                Some(b"\x1bOQ".to_vec()),
                Some(b"\x1bOR".to_vec()),
                Some(b"\x1bOS".to_vec()),
                Some(b"\x1b[15~".to_vec()),
                Some(b"\x1b[17~".to_vec()),
                Some(b"\x1b[18~".to_vec()),
                Some(b"\x1b[19~".to_vec()),
                Some(b"\x1b[20~".to_vec()),
                Some(b"\x1b[21~".to_vec()),
                Some(b"\x1b[23~".to_vec()),
                Some(b"\x1b[24~".to_vec()),
            ],
            shift_left: Some(b"\x1b[1;2D".to_vec()),
            shift_right: Some(b"\x1b[1;2C".to_vec()),
            shift_home: Some(b"\x1b[1;2H".to_vec()),
            shift_end: Some(b"\x1b[1;2F".to_vec()),
            shift_delete: Some(b"\x1b[3;2~".to_vec()),
        }
    }
}

/// The shared built-in profile, so callers need not clone it per tab.
pub(crate) fn xterm_key_caps() -> Arc<KeyCaps> {
    static BUILTIN: OnceLock<Arc<KeyCaps>> = OnceLock::new();
    BUILTIN.get_or_init(|| Arc::new(KeyCaps::xterm())).clone()
}

/// Capabilities for the terminal type a session announces. Cached by name.
pub(crate) fn terminal_key_caps(term: &str) -> Arc<KeyCaps> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<KeyCaps>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap();
    guard.get(term).cloned().unwrap_or_else(|| {
        let caps = lookup_in_dirs(term, &system_terminfo_dirs())
            .map(Arc::new)
            .unwrap_or_else(xterm_key_caps);
        guard.insert(term.to_string(), caps.clone());
        caps
    })
}

fn system_terminfo_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("TERMINFO") {
        if !path.is_empty() {
            dirs.push(PathBuf::from(path));
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        if !home.is_empty() {
            dirs.push(Path::new(&home).join(".terminfo"));
        }
    }
    if let Some(list) = std::env::var_os("TERMINFO_DIRS") {
        for path in std::env::split_paths(&list) {
            if !path.as_os_str().is_empty() {
                dirs.push(path);
            }
        }
    }
    for path in [
        "/usr/share/terminfo",
        "/usr/lib/terminfo",
        "/lib/terminfo",
        "/etc/terminfo",
        "/usr/local/share/terminfo",
        "/usr/local/lib/terminfo",
    ] {
        dirs.push(PathBuf::from(path));
    }
    dirs
}

/// Find `term` in the given terminfo directories. Compiled entries live at
/// `<dir>/<first-letter>/<term>` or, on systems that use hex subdirectories,
/// `<dir>/<two-hex-digits>/<term>`.
fn lookup_in_dirs(term: &str, dirs: &[PathBuf]) -> Option<KeyCaps> {
    if term.is_empty()
        || term.contains('/')
        || term.contains('\\')
        || term.contains('\0')
        || term.contains("..")
    {
        return None;
    }
    let first = *term.as_bytes().first()?;
    let hex = format!("{first:02x}");
    let letter = (first as char).to_string();
    for dir in dirs {
        for sub in [&hex, &letter] {
            let path = dir.join(sub).join(term);
            if let Ok(bytes) = std::fs::read(&path) {
                if let Some(caps) = parse_terminfo(&bytes) {
                    return Some(caps);
                }
            }
        }
    }
    None
}

/// Parse a compiled terminfo entry (legacy 0x011A or extended-number 0x021E
/// format) into the key sequences the encoder needs.
fn parse_terminfo(data: &[u8]) -> Option<KeyCaps> {
    if data.len() < 12 {
        return None;
    }
    let magic = u16::from_le_bytes([data[0], data[1]]);
    let number_width = match magic {
        0x011A => 2usize,
        0x021E => 4usize,
        _ => return None,
    };
    let names_size = u16::from_le_bytes([data[2], data[3]]) as usize;
    let bool_count = u16::from_le_bytes([data[4], data[5]]) as usize;
    let num_count = u16::from_le_bytes([data[6], data[7]]) as usize;
    let str_count = u16::from_le_bytes([data[8], data[9]]) as usize;
    let table_size = u16::from_le_bytes([data[10], data[11]]) as usize;
    let base = 12usize
        .checked_add(names_size)?
        .checked_add(bool_count)?
        .checked_add(num_count.checked_mul(number_width)?)?;
    // ncurses pads the string-offset table to a short boundary. Older
    // non-ncurses entries do not, so try the aligned position first.
    let aligned = base + (base & 1);
    let mut candidates = vec![aligned];
    if aligned != base {
        candidates.push(base);
    }
    candidates
        .into_iter()
        .find_map(|pos| parse_at(data, pos, str_count, table_size))
}

fn parse_at(data: &[u8], pos: usize, str_count: usize, table_size: usize) -> Option<KeyCaps> {
    let offsets_end = pos.checked_add(str_count.checked_mul(2)?)?;
    let offsets = data.get(pos..offsets_end)?;
    let table = data.get(offsets_end..offsets_end.checked_add(table_size)?)?;
    let offset_of = |index: usize| -> Option<Option<usize>> {
        let raw = offsets.get(index * 2..index * 2 + 2)?;
        let value = i16::from_le_bytes([raw[0], raw[1]]);
        Some((value >= 0).then_some(value as usize))
    };
    // Reject a candidate where any present string falls outside the table or
    // is not NUL-terminated — that is how a misaligned position shows up.
    for index in 0..str_count {
        if let Some(Some(offset)) = offset_of(index) {
            let rest = table.get(offset..)?;
            rest.iter().position(|&byte| byte == 0)?;
        }
    }
    let get = |index: usize| -> Option<Vec<u8>> {
        let offset = offset_of(index)??;
        let rest = table.get(offset..)?;
        let end = rest.iter().position(|&byte| byte == 0)?;
        Some(strip_padding(&rest[..end]))
    };
    Some(KeyCaps {
        up: get(CAP_KCU1),
        down: get(CAP_KCUD1),
        left: get(CAP_KCUB1),
        right: get(CAP_KCUF1),
        home: get(CAP_KHOME),
        end: get(CAP_KEND),
        page_up: get(CAP_KPP),
        page_down: get(CAP_KNP),
        delete: get(CAP_KDCH1),
        insert: get(CAP_KICH1),
        function: [
            get(CAP_KF1),
            get(CAP_KF2),
            get(CAP_KF3),
            get(CAP_KF4),
            get(CAP_KF5),
            get(CAP_KF6),
            get(CAP_KF7),
            get(CAP_KF8),
            get(CAP_KF9),
            get(CAP_KF10),
            get(CAP_KF11),
            get(CAP_KF12),
        ],
        shift_left: get(CAP_KLFT),
        shift_right: get(CAP_KRIT),
        shift_home: get(CAP_KHOM_SHIFT),
        shift_end: get(CAP_KEND_SHIFT),
        shift_delete: get(CAP_KDC),
    })
}

/// Compiled terminfo strings may carry padding specifications (`$<5>`) that
/// describe a delay to the terminal driver, not bytes to send.
fn strip_padding(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'$' && raw.get(index + 1) == Some(&b'<') {
            if let Some(relative) = raw[index + 2..].iter().position(|&byte| byte == b'>') {
                index += 2 + relative + 1;
                continue;
            }
        }
        out.push(raw[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a compiled terminfo entry with the string capabilities we need
    /// at the requested indices. Exercises the header walk, the even-offset
    /// alignment and the index table without depending on a system database.
    fn synthetic_terminfo(entries: &[(usize, &[u8])], table_entries: usize) -> Vec<u8> {
        let count = table_entries;
        let mut table: Vec<u8> = Vec::new();
        let mut offsets = vec![-1i16; count];
        for &(index, value) in entries {
            offsets[index] = table.len() as i16;
            table.extend_from_slice(value);
            table.push(0);
        }
        let names = b"synthetic-xy\0";
        let mut out = Vec::new();
        out.extend_from_slice(&0x011Au16.to_le_bytes());
        out.extend_from_slice(&(names.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // booleans
        out.extend_from_slice(&0u16.to_le_bytes()); // numbers
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.extend_from_slice(&(table.len() as u16).to_le_bytes());
        out.extend_from_slice(names);
        // The header through the names ends on an odd byte for this name;
        // ncurses pads the offset table to a short boundary. That single
        // padding byte is what the parser's alignment step has to skip.
        assert!((12 + names.len()) % 2 == 1);
        out.push(0);
        for offset in &offsets {
            out.extend_from_slice(&offset.to_le_bytes());
        }
        out.extend_from_slice(&table);
        out
    }

    #[test]
    fn builtin_profile_is_xterm_256color() {
        let caps = KeyCaps::xterm();
        assert_eq!(caps.home.as_deref(), Some(&b"\x1bOH"[..]));
        assert_eq!(caps.end.as_deref(), Some(&b"\x1bOF"[..]));
        assert_eq!(caps.up.as_deref(), Some(&b"\x1bOA"[..]));
        assert_eq!(caps.function[0].as_deref(), Some(&b"\x1bOP"[..]));
        assert_eq!(caps.function[11].as_deref(), Some(&b"\x1b[24~"[..]));
        assert_eq!(caps.shift_left.as_deref(), Some(&b"\x1b[1;2D"[..]));
        assert_eq!(caps.shift_delete.as_deref(), Some(&b"\x1b[3;2~"[..]));
    }

    #[test]
    fn a_real_xterm_256color_entry_agrees_with_the_builtin_profile() {
        // Hosts without a terminfo database (Windows) skip this; on Unix the
        // ncurses entry is the same one the remote programs read.
        if let Some(caps) = lookup_in_dirs("xterm-256color", &system_terminfo_dirs()) {
            assert_eq!(caps, KeyCaps::xterm());
        }
    }

    #[test]
    fn parses_the_named_capabilities_from_a_compiled_entry() {
        let binary = synthetic_terminfo(
            &[
                (CAP_KHOME, b"\x1b[1~"),
                (CAP_KEND, b"\x1b[4~"),
                (CAP_KLFT, b"<lft>$<2>"),
                (CAP_KCU1, b"\x1b[A"),
            ],
            220,
        );
        let caps = parse_terminfo(&binary).expect("valid entry");
        assert_eq!(caps.home.as_deref(), Some(&b"\x1b[1~"[..]));
        assert_eq!(caps.end.as_deref(), Some(&b"\x1b[4~"[..]));
        // Padding specifiers are stripped from the byte sequence.
        assert_eq!(caps.shift_left.as_deref(), Some(&b"<lft>"[..]));
        assert_eq!(caps.up.as_deref(), Some(&b"\x1b[A"[..]));
        assert_eq!(caps.shift_right, None);
        assert_eq!(caps.function[0], None);
    }

    #[test]
    fn reads_entries_from_hex_named_directories() {
        let unique = format!(
            "meatshell-keycaps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(&unique);
        let dir = root.join("78");
        std::fs::create_dir_all(&dir).unwrap();
        let binary = synthetic_terminfo(&[(CAP_KHOME, b"\x1b[7~")], 220);
        std::fs::write(dir.join("xterm-test"), &binary).unwrap();
        let caps = lookup_in_dirs("xterm-test", std::slice::from_ref(&root)).expect("found");
        assert_eq!(caps.home.as_deref(), Some(&b"\x1b[7~"[..]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_and_malformed_entries_are_rejected() {
        assert!(parse_terminfo(b"").is_none());
        assert!(parse_terminfo(b"not a terminfo entry").is_none());
        assert!(
            lookup_in_dirs("no-such-term", &[PathBuf::from("/nonexistent/terminfo")]).is_none()
        );
        // A name that would escape the database directory is refused.
        assert!(lookup_in_dirs("../xterm", &[PathBuf::from("/usr/share/terminfo")]).is_none());
    }
}
