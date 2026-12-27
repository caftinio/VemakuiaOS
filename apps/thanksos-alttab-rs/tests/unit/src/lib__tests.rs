// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Core keymap `us,ua` (8 columns: G1L1 G1L2 G2L1 G2L2 G1L3 G1L4 G2L3 G2L4), keycodes 8..:
/// 10 = `1 ! 1 !`, 38 = `a A ф Ф`, 42 = `g G п П` + AltGr `ґ Ґ` in group 2, 23 = Tab,
/// 50 = `ы` / `э` legacy keysyms (must never type), 65 = space.
fn us_ua_keymap() -> CoreKeymap {
    let per = 8usize;
    let mut syms = vec![0u32; per * 70];
    let mut set = |kc: usize, cols: &[u32]| {
        let base = (kc - 8) * per;
        syms[base..base + cols.len()].copy_from_slice(cols);
    };
    set(10, &[0x31, 0x21, 0x31, 0x21]);
    set(38, &[0x61, 0x41, 0x06c6, 0x06e6]);
    set(42, &[0x67, 0x47, 0x06d0, 0x06f0, 0, 0, 0x06ad, 0x06bd]);
    set(23, &[0xff09, 0xfe20]);
    set(50, &[0x06d9, 0x06f9, 0x06dc, 0x06fc]);
    set(65, &[0x20, 0x20]);
    CoreKeymap::from_parts(8, per, syms)
}

#[test]
fn task_view_rename_types_the_active_layout_with_altgr_and_caps() {
    const SHIFT: u16 = 1;
    const LOCK: u16 = 2;
    const MOD5: u16 = 0x80;
    const G2: u16 = 1 << 13;
    let map = us_ua_keymap();
    let d = |kc, st| decode_tv_char(&map, MOD5, kc, st);
    assert_eq!(d(38, 0), Some('a'));
    assert_eq!(d(38, SHIFT), Some('A'));
    // Ukrainian group (bits 13-14, only reported to an XKB-aware client).
    assert_eq!(d(38, G2), Some('ф'));
    assert_eq!(d(38, G2 | SHIFT), Some('Ф'));
    assert_eq!(d(38, G2 | LOCK), Some('Ф'));
    assert_eq!(d(38, G2 | LOCK | SHIFT), Some('ф'));
    assert_eq!(d(42, G2), Some('п'));
    // AltGr + г → ґ, Shift + AltGr + г → Ґ (the old decoder ignored AltGr).
    assert_eq!(d(42, G2 | MOD5), Some('ґ'));
    assert_eq!(d(42, G2 | MOD5 | SHIFT), Some('Ґ'));
    // Caps Lock leaves digits / punctuation alone.
    assert_eq!(d(10, LOCK), Some('1'));
    assert_eq!(d(10, SHIFT), Some('!'));
    assert_eq!(d(65, 0), Some(' '));
}

#[test]
fn task_view_rename_ignores_function_keys_unknown_codes_and_non_ukrainian_letters() {
    let map = us_ua_keymap();
    assert_eq!(decode_tv_char(&map, 0x80, 23, 0), None, "Tab");
    assert_eq!(decode_tv_char(&map, 0x80, 23, 1), None, "ISO_Left_Tab");
    assert_eq!(decode_tv_char(&map, 0x80, 0, 0), None, "below min keycode");
    assert_eq!(decode_tv_char(&map, 0x80, 255, 0), None, "past the table");
    assert_eq!(decode_tv_char(&map, 0x80, 69, 0), None, "unmapped key");
    // Legacy Cyrillic keysyms outside the Ukrainian alphabet never type.
    assert_eq!(decode_tv_char(&map, 0x80, 50, 0), None);
    assert_eq!(decode_tv_char(&map, 0x80, 50, 1), None);
    assert_eq!(decode_tv_char(&map, 0x80, 50, 1 << 13), None);
    // An empty keymap (server refused GetKeyboardMapping) types nothing and never panics.
    let empty = CoreKeymap::default();
    assert_eq!(decode_tv_char(&empty, 0, 38, 0), None);
}

#[test]
fn hot_close_glyph_stays_readable_on_red_in_every_palette() {
    fn lum((r, g, b): (u8, u8, u8)) -> f64 {
        let ch = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
    }
    fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    for pal in [&crate::layout::ALT_TAB_DARK, &crate::layout::TASKVIEW_DARK, &crate::layout::TASKVIEW_LIGHT] {
        assert!(contrast(pal.close_x_hot, pal.close_hot) >= 4.5);
        assert!(contrast(pal.close_x_hot, pal.close_hot) >= contrast(pal.close_x, pal.close_hot) - 0.01);
        assert!(contrast(pal.text, pal.bg) >= 7.0);
        assert!(contrast(pal.dim, pal.bg) >= 4.5);
    }
}

#[test]
fn closing_a_focused_popup_hands_focus_back_to_the_previous_window() {
    let (root, pwin, prev) = (0x100, 0x2000001, 0x400012);
    // QA repro: Task View / sticky Alt+Tab took focus; Esc left the desktop unfocused.
    assert!(should_restore_focus(prev, pwin, pwin, root));
    // An activation already moved focus elsewhere: leave it alone.
    assert!(!should_restore_focus(prev, 0x600012, pwin, root));
    // Nothing real to go back to.
    for bad in [0, 1, root, pwin] {
        assert!(!should_restore_focus(bad, pwin, pwin, root), "prev={bad:#x}");
    }
}

#[test]
fn hover_follows_the_card_that_slides_under_the_pointer_after_a_close() {
    let sizes = [(1200, 800), (400, 300), (1200, 800)];
    let layout = compute_layout(&sizes, 1920, 1080, 180);
    let now = Instant::now();
    let mut at = AltTabState {
        wins: Vec::new(),
        layout,
        workarea: (0, 0, 3840, 2160),
        sel: 0,
        sticky: false,
        shown: true,
        hover: Some(1),
        hover_close: true,
        pressed: None,
        origin_x: 500,
        origin_y: 700,
        opened_at: now,
        show_at: now,
        snap: None,
        pending_thumbs: Vec::new(),
    };
    let scale = 2.0;
    // Pointer (root coords) over the middle of tile 0's picture, not on its close button.
    let t0 = at.layout.tiles[0].clone();
    let rx = at.origin_x + (t0.tx + t0.tw / 2) * 2;
    let ry = at.origin_y + (t0.ty + t0.th / 2) * 2;
    assert!(alttab_rehover(&mut at, rx, ry, scale));
    assert_eq!((at.hover, at.hover_close), (Some(0), false));
    // Same position again: no change reported.
    assert!(!alttab_rehover(&mut at, rx, ry, scale));
    // The popup re-centred (origin moved): window-relative coords would be stale, root
    // coords minus the new origin are not. Pointer now outside every card.
    at.origin_x += 4000;
    assert!(alttab_rehover(&mut at, rx, ry, scale));
    assert_eq!((at.hover, at.hover_close), (None, false));
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|v| (*v).to_string()).collect()
}

#[test]
fn test_parse_standalone_oneshot_variants() {
    assert_eq!(parse_standalone_oneshot(&s(&[])), None);
    assert_eq!(parse_standalone_oneshot(&s(&["--standalone"])), None);
    assert_eq!(parse_standalone_oneshot(&s(&["--taskview"])), None);
    assert_eq!(
        parse_standalone_oneshot(&s(&["--standalone", "--taskview"])),
        Some(Ok(OneShotKind::TaskView))
    );
    assert_eq!(
        parse_standalone_oneshot(&s(&["--taskview", "--standalone"])),
        Some(Ok(OneShotKind::TaskView))
    );
    assert_eq!(
        parse_standalone_oneshot(&s(&["--standalone", "--show"])),
        Some(Ok(OneShotKind::ShowSticky))
    );
    assert_eq!(
        parse_standalone_oneshot(&s(&["--standalone", "--sticky"])),
        Some(Ok(OneShotKind::ShowSticky))
    );
    assert_eq!(
        parse_standalone_oneshot(&s(&["--sticky", "--standalone"])),
        Some(Ok(OneShotKind::ShowSticky))
    );
    assert_eq!(
        parse_standalone_oneshot(&s(&["--standalone", "--unknown"])),
        Some(Err("--unknown".to_string()))
    );
}

#[test]
fn test_taskview_window_context_menu_builder() {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev_loc = i18n::active_locale();
    i18n::set_active_locale("en").unwrap();

    let win = WinInfo {
        xid: 100,
        frame: 101,
        title: "Editor".into(),
        wm_class: "editor".into(),
        wm_instance: "editor".into(),
        app_hint: "".into(),
        desktop: 0,
        minimized: false,
        fullscreen: false,
        bypass: false,
        mapped: true,
        w: 800,
        h: 600,
        geom_x: 0,
        geom_y: 0,
    };
    let labels = vec!["Desktop 1".to_string(), "Work".to_string()];
    let menu = build_tv_window_menu(&win, &labels);
    let ids: Vec<&str> = menu
        .iter()
        .filter_map(|m| match m {
            MenuItem::Action { id, .. } => Some(id.as_str()),
            MenuItem::Submenu { label, .. } => Some(label.as_str()),
            MenuItem::Separator => None,
        })
        .collect();
    assert_eq!(
        ids,
        vec!["snap:left", "snap:right", "Move to", "all_desktops", "close"]
    );
    // Verify Move to submenu contains Desktop 1 (disabled), Work (enabled), and New desktop
    let Some(MenuItem::Submenu { items: sub, .. }) = menu.get(2) else {
        panic!("expected Move to submenu");
    };
    let sub_ids: Vec<(&str, bool)> = sub
        .iter()
        .filter_map(|m| match m {
            MenuItem::Action { id, enabled, .. } => Some((id.as_str(), *enabled)),
            _ => None,
        })
        .collect();
    assert_eq!(
        sub_ids,
        vec![("move:0", false), ("move:1", true), ("move:new", true)]
    );

    // Verify ALL_DESKTOPS sets Check mark
    let mut sticky_win = win.clone();
    sticky_win.desktop = ALL_DESKTOPS;
    let menu2 = build_tv_window_menu(&sticky_win, &labels);
    let all_mark = menu2
        .iter()
        .find_map(|m| match m {
            MenuItem::Action { id, mark, .. } if id == "all_desktops" => Some(mark.clone()),
            _ => None,
        })
        .expect("all_desktops item");
    assert_eq!(all_mark, MenuMark::Check);

    // Verify Ukrainian translations for menu labels while preserving IDs
    i18n::set_active_locale("uk").unwrap();
    let uk_menu = build_tv_window_menu(&win, &labels);
    let uk_labels: Vec<&str> = uk_menu
        .iter()
        .filter_map(|m| match m {
            MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => {
                Some(label.as_str())
            }
            MenuItem::Separator => None,
        })
        .collect();
    assert_eq!(
        uk_labels,
        vec![
            "Прикріпити ліворуч",
            "Прикріпити праворуч",
            "Перемістити в",
            "Показувати на всіх стільницях",
            "Закрити",
        ]
    );
    let uk_desk_menu = build_tv_desktop_menu(2);
    let uk_desk_labels: Vec<&str> = uk_desk_menu
        .iter()
        .filter_map(|m| match m {
            MenuItem::Action { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(uk_desk_labels, vec!["Перейменувати", "Закрити"]);

    let _ = i18n::set_active_locale(&prev_loc);
}

#[test]
fn test_desktop_names_ewmh_encoding_and_drag_target_resolution() {
    let encoded = windows::encode_desktop_names(&[
        "Desktop 1".into(),
        "Робота".into(),
        "Media".into(),
    ]);
    assert_eq!(encoded, b"Desktop 1\0\xD0\xA0\xD0\xBE\xD0\xB1\xD0\xBE\xD1\x82\xD0\xB0\0Media\0");

    let lay = compute_taskview_layout(&[(1200, 800)], 1920, 1040, 1920, 1080, 2, 72);
    // Pointer over "+ New desktop"
    assert_eq!(
        resolve_tv_drag_target(&lay, lay.new_box.0 + 10, lay.new_box.1 + 10),
        Some(TvDragTarget::NewDesktop)
    );
    // Pointer over Desktop 2 thumbnail
    let d1 = &lay.desk_tiles[1];
    assert_eq!(
        resolve_tv_drag_target(&lay, d1.x + 20, d1.y + 20),
        Some(TvDragTarget::Desktop(1))
    );
    // Pointer in open grid area -> None
    assert_eq!(resolve_tv_drag_target(&lay, 960, lay.strip_h + 200), None);
}

#[test]
fn test_cli_start_and_restart_parsing() {
    assert_eq!(parse_cli_action(&s(&["--start"])), AltTabCliAction::Start);
    assert_eq!(
        parse_cli_action(&s(&["--restart"])),
        AltTabCliAction::Restart
    );
    assert_eq!(
        parse_cli_action(&s(&["--taskview"])),
        AltTabCliAction::TaskView
    );
    assert_eq!(
        parse_cli_action(&s(&["--standalone", "--taskview"])),
        AltTabCliAction::StandaloneOneShot(OneShotKind::TaskView)
    );
}
