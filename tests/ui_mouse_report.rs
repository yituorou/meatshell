//! Guards for the terminal mouse-reporting wiring (#615).
//!
//! Two surfaces forward pointer events to the PTY, the normal-screen body and
//! the alt-screen content. Both must close every forwarded press with exactly
//! one release, and drag motion may only be reported while the pointer is down
//! — otherwise the remote keeps the button latched (PI's collapsed tool-call
//! blocks never finish a click) or reads the drag as a hover (35), which is
//! what stopped micro from selecting text.

#[test]
fn every_forwarded_press_is_closed_by_a_release() {
    let source = include_str!("../ui/terminal_view.slint");

    let presses = source.matches("root.terminal-mouse(0, 0,").count();
    let releases = source.matches("root.terminal-mouse(1, 0,").count();
    assert!(
        presses >= 2,
        "expected a press from both the normal-screen body and the alt-screen \
         content, found {presses}"
    );
    assert_eq!(
        presses, releases,
        "every forwarded press must be closed by exactly one release \
         (#615: alt-screen presses were never released)"
    );

    // The alt-screen surface forwards on pointer-down and remembers that with
    // `mouse-forwarded`, so clearing the flag without reporting the release
    // latches the remote's button again.
    let cleared = source
        .match_indices("root.mouse-forwarded = false;")
        .count();
    assert!(cleared >= 1, "the forwarded flag is never cleared");
    for (index, _) in source.match_indices("root.mouse-forwarded = false;") {
        let tail = &source[index..(index + 320).min(source.len())];
        assert!(
            tail.contains("root.terminal-mouse(1, 0,"),
            "clearing the forwarded flag without reporting the release leaves \
             the remote with a latched button"
        );
    }
    assert_eq!(
        source.matches("root.mouse-forwarded = true;").count(),
        cleared,
        "every set of the forwarded flag needs a matching clear"
    );
}

#[test]
fn drag_motion_requires_a_held_button() {
    let source = include_str!("../ui/terminal_view.slint");

    let motions = source.matches("root.terminal-mouse(2, 0,").count();
    assert!(
        motions >= 2,
        "both surfaces must forward drag motion, found {motions}"
    );
    for (index, _) in source.match_indices("root.terminal-mouse(2, 0,") {
        let head = &source[index.saturating_sub(400)..index];
        assert!(
            head.contains("self.pressed"),
            "drag motion must only be reported while the pointer is down, or \
             the app reads the drag as a hover"
        );
    }
}

#[test]
fn right_and_middle_presses_reach_the_remote_and_are_released() {
    // #603: with mouse tracking on, a right-click opened MeatShell's menu and a
    // middle-click pasted, so Herdr and friends never saw either button.
    let source = include_str!("../ui/terminal_view.slint");

    for (button, flag) in [(2, "mouse-forwarded-right"), (1, "mouse-forwarded-middle")] {
        let presses = source.matches(&format!("root.terminal-mouse(0, {button},")).count();
        let releases = source.matches(&format!("root.terminal-mouse(1, {button},")).count();
        assert!(
            presses >= 2,
            "button {button} must be forwarded from both surfaces, found {presses}"
        );
        assert_eq!(presses, releases, "every button {button} press needs its release");

        let set = source.matches(&format!("root.{flag} = true;")).count();
        let cleared = source.matches(&format!("root.{flag} = false;")).count();
        assert_eq!(set, cleared, "every set of {flag} needs a matching clear");
        for (index, _) in source.match_indices(&format!("root.{flag} = false;")) {
            let tail = &source[index..(index + 200).min(source.len())];
            assert!(
                tail.contains(&format!("root.terminal-mouse(1, {button},")),
                "clearing {flag} without reporting the release latches the button"
            );
        }
    }

    // Opt-in right-click copy/paste takes precedence over remote mouse
    // forwarding (so right-click paste still works in Vim with `mouse=a`);
    // when it is off (default), right-click forwards to mouse-tracking TUIs,
    // and Shift+right-click always opens the context menu.
    assert_eq!(
        source
            .matches("if (root.right-click-copy && !ev.modifiers.shift) {")
            .count(),
        2,
        "both surfaces must honour opt-in right-click copy/paste before mouse forwarding"
    );
    assert_eq!(
        source
            .matches("} else if (root.mouse-tracked && !ev.modifiers.shift) {")
            .count(),
        2,
        "both surfaces must forward right-click to mouse-tracking TUIs when right-click copy/paste is off"
    );
}
