// Tests moved from src/placement.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_growing_tray_flyout_stays_on_screen() {
    let wa = Rect { x: 0, y: 0, width: 3840, height: 2160 };
    // Small tray flyout flush on the bottom edge grows from 256 to 1040 px (Restore).
    assert_eq!(keep_inside_workarea(1904, 1040, wa), 1120);
    // A flyout that still fits keeps its top edge.
    assert_eq!(keep_inside_workarea(560, 1040, wa), 560);
    assert_eq!(keep_inside_workarea(1904, 256, wa), 1904);
    // Taller than the work area: pinned to the top, never above it.
    assert_eq!(keep_inside_workarea(500, 2400, wa), 0);
    let top_bar = Rect { x: 0, y: 80, width: 3840, height: 2080 };
    assert_eq!(keep_inside_workarea(40, 300, top_bar), 80);
}
