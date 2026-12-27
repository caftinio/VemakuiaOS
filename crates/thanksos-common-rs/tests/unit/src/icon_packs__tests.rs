// Tests moved from src/icon_packs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_valid_theme_name() {
    assert!(valid_theme_name("Papirus"));
    assert!(valid_theme_name("Numix-Light"));
    assert!(!valid_theme_name(""));
    assert!(!valid_theme_name(".."));
    assert!(!valid_theme_name("a/b"));
}

#[test]
fn test_presets_have_real_links() {
    assert_eq!(PRESETS.len(), 2);
    for (id, name, url) in PRESETS {
        assert!(!id.is_empty() && !name.is_empty());
        assert!(url.starts_with("https://github.com/"));
        assert!(url.ends_with(".tar.gz"));
    }
}
