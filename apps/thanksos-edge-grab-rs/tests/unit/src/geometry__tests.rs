// Tests moved from src/geometry.rs (module `tests`). Compiled only in test builds.
use super::*;

fn sample_frame() -> Frame {
    Frame::with_extents(
        100,
        101,
        Rect::new(500, 300, 1000, 600),
        [2, 2, 32, 2],
        [0, 0, 0, 0],
    )
}

#[test]
fn test_zone_at_edges_corners_and_interior() {
    let f = sample_frame();
    let sz = ZoneSizes::from_scale(2.0); // frame=13, in_top=13, corner=24

    // Outside right edge (1..13 px outside)
    let (d, r) = zone_at(&f, 1500, 600, &sz).unwrap();
    assert_eq!(d, Dir::Right);
    assert_eq!(r, Rect::new(1500, 324, 13, 552));

    // 13 px outside right (last pixel) vs 14 px outside (none)
    assert!(zone_at(&f, 1512, 600, &sz).is_some());
    assert!(zone_at(&f, 1513, 600, &sz).is_none());

    // Top band: 13 px outside to 12 px inside
    assert_eq!(zone_at(&f, 1000, 287, &sz).unwrap().0, Dir::Top);
    assert_eq!(zone_at(&f, 1000, 312, &sz).unwrap().0, Dir::Top);
    // 13 px inside title bar -> None (title bar move!)
    assert!(zone_at(&f, 1000, 313, &sz).is_none());

    // Corners
    assert_eq!(zone_at(&f, 495, 295, &sz).unwrap().0, Dir::TopLeft);
    assert_eq!(zone_at(&f, 1505, 295, &sz).unwrap().0, Dir::TopRight);
    assert_eq!(zone_at(&f, 495, 905, &sz).unwrap().0, Dir::BottomLeft);
    assert_eq!(zone_at(&f, 1505, 905, &sz).unwrap().0, Dir::BottomRight);
}

#[test]
fn test_csd_visible_edge_subtracts_gtk_extents() {
    let f = Frame::with_extents(
        200,
        201,
        Rect::new(400, 200, 1020, 620),
        [0, 0, 0, 0],
        [10, 10, 10, 10],
    );
    assert!(f.csd);
    assert_eq!((f.vx, f.vy, f.vw, f.vh), (410, 210, 1000, 600));
    let sz = ZoneSizes::from_scale(2.0);
    // Inside the invisible 10 px left shadow is part of the Left resize zone
    assert_eq!(zone_at(&f, 405, 500, &sz).unwrap().0, Dir::Left);
    // Visible interior below top band is NOT in any zone
    assert!(zone_at(&f, 415, 250, &sz).is_none());
}

#[test]
fn test_multimon_struts_and_tile_area() {
    let mons = [Rect::new(0, 0, 2560, 2160), Rect::new(2560, 0, 1280, 1024)];
    let mut mon_wa = mons;
    // Bottom taskbar 92 px on MA only (x 0..2559)
    let strut = [0, 0, 0, 92, 0, 0, 0, 0, 0, 0, 0, 2559];
    apply_strut_to_monitors(&mut mon_wa, 3840, 2160, strut);
    assert_eq!(mon_wa[0], Rect::new(0, 0, 2560, 2068));
    assert_eq!(mon_wa[1], Rect::new(2560, 0, 1280, 1024));

    // MB halves & quarters
    let wa_b = pick_monitor_workarea(2800, 500, &mons, &mon_wa, Rect::new(0, 0, 3840, 2068));
    assert_eq!(wa_b, Rect::new(2560, 0, 1280, 1024));
    assert_eq!(
        tile_area_in_workarea(Rect::new(2560, 0, 640, 1024), wa_b),
        Some(TileArea::Left)
    );
    assert_eq!(
        tile_area_in_workarea(Rect::new(3200, 0, 640, 512), wa_b),
        Some(TileArea::TopRight)
    );
    assert_eq!(
        tile_area_in_workarea(Rect::new(2560, 512, 640, 512), wa_b),
        Some(TileArea::BottomLeft)
    );

    // Whole-screen half (0,0,1920,2068) is NOT a snap on MA
    let wa_a = pick_monitor_workarea(960, 1000, &mons, &mon_wa, Rect::new(0, 0, 3840, 2068));
    assert_eq!(
        tile_area_in_workarea(Rect::new(0, 0, 1920, 2068), wa_a),
        None
    );
    assert_eq!(
        tile_area_in_workarea(Rect::new(0, 0, 1280, 2068), wa_a),
        Some(TileArea::Left)
    );
}

#[test]
fn test_hostile_struts_never_overflow() {
    let mons = [Rect::new(0, 0, 2560, 2160), Rect::new(2560, 0, 1280, 1024)];
    let mut mon_wa = mons;
    // u32::MAX cast to i32 = -1, plus i32 extremes: must not panic (debug overflow checks).
    let strut = [-1, i32::MAX, i32::MIN, -1, i32::MIN, i32::MAX, -1, -1, i32::MAX, i32::MIN, 0, -1];
    apply_strut_to_monitors(&mut mon_wa, 3840, 2160, strut);
    for wa in mon_wa {
        assert!(wa.w >= 0 && wa.h >= 0, "{wa:?}");
    }
    // Empty strut changes nothing.
    let mut mon_wa = mons;
    apply_strut_to_monitors(&mut mon_wa, 3840, 2160, [0; 12]);
    assert_eq!(mon_wa, mons);
}

#[test]
fn test_pick_monitor_workarea_mismatched_lists_fall_back() {
    let mons = [Rect::new(0, 0, 100, 100), Rect::new(100, 0, 100, 100)];
    let net = Rect::new(0, 0, 200, 90);
    // Workarea list shorter than monitor list (stale cache): no index panic.
    assert_eq!(pick_monitor_workarea(150, 50, &mons, &[], net), net);
    assert_eq!(pick_monitor_workarea(150, 50, &mons[..1], &[], net), net);
}

#[test]
fn test_zone_at_tiny_and_degenerate_frames() {
    let sz = ZoneSizes::from_scale(2.0);
    for (w, h) in [(1, 1), (1, 600), (600, 1), (2, 2), (0, 0)] {
        let f = Frame::with_extents(1, 2, Rect::new(100, 100, w, h), [0; 4], [0; 4]);
        for px in 80..130 {
            for py in 80..130 {
                let _ = zone_at(&f, px, py, &sz);
            }
        }
    }
    // Oversized GTK extents fall back to the full frame instead of negative sizes.
    let f = Frame::with_extents(1, 2, Rect::new(0, 0, 50, 50), [0; 4], [0xFFFF; 4]);
    assert_eq!((f.vw, f.vh), (50, 50));
}

#[test]
fn test_tile_area_zero_workarea() {
    assert_eq!(tile_area_in_workarea(Rect::new(0, 0, 0, 0), Rect::new(0, 0, 0, 0)), Some(TileArea::Left));
    assert_eq!(tile_area_in_workarea(Rect::new(5, 5, 10, 10), Rect::new(0, 0, 0, 0)), None);
}

#[test]
fn test_vertical_resize_validation() {
    // Top edge dragged up: bottom stayed at 900, height grew from 600 to 900
    assert!(is_vertical_resize_valid(Dir::Top, 300, 600, 0, 900));
    // Title bar moved up: height unchanged
    assert!(!is_vertical_resize_valid(Dir::Top, 300, 600, 0, 600));
    // Both edges shifted by 100 px
    assert!(!is_vertical_resize_valid(Dir::Top, 300, 600, 100, 700));
    // Bottom edge dragged down: top stayed at 300
    assert!(is_vertical_resize_valid(Dir::Bottom, 300, 600, 300, 1000));
}
