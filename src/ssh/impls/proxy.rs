//! Outbound proxy support for SSH / SFTP / Telnet connections (issues #7, #667).
//!
//! Establishes the TCP stream to the target host **through a proxy**, then the
//! caller hands that stream to `russh::client::connect_stream`.  Both proxy
//! kinds end up as a transparent `TcpStream`:
//!
//! * **SOCKS5** (`socks5://` / `socks5h://`) via `tokio-socks`; after the
//!   handshake we unwrap to the inner `TcpStream`.
//! * **HTTP CONNECT** (`http://`): we issue an HTTP `CONNECT host:port` and
//!   reuse the same socket as the tunnel.  `https://` (TLS to the proxy) is
//!   rejected instead of silently speaking cleartext to a TLS port.
//!
//! Resolution order (#667): an explicit per-session proxy always wins and is
//! used verbatim (never bypassed by `NO_PROXY`).  Otherwise the global mode in
//! Settings › Connection applies: follow the `ALL_PROXY` environment variable,
//! connect directly, or use the configured global proxy.  Environment-derived
//! and global proxies honor `NO_PROXY` plus the saved bypass list.

use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::config::Secret;
use super::structs::{ProxyConfig, ProxyKind};

/// Global outbound proxy mode (Settings › Connection, #667).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyMode {
    /// Use `ALL_PROXY` / `all_proxy` when a session names no proxy (legacy default).
    Env,
    /// Ignore proxy environment variables; only an explicit session proxy connects
    /// through a proxy.
    Direct,
    /// Use the configured global proxy when a session names no proxy.
    Custom,
}

impl ProxyMode {
    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "direct" => Self::Direct,
            "custom" => Self::Custom,
            _ => Self::Env,
        }
    }
}

/// Process-wide outbound proxy settings, pushed here by `ConfigStore` on load
/// and whenever the user edits them, like the SSH keepalive setting (#515).
#[derive(Clone, Debug)]
struct GlobalSettings {
    mode: ProxyMode,
    /// Raw URL for `ProxyMode::Custom` (may carry credentials).
    custom_proxy: String,
    /// Saved bypass list, merged with `NO_PROXY`.
    no_proxy: String,
}

static SETTINGS: OnceLock<RwLock<GlobalSettings>> = OnceLock::new();

fn settings() -> &'static RwLock<GlobalSettings> {
    SETTINGS.get_or_init(|| {
        RwLock::new(GlobalSettings {
            mode: ProxyMode::Env,
            custom_proxy: String::new(),
            no_proxy: String::new(),
        })
    })
}

/// Push the saved outbound proxy settings into the connection layer (#667).
/// Applies to connections opened from now on.
pub fn set_global_settings(mode: &str, custom_proxy: &str, no_proxy: &str) {
    let mut s = settings().write().unwrap_or_else(|e| e.into_inner());
    s.mode = ProxyMode::parse(mode);
    s.custom_proxy = custom_proxy.trim().to_string();
    s.no_proxy = no_proxy.trim().to_string();
}

/// Snapshot of the process proxy-related environment variables.
struct EnvVars {
    all_proxy: Option<String>,
    no_proxy: String,
}

impl EnvVars {
    fn from_process() -> Self {
        let mut all_proxy = None;
        for var in ["ALL_PROXY", "all_proxy"] {
            if let Ok(v) = std::env::var(var) {
                let v = v.trim();
                if !v.is_empty() {
                    all_proxy = Some(v.to_string());
                    break;
                }
            }
        }
        // On Windows the names are case-insensitive, so the duplicate guard
        // avoids listing the same value twice.
        let mut parts: Vec<String> = Vec::new();
        for var in ["NO_PROXY", "no_proxy"] {
            if let Ok(v) = std::env::var(var) {
                let v = v.trim();
                if !v.is_empty() && !parts.iter().any(|p| p == v) {
                    parts.push(v.to_string());
                }
            }
        }
        Self {
            all_proxy,
            no_proxy: parts.join(","),
        }
    }
}

/// Resolve the proxy for a session connecting to `host:port`.
///
/// `Ok(None)` means connect directly.  A configured but invalid proxy is an
/// error rather than a silent direct connection, so traffic cannot leak past a
/// proxy the user asked for.
pub fn resolve(session_proxy: &str, host: &str, port: u16) -> Result<Option<ProxyConfig>> {
    let env = EnvVars::from_process();
    let current = {
        let s = settings().read().unwrap_or_else(|e| e.into_inner());
        s.clone()
    };
    resolve_with(session_proxy, host, port, &current, &env)
}

fn resolve_with(
    session_proxy: &str,
    host: &str,
    port: u16,
    settings: &GlobalSettings,
    env: &EnvVars,
) -> Result<Option<ProxyConfig>> {
    // An explicit per-session proxy is always honored verbatim: the global
    // mode and NO_PROXY only govern proxies derived from the environment or
    // the global setting.
    let explicit = session_proxy.trim();
    if !explicit.is_empty() {
        let cfg = parse_proxy(explicit).context("invalid session proxy URL")?;
        return Ok(Some(cfg));
    }
    match settings.mode {
        ProxyMode::Direct => Ok(None),
        ProxyMode::Env => {
            // Bypass wins without touching the proxy URL: a matching host must
            // connect directly even if ALL_PROXY is malformed.
            if bypassed(host, port, &settings.no_proxy, &env.no_proxy) {
                return Ok(None);
            }
            let Some(raw) = env.all_proxy.as_deref() else {
                return Ok(None);
            };
            let cfg = parse_proxy(raw).context("invalid ALL_PROXY environment variable")?;
            Ok(Some(cfg))
        }
        ProxyMode::Custom => {
            // As in env mode, a bypassed target never needs the proxy URL to be
            // valid (or even set).
            if bypassed(host, port, &settings.no_proxy, &env.no_proxy) {
                return Ok(None);
            }
            let raw = settings.custom_proxy.trim();
            if raw.is_empty() {
                bail!(
                    "outbound proxy mode is \"custom\" but no proxy URL is set \
                     (Settings › Connection › Outbound proxy)"
                );
            }
            let cfg = parse_proxy(raw).context("invalid global outbound proxy URL")?;
            Ok(Some(cfg))
        }
    }
}

/// Whether `host:port` matches either bypass list.  Matched targets connect
/// directly instead of through an environment- or settings-derived proxy.
fn bypassed(host: &str, port: u16, saved: &str, env: &str) -> bool {
    host_bypassed(host, port, saved) || host_bypassed(host, port, env)
}

/// Match a target host against a `NO_PROXY`-style list.  Supported entries:
/// `*`, exact host/IP, domain suffixes (`example.com`, `.example.com`),
/// `*`/`?` wildcards (`10.*`, `172.16.*`, `*.corp.example`), CIDR
/// (`10.0.0.0/8`, `fd00::/8`) and an optional `:port` suffix.
fn host_bypassed(host: &str, port: u16, list: &str) -> bool {
    let host = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if host.is_empty() {
        return false;
    }
    split_bypass_list(list).any(|entry| entry_matches(host, port, entry))
}

fn split_bypass_list(list: &str) -> impl Iterator<Item = &str> {
    list.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn entry_matches(host: &str, port: u16, entry: &str) -> bool {
    let mut entry = entry.trim();
    if entry.is_empty() {
        return false;
    }
    if entry == "*" {
        return true;
    }
    // Tolerate a pasted scheme (`http://host`) even though NO_PROXY entries
    // normally omit it.
    if let Some((_, rest)) = entry.split_once("://") {
        entry = rest.trim_end_matches('/');
        if entry.is_empty() {
            return false;
        }
    }
    let (pattern, port_filter) = split_pattern_port(entry);
    if port_filter.is_some_and(|p| p != port) {
        return false;
    }
    if let Some((net, prefix)) = split_cidr(pattern) {
        return ip_in_cidr(host, net, prefix);
    }
    let host_lc = host.to_ascii_lowercase();
    let pattern_lc = pattern.to_ascii_lowercase();
    if pattern_lc.contains('*') || pattern_lc.contains('?') {
        return wildcard_match(&pattern_lc, &host_lc);
    }
    // `.example.com` and `example.com` both match the domain itself and all
    // its subdomains on a label boundary.
    let base = pattern_lc.trim_start_matches('.');
    if base.is_empty() {
        return false;
    }
    host_lc == base || host_lc.ends_with(&format!(".{base}"))
}

/// Split an optional `:port` suffix off a bypass entry, keeping CIDR and bare
/// IPv6 literals intact.
fn split_pattern_port(entry: &str) -> (&str, Option<u16>) {
    if let Some(rest) = entry.strip_prefix('[') {
        if let Some((host, tail)) = rest.split_once(']') {
            let port = tail
                .strip_prefix(':')
                .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|p| p.parse::<u16>().ok());
            return (host, port);
        }
    }
    if entry.contains('/') {
        return (entry, None);
    }
    let colons = entry.bytes().filter(|&b| b == b':').count();
    if colons == 1 {
        if let Some((host, port)) = entry.rsplit_once(':') {
            if !host.is_empty()
                && !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
            {
                if let Ok(p) = port.parse::<u16>() {
                    return (host, Some(p));
                }
            }
        }
    }
    (entry, None)
}

fn split_cidr(pattern: &str) -> Option<(&str, u8)> {
    let (net, prefix) = pattern.split_once('/')?;
    let prefix: u8 = prefix.parse().ok()?;
    Some((net, prefix))
}

fn ip_in_cidr(host: &str, net: &str, prefix: u8) -> bool {
    let (Ok(ip), Ok(net)) = (host.parse::<IpAddr>(), net.parse::<IpAddr>()) else {
        return false;
    };
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            if prefix > 32 {
                return false;
            }
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(prefix))
            };
            (u32::from(a) & mask) == (u32::from(b) & mask)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            if prefix > 128 {
                return false;
            }
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(prefix))
            };
            (u128::from(a) & mask) == (u128::from(b) & mask)
        }
        _ => false,
    }
}

/// Glob matching where `*` matches any sequence and `?` matches one character.
/// Inputs are already lower-cased by the caller.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Parse a proxy URL strictly: `scheme://[user:pass@]host:port`.
fn parse_proxy(url: &str) -> Result<ProxyConfig> {
    let raw = url.trim();
    if raw.is_empty() {
        bail!("empty proxy URL");
    }
    let (scheme, rest) = raw.split_once("://").unwrap_or(("socks5", raw));
    let kind = match scheme.to_ascii_lowercase().as_str() {
        "socks5" | "socks5h" | "socks" => ProxyKind::Socks5,
        "http" => ProxyKind::Http,
        "https" => bail!("https:// proxies are not supported (use socks5:// or http://)"),
        other => bail!("unsupported proxy scheme \"{other}\" (use socks5:// or http://)"),
    };
    // Optional userinfo before '@'. rsplit_once keeps '@' in a password.
    let (auth, hostport) = match rest.rsplit_once('@') {
        Some((userinfo, hp)) => {
            let (u, p) = userinfo.split_once(':').unwrap_or((userinfo, ""));
            if u.is_empty() {
                bail!("proxy URL has an empty username");
            }
            (Some((u.to_string(), Secret::new(p))), hp)
        }
        None => (None, rest),
    };
    let hostport = hostport.trim_end_matches('/');
    let (host, port) = split_host_port(hostport)?;
    Ok(ProxyConfig {
        kind,
        host,
        port,
        auth,
    })
}

fn split_host_port(hostport: &str) -> Result<(String, u16)> {
    let (host, port) = if let Some(rest) = hostport.strip_prefix('[') {
        let Some((host, tail)) = rest.split_once(']') else {
            bail!("unterminated IPv6 proxy host");
        };
        let Some(port) = tail.strip_prefix(':') else {
            bail!("proxy URL is missing a port");
        };
        (host, port)
    } else {
        let Some((host, port)) = hostport.rsplit_once(':') else {
            bail!("proxy URL is missing a port");
        };
        if host.contains(':') {
            // Bare IPv6 literal + port is ambiguous; require brackets.
            bail!("wrap IPv6 proxy hosts in brackets, e.g. [::1]:1080");
        }
        (host, port)
    };
    let host = host.trim();
    if host.is_empty() {
        bail!("proxy URL is missing a host");
    }
    let port: u16 = port
        .trim()
        .parse()
        .ok()
        .filter(|&p| p != 0)
        .ok_or_else(|| anyhow!("invalid proxy port \"{port}\""))?;
    Ok((host.to_string(), port))
}

/// Validate a proxy URL for settings-page feedback. Empty input is accepted
/// here; `resolve` reports its own error if custom mode needs a URL.
#[cfg_attr(feature = "headless", allow(dead_code))]
pub fn validate_proxy_url(url: &str) -> Result<()> {
    if url.trim().is_empty() {
        return Ok(());
    }
    parse_proxy(url).map(|_| ())
}

/// Human-readable description of where we're connecting (for status messages).
pub fn describe(cfg: &ProxyConfig) -> String {
    let scheme = match cfg.kind {
        ProxyKind::Socks5 => "socks5",
        ProxyKind::Http => "http",
    };
    format!("{}://{}:{}", scheme, cfg.host, cfg.port)
}

/// Open a TCP stream to `target_host:target_port` through the proxy.
pub async fn connect(cfg: &ProxyConfig, target_host: &str, target_port: u16) -> Result<TcpStream> {
    match cfg.kind {
        ProxyKind::Socks5 => connect_socks5(cfg, target_host, target_port).await,
        ProxyKind::Http => connect_http(cfg, target_host, target_port).await,
    }
}

async fn connect_socks5(cfg: &ProxyConfig, host: &str, port: u16) -> Result<TcpStream> {
    use tokio_socks::tcp::Socks5Stream;
    let proxy = (cfg.host.as_str(), cfg.port);
    let target = (host, port);
    let stream = match &cfg.auth {
        Some((u, p)) => Socks5Stream::connect_with_password(proxy, target, u, p.as_str())
            .await
            .context("SOCKS5 proxy connect failed")?,
        None => Socks5Stream::connect(proxy, target)
            .await
            .context("SOCKS5 proxy connect failed")?,
    };
    // After the handshake the underlying socket is a transparent tunnel.
    Ok(stream.into_inner())
}

async fn connect_http(cfg: &ProxyConfig, host: &str, port: u16) -> Result<TcpStream> {
    let mut s = TcpStream::connect((cfg.host.as_str(), cfg.port))
        .await
        .with_context(|| format!("connect to HTTP proxy {}:{} failed", cfg.host, cfg.port))?;

    let mut req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
    if let Some((u, p)) = &cfg.auth {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{u}:{}", p.as_str()));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("Proxy-Connection: keep-alive\r\n\r\n");
    s.write_all(req.as_bytes())
        .await
        .context("write CONNECT to proxy")?;

    // Read response headers up to the blank line, bounded.
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        let n = s.read(&mut byte).await.context("read proxy response")?;
        if n == 0 {
            bail!("proxy closed the connection during CONNECT");
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > 8192 {
            bail!("proxy CONNECT response too large");
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let status_line = head.lines().next().unwrap_or("");
    // Expect "HTTP/1.x 200 ...".
    let ok = status_line
        .split_whitespace()
        .nth(1)
        .map(|c| c == "200")
        .unwrap_or(false);
    if !ok {
        return Err(anyhow!("proxy CONNECT rejected: {}", status_line.trim()));
    }
    Ok(s)
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
