// Tests moved from src/ui.rs (module `contrast_tests`). Compiled only in test builds.
use super::*;

#[test]
fn accent_stays_visible_on_canvas() {
    for light in [false, true] {
        for acc in ["#000000", "#ffffff", "#ffff00", "#000000"] {
            let a = visible_accent(light, acc);
            let canvas = Palette::for_mode(light, a).tok.canvas;
            assert!(theme::contrast_ratio_rgb(a, canvas) >= 3.5, "{acc} light={light}");
        }
    }
}
