use super::{compute_clamped_window_size, maximized_geometry_needs_repair};

#[test]
fn repairs_large_maximized_geometry_mismatch() {
    assert!(maximized_geometry_needs_repair(604, 1384, 1080, 1501));
    assert!(maximized_geometry_needs_repair(1920, 1000, 3840, 2160));
}

#[test]
fn accepts_taskbar_sized_maximized_work_area() {
    assert!(!maximized_geometry_needs_repair(1920, 1040, 1920, 1080));
    assert!(!maximized_geometry_needs_repair(2560, 1400, 2560, 1440));
}

#[test]
fn clamps_saved_window_size_to_hidpi_monitor_bounds() {
    // 2560x1440 at 1.5x fractional scaling → ~1706.67x960 logical px
    let mon = Some((2560.0 / 1.5, 1440.0 / 1.5));
    assert_eq!(
        compute_clamped_window_size(1180.0, 760.0, mon),
        (1180.0, 760.0)
    );
    let (cw, ch) = compute_clamped_window_size(1900.0, 1050.0, mon);
    assert!((cw - (2560.0 / 1.5 - 16.0)).abs() < 0.01);
    assert!((ch - (960.0 - 16.0)).abs() < 0.01);
    assert_eq!(
        compute_clamped_window_size(400.0, 240.0, mon),
        (720.0, 420.0)
    );
}

#[test]
fn clamps_saved_window_size_when_wayland_monitor_not_yet_known() {
    assert_eq!(
        compute_clamped_window_size(1200.0, 800.0, None),
        (1200.0, 800.0)
    );
    assert_eq!(
        compute_clamped_window_size(320.0, 200.0, None),
        (720.0, 420.0)
    );
}
