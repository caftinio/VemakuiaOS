// Tests moved from src/drag_ghost.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_compute_ghost_pos_offsets_and_flips_near_edges() {
    // Normal interior position at 200% scale: offset = 28px bottom-right
    assert_eq!(compute_ghost_pos(500, 400, 140, 140, 3840, 2160, 2.0), (528, 428));
    // Near bottom taskbar: flips cleanly above pointer instead of colliding with taskbar
    let (gx, gy) = compute_ghost_pos(1200, 2130, 140, 180, 3840, 2160, 2.0);
    assert_eq!(gx, 1228);
    assert_eq!(gy, 2130 - 28 - 180);
    // Near right edge: flips left of pointer
    let (rx, ry) = compute_ghost_pos(3800, 500, 160, 140, 3840, 2160, 2.0);
    assert_eq!(rx, 3800 - 28 - 160);
    assert_eq!(ry, 528);
}

#[test]
fn test_ghost_badge_labels() {
    let _g = crate::LocaleTestGuard::set("en");
    assert_eq!(GhostBadge::None.label(), None);
    assert_eq!(GhostBadge::OpenInApp.label(), Some("Open in app"));
    assert_eq!(GhostBadge::Copy.label(), Some("Copy"));
    assert_eq!(GhostBadge::Move.label(), Some("Move"));
    assert_eq!(GhostBadge::Trash.label(), Some("Move to Recycle Bin"));
}
