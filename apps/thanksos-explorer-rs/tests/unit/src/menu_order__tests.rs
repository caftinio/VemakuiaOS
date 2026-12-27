// Tests moved from src/menu_order.rs (module `tests`). Compiled only in test builds.
use super::*;

fn sample_explorer_bg_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(i18n::t(MsgKey::View), vec![]),
        MenuItem::submenu(i18n::t(MsgKey::SortBy), vec![]),
        MenuItem::action("refresh", i18n::t(MsgKey::Refresh)),
        MenuItem::Separator,
        MenuItem::action("undo", i18n::tr("Undo")),
        MenuItem::action("redo", i18n::tr("Redo")),
        MenuItem::Separator,
        MenuItem::action("pin_current", i18n::tr("Pin to Fast Access")),
        MenuItem::action("map_current_as_drive", i18n::tr("Map as drive...")),
        MenuItem::Separator,
        MenuItem::action("paste", i18n::t(MsgKey::Paste)),
        MenuItem::action("paste_shortcut", i18n::tr("Paste shortcut")),
        MenuItem::action("open_terminal", i18n::tr("Open Terminal here")),
        MenuItem::Separator,
        MenuItem::submenu(i18n::tr("New"), vec![]),
        MenuItem::Separator,
        MenuItem::action("edit_menu:background", i18n::tr(TOOL_EDIT)),
        MenuItem::action("arrange_menu:background", i18n::tr(TOOL_ARRANGE)),
        MenuItem::Separator,
        MenuItem::action("props", i18n::t(MsgKey::Properties)),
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
fn test_explorer_reordering_preserves_natural_group_separators() {
    let raw = sample_explorer_bg_menu();
    let mut order = default_menu_keys(&raw);
    let idx = order.iter().position(|k| k == "Open Terminal here").unwrap();
    let moved = order.remove(idx);
    order.insert(0, moved);

    let arranged = apply_menu_order(raw, &order, &[], false);
    assert_clean_separators(&arranged);
    let sig = menu_signature(&arranged);
    assert_eq!(sig[0], "Open Terminal here");
    assert_eq!(sig[1], "---");
    assert_eq!(sig[2], "View");
    assert_eq!(sig[3], "Sort by");
    assert_eq!(sig[4], "Refresh");
    assert_eq!(sig[5], "---");
    assert_eq!(
        arranged.iter().filter(|m| matches!(m, MenuItem::Separator)).count(),
        7,
        "every natural group separator must survive reordering: {sig:?}"
    );
}

#[test]
fn test_explorer_hiding_one_item_preserves_separators_even_with_flat_order() {
    let raw = sample_explorer_bg_menu();
    let defaults = default_menu_keys(&raw);

    let with_empty_order = apply_menu_order(raw.clone(), &[], &["Paste shortcut".into()], false);
    let with_flat_order = apply_menu_order(raw, &defaults, &["Paste shortcut".into()], false);
    assert_clean_separators(&with_empty_order);
    assert_clean_separators(&with_flat_order);
    assert_eq!(menu_signature(&with_flat_order), menu_signature(&with_empty_order));
    assert_eq!(
        with_flat_order.iter().filter(|m| matches!(m, MenuItem::Separator)).count(),
        6
    );
}

#[test]
fn test_explorer_explicit_menu_sep_honored() {
    let raw = sample_explorer_bg_menu();
    let order = vec![
        "Properties".to_string(),
        "New".to_string(),
        MENU_SEP.to_string(),
        "Refresh".to_string(),
        "View".to_string(),
        "Sort by".to_string(),
        "Undo".to_string(),
        "Redo".to_string(),
        "Pin to Fast Access".to_string(),
        "Map as drive...".to_string(),
        "Paste".to_string(),
        "Paste shortcut".to_string(),
        "Open Terminal here".to_string(),
        TOOL_EDIT.to_string(),
        TOOL_ARRANGE.to_string(),
    ];
    let arranged = apply_menu_order(raw, &order, &[], false);
    assert_clean_separators(&arranged);
    let sig = menu_signature(&arranged);
    assert_eq!(&sig[..5], &["Properties", "New", "---", "Refresh", "View"]);
    assert_eq!(
        arranged.iter().filter(|m| matches!(m, MenuItem::Separator)).count(),
        1,
        "explicit MENU_SEP order must emit only its explicit separator(s): {sig:?}"
    );
}

#[test]
fn test_explorer_reset_and_all_hidden_recovery() {
    let raw = sample_explorer_bg_menu();
    let all_keys = default_menu_keys(&raw);

    // Reset (empty order + empty hidden) restores exact default items + separators
    let restored = apply_menu_order(raw.clone(), &[], &[], false);
    assert_eq!(menu_signature(&restored), menu_signature(&raw));

    // Hiding every item: Shift+right-click shows both Edit & Arrange tools
    let shifted = apply_menu_order(raw.clone(), &all_keys, &all_keys, true);
    let sig_shifted = menu_signature(&shifted);
    assert!(sig_shifted.contains(&TOOL_ARRANGE.to_string()));
    assert!(sig_shifted.contains(&TOOL_EDIT.to_string()));

    // Normal right-click when literally every item is hidden still recovers Arrange tool
    let fallback = apply_menu_order(raw, &all_keys, &all_keys, false);
    assert_eq!(menu_signature(&fallback), vec![TOOL_ARRANGE]);
}

#[ignore = "locale pack cut"]
#[test]
fn test_explorer_ukrainian_labels_canonicalize_and_preserve_separators() {
    let _lg = crate::test_locale_guard("uk");
    let raw_uk = sample_explorer_bg_menu();
    let defaults_uk = default_menu_keys(&raw_uk);
    for canon in [
        "View",
        "Sort by",
        "Refresh",
        "Paste",
        "Open Terminal here",
        "New",
        "Properties",
        TOOL_ARRANGE,
    ] {
        assert!(
            defaults_uk.iter().any(|k| k == canon),
            "expected canonical key '{canon}' in uk defaults: {defaults_uk:?}"
        );
    }

    // Move Properties to top and hide Paste shortcut under Ukrainian locale
    let mut order = defaults_uk.clone();
    let p_idx = order.iter().position(|k| k == "Properties").unwrap();
    let p = order.remove(p_idx);
    order.insert(0, p);

    let arranged_uk = apply_menu_order(raw_uk, &order, &["Paste shortcut".into()], false);
    assert_clean_separators(&arranged_uk);
    let sig = menu_signature(&arranged_uk);
    assert_eq!(sig[0], "Properties");
    assert_eq!(sig[1], "---");
    assert_eq!(sig[2], "View");
    assert!(!sig.iter().any(|k| k == "Paste shortcut"));
    assert_eq!(
        arranged_uk.iter().filter(|m| matches!(m, MenuItem::Separator)).count(),
        6
    );
}
