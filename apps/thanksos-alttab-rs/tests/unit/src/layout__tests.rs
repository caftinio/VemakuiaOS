// Tests moved from src/layout.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_layout_matches_panel_py_geometry() {
    // 4 windows matching the Python reference capture on 3840x2160 @ 200% (1920x1080 logical):
    // (1320,820), (1600,960), (1440,900), (1200,800)
    let sizes = vec![(1320, 820), (1600, 960), (1440, 900), (1200, 800)];
    let lay = compute_layout(&sizes, 1920, 1080, 180);
    assert_eq!(lay.thumb_h, 180);
    assert_eq!(lay.tiles.len(), 4);
    // Python reported panel: [636, 806, 2568, 548] at 200% => logical 1284 x 274!
    assert_eq!(lay.panel_w, 1284);
    assert_eq!(lay.panel_h, 274);
    // Exact close_rect matches panel.py: x + w - 28 - 2, y + 2
    let t0 = &lay.tiles[0];
    assert_eq!(t0.close_rect(), (t0.x + t0.w - 30, t0.y + 2, 28, 28));
    // QA regression: a hovered card's title must end before its close button.
    assert_eq!(t0.title_right(false), t0.x + t0.w - PAD);
    assert_eq!(t0.title_right(true), t0.close_rect().0 - TITLE_CLOSE_GAP);
    assert!(t0.title_right(true) < t0.close_rect().0);
}

#[test]
fn test_layout_wrapping_and_vertical_step() {
    let sizes = vec![(1920, 1080); 5];
    let lay = compute_layout(&sizes, 1920, 1080, 180);
    assert_eq!(lay.thumb_h, 180);
    assert_eq!(lay.tiles[0].row, 0);
    assert_eq!(lay.tiles[4].row, 1);
    assert_eq!(step_vertical_wrap(&lay.tiles, 1, 1), 4);
    assert_eq!(step_vertical_wrap(&lay.tiles, 4, -1), 1);
    // Wrap around from row 0 going Up lands on row 1
    assert_eq!(step_vertical_wrap(&lay.tiles, 1, -1), 4);
    // No-wrap from row 0 going Up returns None (moves focus to Task View strip)
    assert_eq!(step_vertical_nowrap(&lay.tiles, 1, -1), None);
    assert_eq!(step_vertical_nowrap(&lay.tiles, 1, 1), Some(4));
}

#[test]
fn test_taskview_layout_two_desktops() {
    let sizes = vec![(1320, 820), (1600, 960), (1440, 900), (1200, 800)];
    let tv = compute_taskview_layout(&sizes, 1920, 1080, 3840, 2160, 2, 72);
    assert_eq!(tv.desk_tiles.len(), 2);
    assert_eq!(tv.tiles.len(), 4);
    assert!(tv.strip_h > TV_TOP + TV_NEW_H + TV_TOP);
    assert!(tv.tiles[0].y >= tv.strip_h);
}

#[test]
fn test_snap_assist_free_area() {
    let wa = (0, 0, 3840, 2080);
    assert_eq!(snap_free_area("left", wa, &[]), Some((1920, 0, 1920, 2080)));
    assert_eq!(
        snap_free_area("left", wa, &[(1920, 0, 1920, 2080)]),
        None
    );
    assert_eq!(
        snap_free_area("topleft", wa, &[(1920, 0, 1920, 2080)]),
        Some((0, 1040, 1920, 1040))
    );
}
