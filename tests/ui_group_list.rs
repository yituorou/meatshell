//! Quick Connect folders: a collapsed folder must close up completely (#654).
//!
//! Renders the production `Welcome` list, because the bug was invisible to the
//! row model: rows were flagged hidden and yet still took their height.
//!
//! Set `MEATSHELL_GROUPS_QA_DIR` to also write the frames as PNGs.
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Rgb8Pixel};
use std::rc::Rc;

slint::slint! {
    import "../ui/fonts/MaterialIcons-Regular.ttf";
    import { Theme } from "../ui/theme.slint";
    import { Welcome, SessionInfo } from "../ui/welcome.slint";
    export { SessionInfo }

    export component GroupsFixture inherits Window {
        width: 300px; height: 560px;
        in property <[SessionInfo]> sessions;
        background: Theme.window-base;
        Welcome {
            width: 100%; height: 100%;
            compact: true;
            sessions: root.sessions;
        }
    }
}

struct Backend(Rc<MinimalSoftwareWindow>);
impl slint::platform::Platform for Backend {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

const W: u32 = 300;
const H: u32 = 560;

fn frame(window: &MinimalSoftwareWindow, name: &str) -> Vec<Rgb8Pixel> {
    let mut pixels = vec![Rgb8Pixel::default(); (W * H) as usize];
    // Twice: the first pass creates the rows, the second settles the layout.
    for _ in 0..2 {
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, W as usize);
        });
    }
    if let Ok(dir) = std::env::var("MEATSHELL_GROUPS_QA_DIR") {
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        std::fs::create_dir_all(&dir).unwrap();
        let path = std::path::Path::new(&dir).join(name);
        image::save_buffer(path, &bytes, W, H, image::ColorType::Rgb8).unwrap();
    }
    pixels
}

fn folder(path: &str, collapsed: bool, hidden: bool) -> SessionInfo {
    SessionInfo {
        group: path.into(),
        group_header: path.into(),
        label: path.rsplit('/').next().unwrap().into(),
        depth: path.matches('/').count() as i32,
        collapsed,
        hidden,
        group_can_up: true,
        group_can_down: true,
        ..Default::default()
    }
}

#[test]
fn a_collapsed_folder_leaves_no_gap_for_its_subfolders() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Backend(window.clone()))).unwrap();
    let ui = GroupsFixture::new().unwrap();
    ui.show().unwrap();
    window.set_size(slint::PhysicalSize::new(W, H));
    let show = |rows: Vec<SessionInfo>| ui.set_sessions(Rc::new(slint::VecModel::from(rows)).into());

    show(vec![folder("C", true, false), folder("D", true, false)]);
    let flat = frame(&window, "flat.png");

    // Eight subfolders under C, closed or open themselves, one holding a session.
    let mut rows = vec![folder("C", true, false)];
    for i in 0..8 {
        let mut row = folder(&format!("C/{i}"), i % 2 == 0, true);
        if i == 1 {
            row.id = "s".into();
            row.name = "web".into();
        }
        rows.push(row);
    }
    rows.push(folder("D", true, false));
    show(rows);
    let nested = frame(&window, "nested.png");
    assert!(
        flat.iter().zip(&nested).all(|(a, b)| (a.r, a.g, a.b) == (b.r, b.g, b.b)),
        "hidden subfolders must not push D down"
    );

    // Eye-check of the folder menu.
    let position = LogicalPosition::new(120., 150.);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Right,
    });
    frame(&window, "menu.png");
}
