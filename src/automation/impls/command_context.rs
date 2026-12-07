//! Execution context for `run_command` (#614): working directory, environment
//! variables and controlled elevation (sudo / run as another user).
//!
//! The remote side only ever receives one command string, and SSH hands it to
//! the account's login shell, which may be bash, zsh, dash or fish. Their
//! quoting rules differ (fish treats backslashes inside single quotes
//! specially), so a context is turned into a POSIX `sh` script and sent
//! base64-encoded inside a string made only of characters every shell reads
//! the same way. A command without any context is sent exactly as before.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};

/// Exit status when `cwd` cannot be entered.
pub(crate) const EXIT_CWD_FAILED: u32 = 125;
/// Exit status when sudo rejects the saved password.
pub(crate) const EXIT_SUDO_AUTH_FAILED: u32 = 126;
/// Exit status when the remote host has no `sudo` on `PATH` (#617). Same as
/// a shell's "command not found", and the stderr line says which command.
pub(crate) const EXIT_SUDO_MISSING: u32 = 127;

/// Stderr line for a host without sudo. Kept apart from the auth failure so a
/// caller never concludes the saved password is wrong (#617).
pub(crate) const SUDO_MISSING_MESSAGE: &str =
    "meatshell: sudo executable not found on remote host";

/// Largest `stdin` payload accepted from a caller.
pub(crate) const MAX_STDIN_BYTES: usize = 64 * 1024;
/// Most environment variables accepted in one call.
pub(crate) const MAX_ENV_VARS: usize = 64;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct CommandContext<'a> {
    pub(crate) cwd: Option<&'a str>,
    pub(crate) env: Vec<(&'a str, &'a str)>,
    pub(crate) elevation: Option<Elevation<'a>>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Elevation<'a> {
    /// Target account; "root" for plain sudo.
    pub(crate) user: &'a str,
    /// The saved login password is piped to `sudo -S` on stdin. Without one,
    /// sudo runs non-interactively (`-n`) and fails fast if it would prompt.
    pub(crate) with_password: bool,
}

impl CommandContext<'_> {
    pub(crate) fn is_plain(&self) -> bool {
        self.cwd.is_none() && self.env.is_empty() && self.elevation.is_none()
    }
}

/// POSIX single-quote quoting: `it's` → `'it'\''s'`.
pub(crate) fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Environment variable names a shell can `export`.
pub(crate) fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Account names sudo will accept for `-u`: letters, digits, `_ . -`, an
/// optional trailing `$`, never starting with `-` (it would read as an option).
pub(crate) fn valid_user_name(name: &str) -> bool {
    let body = name.strip_suffix('$').unwrap_or(name);
    !body.is_empty()
        && body.len() <= 64
        && !body.starts_with('-')
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Reject values a shell script cannot carry (NUL ends a C string).
pub(crate) fn check_no_nul(key: &str, value: &str) -> Result<()> {
    if value.contains('\0') {
        return Err(anyhow!("{key} must not contain NUL characters"));
    }
    Ok(())
}

/// The POSIX `sh` script for a context. Separate from the transport encoding
/// so tests can read it.
pub(crate) fn script(command: &str, context: &CommandContext<'_>) -> String {
    // Body: run as the final account (after sudo), so `cd` and the variables
    // apply to it — a directory only root can enter still works under sudo.
    let mut body = String::new();
    for (name, value) in &context.env {
        body.push_str(&format!("export {name}={}\n", sh_quote(value)));
    }
    if let Some(cwd) = context.cwd {
        body.push_str(&format!(
            "cd -- {} || exit {EXIT_CWD_FAILED}\n",
            sh_quote(cwd)
        ));
    }
    // The command keeps the login user's shell semantics, elevated or not.
    // Under sudo, $SHELL would be the target account's shell — `nologin` for
    // most service accounts — so the caller's shell is handed over as $1.
    let shell = if context.elevation.is_some() {
        "\"$1\""
    } else {
        "\"${SHELL:-/bin/sh}\""
    };
    body.push_str(&format!("exec {shell} -c {}\n", sh_quote(command)));

    let Some(elevation) = &context.elevation else {
        return body;
    };
    let sudo = format!(
        "sudo -n -u {} -- /bin/sh -c {} meatshell \"${{SHELL:-/bin/sh}}\"",
        sh_quote(elevation.user),
        sh_quote(&body)
    );
    // Minimal images (Debian containers, root-only hosts) often ship without
    // sudo. Without this check the password path below reported that as a
    // rejected password (#617).
    let preflight = format!(
        "command -v sudo >/dev/null 2>&1 || {{ echo {} >&2; exit {EXIT_SUDO_MISSING}; }}\n",
        sh_quote(SUDO_MISSING_MESSAGE)
    );
    if !elevation.with_password {
        return format!("{preflight}exec {sudo}\n");
    }
    // The first stdin line is the password. `read` and `printf` are shell
    // builtins, so it never appears in an argument list; `sudo -v` caches the
    // credential and the command then runs with `-n`, reading the rest of
    // stdin. A NOPASSWD rule simply ignores the piped line.
    //
    // No `exec` here: without a terminal, sudo keys its cached credential to
    // the parent process, so both sudo calls must be children of this shell.
    //
    // sudo's own message is kept and passed on after ours: "incorrect
    // password", "may not run sudo on host" and a broken sudoers file all fail
    // `sudo -v`, and only sudo can say which one it was (#617).
    let run = format!("{sudo}\nexit $?\n");
    format!(
        "{preflight}\
         IFS= read -r __ms_pw || exit {code}\n\
         __ms_err=$(printf '%s\\n' \"$__ms_pw\" | sudo -S -p '' -v 2>&1 >/dev/null)\n\
         __ms_rc=$?\n\
         unset __ms_pw\n\
         if [ \"$__ms_rc\" -ne 0 ]; then\n\
         echo 'meatshell: sudo authentication failed' >&2\n\
         [ -n \"$__ms_err\" ] && printf '%s\\n' \"$__ms_err\" >&2\n\
         exit {code}\n\
         fi\n\
         {run}",
        code = EXIT_SUDO_AUTH_FAILED,
    )
}

/// The command string sent over SSH.
pub(crate) fn remote_command(command: &str, context: &CommandContext<'_>) -> String {
    if context.is_plain() {
        return command.to_string();
    }
    let encoded = STANDARD.encode(script(command, context));
    // Only base64 characters inside single quotes: no backslash, quote or `$`
    // of ours for any login shell to reinterpret.
    format!("/bin/sh -c 'eval \"$(printf %s {encoded} | base64 -d)\"'")
}

/// Mask `secret` wherever it appears in command output. Very short secrets
/// are left alone: masking every "a" in the output would wreck it and protect
/// nothing.
pub(crate) fn scrub(text: &str, secret: &str) -> String {
    if secret.chars().count() < 4 {
        return text.to_string();
    }
    text.replace(secret, "******")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(remote: &str) -> String {
        let start = remote.find("printf %s ").unwrap() + "printf %s ".len();
        let end = remote[start..].find(' ').unwrap() + start;
        String::from_utf8(STANDARD.decode(&remote[start..end]).unwrap()).unwrap()
    }

    #[test]
    fn plain_commands_are_sent_unchanged() {
        let context = CommandContext::default();
        assert_eq!(remote_command("ls -la 'a b'", &context), "ls -la 'a b'");
    }

    #[test]
    fn quoting_round_trips_awkward_values() {
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(sh_quote(""), "''");
        assert_eq!(sh_quote(r"a\b $HOME"), r"'a\b $HOME'");
    }

    #[test]
    fn context_becomes_a_safe_encoded_script() {
        let context = CommandContext {
            cwd: Some("/srv/my app"),
            env: vec![("APP_ENV", "prod's"), ("N", "1")],
            elevation: None,
        };
        let remote = remote_command("echo \"$APP_ENV\" && pwd", &context);
        // Only characters every login shell reads literally inside '…'.
        let inner = remote
            .strip_prefix("/bin/sh -c 'eval \"$(printf %s ")
            .and_then(|rest| rest.strip_suffix(" | base64 -d)\"'"))
            .unwrap();
        assert!(inner.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)));
        let script = decode(&remote);
        assert_eq!(
            script,
            "export APP_ENV='prod'\\''s'\nexport N='1'\ncd -- '/srv/my app' || exit 125\n\
             exec \"${SHELL:-/bin/sh}\" -c 'echo \"$APP_ENV\" && pwd'\n"
        );
    }

    #[test]
    fn sudo_reads_the_password_from_stdin_never_the_command_line() {
        let context = CommandContext {
            cwd: Some("/root"),
            env: vec![],
            elevation: Some(Elevation {
                user: "root",
                with_password: true,
            }),
        };
        let script = script("systemctl restart nginx", &context);
        // sudo's presence is checked before the password is read (#617).
        assert!(script.starts_with("command -v sudo >/dev/null 2>&1 || "));
        assert!(script.contains("\nIFS= read -r __ms_pw || exit 126\n"));
        assert!(script.contains("| sudo -S -p '' -v 2>&1 >/dev/null)"));
        assert!(script.contains("unset __ms_pw"));
        // Same parent as `sudo -v`, so the cached credential applies.
        assert!(script.contains("\nsudo -n -u 'root' -- /bin/sh -c "));
        assert!(!script.contains("exec sudo"));
        assert!(script.ends_with("\nexit $?\n"));
        // cd happens inside the elevated shell.
        assert!(script.contains("cd -- '\\''/root'\\'' || exit 125"));
    }

    #[test]
    fn sudo_without_a_saved_password_never_prompts() {
        let context = CommandContext {
            elevation: Some(Elevation {
                user: "postgres",
                with_password: false,
            }),
            ..CommandContext::default()
        };
        let script = script("psql -c 'select 1'", &context);
        assert!(script.contains("\nexec sudo -n -u 'postgres' -- /bin/sh -c "));
        assert!(!script.contains("read -r"));
        // The caller's shell runs the command, not the account's (often
        // nologin): it is passed in as $1.
        assert!(script.contains("exec \"$1\" -c "));
        assert!(script.ends_with(" meatshell \"${SHELL:-/bin/sh}\"\n"));
    }

    #[test]
    fn missing_sudo_is_not_reported_as_a_wrong_password() {
        // #617: a Debian host without sudo, run_as=nobody, saved password.
        for with_password in [true, false] {
            let context = CommandContext {
                elevation: Some(Elevation {
                    user: "nobody",
                    with_password,
                }),
                ..CommandContext::default()
            };
            let script = script("id", &context);
            let first = script.lines().next().unwrap();
            assert_eq!(
                first,
                "command -v sudo >/dev/null 2>&1 || { echo \
                 'meatshell: sudo executable not found on remote host' >&2; exit 127; }"
            );
        }
        // Commands without elevation never probe for sudo.
        let plain = CommandContext {
            cwd: Some("/tmp"),
            ..CommandContext::default()
        };
        assert!(!script("id", &plain).contains("command -v sudo"));
    }

    #[test]
    fn names_are_validated() {
        assert!(valid_env_name("PATH") && valid_env_name("_x1"));
        assert!(!valid_env_name("1X") && !valid_env_name("A-B") && !valid_env_name(""));
        assert!(!valid_env_name("A B") && !valid_env_name("A=B"));
        assert!(valid_user_name("root") && valid_user_name("www-data"));
        assert!(valid_user_name("svc.app") && valid_user_name("MACHINE$"));
        assert!(!valid_user_name("-u") && !valid_user_name("a b"));
        assert!(!valid_user_name("a;rm") && !valid_user_name(""));
        assert!(check_no_nul("cwd", "a\0b").is_err());
    }

    #[test]
    fn scrub_masks_secrets_but_not_tiny_ones() {
        assert_eq!(scrub("pw=hunter22 ok", "hunter22"), "pw=****** ok");
        assert_eq!(scrub("a b c", "a"), "a b c");
    }
}
