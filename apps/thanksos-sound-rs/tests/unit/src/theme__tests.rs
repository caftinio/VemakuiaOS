// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn corner_style_controls_radius_cleanly() {
    let classic = Palette::for_mode_style(false, "#000000", UiStyle::Classic);
    let modern = Palette::for_mode_style(false, "#000000", UiStyle::Modern);
    assert_eq!(classic.radius(12, 300, 120, 2.0), 0);
    assert_eq!(classic.pill_radius(120, 32, 2.0), 0);
    assert_eq!(modern.radius(12, 300, 120, 2.0), 24);
    assert_eq!(modern.pill_radius(120, 32, 2.0), 16);
}

#[test]
fn dark_and_light_titanium_neon_contrast_holds() {
    for light in [false, true] {
        for acc in ["#000000", "#ffd400", "#101010", "#ffffff"] {
            let p = Palette::for_mode_style(light, acc, UiStyle::Modern);
            assert!(theme::contrast_ratio_rgb(p.text, p.card) >= 7.0);
            assert!(theme::contrast_ratio_rgb(p.text_muted, p.card) >= 4.5);
            assert!(theme::contrast_ratio_rgb(p.emerald, p.card) >= 4.5);
            assert!(theme::contrast_ratio_rgb(p.danger, p.card) >= 4.5);
            assert!(theme::contrast_ratio_rgb(p.accent_ink, p.accent) >= 3.0);
        }
    }
}
