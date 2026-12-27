// Tests moved from src/layout_switch.rs (module `query_tests`). Compiled only in test builds.
#[test]
fn setxkbmap_query_gives_layouts_and_options() {
    let (l, o) = crate::settings::parse_xkb_query(
        "rules:      evdev\nmodel:      pc105\nlayout:     us,ua\noptions:    compose:menu,grp:alt_shift_toggle\n",
    );
    assert_eq!(l, ["us", "ua"]);
    assert_eq!(o, ["compose:menu", "grp:alt_shift_toggle"]);
    let (l, o) = crate::settings::parse_xkb_query("");
    assert_eq!(l, ["us"]);
    assert!(o.is_empty());
}
