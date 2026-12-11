//! Remote → remote drag routing (#611), exercised through the real panel.
//!
//! The row geometry is the risky part: rows are a fixed 24px, so the folder
//! under the cursor is `source row + floor(offset / 24px)`. Rather than trust
//! a source-level assertion for that arithmetic, the production `SftpPanel` is
//! instantiated here and its drag entry points are driven directly:
//! `begin-drag` → `folder-under` (what the row highlight shows) → `end-drag`
//! (the move). The panel raises `move-into` / `move-selected-into`; the fixture
//! records what those callbacks were handed, which is what the app forwards to
//! `SftpCommand::MoveInto`.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc};

slint::slint! {
    import { SftpPanel, SftpEntry } from "../ui/sftp_panel.slint";
    export { SftpEntry }

    export component DragFixture inherits Window {
        preferred-width: 720px; preferred-height: 520px;
        in property <[SftpEntry]> items;
        in-out property <string> moved-path;
        in-out property <string> moved-dir;
        in-out property <bool> moved-selection;
        in-out property <int> moves;
        // Row the checkbox of a synthetic click landed on (0-based), -1 = none.
        in-out property <int> clicked-row: -1;

        // Thin wrappers: a child's public functions are reachable from here,
        // not from the Rust side.
        public function grab(row: int, count: int, ax: length, ay: length) {
            panel.begin-drag("remote", row, count, "drag", ax, ay);
        }
        public function target(source: int, delta-y: length, multi: bool) -> int {
            return panel.resolve-drop(source, delta-y, multi);
        }
        public function release(ax: length, ay: length) {
            panel.end-drag(ax, ay);
        }

        panel := SftpPanel {
            x: 0px; y: 0px;
            width: 400px; height: 400px;
            // No tree beside the list: the rows start at the panel's left edge.
            show-tree: false;
            entries: root.items;
            toggle-select(row) => {
                root.clicked-row = row;
            }
            move-into(path, dir) => {
                root.moved-path = path;
                root.moved-dir = dir;
                root.moved-selection = false;
                root.moves += 1;
            }
            move-selected-into(dir) => {
                root.moved-path = "";
                root.moved-dir = dir;
                root.moved-selection = true;
                root.moves += 1;
            }
        }
    }
}

struct Backend(std::rc::Rc<MinimalSoftwareWindow>);

impl slint::platform::Platform for Backend {
    fn create_window_adapter(
        &self,
    ) -> Result<std::rc::Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn entry(name: &str, path: &str, is_dir: bool, checked: bool) -> SftpEntry {
    SftpEntry {
        name: name.into(),
        full_path: path.into(),
        is_dir,
        selected: checked,
        ..Default::default()
    }
}

fn rows(entries: Vec<SftpEntry>) -> ModelRc<SftpEntry> {
    ModelRc::from(std::rc::Rc::new(slint::VecModel::from(entries)))
}

#[test]
fn a_remote_row_dropped_on_a_folder_row_moves_there() {
    std::thread::spawn(|| {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
        let ui = DragFixture::new().unwrap();

        // src (dir, row 0), logs (dir, row 1), notes.txt (file, row 2).
        ui.set_items(rows(vec![
            entry("src", "/srv/src", true, false),
            entry("logs", "/srv/logs", true, false),
            entry("notes.txt", "/srv/notes.txt", false, false),
        ]));

        // Grab row 0 inside the list and move 30px down: rows are 24px, so the
        // cursor sits inside row 1, the folder `logs`.
        ui.invoke_grab(0, 1, 200.0, 100.0);
        assert_eq!(ui.invoke_target(0, 30.0, false), 1, "30px down is row 1");
        ui.invoke_release(200.0, 130.0);

        assert_eq!(ui.get_moves(), 1, "the release must ask for exactly one move");
        assert_eq!(ui.get_moved_path(), "/srv/src");
        assert_eq!(ui.get_moved_dir(), "/srv/logs");
        assert!(!ui.get_moved_selection());

        // A file row is not a drop target.
        ui.invoke_grab(0, 1, 200.0, 100.0);
        assert_eq!(ui.invoke_target(0, 60.0, false), -1);
        ui.invoke_release(200.0, 160.0);
        assert_eq!(ui.get_moves(), 1, "a file row must not accept the drop");

        // Dropping a folder on itself (no vertical movement) is not a move.
        ui.invoke_grab(0, 1, 200.0, 100.0);
        assert_eq!(ui.invoke_target(0, 5.0, false), -1);
        ui.invoke_release(200.0, 105.0);
        assert_eq!(ui.get_moves(), 1, "a row dropped on itself must not move");

        // Releasing outside the remote list (above its content area) cancels.
        ui.invoke_grab(0, 1, 200.0, 100.0);
        ui.invoke_release(200.0, 10.0);
        assert_eq!(ui.get_moves(), 1, "a release outside the list must not move");

        // A checked set travels together: dragging checked row 0 over the
        // unchecked folder at row 1 asks for one batch move.
        ui.set_items(rows(vec![
            entry("src", "/srv/src", true, true),
            entry("logs", "/srv/logs", true, false),
            entry("notes.txt", "/srv/notes.txt", false, true),
        ]));
        ui.invoke_grab(0, 2, 200.0, 100.0);
        assert_eq!(ui.invoke_target(0, 30.0, true), 1);
        ui.invoke_release(200.0, 130.0);
        assert_eq!(ui.get_moves(), 2, "the batch must move once");
        assert!(ui.get_moved_selection());
        assert_eq!(ui.get_moved_dir(), "/srv/logs");

        // Dropping the checked set on a checked folder would half-move it into
        // itself, so the panel refuses it (the move lands on no target).
        ui.invoke_grab(0, 20, 200.0, 100.0);
        assert_eq!(ui.invoke_target(0, 5.0, true), -1);
        ui.invoke_release(200.0, 105.0);
        assert_eq!(ui.get_moves(), 2, "a checked folder cannot absorb its own drag");

        // The same gesture through real pointer events. Row positions depend on
        // the panel's chrome, so find row 0 by clicking its checkbox first.
        window.show().unwrap();
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|_| {});
        ui.set_items(rows(vec![
            entry("src", "/srv/src", true, false),
            entry("logs", "/srv/logs", true, false),
            entry("notes.txt", "/srv/notes.txt", false, false),
        ]));
        let click = |x: f32, y: f32| {
            let position = LogicalPosition::new(x, y);
            window.dispatch_event(WindowEvent::PointerMoved { position });
            window.dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            window.dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        };
        // The checkbox sits 8px from the row's left edge, 16px wide.
        let mut row0 = None;
        for y in (30..300).step_by(2) {
            click(14.0, y as f32);
            if ui.get_clicked_row() == 0 {
                row0 = Some(y as f32);
                break;
            }
            ui.set_clicked_row(-1);
        }
        let row0 = row0.expect("no row answered a click on its checkbox");

        let before = ui.get_moves();
        let pointer = |y: f32| {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(200.0, y),
            });
        };
        // Grab row 0 across its middle and drop 30px lower: row 1.
        let y = row0 + 12.0;
        pointer(y);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(200.0, y),
            button: PointerEventButton::Left,
        });
        pointer(y + 30.0);
        window.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(200.0, y + 30.0),
            button: PointerEventButton::Left,
        });
        assert_eq!(
            ui.get_moves(),
            before + 1,
            "dragging a remote row onto the folder below it must move, through \
             the real pointer path"
        );
        assert_eq!(ui.get_moved_path(), "/srv/src");
        assert_eq!(ui.get_moved_dir(), "/srv/logs");
    })
    .join()
    .unwrap();
}
