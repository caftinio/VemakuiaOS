// Tests moved from src/organize.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::io::Read;
use std::os::unix::net::UnixListener;

const WA: Rect = Rect::new(0, 0, 3840, 2080);

#[test]
fn every_layout_tiles_the_workarea_with_zero_gap_and_zero_overlap() {
    for &layout in &[
        LayoutId::Split50,
        LayoutId::Focus67,
        LayoutId::Focus33,
        LayoutId::ThreeCol,
        LayoutId::PriorityCenter,
        LayoutId::MainTwoStack,
        LayoutId::Quad2x2,
        LayoutId::Grid2x3,
        LayoutId::TopBottom,
    ] {
        let rects: Vec<Rect> = layout.slots().iter().map(|t| t.to_rect(WA, 0)).collect();
        let total_area: i64 = rects.iter().map(|r| i64::from(r.w) * i64::from(r.h)).sum();
        assert_eq!(total_area, i64::from(WA.w) * i64::from(WA.h), "layout {layout:?}");
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let overlap_x = a.right().min(b.right()) - a.x.max(b.x);
                let overlap_y = a.bottom().min(b.bottom()) - a.y.max(b.y);
                assert!(overlap_x <= 0 || overlap_y <= 0, "overlap in {layout:?}: {a:?} vs {b:?}");
            }
        }
    }
}

#[test]
fn uniform_snap_gap_insets_outer_and_splits_interior_edges() {
    let gap = 16;
    let l = LayoutId::Split50.slots()[0].to_rect(WA, gap);
    let r = LayoutId::Split50.slots()[1].to_rect(WA, gap);
    assert_eq!(l.x, WA.x + gap);
    assert_eq!(r.x - l.right(), gap);
    assert_eq!(WA.right() - r.right(), gap);
    assert_eq!(l.y, WA.y + gap);
    assert_eq!(WA.bottom() - l.bottom(), gap);
}

#[test]
fn multi_zone_union_spans_adjacent_columns() {
    let s = LayoutId::ThreeCol.slots();
    let merged = s[0].union(s[1]);
    assert_eq!(merged, TileRect::new(0, 0, 6667, 10000));
    let r = merged.to_rect(WA, 0);
    assert_eq!(r.x, 0);
    assert_eq!(r.right(), s[2].to_rect(WA, 0).x);
}

#[test]
fn next_free_slot_covers_halves_quarters_and_multi_column_chaining() {
    let left = TilePlacement::from_zone(Zone::Left);
    let (ft, fr, _, _) = next_free_slot(left, WA, 0, &[]).expect("right half free");
    assert_eq!(ft, TileRect::from_zone(Zone::Right));
    assert_eq!(fr, Rect::new(1920, 0, 1920, 2080));

    // If right half is already taken, nothing offered.
    assert!(next_free_slot(left, WA, 0, &[Rect::new(1920, 0, 1920, 2080)]).is_none());

    // Quarter top-left offers full right half if free, else bottom-left.
    let tl = TilePlacement::from_zone(Zone::TopLeft);
    let (ft, _, _, _) = next_free_slot(tl, WA, 0, &[]).unwrap();
    assert_eq!(ft, TileRect::from_zone(Zone::Right));
    let (ft, _, _, _) = next_free_slot(tl, WA, 0, &[Rect::new(1920, 0, 1920, 2080)]).unwrap();
    assert_eq!(ft, TileRect::from_zone(Zone::BottomLeft));

    // 3-Column chaining: slot 0 -> slot 1 -> slot 2 -> done.
    let c0 = TilePlacement::from_layout(LayoutId::ThreeCol, 0).unwrap();
    let (ft1, fr1, _, s1) = next_free_slot(c0, WA, 0, &[]).unwrap();
    assert_eq!(s1, Some(1));
    assert_eq!(ft1, LayoutId::ThreeCol.slots()[1]);
    let c1 = TilePlacement::from_layout(LayoutId::ThreeCol, 1).unwrap();
    let occupied = [c0.tile.to_rect(WA, 0), fr1];
    let (ft2, _, _, s2) = next_free_slot(c1, WA, 0, &occupied).unwrap();
    assert_eq!(s2, Some(2));
    assert_eq!(ft2, LayoutId::ThreeCol.slots()[2]);
}

#[test]
fn glued_seam_resize_moves_shared_border_and_clamps_both_min_sizes() {
    let left = Rect::new(0, 0, 1920, 2080);
    let right = Rect::new(1920, 0, 1920, 2080);
    let edges = ResizeEdges::new(false, true, false, false);
    let cands = [
        SeamCandidate { win: 1, outer: left, min_outer: (400, 300), snapped: true },
        SeamCandidate { win: 2, outer: right, min_outer: (500, 300), snapped: true },
    ];
    let partners = find_glued_partners(1, left, true, edges, &cands, 0);
    assert_eq!(partners.len(), 1);
    assert_eq!(partners[0].win, 2);
    assert!(partners[0].edges.left);

    // Drag seam +300px right: left grows to 2220, right shrinks to 1620, zero gap.
    let (p_rect, moved) = solve_glued_resize(left, (400, 300), edges, 300, 0, &partners, WA);
    assert_eq!(p_rect, Rect::new(0, 0, 2220, 2080));
    assert_eq!(moved, vec![(2, Rect::new(2220, 0, 1620, 2080))]);

    // Drag seam +2000px right: clamped by partner's 500px minimum width!
    let (p_rect, moved) = solve_glued_resize(left, (400, 300), edges, 2000, 0, &partners, WA);
    assert_eq!(p_rect.w, 3340);
    assert_eq!(moved[0].1.x, 3340);
    assert_eq!(moved[0].1.w, 500);
}

#[test]
fn glued_seam_resize_handles_one_left_against_two_stacked_right_windows() {
    let left = Rect::new(0, 0, 1920, 2080);
    let tr = Rect::new(1920, 0, 1920, 1040);
    let br = Rect::new(1920, 1040, 1920, 1040);
    let edges = ResizeEdges::new(false, true, false, false);
    let cands = [
        SeamCandidate { win: 1, outer: left, min_outer: (400, 300), snapped: true },
        SeamCandidate { win: 2, outer: tr, min_outer: (600, 300), snapped: true },
        SeamCandidate { win: 3, outer: br, min_outer: (800, 300), snapped: true },
    ];
    let partners = find_glued_partners(1, left, true, edges, &cands, 0);
    assert_eq!(partners.len(), 2);

    // Clamped by the strictest partner (br needs 800px wide -> max x = 3040).
    let (p_rect, moved) = solve_glued_resize(left, (400, 300), edges, 1500, 0, &partners, WA);
    assert_eq!(p_rect.w, 3040);
    assert_eq!(moved[0].1, Rect::new(3040, 0, 800, 1040));
    assert_eq!(moved[1].1, Rect::new(3040, 1040, 800, 1040));
}

#[test]
fn top_bar_and_flyout_hit_testing_and_offscreen_render_work() {
    let bar = top_bar_geometry(WA, 2.0);
    assert_eq!(bar.cards.len(), 6);
    for sh in &bar.slots {
        let cx = bar.bounds.x + sh.rect.x + sh.rect.w / 2;
        let cy = bar.bounds.y + sh.rect.y + sh.rect.h / 2;
        assert_eq!(bar.hit(cx, cy), Some((sh.layout, sh.slot)));
    }
    assert!(top_bar_trigger(WA.w / 2, 4, WA, 2.0, false));
    assert!(!top_bar_trigger(10, 4, WA, 2.0, false), "top-left corner stays free for quarter snap");

    let fly = flyout_geometry((3600, 62), WA, 2.0);
    assert!(fly.bounds.right() <= WA.right());
    assert!(fly.bounds.x >= WA.x);
    // Tiny workarea at 200% scale must never panic in clamp(min > max).
    let tiny = Rect::new(100, 50, 200, 150);
    let tiny_fly = flyout_geometry((150, 80), tiny, 2.0);
    assert_eq!(tiny_fly.bounds.x, tiny.x + 12);
    assert_eq!(tiny_fly.bounds.y, tiny.y + 12);
    let mut s = ShmSurface::new_offscreen(fly.bounds.w as u32, fly.bounds.h as u32);
    let mut te = TextEngine::new(None);
    draw_card_grid(
        &mut s,
        te.as_mut(),
        &fly,
        CardGridStyle {
            hovered: Some((LayoutId::Focus67, 0)),
            header: Some("Snap Layout"),
            scale: 2.0,
            accent: (56, 189, 248),
            dark: true,
        },
    );
}

#[test]
fn snap_assist_unix_socket_roundtrip() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-snap-ipc-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("alttab.sock");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();

    let line = format_snap_rect_line(42, Rect::new(1920, 0, 1920, 2080), TileRect::from_zone(Zone::Right), Some(LayoutId::Split50), Some(1));
    assert!(send_unix_nonblock(sock.to_str().unwrap(), line.as_bytes()));
    let (mut stream, _) = listener.accept().unwrap();
    let mut got = String::new();
    stream.read_to_string(&mut got).unwrap();
    assert_eq!(got, "snap_rect 42 1920 0 1920 2080 5000 0 10000 10000 1 1\n");

    let _ = std::fs::remove_file(&sock);
    let _ = std::fs::remove_dir(&dir);
}
