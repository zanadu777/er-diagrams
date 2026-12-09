use super::*;

#[test]
fn restored_window_fits_work_area_without_becoming_tiny() {
    let work = Rect::from_min_max(Pos2::new(-1280.0, 40.0), Pos2::new(0.0, 984.0));
    for (position, size) in [
        (Pos2::new(3000.0, 1000.0), Vec2::new(2400.0, 1600.0)),
        (Pos2::new(-3000.0, -500.0), Vec2::new(40.0, 30.0)),
        (Pos2::new(-1200.0, 100.0), Vec2::new(900.0, 600.0)),
    ] {
        let safe = safe_bounds(Rect::from_min_size(position, size), work, 1.0);
        assert!(work.contains_rect(safe));
        assert!(safe.width() >= 800.0 && safe.height() >= 500.0);
    }
    let current = Rect::from_min_size(Pos2::new(-1200.0, 100.0), Vec2::new(900.0, 600.0));
    assert_eq!(safe_bounds(current, work, 1.0), current);
}

#[test]
fn high_dpi_and_small_displays_override_minimum_to_stay_onscreen() {
    let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 440.0));
    let tiny = Rect::from_min_size(Pos2::new(100.0, 200.0), Vec2::splat(10.0));
    assert_eq!(safe_bounds(tiny, work, 2.0), work);
    let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1040.0));
    let safe = safe_bounds(tiny, work, 1.5);
    assert_eq!(safe.size(), Vec2::new(1200.0, 750.0));
    assert!(work.contains_rect(safe));
}
