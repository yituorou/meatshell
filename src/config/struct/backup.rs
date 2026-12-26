use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Credential, QuickCommand, Secret, Session, SftpPlaces};

/// Version of the full-configuration backup file (#604). Unrelated to the
/// session-only portable export (`meatshell_export`), which stays as it is.
pub(crate) const BACKUP_FORMAT_VERSION: u32 = 1;

/// What a backup holds. Chosen by the user on export and recorded in the file,
/// so a restore can show what it is about to bring back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BackupScope {
    /// Saved sessions with their groups, group colours, jump links and SFTP
    /// bookmarks.
    #[serde(default)]
    pub connections: bool,
    /// Saved SSH logins shared by sessions (#526).
    #[serde(default)]
    pub credentials: bool,
    /// Quick commands and their groups (#55).
    #[serde(default)]
    pub quick_commands: bool,
    /// Application settings, minus anything tied to this machine.
    #[serde(default)]
    pub preferences: bool,
    /// Passwords, pasted keys, trigger responses and proxy logins, sealed with
    /// the user's passphrase. Off unless the user opts in.
    #[serde(default)]
    pub secrets: bool,
}

/// The backup file. Everything but `sealed_secrets` is plain JSON, so a user
/// can read what a backup holds without MeatShell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BackupFile {
    pub(crate) meatshell_backup: u32,
    /// RFC 3339, UTC.
    #[serde(default)]
    pub(crate) created_at: String,
    #[serde(default)]
    pub(crate) app_version: String,
    pub(crate) scope: BackupScope,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) sessions: Vec<Session>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) groups: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) session_group_colors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) session_group_order: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) sftp_places: BTreeMap<String, SftpPlaces>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) credentials: Vec<Credential>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) quick_commands: Vec<QuickCommand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) quick_groups: Vec<String>,
    /// `ConfigFile` keys that are user preferences (see `MACHINE_LOCAL_KEYS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) preferences: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sealed_secrets: Option<SealedSecrets>,
}

/// `SecretBundle` JSON, encrypted with ChaCha20-Poly1305 under a key derived
/// from the user's passphrase with Argon2id. The KDF cost is stored so it can
/// be raised later without breaking older backups.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SealedSecrets {
    pub(crate) kdf: String,
    pub(crate) m_cost_kib: u32,
    pub(crate) t_cost: u32,
    pub(crate) p_cost: u32,
    /// URL-safe base64, no padding.
    pub(crate) salt: String,
    pub(crate) nonce: String,
    pub(crate) ciphertext: String,
}

/// What `sealed_secrets` decrypts to, keyed by session / credential id.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct SecretBundle {
    #[serde(default)]
    pub(crate) sessions: BTreeMap<String, SessionSecrets>,
    #[serde(default)]
    pub(crate) credentials: BTreeMap<String, CredentialSecrets>,
    #[serde(default)]
    pub(crate) webdav_password: Secret,
    /// Global outbound proxy URL (#667), which may embed `user:pass@`.
    #[serde(default)]
    pub(crate) proxy_url: Secret,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct SessionSecrets {
    #[serde(default)]
    pub(crate) password: Secret,
    #[serde(default)]
    pub(crate) private_key_inline: Secret,
    /// One per trigger, in the session's trigger order.
    #[serde(default)]
    pub(crate) trigger_responses: Vec<Secret>,
    /// The proxy URL with its `user:pass@`, when it had one.
    #[serde(default)]
    pub(crate) proxy: Secret,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct CredentialSecrets {
    #[serde(default)]
    pub(crate) password: Secret,
    #[serde(default)]
    pub(crate) private_key_inline: Secret,
}

/// How many items of one kind the current profile has (export) or how a
/// backup's items compare with it (restore).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ItemCounts {
    /// Not in this profile yet: always restored.
    pub new: usize,
    /// Same id (or quick command group + name) but different content: kept
    /// as it is unless the user chooses to overwrite.
    pub conflict: usize,
    /// Already identical here.
    pub unchanged: usize,
}

/// Restore preview: shown before anything changes. Holds names, never secrets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BackupPreview {
    pub created_at: String,
    pub app_version: String,
    pub scope: BackupScope,
    /// The file has sealed secrets that have not been unlocked; restoring now
    /// brings back everything else and leaves secrets as they are.
    pub secrets_locked: bool,
    pub sessions: ItemCounts,
    pub credentials: ItemCounts,
    pub quick_commands: ItemCounts,
    pub new_groups: usize,
    /// The backup's preferences differ from the current ones.
    pub preferences_differ: bool,
    /// Display names of conflicting items, for the confirmation list.
    pub conflict_names: Vec<String>,
}

impl BackupPreview {
    pub fn conflicts(&self) -> usize {
        self.sessions.conflict
            + self.credentials.conflict
            + self.quick_commands.conflict
            + usize::from(self.preferences_differ)
    }
}

/// A parsed backup file, ready to preview and restore. `secrets` is filled in
/// by `unlock` once the user has given the passphrase.
#[derive(Debug)]
pub struct LoadedBackup {
    pub(crate) file: BackupFile,
    pub(crate) secrets: Option<SecretBundle>,
}

/// What the current profile holds, for the export summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackupInventory {
    pub sessions: usize,
    pub groups: usize,
    pub credentials: usize,
    pub quick_commands: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RestoreSummary {
    pub added: usize,
    pub overwritten: usize,
    /// Conflicts kept as they were, plus identical items.
    pub kept: usize,
    pub preferences_restored: bool,
}
