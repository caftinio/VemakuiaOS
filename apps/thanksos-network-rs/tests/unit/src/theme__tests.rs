// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::modern_ui::ModernPaletteId;

#[test]
fn test_c6_titanium_neon_and_light_tokens() {
    let dark = NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        false,
        "#3898ff",
    ));
    let light = NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        true,
        "#000000",
    ));
    assert!(!dark.light);
    assert!(light.light);
    assert_eq!(dark.page, (0x06, 0x07, 0x09));
    assert_eq!(dark.nav, (0x0c, 0x0e, 0x13));
    assert_eq!(dark.card, (0x12, 0x15, 0x1c));
    assert_eq!(light.page, (0xf5, 0xf6, 0xf9));
    assert_eq!(light.nav, (0xef, 0xf1, 0xf6));
    assert_eq!(light.card, (0xff, 0xff, 0xff));

    // Near-black accent must auto-lift for legibility on dark surfaces
    let lifted = NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        false,
        "#0a0a0a",
    ));
    assert_ne!(lifted.accent, (0x0a, 0x0a, 0x0a));
    assert_ne!(lifted.nav_icon_active, (0x0a, 0x0a, 0x0a));
}
