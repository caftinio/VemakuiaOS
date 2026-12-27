// Tests moved from src/themes_gallery.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_config_root(label: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-themes-gallery-{label}-{}-{}",
        std::process::id(),
        TEST_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn curated_presets_count_unique_ids_and_valid_hex_strings() {
    let all = all_themes();
    assert_eq!(all.len(), 10, "expected 10 curated built-in themes");

    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for p in all {
        assert!(!p.id.is_empty());
        assert!(!p.name.is_empty());
        assert!(!p.tagline.is_empty());
        assert!(ids.insert(p.id), "duplicate preset id: {}", p.id);
        assert!(names.insert(p.name), "duplicate preset name: {}", p.name);

        let acc = theme::parse_hex(p.accent_hex)
            .unwrap_or_else(|| panic!("{}: invalid accent_hex {}", p.id, p.accent_hex));
        let acc_rgb = theme::hex_to_rgb(&acc).unwrap();
        assert_eq!(p.preview_swatches[1], p.surface_bg, "{}: swatch[1]", p.id);
        assert_eq!(p.preview_swatches[2], p.card_bg, "{}: swatch[2]", p.id);
        assert_eq!(p.preview_swatches[3], acc_rgb, "{}: swatch[3]", p.id);

        if let Some(ft) = p.frame_tint_hex {
            assert!(theme::parse_hex(ft).is_some(), "{}: invalid frame_tint_hex {ft}", p.id);
        }
        if let Some(tb) = p.taskbar_tint_hex {
            assert!(theme::parse_hex(tb).is_some(), "{}: invalid taskbar_tint_hex {tb}", p.id);
        }
    }
}

#[test]
fn every_preset_passes_wcag_aa_contrast_on_surface_and_card() {
    for p in all_themes() {
        let on_surface = contrast_ratio(p.text_fg, p.surface_bg);
        let on_card = contrast_ratio(p.text_fg, p.card_bg);
        assert!(
            on_surface >= 4.5,
            "{}: text_fg on surface_bg contrast {:.2} < 4.5",
            p.id,
            on_surface
        );
        assert!(
            on_card >= 4.5,
            "{}: text_fg on card_bg contrast {:.2} < 4.5",
            p.id,
            on_card
        );

        let muted_surface = contrast_ratio(p.muted_fg, p.surface_bg);
        let muted_card = contrast_ratio(p.muted_fg, p.card_bg);
        assert!(
            muted_surface >= 4.5,
            "{}: muted_fg on surface_bg contrast {:.2} < 4.5",
            p.id,
            muted_surface
        );
        assert!(
            muted_card >= 4.5,
            "{}: muted_fg on card_bg contrast {:.2} < 4.5",
            p.id,
            muted_card
        );

        if let Some(tb_hex) = p.taskbar_tint_hex {
            let tb_rgb = theme::hex_to_rgb(tb_hex).unwrap();
            let on_tb = contrast_ratio(p.text_fg, tb_rgb);
            assert!(
                on_tb >= 4.5,
                "{}: text_fg on taskbar_tint contrast {:.2} < 4.5",
                p.id,
                on_tb
            );
        }
    }
}

#[test]
fn lookup_and_category_filtering_cover_all_categories() {
    for cat in ThemeCategory::ALL {
        assert_eq!(ThemeCategory::from_str_opt(cat.as_str()), Some(cat));
        assert!(!themes_by_category(cat).is_empty(), "empty category: {cat:?}");
    }

    let warm = find_theme("warm-cream").expect("warm-cream exists");
    assert_eq!(warm.category, ThemeCategory::CozyWarm);
    assert!(!warm.dark_mode);
    assert_eq!(warm.surface_bg, (0xfa, 0xf5, 0xeb));
    assert_eq!(warm.card_bg, (0xff, 0xfd, 0xf8));
    assert_eq!(warm.text_fg, (0x2c, 0x24, 0x1e));
    assert_eq!(warm.accent_hex, "#c85a32");
    assert_eq!(warm.taskbar_tint_hex, Some("#efe4d2"));

    assert_eq!(find_theme("  WARM-CREAM "), Some(warm));
    assert!(find_theme("nonexistent-theme").is_none());
    assert!(find_theme("").is_none());

    let classic = find_theme("classic-sharp").expect("classic-sharp exists");
    assert!(!classic.rounded_corners);
    assert_eq!(classic.corner_radius(), 0);
    assert_eq!(classic.ui_style(), UiStyle::Classic);

    let stealth = find_theme("esports-stealth").expect("esports-stealth exists");
    assert!(!stealth.rounded_corners);
    assert_eq!(stealth.category, ThemeCategory::EsportsDark);
}

#[test]
fn json_serialization_and_resolution_round_trip() {
    for p in all_themes() {
        let val = p.to_json();
        let raw = p.to_json_string();
        let parsed: Value = serde_json::from_str(&raw).expect("valid JSON");
        assert_eq!(parsed, val);
        assert_eq!(ThemePreset::from_json(&parsed), Some(p));
    }
}

#[test]
fn apply_theme_to_config_dir_writes_valid_json_and_preserves_siblings() {
    let root = temp_config_root("apply");

    // Pre-populate unrelated sibling keys in each config file to verify merge_write preserves them.
    let shell_dir = root.join("shell");
    let desktop_dir = root.join("desktop");
    let taskbar_dir = root.join("taskbar");
    let frames_dir = root.join("frames");
    for d in [&shell_dir, &desktop_dir, &taskbar_dir, &frames_dir] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(shell_dir.join("theme.json"), r#"{"custom_flag":true}"#).unwrap();
    fs::write(desktop_dir.join("config.json"), r#"{"icon_size":64}"#).unwrap();
    fs::write(taskbar_dir.join("config.json"), r#"{"alignment":"center"}"#).unwrap();
    fs::write(frames_dir.join("config.json"), r#"{"button_side":"left"}"#).unwrap();

    // 1. Cozy warm solid-color light theme with sandstone taskbar tint
    let warm = find_theme("warm-cream").unwrap();
    apply_theme_to_config_dir(warm, &root).unwrap();

    assert_eq!(active_theme_id_from_dir(&root).as_deref(), Some("warm-cream"));

    let th = config::read(&shell_dir.join("theme.json"));
    assert_eq!(th.get("apps"), Some(&json!("light")));
    assert_eq!(th.get("shell"), Some(&json!("light")));
    assert_eq!(th.get("accent"), Some(&json!("#c85a32")));
    assert_eq!(th.get("ui_style"), Some(&json!("modern")));
    assert_eq!(th.get("taskbar_bg"), Some(&json!("#efe4d2")));
    assert_eq!(th.get("custom_flag"), Some(&json!(true)));
    assert_eq!(
        config::get_in(&th, "modern_colors.canvas"),
        Some(&json!("#faf5eb"))
    );
    assert_eq!(
        config::get_in(&th, "modern_colors.card"),
        Some(&json!("#fffdf8"))
    );

    let fr = config::read(&frames_dir.join("config.json"));
    assert_eq!(fr.get("corner_radius"), Some(&json!(12)));
    assert_eq!(fr.get("button_style"), Some(&json!("modern")));
    assert_eq!(fr.get("title_active"), Some(&json!("#f0e7d8")));
    assert_eq!(fr.get("button_side"), Some(&json!("left")));

    let tb = config::read(&taskbar_dir.join("config.json"));
    assert_eq!(tb.get("style"), Some(&json!("modern")));
    assert_eq!(tb.get("accent"), Some(&json!(false)));
    assert_eq!(tb.get("alignment"), Some(&json!("center")));
    assert_eq!(
        config::get_in(&tb, "colors.background"),
        Some(&json!("#efe4d2"))
    );

    let dk = config::read(&desktop_dir.join("config.json"));
    assert_eq!(dk.get("icon_size"), Some(&json!(64)));
    assert_eq!(config::get_in(&dk, "wallpaper.mode"), Some(&json!("color")));
    assert_eq!(
        config::get_in(&dk, "wallpaper.color"),
        Some(&json!("#4a372d"))
    );
    assert_eq!(config::get_in(&dk, "wallpaper.live"), Some(&json!("off")));

    // 2. Switch to solid dark theme (nordic-slate)
    let nordic = find_theme("nordic-slate").unwrap();
    apply_theme_to_config_dir(nordic, &root).unwrap();

    let th2 = config::read(&shell_dir.join("theme.json"));
    assert_eq!(th2.get("apps"), Some(&json!("dark")));
    assert_eq!(th2.get("accent"), Some(&json!("#64b5f6")));
    let dk2 = config::read(&desktop_dir.join("config.json"));
    assert_eq!(config::get_in(&dk2, "wallpaper.mode"), Some(&json!("color")));
    assert_eq!(
        config::get_in(&dk2, "wallpaper.color"),
        Some(&json!("#092a38"))
    );
    assert_eq!(config::get_in(&dk2, "wallpaper.live"), Some(&json!("off")));

    // 3. Switch to sharp classic static-asset theme (classic-sharp) -> clears custom tints!
    let classic = find_theme("classic-sharp").unwrap();
    apply_theme_to_config_dir(classic, &root).unwrap();

    let th3 = config::read(&shell_dir.join("theme.json"));
    assert_eq!(th3.get("ui_style"), Some(&json!("classic")));
    assert!(th3.get("taskbar_bg").is_none());

    let fr3 = config::read(&frames_dir.join("config.json"));
    assert_eq!(fr3.get("corner_radius"), Some(&json!(0)));
    assert_eq!(fr3.get("button_style"), Some(&json!("classic")));
    assert!(fr3.get("title_active").is_none());

    let tb3 = config::read(&taskbar_dir.join("config.json"));
    assert_eq!(tb3.get("style"), Some(&json!("classic")));
    assert!(config::get_in(&tb3, "colors.background").is_none());

    let dk3 = config::read(&desktop_dir.join("config.json"));
    assert_eq!(
        config::get_in(&dk3, "wallpaper.mode"),
        Some(&json!("picture"))
    );
    assert!(config::get_in(&dk3, "wallpaper.image")
        .and_then(Value::as_str)
        .is_some_and(|s| {
            s.ends_with("thanksos-midnight-silk-4k.jpg")
                || s.ends_with("thanksos-midnight-silk-4k.png")
        }));
    assert_eq!(config::get_in(&dk3, "wallpaper.live"), Some(&json!("off")));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn contrast_ratio_matches_wcag_reference_points() {
    assert!((contrast_ratio((255, 255, 255), (0, 0, 0)) - 21.0).abs() < 0.01);
    assert!((contrast_ratio((128, 128, 128), (128, 128, 128)) - 1.0).abs() < 0.001);
}

#[test]
fn apply_every_builtin_preset_round_trips_theme_readers() {
    const EXPECTED_IDS: [&str; 10] = [
        "thanksos-obsidian",
        "midnight-neon",
        "warm-cream",
        "latte-linen",
        "sakura-pastel",
        "sky-pastel",
        "nordic-slate",
        "esports-stealth",
        "amber-dusk",
        "classic-sharp",
    ];
    for id in EXPECTED_IDS {
        assert!(find_theme(id).is_some(), "missing expected preset {id}");
    }

    let root = temp_config_root("all10");
    for p in all_themes() {
        apply_theme_to_config_dir(p, &root).unwrap();
        let theme_json = root.join("shell").join("theme.json");
        let (apps, shell, accent) = theme::read_theme_from(&theme_json);
        let want_mode = if p.dark_mode { ThemeMode::Dark } else { ThemeMode::Light };
        assert_eq!(apps, want_mode, "{}", p.id);
        assert_eq!(shell, want_mode, "{}", p.id);
        assert_eq!(accent, theme::parse_hex(p.accent_hex).unwrap(), "{}", p.id);
        assert_eq!(
            theme::read_ui_style_from(&theme_json),
            if p.rounded_corners { UiStyle::Modern } else { UiStyle::Classic },
            "{}",
            p.id
        );
        assert_eq!(active_theme_id_from_dir(&root).as_deref(), Some(p.id));
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn apply_accent_on_bars_and_rejects_bad_hex() {
    let root = temp_config_root("accent_bars");
    let mut custom = *find_theme("thanksos-obsidian").unwrap();
    custom.accent_on_bars = true;
    custom.taskbar_tint_hex = Some("#112233");
    apply_theme_to_config_dir(&custom, &root).unwrap();

    let tb = config::read(&root.join("taskbar").join("config.json"));
    assert_eq!(tb.get("accent"), Some(&json!(true)));
    assert!(config::get_in(&tb, "colors.background").is_none());
    let fr = config::read(&root.join("frames").join("config.json"));
    assert_eq!(fr.get("title_follow_accent"), Some(&json!(true)));
    assert_eq!(fr.get("accent_border"), Some(&json!(true)));

    let mut broken = custom;
    broken.accent_hex = "not-hex";
    assert!(apply_theme_to_config_dir(&broken, &root).is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn resolve_static_wallpaper_path_finds_existing_and_falls_back() {
    let root = temp_config_root("wp_resolve");
    let existing = root.join("thanksos-crimson-chevron-4k.png");
    fs::write(&existing, b"png").unwrap();

    assert_eq!(
        resolve_static_wallpaper_path_in("thanksos-crimson-chevron-4k", std::slice::from_ref(&root)),
        existing.to_string_lossy()
    );
    assert_eq!(
        resolve_static_wallpaper_path_in(
            "thanksos-crimson-chevron-4k.jpg",
            std::slice::from_ref(&root)
        ),
        existing.to_string_lossy()
    );
    assert_eq!(
        resolve_static_wallpaper_path_in("/abs/custom.jpg", std::slice::from_ref(&root)),
        "/abs/custom.jpg"
    );
    assert_eq!(
        resolve_static_wallpaper_path_in("thanksos-missing-4k.jpg", std::slice::from_ref(&root)),
        "/usr/share/backgrounds/thanksos/thanksos-missing-4k.jpg"
    );
    assert_eq!(
        resolve_static_wallpaper_path_in("thanksos-missing-4k", std::slice::from_ref(&root)),
        "/usr/share/backgrounds/thanksos/thanksos-missing-4k.jpg"
    );
    assert_eq!(
        resolve_static_wallpaper_path_in("", std::slice::from_ref(&root)),
        ""
    );
    assert_eq!(resolve_static_wallpaper_path("   "), "");
    let abs_stem = root.join("thanksos-crimson-chevron-4k");
    assert_eq!(
        resolve_static_wallpaper_path_in(
            &abs_stem.to_string_lossy(),
            std::slice::from_ref(&root)
        ),
        existing.to_string_lossy()
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn light_solid_wallpapers_pop_against_windows_and_white_desktop_labels() {
    for id in ["warm-cream", "latte-linen", "sky-pastel"] {
        let p = find_theme(id).expect("light preset exists");
        assert!(!p.dark_mode);
        let WallpaperPresetHint::SolidColor(wp_rgb) = p.wallpaper_hint else {
            panic!("{id} should use SolidColor wallpaper");
        };
        assert_eq!(p.preview_swatches[0], wp_rgb, "{id}: swatch[0] matches wallpaper");
        let label_contrast = contrast_ratio((255, 255, 255), wp_rgb);
        let window_sep = contrast_ratio(p.surface_bg, wp_rgb);
        assert!(
            label_contrast >= 7.0,
            "{id}: white desktop icon label contrast {label_contrast:.2} < 7.0"
        );
        assert!(
            window_sep >= 7.0,
            "{id}: floating window contrast {window_sep:.2} < 7.0"
        );
    }
}

#[test]
fn custom_theme_round_trip_all_10_presets_and_identical_config_apply() {
    for p in all_themes() {
        let custom = CustomTheme::from_preset(p);
        let report = validate_custom_theme(&custom)
            .unwrap_or_else(|e| panic!("{} validation failed: {e}", p.id));
        assert!(report.passes_aa, "{}: expected AA pass", p.id);
        assert!(report.surface_contrast >= 4.5, "{}", p.id);
        assert!(report.card_contrast >= 4.5, "{}", p.id);
        assert!(report.muted_contrast >= 4.5, "{}", p.id);

        let json_text = to_thanksos_theme_json(&custom);
        let reparsed = parse_thanksos_theme_json(&json_text)
            .unwrap_or_else(|e| panic!("{} parse failed: {e}", p.id));
        assert_eq!(reparsed, custom, "{} JSON round-trip mismatch", p.id);

        let dir_builtin = temp_config_root("cmp-builtin");
        let dir_custom = temp_config_root("cmp-custom");
        apply_theme_to_config_dir(p, &dir_builtin).unwrap();
        apply_custom_theme_to_config_dir(&reparsed, &dir_custom).unwrap();

        for rel in [
            "shell/theme.json",
            "frames/config.json",
            "taskbar/config.json",
            "desktop/config.json",
        ] {
            let b_val = config::read(&dir_builtin.join(rel));
            let c_val = config::read(&dir_custom.join(rel));
            assert_eq!(c_val, b_val, "{}: mismatch in {rel}", p.id);
        }
        let _ = fs::remove_dir_all(&dir_builtin);
        let _ = fs::remove_dir_all(&dir_custom);
    }
}

#[test]
fn user_themes_save_load_import_export_delete_and_apply_in_temp_dir() {
    let xdg_root = temp_config_root("user-themes");
    let thanksos_root = xdg_root.join("thanksos");
    let themes_dir = user_themes_dir(&xdg_root);
    assert_eq!(themes_dir, thanksos_root.join("themes"));

    let mut custom = CustomTheme::from_preset(find_theme("midnight-neon").unwrap());
    custom.id = slugify_theme_id("Cyber Biolume 2026!!");
    assert_eq!(custom.id, "cyber-biolume-2026");
    custom.name = "Cyber Biolume".to_string();
    custom.author = "Community".to_string();
    custom.tagline = "Deep indigo shell with bioluminescent live backdrop".to_string();
    custom.accent_hex = "#14f195".to_string();
    custom.preview_swatches[3] = (0x14, 0xf1, 0x95);

    let saved_path = save_user_theme_to(&custom, &xdg_root).unwrap();
    assert_eq!(saved_path, themes_dir.join("cyber-biolume-2026.thanksos-theme.json"));
    assert!(saved_path.is_file());

    // Non-theme files and corrupt files are safely ignored.
    fs::write(themes_dir.join("notes.txt"), "ignore me").unwrap();
    fs::write(themes_dir.join("broken.thanksos-theme.json"), "{broken json").unwrap();

    let loaded = load_user_themes_from(&xdg_root);
    assert_eq!(loaded, vec![custom.clone()]);

    // Export to external file, then import into a second isolated config root.
    let export_path = xdg_root.join("exported.thanksos-theme.json");
    export_theme_file(&custom, &export_path).unwrap();
    let xdg_root2 = temp_config_root("user-themes-import");
    let imported = import_theme_file_into(&export_path, &xdg_root2).unwrap();
    assert_eq!(imported, custom);
    assert_eq!(load_user_themes_from(&xdg_root2), vec![custom.clone()]);

    // Apply custom theme to isolated thanksos config dir.
    apply_custom_theme_to_config_dir(&imported, &thanksos_root).unwrap();
    assert_eq!(
        active_theme_id_from_dir(&thanksos_root).as_deref(),
        Some("cyber-biolume-2026")
    );
    let dk = config::read(&thanksos_root.join("desktop").join("config.json"));
    assert_eq!(config::get_in(&dk, "wallpaper.mode"), Some(&json!("color")));
    assert_eq!(
        config::get_in(&dk, "wallpaper.color"),
        Some(&json!("#0c1838"))
    );
    assert_eq!(config::get_in(&dk, "wallpaper.live"), Some(&json!("off")));

    // Delete removes existing file and returns false on second attempt.
    assert!(delete_user_theme_from("cyber-biolume-2026", &xdg_root).unwrap());
    assert!(!delete_user_theme_from("cyber-biolume-2026", &xdg_root).unwrap());
    assert!(load_user_themes_from(&xdg_root).is_empty());

    let _ = fs::remove_dir_all(&xdg_root);
    let _ = fs::remove_dir_all(&xdg_root2);
}

#[test]
fn security_rejects_traversal_xss_bad_hex_and_oversized_payloads() {
    let base = CustomTheme::from_preset(find_theme("thanksos-obsidian").unwrap());
    let xdg_root = temp_config_root("security");

    // 1. Path traversal IDs rejected across validate, JSON parse, save, and delete
    for bad_id in ["../evil", "a/b", "a\\b", "..", ".", "-lead", "trail-", "UPPER", ""] {
        let mut t = base.clone();
        t.id = bad_id.to_string();
        assert!(validate_custom_theme(&t).is_err(), "accepted bad id {bad_id:?}");
        assert!(save_user_theme_to(&t, &xdg_root).is_err());
        assert!(delete_user_theme_from(bad_id, &xdg_root).is_err());

        let mut val = base.to_json();
        val["id"] = json!(bad_id);
        let raw = serde_json::to_string(&val).unwrap();
        assert!(parse_thanksos_theme_json(&raw).is_err(), "parsed bad id {bad_id:?}");
    }

    // Traversal in wallpaper_scene
    for bad_scene in ["../../etc/passwd", "/abs/path", "sub\\file", "<script>"] {
        let mut t = base.clone();
        t.wallpaper_mode = "static".to_string();
        t.wallpaper_scene = Some(bad_scene.to_string());
        assert!(validate_custom_theme(&t).is_err(), "accepted bad scene {bad_scene:?}");
    }

    // 2. HTML/script injection, control chars, and bidi overrides rejected in metadata
    for bad_text in [
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "javascript:alert(1)",
        "vbscript:msgbox(1)",
        "data:text/html,<svg>",
        "bad\nline",
        "null\0byte",
        "bidi\u{202e}override",
    ] {
        let mut t1 = base.clone();
        t1.name = bad_text.to_string();
        assert!(validate_custom_theme(&t1).is_err(), "accepted bad name {bad_text:?}");

        let mut t2 = base.clone();
        t2.author = bad_text.to_string();
        assert!(validate_custom_theme(&t2).is_err(), "accepted bad author {bad_text:?}");

        let mut t3 = base.clone();
        t3.tagline = bad_text.to_string();
        assert!(validate_custom_theme(&t3).is_err(), "accepted bad tagline {bad_text:?}");
    }

    // 3. Empty / whitespace-only / oversized metadata
    let mut empty_name = base.clone();
    empty_name.name = "   ".to_string();
    assert!(validate_custom_theme(&empty_name).is_err());

    let mut long_name = base.clone();
    long_name.name = "A".repeat(41);
    assert!(validate_custom_theme(&long_name).is_err());

    let mut long_author = base.clone();
    long_author.author = "B".repeat(33);
    assert!(validate_custom_theme(&long_author).is_err());

    let mut long_tagline = base.clone();
    long_tagline.tagline = "C".repeat(101);
    assert!(validate_custom_theme(&long_tagline).is_err());

    let mut long_id = base.clone();
    long_id.id = "x".repeat(49);
    assert!(validate_custom_theme(&long_id).is_err());

    // 4. Bad hex strings (including "+12345" sign quirk)
    for bad_hex in ["not-hex", "#123", "#12345", "#+12345", "#zzzzzz", "0078d7"] {
        let mut t = base.clone();
        t.accent_hex = bad_hex.to_string();
        assert!(validate_custom_theme(&t).is_err(), "accepted bad accent {bad_hex:?}");

        let mut t_ft = base.clone();
        t_ft.frame_tint_hex = Some(bad_hex.to_string());
        assert!(validate_custom_theme(&t_ft).is_err(), "accepted bad frame_tint {bad_hex:?}");

        let mut t_tb = base.clone();
        t_tb.taskbar_tint_hex = Some(bad_hex.to_string());
        assert!(validate_custom_theme(&t_tb).is_err(), "accepted bad taskbar_tint {bad_hex:?}");

        let mut t_wp = base.clone();
        t_wp.wallpaper_mode = "color".to_string();
        t_wp.wallpaper_scene = None;
        t_wp.wallpaper_color = Some(bad_hex.to_string());
        assert!(validate_custom_theme(&t_wp).is_err(), "accepted bad wp_color {bad_hex:?}");
    }

    // 5. Wrong schema_version & oversized payload
    let mut bad_ver = base.to_json();
    bad_ver["schema_version"] = json!(99);
    assert!(parse_thanksos_theme_json(&serde_json::to_string(&bad_ver).unwrap()).is_err());

    let mut huge_val = base.to_json();
    huge_val["tagline"] = json!("x".repeat(MAX_THEME_FILE_BYTES + 128));
    let huge_raw = serde_json::to_string(&huge_val).unwrap();
    assert!(parse_thanksos_theme_json(&huge_raw).is_err());

    let huge_path = xdg_root.join("huge.thanksos-theme.json");
    fs::write(&huge_path, &huge_raw).unwrap();
    assert!(import_theme_file_into(&huge_path, &xdg_root).is_err());

    // 6. Auto-slugify when "id" is omitted from valid JSON
    let mut omitted_id = base.to_json();
    omitted_id.as_object_mut().unwrap().remove("id");
    omitted_id["name"] = json!("Twilight Cozy Mix");
    let auto_parsed = parse_thanksos_theme_json(&serde_json::to_string(&omitted_id).unwrap()).unwrap();
    assert_eq!(auto_parsed.id, "twilight-cozy-mix");

    // Omitted id + Ukrainian Cyrillic name transliterates cleanly into ASCII slug
    let mut uk_name = base.to_json();
    uk_name.as_object_mut().unwrap().remove("id");
    uk_name["name"] = json!("Нічна Тема");
    let uk_parsed = parse_thanksos_theme_json(&serde_json::to_string(&uk_name).unwrap()).unwrap();
    assert_eq!(uk_parsed.id, "nichna-tema");

    // Omitted id + pure-symbol name that slugifies empty falls back to "custom-theme"
    let mut symbols_only = base.to_json();
    symbols_only.as_object_mut().unwrap().remove("id");
    symbols_only["name"] = json!("*** !!!");
    let fallback_parsed =
        parse_thanksos_theme_json(&serde_json::to_string(&symbols_only).unwrap()).unwrap();
    assert_eq!(fallback_parsed.id, "custom-theme");

    // Apply normalizes wrong dark_mode polarity & fixes failing AA ink automatically
    let mut bad_apply = CustomTheme::from_preset(find_theme("warm-cream").unwrap());
    bad_apply.dark_mode = true; // wrong polarity for light surface
    bad_apply.text_fg = bad_apply.surface_bg; // unreadable
    let apply_root = temp_config_root("apply-polarity-fix");
    apply_custom_theme_to_config_dir(&bad_apply, &apply_root).unwrap();
    let sh = config::read(&apply_root.join("shell").join("theme.json"));
    assert_eq!(sh.get("apps"), Some(&json!("light")));
    let fixed_text = parse_rgb_value(
        config::get_in(&sh, "modern_colors.text").unwrap(),
        "text",
    )
    .unwrap();
    assert!(contrast_ratio(fixed_text, bad_apply.surface_bg) >= 4.5);
    let _ = fs::remove_dir_all(&apply_root);

    let _ = fs::remove_dir_all(&xdg_root);
}

#[test]
fn contrast_audit_and_auto_fix_ink_cover_dark_light_midgrey_and_split() {
    // Dark theme with unreadable dark text
    let mut dark_bad = CustomTheme::from_preset(find_theme("thanksos-obsidian").unwrap());
    dark_bad.text_fg = (20, 24, 32);
    dark_bad.muted_fg = (18, 22, 28);
    let r_bad = validate_custom_theme(&dark_bad).unwrap();
    assert!(!r_bad.passes_aa);
    assert!(r_bad.surface_contrast < 4.5);
    assert!(r_bad.card_contrast < 4.5);

    auto_fix_ink(&mut dark_bad);
    let r_fixed = validate_custom_theme(&dark_bad).unwrap();
    assert!(r_fixed.passes_aa);
    assert!(r_fixed.surface_contrast >= 4.5);
    assert!(r_fixed.card_contrast >= 4.5);
    assert!(r_fixed.muted_contrast >= 4.5);

    // Light theme with unreadable pale text
    let mut light_bad = CustomTheme::from_preset(find_theme("warm-cream").unwrap());
    light_bad.text_fg = (245, 240, 230);
    light_bad.muted_fg = (235, 228, 218);
    assert!(!validate_custom_theme(&light_bad).unwrap().passes_aa);
    auto_fix_ink(&mut light_bad);
    let r_light = validate_custom_theme(&light_bad).unwrap();
    assert!(r_light.passes_aa);
    assert!(r_light.muted_contrast >= 4.5);

    // Mid-grey background where white is < 4.5 (3.95) and black is >= 4.5 (5.32)
    let mut mid = light_bad.clone();
    mid.surface_bg = (128, 128, 128);
    mid.card_bg = (128, 128, 128);
    mid.text_fg = (132, 132, 132);
    mid.muted_fg = (126, 126, 126);
    auto_fix_ink(&mut mid);
    let r_mid = validate_custom_theme(&mid).unwrap();
    assert!(r_mid.passes_aa);
    assert!(r_mid.muted_contrast >= 4.5);

    // Pathological split surface/card: pure black surface + pure white card
    let mut split = dark_bad.clone();
    split.surface_bg = (0, 0, 0);
    split.card_bg = (255, 255, 255);
    split.text_fg = (0, 0, 0);
    split.muted_fg = (255, 255, 255);
    auto_fix_ink(&mut split);
    let r_split = validate_custom_theme(&split).unwrap();
    assert!(r_split.passes_aa);
    assert!(r_split.muted_contrast >= 4.5);
}

#[test]
fn capture_current_from_saves_and_faithfully_restores_user_setup() {
    let xdg_root = temp_config_root("capture-restore");
    let thanksos_root = xdg_root.join("thanksos");

    // Build a bespoke user setup across shell, frames, taskbar, and desktop
    let mut hand_tuned = CustomTheme::from_preset(find_theme("midnight-neon").unwrap());
    hand_tuned.id = "my-rig-night".to_string();
    hand_tuned.name = "My Rig Night".to_string();
    hand_tuned.accent_hex = "#ff66aa".to_string();
    hand_tuned.frame_tint_hex = Some("#1a1026".to_string());
    hand_tuned.taskbar_tint_hex = Some("#120b1c".to_string());
    hand_tuned.surface_bg = (0x0d, 0x09, 0x15);
    hand_tuned.card_bg = (0x17, 0x11, 0x24);
    hand_tuned.text_fg = (0xf6, 0xf2, 0xff);
    hand_tuned.muted_fg = (0xa8, 0x99, 0xc4);
    hand_tuned.wallpaper_mode = "color".to_string();
    hand_tuned.wallpaper_scene = None;
    hand_tuned.wallpaper_color = Some("#0d0915".to_string());
    apply_custom_theme_to_config_dir(&hand_tuned, &thanksos_root).unwrap();

    // User captures current setup (even if name has naughty chars, capture sanitizes cleanly)
    let captured = CustomTheme::capture_current_from(&thanksos_root, "Saved <Night> Setup", "Alex");
    assert!(validate_custom_theme(&captured).is_ok());
    assert_eq!(captured.id, "saved-night-setup");
    assert!(captured.dark_mode);
    assert_eq!(captured.accent_hex, "#ff66aa");
    assert_eq!(captured.frame_tint_hex.as_deref(), Some("#1a1026"));
    assert_eq!(captured.taskbar_tint_hex.as_deref(), Some("#120b1c"));
    assert_eq!(captured.surface_bg, (0x0d, 0x09, 0x15));
    assert_eq!(captured.card_bg, (0x17, 0x11, 0x24));
    assert_eq!(captured.text_fg, (0xf6, 0xf2, 0xff));
    assert_eq!(captured.muted_fg, (0xa8, 0x99, 0xc4));
    assert!(captured.rounded_corners);
    assert!(!captured.accent_on_bars);
    assert_eq!(captured.wallpaper_mode, "color");
    assert!(captured.wallpaper_scene.is_none());
    assert_eq!(captured.wallpaper_color.as_deref(), Some("#0d0915"));

    // Save captured preset into <xdg_root>/thanksos/themes/
    save_user_theme_to(&captured, &xdg_root).unwrap();

    // User experiments by switching to a totally different built-in theme (classic-sharp)
    apply_theme_to_config_dir(find_theme("classic-sharp").unwrap(), &thanksos_root).unwrap();
    assert_eq!(
        active_theme_id_from_dir(&thanksos_root).as_deref(),
        Some("classic-sharp")
    );

    // User restores their saved setup from user themes
    let loaded = load_user_themes_from(&xdg_root);
    let restored = loaded
        .iter()
        .find(|t| t.id == "saved-night-setup")
        .expect("captured theme persisted");
    apply_custom_theme_to_config_dir(restored, &thanksos_root).unwrap();

    // Verify all 4 live config files faithfully match original setup
    let th = config::read(&thanksos_root.join("shell").join("theme.json"));
    assert_eq!(th.get("apps"), Some(&json!("dark")));
    assert_eq!(th.get("accent"), Some(&json!("#ff66aa")));
    assert_eq!(th.get("ui_style"), Some(&json!("modern")));
    assert_eq!(th.get("taskbar_bg"), Some(&json!("#120b1c")));
    assert_eq!(config::get_in(&th, "modern_colors.canvas"), Some(&json!("#0d0915")));
    assert_eq!(config::get_in(&th, "modern_colors.card"), Some(&json!("#171124")));
    assert_eq!(config::get_in(&th, "modern_colors.text"), Some(&json!("#f6f2ff")));
    assert_eq!(config::get_in(&th, "modern_colors.muted"), Some(&json!("#a899c4")));

    let fr = config::read(&thanksos_root.join("frames").join("config.json"));
    assert_eq!(fr.get("corner_radius"), Some(&json!(12)));
    assert_eq!(fr.get("title_active"), Some(&json!("#1a1026")));
    assert_eq!(fr.get("title_follow_accent"), Some(&json!(false)));

    let tb = config::read(&thanksos_root.join("taskbar").join("config.json"));
    assert_eq!(tb.get("style"), Some(&json!("modern")));
    assert_eq!(tb.get("accent"), Some(&json!(false)));
    assert_eq!(config::get_in(&tb, "colors.background"), Some(&json!("#120b1c")));
    assert_eq!(config::get_in(&tb, "colors.text"), Some(&json!("#f6f2ff")));

    let dk = config::read(&thanksos_root.join("desktop").join("config.json"));
    assert_eq!(config::get_in(&dk, "wallpaper.mode"), Some(&json!("color")));
    assert_eq!(config::get_in(&dk, "wallpaper.color"), Some(&json!("#0d0915")));
    assert_eq!(config::get_in(&dk, "wallpaper.live"), Some(&json!("off")));

    let _ = fs::remove_dir_all(&xdg_root);
}

#[test]
fn capture_current_from_covers_static_solid_nested_root_and_symlinks() {
    let xdg_root = temp_config_root("capture-extra");
    let thanksos_root = xdg_root.join("thanksos");

    // 1. Light solid-color theme (Warm Cream) captured via either thanksos_root or xdg_root
    let warm = find_theme("warm-cream").unwrap();
    apply_theme_to_config_dir(warm, &thanksos_root).unwrap();
    let cap_warm = CustomTheme::capture_current_from(&xdg_root, "My Warm Cream", "Designer");
    assert!(validate_custom_theme(&cap_warm).unwrap().passes_aa);
    assert!(!cap_warm.dark_mode);
    assert_eq!(cap_warm.wallpaper_mode, "color");
    assert_eq!(cap_warm.wallpaper_color.as_deref(), Some("#4a372d"));
    assert_eq!(cap_warm.frame_tint_hex.as_deref(), Some("#f0e7d8"));
    assert_eq!(cap_warm.taskbar_tint_hex.as_deref(), Some("#efe4d2"));

    // 2. Static wallpaper sharp theme (Classic Sharp)
    let classic = find_theme("classic-sharp").unwrap();
    apply_theme_to_config_dir(classic, &thanksos_root).unwrap();
    let cap_classic = CustomTheme::capture_current_from(&thanksos_root, "Classic Copy", "Alex");
    assert!(validate_custom_theme(&cap_classic).unwrap().passes_aa);
    assert!(cap_classic.dark_mode);
    assert!(!cap_classic.rounded_corners);
    assert_eq!(cap_classic.wallpaper_mode, "static");
    assert!(cap_classic
        .wallpaper_scene
        .as_deref()
        .is_some_and(|s| s.starts_with("thanksos-midnight-silk-4k.")));

    // 3. Auto-fix leaves already-compliant ink untouched
    let mut already_ok = cap_warm.clone();
    let orig_text = already_ok.text_fg;
    let orig_muted = already_ok.muted_fg;
    auto_fix_ink(&mut already_ok);
    assert_eq!(already_ok.text_fg, orig_text);
    assert_eq!(already_ok.muted_fg, orig_muted);

    // 4. Symlink rejection in user themes dir
    let themes_dir = user_themes_dir(&xdg_root);
    fs::create_dir_all(&themes_dir).unwrap();
    let target = xdg_root.join("outside.txt");
    fs::write(&target, "keep").unwrap();
    let link_path = themes_dir.join("symlink-evil.thanksos-theme.json");
    std::os::unix::fs::symlink(&target, &link_path).unwrap();

    let mut sym_theme = cap_warm.clone();
    sym_theme.id = "symlink-evil".to_string();
    assert!(save_user_theme_to(&sym_theme, &xdg_root).is_err());
    assert!(delete_user_theme_from("symlink-evil", &xdg_root).is_err());
    assert!(export_theme_file(&sym_theme, &link_path).is_err());
    assert!(load_user_themes_from(&xdg_root).is_empty());
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

    let _ = fs::remove_dir_all(&xdg_root);
}

#[test]
fn ukrainian_slug_transliteration_and_unique_deduplication() {
    assert_eq!(slugify_theme_id("Нічний Київ"), "nichnyi-kyiv");
    assert_eq!(slugify_theme_id("Теплий Львів"), "teplyi-lviv");
    assert_ne!(
        slugify_theme_id("Нічний Київ"),
        slugify_theme_id("Теплий Львів")
    );
    assert_eq!(slugify_theme_id("Єдність Їжака Юрія Ярослава"), "yednist-yizhaka-yuriia-yaroslava");
    assert_eq!(slugify_theme_id("Солов'їна Ґрафіка"), "solovina-grafika");

    // Deduplicating user themes appends -2, -3, ... without overwriting existing themes
    let existing = ["nichnyi-kyiv", "nichnyi-kyiv-2", "teplyi-lviv"];
    assert_eq!(
        unique_custom_theme_id("Нічний Київ", &existing, None),
        "nichnyi-kyiv-3"
    );
    assert_eq!(
        unique_custom_theme_id("Теплий Львів", &existing, None),
        "teplyi-lviv-2"
    );
    // Editing an existing custom theme in place preserves its exact id
    assert_eq!(
        unique_custom_theme_id("Нічний Київ", &existing, Some("nichnyi-kyiv")),
        "nichnyi-kyiv"
    );
    // Built-in collision still gets -custom, and a second one gets -custom-2
    assert_eq!(
        unique_custom_theme_id("THANKSOS Obsidian", &[], None),
        "thanksos-obsidian-custom"
    );
    assert_eq!(
        unique_custom_theme_id("THANKSOS Obsidian", &["thanksos-obsidian-custom"], None),
        "thanksos-obsidian-custom-2"
    );
    // Non-transliterable symbol-only names also deduplicate cleanly
    assert_eq!(
        unique_custom_theme_id("!!!", &["custom-theme"], None),
        "custom-theme-2"
    );
}

#[test]
fn fresh_install_seed_defaults_to_obsidian_and_preserves_existing_user_configs() {
    let obs = find_theme("thanksos-obsidian").expect("thanksos-obsidian");
    assert_eq!(obs.modern_palette_id(), ModernPaletteId::OledObsidian);

    // 1. Fresh empty XDG_CONFIG_HOME/thanksos seeds all 3 files with THANKSOS Obsidian + Glass + Crimson Chevron 4K.
    let fresh_root = temp_config_root("fresh-seed");
    assert!(seed_fresh_install_defaults_in(&fresh_root).unwrap());
    assert!(!seed_fresh_install_defaults_in(&fresh_root).unwrap(), "second call must be a no-op");

    let th_path = fresh_root.join("shell/theme.json");
    let th = config::read(&th_path);
    assert_eq!(th.get("active_preset"), Some(&json!("thanksos-obsidian")));
    assert_eq!(th.get("apps"), Some(&json!("dark")));
    assert_eq!(th.get("shell"), Some(&json!("dark")));
    assert_eq!(th.get("ui_style"), Some(&json!("classic")));
    assert_eq!(th.get("modern_palette"), Some(&json!("oled_obsidian")));
    assert_eq!(th.get("accent"), Some(&json!(theme::DEFAULT_ACCENT)));
    assert_eq!(th.get("glass_enabled"), Some(&json!(false)));
    assert_eq!(th.get("glass_strength"), Some(&json!("balanced")));
    assert_eq!(th.get("glass_live_wallpaper"), Some(&json!("static_snapshot")));
    assert_eq!(th.get("window_shadows"), Some(&json!(false)));
    let g_cfg = crate::glass::read_config_from(&th_path);
    assert!(!g_cfg.glass_enabled);
    assert_eq!(g_cfg.glass_strength, crate::glass::GlassStrength::Balanced);
    assert_eq!(g_cfg.glass_live_wallpaper, crate::glass::GlassLiveMode::StaticSnapshot);
    assert!(!theme::window_shadows_from(&th_path));

    let dk = config::read(&fresh_root.join("desktop/config.json"));
    assert_eq!(config::get_in(&dk, "wallpaper.mode"), Some(&json!("color")));
    assert_eq!(
        config::get_in(&dk, "wallpaper.color"),
        Some(&json!(theme::DEFAULT_ACCENT))
    );
    assert_eq!(config::get_in(&dk, "wallpaper.live"), Some(&json!("off")));
    assert_eq!(config::get_in(&dk, "wallpaper_hue_shift"), Some(&json!("off")));

    let tb = config::read(&fresh_root.join("taskbar/config.json"));
    assert_eq!(tb.get("style"), Some(&json!("classic")));
    assert_eq!(tb.get("alignment"), Some(&json!("center")));
    assert_eq!(tb.get("size"), Some(&json!("normal")));
    assert_eq!(config::get_in(&tb, "tasks.indicator"), Some(&json!("classic")));
    assert_eq!(config::get_in(&tb, "colors.background"), Some(&json!("#000000")));
    assert_eq!(config::get_in(&tb, "colors.text"), Some(&json!("#f0f4fa")));

    // 2. Upgrade safety: pre-existing legacy configs (without glass_enabled) stay byte-for-byte intact!
    let legacy_root = temp_config_root("legacy-upgrade");
    let legacy_theme = legacy_root.join("shell/theme.json");
    let legacy_desktop = legacy_root.join("desktop/config.json");
    let legacy_taskbar = legacy_root.join("taskbar/config.json");
    let legacy_startmenu = legacy_root.join("startmenu/config.json");
    let legacy_fonts = legacy_root.join("shell/fonts.json");
    for p in [&legacy_theme, &legacy_desktop, &legacy_taskbar, &legacy_startmenu, &legacy_fonts] {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
    }
    let raw_theme = r##"{"apps":"dark","shell":"dark","ui_style":"classic","accent":"#e81123"}"##;
    let raw_desktop = r#"{"wallpaper":{"mode":"live","live":"aurora-silk"}}"#;
    let raw_taskbar = r#"{"style":"classic","alignment":"left","size":"small"}"#;
    let raw_startmenu = r#"{"layout":"classic"}"#;
    let raw_fonts = r#"{"smoothing":"off"}"#;
    fs::write(&legacy_theme, raw_theme).unwrap();
    fs::write(&legacy_desktop, raw_desktop).unwrap();
    fs::write(&legacy_taskbar, raw_taskbar).unwrap();
    fs::write(&legacy_startmenu, raw_startmenu).unwrap();
    fs::write(&legacy_fonts, raw_fonts).unwrap();

    assert!(!seed_fresh_install_defaults_in(&legacy_root).unwrap());
    assert_eq!(fs::read_to_string(&legacy_theme).unwrap(), raw_theme);
    assert_eq!(fs::read_to_string(&legacy_desktop).unwrap(), raw_desktop);
    assert_eq!(fs::read_to_string(&legacy_taskbar).unwrap(), raw_taskbar);
    assert_eq!(fs::read_to_string(&legacy_startmenu).unwrap(), raw_startmenu);
    assert_eq!(fs::read_to_string(&legacy_fonts).unwrap(), raw_fonts);
    assert!(!crate::glass::read_config_from(&legacy_theme).glass_enabled);
    assert!(!theme::window_shadows_from(&legacy_theme));

    let _ = fs::remove_dir_all(&fresh_root);
    let _ = fs::remove_dir_all(&legacy_root);
}
