// Tests moved from src/snap.rs (module `tests`). Compiled only in test builds.
use super::*;

const WA: Rect = Rect::new(0, 0, 3840, 2080);

#[test]
fn halves_and_quarters_tile_the_workarea_exactly() {
    assert_eq!(Zone::Left.rect(WA), Rect::new(0, 0, 1920, 2080));
    assert_eq!(Zone::Right.rect(WA), Rect::new(1920, 0, 1920, 2080));
    assert_eq!(Zone::TopLeft.rect(WA), Rect::new(0, 0, 1920, 1040));
    assert_eq!(Zone::BottomRight.rect(WA), Rect::new(1920, 1040, 1920, 1040));
    // Odd sizes on an offset monitor: no gap, no overlap, nothing outside.
    let odd = Rect::new(101, 33, 1367, 767);
    let area = |r: Rect| i64::from(r.w) * i64::from(r.h);
    for set in [
        &[Zone::Left, Zone::Right][..],
        &[Zone::TopLeft, Zone::TopRight, Zone::BottomLeft, Zone::BottomRight][..],
    ] {
        assert_eq!(set.iter().map(|z| area(z.rect(odd))).sum::<i64>(), area(odd));
        for (i, a) in set.iter().enumerate() {
            assert_eq!(a.rect(odd).overlap(odd), area(a.rect(odd)), "inside");
            assert!(set[i + 1..].iter().all(|b| a.rect(odd).overlap(b.rect(odd)) == 0), "disjoint");
        }
    }
}

#[test]
fn large_minimum_sizes_keep_the_screen_edge() {
    let e = Extents { left: 2, right: 2, top: 62, bottom: 2 };
    let big = SizeHints { min: (2496, 1436), ..Default::default() };
    assert_eq!(Zone::Right.fit(WA, &big, e), Rect::new(1340, 0, 2500, 2080));
    assert_eq!(Zone::BottomLeft.fit(WA, &big, e), Rect::new(0, 580, 2500, 1500));
    assert_eq!(Zone::TopLeft.fit(WA, &SizeHints::default(), e), Zone::TopLeft.rect(WA));
    let huge = SizeHints { min: (9000, 9000), ..Default::default() };
    assert_eq!(Zone::Left.fit(WA, &huge, e), WA);
}

#[test]
fn snap_keys_follow_the_state_machine() {
    use Dir::*;
    let z = |zone, shift| Step::Zone { zone, shift };
    let at = |zone| Place::Zone(zone);
    assert_eq!(step(Place::Floating, Left), z(Zone::Left, 0));
    assert_eq!(step(Place::Maximized, Right), z(Zone::Right, 0));
    assert_eq!(step(Place::Floating, Up), Step::Maximize);
    assert_eq!(step(Place::Floating, Down), Step::Minimize);
    assert_eq!(step(Place::Maximized, Up), Step::Nothing);
    assert_eq!(step(Place::Maximized, Down), Step::Restore);
    assert_eq!(step(at(Zone::Left), Right), Step::Restore);
    assert_eq!(step(at(Zone::Left), Left), z(Zone::Right, -1));
    assert_eq!(step(at(Zone::Right), Right), z(Zone::Left, 1));
    assert_eq!(step(at(Zone::TopRight), Left), z(Zone::TopLeft, 0));
    assert_eq!(step(at(Zone::Left), Up), z(Zone::TopLeft, 0));
    assert_eq!(step(at(Zone::TopLeft), Up), Step::Maximize);
    assert_eq!(step(at(Zone::TopLeft), Down), z(Zone::Left, 0));
    assert_eq!(step(at(Zone::Right), Down), z(Zone::BottomRight, 0));
    assert_eq!(step(at(Zone::BottomRight), Up), z(Zone::Right, 0));
    assert_eq!(step(at(Zone::BottomRight), Down), Step::Minimize);
}

#[test]
fn drag_zones_at_edges_and_corners() {
    let m = Rect::new(1920, 0, 1920, 1080);
    let at = |x, y| zone_at(x, y, m, 1.0);
    let zone = |z| Some(Target::Zone(z));
    assert_eq!(at(1920, 500), zone(Zone::Left));
    assert_eq!(at(3839, 500), zone(Zone::Right));
    assert_eq!(at(2800, 0), Some(Target::Maximize));
    assert_eq!(at(2800, 1079), None, "the bottom edge alone does nothing");
    assert_eq!(at(1920, 0), zone(Zone::TopLeft));
    assert_eq!(at(1950, 0), zone(Zone::TopLeft));
    assert_eq!(at(3839, 30), zone(Zone::TopRight));
    assert_eq!(at(1920, 1060), zone(Zone::BottomLeft));
    assert_eq!(at(3820, 1079), zone(Zone::BottomRight));
    assert_eq!(at(1924, 500), None);
    assert_eq!(at(1923, 500), zone(Zone::Left));
    assert_eq!(at(100, 500), None, "another monitor");
}

#[test]
fn unsnapping_centres_the_window_under_the_pointer() {
    let (x, y) = unsnap_origin(500, 0, 804);
    assert_eq!((x, y), (98, 0));
    assert_eq!(500 - x, 402);
}

/// Window x for each raw x of one drag; 800 x 600 at y 300.
fn drag_x(areas: &[Rect], reach: i32, raw: impl IntoIterator<Item = i32>) -> Vec<i32> {
    let mut m = Magnet::default();
    raw.into_iter().map(|x| m.pull(Rect::new(x, 300, 800, 600), areas, reach)).collect()
}

const HD: Rect = Rect::new(0, 0, 1920, 1040);

#[test]
fn the_left_edge_glues_and_lets_go_off_screen() {
    assert_eq!(drag_x(&[HD], 12, [40, 13, 12, 5, 0, -5, -12]), [40, 13, 0, 0, 0, 0, 0]);
    // Further out it catches up, then follows the pointer exactly, and comes back the same way.
    assert_eq!(drag_x(&[HD], 12, [0, -12, -13, -18, -23, -24, -25, -700]), [0, 0, -2, -12, -22, -24, -25, -700]);
    assert_eq!(drag_x(&[HD], 12, [-700, -25, -13, -12, 0]), [-700, -25, -13, 0, 0]);
    // Back into the screen as well.
    assert_eq!(drag_x(&[HD], 12, [0, 12, 13, 24, 300]), [0, 0, 2, 24, 300]);
}

#[test]
fn the_right_edge_glues_and_lets_go_off_screen() {
    let flush = 1920 - 800;
    let of = |d: &[i32]| -> Vec<i32> {
        drag_x(&[HD], 12, d.iter().map(|d| flush + d)).iter().map(|x| x - flush).collect()
    };
    assert_eq!(of(&[-40, -13, -12, 0, 7, 12]), [-40, -13, 0, 0, 0, 0]);
    assert_eq!(of(&[0, 13, 18, 24, 25, 700]), [0, 2, 12, 24, 25, 700]);
    assert_eq!(of(&[700, 13, 12]), [700, 13, 0]);
}

#[test]
fn letting_go_never_jumps() {
    for reach in [1, 12, 24, 100] {
        for out in [-1, 1] {
            let xs = drag_x(&[HD], reach, (0..=3 * reach).map(|d| d * out));
            assert!(xs.windows(2).all(|p| (0..=2).contains(&((p[1] - p[0]) * out))), "{reach}: {xs:?}");
            assert_eq!(xs.last(), Some(&(3 * reach * out)));
        }
    }
}

#[test]
fn a_window_parked_beyond_the_reach_is_not_pulled() {
    // Only a window that was caught in this drag is eased out; others stay where they are.
    for x in [-30, -13, 13, 30] {
        assert_eq!(drag_x(&[HD], 12, [x, x, x]), [x, x, x]);
    }
}

#[test]
fn a_fast_drag_is_never_trapped() {
    assert_eq!(drag_x(&[HD], 12, [200, 40, -40, -200]), [200, 40, -40, -200]);
    assert_eq!(drag_x(&[HD], 12, [200, 5, -100]), [200, 0, -100]);
}

#[test]
fn top_and_bottom_never_matter() {
    let inset = Rect::new(0, 40, 1920, 1000);
    for y in [-5, 0, 35, 40, 45, 435, 440, 445, 900] {
        let mut m = Magnet::default();
        assert_eq!(m.pull(Rect::new(500, y, 800, 600), &[inset], 12), 500, "y {y}");
        assert_eq!(m.pull(Rect::new(7, y, 800, 600), &[inset], 12), 0, "y {y}");
    }
}

#[test]
fn a_reach_of_zero_is_off_and_lets_go_at_once() {
    let all = [-12, -1, 0, 1, 12, 1119, 1120, 1121];
    assert_eq!(drag_x(&[HD], 0, all), all);
    let mut m = Magnet::default();
    let at = |x| Rect::new(x, 300, 800, 600);
    assert_eq!(m.pull(at(5), &[HD], 12), 0);
    assert_eq!(m.pull(at(13), &[HD], 0), 13);
    assert_eq!(m, Magnet::default());
}

#[test]
fn the_workarea_counts_not_the_monitor() {
    let beside_dock = Rect::new(80, 0, 1760, 1080);
    assert_eq!(drag_x(&[beside_dock], 12, [5, 75, 300, 1045]), [5, 80, 300, 1040]);
}

#[test]
fn a_shared_monitor_edge_holds_either_side_and_lets_cross() {
    let two = [HD, Rect::new(1920, 0, 1920, 1080)];
    // Right side against the end of the left monitor, then over, then left side against the right one.
    assert_eq!(drag_x(&two, 12, [1110, 1120, 1132, 1133, 1144, 1500]), [1120, 1120, 1120, 1122, 1144, 1500]);
    assert_eq!(drag_x(&two, 12, [1500, 1907, 1908, 1932, 1944, 2500]), [1500, 1907, 1920, 1920, 1944, 2500]);
    // And back again.
    assert_eq!(drag_x(&two, 12, [1925, 1908, 1907, 1896, 1500]), [1920, 1920, 1918, 1896, 1500]);
    // The far ends of both are borders too.
    assert_eq!(drag_x(&two, 12, [5, 3045]), [0, 3040]);
}

#[test]
fn monitors_above_or_below_do_not_pull() {
    let stacked = [HD, Rect::new(300, 1080, 1280, 1024)];
    assert_eq!(drag_x(&stacked, 12, [305]), [305]);
    let mut m = Magnet::default();
    assert_eq!(m.pull(Rect::new(305, 1200, 800, 600), &stacked, 12), 300);
    // Moving up off that monitor ends its hold.
    assert_eq!(m.pull(Rect::new(315, 300, 800, 600), &stacked, 12), 315);
}

#[test]
fn the_nearer_border_wins_for_a_window_as_wide_as_the_screen() {
    let mut m = Magnet::default();
    let mut at = |x| m.pull(Rect::new(x, 0, 1910, 600), &[HD], 12);
    assert_eq!([at(-3), at(4), at(6), at(13)], [0, 0, 10, 10]);
}

#[test]
fn zone_codes_round_trip() {
    for z in Zone::ALL {
        assert_eq!(Zone::from_code(z.code()), Some(z));
    }
    assert_eq!(Zone::from_code(0), None);
    assert_eq!(Zone::from_code(7), None);
}

#[test]
fn stretch_at_triggers_only_for_pure_vertical_edges_at_workarea_borders() {
    let wa = Rect::new(0, 0, 3840, 2064);
    let top = ResizeEdges::new(false, false, true, false);
    let bottom = ResizeEdges::new(false, false, false, true);
    // 200% scale -> 8 px reach at top (0..8) and bottom (2056..).
    assert_eq!(stretch_at(top, 0, wa, 2.0), Some(Target::VerticalStretch));
    assert_eq!(stretch_at(top, 7, wa, 2.0), Some(Target::VerticalStretch));
    assert_eq!(stretch_at(top, 8, wa, 2.0), None);
    assert_eq!(stretch_at(top, 2064, wa, 2.0), None, "top edge at bottom never stretches");
    assert_eq!(stretch_at(bottom, 2056, wa, 2.0), Some(Target::VerticalStretch));
    assert_eq!(stretch_at(bottom, 2159, wa, 2.0), Some(Target::VerticalStretch), "over bottom taskbar");
    assert_eq!(stretch_at(bottom, 2055, wa, 2.0), None);
    assert_eq!(stretch_at(bottom, 0, wa, 2.0), None, "bottom edge at top never stretches");
    // Corners and horizontal edges never trigger vertical stretch.
    for e in [
        ResizeEdges::new(true, false, true, false),
        ResizeEdges::new(false, true, true, false),
        ResizeEdges::new(true, false, false, true),
        ResizeEdges::new(false, true, false, true),
        ResizeEdges::new(true, false, false, false),
        ResizeEdges::new(false, true, false, false),
    ] {
        assert_eq!(stretch_at(e, 0, wa, 2.0), None, "{e:?} at top");
        assert_eq!(stretch_at(e, 2064, wa, 2.0), None, "{e:?} at bottom");
    }
    // Top panel workarea offset is respected too.
    let top_panel = Rect::new(0, 80, 3840, 2080);
    assert_eq!(stretch_at(top, 87, top_panel, 2.0), Some(Target::VerticalStretch));
    assert_eq!(stretch_at(top, 88, top_panel, 2.0), None);
}
