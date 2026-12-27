// Tests moved from src/filmstrip.rs (module `tests`). Compiled only in test builds.
use super::*;

fn solid(w: u32, h: u32, rgb: (u8, u8, u8)) -> IconPixmap {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..w * h {
        rgba.extend_from_slice(&[rgb.0, rgb.1, rgb.2, 255]);
    }
    IconPixmap { w, h, rgba }
}

fn at(p: &IconPixmap, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * p.w + x) * 4) as usize;
    [p.rgba[o], p.rgba[o + 1], p.rgba[o + 2], p.rgba[o + 3]]
}

#[test]
fn frame_is_full_height_4_3() {
    for w in [48u32, 70, 96, 140, 152, 200, 300, 512] {
        let g = geometry_for_width(w);
        assert_eq!(g.w, w);
        assert_eq!(g.frame_w + 2 * g.bar_w, g.w);
        let ratio = g.frame_w as f64 / g.h as f64;
        assert!((ratio - 4.0 / 3.0).abs() < 0.06, "w={w}: frame {}x{} ratio {ratio}", g.frame_w, g.h);
        assert!(g.h < g.w, "strip must be landscape");
    }
}

#[test]
fn sprocket_bars_stay_narrow() {
    for w in [48u32, 96, 152, 300, 512] {
        let g = geometry_for_width(w);
        assert!(g.bar_w >= 3);
        assert!(g.bar_w * 100 <= g.w * 8, "w={w}: bar {} too wide", g.bar_w);
        // The video frame fills almost the entire width.
        assert!(g.frame_w * 100 >= g.w * 84, "w={w}: frame {} too narrow", g.frame_w);
    }
}

#[test]
fn desktop_cell_at_200_percent_uses_full_width() {
    // 76 logical px cell, 48 logical px icon, 200 % HiDPI.
    let (cell, icon, scale) = (152u32, 96u32, 2.0f32);
    let w = strip_width_for_cell(cell, icon, scale);
    assert_eq!(cell_pad_px(scale), 3);
    assert_eq!(w, cell - 6, "strip spans the cell minus 3 px each side");
    let g = geometry_for_width(w);
    assert_eq!(g.h, icon, "uses 100% of vertical icon height at 200%");
    assert!(w > icon, "wider than the old square preview");
}

#[test]
fn short_icon_area_narrows_strip_to_fit() {
    let g = geometry_fitting(400, 90);
    assert!(g.h <= 90);
    assert!(g.h >= 86, "uses nearly all of the available height");
    assert!(g.w < 400);
}

#[test]
fn compose_fills_frame_and_draws_crisp_bars() {
    let g = geometry_for_width(146);
    let frame = solid(g.frame_w, g.h, (10, 200, 30));
    let p = compose(&frame, &g);
    assert_eq!((p.w, p.h), (g.w, g.h));
    // Every pixel is opaque: no see-through letterbox anywhere.
    assert!(p.rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 255));
    // Outer columns are bar color (top-left corner is above the first hole).
    assert_eq!(at(&p, 0, 0), [22, 24, 28, 255]);
    assert_eq!(at(&p, g.w - 1, 0), [22, 24, 28, 255]);
    // Frame spans from just after the left bar to just before the right bar, top to bottom.
    for (x, y) in [(g.bar_w, 0), (g.w - g.bar_w - 1, 0), (g.w / 2, g.h / 2), (g.bar_w, g.h - 1)] {
        assert_eq!(at(&p, x, y), [10, 200, 30, 255], "frame pixel at {x},{y}");
    }
    // Holes exist on both bars, mirrored.
    let holes_l = (0..g.h).filter(|&y| at(&p, g.bar_w / 2, y)[0] == HOLE_RGB.0).count();
    let holes_r = (0..g.h).filter(|&y| at(&p, g.w - 1 - g.bar_w / 2, y)[0] == HOLE_RGB.0).count();
    assert!(holes_l > 0);
    assert_eq!(holes_l, holes_r);
}

#[test]
fn compose_aspect_fills_a_square_source() {
    // A 4:3-ish or square source is center-cropped, never letterboxed.
    let g = geometry_for_width(100);
    let mut src = solid(60, 60, (200, 0, 0));
    // Mark the middle band blue; the crop keeps the middle.
    for y in 20..40 {
        for x in 0..60 {
            let o = ((y * 60 + x) * 4) as usize;
            src.rgba[o..o + 3].copy_from_slice(&[0, 0, 220]);
        }
    }
    let p = compose(&src, &g);
    assert_eq!(at(&p, g.w / 2, g.h / 2), [0, 0, 220, 255]);
    assert!(p.rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 255));
}

#[test]
fn ffmpeg_filter_targets_frame_area() {
    let g = geometry_for_width(146);
    let vf = ffmpeg_frame_vf(&g);
    assert!(vf.starts_with(&format!("scale={}:{}:force_original_aspect_ratio=increase", g.frame_w, g.h)));
    assert!(vf.contains(&format!("crop={}:{}", g.frame_w, g.h)));
}
