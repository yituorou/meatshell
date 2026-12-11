//! Guards for the remote → remote move / copy wiring (#611).
//!
//! Three layers have to agree: the panel raises `move-into` / `copy-remote`,
//! `terminal_view.slint` and `app.slint` forward them, and the Rust side wires
//! all four callbacks. The panel-side drag state is guarded too: a drop target
//! that is never cleared would highlight a folder after the gesture ended, and
//! a remote drop must be decided before the pane-level (local / remote half)
//! branches, which is what told the two gestures apart in the first place.

const PANEL: &str = include_str!("../ui/sftp_panel.slint");
const TERM: &str = include_str!("../ui/terminal_view.slint");
const APP: &str = include_str!("../ui/app.slint");
const CALLBACKS: &str = include_str!("../src/app/sftp_callbacks.rs");

#[test]
fn panel_raises_a_move_and_a_copy_for_remote_entries() {
    for callback in [
        "callback move-into(string",
        "callback move-selected-into(string",
        "callback copy-remote(string",
        "callback copy-remote-selected()",
    ] {
        assert!(
            PANEL.contains(callback),
            "the file panel must declare `{callback}` (#611)"
        );
    }
    // The context menu has to reach them: one Copy entry that copies the
    // checked set when the right-click landed on a checked row, else the row.
    assert!(
        PANEL.contains("root.copy-remote-selected();") && PANEL.contains("root.copy-remote(root.menu-target);"),
        "the context menu must copy the checked set or the right-clicked entry"
    );
}

#[test]
fn both_shells_forward_the_remote_transfer_callbacks() {
    for forward in [
        "move-into(path, dir) => { root.sftp-move-into(path, dir); }",
        "move-selected-into(dir) => { root.sftp-move-selected-into(dir); }",
        "copy-remote(path)   => { root.sftp-copy-remote(path); }",
        "copy-remote-selected() => { root.sftp-copy-remote-selected(); }",
    ] {
        assert!(
            TERM.contains(forward),
            "terminal_view.slint must forward `{forward}`"
        );
    }
    for wiring in [
        "sftp-move-into(path, dir) => { root.sftp-move-into(term.id, path, dir); }",
        "sftp-move-selected-into(dir) => { root.sftp-move-selected-into(term.id, dir); }",
        "sftp-copy-remote(path) => { root.sftp-copy-remote(term.id, path); }",
        "sftp-copy-remote-selected() => { root.sftp-copy-remote-selected(term.id); }",
    ] {
        assert!(
            APP.contains(wiring),
            "app.slint must pass the tab id: `{wiring}`"
        );
    }
    for handler in [
        "on_sftp_move_into",
        "on_sftp_move_selected_into",
        "on_sftp_copy_remote",
        "on_sftp_copy_remote_selected",
    ] {
        assert!(
            CALLBACKS.contains(&format!("window.{handler}(")),
            "src/app/sftp_callbacks.rs must wire `{handler}` (#611)"
        );
    }
    // The movement has to reach the worker command, not just the clipboard.
    assert!(
        CALLBACKS.contains("h.move_into("),
        "a drop on a folder must send SftpCommand::MoveInto"
    );
    assert!(
        CALLBACKS.contains("src.copy_within(") && CALLBACKS.contains("src.copy_to("),
        "a paste must copy within the session, or across sessions when the entry \
         came from another tab"
    );
}

#[test]
fn the_drop_target_is_only_alive_during_a_remote_drag() {
    // The row under the cursor lights up while a remote row drags, and it has
    // to be fed the pointer's y inside the row (not x, not a page coordinate).
    assert!(
        PANEL.contains("root.resolve-drop(i, self.mouse-y,"),
        "the folder under the cursor must be tracked from the pointer's row offset"
    );
    // release resolves the target from where the pointer is, then commits.
    let up = PANEL
        .find("if (ev.kind == PointerEventKind.up) {\n                                            if (root.drag-out-started && root.drag-active) {")
        .map(|i| &PANEL[i..(i + 900).min(PANEL.len())])
        .expect("remote row release handler");
    assert!(
        up.contains("root.resolve-drop(i, self.mouse-y,") && up.contains("root.end-drag("),
        "the release must resolve the drop target from the release position"
    );
    // Cleared whenever the cursor is not over the remote list.
    assert!(
        PANEL.contains("if (!root.over-remote || root.drag-from != \"remote\") {")
            && PANEL.contains("root.drop-into-row = -1;"),
        "the drop target must be cleared as soon as the drag leaves the remote list"
    );
    // Reset with the rest of the drag state, so no stale folder stays lit.
    let cancel = PANEL
        .find("public function cancel-drag()")
        .map(|i| &PANEL[i..(i + 800).min(PANEL.len())])
        .expect("cancel-drag");
    assert!(
        cancel.contains("root.drop-into-row = -1;"),
        "cancel-drag must clear the drop target"
    );
    // end-drag commits the resolved drop before the pane-half branches: dropping
    // a remote row on a folder is a move, not a download.
    let end = PANEL
        .find("public function end-drag(")
        .map(|i| &PANEL[i..(i + 1000).min(PANEL.len())])
        .expect("end-drag");
    let remote = end.find("let folder = root.drop-into-row;");
    let local = end.find("root.drag-from == \"local\" && root.drop-remote");
    assert!(
        remote.is_some() && local.is_some() && remote < local,
        "end-drag must commit the remote folder drop before the pane drop"
    );
    // Dragging a remote row now starts in-panel and only becomes an OS drag-out
    // when it leaves the panel — otherwise a folder could never be a target.
    assert!(
        !PANEL.contains("if (root.dual) {\n                                                root.begin-drag("),
        "a remote row must begin an in-panel drag in both views (#611)"
    );
}
