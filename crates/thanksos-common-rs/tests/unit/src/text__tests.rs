// Tests moved from src/text.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;

#[test]
fn test_hard_pixel_mode_zero_grey_pixels() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);
    let sample = "Hello World 0123456789 Oeg";
    let layout = eng.layout_line(sample, 12.0, 2.0, FontRole::UiRegular);
    assert!(layout.width_phys > 50);

    let mut total_ink = 0usize;
    for g in &layout.glyphs {
        let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
        for &a in rg.alpha.iter() {
            assert!(
                a == 0 || a == 255,
                "HardPixel mode must emit strictly 0 or 255 alpha, got {a} on '{}'",
                g.ch
            );
            if a == 255 {
                total_ink += 1;
            }
        }
    }
    assert!(total_ink > 100, "expected visible ink pixels");
}

#[test]
fn test_smooth_mode_has_antialiased_levels() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::Smooth);
    let layout = eng.layout_line("Hello OegQ8", 12.0, 2.0, FontRole::UiRegular);
    let mut levels = HashSet::new();
    for g in &layout.glyphs {
        let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
        for &a in rg.alpha.iter() {
            levels.insert(a);
        }
    }
    assert!(
        levels.len() > 10,
        "Smooth mode should produce >10 distinct alpha levels, got {}",
        levels.len()
    );
}

#[test]
fn test_ukrainian_cyrillic_renders_without_tofu() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);
    let text = "Привіт є і ї ґ Є І Ї Ґ";
    let layout = eng.layout_line(text, 12.0, 2.0, FontRole::UiRegular);
    let mut ink = 0usize;
    for g in &layout.glyphs {
        if !g.ch.is_whitespace() {
            assert_ne!(g.glyph_id, 0, "Cyrillic char '{}' fell back to tofu", g.ch);
            let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
            ink += rg.alpha.iter().filter(|&&a| a > 0).count();
        }
    }
    assert!(ink > 100, "Ukrainian Cyrillic string must draw visible ink");
}

#[test]
fn test_cjk_fallback_lazy_and_renders_without_tofu() {
    assert!(is_cjk_char('日') && is_cjk_char('本') && is_cjk_char('か') && is_cjk_char('한'));
    assert!(!is_cjk_char('A') && !is_cjk_char('ґ') && !is_cjk_char('Ї') && !is_cjk_char(' '));

    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);
    // ASCII + Ukrainian Cyrillic never touch the CJK face.
    let _ = eng.layout_line("Hello Привіт ґ", 12.0, 2.0, FontRole::UiRegular);
    assert!(eng.cjk_face.is_none(), "CJK fallback must stay lazy for Latin/Cyrillic");

    let Some(path) = resolve_cjk_font_path() else {
        eprintln!("no CJK font installed; skipping glyph check");
        return;
    };
    assert!(path.exists(), "resolved CJK font must exist: {}", path.display());
    let layout = eng.layout_line("日本", 12.0, 2.0, FontRole::UiRegular);
    assert!(eng.cjk_fallback_loaded());
    for g in &layout.glyphs {
        assert_ne!(g.glyph_id, 0, "CJK char '{}' fell back to tofu", g.ch);
        let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
        assert!(rg.alpha.iter().any(|&a| a > 0), "CJK char '{}' must draw ink", g.ch);
    }
}

#[test]
fn test_find_font_file_in_prefers_name_order() {
    let dir = std::env::temp_dir().join(format!("thanksos-cjk-scan-{}", std::process::id()));
    let sub = dir.join("a/b");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(dir.join("DroidSansFallbackFull.ttf"), b"x").unwrap();
    std::fs::write(sub.join("NotoSansCJK-Regular.ttc"), b"x").unwrap();
    let got = find_font_file_in(std::slice::from_ref(&dir), &CJK_FALLBACK_FILES).unwrap();
    assert_eq!(got.file_name().unwrap(), "NotoSansCJK-Regular.ttc");
    assert!(find_font_file_in(&[dir.join("missing")], &CJK_FALLBACK_FILES).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_hidpi_physical_pixel_layout_and_hinted_width() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);
    let layout = eng.layout_line(
        "AVATAR iii mmm 1234567890 Firefox Terminal",
        12.0,
        2.0,
        FontRole::UiRegular,
    );
    let mut has_half_logical = false;
    for g in &layout.glyphs {
        // Every logical x at scale=2.0 must be an exact multiple of 0.5
        let doubled = g.x_logical * 2.0;
        assert!(
            (doubled - doubled.round()).abs() < 1e-4,
            "logical x {} is not a multiple of 0.5",
            g.x_logical
        );
        if (g.x_logical.fract().abs() - 0.5).abs() < 1e-4 {
            has_half_logical = true;
        }
        // Hinted line width must cover every glyph's right ink edge
        let right_ink = g.x_phys + g.left_phys + g.width_phys as i32;
        assert!(
            layout.width_phys >= right_ink,
            "hinted width {} < glyph '{}' right edge {}",
            layout.width_phys,
            g.ch,
            right_ink
        );
    }
    assert!(
        has_half_logical,
        "expected at least one glyph to land on a .5 logical coordinate at 2x HiDPI"
    );
}

#[test]
fn test_ui_font_prefers_arial_or_liberation_never_unhinted_noto() {
    let (ui_reg, _ui_bold, mono, _fb) = resolve_font_paths(None);
    let ui_p = ui_reg.expect("ui regular font must resolve");
    let ui_name = ui_p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    assert!(
        ui_name.contains("arial") || ui_name.contains("liberation") || ui_name.contains("arimo"),
        "expected hand-hinted Arial / Liberation Sans / Arimo, got {}",
        ui_p.display()
    );
    if let Some(mp) = mono {
        let mname = mp.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        assert!(
            !mname.contains("dejavusansmono"),
            "mono role must not default to dotted-zero DejaVuSansMono, got {}",
            mp.display()
        );
    }
}

#[test]
fn test_mode_switch_preserves_cache_and_arc_alpha_is_shared() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);
    let l1 = eng.layout_line("ABC", 12.0, 2.0, FontRole::UiRegular);
    let n_hard = eng.cache_len();
    assert!(n_hard >= 3);

    // Switching mode does NOT flush cached HardPixel bitmaps; Smooth adds its own keys.
    eng.set_mode(TextMode::Smooth);
    assert_eq!(eng.cache_len(), n_hard);
    let l2 = eng.layout_line("ABC", 12.0, 2.0, FontRole::UiRegular);
    assert!(eng.cache_len() >= n_hard * 2);

    // Arc<[u8]> shares the underlying allocation on repeated lookups.
    let g_a = eng.rasterize_cached(l2.glyphs[0].face_idx, l2.glyphs[0].glyph_id, l2.phys_px);
    let g_b = eng.rasterize_cached(l2.glyphs[0].face_idx, l2.glyphs[0].glyph_id, l2.phys_px);
    assert!(Arc::ptr_eq(&g_a.alpha, &g_b.alpha));

    eng.set_mode(TextMode::HardPixel);
    let g_hard = eng.rasterize_cached(l1.glyphs[0].face_idx, l1.glyphs[0].glyph_id, l1.phys_px);
    assert!(g_hard.alpha.iter().all(|&a| a == 0 || a == 255));
    assert_eq!(GLYPH_CACHE_CAP, 2048);
}

#[test]
fn test_world_scripts_dynamic_fallback_zero_tofu_and_lazy_overhead() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    eng.set_mode(TextMode::HardPixel);

    // Latin + Ukrainian Cyrillic must NEVER trigger lazy dynamic Fontconfig or HarfBuzz.
    let _ = eng.layout_line("Hello Привіт є і ї ґ 1234", 12.0, 2.0, FontRole::UiRegular);
    assert!(eng.fc_cache.is_none(), "dynamic fontconfig must stay lazy for Latin/Cyrillic");
    assert!(eng.hb.is_none(), "HarfBuzz must stay lazy for Latin/Cyrillic");

    let scripts = [
        ("Tamil", "தமிழ் · அமைப்புகள் · மொழி · பயன்படுத்து"),
        ("Punjabi", "ਪੰਜਾਬੀ · Punjabi"),
        ("Gujarati", "ગુજરાતી · Gujarati"),
        ("Marathi", "मराठी · Marathi"),
        ("Telugu", "తెలుగు · Telugu"),
        ("Kannada", "ಕನ್ನಡ · Kannada"),
        ("Malayalam", "മലയാളം · Malayalam"),
        ("Odia", "ଓଡ଼ିଆ · Odia"),
        ("Bengali", "বাংলা · Bengali"),
        ("Thai", "ไทย · Thai"),
        ("Georgian", "ქართული · Georgian"),
        ("Armenian", "Հայերեն · Armenian"),
        ("Hebrew", "עברית · Hebrew"),
        ("Persian", "فارسی · Persian"),
        ("Arabic", "العربية · Arabic"),
    ];

    for (label, sample) in scripts {
        for role in [FontRole::UiRegular, FontRole::UiBold] {
            let layout = eng.layout_line(sample, 13.0, 2.0, role);
            assert!(
                layout.width_phys > 20,
                "{label} ({role:?}) rendered zero width"
            );
            let mut ink = 0usize;
            for g in &layout.glyphs {
                if !g.ch.is_whitespace() {
                    assert_ne!(
                        g.glyph_id, 0,
                        "{label} ({role:?}) char '{}' (U+{:04X}) fell back to tofu",
                        g.ch, g.ch as u32
                    );
                }
                let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
                ink += rg.alpha.iter().filter(|&&a| a > 0).count();
            }
            assert!(ink > 30, "{label} ({role:?}) drew insufficient ink ({ink})");
        }
    }

    // Verify Persian RTL visual ordering: in "فارسی · Persian", HarfBuzz emits visual
    // glyphs left-to-right starting with the last logical letter ('ی') before 'ف',
    // followed by 'P' of "Persian" to the right.
    let persian = eng.layout_line("فارسی · Persian", 13.0, 2.0, FontRole::UiRegular);
    let pos_yeh = persian.glyphs.iter().find(|g| g.ch == 'ی').map(|g| g.x_phys);
    let pos_feh = persian.glyphs.iter().find(|g| g.ch == 'ف').map(|g| g.x_phys);
    let pos_p = persian.glyphs.iter().find(|g| g.ch == 'P').map(|g| g.x_phys);
    if let (Some(xy), Some(xf), Some(xp)) = (pos_yeh, pos_feh, pos_p) {
        assert!(
            xy < xf && xf < xp,
            "expected visual RTL order ی({xy}) < ف({xf}) < P({xp})"
        );
    }

    // Verify cluster-safe elision on Tamil & Persian strings never panics and fits budget.
    for s in ["தமிழ் அமைப்புகள் பயன்படுத்து", "فارسی · Persian Language"] {
        let el = eng.elide_right(s, 140, 13.0, 2.0, FontRole::UiRegular);
        assert!(el.ends_with('…'), "expected ellipsis on {el:?}");
        assert!(
            eng.measure_width(&el, 13.0, 2.0, FontRole::UiRegular) <= 144,
            "elided complex string exceeded budget: {el:?}"
        );
    }

    // Verify ALL 111 catalog languages render their native name with ZERO tofu boxes!
    for lang in crate::i18n::LOCALES {
        let layout = eng.layout_line(lang.native_name, 13.0, 2.0, FontRole::UiRegular);
        assert!(layout.width_phys > 0, "empty layout for {} ({})", lang.code, lang.english_name);
        for g in &layout.glyphs {
            if !g.ch.is_whitespace() && !matches!(g.ch, '\u{200C}' | '\u{200D}') {
                assert_ne!(
                    g.glyph_id, 0,
                    "Language {} ({}) native name {:?} had tofu on '{}' (U+{:04X})",
                    lang.code, lang.english_name, lang.native_name, g.ch, g.ch as u32
                );
            }
        }
    }

    // Optional visual verification dump when THANKSOS_TEXT_PREVIEW_PPM is set.
    if let Ok(out_path) = std::env::var("THANKSOS_TEXT_PREVIEW_PPM") {
        let w: u32 = 1320;
        let lines = [
            (FontRole::UiRegular, "தமிழ் · Tamil — அமைப்புகள் · மொழி · பயன்படுத்து"),
            (FontRole::UiBold, "Live shell preview: தமிழ் (Tamil)"),
            (FontRole::UiRegular, "ਪੰਜਾਬੀ · Punjabi  |  ગુજરાતી · Gujarati  |  मराठी · Marathi"),
            (FontRole::UiRegular, "తెలుగు · Telugu  |  ಕನ್ನಡ · Kannada  |  മലയാളം · Malayalam"),
            (FontRole::UiRegular, "ଓଡ଼ିଆ · Odia  |  বাংলা · Bengali  |  ไทย · Thai  |  ქართული · Georgian"),
            (FontRole::UiRegular, "नेपाली · Nepali  |  සිංහල · Sinhala  |  မြန်မာ · Burmese  |  ខ្មែរ · Khmer"),
            (FontRole::UiRegular, "فارسی · Persian  |  العربية · Arabic  |  עברית · Hebrew"),
            (FontRole::UiBold, "العربية · إعدادات النظام · اللغة · لوحة المفاتيح"),
            (FontRole::UiRegular, "简体中文 · 日本語 · 한국어 · Українська (є і ї ґ)"),
        ];
        let row_h: u32 = 52;
        let h: u32 = 24 + (lines.len() as u32) * row_h;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for px in buf.as_chunks_mut::<4>().0 {
            px[0] = 0x18;
            px[1] = 0x18;
            px[2] = 0x18;
            px[3] = 0xFF;
        }
        eng.set_mode(TextMode::HardPixel);
        for (i, (role, line)) in lines.iter().enumerate() {
            let by = 48 + (i as i32) * (row_h as i32);
            eng.draw_line_bgra(&mut buf, w, h, 24, by, (w - 24) as i32, line, 13.5, 2.0, *role, (240, 240, 240));
        }
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        ppm.reserve((w * h * 3) as usize);
        for px in buf.as_chunks::<4>().0 {
            ppm.push(px[2]);
            ppm.push(px[1]);
            ppm.push(px[0]);
        }
        let _ = std::fs::write(&out_path, ppm);
    }
}

#[test]
fn test_color_emoji_fixed_strike_no_blank_gaps_and_zero_width_vs16() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    for mode in [TextMode::HardPixel, TextMode::Smooth] {
        eng.set_mode(mode);
        let sample = "🚀 Launch 🏗️ Build 🔥 Hot 👨‍💻 Dev";
        let layout = eng.layout_line(sample, 13.0, 2.0, FontRole::UiRegular);
        assert!(layout.width_phys > 100, "emoji line must have positive width");

        // Variation selector U+FE0F must NEVER create phantom advance or tofu width.
        for g in &layout.glyphs {
            if g.ch == '\u{FE0F}' {
                assert_eq!(g.advance_phys, 0, "U+FE0F must have zero advance");
                assert_eq!(g.width_phys, 0, "U+FE0F must have zero ink width");
            }
        }

        // Every color emoji in the string must render visible pixels (zero blank gaps)
        // when an emoji font is installed, with reasonable scaled advance (~phys_px, not 136px!).
        let emoji_chars = ['🚀', '🏗', '🔥'];
        let mut drew_color = 0usize;
        for ec in emoji_chars {
            let g = layout
                .glyphs
                .iter()
                .find(|g| g.ch == ec)
                .unwrap_or_else(|| panic!("expected glyph entry for '{ec}'"));
            assert!(
                g.advance_phys > 0 && g.advance_phys <= (layout.phys_px as i32) * 2,
                "emoji '{ec}' advance {} out of scaled range for phys_px={}",
                g.advance_phys,
                layout.phys_px
            );
            let rg = eng.rasterize_cached(g.face_idx, g.glyph_id, layout.phys_px);
            let ink = rg.alpha.iter().filter(|&&a| a > 0).count();
            assert!(
                ink > 20,
                "emoji '{ec}' ({mode:?}) rendered blank gap (ink={ink}, w={}, h={})",
                rg.width,
                rg.height
            );
            if rg.bgra.is_some() {
                drew_color += 1;
            }
        }
        assert!(
            drew_color > 0,
            "expected at least one FT_PIXEL_MODE_BGRA color emoji glyph on system with NotoColorEmoji"
        );

        // Render to a BGRA buffer and verify non-background colored pixels are written!
        let bw = (layout.width_phys + 40).max(200) as u32;
        let bh = 64u32;
        let mut buf = vec![0x20u8; (bw * bh * 4) as usize];
        for px in buf.as_chunks_mut::<4>().0 {
            px[3] = 0xFF;
        }
        eng.draw_line_bgra(
            &mut buf,
            bw,
            bh,
            10,
            42,
            bw as i32,
            "🚀🔥",
            13.0,
            2.0,
            FontRole::UiRegular,
            (0x20, 0x20, 0x20), // same as background so monochrome fallback would be invisible
        );
        let colorful = buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] != px[1] || px[1] != px[2])
            .count();
        assert!(
            colorful > 30,
            "draw_line_bgra ({mode:?}) must blend color emoji pixels (got {colorful} chromatic px)"
        );

        // Simple-path (no ZWJ) VS-16 check: U+FE0F has 0 advance and zero ink width.
        let simple = eng.layout_line("🏗️ Build 🚀", 13.0, 2.0, FontRole::UiRegular);
        for g in &simple.glyphs {
            if g.ch == '\u{FE0F}' {
                assert_eq!(g.advance_phys, 0, "simple-path U+FE0F must have zero advance");
                assert_eq!(g.width_phys, 0, "simple-path U+FE0F must have zero ink width");
            }
        }
        let el = eng.elide_right("🏗️ Build 🚀 Launch", 120, 13.0, 2.0, FontRole::UiRegular);
        assert!(el.ends_with('…'), "emoji elision should end with ellipsis: {el:?}");
    }
}

#[test]
fn test_optical_baseline_and_caret_rect_200_percent() {
    let mut eng = TextEngine::new(None).expect("libfreetype + libfontconfig available");
    for mode in [TextMode::HardPixel, TextMode::Smooth] {
        eng.set_mode(mode);
        let box_top = 30i32;
        let box_h = 82i32; // 41 lpx at 200%
        let by = eng.optical_baseline_y(box_top, box_h, 15.0, 2.0, FontRole::UiRegular);

        let bw = 120u32;
        let bh = 140u32;
        for ch_s in ["x", "e"] {
            let mut buf = vec![0u8; (bw * bh * 4) as usize];
            eng.draw_line_bgra(
                &mut buf,
                bw,
                bh,
                16,
                by,
                bw as i32,
                ch_s,
                15.0,
                2.0,
                FontRole::UiRegular,
                (255, 255, 255),
            );
            let mut min_y = i32::MAX;
            let mut max_y = i32::MIN;
            for y in 0..bh as i32 {
                for x in 0..bw as i32 {
                    let off = ((y as u32 * bw + x as u32) * 4) as usize;
                    if buf[off] > 0 || buf[off + 1] > 0 || buf[off + 2] > 0 {
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            assert!(min_y <= max_y, "glyph '{ch_s}' must render ink");
            let top_gap = min_y - box_top;
            let bot_gap = (box_top + box_h - 1) - max_y;
            assert!(
                (top_gap - bot_gap).abs() <= 1,
                "mode={mode:?} '{ch_s}' top_gap={top_gap} bot_gap={bot_gap} (min_y={min_y}, max_y={max_y})"
            );
        }

        let cap_h = eng.cap_height_phys(15.0, 2.0, FontRole::UiRegular);
        let (cy, ch) = caret_rect(by, cap_h);
        assert!(ch >= cap_h && (ch as f32) <= (cap_h as f32) * 1.4, "cap_h={cap_h} ch={ch}");
        assert!(cy < by - cap_h + 1 && cy + ch > by - 1, "caret [{cy}..{}) must bracket cap", cy + ch);
    }
}
