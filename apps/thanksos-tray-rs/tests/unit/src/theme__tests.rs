// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::theme::wcag_contrast;

#[test]
fn test_dark_palette_exact_hex() {
    assert_eq!(rgb_to_hex(DARK_PALETTE.bg), "#202020");
    assert_eq!(rgb_to_hex(DARK_PALETTE.card), "#2b2b2b");
    assert_eq!(rgb_to_hex(DARK_PALETTE.text), "#ffffff");
    assert_eq!(rgb_to_hex(DARK_PALETTE.dim), "#a6a6a6");
    assert_eq!(rgb_to_hex(DARK_PALETTE.dim2), "#6e6e6e");
    assert_eq!(rgb_to_hex(DARK_PALETTE.line), "#3a3a3a");
    assert_eq!(rgb_to_hex(DARK_PALETTE.hover), "#333333");
    assert_eq!(rgb_to_hex(DARK_PALETTE.accent), "#0063b1");
    assert_eq!(rgb_to_hex(DARK_PALETTE.drop), "#1a3d5c");
}

#[test]
fn test_light_palette_wcag_contrast_pairs() {
    let l = LIGHT_PALETTE;
    let pairs = [
        (l.text, l.bg),
        (l.text, l.card),
        (l.text, l.hover),
        (l.text, l.field_hover),
        (l.text, l.popup_hover),
        (l.text, l.drop),
        (l.dim, l.bg),
        (l.dim, l.card),
        (l.dim, l.hover),
        (l.dim, l.field_hover),
        (l.dim, l.popup_hover),
        (l.dim, l.drop),
        (l.dim2, l.card),
        (l.dim2, l.bg),
        (l.on_accent, l.accent),
        (l.knob, l.bg),
        (l.field_edge_hover, l.card),
    ];
    for (fg, bg) in pairs {
        let fg_h = rgb_to_hex(fg);
        let bg_h = rgb_to_hex(bg);
        let cr = wcag_contrast(&fg_h, &bg_h);
        assert!(
            cr >= 4.5,
            "light contrast {fg_h} on {bg_h} = {cr:.2} < 4.5"
        );
    }
}
