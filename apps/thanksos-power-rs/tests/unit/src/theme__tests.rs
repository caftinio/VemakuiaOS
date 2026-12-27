// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::theme::contrast_ratio_rgb;

#[test]
fn text_roles_stay_legible_in_dark_and_light() {
    // Body text, links, headings, warnings and menu text: WCAG AA (4.5:1); disabled text
    // must still be readable (3:1) on its own background, in both themes and any accent.
    for light in [false, true] {
        for accent in ["#000000", "#ffff00", "#101010", "not-a-colour", ""] {
            let p = Palette::for_mode_style(light, accent, UiStyle::Modern);
            let aa = [
                ("text", p.cp_text, p.cp_bg),
                ("card text", p.cp_text, p.card),
                ("bar", p.cp_bar_text, p.cp_bar),
                ("heading", p.cp_heading, p.cp_bg),
                ("link", p.cp_link, p.cp_bg),
                ("dim", p.cp_dim, p.cp_bg),
                ("card dim", p.cp_dim, p.card),
                ("warn", p.cp_warn, p.cp_bg),
                ("ok", p.cp_ok, p.cp_bg),
                ("menu hover", p.cp_text, p.cp_menu_hover),
                ("field", p.field_text, p.field_bg),
                ("button", p.btn_text, p.btn_bg),
                ("button hover", p.btn_text, p.btn_hover),
                ("side link", p.cp_link, p.cp_side),
            ];
            for (role, fg, bg) in aa {
                let r = contrast_ratio_rgb(fg, bg);
                assert!(r >= 4.5, "light={light} accent={accent:?} {role}: {r:.2}");
            }
            for (role, fg, bg) in [
                ("disabled", p.cp_text_disabled, p.cp_bg),
                ("btn disabled", p.btn_disabled_text, p.btn_bg),
                ("accent", p.accent, p.cp_bg),
                ("accent on card", p.accent, p.card),
                ("accent ink", p.accent_ink, p.accent),
            ] {
                let r = contrast_ratio_rgb(fg, bg);
                assert!(r >= 3.0, "light={light} accent={accent:?} {role}: {r:.2}");
            }
        }
    }
}

#[test]
fn corner_style_returns_zero_for_classic_and_rounded_for_modern() {
    let c = Palette::for_mode_style(false, "#000000", UiStyle::Classic);
    let m = Palette::for_mode_style(false, "#000000", UiStyle::Modern);
    assert_eq!(c.radius(12, 300, 120, 2.0), 0);
    assert_eq!(c.pill_radius(120, 32, 2.0), 0);
    assert_eq!(m.radius(12, 300, 120, 2.0), 24);
    assert_eq!(m.pill_radius(120, 32, 2.0), 16);
}
