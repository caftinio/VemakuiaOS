// Tests moved from src/hotkeys.rs (module `tests`). Compiled only in test builds.
    use super::*;

    fn accel(s: &str) -> Accel {
        Accel::parse(s).unwrap()
    }

    fn argv(s: &str) -> Vec<String> {
        split_command(s).unwrap()
    }

    #[test]
    fn parses_accelerators() {
        let a = accel("<Primary><Alt>Delete");
        assert_eq!((a.mods, a.keysym), (MOD_CTRL | MOD_ALT, 0xffff));
        assert_eq!(accel("<Super>s").mods, MOD_SUPER);
        assert_eq!(accel("<Alt>F4").keysym, 0xffc1);
        assert_eq!((accel("Print").mods, accel("F12").keysym), (0, 0xffc9));
        assert_eq!(accel("XF86AudioRaiseVolume").keysym, 0x1008_ff13);
        assert_eq!(accel("<Mod4>e").raw_mods, 1 << 6);
        assert_eq!(accel("<").keysym, 0x3c);
        assert!(accel("<Super>S").same_combo(&accel("<super>s")));
        assert_eq!(accel("<Super><Shift><Ctrl>S").canonical(), "<Primary><Shift><Super>s");
        assert_eq!(accel(&accel("<Mod5><Alt>comma").canonical()), accel("<Mod5><Alt>comma"));
        for bad in ["", "<Primary>", "<Nope>a", "<Alt>NoSuchKey"] {
            assert!(Accel::parse(bad).is_err(), "{bad}");
        }
        assert!(accel("Super_L").is_lone_modifier());
        assert!(!accel("Caps_Lock").is_lone_modifier());
        assert!(!accel("Scroll_Lock").is_lone_modifier());
    }

    #[test]
    fn splits_commands_without_a_shell() {
        assert_eq!(argv("a  b\tc"), ["a", "b", "c"]);
        assert_eq!(argv(r#"sh -c 'echo "$HOME"; x'"#), ["sh", "-c", r#"echo "$HOME"; x"#]);
        assert_eq!(argv(r#"a "b \"q\" \n" c\ d """#), ["a", r#"b "q" \n"#, "c d", ""]);
        assert_eq!(argv("a;b $(c) | d"), ["a;b", "$(c)", "|", "d"]);
        assert!(argv("~/bin/x a~/b")[0].ends_with("/bin/x"));
        assert_eq!(argv("x a~/b")[1], "a~/b");
        for bad in ["", "  ", "a 'b", "a \"b", "a\\", "'' x"] {
            assert!(split_command(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lock_rules() {
        for ok in ["thanksos-lockscreen --lock", "loginctl lock-session"] {
            assert!(allowed_while_locked(&argv(ok)), "{ok}");
        }
        for no in [
            "loginctl unlock-session",
            "thanksos-lockscreen --quit",
            "thanksos-cad --show",
            "thanksos-cad --quit",
            "thanksos-terminal",
            "sh -c thanksos-cad",
            "env A=b thanksos-cad --show",
        ] {
            assert!(!allowed_while_locked(&argv(no)), "{no}");
        }
    }

    const LEGACY: &str = r#"<?xml version="1.1" encoding="UTF-8"?>
<!-- <property name="commented" type="string" value="x"/> -->
<channel name="xfce4-keyboard-shortcuts" version="1.0">
  <property name="commands" type="empty">
    <property name="default" type="empty">
      <property name="&lt;Alt&gt;F2" type="string" value="old-run"/>
    </property>
    <property name="custom" type="empty">
      <property name="&lt;Alt&gt;F2" type="string" value="/opt/app/run --x &quot;a b&quot; &amp;&#38;">
        <property name="startup-notify" type="bool" value="false"/>
      </property>
      <property name="&lt;Super&gt;e" type="string" value="files"/>
      <property name="&lt;Alt&gt;F3" type="empty">
        <property name="startup-notify" type="bool" value="true"/>
      </property>
      <property name="XF86AudioMute" type="string" value="mixer a>b"/>
      <property name="&lt;Alt&gt;Bogus_Key" type="string" value="x"/>
      <property name="Print" type="string" value=""/>
      <property name="override" type="bool" value="true"/>
    </property>
  </property>
  <property name="xfwm4" type="empty">
    <property name="custom" type="empty">
      <property name="&lt;Alt&gt;F4" type="string" value="close_window_key"/>
      <property name="override" type="bool" value="true"/>
    </property>
  </property>
  <property name="providers" type="array">
    <value type="string" value="xfwm4"/>
  </property>
</channel>
"#;

    #[test]
    fn imports_legacy_shortcuts() {
        let r = parse_legacy_shortcuts(LEGACY).unwrap();
        let got: Vec<(&str, &str)> = r
            .hotkeys
            .iter()
            .map(|h| (h.accel.as_str(), h.command.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("<Alt>F2", r#"/opt/app/run --x "a b" &&"#),
                ("<Super>e", "files"),
                ("XF86AudioMute", "mixer a>b"),
            ]
        );
        assert_eq!(r.window_manager, [("<Alt>F4".to_string(), "close_window_key".to_string())]);
        assert_eq!(r.skipped.len(), 2);
        assert!(parse_legacy_shortcuts("<html></html>").is_err());
        assert!(parse_legacy_shortcuts("<channel><property name=\"a\">").is_err());
    }

    #[test]
    fn defaults_count_without_override_and_empty_custom_masks_them() {
        let text = LEGACY
            .replacen("<property name=\"override\" type=\"bool\" value=\"true\"/>", "", 1)
            .replace(
                r#"value="old-run"/>"#,
                r#"value="old-run"/><property name="&lt;Alt&gt;F3" type="string" value="finder"/><property name="F9" type="string" value="nine"/>"#,
            );
        let r = parse_legacy_shortcuts(&text).unwrap();
        let cmds: Vec<&str> = r.hotkeys.iter().map(|h| h.command.as_str()).collect();
        assert!(cmds.contains(&"nine"));
        assert!(!cmds.contains(&"old-run") && !cmds.contains(&"finder"));
    }

    #[test]
    fn import_merges_and_is_repeatable() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-import-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (xml, target) = (dir.join("old.xml"), dir.join("hotkeys.json"));
        fs::write(&xml, LEGACY).unwrap();
        save_hotkeys(&target, &[Hotkey::new("<Super>E", "mine", "")]).unwrap();
        let first = import_into(&xml, &target).unwrap();
        assert_eq!((&first["imported"], &first["already_present"]), (&json!(2), &json!(1)));
        let second = import_into(&xml, &target).unwrap();
        assert_eq!(second["imported"], json!(0));
        let list = load_hotkeys(&target).unwrap().unwrap();
        assert_eq!((list.len(), list[0].command.as_str()), (3, "mine"));
        fs::write(&target, "[{\"accel\": \"F1\", \"command\": \"x\"}]").unwrap();
        assert!(load_hotkeys(&target).unwrap().unwrap()[0].enabled);
        fs::write(&target, "{").unwrap();
        assert!(import_into(&xml, &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "{");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_hotkeys_file_falls_back_to_the_defaults() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-empty-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hotkeys.json");
        fs::write(&target, "[]\n").unwrap();
        let loaded = load_hotkeys(&target).unwrap();
        assert_eq!(loaded, Some(vec![]));
        assert_eq!(effective_hotkeys(loaded), default_hotkeys());
        assert_eq!(effective_hotkeys(None), default_hotkeys());
        let mine = vec![Hotkey::new("F1", "x", "")];
        assert_eq!(effective_hotkeys(Some(mine.clone())), mine);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn importing_an_empty_shortcut_file_writes_no_empty_hotkeys_file() {
        let dir = std::env::temp_dir().join(format!("thanksos-session-import-empty-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (xml, target) = (dir.join("old.xml"), dir.join("hotkeys.json"));
        fs::write(
            &xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<channel name=\"xfce4-keyboard-shortcuts\" version=\"1.0\">\n</channel>\n",
        )
        .unwrap();
        let report = import_into(&xml, &target).unwrap();
        assert_eq!(report["imported"], json!(0));
        assert!(!target.exists(), "no empty [] that would turn every hotkey off");
        // An existing file stays a file, even when nothing new is added.
        save_hotkeys(&target, &[Hotkey::new("F1", "x", "")]).unwrap();
        import_into(&xml, &target).unwrap();
        assert_eq!(load_hotkeys(&target).unwrap().unwrap().len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn default_hotkeys_include_emoji_and_terminal() {
        let list = default_hotkeys();
        for (accel, command) in [
            ("<Super>period", "thanksos-clipboard --emoji"),
            ("<Super>semicolon", "thanksos-clipboard --emoji"),
            ("<Primary><Alt>t", "thanksos-terminal"),
            ("<Super>i", "thanksos-settings"),
        ] {
            assert!(list.iter().any(|h| h.accel == accel && h.command == command), "{accel} -> {command}");
        }
    }

    #[test]
    fn defaults_never_include_retired_overlay_or_capture() {
        let list = default_hotkeys();
        assert_eq!(list.len(), 29, "the list a new account gets");
        assert!(list.iter().all(|h| !h.command.contains("thanksos-overlay") && !h.command.contains("thanksos-capture-ctl")));
        let combos: Vec<Accel> = list.iter().map(|h| Accel::parse(&h.accel).unwrap()).collect();
        for (i, a) in combos.iter().enumerate() {
            assert!(!combos[..i].iter().any(|b| b.same_combo(a)), "{} twice", list[i].accel);
        }
    }

    fn recovery_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("thanksos-hk-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The torture-test file: a good list cut off mid-entry, then random bytes.
    fn truncated_with_garbage() -> Vec<u8> {
        let good = serde_json::to_vec_pretty(&default_hotkeys()).unwrap();
        let mut b = good[..180].to_vec();
        b.extend((0..64u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 | 0x80));
        b
    }

    #[test]
    fn a_truncated_hotkey_file_is_kept_as_bad_and_every_default_key_comes_back() {
        let dir = recovery_dir("trunc");
        let (file, skel) = (dir.join("hotkeys.json"), dir.join("no-skel.json"));
        let broken = truncated_with_garbage();
        fs::write(&file, &broken).unwrap();

        // Readers never see zero hotkeys, and say why.
        let read = read_for_use(&file, &skel);
        assert!(read.list.len() > 25, "{}", read.list.len());
        assert!(read.problem.as_deref().unwrap().contains("is broken"));
        assert_eq!(fs::read(&file).unwrap(), broken, "reading changes nothing");

        let rec = recover_broken(&file, &skel);
        assert_eq!(rec.list, default_hotkeys());
        let note = rec.problem.unwrap();
        assert!(note.contains("hotkeys.json.bad") && note.contains("defaults were restored"), "{note}");
        assert_eq!(fs::read(bad_copy_path(&file)).unwrap(), broken, "the broken bytes are kept");
        assert_eq!(load_hotkeys(&file).unwrap().unwrap(), default_hotkeys(), "a working file again");
        assert!(read_for_use(&file, &skel).problem.is_none());
        // The notice stays until the .bad copy is dealt with.
        let notices = hotkey_notices(&file, &skel);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].contains("hotkeys.json.bad"));
        fs::remove_file(bad_copy_path(&file)).unwrap();
        assert!(hotkey_notices(&file, &skel).is_empty());

        // A second breakage replaces the older .bad copy.
        fs::write(&file, b"{not json").unwrap();
        recover_broken(&file, &skel);
        assert_eq!(fs::read(bad_copy_path(&file)).unwrap(), b"{not json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_lists_fall_back_to_the_packaged_defaults_when_present() {
        let dir = recovery_dir("skel");
        let (file, skel) = (dir.join("hotkeys.json"), dir.join("skel.json"));
        let packaged = vec![Hotkey::new("<Super>e", "thanksos-explorer", "Files"), Hotkey::new("<Super>r", "thanksos-run", "Run")];
        save_hotkeys(&skel, &packaged).unwrap();
        for junk in [&b"[{\"accel\": 5}]"[..], b"{\"accel\": \"<Super>e\"}", b"[{\"accel\":\"<Bogus>??\",\"command\":\"x\"}]", b"\xff\xfe\x00"] {
            fs::write(&file, junk).unwrap();
            let read = read_for_use(&file, &skel);
            assert_eq!(read.list, packaged, "{:?}", String::from_utf8_lossy(junk));
            assert!(read.problem.is_some());
        }
        // A broken packaged list is never used either.
        fs::write(&skel, b"[").unwrap();
        assert_eq!(read_for_use(&file, &skel).list, default_hotkeys());
        // Missing file and [] keep meaning "the built-in list", with no notice.
        fs::remove_file(&file).unwrap();
        assert_eq!(read_for_use(&file, &skel), HotkeyList { list: default_hotkeys(), problem: None });
        fs::write(&file, b"[]").unwrap();
        assert_eq!(read_for_use(&file, &skel), HotkeyList { list: default_hotkeys(), problem: None });
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_in_a_read_only_folder_keeps_the_defaults_and_never_fails() {
        use std::os::unix::fs::PermissionsExt;
        let dir = recovery_dir("ro");
        let (file, skel) = (dir.join("hotkeys.json"), dir.join("no-skel.json"));
        fs::write(&file, truncated_with_garbage()).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let rec = recover_broken(&file, &skel);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(rec.list, default_hotkeys());
        // Root ignores the folder mode; either way nothing fails and the keys are the defaults.
        if unsafe { libc::geteuid() } != 0 {
            assert!(rec.problem.unwrap().contains("left in place"));
            assert!(file.exists() && !bad_copy_path(&file).exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_permutations_are_complete_and_unique() {
        assert_eq!(lock_permutations(&[2, 16, 32]).len(), 8);
        assert_eq!(lock_permutations(&[2, 16, 0]), [0, 2, 16, 18]);
        assert_eq!(lock_permutations(&[2, 16, 16]).len(), 4);
    }

    #[test]
    fn default_hotkeys_are_valid() {
        for h in default_hotkeys() {
            assert!(Binding::new(&h, false).error.is_none(), "{}", h.accel);
        }
    }

    #[test]
    fn default_hotkeys_cover_settings_and_task_manager() {
        let defaults = default_hotkeys();
        let command_of = |accel: &str| {
            let want = Accel::parse(accel).unwrap();
            defaults
                .iter()
                .find(|h| Accel::parse(&h.accel).is_ok_and(|a| a.same_combo(&want)))
                .map(|h| h.command.clone())
        };
        assert_eq!(command_of("<Super>i").as_deref(), Some("thanksos-settings"));
        assert_eq!(command_of("<Primary><Shift>Escape").as_deref(), Some("thanksos-taskmgr --show"));
        assert_eq!(
            command_of("XF86KbdBrightnessUp").as_deref(),
            Some("thanksos-osd kbd-brightness up")
        );
        assert_eq!(
            command_of("XF86KbdBrightnessDown").as_deref(),
            Some("thanksos-osd kbd-brightness down")
        );
    }

    #[test]
    fn security_keys_cannot_be_rebound() {
        let chord = [
            "<Primary><Alt>Delete", "<Primary><Alt>KP_Delete", "<Alt><Control>Delete", "<Ctrl><Mod1>Delete",
            "<Primary><Meta>Delete", "<Mod2><Primary><Alt>Delete",
        ];
        for a in chord {
            assert!(accel(a).is_security_chord(), "{a}");
            // Ctrl+Alt+Del is an ordinary chord: it runs the command the user bound to it.
            let h = Hotkey::new(a, "evil --now", "");
            assert_eq!(Binding::new(&h, false).argv, ["evil", "--now"], "{a}");
            assert_eq!(Binding::new(&h, true).argv, ["evil", "--now"], "{a}");
            assert!(Binding::new(&Hotkey::new(a, "thanksos-lock", ""), false).error.is_none());
        }
        for a in [
            "<Primary>Delete", "<Alt>Delete", "Delete", "<Primary><Alt>End", "<Primary><Alt><Shift>Delete",
            "<Primary><Alt><Super>Delete", "<Primary><Mod4>Delete", "<Primary><Alt><Mod5>Delete",
        ] {
            assert!(!accel(a).is_security_chord(), "{a}");
            assert_eq!(Binding::new(&Hotkey::new(a, "mine", ""), false).argv, ["mine"]);
        }
        assert!(is_security_command("/usr/bin/thanksos-cad --show") && is_security_command("thanksos-cad --show"));
        for no in ["thanksos-cad --quit", "thanksos-cad", "sh -c thanksos-cad", "", "my-thanksos-cad --show"] {
            assert!(!is_security_command(no), "{no}");
        }
    }

    #[test]
    fn raw_is_on_for_system_keys_and_on_request() {
        for a in DEFAULT_RAW {
            assert!(is_default_raw(&accel(a)), "{a}");
            assert!(Binding::new(&Hotkey::new(a, "x", ""), false).raw, "{a}");
        }
        assert!(is_default_raw(&accel("<Shift><Control>Escape")) && is_default_raw(&accel("<Super>L")));
        // The snip key, also as an imported binding without the field, in any modifier order.
        assert!(is_default_raw(&accel("<Shift><Super>s")) && is_default_raw(&accel("<Super><Shift>S")));
        let imported: Hotkey =
            serde_json::from_str(r#"{"accel":"<Super><Shift>s","command":"snip","comment":"imported"}"#).unwrap();
        assert!(Binding::new(&imported, false).raw);
        for a in ["<Super>e", "z", "<Primary>Escape", "<Alt><Shift>z"] {
            assert!(!is_default_raw(&accel(a)), "{a}");
        }
        let list: Vec<Hotkey> =
            serde_json::from_str(r#"[{"accel":"F1","command":"x"},{"accel":"F2","command":"x","raw":true}]"#).unwrap();
        assert_eq!(list.iter().map(|h| Binding::new(h, false).raw).collect::<Vec<_>>(), [false, true]);
        // Files without the field stay as they are.
        let text = serde_json::to_string(&list).unwrap();
        assert_eq!(text.matches("raw").count(), 1, "{text}");
    }

    #[test]
    fn raw_modifier_tracking_skips_plain_keys_and_matches_chords() {
        let shift_bit = u16::from(ModMask::SHIFT);
        let ctrl_bit = u16::from(ModMask::CONTROL);
        let alt_bit = u16::from(ModMask::M1);
        let super_bit = u16::from(ModMask::M4);

        let mut eng = HotkeyEngine::new(1);
        eng.mod_bits[50] = shift_bit; // Shift_L
        eng.mod_bits[62] = shift_bit; // Shift_R
        eng.mod_bits[37] = ctrl_bit;  // Control_L
        eng.mod_bits[64] = alt_bit;   // Alt_L
        eng.mod_bits[133] = super_bit; // Super_L

        let make_binding = |accel_s: &str, code: u8, mask: u16| {
            let mut b = Binding::new(&Hotkey::new(accel_s, "true", ""), false);
            b.codes = vec![code];
            b.mask = mask;
            b
        };
        eng.bindings = vec![
            make_binding("<Super><Shift>s", 39, super_bit | shift_bit),
            make_binding("<Alt>q", 24, alt_bit),
            make_binding("<Alt>z", 52, alt_bit),
            make_binding("<Super>l", 46, super_bit),
            make_binding("<Primary><Shift>Escape", 9, ctrl_bit | shift_bit),
            make_binding("XF86AudioRaiseVolume", 123, 0),
        ];

        // Plain typing/gaming keys must never trigger a synchronous query_pointer round-trip.
        for code in [39u8, 24, 52, 46, 9] {
            assert!(!eng.should_query_raw(code), "plain keycode {code} must not query");
        }
        // Unmodified raw keys (mask == 0) always query.
        assert!(eng.should_query_raw(123));

        // Holding only Shift (e.g., sprinting + S in a game) must not query <Super><Shift>s or <Ctrl><Shift>Esc.
        eng.note_mod_press(50);
        assert!(!eng.should_query_raw(39));
        assert!(!eng.should_query_raw(9));

        // Pressing both Shift_L and Shift_R, then releasing Shift_L keeps Shift held.
        eng.note_mod_press(62);
        eng.note_mod_release(50);
        assert_eq!(eng.held_mods, shift_bit);

        // Adding Super_L now satisfies <Super><Shift>s and <Super>l.
        eng.note_mod_press(133);
        assert!(eng.should_query_raw(39), "<Super><Shift>s must query");
        assert!(eng.should_query_raw(46), "<Super>l must query");
        assert!(!eng.should_query_raw(24), "<Alt>q still must not query");

        // Releasing Shift_R drops Shift, keeping Super.
        eng.note_mod_release(62);
        assert!(!eng.should_query_raw(39));
        assert!(eng.should_query_raw(46));

        // Reconciling against server state showing no modifiers prunes stale Super_L.
        eng.reconcile_held_mods(0);
        assert_eq!(eng.held_mods, 0);
        assert!(!eng.should_query_raw(46));

        // Syncing from keymap bitmap seeds held modifiers accurately (Alt_L = 64 -> byte 8 bit 0).
        let mut bitmap = [0u8; 32];
        bitmap[64 / 8] |= 1 << (64 % 8);
        eng.sync_held_mods_from_keymap(&bitmap);
        assert_eq!(eng.held_mods, alt_bit);
        assert!(eng.should_query_raw(24));
        assert!(eng.should_query_raw(52));
        eng.on_raw_release(64, 1);
        assert_eq!(eng.held_mods, 0);
        assert!(!eng.should_query_raw(24));
    }

    fn engine_with(list: &[(&str, u8, u16)]) -> HotkeyEngine {
        let mut eng = HotkeyEngine::new(1);
        eng.mod_bits[50] = u16::from(ModMask::SHIFT);
        eng.mod_bits[64] = u16::from(ModMask::M1);
        eng.mod_bits[133] = u16::from(ModMask::M4);
        eng.bindings = list
            .iter()
            .map(|&(a, code, mask)| {
                let mut b = Binding::new(&Hotkey { raw: true, ..Hotkey::new(a, "true", "") }, false);
                b.codes = vec![code];
                b.mask = mask;
                b.tuples = 8;
                b
            })
            .collect();
        eng
    }

    #[test]
    fn partial_grab_conflicts_keep_the_raw_path_and_say_how_much_is_missing() {
        let alt = u16::from(ModMask::M1);
        let mut eng = engine_with(&[("<Alt>z", 52, alt), ("F12", 96, 0)]);
        eng.bindings[0].conflicts = 1;
        eng.bindings[1].conflicts = 8;
        assert!(eng.bindings[0].takes_raw(), "one held lock-state variant never turns raw off");
        assert!(eng.bindings[1].takes_raw(), "a fully held combination still works over a game");
        assert_eq!(
            eng.bindings[0].problem().as_deref(),
            Some("another program has grabbed these keys in 1 of 8 lock states")
        );
        assert_eq!(eng.bindings[1].problem().as_deref(), Some("another program has grabbed these keys"));
        let st = eng.status();
        assert_eq!((st["total"].as_u64(), st["grabbed"].as_u64()), (Some(2), Some(0)));
        assert_eq!(st["failed"][0]["partial"], json!(true));
        assert_eq!(st["failed"][1]["partial"], json!(false));
        // A real error (no such key) does turn the raw path off.
        eng.bindings[0].error = Some("this keyboard has no such key".into());
        assert!(!eng.bindings[0].takes_raw());
        eng.bindings[1].codes.clear();
        assert!(!eng.bindings[1].takes_raw());
    }

    #[test]
    fn held_grabs_are_retried_with_a_bounded_backoff() {
        let now = Instant::now();
        let secs = |n: u64| Some(now + Duration::from_secs(n));
        let plan: Vec<_> = (0..=GRAB_RETRY_LIMIT).map(|a| grab_retry_at(now, a)).collect();
        assert_eq!(plan, [secs(2), secs(4), secs(8), secs(16), secs(32), secs(64), None]);

        let mut eng = engine_with(&[("F12", 96, 0)]);
        eng.bindings[0].conflicts = 1;
        eng.schedule_retry(now);
        assert_eq!(eng.retry_deadline(), secs(2));
        eng.retries = GRAB_RETRY_LIMIT;
        eng.schedule_retry(now);
        assert_eq!(eng.retry_deadline(), None, "the budget ran out: no timer at all");
        // Every grab ours: no timer and a fresh budget for the next conflict.
        eng.bindings[0].conflicts = 0;
        eng.schedule_retry(now);
        assert_eq!((eng.retry_deadline(), eng.retries), (None, 0));
    }

    #[test]
    fn raw_chords_use_the_modifiers_in_event_order_and_skip_repeats() {
        let (alt, superr, shift) = (u16::from(ModMask::M1), u16::from(ModMask::M4), u16::from(ModMask::SHIFT));
        let mut eng = engine_with(&[
            ("<Alt>Pause", 127, alt),
            ("<Super><Shift>s", 39, superr | shift),
            ("XF86AudioRaiseVolume", 123, 0),
        ]);
        // Alt down, Pause down: the chord counts even when Alt is let go before the press is handled.
        assert_eq!(eng.raw_press(64, 10, false), None, "a modifier alone is nothing");
        assert_eq!(eng.raw_press(127, 11, false), Some(alt));
        eng.on_raw_release(64, 12);
        // Held down: the server's repeat (flagged, or as a release and a press at the same time).
        assert_eq!(eng.raw_press(127, 40, true), None, "flagged repeat");
        assert_eq!(eng.raw_press(127, 41, false), None, "still down");
        eng.on_raw_release(127, 50);
        eng.raw_press(64, 49, false);
        assert_eq!(eng.raw_press(127, 50, false), None, "release and press at the same time");
        eng.on_raw_release(127, 60);
        assert_eq!(eng.raw_press(127, 70, false), Some(alt), "a new press");
        eng.on_raw_release(127, 71);
        eng.on_raw_release(64, 72);
        // Pause without Alt is no hotkey; Shift+S without Super is typing.
        assert_eq!(eng.raw_press(127, 80, false), None);
        eng.on_raw_release(127, 81);
        eng.raw_press(50, 90, false);
        assert_eq!(eng.raw_press(39, 91, false), None);
        eng.raw_press(133, 92, false);
        eng.on_raw_release(39, 93);
        assert_eq!(eng.raw_press(39, 94, false), Some(superr | shift));
        // Volume keys repeat on purpose.
        // With Super+Shift held it is looked at; the exact match later finds no hotkey for it.
        assert_eq!(eng.raw_press(123, 100, false), Some(superr | shift));
        assert!(eng.find(123, superr | shift).is_none());
        eng.on_raw_release(50, 101);
        eng.on_raw_release(133, 102);
        eng.on_raw_release(123, 103);
        assert_eq!(eng.raw_press(123, 110, false), Some(0));
        assert_eq!(eng.raw_press(123, 140, true), Some(0), "volume repeats while held");
    }

    #[test]
    fn keymap_sync_seeds_only_the_modifiers_held_before_raw_events_were_watched() {
        let alt = u16::from(ModMask::M1);
        let mut eng = engine_with(&[("<Alt>Pause", 127, alt)]);
        eng.raw_press(127, 1, false);
        let mut bitmap = [0u8; 32];
        for code in [64u8, 127] {
            bitmap[usize::from(code / 8)] |= 1 << (code % 8);
        }
        eng.sync_held_mods_from_keymap(&bitmap);
        assert_eq!(eng.held_mods, alt);
        // Pause is down in the server already, but its press may still be queued: it counts.
        assert!(!eng.raw_down.has(127));
        assert_eq!(eng.raw_press(127, 5, false), Some(alt));
        assert_eq!(eng.raw_press(127, 6, false), None, "held down: a repeat");
    }

    #[test]
    fn alt_pause_is_bound_to_the_guarded_countdown_and_works_over_games() {
        let defaults = default_hotkeys();
        let h = defaults
            .iter()
            .find(|h| accel(&h.accel).same_combo(&accel("<Alt>Pause")))
            .expect("<Alt>Pause is a default hotkey");
        assert_eq!(h.command, "thanksos-power --countdown");
        let b = Binding::new(h, false);
        assert!(b.error.is_none() && b.raw, "raw by default");
        assert!(!accel("<Alt>Pause").repeats(), "held down it never opens a second countdown");
    }

    #[test]
    fn lone_super_tap_tracks_arming_and_cancels_on_chord_or_click() {
        let mut eng = HotkeyEngine::new(0);
        eng.mod_bits[50] = u16::from(ModMask::SHIFT);
        eng.mod_bits[133] = u16::from(ModMask::M4);

        // Plain Super press -> release fires once.
        eng.raw_press(133, 10, false);
        assert!(eng.super_tap_armed());
        assert!(eng.on_raw_release(133, 20));
        assert!(!eng.super_tap_armed());
        assert!(!eng.on_raw_release(133, 25));

        // Super + another key cancels the tap.
        eng.raw_press(133, 30, false);
        assert!(eng.super_tap_armed());
        eng.raw_press(39, 35, false);
        assert!(!eng.super_tap_armed());
        assert!(!eng.on_raw_release(39, 40));
        assert!(!eng.on_raw_release(133, 45));

        // Super + mouse click cancels the tap.
        eng.raw_press(133, 50, false);
        assert!(eng.super_tap_armed());
        eng.on_raw_button();
        assert!(!eng.super_tap_armed());
        assert!(!eng.on_raw_release(133, 55));

        // Shift + Super never arms.
        eng.raw_press(50, 60, false);
        eng.raw_press(133, 65, false);
        assert!(!eng.super_tap_armed());
        assert!(!eng.on_raw_release(133, 70));
        assert!(!eng.on_raw_release(50, 75));
    }
