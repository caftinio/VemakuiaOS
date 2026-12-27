// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[ignore = "locale pack cut"]
#[test]
fn test_search_ui_ctrl_a_backspace_delete_replace_us_and_ukrainian() {
    let mut app = FlyoutApp::new(3840, 2160, 2.0, true, true);
    app.query = "settings display".into();
    app.cur = app.query_char_len();
    app.anchor = None;

    // 1. Ctrl+A (group0 'a' = 0x61 — layout-independent across US & Ukrainian!) -> Backspace clears all
    assert!(app.apply_box_edit_key(0x61, Some('ф'), true, false, false));
    assert_eq!(app.sel_range(), Some((0, 16)));
    assert!(app.apply_box_edit_key(XK_BACKSPACE, None, false, false, false));
    assert_eq!(app.query, "");
    assert_eq!(app.cur, 0);
    assert_eq!(app.sel_range(), None);

    // 2. Ukrainian text + Ctrl+A -> Delete clears all
    app.query = "пошук файлів".into();
    app.cur = app.query_char_len();
    assert!(app.apply_box_edit_key(0x61, Some('ф'), true, false, false));
    assert_eq!(app.sel_range(), Some((0, 12)));
    assert!(app.apply_box_edit_key(XK_DELETE, None, false, false, false));
    assert_eq!(app.query, "");

    // 3. Ctrl+A -> typing replaces selected text
    app.query = "old query".into();
    app.cur = app.query_char_len();
    assert!(app.apply_box_edit_key(0x61, None, true, false, false));
    assert!(app.apply_box_edit_key(b'n' as u32, Some('n'), false, false, false));
    assert_eq!(app.query, "n");
    assert_eq!(app.cur, 1);
    assert_eq!(app.sel_range(), None);

    // 4. Ctrl+Backspace deletes word, Ctrl+U clears line, Left/Right collapse selection
    app.query = "alpha beta".into();
    app.cur = app.query_char_len();
    assert!(app.apply_box_edit_key(XK_BACKSPACE, None, true, false, false));
    assert_eq!(app.query, "alpha ");
    assert!(app.apply_box_edit_key(0x61, None, true, false, false));
    assert!(app.apply_box_edit_key(XK_LEFT, None, false, false, false));
    assert_eq!(app.sel_range(), None);
    assert_eq!(app.cur, 0);
    assert!(app.apply_box_edit_key(0x75, Some('г'), true, false, false));
    assert_eq!(app.query, "");
}

#[test]
fn test_clean_pasted_query_drops_invisible_control_chars() {
    assert_eq!(clean_pasted_query("line one\nline two\tTAB"), "line one line two TAB");
    assert_eq!(clean_pasted_query("\r\n  звіт\u{0c}бюджет \n"), "звіт бюджет");
    assert_eq!(clean_pasted_query("\t\n"), "");
    assert_eq!(clean_pasted_query(&"x".repeat(500)).chars().count(), 300);
    assert!(!clean_pasted_query("a\u{7f}b\u{0}c").chars().any(char::is_control));
}

#[test]
fn test_ipc_query_is_one_line_and_capped() {
    // IPC / --query text keeps inner and trailing spaces but never control chars or huge input
    assert_eq!(sanitize_query("budget "), "budget ");
    assert_eq!(sanitize_query("a\tb\u{1b}[31m"), "a b [31m");
    assert_eq!(sanitize_query(&"ї".repeat(10_000)).chars().count(), MAX_QUERY_CHARS);
    assert_eq!(sanitize_query(""), "");
}

#[test]
fn test_click_activates_on_release_over_same_target_only() {
    let arm = PressArm { hit: HitKind::Row(3), key: Some("app:a".into()) };
    // Press + release on the same row with the same item -> activate
    assert!(release_completes_click(Some(&arm), Some(HitKind::Row(3)), Some("app:a")));
    // Drag away to another row / outside the window -> cancelled
    assert!(!release_completes_click(Some(&arm), Some(HitKind::Row(4)), Some("app:a")));
    assert!(!release_completes_click(Some(&arm), None, Some("app:a")));
    // Results refreshed between press and release: another item now sits at row 3
    assert!(!release_completes_click(Some(&arm), Some(HitKind::Row(3)), Some("app:b")));
    // Nothing armed (e.g. release after a tab click) -> nothing happens
    assert!(!release_completes_click(None, Some(HitKind::Row(3)), Some("app:a")));
    // Tiles and preview actions use the same rule; chevrons / tabs never arm
    let tile = PressArm { hit: HitKind::Tile(1, 2), key: Some("app:t".into()) };
    assert!(release_completes_click(Some(&tile), Some(HitKind::Tile(1, 2)), Some("app:t")));
    assert!(!release_completes_click(Some(&tile), Some(HitKind::Tile(1, 3)), Some("app:t")));
    let act = PressArm { hit: HitKind::Act(0), key: Some("file:/x".into()) };
    assert!(release_completes_click(Some(&act), Some(HitKind::Act(0)), Some("file:/x")));
    assert!(!release_completes_click(Some(&act), Some(HitKind::Act(1)), Some("file:/x")));
    let chev = PressArm { hit: HitKind::Chev(3), key: Some("app:a".into()) };
    assert!(!release_completes_click(Some(&chev), Some(HitKind::Chev(3)), Some("app:a")));
}

#[test]
    fn test_parse_pill_rect_valid_and_invalid() {
    assert_eq!(parse_pill_rect("108,2078,592,68"), Some((108, 2078, 592, 68)));
    assert_eq!(parse_pill_rect(" 108, 2078, 592, 68 "), Some((108, 2078, 592, 68)));
    assert_eq!(parse_pill_rect("108 2078 592 68"), Some((108, 2078, 592, 68)));
    assert_eq!(parse_pill_rect("-10,0,300,40"), Some((-10, 0, 300, 40)));
    assert_eq!(parse_pill_rect("108,2078,0,68"), None);
    assert_eq!(parse_pill_rect("108,2078,592,-4"), None);
    assert_eq!(parse_pill_rect("108,2078,592"), None);
    assert_eq!(parse_pill_rect("108,2078,abc,68"), None);
    assert_eq!(parse_pill_rect(""), None);
}

#[test]
fn test_pill_rect_layout_hides_duplicate_panel_box_and_keeps_input() {
    let mut app = FlyoutApp::new(3840, 2160, 2.0, true, true);
    // Plain Super+S / icon mode: pill_rect == None -> internal panel box IS shown
    app.pill_rect = None;
    app.choose_layout_and_place();
    assert!(app.has_panel_box());
    assert!(app.owns_input());
    let reg_normal = app.regions();
    assert!(reg_normal.box_rect.h > 0, "Normal Super+S must show internal search box");
    let normal_h = app.h;

    // Taskbar pill mode: pill_rect == Some(...) -> internal duplicate box is HIDDEN,
    // panel shrinks by box_h, input ownership stays ON, and root hit-testing works!
    app.pill_rect = Some((108, 2078, 592, 68));
    app.choose_layout_and_place();
    assert!(!app.has_panel_box());
    assert!(app.owns_input());
    let reg_pill = app.regions();
    assert_eq!(reg_pill.box_rect.h, 0, "Pill mode must hide duplicate panel search box");
    assert!(app.h < normal_h);
    assert!(app.pill_contains_root(108, 2078));
    assert!(app.pill_contains_root(108 + 591, 2078 + 67));
    assert!(!app.pill_contains_root(107, 2078));
    assert!(!app.pill_contains_root(108 + 592, 2078));
    assert!(!app.pill_contains_root(108, 2078 + 68));
}

fn test_locale_guard(lang: &str) -> std::sync::MutexGuard<'static, ()> {
    static LOCALE_MTX: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCALE_MTX.lock().unwrap_or_else(|e| e.into_inner());
    let _ = thanksos_common_rs::i18n::set_active_locale(lang);
    guard
}

#[ignore = "locale pack cut"]
#[test]
fn test_i18n_uk_search_ui_labels() {
    let _lg = test_locale_guard("uk");
    assert_eq!(i18n::tr("Type here to search"), "Введіть текст для пошуку");
    assert_eq!(i18n::tr("Best match"), "Найкращий збіг");
    assert_eq!(i18n::tr("Search the web"), "Шукати в інтернеті");
    assert_eq!(i18n::tr("More"), "Більше");
    assert_eq!(i18n::tr("Clear search history"), "Очистити історію пошуку");
    let _ = i18n::set_active_locale("en");
}

#[test]
fn test_grab_retry_and_poll_timeout_keep_zero_wakeups_when_hidden() {
    assert!(!needs_grab_retry(false, true, false, false));
    assert!(!needs_grab_retry(true, false, false, false));
    assert!(!needs_grab_retry(true, true, true, true));
    assert!(needs_grab_retry(true, true, false, true));
    assert!(needs_grab_retry(true, true, true, false));
    assert!(needs_grab_retry(true, true, false, false));

    // Hidden: poll blocks indefinitely (-1).
    assert_eq!(
        compute_poll_timeout_ms(false, false, true, false, Duration::ZERO, Duration::ZERO),
        -1
    );
    // Visible + missing grab: short bounded 15 ms retry window (5..=15 ms).
    let t = compute_poll_timeout_ms(
        false,
        true,
        true,
        true,
        Duration::from_millis(5),
        Duration::ZERO,
    );
    assert!((5..=15).contains(&t), "expected 5..=15 ms retry timeout, got {t}");
    // Visible + both grabs held: normal caret blink cadence (15..=530 ms).
    assert_eq!(
        compute_poll_timeout_ms(false, true, true, false, Duration::ZERO, Duration::ZERO),
        530
    );
}

#[test]
fn test_files_tab_reset_on_hide_and_fresh_install_recent_selection() {
    // 1. TABS includes ("files", "Files") so clicking "Other files" header switches tab cleanly.
    assert!(
        TABS.iter().any(|&(c, l)| c == "files" && l == "Files"),
        "TABS must include (\"files\", \"Files\")"
    );

    // 2. Fresh-install Home with empty Top apps + non-empty Recent selects the first Recent item (not -1)!
    let mut app = FlyoutApp::new(3840, 2160, 2.0, true, true);
    app.home = Some(HomeResponse {
        apps: Vec::new(),
        recent: vec![SearchItem {
            item_type: "file".into(),
            key: "file:/tmp/notes.txt".into(),
            name: "notes.txt".into(),
            path: "/tmp/notes.txt".into(),
            ..Default::default()
        }],
        searches: vec!["calc".into()],
    });
    app.relayout(None);
    assert!(app.sel >= 0, "fresh install with Recent items must select first Recent item");
    assert_eq!(
        app.selected_item().map(|i| i.key),
        Some("file:/tmp/notes.txt".to_string())
    );

    // 3. reset_on_hide() clears stale query, cursor, selection, results, and rows!
    app.query = "stale query".into();
    app.cur = 11;
    app.anchor = Some(0);
    app.cat = 2;
    app.res = Some(SearchResponse::default());
    app.reset_on_hide();
    assert!(app.query.is_empty());
    assert_eq!(app.cur, 0);
    assert_eq!(app.anchor, None);
    assert!(app.res.is_none());
    assert!(app.rows.is_empty());
    assert_eq!(app.sel, -1);
    assert_eq!(app.cat, 0);
}

#[ignore = "locale pack cut"]
#[test]
fn test_box_mouse_click_double_word_triple_all_and_shift_extend() {
    let mut app = FlyoutApp::new(3840, 2160, 2.0, true, true);
    app.query = "привіт world_42 test".into();
    let t0 = Instant::now();

    // 1x click inside "world_42" (char index 9 -> 'r') places caret and arms drag
    app.handle_box_mouse_press(9, 100, false, t0);
    assert_eq!(app.cur, 9);
    assert_eq!(app.sel_range(), None);
    assert!(app.dragging_box);

    // 2x click within 400ms selects the word "world_42" (chars 7..15)
    app.handle_box_mouse_press(9, 101, false, t0 + Duration::from_millis(120));
    assert_eq!(app.sel_range(), Some((7, 15)));
    assert!(!app.dragging_box);

    // 3x click within 400ms selects all (chars 0..20)
    app.handle_box_mouse_press(9, 101, false, t0 + Duration::from_millis(240));
    assert_eq!(app.sel_range(), Some((0, 20)));
    assert!(!app.dragging_box);

    // 1x click after timeout inside Ukrainian word "привіт" (char 2)
    let t1 = t0 + Duration::from_millis(900);
    app.handle_box_mouse_press(2, 30, false, t1);
    assert_eq!(app.cur, 2);
    assert_eq!(app.sel_range(), None);

    // 2x click selects Ukrainian word "привіт" (chars 0..6)
    app.handle_box_mouse_press(2, 30, false, t1 + Duration::from_millis(100));
    assert_eq!(app.sel_range(), Some((0, 6)));

    // Single click at char 3, then Shift+click at char 12 extends selection 3..12
    let t2 = t1 + Duration::from_millis(900);
    app.handle_box_mouse_press(3, 40, false, t2);
    app.anchor = None; // simulate release without drag
    app.handle_box_mouse_press(12, 120, true, t2 + Duration::from_millis(100));
    assert_eq!(app.sel_range(), Some((3, 12)));
    assert_eq!(app.cur, 12);

    // Shift+click backward to char 1 keeps anchor at 3 -> selection 1..3
    app.handle_box_mouse_press(1, 10, true, t2 + Duration::from_millis(200));
    assert_eq!(app.sel_range(), Some((1, 3)));
    assert_eq!(app.cur, 1);
}
