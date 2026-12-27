// Tests moved from src/placement.rs (module `tests`). Compiled only in test builds.
use super::*;

const MON_4K: ScreenRect = ScreenRect::new(0, 0, 3840, 2160);
const WA_4K: ScreenRect = ScreenRect::new(0, 0, 3840, 2100);

#[test]
fn parent_handles_parse_only_live_looking_x11_ids() {
    assert_eq!(parse_parent_xid("x11:3a00004"), Some(0x3a00004));
    assert_eq!(parse_parent_xid(" x11:0x1c00007 "), Some(0x1c00007));
    assert_eq!(parse_parent_xid("x11:0"), None);
    assert_eq!(parse_parent_xid("x11:"), None);
    assert_eq!(parse_parent_xid("x11:zz"), None);
    assert_eq!(parse_parent_xid("x11:123456789"), None);
    assert_eq!(parse_parent_xid("wayland:abc"), None);
    assert_eq!(parse_parent_xid(""), None);
}

#[test]
fn dialog_is_centred_over_a_live_parent() {
    let parent = ScreenRect::new(100, 100, 2000, 1400);
    let (x, y, w, h) = place_dialog(1920, 1120, 800, 500, Some((3000, 1500)), Some(parent), &[MON_4K], WA_4K);
    assert_eq!((w, h), (1920, 1120));
    assert_eq!((x + w as i32 / 2, y + h as i32 / 2), (1100, 800));
}

#[test]
fn stale_saved_position_on_a_removed_monitor_is_ignored() {
    // Saved on a right-hand monitor that is gone now
    let (x, y, w, h) = place_dialog(1920, 1120, 800, 500, Some((5000, 300)), None, &[MON_4K], WA_4K);
    assert!(x >= 0 && y >= 0);
    assert!(x + w as i32 <= 3840 && y + h as i32 <= 2100);
    assert_eq!(x, (3840 - 1920) / 2);
}

#[test]
fn saved_position_in_the_gap_of_an_l_shaped_layout_moves_onto_a_monitor() {
    // Two monitors of different heights: the workarea bounding box has a dead corner.
    let left = ScreenRect::new(0, 0, 3840, 2160);
    let right = ScreenRect::new(3840, 0, 1920, 1080);
    let wa = ScreenRect::new(0, 0, 5760, 2160);
    let (x, y, w, h) = place_dialog(960, 560, 400, 300, Some((4300, 1500)), None, &[left, right], wa);
    let r = ScreenRect::new(x, y, w as i32, h as i32);
    assert!(left.intersect(&r) == Some(r) || right.intersect(&r) == Some(r), "{r:?} not on a monitor");
}

#[test]
fn size_is_never_zero_and_never_larger_than_the_monitor() {
    let (_, _, w, h) = place_dialog(0, 0, 0, 0, None, None, &[MON_4K], WA_4K);
    assert!(w >= 1 && h >= 1);
    // A 200% size saved on a 4K screen, reopened on a 1366x768 screen at 100%
    let small = ScreenRect::new(0, 0, 1366, 768);
    let (x, y, w, h) = place_dialog(1920, 1120, 800, 500, Some((900, 500)), None, &[small], ScreenRect::new(0, 0, 1366, 728));
    assert!(w <= 1366 && h <= 728);
    assert!(x >= 0 && y >= 0 && x + w as i32 <= 1366 && y + h as i32 <= 728);
}

#[test]
fn missing_monitor_and_workarea_data_still_gives_a_visible_window() {
    let (x, y, w, h) = place_dialog(960, 560, 400, 300, None, None, &[], ScreenRect::new(0, 0, 0, 0));
    assert!(w >= 1 && h >= 1 && x >= 0 && y >= 0);
}

#[test]
fn parent_on_second_monitor_puts_the_dialog_there() {
    let left = ScreenRect::new(0, 0, 1920, 1080);
    let right = ScreenRect::new(1920, 0, 1920, 1080);
    let parent = ScreenRect::new(2000, 100, 1600, 900);
    let (x, _, w, _) = place_dialog(960, 560, 400, 300, Some((10, 10)), Some(parent), &[left, right], ScreenRect::new(0, 0, 3840, 1040));
    assert!(x >= 1920 && x + w as i32 <= 3840);
}
