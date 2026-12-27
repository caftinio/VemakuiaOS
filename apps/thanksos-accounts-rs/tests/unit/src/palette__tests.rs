// Tests moved from src/palette.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;

#[test]
fn corner_style_zeroes_radii_in_sharp_mode() {
    let rounded = Palette::for_mode_corners(ThemeMode::Dark, "#000000", CornerStyle::Rounded);
    assert!(rounded.tok.r_card > 0);
    assert!(rounded.tok.r_pill > 0);
    assert_eq!(rounded.radius(12, 200, 100, 2.0), 24);

    let sharp = Palette::for_mode_corners(ThemeMode::Dark, "#000000", CornerStyle::Sharp);
    assert_eq!(sharp.tok.r_card, 0);
    assert_eq!(sharp.tok.r_input, 0);
    assert_eq!(sharp.tok.r_pill, 0);
    assert_eq!(sharp.tok.r_window, 0);
    assert_eq!(sharp.radius(12, 200, 100, 2.0), 0);
}

#[test]
fn corner_style_reads_theme_json_variants() {
    let dir = env::temp_dir().join(format!("thanksos-acc-corner-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let tf = dir.join("theme.json");

    assert_eq!(CornerStyle::from_theme_file(&tf, "accounts"), CornerStyle::Rounded);
    fs::write(&tf, r#"{"ui_style":"classic"}"#).unwrap();
    assert_eq!(CornerStyle::from_theme_file(&tf, "accounts"), CornerStyle::Sharp);
    fs::write(&tf, r#"{"ui_style":"classic","corner_style":"rounded"}"#).unwrap();
    assert_eq!(CornerStyle::from_theme_file(&tf, "accounts"), CornerStyle::Rounded);
    fs::write(&tf, r#"{"ui_style":"modern","app_ui_styles":{"accounts":"classic"}}"#).unwrap();
    assert_eq!(CornerStyle::from_theme_file(&tf, "accounts"), CornerStyle::Sharp);

    let _ = fs::remove_dir_all(&dir);
}
