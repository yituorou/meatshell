use serde::{Deserialize, Serialize};

/// The user's change to a built-in or detected launcher (#612): a shell in
/// the "system" group (PowerShell, CMD, PowerShell 7, Git Bash, …) or an
/// agent CLI found on this machine. Keyed by launcher id in
/// `ConfigFile::launcher_overrides`.
///
/// Only what the user changed is stored, so detection stays live: an edited
/// name still follows PowerShell 7 to a new install path. `None` keeps the
/// built-in or detected value. Deleting the entry restores the original.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherOverride {
    /// Removed by the user: left out of Quick connect and the launch menu,
    /// but still listed in Settings so it can be restored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Shells: the program to start. Agents: the command line to run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Shells only: the arguments, split like a command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    /// Start folder. `Some("")` is a deliberate "no folder".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

impl LauncherOverride {
    /// Nothing changed: the entry can be dropped.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
