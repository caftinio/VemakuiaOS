// Tests moved from src/catalog.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::sysdata::load_hardware_info;

#[test]
fn fast_refresh_rates_find_the_display_pages() {
    let hw = crate::sysdata::HardwareInfo::default();
    for q in ["360hz", "540hz", "1000hz", "1000"] {
        let hits = search_catalog_in("en", q, &hw, 30);
        for page in ["display", "advanced-display"] {
            assert!(hits.iter().any(|h| h.page_id == page), "{q} finds {page}");
        }
    }
}

#[test]
fn test_esports_mouse_lab_is_linked_from_mouse_and_gaming_latency() {
    let hw = crate::sysdata::HardwareInfo::default();
    for page in ["mouse", "gaming-latency"] {
        let items = build_page_items(page, &hw);
        let link = items
            .iter()
            .find(|i| i.label == ESPORTS_LAB_TITLE)
            .unwrap_or_else(|| panic!("{page} links the lab"));
        let ItemKind::Link { action: ItemAction::Spawn(prog, args) } = &link.kind else {
            panic!("{page}: the lab is a spawn link");
        };
        assert_eq!(*prog, "thanksos-settings");
        assert_eq!(*args, &["--mouse-properties", "--tab", "esports"]);
    }
    assert_eq!(ESPORTS_LAB_TITLE, "Esports Pro Mouse Lab (Polling Rate, Flatness & Accel Spotter)");
    let hits = search_catalog("polling rate", &hw, 10);
    assert!(!hits.is_empty(), "the lab is searchable");
}

#[test]
#[test]
#[ignore = "alttab_live removed"]
fn test_visual_effects_is_a_compositor_free_hub() {
    let hw = crate::sysdata::HardwareInfo::default();
    let page = find_page("visual-effects").expect("visual effects page");
    let mut texts = vec![page.keywords.to_string()];
    for id in ["visual-effects", "keyboard-shortcuts"] {
        for i in build_page_items(id, &hw) {
            texts.extend([i.label, i.desc, i.keywords].map(str::to_lowercase));
            if let ItemKind::Value { text } = &i.kind {
                texts.push(text.to_lowercase());
            }
        }
    }
    for t in &texts {
        for word in ["compositor", "compositing", "f12", "glass"] {
            assert!(!t.contains(word), "{word:?} is offered in {t:?}");
        }
    }

    let items = build_page_items("visual-effects", &hw);
    for (key, file, setting) in [
        ("vfx.window_physics", "config.json", "window_physics"),
        ("vfx.corners", "config.json", "corner_radius"),
        ("vfx.button_style", "config.json", "button_style"),
        ("vfx.accent_border", "config.json", "accent_border"),
        ("vfx.alttab_live", "config.json", "live"),
    ] {
        let b = match &item(&items, key).kind {
            ItemKind::Choice { binding, .. } | ItemKind::Toggle { binding } => binding,
            _ => panic!("{key} is a working control"),
        };
        assert_eq!((b.file, b.key), (file, setting), "{key}");
    }
    assert!(matches!(&item(&items, "vfx.alttab_live").kind, ItemKind::Toggle { binding } if binding.app == "alttab"));
    for (key, to) in [
        ("vfx.background", "background"),
        ("vfx.fonts", "fonts"),
        ("vfx.frames", "window-frames"),
        ("vfx.multitasking", "multitasking"),
    ] {
        assert!(matches!(item(&items, key).kind, ItemKind::Link { action: ItemAction::OpenPage(p) } if p == to), "{key}");
        assert!(find_page(to).is_some(), "{to} exists");
    }
    for q in ["window physics", "rounded corners", "alt tab live"] {
        assert!(search_catalog(q, &hw, 50).iter().any(|h| h.page_id == "visual-effects"), "{q:?}");
    }
}

#[test]
fn test_usb_page_sits_next_to_mouse_and_is_linked_from_mouse_and_latency() {
    let p = find_page("usb").expect("usb page");
    assert_eq!((p.cat_id, p.title, p.icon, p.hidden_in_nav), ("devices", "USB", "settings-devices", false));
    for alias in ["usb-ports", "usb-poller", "usb-topology", "devices-usb"] {
        assert_eq!(find_page(alias).map(|p| p.id), Some("usb"), "{alias}");
    }
    let dev: Vec<&str> = PAGES.iter().filter(|p| p.cat_id == "devices").map(|p| p.id).collect();
    let at = dev.iter().position(|id| *id == "usb").unwrap();
    assert!(dev[at - 1] == "touchpad" || dev[at - 1] == "mouse", "between Mouse / Touchpad and AutoPlay");
    assert_eq!(dev[at + 1], "autoplay");
    assert!(pages_in_category("devices").iter().any(|p| p.id == "usb"), "always in the nav");

    let hw = crate::sysdata::HardwareInfo::default();
    for (page, key, label) in [("mouse", "mouse.usb", USB_LINK_MOUSE), ("gaming-latency", "lat.usb", USB_LINK_LATENCY)] {
        let items = build_page_items(page, &hw);
        let link = item(&items, key);
        assert_eq!(link.label, label);
        assert!(matches!(link.kind, ItemKind::Link { action: ItemAction::OpenPage("usb") }), "{page} opens usb in-app");
    }
    let items = build_page_items("usb", &hw);
    assert!(matches!(item(&items, "usb.live").kind, ItemKind::Custom { kind: CustomKind::UsbTopologyLive }));
    for q in ["usb ports", "xhci", "cpu direct", "binterval", "autosuspend", "chipset"] {
        let hits = search_catalog(q, &hw, 50);
        assert!(hits.iter().any(|h| h.page_id == "usb"), "{q:?} finds the USB page");
    }
}

#[test]
fn test_laptop_page_is_in_system_after_battery_and_searchable() {
    let p = find_page("laptop").expect("laptop page");
    assert_eq!((p.cat_id, p.title, p.hidden_in_nav), ("system", "Laptop", false));
    assert_eq!(find_page("laptop-tuning").map(|p| p.id), Some("laptop"));
    let sys: Vec<&str> = PAGES.iter().filter(|p| p.cat_id == "system").map(|p| p.id).collect();
    let bat = sys.iter().position(|id| *id == "batterysaver").unwrap();
    assert_eq!(sys[bat + 1], "laptop", "right after Battery");
    let hw = crate::sysdata::HardwareInfo::default();
    for q in ["rapl", "psr", "fan", "freeze", "charge limit", "thermald", "fn lock"] {
        let hits = search_catalog_in_filtered("en", q, &hw, 50, true);
        assert!(hits.iter().any(|h| h.page_id == "laptop"), "{q:?} finds the Laptop page when shown");
    }
    if !crate::sys_backends::is_laptop() {
        let hits = search_catalog("rapl", &hw, 20);
        assert!(!hits.iter().any(|h| h.page_id == "laptop"), "desktop search filters out hidden Laptop page");
    }
    let items = build_page_items("laptop", &hw);
    assert!(items.iter().any(|i| matches!(i.kind, ItemKind::Custom { kind: CustomKind::LaptopLive })));
    for target in ["batterysaver", "powersleep"] {
        assert!(
            items.iter().any(|i| matches!(i.kind, ItemKind::Link { action: ItemAction::OpenPage(t) } if t == target)),
            "link to {target}"
        );
    }
}

#[test]
fn test_laptop_page_nav_follows_laptop_detection() {
    // Another test points THANKSOS_SETTINGS_ROOT at a fake laptop for a moment: compare only
    // readings taken while the root stayed the same.
    let consistent = (0..50).any(|_| {
        let before = crate::sys_backends::is_laptop();
        let shown = pages_in_category("system").iter().any(|p| p.id == "laptop");
        let gate = is_conditional_page_shown("laptop");
        let after = crate::sys_backends::is_laptop();
        before == after && shown == before && gate == before
    });
    assert!(consistent, "hidden on desktops, shown on laptops");
    // `--page laptop` opens it either way.
    assert!(find_page("laptop").is_some());
}

#[test]
fn test_catalog_counts_and_aliases() {
    assert_eq!(CATEGORIES.len(), 11);
    assert!(PAGES.len() >= 54);
    assert_eq!(find_page("ms-settings:personalization-colors").map(|p| p.id), Some("colours"));
    assert_eq!(find_page("wallpaper").map(|p| p.id), Some("background"));
    assert_eq!(find_page("updates").map(|p| p.id), Some("update"));
    assert!(is_classic_system_arg("sysdm.cpl"));
    assert!(is_classic_system_arg("classic-system"));
}

fn item<'a>(items: &'a [PageItem], key: &str) -> &'a PageItem {
    items.iter().find(|i| i.key == key).unwrap_or_else(|| panic!("{key} missing"))
}

#[test]
fn test_window_frames_page_shares_frames_config_with_the_window_manager() {
    let hw = crate::sysdata::HardwareInfo::default();
    let items = build_page_items("window-frames", &hw);
    let mut bound = 0;
    for i in &items {
        let binding = match &i.kind {
            ItemKind::Choice { binding, .. } | ItemKind::Toggle { binding } => binding,
            _ => continue,
        };
        bound += 1;
        assert_eq!((binding.app, binding.file), ("frames", "config.json"), "{}", i.key);
        assert!(binding.path().ends_with("thanksos/frames/config.json"), "{}", i.key);
        assert_eq!(
            binding.hook,
            crate::backends::SettingHook::Reload { cmd: "thanksos-wm", args: &["--reload"] },
            "{}: the window manager reads the file itself",
            i.key
        );
    }
    assert!(bound >= 6, "{bound} frames settings");
    let ItemKind::Choice { options, binding } = &item(&items, "frames.corners").kind else { panic!() };
    assert_eq!(binding.key, "corner_radius");
    assert!(options.iter().all(|(k, _)| k.parse::<i32>().is_ok_and(|r| (0..=24).contains(&r))));
    let ItemKind::Choice { options, binding } = &item(&items, "frames.button_side").kind else { panic!() };
    assert_eq!(binding.key, "button_side");
    let keys: Vec<&str> = options.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["right", "left"]);
    assert_eq!(crate::backends::frames_cfg_path(), binding.path());
    let ItemKind::Choice { options, binding } = &item(&items, "frames.button_style").kind else { panic!() };
    assert_eq!(binding.key, "button_style");
    let keys: Vec<&str> = options.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["classic", "modern", "dots"], "the words thanksos-wm reads");
    let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(labels, ["Classic", "Modern Pills", "Color Dots"]);
    assert_eq!(binding.default_val, json!("classic"));
    assert_eq!(binding.hook, crate::backends::SettingHook::Reload { cmd: "thanksos-wm", args: &["--reload"] });
}

#[test]
fn test_typing_page_is_live_with_repeat_controls_bound_to_the_session() {
    let hw = crate::sysdata::HardwareInfo::default();
    let items = build_page_items("typing", &hw);
    assert!(
        !items.iter().any(|i| matches!(i.kind, ItemKind::Value { .. })),
        "no hard-coded read-only rows on Typing"
    );
    assert!(matches!(item(&items, "typ.live").kind, ItemKind::Custom { kind: CustomKind::TypingLive }));
    for (key, cfg_key, lo, hi) in [
        ("typ.repeat_delay", "key_repeat_delay", 1, 5000),
        ("typ.repeat_rate", "key_repeat_rate", 1, 250),
    ] {
        let ItemKind::Slider { min, max, binding, .. } = &item(&items, key).kind else {
            panic!("{key} is a slider");
        };
        assert_eq!((binding.app, binding.file, binding.key), ("session", "config.json", cfg_key));
        assert_eq!(binding.hook, crate::backends::SettingHook::None, "the session watches its own file");
        assert!(lo <= *min && min < max && *max <= hi, "{key} stays inside the session's limits");
        let d = binding.default_val.as_i64().unwrap();
        assert!((*min..=*max).contains(&d), "{key} default {d}");
    }
    assert!(items.iter().any(|i| matches!(i.kind, ItemKind::Link { action: ItemAction::OpenPage("keyboard-layouts") })));
}

#[test]
fn test_mouse_page_has_cursor_pickers_and_vision_links_to_them() {
    let hw = crate::sysdata::HardwareInfo::default();
    let mouse = build_page_items("mouse", &hw);
    assert!(matches!(item(&mouse, "mouse.cursor").kind, ItemKind::Custom { kind: CustomKind::CursorLive }));
    let vision = build_page_items("a11y-vision", &hw);
    let link = item(&vision, "a11y.mouse");
    assert!(matches!(link.kind, ItemKind::Link { action: ItemAction::OpenPage("mouse") }));
    assert!(link.label.contains("Cursor"));
}

#[test]
fn test_power_buttons_and_battery_saver_threshold_use_thanksos_power_keys() {
    let hw = crate::sysdata::HardwareInfo::default();
    let items = build_page_items("powersleep", &hw);
    let actions = ["nothing", "sleep", "hibernate", "shutdown", "display_off", "ask"];
    let has_bat = crate::sys_backends::has_battery();
    for (key, cfg_key, default, battery_only) in [
        ("power.button", "button", "ask", false),
        ("power.sleep_button", "sleep_button", "nothing", false),
        ("power.button_battery", "button_battery", "ask", true),
        ("power.sleep_button_battery", "sleep_button_battery", "nothing", true),
    ] {
        let found = items.iter().find(|i| i.key == key);
        if battery_only && !has_bat {
            assert!(found.is_none(), "{key} only on battery PCs");
            continue;
        }
        let Some(ItemKind::Choice { options, binding }) = found.map(|i| &i.kind) else {
            panic!("{key} is a choice");
        };
        let keys: Vec<&str> = options.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, actions, "{key} offers exactly thanksos-power's actions");
        assert_eq!((binding.app, binding.file, binding.key), ("power", "config.json", cfg_key));
        assert_eq!(binding.hook, crate::backends::SettingHook::SetKey("thanksos-power"));
        assert_eq!(binding.default_val, json!(default));
    }

    let bat = build_page_items("batterysaver", &hw);
    let ItemKind::Choice { options, binding } = &item(&bat, "power.saver_threshold").kind else {
        panic!("threshold is a choice");
    };
    assert_eq!((binding.app, binding.key), ("power", "saver_threshold"));
    assert_eq!(binding.default_val, json!(20));
    assert_eq!(options[0], ("0".to_string(), "Never".to_string()));
    assert!(options.iter().any(|(k, l)| k == "20" && l == "20%"));
    assert!(options.iter().all(|(k, _)| (0..=100).contains(&k.parse::<i64>().unwrap())));
    assert_eq!(binding.parse_choice_value("30"), json!(30), "written as a JSON number");
}

#[test]
fn test_search_finds_the_new_controls() {
    let hw = crate::sysdata::HardwareInfo::default();
    for (q, page) in [
        ("repeat delay", "typing"),
        ("numlock", "typing"),
        ("cursor size", "mouse"),
        ("cursor theme", "mouse"),
        ("power button", "powersleep"),
        ("sleep button", "powersleep"),
        ("time zone", "dateandtime"),
    ] {
        let hits = search_catalog(q, &hw, 20);
        assert!(hits.iter().any(|h| h.page_id == page), "{q:?} should find {page}: {:?}",
            hits.iter().map(|h| h.page_id).collect::<Vec<_>>());
    }
}

#[test]
fn test_instant_search_finds_patch_notes_and_live_wallpapers() {
    let hw = load_hardware_info();
    let h1 = search_catalog("aurora silk", &hw, 10);
    assert!(h1.iter().any(|h| h.page_id == "background"), "search should find Live Wallpapers");
    let h2 = search_catalog("patch notes", &hw, 10);
    assert!(h2.iter().any(|h| h.page_id == "update" || h.page_id == "about"));
    let h3 = search_catalog("accent", &hw, 10);
    assert!(h3.iter().any(|h| h.page_id == "colours"));
    for q in [
        "UI style",
        "Modern",
        "Classic",
        "Modern (Soft)",
        "modern palette",
        "titanium neon",
        "obsidian",
        "cobalt",
    ] {
        let hits = search_catalog(q, &hw, 10);
        assert!(
            hits.iter().any(|h| h.page_id == "colours" || h.page_id == "themes-icons"),
            "search for {q:?} should find Shell & Menu Style / Modern Color Palette on colours / themes-icons"
        );
    }
}

#[test]
fn test_accessibility_page_search_aliases_and_window_physics_default_off() {
    let hw = crate::sysdata::HardwareInfo::default();
    for alias in [
        "a11y-vision",
        "accessibility",
        "ease",
        "color-filters",
        "color-vision",
        "daltonism",
        "screen-reader",
        "a11y",
    ] {
        assert_eq!(
            find_page(alias).map(|p| p.id),
            Some("a11y-vision"),
            "alias {alias:?} resolves to a11y-vision"
        );
    }
    assert_eq!(
        first_page_of_category("accessibility").map(|p| p.id),
        Some("a11y-vision")
    );

    let items = build_page_items("a11y-vision", &hw);
    assert!(matches!(
        item(&items, "a11y.live").kind,
        ItemKind::Custom { kind: CustomKind::A11yVisionLive }
    ));

    for q in [
        "daltonism",
        "color blindness",
        "orca",
        "deuteranopia",
        "protanopia",
        "tritanopia",
        "grayscale",
        "color filters",
        "screen reader",
        "at-spi",
        "high contrast",
        "focus ring",
        "reduce motion",
        "accessibility",
    ] {
        let hits = search_catalog(q, &hw, 20);
        assert!(
            hits.iter().any(|h| h.page_id == "a11y-vision"),
            "search for {q:?} should find a11y-vision, got {:?}",
            hits.iter().map(|h| h.page_id).collect::<Vec<_>>()
        );
    }

    for (page, key) in [
        ("window-frames", "frames.window_physics"),
        ("visual-effects", "vfx.window_physics"),
    ] {
        let page_items = build_page_items(page, &hw);
        let ItemKind::Choice { binding, .. } = &item(&page_items, key).kind else {
            panic!("{page}:{key} must be a Choice");
        };
        assert_eq!(binding.default_val, json!("off"), "{page}:{key} defaults to off");
    }
}

#[ignore = "locale pack cut"]
#[test]
fn bilingual_search_finds_pages_in_english_and_ukrainian_while_json_stays_canonical() {
    let hw = crate::sysdata::HardwareInfo::default();
    // Both "display" and "дисплей" resolve to the Display page with Ukrainian display labels.
    let hits_en = search_catalog_in("uk", "display", &hw, 12);
    let hits_uk = search_catalog_in("uk", "дисплей", &hw, 12);
    assert!(hits_en.iter().any(|h| h.page_id == "display"), "{hits_en:?}");
    assert!(hits_uk.iter().any(|h| h.page_id == "display"), "{hits_uk:?}");
    assert!(
        hits_uk.iter().any(|h| h.page_id == "display" && h.display.contains("Екран") && h.display.contains("Система")),
        "expected Ukrainian hit display for Display page: {hits_uk:?}"
    );

    for (q, want_page) in [
        ("система", "display"),
        ("пристрої", "printers"),
        ("миша", "mouse"),
        ("звук", "sound"),
        ("мова", "language"),
        ("живлення", "powersleep"),
        ("персоналізація", "background"),
        ("програми", "appsfeatures"),
    ] {
        let hits = search_catalog_in("uk", q, &hw, 16);
        assert!(
            hits.iter().any(|h| h.page_id == want_page),
            "Ukrainian query {q:?} did not find {want_page}: {hits:?}"
        );
    }

    // CLI JSON catalog output keeps canonical English titles/IDs.
    let json_str = list_pages_json().to_string();
    assert!(json_str.contains("\"System\""));
    assert!(json_str.contains("\"Devices\""));
    assert!(json_str.contains("\"Network & Internet\""));
}

#[test]
fn test_search_normalization_word_prefix_and_gamer_keywords() {
    let hw = crate::sysdata::HardwareInfo::default();

    // Word-prefix matching: "light mode" MUST find Colours and NEVER match Airplane mode ("flight").
    let light_hits = search_catalog_in("en", "light mode", &hw, 20);
    assert!(
        light_hits.iter().any(|h| h.page_id == "colours"),
        "light mode must find colours: {light_hits:?}"
    );
    assert!(
        !light_hits.iter().any(|h| h.page_id == "network-airplanemode"),
        "light mode must NEVER match Airplane mode ('flight'): {light_hits:?}"
    );

    // Hyphen & % normalization + gamer keywords
    for (q, expected_pages) in [
        ("144", &["display", "advanced-display"][..]),
        ("160", &["display", "advanced-display"][..]),
        ("240", &["display", "advanced-display"][..]),
        ("144 hz", &["display", "advanced-display"][..]),
        ("200%", &["display"][..]),
        ("g-sync", &["display", "advanced-display"][..]),
        ("auto-login", &["signin"][..]),
        ("sensitivity", &["mouse"][..]),
        ("acceleration", &["mouse"][..]),
        ("overclock", &["gpu-tuning", "performance"][..]),
        ("fan", &["gpu-tuning", "laptop"][..]),
        ("nvidia", &["gpu-tuning", "advanced-display"][..]),
        ("hdr", &["display", "advanced-display"][..]),
        ("color", &["colours", "display", "a11y-vision"][..]),
    ] {
        let hits = search_catalog_in("en", q, &hw, 20);
        assert!(
            hits.iter().any(|h| expected_pages.contains(&h.page_id)),
            "query {q:?} expected one of {expected_pages:?}, got {:?}",
            hits.iter().map(|h| (h.page_id, h.item_key, h.score)).collect::<Vec<_>>()
        );
    }

    // Hidden nav pages never appear in search results.
    let hidden_hits = search_catalog_in("en", "change data formats", &hw, 20);
    assert!(
        !hidden_hits.iter().any(|h| h.page_id == "region-formats"),
        "hidden_in_nav page must be filtered out: {hidden_hits:?}"
    );

    // Exact aliases score above links and surface the target page first.
    let gpu_hits = search_catalog_in("en", "gpu", &hw, 10);
    assert_eq!(
        gpu_hits.first().map(|h| (h.page_id, h.item_key)),
        Some(("gpu-tuning", None)),
        "exact alias 'gpu' should rank gpu-tuning page #1: {gpu_hits:?}"
    );
    let mouse_hits = search_catalog_in("en", "mouse", &hw, 10);
    assert_eq!(
        mouse_hits.first().map(|h| (h.page_id, h.item_key)),
        Some(("mouse", None)),
        "page 'mouse' should outrank cross-page links to mouse: {mouse_hits:?}"
    );
}

#[test]
fn test_search_200_percent_deduplicates_identical_results() {
    let hw = crate::sysdata::HardwareInfo::default();
    for q in ["200%", "polling rate", "vram", "display"] {
        let hits = search_catalog_in("en", q, &hw, 25);
        assert!(!hits.is_empty(), "query {q:?} must return hits");
        let mut seen_page_title = std::collections::HashSet::new();
        let mut esports_count = 0usize;
        for h in &hits {
            let title = h.display.split("   —   ").next().unwrap_or(&h.display).to_lowercase();
            assert!(
                seen_page_title.insert((h.page_id, title.clone())),
                "duplicate (page, title) for query {q:?}: ({}, {:?}) in {hits:?}",
                h.page_id,
                title
            );
            if title.contains("esports pro mouse lab") {
                esports_count += 1;
            }
        }
        assert!(
            esports_count <= 1,
            "query {q:?} must never show duplicate Esports Pro Mouse Lab rows, got {esports_count}: {hits:?}"
        );
    }
}
