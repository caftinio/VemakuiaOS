// Tests moved from src/placement.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_layout_mode_auto_full_and_compact() {
    // 4K @ 200% minus 40px bottom taskbar = 1920x1040 -> Full
    assert_eq!(choose_layout_mode("auto", [0, 0, 1920, 1040]), LayoutMode::Full);
    // 1200x760 -> Compact
    assert_eq!(choose_layout_mode("auto", [0, 0, 1200, 760]), LayoutMode::Compact);
    assert_eq!(choose_layout_mode("compact", [0, 0, 1920, 1040]), LayoutMode::Compact);
    assert_eq!(choose_layout_mode("full", [0, 0, 1024, 600]), LayoutMode::Full);
}

#[test]
fn test_place_bottom_taskbar_4k_200pct() {
    let bar = TaskbarGeom {
        edge: BarEdge::Bottom,
        scale: 2.0,
        rect: [0.0, 2080.0, 3840.0, 80.0],
        monitor: Some([0.0, 0.0, 3840.0, 2160.0]),
        anchor: [96.0, 2080.0, 96.0, 80.0],
    };
    let (x, y, edge) = place_physical(Some(&bar), 1580, 1292, 3840, 2160);
    assert_eq!(edge, Some(BarEdge::Bottom));
    assert_eq!(x, 96);
    assert_eq!(y, 2080 - 1292);

    // Modern floating gap (10 lpx @ 200% = 20 phys px above bottom taskbar)
    let (mx, my, medge) = place_physical_with_gap(Some(&bar), 1580, 1292, 3840, 2160, 20);
    assert_eq!(medge, Some(BarEdge::Bottom));
    assert_eq!(mx, 96);
    assert_eq!(my, 2080 - 1292 - 20);
}
