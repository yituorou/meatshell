//! Guards for the terminal mouse-reporting wiring (#615).
//!
//! Two surfaces forward pointer events to the PTY, the normal-screen body and
//! the alt-screen content. Both must close every forwarded press with exactly
//! one release, and drag motion may only be reported while a button is held —
//! otherwise the remote keeps the button latched (PI's collapsed tool-call
//! blocks never finish a click) or reads the drag as a hover (35), which is
//! what stopped micro from selecting text.

#[test]
fn both_surfaces_release_the_button_they_pressed() {
    let source = include_str!("../ui/terminal_view.slint");

    // Press and release in one place would leave the two call sites trivially
    // out of sync again, so require a release per press surface.
    let presses = source.matches("root.terminal-mouse(0, 0,").count();
    let releases = source.matches("root.terminal-mouse(1, 0,").count();
    assert!(
        presses >= 2,
        "expected presses from both the normal-screen body and the alt-screen \
         content, found {presses}"
    );
    assert!(
        releases >= 2,
        "a release must be sent from each surface that can forward a press \
         (#615: alt-screen presses were never released), found {releases}"
    );

    // The held flag is what makes a release legal: clearing it must be
    // immediately followed by the release report.
    let mut cleared = source.match_indices("root.mouse-button-held = false;").count();
    assert!(cleared >= 2, "held flag is never cleared, found {cleared}");
    for (index, _) in source.match_indices("root.mouse-button-held = false;") {
        let tail = &source[index..(index + 320).min(source.len())];
        if tail.contains("root.terminal-mouse(1, 0,") {
            cleared -= 1;
        }
    }
    assert_eq!(
        cleared, 0,
        "clearing the held flag without reporting the release leaves the remote \
         with a latched button"
    );
}

#[test]
fn drag_motion_requires_a_held_button() {
    let source = include_str!("../ui/terminal_view.slint");
    assert_eq!(
        source
            .matches("root.mouse-tracked && root.mouse-button-held && self.pressed")
            .count(),
        2,
        "both surfaces must gate drag motion (kind 2) on a forwarded press"
    );
    assert!(
        !source.contains("root.mouse-tracked && self.pressed)"),
        "drag motion must not be reported without a press to pair it with"
    );
}
