// Tests moved from src/glx_present.rs (module `tests`). Compiled only in test builds.
use super::*;

/// `visual` doubles as the name of a configuration.
fn config(visual: u32, depth: u8, double: bool) -> Config {
    Config {
        handle: null_mut(), visual, depth, double, window: true, pixmap: true, rgb: true, rgba: depth == 32,
        inverted: true, samples: 0, ballast: 0, slow: false,
    }
}

#[test]
fn extensions_are_matched_as_whole_words() {
    let list = "GLX_EXT_swap_control_tear GLX_EXT_texture_from_pixmap ";
    assert!(listed(list, "GLX_EXT_texture_from_pixmap"));
    assert!(!listed(list, "GLX_EXT_swap_control"));
    assert!(!listed("", "GLX_EXT_swap_control"));
}

#[test]
fn the_target_window_is_double_buffered_and_looks_like_the_root() {
    let all = [
        config(1, 24, false),
        Config { samples: 4, ..config(0x21, 24, true) },
        Config { ballast: 32, ..config(0x21, 24, true) },
        config(0x22, 24, true),
        config(3, 32, true),
        Config { window: false, ..config(0x21, 24, true) },
    ];
    assert_eq!(Config::for_window(&all, 24, 0x21), Some(all[2]), "the root's visual beats saved memory");
    assert_eq!(Config::for_window(&all, 24, 0x99), Some(all[3]));
    assert_eq!(Config::for_window(&all[..1], 24, 1), None, "single-buffered only");
    assert_eq!(Config::for_window(&all, 30, 0x21), None);
}

#[test]
fn the_client_pixmap_gets_a_bindable_configuration_of_its_own_depth() {
    let all = [
        Config { rgb: false, ..config(1, 24, false) },
        Config { ballast: 24, ..config(2, 24, false) },
        config(3, 24, true),
        config(4, 32, false),
        Config { pixmap: false, ..config(5, 24, false) },
    ];
    assert_eq!(Config::for_pixmap(&all, 24), Some(all[1]));
    assert_eq!(Config::for_pixmap(&all, 32), Some(all[3]));
    assert_eq!(Config::for_pixmap(&all, 30), None, "the caller copies instead");
    assert_eq!(all[1].texture_format(), GLX_TEXTURE_FORMAT_RGB_EXT);
    assert_eq!(all[3].texture_format(), GLX_TEXTURE_FORMAT_RGBA_EXT);
    assert_eq!(Config { rgb: false, rgba: true, ..all[2] }.texture_format(), GLX_TEXTURE_FORMAT_RGBA_EXT);
}
