// Tests moved from src/render.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::model::{COMPACT_METRICS, FULL_METRICS};

#[test]
fn test_span_inside_keeps_icon_of_partly_scrolled_row() {
    // List band 46..602; a 62 px Best row scrolled so it starts 44 px above the band:
    // the whole row is out of the band, but its centered 32 px icon (y+15..y+47) is not.
    let (lr_y, lr_h) = (46, 556);
    let row_y = 46 - 14;
    let row_h = 62;
    assert!(!span_inside(row_y, row_h, lr_y, lr_h), "row itself is clipped");
    assert!(span_inside(row_y + (row_h - 32) / 2, 32, lr_y, lr_h), "icon still fits");
    // Icon half out of the band stays hidden (no bleed over the tab strip)
    assert!(!span_inside(lr_y - 10, 32, lr_y, lr_h));
    // Bottom edge
    assert!(span_inside(lr_y + lr_h - 20, 20, lr_y, lr_h));
    assert!(!span_inside(lr_y + lr_h - 19, 20, lr_y, lr_h));
}

#[test]
fn test_panel_regions_classic_and_modern() {
    // Classic Full (bottom search bar): exact 1:1 classic geometry
    let cl = compute_panel_regions(790, 646, 371, LayoutMode::Full, FULL_METRICS, false, true, UiStyle::Classic);
    assert_eq!(cl.tabs_y, 0);
    assert_eq!(cl.tab_h, 46);
    assert_eq!((cl.box_rect.x, cl.box_rect.y, cl.box_rect.w, cl.box_rect.h), (0, 602, 790, 44));
    assert_eq!((cl.list_rect.x, cl.list_rect.y, cl.list_rect.w, cl.list_rect.h), (0, 46, 371, 556));
    assert_eq!((cl.pane_rect.x, cl.pane_rect.y, cl.pane_rect.w, cl.pane_rect.h), (371, 46, 419, 556));
    assert_eq!(cl.box_text_x, 46);

    // Modern Full: top inset rounded search bar + pill tabs below + inset inspector card
    let md = compute_panel_regions(790, 646, 371, LayoutMode::Full, FULL_METRICS, true, true, UiStyle::Modern);
    assert_eq!((md.box_rect.x, md.box_rect.y, md.box_rect.w, md.box_rect.h), (14, 14, 762, 42));
    assert!(md.tabs_y > md.box_rect.y + md.box_rect.h);
    assert!(md.list_rect.y > md.tabs_y + md.tab_h);
    assert!(md.pane_rect.x > md.list_rect.w);
    assert_eq!(md.pane_rect.x + md.pane_rect.w, 790 - 14);
    assert_eq!(md.box_text_x, 54);

    // Modern Compact without internal search box (Protocol P1 BOX mode / pill overlay mode)
    let mb = compute_panel_regions(440, 500, 440, LayoutMode::Compact, COMPACT_METRICS, true, false, UiStyle::Modern);
    assert_eq!(mb.box_rect.h, 0);
    assert_eq!(mb.tabs_y, 10);
    assert!(mb.list_rect.h > 400);

    // Classic Full without internal search box (pill overlay mode): zero duplicate bottom bar!
    let cb = compute_panel_regions(790, 602, 371, LayoutMode::Full, FULL_METRICS, false, false, UiStyle::Classic);
    assert_eq!(cb.box_rect.h, 0);
    assert_eq!(cb.tabs_y, 0);
    assert_eq!(cb.list_rect.y, 46);
    assert_eq!(cb.list_rect.h, 602 - 46);
}

#[test]
fn test_dark_mode_box_bg_contrast() {
    let th_dark = ThemeSnapshot {
        apps_mode: ThemeMode::Dark,
        shell_mode: ThemeMode::Dark,
        accent: "#000000".into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    let pal = Palette::from_snapshot(&th_dark, None);
    assert_eq!(pal.box_bg, (0x23, 0x27, 0x33));
    assert_eq!(pal.box_text, (0xff, 0xff, 0xff));
    // Crisp text & hint contrast against dark box_bg (WCAG AA >= 4.5)
    assert!(theme::contrast_ratio_rgb(pal.box_text, pal.box_bg) >= 12.0);
    assert!(theme::contrast_ratio_rgb(pal.box_hint, pal.box_bg) >= 4.5);
    assert!(theme::contrast_ratio_rgb(pal.box_glyph, pal.box_bg) >= 7.0);
    let focus_acc = theme::ensure_visible_on_bg(pal.accent, pal.box_bg, 3.5);
    assert!(theme::contrast_ratio_rgb(focus_acc, pal.box_bg) >= 3.5);

    // Light mode preserves crisp white box_bg & black text
    let pal_light = Palette::from_snapshot(&th_dark, Some(true));
    assert_eq!(pal_light.box_bg, (0xff, 0xff, 0xff));
    assert_eq!(pal_light.box_text, (0x00, 0x00, 0x00));
    assert!(theme::contrast_ratio_rgb(pal_light.box_text, pal_light.box_bg) >= 15.0);
}

fn flyout_pixels(style: UiStyle, light: bool) -> Option<(ShmSurface, Palette, ModernTokens)> {
    let mut text = TextEngine::new(None)?;
    let mut icons = IconLoader::new();
    let mut thumbs = crate::glyphs::ThumbCache::new(4);
    let th = ThemeSnapshot {
        apps_mode: if light { ThemeMode::Light } else { ThemeMode::Dark },
        shell_mode: if light { ThemeMode::Light } else { ThemeMode::Dark },
        accent: "#000000".into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    let status = crate::model::DaemonStatus::default();
    let snippets = HashMap::new();
    let (w, h, lw) = (760, 560, 380);
    let ctx = RenderCtx {
        w,
        h,
        lw,
        scale: 1.0,
        mode: LayoutMode::Full,
        expanded: true,
        box_top: true,
        has_box: true,
        metrics: FULL_METRICS,
        query: "",
        cur: 0,
        anchor: None,
        blink: false,
        cat: 0,
        rows: &[],
        sel: -1,
        tile: 0,
        scroll: 0,
        content_h: 0,
        dragging_scrollbar: false,
        selected_item: None,
        actions: &[],
        pane_focus: false,
        act_sel: 0,
        hover: None,
        home: None,
        status: &status,
        cfg_cap_on: false,
        snippets: &snippets,
        light_override: Some(light),
        ui_style: style,
        theme: &th,
        custom_colors: None,
    };
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let pal = Palette::from_snapshot(&th, Some(light));
    let tok = thanksos_ui::palette::tokens_for(
        thanksos_common_rs::modern_ui::ModernPaletteId::TitaniumNeon,
        light,
        "#000000",
    );
    render_flyout_with_tokens(&mut surf, &mut text, &mut icons, &mut thumbs, &ctx, &pal, &tok);
    Some((surf, pal, tok))
}

fn count_px(surf: &ShmSurface, col: (u8, u8, u8)) -> usize {
    surf.pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| (p[2], p[1], p[0]) == col)
        .count()
}

#[test]
fn test_modern_flyout_has_no_classic_grey_and_titanium_neon_surfaces() {
    for light in [false, true] {
        let Some((surf, pal, tok)) = flyout_pixels(UiStyle::Modern, light) else {
            return;
        };
        // Classic flat surfaces never leak into Modern.
        for c in [pal.bg, pal.pane, pal.hover, pal.sel, pal.tile, pal.edge, pal.line] {
            if c == tok.card || c == tok.canvas {
                continue; // Light white card can coincide with a Classic white.
            }
            assert!(count_px(&surf, c) < 40, "Classic grey {c:?} in Modern flyout (light={light})");
        }
        // Titanium Neon canvas fills the body; rounded corner is not the canvas.
        assert!(count_px(&surf, tok.canvas) > 10_000, "canvas missing (light={light})");
        let p = surf.pixels();
        assert_ne!((p[2], p[1], p[0]), tok.canvas, "flyout corner must be rounded off");
    }
}

#[test]
fn test_classic_flyout_unchanged_surfaces() {
    let Some((surf, pal, tok)) = flyout_pixels(UiStyle::Classic, false) else {
        return;
    };
    assert!(count_px(&surf, pal.bg) > 1_000, "Classic background must stay flat {:?}", pal.bg);
    assert_eq!(count_px(&surf, tok.canvas), 0, "no Titanium Neon in Classic");
    // Square bottom-right corner carries the 1 px Classic edge (no rounding, no mask).
    let (w, h) = (surf.width() as usize, surf.height() as usize);
    let i = ((h - 1) * w + (w - 1)) * 4;
    let p = surf.pixels();
    assert_eq!((p[i + 2], p[i + 1], p[i]), pal.edge, "Classic corner stays square");
}

#[test]
fn test_render_pill_overlay_offscreen_dark_and_light() {
    let mut surf = ShmSurface::new_offscreen(592, 68);
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let th_dark = ThemeSnapshot {
        apps_mode: ThemeMode::Dark,
        shell_mode: ThemeMode::Dark,
        accent: "#38bdf8".into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    let ctx_dark = PillRenderCtx {
        scale: 2.0,
        query: "terminal",
        cur: 8,
        anchor: Some(0),
        blink: true,
        pane_focus: false,
        light_override: Some(false),
        ui_style: UiStyle::Modern,
        theme: &th_dark,
        taskbar_bg_override: None,
        placeholder: "Type here to search",
        custom_colors: None,
    };
    render_pill_overlay(&mut surf, &mut text, &mut icons, &ctx_dark);
    // Corner pixel (0, 0) matches Modern Dark taskbar bar_bg (0x1c, 0x1c, 0x1c) in BGRA
    let px = surf.pixels();
    assert_eq!((px[2], px[1], px[0]), (0x1c, 0x1c, 0x1c));
    // Interior pixel near right edge inside the pill has dark pill surface (0x23, 0x27, 0x33)
    let idx = ((34usize * 592usize) + 520usize) * 4;
    assert_eq!((px[idx + 2], px[idx + 1], px[idx]), (0x23, 0x27, 0x33));

    // Light mode empty placeholder renders cleanly without panic
    let ctx_light = PillRenderCtx {
        query: "",
        cur: 0,
        anchor: None,
        light_override: Some(true),
        ..ctx_dark
    };
    render_pill_overlay(&mut surf, &mut text, &mut icons, &ctx_light);
    let px_l = surf.pixels();
    assert_eq!((px_l[2], px_l[1], px_l[0]), (0xee, 0xee, 0xee));
    assert_eq!((px_l[idx + 2], px_l[idx + 1], px_l[idx]), (0xff, 0xff, 0xff));
}

#[test]
fn test_classic_palette_secondary_text_contrast_dark_and_light() {
    // Secondary (dim) and tertiary (faint) row text stay legible on every row state.
    for light in [false, true] {
        let th = ThemeSnapshot {
            apps_mode: if light { ThemeMode::Light } else { ThemeMode::Dark },
            shell_mode: if light { ThemeMode::Light } else { ThemeMode::Dark },
            accent: "#38bdf8".into(),
            font_smoothing: theme::FontSmoothing::Off,
        };
        let pal = Palette::from_snapshot(&th, Some(light));
        for bg in [pal.bg, pal.pane, pal.hover, pal.sel, pal.tile] {
            assert!(theme::contrast_ratio_rgb(pal.dim, bg) >= 4.0, "dim on {bg:?} light={light}");
            assert!(theme::contrast_ratio_rgb(pal.faint, bg) >= 3.0, "faint on {bg:?} light={light}");
        }
        assert!(theme::contrast_ratio_rgb(pal.box_hint, pal.box_bg) >= 4.5);
    }
}

#[test]
fn test_render_pill_overlay_tiny_pill_never_panics() {
    // A short `--pill-rect` (h < 28 at 200 %) used to panic in the caret / selection clamp.
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let th = ThemeSnapshot {
        apps_mode: ThemeMode::Dark,
        shell_mode: ThemeMode::Dark,
        accent: "#38bdf8".into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    for (w, h) in [(1u32, 1u32), (8, 3), (200, 10), (200, 27), (40, 68)] {
        for style in [UiStyle::Modern, UiStyle::Classic] {
            let mut surf = ShmSurface::new_offscreen(w, h);
            let ctx = PillRenderCtx {
                scale: 2.0,
                query: "звіт budget",
                cur: 4,
                anchor: Some(0),
                blink: true,
                pane_focus: false,
                light_override: Some(false),
                ui_style: style,
                theme: &th,
                taskbar_bg_override: None,
                placeholder: "",
                custom_colors: None,
            };
            render_pill_overlay(&mut surf, &mut text, &mut icons, &ctx);
        }
    }
}

#[test]
fn test_warm_cream_and_pastel_modern_colors_harmony_flyout_and_pill() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let mut thumbs = crate::glyphs::ThumbCache::new(4);

    for preset_id in ["warm-cream", "latte-linen", "sakura-pastel", "sky-pastel"] {
        let preset = thanksos_common_rs::themes_gallery::find_theme(preset_id).unwrap();
        let overrides = preset.modern_colors_map();
        let tok = resolve_modern_tokens(true, preset.accent_hex, Some(&overrides));
        assert_eq!(tok.canvas, preset.surface_bg, "{preset_id} canvas");
        assert_eq!(tok.card, preset.card_bg, "{preset_id} card");
        assert_eq!(tok.text, preset.text_fg, "{preset_id} text");
        assert!(
            theme::contrast_ratio_rgb(tok.text, tok.card) >= 4.5,
            "{preset_id} text contrast"
        );
        assert!(
            theme::contrast_ratio_rgb(tok.accent, tok.card) >= 3.5,
            "{preset_id} accent contrast"
        );

        // Full flyout renders with Warm Cream / Pastel canvas & card pixels!
        let th = ThemeSnapshot {
            apps_mode: ThemeMode::Light,
            shell_mode: ThemeMode::Light,
            accent: preset.accent_hex.into(),
            font_smoothing: theme::FontSmoothing::Off,
        };
        let status = DaemonStatus::default();
        let snippets = HashMap::new();
        let (w, h, lw) = (760, 560, 380);
        let ctx = RenderCtx {
            w,
            h,
            lw,
            scale: 1.0,
            mode: LayoutMode::Full,
            expanded: true,
            box_top: true,
            has_box: true,
            metrics: FULL_METRICS,
            query: "",
            cur: 0,
            anchor: None,
            blink: false,
            cat: 0,
            rows: &[],
            sel: -1,
            tile: 0,
            scroll: 0,
            content_h: 0,
            dragging_scrollbar: false,
            selected_item: None,
            actions: &[],
            pane_focus: false,
            act_sel: 0,
            hover: None,
            home: None,
            status: &status,
            cfg_cap_on: false,
            snippets: &snippets,
            light_override: Some(true),
            ui_style: UiStyle::Modern,
            theme: &th,
            custom_colors: Some(&overrides),
        };
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        render_flyout(&mut surf, &mut text, &mut icons, &mut thumbs, &ctx);
        assert!(
            count_px(&surf, preset.surface_bg) > 10_000,
            "{preset_id}: canvas pixels missing"
        );
        assert!(
            count_px(&surf, preset.card_bg) > 10_000,
            "{preset_id}: card pixels missing"
        );

        // Pill overlay renders using harmonized Warm Cream / Pastel surfaces
        let tb_bg = preset.taskbar_tint_hex.and_then(theme::hex_to_rgb);
        let mut pill_surf = ShmSurface::new_offscreen(592, 68);
        let pctx = PillRenderCtx {
            scale: 2.0,
            query: preset.name,
            cur: 0,
            anchor: None,
            blink: false,
            pane_focus: false,
            light_override: Some(true),
            ui_style: UiStyle::Modern,
            theme: &th,
            taskbar_bg_override: tb_bg,
            placeholder: "Type here to search",
            custom_colors: Some(&overrides),
        };
        render_pill_overlay(&mut pill_surf, &mut text, &mut icons, &pctx);
        if let Some(bg) = tb_bg {
            let px = pill_surf.pixels();
            assert_eq!((px[2], px[1], px[0]), bg, "{preset_id} pill corner bar bg");
        }
        let idx = ((34usize * 592usize) + 520usize) * 4;
        let px = pill_surf.pixels();
        assert_eq!(
            (px[idx + 2], px[idx + 1], px[idx]),
            preset.card_bg,
            "{preset_id} pill surface"
        );
    }
}

#[test]
fn test_color_swatch_unit_card_and_command_swatch_rendering() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let mut thumbs = crate::glyphs::ThumbCache::new(4);
    let preset = thanksos_common_rs::themes_gallery::find_theme("warm-cream").unwrap();
    let overrides = preset.modern_colors_map();
    let th = ThemeSnapshot {
        apps_mode: ThemeMode::Light,
        shell_mode: ThemeMode::Light,
        accent: preset.accent_hex.into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    let status = DaemonStatus::default();
    let snippets = HashMap::new();
    let (w, h, lw) = (790, 646, 371);

    // 1. Color swatch renders prominent #0063b1 square + metadata table cleanly
    let col_item = crate::model::SearchItem::from_palette(
        &crate::power_cmd::evaluate_color_inspector("#0063b1").unwrap(),
    );
    let acts = crate::model::build_actions(Some(&col_item), None);
    let resp = crate::model::SearchResponse {
        best: Some(col_item.clone()),
        ..Default::default()
    };
    let (rows, content_h) = crate::model::build_rows(
        "#0063b1",
        0,
        LayoutMode::Full,
        FULL_METRICS,
        lw,
        None,
        Some(&resp),
        "",
    );
    let mut surf = ShmSurface::new_offscreen((w * 2) as u32, (h * 2) as u32);
    let ctx = RenderCtx {
        w,
        h,
        lw,
        scale: 2.0,
        mode: LayoutMode::Full,
        expanded: true,
        box_top: true,
        has_box: true,
        metrics: FULL_METRICS,
        query: "#0063b1",
        cur: 7,
        anchor: None,
        blink: false,
        cat: 0,
        rows: &rows,
        sel: 1,
        tile: 0,
        scroll: 0,
        content_h,
        dragging_scrollbar: false,
        selected_item: Some(&col_item),
        actions: &acts,
        pane_focus: false,
        act_sel: 0,
        hover: None,
        home: None,
        status: &status,
        cfg_cap_on: false,
        snippets: &snippets,
        light_override: Some(true),
        ui_style: UiStyle::Modern,
        theme: &th,
        custom_colors: Some(&overrides),
    };
    let (hits, _) = render_flyout(&mut surf, &mut text, &mut icons, &mut thumbs, &ctx);
    assert!(
        count_px(&surf, (0, 99, 177)) > 15_000,
        "color preview square must draw crisp #0063b1 pixels in both list & inspector"
    );
    assert!(hits.iter().any(|hz| hz.kind == HitKind::Act(0)));
    assert!(hits.iter().any(|hz| hz.kind == HitKind::Act(2)));

    // 2. Unit conversion card + 3. Theme command 4-swatch strip render without panics and show swatches
    for item in [
        crate::model::SearchItem::from_palette(
            &crate::power_cmd::evaluate_unit_conversion("1000 mbps to mb/s").unwrap(),
        ),
        crate::model::SearchItem::from_palette(
            &crate::power_cmd::evaluate_os_commands("theme sakura")[0],
        ),
    ] {
        let acts = crate::model::build_actions(Some(&item), None);
        let resp = crate::model::SearchResponse {
            best: Some(item.clone()),
            ..Default::default()
        };
        let (rows, content_h) = crate::model::build_rows(
            &item.name,
            0,
            LayoutMode::Full,
            FULL_METRICS,
            lw,
            None,
            Some(&resp),
            "",
        );
        let ctx2 = RenderCtx {
            query: &item.name,
            rows: &rows,
            sel: 1,
            content_h,
            selected_item: Some(&item),
            actions: &acts,
            ..ctx
        };
        render_flyout(&mut surf, &mut text, &mut icons, &mut thumbs, &ctx2);
        for &[r, g, b] in &item.swatch_colors {
            assert!(
                count_px(&surf, (r, g, b)) > 500,
                "swatch color {:?} missing for {}",
                (r, g, b),
                item.name
            );
        }
    }
}

#[test]
fn test_search_box_optical_centering_and_caret_200_percent() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let mut thumbs = crate::glyphs::ThumbCache::new(8);
    let (w, h, lw) = (790, 646, 371);
    let sc = 2.0f32;
    let regions = compute_panel_regions(
        w,
        h,
        lw,
        LayoutMode::Full,
        FULL_METRICS,
        true,
        true,
        UiStyle::Modern,
    );
    let br = regions.box_rect;
    let bx = (br.x as f32 * sc).round() as i32;
    let by = (br.y as f32 * sc).round() as i32;
    let _bw = (br.w as f32 * sc).round() as i32;
    let bh = (br.h as f32 * sc).round() as i32;

    let mut surf = ShmSurface::new_offscreen((w as f32 * sc) as u32, (h as f32 * sc) as u32);
    let th = ThemeSnapshot {
        apps_mode: ThemeMode::Dark,
        shell_mode: ThemeMode::Dark,
        accent: "#000000".into(),
        font_smoothing: theme::FontSmoothing::Off,
    };
    let status = DaemonStatus::default();
    let snippets = HashMap::new();
    let ctx = RenderCtx {
        w,
        h,
        lw,
        scale: sc,
        mode: LayoutMode::Full,
        expanded: true,
        box_top: true,
        has_box: true,
        metrics: FULL_METRICS,
        query: "",
        cur: 0,
        anchor: None,
        blink: true,
        cat: 0,
        rows: &[],
        sel: 0,
        tile: 0,
        scroll: 0,
        content_h: 0,
        dragging_scrollbar: false,
        selected_item: None,
        actions: &[],
        pane_focus: false,
        act_sel: 0,
        hover: None,
        home: None,
        status: &status,
        cfg_cap_on: false,
        snippets: &snippets,
        light_override: Some(false),
        ui_style: UiStyle::Modern,
        theme: &th,
        custom_colors: None,
    };
    render_flyout(&mut surf, &mut text, &mut icons, &mut thumbs, &ctx);

    let fbw = (1.5 * sc).round().max(2.0) as i32;
    let int_y0 = by + fbw;
    let int_y1 = by + bh - fbw;
    let stride = surf.width() as usize;
    let px = surf.pixels();
    let tx_px = (regions.box_text_x as f32 * sc).round() as i32;
    let bg_off = ((int_y0 + 2) as usize * stride + (tx_px + 12) as usize) * 4;
    let bg = (px[bg_off + 2], px[bg_off + 1], px[bg_off]);

    let mut mag_min_y = i32::MAX;
    let mut mag_max_y = i32::MIN;
    for y in int_y0..int_y1 {
        for x in (bx + fbw + 2)..(bx + 70) {
            let off = (y as usize * stride + x as usize) * 4;
            if (px[off + 2], px[off + 1], px[off]) != bg {
                mag_min_y = mag_min_y.min(y);
                mag_max_y = mag_max_y.max(y);
            }
        }
    }
    assert!(mag_min_y <= mag_max_y, "magnifier must render ink");
    let mag_top_gap = mag_min_y - int_y0;
    let mag_bot_gap = (int_y1 - 1) - mag_max_y;
    assert!(
        (mag_top_gap - mag_bot_gap).abs() <= 1,
        "magnifier top_gap={mag_top_gap} bot_gap={mag_bot_gap}"
    );

    // Caret & placeholder separation + caret height <= 1.4 * cap_h
    let mut caret_min_x = i32::MAX;
    let mut caret_max_x = i32::MIN;
    let mut caret_min_y = i32::MAX;
    let mut caret_max_y = i32::MIN;
    for y in int_y0..int_y1 {
        for x in tx_px..(tx_px + 6) {
            let off = (y as usize * stride + x as usize) * 4;
            if (px[off + 2], px[off + 1], px[off]) != bg {
                caret_min_x = caret_min_x.min(x);
                caret_max_x = caret_max_x.max(x);
                caret_min_y = caret_min_y.min(y);
                caret_max_y = caret_max_y.max(y);
            }
        }
    }
    assert!(caret_min_x <= caret_max_x, "caret must render");
    let caret_h = caret_max_y - caret_min_y + 1;
    let cap_h = text.cap_height_phys(15.0, sc, FontRole::UiRegular);
    assert!(
        (caret_h as f32) <= (cap_h as f32) * 1.4,
        "caret_h={caret_h} exceeds 1.4*cap_h ({cap_h})"
    );

    let mut text_min_x = i32::MAX;
    for y in int_y0..int_y1 {
        for x in (caret_max_x + 1)..(tx_px + 40) {
            let off = (y as usize * stride + x as usize) * 4;
            if (px[off + 2], px[off + 1], px[off]) != bg {
                text_min_x = text_min_x.min(x);
            }
        }
    }
    assert!(
        caret_max_x + 1 + 2 <= text_min_x,
        "caret_max_x={caret_max_x} collides with text_min_x={text_min_x}"
    );
}
