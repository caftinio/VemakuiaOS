// Tests moved from src/theme.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_file(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-theme-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn test_hex_and_contrast() {
    assert_eq!(parse_hex("#000000").as_deref(), Some("#000000"));
    assert_eq!(parse_hex("0078d7"), None);
    assert_eq!(parse_hex("#zzzzzz"), None);
    assert_eq!(hex_to_rgb("#1f2f3f"), Some((0x1f, 0x2f, 0x3f)));
    assert!((wcag_contrast("#ffffff", "#000000") - 21.0).abs() < 0.01);
    assert_eq!(mix_hex("#000000", "#ffffff", 0.5), "#808080");
}

#[test]
fn test_read_theme_and_corrupt_defaults() {
    let f = temp_file("theme.json");
    // Missing -> dark + default accent
    let (a, s, acc) = read_theme_from(&f);
    assert_eq!((a, s, acc.as_str()), (ThemeMode::Dark, ThemeMode::Dark, DEFAULT_ACCENT));

    fs::write(&f, r##"{"apps":"light","shell":"light","accent":"#E81123"}"##).unwrap();
    let (a, s, acc) = read_theme_from(&f);
    assert_eq!(a, ThemeMode::Light);
    assert_eq!(s, ThemeMode::Light);
    assert_eq!(acc, "#e81123");

    // Corrupt JSON -> safe defaults
    fs::write(&f, "broken").unwrap();
    let (a, s, acc) = read_theme_from(&f);
    assert_eq!((a, s, acc.as_str()), (ThemeMode::Dark, ThemeMode::Dark, DEFAULT_ACCENT));

    let _ = fs::remove_dir_all(f.parent().unwrap());
}

#[test]
fn test_read_smoothing() {
    let f = temp_file("fonts.json");
    assert_eq!(read_smoothing_from(&f, FontSmoothing::On), FontSmoothing::On);
    fs::write(&f, r#"{"smoothing":"off"}"#).unwrap();
    assert_eq!(read_smoothing_from(&f, FontSmoothing::On), FontSmoothing::Off);
    fs::write(&f, r#"{"smoothing":"invalid"}"#).unwrap();
    assert_eq!(read_smoothing_from(&f, FontSmoothing::On), FontSmoothing::On);

    let _ = fs::remove_dir_all(f.parent().unwrap());
}

#[test]
fn fresh_home_smooths_text_and_explicit_choices_take_precedence() {
    let f = temp_file("fonts.json");
    let fc = f.parent().unwrap().join("fonts.conf");
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::On);
    assert_eq!(smoothing_of(Some(""), &f, &fc), FontSmoothing::On);
    assert!(xft_resources(smoothing_of(None, &f, &fc).is_smooth()).starts_with("Xft.antialias: 1\n"));
    fs::write(&f, "{}").unwrap();
    fs::write(&fc, fontconfig_xml(false)).unwrap();
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::Off);
    fs::write(&f, r#"{"smoothing":true}"#).unwrap();
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::On);
    fs::write(&fc, fontconfig_xml(true)).unwrap();
    fs::write(&f, r#"{"smoothing":false}"#).unwrap();
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::Off);
    fs::write(&f, r#"{"smoothing":"off"}"#).unwrap();
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::Off);
    assert_eq!(smoothing_of(Some("on"), &f, &fc), FontSmoothing::On);
    fs::write(&f, r#"{"smoothing":"bogus"}"#).unwrap();
    fs::write(&fc, "<fontconfig/>").unwrap();
    assert_eq!(smoothing_of(None, &f, &fc), FontSmoothing::On);
    let _ = fs::remove_dir_all(f.parent().unwrap());
}

#[test]
fn test_xsettings_font_parser() {
    let xml = r#"<property name="FontName" type="string" value="Liberation Sans Regular 10"/>"#;
    assert_eq!(parse_xsettings_font_name(xml).as_deref(), Some("Liberation Sans"));
}

#[test]
fn test_ensure_visible_on_bg() {
    // Pure black on dark canvas must lift cleanly to readable accent
    let dark_bg = (0x06, 0x07, 0x09);
    let lifted = ensure_visible_on_bg((0x00, 0x00, 0x00), dark_bg, 3.5);
    assert!(contrast_ratio_rgb(lifted, dark_bg) >= 3.5);
    assert_eq!(lifted, (0x4c, 0xc2, 0xff));

    // Pure white on light canvas must darken cleanly to readable accent
    let light_bg = (0xff, 0xff, 0xff);
    let darkened = ensure_visible_on_bg((0xff, 0xff, 0xff), light_bg, 3.5);
    assert!(contrast_ratio_rgb(darkened, light_bg) >= 3.5);
    assert_eq!(darkened, (0x00, 0x00, 0x00));

    // Vivid red (#e81123) on dark canvas stays untouched
    let red = (0xe8, 0x11, 0x23);
    assert_eq!(ensure_visible_on_bg(red, dark_bg, 3.5), red);

    // Standard blue (#0078d7) stays untouched on both dark and light
    let blue = (0x00, 0x78, 0xd7);
    assert_eq!(ensure_visible_on_bg(blue, dark_bg, 3.5), blue);
    assert_eq!(ensure_visible_on_bg(blue, light_bg, 3.5), blue);

    // Mid-tone background must NOT blindly return #000000 / #4cc2ff when below min_ratio
    let mid_light = (0x80, 0x80, 0x80);
    let on_mid_light = ensure_visible_on_bg((0xff, 0xff, 0xff), mid_light, 4.5);
    assert!(contrast_ratio_rgb(on_mid_light, mid_light) >= 4.5);

    let mid_dark = (0x6e, 0x6e, 0x6e);
    let on_mid_dark = ensure_visible_on_bg((0x00, 0x00, 0x00), mid_dark, 4.5);
    assert!(contrast_ratio_rgb(on_mid_dark, mid_dark) >= 4.5);
}

#[test]
fn test_contrast_ink_wcag_luminance() {
    // Teal #000000: dark ink (~7.8:1) beats white (~2.45:1)
    assert_eq!(contrast_ink((0x00, 0xb7, 0xc3)), (16, 16, 16));
    // Default blue #000000: white (~4.50:1) beats dark (~4.23:1)
    assert_eq!(contrast_ink((0x00, 0x78, 0xd7)), (255, 255, 255));
    // Yellow #ffd700 -> dark ink
    assert_eq!(contrast_ink((0xff, 0xd7, 0x00)), (16, 16, 16));
    // Deep red #e81123 -> white ink
    assert_eq!(contrast_ink((0xe8, 0x11, 0x23)), (255, 255, 255));
}

#[test]
fn test_apply_font_smoothing_writes_json_and_fontconfig() {
    let fonts = temp_file("fonts.json");
    let fc = fonts.parent().unwrap().join("fontconfig").join("fonts.conf");
    fs::write(&fonts, r#"{"ui_size": 9, "hinting": "slight"}"#).unwrap();
    fs::create_dir_all(fc.parent().unwrap()).unwrap();
    fs::write(&fc, "<fontconfig><!-- mine --></fontconfig>").unwrap();

    apply_font_smoothing_in(true, &fonts, &fc, false).unwrap();
    assert_eq!(read_smoothing_from(&fonts, FontSmoothing::Off), FontSmoothing::On);
    let m = config::read(&fonts);
    assert_eq!(m.get("ui_size"), Some(&json!(9)));
    assert_eq!(m.get("hinting"), Some(&json!("slight")));
    let xml = fs::read_to_string(&fc).unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\""));
    assert!(xml.contains("<!DOCTYPE fontconfig"));
    assert!(xml.contains(r#"name="antialias"><bool>true</bool>"#));
    assert!(xml.contains(r#"name="hinting"><bool>true</bool>"#));
    assert!(xml.contains("<const>hintslight</const>"));
    assert!(xml.contains("<const>rgb</const>"));
    assert_eq!(xml.matches("<fontconfig>").count(), 1);
    assert_eq!(xml.matches("</fontconfig>").count(), 1);
    assert_eq!(xml.matches("<edit ").count(), xml.matches("</edit>").count());

    apply_font_smoothing_in(false, &fonts, &fc, false).unwrap();
    assert_eq!(read_smoothing_from(&fonts, FontSmoothing::On), FontSmoothing::Off);
    assert_eq!(config::read(&fonts).get("ui_size"), Some(&json!(9)));
    let xml = fs::read_to_string(&fc).unwrap();
    assert!(xml.contains(r#"name="antialias"><bool>false</bool>"#));
    assert!(xml.contains("<const>hintfull</const>"));
    assert!(xml.contains("<const>none</const>"));
    assert!(!xml.contains("hintslight"));
    // The hand-written file was kept once and never overwritten by our own output.
    let bak = fs::read_to_string(fc.with_file_name("fonts.conf.bak")).unwrap();
    assert_eq!(bak, "<fontconfig><!-- mine --></fontconfig>");
}

#[test]
fn test_xft_resources_match_fontconfig() {
    assert_eq!(
        xft_resources(true),
        "Xft.antialias: 1\nXft.hinting: 1\nXft.hintstyle: hintslight\nXft.rgba: rgb\n"
    );
    assert_eq!(
        xft_resources(false),
        "Xft.antialias: 0\nXft.hinting: 1\nXft.hintstyle: hintfull\nXft.rgba: none\n"
    );
}

#[test]
fn test_theme_cache_tracks_modern_palette_and_modern_colors() {
    let _env_guard = lock_theme_env_for_test();
    let theme_p = temp_file("theme.json");
    let dir = theme_p.parent().unwrap().to_path_buf();
    let fonts_p = dir.join("fonts.json");
    let roles_p = dir.join("font-roles.json");
    let a11y_p = dir.join("a11y.json");

    let mut init = Map::new();
    init.insert("apps".into(), json!("dark"));
    init.insert("shell".into(), json!("dark"));
    init.insert("accent".into(), json!("#3898ff"));
    init.insert("ui_style".into(), json!("modern"));
    init.insert("modern_palette".into(), json!("titanium_neon"));
    config::merge_write(&theme_p, &init, &[], true).unwrap();

    let prev_t = env::var_os("THANKSOS_SHELL_THEME_FILE");
    let prev_f = env::var_os("THANKSOS_SHELL_FONTS_FILE");
    let prev_r = env::var_os("THANKSOS_SHELL_FONT_ROLES_FILE");
    let prev_a = env::var_os(crate::a11y::A11Y_FILE_ENV);
    unsafe {
        env::set_var("THANKSOS_SHELL_THEME_FILE", &theme_p);
        env::set_var("THANKSOS_SHELL_FONTS_FILE", &fonts_p);
        env::set_var("THANKSOS_SHELL_FONT_ROLES_FILE", &roles_p);
        env::set_var(crate::a11y::A11Y_FILE_ENV, &a11y_p);
    }

    let mut cache = ThemeCache::new();
    assert_eq!(cache.modern_palette(), crate::modern_ui::ModernPaletteId::TitaniumNeon);
    assert!(!cache.refresh(), "unchanged files must not trigger repaint");

    // Switch modern_palette only (apps/shell/accent/ui_style unchanged)
    let mut p1 = Map::new();
    p1.insert("modern_palette".into(), json!("oled_obsidian"));
    config::merge_write(&theme_p, &p1, &[], true).unwrap();
    assert!(cache.refresh(), "switching modern_palette must trigger live repaint");
    assert_eq!(cache.modern_palette(), crate::modern_ui::ModernPaletteId::OledObsidian);
    assert!(!cache.refresh(), "second refresh without changes must be quiet");

    // Add modern_colors override
    let mut p2 = Map::new();
    p2.insert("modern_colors".into(), json!({"card": "#1b1c24"}));
    config::merge_write(&theme_p, &p2, &[], true).unwrap();
    assert!(cache.refresh(), "setting modern_colors must trigger live repaint");
    assert!(!cache.refresh());

    // Clear modern_colors override
    config::merge_write(&theme_p, &Map::new(), &["modern_colors"], true).unwrap();
    assert!(cache.refresh(), "clearing modern_colors must trigger live repaint");
    assert!(!cache.refresh());

    let restore = |k: &str, v: Option<std::ffi::OsString>| match v {
        Some(val) => unsafe { env::set_var(k, val) },
        None => unsafe { env::remove_var(k) },
    };
    restore("THANKSOS_SHELL_THEME_FILE", prev_t);
    restore("THANKSOS_SHELL_FONTS_FILE", prev_f);
    restore("THANKSOS_SHELL_FONT_ROLES_FILE", prev_r);
    restore(crate::a11y::A11Y_FILE_ENV, prev_a);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_theme_cache_reloads_a11y_color_vision_gate() {
    let _env_guard = lock_theme_env_for_test();
    let _a11y_guard = crate::a11y::lock_gate_for_test();
    let theme_p = temp_file("theme.json");
    let dir = theme_p.parent().unwrap().to_path_buf();
    let fonts_p = dir.join("fonts.json");
    let roles_p = dir.join("font-roles.json");
    let a11y_p = dir.join("a11y.json");

    let prev_t = env::var_os("THANKSOS_SHELL_THEME_FILE");
    let prev_f = env::var_os("THANKSOS_SHELL_FONTS_FILE");
    let prev_r = env::var_os("THANKSOS_SHELL_FONT_ROLES_FILE");
    let prev_a = env::var_os(crate::a11y::A11Y_FILE_ENV);
    unsafe {
        env::set_var("THANKSOS_SHELL_THEME_FILE", &theme_p);
        env::set_var("THANKSOS_SHELL_FONTS_FILE", &fonts_p);
        env::set_var("THANKSOS_SHELL_FONT_ROLES_FILE", &roles_p);
        env::set_var(crate::a11y::A11Y_FILE_ENV, &a11y_p);
    }

    // Start with default (color filter off)
    let mut cfg = crate::a11y::A11yConfig::default();
    crate::a11y::save_to(&a11y_p, &cfg).unwrap();
    crate::a11y::apply_config_to_gate(&cfg);
    assert_eq!(crate::a11y::active_color_filter(), None);

    let mut cache = ThemeCache::new();
    assert!(!cache.refresh());

    // Enable Deuteranopia color-vision filter in a11y.json -> ThemeCache live-reloads gate
    cfg.color_vision_mode = crate::a11y::ColorVisionMode::Deuteranopia;
    cfg.color_vision_strength = 80;
    crate::a11y::save_to(&a11y_p, &cfg).unwrap();
    assert!(cache.refresh(), "a11y.json change must make ThemeCache::refresh() return true");
    assert_eq!(
        crate::a11y::active_color_filter(),
        Some((crate::a11y::ColorVisionMode::Deuteranopia, 80))
    );
    assert!(!cache.refresh(), "unchanged a11y.json must not retrigger");

    // Disable filter again -> gate clears cleanly
    cfg.color_vision_mode = crate::a11y::ColorVisionMode::Off;
    crate::a11y::save_to(&a11y_p, &cfg).unwrap();
    assert!(cache.refresh());
    assert_eq!(crate::a11y::active_color_filter(), None);

    let restore = |k: &str, v: Option<std::ffi::OsString>| match v {
        Some(val) => unsafe { env::set_var(k, val) },
        None => unsafe { env::remove_var(k) },
    };
    restore("THANKSOS_SHELL_THEME_FILE", prev_t);
    restore("THANKSOS_SHELL_FONTS_FILE", prev_f);
    restore("THANKSOS_SHELL_FONT_ROLES_FILE", prev_r);
    restore(crate::a11y::A11Y_FILE_ENV, prev_a);
    crate::a11y::apply_config_to_gate(&crate::a11y::A11yConfig::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_window_shadows_defaults_off_and_respects_explicit_bool() {
    let f = temp_file("theme.json");
    assert!(!window_shadows_from(&f), "missing file defaults window_shadows=false");

    fs::write(&f, r#"{"apps":"dark","shell":"dark"}"#).unwrap();
    assert!(!window_shadows_from(&f), "legacy theme.json without key keeps window_shadows=false");

    fs::write(&f, r#"{"window_shadows":true}"#).unwrap();
    assert!(window_shadows_from(&f));

    fs::write(&f, r#"{"window_shadows":false}"#).unwrap();
    assert!(!window_shadows_from(&f));

    fs::write(&f, "not json").unwrap();
    assert!(!window_shadows_from(&f));

    let _ = fs::remove_dir_all(f.parent().unwrap());
}
