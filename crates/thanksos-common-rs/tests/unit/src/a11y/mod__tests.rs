// Tests moved from src/a11y/mod.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::AtomicU64;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn make_temp_path(name: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-a11y-cfg-test-{}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn test_config_defaults_and_inactive_gate() {
    let _guard = lock_gate_for_test();
    let prev = is_a11y_active();

    let def = A11yConfig::default();
    assert!(!def.screen_reader);
    assert!(!def.atspi_bridge);
    assert!(!def.high_contrast);
    assert!(!def.always_show_focus_ring);
    assert!(!def.reduce_motion);
    assert_eq!(def.speech_rate, 0);
    assert_eq!(def.speech_locale, None);
    assert_eq!(def.color_vision_mode, ColorVisionMode::Off);
    assert_eq!(def.color_vision_strength, 100);
    assert!(!def.should_enable_bridge_with(None, None));
    assert!(def.should_enable_bridge_with(Some("1"), None));
    assert!(def.should_enable_bridge_with(None, Some("1")));

    let mut sr = def.clone();
    sr.screen_reader = true;
    assert!(sr.should_enable_bridge_with(None, None));

    set_a11y_active(false);
    assert!(!is_a11y_active());
    assert!(!is_enabled());
    assert!(!atomic_active_flag().load(Ordering::Relaxed));

    set_a11y_active(true);
    assert!(is_a11y_active());
    assert!(is_enabled());
    assert!(atomic_active_flag().load(Ordering::Relaxed));

    set_a11y_active(prev);
}

#[test]
fn test_color_filter_gate_tracks_mode_and_strength() {
    let _guard = lock_gate_for_test();
    let prev = active_color_filter();

    set_color_filter(ColorVisionMode::Off, 100);
    assert!(!color_filter_active_flag().load(Ordering::Acquire));
    assert_eq!(active_color_filter(), None);

    set_color_filter(ColorVisionMode::Deuteranopia, 0);
    assert!(!color_filter_active_flag().load(Ordering::Acquire));
    assert_eq!(active_color_filter(), None);

    set_color_filter(ColorVisionMode::Protanopia, 65);
    assert!(color_filter_active_flag().load(Ordering::Acquire));
    assert_eq!(active_color_filter(), Some((ColorVisionMode::Protanopia, 65)));

    match prev {
        Some((m, s)) => set_color_filter(m, s),
        None => set_color_filter(ColorVisionMode::Off, 100),
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_a11y_json_roundtrip_and_color_vision_in_temp_dir() {
    let path = make_temp_path("a11y.json");
    assert_eq!(load_from(&path), A11yConfig::default());

    let cfg = A11yConfig {
        screen_reader: true,
        atspi_bridge: true,
        high_contrast: true,
        always_show_focus_ring: true,
        reduce_motion: true,
        speech_rate: 42,
        speech_locale: Some("uk-UA".into()),
        color_vision_mode: ColorVisionMode::Deuteranopia,
        color_vision_strength: 65,
    };
    save_to(&path, &cfg).expect("save a11y.json");

    let loaded = load_from(&path);
    assert!(loaded.screen_reader);
    assert!(loaded.atspi_bridge);
    assert!(loaded.high_contrast);
    assert!(loaded.always_show_focus_ring);
    assert!(loaded.reduce_motion);
    assert_eq!(loaded.speech_rate, 42);
    assert_eq!(loaded.speech_locale.as_deref(), Some("uk"));
    assert_eq!(loaded.resolved_speech_locale(), "uk");
    assert_eq!(loaded.color_vision_mode, ColorVisionMode::Deuteranopia);
    assert_eq!(loaded.color_vision_strength, 65);

    // Bounds clamping + zero-Russian enforcement on load & save.
    let dirty = A11yConfig {
        speech_rate: 999,
        speech_locale: Some("ru_RU.UTF-8".into()),
        color_vision_mode: ColorVisionMode::Protanopia,
        color_vision_strength: 250,
        ..Default::default()
    };
    save_to(&path, &dirty).expect("save clamped");
    let sanitized = load_from(&path);
    assert_eq!(sanitized.speech_rate, 100);
    assert_eq!(sanitized.speech_locale, None);
    assert_ne!(sanitized.resolved_speech_locale(), "ru");
    assert_eq!(sanitized.color_vision_mode, ColorVisionMode::Protanopia);
    assert_eq!(sanitized.color_vision_strength, 100);

    // Corrupt JSON falls back safely to defaults.
    fs::write(&path, "{bad-json").unwrap();
    assert_eq!(load_from(&path), A11yConfig::default());
    assert!(load_checked_from(&path).is_err());

    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn test_focus_ring_color_and_orca_packages() {
    assert_eq!(
        ORCA_APT_PACKAGES,
        &["orca", "speech-dispatcher", "espeak-ng", "at-spi2-core"]
    );

    let hc_dark = focus_ring_color(true, true, (0, 120, 215));
    assert!(theme::contrast_ratio_rgb(hc_dark, (0x10, 0x18, 0x26)) >= 7.0);

    let hc_light = focus_ring_color(false, true, (0, 120, 215));
    assert!(theme::contrast_ratio_rgb(hc_light, (255, 255, 255)) >= 7.0);

    // Unreadable black accent on dark canvas is lifted cleanly.
    let lifted = focus_ring_color(true, false, (0, 0, 0));
    assert!(theme::contrast_ratio_rgb(lifted, (0x10, 0x18, 0x26)) >= 3.5);

    let mut cfg = A11yConfig::default();
    assert!(!should_show_focus_ring(&cfg, false, true));
    assert!(should_show_focus_ring(&cfg, true, true));
    cfg.always_show_focus_ring = true;
    assert!(should_show_focus_ring(&cfg, false, true));
}
