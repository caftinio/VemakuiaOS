// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[ignore = "locale pack cut"]
#[test]
fn test_decode_key_row_groups_caps_altgr_and_malformed() {
    const G2: u16 = 1 << 13;
    const SHIFT: u16 = 1;
    const LOCK: u16 = 2;
    const MOD5: u16 = 1 << 7;
    // us,ua row for the key `g`: [g G г Г] + AltGr level 3/4 of group 2 packed in cols 4/5.
    let row = || vec![0x0067, 0x0047, 0x06c7, 0x06e7, 0x06ad, 0x06bd];
    assert_eq!(decode_key_row(42, 6, row(), 0, MOD5), Some('g'));
    assert_eq!(decode_key_row(42, 6, row(), SHIFT, MOD5), Some('G'));
    assert_eq!(decode_key_row(42, 6, row(), G2, MOD5), Some('г'));
    assert_eq!(decode_key_row(42, 6, row(), G2 | LOCK, MOD5), Some('Г'));
    assert_eq!(decode_key_row(42, 6, row(), G2 | SHIFT | LOCK, MOD5), Some('г'));
    assert_eq!(decode_key_row(42, 6, row(), G2 | MOD5, MOD5), Some('ґ'));
    assert_eq!(decode_key_row(42, 6, row(), G2 | MOD5 | SHIFT, MOD5), Some('Ґ'));
    // Unicode keysym, function key, control code point, empty / truncated rows.
    assert_eq!(decode_key_row(42, 2, vec![0x0100_0404, 0], 0, MOD5), Some('Є'));
    assert_eq!(decode_key_row(9, 2, vec![0xff1b, 0], 0, MOD5), None);
    assert_eq!(decode_key_row(9, 2, vec![0x0100_0007, 0], 0, MOD5), None);
    assert_eq!(decode_key_row(42, 0, vec![], 0, MOD5), None);
    assert_eq!(decode_key_row(42, 4, vec![], G2 | SHIFT, MOD5), None);
    assert_eq!(decode_key_row(42, 4, vec![0x0061], G2 | SHIFT, 0), Some('A'));
    // Legacy keysyms outside the Ukrainian alphabet (0x06d9, 0x06dc, 0x06df, 0x06a3) decode to
    // nothing: the shared table carries the Ukrainian letters only.
    for ks in [0x06d9u32, 0x06dc, 0x06df, 0x06a3] {
        assert_eq!(decode_key_row(42, 2, vec![ks, 0], 0, MOD5), None, "{ks:#x}");
    }
}

#[test]
fn test_cli_emoji_and_restart_parsing() {
    assert_eq!(
        parse_cli_action(&["--emoji".into()]),
        ClipCliAction::Emoji { toggle: false }
    );
    assert_eq!(
        parse_cli_action(&["--emoji".into(), "--toggle".into()]),
        ClipCliAction::Emoji { toggle: true }
    );
    assert_eq!(
        parse_cli_action(&["--toggle".into(), "--emoji".into()]),
        ClipCliAction::Emoji { toggle: true }
    );
    assert_eq!(
        parse_cli_action(&["--restart".into()]),
        ClipCliAction::Restart
    );
    assert_eq!(
        parse_cli_action(&["--daemon".into()]),
        ClipCliAction::Daemon
    );
}

#[test]
fn test_primary_paste_enabled_follows_session_and_gtk3() {
    let dir = env::temp_dir().join(format!("thanksos-clip-pp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let sess = dir.join("session.json");
    let gtk3 = dir.join("settings.ini");

    assert!(primary_paste_enabled_from(&sess, &gtk3));
    fs::write(&gtk3, "[Settings]\ngtk-enable-primary-paste=false\n").unwrap();
    assert!(!primary_paste_enabled_from(&sess, &gtk3));
    fs::write(&sess, r#"{"xsettings_extra":{"Gtk/EnablePrimaryPaste":1}}"#).unwrap();
    assert!(primary_paste_enabled_from(&sess, &gtk3));
    fs::write(&sess, r#"{"xsettings_extra":{"Gtk/EnablePrimaryPaste":0}}"#).unwrap();
    assert!(!primary_paste_enabled_from(&sess, &gtk3));
    let _ = fs::remove_dir_all(&dir);
}

#[ignore = "locale pack cut"]
#[test]
fn test_i18n_uk_clipboard_and_emoji_labels() {
    let _lg = crate::test_locale_guard("uk");
    assert_eq!(i18n::tr("Clipboard"), "Буфер обміну");
    assert_eq!(i18n::tr("Clipboard history"), "Журнал буфера обміну");
    assert_eq!(FilterTab::All.label(), "Усі");
    assert_eq!(FilterTab::Pinned.label(), "Закріплені");
    assert_eq!(FilterTab::Images.label(), "Зображення");
    assert_eq!(FilterTab::Files.label(), "Файли");
    assert_eq!(i18n::tr("Type to filter clipboard…"), "Введіть текст для фільтрування буфера обміну…");

    let dir = env::temp_dir().join(format!("thanksos-clip-i18n-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    let mut te = TextEngine::new(None);
    st.add_text("alpha");
    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, true);
    assert_eq!(lay.header_label, "Очистити все");
    assert!(!lay.header_is_restore);

    st.clear_unpinned();
    let lay_rest = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, true);
    assert_eq!(lay_rest.header_label, "Відновити");
    assert!(lay_rest.header_is_restore);

    let est = EmojiPickerState::open(dir.clone());
    let cats = est.cat_headers();
    assert_eq!(cats[0].0.as_ref(), "Нещодавні");
    assert_eq!(cats[1].0.as_ref(), "Смайлики");
    let _ = fs::remove_dir_all(&dir);
    let _ = i18n::set_active_locale("en");
}

#[test]
fn test_default_excluded_apps_and_stats_previews_gating() {
    let keys = key_table();
    let eff = keys.effective(&Map::new());
    let excluded: Vec<String> = eff
        .get("excluded_apps")
        .and_then(Value::as_array)
        .expect("excluded_apps array")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    for expected in DEFAULT_EXCLUDED_APPS {
        assert!(
            excluded.iter().any(|x| x == expected),
            "missing default excluded app: {expected}"
        );
    }

    let dir = env::temp_dir().join(format!("thanksos-clip-stats-gate-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    st.add_text("top-secret-password");
    assert!(stats_previews(&st, false).is_none());
    let test_prevs = stats_previews(&st, true).expect("previews present in test_mode");
    assert_eq!(test_prevs.len(), 1);
    assert_eq!(test_prevs[0][2], json!("top-secret-password"));
    let _ = fs::remove_dir_all(&dir);
}

#[ignore = "locale pack cut"]
#[test]
fn test_clipboard_and_emoji_filter_full_editing_mouse_and_ukrainian() {
    use thanksos_common_rs::text::FontRole;
    let mut eng = TextEngine::new(None).expect("UI font");
    let mut filter = String::from("привіт clipboard_42");
    let mut ed = FilterEditState::default();
    ed.cursor = filter.chars().count();
    let t0 = Instant::now();

    // Shift+Left / Home / End selection & replacement
    ed.move_home(&filter, false);
    assert_eq!(ed.cursor, 0);
    ed.move_right(&filter, true);
    ed.move_right(&filter, true);
    assert_eq!(ed.selected_text(&filter).as_deref(), Some("пр"));
    assert!(ed.insert_str(&mut filter, "Пр"));
    assert_eq!(filter, "Привіт clipboard_42");
    assert_eq!(ed.cursor, 2);

    // Mouse click-to-place caret, drag highlight, double-click word, triple-click all
    let x7 = eng.measure_width(
        &filter[..FilterEditState::byte_idx(&filter, 7)],
        12.5,
        2.0,
        FontRole::UiRegular,
    );
    let x16 = eng.measure_width(
        &filter[..FilterEditState::byte_idx(&filter, 16)],
        12.5,
        2.0,
        FontRole::UiRegular,
    );
    ed.mouse_press_x(&filter, x7, 600, &mut eng, 12.5, 2.0, false, t0);
    assert_eq!(ed.cursor, 7);
    assert!(ed.dragging);
    assert!(ed.mouse_drag_x(&filter, x16, 600, &mut eng, 12.5, 2.0));
    assert_eq!(ed.selected_text(&filter).as_deref(), Some("clipboard"));
    ed.mouse_release();

    // Shift+click extends to end of string
    let x_end = eng.measure_width(&filter, 12.5, 2.0, FontRole::UiRegular);
    ed.mouse_press_x(
        &filter,
        x_end,
        600,
        &mut eng,
        12.5,
        2.0,
        true,
        t0 + Duration::from_millis(600),
    );
    assert_eq!(ed.selected_text(&filter).as_deref(), Some("clipboard_42"));
    ed.mouse_release();

    // Double-click selects Ukrainian word "Привіт"
    let t1 = t0 + Duration::from_millis(1200);
    let x2 = eng.measure_width(
        &filter[..FilterEditState::byte_idx(&filter, 2)],
        12.5,
        2.0,
        FontRole::UiRegular,
    );
    ed.mouse_press_x(&filter, x2, 600, &mut eng, 12.5, 2.0, false, t1);
    ed.mouse_press_x(
        &filter,
        x2,
        600,
        &mut eng,
        12.5,
        2.0,
        false,
        t1 + Duration::from_millis(100),
    );
    assert_eq!(ed.selected_text(&filter).as_deref(), Some("Привіт"));

    // Triple-click selects all, Backspace clears all
    ed.mouse_press_x(
        &filter,
        x2,
        600,
        &mut eng,
        12.5,
        2.0,
        false,
        t1 + Duration::from_millis(200),
    );
    assert_eq!(ed.selected_text(&filter).as_deref(), Some("Привіт clipboard_42"));
    assert!(ed.backspace(&mut filter));
    assert!(filter.is_empty());

    // Emoji search box hit test
    let dir = env::temp_dir().join(format!("thanksos-clip-emoji-hit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let est = EmojiPickerState::open(dir.clone());
    let sr = est.search_rect();
    assert_eq!(
        est.hit_test((sr.x + 20) * 2, (sr.y + 10) * 2, 2.0),
        Some(EmojiHit::SearchBox)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_window_scale_live_switch_preserves_filter_and_recomputes_layout() {
    use thanksos_common_rs::monitor_scale::WindowScaleValue;
    let dir = env::temp_dir().join(format!("thanksos-clip-scale-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut store = ClipStore::open(dir.clone(), 50, 50, 32);
    let _ = store.add_text("hello per-monitor DPI");
    let mut te = TextEngine::new(None);
    let mut ws = WindowScale::detached(11, 2.0);
    let filter = "hello".to_string();
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws.apply(WindowScaleValue { pct, gen: 1, monitor: 1 }).expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        let lay = PopupLayout::build(
            &store,
            &filter,
            FilterTab::All,
            &mut te,
            ch.new,
            1080,
            true,
        );
        assert!(lay.width > 0 && lay.height > 0);
        assert_eq!(lay.cards.len(), 1);
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let code = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, root, pop_win, scale_cell.get())"));
    assert!(code.contains("win_scale.on_event(&conn, &ev)"));
    let _ = fs::remove_dir_all(&dir);
}
