use super::*;

fn settings(mode: ProxyMode, custom: &str, no_proxy: &str) -> GlobalSettings {
    GlobalSettings {
        mode,
        custom_proxy: custom.to_string(),
        no_proxy: no_proxy.to_string(),
    }
}

fn env_vars(all_proxy: Option<&str>, no_proxy: &str) -> EnvVars {
    EnvVars {
        all_proxy: all_proxy.map(str::to_string),
        no_proxy: no_proxy.to_string(),
    }
}

#[test]
fn bypass_matches_exact_and_domain_suffixes() {
    assert!(host_bypassed("nas.example.com", 22, "nas.example.com"));
    assert!(host_bypassed("NAS.Example.com", 22, "nas.example.com"));
    assert!(host_bypassed("nas.example.com", 22, ".example.com"));
    assert!(host_bypassed("a.b.example.com", 22, "example.com"));
    assert!(host_bypassed("example.com", 22, "example.com"));
    // Label boundary: notexample.com is a different host.
    assert!(!host_bypassed("notexample.com", 22, "example.com"));
    assert!(!host_bypassed("nas.example.org", 22, "example.com"));
    assert_eq!(host_bypassed("anything", 22, "*"), true);
}

#[test]
fn bypass_matches_wildcards_and_cidrs() {
    assert!(host_bypassed("10.161.86.20", 22, "10.*"));
    assert!(host_bypassed("172.16.5.4", 22, "172.16.*"));
    assert!(!host_bypassed("100.161.86.20", 22, "10.*"));
    assert!(host_bypassed("foo.corp.example", 22, "*.corp.example"));
    assert!(!host_bypassed("corp.example", 22, "*.corp.example"));

    assert!(host_bypassed("10.161.86.20", 22, "10.0.0.0/8"));
    assert!(host_bypassed("172.31.255.255", 22, "172.16.0.0/12"));
    assert!(!host_bypassed("172.32.0.1", 22, "172.16.0.0/12"));
    assert!(host_bypassed("192.168.1.10", 22, "192.168.0.0/16"));
    assert!(!host_bypassed("192.169.1.10", 22, "192.168.0.0/16"));
    // CIDR only matches IP-literal targets, not hostnames.
    assert!(!host_bypassed("intranet.example", 22, "10.0.0.0/8"));

    assert!(host_bypassed("fd12:3456::1", 22, "fd00::/8"));
    assert!(!host_bypassed("fe80::1", 22, "fd00::/8"));
    assert!(host_bypassed("fd12:3456::1", 22, "[fd00::/8]"));
}

#[test]
fn bypass_supports_port_filter_and_list_separators() {
    let list = "10.*, 192.168.0.0/16; nas.example.com:2222";
    assert!(host_bypassed("10.1.2.3", 22, list));
    assert!(host_bypassed("10.1.2.3", 22, "10.1.2.0/24"));
    assert!(host_bypassed("nas.example.com", 2222, list));
    assert!(!host_bypassed("nas.example.com", 22, list));
    assert!(host_bypassed("nas.example.com", 22, "http://nas.example.com/"));
    assert!(host_bypassed("nas.example.com", 22, "[nas.example.com]:22"));
    assert!(!host_bypassed("", 22, "*"));
}

#[test]
fn parse_accepts_supported_proxy_urls() {
    let c = parse_proxy("socks5://127.0.0.1:1080").unwrap();
    assert_eq!(c.kind, ProxyKind::Socks5);
    assert_eq!((c.host.as_str(), c.port), ("127.0.0.1", 1080));
    assert!(c.auth.is_none());

    let c = parse_proxy("http://user:p@ss@proxy:8080/").unwrap();
    assert_eq!(c.kind, ProxyKind::Http);
    assert_eq!((c.host.as_str(), c.port), ("proxy", 8080));
    let (u, p) = c.auth.unwrap();
    assert_eq!(u, "user");
    assert_eq!(p.as_str(), "p@ss");

    // Bare host:port keeps the legacy socks5 default.
    let c = parse_proxy("127.0.0.1:7890").unwrap();
    assert_eq!(c.kind, ProxyKind::Socks5);
    assert_eq!(c.port, 7890);

    let c = parse_proxy("socks5://user@[::1]:1080").unwrap();
    assert_eq!((c.host.as_str(), c.port), ("::1", 1080));
    assert_eq!(c.auth.unwrap().0, "user");
}

#[test]
fn parse_rejects_invalid_proxy_urls() {
    for bad in [
        "",
        "https://127.0.0.1:7890",
        "ftp://127.0.0.1:21",
        "socks5://127.0.0.1",
        "socks5://127.0.0.1:0",
        "socks5://127.0.0.1:notaport",
        "socks5://:1080",
        "socks5://user:pass@:1080",
        "socks5://[::1:1080",
        "socks5://2001:db8::1:1080",
    ] {
        assert!(parse_proxy(bad).is_err(), "should reject {bad:?}");
    }
}

#[test]
fn explicit_session_proxy_wins_in_every_mode() {
    let env = env_vars(Some("http://127.0.0.1:7890"), "10.*");
    for mode in [ProxyMode::Env, ProxyMode::Direct, ProxyMode::Custom] {
        let s = settings(mode, "socks5://127.0.0.1:1080", "10.*");
        let got = resolve_with("http://127.0.0.1:8080", "10.161.86.20", 22, &s, &env)
            .unwrap()
            .expect("explicit proxy");
        assert_eq!(got.kind, ProxyKind::Http);
        assert_eq!(got.port, 8080);
    }
    // An explicit but malformed proxy must error, never fall back to direct.
    let s = settings(ProxyMode::Direct, "", "");
    assert!(resolve_with("not a proxy", "host", 22, &s, &env).is_err());
}

#[test]
fn direct_mode_ignores_proxy_env() {
    let s = settings(ProxyMode::Direct, "socks5://127.0.0.1:1080", "");
    let env = env_vars(Some("http://127.0.0.1:7890"), "");
    assert!(resolve_with("", "10.161.86.20", 22, &s, &env)
        .unwrap()
        .is_none());
}

#[test]
fn env_mode_uses_all_proxy_unless_bypassed() {
    let s = settings(ProxyMode::Env, "", "172.16.*");
    let env = env_vars(Some("http://127.0.0.1:7890"), "10.*");

    let got = resolve_with("", "8.8.8.8", 22, &s, &env)
        .unwrap()
        .expect("proxy");
    assert_eq!(got.kind, ProxyKind::Http);
    assert_eq!((got.host.as_str(), got.port), ("127.0.0.1", 7890));

    // Bypass from NO_PROXY.
    assert!(resolve_with("", "10.161.86.20", 22, &s, &env)
        .unwrap()
        .is_none());
    // Bypass from the saved list, merged with NO_PROXY.
    assert!(resolve_with("", "172.16.20.1", 22, &s, &env)
        .unwrap()
        .is_none());

    // No env proxy → direct.
    let empty = env_vars(None, "");
    assert!(resolve_with("", "8.8.8.8", 22, &s, &empty)
        .unwrap()
        .is_none());

    // Malformed ALL_PROXY is an error, not a silent direct connection...
    let bad = env_vars(Some("https://127.0.0.1:7890"), "");
    assert!(resolve_with("", "8.8.8.8", 22, &s, &bad).is_err());
    // ...but a bypassed target still connects directly without parsing it.
    assert!(resolve_with("", "172.16.20.1", 22, &s, &bad)
        .unwrap()
        .is_none());
}

#[test]
fn custom_mode_uses_global_proxy_and_bypass_lists() {
    let s = settings(ProxyMode::Custom, "socks5://127.0.0.1:1080", "10.*");
    let env = env_vars(Some("http://127.0.0.1:7890"), "172.16.*");

    let got = resolve_with("", "8.8.8.8", 22, &s, &env)
        .unwrap()
        .expect("global proxy");
    assert_eq!(got.kind, ProxyKind::Socks5);
    assert_eq!((got.host.as_str(), got.port), ("127.0.0.1", 1080));

    // Saved bypass list and env NO_PROXY both apply to the global proxy.
    assert!(resolve_with("", "10.1.2.3", 22, &s, &env)
        .unwrap()
        .is_none());
    assert!(resolve_with("", "172.16.20.1", 22, &s, &env)
        .unwrap()
        .is_none());

    // Missing or invalid custom URL in custom mode must error for proxied
    // targets, but bypassed targets still connect directly.
    let missing = settings(ProxyMode::Custom, "  ", "");
    assert!(resolve_with("", "8.8.8.8", 22, &missing, &env).is_err());
    assert!(resolve_with("", "172.16.20.1", 22, &missing, &env)
        .unwrap()
        .is_none());
    let invalid = settings(ProxyMode::Custom, "https://127.0.0.1:1080", "");
    assert!(resolve_with("", "8.8.8.8", 22, &invalid, &env).is_err());
}

#[test]
fn proxy_mode_parse_defaults_to_env() {
    assert_eq!(ProxyMode::parse(""), ProxyMode::Env);
    assert_eq!(ProxyMode::parse("env"), ProxyMode::Env);
    assert_eq!(ProxyMode::parse("unknown"), ProxyMode::Env);
    assert_eq!(ProxyMode::parse("DIRECT"), ProxyMode::Direct);
    assert_eq!(ProxyMode::parse(" custom "), ProxyMode::Custom);
}
