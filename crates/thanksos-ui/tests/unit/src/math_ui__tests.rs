// Tests moved from src/math_ui.rs (module `tests`). Compiled only in test builds.
use super::*;

const N: f32 = SQUIRCLE_N;

#[test]
fn squircle_sdf_is_symmetric_in_both_axes() {
    let (cx, cy, hx, hy, r) = (50.0, 30.0, 40.0, 20.0, 12.0);
    for i in 0..40 {
        for j in 0..30 {
            let (dx, dy) = (i as f32 * 1.13, j as f32 * 0.97);
            let d = sdf_squircle_box(cx + dx, cy + dy, cx, cy, hx, hy, r, N);
            for (sx, sy) in [(-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let e = sdf_squircle_box(cx + sx * dx, cy + sy * dy, cx, cy, hx, hy, r, N);
                assert!((d - e).abs() < 1e-4, "({dx},{dy}) {d} vs {e}");
            }
        }
    }
}

#[test]
fn squircle_sdf_grows_monotonically_along_rays() {
    let (cx, cy, hx, hy, r) = (0.0, 0.0, 30.0, 18.0, 10.0);
    for k in 0..32 {
        let a = k as f32 / 32.0 * std::f32::consts::TAU;
        let mut prev = f32::NEG_INFINITY;
        for s in 0..200 {
            let t = s as f32 * 0.25;
            let d = sdf_squircle_box(t * a.cos(), t * a.sin(), cx, cy, hx, hy, r, N);
            assert!(d >= prev - 1e-4, "angle {a}: {prev} -> {d} at t={t}");
            prev = d;
        }
    }
}

#[test]
fn squircle_sdf_zero_set_and_edges_are_exact() {
    // Straight edges: exact distance.
    let d = sdf_squircle_box(0.0, -25.0, 0.0, 0.0, 40.0, 20.0, 8.0, N);
    assert!((d - 5.0).abs() < 1e-5);
    let d = sdf_squircle_box(0.0, 0.0, 0.0, 0.0, 40.0, 20.0, 8.0, N);
    assert!((d + 20.0).abs() < 1e-5);
    // A point on the superellipse corner has distance ~0.
    let r = 8.0f32;
    let (ccx, ccy) = (32.0f32, 12.0f32);
    for k in 1..9 {
        let t = k as f32 / 10.0 * std::f32::consts::FRAC_PI_2;
        let (c, s) = (t.cos(), t.sin());
        let px = ccx + r * c.signum() * c.abs().powf(2.0 / N);
        let py = ccy + r * s.signum() * s.abs().powf(2.0 / N);
        let d = sdf_squircle_box(px, py, 0.0, 0.0, 40.0, 20.0, r, N);
        assert!(d.abs() < 1e-3, "{d}");
    }
    // n = 2 reproduces the circular rounded box; r = 0 the sharp box.
    let circ = 32.0f32.hypot(12.0);
    let d = sdf_squircle_box(32.0 + 10.0, 12.0 + 10.0, 0.0, 0.0, 40.0, 20.0, 8.0, 2.0);
    assert!((d - (200.0f32.sqrt() - 8.0)).abs() < 1e-4, "{d} {circ}");
    let d = sdf_squircle_box(43.0, 24.0, 0.0, 0.0, 40.0, 20.0, 0.0, N);
    assert!((d - 5.0).abs() < 1e-5);
}

#[test]
fn squircle_is_fuller_than_the_circle_with_the_same_radius() {
    // At 45 degrees into the corner the squircle still covers what the circle cuts.
    let p = (32.0 + 6.2, 12.0 + 6.2);
    let sq = sdf_squircle_box(p.0, p.1, 0.0, 0.0, 40.0, 20.0, 8.0, N);
    let ci = sdf_squircle_box(p.0, p.1, 0.0, 0.0, 40.0, 20.0, 8.0, 2.0);
    assert!(sq < 0.0 && ci > 0.0, "squircle {sq}, circle {ci}");
}

#[test]
fn coverage_is_clamped_and_linear_across_the_rim() {
    assert_eq!(aa_coverage(-3.0), 1.0);
    assert_eq!(aa_coverage(3.0), 0.0);
    assert_eq!(aa_coverage(0.0), 0.5);
    assert!((aa_coverage(0.25) - 0.25).abs() < 1e-6);
    assert!((sdf_circle(3.0, 4.0, 0.0, 0.0, 5.0)).abs() < 1e-6);
}

#[test]
fn squircle_insets_match_circular_scanlines_and_shrink_down_the_corner() {
    // n = 2 is bit-identical to the circular SHAPE scanlines of the common crate.
    for r in [3i32, 8, 14, 28] {
        let rects = thanksos_common_rs::window_geom::rounded_shape_rects(200, 120, r);
        for row in 0..r {
            let inset = squircle_inset_x(r as f32 - (row as f32 + 0.5), r as f32, 2.0);
            assert_eq!(inset, rects[row as usize].x as i32, "r={r} row={row}");
        }
    }
    // Squircle insets: non-increasing towards the straight edge, never deeper than the circle.
    let r = 16.0;
    let mut prev = i32::MAX;
    for row in 0..16 {
        let dy = r - (row as f32 + 0.5);
        let s = squircle_inset_x(dy, r, N);
        assert!(s <= prev);
        assert!(s <= squircle_inset_x(dy, r, 2.0));
        prev = s;
    }
    assert_eq!(squircle_inset_x(0.5, r, N), 0);
    assert_eq!(squircle_inset_x(3.0, 0.0, N), 0);
}

fn px(s: &ShmSurface, x: i32, y: i32) -> Rgb {
    let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
    let p = s.pixels();
    (p[i + 2], p[i + 1], p[i])
}

#[test]
fn squircle_fill_is_crisp_symmetric_and_sharp_at_zero_radius() {
    let (bg, fg) = ((10, 20, 30), (240, 200, 40));
    let mut s = ShmSurface::new_offscreen(80, 50);
    s.clear(bg);
    fill_squircle_rect(&mut s, 5, 5, 70, 40, 14, N, fg);
    assert_eq!(px(&s, 5, 5), bg, "corner cut");
    assert_eq!(px(&s, 40, 5), fg, "top edge solid");
    assert_eq!(px(&s, 40, 25), fg, "interior solid");
    for y in 0..50 {
        for x in 0..80 {
            assert_eq!(px(&s, x, y), px(&s, 79 - x, y), "x mirror {x},{y}");
            assert_eq!(px(&s, x, y), px(&s, x, 49 - y), "y mirror {x},{y}");
        }
    }
    let mut sharp = ShmSurface::new_offscreen(20, 20);
    sharp.clear(bg);
    fill_squircle_rect(&mut sharp, 2, 2, 16, 16, 0, N, fg);
    assert_eq!(px(&sharp, 2, 2), fg, "r = 0 keeps the 90 degree corner");
    assert_eq!(px(&sharp, 1, 1), bg);
}

#[test]
fn squircle_stroke_draws_only_the_rim() {
    let (bg, fg) = ((0, 0, 0), (255, 255, 255));
    let mut s = ShmSurface::new_offscreen(100, 40);
    s.clear(bg);
    stroke_squircle_rect(&mut s, 0, 0, 100, 40, 20, 2, N, fg);
    assert_eq!(px(&s, 50, 0), fg);
    assert_eq!(px(&s, 50, 1), fg);
    assert_eq!(px(&s, 50, 20), bg, "interior untouched");
    assert_eq!(px(&s, 0, 0), bg, "outside the corner untouched");
}

#[test]
fn oklch_round_trips_every_channel_ramp_and_extremes() {
    let mut samples: Vec<Rgb> = vec![(0, 0, 0), (255, 255, 255), (255, 255, 0), (0, 255, 255), (255, 0, 102), (0, 120, 215)];
    for v in (0..=255u8).step_by(15) {
        samples.extend([(v, 0, 0), (0, v, 0), (0, 0, v), (v, v, v), (v, 255 - v, v.wrapping_mul(7))]);
    }
    for c in samples {
        let (l, ch, h) = srgb_to_oklch(c.0, c.1, c.2);
        let back = oklch_to_srgb(l, ch, h);
        let err = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
        assert!(err(c.0, back.0) <= 1 && err(c.1, back.1) <= 1 && err(c.2, back.2) <= 1, "{c:?} -> {back:?}");
    }
    let (l, c, _) = srgb_to_oklch(255, 255, 255);
    assert!((l - 1.0).abs() < 1e-3 && c < 1e-3);
    let (l, _, _) = srgb_to_oklch(0, 0, 0);
    assert!(l.abs() < 1e-6);
}

#[test]
fn gamut_clipping_keeps_lightness_and_hue() {
    // A wildly over-saturated request lands inside sRGB with the same L and h.
    let (l, h) = (0.7, 140.0);
    let out = oklch_to_srgb(l, 0.9, h);
    let (l2, _, h2) = srgb_to_oklch(out.0, out.1, out.2);
    assert!((l2 - l).abs() < 0.01, "lightness {l2}");
    assert!((h2 - h).abs() < 2.0, "hue {h2}");
}

#[test]
fn readable_foreground_meets_wcag_aa_on_extreme_colours() {
    for bg in [(0, 0, 0), (255, 255, 255), (255, 255, 0), (0, 255, 255), (255, 0, 102), (118, 118, 118), (0, 120, 215)] {
        let fg = readable_fg_for(bg);
        let cr = contrast_ratio(bg, fg);
        assert!(cr >= WCAG_AA, "{bg:?} -> {fg:?}: {cr}");
    }
    // Exhaustive-ish sweep of the cube.
    for r in (0..=255).step_by(17) {
        for g in (0..=255).step_by(17) {
            for b in (0..=255).step_by(17) {
                let bg = (r as u8, g as u8, b as u8);
                assert!(contrast_ratio(bg, readable_fg_for(bg)) >= WCAG_AA, "{bg:?}");
            }
        }
    }
    assert!((contrast_ratio((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 0.01);
}

#[test]
fn hover_and_border_stay_visible_on_extreme_surfaces_and_accents() {
    let accents = [(255, 255, 0), (0, 0, 0), (255, 0, 102), (0, 255, 255), (128, 128, 128)];
    for (bg, dark) in [((0, 0, 0), true), ((18, 22, 30), true), ((255, 255, 255), false), ((243, 243, 243), false)] {
        for acc in accents {
            let hov = derive_hover_tint(bg, acc, dark);
            assert!(delta_e_ok(bg, hov) >= 0.04, "hover {bg:?}/{acc:?} -> {hov:?}");
            // Hover is a subtle surface: text on it stays readable.
            assert!(contrast_ratio(hov, readable_fg_for(hov)) >= WCAG_AA);
            // Chroma stays tame: never a neon glow.
            let (_, c, _) = srgb_to_oklch(hov.0, hov.1, hov.2);
            assert!(c <= 0.06, "hover chroma {c} for {acc:?}");
        }
        let border = derive_border_for(bg, dark);
        assert!(delta_e_ok(bg, border) >= 0.1, "border {bg:?} -> {border:?}");
    }
    // Lighter on dark, darker on light.
    let (lb, _, _) = srgb_to_oklch(18, 22, 30);
    let h = derive_hover_tint((18, 22, 30), (0, 120, 215), true);
    assert!(srgb_to_oklch(h.0, h.1, h.2).0 > lb);
    let h = derive_hover_tint((250, 250, 250), (0, 120, 215), false);
    assert!(srgb_to_oklch(h.0, h.1, h.2).0 < srgb_to_oklch(250, 250, 250).0);
}

#[test]
fn t91_shadow_edge_fade_reaches_zero_and_g2_supports_23_6_lpx() {
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let r = MAX_WINDOW_RADIUS_LPX * scale;
        let (pl, pr, pt, pb) = t91_shadow_pads(scale);
        assert!(pl >= 12 && pr >= 12 && pt >= 8 && pb >= 16);
        let fade = t91_edge_fade_px(scale);
        assert!(fade >= 2);
        assert_eq!(t91_edge_fade_factor(0, fade), 0.0);
        assert_eq!(
            t91_shadow_alpha(-pl as f32 + 0.5, 200.0, 800.0, 600.0, r, scale, true, t91_edge_fade_factor(0, fade)),
            0.0
        );
        assert_eq!(t91_apply_shadow_rgb((255, 255, 255), 0.0, 0, 0), (255, 255, 255));
        let near = t91_shadow_alpha(400.0, 600.5, 800.0, 600.0, r, scale, true, 1.0);
        let far = t91_shadow_alpha(400.0, 600.5 + 8.0 * scale, 800.0, 600.0, r, scale, true, 1.0);
        assert!(near > far && near <= 0.36 && far > 0.0, "scale={scale}: near={near} far={far}");
        let inactive = t91_shadow_alpha(400.0, 600.5, 800.0, 600.0, r, scale, false, 1.0);
        assert!(inactive > 0.0 && inactive < near);
        // G2 SDF at r = 23.6 * scale stays continuous at straight edge join and 90 deg at r=0.
        let sd_join = g2_corner_sdf(r + 0.5, 0.5, r);
        assert!((sd_join + 0.5).abs() < 1e-4, "scale={scale} sd_join={sd_join}");
        assert!((g2_corner_sdf(0.5, 0.5, 0.0) + 0.5).abs() < 1e-5);
    }
    // Concentric paint_csd_corners produces symmetric AA inner border.
    let mut s = ShmSurface::new_offscreen(120, 80);
    s.clear((240, 240, 240));
    s.stroke_rect(0, 0, 120, 80, 2, (30, 40, 50));
    paint_csd_corners_f(&mut s, 47.2, 2, (30, 40, 50));
    assert_eq!(px(&s, 2, 2), px(&s, 117, 2));
    assert_eq!(px(&s, 2, 2), px(&s, 2, 77));
    assert_ne!(px(&s, 2, 2), (240, 240, 240));
}
