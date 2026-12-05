//! Shared non-interactive automation capabilities.
//!
//! CLI and MCP are adapters over this module. Protocol framing, argument
//! presentation, and human-readable output stay in their respective adapters.

#[path = "impls/audit.rs"]
mod audit;
#[path = "impls/command_context.rs"]
mod command_context;
#[path = "impls/sftp.rs"]
mod sftp;
#[path = "struct/mod.rs"]
mod structs;
#[path = "impls/tools.rs"]
mod tools;

pub(crate) use structs::Frontend;
pub(crate) use tools::call;
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use tools::{validate_arguments, SESSION_ID_KEYS};
