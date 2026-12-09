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
