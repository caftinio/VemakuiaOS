// Tests moved from src/palette.rs (module `contrast_tests`). Compiled only in test builds.
use super::*;

/// Pitch-black, pure-white and mid-tone accents must never blend into the window.
#[test]
fn accent_stays_visible_and_readable() {
    for light in [false, true] {
        for acc in ["#000000", "#ffffff", "#202020", "#f0f0f0", "#ffff00", "#000000"] {
            let p = Palette::for_mode(if light { ThemeMode::Light } else { ThemeMode::Dark }, acc);
            let r = thanksos_common_rs::theme::contrast_ratio_rgb(p.accent, p.dialog);
            assert!(r >= 3.5, "{acc} light={light}: {r:.2}");
            assert_eq!(p.on_accent, thanksos_common_rs::theme::contrast_ink(p.accent), "{acc} light={light}");
        }
    }
}
