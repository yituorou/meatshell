use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Clipboard, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, Rgb8Pixel};
use std::{cell::RefCell, rc::Rc};

slint::slint! {
    import { LabeledInput } from "../ui/widgets.slint";
    import { JumpRow, SessionDialog } from "../ui/session_dialog.slint";
    import { Theme } from "../ui/theme.slint";
    import "../ui/fonts/MaterialIcons-Regular.ttf";
    import { Palette } from "std-widgets.slint";
    export component EditorFixture inherits Window {
        width: 360px; height: 240px; background: #000000;
        in-out property <string> note;
        in-out property <string> secret;
        in-out property <bool> allow-reveal: false;
        out property <bool> revealed: password.revealed;
        callback reveal() -> string;
        callback move-hop(int);
        public function focus-note() { note-input.focus-input(); }
        init => {
            Theme.ui-font-family = "Microsoft YaHei";
            Palette.color-scheme = ColorScheme.dark;
        }
        note-input := LabeledInput {
            x: 20px; y: 10px; width: 240px; height: 56px;
            label: "Note"; value <=> root.note;
        }
        password := LabeledInput {
            x: 20px; y: 80px; width: 240px; height: 56px;
            label: "Password"; password: true;
            value <=> root.secret; reveal-enabled: root.allow-reveal;
            reveal => { root.reveal() }
        }
        JumpRow {
            x: 20px; y: 160px; width: 300px;
            index: 0; count: 3; choices: ["Select", "a", "b"];
            hop: { id: "a", choice: 1 };
            move(to) => { root.move-hop(to); }
        }
    }
    export component DialogFixture inherits Window {
        width: 700px; height: 1100px;
        in-out property <bool> open: true;
        in-out property <bool> mac: false;
        in-out property <bool> covered: false;
        out property <int> cancel-count: 0;
        in-out property <string> password;
        in-out property <string> key;
        callback move-hop(int, int);
        in-out property <string> test-status;
        out property <int> submit-count: 0;
        out property <int> stop-count: 0;
        out property <int> closed-count: 0;
        out property <int> changed-count: 0;
        in-out property <string> host: "target.example.invalid";
        in-out property <string> user: "demo";
        in-out property <string> auth: "password";
        in-out property <string> kind: "ssh";
        in-out property <string> rdp-cert: "ignore";
        in-out property <string> rdp-extra;
        in-out property <bool> rdp-sound: false;
        in-out property <bool> x11-enabled: false;
        in-out property <string> x11-display;
        in-out property <string> x11-xauthority;
        out property <string> saved-rdp-cert;
        out property <string> saved-rdp-extra;
        out property <bool> saved-rdp-sound;
        out property <bool> saved-x11-enabled;
        out property <string> saved-x11-display;
        out property <string> saved-x11-xauthority;
        callback save-current();
        save-current => { editor.submit-current(); }
        init => {
            Theme.ui-font-family = "Microsoft YaHei";
            Palette.color-scheme = ColorScheme.dark;
        }
        editor := SessionDialog {
            is-editing: true;
            test-status <=> root.test-status;
            submit(draft) => {
                root.submit-count += 1;
                root.saved-rdp-cert = draft.rdp-cert-policy;
                root.saved-rdp-extra = draft.rdp-extra-args;
                root.saved-rdp-sound = draft.rdp-sound;
                root.saved-x11-enabled = draft.x11-forwarding-enabled;
                root.saved-x11-display = draft.x11-display;
                root.saved-x11-xauthority = draft.x11-xauthority;
            }
            stop-test => { root.stop-count += 1; }
            closed => { root.closed-count += 1; }
            connection-draft-changed => { root.changed-count += 1; }
            is-mac: root.mac;
            covered: root.covered;
            cancel => { root.cancel-count += 1; root.open = false; }
            draft-name: "Example multi-hop session";
            draft-host <=> root.host;
            draft-user <=> root.user;
            draft-auth <=> root.auth;
            draft-kind: root.kind;
            draft-rdp-cert-policy <=> root.rdp-cert;
            draft-rdp-extra-args <=> root.rdp-extra;
            draft-rdp-sound <=> root.rdp-sound;
            draft-x11-forwarding-enabled <=> root.x11-enabled;
            draft-x11-display <=> root.x11-display;
            draft-x11-xauthority <=> root.x11-xauthority;
            draft-note: "Example route, no real credentials";
            allow-secret-reveal: true;
            jump-choices: ["Select a jump host", "Bastion A (demo@a.example.invalid:22)", "Bastion B (demo@b.example.invalid:22)"];
            jumps: [{id: "a", choice: 1}, {id: "b", choice: 2}];
            move-jump(from, to) => { root.move-hop(from, to); }
            is-open <=> root.open;
            draft-password <=> root.password;
            draft-key-inline <=> root.key;
        }
    }
    // A window shorter than the expanded dialog (#525).
    export component ShortDialogFixture inherits Window {
        width: 700px; height: 600px;
        out property <int> submit-count: 0;
        out property <int> add-trigger-count: 0;
        init => {
            Theme.ui-font-family = "Microsoft YaHei";
            Palette.color-scheme = ColorScheme.dark;
        }
        SessionDialog {
            is-open: true;
            draft-kind: "ssh";
            draft-name: "Example session";
            draft-host: "target.example.invalid";
            draft-user: "demo";
            show-advanced: true;
            add-trigger => { root.add-trigger-count += 1; }
            submit(draft) => { root.submit-count += 1; }
        }
    }
}

struct Backend {
    window: Rc<MinimalSoftwareWindow>,
    clipboard: Rc<RefCell<String>>,
}
impl slint::platform::Platform for Backend {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn set_clipboard_text(&self, text: &str, _: Clipboard) {
        *self.clipboard.borrow_mut() = text.into();
    }
    fn clipboard_text(&self, _: Clipboard) -> Option<String> {
        Some(self.clipboard.borrow().clone())
    }
}

fn render(window: &MinimalSoftwareWindow) -> Vec<Rgb8Pixel> {
    let mut pixels = vec![Rgb8Pixel::default(); 360 * 240];
    window.request_redraw();
    assert!(window.draw_if_needed(|r| {
        r.render(&mut pixels, 360);
    }));
    pixels
}
fn press(window: &MinimalSoftwareWindow, x: f32, y: f32) {
    window.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}
fn release(window: &MinimalSoftwareWindow, x: f32, y: f32) {
    window.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}
fn copy(window: &MinimalSoftwareWindow) {
    use slint::platform::Key;
    // The editor copies on the control modifier: slint's macOS backend reports
    // Command as that modifier, and a synthetic event can only set it by
    // pressing Control itself — a synthetic Meta press types a literal "c".
    let modifier = Key::Control;
    for text in [slint::SharedString::from(modifier), "c".into()] {
        window.dispatch_event(WindowEvent::KeyPressed { text });
    }
    for text in [slint::SharedString::from("c"), modifier.into()] {
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }
}

#[test]
fn editor_mouse_selection_clips_scrolls_and_reveals_only_on_click() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let clipboard = Rc::new(RefCell::new(String::new()));
        slint::platform::set_platform(Box::new(Backend {
            window: window.clone(),
            clipboard: clipboard.clone(),
        }))
        .unwrap();
        let ui = EditorFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(360, 240));
        let text = "测试中文备注0123456789".repeat(16);
        ui.set_note(text.clone().into());
        render(&window);
        press(&window, 32., 50.);
        for _ in 0..100 {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(300., 50.),
            });
            let pixels = render(&window);
            // No selection, text or cursor may paint outside the field.
            for y in 36..65 {
                for x in 262..360 {
                    let pixel = pixels[y * 360 + x];
                    assert_eq!((pixel.r, pixel.g, pixel.b), (0, 0, 0));
                }
            }
        }
        release(&window, 300., 50.);
        copy(&window);
        assert!(
            clipboard.borrow().ends_with("0123456789"),
            "drag did not reach hidden end"
        );
        assert!(
            clipboard.borrow().len() > text.len() / 2,
            "selection did not scroll"
        );
        press(&window, 248., 50.);
        for _ in 0..100 {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(0., 50.),
            });
            render(&window);
        }
        release(&window, 0., 50.);
        copy(&window);
        assert!(
            clipboard.borrow().starts_with("测试"),
            "reverse drag did not reach start"
        );

        let calls = Rc::new(RefCell::new(0));
        let c = calls.clone();
        ui.on_reveal(move || {
            *c.borrow_mut() += 1;
            "fixture-only-secret".into()
        });
        assert!(ui.get_secret().is_empty());
        assert!(!ui.get_revealed());
        ui.set_allow_reveal(true);
        render(&window);
        assert_eq!(*calls.borrow(), 0);
        press(&window, 240., 120.);
        release(&window, 240., 120.);
        render(&window);
        assert_eq!(*calls.borrow(), 1);
        assert!(ui.get_revealed());
        assert_eq!(ui.get_secret(), "fixture-only-secret");
        press(&window, 240., 120.);
        release(&window, 240., 120.);
        assert!(!ui.get_revealed());
        ui.set_allow_reveal(false);
        render(&window);
        assert!(!ui.get_revealed());

        let moved = Rc::new(RefCell::new(-1));
        let m = moved.clone();
        ui.on_move_hop(move |to| *m.borrow_mut() = to);
        press(&window, 32., 185.);
        window.dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(32., 313.),
        });
        release(&window, 32., 313.);
        assert_eq!(*moved.borrow(), 2);
    })
    .join()
    .unwrap();
}

#[test]
fn closing_dialog_clears_ui_secret_buffers() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend {
            window: window.clone(),
            clipboard: Rc::default(),
        }))
        .unwrap();
        let ui = DialogFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(700, 1100));
        let mut pixels = vec![Rgb8Pixel::default(); 700 * 1100];
        window.request_redraw();
        assert!(window.draw_if_needed(|r| {
            r.render(&mut pixels, 700);
        }));
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/session-editor.png");
        image::save_buffer(path, &bytes, 700, 1100, image::ColorType::Rgb8).unwrap();
        // These full-dialog coordinates use Windows font metrics. The isolated
        // row drag above is independent of platform font layout.
        #[cfg(windows)]
        {
            let moved = Rc::new(RefCell::new((-1, -1)));
            let m = moved.clone();
            ui.on_move_hop(move |from, to| *m.borrow_mut() = (from, to));
            // Real dialog coordinates in the fixed-size fixture, including its Flickable.
            // Rows below the MCP-access checkbox (#432) sit 15px lower.
            press(&window, 162., 810.);
            window.dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(162., 874.),
            });
            release(&window, 162., 874.);
            assert_eq!(*moved.borrow(), (0, 1), "dialog scrolling stole the drag");
        }
        ui.set_password("fixture-password".into());
        ui.set_key("fixture-private-key".into());
        ui.set_open(false);
        slint::platform::update_timers_and_animations();
        assert!(ui.get_password().is_empty());
        assert!(ui.get_key().is_empty());
        ui.set_open(true);
        slint::platform::update_timers_and_animations();
        assert!(ui.get_password().is_empty());
    })
    .join()
    .unwrap();
}

#[test]
fn session_cancel_shortcuts_work_on_open_and_in_focused_inputs() {
    std::thread::spawn(|| {
        use slint::platform::Key;
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend {
            window: window.clone(),
            clipboard: Rc::default(),
        }))
        .unwrap();
        let ui = DialogFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(700, 1100));
        let settle = || {
            slint::platform::update_timers_and_animations();
            let mut pixels = vec![Rgb8Pixel::default(); 700 * 1100];
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut pixels, 700);
            });
            slint::platform::update_timers_and_animations();
        };
        let key = |value: slint::SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed {
                text: value.clone(),
            });
            window.dispatch_event(WindowEvent::KeyReleased { text: value });
        };
        settle();
        ui.set_password("unsaved-fixture".into());
        key(Key::Escape.into());
        settle();
        assert!(
            !ui.get_open(),
            "Escape must cancel immediately after opening"
        );
        assert!(ui.get_password().is_empty());
        assert_eq!(ui.get_cancel_count(), 1);
        key(Key::Escape.into());
        assert_eq!(
            ui.get_cancel_count(),
            1,
            "closed dialogs must not consume keys"
        );

        ui.set_open(true);
        settle();
        // The note input is within the real dialog's keyboard scope.
        #[cfg(windows)]
        {
            press(&window, 250., 357.);
            release(&window, 250., 357.);
        }
        key(Key::Escape.into());
        settle();
        assert!(!ui.get_open(), "a focused input must not swallow Escape");

        ui.set_open(true);
        ui.set_mac(true);
        settle();
        key(".".into());
        assert!(ui.get_open(), "a plain period must not cancel");
        ui.set_covered(true);
        settle();
        key(Key::Escape.into());
        assert!(
            ui.get_open(),
            "a higher-priority dialog must keep ownership"
        );
        ui.set_covered(false);
        settle();
        // Command on macOS reaches the dialog as the control modifier, and a
        // synthetic event can only set that by pressing Control itself.
        let command = Key::Control;
        window.dispatch_event(WindowEvent::KeyPressed {
            text: command.into(),
        });
        key(".".into());
        window.dispatch_event(WindowEvent::KeyReleased {
            text: command.into(),
        });
        settle();
        assert!(!ui.get_open(), "macOS Command-period must cancel");

        ui.set_mac(false);
        ui.set_open(true);
        settle();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: command.into(),
        });
        key(".".into());
        window.dispatch_event(WindowEvent::KeyReleased {
            text: command.into(),
        });
        assert!(ui.get_open(), "Command-period is macOS-only");
        #[cfg(windows)]
        {
            press(&window, 490., 835.);
            release(&window, 490., 835.);
            settle();
            key(Key::Escape.into());
            settle();
            assert!(
                ui.get_open(),
                "Escape must close the jump popup before its dialog"
            );
            key(Key::Escape.into());
            settle();
            assert!(
                !ui.get_open(),
                "focus must return to the dialog after popup dismissal"
            );
        }
    })
    .join()
    .unwrap();
}

#[test]
fn saving_valid_dialog_is_independent_of_connection_test_result() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend { window: window.clone(), clipboard: Rc::default() })).unwrap();
        let ui = DialogFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(700, 1100));
        for (i, status) in ["Testing...", "Connection failed: fixture failure", "Connection timed out", "Connection OK"].iter().enumerate() {
            ui.set_test_status((*status).into());
            slint::platform::update_timers_and_animations();
            let mut pixels = vec![Rgb8Pixel::default(); 700 * 1100];
            window.request_redraw();
            window.draw_if_needed(|renderer| { renderer.render(&mut pixels, 700); });
            // The Linux fixture's rendered footer; other platforms have different font metrics.
            #[cfg(target_os = "linux")]
            {
                // Save in the pinned footer (#525).
                press(&window, 510., 1029.);
                release(&window, 510., 1029.);
            }
            #[cfg(not(target_os = "linux"))]
            ui.invoke_save_current();
            assert_eq!(ui.get_submit_count(), (i + 1) as i32);
        }
        // Auth overlays use the same Save entry point, without accepting a key.
        ui.set_covered(true);
        ui.set_test_status("Testing...".into());
        ui.invoke_save_current();
        assert_eq!(ui.get_submit_count(), 5);
        assert_eq!(ui.get_stop_count(), 5);
        ui.set_open(false);
        slint::platform::update_timers_and_animations();
        assert_eq!(ui.get_closed_count(), 1);
    }).join().unwrap();
}

#[test]
fn create_button_stays_reachable_with_advanced_options_in_a_short_window() {
    // #525: the action row lived at the end of the scrolling body, so the
    // expanded advanced section pushed it below the bottom of the card.
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend { window: window.clone(), clipboard: Rc::default() })).unwrap();
        let ui = ShortDialogFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(700, 600));
        slint::platform::update_timers_and_animations();
        let mut pixels = vec![Rgb8Pixel::default(); 700 * 600];
        window.request_redraw();
        window.draw_if_needed(|r| { r.render(&mut pixels, 700); });
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/session-editor-short.png");
        image::save_buffer(path, &bytes, 700, 600, image::ColorType::Rgb8).unwrap();
        // The card is clamped to 20..580 vertically and 130..570 horizontally.
        // The pinned footer (12px padding) puts the right-aligned 30px-high,
        // >=80px-wide primary button over (530, 553) on every platform.
        press(&window, 530., 553.);
        release(&window, 530., 553.);
        assert_eq!(ui.get_submit_count(), 1, "Create must sit at the bottom of the card");
    }).join().unwrap();
}

#[test]
fn advanced_session_body_scrolls_to_bottom_trigger_button_without_occlusion() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend { window: window.clone(), clipboard: Rc::default() })).unwrap();
        let ui = ShortDialogFixture::new().unwrap();
        ui.show().unwrap();
        window.set_size(slint::PhysicalSize::new(700, 600));
        let render_short = || {
            slint::platform::update_timers_and_animations();
            let mut pixels = vec![Rgb8Pixel::default(); 700 * 600];
            window.request_redraw();
            window.draw_if_needed(|r| { r.render(&mut pixels, 700); });
            slint::platform::update_timers_and_animations();
            pixels
        };
        render_short();
        for _ in 0..40 {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(350., 300.),
            });
            window.dispatch_event(WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(350., 300.),
                delta_x: 0.0,
                delta_y: -120.0,
            });
            render_short();
        }
        let pixels = render_short();
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/session-editor-short-bottom.png");
        image::save_buffer(path, &bytes, 700, 600, image::ColorType::Rgb8).unwrap();

        // Scrolled down, the body puts the right-aligned "Add trigger" button
        // over (500, 306); the pinned footer starts below y=520.
        press(&window, 500., 306.);
        release(&window, 500., 306.);
        render_short();
        assert_eq!(
            ui.get_add_trigger_count(),
            1,
            "Add trigger button at the bottom of the scrolled SSH advanced body must be unoccluded and clickable"
        );
    }).join().unwrap();
}

#[test]
fn editing_connection_fields_invalidates_the_test_snapshot() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend { window, clipboard: Rc::default() })).unwrap();
        let ui = DialogFixture::new().unwrap();
        slint::platform::update_timers_and_animations();
        let mut changes = ui.get_changed_count();
        for change in [0, 1, 2, 3, 4] {
            match change {
                0 => ui.set_host("changed.example.invalid".into()),
                1 => ui.set_user("changed-user".into()),
                2 => ui.set_auth("key".into()),
                3 => ui.set_password("fixture-passphrase".into()),
                _ => ui.set_key("fixture-key".into()),
            }
            slint::platform::update_timers_and_animations();
            assert!(ui.get_changed_count() > changes);
            changes = ui.get_changed_count();
        }
    }).join().unwrap();
}

#[test]
fn rdp_common_and_bilingual_advanced_fields_reach_the_saved_draft() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend { window, clipboard: Rc::default() })).unwrap();
        let ui = DialogFixture::new().unwrap();
        ui.set_kind("rdp".into());
        ui.set_rdp_cert("tofu".into());
        ui.set_rdp_extra("网络=局域网\n/bpp:24".into());
        ui.set_rdp_sound(true);
        ui.invoke_save_current();
        assert_eq!(ui.get_saved_rdp_cert().as_str(), "tofu");
        assert_eq!(ui.get_saved_rdp_extra().as_str(), "网络=局域网\n/bpp:24");
        assert!(ui.get_saved_rdp_sound());
    }).join().unwrap();
}

#[test]
fn x11_forwarding_fields_reach_saved_draft_and_invalidate_snapshot() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend {
            window,
            clipboard: Rc::default(),
        }))
        .unwrap();
        let ui = DialogFixture::new().unwrap();
        slint::platform::update_timers_and_animations();

        let mut changes = ui.get_changed_count();
        ui.set_x11_enabled(true);
        slint::platform::update_timers_and_animations();
        assert!(ui.get_changed_count() > changes);
        changes = ui.get_changed_count();

        ui.set_x11_display("localhost:10.0".into());
        slint::platform::update_timers_and_animations();
        assert!(ui.get_changed_count() > changes);
        changes = ui.get_changed_count();

        ui.set_x11_xauthority("/tmp/custom.Xauthority".into());
        slint::platform::update_timers_and_animations();
        assert!(ui.get_changed_count() > changes);

        ui.invoke_save_current();
        assert_eq!(ui.get_submit_count(), 1);
        assert!(ui.get_saved_x11_enabled());
        assert_eq!(ui.get_saved_x11_display().as_str(), "localhost:10.0");
        assert_eq!(
            ui.get_saved_x11_xauthority().as_str(),
            "/tmp/custom.Xauthority"
        );
    })
    .join()
    .unwrap();
}
