// Tests moved from src/palette.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn dark_titanium_neon_matches_spec() {
    let t = tokens_for(ModernPaletteId::TitaniumNeon, false, "#000000");
    assert_eq!(t.canvas, (0x0b, 0x10, 0x18));
    assert_eq!(t.card, (0x10, 0x18, 0x26));
    assert_eq!(t.card2, (0x14, 0x1f, 0x30));
    assert_eq!(t.hover, (0x16, 0x22, 0x35));
    assert_eq!(t.border, (0x24, 0x35, 0x4d));
    assert_eq!(t.text, (0xee, 0xf4, 0xff));
    assert_eq!(t.muted, (0x8e, 0xa3, 0xc2));
    assert!(!t.is_light);
}

#[test]
fn light_titanium_neon_matches_spec() {
    let t = tokens_for(ModernPaletteId::TitaniumNeon, true, "#000000");
    assert_eq!(t.canvas, (0xf2, 0xf6, 0xfc));
    assert_eq!(t.card, (0xff, 0xff, 0xff));
    assert_eq!(t.hover, (0xe5, 0xed, 0xf8));
    assert_eq!(t.border, (0xc5, 0xd4, 0xe8));
    assert!(t.is_light);
}

#[test]
fn no_flat_warm_grey_in_modern() {
    for light in [false, true] {
        let s = surfaces(light);
        for c in [s.base, s.sidebar, s.surface, s.header, s.hover, s.row_hover, s.border] {
            if c == (0xff, 0xff, 0xff) {
                continue; // Light elevated card is pure white by design.
            }
            // Titanium Neon surfaces are blue-tinted: blue channel above red.
            assert!(c.2 > c.0, "surface {c:?} is a neutral grey");
        }
    }
}

#[test]
fn other_dark_palettes_pass_through() {
    let ours = tokens_for(ModernPaletteId::OledObsidian, false, "#000000");
    let theirs = ModernTokens::for_palette(ModernPaletteId::OledObsidian, false, "#000000");
    assert_eq!(ours, theirs);
}

#[test]
fn text_and_accent_are_legible() {
    for light in [false, true] {
        for acc in ["#000000", "#000000", "#ffffff", "#ffd400"] {
            let t = tokens_for(ModernPaletteId::TitaniumNeon, light, acc);
            assert!(theme::contrast_ratio_rgb(t.text, t.card) >= 7.0);
            assert!(theme::contrast_ratio_rgb(t.muted, t.card) >= 4.5);
            assert!(theme::contrast_ratio_rgb(t.accent, t.card) >= 3.4, "{acc} light={light}");
            assert!(theme::contrast_ratio_rgb(t.accent_ink, t.accent) >= 3.0);
        }
    }
}

#[test]
fn surfaces_for_tokens_round_trips() {
    let t = tokens_for(ModernPaletteId::TitaniumNeon, false, "#000000");
    assert_eq!(surfaces_for_tokens(&t), DARK);
    let o = tokens_for(ModernPaletteId::CarbonPitch, false, "#000000");
    let s = surfaces_for_tokens(&o);
    assert_eq!(s.base, o.canvas);
    assert_eq!(s.surface, o.card);
}

#[test]
fn light_custom_theme_overrides_and_polarity_guard() {
    let warm = thanksos_common_rs::themes_gallery::find_theme("warm-cream").unwrap();
    let ov = warm.modern_colors_map();

    let mut light = tokens_for(ModernPaletteId::TitaniumNeon, true, warm.accent_hex);
    light.apply_overrides(&ov);
    assert_eq!(light.canvas, warm.surface_bg);
    assert_eq!(light.card, warm.card_bg);
    assert_eq!(light.text, warm.text_fg);
    assert!(theme::contrast_ratio_rgb(light.text, light.key_num) >= 4.5);
    assert!(theme::contrast_ratio_rgb(light.text, light.key_op) >= 4.5);

    let dark_base = tokens_for(ModernPaletteId::TitaniumNeon, false, warm.accent_hex);
    let mut dark = dark_base;
    dark.apply_overrides(&ov);
    assert_eq!(dark.canvas, dark_base.canvas);
    assert_eq!(dark.card, dark_base.card);
    assert_eq!(dark.text, dark_base.text);
    assert_eq!(dark.key_num, dark_base.key_num);
    assert_eq!(dark.key_op, dark_base.key_op);
}
