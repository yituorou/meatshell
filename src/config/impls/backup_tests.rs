//! All credentials and endpoints below are synthetic fixtures.
use std::fs;

use super::super::tests::temp_store;
use super::super::SessionTrigger;
use super::*;

/// Cheap Argon2 cost so debug-build tests stay fast; the format is the same.
const TEST_KDF: KdfCost = KdfCost {
    m_cost_kib: 256,
    t_cost: 1,
    p_cost: 1,
};

const PASSPHRASE: &str = "synthetic passphrase";

fn everything() -> BackupScope {
    BackupScope {
        connections: true,
        credentials: true,
        quick_commands: true,
        preferences: true,
        secrets: false,
    }
}

fn with_secrets() -> BackupScope {
    BackupScope {
        secrets: true,
        ..everything()
    }
}

fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        name: format!("Synthetic {id}"),
        host: format!("{id}.example.invalid"),
        user: "fixture-user".into(),
        ..Session::new_empty()
    }
}

fn quick(name: &str, command: &str) -> QuickCommand {
    QuickCommand {
        name: name.into(),
        command: command.into(),
        group: "ops".into(),
        send_enter: true,
    }
}

/// A profile with one of everything, secrets included.
fn source_config() -> ConfigFile {
    let mut config: ConfigFile = serde_json::from_str("{}").unwrap();
    let jump = session("jump");
    let mut target = session("target");
    target.jump_session_id = jump.id.clone();
    target.password = Secret::new("synthetic-password");
    target.private_key_inline = Secret::new("synthetic-inline-key");
    target.proxy = "socks5://proxy-user:synthetic-proxy-pass@proxy.example.invalid:1080".into();
    target.triggers.push(SessionTrigger {
        expect: "synthetic prompt".into(),
        response: Secret::new("synthetic-trigger-response"),
        append_enter: true,
        repeat: false,
    });
    target.group = "Synthetic Group".into();
    target.last_used = Some("2026-01-01T00:00:00Z".into());
    config.sessions = vec![jump, target];
    config.groups = vec!["Synthetic Group".into()];
    config.session_group_order = vec!["Synthetic Group".into()];
    let mut credential = Credential::new_empty();
    credential.id = "cred".into();
    credential.name = "Synthetic login".into();
    credential.password = Secret::new("synthetic-credential-pass");
    config.credentials = vec![credential];
    config.quick_commands = vec![quick("uptime", "uptime")];
    config.quick_groups = vec!["ops".into()];
    config.font_size = 17;
    config.webdav_password = Secret::new("synthetic-webdav-pass");
    config.proxy_mode = "custom".into();
    config.proxy_no_proxy = "10.*, 172.16.0.0/12".into();
    config.proxy_url = Secret::new(
        "socks5://puser:synthetic-global-proxy-pass@proxy.example.invalid:1080",
    );
    config.window_width = 1234.0;
    config.download_dir = "/synthetic/downloads".into();
    config
}

const ALL_SECRETS: [&str; 7] = [
    "synthetic-password",
    "synthetic-inline-key",
    "synthetic-proxy-pass",
    "synthetic-trigger-response",
    "synthetic-credential-pass",
    "synthetic-webdav-pass",
    "synthetic-global-proxy-pass",
];

fn remove_fixture(store: &ConfigStore) {
    let _ = fs::remove_file(&store.path);
    let _ = fs::remove_file(store.path.with_extension("json.lock"));
}

#[test]
fn backup_without_secrets_holds_no_secret_and_no_machine_local_settings() {
    let raw = build_backup(&source_config(), everything(), None, TEST_KDF).unwrap();
    for secret in ALL_SECRETS {
        assert!(!raw.contains(secret), "backup leaked {secret}");
    }
    assert!(raw.contains("socks5://proxy.example.invalid:1080"));
    assert!(!raw.contains("sealed_secrets"));
    assert!(!raw.contains("/synthetic/downloads"));
    assert!(!raw.contains("window_width"));
    assert!(!raw.contains("last_used\": \"2026"));
    let backup = LoadedBackup::parse(&raw).unwrap();
    assert!(!backup.is_locked());
    assert!(!backup.file.scope.secrets);
}

#[test]
fn secrets_are_sealed_and_need_the_passphrase() {
    let raw = build_backup(&source_config(), with_secrets(), Some(PASSPHRASE), TEST_KDF).unwrap();
    for secret in ALL_SECRETS {
        assert!(!raw.contains(secret), "sealed backup leaked {secret}");
    }
    let mut backup = LoadedBackup::parse(&raw).unwrap();
    assert!(backup.is_locked());
    assert!(backup.unlock("wrong passphrase").is_err());
    assert!(backup.is_locked());
    backup.unlock(PASSPHRASE).unwrap();
    assert!(!backup.is_locked());
}

#[test]
fn including_secrets_requires_a_long_enough_passphrase() {
    for passphrase in [None, Some("short")] {
        assert!(build_backup(&source_config(), with_secrets(), passphrase, TEST_KDF).is_err());
    }
    let nothing = BackupScope::default();
    assert!(build_backup(&source_config(), nothing, None, TEST_KDF).is_err());
}

#[test]
fn full_restore_on_a_fresh_profile_brings_everything_back() {
    let raw = build_backup(&source_config(), with_secrets(), Some(PASSPHRASE), TEST_KDF).unwrap();
    let mut backup = LoadedBackup::parse(&raw).unwrap();
    backup.unlock(PASSPHRASE).unwrap();

    let mut store = temp_store();
    store.cache = serde_json::from_str("{}").unwrap();
    store.cache.window_width = 800.0;
    let preview = store.preview_backup(&backup).unwrap();
    assert_eq!(preview.sessions.new, 2);
    assert_eq!(preview.credentials.new, 1);
    assert_eq!(preview.quick_commands.new, 1);
    assert!(preview.preferences_differ);
    // Preferences are the only conflict on a fresh profile.
    assert_eq!(preview.conflicts(), 1);
    assert!(!preview.secrets_locked);

    let summary = store.restore_backup(&backup, true).unwrap();
    assert_eq!(summary.added, 4);
    assert!(summary.preferences_restored);
    let target = store
        .cache
        .sessions
        .iter()
        .find(|s| s.id == "target")
        .unwrap();
    assert_eq!(target.password.as_str(), "synthetic-password");
    assert_eq!(target.private_key_inline.as_str(), "synthetic-inline-key");
    assert_eq!(
        target.triggers[0].response.as_str(),
        "synthetic-trigger-response"
    );
    assert!(target.proxy.contains("synthetic-proxy-pass"));
    assert_eq!(target.last_used, None);
    // Ids are kept, so the jump link still resolves.
    assert_eq!(store.resolve_jump_chain(target).unwrap().len(), 1);
    assert_eq!(
        store.cache.credentials[0].password.as_str(),
        "synthetic-credential-pass"
    );
    assert_eq!(store.cache.font_size, 17);
    assert_eq!(
        store.cache.webdav_password.as_str(),
        "synthetic-webdav-pass"
    );
    assert_eq!(store.cache.proxy_mode, "custom");
    assert_eq!(store.cache.proxy_no_proxy, "10.*, 172.16.0.0/12");
    assert_eq!(
        store.cache.proxy_url.as_str(),
        "socks5://puser:synthetic-global-proxy-pass@proxy.example.invalid:1080"
    );
    assert_eq!(store.cache.session_group_order, ["Synthetic Group"]);
    // Machine-local settings stay as they were here.
    assert_eq!(store.cache.window_width, 800.0);
    assert!(store.cache.download_dir.is_empty());
    remove_fixture(&store);
}

#[test]
fn conflicts_are_kept_unless_overwrite_is_chosen() {
    let raw = build_backup(&source_config(), everything(), None, TEST_KDF).unwrap();
    let backup = LoadedBackup::parse(&raw).unwrap();

    let make_store = || {
        let mut store = temp_store();
        let mut config = source_config();
        config.sessions[1].host = "changed-here.example.invalid".into();
        config.quick_commands[0].command = "uptime -p".into();
        config.session_group_order = vec!["Arranged here".into()];
        config.font_size = 12;
        store.cache = config;
        store
    };

    let mut store = make_store();
    let preview = store.preview_backup(&backup).unwrap();
    assert_eq!(preview.sessions.conflict, 1);
    assert_eq!(preview.sessions.unchanged, 1);
    assert_eq!(preview.quick_commands.conflict, 1);
    assert_eq!(preview.credentials.unchanged, 1);
    assert!(preview.preferences_differ);
    assert_eq!(preview.conflicts(), 3);
    assert!(preview
        .conflict_names
        .contains(&"Synthetic target".to_string()));

    let summary = store.restore_backup(&backup, false).unwrap();
    assert_eq!((summary.added, summary.overwritten), (0, 0));
    assert!(!summary.preferences_restored);
    assert_eq!(store.cache.sessions[1].host, "changed-here.example.invalid");
    assert_eq!(store.cache.quick_commands[0].command, "uptime -p");
    assert_eq!(store.cache.font_size, 12);
    assert_eq!(store.cache.session_group_order, ["Arranged here"]);
    remove_fixture(&store);

    let mut store = make_store();
    let summary = store.restore_backup(&backup, true).unwrap();
    assert_eq!(store.cache.session_group_order, ["Synthetic Group"]);
    assert_eq!(summary.overwritten, 2);
    assert!(summary.preferences_restored);
    let target = &store.cache.sessions[1];
    assert_eq!(target.host, "target.example.invalid");
    // The backup had no secrets: the ones on this machine are kept.
    assert_eq!(target.password.as_str(), "synthetic-password");
    assert_eq!(
        target.triggers[0].response.as_str(),
        "synthetic-trigger-response"
    );
    assert!(target.proxy.contains("synthetic-proxy-pass"));
    assert_eq!(
        store.cache.credentials[0].password.as_str(),
        "synthetic-credential-pass"
    );
    assert_eq!(
        store.cache.webdav_password.as_str(),
        "synthetic-webdav-pass"
    );
    assert_eq!(
        store.cache.proxy_url.as_str(),
        "socks5://puser:synthetic-global-proxy-pass@proxy.example.invalid:1080"
    );
    assert_eq!(store.cache.quick_commands[0].command, "uptime");
    assert_eq!(store.cache.font_size, 17);
    remove_fixture(&store);
}

#[test]
fn identical_profile_restores_nothing_and_does_not_write() {
    let raw = build_backup(&source_config(), everything(), None, TEST_KDF).unwrap();
    let backup = LoadedBackup::parse(&raw).unwrap();
    let mut store = temp_store();
    store.cache = source_config();
    let preview = store.preview_backup(&backup).unwrap();
    assert_eq!(preview.conflicts(), 0, "{preview:?}");
    let summary = store.restore_backup(&backup, true).unwrap();
    assert_eq!((summary.added, summary.overwritten), (0, 0));
    assert!(!store.path.exists());
}

#[test]
fn locked_backup_restores_everything_but_the_secrets() {
    let raw = build_backup(&source_config(), with_secrets(), Some(PASSPHRASE), TEST_KDF).unwrap();
    let backup = LoadedBackup::parse(&raw).unwrap();
    let mut store = temp_store();
    store.cache = serde_json::from_str("{}").unwrap();
    assert!(store.preview_backup(&backup).unwrap().secrets_locked);
    store.restore_backup(&backup, false).unwrap();
    let target = store
        .cache
        .sessions
        .iter()
        .find(|s| s.id == "target")
        .unwrap();
    assert!(target.password.is_empty());
    assert!(!target.proxy.contains("synthetic-proxy-pass"));
    assert_eq!(store.cache.sessions.len(), 2);
    remove_fixture(&store);
}

#[test]
fn backup_without_credentials_keeps_existing_credential_links() {
    let mut config = source_config();
    config.sessions[1].credential_id = "cred".into();
    let scope = BackupScope {
        credentials: false,
        ..everything()
    };
    let raw = build_backup(&config, scope, None, TEST_KDF).unwrap();
    assert!(!raw.contains("\"credential_id\": \"cred\""));
    let backup = LoadedBackup::parse(&raw).unwrap();
    let mut store = temp_store();
    store.cache = config;
    let preview = store.preview_backup(&backup).unwrap();
    assert_eq!(preview.sessions.conflict, 0, "{preview:?}");
}

#[test]
fn custom_wallpaper_path_stays_on_this_machine() {
    let mut config = source_config();
    config.wallpaper = "C:/synthetic/wall.png".into();
    let raw = build_backup(&config, everything(), None, TEST_KDF).unwrap();
    assert!(!raw.contains("synthetic/wall.png"));
    let backup = LoadedBackup::parse(&raw).unwrap();
    let mut store = temp_store();
    store.cache = serde_json::from_str("{}").unwrap();
    store.cache.wallpaper = "builtin:dark".into();
    store.restore_backup(&backup, true).unwrap();
    assert_eq!(store.cache.wallpaper, "builtin:dark");
    remove_fixture(&store);

    config.wallpaper = "builtin:light".into();
    let raw = build_backup(&config, everything(), None, TEST_KDF).unwrap();
    assert!(raw.contains("builtin:light"));
}

#[test]
fn parse_rejects_other_files_and_newer_versions() {
    let export = r#"{"meatshell_export":1,"sessions":[]}"#;
    assert!(LoadedBackup::parse(export)
        .unwrap_err()
        .to_string()
        .contains("connection export"));
    assert!(LoadedBackup::parse(r#"{"font_size":3}"#).is_err());
    assert!(LoadedBackup::parse(r#"{"meatshell_backup":2,"scope":{}}"#)
        .unwrap_err()
        .to_string()
        .contains("newer"));
    let repeated = serde_json::json!({
        "meatshell_backup": 1,
        "scope": {"connections": true},
        "sessions": [session("same"), session("same")],
    });
    assert!(LoadedBackup::parse(&repeated.to_string()).is_err());
}

#[test]
fn broken_jump_chain_in_backup_changes_nothing() {
    let mut config = source_config();
    config.sessions[1].jump_session_id = "missing".into();
    let raw = build_backup(&config, everything(), None, TEST_KDF).unwrap();
    let backup = LoadedBackup::parse(&raw).unwrap();
    let mut store = temp_store();
    store.cache = serde_json::from_str("{}").unwrap();
    assert!(store.restore_backup(&backup, false).is_err());
    assert!(store.cache.sessions.is_empty());
    assert!(!store.path.exists());
}

#[test]
fn proxy_login_is_stripped_from_every_url_shape() {
    assert_eq!(
        strip_proxy_login("http://u:p@host:8080/x").as_deref(),
        Some("http://host:8080/x")
    );
    assert_eq!(
        strip_proxy_login("u:p@host:1080").as_deref(),
        Some("host:1080")
    );
    assert_eq!(strip_proxy_login("socks5://host:1080"), None);
    assert_eq!(strip_proxy_login(""), None);
}
