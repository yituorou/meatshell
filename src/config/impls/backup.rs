//! Full-configuration backup and restore (#604).
//!
//! A backup is one JSON file holding the categories the user picked: saved
//! connections (with groups, jump links and SFTP bookmarks), saved logins,
//! quick commands and preferences. It is readable without MeatShell. Secrets
//! (passwords, pasted keys, trigger responses, proxy logins) are left out
//! unless the user opts in; then they are sealed with a passphrase the user
//! chooses (Argon2id + ChaCha20-Poly1305), never with the built-in export key.
//!
//! Restoring plans the whole merge first, so the preview shows exactly what
//! the restore will do. Items keep their ids, so jump links and credential
//! links survive. An item that already exists with different content is a
//! conflict: it is kept unless the user asks to overwrite.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Nonce,
};
use rand::{rngs::OsRng, RngCore};
use serde_json::{Map, Value};
use zeroize::Zeroize;

use super::{
    apply_linked_credential, BackupFile, BackupInventory, BackupPreview, BackupScope, ConfigFile,
    ConfigStore, Credential, CredentialSecrets, LoadedBackup, QuickCommand, RestoreSummary,
    SealedSecrets, Secret, SecretBundle, Session, SessionSecrets, BACKUP_FORMAT_VERSION,
};

/// Backups can hold many sessions with pasted keys; still bound the read.
const MAX_BACKUP_BYTES: usize = 32 * 1024 * 1024;

pub(crate) const MIN_PASSPHRASE_CHARS: usize = 8;

/// Binds the ciphertext to this file format.
const SEAL_AAD: &[u8] = b"meatshell-backup-v1";

/// Argon2id cost. Stored in each file, so it can be raised later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KdfCost {
    pub(crate) m_cost_kib: u32,
    pub(crate) t_cost: u32,
    pub(crate) p_cost: u32,
}

/// 64 MiB, 3 passes: well under a second on a desktop in release builds.
pub(crate) const DEFAULT_KDF: KdfCost = KdfCost {
    m_cost_kib: 64 * 1024,
    t_cost: 3,
    p_cost: 1,
};

/// Refuse files that would make the KDF eat the machine.
const MAX_KDF: KdfCost = KdfCost {
    m_cost_kib: 1024 * 1024,
    t_cost: 16,
    p_cost: 8,
};

/// `ConfigFile` keys that are not preferences: they travel in their own
/// category, are secret, or only make sense on the machine that wrote them
/// (paths, window size, history, migration markers).
const NON_PREFERENCE_KEYS: &[&str] = &[
    // Own categories.
    "sessions",
    "credentials",
    "groups",
    "collapsed_session_groups",
    "session_group_colors",
    "session_group_order",
    "sftp_places",
    "quick_commands",
    "quick_groups",
    // Secret: sealed with the other secrets instead.
    "webdav_password",
    "proxy_url",
    // Machine-local.
    "recent_connections",
    "command_history",
    "defaults_rev",
    "download_dir",
    "session_log_dir",
    "sftp_local_dir",
    "local_places",
    "external_editor",
    "external_editor_args",
    "agent_directory",
    "window_width",
    "window_height",
];

fn is_preference_key(key: &str) -> bool {
    !NON_PREFERENCE_KEYS.contains(&key)
}

/// A custom wallpaper is a file path on this machine; built-in ones travel.
fn wallpaper_is_portable(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|w| w.is_empty() || w.starts_with("builtin:"))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => unreachable!("ConfigFile serializes as an object"),
    }
}

fn preference_map(config: &ConfigFile) -> Result<Map<String, Value>> {
    let mut map = object(serde_json::to_value(config)?);
    map.retain(|key, _| is_preference_key(key));
    if map
        .get("wallpaper")
        .is_some_and(|w| !wallpaper_is_portable(w))
    {
        map.remove("wallpaper");
    }
    Ok(map)
}

/// The preferences a profile ends up with after restoring `prefs` on top of
/// `current`. A preference missing from the backup was at its default when
/// the backup was made (empty values are not serialized), so it goes back to
/// the default rather than keeping the current value. A custom wallpaper was
/// left out on purpose and keeps the current choice.
fn apply_preferences(current: &ConfigFile, prefs: &Map<String, Value>) -> Result<ConfigFile> {
    let defaults = object(serde_json::to_value(serde_json::from_str::<ConfigFile>(
        "{}",
    )?)?);
    let mut out = object(serde_json::to_value(current)?);
    let keys: HashSet<String> = defaults
        .keys()
        .chain(prefs.keys())
        .chain(out.keys())
        .filter(|key| is_preference_key(key))
        .cloned()
        .collect();
    for key in keys {
        if let Some(value) = prefs.get(&key) {
            out.insert(key, value.clone());
        } else if key == "wallpaper" {
            // Left out because it was a local file: keep this machine's.
        } else if let Some(value) = defaults.get(&key) {
            out.insert(key, value.clone());
        } else {
            out.remove(&key);
        }
    }
    // Do not echo serde errors: they can quote values from the file.
    serde_json::from_value(Value::Object(out))
        .map_err(|_| anyhow::anyhow!("the backup's preferences are invalid"))
}

/// `scheme://user:pass@host:port/x` → `scheme://host:port/x`; `None` when the
/// URL carries no login.
fn strip_proxy_login(proxy: &str) -> Option<String> {
    let (scheme, rest) = match proxy.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, proxy),
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    let (_, host) = authority.rsplit_once('@')?;
    Some(match scheme {
        Some(scheme) => format!("{scheme}://{host}{path}"),
        None => format!("{host}{path}"),
    })
}

fn take_session_secrets(session: &mut Session) -> SessionSecrets {
    let proxy = match strip_proxy_login(&session.proxy) {
        Some(stripped) => {
            let full = std::mem::replace(&mut session.proxy, stripped);
            Secret::new(full)
        }
        None => Secret::default(),
    };
    SessionSecrets {
        password: std::mem::take(&mut session.password),
        private_key_inline: std::mem::take(&mut session.private_key_inline),
        trigger_responses: session
            .triggers
            .iter_mut()
            .map(|trigger| std::mem::take(&mut trigger.response))
            .collect(),
        proxy,
    }
}

fn put_session_secrets(session: &mut Session, secrets: &SessionSecrets) {
    session.password = secrets.password.clone();
    session.private_key_inline = secrets.private_key_inline.clone();
    for (trigger, response) in session.triggers.iter_mut().zip(&secrets.trigger_responses) {
        trigger.response = response.clone();
    }
    if !secrets.proxy.is_empty() {
        session.proxy = secrets.proxy.as_str().to_string();
    }
}

/// A backup without secrets must not wipe the ones this machine already has.
fn keep_local_session_secrets(current: &Session, incoming: &mut Session) {
    incoming.password = current.password.clone();
    incoming.private_key_inline = current.private_key_inline.clone();
    for (theirs, ours) in incoming.triggers.iter_mut().zip(&current.triggers) {
        if theirs.response.is_empty() {
            theirs.response = ours.response.clone();
        }
    }
    if strip_proxy_login(&current.proxy).as_deref() == Some(incoming.proxy.as_str()) {
        incoming.proxy = current.proxy.clone();
    }
}

fn take_credential_secrets(credential: &mut Credential) -> CredentialSecrets {
    CredentialSecrets {
        password: std::mem::take(&mut credential.password),
        private_key_inline: std::mem::take(&mut credential.private_key_inline),
    }
}

fn derive_key(passphrase: &str, salt: &[u8], cost: KdfCost) -> Result<[u8; 32]> {
    let params = Params::new(cost.m_cost_kib, cost.t_cost, cost.p_cost, Some(32))
        .map_err(|_| anyhow::anyhow!("invalid key derivation settings in backup"))?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|_| anyhow::anyhow!("key derivation failed"))?;
    Ok(key)
}

fn seal(bundle: &SecretBundle, passphrase: &str, cost: KdfCost) -> Result<SealedSecrets> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let mut key = derive_key(passphrase, &salt, cost)?;
    let mut plain = serde_json::to_vec(bundle)?;
    let sealed = ChaCha20Poly1305::new((&key).into()).encrypt(
        Nonce::from_slice(&nonce),
        Payload {
            msg: &plain,
            aad: SEAL_AAD,
        },
    );
    plain.zeroize();
    key.zeroize();
    let ciphertext = sealed.map_err(|_| anyhow::anyhow!("failed to encrypt backup secrets"))?;
    Ok(SealedSecrets {
        kdf: "argon2id".into(),
        m_cost_kib: cost.m_cost_kib,
        t_cost: cost.t_cost,
        p_cost: cost.p_cost,
        salt: URL_SAFE_NO_PAD.encode(salt),
        nonce: URL_SAFE_NO_PAD.encode(nonce),
        ciphertext: URL_SAFE_NO_PAD.encode(ciphertext),
    })
}

fn open(sealed: &SealedSecrets, passphrase: &str) -> Result<SecretBundle> {
    if sealed.kdf != "argon2id" {
        bail!("unsupported key derivation in backup");
    }
    let cost = KdfCost {
        m_cost_kib: sealed.m_cost_kib,
        t_cost: sealed.t_cost,
        p_cost: sealed.p_cost,
    };
    if cost.m_cost_kib > MAX_KDF.m_cost_kib
        || cost.t_cost > MAX_KDF.t_cost
        || cost.p_cost > MAX_KDF.p_cost
    {
        bail!("backup asks for an unreasonable key derivation cost");
    }
    let decode = |s: &str| {
        URL_SAFE_NO_PAD
            .decode(s)
            .map_err(|_| anyhow::anyhow!("damaged backup secrets"))
    };
    let salt = decode(&sealed.salt)?;
    let nonce = decode(&sealed.nonce)?;
    let ciphertext = decode(&sealed.ciphertext)?;
    if salt.len() < 8 || nonce.len() != 12 {
        bail!("damaged backup secrets");
    }
    let mut key = derive_key(passphrase, &salt, cost)?;
    let plain = ChaCha20Poly1305::new((&key).into()).decrypt(
        Nonce::from_slice(&nonce),
        Payload {
            msg: &ciphertext,
            aad: SEAL_AAD,
        },
    );
    key.zeroize();
    let mut plain =
        plain.map_err(|_| anyhow::anyhow!("wrong passphrase, or the backup is damaged"))?;
    let bundle = serde_json::from_slice(&plain);
    plain.zeroize();
    bundle.map_err(|_| anyhow::anyhow!("damaged backup secrets"))
}

/// What the current profile would put in a backup, for the export summary.
pub(crate) fn backup_inventory(config: &ConfigFile) -> BackupInventory {
    BackupInventory {
        sessions: config.sessions.len(),
        groups: config.groups.len(),
        credentials: config.credentials.len(),
        quick_commands: config.quick_commands.len(),
    }
}

/// Build a backup file from a copy of the profile. A free function on a
/// `ConfigFile` (not the store) so the GUI can run the slow key derivation
/// off the UI thread.
pub(crate) fn build_backup(
    config: &ConfigFile,
    scope: BackupScope,
    passphrase: Option<&str>,
    cost: KdfCost,
) -> Result<String> {
    if !(scope.connections || scope.credentials || scope.quick_commands || scope.preferences) {
        bail!("choose at least one kind of data to back up");
    }
    let passphrase = if scope.secrets {
        match passphrase {
            Some(p) if p.chars().count() >= MIN_PASSPHRASE_CHARS => Some(p),
            _ => bail!(
                "a passphrase of at least {MIN_PASSPHRASE_CHARS} characters is needed to include passwords and keys"
            ),
        }
    } else {
        None
    };

    let mut bundle = SecretBundle::default();
    let mut file = BackupFile {
        meatshell_backup: BACKUP_FORMAT_VERSION,
        created_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        scope,
        sessions: Vec::new(),
        groups: Vec::new(),
        session_group_colors: Default::default(),
        session_group_order: Vec::new(),
        sftp_places: Default::default(),
        credentials: Vec::new(),
        quick_commands: Vec::new(),
        quick_groups: Vec::new(),
        preferences: None,
        sealed_secrets: None,
    };

    if scope.connections {
        for session in &config.sessions {
            let mut session = session.clone();
            session.last_used = None;
            if !scope.credentials {
                // The session holds its own copy of the login (#526).
                session.credential_id.clear();
            }
            let secrets = take_session_secrets(&mut session);
            if scope.secrets {
                bundle.sessions.insert(session.id.clone(), secrets);
            }
            file.sessions.push(session);
        }
        file.groups = config.groups.clone();
        file.session_group_colors = config.session_group_colors.clone();
        file.session_group_order = config.session_group_order.clone();
        let ids: HashSet<&str> = config.sessions.iter().map(|s| s.id.as_str()).collect();
        file.sftp_places = config
            .sftp_places
            .iter()
            .filter(|(id, _)| ids.contains(id.as_str()))
            .map(|(id, places)| (id.clone(), places.clone()))
            .collect();
    }
    if scope.credentials {
        for credential in &config.credentials {
            let mut credential = credential.clone();
            let secrets = take_credential_secrets(&mut credential);
            if scope.secrets {
                bundle.credentials.insert(credential.id.clone(), secrets);
            }
            file.credentials.push(credential);
        }
    }
    if scope.quick_commands {
        file.quick_commands = config.quick_commands.clone();
        file.quick_groups = config.quick_groups.clone();
    }
    if scope.preferences {
        file.preferences = Some(preference_map(config)?);
        if scope.secrets {
            bundle.webdav_password = config.webdav_password.clone();
            bundle.proxy_url = config.proxy_url.clone();
        }
    }
    if let Some(passphrase) = passphrase {
        file.sealed_secrets = Some(seal(&bundle, passphrase, cost)?);
    }
    Ok(serde_json::to_string_pretty(&file)?)
}

impl LoadedBackup {
    /// Parse and validate a backup file. Secrets stay sealed until `unlock`.
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > MAX_BACKUP_BYTES {
            bail!("backup file exceeds the 32 MiB limit");
        }
        let value: Value = serde_json::from_str(raw).map_err(|error| {
            anyhow::anyhow!(
                "invalid backup JSON at line {}, column {}",
                error.line(),
                error.column()
            )
        })?;
        let Some(version) = value.get("meatshell_backup") else {
            if value.get("meatshell_export").is_some() || value.get("sessions").is_some() {
                bail!("this is a connection export, not a full backup; use Import connections instead");
            }
            bail!("not a MeatShell backup file");
        };
        match version.as_u64() {
            Some(v) if v == u64::from(BACKUP_FORMAT_VERSION) => {}
            Some(v) if v > u64::from(BACKUP_FORMAT_VERSION) => {
                bail!("this backup was made by a newer MeatShell; update MeatShell to restore it")
            }
            _ => bail!("unsupported MeatShell backup version"),
        }
        let mut file: BackupFile = serde_json::from_value(value)
            .map_err(|_| anyhow::anyhow!("invalid MeatShell backup fields"))?;
        let mut ids = HashSet::new();
        for (index, session) in file.sessions.iter().enumerate() {
            if session.id.trim().is_empty() || !ids.insert(session.id.as_str()) {
                bail!(
                    "backup connection {} has an empty or repeated id",
                    index + 1
                );
            }
        }
        let mut ids = HashSet::new();
        for (index, credential) in file.credentials.iter().enumerate() {
            if credential.id.trim().is_empty() || !ids.insert(credential.id.as_str()) {
                bail!(
                    "backup saved login {} has an empty or repeated id",
                    index + 1
                );
            }
        }
        // Trust the payload over the manifest: without a sealed block there
        // are no secrets to restore, whatever the scope says.
        file.scope.secrets = file.sealed_secrets.is_some();
        Ok(Self {
            file,
            secrets: None,
        })
    }

    /// Sealed secrets that have not been unlocked yet.
    pub fn is_locked(&self) -> bool {
        self.file.sealed_secrets.is_some() && self.secrets.is_none()
    }

    pub fn unlock(&mut self, passphrase: &str) -> Result<()> {
        if let Some(sealed) = &self.file.sealed_secrets {
            self.secrets = Some(open(sealed, passphrase)?);
        }
        Ok(())
    }
}

fn same<T: serde::Serialize>(a: &T, b: &T) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn session_label(session: &Session) -> String {
    if !session.name.trim().is_empty() {
        session.name.clone()
    } else if session.user.is_empty() {
        session.host.clone()
    } else {
        format!("{}@{}", session.user, session.host)
    }
}

fn quick_key(command: &QuickCommand) -> (String, String) {
    (
        QuickCommand::normalize_group(&command.group),
        command.name.clone(),
    )
}

struct Plan {
    merged: ConfigFile,
    preview: BackupPreview,
    summary: RestoreSummary,
    /// Ids of the backup's sessions, to validate their jump chains.
    restored_sessions: Vec<String>,
}

impl ConfigStore {
    pub fn backup_inventory(&self) -> BackupInventory {
        backup_inventory(&self.cache)
    }

    /// A copy of the profile for `build_backup`, which can then run on a
    /// worker thread.
    pub fn backup_source(&self) -> ConfigFile {
        self.cache.clone()
    }

    /// What restoring `backup` would do. Changes nothing.
    pub fn preview_backup(&self, backup: &LoadedBackup) -> Result<BackupPreview> {
        Ok(self.plan_restore(backup, false)?.preview)
    }

    /// Restore `backup`: add what is new, and replace conflicting items only
    /// when `overwrite` is set. Validated in full before anything is saved;
    /// on any error the profile is unchanged.
    pub fn restore_backup(
        &mut self,
        backup: &LoadedBackup,
        overwrite: bool,
    ) -> Result<RestoreSummary> {
        let plan = self.plan_restore(backup, overwrite)?;
        let changed = plan.summary.added > 0
            || plan.summary.overwritten > 0
            || plan.summary.preferences_restored
            || plan.preview.new_groups > 0;
        if !changed {
            return Ok(plan.summary);
        }
        let candidate = ConfigStore {
            path: self.path.clone(),
            backup_dir: self.backup_dir.clone(),
            cache: plan.merged,
            disk_snapshot: std::cell::RefCell::new(self.disk_snapshot.borrow().clone()),
            key: self.key,
        };
        for (index, id) in plan.restored_sessions.iter().enumerate() {
            let session = candidate
                .cache
                .sessions
                .iter()
                .find(|s| &s.id == id)
                .expect("restored session is in the merged profile");
            candidate.resolve_jump_chain(session).map_err(|_| {
                anyhow::anyhow!(
                    "backup connection {} has an invalid SSH jump chain (missing/non-SSH hop, cycle or too many hops)",
                    index + 1
                )
            })?;
        }
        // save() checks the on-disk snapshot under the profile lock.
        candidate.save()?;
        self.cache = candidate.cache;
        *self.disk_snapshot.borrow_mut() = candidate.disk_snapshot.into_inner();
        Ok(plan.summary)
    }

    fn plan_restore(&self, backup: &LoadedBackup, overwrite: bool) -> Result<Plan> {
        let file = &backup.file;
        let secrets = backup.secrets.as_ref();
        let mut merged = self.cache.clone();
        let mut preview = BackupPreview {
            created_at: file.created_at.clone(),
            app_version: file.app_version.clone(),
            scope: file.scope,
            secrets_locked: backup.is_locked(),
            ..Default::default()
        };
        let mut summary = RestoreSummary::default();
        let mut restored_sessions = Vec::new();

        // Sessions, by id.
        let mut index: HashMap<String, usize> = merged
            .sessions
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        for session in &file.sessions {
            let mut incoming = session.clone();
            if let Some(found) = secrets.and_then(|b| b.sessions.get(&session.id)) {
                put_session_secrets(&mut incoming, found);
            }
            restored_sessions.push(incoming.id.clone());
            match index.get(&incoming.id).copied() {
                None => {
                    index.insert(incoming.id.clone(), merged.sessions.len());
                    merged.sessions.push(incoming);
                    preview.sessions.new += 1;
                    summary.added += 1;
                }
                Some(i) => {
                    let current = &merged.sessions[i];
                    if secrets.is_none() {
                        keep_local_session_secrets(current, &mut incoming);
                    }
                    if !file.scope.credentials && incoming.credential_id.is_empty() {
                        incoming.credential_id = current.credential_id.clone();
                    }
                    incoming.last_used = current.last_used.clone();
                    if same(current, &incoming) {
                        preview.sessions.unchanged += 1;
                        summary.kept += 1;
                    } else {
                        preview.sessions.conflict += 1;
                        preview.conflict_names.push(session_label(current));
                        if overwrite {
                            merged.sessions[i] = incoming;
                            summary.overwritten += 1;
                        } else {
                            summary.kept += 1;
                        }
                    }
                }
            }
        }
        for group in &file.groups {
            if !merged.groups.contains(group) {
                merged.groups.push(group.clone());
                preview.new_groups += 1;
            }
        }
        for (group, color) in &file.session_group_colors {
            if overwrite || !merged.session_group_colors.contains_key(group) {
                merged
                    .session_group_colors
                    .insert(group.clone(), color.clone());
            }
        }
        // The folder order is one list: merging two by hand-picked positions has
        // no right answer, so an existing order only gives way to overwrite.
        if !file.session_group_order.is_empty()
            && (overwrite || merged.session_group_order.is_empty())
        {
            merged.session_group_order = file.session_group_order.clone();
        }
        for (id, places) in &file.sftp_places {
            if overwrite || !merged.sftp_places.contains_key(id) {
                merged.sftp_places.insert(id.clone(), places.clone());
            }
        }

        // Saved logins, by id.
        for credential in &file.credentials {
            let mut incoming = credential.clone();
            if let Some(found) = secrets.and_then(|b| b.credentials.get(&credential.id)) {
                incoming.password = found.password.clone();
                incoming.private_key_inline = found.private_key_inline.clone();
            }
            match merged.credentials.iter().position(|c| c.id == incoming.id) {
                None => {
                    merged.credentials.push(incoming);
                    preview.credentials.new += 1;
                    summary.added += 1;
                }
                Some(i) => {
                    let current = &merged.credentials[i];
                    if secrets.is_none() {
                        incoming.password = current.password.clone();
                        incoming.private_key_inline = current.private_key_inline.clone();
                    }
                    if same(current, &incoming) {
                        preview.credentials.unchanged += 1;
                        summary.kept += 1;
                    } else {
                        preview.credentials.conflict += 1;
                        preview.conflict_names.push(current.name.clone());
                        if overwrite {
                            merged.credentials[i] = incoming;
                            summary.overwritten += 1;
                        } else {
                            summary.kept += 1;
                        }
                    }
                }
            }
        }

        // Quick commands, by group + name.
        for command in &file.quick_commands {
            let key = quick_key(command);
            match merged
                .quick_commands
                .iter()
                .position(|c| quick_key(c) == key)
            {
                None => {
                    merged.quick_commands.push(command.clone());
                    preview.quick_commands.new += 1;
                    summary.added += 1;
                }
                Some(i) if same(&merged.quick_commands[i], command) => {
                    preview.quick_commands.unchanged += 1;
                    summary.kept += 1;
                }
                Some(i) => {
                    preview.quick_commands.conflict += 1;
                    preview.conflict_names.push(command.name.clone());
                    if overwrite {
                        merged.quick_commands[i] = command.clone();
                        summary.overwritten += 1;
                    } else {
                        summary.kept += 1;
                    }
                }
            }
        }
        for group in &file.quick_groups {
            if !merged.quick_groups.contains(group) {
                merged.quick_groups.push(group.clone());
                preview.new_groups += 1;
            }
        }

        // Preferences: one item, restored as a whole.
        if let Some(prefs) = &file.preferences {
            let mut applied = apply_preferences(&merged, prefs)?;
            if let Some(bundle) = secrets {
                if !bundle.webdav_password.is_empty() {
                    applied.webdav_password = bundle.webdav_password.clone();
                }
                if !bundle.proxy_url.is_empty() {
                    applied.proxy_url = bundle.proxy_url.clone();
                }
            }
            preview.preferences_differ = !same(&merged, &applied);
            if preview.preferences_differ && overwrite {
                merged = applied;
                summary.preferences_restored = true;
            }
        }

        // Like load: linked sessions take their login from the credential.
        let credentials = merged.credentials.clone();
        for session in &mut merged.sessions {
            apply_linked_credential(&credentials, session);
        }

        Ok(Plan {
            merged,
            preview,
            summary,
            restored_sessions,
        })
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
