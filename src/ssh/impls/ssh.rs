//! SSH session manager.
//!
//! Each open terminal tab maps to exactly one `SshSession`. The session runs
//! on the shared Tokio runtime; commands come in via an MPSC channel and
//! output lines are pushed back via an `UnboundedSender<SessionEvent>`.

use std::env::var_os;
use std::fs::File;
use std::io::BufReader;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::config::{AuthMethod, PortForward, Secret, Session, SessionTrigger};
use crate::i18n::t;
use anyhow::{anyhow, Context, Result};
use rand::RngCore as _;
use russh::client::{self, Handle, Handler, Msg};
use russh::keys::key::PrivateKeyWithHashAlg;
use russh::keys::{decode_secret_key, load_secret_key, PrivateKey};
use russh::keys::PublicKeyOrCertificate;
use russh::client::ChannelOpenHandle;
use russh::{Channel, ChannelId, ChannelMsg, ChannelOpenFailure, Disconnect};
use ssh_key::{HashAlg, PublicKey};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;
use x11rb_protocol::parse_display::ParsedDisplay;
use x11rb_protocol::xauth::Family;

use super::connection::{
    connect_ssh_stream, disconnect_ssh, network_stage, HandshakeHandler, HostKeyWait,
};
use super::cwd::CwdTracker;
use super::structs::*;

struct RuntimeTrigger {
    rule: SessionTrigger,
    buffer: String,
    active: bool,
}

struct TriggerEngine(Vec<RuntimeTrigger>);

impl TriggerEngine {
    fn new(rules: &[SessionTrigger]) -> Self {
        Self(
            rules
                .iter()
                .filter(|rule| !rule.expect.is_empty() && !rule.response.is_empty())
                .cloned()
                .map(|rule| RuntimeTrigger {
                    rule,
                    buffer: String::new(),
                    active: true,
                })
                .collect(),
        )
    }

    fn feed(&mut self, text: &str) -> Vec<(Secret, bool)> {
        let mut replies = Vec::new();
        for trigger in &mut self.0 {
            if !trigger.active {
                continue;
            }
            trigger.buffer.push_str(text);
            if let Some(end) = trigger
                .buffer
                .find(&trigger.rule.expect)
                .map(|start| start + trigger.rule.expect.len())
            {
                replies.push((trigger.rule.response.clone(), trigger.rule.append_enter));
                trigger.buffer.drain(..end);
                trigger.active = trigger.rule.repeat;
            }
            // Preserve enough trailing text for a match split across chunks.
            let keep = trigger.rule.expect.len().saturating_sub(1).max(256);
            if trigger.buffer.len() > keep {
                let split = trigger.buffer.len() - keep;
                let split = trigger.buffer.ceil_char_boundary(split);
                trigger.buffer.drain(..split);
            }
        }
        replies
    }
}

// ---------------------------------------------------------------------------
// SFTP-related shared types
// ---------------------------------------------------------------------------

pub(crate) fn load_session_private_key(session: &Session, pass: &str) -> Result<PrivateKey> {
    let pass = if pass.is_empty() { None } else { Some(pass) };
    let inline = session.private_key_inline.as_str().trim();
    if !inline.is_empty() {
        if crate::ssh::ppk::is_ppk(inline.as_bytes()) {
            return crate::ssh::ppk::decode_ppk(inline.as_bytes(), pass.unwrap_or_default())
                .context("failed to parse pasted PuTTY private key");
        }
        return decode_secret_key(inline, pass).context("failed to parse pasted private key");
    }

    let raw = session.private_key_path.trim();
    if raw.is_empty() {
        return Err(anyhow!(t(
            "私钥路径或私钥内容为空",
            "private key path or private key content is empty"
        )));
    }

    let normalised = raw.replace('\\', "/");
    let key_path = normalised
        .strip_suffix(".pub")
        .map(str::to_string)
        .unwrap_or(normalised);
    if Path::new(&key_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ppk"))
    {
        let raw = std::fs::read(&key_path)
            .with_context(|| format!("failed to read PuTTY key {key_path}"))?;
        return crate::ssh::ppk::decode_ppk(&raw, pass.unwrap_or_default())
            .with_context(|| format!("failed to load PuTTY key {key_path}"));
    }
    load_secret_key(Path::new(&key_path), pass)
        .with_context(|| format!("failed to load key {key_path}"))
}

/// The hash to sign a public-key login with. Only RSA needs one: the best
/// `rsa-sha2-*` the server lists in `server-sig-algs`, or SHA-1 `ssh-rsa` for
/// a server that lists neither. Servers that send no list get `rsa-sha2-256`
/// (accepted since OpenSSH 7.2), as before the russh 0.61 upgrade.
pub(crate) async fn rsa_hash<H: Handler>(handle: &Handle<H>, is_rsa: bool) -> Option<HashAlg> {
    if !is_rsa {
        return None;
    }
    match handle.best_supported_rsa_hash().await {
        Ok(Some(best)) => best,
        _ => Some(HashAlg::Sha256),
    }
}

/// Format a byte count as a human-readable string.
pub fn format_size(bytes: u64) -> String {
    const UNIT: f64 = 1024.0;
    const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= UNIT && idx < UNITS.len() - 1 {
        value /= UNIT;
        idx += 1;
    }
    if idx == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else if idx >= 4 {
        format!("{:.2} {}", value, UNITS[idx])
    } else {
        format!("{:.1} {}", value, UNITS[idx])
    }
}

#[cfg(test)]
mod size_format_tests {
    use super::{format_size, TriggerEngine};
    use crate::config::{Secret, SessionTrigger};

    #[test]
    fn formats_large_storage_units_through_exabytes() {
        const GIB: u64 = 1024_u64.pow(3);
        const TIB: u64 = 1024_u64.pow(4);
        const PIB: u64 = 1024_u64.pow(5);
        const EIB: u64 = 1024_u64.pow(6);

        assert_eq!(format_size(GIB), "1.0 GB");
        assert_eq!(format_size(TIB), "1.00 TB");
        assert_eq!(format_size(PIB), "1.00 PB");
        assert_eq!(format_size(EIB), "1.00 EB");
        assert_eq!(format_size(u64::MAX), "16.00 EB");
    }

    fn trigger(expect: &str, response: &str, repeat: bool) -> SessionTrigger {
        SessionTrigger {
            expect: expect.to_string(),
            response: Secret::new(response),
            append_enter: true,
            repeat,
        }
    }

    #[test]
    fn session_trigger_matches_across_output_chunks_once() {
        let mut engine = TriggerEngine::new(&[trigger("Password:", "secret", false)]);
        assert!(engine.feed("Pass").is_empty());
        let replies = engine.feed("word:");
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].0.as_str(), "secret");
        assert!(replies[0].1);
        assert!(engine.feed("Password:").is_empty());
    }

    #[test]
    fn repeating_session_trigger_consumes_each_match() {
        let mut engine = TriggerEngine::new(&[trigger("continue?", "y", true)]);
        assert_eq!(engine.feed("continue?").len(), 1);
        assert!(engine.feed("unrelated output").is_empty());
        assert_eq!(engine.feed("continue?").len(), 1);
    }
}

/// Format a Unix timestamp as `YYYY-MM-DD HH:MM`.
pub fn format_mtime(ts: u32) -> String {
    // SFTP mtime is a Unix timestamp (UTC seconds). Render it in the machine's
    // *local* timezone so the displayed time matches the user's wall clock
    // (e.g. UTC+8) instead of showing UTC — which read 8 h early (#168).
    use chrono::{Local, TimeZone};
    let dt = Local
        .timestamp_opt(ts as i64, 0)
        .single()
        .unwrap_or_else(Local::now);
    dt.format("%Y-%m-%d %H:%M").to_string()
}

/// The canonical ZMODEM abort sequence: eight CAN (0x18) then eight BS (0x08).
/// Sending this makes the remote `sz`/`rz` give up so the session recovers (#76).
const ZMODEM_CANCEL: [u8; 16] = [
    0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08,
];

const PROMPT_SETUP_PREFIX: &str = "test -z \"$FISH_VERSION\"";
const PROMPT_SETUP_SUFFIX: &str = "__ms7'";
#[cfg(test)]
const PROMPT_SETUP_HISTORY_MARKER: &str = "__MEATSHELL_INTERNAL_SETUP_1";
const PROMPT_SETUP_DONE: &str = "\u{1b}]699;ready\u{07}";

// The setup command is typed into the remote shell, so it must fit one
// canonical tty line: macOS (BSD) caps that at MAX_CANON = 1024 bytes and
// silently drops the rest, including the final `\r`. A single body for both
// shells grew to ~1.3 KB with the zsh key bindings (#519); on macOS hosts
// the command was cut, never ran, its completion marker never came, and the
// terminal stayed hidden after "Last login" (#541). The probe already knows
// the shell, so each shell gets only its own part. Each part keeps its own
// runtime guard, so a shell swapped by an rc file just skips it.
macro_rules! prompt_setup_head {
    () => {
        "test -z \"$FISH_VERSION\" && eval '__msc(){ __c=\"$(fc -ln -1 2>/dev/null)\"; [ -n \"$__c\" ] && [ \"$__c\" != \"$__cl\" ] && { __cl=\"$__c\"; printf \"\\033]697;%s\\007\" \"$__c\"; }; }; __ms7(){ printf \"\\033]7;file://%s%s\\007\" \"$HOSTNAME\" \"$PWD\"; __msc; }; "
    };
}
macro_rules! prompt_setup_tail {
    () => {
        "__cl=\"$(fc -ln -1 2>/dev/null)\"; printf \"\\033]699;ready\\007\"; __ms7'"
    };
}
/// zsh: precmd hook plus default bindings for keys left unbound (#519).
const PROMPT_BODY_ZSH: &str = concat!(
    prompt_setup_head!(),
    "if [ -n \"$ZSH_VERSION\" ]; then autoload -Uz add-zsh-hook 2>/dev/null; add-zsh-hook precmd __ms7; for __mb in \"^[[H=beginning-of-line\" \"^[OH=beginning-of-line\" \"^[[1~=beginning-of-line\" \"^[[F=end-of-line\" \"^[OF=end-of-line\" \"^[[4~=end-of-line\" \"^[[3~=delete-char\" \"^[[2~=overwrite-mode\" \"^[[5~=beginning-of-buffer-or-history\" \"^[[6~=end-of-buffer-or-history\"; do for __mm in emacs viins; do case \"$(bindkey -M $__mm \"${__mb%%=*}\" 2>/dev/null)\" in *undefined-key) bindkey -M $__mm \"${__mb%%=*}\" \"${__mb#*=}\";; esac; done; done; unset __mb __mm; fi; ",
    prompt_setup_tail!()
);
/// bash: PROMPT_COMMAND hook, then drop the setup line from history.
const PROMPT_BODY_BASH: &str = concat!(
    prompt_setup_head!(),
    "if [ -n \"$BASH_VERSION\" ]; then PROMPT_COMMAND=\"declare -F __ms7 >/dev/null && __ms7${PROMPT_COMMAND:+;$PROMPT_COMMAND}\"; : __MEATSHELL_INTERNAL_SETUP_1; __md=\"$(history 2>/dev/null | { __md=\"\"; while read -r __mn __mr; do case \"$__mr\" in *\"__ms7()\"*\"PROMPT_COMMAND=\"*) __mn=\"${__mn%\\*}\"; __md=\"$__mn $__md\";; esac; done; printf \"%s\" \"$__md\"; })\"; for __mn in $__md; do history -d \"$__mn\" 2>/dev/null; done; unset __md __mn __mr; fi; ",
    prompt_setup_tail!()
);

/// Login shells that receive the prompt-integration setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptShell {
    Bash,
    Zsh,
}

impl PromptShell {
    fn setup_body(self) -> &'static str {
        match self {
            PromptShell::Bash => PROMPT_BODY_BASH,
            PromptShell::Zsh => PROMPT_BODY_ZSH,
        }
    }
}
// Keep complete reply markers out of the command itself. Some SSH wrappers
// echo the exec request (sometimes even expanding its backslash escapes).
const PROMPT_SHELL_PROBE: &[u8] = b"if [ -n \"$BASH_VERSION\" ]; then printf '__MEATSHELL_SHELL__:%s\\n' bash; elif [ -n \"$ZSH_VERSION\" ]; then printf '__MEATSHELL_SHELL__:%s\\n' zsh; else printf '__MEATSHELL_SHELL__:%s\\n' other; fi";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuxiliaryChannelKind {
    Resources,
    Processes,
    Gpu,
    SystemInfo,
}

impl AuxiliaryChannelKind {
    fn delay(self) -> std::time::Duration {
        match self {
            Self::Resources => std::time::Duration::from_millis(750),
            Self::Processes => std::time::Duration::from_millis(1500),
            // GPU before the one-shot system-info probe: live data is more
            // useful than lspci, and the probe stays last as before.
            Self::Gpu => std::time::Duration::from_millis(2300),
            Self::SystemInfo => std::time::Duration::from_millis(3100),
        }
    }

    fn next(self) -> Option<Self> {
        match self {
            Self::Resources => Some(Self::Processes),
            Self::Processes => Some(Self::Gpu),
            Self::Gpu => Some(Self::SystemInfo),
            Self::SystemInfo => None,
        }
    }
}

struct AuxiliaryStartup {
    pending: Option<AuxiliaryChannelKind>,
    in_progress: bool,
}

impl AuxiliaryStartup {
    fn new(enabled: bool) -> Self {
        Self {
            pending: enabled.then_some(AuxiliaryChannelKind::Resources),
            in_progress: false,
        }
    }

    fn pending(&self) -> Option<AuxiliaryChannelKind> {
        if self.in_progress {
            None
        } else {
            self.pending
        }
    }

    fn begin(&mut self) -> Option<AuxiliaryChannelKind> {
        let kind = self.pending()?;
        if self.in_progress {
            return None;
        }
        self.in_progress = true;
        Some(kind)
    }

    fn complete(&mut self) {
        if !self.in_progress {
            return;
        }
        self.pending = self.pending.and_then(AuxiliaryChannelKind::next);
        self.in_progress = false;
    }
}

const AUXILIARY_CHANNEL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

async fn auxiliary_timeout<F, T>(
    timeout: std::time::Duration,
    future: F,
) -> Result<T, tokio::time::error::Elapsed>
where
    F: std::future::Future<Output = T>,
{
    tokio::time::timeout(timeout, future).await
}

async fn open_auxiliary_channel(
    handle: &Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    command: &'static [u8],
    label: &'static str,
) -> Option<Channel<Msg>> {
    let operation = async {
        let channel = handle
            .lock()
            .await
            .channel_open_session()
            .await
            .with_context(|| format!("{label} channel open"))?;
        channel
            .exec(true, command)
            .await
            .with_context(|| format!("{label} exec"))?;
        Ok::<Channel<Msg>, anyhow::Error>(channel)
    };

    match auxiliary_timeout(AUXILIARY_CHANNEL_TIMEOUT, operation).await {
        Ok(Ok(channel)) => Some(channel),
        Ok(Err(error)) => {
            tracing::warn!("{label} startup failed: {error:#}");
            None
        }
        Err(_) => {
            tracing::warn!(
                "{label} startup timed out after {} ms",
                AUXILIARY_CHANNEL_TIMEOUT.as_millis()
            );
            None
        }
    }
}

/// Budget for the whole shell probe: open the channel, exec, read the answer.
/// The probe now follows the interactive shell (#644), but it still runs the
/// user's shell start-up files, and on slow cloud hosts the old 1 s budget
/// skipped shell integration for the whole session (#606). Hosts that answer
/// promptly are not slowed down by this.
const PROMPT_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// How long to keep draining for CHANNEL_CLOSE once the answer has arrived.
const PROMPT_PROBE_CLOSE_GRACE: std::time::Duration = std::time::Duration::from_millis(300);

/// Read the probe's answer: `Some(Some(shell))` for bash / zsh, `Some(None)`
/// for any other shell, `None` while the output is still inconclusive.
fn prompt_setup_supported(probe_output: &str) -> Option<Option<PromptShell>> {
    // A banner may run straight into the marker. Require printf's actual line
    // ending before accepting the value, even at an SSH packet boundary.
    probe_output.split_inclusive('\n').find_map(|line| {
        let (_, reply) = line.rsplit_once("__MEATSHELL_SHELL__:")?;
        match reply {
            "bash\n" | "bash\r\n" => Some(Some(PromptShell::Bash)),
            "zsh\n" | "zsh\r\n" => Some(Some(PromptShell::Zsh)),
            "other\n" | "other\r\n" => Some(None),
            _ => None,
        }
    })
}

/// A login script can print an arbitrarily long banner before the answer.
/// Only a partial marker needs to survive between reads (#606).
fn feed_prompt_probe(tail: &mut Vec<u8>, data: &[u8]) -> Option<Option<PromptShell>> {
    const OVERLAP: usize = b"__MEATSHELL_SHELL__:other\r\n".len() - 1;
    for chunk in data.chunks(256) {
        tail.extend_from_slice(chunk);
        if let Some(answer) = prompt_setup_supported(&String::from_utf8_lossy(tail)) {
            return Some(answer);
        }
        tail.drain(..tail.len().saturating_sub(OVERLAP));
    }
    None
}

async fn read_prompt_probe(
    messages: impl futures::Stream<Item = ChannelMsg>,
    deadline: tokio::time::Instant,
    session_id: &str,
) -> Option<PromptShell> {
    use futures::StreamExt;

    // Some servers reuse channel IDs aggressively, so still drain through
    // CHANNEL_CLOSE (even after EOF) before opening the PTY. Once the answer
    // is known the close only gets a short grace period: the overall deadline
    // is sized for a slow first exec (#606), not for a peer that never closes.
    let mut answer = None;
    let mut exec_rejected = false;
    let mut bytes_seen = 0usize;
    let mut timed_out = false;
    let mut wait_until = deadline;
    let mut messages = std::pin::pin!(messages);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    loop {
        let message = match tokio::time::timeout_at(wait_until, messages.next()).await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(_) => {
                timed_out = true;
                break;
            }
        };
        // Stderr can arrive in the middle of a split stdout marker.
        let (tail, data) = match message {
            ChannelMsg::Data { data } => (&mut stdout, data),
            ChannelMsg::ExtendedData { data, .. } => (&mut stderr, data),
            // exec(true, ...) queues the request. Its reply arrives here.
            ChannelMsg::Failure => {
                exec_rejected = true;
                continue;
            }
            ChannelMsg::Close => break,
            _ => continue,
        };
        bytes_seen += data.len();
        if !exec_rejected && answer.is_none() {
            answer = feed_prompt_probe(tail, &data);
            if answer.is_some() {
                wait_until =
                    deadline.min(tokio::time::Instant::now() + PROMPT_PROBE_CLOSE_GRACE);
            }
        }
    }
    if exec_rejected {
        tracing::warn!(
            "[SESSION_START] id={session_id} stage=shell-probe reason=exec-rejected bytes={bytes_seen}"
        );
        return None;
    }
    let marker = match answer {
        Some(Some(PromptShell::Bash)) => "bash",
        Some(Some(PromptShell::Zsh)) => "zsh",
        Some(None) => "other",
        None => "none",
    };
    if timed_out || answer.is_none() {
        let reason = match (timed_out, answer) {
            (true, Some(_)) => "close-timeout",
            (true, None) => "marker-timeout",
            _ => "missing-marker",
        };
        tracing::warn!(
            "[SESSION_START] id={session_id} stage=shell-probe reason={reason} marker={marker} bytes={bytes_seen}"
        );
    } else {
        tracing::info!(
            "[SESSION_START] id={session_id} stage=shell-probe marker={marker} bytes={bytes_seen}"
        );
    }
    answer.flatten()
}

/// Probe the login shell through a separate exec channel so unsupported shells
/// never see the long interactive prompt-integration command. In particular,
/// BusyBox ash (used by OpenWrt) ignores `PROMPT_COMMAND`; injecting into its
/// line editor only risks a visible partial command or continuation prompt.
async fn remote_supports_prompt_setup(
    handle: &Handle<ClientHandler>,
    session_id: &str,
) -> Option<PromptShell> {
    let deadline = tokio::time::Instant::now() + PROMPT_PROBE_TIMEOUT;
    let start = async {
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|_| "open-failed")?;
        channel
            .exec(true, PROMPT_SHELL_PROBE)
            .await
            .map_err(|_| "exec-failed")?;
        let _ = channel.eof().await;
        Ok(channel)
    };
    let channel = match tokio::time::timeout_at(deadline, start)
        .await
        .unwrap_or(Err("start-timeout"))
    {
        Ok(channel) => channel,
        Err(reason) => {
            tracing::warn!("[SESSION_START] id={session_id} stage=shell-probe reason={reason}");
            return None;
        }
    };
    let messages = futures::stream::unfold(channel, |mut channel| async move {
        let message = channel.wait().await?;
        Some((message, channel))
    });
    read_prompt_probe(messages, deadline, session_id).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZmodemDirection {
    /// Remote `sz` sends files; MeatShell receives them.
    Download,
    /// Remote `rz` receives files; MeatShell sends selected local files.
    Upload,
}

/// Identify the first hex ZMODEM handshake by its actual frame type. Remote
/// `sz` starts with ZRQINIT (`00`), while remote `rz` starts with ZRINIT (`01`).
/// Treating both as a receive operation made `rz` deadlock because each side
/// waited for the other to start sending (#308).
fn zmodem_direction(data: &[u8]) -> Option<ZmodemDirection> {
    data.windows(4).find_map(|window| {
        if window[0] != 0x18 || window[1] != b'B' {
            return None;
        }
        let high = zmodem_hex_nibble(window[2])?;
        let low = zmodem_hex_nibble(window[3])?;
        match (high << 4) | low {
            0 => Some(ZmodemDirection::Download),
            1 => Some(ZmodemDirection::Upload),
            _ => None,
        }
    })
}

fn zmodem_hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn line_start_before(text: &str, pos: usize) -> usize {
    text[..pos].rfind(['\r', '\n']).map(|i| i + 1).unwrap_or(0)
}

fn include_following_line_break(text: &str, mut pos: usize) -> usize {
    let bytes = text.as_bytes();
    if pos < bytes.len() && bytes[pos] == b'\r' {
        pos += 1;
        if pos < bytes.len() && bytes[pos] == b'\n' {
            pos += 1;
        }
    } else if pos < bytes.len() && bytes[pos] == b'\n' {
        pos += 1;
        if pos < bytes.len() && bytes[pos] == b'\r' {
            pos += 1;
        }
    }
    pos
}

#[cfg(test)]
fn prompt_setup_echo_end(text: &str, prefix_pos: usize) -> usize {
    if let Some(rel) = text[prefix_pos..].find(PROMPT_SETUP_SUFFIX) {
        return include_following_line_break(text, prefix_pos + rel + PROMPT_SETUP_SUFFIX.len());
    }
    let line_end = text[prefix_pos..]
        .find(['\r', '\n'])
        .map(|i| prefix_pos + i)
        .unwrap_or(text.len());
    include_following_line_break(text, line_end)
}

fn strip_prompt_setup_echo(text: &mut String, prefix_pos: usize, end_pos: usize) {
    let start = line_start_before(text, prefix_pos);
    let end = include_following_line_break(text, end_pos.min(text.len()));
    // The remote PTY has already echoed the hidden setup command and advanced
    // its cursor through that line. Removing the bytes outright leaves our
    // local vt100 parser at the old prompt column, so readline's later relative
    // backspaces repaint history commands beside one another (#289). Reset and
    // clear the current local row before feeding the final prompt that follows.
    text.replace_range(start..end, "\r\x1b[2K");
}

/// Remove a late-echoed prompt setup command when it arrives after the initial
/// suppression window. Some shells echo a long injected command only after the
/// first prompt has already been delivered, so the normal buffered path cannot
/// catch it (#266).
fn strip_late_prompt_setup_echo(text: &mut String) -> bool {
    let Some(prefix_pos) = text.find(PROMPT_SETUP_PREFIX) else {
        return false;
    };
    let Some(rel_end) = text[prefix_pos..].find(PROMPT_SETUP_SUFFIX) else {
        return false;
    };
    let end = prefix_pos + rel_end + PROMPT_SETUP_SUFFIX.len();
    strip_prompt_setup_echo(text, prefix_pos, end);
    true
}

fn strip_pending_prompt_setup_echo(text: &mut String, pending: &mut bool) -> bool {
    if !*pending || !strip_late_prompt_setup_echo(text) {
        return false;
    }
    *pending = false;
    true
}

/// Consume all buffered setup echo through the private completion marker.
/// The marker is emitted by the executed command, unlike its printable escaped
/// representation in the echoed input, so it remains reliable across zsh/ZLE
/// redraws, wrapping, and arbitrary chunk boundaries (#344).
fn take_after_prompt_setup_done(text: &mut String) -> Option<String> {
    let marker = text.find(PROMPT_SETUP_DONE)?;
    let tail = text.split_off(marker + PROMPT_SETUP_DONE.len());
    text.clear();
    Some(tail)
}

fn bound_prompt_setup_echo(text: &mut String) {
    const KEEP_CHARS: usize = 64;
    const MAX_BUFFER: usize = 64 * 1024;
    if text.len() <= MAX_BUFFER {
        return;
    }
    // Everything before the completion marker is private setup echo. Retain a
    // short suffix only so a marker split across channel chunks still matches.
    let mut tail: String = text.chars().rev().take(KEEP_CHARS).collect();
    tail = tail.chars().rev().collect();
    *text = tail;
}

/// How long output stays hidden waiting for the setup's OSC 699 marker
/// before it is released anyway (#524).
const PROMPT_SETUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Give up waiting for the OSC 699 completion marker and return everything
/// buffered so far, minus our own setup echo (#524).
///
/// The setup is injected after the first non-empty output, which on many
/// hosts is only the `Last login:` banner printed before the login shell's rc
/// files run. If those rc files flush or consume pending input, `exec` another
/// program, or run a menu, the setup never executes, the marker never comes,
/// and every later byte — prompt and keystroke echo included — used to be
/// buffered forever, leaving a frozen terminal.
///
/// If the echo hasn't arrived (or arrived only partly), `late_pending` is
/// armed so the normal output path still strips it when it shows up.
fn release_prompt_setup_buffer(buf: &mut String, late_pending: &mut bool) -> String {
    let mut text = std::mem::take(buf);
    *late_pending = !strip_late_prompt_setup_echo(&mut text);
    text
}

/// Drop a completion marker that arrives after suppression already ended.
fn strip_prompt_setup_done(text: &mut String) {
    if text.contains(PROMPT_SETUP_DONE) {
        *text = text.replace(PROMPT_SETUP_DONE, "");
    }
}

/// How long the shell must stay quiet after its last output before the setup
/// command is typed (#524). The first output is often only the `Last login:`
/// banner, printed before the login shell's rc files run; typing then hands
/// our command to whatever those rc files start (a menu, `read`, a bastion
/// host picker) instead of to the shell's line editor.
const PROMPT_SETUP_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// Keep `line` equal to the text after the last newline seen so far, i.e. the
/// row the remote cursor is on, bounded so a newline-free stream can't grow it.
fn track_current_line(line: &mut String, chunk: &str) {
    match chunk.rfind('\n') {
        Some(pos) => {
            line.clear();
            line.push_str(&chunk[pos + 1..]);
        }
        None => line.push_str(chunk),
    }
    const MAX_LINE: usize = 4096;
    if line.len() > MAX_LINE {
        let mut cut = line.len() - MAX_LINE / 4;
        while !line.is_char_boundary(cut) {
            cut += 1;
        }
        line.drain(..cut);
    }
}

/// Printable text of one terminal row: CSI / OSC / other escape sequences and
/// control characters removed, and only what follows the last carriage return
/// (a redraw overwrites the row from column 0).
fn visible_line_text(raw: &str) -> String {
    let raw = raw.rsplit('\r').next().unwrap_or("");
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    // CSI: parameters/intermediates until a final byte @..~
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') | Some('P') | Some('_') | Some('^') => {
                    // OSC / DCS / APC / PM: until BEL or ST (ESC \)
                    while let Some(c) = chars.next() {
                        if c == '\u{07}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Whether the row the cursor is on looks like an idle shell prompt that can
/// safely receive the setup command (#524). An empty row means the shell (or
/// an rc file) is still working. A question must never be answered by our
/// command: rows ending in `:` / `?` (`Password:`, `Select [1-3]:`), or in
/// `)` / `]` like `Activate env (y/n)` / `cd to workdir [Y/n]`, and any row
/// offering y/n or yes/no, as interactive login scripts do (#542). Failing
/// this check only costs shell integration until a real prompt shows.
fn ready_for_prompt_setup(current_line: &str) -> bool {
    let text = visible_line_text(current_line);
    let text = text.trim_end();
    if text.is_empty() || text.ends_with([':', '?', '：', '？', ')', ']', '）', '】']) {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    !(lower.contains("y/n") || lower.contains("yes/no"))
}

/// What input typed before the setup went out means for injecting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreSetupInput {
    /// An automatic terminal reply (cursor position, device attributes,
    /// focus in/out, OSC): not the user, changes nothing.
    TerminalReply,
    /// The user is editing a line (text, arrows, Backspace): hold the setup
    /// back so it never lands in the middle of their input.
    Editing,
    /// Enter, Ctrl+C or Ctrl+D ended the line; the setup may go out once the
    /// shell is idle at a prompt again.
    Submitted,
}

fn classify_pre_setup_input(bytes: &[u8]) -> PreSetupInput {
    if bytes.iter().any(|&b| matches!(b, b'\r' | b'\n' | 0x03 | 0x04)) {
        return PreSetupInput::Submitted;
    }
    let is_reply = match bytes {
        [0x1b, b']', ..] => true,                       // OSC reply (colours)
        [0x1b, b'[', b'I'] | [0x1b, b'[', b'O'] => true, // focus in / out
        [0x1b, b'[', rest @ ..] => {
            // CPR `ESC [ r ; c R` and device attributes `ESC [ ? … c` / `ESC [ > … c`.
            let (last, body) = match rest.split_last() {
                Some((last, body)) => (*last, body),
                None => (0, &[][..]),
            };
            let params = body.strip_prefix(b"?").or_else(|| body.strip_prefix(b">")).unwrap_or(body);
            (last == b'R' || last == b'c')
                && !params.is_empty()
                && params.iter().all(|&b| b.is_ascii_digit() || b == b';')
        }
        _ => false,
    };
    if is_reply {
        PreSetupInput::TerminalReply
    } else {
        PreSetupInput::Editing
    }
}

/// Find a meatshell command-capture sequence (`ESC ] 697 ; <command> BEL|ST`)
/// emitted by the shell hook (#113). Returns the command text and the byte
/// range of the whole escape sequence, so the caller can strip it before the
/// text is rendered. An incomplete sequence (terminator not yet received)
/// yields `None` — vt100 buffers it and the next chunk completes it.
pub fn extract_osc_command(text: &str) -> Option<(String, std::ops::Range<usize>)> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] != 0x1b || bytes[i + 1] != b']' {
            i += 1;
            continue;
        }
        let seq_start = i;
        let osc_start = i + 2;
        i += 2;
        // Scan for BEL (0x07) or ST (ESC \).
        let mut end = i;
        let mut term_len = 0;
        while end < bytes.len() {
            if bytes[end] == 0x07 {
                term_len = 1;
                break;
            } else if bytes[end] == 0x1b && end + 1 < bytes.len() && bytes[end + 1] == b'\\' {
                term_len = 2;
                break;
            }
            end += 1;
        }
        if end >= bytes.len() {
            break; // incomplete — leave it for the next chunk
        }
        if let Ok(content) = std::str::from_utf8(&bytes[osc_start..end]) {
            if let Some(cmd) = content.strip_prefix("697;") {
                return Some((cmd.to_string(), seq_start..end + term_len));
            }
        }
        i = end + term_len;
    }
    None
}

async fn kill_remote_process(
    handle: Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    pid: u32,
    root_password: Option<crate::config::Secret>,
) -> ProcessKillResult {
    use zeroize::Zeroize as _;

    let privileged = root_password.is_some();
    let stage = Arc::new(std::sync::atomic::AtomicU8::new(0));
    let operation_stage = stage.clone();
    let operation = async move {
        let started = std::time::Instant::now();
        tracing::warn!("[PROC_KILL] pid={pid} privileged={privileged} stage=open-channel begin");
        let mut channel = handle
            .lock()
            .await
            .channel_open_session()
            .await
            .context("open process-control channel")?;
        operation_stage.store(1, std::sync::atomic::Ordering::Relaxed);
        tracing::warn!(
            "[PROC_KILL] pid={pid} stage=open-channel ok elapsed_ms={}",
            started.elapsed().as_millis()
        );
        if privileged {
            // `sudo` authentication is commonly configured by PAM to require a
            // controlling terminal. Disable echo at the SSH PTY level so the
            // password can never be reflected into channel output or logs.
            channel
                .request_pty(true, "xterm", 80, 24, 0, 0, &[(russh::Pty::ECHO, 0)])
                .await
                .context("request process-control terminal")?;
            operation_stage.store(2, std::sync::atomic::Ordering::Relaxed);
            tracing::warn!(
                "[PROC_KILL] pid={pid} stage=request-pty ok echo=off elapsed_ms={}",
                started.elapsed().as_millis()
            );
        }
        let command = process_kill_command(pid, privileged);
        channel
            .exec(true, command.as_bytes())
            .await
            .context("execute process-control command")?;
        operation_stage.store(3, std::sync::atomic::Ordering::Relaxed);
        tracing::warn!(
            "[PROC_KILL] pid={pid} stage=exec-sudo ok elapsed_ms={} waiting_for_password_prompt={privileged}",
            started.elapsed().as_millis()
        );
        if !privileged {
            channel
                .eof()
                .await
                .context("finish process-control input")?;
        }

        let mut response = String::new();
        let mut password_sent = !privileged;
        let prompt_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        let exit_status = loop {
            let msg = if !password_sent {
                match tokio::time::timeout_at(prompt_deadline, channel.wait()).await {
                    Ok(msg) => msg,
                    Err(_) => {
                        tracing::warn!(
                            "[PROC_KILL] pid={pid} stage=wait-password-prompt timeout; sending password fallback"
                        );
                        if let Some(password) = root_password.as_ref() {
                            let mut input = password.as_str().as_bytes().to_vec();
                            input.push(b'\r');
                            let sent = channel.data(&input[..]).await;
                            input.zeroize();
                            sent.context("write root password after prompt timeout")?;
                        }
                        password_sent = true;
                        operation_stage.store(5, std::sync::atomic::Ordering::Relaxed);
                        continue;
                    }
                }
            } else {
                channel.wait().await
            };
            let Some(msg) = msg else { break 1 };
            match msg {
                // ExitStatus is the authoritative completion result. Some SSH
                // servers keep a PTY channel open and never promptly follow it
                // with Close, so waiting beyond this point causes a false timeout.
                ChannelMsg::ExitStatus {
                    exit_status: status,
                } => {
                    operation_stage.store(6, std::sync::atomic::Ordering::Relaxed);
                    tracing::warn!(
                        "[PROC_KILL] pid={pid} stage=exit-status status={status} elapsed_ms={}",
                        started.elapsed().as_millis()
                    );
                    break status;
                }
                ChannelMsg::Close => {
                    tracing::warn!(
                        "[PROC_KILL] pid={pid} stage=channel-close without-exit-status elapsed_ms={}",
                        started.elapsed().as_millis()
                    );
                    break 1;
                }
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    let text = String::from_utf8_lossy(&data);
                    let safe = process_control_log_text(
                        &text,
                        root_password.as_ref().map(|secret| secret.as_str()),
                    );
                    if !safe.is_empty() {
                        tracing::warn!("[PROC_KILL] pid={pid} stage=remote-output text={safe:?}");
                    }
                    if response.len() < 1024 {
                        response.push_str(&text);
                        response.truncate(response.len().min(1024));
                    }
                    if !password_sent && looks_like_sudo_password_prompt(&text) {
                        tracing::warn!(
                            "[PROC_KILL] pid={pid} stage=password-prompt detected; submitting secret"
                        );
                        if let Some(password) = root_password.as_ref() {
                            let mut input = password.as_str().as_bytes().to_vec();
                            input.push(b'\r');
                            let sent = channel.data(&input[..]).await;
                            input.zeroize();
                            sent.context("write root password after prompt")?;
                        }
                        password_sent = true;
                        operation_stage.store(5, std::sync::atomic::Ordering::Relaxed);
                        tracing::warn!(
                            "[PROC_KILL] pid={pid} stage=password-submitted elapsed_ms={}",
                            started.elapsed().as_millis()
                        );
                    }
                }
                _ => {}
            }
        };
        anyhow::Ok((exit_status, response))
    };

    let result = match tokio::time::timeout(std::time::Duration::from_secs(15), operation).await {
        Ok(Ok((0, _))) => ProcessKillResult {
            success: true,
            message: format!("{} PID {pid}", t("已发送 SIGTERM：", "SIGTERM sent to")),
        },
        Ok(Ok((_, response))) if privileged => ProcessKillResult {
            success: false,
            message: process_kill_failure_message(&response, true),
        },
        Ok(Ok((_, response))) => ProcessKillResult {
            success: false,
            message: process_kill_failure_message(&response, false),
        },
        Ok(Err(err)) => ProcessKillResult {
            success: false,
            message: format!(
                "{}: {err}",
                t("结束进程失败", "Failed to terminate process")
            ),
        },
        Err(_) => {
            let stage =
                process_control_stage_name(stage.load(std::sync::atomic::Ordering::Relaxed));
            tracing::warn!("[PROC_KILL] pid={pid} result=timeout stage={stage}");
            ProcessKillResult {
                success: false,
                message: format!(
                    "{} ({stage})",
                    t(
                        "结束进程超时，诊断已写入 error.log",
                        "Timed out; diagnostics were written to error.log"
                    )
                ),
            }
        }
    };
    tracing::warn!(
        "[PROC_KILL] pid={pid} result={} message={:?}",
        if result.success { "success" } else { "failure" },
        result.message
    );
    result
}

fn process_control_stage_name(stage: u8) -> &'static str {
    match stage {
        0 => "open-channel",
        1 => "request-pty",
        2 => "exec-sudo",
        3 => "wait-password-prompt",
        5 => "wait-exit-status",
        6 => "completed",
        _ => "unknown",
    }
}

fn looks_like_sudo_password_prompt(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("password") || lower.contains("密码")
}

fn process_control_log_text(text: &str, password: Option<&str>) -> String {
    let mut safe = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>();
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        safe = safe.replace(password, "[REDACTED]");
    }
    safe.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(512)
        .collect()
}

fn process_kill_failure_message(response: &str, privileged: bool) -> String {
    let detail = response
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !detail.is_empty() {
        return format!("{}: {detail}", t("结束失败", "Failed to terminate process"));
    }
    if privileged {
        t(
            "结束失败：服务器未返回具体的 sudo/PAM 错误",
            "Failed: the server returned no specific sudo/PAM error",
        )
        .to_string()
    } else {
        t(
            "结束失败：进程已退出或无权操作",
            "Failed: the process exited or permission was denied",
        )
        .to_string()
    }
}

fn process_kill_command(pid: u32, privileged: bool) -> String {
    if privileged {
        // `sudo` authenticates the connected account, matching what users run
        // manually. `su root` instead asks for the root account password, which
        // is commonly locked even when the user is an authorised sudoer.
        format!("LC_ALL=C sudo -S -p 'Password:' -- kill -TERM {pid}")
    } else {
        format!("kill -TERM {pid}")
    }
}

/// Entry point: spawn a session on the shared tokio runtime.
///
/// `initial_cols` / `initial_rows` are the PTY dimensions to request when
/// opening the channel. Slint fires a `terminal-resize` callback very shortly
/// after the tab becomes active; passing the best-known size here avoids the
/// remote shell starting at a stale 80×24 and sending an extra SIGWINCH.
///
/// Returns a [`SessionHandle`] for the UI + an [`UnboundedReceiver`] the UI
/// should drain on the Slint event loop.
pub fn spawn_session(
    runtime: &tokio::runtime::Handle,
    tab_id: String,
    session: Session,
    jump: Vec<Session>,
    initial_cols: u32,
    initial_rows: u32,
    process_detail: bool,
) -> (SessionHandle, UnboundedReceiver<SessionEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<SessionCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<SessionEvent>();

    let evt_tx_for_task = evt_tx.clone();
    let join = runtime.spawn(async move {
        if let Err(err) = run_session(
            session,
            jump,
            cmd_rx,
            evt_tx_for_task.clone(),
            initial_cols,
            initial_rows,
            process_detail,
        )
        .await
        {
            tracing::warn!("ssh session ended with error: {err:#}");
            let _ = evt_tx_for_task.send(SessionEvent::Closed(format!("{err:#}")));
        }
    });

    (
        SessionHandle {
            tab_id,
            commands: cmd_tx,
            join,
        },
        evt_rx,
    )
}

struct RuntimeForward {
    info: RuntimeTunnelInfo,
    task: Option<JoinHandle<()>>,
    forward: PortForward,
}

type RemoteForwardMap = Arc<std::sync::Mutex<std::collections::HashMap<u32, (String, u16)>>>;

fn normalized_bind_addr(f: &PortForward) -> String {
    let bind = f.bind_addr.trim();
    if bind.is_empty() {
        "127.0.0.1".to_string()
    } else {
        bind.to_string()
    }
}

fn tunnel_label(f: &PortForward) -> String {
    if !f.name.trim().is_empty() {
        return f.name.trim().to_string();
    }
    match f.kind.as_str() {
        "local" => format!("-L {}:{}", normalized_bind_addr(f), f.bind_port),
        "remote" => format!("-R {}:{}", normalized_bind_addr(f), f.bind_port),
        "dynamic" => format!("-D {}:{}", normalized_bind_addr(f), f.bind_port),
        _ => format!("{} {}:{}", f.kind, normalized_bind_addr(f), f.bind_port),
    }
}

fn tunnel_info(id: String, f: &PortForward, active: bool, status: &str) -> RuntimeTunnelInfo {
    RuntimeTunnelInfo {
        id,
        name: tunnel_label(f),
        kind: f.kind.clone(),
        bind_addr: normalized_bind_addr(f),
        bind_port: f.bind_port,
        host: f.host.trim().to_string(),
        host_port: f.host_port,
        active,
        status: status.to_string(),
    }
}

fn emit_tunnel_update(
    forwards: &std::collections::HashMap<String, RuntimeForward>,
    events: &UnboundedSender<SessionEvent>,
) {
    let mut rows: Vec<RuntimeTunnelInfo> = forwards.values().map(|f| f.info.clone()).collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let _ = events.send(SessionEvent::TunnelUpdate(rows));
}

fn start_runtime_forward(
    handle: Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    id: String,
    forward: PortForward,
    events: &UnboundedSender<SessionEvent>,
) -> RuntimeForward {
    let info = tunnel_info(id, &forward, true, t("运行中", "running"));
    let task = match forward.kind.as_str() {
        "local" => Some(crate::tunnel::spawn_local(
            handle,
            info.bind_addr.clone(),
            info.bind_port,
            info.host.clone(),
            info.host_port,
            events.clone(),
        )),
        "dynamic" => Some(crate::tunnel::spawn_dynamic(
            handle,
            info.bind_addr.clone(),
            info.bind_port,
            events.clone(),
        )),
        _ => None,
    };
    RuntimeForward {
        info,
        task,
        forward,
    }
}

async fn start_remote_forward(
    handle: &Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    targets: &RemoteForwardMap,
    id: String,
    forward: PortForward,
    events: &UnboundedSender<SessionEvent>,
) -> RuntimeForward {
    let mut info = tunnel_info(id, &forward, false, t("启动失败", "failed"));
    let port = forward.bind_port as u32;
    let bind = info.bind_addr.clone();
    let duplicate = targets.lock().unwrap().contains_key(&port);
    if duplicate {
        let _ = events.send(SessionEvent::Output(format!(
            "\r\n[meatshell] -R {bind}:{port} {}\r\n",
            t(
                "远程监听端口已被另一个转发使用",
                "remote listen port is already in use"
            )
        )));
    } else {
        // Register before requesting the listener: a fast incoming connection
        // can arrive as soon as the server accepts the request.
        targets
            .lock()
            .unwrap()
            .insert(port, (forward.host.clone(), forward.host_port));
        match handle.lock().await.tcpip_forward(bind.clone(), port).await {
            Ok(_) => {
                info.active = true;
                info.status = t("运行中", "running").to_string();
                let _ = events.send(SessionEvent::Output(format!(
                    "\r\n[meatshell] -R {bind}:{port} → {}:{}\r\n",
                    forward.host, forward.host_port
                )));
            }
            Err(error) => {
                targets.lock().unwrap().remove(&port);
                let _ = events.send(SessionEvent::Output(format!(
                    "\r\n[meatshell] -R {bind}:{port} 请求失败 / request failed: {error}\r\n"
                )));
            }
        }
    }
    RuntimeForward {
        info,
        task: None,
        forward,
    }
}

async fn stop_runtime_forward(
    entry: &mut RuntimeForward,
    handle: &Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    targets: &RemoteForwardMap,
    events: &UnboundedSender<SessionEvent>,
) -> bool {
    if !entry.info.active {
        return true;
    }
    if entry.forward.kind == "remote" {
        let bind = entry.info.bind_addr.clone();
        let port = entry.info.bind_port as u32;
        if let Err(error) = handle
            .lock()
            .await
            .cancel_tcpip_forward(bind.clone(), port)
            .await
        {
            let _ = events.send(SessionEvent::Output(format!(
                "\r\n[meatshell] -R {bind}:{port} 取消失败 / cancel failed: {error}\r\n"
            )));
            return false;
        }
        targets.lock().unwrap().remove(&port);
    }
    if let Some(task) = entry.task.take() {
        task.abort();
    }
    entry.info.active = false;
    entry.info.status = t("已停止", "stopped").to_string();
    true
}

/// Open an SSH transport to the session's host (directly or via a SOCKS5 / HTTP
/// proxy) and return the russh handle, ready for authentication. Factored out so
/// the keyboard-interactive fallback can reconnect on a *fresh* handle — russh
/// hangs if a second auth method is attempted on a handle whose first attempt
/// already failed (#86).
async fn connect_ssh(
    session: &Session,
    jump: &[Session],
    config: Arc<client::Config>,
    events: &UnboundedSender<SessionEvent>,
) -> Result<(
    Handle<ClientHandler>,
    Vec<Handle<ClientHandler>>,
    RemoteForwardMap,
    X11RuntimeState,
)> {
    let remote_forwards: RemoteForwardMap =
        Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let x11_state = X11RuntimeState::default();
    let handler = ClientHandler {
        host: session.host.clone(),
        port: session.port,
        remote_forwards: remote_forwards.clone(),
        x11_state: x11_state.clone(),
        events: events.clone(),
        host_key_wait: HostKeyWait::default(),
    };
    let addr = format!("{}:{}", session.host, session.port);

    // SSH jump host (bastion): connect + authenticate the jump session, then open
    // a direct-tcpip channel through it to this host and run the SSH handshake
    // over that tunnel. The returned jump handle must be kept alive for the whole
    // session (the tunnel lives on it) (#211).
    if let Some(j) = jump.first() {
        let _ = events.send(SessionEvent::Status(format!(
            "{} {}@{} → {}",
            t("经跳板机连接", "via jump host"),
            j.user,
            j.host,
            addr
        )));
        let (handle, jump_handle) =
            connect_target_via_jump(jump, &session.host, session.port, config, handler, events)
                .await
                .with_context(|| format!("connect {} via jump failed", addr))?;
        return Ok((handle, jump_handle, remote_forwards, x11_state));
    }

    let handle = connect_direct_ssh(session, config, handler, events).await?;
    Ok((handle, Vec::new(), remote_forwards, x11_state))
}

/// The shell and SFTP use identical network deadlines and host-key handling.
pub(crate) async fn connect_direct_ssh<H>(
    session: &Session,
    config: Arc<client::Config>,
    handler: H,
    events: &UnboundedSender<SessionEvent>,
) -> Result<Handle<H>>
where
    H: HandshakeHandler + Send + 'static,
    H::Error: std::error::Error + Send + Sync + 'static,
{
    let addr = format!("{}:{}", session.host, session.port);
    let stream = match crate::ssh::proxy::resolve(&session.proxy) {
        Some(p) => {
            let _ = events.send(SessionEvent::Status(format!(
                "{} {} → {}",
                t("经代理连接", "via proxy"),
                crate::ssh::proxy::describe(&p),
                addr
            )));
            network_stage(
                &format!("proxy connect to {addr}"),
                crate::ssh::proxy::connect(&p, &session.host, session.port),
            )
            .await?
        }
        None => network_stage(
            &format!("TCP connect to {addr}"),
            tokio::net::TcpStream::connect((session.host.as_str(), session.port)),
        )
        .await?,
    };
    let stage = format!("SSH handshake to {addr}");
    let _ = events.send(SessionEvent::Status(stage.clone()));
    connect_ssh_stream(config, stream, handler, &stage).await
}

/// Outcome of authenticating an SSH session, so callers can distinguish a user
/// cancel from a credential rejection and word the status line accordingly.
pub(crate) enum AuthResult {
    Success,
    Cancelled,
    Failed,
}

/// Authenticate an already-connected SSH handle using the session's method,
/// prompting for missing credentials and supporting explicit / fallback
/// `keyboard-interactive` auth (#86, #249). Shared by the shell, SFTP and
/// jump-host paths. On the keyboard-interactive fallback it reconnects, updating
/// both `handle` and `jump_handle` in place so the caller keeps the live tunnel.
pub(crate) async fn authenticate_session(
    handle: &mut Handle<ClientHandler>,
    jump_handle: &mut Vec<Handle<ClientHandler>>,
    remote_forwards: &mut RemoteForwardMap,
    x11_state: &mut X11RuntimeState,
    session: &Session,
    jump: &[Session],
    config: Arc<client::Config>,
    events: &UnboundedSender<SessionEvent>,
) -> Result<AuthResult> {
    // A wrong saved password used to end the session with "authentication
    // failed". Password-style logins ask once more (#645): the user gets a
    // fresh prompt, a fresh handle (russh cannot retry on one whose attempt
    // already failed, #86) and a second chance. A refusal of the second
    // attempt is the final answer.
    let mut retrying_password = false;
    let authed = loop {
        let (user, password) = if retrying_password {
            match prompt_password_again(session, events).await {
                Some(password) => (session.user.trim().to_string(), password),
                None => return Ok(AuthResult::Cancelled),
            }
        } else {
            match resolve_credentials(session, events).await {
                Some(c) => c,
                None => return Ok(AuthResult::Cancelled),
            }
        };

        let _ = events.send(SessionEvent::Status(format!(
            "{} {}@{}:{}",
            t("正在认证", "Authenticating"),
            user,
            session.host,
            session.port
        )));

        let ok = match session.auth {
            AuthMethod::Password => {
                let mut ok = network_stage(
                    &format!("password authentication at {}:{}", session.host, session.port),
                    handle.authenticate_password(&user, password.as_str()),
                )
                .await?
                .success();
                if !ok {
                    // russh can't switch auth methods on a handle whose first attempt
                    // already failed (it hangs), so reconnect on a fresh handle before
                    // trying keyboard-interactive (#86).
                    disconnect_ssh(handle, "authentication fallback").await;
                    let (h, jh, targets, x11) =
                        Box::pin(connect_ssh(session, jump, config.clone(), events)).await?;
                    *handle = h;
                    *jump_handle = jh;
                    *remote_forwards = targets;
                    *x11_state = x11;
                    ok = keyboard_interactive_auth(
                        handle,
                        &user,
                        password.as_str(),
                        &session.id,
                        &session.host,
                        events,
                    )
                    .await
                    .context("keyboard-interactive auth failed")?;
                }
                ok
            }
            AuthMethod::KeyboardInteractive => keyboard_interactive_auth(
                handle,
                &user,
                password.as_str(),
                &session.id,
                &session.host,
                events,
            )
            .await
            .context("keyboard-interactive auth failed")?,
            AuthMethod::Key => {
                // An encrypted private key needs its passphrase; we reuse the
                // session's password field for it (empty = unencrypted key) (#90).
                let pass = password.as_str();
                let keypair = load_session_private_key(session, pass)?;
                let hash = rsa_hash(handle, keypair.algorithm().is_rsa()).await;
                let key_with_hash = PrivateKeyWithHashAlg::new(Arc::new(keypair), hash);
                network_stage(
                    &format!("public-key authentication at {}:{}", session.host, session.port),
                    handle.authenticate_publickey(&user, key_with_hash),
                )
                .await?
                .success()
            }
            AuthMethod::Agent => agent_auth(handle, &user, session, events).await?,
        };
        if ok {
            break true;
        }
        // Only a password-style login can be retried with another password;
        // a key or agent refusal is final.
        if retrying_password
            || !matches!(
                session.auth,
                AuthMethod::Password | AuthMethod::KeyboardInteractive
            )
        {
            break false;
        }
        retrying_password = true;
        let _ = events.send(SessionEvent::Status(format!(
            "{} {}@{}",
            t(
                "认证失败，请重新输入密码",
                "Authentication failed, enter the password again"
            ),
            session.user.trim(),
            session.host
        )));
        // The failed attempt left this handle unusable for another method.
        disconnect_ssh(handle, "authentication retry").await;
        let (h, jh, targets, x11) =
            Box::pin(connect_ssh(session, jump, config.clone(), events)).await?;
        *handle = h;
        *jump_handle = jh;
        *remote_forwards = targets;
        *x11_state = x11;
    };

    if authed {
        Ok(AuthResult::Success)
    } else {
        Ok(AuthResult::Failed)
    }
}

/// Ask for a password again after an authentication failure (#645), ignoring
/// whatever was stored. `None` means the user cancelled the prompt.
async fn prompt_password_again(
    session: &Session,
    events: &UnboundedSender<SessionEvent>,
) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    events
        .send(SessionEvent::CredentialPrompt {
            session_id: session.id.clone(),
            host: session.host.clone(),
            user: session.user.trim().to_string(),
            need_user: false,
            need_password: true,
            responder: CredentialResponder::new(tx),
        })
        .ok()?;
    match rx.await {
        Ok(Some((_user, password, _remember))) => Some(password),
        _ => None,
    }
}

/// Log in with keys held by the user's SSH agent (#528); see `agent::login`.
pub(crate) async fn agent_auth<H: Handler>(
    handle: &mut Handle<H>,
    user: &str,
    session: &Session,
    events: &UnboundedSender<SessionEvent>,
) -> Result<bool> {
    let mut agent = super::agent::Agent::connect().await?;
    let _ = events.send(SessionEvent::Status(format!(
        "{} {}@{}:{}",
        t(
            "正在通过 SSH Agent 认证（如 Bitwarden 弹出确认，请批准）",
            "Authenticating with the SSH agent (approve the login if Bitwarden asks)",
        ),
        user,
        session.host,
        session.port
    )));
    super::agent::login(handle, user, &mut agent)
        .await
        .with_context(|| format!("SSH agent authentication at {}:{}", session.host, session.port))
}

/// Connect + authenticate a jump/bastion session, open a `direct-tcpip` channel
/// to `target_host:target_port`, and run the target's SSH handshake over it.
/// Returns the target handle plus all ancestor handles, outermost first. Keep
/// every ancestor alive until the target session closes; close in reverse order.
pub(crate) async fn connect_target_via_jump<H>(
    chain: &[Session],
    target_host: &str,
    target_port: u16,
    config: Arc<client::Config>,
    handler: H,
    events: &UnboundedSender<SessionEvent>,
) -> Result<(Handle<H>, Vec<Handle<ClientHandler>>)>
where
    H: HandshakeHandler + Send + 'static,
    H::Error: std::error::Error + Send + Sync + 'static,
{
    let (jump, ancestors) = chain.split_first().context("empty SSH jump chain")?;
    // Connect to this hop through its ancestors. Keep every transport alive,
    // including replacement transports created by keyboard-interactive fallback.
    // `Box::pin` breaks the async recursion (connect_ssh → jump → connect_ssh).
    let (mut jhandle, mut ancestors_alive, mut jump_forwards, mut jump_x11) =
        Box::pin(connect_ssh(jump, ancestors, config.clone(), events))
            .await
            .with_context(|| format!("connect jump host {}:{} failed", jump.host, jump.port))?;
    match authenticate_session(
        &mut jhandle,
        &mut ancestors_alive,
        &mut jump_forwards,
        &mut jump_x11,
        jump,
        ancestors,
        config.clone(),
        events,
    )
    .await?
    {
        AuthResult::Success => {}
        AuthResult::Cancelled => {
            return Err(anyhow!(t("跳板机登录已取消", "jump host login cancelled")))
        }
        AuthResult::Failed => {
            return Err(anyhow!(t(
                "跳板机认证失败",
                "jump host authentication failed"
            )))
        }
    }
    let stage = format!(
        "open jump tunnel {}:{} → {target_host}:{target_port}",
        jump.host, jump.port
    );
    let _ = events.send(SessionEvent::Status(stage.clone()));
    let channel = network_stage(
        &stage,
        jhandle.channel_open_direct_tcpip(
            target_host.to_string(),
            target_port as u32,
            "127.0.0.1".to_string(),
            0,
        ),
    )
    .await?;
    let stage = format!(
        "SSH handshake to {target_host}:{target_port} via jump {}:{}",
        jump.host, jump.port
    );
    let _ = events.send(SessionEvent::Status(stage.clone()));
    let handle = connect_ssh_stream(config, channel.into_stream(), handler, &stage).await?;
    ancestors_alive.push(jhandle);
    Ok((handle, ancestors_alive))
}

// Key-exchange algorithms offered to the server, strongest first. This is the
// russh default set PLUS the ecdh-sha2-nistp* curves and the legacy
// diffie-hellman-group{14,1}-sha1 exchanges appended as last-resort fallbacks, so
// we can still reach old servers / network gear that only speak SHA-1 KEX and
// otherwise fail with "No common algorithm" (#172). Modern servers still pick a
// strong algorithm because the client's order decides and SHA-1 is last.
pub(crate) const COMPAT_KEX: &[russh::kex::Name] = &[
    russh::kex::CURVE25519,
    russh::kex::CURVE25519_PRE_RFC_8731,
    russh::kex::DH_G16_SHA512,
    russh::kex::DH_G14_SHA256,
    russh::kex::ECDH_SHA2_NISTP256,
    russh::kex::ECDH_SHA2_NISTP384,
    russh::kex::ECDH_SHA2_NISTP521,
    russh::kex::DH_G14_SHA1, // legacy fallback
    russh::kex::DH_G1_SHA1,  // legacy fallback
    // Keep the OpenSSH ext-info / strict-kex markers so modern servers still
    // negotiate ext-info and strict kex (mirrors russh's default tail).
    russh::kex::EXTENSION_SUPPORT_AS_CLIENT,
    russh::kex::EXTENSION_SUPPORT_AS_SERVER,
    russh::kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
    russh::kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
];

// Ciphers offered to the server, strongest first: russh's AEAD/CTR defaults plus
// the legacy CBC ciphers appended for old servers that only support CBC (#172).
pub(crate) const COMPAT_CIPHER: &[russh::cipher::Name] = &[
    russh::cipher::CHACHA20_POLY1305,
    russh::cipher::AES_256_GCM,
    russh::cipher::AES_256_CTR,
    russh::cipher::AES_192_CTR,
    russh::cipher::AES_128_CTR,
    russh::cipher::AES_256_CBC,    // legacy fallback
    russh::cipher::AES_192_CBC,    // legacy fallback
    russh::cipher::AES_128_CBC,    // legacy fallback
    russh::cipher::TRIPLE_DES_CBC, // legacy fallback
];

// MACs offered to the server, strongest first: russh's default set (SHA-256 /
// SHA-512, encrypt-then-MAC variants first) plus the legacy SHA-1 MACs appended
// as last-resort fallbacks, mirroring OpenSSH's client defaults. Some older
// switches, NAS boxes and network gear only advertise hmac-sha1 (and sometimes
// only hmac-sha1-etm@openssh.com), so without this tail they die during
// negotiation with "No common MAC algorithm" even though the KEX and cipher
// fallbacks already exist. SHA-1 is never preferred: a server that offers a
// modern MAC still gets one. (russh has no MD5 MAC, so a server that offers
// *only* hmac-md5 cannot be reached.)
pub(crate) const COMPAT_MAC: &[russh::mac::Name] = &[
    russh::mac::HMAC_SHA512_ETM,
    russh::mac::HMAC_SHA256_ETM,
    russh::mac::HMAC_SHA512,
    russh::mac::HMAC_SHA256,
    russh::mac::HMAC_SHA1_ETM, // legacy fallback
    russh::mac::HMAC_SHA1,     // legacy fallback
];

/// Default seconds of server silence before a keepalive is sent (#160, #515).
pub const KEEPALIVE_DEFAULT_INTERVAL: u32 = 30;
/// Default unanswered keepalives before the connection counts as dead.
pub const KEEPALIVE_DEFAULT_MAX: u32 = 3;
/// Settings range for the keepalive interval, in seconds.
pub const KEEPALIVE_INTERVAL_RANGE: (u32, u32) = (5, 300);
/// Settings range for unanswered keepalives. The minimum is 2 because russh
/// treats `keepalive_max == 0` as "never time out" (see `keepalive_params`).
pub const KEEPALIVE_MAX_RANGE: (u32, u32) = (2, 10);

/// Process-wide SSH keepalive setting (Settings › Connection, #515), packed as
/// `enabled << 63 | interval << 32 | max`. A global rather than a `Session`
/// field because it is a client-wide preference read when each connection
/// (terminal, SFTP, jump hosts, MCP) is opened; `ConfigStore` pushes it here
/// on load and whenever it changes.
static KEEPALIVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(
    pack_keepalive(true, KEEPALIVE_DEFAULT_INTERVAL, KEEPALIVE_DEFAULT_MAX),
);

const fn pack_keepalive(enabled: bool, interval_secs: u32, max_missed: u32) -> u64 {
    ((enabled as u64) << 63) | (((interval_secs & 0x7fff_ffff) as u64) << 32) | max_missed as u64
}

/// Set the keepalive used by connections opened from now on (#515).
pub fn set_keepalive(enabled: bool, interval_secs: u32, max_missed: u32) {
    KEEPALIVE.store(
        pack_keepalive(enabled, interval_secs, max_missed),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// russh `(keepalive_interval, keepalive_max)` for the user's setting.
///
/// russh sends a keepalive after `interval` without any data from the server
/// and closes the connection once *more than* `keepalive_max` have gone
/// unanswered when the timer fires again. OpenSSH's `ServerAliveCountMax = N`
/// gives up after N unanswered probes, so pass `N - 1` to match: with the
/// defaults (30 s, 3) a dead link is reported after about 2 minutes. The
/// result is never 0, which russh would read as "never time out".
fn keepalive_params(enabled: bool, interval_secs: u32, max_missed: u32) -> (Option<std::time::Duration>, usize) {
    if !enabled {
        return (None, 0);
    }
    let (lo, hi) = KEEPALIVE_INTERVAL_RANGE;
    let interval = std::time::Duration::from_secs(u64::from(interval_secs.clamp(lo, hi)));
    let (lo, hi) = KEEPALIVE_MAX_RANGE;
    (Some(interval), (max_missed.clamp(lo, hi) - 1) as usize)
}

/// Apply the current keepalive setting to a client config. Every SSH
/// connection MeatShell opens (terminal, SFTP, jump hosts) goes through here.
pub fn apply_keepalive(config: &mut client::Config) {
    let v = KEEPALIVE.load(std::sync::atomic::Ordering::Relaxed);
    let enabled = v >> 63 == 1;
    let interval = ((v >> 32) & 0x7fff_ffff) as u32;
    let max = v as u32;
    let (interval, max) = keepalive_params(enabled, interval, max);
    config.keepalive_interval = interval;
    config.keepalive_max = max;
}

fn ssh_client_config() -> Arc<client::Config> {
    let mut config = client::Config {
        // Match the normal terminal connection exactly, including compatibility
        // fallbacks for older servers and network equipment (#172).
        preferred: russh::Preferred {
            kex: std::borrow::Cow::Borrowed(COMPAT_KEX),
            cipher: std::borrow::Cow::Borrowed(COMPAT_CIPHER),
            mac: std::borrow::Cow::Borrowed(COMPAT_MAC),
            ..russh::Preferred::DEFAULT
        },
        ..<_>::default()
    };
    // Keep idle connections alive (#160) and notice dead ones (#515). The
    // terminal usually has the resource-monitor channel streaming every 2 s,
    // but with shell integration disabled (#140) it can go idle and be
    // dropped by NAT / firewall / gateway timeouts.
    apply_keepalive(&mut config);
    Arc::new(config)
}

/// Perform the same SSH handshake and authentication as a real terminal
/// connection, but disconnect immediately after authentication succeeds.
/// Prompt events are returned through `events` so the session dialog can reuse
/// the normal host-key, missing-credential, and MFA UI (#276).
pub async fn test_session_auth(
    session: Session,
    jump: Vec<Session>,
    events: UnboundedSender<SessionEvent>,
) -> Result<()> {
    let config = ssh_client_config();
    let (mut handle, mut jump_handle, mut remote_forwards, mut x11_state) =
        connect_ssh(&session, &jump, config.clone(), &events).await?;

    let auth = authenticate_session(
        &mut handle,
        &mut jump_handle,
        &mut remote_forwards,
        &mut x11_state,
        &session,
        &jump,
        config,
        &events,
    )
    .await?;

    let result = match auth {
        AuthResult::Success => Ok(()),
        AuthResult::Cancelled => Err(anyhow!("login cancelled")),
        AuthResult::Failed => Err(anyhow!("authentication failed")),
    };

    // Bound cleanup for the entire route, not once per hop. The outcome is
    // already known; a stalled transport must not keep Test Connection busy.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
        let _ = handle
            .disconnect(Disconnect::ByApplication, "connection test complete", "")
            .await;
        for jump_handle in jump_handle.into_iter().rev() {
            let _ = jump_handle
                .disconnect(Disconnect::ByApplication, "connection test complete", "")
                .await;
        }
    })
    .await;
    result
}

/// Result of a non-interactive SSH command used by automation frontends.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CommandExecution {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<u32>,
    pub timed_out: bool,
    pub truncated: bool,
}

/// Execute one command through the same transport, proxy, jump-host, host-key,
/// and authentication path as an interactive MeatShell session.
///
/// The caller must only pass a session after enforcing its own permission
/// policy. Missing credentials and unknown/changed host keys fail closed because
/// this headless path has no UI in which to ask the user.
///
/// `stdin` is written to the command and then closed (#614): a prompt such as
/// a package manager's `Y/n` reads the answer the caller supplied, or end of
/// input, instead of waiting until the timeout.
pub async fn execute_command(
    session: Session,
    jump: Vec<Session>,
    command: &str,
    stdin: &[u8],
    timeout: std::time::Duration,
    max_output_bytes: usize,
) -> Result<CommandExecution> {
    // A hop which accepts TCP but never completes SSH must not bypass the
    // caller's timeout. Bound the entire route, authentication and command.
    match tokio::time::timeout(timeout, execute_command_inner(
        session, jump, command, stdin, timeout, max_output_bytes,
    )).await {
        Ok(result) => result,
        Err(_) => Ok(CommandExecution {
            stdout: String::new(), stderr: String::new(), exit_code: None,
            timed_out: true, truncated: false,
        }),
    }
}

async fn execute_command_inner(
    session: Session,
    jump: Vec<Session>,
    command: &str,
    stdin: &[u8],
    timeout: std::time::Duration,
    max_output_bytes: usize,
) -> Result<CommandExecution> {
    let (events, event_rx) = mpsc::unbounded_channel();
    drop(event_rx);
    let config = ssh_client_config();
    let (mut handle, mut jump_handle, mut remote_forwards, mut x11_state) =
        connect_ssh(&session, &jump, config.clone(), &events).await?;

    match authenticate_session(
        &mut handle,
        &mut jump_handle,
        &mut remote_forwards,
        &mut x11_state,
        &session,
        &jump,
        config,
        &events,
    )
    .await?
    {
        AuthResult::Success => {}
        AuthResult::Cancelled => return Err(anyhow!("login cancelled")),
        AuthResult::Failed => return Err(anyhow!("authentication failed")),
    }

    let mut channel = handle
        .channel_open_session()
        .await
        .context("open command channel")?;
    channel
        .exec(true, command.as_bytes())
        .await
        .context("execute remote command")?;
    if !stdin.is_empty() {
        channel
            .data(stdin)
            .await
            .context("write command input")?;
    }
    // Always close input: nothing else will ever be typed into this channel.
    channel.eof().await.context("close command input")?;

    let collect = async {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut exit_code = None;
        let mut truncated = false;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } => {
                    append_bounded(&mut stdout, &data, max_output_bytes, &mut truncated);
                }
                ChannelMsg::ExtendedData { data, .. } => {
                    append_bounded(&mut stderr, &data, max_output_bytes, &mut truncated);
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    exit_code = Some(exit_status);
                }
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        CommandExecution {
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
            exit_code,
            timed_out: false,
            truncated,
        }
    };

    let result = match tokio::time::timeout(timeout, collect).await {
        Ok(result) => result,
        Err(_) => CommandExecution {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: None,
            timed_out: true,
            truncated: false,
        },
    };
    let _ = handle
        .disconnect(Disconnect::ByApplication, "command complete", "")
        .await;
    for jump_handle in jump_handle.into_iter().rev() {
        let _ = jump_handle
            .disconnect(Disconnect::ByApplication, "command complete", "")
            .await;
    }
    Ok(result)
}

fn append_bounded(target: &mut Vec<u8>, data: &[u8], limit: usize, truncated: &mut bool) {
    let remaining = limit.saturating_sub(target.len());
    let take = remaining.min(data.len());
    target.extend_from_slice(&data[..take]);
    *truncated |= take < data.len();
}

/// Runtime X11 authentication material for an active SSH forwarding channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct X11AuthMaterial {
    /// Resolved local X server target (Unix socket path or TCP host:port).
    target: X11Target,
    /// Random 16-byte MIT-MAGIC-COOKIE-1 presented to the remote SSH server.
    fake_cookie: [u8; 16],
    /// Local X server auth protocol (e.g. `MIT-MAGIC-COOKIE-1`), or empty if none.
    real_protocol: Vec<u8>,
    /// Local X server auth data, or empty if no local entry exists.
    real_data: Vec<u8>,
}

/// Shared runtime slot holding the active X11 authentication material for a connection.
pub(crate) type X11AuthSlot = Arc<std::sync::Mutex<Option<X11AuthMaterial>>>;

/// Per-connection runtime X11 forwarding state shared between `run_session` and `ClientHandler`.
#[derive(Clone, Default)]
pub(crate) struct X11RuntimeState {
    active: Arc<AtomicBool>,
    auth: X11AuthSlot,
}

fn x11_auth_lookup_params(parsed_display: &ParsedDisplay) -> Result<(Family, Vec<u8>)> {
    let auth_family;
    let auth_address: Vec<u8>;

    match parsed_display.protocol.as_deref() {
        Some("unix") => {
            auth_family = Family::LOCAL;
            let hostname = hostname::get()?.into_string().unwrap_or_default();
            auth_address = Vec::from(hostname.as_bytes());
        }
        Some(protocol) => {
            tracing::warn!("unsupported DISPLAY protocol: {protocol}");
            auth_family = Family::WILD;
            auth_address = Vec::from(parsed_display.host.as_bytes());
        }
        None => {
            let host_str = parsed_display
                .host
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(parsed_display.host.as_str());
            if host_str.is_empty() || host_str == "localhost" {
                auth_family = Family::LOCAL;
                let hostname = hostname::get()?.into_string().unwrap_or_default();
                auth_address = Vec::from(hostname.as_bytes());
            } else {
                match host_str.parse::<IpAddr>() {
                    Ok(host) => {
                        if host.is_loopback() {
                            auth_family = Family::LOCAL;
                            let hostname = hostname::get()?.into_string().unwrap_or_default();
                            auth_address = Vec::from(hostname.as_bytes());
                        } else {
                            auth_family = match host {
                                IpAddr::V4(_) => Family::INTERNET,
                                IpAddr::V6(_) => Family::INTERNET6,
                            };

                            let octets: Vec<u8> = match host {
                                IpAddr::V4(v4) => v4.octets().to_vec(),
                                IpAddr::V6(v6) => v6.octets().to_vec(),
                            };
                            auth_address = octets;
                        }
                    }
                    Err(_) => {
                        auth_family = Family::SERVER_INTERPRETED;
                        auth_address = Vec::from(parsed_display.host.as_bytes());
                    }
                }
            }
        }
    }

    Ok((auth_family, auth_address))
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn resolve_local_home_dir() -> Option<PathBuf> {
    var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| {
            #[cfg(windows)]
            {
                var_os("USERPROFILE").filter(|v| !v.is_empty())
            }
            #[cfg(not(windows))]
            {
                None
            }
        })
        .map(PathBuf::from)
        .or_else(|| directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))
}

fn expand_tilde_path(raw: &str, default_home: Option<&Path>) -> PathBuf {
    let home = default_home.filter(|p| !p.as_os_str().is_empty());
    if raw == "~" {
        if let Some(home) = home {
            return home.to_path_buf();
        }
    } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        if let Some(home) = home {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

fn read_xauthority_file(
    path: &Path,
    auth_family: Family,
    auth_address: &[u8],
    display: u16,
) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let file = File::open(path)
        .with_context(|| format!("failed to open Xauthority file {}", path.display()))?;
    x11_get_auth_from_reader(BufReader::new(file), auth_family, auth_address, display)
        .with_context(|| format!("failed to read Xauthority file {}", path.display()))
}

fn x11_lookup_local_auth_with_env(
    parsed_display: &ParsedDisplay,
    x11_xauthority: &str,
    env_xauthority: Option<&std::ffi::OsStr>,
    default_home: Option<PathBuf>,
) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let (auth_family, auth_address) = x11_auth_lookup_params(parsed_display)?;

    let trimmed_xauthority = x11_xauthority.trim();
    if !trimmed_xauthority.is_empty() {
        let path = expand_tilde_path(trimmed_xauthority, default_home.as_deref());
        return read_xauthority_file(&path, auth_family, &auth_address, parsed_display.display);
    }

    if let Some(raw_env) = env_xauthority.filter(|v| !v.is_empty()) {
        let env_path = match raw_env.to_str() {
            Some(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(expand_tilde_path(trimmed, default_home.as_deref()))
                }
            }
            None => Some(PathBuf::from(raw_env)),
        };
        if let Some(path) = env_path {
            return read_xauthority_file(&path, auth_family, &auth_address, parsed_display.display);
        }
    }

    let Some(mut path) = default_home.filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(None);
    };
    path.push(".Xauthority");
    match File::open(&path) {
        Ok(file) => x11_get_auth_from_reader(
            BufReader::new(file),
            auth_family,
            &auth_address,
            parsed_display.display,
        )
        .with_context(|| format!("failed to read Xauthority file {}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => {
            Err(err).with_context(|| format!("failed to open Xauthority file {}", path.display()))
        }
    }
}

fn x11_lookup_local_auth(
    parsed_display: &ParsedDisplay,
    x11_xauthority: &str,
) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let env_xauthority = var_os("XAUTHORITY");
    let default_home = resolve_local_home_dir();
    x11_lookup_local_auth_with_env(
        parsed_display,
        x11_xauthority,
        env_xauthority.as_deref(),
        default_home,
    )
}

fn x11_prepare_auth(
    parsed_display: ParsedDisplay,
    target: X11Target,
    x11_xauthority: String,
) -> Result<X11AuthMaterial> {
    let local_auth = x11_lookup_local_auth(&parsed_display, &x11_xauthority)?;
    let (real_protocol, real_data) = match local_auth {
        Some((proto, data)) => (proto, data),
        None => {
            tracing::warn!(
                "no matching .Xauthority entry for display {}; forwarding will strip fake cookie",
                parsed_display.display
            );
            (Vec::new(), Vec::new())
        }
    };

    let mut fake_cookie = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut fake_cookie);

    Ok(X11AuthMaterial {
        target,
        fake_cookie,
        real_protocol,
        real_data,
    })
}

fn x11_pad_len(len: usize) -> usize {
    (len + 3) & !3
}

/// Read the initial X11 client connection setup packet, verify it carries the
/// session's spoofed cookie, and rewrite the authentication fields to the real
/// local `.Xauthority` entry (or empty auth when the local X server has none).
async fn read_and_rewrite_x11_setup<R: AsyncRead + Unpin>(
    reader: &mut R,
    auth: &X11AuthMaterial,
) -> Result<Vec<u8>> {
    const MAX_X11_SETUP_LEN: usize = 16 * 1024;
    let mut buf = Vec::with_capacity(128);
    let mut chunk = [0u8; 1024];

    while buf.len() < 12 {
        let n = reader
            .read(&mut chunk)
            .await
            .context("read X11 setup header")?;
        if n == 0 {
            return Err(anyhow!("unexpected EOF while reading X11 setup header"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let big_endian = match buf[0] {
        b'B' => true,
        b'l' => false,
        other => return Err(anyhow!("invalid X11 byte-order marker: 0x{other:02x}")),
    };
    let read_u16 = |slice: &[u8]| -> u16 {
        if big_endian {
            u16::from_be_bytes([slice[0], slice[1]])
        } else {
            u16::from_le_bytes([slice[0], slice[1]])
        }
    };
    let write_u16 = |val: u16| -> [u8; 2] {
        if big_endian {
            val.to_be_bytes()
        } else {
            val.to_le_bytes()
        }
    };

    let proto_name_len = read_u16(&buf[6..8]) as usize;
    let proto_data_len = read_u16(&buf[8..10]) as usize;
    let header_len = 12usize
        .saturating_add(x11_pad_len(proto_name_len))
        .saturating_add(x11_pad_len(proto_data_len));
    if header_len > MAX_X11_SETUP_LEN {
        return Err(anyhow!("X11 setup header too large ({header_len} bytes)"));
    }

    while buf.len() < header_len {
        let n = reader
            .read(&mut chunk)
            .await
            .context("read X11 setup auth payload")?;
        if n == 0 {
            return Err(anyhow!("unexpected EOF while reading X11 setup payload"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let proto_name = &buf[12..12 + proto_name_len];
    let data_offset = 12 + x11_pad_len(proto_name_len);
    let proto_data = &buf[data_offset..data_offset + proto_data_len];

    if proto_name != b"MIT-MAGIC-COOKIE-1" || !constant_time_eq(proto_data, &auth.fake_cookie) {
        return Err(anyhow!("X11 connection failed spoofed cookie verification"));
    }

    let real_name_len = u16::try_from(auth.real_protocol.len())
        .context("local X11 auth protocol name exceeds u16")?;
    let real_data_len =
        u16::try_from(auth.real_data.len()).context("local X11 auth data exceeds u16")?;

    let mut rewritten = Vec::with_capacity(
        12 + x11_pad_len(auth.real_protocol.len())
            + x11_pad_len(auth.real_data.len())
            + (buf.len() - header_len),
    );
    rewritten.extend_from_slice(&buf[0..6]);
    rewritten.extend_from_slice(&write_u16(real_name_len));
    rewritten.extend_from_slice(&write_u16(real_data_len));
    rewritten.extend_from_slice(&buf[10..12]);
    rewritten.extend_from_slice(&auth.real_protocol);
    rewritten.resize(
        rewritten.len() + (x11_pad_len(auth.real_protocol.len()) - auth.real_protocol.len()),
        0,
    );
    rewritten.extend_from_slice(&auth.real_data);
    rewritten.resize(
        rewritten.len() + (x11_pad_len(auth.real_data.len()) - auth.real_data.len()),
        0,
    );
    rewritten.extend_from_slice(&buf[header_len..]);

    Ok(rewritten)
}

fn x11_get_auth_from_reader<R: std::io::Read>(
    mut reader: R,
    family: Family,
    address: &[u8],
    display: u16,
) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    fn read_u16<R: std::io::Read>(r: &mut R) -> std::io::Result<u16> {
        let mut buf = [0u8; 2];
        r.read_exact(&mut buf)?;
        Ok(u16::from_be_bytes(buf))
    }

    fn read_bytes<R: std::io::Read>(r: &mut R) -> std::io::Result<Vec<u8>> {
        let len = read_u16(r)? as usize;
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf)?;
        Ok(buf)
    }

    let display_str = display.to_string();
    let display_bytes = display_str.as_bytes();

    loop {
        let entry_family = match read_u16(&mut reader) {
            Ok(f) => Family::from(f),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        };
        let entry_address = read_bytes(&mut reader)?;
        let entry_number = read_bytes(&mut reader)?;
        let entry_name = read_bytes(&mut reader)?;
        let entry_data = read_bytes(&mut reader)?;

        let family_addr_matches = family == Family::WILD
            || entry_family == Family::WILD
            || (family == entry_family && address == entry_address.as_slice());
        let number_matches = entry_number.is_empty() || entry_number == display_bytes;

        if family_addr_matches && number_matches && entry_name == b"MIT-MAGIC-COOKIE-1" {
            return Ok(Some((entry_name, entry_data)));
        }
    }
}

struct X11StateGuard {
    state: X11RuntimeState,
}

impl Drop for X11StateGuard {
    fn drop(&mut self) {
        self.state.active.store(false, Ordering::Release);
        *self.state.auth.lock().unwrap() = None;
    }
}

async fn wait_x11_request_reply(channel: &mut Channel<Msg>) -> Result<()> {
    let deadline = super::connection::SSH_NETWORK_TIMEOUT;
    tokio::time::timeout(deadline, async {
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => return Ok(()),
                Some(ChannelMsg::Failure) => {
                    return Err(anyhow!("server rejected X11 forwarding request"));
                }
                Some(ChannelMsg::WindowAdjusted { .. }) => continue,
                Some(ChannelMsg::Close) | None => {
                    return Err(anyhow!("channel closed before X11 request reply"));
                }
                Some(_) => continue,
            }
        }
    })
    .await
    .map_err(|_| {
        anyhow!(
            "request x11 reply timed out after {} seconds",
            deadline.as_secs()
        )
    })?
}

async fn setup_x11_forwarding(
    channel: &mut Channel<Msg>,
    session: &Session,
    x11_state: &X11RuntimeState,
) -> Option<String> {
    let trimmed_display = session.x11_display.trim();
    let display = (!trimmed_display.is_empty()).then(|| trimmed_display.to_string());
    let xauthority = session.x11_xauthority.clone();
    let (screen, auth) = match tokio::task::spawn_blocking(
        move || -> std::result::Result<(u16, X11AuthMaterial), String> {
            let parsed_display = x11rb_protocol::parse_display::parse_display(display.as_deref())
                .map_err(|e| {
                tracing::warn!("parse x11 display failed: {e}");
                format!(
                    "{}: {e}",
                    t(
                        "X11 转发未启用，无法解析 DISPLAY",
                        "X11 forwarding disabled: invalid DISPLAY",
                    )
                )
            })?;
            let target = resolve_x11_target(&parsed_display, cfg!(unix)).map_err(|e| {
                tracing::warn!("resolve x11 target failed: {e}");
                format!(
                    "{}: {e}",
                    t(
                        "X11 转发未启用，无法解析 DISPLAY",
                        "X11 forwarding disabled: invalid DISPLAY",
                    )
                )
            })?;
            let screen = parsed_display.screen;
            let auth = x11_prepare_auth(parsed_display, target, xauthority).map_err(|e| {
                tracing::warn!("get x11 auth data failed: {e:#}");
                format!(
                    "{}: {e:#}",
                    t(
                        "X11 转发未启用，读取 Xauthority 失败",
                        "X11 forwarding disabled: failed to read Xauthority",
                    )
                )
            })?;
            Ok((screen, auth))
        },
    )
    .await
    {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(warning)) => return Some(warning),
        Err(e) => {
            tracing::warn!("x11 auth task failed: {e}");
            return Some(format!(
                "{}: {e}",
                t(
                    "X11 转发未启用，认证初始化失败",
                    "X11 forwarding disabled: auth setup failed",
                )
            ));
        }
    };

    let fake_cookie_hex = encode_hex(&auth.fake_cookie);
    *x11_state.auth.lock().unwrap() = Some(auth);
    x11_state.active.store(true, Ordering::Release);

    let send_res = network_stage(
        &format!("request x11 at {}:{}", session.host, session.port),
        channel.request_x11(
            true,
            false,
            "MIT-MAGIC-COOKIE-1",
            fake_cookie_hex,
            screen as u32,
        ),
    )
    .await;

    let reply_res = match send_res {
        Ok(()) => wait_x11_request_reply(channel).await,
        Err(e) => Err(e),
    };

    if let Err(err) = reply_res {
        *x11_state.auth.lock().unwrap() = None;
        x11_state.active.store(false, Ordering::Release);
        tracing::warn!("x11 forwarding request failed: {err:#}");
        return Some(format!(
            "{}: {err:#}",
            t(
                "X11 转发请求被拒绝或失败，将继续连接普通终端",
                "X11 forwarding unavailable; continuing without X11",
            )
        ));
    }

    None
}

async fn run_session(
    session: Session,
    jump: Vec<Session>,
    mut commands: UnboundedReceiver<SessionCommand>,
    events: UnboundedSender<SessionEvent>,
    initial_cols: u32,
    initial_rows: u32,
    initial_process_detail: bool,
) -> Result<()> {
    let session_started = std::time::Instant::now();
    let _ = events.send(SessionEvent::Status(format!(
        "{} {}@{}:{} ...",
        t("连接中", "Connecting"),
        session.user,
        session.host,
        session.port
    )));

    let config = ssh_client_config();

    let (mut handle, mut jump_handle, mut remote_forwards, mut x11_state) =
        connect_ssh(&session, &jump, config.clone(), &events).await?;
    tracing::info!(
        "[SESSION_START] id={} stage=transport-ready elapsed_ms={}",
        session.id,
        session_started.elapsed().as_millis()
    );

    // --- Auth (shared with SFTP + jump-host paths) ---------------------
    // Try plain `password` first, then `keyboard-interactive` on a fresh handle —
    // many bastions (JumpServer) disable `password` (#86). Missing credentials
    // are prompted for (#110).
    match authenticate_session(
        &mut handle,
        &mut jump_handle,
        &mut remote_forwards,
        &mut x11_state,
        &session,
        &jump,
        config.clone(),
        &events,
    )
    .await?
    {
        AuthResult::Success => {}
        AuthResult::Cancelled => {
            let _ = events.send(SessionEvent::Closed(
                t("已取消登录", "login cancelled").into(),
            ));
            disconnect_ssh(&handle, "cancelled").await;
            return Ok(());
        }
        AuthResult::Failed => {
            tracing::warn!(
                "ssh authentication failed for {}@{}",
                session.user,
                session.host
            );
            let _ = events.send(SessionEvent::Closed(
                t("认证失败", "authentication failed").into(),
            ));
            disconnect_ssh(&handle, "auth failed").await;
            return Ok(());
        }
    };
    tracing::info!(
        "[SESSION_START] id={} stage=authenticated elapsed_ms={}",
        session.id,
        session_started.elapsed().as_millis()
    );

    // Keep the jump-host connection alive for the whole session — the direct-tcpip
    // tunnel that carries this session rides on it (#211).
    let _jump_keepalive = jump_handle;
    let _x11_state_guard = X11StateGuard {
        state: x11_state.clone(),
    };

    // --- Shell channel --------------------------------------------------
    let mut channel = network_stage(
        &format!("open shell channel at {}:{}", session.host, session.port),
        handle.channel_open_session(),
    )
    .await?;

    let x11_warning = if session.x11_forwarding_enabled {
        setup_x11_forwarding(&mut channel, &session, &x11_state).await
    } else {
        None
    };

    network_stage(
        &format!("request PTY at {}:{}", session.host, session.port),
        channel.request_pty(
            true,
            session.effective_term_type(),
            initial_cols,
            initial_rows,
            0,
            0,
            &[],
        ),
    )
    .await?;
    network_stage(
        &format!("request shell at {}:{}", session.host, session.port),
        channel.request_shell(true),
    )
    .await?;

    // The integration body is Bash/Zsh-specific. Probe out-of-band on a
    // separate exec channel, so ash/dash/fish/unknown shells never receive
    // (and therefore can never display or get stuck parsing) the setup
    // command. The interactive shell's own output waits in its channel.
    //
    // Only after the shell request (#644): sshd keeps the PAM login messages
    // (Ubuntu / Debian's update-motd "system information" banner, last login)
    // for the first session it starts and discards them once that session is
    // running, but only a PTY shell prints them. A probe started first took
    // the banner with it. sshd handles a connection's requests in order, so
    // the shell request above is always the first session.
    //
    // The shell is read while the probe runs: russh hands each channel's
    // messages over through a bounded queue, and a full one (a long login
    // script) would stall the whole connection, the probe included. What
    // arrives is kept in `shell_backlog`, which the main pump replays first.
    let mut shell_backlog: std::collections::VecDeque<Option<ChannelMsg>> =
        std::collections::VecDeque::new();
    let prompt_shell = if session.disable_shell_integration {
        tracing::info!(
            "[SESSION_START] id={} stage=shell-probe reason=disabled-by-session",
            session.id
        );
        None
    } else {
        let mut probe = std::pin::pin!(remote_supports_prompt_setup(&handle, &session.id));
        loop {
            tokio::select! {
                shell = &mut probe => break shell,
                msg = channel.wait() => {
                    let closed = msg.is_none();
                    shell_backlog.push_back(msg);
                    if closed {
                        // The shell already ended; let the pump report it.
                        break probe.await;
                    }
                }
            }
        }
    };
    let prompt_setup_supported = prompt_shell.is_some();

    tracing::info!(
        "[SESSION_START] id={} stage=terminal-ready elapsed_ms={}",
        session.id,
        session_started.elapsed().as_millis()
    );

    let _ = events.send(SessionEvent::Connected);
    let _ = events.send(SessionEvent::Status(format!(
        "{} {}@{}",
        t("已连接", "Connected"),
        session.user,
        session.host
    )));
    if let Some(warning) = x11_warning {
        let _ = events.send(SessionEvent::Output(format!(
            "\r\n[meatshell] {warning}\r\n"
        )));
    }

    // Whether we have already injected the PROMPT_COMMAND setup.
    // We wait for the first non-empty data chunk (the initial shell prompt)
    // before sending so the command doesn't interleave with banner text.
    let mut prompt_injected = false;
    // True from injecting PROMPT_SETUP until the echoed setup line has been
    // received and stripped; output is buffered (not shown) during that window.
    let mut suppress_echo = false;
    // Buffers output while `suppress_echo` so the (long) echoed setup line can be
    // stripped even when it splits across reads (#98).
    let mut echo_buf = String::new();
    // `strip_late_prompt_setup_echo` must only run while an initial setup echo
    // can genuinely still be in flight. Leaving it enabled for the whole SSH
    // session makes recalling an accidentally saved setup command clear normal
    // terminal rows (#289).
    let mut late_prompt_echo_pending = false;
    // When to stop waiting for the setup's completion marker and show the
    // buffered output anyway (#524). `Some` only while `suppress_echo`.
    let mut suppress_deadline: Option<tokio::time::Instant> = None;
    // Before injecting, wait for the shell to settle at a prompt (#524):
    // `inject_deadline` is pushed back by every output chunk, and
    // `setup_current_line` holds the row the remote cursor is on so the
    // setup is never typed into an rc-file menu or a `Password:` question.
    // `user_line_dirty` holds the setup back while the user has typed into
    // the current line (a login-script answer, a command) and not yet
    // submitted it, so the two never interleave. Answering login questions
    // no longer turns integration off for the whole session (#542).
    let mut inject_deadline: Option<tokio::time::Instant> = None;
    let mut setup_current_line = String::new();
    let mut user_line_dirty = false;
    // After a ZMODEM transfer finishes we briefly ignore ZMODEM detection so the
    // sender's lingering close frames can't spawn a spurious second receive (#76).
    let mut zmodem_done_at: Option<std::time::Instant> = None;

    // Cwd-notification (OSC 7) setup, injected once after the first prompt so
    // the SFTP panel can follow `cd` (#91). It must work across shells:
    //   • bash/sh  → PROMPT_COMMAND runs `__ms7` before every prompt.
    //   • zsh      → bash's PROMPT_COMMAND is IGNORED by zsh, so we register a
    //                `precmd` hook via `add-zsh-hook` instead (non-destructive —
    //                it preserves oh-my-zsh / p10k hooks, unlike `precmd(){…}`).
    //   • fish     → guarded out (fish 3.1+ emits OSC 7 itself).
    // zsh also gets default bindings for Home / End / Delete / Insert /
    // PageUp / PageDown (#519): zsh ships none, so a bare or starship-only
    // setup (Arch's default) left Home/End dead and PageUp/PageDown/Delete
    // typing `~`. Only keys the user's config left *unbound* are touched
    // (`bindkey` reports `undefined-key`), in the emacs and viins keymaps, so
    // oh-my-zsh, grml, p10k and hand-written bindings win. The loop uses
    // `key=widget` words and `case`, not zsh's `for a b in`, because bash and
    // dash parse the whole eval body too.
    // `__ms7` is called once at the end so the initial cwd arrives immediately.
    //
    // The whole shell-specific body lives inside `eval '…'`: fish can't parse
    // bash/zsh function & `if` syntax, but it CAN parse `eval '<opaque string>'`,
    // and the `test -z "$FISH_VERSION" &&` guard short-circuits before the eval
    // ever runs under fish (#71). The body uses only double quotes inside so the
    // outer single-quoted string needs no escaping; printf turns \033/\007 into
    // ESC/BEL at prompt time. No array syntax → safe to *parse* in dash/ash too.
    //
    // The leading space keeps the line out of shell history (HISTCONTROL=
    // ignorespace, the default on most distros); its echo is stripped locally
    // (the needle below) so the bookkeeping command never shows up.
    //
    // Besides OSC 7 (cwd), the hook also captures the command the user just ran
    // and reports it via a private `OSC 697 ; <cmd> BEL` so it can join the
    // command-box history (#113) — terminal-typed commands aren't otherwise
    // recorded. `__msc` reads the last history entry with `fc -ln -1`; this only
    // ever sees real executed commands, never password prompts (those use
    // `read -s` and aren't shell commands). `__cl` remembers the last reported
    // command so a redrawn prompt (e.g. Enter on an empty line) doesn't re-emit
    // it, and is primed once up front so the pre-session history isn't replayed.
    //
    // The echoed setup line is discarded through the private OSC 699 completion
    // marker emitted after installation (see the suppress block below), so zsh
    // redraws and soft wrapping cannot make the internal command visible.
    // Only this shell's part, so the line fits a macOS canonical tty (#541).
    let prompt_setup = format!(
        " {}\r",
        prompt_shell.map(PromptShell::setup_body).unwrap_or_default()
    );
    // --- Remote resource monitor (separate exec channel) ----------------
    // A tiny remote loop streams /proc/stat + /proc/meminfo every 2s; we parse
    // it into CPU% / mem / swap for the sidebar.  Best-effort: if the channel
    // or exec fails (e.g. a non-Linux host without /proc), monitoring is
    // silently skipped and the interactive shell is unaffected.
    // Reset PATH to the standard system directories first (#27): the monitor
    // runs over an exec channel, so a server with a hijacked PATH (or a
    // BASH_ENV pointing at a malicious file) could otherwise shadow awk/cat/df/
    // sleep with arbitrary binaries. A fixed PATH covering /usr/bin and /bin is
    // more portable than hardcoding one absolute path per tool (their location
    // differs across distros). Monitoring is best-effort, so even if this shell
    // is unusual and the reset finds nothing, only the sidebar stats are lost.
    // The `ps` section feeds the process monitor (#23): top-40 by CPU, columns
    // pid/user/pcpu/pmem/args, each line clipped to 200 chars so a giant command
    // line can't bloat the stream. A host whose `ps` lacks `--sort`/`-o` simply
    // yields nothing (2>/dev/null), degrading to an empty process list.
    const MON_CMD: &[u8] = b"PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH; while :; do awk '/^cpu /{print}' /proc/stat; awk '/^(MemTotal|MemAvailable|SwapTotal|SwapFree|Buffers|Cached):/{print}' /proc/meminfo; cat /proc/net/dev; echo __DF__; df -kP 2>/dev/null; echo __MSTICK__; sleep 2; done\n";
    // Detailed system information is intentionally one-shot and last priority.
    // It includes commands such as lspci/hostname that may be slow on some hosts
    // and must never delay either the terminal or the lightweight sidebar sample.
    const SYS_CMD: &[u8] = b"PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH; awk '/^cpu /{print}' /proc/stat; awk '/^(MemTotal|MemAvailable|SwapTotal|SwapFree|Buffers|Cached):/{print}' /proc/meminfo; cat /proc/net/dev; echo __DF__; df -kP 2>/dev/null; echo __SYS__; { . /etc/os-release 2>/dev/null; echo OS=${PRETTY_NAME:-$(uname -o 2>/dev/null)}; }; echo KERNEL=$(uname -s 2>/dev/null); echo KERNEL_RELEASE=$(uname -r 2>/dev/null); echo ARCH=$(uname -m 2>/dev/null); echo HOSTNAME=$(hostname 2>/dev/null); echo IPS=$(hostname -I 2>/dev/null); echo UPTIME=$(uptime -p 2>/dev/null); echo LOAD=$(cut -d' ' -f1-3 /proc/loadavg 2>/dev/null); awk -F: '/model name|Hardware/{gsub(/^[ \\t]+/,\"\",$2); print \"CPU_MODEL=\"$2; exit}' /proc/cpuinfo 2>/dev/null; echo CPU_CORES=$(grep -c '^processor' /proc/cpuinfo 2>/dev/null); awk -F: '/cache size/{gsub(/^[ \\t]+/,\"\",$2); print \"CPU_CACHE=\"$2; exit}' /proc/cpuinfo 2>/dev/null; awk -F: '/bogomips/{gsub(/^[ \\t]+/,\"\",$2); print \"CPU_BOGO=\"$2; exit}' /proc/cpuinfo 2>/dev/null; lspci 2>/dev/null | awk -F': ' '/VGA|3D|Display/{print \"GPU=\" $2; exit}'; echo __MSTICK__\n";
    // Skip the resource monitor entirely when shell integration is off (a
    // non-POSIX / Windows server) — the /proc-based loop only spews errors there
    // (#140).
    let mut mon_channel: Option<Channel<Msg>> = None;
    let mut mon_buf = String::new();
    let mut sys_buf = String::new();
    let mut prev_cpu: Option<(u64, u64)> = None; // (total jiffies, idle jiffies)
    let mut prev_net: std::collections::HashMap<String, (u64, u64)> =
        std::collections::HashMap::new(); // iface -> (rx_bytes, tx_bytes)
    let mut prev_net_at = std::time::Instant::now();

    // Process sampling has its own channel. The broader resource command above
    // includes probes such as `df` which can block indefinitely on a stale NFS
    // mount; that must not leave dead PIDs frozen in the process window.
    //
    // The lightweight sampler is the original one: top 40 by CPU, no socket
    // table. The detailed sampler (used only while the process window is open)
    // adds `rss` for the MB column, enough rows for name/PID/port search, and a
    // listening-socket table mapped to PIDs. `ss` is preferred, `netstat` is the
    // portable fallback on older hosts.
    const PROC_CMD_LIGHT: &[u8] = b"PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH; while :; do echo __ME__; id -un 2>/dev/null; echo __PS__; ps -eo pid,user:32,pcpu,pmem,args --sort=-pcpu 2>/dev/null | head -n 41 | cut -c -200; echo __PSTICK__; sleep 2; done\n";
    const PROC_CMD_DETAIL: &[u8] = b"PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH; while :; do echo __ME__; id -un 2>/dev/null; echo __PS__; ps -eo pid,user:32,pcpu,pmem,rss,args --sort=-pcpu,-rss 2>/dev/null | head -n 161 | cut -c -200; echo __PORTS__; { ss -tulpnH 2>/dev/null || ss -tulpn 2>/dev/null || netstat -tulpn 2>/dev/null; } | head -n 400; echo __PSTICK__; sleep 2; done\n";
    // GPU sampling is its own channel: `nvidia-smi` can block for seconds while
    // the driver initialises, and that must never delay CPU/memory/network
    // samples. If the host has no NVIDIA tooling the channel exits immediately
    // and the UI simply hides the GPU row.
    //
    // Path: distro packages land in `/usr/bin`, but NVIDIA container images also
    // ship the tool in `/usr/local/nvidia/bin`, and some hosts expose it through
    // `/usr/local/bin`; search all of them before giving up. `timeout` is only a
    // guard against a wedged driver, so a slim image without coreutils still
    // gets samples (the query just runs uncapped).
    const GPU_CMD: &[u8] = b"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/nvidia/bin; export PATH; command -v nvidia-smi >/dev/null 2>&1 || exit 0; while :; do echo __GPU__; if command -v timeout >/dev/null 2>&1; then timeout 2 nvidia-smi --query-gpu=index,name,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits 2>/dev/null || true; else nvidia-smi --query-gpu=index,name,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits 2>/dev/null || true; fi; echo __GSTICK__; sleep 3; done\n";
    let mut proc_channel: Option<Channel<Msg>> = None;
    let mut sys_channel: Option<Channel<Msg>> = None;
    let mut gpu_channel: Option<Channel<Msg>> = None;
    let mut proc_buf = String::new();
    let mut gpu_buf = String::new();
    // `nvidia-smi` can be installed while the driver is unusable (VM, dual
    // boot). It is far heavier than `ps`, so after this many empty frames in a
    // row the GPU channel is closed instead of being spawned every tick.
    const GPU_EMPTY_FRAME_LIMIT: u32 = 3;
    let mut gpu_empty_frames: u32 = 0;
    // A driver that is mid-upgrade or just rebound (NVML version mismatch,
    // module reload) starts returning samples again without any user action, so
    // a closed GPU channel is retried instead of staying dead until reconnect.
    const GPU_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(60);
    let mut gpu_retry_deadline: Option<tokio::time::Instant> = None;

    // --- Port forwarding / tunnels (#56) --------------------------------
    // The handle is shared between the shell and listener tasks. A short async
    // lock also permits runtime -R requests, whose russh API requires &mut self.
    let mut runtime_forwards: std::collections::HashMap<String, RuntimeForward> =
        std::collections::HashMap::new();
    let handle = Arc::new(tokio::sync::Mutex::new(handle));

    // Delay auxiliary channels until after the terminal is usable, but open them
    // from this task. Opening them in detached tasks while `channel.wait()` was
    // being polled could make russh/strict servers close the primary PTY exactly
    // when the first monitor started (#264 follow-up).
    let auxiliary_started_at = tokio::time::Instant::now();
    let mut auxiliary_startup = AuxiliaryStartup::new(!session.disable_shell_integration);
    let mut auxiliary_deadline = auxiliary_startup
        .pending()
        .map(|kind| auxiliary_started_at + kind.delay());
    let mut resource_monitoring = true;
    // Detailed process sampling (extra rows + listening ports) is opt-in and
    // driven by the process window, which is the only consumer of that data.
    let mut process_detail = initial_process_detail;
    let proc_command = |detail: bool| -> &'static [u8] {
        if detail {
            PROC_CMD_DETAIL
        } else {
            PROC_CMD_LIGHT
        }
    };
    let mut first_terminal_output = true;
    for (idx, f) in session.forwards.iter().enumerate() {
        let id = if f.id.is_empty() {
            format!("config-{idx}")
        } else {
            format!("saved-{}", f.id)
        };
        let entry = if !f.auto_start {
            RuntimeForward {
                info: tunnel_info(id.clone(), f, false, t("已停止", "stopped")),
                task: None,
                forward: f.clone(),
            }
        } else if f.kind == "remote" {
            start_remote_forward(&handle, &remote_forwards, id.clone(), f.clone(), &events).await
        } else {
            start_runtime_forward(handle.clone(), id.clone(), f.clone(), &events)
        };
        runtime_forwards.insert(id, entry);
    }
    emit_tunnel_update(&runtime_forwards, &events);

    let mut terminal_decoder = crate::terminal::TerminalEncoding::new(&session.encoding);
    let mut extended_decoder = crate::terminal::TerminalEncoding::new(&session.encoding);
    let terminal_encoder = crate::terminal::TerminalEncoding::new(&session.encoding);
    let mut trigger_engine = TriggerEngine::new(&session.triggers);
    let mut cwd_tracker = CwdTracker::new(prompt_setup_supported);
    let mut interrupt_epoch = 0u64;

    // --- Main pump ------------------------------------------------------
    loop {
        tokio::select! {
            _ = async {
                match inject_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                inject_deadline = None;
                if !prompt_injected
                    && !user_line_dirty
                    && ready_for_prompt_setup(&setup_current_line)
                {
                    // A separate exec probe already confirmed bash or zsh, and
                    // the shell has been quiet at a prompt-like row for
                    // PROMPT_SETUP_SETTLE, so its line editor gets the command.
                    prompt_injected = true;
                    setup_current_line.clear();
                    // The shell prints its prompt again once the setup returns.
                    // Clear the copy already on screen so it isn't drawn twice
                    // (the echoed command in between is buffered and dropped).
                    let _ = events.send(SessionEvent::Output("\r\x1b[2K".into()));
                    if channel.data(prompt_setup.as_bytes()).await.is_ok() {
                        suppress_echo = true;
                        suppress_deadline = Some(tokio::time::Instant::now() + PROMPT_SETUP_TIMEOUT);
                        tracing::info!("[SESSION_START] id={} stage=shell-setup-sent", session.id);
                    } else {
                        tracing::warn!(
                            "[SESSION_START] id={} stage=shell-setup reason=write-failed",
                            session.id
                        );
                    }
                }
                // Otherwise keep waiting: the next output chunk re-arms the
                // deadline. If the row never looks like a prompt the session
                // simply runs without shell integration.
            }
            _ = async {
                match suppress_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                suppress_deadline = None;
                if suppress_echo {
                    suppress_echo = false;
                    tracing::warn!(
                        "[SESSION_START] id={} stage=shell-setup reason=ready-timeout shell integration setup did not complete within {:?}; showing output without it",
                        session.id,
                        PROMPT_SETUP_TIMEOUT
                    );
                    let text = release_prompt_setup_buffer(
                        &mut echo_buf,
                        &mut late_prompt_echo_pending,
                    );
                    if !text.is_empty() {
                        if let Some(cwd) = cwd_tracker.feed(&text) {
                            let _ = events.send(SessionEvent::CwdChanged(cwd));
                        }
                        let _ = events.send(SessionEvent::Output(text));
                    }
                }
            }
            _ = async {
                match auxiliary_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                if let Some(kind) = auxiliary_startup.begin() {
                    let auxiliary_channel = match kind {
                        AuxiliaryChannelKind::Resources if resource_monitoring => {
                            open_auxiliary_channel(&handle, MON_CMD, "monitor").await
                        }
                        AuxiliaryChannelKind::Processes if resource_monitoring => {
                            open_auxiliary_channel(&handle, proc_command(process_detail), "process monitor").await
                        }
                        AuxiliaryChannelKind::Gpu if resource_monitoring => {
                            open_auxiliary_channel(&handle, GPU_CMD, "gpu monitor").await
                        }
                        AuxiliaryChannelKind::SystemInfo => {
                            open_auxiliary_channel(&handle, SYS_CMD, "system-info").await
                        }
                        _ => None,
                    };
                    let auxiliary_available = auxiliary_channel.is_some();

                    match kind {
                        AuxiliaryChannelKind::Resources => mon_channel = auxiliary_channel,
                        AuxiliaryChannelKind::Processes => proc_channel = auxiliary_channel,
                        AuxiliaryChannelKind::Gpu => gpu_channel = auxiliary_channel,
                        AuxiliaryChannelKind::SystemInfo => sys_channel = auxiliary_channel,
                    }
                    auxiliary_startup.complete();
                    auxiliary_deadline = auxiliary_startup
                        .pending()
                        .map(|next| tokio::time::Instant::now() + next.delay());
                    tracing::debug!(
                        "[SESSION_START] id={} stage={kind:?}-startup-finished available={} elapsed_ms={}",
                        session.id,
                        auxiliary_available,
                        session_started.elapsed().as_millis()
                    );
                } else {
                    auxiliary_deadline = None;
                }
            }
            cmd = commands.recv() => {
                match cmd {
                    Some(SessionCommand::RawInput(bytes)) => {
                        // Only log the byte count — never the bytes themselves,
                        // which are raw keystrokes and may contain passwords (#15).
                        tracing::debug!("ssh channel.data len={} bytes", bytes.len());
                        if !prompt_injected && prompt_setup_supported {
                            // The user is already talking to the remote side (a
                            // login question, an rc-file menu, the shell). Hold
                            // the setup back until their line is submitted and
                            // the shell is idle at a prompt again (#524, #542).
                            match classify_pre_setup_input(&bytes) {
                                PreSetupInput::TerminalReply => {}
                                PreSetupInput::Editing => {
                                    user_line_dirty = true;
                                    inject_deadline = None;
                                }
                                PreSetupInput::Submitted => user_line_dirty = false,
                            }
                        }
                        cwd_tracker.input(&bytes);
                        let is_interrupt = input_contains_interrupt(&bytes);
                        let bytes = terminal_encoder.encode(&bytes);
                        if let Err(err) = channel.data(&bytes[..]).await {
                            let _ = events.send(SessionEvent::Closed(format!("{}: {err}", t("写入失败", "write failed"))));
                            break;
                        }
                        if is_interrupt {
                            interrupt_epoch = interrupt_epoch.saturating_add(1);
                            let _ = events.send(SessionEvent::InterruptEpoch(interrupt_epoch));
                        }
                    }
                    Some(SessionCommand::TerminalReply { bytes, epoch }) => {
                        if !should_forward_terminal_reply(epoch, interrupt_epoch) {
                            tracing::debug!(
                                reply_epoch = epoch,
                                interrupt_epoch,
                                len = bytes.len(),
                                "dropping stale terminal reply after Ctrl+C"
                            );
                            continue;
                        }
                        tracing::debug!("ssh terminal reply len={} bytes", bytes.len());
                        let bytes = terminal_encoder.encode(&bytes);
                        if let Err(err) = channel.data(&bytes[..]).await {
                            let _ = events.send(SessionEvent::Closed(format!("{}: {err}", t("写入失败", "write failed"))));
                            break;
                        }
                    }
                    Some(SessionCommand::Resize(cols, rows)) => {
                        let _ = channel.window_change(cols, rows, 0, 0).await;
                    }
                    Some(SessionCommand::SetResourceMonitoring(enabled)) => {
                        if enabled == resource_monitoring || session.disable_shell_integration {
                            continue;
                        }
                        resource_monitoring = enabled;
                        if !enabled {
                            if let Some(monitor) = mon_channel.take() {
                                let _ = monitor.close().await;
                            }
                            if let Some(processes) = proc_channel.take() {
                                let _ = processes.close().await;
                            }
                            if let Some(gpu) = gpu_channel.take() {
                                let _ = gpu.close().await;
                            }
                            mon_buf.clear();
                            proc_buf.clear();
                            gpu_buf.clear();
                            gpu_empty_frames = 0;
                            gpu_retry_deadline = None;
                            // Hide the row immediately instead of leaving the
                            // last sample on screen.
                            let _ = events.send(SessionEvent::GpuStats { gpus: Vec::new() });
                        } else {
                            match handle.lock().await.channel_open_session().await {
                                Ok(monitor) => {
                                    if monitor.exec(true, MON_CMD).await.is_ok() {
                                        mon_channel = Some(monitor);
                                    }
                                }
                                Err(error) => tracing::warn!("monitor resume failed: {error}"),
                            }
                            match handle.lock().await.channel_open_session().await {
                                Ok(processes) => {
                                    if processes.exec(true, proc_command(process_detail)).await.is_ok() {
                                        proc_channel = Some(processes);
                                    }
                                }
                                Err(error) => tracing::warn!("process monitor resume failed: {error}"),
                            }
                            gpu_channel =
                                open_auxiliary_channel(&handle, GPU_CMD, "gpu monitor").await;
                            gpu_empty_frames = 0;
                            gpu_retry_deadline = None;
                            prev_cpu = None;
                            prev_net.clear();
                            prev_net_at = std::time::Instant::now();
                        }
                    }
                    Some(SessionCommand::SetProcessDetail(detail)) => {
                        if detail == process_detail || session.disable_shell_integration {
                            continue;
                        }
                        process_detail = detail;
                        // The flag alone is enough while monitoring is paused
                        // or the auxiliary startup has not opened the process
                        // channel yet (it builds its command from the flag).
                        if !resource_monitoring || proc_channel.is_none() {
                            continue;
                        }
                        if let Some(processes) = proc_channel.take() {
                            let _ = processes.close().await;
                        }
                        proc_buf.clear();
                        match handle.lock().await.channel_open_session().await {
                            Ok(processes) => {
                                if processes.exec(true, proc_command(process_detail)).await.is_ok() {
                                    proc_channel = Some(processes);
                                }
                            }
                            Err(error) => {
                                tracing::warn!("process sampler switch failed: {error}")
                            }
                        }
                    }
                    Some(SessionCommand::AddTunnel { id, forward }) => {
                        let entry = if forward.kind == "remote" {
                            start_remote_forward(&handle, &remote_forwards, id.clone(), forward, &events).await
                        } else {
                            start_runtime_forward(handle.clone(), id.clone(), forward, &events)
                        };
                        runtime_forwards.insert(id, entry);
                        emit_tunnel_update(&runtime_forwards, &events);
                    }
                    Some(SessionCommand::StopTunnel(id)) => {
                        if let Some(f) = runtime_forwards.get_mut(&id) {
                            stop_runtime_forward(f, &handle, &remote_forwards, &events).await;
                            emit_tunnel_update(&runtime_forwards, &events);
                        }
                    }
                    Some(SessionCommand::StartTunnel(id)) => {
                        if let Some(f) = runtime_forwards.get(&id) {
                            if f.info.active { continue; }
                            let forward = f.forward.clone();
                            let entry = if forward.kind == "remote" {
                                start_remote_forward(&handle, &remote_forwards, id.clone(), forward, &events).await
                            } else {
                                start_runtime_forward(handle.clone(), id.clone(), forward, &events)
                            };
                            runtime_forwards.insert(id, entry);
                            emit_tunnel_update(&runtime_forwards, &events);
                        }
                    }
                    Some(SessionCommand::DeleteTunnel(id)) => {
                        if let Some(f) = runtime_forwards.get_mut(&id) {
                            if stop_runtime_forward(f, &handle, &remote_forwards, &events).await {
                                runtime_forwards.remove(&id);
                            }
                            emit_tunnel_update(&runtime_forwards, &events);
                        }
                    }
                    Some(SessionCommand::KillProcess { pid, root_password, reply }) => {
                        let exec_handle = handle.clone();
                        tokio::spawn(async move {
                            let result = kill_remote_process(exec_handle, pid, root_password).await;
                            let _ = reply.send(result);
                        });
                    }
                    Some(SessionCommand::Close) | None => {
                        let _ = channel.eof().await;
                        break;
                    }
                }
            }
            // Shell output read during the probe (#644) comes first. A replayed
            // message is ready on the first poll, so select! always takes it.
            msg = async {
                match shell_backlog.pop_front() {
                    Some(msg) => msg,
                    None => channel.wait().await,
                }
            } => {
                match msg {
                    Some(ChannelMsg::Data { data }) => {
                        // Route the two ZMODEM handshakes in opposite directions:
                        // remote `sz` downloads into Downloads; remote `rz` opens
                        // a local multi-file picker and uploads the selection.
                        let zmodem_cooldown = zmodem_done_at
                            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2));
                        if let Some(direction) = (!zmodem_cooldown)
                            .then(|| zmodem_direction(&data))
                            .flatten()
                        {
                            let result = match direction {
                                ZmodemDirection::Download => {
                                    crate::terminal::zmodem::receive(&mut channel, &data, &events)
                                        .await
                                }
                                ZmodemDirection::Upload => {
                                    let files = tokio::task::spawn_blocking(|| {
                                        rfd::FileDialog::new()
                                            .set_title(t(
                                                "选择要通过 rz 上传的文件",
                                                "Choose files to upload via rz",
                                            ))
                                            .pick_files()
                                            .unwrap_or_default()
                                    })
                                    .await
                                    .unwrap_or_default();
                                    if files.is_empty() {
                                        let _ = channel.data(&ZMODEM_CANCEL[..]).await;
                                        let _ = events.send(SessionEvent::Output(format!(
                                            "\r\n[meatshell] {}\r\n",
                                            t("已取消 rz 上传", "rz upload cancelled")
                                        )));
                                        zmodem_done_at = Some(std::time::Instant::now());
                                        continue;
                                    }
                                    let _ = events.send(SessionEvent::Output(format!(
                                        "\r\n[meatshell] {} {}...\r\n",
                                        t("开始上传", "Uploading"),
                                        files
                                            .iter()
                                            .filter_map(|path| path.file_name())
                                            .map(|name| name.to_string_lossy())
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    )));
                                    crate::terminal::zmodem::send(
                                        &mut channel,
                                        &data,
                                        &files,
                                        &events,
                                    )
                                    .await
                                }
                            };
                            zmodem_done_at = Some(std::time::Instant::now());
                            match result {
                                Ok(leftover) => {
                                    // Bytes after the transfer (the shell prompt):
                                    // run them through the normal output path so
                                    // the prompt shows and the cwd updates.
                                    if !leftover.is_empty() {
                                        let text = terminal_decoder.decode(&leftover);
                                        if let Some(cwd) = cwd_tracker.feed(&text) {
                                            let _ =
                                                events.send(SessionEvent::CwdChanged(cwd));
                                        }
                                        let _ = events.send(SessionEvent::Output(text));
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("zmodem {direction:?} failed: {e:#}");
                                    let _ = channel.data(&ZMODEM_CANCEL[..]).await;
                                    let _ = events.send(SessionEvent::Output(format!(
                                        "\r\n[meatshell] {}: {e:#}\r\n",
                                        match direction {
                                            ZmodemDirection::Download => t(
                                                "ZMODEM 接收失败,已取消",
                                                "ZMODEM receive failed; cancelled",
                                            ),
                                            ZmodemDirection::Upload => t(
                                                "ZMODEM 上传失败,已取消",
                                                "ZMODEM upload failed; cancelled",
                                            ),
                                        }
                                    )));
                                }
                            }
                            continue;
                        }

                        let chunk = terminal_decoder.decode(&data);

                        if first_terminal_output {
                            first_terminal_output = false;
                            tracing::info!(
                                "[SESSION_START] id={} stage=first-terminal-output elapsed_ms={}",
                                session.id,
                                session_started.elapsed().as_millis()
                            );
                        }

                        // Schedule the PROMPT_COMMAND setup, unless shell
                        // integration is disabled for this session (e.g. a
                        // Windows pwsh/cmd server) (#140). It used to be typed
                        // on the first non-empty chunk, which is often only the
                        // `Last login:` banner printed before the rc files run;
                        // a menu or `read` they start then swallowed the command
                        // and the terminal froze (#524). Now every chunk is shown
                        // as it arrives and pushes the injection back until the
                        // shell has been quiet for PROMPT_SETUP_SETTLE (see the
                        // `inject_deadline` arm above).
                        if !prompt_injected && prompt_setup_supported {
                            track_current_line(&mut setup_current_line, &chunk);
                            if inject_deadline.is_some() || !chunk.trim().is_empty() {
                                inject_deadline =
                                    Some(tokio::time::Instant::now() + PROMPT_SETUP_SETTLE);
                            }
                        }

                        // While suppressing, wait for the private OSC 699 completion
                        // marker emitted by the executed setup command. Do not infer
                        // completion from echoed text size: zsh/ZLE may redraw the
                        // long input line often enough to exceed 16 KiB before it
                        // executes, which previously released the internal command
                        // onto the terminal (#344). Output before the marker is
                        // private setup echo and is safely discarded; the rolling
                        // buffer remains bounded while preserving split markers.
                        let mut text = if suppress_echo {
                            echo_buf.push_str(&chunk);
                            if let Some(tail) = take_after_prompt_setup_done(&mut echo_buf) {
                                suppress_echo = false;
                                suppress_deadline = None;
                                late_prompt_echo_pending = false;
                                tracing::info!("[SESSION_START] id={} stage=shell-setup-ready", session.id);
                                tail
                            } else {
                                bound_prompt_setup_echo(&mut echo_buf);
                                continue; // keep buffering; show nothing yet
                            }
                        } else {
                            let mut clean = chunk;
                            strip_pending_prompt_setup_echo(
                                &mut clean,
                                &mut late_prompt_echo_pending,
                            );
                            if prompt_injected {
                                // A marker arriving after the #524 timeout.
                                strip_prompt_setup_done(&mut clean);
                            }
                            clean
                        };

                        // OSC 7 remains authoritative. Some Bash configurations
                        // also report root's absolute directory in OSC 0/2 titles
                        // after sudo discards our hook. Only complete control
                        // strings count; visible prompt text never does.
                        if let Some(cwd) = cwd_tracker.feed(&text) {
                            let _ = events.send(SessionEvent::CwdChanged(cwd));
                        }

                        // Capture commands run in the terminal via our OSC 697
                        // hook, and strip the sequence so it never reaches the
                        // renderer (#113). Skip our own injected setup line in the
                        // rare case HISTCONTROL=ignorespace isn't in effect.
                        while let Some((cmd, range)) = extract_osc_command(&text) {
                            text.replace_range(range, "");
                            let cmd = cmd.trim();
                            if !cmd.is_empty() && !cmd.contains("__ms7") {
                                let _ = events.send(SessionEvent::CommandRan(cmd.to_string()));
                            }
                        }

                        for (response, append_enter) in trigger_engine.feed(&text) {
                            let mut bytes = response.as_str().as_bytes().to_vec();
                            if append_enter {
                                bytes.push(b'\r');
                            }
                            cwd_tracker.input(&bytes);
                            let encoded = terminal_encoder.encode(&bytes);
                            if let Err(error) = channel.data(&encoded[..]).await {
                                tracing::warn!("session trigger response failed: {error}");
                            }
                        }
                        let _ = events.send(SessionEvent::Output(text));
                    }
                    Some(ChannelMsg::ExtendedData { data, ext: _ }) => {
                        let text = extended_decoder.decode(&data);
                        if let Some(cwd) = cwd_tracker.feed(&text) {
                            let _ = events.send(SessionEvent::CwdChanged(cwd));
                        }
                        for (response, append_enter) in trigger_engine.feed(&text) {
                            let mut bytes = response.as_str().as_bytes().to_vec();
                            if append_enter {
                                bytes.push(b'\r');
                            }
                            cwd_tracker.input(&bytes);
                            let encoded = terminal_encoder.encode(&bytes);
                            if let Err(error) = channel.data(&encoded[..]).await {
                                tracing::warn!("session trigger response failed: {error}");
                            }
                        }
                        let _ = events.send(SessionEvent::Output(text));
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => {
                        tracing::warn!(host = %session.host, exit_status, "SSH shell exited");
                        let _ = events.send(SessionEvent::Status(
                            format!("{} (code {exit_status})", t("远程进程退出", "remote process exited")),
                        ));
                    }
                    Some(ChannelMsg::ExitSignal { signal_name, core_dumped, error_message, .. }) => {
                        tracing::warn!(host = %session.host, signal = ?signal_name,
                            core_dumped, message = ?error_message, "SSH shell terminated by signal");
                    }
                    Some(ChannelMsg::Close) => {
                        tracing::warn!(host = %session.host,
                            compatibility_mode = session.disable_shell_integration,
                            elapsed_ms = session_started.elapsed().as_millis(),
                            "SSH shell channel closed by peer");
                        break;
                    }
                    None => {
                        tracing::warn!(host = %session.host,
                            compatibility_mode = session.disable_shell_integration,
                            elapsed_ms = session_started.elapsed().as_millis(),
                            "SSH shell channel receiver ended; check transport disconnect log");
                        break;
                    }
                    _ => {}
                }
            }
            // Remote resource monitor channel.  The `async { ... }` lets us poll
            // an Option<Channel>: once the monitor channel closes we replace it
            // with `pending()` so this arm simply never fires again.
            mon = async {
                match mon_channel.as_mut() {
                    Some(ch) => ch.wait().await,
                    None => std::future::pending().await,
                }
            } => {
                match mon {
                    Some(ChannelMsg::Data { data }) => {
                        mon_buf.push_str(&String::from_utf8_lossy(&data));
                        // Process every complete sample terminated by the marker.
                        while let Some(idx) = mon_buf.find("__MSTICK__") {
                            let block = mon_buf[..idx].to_string();
                            let rest = mon_buf[idx + "__MSTICK__".len()..]
                                .trim_start_matches(['\r', '\n'])
                                .to_string();
                            mon_buf = rest;
                            if let Some(stats) = parse_monitor_block(
                                &block,
                                &mut prev_cpu,
                                &mut prev_net,
                                &mut prev_net_at,
                            ) {
                                let _ = events.send(stats);
                            }
                        }
                        // Bound the leftover (incomplete) tail: a server that
                        // streams data but never emits the __MSTICK__ marker must
                        // not grow this buffer without limit (memory DoS, #27).
                        // A real sample is a few KiB; 1 MiB is a generous ceiling.
                        const MON_BUF_CAP: usize = 1 << 20;
                        if mon_buf.len() > MON_BUF_CAP {
                            mon_buf.clear();
                        }
                    }
                    Some(ChannelMsg::Close) | None => {
                        mon_channel = None;
                    }
                    _ => {}
                }
            }
            sys = async {
                match sys_channel.as_mut() {
                    Some(ch) => ch.wait().await,
                    None => std::future::pending().await,
                }
            } => {
                match sys {
                    Some(ChannelMsg::Data { data }) => {
                        sys_buf.push_str(&String::from_utf8_lossy(&data));
                        if let Some(idx) = sys_buf.find("__MSTICK__") {
                            let block = sys_buf[..idx].to_string();
                            let mut detail_cpu = None;
                            let mut detail_net = std::collections::HashMap::new();
                            let mut detail_at = std::time::Instant::now();
                            if let Some(details) = parse_monitor_block(
                                &block,
                                &mut detail_cpu,
                                &mut detail_net,
                                &mut detail_at,
                            ) {
                                let _ = events.send(details);
                            }
                            sys_buf.clear();
                            sys_channel = None;
                        }
                    }
                    Some(ChannelMsg::Close) | None => {
                        sys_channel = None;
                    }
                    _ => {}
                }
            }
            proc_msg = async {
                match proc_channel.as_mut() {
                    Some(ch) => ch.wait().await,
                    None => std::future::pending().await,
                }
            } => {
                match proc_msg {
                    Some(ChannelMsg::Data { data }) => {
                        proc_buf.push_str(&String::from_utf8_lossy(&data));
                        while let Some(idx) = proc_buf.find("__PSTICK__") {
                            let block = proc_buf[..idx].to_string();
                            proc_buf = proc_buf[idx + "__PSTICK__".len()..]
                                .trim_start_matches(['\r', '\n'])
                                .to_string();
                            let (current_user, procs) = parse_process_block(&block);
                            let _ = events.send(SessionEvent::ProcessStats {
                                current_user,
                                procs,
                            });
                        }
                        const PROC_BUF_CAP: usize = 1 << 18;
                        if proc_buf.len() > PROC_BUF_CAP {
                            proc_buf.clear();
                        }
                    }
                    Some(ChannelMsg::Close) | None => proc_channel = None,
                    _ => {}
                }
            }
            gpu_msg = async {
                match gpu_channel.as_mut() {
                    Some(ch) => ch.wait().await,
                    None => std::future::pending().await,
                }
            } => {
                match gpu_msg {
                    Some(ChannelMsg::Data { data }) => {
                        gpu_buf.push_str(&String::from_utf8_lossy(&data));
                        while let Some(idx) = gpu_buf.find("__GSTICK__") {
                            let block = gpu_buf[..idx].to_string();
                            gpu_buf = gpu_buf[idx + "__GSTICK__".len()..]
                                .trim_start_matches(['\r', '\n'])
                                .to_string();
                            let gpus = parse_gpu_block(&block);
                            if gpus.is_empty() {
                                gpu_empty_frames = gpu_empty_frames.saturating_add(1);
                            } else {
                                gpu_empty_frames = 0;
                            }
                            let _ = events.send(SessionEvent::GpuStats { gpus });
                        }
                        if gpu_empty_frames >= GPU_EMPTY_FRAME_LIMIT {
                            // nvidia-smi present but no usable driver (NVML
                            // version mismatch, driver upgrade, module reload):
                            // stop spawning it every frame, but schedule a retry
                            // so a recovering driver reappears on its own.
                            if let Some(gpu) = gpu_channel.take() {
                                let _ = gpu.close().await;
                            }
                            gpu_empty_frames = 0;
                            gpu_retry_deadline =
                                Some(tokio::time::Instant::now() + GPU_RETRY_DELAY);
                            tracing::debug!(
                                "[GPU] no usable sample; retrying in {:?}",
                                GPU_RETRY_DELAY
                            );
                        }
                        // A GPU frame is a few hundred bytes; 64 KiB is a
                        // generous ceiling for a server that never terminates
                        // a sample.
                        const GPU_BUF_CAP: usize = 1 << 16;
                        if gpu_buf.len() > GPU_BUF_CAP {
                            gpu_buf.clear();
                        }
                    }
                    Some(ChannelMsg::Close) | None => {
                        gpu_channel = None;
                        // No nvidia-smi on the host, or the channel died:
                        // clear the row rather than showing a stale sample.
                        let _ = events.send(SessionEvent::GpuStats { gpus: Vec::new() });
                    }
                    _ => {}
                }
            }
            _ = async {
                match gpu_retry_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                gpu_retry_deadline = None;
                if resource_monitoring {
                    gpu_channel =
                        open_auxiliary_channel(&handle, GPU_CMD, "gpu monitor").await;
                    gpu_empty_frames = 0;
                    tracing::debug!("[GPU] retrying nvidia-smi channel");
                }
            }
        }
    }

    // Tear down any port-forward listeners (#56); -R forwards die with the
    // session's disconnect below.
    for f in runtime_forwards.into_values() {
        if let Some(task) = f.task {
            task.abort();
        }
    }

    disconnect_ssh(&*handle.lock().await, "bye").await;
    // The shell pump loop only exits when the channel closes / EOFs (incl. a
    // peer/bastion-initiated disconnect), so record it for #86 diagnostics.
    tracing::warn!("ssh connection closed ({}@{})", session.user, session.host);
    let _ = events.send(SessionEvent::Closed(
        t("连接已关闭", "connection closed").into(),
    ));
    Ok(())
}

fn parse_process_block(block: &str) -> (String, Vec<ProcInfo>) {
    // The sampler streams up to 160 rows; accept more than the old 40-row cap
    // so name/port searches can reach idle daemons too, while still bounding a
    // hostile server's output.
    const MAX_STREAMED_PROCESSES: usize = 200;
    enum Section {
        None,
        User,
        Processes,
        Ports,
    }
    let mut section = Section::None;
    let mut current_user = String::new();
    let mut procs = Vec::new();
    let mut ports_by_pid: std::collections::HashMap<u32, Vec<u16>> = std::collections::HashMap::new();
    let mut port_entries = 0usize;
    for line in block.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match line {
            "__ME__" => section = Section::User,
            "__PS__" => section = Section::Processes,
            "__PORTS__" => section = Section::Ports,
            _ => match section {
                Section::User if current_user.is_empty() => current_user = line.to_string(),
                Section::Processes if procs.len() < MAX_STREAMED_PROCESSES => {
                    if let Some(process) = parse_ps_line(line) {
                        procs.push(process);
                    }
                }
                Section::Ports if port_entries < 400 => {
                    if let Some((pid, port)) = parse_listen_line(line) {
                        let ports = ports_by_pid.entry(pid).or_default();
                        if ports.len() < 16 && !ports.contains(&port) {
                            ports.push(port);
                            port_entries += 1;
                        }
                    }
                }
                _ => {}
            },
        }
    }
    for process in &mut procs {
        if let Some(ports) = ports_by_pid.remove(&process.pid) {
            process.ports = ports;
        }
    }
    (current_user, procs)
}

/// Parse one GPU sample block (one `nvidia-smi --query-gpu` run per frame).
/// Empty when the host has no NVIDIA tooling or the query failed.
fn parse_gpu_block(block: &str) -> Vec<GpuSample> {
    // A real machine has at most a few dozen GPUs; a hostile server must not be
    // able to flood the sidebar with fabricated rows (#27).
    const MAX_GPU_ENTRIES: usize = 32;
    let mut gpus = Vec::new();
    for line in block.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if gpus.len() >= MAX_GPU_ENTRIES {
            break;
        }
        // `--format=csv,noheader` should not emit a header, but tolerate one.
        if line.starts_with('#') || line.starts_with("index,") {
            continue;
        }
        if let Some(gpu) = parse_gpu_line(line) {
            gpus.push(gpu);
        }
    }
    gpus
}

/// Parse one `nvidia-smi --format=csv,noheader,nounits` row:
/// `index, name, utilization.gpu, memory.used, memory.total`.
/// Unsupported fields (`[N/A]`, `N/A`, `[Not Supported]`) become `None` so a
/// vGPU that only reports memory still gets a row.
fn parse_gpu_line(line: &str) -> Option<GpuSample> {
    let mut fields = line.split(',');
    let index: u32 = fields.next()?.trim().parse().ok()?;
    let name = fields.next()?.trim();
    if name.is_empty() {
        return None;
    }
    let utilization = fields.next().and_then(parse_gpu_percent);
    let mem_used_mib = fields.next().and_then(parse_gpu_mib);
    let mem_total_mib = fields.next().and_then(parse_gpu_mib);
    if utilization.is_none() && mem_used_mib.is_none() && mem_total_mib.is_none() {
        return None;
    }
    Some(GpuSample {
        index,
        name: name.to_string(),
        utilization,
        mem_used_mib,
        mem_total_mib,
    })
}

fn gpu_field_missing(raw: &str) -> bool {
    let value = raw.trim();
    value.is_empty()
        || value.eq_ignore_ascii_case("n/a")
        || value.eq_ignore_ascii_case("[n/a]")
        || value.eq_ignore_ascii_case("[not supported]")
}

fn parse_gpu_percent(raw: &str) -> Option<f32> {
    if gpu_field_missing(raw) {
        return None;
    }
    raw.trim()
        .parse::<f32>()
        .ok()
        .map(|percent| (percent / 100.0).clamp(0.0, 1.0))
}

fn parse_gpu_mib(raw: &str) -> Option<u64> {
    if gpu_field_missing(raw) {
        return None;
    }
    raw.trim().parse().ok()
}

/// Parse one monitor sample (a block of `/proc/stat` cpu line + `/proc/meminfo`
/// fields) into a [`SessionEvent::ResourceStats`].
///
/// CPU usage needs two consecutive `/proc/stat` snapshots; `prev` carries the
/// previous (total, idle) jiffies across calls.  The first sample therefore
/// reports 0% (no baseline yet).
fn parse_monitor_block(
    block: &str,
    prev: &mut Option<(u64, u64)>,
    prev_net: &mut std::collections::HashMap<String, (u64, u64)>,
    prev_net_at: &mut std::time::Instant,
) -> Option<SessionEvent> {
    let mut cpu_total = 0u64;
    let mut cpu_idle = 0u64;
    let mut have_cpu = false;
    let mut mem_total = 0u64;
    let mut mem_avail = 0u64;
    let mut mem_buffers = 0u64;
    let mut mem_cached = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    let mut cpu_nums: Vec<u64> = Vec::new();
    // Raw /proc/net/dev counters this sample: iface -> (rx_bytes, tx_bytes).
    let mut net_now: Vec<(String, u64, u64)> = Vec::new();
    // Filesystems from `df -kP`: (mount, available_bytes, total_bytes).
    let mut disks: Vec<(String, u64, u64)> = Vec::new();
    // Dedup duplicate filesystems before they reach the panel (#38): NAS boxes
    // (FNOS …) report the same underlying volume dozens of times — one Docker
    // overlay mount per container layer, all with identical size. Like dropping rows
    // into a Set: skip a (total, available) we've already shown. `df` lists the real
    // mount first, so that's the one kept.
    let mut seen_fs: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
    // Processes from `ps` (#23): top-by-CPU rows.
    let mut procs: Vec<ProcInfo> = Vec::new();
    let mut current_user = String::new();
    let mut sys_kv: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    // The sample is split into sections by `echo` markers; everything before the
    // first marker is the cpu/mem/net block.
    enum Section {
        Top,
        Df,
        Me,
        Ps,
        Sys,
    }
    let mut section = Section::Top;

    // Cap how many interfaces / filesystems / processes we accept from one sample
    // so a hostile server can't flood the parser and sidebar with fabricated rows
    // (#27). No real machine has anywhere near this many.
    const MAX_MON_ENTRIES: usize = 64;

    for line in block.lines() {
        if line == "__DF__" {
            section = Section::Df;
            continue;
        }
        if line == "__PS__" {
            section = Section::Ps;
            continue;
        }
        if line == "__ME__" {
            section = Section::Me;
            continue;
        }
        if line == "__SYS__" {
            section = Section::Sys;
            continue;
        }
        match section {
            Section::Df => {
                if disks.len() < MAX_MON_ENTRIES {
                    if let Some((mount, avail, total)) = parse_df_line(line) {
                        // Set-style dedup: skip a filesystem whose (total, available)
                        // we've already added — collapses the dozens of identical
                        // Docker overlay mounts a NAS reports down to one row (#38).
                        if seen_fs.insert((total, avail)) {
                            disks.push((mount, avail, total));
                        }
                    }
                }
                continue;
            }
            Section::Ps => {
                if procs.len() < MAX_MON_ENTRIES {
                    if let Some(p) = parse_ps_line(line) {
                        procs.push(p);
                    }
                }
                continue;
            }
            Section::Me => {
                if current_user.is_empty() {
                    current_user = line.trim().chars().take(64).collect();
                }
                continue;
            }
            Section::Sys => {
                if let Some((k, v)) = line.split_once('=') {
                    sys_kv.insert(k.trim().to_string(), v.trim().to_string());
                }
                continue;
            }
            Section::Top => {}
        }
        if let Some(rest) = line.strip_prefix("cpu ") {
            let nums: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            // user nice system idle iowait irq softirq steal ...
            if nums.len() >= 4 {
                // Saturating arithmetic: a server can send arbitrary jiffy
                // values, and a plain sum/add would panic on overflow in debug.
                cpu_total = nums.iter().copied().fold(0u64, u64::saturating_add);
                cpu_idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0)); // idle + iowait
                have_cpu = true;
                cpu_nums = nums;
            }
        } else if let Some(v) = line.strip_prefix("MemTotal:") {
            mem_total = parse_meminfo_kib(v);
        } else if let Some(v) = line.strip_prefix("MemAvailable:") {
            mem_avail = parse_meminfo_kib(v);
        } else if let Some(v) = line.strip_prefix("Buffers:") {
            mem_buffers = parse_meminfo_kib(v);
        } else if let Some(v) = line.strip_prefix("Cached:") {
            mem_cached = parse_meminfo_kib(v);
        } else if let Some(v) = line.strip_prefix("SwapTotal:") {
            swap_total = parse_meminfo_kib(v);
        } else if let Some(v) = line.strip_prefix("SwapFree:") {
            swap_free = parse_meminfo_kib(v);
        } else if net_now.len() < MAX_MON_ENTRIES {
            if let Some((iface, counters)) = parse_net_dev_line(line) {
                net_now.push((iface, counters.0, counters.1));
            }
        }
    }

    // Convert raw byte counters into per-second rates using the previous sample.
    let now = std::time::Instant::now();
    let elapsed = now.duration_since(*prev_net_at).as_secs_f64().max(0.001);
    let mut net: Vec<(String, u64, u64)> = Vec::new();
    let net_counters = net_now.clone();
    if !net_now.is_empty() {
        for (iface, rx, tx) in &net_now {
            if let Some((prx, ptx)) = prev_net.get(iface) {
                let rx_bps = (rx.saturating_sub(*prx) as f64 / elapsed) as u64;
                let tx_bps = (tx.saturating_sub(*ptx) as f64 / elapsed) as u64;
                net.push((iface.clone(), rx_bps, tx_bps));
            }
        }
        prev_net.clear();
        for (iface, rx, tx) in net_now {
            prev_net.insert(iface, (rx, tx));
        }
        *prev_net_at = now;
        // Show busiest first so the default-selected NIC is the active one.
        net.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)));
    }

    let cpu_percent = if have_cpu {
        let result = match *prev {
            Some((ptotal, pidle)) => {
                let dt = cpu_total.saturating_sub(ptotal);
                let di = cpu_idle.saturating_sub(pidle);
                if dt > 0 {
                    (1.0 - di as f32 / dt as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        *prev = Some((cpu_total, cpu_idle));
        result
    } else {
        0.0
    };

    // Need at least memory numbers to be a useful sample.
    if mem_total == 0 {
        return None;
    }

    let sys = (!sys_kv.is_empty()).then(|| {
        build_system_details(
            &sys_kv,
            &cpu_nums,
            mem_total,
            mem_avail,
            mem_buffers,
            mem_cached,
            swap_total,
            swap_free,
            &net_counters,
            &disks,
        )
    });

    Some(SessionEvent::ResourceStats {
        cpu_percent,
        mem_used_kib: mem_total.saturating_sub(mem_avail),
        mem_total_kib: mem_total,
        swap_used_kib: swap_total.saturating_sub(swap_free),
        swap_total_kib: swap_total,
        net,
        disks,
        current_user,
        procs,
        sys,
    })
}

fn sys_value(sys: &std::collections::HashMap<String, String>, key: &str) -> String {
    sys.get(key)
        .filter(|v| !v.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "-".to_string())
}

fn kib_size(kib: u64) -> String {
    format_size(kib.saturating_mul(1024))
}

fn percent_text(used: u64, total: u64) -> String {
    if total == 0 {
        "-".to_string()
    } else {
        format!("{:.1}%", used as f64 * 100.0 / total as f64)
    }
}

fn cpu_usage_rows(nums: &[u64]) -> Vec<(String, String)> {
    let labels = [
        ("用户", "User"),
        ("Nice", "Nice"),
        ("系统", "System"),
        ("空闲", "Idle"),
        ("IO", "IO"),
        ("硬件中断", "IRQ"),
        ("软件中断", "SoftIRQ"),
        ("实时", "Steal"),
    ];
    let total = nums.iter().copied().fold(0u64, u64::saturating_add);
    labels
        .iter()
        .enumerate()
        .map(|(idx, (zh, en))| {
            let value = nums.get(idx).copied().unwrap_or(0);
            let pct = if total == 0 {
                "0.0%".to_string()
            } else {
                format!("{:.1}%", value as f64 * 100.0 / total as f64)
            };
            (t(zh, en).to_string(), pct)
        })
        .collect()
}

fn build_system_details(
    sys: &std::collections::HashMap<String, String>,
    cpu_nums: &[u64],
    mem_total: u64,
    mem_avail: u64,
    mem_buffers: u64,
    mem_cached: u64,
    swap_total: u64,
    swap_free: u64,
    net_counters: &[(String, u64, u64)],
    disks: &[(String, u64, u64)],
) -> SystemDetails {
    let mem_used = mem_total.saturating_sub(mem_avail);
    let swap_used = swap_total.saturating_sub(swap_free);
    let cpu_model = sys_value(sys, "CPU_MODEL");
    let gpu = sys.get("GPU").cloned().unwrap_or_default();
    let gpu_info = if gpu.trim().is_empty() {
        Vec::new()
    } else {
        vec![
            (t("名称", "Name").to_string(), gpu),
            (t("厂商", "Vendor").to_string(), "-".to_string()),
            (t("驱动", "Driver").to_string(), "-".to_string()),
            (t("内存", "Memory").to_string(), "-".to_string()),
        ]
    };

    SystemDetails {
        overview: vec![
            (
                t("操作系统", "Operating system").to_string(),
                sys_value(sys, "OS"),
            ),
            (
                t("内核版本", "Kernel version").to_string(),
                sys_value(sys, "KERNEL_RELEASE"),
            ),
            (
                t("主机名称", "Hostname").to_string(),
                sys_value(sys, "HOSTNAME"),
            ),
            (t("IP", "IP").to_string(), sys_value(sys, "IPS")),
            (t("负载", "Load").to_string(), sys_value(sys, "LOAD")),
            (t("内核", "Kernel").to_string(), sys_value(sys, "KERNEL")),
            (
                t("硬件架构", "Architecture").to_string(),
                sys_value(sys, "ARCH"),
            ),
            (t("连接", "Connection").to_string(), sys_value(sys, "IPS")),
            (t("运行", "Uptime").to_string(), sys_value(sys, "UPTIME")),
        ],
        cpu_info: vec![
            (t("名称", "Name").to_string(), cpu_model),
            (
                t("核心数", "Cores").to_string(),
                sys_value(sys, "CPU_CORES"),
            ),
            (t("频率", "Frequency").to_string(), "-".to_string()),
            (t("缓存", "Cache").to_string(), sys_value(sys, "CPU_CACHE")),
            ("BogoMips".to_string(), sys_value(sys, "CPU_BOGO")),
        ],
        gpu_info,
        cpu_usage: cpu_usage_rows(cpu_nums),
        memory: vec![
            (t("总计", "Total").to_string(), kib_size(mem_total)),
            (t("已使用", "Used").to_string(), kib_size(mem_used)),
            (t("剩余", "Free").to_string(), kib_size(mem_avail)),
            (
                t("已用", "Usage").to_string(),
                percent_text(mem_used, mem_total),
            ),
            (t("缓冲", "Buffers").to_string(), kib_size(mem_buffers)),
            (t("缓存", "Cached").to_string(), kib_size(mem_cached)),
        ],
        swap: vec![
            (t("总计", "Total").to_string(), kib_size(swap_total)),
            (t("已使用", "Used").to_string(), kib_size(swap_used)),
            (t("剩余", "Free").to_string(), kib_size(swap_free)),
            (
                t("已用", "Usage").to_string(),
                percent_text(swap_used, swap_total),
            ),
        ],
        networks: net_counters
            .iter()
            .map(|(name, rx, tx)| {
                (
                    name.clone(),
                    format_size(*tx),
                    format_size(*rx),
                    "-".to_string(),
                    "-".to_string(),
                )
            })
            .collect(),
        filesystems: disks
            .iter()
            .map(|(mount, avail, total)| {
                let used = total.saturating_sub(*avail);
                (
                    mount.clone(),
                    format_size(*total),
                    percent_text(used, *total),
                    format_size(*avail),
                    mount.clone(),
                )
            })
            .collect(),
    }
}

/// Parse one `ps -eo pid,user,pcpu,pmem,rss,args` line into a [`ProcInfo`]. The
/// header row (`PID` is not numeric) and any malformed line yield `None`.
/// `args` (everything past the fixed columns) keeps internal spacing collapsed
/// — fine for a display-only command column. Samples from hosts whose `ps`
/// lacks `rss` still parse: the token after `pmem` is treated as the start of
/// the command when it is not numeric.
fn parse_ps_line(line: &str) -> Option<ProcInfo> {
    let mut it = line.split_whitespace();
    let pid: u32 = it.next()?.parse().ok()?;
    let user = it.next()?.to_string();
    let cpu: f32 = it.next()?.parse().ok()?;
    let mem: f32 = it.next()?.parse().ok()?;
    let token = it.next()?;
    let (rss_kib, command) = match token.parse::<u64>() {
        Ok(rss) => (rss, it.collect::<Vec<_>>().join(" ")),
        Err(_) => (
            0,
            std::iter::once(token)
                .chain(it)
                .collect::<Vec<_>>()
                .join(" "),
        ),
    };
    if command.is_empty() {
        return None;
    }
    Some(ProcInfo {
        pid,
        user,
        cpu,
        mem,
        mem_mb: rss_kib as f32 / 1024.0,
        command,
        ports: Vec::new(),
    })
}

/// Parse one listening-socket row from `ss -tulpn(H)` or `netstat -tulpn` into
/// `(pid, port)`. Both formats put the local address in a different column, so
/// the parser keys off the `pid=` marker (`ss`) versus the trailing
/// `pid/program` field (`netstat`). Rows without an owning PID (kernels,
/// unprivileged sockets) yield `None`.
fn parse_listen_line(line: &str) -> Option<(u32, u16)> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let (pid, local) = if let Some(idx) = line.find("pid=") {
        let digits: String = line[idx + "pid=".len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        (digits.parse::<u32>().ok()?, *fields.get(4)?)
    } else {
        let last = fields.last()?;
        let (pid, _program) = last.split_once('/')?;
        (pid.parse::<u32>().ok()?, *fields.get(3)?)
    };
    // Strip the address part; IPv4 "0.0.0.0:3306", IPv6 "[::]:22", wildcard "*".
    let port = local.rsplit(':').next()?.parse::<u16>().ok()?;
    (port > 0).then_some((pid, port))
}

/// Parse one `df -kP` data line into `(mount, available_bytes, total_bytes)`.
/// Columns: `Filesystem 1024-blocks Used Available Capacity Mounted-on`.
fn parse_df_line(line: &str) -> Option<(String, u64, u64)> {
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() < 6 || f[0] == "Filesystem" {
        return None;
    }
    let total_kb: u64 = f[1].parse().ok()?;
    let avail_kb: u64 = f[3].parse().ok()?;
    if total_kb == 0 {
        return None;
    }
    // Mount point is the last column (joined in case it contains spaces).
    let mount = f[5..].join(" ");
    // Saturating: a server can report arbitrary block counts; KiB→bytes must
    // not overflow-panic in debug (#27).
    Some((
        mount,
        avail_kb.saturating_mul(1024),
        total_kb.saturating_mul(1024),
    ))
}

/// Extract the leading integer (KiB) from a `/proc/meminfo` value like
/// `"  3288560 kB"`.
fn parse_meminfo_kib(s: &str) -> u64 {
    s.split_whitespace()
        .next()
        .and_then(|x| x.parse().ok())
        .unwrap_or(0)
}

/// Parse one `/proc/net/dev` data line into `(iface, (rx_bytes, tx_bytes))`.
/// Format: `  eth0: <rx_bytes> <rx_pkts> ... <tx_bytes> <tx_pkts> ...`
/// (16 numeric columns; rx_bytes is col 0, tx_bytes is col 8).  The `lo`
/// loopback interface is skipped — it never reflects real traffic.
fn parse_net_dev_line(line: &str) -> Option<(String, (u64, u64))> {
    let (name, rest) = line.split_once(':')?;
    let iface = name.trim();
    if iface.is_empty() || iface == "lo" || iface.contains(' ') {
        return None;
    }
    let nums: Vec<u64> = rest
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    if nums.len() < 9 {
        return None;
    }
    Some((iface.to_string(), (nums[0], nums[8])))
}

/// True if a keyboard-interactive prompt is asking for a second factor (an MFA /
/// OTP / verification code) rather than the account password. We answer password
/// challenges automatically with the stored password but must ask the user for
/// these (#86-MFA). Heuristic over the common English/Chinese wordings used by
/// JumpServer, Google Authenticator (PAM), Duo, etc.
fn looks_like_mfa(prompt: &str) -> bool {
    let t = prompt.to_lowercase();
    t.contains("code")
        || t.contains("otp")
        || t.contains("mfa")
        || t.contains("2fa")
        || t.contains("factor") // two-factor / second factor
        || t.contains("duo")
        || t.contains("verification")
        || t.contains("verify")
        || t.contains("token")
        || t.contains("authenticator")
        || t.contains("passcode")
        || t.contains("one-time")
        || t.contains("one time")
        || t.contains("验证码")
        || t.contains("动态")
        || t.contains("令牌")
}

/// Authenticate via `keyboard-interactive`. The stored password answers the
/// first password challenge automatically (the JumpServer-style bastions that
/// disable the plain `password` method, #86); any *other* challenge — an MFA /
/// verification-code prompt — is shown to the user, whose typed answer is sent
/// back. This is what makes MFA-enabled bastions (JumpServer with MFA forced on)
/// work (#86-MFA).
pub(crate) async fn keyboard_interactive_auth<H>(
    handle: &mut Handle<H>,
    user: &str,
    password: &str,
    session_id: &str,
    host: &str,
    events: &UnboundedSender<SessionEvent>,
) -> Result<bool>
where
    H: Handler + 'static,
    H::Error: std::error::Error + Send + Sync + 'static,
{
    use russh::client::KeyboardInteractiveAuthResponse as Kb;
    let stage = format!("keyboard-interactive authentication at {host}");
    let mut res = network_stage(
        &stage,
        handle.authenticate_keyboard_interactive_start(user.to_string(), None),
    )
    .await?;
    let mut password_used = false;
    // Bound the exchange so a misbehaving server can't loop us forever.
    for _ in 0..16 {
        match res {
            Kb::Success => return Ok(true),
            Kb::Failure { .. } => return Ok(false),
            Kb::InfoRequest { prompts, .. } => {
                let mut responses = Vec::with_capacity(prompts.len());
                for p in &prompts {
                    // Use the stored password for the first password-like
                    // challenge; ask the user for everything else (MFA codes).
                    if !password_used && !password.is_empty() && !looks_like_mfa(&p.prompt) {
                        responses.push(password.to_string());
                        password_used = true;
                    } else {
                        match ask_mfa_prompt(session_id, host, &p.prompt, p.echo, events).await {
                            Some(answer) => responses.push(answer),
                            None => return Ok(false), // user cancelled
                        }
                    }
                }
                res = network_stage(
                    &stage,
                    handle.authenticate_keyboard_interactive_respond(responses),
                )
                .await?;
            }
        }
    }
    Ok(false)
}

/// Ask the UI for a single keyboard-interactive answer (an MFA / verification
/// code), blocking until the user responds. `None` = cancelled or no UI (#86-MFA).
async fn ask_mfa_prompt(
    session_id: &str,
    host: &str,
    prompt: &str,
    echo: bool,
    events: &UnboundedSender<SessionEvent>,
) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let sent = events.send(SessionEvent::MfaPrompt {
        session_id: session_id.to_string(),
        host: host.to_string(),
        prompt: prompt.to_string(),
        echo,
        responder: MfaResponder::new(tx),
    });
    if sent.is_err() {
        return None; // no UI to ask
    }
    rx.await.ok().flatten()
}

/// Client handler. Verifies the server host key against the known_hosts store,
/// prompting the user on first contact / on a changed key (#109-5).
///
/// Carries the remote-forward (-R) map so we can service channels the server
/// opens back to us: server bind-port → local `(host, port)` target (#56).
pub(crate) struct ClientHandler {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) remote_forwards: RemoteForwardMap,
    pub(crate) x11_state: X11RuntimeState,
    pub(crate) events: UnboundedSender<SessionEvent>,
    host_key_wait: HostKeyWait,
}

impl HandshakeHandler for ClientHandler {
    fn host_key_wait(&self) -> &HostKeyWait {
        &self.host_key_wait
    }
}

/// OpenSSH's default `RequiredRSASize`. ssh-key 0.7 verifies RSA keys of any
/// size, so older servers with 1024-bit host keys connect again (#564), but a
/// key small enough to factor is still refused, as OpenSSH does.
const MIN_RSA_HOST_KEY_BITS: usize = 1024;

/// Modulus size of an RSA key, `None` for other key types.
fn rsa_key_bits(key: &PublicKey) -> Option<usize> {
    // Exact bit length; ssh-key's `key_size()` rounds up to whole bytes.
    let n = key.key_data().rsa()?.n().as_positive_bytes()?;
    let first = *n.first()?;
    Some(n.len() * 8 - first.leading_zeros() as usize)
}

/// Shared host-key check used by both the shell and SFTP connections: trust a
/// matching stored key silently; otherwise ask the UI (via `events`) and, on
/// acceptance, remember the key. A dropped/closed reply channel (UI gone)
/// counts as a rejection so we never connect to an unverified host.
pub(crate) async fn verify_host_key(
    host: &str,
    port: u16,
    key: &PublicKey,
    events: &UnboundedSender<SessionEvent>,
    host_key_wait: &HostKeyWait,
) -> bool {
    use crate::ssh::HostKeyStatus;
    if let Some(bits) = rsa_key_bits(key).filter(|&bits| bits < MIN_RSA_HOST_KEY_BITS) {
        tracing::warn!("{host}:{port} offered a {bits}-bit RSA host key");
        let _ = events.send(SessionEvent::Status(format!(
            "{} ({bits} bit, < {MIN_RSA_HOST_KEY_BITS})",
            t("服务器的 RSA 主机密钥太短，已拒绝连接", "The server's RSA host key is too short; connection refused"),
        )));
        return false;
    }
    match crate::ssh::known_hosts::verify(host, port, key) {
        HostKeyStatus::Match => true,
        status => {
            // The user may take as long as needed to review this fingerprint.
            let _pause = host_key_wait.pause();
            let changed = status == HostKeyStatus::Changed;
            let (tx, rx) = tokio::sync::oneshot::channel();
            let sent = events.send(SessionEvent::HostKeyPrompt {
                host: host.to_string(),
                port,
                key_type: key.algorithm().to_string(),
                fingerprint: crate::ssh::known_hosts::fingerprint(key),
                changed,
                responder: HostKeyResponder::new(tx),
            });
            if sent.is_err() {
                return false; // no UI to ask
            }
            match rx.await {
                Ok(true) => {
                    if let Err(e) = crate::ssh::known_hosts::remember(host, port, key) {
                        tracing::warn!("could not save host key for {host}:{port}: {e:#}");
                    }
                    true
                }
                _ => false,
            }
        }
    }
}

/// Resolve a session's username/password, prompting the UI for whatever is
/// missing (#110). Returns the effective `(user, password)`, or `None` if the
/// user cancelled. Both the shell and SFTP connections call this; the UI
/// de-duplicates by session id so a single dialog serves both. A dropped reply
/// channel (no UI) falls through with the stored values so auth fails normally.
pub(crate) async fn resolve_credentials(
    session: &Session,
    events: &UnboundedSender<SessionEvent>,
) -> Option<(String, String)> {
    let mut user = session.user.trim().to_string();
    let mut password = session.password.as_str().to_string();
    let need_user = user.is_empty();
    let need_password = matches!(session.auth, AuthMethod::Password) && password.is_empty();
    if !(need_user || need_password) {
        return Some((user, password));
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let sent = events.send(SessionEvent::CredentialPrompt {
        session_id: session.id.clone(),
        host: session.host.clone(),
        user: user.clone(),
        need_user,
        need_password,
        responder: CredentialResponder::new(tx),
    });
    if sent.is_err() {
        return Some((user, password));
    }
    match rx.await {
        Ok(Some((u, p, _remember))) => {
            if need_user {
                user = u.trim().to_string();
            }
            if need_password {
                password = p;
            }
            Some((user, password))
        }
        _ => None,
    }
}

impl Handler for ClientHandler {
    type Error = russh::Error;

    // The channel receiver closes for both transport failures and peer shutdown.
    // Preserve the transport reason at WARN level before the shell pump loses it.
    async fn disconnected(
        &mut self,
        reason: client::DisconnectReason<Self::Error>,
    ) -> Result<(), Self::Error> {
        match reason {
            client::DisconnectReason::ReceivedDisconnect(info) => {
                tracing::warn!(
                    host = %self.host,
                    port = self.port,
                    reason = ?info.reason_code,
                    message = ?info.message,
                    "SSH server sent disconnect"
                );
                Ok(())
            }
            client::DisconnectReason::Error(error) => {
                tracing::warn!(
                    host = %self.host,
                    port = self.port,
                    error = ?error,
                    "SSH transport ended with error"
                );
                // Match russh's default handler: callers must still receive it.
                Err(error)
            }
        }
    }

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // A host certificate carries the server's key inside a CA-signed blob.
        // There is nothing in known_hosts to compare it against, and trusting the
        // chain instead would silently downgrade host verification, so it is
        // refused with a message rather than accepted.
        let PublicKeyOrCertificate::PublicKey { key, .. } = server_public_key else {
            tracing::warn!(
                host = %self.host,
                port = self.port,
                "SSH server presented a host certificate; only plain host keys are supported"
            );
            return Ok(false);
        };
        Ok(verify_host_key(
            &self.host,
            self.port,
            key,
            &self.events,
            &self.host_key_wait,
        )
        .await)
    }

    async fn data(
        &mut self,
        _channel: ChannelId,
        _data: &[u8],
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Remote forward (-R): the server opened a channel for a connection that
    /// arrived on a port we asked it to listen on. Connect to the configured
    /// local target and splice the two together (#56).
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<Msg>,
        connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = self
            .remote_forwards
            .lock()
            .unwrap()
            .get(&connected_port)
            .cloned();
        // Nothing to splice into: refuse instead of leaving the server waiting.
        if target.is_none() {
            reply
                .reject(ChannelOpenFailure::ConnectFailed)
                .await;
            tracing::warn!("forwarded-tcpip on {connected_address}:{connected_port} with no mapping");
            return Ok(());
        }
        reply.accept().await;
        let events = self.events.clone();
        let bind = connected_address.to_string();
        tokio::spawn(async move {
            let Some((host, port)) = target else {
                tracing::warn!("forwarded-tcpip on {bind}:{connected_port} with no mapping");
                return;
            };
            match tokio::net::TcpStream::connect((host.as_str(), port)).await {
                Ok(mut tcp) => {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
                }
                Err(e) => {
                    let _ = events.send(SessionEvent::Output(format!(
                        "\r\n[meatshell] -R {host}:{port} 连接失败 / connect failed: {e}\r\n"
                    )));
                }
            }
        });
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        channel: Channel<Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> std::result::Result<(), Self::Error> {
        let auth = if self.x11_state.active.load(Ordering::Acquire) {
            self.x11_state.auth.lock().unwrap().clone()
        } else {
            None
        };
        let Some(auth) = auth else {
            tracing::warn!(
                "rejected unsolicited x11 channel open from {}:{}",
                self.host,
                self.port
            );
            reply
                .reject(ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        };
        reply.accept().await;

        match auth.target.clone() {
            X11Target::Unix(path) => {
                #[cfg(unix)]
                {
                    tokio::spawn(async move {
                        forward_x11_channel(
                            channel,
                            auth,
                            &path,
                            tokio::net::UnixStream::connect(&path),
                        )
                        .await;
                    });
                }
                #[cfg(not(unix))]
                {
                    let _ = path;
                    tokio::spawn(async move {
                        let _ = channel.close().await;
                    });
                }
            }
            X11Target::Tcp { host, port } => {
                tokio::spawn(async move {
                    let label = format!("{host}:{port}");
                    forward_x11_channel(
                        channel,
                        auth,
                        &label,
                        tokio::net::TcpStream::connect((host.as_str(), port)),
                    )
                    .await;
                });
            }
        }

        Ok(())
    }
}

async fn forward_x11_channel<S, F>(
    channel: Channel<Msg>,
    auth: X11AuthMaterial,
    target_label: &str,
    connect_fut: F,
) where
    S: AsyncRead + AsyncWrite + Unpin,
    F: std::future::Future<Output = std::io::Result<S>>,
{
    forward_x11_stream(channel.into_stream(), auth, target_label, connect_fut).await;
}

async fn forward_x11_stream<R, S, F>(
    mut remote: R,
    auth: X11AuthMaterial,
    target_label: &str,
    connect_fut: F,
) where
    R: AsyncRead + AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
    F: std::future::Future<Output = std::io::Result<S>>,
{
    let initial_payload = match tokio::time::timeout(
        super::connection::SSH_NETWORK_TIMEOUT,
        read_and_rewrite_x11_setup(&mut remote, &auth),
    )
    .await
    {
        Ok(Ok(payload)) => payload,
        Ok(Err(e)) => {
            tracing::warn!("rejected x11 connection: {e:#}");
            let _ = remote.shutdown().await;
            return;
        }
        Err(_) => {
            tracing::warn!("timed out waiting for x11 client setup packet");
            let _ = remote.shutdown().await;
            return;
        }
    };

    match connect_fut.await {
        Ok(mut local) => {
            if let Err(e) = local.write_all(&initial_payload).await {
                tracing::warn!("failed to write x11 setup to {target_label}: {e}");
                let _ = remote.shutdown().await;
                return;
            }
            let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
        }
        Err(e) => {
            tracing::warn!("failed to connect to {target_label}: {e}");
            let _ = remote.shutdown().await;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum X11Target {
    Unix(String),
    Tcp { host: String, port: u16 },
}

fn resolve_x11_target(
    parsed: &ParsedDisplay,
    prefer_unix_socket: bool,
) -> std::result::Result<X11Target, String> {
    if prefer_unix_socket {
        match parsed.protocol.as_deref() {
            Some("unix") => {
                let path = if parsed.host.is_empty() {
                    format!("/tmp/.X11-unix/X{}", parsed.display)
                } else {
                    parsed.host.clone()
                };
                return Ok(X11Target::Unix(path));
            }
            None if parsed.host.is_empty() => {
                return Ok(X11Target::Unix(format!(
                    "/tmp/.X11-unix/X{}",
                    parsed.display
                )));
            }
            _ => {}
        }
    }

    match parsed.protocol.as_deref() {
        None | Some("tcp") | Some("inet") | Some("inet6") => {
            let port = 6000u16
                .checked_add(parsed.display)
                .ok_or_else(|| format!("display number {} overflows TCP port", parsed.display))?;
            let trimmed_host = parsed
                .host
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(parsed.host.as_str());
            let host = if trimmed_host.is_empty() {
                if parsed.protocol.as_deref() == Some("inet6") {
                    "::1"
                } else {
                    "127.0.0.1"
                }
                .to_string()
            } else {
                trimmed_host.to_string()
            };
            Ok(X11Target::Tcp { host, port })
        }
        Some(protocol) => Err(format!("unsupported DISPLAY protocol: {protocol}")),
    }
}

// Marker trait impl so `Arc<Handle<Handler>>` is nameable in external code.
#[allow(dead_code)]
fn _assert_handle_send() {
    fn takes<T: Send>() {}
    takes::<Handle<ClientHandler>>();
}

#[cfg(test)]
mod x11_target_tests {
    use super::{
        forward_x11_stream, read_and_rewrite_x11_setup, resolve_x11_target, x11_auth_lookup_params,
        x11_get_auth_from_reader, x11_lookup_local_auth_with_env, x11_pad_len, x11_prepare_auth,
        Ordering, X11AuthMaterial, X11RuntimeState, X11StateGuard, X11Target,
    };
    use std::io::Cursor;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use x11rb_protocol::parse_display::{parse_display, parse_display_with_file_exists_callback};
    use x11rb_protocol::xauth::Family;

    #[test]
    fn empty_host_display_uses_unix_socket_on_unix_and_loopback_tcp_elsewhere() {
        let parsed = parse_display(Some(":0.0")).unwrap();
        assert_eq!(
            resolve_x11_target(&parsed, true).unwrap(),
            X11Target::Unix("/tmp/.X11-unix/X0".to_string())
        );
        assert_eq!(
            resolve_x11_target(&parsed, false).unwrap(),
            X11Target::Tcp {
                host: "127.0.0.1".to_string(),
                port: 6000,
            }
        );
    }

    #[test]
    fn unix_protocol_supports_explicit_path_and_display_number() {
        let path_disp =
            parse_display_with_file_exists_callback("/tmp/.X11-unix/X2", |_| true).unwrap();
        assert_eq!(
            resolve_x11_target(&path_disp, true).unwrap(),
            X11Target::Unix("/tmp/.X11-unix/X2".to_string())
        );
        assert!(resolve_x11_target(&path_disp, false).is_err());

        let unix_disp = parse_display(Some("unix/:3")).unwrap();
        assert_eq!(
            resolve_x11_target(&unix_disp, true).unwrap(),
            X11Target::Unix("/tmp/.X11-unix/X3".to_string())
        );
    }

    #[test]
    fn tcp_localhost_ipv6_and_overflow_are_handled_safely() {
        let local = parse_display(Some("localhost:10")).unwrap();
        assert_eq!(
            resolve_x11_target(&local, true).unwrap(),
            X11Target::Tcp {
                host: "localhost".to_string(),
                port: 6010,
            }
        );

        let v6 = parse_display(Some("[::1]:1.0")).unwrap();
        assert_eq!(
            resolve_x11_target(&v6, true).unwrap(),
            X11Target::Tcp {
                host: "::1".to_string(),
                port: 6001,
            }
        );

        let tcp = parse_display(Some("tcp/localhost:10")).unwrap();
        assert_eq!(
            resolve_x11_target(&tcp, false).unwrap(),
            X11Target::Tcp {
                host: "localhost".to_string(),
                port: 6010,
            }
        );

        let overflow = parse_display(Some(":60000")).unwrap();
        assert!(resolve_x11_target(&overflow, false).is_err());
    }

    #[test]
    fn auth_lookup_params_map_local_loopback_and_ip_addresses() {
        let expected_hostname = hostname::get()
            .unwrap()
            .into_string()
            .unwrap_or_default()
            .into_bytes();

        for local in [":0.0", "unix/:0", "localhost:10", "127.0.0.1:0", "[::1]:0"] {
            let parsed = parse_display(Some(local)).unwrap();
            let (family, addr) = x11_auth_lookup_params(&parsed).unwrap();
            assert_eq!(family, Family::LOCAL, "display={local}");
            assert_eq!(addr, expected_hostname, "display={local}");
        }

        let v4 = parse_display(Some("192.168.1.10:2")).unwrap();
        assert_eq!(
            x11_auth_lookup_params(&v4).unwrap(),
            (Family::INTERNET, vec![192, 168, 1, 10])
        );

        let v6 = parse_display(Some("[fe80::1]:1")).unwrap();
        let (v6_family, v6_addr) = x11_auth_lookup_params(&v6).unwrap();
        assert_eq!(v6_family, Family::INTERNET6);
        assert_eq!(v6_addr.len(), 16);
    }

    fn build_xauth_entry(family: u16, address: &[u8], display: &str, cookie: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&family.to_be_bytes());
        data.extend_from_slice(&(address.len() as u16).to_be_bytes());
        data.extend_from_slice(address);
        data.extend_from_slice(&(display.len() as u16).to_be_bytes());
        data.extend_from_slice(display.as_bytes());
        data.extend_from_slice(&(b"MIT-MAGIC-COOKIE-1".len() as u16).to_be_bytes());
        data.extend_from_slice(b"MIT-MAGIC-COOKIE-1");
        data.extend_from_slice(&(cookie.len() as u16).to_be_bytes());
        data.extend_from_slice(cookie);
        data
    }

    #[test]
    fn reads_matching_cookie_from_xauthority_reader() {
        let data = build_xauth_entry(0, &[127, 0, 0, 1], "0", &[1, 2, 3, 4]);

        let found =
            x11_get_auth_from_reader(Cursor::new(&data), Family::INTERNET, &[127, 0, 0, 1], 0)
                .unwrap();
        assert_eq!(
            found,
            Some((b"MIT-MAGIC-COOKIE-1".to_vec(), vec![1, 2, 3, 4]))
        );

        let missing =
            x11_get_auth_from_reader(Cursor::new(&data), Family::INTERNET, &[127, 0, 0, 1], 1)
                .unwrap();
        assert_eq!(missing, None);
    }

    #[test]
    fn x11_prepare_auth_uses_spoofed_cookie_and_handles_missing_entries_or_files() {
        let cookie = [
            0xde, 0xad, 0xbe, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20,
            0x30, 0x40,
        ];
        let entry = build_xauth_entry(0, &[192, 168, 1, 10], "2", &cookie);
        let path =
            std::env::temp_dir().join(format!("meatshell-test-xauth-{}.bin", uuid::Uuid::new_v4()));
        std::fs::write(&path, &entry).unwrap();

        let parsed_match = parse_display(Some("192.168.1.10:2")).unwrap();
        let target_match = resolve_x11_target(&parsed_match, cfg!(unix)).unwrap();
        let auth = x11_prepare_auth(
            parsed_match,
            target_match.clone(),
            path.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert_eq!(auth.target, target_match);
        assert_eq!(auth.real_protocol, b"MIT-MAGIC-COOKIE-1");
        assert_eq!(auth.real_data, cookie);
        assert_ne!(auth.fake_cookie, cookie);
        assert_ne!(auth.fake_cookie, [0u8; 16]);

        let parsed_miss = parse_display(Some("192.168.1.10:9")).unwrap();
        let target_miss = resolve_x11_target(&parsed_miss, cfg!(unix)).unwrap();
        let unmatched = x11_prepare_auth(
            parsed_miss.clone(),
            target_miss.clone(),
            path.to_string_lossy().into_owned(),
        )
        .unwrap();
        assert_eq!(unmatched.target, target_miss);
        assert!(unmatched.real_protocol.is_empty());
        assert!(unmatched.real_data.is_empty());
        assert_ne!(unmatched.fake_cookie, [0u8; 16]);

        let _ = std::fs::remove_file(&path);
        assert!(x11_prepare_auth(
            parsed_miss,
            target_miss,
            path.to_string_lossy().into_owned()
        )
        .is_err());
    }

    #[test]
    fn x11_lookup_local_auth_handles_missing_default_and_non_utf8_env() {
        let parsed = parse_display(Some("192.168.1.10:2")).unwrap();

        // Missing home directory degrades cleanly to Ok(None).
        assert_eq!(
            x11_lookup_local_auth_with_env(&parsed, "", None, None).unwrap(),
            None
        );

        // Missing default ~/.Xauthority also degrades cleanly to Ok(None).
        let temp_home =
            std::env::temp_dir().join(format!("meatshell-test-home-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_home).unwrap();
        assert_eq!(
            x11_lookup_local_auth_with_env(&parsed, "", None, Some(temp_home.clone())).unwrap(),
            None
        );

        // Present default ~/.Xauthority is read cleanly, and ~/ or ~\ expands using the same home dir.
        let cookie = [0x55u8; 16];
        let entry = build_xauth_entry(0, &[192, 168, 1, 10], "2", &cookie);
        std::fs::write(temp_home.join(".Xauthority"), &entry).unwrap();
        assert_eq!(
            x11_lookup_local_auth_with_env(&parsed, "", None, Some(temp_home.clone())).unwrap(),
            Some((b"MIT-MAGIC-COOKIE-1".to_vec(), cookie.to_vec()))
        );
        assert_eq!(
            x11_lookup_local_auth_with_env(&parsed, "~/.Xauthority", None, Some(temp_home.clone()))
                .unwrap(),
            Some((b"MIT-MAGIC-COOKIE-1".to_vec(), cookie.to_vec()))
        );
        assert_eq!(
            x11_lookup_local_auth_with_env(
                &parsed,
                "",
                Some(std::ffi::OsStr::new("~\\.Xauthority")),
                Some(temp_home.clone()),
            )
            .unwrap(),
            Some((b"MIT-MAGIC-COOKIE-1".to_vec(), cookie.to_vec()))
        );
        let _ = std::fs::remove_dir_all(&temp_home);

        // Non-UTF-8 XAUTHORITY env value must not panic on to_str().
        #[cfg(unix)]
        let non_utf8 = {
            use std::os::unix::ffi::OsStringExt as _;
            std::ffi::OsString::from_vec(vec![b'/', b't', b'm', b'p', b'/', 0xff, b'x'])
        };
        #[cfg(windows)]
        let non_utf8 = {
            use std::os::windows::ffi::OsStringExt as _;
            std::ffi::OsString::from_wide(&[b'Z' as u16, b':' as u16, b'\\' as u16, 0xD800])
        };
        assert!(
            x11_lookup_local_auth_with_env(&parsed, "", Some(non_utf8.as_os_str()), None).is_err()
        );
    }

    fn build_x11_setup_packet(
        byte_order: u8,
        proto_name: &[u8],
        proto_data: &[u8],
        trailing: &[u8],
    ) -> Vec<u8> {
        let enc = |v: u16| -> [u8; 2] {
            if byte_order == b'B' {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let mut pkt = Vec::new();
        pkt.push(byte_order);
        pkt.push(0);
        pkt.extend_from_slice(&enc(11));
        pkt.extend_from_slice(&enc(0));
        pkt.extend_from_slice(&enc(proto_name.len() as u16));
        pkt.extend_from_slice(&enc(proto_data.len() as u16));
        pkt.extend_from_slice(&[0, 0]);
        pkt.extend_from_slice(proto_name);
        pkt.resize(
            pkt.len() + (x11_pad_len(proto_name.len()) - proto_name.len()),
            0,
        );
        pkt.extend_from_slice(proto_data);
        pkt.resize(
            pkt.len() + (x11_pad_len(proto_data.len()) - proto_data.len()),
            0,
        );
        pkt.extend_from_slice(trailing);
        pkt
    }

    #[tokio::test]
    async fn rewrites_spoofed_cookie_in_little_endian_and_strips_when_no_local_auth() {
        let fake = [0x11u8; 16];
        let real = [0x99u8; 16];
        let auth = X11AuthMaterial {
            target: X11Target::Unix("/tmp/.X11-unix/X0".to_string()),
            fake_cookie: fake,
            real_protocol: b"MIT-MAGIC-COOKIE-1".to_vec(),
            real_data: real.to_vec(),
        };
        let trailing = b"\x2b\x00\x01\x00";
        let incoming = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &fake, trailing);
        let expected = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &real, trailing);

        // Deliver header and auth payload in small chunks across a duplex stream.
        let (mut writer, mut reader) = tokio::io::duplex(256);
        let write_task = tokio::spawn(async move {
            writer.write_all(&incoming[..7]).await.unwrap();
            writer.write_all(&incoming[7..20]).await.unwrap();
            writer.write_all(&incoming[20..]).await.unwrap();
            writer.shutdown().await.unwrap();
        });
        let rewritten = read_and_rewrite_x11_setup(&mut reader, &auth)
            .await
            .unwrap();
        write_task.await.unwrap();
        assert_eq!(rewritten, expected);

        let no_local_auth = X11AuthMaterial {
            target: X11Target::Unix("/tmp/.X11-unix/X0".to_string()),
            fake_cookie: fake,
            real_protocol: Vec::new(),
            real_data: Vec::new(),
        };
        let incoming_be = build_x11_setup_packet(b'B', b"MIT-MAGIC-COOKIE-1", &fake, trailing);
        let expected_be = build_x11_setup_packet(b'B', b"", b"", trailing);
        let rewritten_be =
            read_and_rewrite_x11_setup(&mut Cursor::new(incoming_be), &no_local_auth)
                .await
                .unwrap();
        assert_eq!(rewritten_be, expected_be);
    }

    #[tokio::test]
    async fn rejects_invalid_x11_cookie_protocol_or_header() {
        let auth = X11AuthMaterial {
            target: X11Target::Unix("/tmp/.X11-unix/X0".to_string()),
            fake_cookie: [0x22u8; 16],
            real_protocol: b"MIT-MAGIC-COOKIE-1".to_vec(),
            real_data: vec![0x33u8; 16],
        };

        let wrong_cookie = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &[0x44u8; 16], &[]);
        assert!(
            read_and_rewrite_x11_setup(&mut Cursor::new(wrong_cookie), &auth)
                .await
                .is_err()
        );

        let wrong_proto = build_x11_setup_packet(b'l', b"XDM-AUTHORIZATION-1", &[0x22u8; 16], &[]);
        assert!(
            read_and_rewrite_x11_setup(&mut Cursor::new(wrong_proto), &auth)
                .await
                .is_err()
        );

        let bad_endian = build_x11_setup_packet(b'X', b"MIT-MAGIC-COOKIE-1", &[0x22u8; 16], &[]);
        assert!(
            read_and_rewrite_x11_setup(&mut Cursor::new(bad_endian), &auth)
                .await
                .is_err()
        );

        let mut oversized = vec![b'l', 0, 11, 0, 0, 0];
        oversized.extend_from_slice(&20_000u16.to_le_bytes());
        oversized.extend_from_slice(&16u16.to_le_bytes());
        oversized.extend_from_slice(&[0, 0]);
        assert!(
            read_and_rewrite_x11_setup(&mut Cursor::new(oversized), &auth)
                .await
                .is_err()
        );
    }

    #[test]
    fn x11_runtime_state_is_isolated_per_connection() {
        let conn_a = X11RuntimeState::default();
        let conn_b = X11RuntimeState::default();

        assert!(!conn_a.active.load(Ordering::Relaxed));
        assert!(conn_a.auth.lock().unwrap().is_none());
        assert!(!conn_b.active.load(Ordering::Relaxed));
        assert!(conn_b.auth.lock().unwrap().is_none());

        let guard_a = X11StateGuard {
            state: conn_a.clone(),
        };
        let _guard_b = X11StateGuard {
            state: conn_b.clone(),
        };

        conn_a.active.store(true, Ordering::Release);
        *conn_a.auth.lock().unwrap() = Some(X11AuthMaterial {
            target: X11Target::Unix("/tmp/.X11-unix/X0".to_string()),
            fake_cookie: [0xcc; 16],
            real_protocol: b"MIT-MAGIC-COOKIE-1".to_vec(),
            real_data: vec![0xdd; 16],
        });
        conn_b.active.store(true, Ordering::Release);
        *conn_b.auth.lock().unwrap() = Some(X11AuthMaterial {
            target: X11Target::Tcp {
                host: "127.0.0.1".to_string(),
                port: 6010,
            },
            fake_cookie: [0xee; 16],
            real_protocol: b"MIT-MAGIC-COOKIE-1".to_vec(),
            real_data: vec![0xff; 16],
        });

        drop(guard_a);

        assert!(!conn_a.active.load(Ordering::Acquire));
        assert!(conn_a.auth.lock().unwrap().is_none());
        assert!(conn_b.active.load(Ordering::Acquire));
        assert_eq!(
            conn_b.auth.lock().unwrap().as_ref().unwrap().fake_cookie,
            [0xee; 16]
        );
    }

    #[tokio::test]
    async fn forward_x11_stream_rewrites_setup_and_proxies_bidirectional_tcp() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let label = addr.to_string();

        let fake = [0x12u8; 16];
        let real = [0x9au8; 16];
        let auth = X11AuthMaterial {
            target: X11Target::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            fake_cookie: fake,
            real_protocol: b"MIT-MAGIC-COOKIE-1".to_vec(),
            real_data: real.to_vec(),
        };

        let trailing = b"\x01\x02\x03\x04";
        let incoming_setup = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &fake, trailing);
        let expected_setup = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &real, trailing);
        let server_reply = b"X11_SERVER_OK";
        let client_msg = b"X11_CLIENT_MSG";

        let (mut channel_peer, forward_remote) = tokio::io::duplex(1024);
        let auth_for_fwd = auth.clone();
        let label_for_fwd = label.clone();
        let forward_task = tokio::spawn(async move {
            forward_x11_stream(
                forward_remote,
                auth_for_fwd,
                &label_for_fwd,
                tokio::net::TcpStream::connect(addr),
            )
            .await;
        });

        let server_task = tokio::spawn(async move {
            let (mut local_sock, _) = listener.accept().await.unwrap();
            let mut got_setup = vec![0u8; expected_setup.len()];
            local_sock.read_exact(&mut got_setup).await.unwrap();
            assert_eq!(got_setup, expected_setup);

            local_sock.write_all(server_reply).await.unwrap();

            let mut got_client = Vec::new();
            local_sock.read_to_end(&mut got_client).await.unwrap();
            assert_eq!(got_client, client_msg);
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            channel_peer.write_all(&incoming_setup).await.unwrap();

            let mut got_reply = vec![0u8; server_reply.len()];
            channel_peer.read_exact(&mut got_reply).await.unwrap();
            assert_eq!(got_reply, server_reply);

            channel_peer.write_all(client_msg).await.unwrap();
            channel_peer.shutdown().await.unwrap();

            server_task.await.unwrap();
            forward_task.await.unwrap();
        })
        .await
        .unwrap();

        // Invalid spoofed cookie must drop before connecting to the local X11 listener.
        let (mut bad_peer, bad_remote) = tokio::io::duplex(1024);
        let connect_called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let connect_called_clone = connect_called.clone();
        let bad_setup = build_x11_setup_packet(b'l', b"MIT-MAGIC-COOKIE-1", &[0xffu8; 16], &[]);

        let bad_forward = tokio::spawn(async move {
            forward_x11_stream(bad_remote, auth, &label, async move {
                connect_called_clone.store(true, Ordering::Release);
                tokio::net::TcpStream::connect(addr).await
            })
            .await;
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            bad_peer.write_all(&bad_setup).await.unwrap();
            bad_forward.await.unwrap();
        })
        .await
        .unwrap();
        assert!(
            !connect_called.load(Ordering::Acquire),
            "rejected X11 setup must not connect to local X server"
        );
    }
}

#[cfg(test)]
mod keepalive_tests {
    use super::{keepalive_params, KEEPALIVE_DEFAULT_INTERVAL, KEEPALIVE_DEFAULT_MAX};
    use std::time::Duration;

    #[test]
    fn default_matches_openssh_server_alive_semantics() {
        // #515: 30 s interval, give up after 3 unanswered keepalives. russh
        // drops the link once *more than* keepalive_max are unanswered.
        let (interval, max) =
            keepalive_params(true, KEEPALIVE_DEFAULT_INTERVAL, KEEPALIVE_DEFAULT_MAX);
        assert_eq!(interval, Some(Duration::from_secs(30)));
        assert_eq!(max, 2);
    }

    #[test]
    fn disabled_sends_no_keepalives() {
        assert_eq!(keepalive_params(false, 30, 3).0, None);
    }

    #[test]
    fn out_of_range_values_are_clamped_and_never_disable_the_timeout() {
        // keepalive_max == 0 means "never time out" in russh, so the smallest
        // setting must still map to 1.
        assert_eq!(keepalive_params(true, 1, 0), (Some(Duration::from_secs(5)), 1));
        assert_eq!(keepalive_params(true, 99_999, 99), (Some(Duration::from_secs(300)), 9));
    }
}

#[cfg(test)]
mod prompt_probe_tests {
    use super::{
        feed_prompt_probe, read_prompt_probe, ChannelMsg, PromptShell, PROMPT_SHELL_PROBE,
    };
    use futures::{stream, StreamExt};
    use tokio::time::{Duration, Instant};

    #[test]
    fn long_banner_and_marker_work_at_every_packet_boundary() {
        for (reply, expected) in [
            ("bash\n", Some(PromptShell::Bash)),
            ("zsh\r\n", Some(PromptShell::Zsh)),
            ("other\r\n", None),
        ] {
            let output = format!("{}__MEATSHELL_SHELL__:{reply}", "x".repeat(300));
            for split in 0..=output.len() {
                let (left, right) = output.as_bytes().split_at(split);
                let mut tail = Vec::new();
                let answer = feed_prompt_probe(&mut tail, left)
                    .or_else(|| feed_prompt_probe(&mut tail, right));
                assert_eq!(answer, Some(expected), "{reply:?} split at {split}");
            }
        }
    }

    #[tokio::test]
    async fn echoed_probe_command_cannot_select_bash_before_the_real_reply() {
        for (reply, expected) in [
            ("__MEATSHELL_SHELL__:zsh\n", Some(PromptShell::Zsh)),
            ("__MEATSHELL_SHELL__:other\n", None),
            ("", None),
        ] {
            let messages = stream::iter([
                ChannelMsg::Data {
                    data: "x".repeat(300).into(),
                },
                ChannelMsg::ExtendedData {
                    data: PROMPT_SHELL_PROBE.into(),
                    ext: 1,
                },
                ChannelMsg::Data { data: reply.into() },
                ChannelMsg::Close,
            ]);
            let deadline = Instant::now() + Duration::from_secs(1);
            assert_eq!(
                read_prompt_probe(messages, deadline, "test").await,
                expected
            );
        }
    }

    #[test]
    fn probe_waits_for_a_real_line_ending_before_accepting_a_shell() {
        let mut tail = Vec::new();
        assert_eq!(
            feed_prompt_probe(&mut tail, b"__MEATSHELL_SHELL__:bash"),
            None
        );
        assert_eq!(feed_prompt_probe(&mut tail, b"-disabled\n"), None);
        assert_eq!(
            feed_prompt_probe(&mut tail, b"__MEATSHELL_SHELL__:bash\\n\n"),
            None
        );
    }

    #[test]
    fn probe_bounds_unrecognized_output_and_checks_the_middle_of_large_packets() {
        let mut tail = Vec::new();
        assert_eq!(feed_prompt_probe(&mut tail, &vec![0xff; 65536]), None);
        assert!(tail.len() < 32);
        let output = format!(
            "{}__MEATSHELL_SHELL__:zsh\n{}",
            "a".repeat(4096),
            "b".repeat(4096)
        );
        assert_eq!(
            feed_prompt_probe(&mut tail, output.as_bytes()),
            Some(Some(PromptShell::Zsh))
        );
    }

    #[tokio::test]
    async fn interleaved_stderr_does_not_break_stdout_and_eof_still_waits_for_close() {
        let mut messages = [
            ChannelMsg::Data {
                data: "__MEATSHELL_".into(),
            },
            ChannelMsg::ExtendedData {
                data: "login warning\n".into(),
                ext: 1,
            },
            ChannelMsg::Data {
                data: "SHELL__:bash\n".into(),
            },
            ChannelMsg::Eof,
            ChannelMsg::Close,
        ]
        .into_iter();
        let deadline = Instant::now() + Duration::from_secs(1);
        let shell = read_prompt_probe(stream::iter(&mut messages), deadline, "test").await;
        assert_eq!(shell, Some(PromptShell::Bash));
        assert_eq!(messages.len(), 0, "must drain through CHANNEL_CLOSE");
    }

    #[tokio::test]
    async fn rejected_exec_cannot_enable_setup_and_still_drains_the_channel() {
        let mut messages = [
            ChannelMsg::Failure,
            ChannelMsg::Data {
                data: "__MEATSHELL_SHELL__:bash\n".into(),
            },
            ChannelMsg::Close,
        ]
        .into_iter();
        let deadline = Instant::now() + Duration::from_secs(1);
        let shell = read_prompt_probe(stream::iter(&mut messages), deadline, "test").await;
        assert_eq!(shell, None);
        assert_eq!(messages.len(), 0);
    }

    #[tokio::test]
    async fn close_timeout_keeps_a_detected_shell_but_never_guesses_one() {
        for (output, expected) in [
            ("__MEATSHELL_SHELL__:bash\n", Some(PromptShell::Bash)),
            ("__MEATSHELL_SHELL__:zsh\n", Some(PromptShell::Zsh)),
            ("__MEATSHELL_SHELL__:other\n", None),
            ("__MEATSHELL_SHELL__:ba", None),
        ] {
            let messages = stream::iter([ChannelMsg::ExtendedData {
                data: output.into(),
                ext: 1,
            }])
            .chain(stream::pending()); // Peer never sends Close.
            let deadline = Instant::now() + Duration::from_millis(10);
            let probe = read_prompt_probe(messages, deadline, "test");
            let shell = tokio::time::timeout(Duration::from_secs(1), probe)
                .await
                .expect("probe must not block the PTY indefinitely");
            assert!(Instant::now() >= deadline);
            assert_eq!(shell, expected, "output: {output}");
        }
    }
}

#[cfg(test)]
mod prompt_setup_echo_tests {
    use super::{
        bound_prompt_setup_echo, classify_pre_setup_input, prompt_setup_echo_end,
        prompt_setup_supported, PreSetupInput,
        ready_for_prompt_setup, release_prompt_setup_buffer, strip_late_prompt_setup_echo,
        strip_pending_prompt_setup_echo, strip_prompt_setup_done, strip_prompt_setup_echo,
        take_after_prompt_setup_done, track_current_line, visible_line_text, PromptShell,
        PROMPT_BODY_BASH, PROMPT_BODY_ZSH, PROMPT_SETUP_DONE, PROMPT_SETUP_HISTORY_MARKER,
        PROMPT_SETUP_PREFIX, PROMPT_SETUP_SUFFIX,
    };

    #[test]
    fn each_setup_line_fits_a_macos_canonical_tty_line() {
        // #541: macOS drops a canonical-mode line beyond MAX_CANON (1024
        // bytes), Enter included; the combined body had grown to 1297 bytes.
        // Keep headroom so a later addition does not silently cross it.
        for shell in [PromptShell::Bash, PromptShell::Zsh] {
            let injected = format!(" {}\r", shell.setup_body());
            assert!(injected.len() <= 960, "{shell:?} setup is {} bytes", injected.len());
            let body = shell.setup_body();
            assert!(body.starts_with(PROMPT_SETUP_PREFIX), "{shell:?}");
            assert!(body.ends_with(PROMPT_SETUP_SUFFIX), "{shell:?}");
            assert!(body.contains("699;ready"), "{shell:?}");
        }
        // Each shell gets only its own part.
        assert!(!PROMPT_BODY_BASH.contains("bindkey"));
        assert!(!PROMPT_BODY_ZSH.contains("history -d"));
        assert!(!PROMPT_BODY_ZSH.contains("PROMPT_COMMAND="));
    }

    #[test]
    fn banner_alone_is_not_a_prompt() {
        // #524: the setup used to be typed right after this banner, before the
        // rc files ran. A finished line leaves the cursor on an empty row.
        let mut line = String::new();
        track_current_line(&mut line, "Last login: Fri Oct 31 09:12:01 2026 from 10.8.0.2\r\n");
        assert!(!ready_for_prompt_setup(&line));
    }

    #[test]
    fn shell_prompts_are_ready() {
        for prompt in [
            "[root@host ~]# ",
            "user@host:~$ ",
            "host% ",
            "\u{1b}[01;32muser@host\u{1b}[00m:\u{1b}[01;34m~\u{1b}[00m$ ",
            "\u{1b}]0;user@host: ~\u{07}user@host:~$ ",
            "\r\u{1b}[K\u{276f} ", // starship-style redraw
        ] {
            let mut line = String::new();
            track_current_line(&mut line, &format!("Last login: today\r\n{prompt}"));
            assert!(ready_for_prompt_setup(&line), "{prompt:?}");
        }
    }

    #[test]
    fn questions_and_menus_are_not_ready() {
        for row in [
            "Password: ",
            "Please select a host [1-3]: ",
            "Continue connecting (yes/no)? ",
            "请输入编号：",
            "",
        ] {
            let mut line = String::new();
            track_current_line(&mut line, &format!("1) web01\r\n2) db01\r\n{row}"));
            assert!(!ready_for_prompt_setup(&line), "{row:?}");
        }
    }

    #[test]
    fn current_line_spans_chunks_and_resets_on_newline() {
        let mut line = String::new();
        track_current_line(&mut line, "user@ho");
        track_current_line(&mut line, "st:~$ ");
        assert_eq!(visible_line_text(&line), "user@host:~$ ");
        track_current_line(&mut line, "\r\nmotd\r\n");
        assert!(line.is_empty());
    }

    #[test]
    fn current_line_stays_bounded() {
        let mut line = String::new();
        for _ in 0..2000 {
            track_current_line(&mut line, "数据");
        }
        assert!(line.len() <= 4096);
    }

    #[test]
    fn terminal_replies_do_not_count_as_typing() {
        use PreSetupInput::*;
        assert_eq!(classify_pre_setup_input(b"\x1b[24;80R"), TerminalReply);
        assert_eq!(classify_pre_setup_input(b"\x1b[?62;22c"), TerminalReply);
        assert_eq!(classify_pre_setup_input(b"\x1b[>0;95;0c"), TerminalReply);
        assert_eq!(classify_pre_setup_input(b"\x1b[I"), TerminalReply);
        assert_eq!(classify_pre_setup_input(b"\x1b]11;rgb:0000/0000/0000\x07"), TerminalReply);
        // Typing, including arrows / Backspace editing the line.
        assert_eq!(classify_pre_setup_input(b"y"), Editing);
        assert_eq!(classify_pre_setup_input(b"\x1b[A"), Editing);
        assert_eq!(classify_pre_setup_input(b"\x1bOD"), Editing);
        assert_eq!(classify_pre_setup_input(&[0x7f]), Editing);
        // Ending the line.
        assert_eq!(classify_pre_setup_input(b"\r"), Submitted);
        assert_eq!(classify_pre_setup_input(b"y\r"), Submitted);
        assert_eq!(classify_pre_setup_input(&[3]), Submitted);
    }

    #[test]
    fn login_script_yes_no_questions_are_not_prompts() {
        // #542: interactive login scripts ask before the shell prompt appears.
        for row in [
            "Change to the work directory? [Y/n]",
            "Activate the conda environment (y/n)",
            "Enter zsh [yes/no]",
            "进入工作目录 (Y/n) ",
            "继续【是/否】",
        ] {
            let mut line = String::new();
            track_current_line(&mut line, row);
            assert!(!ready_for_prompt_setup(&line), "{row:?}");
        }
        for prompt in ["(base) user@host:~$ ", "user@host ~ % ", "[root@host ~]# "] {
            let mut line = String::new();
            track_current_line(&mut line, prompt);
            assert!(ready_for_prompt_setup(&line), "{prompt:?}");
        }
    }

    #[test]
    fn timeout_releases_prompt_when_setup_never_runs() {
        // #524: rc files swallowed the injected setup, so no echo and no
        // completion marker ever arrive. The prompt must still be shown.
        let mut buffered = String::from("[root@host ~]# ");
        let mut pending = false;
        let text = release_prompt_setup_buffer(&mut buffered, &mut pending);
        assert_eq!(text, "[root@host ~]# ");
        assert!(buffered.is_empty());
        // The echo may still show up later; keep stripping armed.
        assert!(pending);
    }

    #[test]
    fn timeout_release_strips_setup_echo_already_buffered() {
        let mut buffered = format!("{} && eval 'body; __ms7'\r\n[root@host ~]# ", PROMPT_SETUP_PREFIX);
        let mut pending = false;
        let text = release_prompt_setup_buffer(&mut buffered, &mut pending);
        assert!(!text.contains(PROMPT_SETUP_PREFIX));
        assert!(text.ends_with("[root@host ~]# "));
        assert!(!pending);
    }

    #[test]
    fn late_completion_marker_is_dropped() {
        let mut text = format!("{PROMPT_SETUP_DONE}[root@host ~]# ");
        strip_prompt_setup_done(&mut text);
        assert_eq!(text, "[root@host ~]# ");
    }

    #[test]
    fn only_bash_and_zsh_receive_prompt_setup() {
        assert_eq!(
            prompt_setup_supported("__MEATSHELL_SHELL__:bash\n"),
            Some(Some(PromptShell::Bash))
        );
        assert_eq!(
            prompt_setup_supported("__MEATSHELL_SHELL__:zsh\n"),
            Some(Some(PromptShell::Zsh))
        );
        assert_eq!(
            prompt_setup_supported("__MEATSHELL_SHELL__:other\n"),
            Some(None)
        );
        assert_eq!(prompt_setup_supported("ash: syntax error\n"), None);
    }

    #[test]
    fn bash_setup_removes_current_and_stale_history_entries() {
        let body = PROMPT_BODY_BASH;
        assert!(body.contains(PROMPT_SETUP_HISTORY_MARKER));
        assert!(body.contains("history 2>/dev/null"));
        assert!(body.contains("__ms7()"));
        assert!(body.contains("history -d \"$__mn\""));
        // Re-prime command capture only after deleting the setup entry, so the
        // previous real user command does not get reported as newly executed.
        assert!(body.find("history -d").unwrap() < body.rfind("__cl=").unwrap());
        assert!(body.contains("699;ready"));
    }

    #[test]
    fn bash_hook_is_skipped_in_shells_without_the_function() {
        // #496: when the server exports PROMPT_COMMAND, child shells (tmux,
        // `bash`, `su`) inherit "__ms7;…" but not the function, so every
        // prompt printed "__ms7: command not found". Only call it if defined.
        assert!(PROMPT_BODY_BASH
            .contains("PROMPT_COMMAND=\"declare -F __ms7 >/dev/null && __ms7${PROMPT_COMMAND:+;"));
        assert!(!PROMPT_BODY_BASH.contains("PROMPT_COMMAND=\"__ms7"));
    }

    #[test]
    fn zsh_gets_default_bindings_only_for_unbound_keys() {
        // #519: bare / starship-only zsh has no Home/End/PageUp/PageDown/Delete
        // bindings. The setup fills them in, inside the zsh branch only.
        let zsh = &PROMPT_BODY_ZSH[PROMPT_BODY_ZSH.find("if [ -n \"$ZSH_VERSION\" ]").unwrap()..];
        for binding in [
            "^[[H=beginning-of-line",
            "^[OH=beginning-of-line",
            "^[[F=end-of-line",
            "^[OF=end-of-line",
            "^[[3~=delete-char",
            "^[[5~=beginning-of-buffer-or-history",
            "^[[6~=end-of-buffer-or-history",
        ] {
            assert!(zsh.contains(binding), "{binding}");
        }
        // Never override the user's own bindings, in emacs and vi insert mode.
        assert!(zsh.contains("in *undefined-key) bindkey -M $__mm"));
        assert!(zsh.contains("for __mm in emacs viins"));
        // bash and dash parse the whole eval body: no zsh-only `for a b in`.
        assert!(!zsh.contains("for __mk __mw"));
    }

    #[test]
    fn completion_marker_hides_corrupted_large_zsh_redraws() {
        let mut buffered = "cst test -z redraw\r".repeat(5000);
        buffered.push_str(PROMPT_SETUP_DONE);
        buffered.push_str("\u{1b}]7;file://host/home/user\u{07}prompt");

        let tail = take_after_prompt_setup_done(&mut buffered).expect("completion marker");
        assert!(buffered.is_empty());
        assert_eq!(tail, "\u{1b}]7;file://host/home/user\u{07}prompt");
        assert!(!tail.contains("test -z"));
    }

    #[test]
    fn rolling_setup_buffer_preserves_a_split_completion_marker() {
        let split = 6;
        let mut buffered = "redraw".repeat(20_000);
        buffered.push_str(&PROMPT_SETUP_DONE[..split]);
        bound_prompt_setup_echo(&mut buffered);
        assert!(buffered.len() < 1024);

        buffered.push_str(&PROMPT_SETUP_DONE[split..]);
        buffered.push_str("prompt");
        assert_eq!(
            take_after_prompt_setup_done(&mut buffered).as_deref(),
            Some("prompt")
        );
    }

    #[test]
    fn strips_oh_my_zsh_echo_without_newline() {
        let mut text = format!(
            "➜  ~  {} && eval 'body; __ms7'\rafter prompt",
            PROMPT_SETUP_PREFIX
        );
        let p = text.find(PROMPT_SETUP_PREFIX).unwrap();
        let end = prompt_setup_echo_end(&text, p);
        strip_prompt_setup_echo(&mut text, p, end);
        assert_eq!(text, "\r\x1b[2Kafter prompt");
    }

    #[test]
    fn strips_echo_through_osc7() {
        let mut text = format!(
            "banner\n➜  ~  {} && eval 'body; __ms7'\r\u{1b}]7;file://host/home/jeff\u{07}prompt",
            PROMPT_SETUP_PREFIX
        );
        let p = text.find(PROMPT_SETUP_PREFIX).unwrap();
        let osc_end = text.find("prompt").unwrap();
        strip_prompt_setup_echo(&mut text, p, osc_end);
        assert_eq!(text, "banner\n\r\x1b[2Kprompt");
    }

    #[test]
    fn strips_late_echoed_setup_command() {
        let mut text = format!(
            "prompt\r\n{} && eval 'body; __ms7'\r\nafter",
            PROMPT_SETUP_PREFIX
        );
        assert!(strip_late_prompt_setup_echo(&mut text));
        assert_eq!(text, "prompt\r\n\r\x1b[2Kafter");
    }

    #[test]
    fn late_setup_filter_disables_itself_after_one_match() {
        let echoed = format!(
            "prompt\r\n{} && eval 'body; __ms7'\r\nafter",
            PROMPT_SETUP_PREFIX
        );
        let mut pending = true;
        let mut first = echoed.clone();
        assert!(strip_pending_prompt_setup_echo(&mut first, &mut pending));
        assert!(!pending);

        // A later readline recall can contain the same private setup text. It
        // must reach the terminal untouched instead of clearing visible rows.
        let mut recalled = echoed.clone();
        assert!(!strip_pending_prompt_setup_echo(
            &mut recalled,
            &mut pending
        ));
        assert_eq!(recalled, echoed);
    }

    #[test]
    fn hidden_setup_echo_resynchronizes_the_prompt_cursor() {
        let prompt = "root@host:~# ";
        // Build the parser directly: `crate::terminal` is the desktop module,
        // while the headless build only keeps the transport helpers. This test
        // exercises SSH prompt handling and should run in both builds.
        let mut parser = vt100::Parser::new(
            std::num::NonZeroU16::new(4).unwrap(),
            std::num::NonZeroU16::new(80).unwrap(),
            0,
        );
        // The initial prompt is painted immediately before shell integration is
        // injected. The buffered setup echo must replace, not append to, it.
        parser.process(prompt.as_bytes());
        let mut echoed = format!(
            "{prompt}{} && eval 'body; __ms7'\r\n\u{1b}]7;file://host/root\u{07}{prompt}",
            PROMPT_SETUP_PREFIX
        );
        let prefix = echoed.find(PROMPT_SETUP_PREFIX).unwrap();
        let osc_end = echoed.rfind(prompt).unwrap();
        strip_prompt_setup_echo(&mut echoed, prefix, osc_end);
        parser.process(echoed.as_bytes());

        assert_eq!(parser.screen().contents().lines().next(), Some(prompt));
        assert_eq!(parser.screen().cursor_position(), (0, prompt.len() as u16));
    }
}

#[cfg(test)]
mod zmodem_detection_tests {
    use super::{zmodem_direction, ZmodemDirection};

    #[test]
    fn distinguishes_remote_sz_from_remote_rz() {
        assert_eq!(
            zmodem_direction(b"**\x18B00000000000000\r\n"),
            Some(ZmodemDirection::Download)
        );
        assert_eq!(
            zmodem_direction(b"rz waiting to receive.**\x18B0100000023be50\r\n\x11"),
            Some(ZmodemDirection::Upload)
        );
    }

    #[test]
    fn ignores_non_handshake_frames_and_ctrl_x() {
        assert_eq!(zmodem_direction(b"plain \x18 text"), None);
        assert_eq!(zmodem_direction(b"**\x18B08000000000000\r\n"), None);
    }
}

#[cfg(test)]
mod auxiliary_startup_tests {
    use super::{auxiliary_timeout, AuxiliaryChannelKind, AuxiliaryStartup};

    #[test]
    fn starts_channels_in_order_and_never_overlaps_them() {
        let mut startup = AuxiliaryStartup::new(true);

        assert_eq!(startup.begin(), Some(AuxiliaryChannelKind::Resources));
        assert_eq!(startup.begin(), None);
        startup.complete();

        assert_eq!(startup.begin(), Some(AuxiliaryChannelKind::Processes));
        assert_eq!(startup.begin(), None);
        startup.complete();

        assert_eq!(startup.begin(), Some(AuxiliaryChannelKind::Gpu));
        assert_eq!(startup.begin(), None);
        startup.complete();

        assert_eq!(startup.begin(), Some(AuxiliaryChannelKind::SystemInfo));
        startup.complete();
        assert_eq!(startup.begin(), None);
    }

    #[test]
    fn disabled_shell_integration_skips_all_auxiliary_channels() {
        let mut startup = AuxiliaryStartup::new(false);

        assert_eq!(startup.begin(), None);
    }

    #[tokio::test]
    async fn auxiliary_channel_startup_timeout_releases_the_pump() {
        let result = auxiliary_timeout(
            std::time::Duration::from_millis(1),
            std::future::pending::<()>(),
        )
        .await;

        assert!(result.is_err());
    }
}

#[cfg(test)]
mod osc_command_tests {
    use super::extract_osc_command;

    #[test]
    fn extracts_and_locates_bel_terminated() {
        let text = "before\u{1b}]697;ls -la\u{07}after";
        let (cmd, range) = extract_osc_command(text).expect("found");
        assert_eq!(cmd, "ls -la");
        // Stripping the range leaves the surrounding text intact.
        let mut s = text.to_string();
        s.replace_range(range, "");
        assert_eq!(s, "beforeafter");
    }

    #[test]
    fn extracts_st_terminated() {
        let text = "\u{1b}]697;echo hi\u{1b}\\";
        let (cmd, _) = extract_osc_command(text).expect("found");
        assert_eq!(cmd, "echo hi");
    }

    #[test]
    fn ignores_other_osc_and_incomplete() {
        // OSC 7 (cwd) is not a command sequence.
        assert!(extract_osc_command("\u{1b}]7;file:///home\u{07}").is_none());
        // No terminator yet → wait for more.
        assert!(extract_osc_command("\u{1b}]697;ls").is_none());
        assert!(extract_osc_command("plain text").is_none());
    }
}

#[cfg(test)]
mod monitor_hardening_tests {
    use super::{
        parse_df_line, parse_gpu_block, parse_gpu_line, parse_monitor_block, parse_process_block,
    };
    use std::collections::HashMap;
    use std::time::Instant;

    #[test]
    fn df_line_saturates_instead_of_overflowing() {
        // avail/total near u64::MAX must not panic on the KiB->bytes multiply.
        let line = "/dev/sda1 18446744073709551615 0 18446744073709551615 100% /";
        let (_, avail, total) = parse_df_line(line).expect("parses");
        assert_eq!(avail, u64::MAX);
        assert_eq!(total, u64::MAX);
    }

    #[test]
    fn gpu_line_parses_utilization_and_memory() {
        let gpu = parse_gpu_line("0, NVIDIA GeForce RTX 4090, 87, 2048, 24576").expect("parses");
        assert_eq!(gpu.index, 0);
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(gpu.utilization, Some(0.87));
        assert_eq!(gpu.mem_used_mib, Some(2048));
        assert_eq!(gpu.mem_total_mib, Some(24576));
    }

    #[test]
    fn gpu_line_keeps_memory_when_utilization_is_na() {
        // vGPU/MIG drivers often report [N/A] for utilization but real memory.
        let gpu = parse_gpu_line("1, NVIDIA A100, [N/A], 4096, 81920").expect("parses");
        assert_eq!(gpu.utilization, None);
        assert_eq!(gpu.mem_used_mib, Some(4096));
        assert_eq!(gpu.mem_total_mib, Some(81920));
    }

    #[test]
    fn gpu_block_caps_entries_and_skips_garbage() {
        let mut block = String::from("index, name, utilization.gpu, memory.used, memory.total\n");
        block.push_str("not a gpu row\n");
        for i in 0..100 {
            block.push_str(&format!("{i}, GPU {i}, 50, 1024, 2048\n"));
        }
        let gpus = parse_gpu_block(&block);
        assert_eq!(gpus.len(), 32);
        assert_eq!(gpus[0].index, 0);
        assert_eq!(gpus[31].index, 31);
    }

    #[test]
    fn gpu_block_is_empty_without_output() {
        assert!(parse_gpu_block("").is_empty());
        assert!(parse_gpu_block("__GPU__\n__GSTICK__").is_empty());
    }

    #[test]
    fn cpu_overflow_values_do_not_panic() {
        let big = u64::MAX;
        let block =
            format!("cpu {big} {big} {big} {big} {big}\nMemTotal: 1000 kB\nMemAvailable: 500 kB");
        let mut prev = None;
        let mut prev_net = HashMap::new();
        let mut at = Instant::now();
        // Must not panic; with no baseline the first sample reports 0% CPU.
        assert!(parse_monitor_block(&block, &mut prev, &mut prev_net, &mut at).is_some());
    }

    #[test]
    fn floods_of_fake_interfaces_are_capped() {
        let mut block = String::from("MemTotal: 1000 kB\nMemAvailable: 500 kB\n");
        for i in 0..500 {
            block.push_str(&format!("eth{i}: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n"));
        }
        let mut prev = None;
        let mut prev_net = HashMap::new();
        let mut at = Instant::now();
        assert!(parse_monitor_block(&block, &mut prev, &mut prev_net, &mut at).is_some());
        // The remembered interface set is capped, not 500.
        assert!(prev_net.len() <= 64, "prev_net held {}", prev_net.len());
    }

    #[test]
    fn monitor_reports_effective_user_for_ownership_checks() {
        let block = "MemTotal: 1000 kB\nMemAvailable: 500 kB\n__DF__\n__ME__\nalice\n__PS__\n10 alice 1.0 2.0 sleep 30";
        let mut prev = None;
        let mut prev_net = HashMap::new();
        let mut at = Instant::now();
        let event = parse_monitor_block(block, &mut prev, &mut prev_net, &mut at).unwrap();
        match event {
            super::SessionEvent::ResourceStats {
                current_user,
                procs,
                ..
            } => {
                assert_eq!(current_user, "alice");
                assert_eq!(procs[0].user, "alice");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn lightweight_resource_sample_does_not_replace_system_details() {
        let block = "cpu 1 2 3 4\nMemTotal: 1000 kB\nMemAvailable: 500 kB\n__DF__\n";
        let mut prev = None;
        let mut prev_net = HashMap::new();
        let mut at = Instant::now();
        let event = parse_monitor_block(block, &mut prev, &mut prev_net, &mut at).unwrap();
        match event {
            super::SessionEvent::ResourceStats { sys, .. } => assert!(sys.is_none()),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn delayed_system_sample_carries_detailed_information() {
        let block = "cpu 1 2 3 4\nMemTotal: 1000 kB\nMemAvailable: 500 kB\n__DF__\n__SYS__\nOS=Debian GNU/Linux 12\nKERNEL=Linux\n";
        let mut prev = None;
        let mut prev_net = HashMap::new();
        let mut at = Instant::now();
        let event = parse_monitor_block(block, &mut prev, &mut prev_net, &mut at).unwrap();
        match event {
            super::SessionEvent::ResourceStats { sys, .. } => {
                let sys = sys.expect("delayed sample should include details");
                assert!(sys
                    .overview
                    .iter()
                    .any(|(_, value)| value == "Debian GNU/Linux 12"));
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn dedicated_process_block_reports_user_and_rows() {
        let (user, procs) = parse_process_block(
            "__ME__\nalice\n__PS__\nPID USER %CPU %MEM RSS COMMAND\n\
             42 root 3.5 1.2 204800 java -jar demo.jar\n\
             __PORTS__\n\
             tcp LISTEN 0 128 0.0.0.0:3306 0.0.0.0:* users:((\"mysqld\",pid=42,fd=21))\n\
             tcp LISTEN 0 128 [::]:80 [::]:* users:((\"nginx\",pid=43,fd=6))\n",
        );
        assert_eq!(user, "alice");
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].pid, 42);
        assert_eq!(procs[0].user, "root");
        assert_eq!(procs[0].command, "java -jar demo.jar");
        assert_eq!(procs[0].mem_mb, 200.0);
        assert_eq!(procs[0].ports, vec![3306]);
    }

    #[test]
    fn process_block_tolerates_ps_without_rss_and_netstat_ports() {
        // Older samples omit the rss column; the command must still be parsed.
        let (_, procs) = parse_process_block("__PS__\n7 root 0.1 0.2 sleep 30\n");
        assert_eq!(procs[0].command, "sleep 30");
        assert_eq!(procs[0].mem_mb, 0.0);

        // netstat puts the PID in the trailing pid/program field.
        let (_, procs) = parse_process_block(
            "__PS__\n99 app 0.0 0.0 1024 mysqld\n__PORTS__\n\
             tcp 0 0 127.0.0.1:6379 0.0.0.0:* LISTEN 99/mysqld\n",
        );
        assert_eq!(procs[0].ports, vec![6379]);
    }

    #[test]
    fn port_rows_without_an_owner_are_ignored() {
        assert!(super::parse_listen_line(
            "tcp LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:((\"sshd\",pid=abc,fd=3))"
        )
        .is_none());
        assert!(super::parse_listen_line(
            "Proto Recv-Q Send-Q Local Address Foreign Address State PID/Program name"
        )
        .is_none());
    }
}

#[cfg(test)]
mod process_control_tests {
    use super::{looks_like_sudo_password_prompt, process_control_log_text, process_kill_command};

    #[test]
    fn own_process_uses_plain_term_signal() {
        assert_eq!(process_kill_command(4242, false), "kill -TERM 4242");
    }

    #[test]
    fn privileged_process_uses_root_su_without_embedding_password() {
        assert_eq!(
            process_kill_command(4242, true),
            "LC_ALL=C sudo -S -p 'Password:' -- kill -TERM 4242"
        );
    }

    #[test]
    fn recognizes_su_password_prompt() {
        assert!(looks_like_sudo_password_prompt("Password: "));
        assert!(looks_like_sudo_password_prompt("请输入密码："));
        assert!(!looks_like_sudo_password_prompt("Authentication failure"));
    }

    #[test]
    fn diagnostic_output_redacts_password_and_controls() {
        let safe =
            process_control_log_text("Password:\r\nsecret-value\x1b[0m", Some("secret-value"));
        assert!(!safe.contains("secret-value"));
        assert!(safe.contains("[REDACTED]"));
        assert!(!safe.contains('\r'));
        assert!(!safe.contains('\n'));
    }
}

#[cfg(test)]
mod mfa_tests {
    use super::looks_like_mfa;

    #[test]
    fn password_prompts_are_not_mfa() {
        // These should be answered automatically with the stored password.
        for p in [
            "Password: ",
            "password:",
            "jeff@host's password:",
            "请输入密码:",
            "Password for jeff:",
        ] {
            assert!(!looks_like_mfa(p), "wrongly flagged as MFA: {p:?}");
        }
    }

    #[test]
    fn verification_code_prompts_are_mfa() {
        // These must prompt the user (JumpServer / Google Authenticator / Duo …).
        for p in [
            "MFA code: ",
            "[MFA] Please enter 6 digit code: ",
            "Verification code: ",
            "Verification code (from your authenticator app): ",
            "One-time password (OATH-TOTP): ",
            "Enter passcode or select one of the following options:",
            "Duo two-factor login",
            "请输入验证码:",
            "动态口令:",
            "请输入令牌:",
        ] {
            assert!(looks_like_mfa(p), "missed an MFA prompt: {p:?}");
        }
    }
}

/// Older servers (CentOS 5/6, embedded gear) still use 1024-bit RSA host
/// keys. ssh-key 0.6 (russh 0.49) rejected RSA keys under 2048 bits, which made
/// every key exchange with such a server fail with "wrong server signature" (#564).
#[cfg(test)]
mod small_rsa_host_key_tests {
    use super::{rsa_key_bits, MIN_RSA_HOST_KEY_BITS};
    use russh::keys::signature::Verifier;
    use ssh_key::public::{KeyData, RsaPublicKey};
    use ssh_key::{Algorithm, HashAlg, Mpint, PublicKey, Signature};

    // openssl genrsa 1024; openssl dgst -sha256 -sign over MESSAGE.
    const N_1024: &str = "D6711314F83B770108FAC51D3679666E0E4F6BC760F20FE202099C9A99E5AF411C3169110B48FA485ECC048AF090495D6F5EB3FE100C802FC80EC38CAD797F62E99015602853B756CF115BE38472DDFAD45194A9ACFBB9317CDFB9F7EC6C311BC658A90AF1F963EC265F3639FDBB5908D4246CF598FC9F2E84AB210960EC1A87";
    const SIG_SHA256: &str = "4d6f854631428de6bcd5dd0da1a0dbdd2938d3650736b09a711f9412cdeef1bbbbbf75d45fe6d78ebeb7ff5c0ce456e6a69c0440d0d106f26c68140de427c6b5829db84113befba9a1354ea1945d32f3e00e84ae6759e4ec67984021e8d0a7fa9b81586819e9aafb7912b8918743cd4682fe7e798ce7038546e14a0b55374238";
    // 768 bits: below OpenSSH's RequiredRSASize too, so still refused.
    const N_768: &str = "CC6F78B6724E849B623E985AFA4FE734FD15FB14BD6AD8A066545D23D9849050EA335C6D6455FEDFB86F1CF77F5EFEB1E68F2BBC5F63CFC13750D85D47A45E29F437516B288D3568ABD8E0065A52F8274E2B65404577EBEC5392471450B40F29";
    const MESSAGE: &[u8] = b"meatshell #564 exchange hash";

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn rsa_key(n: &str) -> PublicKey {
        let e = Mpint::from_positive_bytes(&[0x01, 0x00, 0x01]);
        let n = Mpint::from_positive_bytes(&unhex(n));
        PublicKey::from(KeyData::Rsa(RsaPublicKey::new(e, n).unwrap()))
    }

    fn sha256_sig(hex: &str) -> Signature {
        Signature::new(Algorithm::Rsa { hash: Some(HashAlg::Sha256) }, unhex(hex)).unwrap()
    }

    #[test]
    fn a_1024_bit_rsa_host_key_signature_verifies() {
        let key = rsa_key(N_1024);
        // The same check russh runs on the server's KEX signature.
        assert!(Verifier::verify(&key, MESSAGE, &sha256_sig(SIG_SHA256)).is_ok());
        assert!(Verifier::verify(&key, b"another exchange hash", &sha256_sig(SIG_SHA256)).is_err());
    }

    #[test]
    fn key_sizes_are_measured_in_bits() {
        assert_eq!(rsa_key_bits(&rsa_key(N_1024)), Some(1024));
        assert_eq!(rsa_key_bits(&rsa_key(N_768)), Some(768));
        assert_eq!(MIN_RSA_HOST_KEY_BITS, 1024);
    }

    #[tokio::test]
    async fn rsa_host_keys_under_1024_bits_are_refused_without_a_prompt() {
        let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let wait = crate::ssh::HostKeyWait::default();
        let ok = super::verify_host_key("old.example", 22, &rsa_key(N_768), &events, &wait).await;
        assert!(!ok);
        match rx.try_recv() {
            Ok(crate::ssh::SessionEvent::Status(message)) => assert!(message.contains("768"), "{message}"),
            _ => panic!("expected a status message, not a host-key prompt"),
        }
    }
}

/// Saved connections must keep working across russh upgrades: every key file
/// format users already point sessions at still loads to the same key, both
/// from a path and pasted inline. Fixtures in `testdata/keys` (passphrase
/// `meatshell`) were made with Python `cryptography` and `openssl rsa -aes128`.
#[cfg(test)]
mod saved_key_compat_tests {
    use super::load_session_private_key;
    use crate::config::Session;

    const PASS: &str = "meatshell";

    fn dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ssh/impls/testdata/keys")
    }

    /// `type base64` of the matching `.pub` file, without the comment.
    fn expected(public: &str) -> String {
        let text = std::fs::read_to_string(dir().join(format!("{public}.pub"))).unwrap();
        text.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
    }

    fn loaded(session: &Session, pass: &str) -> String {
        let key = load_session_private_key(session, pass)
            .unwrap_or_else(|e| panic!("{e:#}"));
        key.public_key().to_openssh().unwrap()
    }

    #[test]
    fn every_supported_key_format_loads_from_a_path_and_inline() {
        for (file, public, pass) in [
            ("ed25519_openssh", "ed25519", ""),
            ("ed25519_openssh_enc", "ed25519", PASS),
            ("ed25519_pkcs8_enc", "ed25519", PASS),
            ("rsa_openssh", "rsa", ""),
            ("rsa_pkcs1", "rsa", ""),
            ("rsa_pkcs1_aes128", "rsa", PASS),
            ("rsa_pkcs8", "rsa", ""),
            ("ecdsa_openssh", "ecdsa", ""),
            ("ecdsa_pkcs8", "ecdsa", ""),
        ] {
            let path = dir().join(file);
            let by_path = Session {
                private_key_path: path.to_string_lossy().into_owned(),
                ..Session::new_empty()
            };
            assert_eq!(loaded(&by_path, pass), expected(public), "{file} from a path");
            // Sessions saved with the `.pub` file selected load the private key next to it.
            let by_pub = Session {
                private_key_path: format!("{}.pub", path.display()),
                ..Session::new_empty()
            };
            assert_eq!(loaded(&by_pub, pass), expected(public), "{file} via .pub");
            let inline = Session {
                private_key_inline: crate::config::Secret::new(std::fs::read_to_string(&path).unwrap()),
                ..Session::new_empty()
            };
            assert_eq!(loaded(&inline, pass), expected(public), "{file} pasted");
        }
    }

    #[test]
    fn a_wrong_passphrase_is_an_error() {
        let session = Session {
            private_key_path: dir().join("ed25519_openssh_enc").to_string_lossy().into_owned(),
            ..Session::new_empty()
        };
        assert!(load_session_private_key(&session, "wrong").is_err());
    }
}

#[cfg(test)]
mod compat_mac_tests {
    use super::*;

    fn names(list: &[russh::mac::Name]) -> Vec<String> {
        list.iter().map(|name| name.as_ref().to_string()).collect()
    }

    #[test]
    fn compat_macs_keep_modern_first_and_sha1_last() {
        let macs = names(COMPAT_MAC);
        assert_eq!(
            macs.first().map(String::as_str),
            Some("hmac-sha2-512-etm@openssh.com"),
            "the strongest MAC must stay first so modern servers never downgrade"
        );
        assert_eq!(
            macs.get(macs.len() - 2).map(String::as_str),
            Some("hmac-sha1-etm@openssh.com"),
            "etm sha1 is the safer of the two legacy fallbacks"
        );
        assert_eq!(
            macs.last().map(String::as_str),
            Some("hmac-sha1"),
            "plain sha1 must stay last; it exists only for old network gear"
        );
        assert!(macs.contains(&"hmac-sha2-256".to_string()));
        assert!(macs.contains(&"hmac-sha2-512".to_string()));
    }

    #[test]
    fn client_config_offers_sha1_fallbacks_for_legacy_servers() {
        let config = ssh_client_config();
        let macs: Vec<String> = config
            .preferred
            .mac
            .iter()
            .map(|name| name.as_ref().to_string())
            .collect();
        // The reported failure is a server whose MAC list is only hmac-md5 /
        // hmac-sha1: offering sha1 restores the handshake (russh has no MD5 MAC).
        assert!(macs.contains(&"hmac-sha1".to_string()), "macs: {macs:?}");
        assert!(
            macs.contains(&"hmac-sha1-etm@openssh.com".to_string()),
            "macs: {macs:?}"
        );
    }

    /// russh's own default set deliberately excludes SHA-1, which is why a
    /// legacy-only server failed before `COMPAT_MAC` existed.
    #[test]
    fn the_upstream_default_macs_have_no_sha1_fallback() {
        let macs = names(&russh::Preferred::DEFAULT.mac);
        assert!(
            !macs.iter().any(|name| name.contains("sha1")),
            "if russh ever adds SHA-1 by itself, COMPAT_MAC can be simplified: {macs:?}"
        );
    }

    struct AcceptAnyHostKey(HostKeyWait);

    impl Handler for AcceptAnyHostKey {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            _: &PublicKeyOrCertificate,
        ) -> std::result::Result<bool, Self::Error> {
            Ok(true)
        }
    }

    impl HandshakeHandler for AcceptAnyHostKey {
        fn host_key_wait(&self) -> &HostKeyWait {
            &self.0
        }
    }

    struct NoAuthServer;

    impl russh::server::Handler for NoAuthServer {
        type Error = russh::Error;
    }

    fn ed25519_private() -> ssh_key::PrivateKey {
        use rand::RngCore as _;
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        ssh_key::private::Ed25519Keypair::from_seed(&seed).into()
    }

    /// Run a full key exchange against a russh server that offers exactly
    /// `server_macs`, using the same client config the terminal uses.
    async fn handshake_with_server_macs(server_macs: &'static [russh::mac::Name]) -> Result<()> {
        let server_config = Arc::new(russh::server::Config {
            keys: vec![ed25519_private()],
            preferred: russh::Preferred {
                mac: std::borrow::Cow::Borrowed(server_macs),
                ..russh::Preferred::DEFAULT
            },
            ..Default::default()
        });
        let (client_io, server_io) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            if let Ok(session) = russh::server::run_stream(server_config, server_io, NoAuthServer).await
            {
                let _ = session.await;
            }
        });
        let handler = AcceptAnyHostKey(HostKeyWait::default());
        connect_ssh_stream(ssh_client_config(), client_io, handler, "compat mac test")
            .await
            .map(|_| ())
    }

    /// The reported failure: the server advertises only SHA-1 MACs (old switch /
    /// NAS), which used to abort with "No common MAC algorithm".
    #[tokio::test]
    async fn completes_the_handshake_with_a_server_that_only_offers_hmac_sha1() {
        handshake_with_server_macs(&[russh::mac::HMAC_SHA1])
            .await
            .expect("a server offering only hmac-sha1 must still be reachable");
    }

    #[tokio::test]
    async fn completes_the_handshake_with_a_server_that_only_offers_hmac_sha1_etm() {
        handshake_with_server_macs(&[russh::mac::HMAC_SHA1_ETM])
            .await
            .expect("a server offering only hmac-sha1-etm must still be reachable");
    }
}

#[cfg(test)]
mod password_retry_tests {
    use super::prompt_password_again;
    use crate::config::{Secret, Session};
    use crate::ssh::structs::SessionEvent;

    /// #645: after a wrong saved password the user is asked again, with the
    /// dialog asking for the password only (the user name is known) and the
    /// stored password not silently reused.
    #[tokio::test]
    async fn a_failed_password_prompts_again_for_the_password_only() {
        let (events, mut rx) = tokio::sync::mpsc::unbounded_channel::<SessionEvent>();
        let task = tokio::spawn(async move {
            let mut session = Session::new_empty();
            session.user = "alice".into();
            session.password = Secret::new("wrong".to_string());
            prompt_password_again(&session, &events).await
        });

        let event = rx.recv().await.expect("a prompt was sent");
        match event {
            SessionEvent::CredentialPrompt {
                user,
                need_user,
                need_password,
                responder,
                ..
            } => {
                assert_eq!(user, "alice");
                assert!(!need_user);
                assert!(need_password);
                responder.respond(Some(("alice".into(), "right".into(), false)));
            }
            other => panic!("unexpected event: {other:?}"),
        }
        assert_eq!(task.await.unwrap(), Some("right".to_string()));
    }

    #[tokio::test]
    async fn cancelling_the_second_prompt_is_not_a_password() {
        let (events, mut rx) = tokio::sync::mpsc::unbounded_channel::<SessionEvent>();
        let task = tokio::spawn(async move {
            let session = Session::new_empty();
            prompt_password_again(&session, &events).await
        });
        if let Some(SessionEvent::CredentialPrompt { responder, .. }) = rx.recv().await {
            responder.respond(None);
        }
        assert_eq!(task.await.unwrap(), None);
    }
}
