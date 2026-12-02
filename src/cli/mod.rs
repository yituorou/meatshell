//! Command-line interface feature.
//!
//! Human-facing commands and script-friendly output belong in this module.

#[path = "impls/cli.rs"]
mod cli;
#[path = "impls/help.rs"]
mod help;
#[path = "struct/mod.rs"]
mod structs;

pub(crate) use cli::run;
