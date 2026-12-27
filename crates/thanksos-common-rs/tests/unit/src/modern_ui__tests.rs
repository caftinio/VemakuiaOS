// Tests moved from src/modern_ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_modern_tokens_code_c_soft_fluent() {
    let dark = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#3898ff");
    assert_eq!(dark.canvas, (0x06, 0x07, 0x09));
    assert_eq!(dark.card, (0x12, 0x15, 0x1c));
    assert_eq!(dark.border_strong, (0x4a, 0x57, 0x72));
    assert_eq!(dark.r_window, 14);
    assert_eq!(dark.r_card, 12);
    assert_eq!(dark.r_input, 10);
    assert_eq!(dark.r_pill, 999);

    // Near-black accent auto-lifts on dark surfaces
    let lifted = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#0a0a0a");
    assert_eq!(lifted.accent, (76, 194, 255));

    let light = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000");
    assert_eq!(light.canvas, (0xf5, 0xf6, 0xf9));
    assert_eq!(light.card, (0xff, 0xff, 0xff));

    // Accent must meet >= 3.5:1 against BOTH card and canvas across extreme accents
    for is_light in [false, true] {
        for hex in ["#000000", "#ffffff", "#000000", "#ffd700", "#000000"] {
            let tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, is_light, hex);
            assert!(
                theme::contrast_ratio_rgb(tok.accent, tok.card) >= 3.5,
                "accent {hex} (light={is_light}) failed card contrast"
            );
            assert!(
                theme::contrast_ratio_rgb(tok.accent, tok.canvas) >= 3.5,
                "accent {hex} (light={is_light}) failed canvas contrast"
            );
            assert_eq!(tok.accent_ink, theme::contrast_ink(tok.accent));
        }
    }

    // Toggle switch active knob must use accent_ink (dark on bright teal/yellow)
    let teal_tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000");
    assert_eq!(teal_tok.accent_ink, (16, 16, 16));
    let mut surf = ShmSurface::new_offscreen(60, 30);
    surf.clear(teal_tok.card);
    draw_toggle_switch(&mut surf, 4, 4, 44, 22, true, &teal_tok);
    let kx = (4 + 44 - 2 - 18 + 9) as usize;
    let ky = (4 + 2 + 9) as usize;
    let idx = (ky * surf.width() as usize + kx) * 4;
    let buf = surf.pixels();
    assert_eq!((buf[idx + 2], buf[idx + 1], buf[idx]), teal_tok.accent_ink);
}

#[test]
fn test_radius_px_and_mix_rgb() {
    assert_eq!(ModernTokens::radius_px(999, 100, 32, 2.0), 16);
    assert_eq!(ModernTokens::radius_px(12, 200, 100, 2.0), 24);
    assert_eq!(mix_rgb((0, 0, 0), (100, 200, 50), 0.5), (50, 100, 25));
}

#[test]
fn test_stroke_rounded_rect_all_four_edges_card_and_pill() {
    let bg = (0x06, 0x07, 0x09);
    let border = (0x38, 0x98, 0xff);
    let px_rgb = |surf: &ShmSurface, x: usize, y: usize| -> (u8, u8, u8, u8) {
        let idx = (y * surf.width() as usize + x) * 4;
        let buf = surf.pixels();
        (buf[idx + 2], buf[idx + 1], buf[idx], buf[idx + 3])
    };

    for (label, radius) in [("card (r=12)", 12), ("full pill (r=30)", 30)] {
        for thickness in [1, 2] {
            let mut surf = ShmSurface::new_offscreen(200, 60);
            surf.clear(bg);
            stroke_rounded_rect(&mut surf, 0, 0, 200, 60, radius, thickness, border);

            let checks = [
                ("top-center", 100usize, 0usize),
                ("bottom-center", 100, 59),
                ("left-center", 0, 30),
                ("right-center", 199, 30),
            ];
            for (edge, x, y) in checks {
                let (r, g, b, a) = px_rgb(&surf, x, y);
                assert_eq!(a, 255, "{label} t={thickness} {edge} ({x},{y}) alpha must be opaque");
                assert!(
                    r.abs_diff(border.0) <= 2
                        && g.abs_diff(border.1) <= 2
                        && b.abs_diff(border.2) <= 2,
                    "{label} t={thickness} {edge} ({x},{y}) expected border {border:?}, got ({r},{g},{b})"
                );
            }

            // Interior center must remain untouched background
            let (cr, cg, cb, ca) = px_rgb(&surf, 100, 30);
            assert_eq!(
                (cr, cg, cb, ca),
                (bg.0, bg.1, bg.2, 255),
                "{label} t={thickness} interior center must remain background"
            );
        }
    }
}

// ---- Reference (pre-optimisation) full-rect per-pixel SDF implementations ----
#[allow(clippy::too_many_arguments)]
fn ref_fill(surf: &mut ShmSurface, x: i32, y: i32, w: i32, h: i32, radius: i32, col: (u8, u8, u8), alpha: f32) {
    if w <= 0 || h <= 0 || alpha <= 0.001 {
        return;
    }
    let r = radius.clamp(0, (w.min(h) / 2).max(0));
    if r == 0 && alpha >= 0.999 {
        surf.fill_rect(x, y, w, h, col);
        return;
    }
    let sw = surf.width() as i32;
    let sh = surf.height() as i32;
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + w).min(sw), (y + h).min(sh));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let rf = r as f32;
    let (cx_l, cx_r) = (x as f32 + rf, (x + w) as f32 - rf);
    let (cy_t, cy_b) = (y as f32 + rf, (y + h) as f32 - rf);
    let buf = surf.pixels_mut();
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let dy = if fy < cy_t { cy_t - fy } else if fy > cy_b { fy - cy_b } else { 0.0 };
        let row_off = (py as usize) * (sw as usize) * 4;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let dx = if fx < cx_l { cx_l - fx } else if fx > cx_r { fx - cx_r } else { 0.0 };
            let cov = if dx == 0.0 || dy == 0.0 {
                1.0
            } else {
                let d = (dx * dx + dy * dy).sqrt();
                (rf + 0.5 - d).clamp(0.0, 1.0)
            };
            if cov > 0.001 {
                blend_px(buf, row_off + (px as usize) * 4, col, cov * alpha);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ref_stroke(surf: &mut ShmSurface, x: i32, y: i32, w: i32, h: i32, radius: i32, thickness: i32, col: (u8, u8, u8)) {
    if w <= 0 || h <= 0 || thickness <= 0 {
        return;
    }
    let r = radius.clamp(0, (w.min(h) / 2).max(0));
    if r == 0 {
        surf.stroke_rect(x, y, w, h, thickness, col);
        return;
    }
    let sw = surf.width() as i32;
    let sh = surf.height() as i32;
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + w).min(sw), (y + h).min(sh));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let t = thickness as f32;
    let rf = r as f32;
    let cx = x as f32 + (w as f32) * 0.5;
    let cy = y as f32 + (h as f32) * 0.5;
    let hx = (w as f32) * 0.5 - rf;
    let hy = (h as f32) * 0.5 - rf;
    let buf = surf.pixels_mut();
    for py in y0..y1 {
        let fy = (py as f32 + 0.5 - cy).abs();
        let qy = (fy - hy).max(0.0);
        let row_off = (py as usize) * (sw as usize) * 4;
        for px in x0..x1 {
            let fx = (px as f32 + 0.5 - cx).abs();
            let qx = (fx - hx).max(0.0);
            let sd = (qx * qx + qy * qy).sqrt() + (fx - hx).max(fy - hy).min(0.0) - rf;
            let cov = (0.5 - sd).clamp(0.0, 1.0).min((sd + t + 0.5).clamp(0.0, 1.0));
            if cov > 0.001 {
                blend_px(buf, row_off + (px as usize) * 4, col, cov);
            }
        }
    }
}

fn rect_cases() -> Vec<(i32, i32, i32, i32, i32)> {
    // (x, y, w, h, r) incl. r=0, w<2r, h<2r, odd sizes, partial / full clipping
    vec![
        (4, 4, 80, 40, 12),
        (3, 5, 81, 39, 24),
        (0, 0, 120, 70, 0),
        (10, 10, 20, 60, 30),
        (10, 10, 60, 15, 30),
        (7, 9, 1, 1, 5),
        (7, 9, 2, 3, 1),
        (-15, -9, 70, 50, 14),
        (90, 50, 60, 40, 999),
        (20, 20, 33, 33, 16),
        (200, 200, 10, 10, 3),
    ]
}

fn noisy_surface() -> ShmSurface {
    let mut s = ShmSurface::new_offscreen(130, 80);
    let buf = s.pixels_mut();
    for (i, b) in buf.iter_mut().enumerate() {
        *b = if i % 4 == 3 { 255 } else { (i * 37 % 251) as u8 };
    }
    s
}

#[test]
fn test_fast_fill_rounded_rect_matches_reference_bit_for_bit() {
    let col = (0x38, 0x98, 0xff);
    for (x, y, w, h, r) in rect_cases() {
        for alpha in [1.0f32, 0.999_5, 0.6, 0.25, 0.0005] {
            let mut fast = noisy_surface();
            let mut reference = noisy_surface();
            fill_rounded_rect_alpha(&mut fast, x, y, w, h, r, col, alpha);
            ref_fill(&mut reference, x, y, w, h, r, col, alpha);
            assert!(
                fast.pixels() == reference.pixels(),
                "fill mismatch for rect ({x},{y},{w},{h}) r={r} alpha={alpha}"
            );
        }
    }
}

#[test]
fn test_fast_stroke_rounded_rect_matches_reference_bit_for_bit() {
    let col = (0xc3, 0xca, 0xd8);
    for (x, y, w, h, r) in rect_cases() {
        for t in [1, 2, 3, 7, 40] {
            let mut fast = noisy_surface();
            let mut reference = noisy_surface();
            stroke_rounded_rect(&mut fast, x, y, w, h, r, t, col);
            ref_stroke(&mut reference, x, y, w, h, r, t, col);
            assert!(
                fast.pixels() == reference.pixels(),
                "stroke mismatch for rect ({x},{y},{w},{h}) r={r} t={t}"
            );
        }
    }
}

#[test]
fn test_fill_rounded_rect_corner_and_interior_pixels() {
    let bg = (0, 0, 0);
    let col = (200, 100, 50);
    let px = |s: &ShmSurface, x: usize, y: usize| {
        let i = (y * s.width() as usize + x) * 4;
        let b = s.pixels();
        (b[i + 2], b[i + 1], b[i])
    };
    let mut s = ShmSurface::new_offscreen(100, 60);
    s.clear(bg);
    fill_rounded_rect(&mut s, 10, 10, 80, 40, 12, col);
    assert_eq!(px(&s, 50, 30), col, "interior solid");
    assert_eq!(px(&s, 50, 10), col, "top edge middle solid");
    assert_eq!(px(&s, 10, 30), col, "left edge middle solid");
    assert_eq!(px(&s, 10, 10), bg, "outer corner pixel stays background");
    assert_eq!(px(&s, 89, 49), bg, "bottom-right corner pixel stays background");
    let (r, _, _) = px(&s, 13, 13);
    assert!(r > 0 && r <= 200, "corner arc pixel is anti-aliased / covered");

    // Half-transparent interior blends 50/50
    let mut s2 = ShmSurface::new_offscreen(100, 60);
    s2.clear(bg);
    fill_rounded_rect_alpha(&mut s2, 10, 10, 80, 40, 12, col, 0.5);
    assert_eq!(px(&s2, 50, 30), (100, 50, 25));
}

#[test]
fn test_toggle_off_knob_light_and_dark() {
    for is_light in [true, false] {
        let tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, is_light, "#000000");
        let knob = toggle_off_knob(&tok);
        let ratio = theme::contrast_ratio_rgb(knob, tok.border_strong);
        assert!(ratio >= 3.0, "light={is_light}: off knob vs track contrast {ratio:.2} < 3");
        if is_light {
            assert_ne!(knob, (0, 0, 0));
            assert_ne!(knob, (16, 16, 16), "light off knob must not be harsh black ink");
            assert_ne!(knob, tok.accent_ink, "off knob distinguishable from on knob");
            let lum = |c: (u8, u8, u8)| c.0 as u32 + c.1 as u32 + c.2 as u32;
            assert!(lum(knob) > 3 * 48, "light off knob is a neutral grey, not black");
        } else {
            assert_eq!(knob, (255, 255, 255));
        }

        // Rendered knob center uses that colour on the off-track
        let mut surf = ShmSurface::new_offscreen(60, 30);
        surf.clear(tok.card);
        draw_toggle_switch(&mut surf, 4, 4, 44, 22, false, &tok);
        let (kx, ky) = ((4 + 2 + 9) as usize, (4 + 2 + 9) as usize);
        let idx = (ky * surf.width() as usize + kx) * 4;
        let b = surf.pixels();
        assert_eq!((b[idx + 2], b[idx + 1], b[idx]), knob);
        // Track pixel between knob and right end is the off-track colour
        let tx = (4 + 44 - 8) as usize;
        let tidx = (ky * surf.width() as usize + tx) * 4;
        assert_eq!((b[tidx + 2], b[tidx + 1], b[tidx]), tok.border_strong);
    }
}

#[test]
fn test_apply_overrides_all_builtin_themes_polarity_and_wcag() {
    use crate::themes_gallery::{all_themes, find_theme};

    let px = |s: &ShmSurface, x: i32, y: i32| {
        let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
        let b = s.pixels();
        (b[i + 2], b[i + 1], b[i])
    };

    for preset in all_themes() {
        let full_map = preset.modern_colors_map();
        assert!(full_map.contains_key("key_num"), "{} missing key_num", preset.id);
        assert!(full_map.contains_key("key_op"), "{} missing key_op", preset.id);

        let mut legacy_map = full_map.clone();
        legacy_map.remove("key_num");
        legacy_map.remove("key_op");

        let native_light = !preset.dark_mode;
        for (kind, map) in [("full", &full_map), ("legacy9", &legacy_map)] {
            let mut tok =
                ModernTokens::for_palette(preset.modern_palette_id(), native_light, preset.accent_hex);
            tok.apply_overrides(map);

            assert_eq!(tok.canvas, preset.surface_bg, "{} {kind} canvas", preset.id);
            assert_eq!(tok.card, preset.card_bg, "{} {kind} card", preset.id);
            assert_eq!(tok.text, preset.text_fg, "{} {kind} text", preset.id);
            assert!(
                theme::contrast_ratio_rgb(tok.text, tok.card) >= 4.5,
                "{} {kind} text/card",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.text, tok.canvas) >= 4.5,
                "{} {kind} text/canvas",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.text, tok.key_num) >= 4.5,
                "{} {kind} text/key_num",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.text, tok.key_op) >= 4.5,
                "{} {kind} text/key_op",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.muted, tok.card) >= 3.2,
                "{} {kind} muted/card",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.accent, tok.card) >= 3.5,
                "{} {kind} accent/card",
                preset.id
            );
            assert!(
                theme::contrast_ratio_rgb(tok.accent, tok.canvas) >= 3.5,
                "{} {kind} accent/canvas",
                preset.id
            );

            // Flip polarity (per-app Light/Dark toggle overriding theme.json) must NEVER hybridize!
            let base_flipped =
                ModernTokens::for_palette(preset.modern_palette_id(), !native_light, preset.accent_hex);
            let mut flipped = base_flipped;
            flipped.apply_overrides(map);
            assert_eq!(flipped.canvas, base_flipped.canvas, "{} flipped canvas", preset.id);
            assert_eq!(flipped.card, base_flipped.card, "{} flipped card", preset.id);
            assert_eq!(flipped.text, base_flipped.text, "{} flipped text", preset.id);
            assert_eq!(flipped.key_num, base_flipped.key_num, "{} flipped key_num", preset.id);
            assert_eq!(flipped.key_op, base_flipped.key_op, "{} flipped key_op", preset.id);
        }
    }

    // Partial light override (only canvas + text, no key_num/key_op/card2) must auto-derive cleanly
    let mut partial_light = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#c85a32");
    let mut part = serde_json::Map::new();
    part.insert("canvas".into(), serde_json::json!("#faf5eb"));
    part.insert("card".into(), serde_json::json!("#fffdf8"));
    part.insert("text".into(), serde_json::json!("#2c241e"));
    part.insert("key_num".into(), serde_json::json!("#101218")); // opposite polarity must be rejected!
    partial_light.apply_overrides(&part);
    assert_eq!(partial_light.canvas, (0xfa, 0xf5, 0xeb));
    assert_eq!(partial_light.key_num, partial_light.card);
    assert!(theme::relative_luminance_rgb(partial_light.key_op) >= 0.45);
    assert!(theme::contrast_ratio_rgb(partial_light.text, partial_light.key_num) >= 4.5);
    assert!(theme::contrast_ratio_rgb(partial_light.text, partial_light.key_op) >= 4.5);

    // Warm Cream Calculator scenario regression: Dark button polarity stays pure dark
    let warm = find_theme("warm-cream").unwrap();
    let warm_map = warm.modern_colors_map();
    let mut dark_calc = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, warm.accent_hex);
    dark_calc.apply_overrides(&warm_map);
    assert!(theme::relative_luminance_rgb(dark_calc.card) < 0.2);
    assert!(theme::relative_luminance_rgb(dark_calc.key_num) < 0.2);
    assert!(theme::contrast_ratio_rgb(dark_calc.text, dark_calc.key_num) >= 12.0);

    // 200% HiDPI draw_card must NOT emit a flat top grey specular shelf at y + bw
    let tok_dark = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#3898ff");
    let mut s = ShmSurface::new_offscreen(240, 120);
    s.clear(tok_dark.canvas);
    draw_card(&mut s, 10, 10, 220, 100, 2.0, &tok_dark);
    let bw = 2;
    assert_eq!(px(&s, 120, 10), tok_dark.border, "top edge is border");
    assert_eq!(px(&s, 120, 10 + bw), tok_dark.card, "no top specular shelf inside dark card");
    assert_eq!(px(&s, 120, 10 + bw + 2), tok_dark.card);

    // Border contrast & polarity guard rejects invisible/wrong-polarity border overrides
    let mut bad_dark = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#3898ff");
    let mut bmap = serde_json::Map::new();
    bmap.insert("border".into(), serde_json::json!("#ffffff")); // wrong polarity on dark
    bmap.insert("border_strong".into(), serde_json::json!("#12151c")); // identical to card
    bad_dark.apply_overrides(&bmap);
    assert_ne!(bad_dark.border, (255, 255, 255));
    assert_eq!(bad_dark.border, mix_rgb(bad_dark.card, bad_dark.text, 0.16));
    assert_eq!(bad_dark.border_strong, mix_rgb(bad_dark.card, bad_dark.text, 0.28));

    // ModernTokens::current reads cached theme.json across repeated calls and invalidates on write
    let _env_guard = crate::theme::lock_theme_env_for_test();
    let tmp_dir = std::env::temp_dir().join(format!("thanksos-modern-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let theme_p = tmp_dir.join("theme.json");
    std::fs::write(
        &theme_p,
        r##"{"apps":"dark","shell":"dark","accent":"#3898ff","modern_palette":"oled_obsidian"}"##,
    )
    .unwrap();
    let prev_f = std::env::var_os("THANKSOS_SHELL_THEME_FILE");
    unsafe {
        std::env::set_var("THANKSOS_SHELL_THEME_FILE", &theme_p);
    }
    let t1 = ModernTokens::current(ThemeTarget::Apps);
    let t2 = ModernTokens::current(ThemeTarget::Apps);
    assert_eq!(t1, t2);
    assert_eq!(t1.canvas, (0x0b, 0x0c, 0x0f));
    std::fs::write(
        &theme_p,
        r##"{"apps":"light","shell":"dark","accent":"#ff6600","modern_palette":"titanium_neon","modern_colors":{"border_strong":"#000000"}}"##,
    )
    .unwrap();
    let t3 = ModernTokens::current(ThemeTarget::Apps);
    assert!(t3.is_light);
    assert_ne!(t3.border_strong, (0, 0, 0), "pitch-black border rejected in light mode");
    match prev_f {
        Some(v) => unsafe { std::env::set_var("THANKSOS_SHELL_THEME_FILE", v) },
        None => unsafe { std::env::remove_var("THANKSOS_SHELL_THEME_FILE") },
    }
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
