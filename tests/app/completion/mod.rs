use super::{rank_commands, suggest};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn texts(rows: &[super::Suggestion]) -> Vec<String> {
    rows.iter().map(|row| row.text.clone()).collect()
}

#[test]
fn ranks_path_commands_shortest_first() {
    let commands = names(&["chromium-browser", "cd", "cat", "clear", "cp", "ls"]);
    assert_eq!(
        rank_commands(&commands, "c", 8),
        ["cd", "cp", "cat", "clear", "chromium-browser"]
    );
}

#[test]
fn exact_match_is_not_a_completion() {
    let commands = names(&["cd", "cdargs"]);
    assert_eq!(rank_commands(&commands, "cd", 8), ["cdargs"]);
}

#[test]
fn no_command_completion_once_arguments_are_typed() {
    let commands = names(&["git", "gitui"]);
    assert!(rank_commands(&commands, "git checkout ", 8).is_empty());
    assert!(rank_commands(&commands, "   ", 8).is_empty());
    assert!(rank_commands(&commands, "g", 0).is_empty());
}

#[test]
fn history_comes_first_and_best_command_sits_last() {
    let history = names(&["git status", "cargo check"]);
    let commands = names(&["cd", "cat", "clear"]);
    let rows = suggest(&history, &commands, "c", 8);
    // Newest history match first; the command block is reversed so the best
    // match (shortest) ends up on the last row, next to the input box.
    assert_eq!(
        texts(&rows),
        [
            "cargo check",
            "clear",
            "cat",
            "cd",
        ]
    );
    assert_eq!(
        rows.iter().map(|row| row.command).collect::<Vec<_>>(),
        [false, true, true, true]
    );
}

#[test]
fn history_entry_wins_over_the_same_command_name() {
    let history = names(&["clear"]);
    let commands = names(&["clear", "clang"]);
    let rows = suggest(&history, &commands, "cl", 8);
    // `clear` is already in the history; only the extra command is appended.
    assert_eq!(texts(&rows), ["clear", "clang"]);
}

#[test]
fn empty_query_offers_nothing() {
    let history = names(&["ls"]);
    let commands = names(&["ls"]);
    assert!(suggest(&history, &commands, "", 8).is_empty());
    assert!(suggest(&history, &commands, "   ", 8).is_empty());
}

#[test]
fn history_matches_are_capped_to_the_newest_rows() {
    let history = names(&["c1", "c2", "c3", "c4"]);
    let rows = suggest(&history, &[], "c", 2);
    assert_eq!(texts(&rows), ["c3", "c4"]);
}

#[test]
fn history_still_completes_before_the_path_index_is_ready() {
    // #619: the `$PATH` index is built by a background thread, and the UI must
    // never wait for it (a slow PATH entry on Windows can block `read_dir` for
    // tens of seconds). Until it is ready the UI passes an empty command table,
    // so history rows — the other half of OneKey — have to keep working.
    let history = names(&["cargo check", "ls"]);
    let rows = suggest(&history, &[], "ca", 8);
    assert_eq!(texts(&rows), ["cargo check"]);
    assert!(rows.iter().all(|row| !row.command));
}

#[test]
fn the_ui_never_builds_the_path_index_on_its_own_thread() {
    // Source check: `command_names()` is the blocking scan (read_dir + stat over
    // every `$PATH` entry). It may only be started by the background warmer in
    // key_input.rs; the render flush and the command-bar dropdown must read the
    // index through `command_names_if_ready()` instead, otherwise a slow PATH
    // entry freezes the terminal right after a session connects (#619).
    for (path, source) in [
        ("prompt_hint.rs", include_str!("../../../src/app/prompt_hint.rs")),
        ("terminal_ui.rs", include_str!("../../../src/app/terminal_ui.rs")),
    ] {
        assert!(
            !source.contains("command_names()"),
            "{path} must not take the blocking $PATH scan on the UI thread"
        );
        assert!(
            source.contains("command_names_if_ready"),
            "{path} should read the already-built $PATH index"
        );
    }
    let warmer = include_str!("../../../src/app/key_input.rs");
    assert!(
        warmer.contains("std::thread::spawn(command_names)"),
        "the warmer thread is the only caller allowed to take the blocking scan"
    );
}
