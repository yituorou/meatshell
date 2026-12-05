use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};

use super::structs::CliCommand;

async fn call_cli(name: &str, arguments: &Value) -> Result<Value> {
    crate::automation::call(name, arguments, crate::automation::Frontend::Cli).await
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("create CLI runtime")?;
    let command_name = args.get(2).map(String::as_str).unwrap_or("help");
    let command = CliCommand::parse(Some(command_name))
        .ok_or_else(|| anyhow!("unknown CLI command: {command_name}"))?;
    let value = match command {
        CliCommand::Import => {
            let path = args
                .get(3)
                .filter(|arg| !arg.starts_with("--"))
                .ok_or_else(|| {
                    anyhow!("usage: meatshell cli import <export.json> [--dry-run] [--json]")
                })?;
            for arg in &args[4..] {
                if !matches!(arg.as_str(), "--dry-run" | "--json") {
                    return Err(anyhow!(
                        "unknown import option (expected --dry-run or --json)"
                    ));
                }
            }
            runtime.block_on(call_cli(
                "import_sessions",
                &json!({
                    "local_path": path,
                    "dry_run": args.iter().any(|arg| arg == "--dry-run")
                }),
            ))?
        }
        CliCommand::Sessions => {
            let group = option_value(args, "--group")?;
            runtime.block_on(call_cli("list_sessions", &json!({ "group": group })))?
        }
        CliCommand::Session => {
            let id = args
                .get(3)
                .ok_or_else(|| anyhow!("usage: meatshell cli session <session-id> [--json]"))?;
            runtime.block_on(call_cli("get_session", &json!({ "session_id": id })))?
        }
        CliCommand::Exec => {
            let id = args.get(3).ok_or_else(|| {
                anyhow!("usage: meatshell cli exec <session-id> [--timeout <seconds>] [--cwd <dir>] [--env NAME=value]... [--stdin <text>] [--sudo] [--run-as <user>] [--json] -- <command>")
            })?;
            let delimiter = args
                .iter()
                .position(|arg| arg == "--")
                .ok_or_else(|| anyhow!("exec command must follow --"))?;
            let remote_command = args[delimiter + 1..].join(" ");
            if remote_command.trim().is_empty() {
                return Err(anyhow!("remote command must not be empty"));
            }
            // Options end at `--`: everything after it belongs to the remote
            // command, even when it looks like one of ours.
            let options = &args[..delimiter];
            let timeout = option_value(options, "--timeout")?
                .map(|value| value.parse::<u64>())
                .transpose()
                .context("--timeout must be a positive integer")?
                .unwrap_or(30);
            let mut arguments = json!({
                "session_id": id,
                "command": remote_command,
                "timeout_seconds": timeout
            });
            if let Some(cwd) = option_value(options, "--cwd")? {
                arguments["cwd"] = json!(cwd);
            }
            let env = env_options(options)?;
            if !env.is_empty() {
                arguments["env"] = Value::Object(env);
            }
            if let Some(stdin) = option_value(options, "--stdin")? {
                arguments["stdin"] = json!(stdin);
            }
            if options.iter().any(|arg| arg == "--sudo") {
                arguments["sudo"] = json!(true);
            }
            if let Some(user) = option_value(options, "--run-as")? {
                arguments["run_as"] = json!(user);
            }
            runtime.block_on(call_cli("run_command", &arguments))?
        }
        CliCommand::Audit => {
            let limit = option_value(args, "--limit")?
                .map(|value| value.parse::<u64>())
                .transpose()
                .context("--limit must be a positive integer")?;
            runtime.block_on(call_cli(
                "list_audit_log",
                &json!({
                    "host": option_value(args, "--host")?,
                    "target_session_id": option_value(args, "--session")?,
                    "tool": option_value(args, "--tool")?,
                    "limit": limit,
                }),
            ))?
        }
        CliCommand::Files => {
            let id = args.get(3).ok_or_else(|| {
                anyhow!("usage: meatshell cli files <session-id> [path] [--json]")
            })?;
            let path = args
                .get(4)
                .filter(|value| !value.starts_with("--"))
                .map(String::as_str)
                .unwrap_or(".");
            runtime.block_on(call_cli(
                "list_remote_files",
                &json!({ "session_id": id, "path": path }),
            ))?
        }
        CliCommand::Read => {
            let id = args.get(3).ok_or_else(|| {
                anyhow!("usage: meatshell cli read <session-id> <remote-path> [--json]")
            })?;
            let path = args.get(4).ok_or_else(|| {
                anyhow!("usage: meatshell cli read <session-id> <remote-path> [--json]")
            })?;
            runtime.block_on(call_cli(
                "read_remote_text_file",
                &json!({ "session_id": id, "path": path }),
            ))?
        }
        CliCommand::Upload => {
            let id = args.get(3).ok_or_else(|| {
                anyhow!("usage: meatshell cli upload <session-id> <local-path> <remote-directory> [--json]")
            })?;
            let local_path = args.get(4).ok_or_else(|| anyhow!("missing local path"))?;
            let remote_directory = args
                .get(5)
                .ok_or_else(|| anyhow!("missing remote directory"))?;
            runtime.block_on(call_cli(
                "upload_file",
                &json!({
                    "session_id": id,
                    "local_path": local_path,
                    "remote_directory": remote_directory,
                    "timeout_seconds": 120
                }),
            ))?
        }
        CliCommand::Download => {
            let id = args.get(3).ok_or_else(|| {
                anyhow!("usage: meatshell cli download <session-id> <remote-path> <local-directory> [--json]")
            })?;
            let remote_path = args.get(4).ok_or_else(|| anyhow!("missing remote path"))?;
            let local_directory = args
                .get(5)
                .ok_or_else(|| anyhow!("missing local directory"))?;
            runtime.block_on(call_cli(
                "download_file",
                &json!({
                    "session_id": id,
                    "remote_path": remote_path,
                    "local_directory": local_directory,
                    "timeout_seconds": 120
                }),
            ))?
        }
        CliCommand::Help => {
            // Help renders straight from the help table, bypassing the JSON
            // envelope that would otherwise wrap it.
            return super::help::handle(args);
        }
    };

    if args.iter().any(|arg| arg == "--json") {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        print_human(command, &value);
    }
    Ok(())
}

/// Every `--env NAME=value`, in order; a later NAME wins.
fn env_options(args: &[String]) -> Result<serde_json::Map<String, Value>> {
    let mut env = serde_json::Map::new();
    for (index, arg) in args.iter().enumerate() {
        if arg != "--env" {
            continue;
        }
        let pair = args
            .get(index + 1)
            .ok_or_else(|| anyhow!("missing value for --env"))?;
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| anyhow!("--env expects NAME=value, got {pair}"))?;
        env.insert(name.to_string(), json!(value));
    }
    Ok(env)
}

fn option_value<'a>(args: &'a [String], option: &str) -> Result<Option<&'a str>> {
    let Some(index) = args.iter().position(|arg| arg == option) else {
        return Ok(None);
    };
    args.get(index + 1)
        .filter(|value| !value.starts_with("--"))
        .map(|value| Some(value.as_str()))
        .ok_or_else(|| anyhow!("missing value for {option}"))
}

fn print_human(command: CliCommand, value: &Value) {
    match command {
        CliCommand::Import => println!(
            "{} {} sessions, skipped {} duplicates",
            if value.get("dry_run").and_then(Value::as_bool) == Some(true) {
                "Would import"
            } else {
                "Imported"
            },
            value.get("added").and_then(Value::as_u64).unwrap_or(0),
            value.get("skipped").and_then(Value::as_u64).unwrap_or(0)
        ),
        CliCommand::Sessions => {
            if let Some(sessions) = value.get("sessions").and_then(Value::as_array) {
                for session in sessions {
                    println!(
                        "{}\t{}@{}:{}\t{}",
                        text(session, "id"),
                        text(session, "user"),
                        text(session, "host"),
                        session.get("port").and_then(Value::as_u64).unwrap_or(0),
                        text(session, "name")
                    );
                }
            }
        }
        CliCommand::Session => println!(
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_default()
        ),
        CliCommand::Exec => {
            print!("{}", text(value, "stdout"));
            eprint!("{}", text(value, "stderr"));
            if value.get("timed_out").and_then(Value::as_bool) == Some(true) {
                eprintln!("command timed out");
            }
        }
        CliCommand::Files => {
            if let Some(entries) = value.get("entries").and_then(Value::as_array) {
                for entry in entries {
                    println!(
                        "{}\t{}\t{}",
                        if entry.get("is_directory").and_then(Value::as_bool) == Some(true) {
                            "dir"
                        } else {
                            "file"
                        },
                        entry.get("size").and_then(Value::as_u64).unwrap_or(0),
                        text(entry, "path")
                    );
                }
            }
        }
        CliCommand::Read => print!("{}", text(value, "content")),
        CliCommand::Upload | CliCommand::Download => println!(
            "{} {} bytes",
            text(value, "name"),
            value
                .get("transferred")
                .and_then(Value::as_u64)
                .unwrap_or(0)
        ),
        CliCommand::Audit => {
            if let Some(entries) = value.get("entries").and_then(Value::as_array) {
                for entry in entries {
                    let result = &entry["result"];
                    let status = if result["ok"].as_bool() == Some(true) {
                        match result["exit_code"].as_u64() {
                            Some(code) => format!("exit {code}"),
                            None => "ok".to_string(),
                        }
                    } else {
                        "error".to_string()
                    };
                    let detail = entry["request"]["command"]
                        .as_str()
                        .or_else(|| entry["request"]["path"].as_str())
                        .or_else(|| entry["request"]["remote_path"].as_str())
                        .or_else(|| entry["request"]["local_path"].as_str())
                        .unwrap_or("");
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}",
                        text(entry, "ts"),
                        entry["target"]["host"].as_str().unwrap_or("-"),
                        text(entry, "frontend"),
                        text(entry, "tool"),
                        status,
                        detail
                    );
                }
            }
            if value["chain"]["valid"].as_bool() == Some(false) {
                eprintln!(
                    "warning: audit log hash chain is broken at line {} ({})",
                    value["chain"]["first_problem"]["line"],
                    value["chain"]["first_problem"]["reason"].as_str().unwrap_or("")
                );
            }
        }
        CliCommand::Help => {
            unreachable!("help is handled in run")
        }
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_option_values() {
        let args = vec![
            "meatshell".into(),
            "cli".into(),
            "sessions".into(),
            "--group".into(),
            "prod".into(),
        ];
        assert_eq!(option_value(&args, "--group").unwrap(), Some("prod"));
        assert_eq!(option_value(&args, "--json").unwrap(), None);
    }

    #[test]
    fn parses_repeated_env_options() {
        let args: Vec<String> = ["--env", "A=1", "--env", "B=x=y", "--sudo"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let env = env_options(&args).unwrap();
        assert_eq!(env["A"], "1");
        assert_eq!(env["B"], "x=y");
        let bad: Vec<String> = ["--env", "NOVALUE"].iter().map(|s| s.to_string()).collect();
        assert!(env_options(&bad).is_err());
    }
}
