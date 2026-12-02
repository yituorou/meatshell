use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use super::structs::{find, CommandHelp, COMMANDS};

/// Handle `meatshell cli help [command] [--json]`.
///
/// `args` is the full argv, so the optional command name is `args[3]`.
pub(crate) fn handle(args: &[String]) -> Result<()> {
    // Only flags before `--` belong to us; the rest is someone else's payload.
    let json = args
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == "--json");

    // A leading `-` means an option such as `--json`, not a command name.
    match args.get(3).filter(|arg| !arg.starts_with('-')) {
        Some(name) => match find(name) {
            Some(help) => print_command(help, json),
            None => Err(anyhow!("unknown CLI command: {name}")),
        },
        None => print_overview(json),
    }
}

/// Print the overview of every command, as JSON or plain text.
fn print_overview(json: bool) -> Result<()> {
    if json {
        let commands: Vec<Value> = COMMANDS.iter().map(command_json).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "name": "meatshell cli",
                "version": env!("CARGO_PKG_VERSION"),
                "usage": "meatshell cli <command> [options]",
                "commands": commands,
            }))?
        );
        return Ok(());
    }

    println!("MeatShell CLI {}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Usage:");
    println!("  meatshell cli <command> [options]");
    println!("  meatshell cli help [command]");
    println!();
    println!("Commands:");
    let width = COMMANDS.iter().map(|help| help.name.len()).max().unwrap_or(0);
    for help in COMMANDS {
        println!("  {:<width$}  {}", help.name, help.summary, width = width);
    }
    println!();
    println!("Run 'meatshell cli help <command>' for detailed options and examples.");
    Ok(())
}

/// Print the detailed help for one command, as JSON or plain text.
fn print_command(help: &CommandHelp, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&command_json(help))?);
        return Ok(());
    }

    println!("{}", help.summary);
    println!();
    println!("Usage:");
    println!("  {}", help.usage);

    if !help.args.is_empty() {
        println!();
        println!("Options:");
        let width = help.args.iter().map(|arg| arg.name.len()).max().unwrap_or(0);
        for arg in help.args {
            println!("  {:<width$}  {}", arg.name, arg.description, width = width);
        }
    }

    if !help.examples.is_empty() {
        println!();
        println!("Examples:");
        for example in help.examples {
            println!("  {example}");
        }
    }
    Ok(())
}

/// Convert one command's help into a JSON value.
fn command_json(help: &CommandHelp) -> Value {
    let args: Vec<Value> = help
        .args
        .iter()
        .map(|arg| json!({ "name": arg.name, "description": arg.description }))
        .collect();
    json!({
        "name": help.name,
        "summary": help.summary,
        "usage": help.usage,
        "args": args,
        "examples": help.examples,
    })
}
