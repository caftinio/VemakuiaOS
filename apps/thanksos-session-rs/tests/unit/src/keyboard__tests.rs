// Tests moved from src/keyboard.rs (module `tests`). Compiled only in test builds.
    use super::*;

    fn cfg(layouts: &[&str], switch: &str, options: Option<&[&str]>) -> KeyboardConfig {
        KeyboardConfig {
            layouts: layouts.iter().map(|s| s.to_string()).collect(),
            variants: Vec::new(),
            switch: switch.into(),
            options: options.map(|o| o.iter().map(|s| s.to_string()).collect()),
            model: String::new(),
        }
    }

    fn live(layouts: &str, options: &str) -> LiveNames {
        LiveNames::parse(format!("evdev\0pc105\0{layouts}\0\0{options}\0").as_bytes())
    }

    // ---------------------------------------------------------------- file

    #[test]
    fn the_file_round_trips_and_fills_defaults() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-kbd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("keyboard.json");
        assert_eq!(load(&path).unwrap(), None, "no file yet");
        let c = KeyboardConfig {
            layouts: vec!["us".into(), "ua".into()],
            variants: vec![String::new(), String::new()],
            switch: CTRL_SHIFT_RELEASE.into(),
            options: Some(vec!["compose:menu".into()]),
            model: String::new(),
        };
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), Some(c));
        fs::write(&path, r#"{"layouts": ["us", "ua"]}"#).unwrap();
        let d = load(&path).unwrap().unwrap();
        assert_eq!(d.switch, CTRL_SHIFT_RELEASE, "a missing switch means Ctrl+Shift on release");
        assert_eq!(d.variants, ["", ""]);
        assert_eq!(d.options, None);
        fs::write(&path, "{broken").unwrap();
        assert!(load(&path).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sanitizing_drops_what_setxkbmap_cannot_take() {
        let mut c = cfg(&["us", "-display", "ua", "de", "pl", "fr"], "grp:bad;rm", Some(&["compose:menu", "grp:caps_toggle", "compose:menu", "x y"]));
        c.variants = vec!["".into(), "".into(), "phonetic".into()];
        let s = c.sanitized();
        assert_eq!(s.layouts, ["us", "ua", "de", "pl"], "at most four, no flags");
        assert_eq!(s.variants, ["", "phonetic", "", ""]);
        assert_eq!(s.options, Some(vec!["compose:menu".into()]), "no grp:, no doubles, no junk");
        assert_eq!(s.switch, "", "an unknown switch is none");
        assert_eq!(SwitchMode::parse("ctrl_shift_release"), SwitchMode::Release(Pair::CtrlShift));
        assert_eq!(SwitchMode::parse("alt_shift_release"), SwitchMode::Release(Pair::AltShift));
        assert_eq!(SwitchMode::parse("grp:win_space_toggle"), SwitchMode::Xkb("grp:win_space_toggle".into()));
        assert_eq!(SwitchMode::parse(""), SwitchMode::None);
        assert_eq!(SwitchMode::parse("none"), SwitchMode::None);
        assert_eq!(SwitchMode::parse("grp:-x"), SwitchMode::None);
        assert_eq!(SwitchMode::parse("grp:"), SwitchMode::None);
    }

    // ---------------------------------------------------------------- old desktop

    const XML_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<channel name="keyboard-layout" version="1.0">
  <property name="Default" type="empty">"#;
    const XML_TAIL: &str = "\n  </property>\n</channel>\n";

    fn xml(body: &str) -> String {
        format!("{XML_HEAD}{body}{XML_TAIL}")
    }

    #[test]
    fn old_layout_files_are_migrated() {
        let full = xml(r#"
    <property name="XkbDisable" type="bool" value="false"/>
    <property name="XkbModel" type="string" value="pc105"/>
    <property name="XkbLayout" type="string" value="us,ua"/>
    <property name="XkbVariant" type="string" value=",phonetic"/>
    <property name="XkbOptions" type="empty">
      <property name="Group" type="string" value="grp:ctrl_shift_toggle"/>
      <property name="Compose" type="string" value="compose:menu"/>
    </property>"#);
        let c = parse_legacy_layouts(&full).unwrap().unwrap();
        assert_eq!(c.layouts, ["us", "ua"]);
        assert_eq!(c.variants, ["", "phonetic"]);
        assert_eq!(c.switch, CTRL_SHIFT_RELEASE, "grp:ctrl_shift_toggle becomes the release switch");
        assert_eq!(c.options, Some(vec!["compose:menu".into()]));
        assert_eq!(c.model, "pc105");

        let alt = xml(r#"
    <property name="XkbLayout" type="string" value="us,de"/>
    <property name="XkbOptions" type="empty">
      <property name="Group" type="string" value="grp:alt_shift_toggle"/>
    </property>"#);
        let c = parse_legacy_layouts(&alt).unwrap().unwrap();
        assert_eq!((c.switch.as_str(), c.options.clone()), (ALT_SHIFT_RELEASE, None), "no options: the live ones stay");
        assert_eq!(c.variants, ["", ""]);

        let other = xml(r#"
    <property name="XkbLayout" type="string" value="us,pl"/>
    <property name="XkbOptions" type="empty">
      <property name="Group" type="string" value="grp:win_space_toggle,grp_led:scroll"/>
    </property>"#);
        let c = parse_legacy_layouts(&other).unwrap().unwrap();
        assert_eq!(c.switch, "grp:win_space_toggle", "other grp: options stay as they are");
        assert_eq!(c.options, Some(vec!["grp_led:scroll".into()]));

        let no_group = xml(r#"<property name="XkbLayout" type="string" value="us,ua"/>"#);
        assert_eq!(parse_legacy_layouts(&no_group).unwrap().unwrap().switch, CTRL_SHIFT_RELEASE);

        let disabled = xml(r#"
    <property name="XkbDisable" type="bool" value="true"/>
    <property name="XkbLayout" type="string" value="us,ua"/>"#);
        assert_eq!(parse_legacy_layouts(&disabled).unwrap(), None, "the system keeps the keyboard");
        assert_eq!(parse_legacy_layouts(&xml("")).unwrap(), None, "no layouts");
        assert!(parse_legacy_layouts("<nothing/>").is_err());
    }

    #[test]
    fn migration_runs_once_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-kbdmig-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (x, target) = (dir.join("keyboard-layout.xml"), dir.join("session/keyboard.json"));
        assert_eq!(migrate(&x, &target).unwrap(), None, "no old file");
        fs::write(&x, xml(r#"<property name="XkbLayout" type="string" value="us,ua"/>"#)).unwrap();
        let c = migrate(&x, &target).unwrap().unwrap();
        assert_eq!(load(&target).unwrap(), Some(c));
        fs::write(&target, r#"{"layouts": ["us"], "switch": ""}"#).unwrap();
        assert_eq!(migrate(&x, &target).unwrap(), None, "an existing file wins");
        assert_eq!(load(&target).unwrap().unwrap().layouts, ["us"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    // ---------------------------------------------------------------- setxkbmap

    #[test]
    fn setxkbmap_arguments() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(setxkbmap_args(&cfg(&[], CTRL_SHIFT_RELEASE, None), &live("us,ua", "")), None, "no layouts: XKB untouched");

        let mut c = cfg(&["us", "ua"], CTRL_SHIFT_RELEASE, Some(&["compose:menu"]));
        assert_eq!(
            setxkbmap_args(&c, &live("us", "grp:alt_shift_toggle,caps:menu")).unwrap(),
            s(&["-layout", "us,ua", "-variant", ",", "-option", "", "-option", "compose:menu"]),
            "release mode sets no grp: option, the file's options replace the live ones"
        );
        c.switch = "grp:win_space_toggle".into();
        c.model = "pc105".into();
        assert_eq!(
            setxkbmap_args(&c, &LiveNames::default()).unwrap(),
            s(&["-model", "pc105", "-layout", "us,ua", "-variant", ",", "-option", "", "-option", "compose:menu,grp:win_space_toggle"])
        );
        let keep = cfg(&["us", "ua"], ALT_SHIFT_RELEASE, None);
        assert_eq!(
            setxkbmap_args(&keep, &live("us,ua", "caps:menu,grp:ctrl_shift_toggle,compose:menu")).unwrap(),
            s(&["-layout", "us,ua", "-variant", ",", "-option", "", "-option", "caps:menu,compose:menu"]),
            "no options in the file: the live ones stay, without grp:"
        );
        let bare = cfg(&["us"], "", Some(&[]));
        assert_eq!(
            setxkbmap_args(&bare, &live("us", "caps:menu")).unwrap(),
            s(&["-layout", "us", "-variant", "", "-option", ""]),
            "an empty list clears every option"
        );
    }

    #[test]
    fn live_names_are_read_from_the_root_property() {
        let l = live("us,ua", "grp:alt_shift_toggle,compose:menu");
        assert_eq!(l.model, "pc105");
        assert_eq!(l.layouts, ["us", "ua"]);
        assert_eq!(l.options, ["grp:alt_shift_toggle", "compose:menu"]);
        assert!(l.has_grp());
        assert_eq!(LiveNames::parse(b""), LiveNames::default());
        assert!(!live("us", "").has_grp());
    }

    #[test]
    fn the_switcher_runs_only_when_nothing_else_switches() {
        let two = live("us,ua", "compose:menu");
        assert_eq!(switcher_pair(&cfg(&["us", "ua"], CTRL_SHIFT_RELEASE, None), &two), Some(Pair::CtrlShift));
        assert_eq!(switcher_pair(&cfg(&["us", "ua"], ALT_SHIFT_RELEASE, None), &two), Some(Pair::AltShift));
        assert_eq!(switcher_pair(&cfg(&["us"], CTRL_SHIFT_RELEASE, None), &two), None, "one layout in the file");
        assert_eq!(switcher_pair(&cfg(&[], CTRL_SHIFT_RELEASE, None), &two), Some(Pair::CtrlShift), "two live layouts");
        assert_eq!(switcher_pair(&cfg(&[], CTRL_SHIFT_RELEASE, None), &live("us", "")), None);
        assert_eq!(switcher_pair(&cfg(&["us", "ua"], "grp:caps_toggle", None), &two), None, "XKB switches");
        assert_eq!(switcher_pair(&cfg(&["us", "ua"], "", None), &two), None, "no switch key");
        let grp = live("us,ua", "grp:ctrl_shift_toggle");
        assert_eq!(switcher_pair(&cfg(&["us", "ua"], CTRL_SHIFT_RELEASE, None), &grp), None, "never twice");
        assert_eq!(switcher_pair(&KeyboardConfig::default(), &two), Some(Pair::CtrlShift), "no file at all");
    }

    // ---------------------------------------------------------------- switcher

    const CTRL_L: u32 = 37;
    const CTRL_R: u32 = 105;
    const SHIFT_L: u32 = 50;
    const SHIFT_R: u32 = 62;
    const ALT_L: u32 = 64;
    const ESC: u32 = 9;
    const KEY_T: u32 = 28;

    fn ctrl_shift() -> ReleaseSwitch {
        ReleaseSwitch::new(Pair::CtrlShift)
    }

    #[test]
    fn ctrl_shift_switches_once_on_release() {
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        assert!(!m.armed(), "one key is not the pair");
        m.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(m.armed());
        assert!(m.release(SHIFT_L), "the first release switches");
        assert!(!m.armed());
        assert!(!m.release(CTRL_L), "the second release does not switch again");
        assert!(!m.armed() && !m.dirty());

        // Either order, either side.
        m.press(SHIFT_R, KeyKind::Shift, 0);
        m.press(CTRL_R, KeyKind::Ctrl, 0);
        assert!(m.release(CTRL_R));
        assert!(!m.release(SHIFT_R));
    }

    #[test]
    fn shortcuts_with_ctrl_shift_never_switch() {
        for other in [ESC, KEY_T, 54, 55] {
            let mut m = ctrl_shift();
            m.press(CTRL_L, KeyKind::Ctrl, 0);
            m.press(SHIFT_L, KeyKind::Shift, 0);
            m.press(other, KeyKind::Other, 0);
            assert!(m.dirty() && !m.armed());
            assert!(!m.release(other));
            assert!(!m.release(SHIFT_L));
            assert!(!m.release(CTRL_L));
            assert!(!m.dirty(), "clean again once both are up");
        }
        // The other key first, while only Ctrl is down.
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(KEY_T, KeyKind::Other, 0);
        m.release(KEY_T);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(!m.armed(), "dirty since the T");
        assert!(!m.release(SHIFT_L) && !m.release(CTRL_L));
    }

    #[test]
    fn alt_spoils_ctrl_shift_and_ctrl_spoils_alt_shift() {
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        m.press(ALT_L, KeyKind::Alt, 0);
        assert!(!m.armed());
        m.release(ALT_L);
        assert!(!m.release(SHIFT_L));
        m.release(CTRL_L);

        let mut a = ReleaseSwitch::new(Pair::AltShift);
        a.press(ALT_L, KeyKind::Alt, 0);
        a.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(a.armed());
        assert!(a.release(ALT_L), "Alt+Shift switches");
        a.release(SHIFT_L);
        a.press(ALT_L, KeyKind::Alt, 0);
        a.press(SHIFT_L, KeyKind::Shift, 0);
        a.press(CTRL_L, KeyKind::Ctrl, 0);
        assert!(a.dirty(), "Ctrl+Alt+Shift is a shortcut");
        a.release(CTRL_L);
        assert!(!a.release(SHIFT_L) && !a.release(ALT_L));
        // Ctrl+Shift does nothing in Alt+Shift mode.
        a.press(CTRL_L, KeyKind::Ctrl, 0);
        a.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(!a.release(SHIFT_L) && !a.release(CTRL_L));
    }

    #[test]
    fn a_mouse_button_spoils_the_switch() {
        let mut m = ctrl_shift();
        m.button();
        assert!(!m.dirty(), "a click alone changes nothing");
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        m.button();
        assert!(m.dirty() && !m.armed());
        assert!(!m.release(CTRL_L) && !m.release(SHIFT_L));
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(m.release(CTRL_L), "the next clean press works again");
        m.release(SHIFT_L);
    }

    #[test]
    fn repeats_unknown_releases_and_missed_releases() {
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(m.armed(), "auto-repeat is no other key");
        assert!(!m.release(KEY_T), "a release of a key never seen does nothing");
        assert!(m.armed());

        // The releases of Ctrl and T were missed (both are up now).
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 100);
        assert!(!m.has_stale(1100) && m.has_stale(1101));
        m.press(KEY_T, KeyKind::Other, 200);
        assert!(m.dirty());
        assert!(!m.has_stale(300), "a recently pressed non-trigger key (e.g. WASD) must not force a round trip");
        assert!(m.has_stale(1201), "stale once held longer than STALE_MS");
        m.forget_stale(300, |_| false);
        assert!(m.is_held(CTRL_L) && !m.is_held(KEY_T), "a young Ctrl stays: its release may be queued");
        assert!(m.dirty(), "still the same shortcut");
        m.forget_stale(5000, |c| c == SHIFT_L);
        assert!(!m.dirty() && !m.is_held(CTRL_L), "nothing is held any more");
        m.press(SHIFT_L, KeyKind::Shift, 5000);
        m.press(CTRL_L, KeyKind::Ctrl, 5010);
        assert!(m.armed());
        // Shift held for long and still down: it stays.
        m.forget_stale(9000, |c| c == SHIFT_L || c == CTRL_L);
        assert!(m.armed());
        assert!(m.release(SHIFT_L));
        // Server time wraps around.
        let mut w = ctrl_shift();
        w.press(CTRL_L, KeyKind::Ctrl, u32::MAX - 10);
        assert!(!w.has_stale(20), "30 ms across the wrap");
    }

    #[test]
    fn forget_stale_refreshes_confirmed_held_keys_to_avoid_query_keymap_storms() {
        let mut m = ctrl_shift();
        m.press(KEY_T, KeyKind::Other, 0);
        assert!(m.has_stale(1200));
        // Verified still down at t=1200: timestamp refreshes to 1200.
        m.forget_stale(1200, |c| c == KEY_T);
        assert!(m.is_held(KEY_T));
        m.press(SHIFT_L, KeyKind::Shift, 1200);
        assert!(!m.has_stale(1500), "confirmed held key must stay fresh for STALE_MS");
        assert!(!m.has_stale(2200));
        assert!(m.has_stale(2201));
    }

    #[test]
    fn both_ctrl_keys_and_a_shift() {
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        m.press(CTRL_R, KeyKind::Ctrl, 0);
        m.press(SHIFT_L, KeyKind::Shift, 0);
        assert!(m.armed());
        assert!(m.release(CTRL_R));
        assert!(!m.release(CTRL_L));
        assert!(!m.release(SHIFT_L));
    }

    #[test]
    fn re_pressing_while_one_is_held_switches_again() {
        let mut m = ctrl_shift();
        m.press(SHIFT_L, KeyKind::Shift, 0);
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        assert!(m.release(CTRL_L));
        m.press(CTRL_L, KeyKind::Ctrl, 0);
        assert!(m.armed(), "Shift held, Ctrl tapped again");
        assert!(m.release(CTRL_L));
        assert!(!m.release(SHIFT_L));
    }

    #[test]
    fn groups_wrap_around() {
        assert_eq!(next_group(0, 2), 1);
        assert_eq!(next_group(1, 2), 0);
        assert_eq!(next_group(2, 4), 3);
        assert_eq!(next_group(3, 4), 0);
        assert_eq!(next_group(7, 3), 0, "an out-of-range group counts as the last");
        assert_eq!(next_group(0, 0), 0);
        assert_eq!(next_group(0, 1), 0);
    }

    #[test]
    fn modifier_keycodes_come_from_the_mapping() {
        // Keycodes 8.., two keysyms each.
        let syms = [
            0xff1b, 0, // 8 Escape
            0, XK_CONTROL_L, // 9: only the second column is set
            XK_SHIFT_L, 0, // 10
            XK_ALT_L, 0xffe7, // 11 Alt_L / Meta_L
            0xfe03, 0, // 12 ISO_Level3_Shift is not Alt
            XK_SHIFT_R, 0, // 13
            XK_CONTROL_R, 0, // 14
            0x61, 0x41, // 15 a A
        ];
        let m = modifier_codes(8, 2, &syms);
        assert_eq!(m.get(&9), Some(&KeyKind::Ctrl));
        assert_eq!(m.get(&10), Some(&KeyKind::Shift));
        assert_eq!(m.get(&11), Some(&KeyKind::Alt));
        assert_eq!(m.get(&13), Some(&KeyKind::Shift));
        assert_eq!(m.get(&14), Some(&KeyKind::Ctrl));
        assert_eq!(m.len(), 5, "Escape, Level3 and letters are other keys");
        assert!(key_down(&[0, 0b10], 9));
        assert!(!key_down(&[0, 0b10], 8));
        assert!(!key_down(&[0], 200));
    }

    #[test]
    fn xkb_group_clamp_and_numlock_args() {
        assert_eq!(clamp_group(2, 4), Some(2));
        assert_eq!(clamp_group(3, 2), Some(1));
        assert_eq!(clamp_group(0, 0), None);
        assert_eq!(numlock_lock_args(ModMask::M2, Some(true)), (ModMask::M2, ModMask::M2));
        assert_eq!(numlock_lock_args(ModMask::M2, Some(false)), (ModMask::M2, ModMask::default()));
        assert_eq!(numlock_lock_args(ModMask::M2, None), (ModMask::default(), ModMask::default()));
    }

    #[test]
    fn keybinder_remaps_are_found_only_when_there_are_some() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-remaps-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("remaps.json");
        assert!(!has_keybinder_remaps(&f), "no file");
        for (text, want) in [
            (r#"{"remaps": {"CAPS": "Menu"}}"#, true),
            (r#"{"remaps": {}}"#, false),
            (r#"{"other": 1}"#, false),
            ("{", false),
            ("[]", false),
        ] {
            fs::write(&f, text).unwrap();
            assert_eq!(has_keybinder_remaps(&f), want, "{text}");
        }
        assert!(keybinder_remaps_file().ends_with("thanksos/keybinder/remaps.json"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fast_typing_rollover_still_switches() {
        let mut m = ctrl_shift();
        m.press(38, KeyKind::Other, 100); // 'a' down
        m.press(CTRL_L, KeyKind::Ctrl, 110);
        assert!(!m.dirty(), "pre-existing rollover key must not poison dirty");
        assert!(!m.release(38)); // 'a' up 10ms later
        m.press(SHIFT_L, KeyKind::Shift, 125);
        assert!(m.armed());
        assert!(m.release(CTRL_L));
        assert!(!m.release(SHIFT_L));
    }

    #[test]
    fn game_wasd_hold_never_switches_on_ctrl_shift() {
        let mut m = ctrl_shift();
        m.press(25, KeyKind::Other, 100); // 'w' down
        m.press(CTRL_L, KeyKind::Ctrl, 200);
        m.press(SHIFT_L, KeyKind::Shift, 220);
        assert!(!m.armed(), "holding W blocks arming");
        assert!(!m.release(CTRL_L));
        assert!(!m.release(SHIFT_L));
        assert!(!m.release(25));
    }

    #[test]
    fn chord_shortcuts_block_switch_even_after_key_release() {
        let mut m = ctrl_shift();
        m.press(CTRL_L, KeyKind::Ctrl, 100);
        m.press(54, KeyKind::Other, 110); // 'c' down while Ctrl held
        assert!(!m.release(54)); // 'c' up
        m.press(SHIFT_L, KeyKind::Shift, 120);
        assert!(!m.armed(), "Ctrl+C then Shift must not switch");
        assert!(!m.release(CTRL_L));
        assert!(!m.release(SHIFT_L));

        let mut m2 = ctrl_shift();
        m2.press(CTRL_L, KeyKind::Ctrl, 100);
        m2.press(SHIFT_L, KeyKind::Shift, 110);
        m2.press(54, KeyKind::Other, 120); // 'c' down
        assert!(!m2.release(54));
        assert!(!m2.release(CTRL_L));
        assert!(!m2.release(SHIFT_L));
    }

    #[test]
    fn phantom_other_key_under_stale_ms_evicted_before_switch() {
        let mut m = ctrl_shift();
        m.press(38, KeyKind::Other, 100); // 'a' down, release missed
        assert!(m.has_other_held());
        assert!(!m.has_stale(150), "50 ms is well below STALE_MS");
        // On Ctrl press at t=150, query_keymap reports 'a' is NOT physically down.
        m.forget_stale(150, |_| false);
        assert!(!m.has_other_held());
        m.press(CTRL_L, KeyKind::Ctrl, 150);
        m.press(SHIFT_L, KeyKind::Shift, 170);
        assert!(m.armed());
        assert!(m.release(SHIFT_L));
        assert!(!m.release(CTRL_L));
    }

    #[test]
    fn all_ctrl_shift_side_and_order_combinations_switch_once() {
        for (first, k1, second, k2) in [
            (CTRL_L, KeyKind::Ctrl, SHIFT_L, KeyKind::Shift),
            (CTRL_R, KeyKind::Ctrl, SHIFT_R, KeyKind::Shift),
            (SHIFT_L, KeyKind::Shift, CTRL_L, KeyKind::Ctrl),
        ] {
            let mut m = ctrl_shift();
            m.press(first, k1, 0);
            m.press(second, k2, 10);
            assert!(m.armed());
            assert!(m.release(first));
            assert!(!m.release(second));
        }
    }
