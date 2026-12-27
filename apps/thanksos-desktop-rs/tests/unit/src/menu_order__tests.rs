// Tests moved from src/menu_order.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_reorder_row_drag_drop_indices() {
    let mk = || {
        vec![
            ("A".to_string(), true),
            ("B".to_string(), true),
            ("C".to_string(), false),
            ("D".to_string(), true),
        ]
    };

    let mut r = mk();
    assert_eq!(reorder_row(&mut r, 0, 2), Some(1));
    assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["B", "A", "C", "D"]);

    let mut r = mk();
    assert_eq!(reorder_row(&mut r, 0, 4), Some(3));
    assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["B", "C", "D", "A"]);

    let mut r = mk();
    assert_eq!(reorder_row(&mut r, 2, 0), Some(0));
    assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["C", "A", "B", "D"]);
    assert!(!r[0].1, "visibility flag must move with dragged row");

    // No-op drops onto own slot boundaries
    let mut r = mk();
    assert_eq!(reorder_row(&mut r, 1, 1), None);
    assert_eq!(reorder_row(&mut r, 1, 2), None);
}

#[test]
fn test_arranger_placement_clamped_inside_workarea_at_100_and_200_scale() {
    // 100% scale on 1920x1080 with 40px bottom taskbar
    let wa_100 = x11::Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let (x1, y1, w1, h1) = compute_arranger_placement(wa_100, 1.0);
    assert_eq!((w1, h1), (480, 500));
    assert!(x1 >= wa_100.x && x1 >= 0, "100% x must not be negative: {x1}");
    assert!(y1 >= wa_100.y && y1 >= 0, "100% y must not be negative: {y1}");
    assert!(x1 + w1 as i32 <= wa_100.x + wa_100.width);
    assert!(y1 + h1 as i32 <= wa_100.y + wa_100.height);

    // 200% HiDPI on 4K 3840x2160 with 80px bottom taskbar
    let wa_200 = x11::Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2080,
    };
    let (x2, y2, w2, h2) = compute_arranger_placement(wa_200, 2.0);
    assert_eq!((w2, h2), (960, 1000));
    assert!(x2 >= wa_200.x && x2 >= 0, "200% x must not be negative: {x2}");
    assert!(y2 >= wa_200.y && y2 >= 0, "200% y must not be negative: {y2}");
    assert!(x2 + w2 as i32 <= wa_200.x + wa_200.width);
    assert!(y2 + h2 as i32 <= wa_200.y + wa_200.height);

    // Tight viewport at 200% (800x700 < 960x1000): old (screen_w - w_req)/2 gave negative X!
    let wa_tight = x11::Rect {
        x: 0,
        y: 0,
        width: 800,
        height: 700,
    };
    let (xt, yt, wt, ht) = compute_arranger_placement(wa_tight, 2.0);
    assert!(xt >= 0, "tight 200% x must never be negative: {xt}");
    assert!(yt >= 0, "tight 200% y must never be negative: {yt}");
    assert!(xt + wt as i32 <= wa_tight.width);
    assert!(yt + ht as i32 <= wa_tight.height);

    // Left-docked taskbar / offset monitor workarea at 200%
    let wa_offset = x11::Rect {
        x: 80,
        y: 0,
        width: 3760,
        height: 2160,
    };
    let (xo, yo, wo, ho) = compute_arranger_placement(wa_offset, 2.0);
    assert!(xo >= wa_offset.x, "offset x must stay >= wa.x: {xo}");
    assert!(yo >= wa_offset.y);
    assert!(xo + wo as i32 <= wa_offset.x + wa_offset.width);
    assert!(yo + ho as i32 <= wa_offset.y + wa_offset.height);

    // Post-map WM drift clamp: negative X or off-right coordinates snap back inside workarea.
    let (cx, cy, _, _) = clamp_outer_to_workarea(wa_200, -48, -24, 960, 1000, 32, 72);
    assert_eq!((cx, cy), (0, 0));
    let (rx, ry, _, _) = clamp_outer_to_workarea(wa_100, 5000, 3000, 480, 500, 16, 36);
    assert_eq!(rx, 1920 - 480 - 16);
    assert_eq!(ry, 1040 - 500 - 36);
}

fn sample_desktop_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(i18n::tr("View"), vec![]),
        MenuItem::submenu(i18n::tr("Sort by"), vec![]),
        MenuItem::action("refresh", i18n::tr("Refresh")),
        MenuItem::Separator,
        MenuItem::action("paste", i18n::tr("Paste")),
        MenuItem::action("paste_shortcut", i18n::tr("Paste shortcut")),
        MenuItem::Separator,
        MenuItem::action("undo", i18n::tr("Undo")),
        MenuItem::action("redo", i18n::tr("Redo")),
        MenuItem::Separator,
        MenuItem::action("terminal", i18n::tr("Open in Terminal")),
        MenuItem::action("arrange_menu", i18n::tr(TOOL_ARRANGE)),
        MenuItem::Separator,
        MenuItem::action("gpu_driver_settings", i18n::tr("Graphics Driver Settings")),
        MenuItem::action("gpu_tuning", i18n::tr("GPU Tuning")),
        MenuItem::Separator,
        MenuItem::submenu(i18n::tr("New"), vec![]),
        MenuItem::Separator,
        MenuItem::action("display", i18n::tr("Display settings")),
        MenuItem::action("personalize", i18n::t(MsgKey::Personalize)),
    ]
}

fn menu_signature(items: &[MenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|it| match it {
            MenuItem::Separator => MENU_SEP.to_string(),
            _ => menu_item_key(it).unwrap_or_default(),
        })
        .collect()
}

fn assert_clean_separators(items: &[MenuItem]) {
    assert!(!matches!(items.first(), Some(MenuItem::Separator)), "leading separator");
    assert!(!matches!(items.last(), Some(MenuItem::Separator)), "trailing separator");
    for pair in items.windows(2) {
        assert!(
            !(matches!(pair[0], MenuItem::Separator) && matches!(pair[1], MenuItem::Separator)),
            "consecutive separators"
        );
    }
}

#[test]
fn test_reordering_preserves_natural_group_separators() {
    let raw = sample_desktop_menu();
    let mut order = default_menu_keys(&raw);
    // Move "Open in Terminal" to the very top (no explicit MENU_SEP in order!)
    let idx = order.iter().position(|k| k == "Open in Terminal").unwrap();
    let moved = order.remove(idx);
    order.insert(0, moved);

    let arranged = apply_menu_order(raw, &order, &[], false);
    assert_clean_separators(&arranged);
    let sig = menu_signature(&arranged);
    assert_eq!(
        sig,
        vec![
            "Open in Terminal",
            "---",
            "View",
            "Sort by",
            "Refresh",
            "---",
            "Paste",
            "Paste shortcut",
            "---",
            "Undo",
            "Redo",
            "---",
            "Arrange this menu...",
            "---",
            "Graphics Driver Settings",
            "GPU Tuning",
            "---",
            "New",
            "---",
            "Display settings",
            "Personalize",
        ]
    );
}

#[test]
fn test_hiding_one_item_preserves_all_remaining_separators_with_and_without_order() {
    let raw = sample_desktop_menu();
    let defaults = default_menu_keys(&raw);

    // 1. Hiding without reordering keeps `order` empty via build_arranger_outcome
    let rows: Vec<(String, bool)> = defaults
        .iter()
        .map(|k| (k.clone(), k != "Paste"))
        .collect();
    let outcome = build_arranger_outcome(&rows, &defaults, false);
    assert!(outcome.order.is_empty(), "unchanged order must stay empty");
    assert_eq!(outcome.hidden, vec!["Paste".to_string()]);
    assert!(!outcome.reset_default);

    let arranged_empty_order = apply_menu_order(raw.clone(), &outcome.order, &outcome.hidden, false);
    assert_clean_separators(&arranged_empty_order);

    // 2. Even with a pre-existing flat `order` (from older saved JSON without MENU_SEP),
    //    every natural separator MUST stay intact!
    let arranged_flat_order = apply_menu_order(raw, &defaults, &["Paste".to_string()], false);
    assert_clean_separators(&arranged_flat_order);
    assert_eq!(menu_signature(&arranged_flat_order), menu_signature(&arranged_empty_order));
    let sep_count = arranged_flat_order
        .iter()
        .filter(|it| matches!(it, MenuItem::Separator))
        .count();
    assert_eq!(sep_count, 6, "all 6 group separators must survive hiding 1 item");
}

#[test]
fn test_explicit_menu_sep_still_works_identically() {
    let raw = sample_desktop_menu();
    // Full order with a single explicit MENU_SEP between Display settings and Refresh:
    // explicit MENU_SEP controls separator placement directly.
    let order = vec![
        "Personalize".to_string(),
        "Display settings".to_string(),
        MENU_SEP.to_string(),
        "Refresh".to_string(),
        "View".to_string(),
        "Sort by".to_string(),
        "Paste".to_string(),
        "Paste shortcut".to_string(),
        "Undo".to_string(),
        "Redo".to_string(),
        "Open in Terminal".to_string(),
        TOOL_ARRANGE.to_string(),
        "Graphics Driver Settings".to_string(),
        "GPU Tuning".to_string(),
        "New".to_string(),
    ];
    let arranged = apply_menu_order(raw, &order, &[], false);
    assert_clean_separators(&arranged);
    let sig = menu_signature(&arranged);
    assert_eq!(&sig[..5], &["Personalize", "Display settings", "---", "Refresh", "View"]);
    assert_eq!(
        arranged.iter().filter(|m| matches!(m, MenuItem::Separator)).count(),
        1,
        "explicit MENU_SEP order must emit only its explicit separator(s): {sig:?}"
    );
}

#[test]
fn test_reset_default_restores_all_items_and_separators() {
    let raw = sample_desktop_menu();
    let defaults = default_menu_keys(&raw);
    let rows: Vec<(String, bool)> = defaults.iter().map(|k| (k.clone(), true)).collect();
    let reset = build_arranger_outcome(&rows, &defaults, true);
    assert!(reset.reset_default);
    assert!(reset.order.is_empty());
    assert!(reset.hidden.is_empty());

    let restored = apply_menu_order(raw.clone(), &reset.order, &reset.hidden, false);
    assert_eq!(menu_signature(&restored), menu_signature(&raw));
}

#[test]
fn test_hiding_all_items_never_locks_out_user() {
    let raw = sample_desktop_menu();
    let all_keys = default_menu_keys(&raw);

    // Shift+right-click (show_tools = true) MUST show Arrange this menu...
    let shifted = apply_menu_order(raw.clone(), &all_keys, &all_keys, true);
    assert_eq!(menu_signature(&shifted), vec![TOOL_ARRANGE]);

    // Even normal right-click when EVERY item is hidden falls back to Arrange this menu...
    let fallback = apply_menu_order(raw, &all_keys, &all_keys, false);
    assert_eq!(menu_signature(&fallback), vec![TOOL_ARRANGE]);
}

#[ignore = "locale pack cut"]
#[test]
fn test_ukrainian_labels_round_trip_with_separators_intact() {
    let _lg = crate::LocaleTestGuard::set("uk");
    let raw_uk = sample_desktop_menu();
    let defaults_uk = default_menu_keys(&raw_uk);
    assert!(defaults_uk.iter().any(|k| k == "View"));
    assert!(defaults_uk.iter().any(|k| k == "Display settings"));
    assert!(defaults_uk.iter().any(|k| k == "Personalize"));
    assert!(defaults_uk.iter().any(|k| k == TOOL_ARRANGE));

    // Reorder under Ukrainian locale (Personalize first, hide Paste shortcut)
    let mut custom_order = defaults_uk.clone();
    let p_idx = custom_order.iter().position(|k| k == "Personalize").unwrap();
    let p = custom_order.remove(p_idx);
    custom_order.insert(0, p);
    let hidden = vec!["Paste shortcut".to_string()];

    let arranged_uk = apply_menu_order(raw_uk, &custom_order, &hidden, false);
    assert_clean_separators(&arranged_uk);
    let sig_uk = menu_signature(&arranged_uk);
    assert_eq!(sig_uk[0], "Personalize");
    assert_eq!(sig_uk[1], "---");
    assert_eq!(sig_uk[2], "View");
    assert!(!sig_uk.iter().any(|k| k == "Paste shortcut"));
    assert!(
        arranged_uk.iter().filter(|m| matches!(m, MenuItem::Separator)).count() >= 6,
        "separators vanished under Ukrainian locale: {sig_uk:?}"
    );
}

#[test]
fn test_menu_order_scrollbar_thumb_drag_and_track_jump() {
    for scale in [1.0f32, 1.5, 2.0] {
        let t1 = sp(1, scale).max(1);
        assert!(menu_order_scrollbar(14, 60, 300, 280, t1, 10, 10, 0, scale).is_none());
        let sb = menu_order_scrollbar(14, 60, 300, 280, t1, 8, 20, 0, scale).expect("scrollbar");
        assert_eq!(sb.max_scroll, 12);
        let (grab, jumped) = sb.on_press(sb.track_x + 1, sb.thumb_y + 2).expect("thumb press");
        assert_eq!(jumped, None);
        assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 30, grab), 12);
        assert_eq!(sb.drag_scroll(sb.track_y - 30, grab), 0);
        let (_, jumped2) = sb.on_press(sb.hit_x + 1, sb.track_y + sb.track_h - 2).expect("track press");
        assert!(jumped2.unwrap() >= 6);
    }
}
