// Tests moved from src/config.rs (module `default_pins_tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

#[test]
fn test_fresh_install_pins_empty_by_default() {
    let pins = default_pinned();
    assert!(pins.is_empty(), "expected no default pinned apps");
}

#[test]
fn test_saved_pins_are_never_replaced_by_the_defaults() {
    let cfg = |v: Value| TaskbarConfig::from_raw(v.as_object().unwrap());
    // Fresh install: no key at all -> defaults, Settings included.
    assert_eq!(cfg(json!({})).pinned, default_pinned());
    // A user's own list (nested or flat key) is kept as is, without Settings added.
    assert_eq!(cfg(json!({"tasks": {"pinned": ["thanksos-explorer", "my-editor"]}})).pinned, ["thanksos-explorer", "my-editor"]);
    assert_eq!(cfg(json!({"pinned": ["my-editor"]})).pinned, ["my-editor"]);
    // Someone who unpinned everything stays empty.
    assert!(cfg(json!({"tasks": {"pinned": []}})).pinned.is_empty());
}

#[test]
fn test_small_laptop_display_defaults_to_normal_40px() {
    let empty = Map::new();
    let laptop = TaskbarConfig::from_raw_for_display(&empty, 768, 1.0);
    assert_eq!(laptop.size, BarSize::Normal);
    assert_eq!(laptop.height_logical, 40);

    let large_explicit = json!({"size": "large"});
    let overridden = TaskbarConfig::from_raw_for_display(large_explicit.as_object().unwrap(), 768, 1.0);
    assert_eq!(overridden.size, BarSize::Large);
    assert_eq!(overridden.height_logical, 52);
}

#[test]
fn test_fresh_install_taskbar_seed_uses_classic_center_large_classic_indicator_and_obsidian_colors() {
    let raw = fresh_install_config_map();
    let cfg = TaskbarConfig::from_raw(&raw);
    assert_eq!(cfg.style, BarStyle::Classic);
    assert_eq!(cfg.alignment, BarAlign::Center);
    assert_eq!(cfg.size, BarSize::Normal);
    assert!(!cfg.indicator_modern, "tasks.indicator must be classic");
    assert_eq!(cfg.colors.background, Some((0x00, 0x00, 0x00)));
    assert_eq!(cfg.colors.text, Some((0xf0, 0xf4, 0xfa)));
}
