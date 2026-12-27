// Tests moved from src/theme_pal.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_cfg_dir(label: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-explorer-theme-pal-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn warm_cream_and_pastel_presets_propagate_with_wcag_aa_contrast() {
    let dir = temp_cfg_dir("warm-pastel");
    let theme_json = dir.join("shell").join("theme.json");

    for id in ["warm-cream", "latte-linen", "sakura-pastel", "sky-pastel"] {
        let preset = find_theme(id).expect("preset exists");
        apply_theme_to_config_dir(preset, &dir).expect("apply preset");
        let pal = ExplorerPalette::from_theme_file(&theme_json);

        assert!(pal.light, "{id} must be light mode");
        assert!(pal.modern, "{id} must be modern style");
        assert_eq!(pal.bg, preset.card_bg, "{id} file pane bg");
        assert_eq!(pal.pc_bg, preset.card_bg, "{id} This PC bg");
        assert_eq!(pal.status, preset.surface_bg, "{id} status bar");
        assert_eq!(pal.text, preset.text_fg, "{id} primary ink");
        assert_eq!(pal.dim, preset.muted_fg, "{id} muted ink");
        assert_ne!(pal.nav, (0xea, 0xf0, 0xf8), "{id} sidebar must not stay cool blue");
        assert_ne!(pal.chrome, (0xf6, 0xf9, 0xfd), "{id} toolbar must not stay cool blue");

        for (slot, surf) in [
            ("bg", pal.bg),
            ("nav", pal.nav),
            ("chrome", pal.chrome),
            ("status", pal.status),
            ("hover", pal.hover),
            ("selfocus", pal.selfocus),
        ] {
            assert!(
                theme::contrast_ratio_rgb(pal.text, surf) >= 4.5,
                "{id} text on {slot} failed WCAG AA"
            );
        }
        for (slot, surf) in [("bg", pal.bg), ("nav", pal.nav), ("status", pal.status)] {
            assert!(
                theme::contrast_ratio_rgb(pal.dim, surf) >= 4.5,
                "{id} dim on {slot} failed WCAG AA"
            );
        }
        assert!(
            theme::contrast_ratio_rgb(pal.accent, pal.bg) >= 3.5,
            "{id} accent failed WCAG UI contrast on bg"
        );
        assert!(
            theme::contrast_ratio_rgb(pal.accent, pal.status) >= 3.5,
            "{id} accent failed WCAG UI contrast on status"
        );
    }

    // Warm Cream exact warm-paper tokens spot check
    let wc = find_theme("warm-cream").unwrap();
    apply_theme_to_config_dir(wc, &dir).unwrap();
    let wpal = ExplorerPalette::from_theme_file(&theme_json);
    assert_eq!(wpal.status, (0xfa, 0xf5, 0xeb));
    assert_eq!(wpal.bg, (0xff, 0xfd, 0xf8));
    assert_eq!(wpal.text, (0x2c, 0x24, 0x1e));
    assert_eq!(wpal.accent, (0xc8, 0x5a, 0x32));
    // Warm paper surfaces have higher red than blue (never cool Titanium blue)
    assert!(wpal.nav.0 > wpal.nav.2);
    assert!(wpal.chrome.0 > wpal.chrome.2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn thanksos_obsidian_and_default_modes_stay_faithful_and_ignore_mismatched_overrides() {
    let dir = temp_cfg_dir("obsidian-mismatch");
    let theme_json = dir.join("shell").join("theme.json");

    // 1. THANKSOS Obsidian keeps canonical deep navy-slate Titanium Neon surfaces
    let obs = find_theme("thanksos-obsidian").expect("thanksos-obsidian");
    apply_theme_to_config_dir(obs, &dir).unwrap();
    let opal = ExplorerPalette::from_theme_file(&theme_json);
    let default_modern_dark = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
    assert!(!opal.light);
    assert!(opal.modern);
    assert_eq!(opal.bg, default_modern_dark.bg);
    assert_eq!(opal.nav, default_modern_dark.nav);
    assert_eq!(opal.chrome, default_modern_dark.chrome);
    assert_eq!(opal.status, default_modern_dark.status);
    assert_eq!(opal.text, default_modern_dark.text);

    // 2. Warm Cream modern_colors must NOT bleed if apps is switched to Dark
    let wc = find_theme("warm-cream").unwrap();
    apply_theme_to_config_dir(wc, &dir).unwrap();
    let mut patch = Map::new();
    patch.insert("apps".into(), Value::String("dark".into()));
    config::merge_write(&theme_json, &patch, &[], true).unwrap();
    let dark_after_warm = ExplorerPalette::from_theme_file(&theme_json);
    assert!(!dark_after_warm.light);
    assert_eq!(dark_after_warm.bg, (0x10, 0x18, 0x26));
    assert_eq!(dark_after_warm.text, (0xee, 0xf4, 0xff));

    // 3. Dark modern_colors must NOT bleed if apps is switched to Light
    apply_theme_to_config_dir(obs, &dir).unwrap();
    let mut patch2 = Map::new();
    patch2.insert("apps".into(), Value::String("light".into()));
    config::merge_write(&theme_json, &patch2, &[], true).unwrap();
    let light_after_dark = ExplorerPalette::from_theme_file(&theme_json);
    let default_modern_light = ExplorerPalette::for_style(true, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
    assert!(light_after_dark.light);
    assert_eq!(light_after_dark.bg, default_modern_light.bg);
    assert_eq!(light_after_dark.status, default_modern_light.status);
    assert_eq!(light_after_dark.text, default_modern_light.text);

    let _ = fs::remove_dir_all(&dir);
}
