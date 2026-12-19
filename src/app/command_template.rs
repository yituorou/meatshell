//! Quick-command parameters (#251).
//!
//! A saved command may carry `#{name}` placeholders. Running it asks for the
//! values first and sends the resolved command, so a template such as
//! `tail -f /var/log/#{service}.log` keeps its shape while the user types just
//! the service name. The syntax deliberately avoids `${VAR}` and the braces of
//! `awk '{print $1}'`: only `#{` opens a placeholder.

/// Placeholders in `command`, in order of first appearance, without repeats.
pub(super) fn placeholders(command: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (_, _, name) in spans(command) {
        if !names.iter().any(|seen| seen == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// Replace each placeholder with its value. Unknown names and blank values keep
/// the placeholder as written, so a skipped field stays visible in the command
/// instead of vanishing silently.
pub(super) fn fill_placeholders(command: &str, values: &[(String, String)]) -> String {
    let mut out = String::with_capacity(command.len());
    let mut last = 0;
    for (start, end, name) in spans(command) {
        out.push_str(&command[last..start]);
        let value = values
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
            .unwrap_or("");
        if value.is_empty() {
            out.push_str(&command[start..end]);
        } else {
            out.push_str(value);
        }
        last = end;
    }
    out.push_str(&command[last..]);
    out
}

/// The placeholder text inside `#{…}`, if `chars` starts one there.
fn name_at(chars: &[char]) -> Option<usize> {
    // `chars[0]` is '#' and `chars[1]` is '{'; the name cannot be empty and may
    // not hold whitespace or braces, so `#{a b}` and `#{}` stay literal text.
    if chars.len() < 4 || chars[0] != '#' || chars[1] != '{' {
        return None;
    }
    let close = chars[2..]
        .iter()
        .position(|c| *c == '}')
        .map(|i| i + 2)?;
    let valid = close > 2
        && chars[2..close]
            .iter()
            .all(|c| !c.is_whitespace() && *c != '{' && *c != '#' && *c != '$');
    valid.then_some(close)
}

/// `(start, end, name)` byte spans of every placeholder, in order.
fn spans(command: &str) -> Vec<(usize, usize, &str)> {
    let chars: Vec<(usize, char)> = command.char_indices().collect();
    let plain: Vec<char> = chars.iter().map(|(_, c)| *c).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < plain.len() {
        match name_at(&plain[i..]) {
            Some(close) => {
                let start = chars[i].0;
                let end = chars[i + close].0 + '}'.len_utf8();
                out.push((start, end, &command[start + 2..end - 1]));
                i += close + 1;
            }
            None => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{fill_placeholders, placeholders};

    fn values(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn collects_each_placeholder_once_in_order() {
        let names = placeholders("docker logs -f #{box} | grep #{word} #{box}");
        assert_eq!(names, ["box", "word"]);
    }

    #[test]
    fn shell_and_awk_braces_are_not_placeholders() {
        assert!(placeholders("awk '{print $1}' \"${HOME}\" find -exec ls {} \\;").is_empty());
        assert!(placeholders("#{} #{two words}").is_empty());
    }

    #[test]
    fn fills_every_occurrence() {
        let filled = fill_placeholders(
            "tail -n #{lines} /var/log/#{service}.log && echo #{lines}",
            &values(&[("lines", "50"), ("service", "nginx")]),
        );
        assert_eq!(filled, "tail -n 50 /var/log/nginx.log && echo 50");
    }

    #[test]
    fn blank_and_unknown_values_keep_the_placeholder() {
        let filled = fill_placeholders("rm -rf #{dir}/#{what}", &values(&[("dir", "tmp")]));
        assert_eq!(filled, "rm -rf tmp/#{what}");
        let filled = fill_placeholders("ls #{dir}", &values(&[("dir", "")]));
        assert_eq!(filled, "ls #{dir}");
    }

    #[test]
    fn multibyte_names_and_text_survive() {
        let filled = fill_placeholders("cd /data/#{目录}  # #{目录}", &values(&[("目录", "日志")]));
        assert_eq!(filled, "cd /data/日志  # 日志");
        assert_eq!(placeholders("echo #{服务名}"), ["服务名"]);
    }

    #[test]
    fn text_without_placeholders_is_unchanged() {
        let command = "docker exec -it goose-cli bash";
        assert!(placeholders(command).is_empty());
        assert_eq!(fill_placeholders(command, &[]), command);
    }
}
