// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_palettes_distinct_and_readable() {
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    let dark = Palette::from_tokens_with_corners(
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000"),
        CornerStyle::Rounded,
    );
    let light = Palette::from_tokens_with_corners(
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000"),
        CornerStyle::Rounded,
    );
    assert!(!dark.is_light);
    assert!(light.is_light);
    // C6 — Titanium Neon dark tokens
    assert_eq!(dark.cp_page, (0x06, 0x07, 0x09));
    assert_eq!(dark.cp_nav, (0x0c, 0x0e, 0x13));
    assert_eq!(dark.tok.card, (0x12, 0x15, 0x1c));
    assert_eq!(dark.cp_head, (0xff, 0xff, 0xff));
    // Clean light tokens
    assert_eq!(light.cp_page, (0xf5, 0xf6, 0xf9));
    assert_eq!(light.cp_nav, (0xef, 0xf1, 0xf6));
    assert_eq!(light.tok.card, (0xff, 0xff, 0xff));
    assert_eq!(light.cp_head, (0x17, 0x19, 0x23));
    assert_eq!(px(24, 2.0), 48);
}
