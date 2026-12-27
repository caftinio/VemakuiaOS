// Tests moved from src/halo.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_ui::math_ui::{t91_apply_shadow_rgb, t91_shadow_alpha, t91_shadow_pads};

#[test]
fn t91_a8_masks_match_math_ui_within_1_lsb_and_hit_zero_at_outer_edges() {
    for scale in [1.0f32, 1.5, 2.0] {
        let pads = t91_shadow_pads(scale);
        let outer = Rect::new(100, 120, 440, 300);
        let r_f = 23.6 * scale;
        let patch = frame::g2_corner_patch_side_f(r_f);
        let spec = ShadowSpec {
            outer,
            pads,
            inset_t: patch.min(outer.h / 2 - 1),
            inset_b: patch.min(outer.h / 2 - 1),
            r_f,
            g2: false,
            active: true,
            scale,
        };
        let bufs = build_a8_strip_masks(&spec, 4);
        let fade_px = t91_edge_fade_px(scale);
        let local_outer = Rect::new(0, 0, outer.w, outer.h);
        let geoms = frame::shadow_strip_geoms(local_outer, pads, spec.inset_t, spec.inset_b);

        // Outer edges must be literal 0 alpha -> exact 255 on white.
        for py in 0..bufs[0].h {
            assert_eq!(bufs[0].data[(py as usize) * bufs[0].stride], 0);
            assert_eq!(bufs[0].data[(py as usize) * bufs[0].stride + (bufs[0].w as usize - 1)], 0);
        }
        for px in 0..bufs[0].w as usize {
            assert_eq!(bufs[0].data[px], 0);
            let bot_last = ((bufs[1].h as usize) - 1) * bufs[1].stride + px;
            assert_eq!(bufs[1].data[bot_last], 0);
        }
        for py in 0..bufs[2].h as usize {
            assert_eq!(bufs[2].data[py * bufs[2].stride], 0);
            assert_eq!(bufs[3].data[py * bufs[3].stride + (bufs[3].w as usize - 1)], 0);
        }

        // Every pixel across all 4 strips matches analytical T91 within <= 1 LSB on white & mid-gray.
        let mut max_diff = 0i32;
        for s in 0..4 {
            let gr = geoms[s];
            for py in 0..gr.h {
                for px in 0..gr.w {
                    if s == 0 && py >= pads.2 && px >= pads.0 && px < gr.w - pads.1 {
                        continue;
                    }
                    if s == 1 && py < spec.inset_b && px >= pads.0 && px < gr.w - pads.1 {
                        continue;
                    }
                    let a8 = bufs[s].data[(py as usize) * bufs[s].stride + (px as usize)];
                    let dist_out = match s {
                        0 => py.min(px).min(gr.w - 1 - px),
                        1 => (gr.h - 1 - py).min(px).min(gr.w - 1 - px),
                        2 => px,
                        _ => gr.w - 1 - px,
                    };
                    let fade = t91_edge_fade_factor(dist_out, fade_px);
                    let lx = (gr.x + px) as f32 + 0.5;
                    let ly = (gr.y + py) as f32 + 0.5;
                    let alpha = t91_shadow_alpha(lx, ly, outer.w as f32, outer.h as f32, r_f, scale, true, fade);
                    for bg in [(255, 255, 255), (128, 140, 160), (24, 30, 42)] {
                        let xr = xrender_over_black_a8(bg, a8);
                        let ref_px = t91_apply_shadow_rgb(bg, alpha, px, py);
                        let d = (i32::from(xr.0) - i32::from(ref_px.0))
                            .abs()
                            .max((i32::from(xr.1) - i32::from(ref_px.1)).abs())
                            .max((i32::from(xr.2) - i32::from(ref_px.2)).abs());
                        max_diff = max_diff.max(d);
                    }
                }
            }
        }
        assert!(max_diff <= 1, "scale {scale}: max_diff={max_diff} > 1 LSB");
    }
}

#[test]
fn mask_key_is_position_invariant_for_zero_rebuild_drag() {
    let k1 = MaskKey::from_spec(&ShadowSpec {
        outer: Rect::new(100, 100, 800, 600),
        pads: (24, 24, 16, 32),
        inset_t: 48,
        inset_b: 48,
        r_f: 47.2,
        g2: false,
        active: true,
        scale: 2.0,
    });
    let k2 = MaskKey::from_spec(&ShadowSpec {
        outer: Rect::new(1450, 720, 800, 600),
        pads: (24, 24, 16, 32),
        inset_t: 48,
        inset_b: 48,
        r_f: 47.2,
        g2: false,
        active: true,
        scale: 2.0,
    });
    assert_eq!(k1, k2, "pure translation must reuse the exact same A8 masks");
}

#[test]
fn g2_patch_side_and_hole_subtraction_match_spec() {
    assert_eq!(frame::corner_patch_side_for_f(23.6 * 2.0, true), 77);
    let full = Rect::new(0, 0, 100, 40);
    let hole = Rect::new(20, 0, 50, 40);
    let kept = subtract_rects(full, &[hole]);
    assert_eq!(kept, vec![Rect::new(0, 0, 20, 40), Rect::new(70, 0, 30, 40)]);
    assert!(subtract_rects(full, &[full]).is_empty());
}

#[test]
fn underlay_lease_predicate_excludes_self_above_and_non_overlapping() {
    let a_win = 10;
    let b_win = 20;
    let c_win = 30;
    let upper_halos = [(a_win, 2usize, Rect::new(200, 200, 400, 300))];

    // Strictly below A and overlapping A's shadow_bbox -> leased.
    assert!(underlay_needed_by_any(b_win, Rect::new(100, 100, 200, 200), true, 1, &upper_halos));
    // A itself -> never leased for its own shadow!
    assert!(!underlay_needed_by_any(a_win, Rect::new(200, 200, 300, 200), true, 2, &upper_halos));
    // Strictly above A -> never leased for A's shadow!
    assert!(!underlay_needed_by_any(c_win, Rect::new(200, 200, 200, 200), true, 3, &upper_halos));
    // Disjoint from A's shadow_bbox -> never leased!
    assert!(!underlay_needed_by_any(b_win, Rect::new(700, 700, 200, 200), true, 1, &upper_halos));
    // Bypass / fullscreen / unshown -> never leased!
    assert!(!underlay_needed_by_any(b_win, Rect::new(200, 200, 200, 200), false, 1, &upper_halos));
}

#[test]
fn extra_halo_union_preserves_shadow_margin_for_underlays() {
    let b_win = 20;
    let a_win = 10;
    let stacked = [b_win, a_win];
    let pads = t91_shadow_pads(2.0);
    let a_outer = Rect::new(500, 300, 400, 300);
    let a_shadow_bbox = frame::shadow_bbox(a_outer, pads);
    // B sits strictly inside A's left shadow margin (`shadow_bbox \ a_outer`), disjoint from `a_outer`.
    let b_outer = Rect::new(a_shadow_bbox.x, 340, a_outer.x - a_shadow_bbox.x, 200);
    assert!(b_outer.w > 0);
    assert!(b_outer.intersect(a_outer).is_none());
    assert!(b_outer.intersect(a_shadow_bbox).is_some());

    let mut upper_halos = vec![(a_win, 1usize, a_shadow_bbox)];
    merge_upper_halo(&mut upper_halos, &stacked, Some((a_win, a_outer)));
    assert_eq!(upper_halos[0].2, a_shadow_bbox);
    assert!(underlay_needed_by_any(b_win, b_outer, true, 0, &upper_halos));
}

#[test]
fn z_order_multi_window_strip_clipping_and_coord_translation_are_exact() {
    let pads = t91_shadow_pads(2.0);
    let b_outer = Rect::new(200, 200, 500, 400);
    let a_outer = Rect::new(450, 150, 500, 350);
    let b_strips = frame::shadow_strip_geoms(b_outer, pads, 48, 48);
    let a_strips = frame::shadow_strip_geoms(a_outer, pads, 48, 48);

    // A's Bottom strip [1] overlaps both B's outer rect AND B's Right strip [3]!
    let a_bot = a_strips[1];
    let inter_b_outer = a_bot.intersect(b_outer).expect("A bottom shadow overlaps B outer");
    assert!(inter_b_outer.x >= b_outer.x && inter_b_outer.right() <= b_outer.right());
    assert!(inter_b_outer.y >= a_bot.y && inter_b_outer.bottom() <= a_bot.bottom());
    // Local offsets into B and into A's strip are strictly non-negative and within bounds.
    assert!(inter_b_outer.x - b_outer.x >= 0);
    assert!(inter_b_outer.y - b_outer.y >= 0);
    assert!(inter_b_outer.x - a_bot.x >= 0);
    assert!(inter_b_outer.y - a_bot.y >= 0);

    let inter_b_right = a_bot.intersect(b_strips[3]).expect("A bottom shadow overlaps B right shadow");
    assert!(inter_b_right.x - b_strips[3].x >= 0);
    assert!(inter_b_right.y - b_strips[3].y >= 0);
    assert!(inter_b_right.x - a_bot.x >= 0);
    assert!(inter_b_right.y - a_bot.y >= 0);
}

#[test]
fn zero_get_image_root_and_fullscreen_epoch_teardown_contract() {
    let halo_src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/halo.rs")).split("#[cfg(test)]\n#[path = ").next().unwrap();
    let wm_src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs")).split("#[cfg(test)]\n#[path = ").next().unwrap();
    let frame_src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/frame.rs")).split("#[cfg(test)]\n#[path = ").next().unwrap();
    // Only capture_corner_backdrops in halo.rs calls get_image, strictly on private dst_pm.
    assert_eq!(halo_src.matches("get_image(").count(), 1);
    assert!(halo_src.contains("dst_pm,\n                0,"));
    // wm.rs only calls get_image on frame_win (for interior corner color sampling), never root.
    assert!(!wm_src.contains("self.x.root,\n                x0"));
    assert!(!wm_src.contains("capture_root_rects_into"));
    assert!(!wm_src.contains("refresh_backdrop_for"));
    assert!(!frame_src.contains("render_shadow_strips_to_shm"));
    // Verify fullscreen teardown increments halo_epoch, clears flush_due, and releases all leases.
    let fs_body = halo_src.split("pub fn set_fullscreen_suspend(").nth(1).unwrap();
    let fs_body = &fs_body[..fs_body.find("\n    }\n").unwrap()];
    assert!(fs_body.contains("self.halo_epoch = self.halo_epoch.wrapping_add(1);"));
    assert!(fs_body.contains("self.flush_due = None;"));
    assert!(fs_body.contains("self.release_all_leases(conn);"));
}
