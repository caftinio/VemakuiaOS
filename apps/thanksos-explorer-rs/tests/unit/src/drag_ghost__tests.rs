// Tests moved from src/drag_ghost.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn ghost_origin_follows_pointer_with_offset() {
    assert_eq!(ghost_origin(100, 200, 120, 36, 1920, 1080), (114, 214));
}

#[test]
fn ghost_origin_stays_fully_on_screen() {
    // Bottom-right corner: card flips left & above pointer, stays fully on screen,
    // and NEVER places the pointer inside the ghost rect!
    let (x, y) = ghost_origin(1919, 1079, 120, 36, 1920, 1080);
    assert_eq!((x, y), (1919 - GHOST_OFFSET - 120, 1079 - GHOST_OFFSET - 36));
    assert!(x >= 0 && y >= 0 && x + 120 <= 1920 && y + 36 <= 1080);
    let ptr_inside = 1919 >= x && 1919 < x + 120 && 1079 >= y && 1079 < y + 36;
    assert!(!ptr_inside, "pointer must never be occluded by ghost card at corner");

    // Near right edge only: flips horizontally left while staying below cursor.
    let (rx, ry) = ghost_origin(1880, 400, 120, 36, 1920, 1080);
    assert_eq!((rx, ry), (1880 - GHOST_OFFSET - 120, 400 + GHOST_OFFSET));
    assert!(1880 < rx || 1880 >= rx + 120);

    // Near bottom edge only: flips vertically above while staying right of cursor.
    let (bx, by) = ghost_origin(500, 1060, 120, 36, 1920, 1080);
    assert_eq!((bx, by), (500 + GHOST_OFFSET, 1060 - GHOST_OFFSET - 36));
    assert!(1060 < by || 1060 >= by + 36);

    // Off-screen negative pointer (multi-head edge) clamps to 0.
    assert_eq!(ghost_origin(-500, -500, 120, 36, 1920, 1080), (0, 0));
    // Card bigger than the screen never yields a negative origin.
    assert_eq!(ghost_origin(10, 10, 4000, 4000, 1920, 1080), (0, 0));
}

#[test]
fn hidden_ghost_reports_no_window() {
    let g = FileDragGhost::new();
    assert!(g.window().is_none());
    assert_eq!((g.w, g.h, g.pos), (0, 0, None));
}

fn sw(id: Window, shown: bool, x: i32, y: i32, w: i32, h: i32) -> StackedWindow {
    StackedWindow { id, shown, x, y, w, h }
}

#[test]
fn topmost_at_picks_highest_shown_window() {
    let stack = [
        sw(3, false, 0, 0, 500, 500), // unmapped / input-only: skipped
        sw(2, true, 100, 100, 200, 200),
        sw(1, true, 0, 0, 1000, 1000),
    ];
    assert_eq!(topmost_at(&stack, 150, 150), Some(2));
    assert_eq!(topmost_at(&stack, 50, 50), Some(1));
    // Right/bottom edges are exclusive.
    assert_eq!(topmost_at(&stack, 300, 150), Some(1));
    assert_eq!(topmost_at(&stack, 1000, 10), None);
}
