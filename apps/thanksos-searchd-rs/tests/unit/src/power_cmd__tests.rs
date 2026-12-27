// Tests moved from src/power_cmd.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn make_temp_root(tag: &str) -> PathBuf {
    let pkg = option_env!("CARGO_PKG_NAME").unwrap_or("pkg");
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-power-cmd-{pkg}-{tag}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_unit_and_data_rate_conversions() {
    let cases = [
        ("64 gb to mib", "61035.15625 MiB", "MiB"),
        ("2 tb to gib", "1862.645149 GiB", "GiB"),
        ("512 mb to kb", "512000 KB", "KB"),
        ("1000 mbps to mb/s", "125 MB/s", "MB/s"),
        ("100 km to mi", "62.13711922 mi", "mi"),
        ("72 f to c", "22.22222222 °C", "°C"),
        ("32 c to f", "89.6 °F", "°F"),
        ("10 kg to lb", "22.04622622 lb", "lb"),
        ("180 cm to ft", "5.905511811 ft", "ft"),
        ("240 mph to kmh", "386.24256 km/h", "km/h"),
    ];
    for (q, expected_val, expected_unit) in cases {
        let it = evaluate_unit_conversion(q)
            .unwrap_or_else(|| panic!("expected conversion for {q:?}"));
        assert_eq!(it.item_type, "calc", "{q}");
        assert_eq!(it.value, expected_val, "value mismatch for {q}");
        assert_eq!(it.unit, expected_unit, "unit mismatch for {q}");
        assert_eq!(it.name, format!("= {expected_val}"), "name mismatch for {q}");
        assert!(!it.alt_value.is_empty(), "numeric alt_value missing for {q}");
        assert!(!it.badge.is_empty(), "badge missing for {q}");
    }
    // Compact spacing and negative temperatures
    assert_eq!(
        evaluate_unit_conversion("-40c to f").map(|r| r.value),
        Some("-40 °F".into())
    );
    assert_eq!(
        evaluate_unit_conversion("1 gbps in mib/s").map(|r| r.unit),
        Some("MiB/s".into())
    );
    // Non-unit / unrelated text never triggers unit converter
    assert!(evaluate_unit_conversion("go to home").is_none());
    assert!(evaluate_unit_conversion("255 to hex").is_none());
}

#[test]
fn test_color_swatch_inspector_hex_rgb_hsl_and_contrast() {
    let blue = evaluate_color_inspector("#0063b1").expect("#0063b1");
    assert_eq!(blue.item_type, "color");
    assert_eq!(blue.name, "#0063B1");
    assert_eq!(blue.value, "#0063B1");
    assert_eq!(blue.color_rgb, Some([0, 99, 177]));
    assert_eq!(blue.alt_value, "rgb(0, 99, 177)");
    assert_eq!(blue.third_value, "hsl(206°, 100%, 35%)");
    assert!(blue.sub.contains("rgb(0, 99, 177)"));
    assert!(blue.sub.contains("hsl(206°, 100%, 35%)"));
    assert!(blue.sub.contains("dark"));
    assert!(blue.sub.contains("light"));

    let cream = evaluate_color_inspector("#FAF5EB").expect("#FAF5EB");
    assert_eq!(cream.color_rgb, Some([250, 245, 235]));
    assert_eq!(cream.alt_value, "rgb(250, 245, 235)");

    let via_rgb = evaluate_color_inspector("rgb(0, 99, 177)").expect("rgb(...)");
    assert_eq!(via_rgb.name, "#0063B1");
    assert_eq!(via_rgb.color_rgb, Some([0, 99, 177]));
    assert_eq!(via_rgb.third_value, "hsl(206°, 100%, 35%)");

    // Shorthand 3-digit hex & out-of-range rejection
    let short = evaluate_color_inspector("#f80").expect("#f80");
    assert_eq!(short.color_rgb, Some([255, 136, 0]));
    assert!(evaluate_color_inspector("rgb(300, 0, 0)").is_none());
    assert!(evaluate_color_inspector("#12345").is_none());
}

#[test]
fn test_theme_fuzzy_matching_covers_all_presets() {
    let queries = [
        ("theme warm cream", "warm-cream"),
        ("theme obsidian", "thanksos-obsidian"),
        ("theme midnight neon", "midnight-neon"),
        ("theme sakura", "sakura-pastel"),
        ("theme esports", "esports-stealth"),
        ("theme classic", "classic-sharp"),
        ("theme latte", "latte-linen"),
        ("theme sky", "sky-pastel"),
        ("theme nordic", "nordic-slate"),
        ("theme amber", "amber-dusk"),
    ];
    for (q, expected_id) in queries {
        let hits = evaluate_os_commands(q);
        assert!(!hits.is_empty(), "expected hits for {q:?}");
        assert_eq!(hits[0].cmd_kind, "theme");
        assert_eq!(hits[0].cmd_target, expected_id, "query {q:?} matched wrong top theme");
        assert_eq!(hits[0].swatch_colors.len(), 4);
    }
    // Bare `theme` lists all 10 curated themes
    assert_eq!(evaluate_os_commands("theme").len(), 10);
}

#[ignore = "locale pack cut"]
#[test]
fn test_lang_fuzzy_matching_covers_111_and_strict_zero_russian() {
    assert_eq!(LOCALES.len(), 111);
    for (q, expected_code) in [
        ("lang uk", "uk"),
        ("lang ukrainian", "uk"),
        ("lang en", "en"),
        ("lang de", "de"),
        ("lang german", "de"),
        ("lang ja", "ja"),
        ("lang japanese", "ja"),
        ("lang pt-BR", "pt-BR"),
        ("lang zh-Hant", "zh-Hant"),
    ] {
        let hits = evaluate_os_commands(q);
        assert!(!hits.is_empty(), "expected language hits for {q:?}");
        assert_eq!(hits[0].cmd_kind, "lang");
        assert_eq!(hits[0].cmd_target, expected_code, "query {q:?}");
    }

    // Verify ALL 111 locales resolve cleanly when queried by code
    for meta in LOCALES {
        let q = format!("lang {}", meta.code);
        let hits = evaluate_os_commands(&q);
        assert!(
            hits.iter().any(|h| h.cmd_target == meta.code),
            "locale {} not returned by {q:?}",
            meta.code
        );
        assert!(!i18n::is_blocked_locale_tag(meta.code));
    }

    // Strict ZERO-Russian checks!
    for blocked in [
        "lang ru",
        "lang ru_RU",
        "lang ru-RU",
        "lang rus",
        "lang russian",
        "lang \u{0440}\u{0443}\u{0441}\u{0441}\u{043a}\u{0438}\u{0439}",
        "lang \u{0440}\u{043e}\u{0441}\u{0456}\u{0439}\u{0441}\u{044c}\u{043a}\u{0430}",
    ] {
        let hits = evaluate_os_commands(blocked);
        assert!(
            hits.is_empty(),
            "blocked Russian query {blocked:?} must return ZERO hits, got {hits:?}"
        );
    }
    let rep = execute_power_command("lang", "ru", None, true);
    assert!(!rep.ok);
}

#[ignore = "locale pack cut"]
#[test]
fn test_wallpaper_fuzzy_matching_and_guarded_temp_execution() {
    for (q, expected_id) in [
        ("wallpaper borealis", "borealis"),
        ("wallpaper comets", "comets"),
        ("wallpaper rain", "rain"),
        ("wallpaper sakura", "sakura"),
        ("wallpaper silk", "silk"),
        ("wallpaper synthwave", "synthwave"),
        ("wallpaper chevron", "chevron"),
    ] {
        let hits = evaluate_os_commands(q);
        assert!(!hits.is_empty(), "expected wallpaper hits for {q:?}");
        assert_eq!(hits[0].cmd_kind, "wallpaper");
        assert_eq!(hits[0].cmd_target, expected_id, "query {q:?}");
        assert_eq!(hits[0].swatch_colors.len(), 4);
    }

    // Non-tmp config root is strictly guarded in tests/agent sessions!
    let real_like = PathBuf::from("/home/someone/.config/thanksos");
    assert!(is_mutation_blocked(&real_like));
    let guarded = execute_power_command("theme", "warm-cream", Some(&real_like), false);
    assert!(guarded.ok && guarded.dry_run && !guarded.applied);

    // Temp sandbox executes full config writes cleanly without touching ~/.config
    let tmp = make_temp_root("exec");
    let t_rep = execute_power_command("theme", "warm-cream", Some(&tmp), false);
    assert!(t_rep.ok && t_rep.applied && !t_rep.dry_run);
    let theme_json = config::read(&tmp.join("shell/theme.json"));
    assert_eq!(theme_json.get("active_preset").and_then(Value::as_str), Some("warm-cream"));
    assert_eq!(theme_json.get("shell").and_then(Value::as_str), Some("light"));

    let l_rep = execute_power_command("lang", "uk", Some(&tmp), false);
    assert!(l_rep.ok && l_rep.applied);
    assert_eq!(
        i18n::load_locale_from(&tmp.join("locale.json")).as_deref(),
        Some("uk")
    );
    let region_json = config::read(&tmp.join("shell/region.json"));
    assert_eq!(
        region_json.get("display_language").and_then(Value::as_str),
        Some("uk_UA.UTF-8")
    );
    assert!(
        !tmp.join("region.json").exists(),
        "lang must write to shell/region.json, not root region.json"
    );

    let w_rep = execute_power_command("wallpaper", "borealis", Some(&tmp), false);
    assert!(w_rep.ok && w_rep.applied);
    let d_cfg = config::read(&tmp.join("desktop/config.json"));
    assert_eq!(
        d_cfg.get("wallpaper").and_then(|v| v.get("mode")).and_then(Value::as_str),
        Some("live")
    );
    assert_eq!(
        d_cfg.get("wallpaper").and_then(|v| v.get("live")).and_then(Value::as_str),
        Some("aurora-silk")
    );
    assert_eq!(
        d_cfg.get("wallpaper").and_then(|v| v.get("live_color")).and_then(Value::as_str),
        Some("borealis")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_kelvin_sign_unit_conversion_never_panics() {
    for q in ["100K to C", "100 K to C", "300 K to K", "K to C"] {
        let r = std::panic::catch_unwind(|| evaluate_unit_conversion(q));
        assert!(r.is_ok(), "panicked on Kelvin sign query {q:?}");
    }
}
