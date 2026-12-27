// Tests moved from src/shape.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn classic_has_no_radius() {
    assert_eq!(popup_radius_px(UiStyle::Classic, 300, 200, 2.0), 0);
    assert_eq!(popup_radius_px(UiStyle::Modern, 300, 200, 1.0), 14);
    assert_eq!(popup_radius_px(UiStyle::Modern, 300, 200, 2.0), 28);
    // Clamped to half the short side.
    assert_eq!(popup_radius_px(UiStyle::Modern, 300, 20, 2.0), 10);
}

#[test]
fn mask_cuts_the_corners() {
    let rects = mask_rects(100, 60, 14);
    let covers = |x: i32, y: i32| {
        rects.iter().any(|r| {
            x >= r.x as i32
                && x < r.x as i32 + r.width as i32
                && y >= r.y as i32
                && y < r.y as i32 + r.height as i32
        })
    };
    for (x, y) in [(0, 0), (99, 0), (0, 59), (99, 59), (2, 1)] {
        assert!(!covers(x, y), "corner pixel ({x},{y}) is visible");
    }
    for (x, y) in [(50, 0), (0, 30), (99, 30), (50, 59), (50, 30)] {
        assert!(covers(x, y), "edge/inner pixel ({x},{y}) is clipped");
    }
    assert_eq!(mask_rects(100, 60, 0).len(), 1);
}

fn covers(rects: &[Rectangle], x: i32, y: i32) -> bool {
    rects.iter().any(|r| {
        x >= r.x as i32 && x < r.x as i32 + r.width as i32 && y >= r.y as i32 && y < r.y as i32 + r.height as i32
    })
}

#[test]
fn squircle_mask_with_n2_equals_the_circular_mask() {
    for (w, h, r) in [(100, 60, 14), (300, 200, 28), (40, 20, 10), (10, 10, 50)] {
        let a = mask_rects(w, h, r);
        let b = mask_rects_squircle(w, h, r, 2.0);
        assert_eq!(a.len(), b.len());
        for (p, q) in a.iter().zip(&b) {
            assert_eq!((p.x, p.y, p.width, p.height), (q.x, q.y, q.width, q.height));
        }
    }
}

#[test]
fn squircle_mask_is_symmetric_cuts_corners_and_tiles_exactly() {
    let (w, h, r) = (120i32, 70i32, 20);
    let rects = mask_rects_for(CornerProfile::Squircle, w as u32, h as u32, r);
    let area: i32 = rects.iter().map(|q| q.width as i32 * q.height as i32).sum();
    let mut count = 0;
    for y in 0..h {
        for x in 0..w {
            let c = covers(&rects, x, y);
            count += i32::from(c);
            assert_eq!(c, covers(&rects, w - 1 - x, y), "x mirror {x},{y}");
            assert_eq!(c, covers(&rects, x, h - 1 - y), "y mirror {x},{y}");
        }
    }
    assert_eq!(area, count, "no overlapping strips");
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (2, 2)] {
        assert!(!covers(&rects, x, y), "corner {x},{y}");
    }
    for (x, y) in [(r, 0), (0, r), (w / 2, h / 2), (w - 1, h / 2)] {
        assert!(covers(&rects, x, y), "edge {x},{y}");
    }
    // The squircle keeps more of every corner than the circle, never less.
    let circ = mask_rects(w as u32, h as u32, r);
    for y in 0..h {
        for x in 0..w {
            if covers(&circ, x, y) {
                assert!(covers(&rects, x, y), "{x},{y}");
            }
        }
    }
    // Agrees with the painted squircle: pixels the fill covers fully are never clipped.
    let (hx, hy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let d = crate::math_ui::sdf_squircle_box(x as f32 + 0.5, y as f32 + 0.5, hx, hy, hx, hy, r as f32, SQUIRCLE_N);
            if d < -0.75 {
                assert!(covers(&rects, x, y), "painted pixel {x},{y} clipped");
            } else if d > 0.75 {
                assert!(!covers(&rects, x, y), "unpainted pixel {x},{y} shown");
            }
        }
    }
    assert_eq!(mask_rects_squircle(50, 30, 0, SQUIRCLE_N).len(), 1, "Classic: full rectangle");
}

#[test]
fn profile_switch_resends_rounded_masks_only() {
    let mut c = ShapeCache::default();
    assert_eq!(c.profile(), CornerProfile::Squircle);
    assert_eq!(ShapeCache::circular().profile(), CornerProfile::Circular);
    c.record(200, 100, 28);
    c.set_profile(CornerProfile::Circular);
    assert_eq!(c.plan(200, 100, 28), Some(28), "new curve: resend");
    let mut flat = ShapeCache::new();
    flat.set_profile(CornerProfile::Circular);
    assert_eq!(flat.plan(200, 100, 0), None, "never-shaped Classic window stays untouched");
}

#[test]
fn cache_never_touches_classic_and_dedups() {
    let mut c = ShapeCache::new();
    assert_eq!(c.plan(200, 100, 0), None, "never-shaped Classic window untouched");
    assert_eq!(c.plan(200, 100, 28), Some(28));
    c.record(200, 100, 28);
    assert_eq!(c.plan(200, 100, 28), None, "same size: no resend");
    assert_eq!(c.plan(220, 100, 28), Some(28), "resize: resend");
    assert_eq!(c.plan(200, 100, 0), Some(0), "back to Classic: reset to rectangle");
    c.record(200, 100, 0);
    assert_eq!(c.plan(240, 120, 0), None, "already rectangular");
    c.reset();
    assert_eq!(c.plan(200, 100, 0), None);
}

#[test]
fn window_profile_uses_g2_3_10_and_supports_fractional_radius() {
    let rects = mask_rects_window(400, 240, 47.2);
    assert!(!covers(&rects, 0, 0), "corner cut at R=47.2");
    assert!(covers(&rects, 200, 0), "top middle kept");
    assert!(covers(&rects, 0, 120), "left middle kept");
    assert_eq!(mask_rects_for(CornerProfile::Window, 400, 240, 0).len(), 1);
    assert_eq!(CornerProfile::Window.exponent(), WINDOW_N);
}
