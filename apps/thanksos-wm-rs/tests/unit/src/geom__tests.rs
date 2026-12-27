// Tests moved from src/geom.rs (module `tests`). Compiled only in test builds.
use super::*;

const E: Extents = Extents { left: 2, right: 2, top: 62, bottom: 2 };
const FULL: Rect = Rect::new(0, 0, 3840, 2160);

#[test]
fn a_held_window_stays_on_the_output_it_is_shown_on() {
    // Two 1920 px monitors side by side. A floating restore rect 500 wide at x=1650 overlaps
    // LEFT by 270 and RIGHT by 230: LEFT. Doubled by a scale change it overlaps RIGHT by 730.
    let mons = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080)];
    let before = Rect::new(1650, 100, 500, 400);
    assert_eq!(monitor_for(&mons, before), 0);
    let grown = Rect::new(1650, 100, 1000, 800);
    assert_eq!(monitor_for(&mons, grown), 1, "this is how fullscreen used to jump outputs");
    let pinned = pin_to_monitor(&mons, grown, 0, mons[0]);
    assert_eq!(monitor_for(&mons, pinned), 0);
    assert_eq!((pinned.w, pinned.h), (1000, 800), "moved, never resized");
    // Already right: untouched. Larger than the monitor: centred on it, still its output.
    assert_eq!(pin_to_monitor(&mons, before, 0, mons[0]), before);
    let huge = Rect::new(3000, 0, 2500, 1000);
    let p = pin_to_monitor(&mons, huge, 0, mons[0]);
    assert_eq!(monitor_for(&mons, p), 0);
    assert_eq!(pin_to_monitor(&mons, huge, 7, mons[0]), huge, "no such monitor");
}

fn bottom_strut(px: u32, x0: u32, x1: u32) -> Strut {
    Strut::from_cardinals(&[0, 0, 0, px, 0, 0, 0, 0, 0, 0, x0, x1], 3840, 2160).unwrap()
}

#[test]
fn gravity_round_trips_for_every_gravity() {
    for g in [
        Gravity::NORTH_WEST, Gravity::NORTH, Gravity::NORTH_EAST, Gravity::WEST, Gravity::CENTER,
        Gravity::EAST, Gravity::SOUTH_WEST, Gravity::SOUTH, Gravity::SOUTH_EAST, Gravity::STATIC,
    ] {
        let (fx, fy) = frame_origin(500, 400, g, E);
        assert_eq!(client_origin_without_frame(fx, fy, g, E), (500, 400), "{g:?}");
    }
    assert_eq!(frame_origin(500, 400, Gravity::NORTH_WEST, E), (500, 400));
    assert_eq!(frame_origin(500, 400, Gravity::STATIC, E), (498, 338));
    assert_eq!(frame_origin(500, 400, Gravity::SOUTH_EAST, E), (496, 336));
}

#[test]
fn bottom_strut_shrinks_workarea() {
    assert_eq!(workarea(FULL, &[bottom_strut(80, 0, 3839)], 3840, 2160), Rect::new(0, 0, 3840, 2080));
}

#[test]
fn struts_on_all_edges_combine_and_overlapping_ones_do_not_add_up() {
    let left = Strut::from_cardinals(&[100, 0, 0, 0], 3840, 2160).unwrap();
    let right = Strut::from_cardinals(&[0, 50, 0, 0], 3840, 2160).unwrap();
    let top = Strut::from_cardinals(&[0, 0, 30, 0], 3840, 2160).unwrap();
    let all = [left, right, top, bottom_strut(80, 0, 3839), bottom_strut(40, 0, 3839)];
    assert_eq!(workarea(FULL, &all, 3840, 2160), Rect::new(100, 30, 3690, 2050));
}

#[test]
fn partial_strut_only_affects_its_own_monitor() {
    let (a, b) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080));
    let s = [bottom_strut(40, 0, 1919)];
    // Screen height 1080 for this pair of monitors.
    assert_eq!(workarea(a, &s, 3840, 1080), Rect::new(0, 0, 1920, 1040));
    assert_eq!(workarea(b, &s, 3840, 1080), b);
}

#[test]
fn absurd_strut_is_ignored() {
    assert_eq!(workarea(FULL, &[bottom_strut(2100, 0, 3839)], 3840, 2160), FULL);
    assert_eq!(Strut::from_cardinals(&[0, 0, 0, 0], 10, 10), None);
    assert_eq!(Strut::from_cardinals(&[1, 2], 10, 10), None);
}

#[test]
fn monitor_selection_by_overlap_then_distance() {
    let m = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440)];
    assert_eq!(monitor_for(&m, Rect::new(100, 100, 400, 400)), 0);
    assert_eq!(monitor_for(&m, Rect::new(1800, 100, 400, 400)), 1);
    assert_eq!(monitor_for(&m, Rect::new(9000, 100, 400, 400)), 1);
    assert_eq!(monitor_for(&m, Rect::new(-900, 100, 400, 400)), 0);
    assert_eq!(monitor_for(&m, m[0]), 0);
}

#[test]
fn size_hints_respect_min_max_increment_and_aspect() {
    let h = SizeHints { min: (100, 50), max: (1000, 800), base: (4, 4), inc: (10, 20), ..Default::default() };
    assert_eq!(h.constrain(10, 10, false), (100, 50));
    assert_eq!(h.constrain(5000, 5000, false), (1000, 800));
    assert_eq!(h.constrain(457, 333, true), (454, 324));
    assert!(h.constrain(100, 50, true).0 >= 100);
    let a = SizeHints { aspect: Some((16.0 / 9.0, 16.0 / 9.0)), ..Default::default() };
    assert_eq!(a.constrain(1600, 400, false), (711, 400));
    assert_eq!(a.constrain(1600, 2000, false), (1600, 900));
    let fixed = SizeHints { min: (300, 200), max: (300, 200), ..Default::default() };
    assert!(!fixed.resizable());
    assert!(h.resizable());
}

#[test]
fn resizing_keeps_the_opposite_edge_fixed() {
    let start = Rect::new(100, 100, 400, 300);
    let h = SizeHints::default();
    let tl = ResizeEdges::from_net_direction(0).unwrap();
    assert_eq!(tl.apply(start, 50, -20, &h, (1, 1)), Rect::new(150, 80, 350, 320));
    let br = ResizeEdges::from_net_direction(4).unwrap();
    assert_eq!(br.apply(start, 50, -20, &h, (1, 1)), Rect::new(100, 100, 450, 280));
    // Shrinking past the minimum pins the dragged edge, not the fixed one.
    let left = ResizeEdges::from_net_direction(7).unwrap();
    assert_eq!(left.apply(start, 900, 0, &h, (200, 1)), Rect::new(300, 100, 200, 300));
    assert_eq!(ResizeEdges::from_net_direction(8), None);
}

#[test]
fn union_and_intersection() {
    let (a, b) = (Rect::new(0, 0, 10, 10), Rect::new(5, -5, 10, 10));
    assert_eq!(a.union(b), Rect::new(0, -5, 15, 15));
    assert_eq!(a.intersect(b), Some(Rect::new(5, 0, 5, 5)));
    assert_eq!(a.intersect(Rect::new(10, 0, 5, 5)), None);
}

#[test]
fn clamp_prefers_top_left_when_too_large() {
    let wa = Rect::new(0, 0, 1000, 800);
    assert_eq!(clamp_into(Rect::new(900, 700, 300, 200), wa), Rect::new(700, 600, 300, 200));
    assert_eq!(clamp_into(Rect::new(-50, -50, 3000, 2000), wa), Rect::new(0, 0, 3000, 2000));
    assert_eq!(centred(200, 100, wa), Rect::new(400, 350, 200, 100));
}

// Listed out of order on purpose: the step follows the left-to-right order, not the list.
const RIGHT: Rect = Rect::new(3840, 0, 1920, 1080);
const LEFT: Rect = Rect::new(-1920, 0, 1920, 1080);
const MIDDLE: Rect = Rect::new(0, 0, 3840, 2160);

#[test]
fn monitor_step_needs_two_monitors() {
    assert_eq!(monitor_step(&[], Rect::new(0, 0, 10, 10), 1), None);
    assert_eq!(monitor_step(&[MIDDLE], Rect::new(0, 0, 10, 10), 1), None);
    assert_eq!(monitor_step(&[MIDDLE], Rect::new(0, 0, 10, 10), -1), None);
}

#[test]
fn monitor_step_goes_left_to_right_and_wraps() {
    let ms = [RIGHT, LEFT, MIDDLE];
    let on_middle = Rect::new(100, 100, 800, 600);
    assert_eq!(monitor_step(&ms, on_middle, 1), Some((2, 0)));
    assert_eq!(monitor_step(&ms, on_middle, -1), Some((2, 1)));
    let on_right = Rect::new(4000, 100, 800, 600);
    assert_eq!(monitor_step(&ms, on_right, 1), Some((0, 1)), "wraps to the leftmost");
    assert_eq!(monitor_step(&ms, Rect::new(-1000, 0, 400, 300), -1), Some((1, 0)), "wraps to the rightmost");
    // The centre decides, not the larger overlap: mostly on the middle, centre on the right.
    let straddling = Rect::new(3000, 0, 1900, 500);
    assert_eq!(monitor_step(&ms, straddling, -1), Some((0, 2)));
    // Stacked monitors with the same x: top before bottom.
    let (top, bottom) = (Rect::new(0, 0, 1920, 1080), Rect::new(0, 1080, 1920, 1080));
    assert_eq!(monitor_step(&[bottom, top], Rect::new(10, 10, 100, 100), 1), Some((1, 0)));
}

#[test]
fn transfer_keeps_offset_and_size() {
    let (from, to) = (Rect::new(0, 0, 3840, 2100), Rect::new(3840, 0, 3840, 2100));
    let r = Rect::new(200, 150, 1200, 800);
    assert_eq!(transfer_rect(r, from, to), Rect::new(4040, 150, 1200, 800));
    assert_eq!(transfer_rect(transfer_rect(r, from, to), to, from), r, "round trip");
}

#[test]
fn transfer_clamps_and_shrinks_into_a_smaller_workarea() {
    let from = Rect::new(0, 0, 3840, 2100);
    let to = Rect::new(3840, 0, 1920, 1040);
    // Fits in size, but its offset would push it past the edge: clamped inside.
    let r = Rect::new(2000, 1200, 1000, 600);
    assert_eq!(transfer_rect(r, from, to), Rect::new(3840 + 920, 440, 1000, 600));
    // Larger than the destination: shrunk to fit and pinned to the workarea corner.
    let big = Rect::new(100, 100, 3000, 1800);
    assert_eq!(transfer_rect(big, from, to), to);
    let out = transfer_rect(Rect::new(-50, -50, 400, 300), from, to);
    assert!(out.x >= to.x && out.y >= to.y && out.right() <= to.right() && out.bottom() <= to.bottom());
}

/// A maximized (or snapped) window's frame is derived from the monitor of its floating geometry,
/// so carrying the floating geometry carries the maximized frame along to the new workarea.
#[test]
fn maximized_window_follows_its_floating_geometry() {
    let ms = [MIDDLE, RIGHT];
    let mut taskbar = [0; 12];
    (taskbar[3], taskbar[10], taskbar[11]) = (60, 0, 3839);
    let struts = [Strut(taskbar)];
    let areas: Vec<Rect> = ms.iter().map(|&m| workarea(m, &struts, 5760, 2160)).collect();
    let float = Rect::new(300, 200, 1600, 1000);
    let maximized_frame = areas[monitor_for(&ms, float)];
    assert_eq!(maximized_frame, areas[0]);
    let (from, to) = monitor_step(&ms, maximized_frame, 1).unwrap();
    assert_eq!((from, to), (0, 1));
    let moved = transfer_rect(float, areas[monitor_for(&ms, float)], areas[to]);
    assert_eq!(monitor_for(&ms, moved), 1);
    assert_eq!(areas[monitor_for(&ms, moved)], areas[1], "re-maximizes on the destination workarea");
    // And back again with the opposite key.
    let (_, back) = monitor_step(&ms, areas[1], -1).unwrap();
    assert_eq!(back, 0);
}

#[test]
fn cascade_slot_keeps_a_free_spot() {
    let area = Rect::new(0, 0, 3840, 2080);
    let r = Rect::new(500, 400, 1000, 700);
    assert_eq!(cascade_slot(r, area, 62, 32, &[]), r);
    assert_eq!(cascade_slot(r, area, 62, 32, &[(600, 400), (500, 500)]), r, "far enough on one axis");
    // Even outside the workarea: a free spot is the caller's business.
    let off = Rect::new(-50, 3000, 100, 100);
    assert_eq!(cascade_slot(off, area, 62, 32, &[]), off);
}

#[test]
fn cascade_slot_steps_down_right_past_near_misses() {
    let area = Rect::new(0, 0, 3840, 2080);
    let r = Rect::new(500, 400, 1000, 700);
    let taken = [(500, 400), (570, 455), (624, 524)];
    assert_eq!(cascade_slot(r, area, 62, 32, &taken), Rect::new(686, 586, 1000, 700));
    // Five windows wanting the same spot all end up apart.
    let mut taken = Vec::new();
    for _ in 0..5 {
        let s = cascade_slot(r, area, 62, 32, &taken);
        assert!(area.x <= s.x && s.right() <= area.right() && area.y <= s.y && s.bottom() <= area.bottom());
        taken.push((s.x, s.y));
    }
    assert_eq!(taken, [(500, 400), (562, 462), (624, 524), (686, 586), (748, 648)]);
}

#[test]
fn cascade_slot_wraps_to_the_top_and_gives_up_cleanly() {
    let area = Rect::new(0, 0, 1000, 800);
    let r = Rect::new(300, 400, 400, 400);
    // (300,400) is taken and one step would cross the bottom: next column at the top.
    assert_eq!(cascade_slot(r, area, 50, 10, &[(300, 400)]), Rect::new(50, 0, 400, 400));
    let mut taken: Vec<(i32, i32)> = Vec::new();
    for _ in 0..20 {
        let s = cascade_slot(r, area, 50, 10, &taken);
        assert!(s.x >= 0 && s.y >= 0 && s.right() <= area.right() && s.bottom() <= area.bottom());
        taken.push((s.x, s.y));
    }
    let mut uniq = taken.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), taken.len(), "no two alike: {taken:?}");
    // A frame as big as the area has nowhere else to go: it stays where it asked to be.
    let full = Rect::new(0, 0, 1000, 800);
    assert_eq!(cascade_slot(full, area, 50, 10, &[(0, 0)]), full);
}
