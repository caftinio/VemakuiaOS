// Tests moved from src/palette.rs (module `titanium_tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::modern_ui::ModernPaletteId;

fn tok(light: bool) -> ModernTokens {
    ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, light, "#000000")
}

#[test]
fn titanium_gate_needs_modern_bar_and_modern_ui_style() {
    assert!(uses_titanium(BarStyle::Modern, UiStyle::Modern));
    assert!(!uses_titanium(BarStyle::Modern, UiStyle::Classic));
    assert!(!uses_titanium(BarStyle::Classic, UiStyle::Modern));
    assert!(!uses_titanium(BarStyle::Classic, UiStyle::Classic));
    assert_eq!(tile_radius_lpx(false), 4);
    let r = tile_radius_lpx(true);
    assert!((6..=8).contains(&r), "Titanium pill radius {r} lpx");
}

#[test]
fn titanium_dark_surface_hairline_and_pills() {
    let t = tok(false);
    let cols = TaskbarColors::default();
    let p = ResolvedPalette::resolve_styled(
        ThemeMode::Dark, BarStyle::Modern, false, DEFAULT_ACCENT, None, &cols, Some(&t),
    );
    // Default dark taskbar is pure black (user-selected default).
    assert_eq!(p.bar_bg, (0x00, 0x00, 0x00));
    assert_eq!(p.bar_edge, (0x2a, 0x2a, 0x2a));
    assert_eq!(p.hover_bg, t.hover);
    assert_eq!(p.active_line, t.accent);
    // Active pill brighter than inactive running pill; both visible on the bar.
    assert!(contrast_f(rgbf(p.active_line), rgbf(p.bar_bg)) >= 3.0);
    assert!(contrast_f(rgbf(p.run_mark), rgbf(p.bar_bg)) >= 3.0);
    assert!(contrast_f(rgbf(p.text_col), rgbf(p.bar_bg)) >= 7.0);
    assert_ne!(p.active_bg, p.hover_bg);
}

#[test]
fn titanium_light_frosted_surface() {
    let t = tok(true);
    let p = ResolvedPalette::resolve_styled(
        ThemeMode::Light, BarStyle::Modern, false, DEFAULT_ACCENT, None,
        &TaskbarColors::default(), Some(&t),
    );
    assert_eq!(p.bar_bg, t.canvas);
    assert_eq!(p.bar_edge, t.border_strong);
    assert!(contrast_f(rgbf(p.text_col), rgbf(p.bar_bg)) >= 7.0);
}

#[test]
fn classic_bar_and_classic_ui_style_stay_byte_identical() {
    let t = tok(false);
    let cols = TaskbarColors::default();
    for style in [BarStyle::Classic, BarStyle::Modern] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for accent in [false, true] {
                let base = ResolvedPalette::resolve(mode, style, accent, DEFAULT_ACCENT, None, &cols);
                let none = ResolvedPalette::resolve_styled(
                    mode, style, accent, DEFAULT_ACCENT, None, &cols, None,
                );
                assert_eq!(base, none);
                if style == BarStyle::Classic {
                    // Tokens are ignored for the Classic bar style.
                    let with_tok = ResolvedPalette::resolve_styled(
                        mode, style, accent, DEFAULT_ACCENT, None, &cols, Some(&t),
                    );
                    assert_eq!(base, with_tok);
                }
            }
        }
    }
    // Classic Modern-bar dark defaults (pure black taskbar).
    let m = ResolvedPalette::resolve(ThemeMode::Dark, BarStyle::Modern, false, DEFAULT_ACCENT, None, &cols);
    assert_eq!(m.bar_bg, (0x00, 0x00, 0x00));
    assert_eq!(m.hover_bg, (0x2d, 0x2d, 0x2d));
}

#[test]
fn accent_surfaces_and_user_overrides_still_win_over_titanium() {
    let t = tok(false);
    let acc = ResolvedPalette::resolve_styled(
        ThemeMode::Dark, BarStyle::Modern, true, DEFAULT_ACCENT, None,
        &TaskbarColors::default(), Some(&t),
    );
    assert!(acc.accent_bar_active);
    assert_ne!(acc.bar_bg, t.canvas);
    let cols = TaskbarColors { background: Some((1, 2, 3)), ..Default::default() };
    let ov = ResolvedPalette::resolve_styled(
        ThemeMode::Dark, BarStyle::Modern, false, DEFAULT_ACCENT, None, &cols, Some(&t),
    );
    assert_eq!(ov.bar_bg, (1, 2, 3));
}

#[test]
fn titanium_hover_tile_is_a_rounded_pill_classic_stays_square() {
    use thanksos_common_rs::shm_surface::ShmSurface;
    let scale = 2.0f32;
    let sz = 80;
    let px = |s: &ShmSurface, x: i32, y: i32| {
        let o = ((y * sz + x) * 4) as usize;
        let d = s.pixels();
        (d[o + 2], d[o + 1], d[o])
    };
    let bar = (0x06, 0x07, 0x09);
    let fill = (0x24, 0x2b, 0x3a);
    let mut s = ShmSurface::new_offscreen(sz as u32, sz as u32);
    s.clear(bar);
    let r = (tile_radius_lpx(true) as f32 * scale).round();
    crate::glyphs::draw_rounded_tile(&mut s, 0, 0, sz, sz, r, fill, None);
    assert_eq!(px(&s, 0, 0), bar, "rounded pill corner stays bar surface");
    assert_eq!(px(&s, sz - 1, sz - 1), bar);
    assert_eq!(px(&s, sz / 2, 0), fill);
    assert_eq!(px(&s, sz / 2, sz / 2), fill);
    // Classic bar style: square highlight fill (0 radius) covers the corner.
    let mut c = ShmSurface::new_offscreen(sz as u32, sz as u32);
    c.clear(bar);
    c.fill_rect(0, 0, sz, sz, fill);
    assert_eq!(px(&c, 0, 0), fill);
}

#[test]
fn cozy_warm_and_pastel_modern_colors_propagate_while_preserving_obsidian_and_defaults() {
    use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};

    let base = std::env::temp_dir().join(format!(
        "thanksos-tb-warm-test-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    for id in ["warm-cream", "latte-linen", "sakura-pastel", "sky-pastel"] {
        let preset = find_theme(id).unwrap();
        let dir = base.join(id);
        apply_theme_to_config_dir(preset, &dir).unwrap();
        let tok = resolve_shell_modern_tokens_from(
            &dir.join("shell/theme.json"),
            true,
            preset.accent_hex,
        );
        assert!(tok.is_light, "{id} must stay light");
        assert_eq!(tok.canvas, preset.surface_bg, "{id} canvas");
        assert_eq!(tok.card, preset.card_bg, "{id} card");
        assert_eq!(tok.text, preset.text_fg, "{id} ink");
        assert_ne!(tok.canvas, (0xf5, 0xf6, 0xf9), "{id} must not revert to cold light white");
        assert!(
            contrast_f(rgbf(tok.accent), rgbf(tok.card)) >= 3.5,
            "{id} accent contrast against card"
        );
        assert!(
            contrast_f(rgbf(tok.text), rgbf(tok.card)) >= 4.5,
            "{id} text contrast against card"
        );

        // When no explicit taskbar background override is set, Titanium Neon adopts warm paper.
        let pal = ResolvedPalette::resolve_styled(
            ThemeMode::Light,
            BarStyle::Modern,
            false,
            tok.accent,
            None,
            &TaskbarColors::default(),
            Some(&tok),
        );
        assert_eq!(pal.bar_bg, preset.surface_bg);
        assert_eq!(pal.run_bg, preset.card_bg);
        assert_eq!(pal.search_bg, preset.card_bg);
        assert_eq!(pal.text_col, preset.text_fg);
    }

    // THANKSOS Obsidian preserves exact deep dark tokens & obsidian canvas/card.
    let obs = find_theme("thanksos-obsidian").unwrap();
    let obs_dir = base.join("obsidian");
    apply_theme_to_config_dir(obs, &obs_dir).unwrap();
    let obs_tok = resolve_shell_modern_tokens_from(
        &obs_dir.join("shell/theme.json"),
        false,
        obs.accent_hex,
    );
    assert!(!obs_tok.is_light);
    assert_eq!(obs_tok.canvas, (0x0b, 0x10, 0x18));
    assert_eq!(obs_tok.card, (0x10, 0x18, 0x26));

    // Empty overrides preserve ModernTokens::for_palette pixel-for-pixel.
    let empty = Map::new();
    assert_eq!(
        resolve_modern_tokens_with(ModernPaletteId::TitaniumNeon, false, "#000000", &empty),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000")
    );
    assert_eq!(
        resolve_modern_tokens_with(ModernPaletteId::TitaniumNeon, true, "#000000", &empty),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000")
    );

    // Dark overrides must not leak into Light mode, and Light overrides must not leak into Dark.
    let warm = find_theme("warm-cream").unwrap();
    assert_eq!(
        resolve_modern_tokens_with(
            ModernPaletteId::TitaniumNeon,
            true,
            "#000000",
            &obs.modern_colors_map()
        ),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000")
    );
    assert_eq!(
        resolve_modern_tokens_with(
            ModernPaletteId::TitaniumNeon,
            false,
            "#000000",
            &warm.modern_colors_map()
        ),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000")
    );

    let _ = std::fs::remove_dir_all(&base);
}

fn rgbf(c: Rgb) -> (f64, f64, f64) {
    (c.0 as f64, c.1 as f64, c.2 as f64)
}
