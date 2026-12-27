// Tests moved from src/props_dialog.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn tilde_home_only_shortens_paths_inside_home() {
    let home = std::env::var("HOME").unwrap_or_default();
    if home.len() > 1 {
        let p = format!("{}/.config/systemd/user/a.service.d/90.conf", home.trim_end_matches('/'));
        assert_eq!(tilde_home(&p), "~/.config/systemd/user/a.service.d/90.conf");
        // A sibling folder that merely shares the prefix is left alone.
        let sib = format!("{}x/file", home.trim_end_matches('/'));
        assert_eq!(tilde_home(&sib), sib);
    }
    assert_eq!(
        tilde_home("/etc/systemd/system/a.service.d/90.conf"),
        "/etc/systemd/system/a.service.d/90.conf"
    );
}

#[test]
fn ctrl_shift_tab_cycles_backwards_even_as_iso_left_tab() {
    assert_eq!(ctrl_tab_target(0, XK_TAB, true, false), Some(1));
    assert_eq!(ctrl_tab_target(3, XK_TAB, true, false), Some(0));
    // Shift+Tab arrives as ISO_Left_Tab on most keymaps.
    assert_eq!(ctrl_tab_target(0, XK_ISO_LEFT_TAB, true, true), Some(3));
    assert_eq!(ctrl_tab_target(2, XK_ISO_LEFT_TAB, true, true), Some(1));
    assert_eq!(ctrl_tab_target(0, XK_TAB, true, true), Some(3));
    assert_eq!(ctrl_tab_target(0, XK_TAB, false, false), None);
    assert_eq!(ctrl_tab_target(0, XK_ISO_LEFT_TAB, false, true), None);
    assert_eq!(ctrl_tab_target(0, XK_RETURN, true, false), None);
}
