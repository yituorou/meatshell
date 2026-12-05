//! Operation audit log for automation tools (#614).
//!
//! Every tool call that reaches a remote host is appended to
//! `mcp-audit.jsonl` beside sessions.json: when, through which frontend,
//! against which host, what was asked (secrets redacted) and how it ended.
//!
//! Records form a hash chain: each one stores the SHA-256 of the previous
//! record and its own. Editing or deleting a line in the middle breaks the
//! chain, which `query` reports. It cannot stop someone who rewrites the whole
//! file from the first changed line onwards; it makes quiet edits visible.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use fs2::FileExt;
use regex::Regex;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// Hash stored as `prev` in the first record.
const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// Longest command text kept in a record.
const MAX_LOGGED_COMMAND_CHARS: usize = 4096;
/// Longest error text kept in a record.
const MAX_LOGGED_ERROR_CHARS: usize = 512;
pub(crate) const DEFAULT_QUERY_LIMIT: usize = 50;
pub(crate) const MAX_QUERY_LIMIT: usize = 500;
const MASK: &str = "******";

/// Where a record's target came from.
pub(crate) struct Target<'a> {
    pub(crate) session_id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) host: &'a str,
    pub(crate) port: u16,
    pub(crate) user: &'a str,
}

/// One audited operation, before it is chained.
pub(crate) struct Record<'a> {
    pub(crate) tool: &'a str,
    pub(crate) frontend: &'a str,
    pub(crate) target: Option<Target<'a>>,
    /// Already-redacted request details.
    pub(crate) request: Value,
    pub(crate) outcome: Result<&'a Value, &'a str>,
    pub(crate) duration_ms: u128,
}

// ---------------------------------------------------------------------------
// Redaction
// ---------------------------------------------------------------------------

fn redaction_rules() -> &'static [(Regex, &'static str)] {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            // key=value / key: value / --key value for credential-like names.
            (
                Regex::new(
                    r#"(?i)(\b[A-Za-z0-9_.-]*(?:passw(?:or)?d|passwd|pwd|token|secret|api[_-]?key|access[_-]?key|private[_-]?key)[A-Za-z0-9_.-]*)(\s*[=:]\s*|\s+)("[^"]*"|'[^']*'|\S+)"#,
                )
                .expect("credential rule"),
                "${1}${2}******",
            ),
            // Authorization headers.
            (
                Regex::new(r"(?i)\b(bearer|basic)(\s+)[A-Za-z0-9._~+/=-]+").expect("auth rule"),
                "${1}${2}******",
            ),
            // user:password@ in URLs.
            (
                Regex::new(r"(://[^/\s:@]+:)[^@\s/]+@").expect("url rule"),
                "${1}******@",
            ),
        ]
    })
}

/// Hide credentials in text bound for the log: known secrets (the session's
/// saved password) anywhere, plus anything that looks like one.
pub(crate) fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets.iter().filter(|s| s.chars().count() >= 4) {
        out = out.replace(secret, MASK);
    }
    for (rule, replacement) in redaction_rules() {
        out = rule.replace_all(&out, *replacement).into_owned();
    }
    truncate_chars(&out, MAX_LOGGED_COMMAND_CHARS)
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Chain
// ---------------------------------------------------------------------------

fn hash_record(prev: &str, unhashed: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev.as_bytes());
    hasher.update(b"\n");
    hasher.update(serde_json::to_string(unhashed).unwrap_or_default().as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The last complete line of the log, read from the end so a long log does
/// not have to be loaded to append to it.
fn last_line(file: &mut File) -> Result<Option<String>> {
    let len = file.seek(SeekFrom::End(0))?;
    if len == 0 {
        return Ok(None);
    }
    let mut window: u64 = 8 * 1024;
    loop {
        let start = len.saturating_sub(window);
        file.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        let text = String::from_utf8_lossy(&tail);
        let trimmed = text.trim_end_matches('\n');
        if let Some(pos) = trimmed.rfind('\n') {
            return Ok(Some(trimmed[pos + 1..].to_string()));
        }
        if start == 0 {
            return Ok((!trimmed.is_empty()).then(|| trimmed.to_string()));
        }
        window *= 4;
    }
}

/// Append one record to the chain. Concurrent writers (several MCP calls,
/// the CLI) take turns through an exclusive lock on the log itself.
pub(crate) fn append(path: &Path, record: Record<'_>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("create audit log folder {}", dir.display()))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .with_context(|| format!("open audit log {}", path.display()))?;
    file.lock_exclusive().context("lock audit log")?;
    let result = (|| -> Result<()> {
        let (prev, seq) = match last_line(&mut file)? {
            Some(line) => {
                let last: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                (
                    last.get("hash")
                        .and_then(Value::as_str)
                        .unwrap_or(GENESIS)
                        .to_string(),
                    last.get("seq").and_then(Value::as_u64).unwrap_or(0) + 1,
                )
            }
            None => (GENESIS.to_string(), 1),
        };
        let mut entry = Map::new();
        entry.insert("v".into(), json!(1));
        entry.insert("seq".into(), json!(seq));
        entry.insert(
            "ts".into(),
            json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        );
        entry.insert("tool".into(), json!(record.tool));
        entry.insert("frontend".into(), json!(record.frontend));
        if let Some(target) = &record.target {
            entry.insert(
                "target".into(),
                json!({
                    "session_id": target.session_id,
                    "name": target.name,
                    "host": target.host,
                    "port": target.port,
                    "user": target.user,
                }),
            );
        }
        entry.insert("request".into(), record.request);
        entry.insert("result".into(), outcome_summary(record.outcome));
        entry.insert("duration_ms".into(), json!(record.duration_ms as u64));
        entry.insert("prev".into(), json!(prev));
        let unhashed = Value::Object(entry.clone());
        entry.insert("hash".into(), json!(hash_record(&prev, &unhashed)));
        let mut line = serde_json::to_string(&Value::Object(entry))?;
        line.push('\n');
        file.write_all(line.as_bytes())?;
        file.flush()?;
        Ok(())
    })();
    let _ = FileExt::unlock(&file);
    result
}

/// What the log keeps of a tool's answer: never the output itself (it may be
/// a file's contents), only how the call ended.
fn outcome_summary(outcome: Result<&Value, &str>) -> Value {
    match outcome {
        Ok(value) => {
            let mut summary = json!({ "ok": true });
            for key in ["exit_code", "timed_out", "truncated", "transferred", "added", "skipped"] {
                if let Some(field) = value.get(key) {
                    summary[key] = field.clone();
                }
            }
            summary
        }
        Err(message) => json!({
            "ok": false,
            "error": truncate_chars(message, MAX_LOGGED_ERROR_CHARS),
        }),
    }
}

// ---------------------------------------------------------------------------
// Query
// ---------------------------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Filter<'a> {
    pub(crate) host: Option<&'a str>,
    pub(crate) session_id: Option<&'a str>,
    pub(crate) tool: Option<&'a str>,
    pub(crate) limit: usize,
}

impl Filter<'_> {
    fn matches(&self, entry: &Value) -> bool {
        let target = |key: &str| entry["target"][key].as_str().unwrap_or("");
        self.host
            .is_none_or(|host| target("host").eq_ignore_ascii_case(host.trim()))
            && self.session_id.is_none_or(|id| target("session_id") == id)
            && self
                .tool
                .is_none_or(|tool| entry["tool"].as_str() == Some(tool))
    }
}

/// Newest-first entries matching `filter`, the hosts seen in the whole log
/// (so a caller can pick one), and whether the chain verified. `visible`
/// lets the MCP frontend hide records of sessions it may not see.
pub(crate) fn query(
    path: &Path,
    filter: &Filter<'_>,
    visible: impl Fn(&Value) -> bool,
) -> Result<Value> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({
                "entries": [],
                "hosts": [],
                "chain": { "valid": true, "records": 0 },
            }));
        }
        Err(err) => return Err(err).with_context(|| format!("open {}", path.display())),
    };
    let mut prev = GENESIS.to_string();
    let mut records = 0u64;
    let mut broken_at: Option<Value> = None;
    let mut matched: Vec<Value> = Vec::new();
    let mut hosts: Vec<String> = Vec::new();
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let line = line.context("read audit log")?;
        if line.trim().is_empty() {
            continue;
        }
        records += 1;
        let Ok(mut entry) = serde_json::from_str::<Value>(&line) else {
            broken_at.get_or_insert(json!({ "line": index + 1, "reason": "unreadable record" }));
            continue;
        };
        let stored = entry
            .as_object_mut()
            .and_then(|object| object.remove("hash"))
            .and_then(|hash| hash.as_str().map(str::to_string))
            .unwrap_or_default();
        let linked = entry["prev"].as_str() == Some(prev.as_str());
        let intact = hash_record(entry["prev"].as_str().unwrap_or(""), &entry) == stored;
        if broken_at.is_none() && (!linked || !intact) {
            broken_at = Some(json!({
                "line": index + 1,
                "seq": entry["seq"].clone(),
                "reason": if intact { "previous record missing or changed" } else { "record changed" },
            }));
        }
        prev = stored.clone();
        entry["hash"] = json!(stored);
        if !visible(&entry) {
            continue;
        }
        if let Some(host) = entry["target"]["host"].as_str() {
            if !hosts.iter().any(|seen| seen.eq_ignore_ascii_case(host)) {
                hosts.push(host.to_string());
            }
        }
        if filter.matches(&entry) {
            matched.push(entry);
            // Keep only what can still be returned: the newest `limit`.
            if matched.len() > filter.limit {
                matched.remove(0);
            }
        }
    }
    matched.reverse();
    let mut chain = json!({ "valid": broken_at.is_none(), "records": records });
    if let Some(broken) = broken_at {
        chain["first_problem"] = broken;
    }
    Ok(json!({ "entries": matched, "hosts": hosts, "chain": chain }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_log() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ms-audit-{}.jsonl", uuid::Uuid::new_v4()))
    }

    fn record<'a>(host: &'a str, command: &str, ok: &'a Value) -> Record<'a> {
        Record {
            tool: "run_command",
            frontend: "mcp",
            target: Some(Target {
                session_id: host,
                name: "srv",
                host,
                port: 22,
                user: "jeff",
            }),
            request: json!({ "command": command }),
            outcome: Ok(ok),
            duration_ms: 12,
        }
    }

    #[test]
    fn redaction_hides_credentials_and_known_secrets() {
        let text = redact(
            "mysql --password=hunter22 -u root; curl -H 'Authorization: Bearer abc.def' \
             https://bob:s3cret@example.com; export API_KEY=xyz; echo Sup3rPw",
            &["Sup3rPw"],
        );
        assert!(!text.contains("hunter22"), "{text}");
        assert!(!text.contains("abc.def"), "{text}");
        assert!(!text.contains("s3cret"), "{text}");
        assert!(!text.contains("xyz"), "{text}");
        assert!(!text.contains("Sup3rPw"), "{text}");
        assert!(text.contains("mysql --password=******"), "{text}");
        assert!(text.contains("https://bob:******@example.com"), "{text}");
        // Ordinary commands pass through untouched.
        assert_eq!(redact("systemctl status nginx", &[]), "systemctl status nginx");
    }

    #[test]
    fn records_chain_and_queries_filter_by_host_newest_first() {
        let path = temp_log();
        let ok = json!({ "exit_code": 0, "timed_out": false, "stdout": "SECRET OUTPUT" });
        append(&path, record("10.0.0.1", "uptime", &ok)).unwrap();
        append(&path, record("10.0.0.2", "df -h", &ok)).unwrap();
        append(&path, record("10.0.0.1", "free -m", &ok)).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("SECRET OUTPUT"), "output is never logged");

        let all = query(&path, &Filter { limit: 50, ..Filter::default() }, |_| true).unwrap();
        assert_eq!(all["chain"]["valid"], true);
        assert_eq!(all["chain"]["records"], 3);
        assert_eq!(all["hosts"], json!(["10.0.0.1", "10.0.0.2"]));

        let host = query(
            &path,
            &Filter { host: Some("10.0.0.1"), limit: 50, ..Filter::default() },
            |_| true,
        )
        .unwrap();
        let commands: Vec<_> = host["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["request"]["command"].as_str().unwrap())
            .collect();
        assert_eq!(commands, ["free -m", "uptime"]);
        assert_eq!(host["entries"][0]["seq"], 3);
        assert_eq!(host["entries"][0]["result"]["exit_code"], 0);

        let limited = query(&path, &Filter { limit: 1, ..Filter::default() }, |_| true).unwrap();
        assert_eq!(limited["entries"].as_array().unwrap().len(), 1);
        assert_eq!(limited["entries"][0]["seq"], 3);

        let hidden = query(&path, &Filter { limit: 50, ..Filter::default() }, |e| {
            e["target"]["host"] != "10.0.0.2"
        })
        .unwrap();
        assert_eq!(hidden["hosts"], json!(["10.0.0.1"]));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn edits_and_deletions_break_the_chain() {
        let ok = json!({ "exit_code": 0 });
        let path = temp_log();
        for command in ["a", "b", "c"] {
            append(&path, record("h", command, &ok)).unwrap();
        }
        let original = std::fs::read_to_string(&path).unwrap();

        std::fs::write(&path, original.replacen("\"b\"", "\"B\"", 1)).unwrap();
        let edited = query(&path, &Filter { limit: 50, ..Filter::default() }, |_| true).unwrap();
        assert_eq!(edited["chain"]["valid"], false);
        assert_eq!(edited["chain"]["first_problem"]["seq"], 2);

        let lines: Vec<&str> = original.lines().collect();
        std::fs::write(&path, format!("{}\n{}\n", lines[0], lines[2])).unwrap();
        let deleted = query(&path, &Filter { limit: 50, ..Filter::default() }, |_| true).unwrap();
        assert_eq!(deleted["chain"]["valid"], false);
        assert_eq!(
            deleted["chain"]["first_problem"]["reason"],
            "previous record missing or changed"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_log_is_an_empty_valid_chain() {
        let result = query(&temp_log(), &Filter { limit: 5, ..Filter::default() }, |_| true).unwrap();
        assert_eq!(result["entries"], json!([]));
        assert_eq!(result["chain"]["valid"], true);
    }

    #[test]
    fn errors_are_logged_truncated_without_output() {
        let path = temp_log();
        append(
            &path,
            Record {
                tool: "read_remote_text_file",
                frontend: "cli",
                target: None,
                request: json!({ "path": "/etc/shadow" }),
                outcome: Err(&"x".repeat(2000)),
                duration_ms: 1,
            },
        )
        .unwrap();
        let result = query(&path, &Filter { limit: 5, ..Filter::default() }, |_| true).unwrap();
        let error = result["entries"][0]["result"]["error"].as_str().unwrap();
        assert_eq!(error.chars().count(), MAX_LOGGED_ERROR_CHARS + 1);
        assert_eq!(result["entries"][0]["result"]["ok"], false);
        let _ = std::fs::remove_file(&path);
    }
}
