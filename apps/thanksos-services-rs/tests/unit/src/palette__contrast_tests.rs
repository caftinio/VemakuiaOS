// Tests moved from src/palette.rs (module `contrast_tests`). Compiled only in test builds.
use super::*;

/// Pitch-black, pure-white and mid-tone accents must never blend into the window.
#[test]
fn accent_stays_visible_and_readable() {
    for light in [false, true] {
        for acc in ["#000000", "#ffffff", "#202020", "#f0f0f0", "#ffff00", "#000000"] {
            let p = Palette::for_mode_style(light, acc, false);
            let r = theme::contrast_ratio_rgb(p.accent, p.canvas);
            assert!(r >= 3.5, "{acc} light={light}: {r:.2}");
            assert_eq!(
                p.on_accent,
                theme::contrast_ink(p.accent),
                "{acc} light={light}"
            );
        }
    }
}

#[test]
fn status_and_scope_pills_have_legible_contrast() {
    for light in [false, true] {
        let p = Palette::for_mode_style(light, "#000000", false);
        assert!(
            theme::contrast_ratio_rgb(p.emerald, p.emerald_bg) >= 4.5,
            "emerald light={light}"
        );
        assert!(
            theme::contrast_ratio_rgb(p.crimson, p.crimson_bg) >= 4.5,
            "crimson light={light}"
        );
        assert!(
            theme::contrast_ratio_rgb(p.amber, p.amber_bg) >= 4.5,
            "amber light={light}"
        );
        assert!(
            theme::contrast_ratio_rgb(p.muted_pill_text, p.muted_pill_bg) >= 4.5,
            "muted pill light={light}"
        );
        assert!(
            theme::contrast_ratio_rgb(p.scope_sys_text, p.scope_sys_bg) >= 4.5,
            "sys pill light={light}"
        );
        assert!(
            theme::contrast_ratio_rgb(p.scope_usr_text, p.scope_usr_bg) >= 4.5,
            "usr pill light={light}"
        );
    }
}

#[test]
fn sharp_mode_collapses_radii_while_rounded_uses_modern_tokens() {
    let rnd = Palette::for_mode_style(false, "#000000", false);
    assert!(!rnd.sharp);
    assert_eq!(rnd.card_rad(200, 120, 2.0), 24);
    assert_eq!(rnd.input_rad(200, 60, 2.0), 20);
    assert_eq!(rnd.input_rad(200, 32, 2.0), 16);
    assert_eq!(rnd.pill_rad(100, 60, 2.0), 30);

    let shp = Palette::for_mode_style(false, "#000000", true);
    assert!(shp.sharp);
    assert_eq!(shp.card_rad(200, 120, 2.0), 0);
    assert_eq!(shp.input_rad(200, 32, 2.0), 0);
    assert_eq!(shp.pill_rad(100, 30, 2.0), 0);
}
