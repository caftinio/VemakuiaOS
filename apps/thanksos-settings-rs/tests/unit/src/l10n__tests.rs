// Tests moved from src/l10n.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn esports_poll_targets_show_sub_millisecond_digits() {
    assert_eq!(tr_esports_target_ms("en", 8000), "target 0.125 ms (8000 Hz)");
    assert_eq!(tr_esports_target_ms("en", 4000), "target 0.250 ms (4000 Hz)");
    assert_eq!(tr_esports_target_ms("en", 1000), "target 1.00 ms (1000 Hz)");
    assert_eq!(tr_esports_ms("en", 0.125), "0.125 ms");
    assert_eq!(tr_esports_ms("en", 8.0), "8.00 ms");
}
use crate::catalog::{self, ItemKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct LocaleRestoreGuard {
    prev_loc: String,
    prev_file: Option<String>,
    tmp_dir: Option<PathBuf>,
}

impl LocaleRestoreGuard {
    fn enter(target_loc: &str, tmp_tag: Option<&str>) -> Self {
        let prev_loc = i18n::active_locale();
        let prev_file = std::env::var("THANKSOS_LOCALE_FILE").ok();
        let tmp_dir = tmp_tag.map(|tag| {
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "thanksos-settings-l10n-test-{tag}-{}-{seq}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let loc_file = dir.join("locale.json");
            unsafe {
                std::env::set_var("THANKSOS_LOCALE_FILE", &loc_file);
            }
            dir
        });
        i18n::set_active_locale(target_loc).expect("set test locale");
        Self {
            prev_loc,
            prev_file,
            tmp_dir,
        }
    }
}

impl Drop for LocaleRestoreGuard {
    fn drop(&mut self) {
        let _ = i18n::set_active_locale(&self.prev_loc);
        unsafe {
            match &self.prev_file {
                Some(v) => std::env::set_var("THANKSOS_LOCALE_FILE", v),
                None => std::env::remove_var("THANKSOS_LOCALE_FILE"),
            }
        }
        if let Some(ref dir) = self.tmp_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn has_russian_letters(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\u{044b}' | '\u{044d}' | '\u{0451}' | '\u{044a}'
                | '\u{042b}' | '\u{042d}' | '\u{0401}' | '\u{042a}'
        )
    })
}

#[ignore = "locale pack cut"]
#[test]
fn uk_chrome_categories_pages_and_items_are_translated() {
    let _g = crate::lang_picker::tests::ENV_LOCK.lock().unwrap();
    let _restore = LocaleRestoreGuard::enter("uk", None);

    // Required chrome, buttons, and Home Screen categories in Ukrainian
    assert_eq!(tr("Settings"), "Параметри");
    assert_eq!(tr("Find a setting"), "Знайти параметр");
    assert_eq!(tr("Home"), "Головна");
    assert_eq!(tr("System"), "Система");
    assert_eq!(tr("Devices"), "Пристрої");
    assert_eq!(tr("Network & Internet"), "Мережа та Інтернет");
    assert_eq!(tr("Personalisation"), "Персоналізація");
    assert_eq!(tr("Apps"), "Програми");
    assert_eq!(tr("Phone"), "Телефон");

    for label in [
        "Back", "Apply", "Reset", "Cancel", "Close", "Save", "Open", "Browse", "On", "Off", "OK",
    ] {
        let got = tr(label);
        assert_ne!(got, label, "chrome/button {label:?} leaked in English");
        assert!(!has_russian_letters(got), "Russian char in {got:?}");
    }

    // All 12 Home categories and their descriptions must resolve to native Ukrainian
    for cat in catalog::CATEGORIES {
        let t = tr(cat.title);
        let d = tr(cat.desc);
        assert_ne!(t, cat.title, "category title leaked: {:?}", cat.title);
        assert_ne!(d, cat.desc, "category desc leaked: {:?}", cat.desc);
        assert!(!has_russian_letters(t));
        assert!(!has_russian_letters(d));
    }

    // All 66 sidebar pages, section headers, items, descriptions, choices, and community links
    let hw = crate::sysdata::HardwareInfo::default();
    let allowed_verbatim = [
        "ThanksOS",
        "Ubuntu",
        "Bluetooth",
        "Wi-Fi",
        "Ethernet",
        "VPN",
        "USB",
        "DirectX",
        "Xbox Game Bar",
        "Proton / Steam",
        "DDC/CI",
        "HEVC (H.265)",
        "H.264",
        "AV1",
        "Large v3 Turbo",
        "Large v3",
        "GPU (CUDA)",
        "GitHub",
        "Discord",
    ];
    let mut leaks = Vec::new();
    let check = |raw: &str, ctx: String, leaks: &mut Vec<(String, String)>| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let got = tr_dyn(trimmed);
        assert!(!has_russian_letters(&got), "Russian char in {ctx}: {got:?}");
        let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
        if has_alpha && got.as_ref() == trimmed && !allowed_verbatim.contains(&trimmed) {
            leaks.push((ctx, trimmed.to_string()));
        }
    };

    for page in catalog::PAGES {
        check(page.title, format!("page:{}.title", page.id), &mut leaks);
        for item in catalog::build_page_items(page.id, &hw) {
            check(item.label, format!("page:{}.item.{}.label", page.id, item.key), &mut leaks);
            check(item.desc, format!("page:{}.item.{}.desc", page.id, item.key), &mut leaks);
            check(item.reload, format!("page:{}.item.{}.reload", page.id, item.key), &mut leaks);
            match &item.kind {
                ItemKind::Header { desc } | ItemKind::Expander { desc } => {
                    check(desc, format!("page:{}.item.{}.hdr_desc", page.id, item.key), &mut leaks);
                }
                ItemKind::Text { placeholder, .. } => {
                    check(placeholder, format!("page:{}.item.{}.ph", page.id, item.key), &mut leaks);
                }
                ItemKind::Button { button_text, .. } => {
                    check(button_text, format!("page:{}.item.{}.btn", page.id, item.key), &mut leaks);
                }
                ItemKind::Choice { options, .. } => {
                    for (val, lbl) in options {
                        let c_got = tr_choice_label(i18n::current_locale(), lbl);
                        assert!(!has_russian_letters(&c_got), "Russian in choice {c_got:?}");
                        if lbl.chars().any(|c| c.is_ascii_alphabetic())
                            && c_got.as_ref() == lbl.as_str()
                            && !allowed_verbatim.contains(&lbl.as_str())
                            && !lbl.ends_with(" px")
                            && !lbl.ends_with('%')
                            && !["Auto", "Custom", "Ubuntu", "ThanksOS", "Static", "Default"].contains(&val.as_str())
                        {
                            leaks.push((
                                format!("page:{}.item.{}.choice.{val}", page.id, item.key),
                                lbl.clone(),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    assert!(leaks.is_empty(), "Untranslated English strings in uk ({}):\n{:#?}", leaks.len(), leaks);
}

#[ignore = "locale pack cut"]
#[test]
fn locale_file_reload_flips_active_locale() {
    let _g = crate::lang_picker::tests::ENV_LOCK.lock().unwrap();
    let _restore = LocaleRestoreGuard::enter("en", Some("reload"));
    assert_eq!(i18n::current_locale(), "en");
    assert_eq!(tr("Settings"), "Settings");

    let loc_file = i18n::locale_file();
    i18n::save_locale_to(&loc_file, "uk").unwrap();
    let reloaded = i18n::reload_active_locale();
    assert_eq!(reloaded, "uk");
    assert_eq!(i18n::current_locale(), "uk");
    assert_eq!(tr("Settings"), "Параметри");

    i18n::save_locale_to(&loc_file, "en").unwrap();
    assert_eq!(i18n::reload_active_locale(), "en");
    assert_eq!(tr("Settings"), "Settings");
}

#[ignore = "locale pack cut"]
#[test]
fn refactored_dynamic_formatters_work_across_en_uk_and_non_uk_locales() {
    // Ukrainian exact parity on key refactored dynamic formatters
    assert_eq!(format_no_results("uk", "foo"), "Немає результатів для «foo»");
    assert_eq!(format_no_results("en", "foo"), "No results for foo");
    assert_eq!(format_revert_msg("uk", 1), "Повернення до попередніх параметрів через 1 секунду.");
    assert_eq!(format_revert_msg("uk", 3), "Повернення до попередніх параметрів через 3 секунди.");
    assert_eq!(format_revert_msg("uk", 15), "Повернення до попередніх параметрів через 15 секунд.");
    assert_eq!(format_revert_msg("en", 1), "Going back to the previous settings in 1 second.");
    assert_eq!(format_revert_msg("en", 15), "Going back to the previous settings in 15 seconds.");
    assert_eq!(tr_rate_str("uk", "160 Hz"), "160 Гц");
    assert_eq!(tr_rate_str("en", "160 Hz"), "160 Hz");
    assert_eq!(tr_lang_preview_header("uk", "Deutsch", "German"), "Попередній перегляд оболонки наживо: Deutsch (German)");
    assert_eq!(tr_lang_preview_header("en", "Deutsch", "German"), "Live shell preview: Deutsch (German)");
    assert_eq!(format_drive_line("uk", "Root", "ext4", 120.5, 500.0), "Root (ext4) — вільно 120.5 ГБ із 500.0 ГБ");
    assert_eq!(tr_gpu_count("uk", 2), "Виявлено 2 GPU");
    assert_eq!(tr_gpu_count("en", 2), "2 GPUs detected");
    assert_eq!(tr_date_pattern("uk", "DD.MM.YYYY"), "ДД.ММ.РРРР");
    assert_eq!(tr_date_pattern("en", "DD.MM.YYYY"), "DD.MM.YYYY");
    assert_eq!(about_info("uk").as_about_info().app_name, "Параметри THANKSOS");
    assert_eq!(about_info("en").as_about_info().app_name, "THANKSOS Settings");

    // Non-uk flagship locales (de, fr, es, pl, ja) now route through tr_for instead of English-only bypass
    for loc in ["de", "fr", "es", "pl", "ja"] {
        assert_ne!(recommended_word(loc), "Recommended", "{loc} recommended_word should translate");
        assert_ne!(tr_a11y_swatch(loc, "Red"), "Red", "{loc} swatch Red should translate");
        assert_ne!(tr_net_adapter_state(loc, "Connected").as_ref(), "Connected", "{loc} Connected should translate");
        assert_ne!(on_off(loc, true), "On", "{loc} On should translate");
        assert_ne!(on_off(loc, false), "Off", "{loc} Off should translate");
        // Dynamic formatters substitute placeholders cleanly for every locale
        assert!(format_no_results(loc, "xyz").contains("xyz"));
        assert!(format_revert_msg(loc, 12).contains("12"));
        assert!(format_drive_line(loc, "NVMe", "ext4", 50.0, 100.0).contains("50.0"));
        assert!(format_driver_line(loc, "acpi").contains("acpi"));
    }
    assert_ne!(tr_form_factor("uk", FormFactor::DesktopAc), "Desktop (AC)");
}

#[ignore = "locale pack cut"]
#[test]
fn display_scale_and_package_status_lines_are_ukrainian() {
    let uk = |m: &str| translate_backend_message("uk", m).into_owned();
    let cases = [
        ("Scales not saved: disk full", "Масштаби не збережено: disk full"),
        ("Display settings not saved: disk full", "Параметри дисплея не збережено: disk full"),
        (
            "The previous display settings could not be restored: refused",
            "Не вдалося відновити попередні параметри дисплея: refused",
        ),
        (
            "Could not apply the display settings: refused",
            "Не вдалося застосувати параметри дисплея: refused",
        ),
        ("DP-0: the main display is never scaled.", "DP-0: головний дисплей ніколи не масштабується."),
        (
            "DP-0: the way back would scale the main display; nothing changed.",
            "DP-0: повернення змінило б масштаб головного дисплея; нічого не змінено.",
        ),
        ("DP-0: invalid mode or scale", "DP-0: недійсний режим або масштаб"),
        (
            "A frame cap must be 0 (no cap) or between 30 and 100000 fps.",
            "Ліміт кадрів має бути 0 (без ліміту) або від 30 до 100000 FPS.",
        ),
        (
            "Could not install the Orca screen reader: The installation was cancelled.",
            "Не вдалося встановити екранний диктор Orca: Встановлення скасовано.",
        ),
        (
            "Could not install the language pack: The package manager stopped with exit code 100. (E: broken)",
            "Не вдалося встановити мовний пакет: Менеджер пакунків зупинився з кодом виходу 100. (E: broken)",
        ),
        (
            "Could not install the Orca screen reader: The package helper (thanksos-helperd) is not installed, so packages cannot be installed from here.",
            "Не вдалося встановити екранний диктор Orca: Помічник пакунків (thanksos-helperd) не встановлено, тому встановити пакунки звідси неможливо.",
        ),
        ("The package manager failed.", "Помилка менеджера пакунків."),
        ("No package to install.", "Немає пакунків для встановлення."),
        ("The package helper gave an unreadable answer.", "Помічник пакунків повернув незрозумілу відповідь."),
        ("The system bus connection closed.", "З'єднання із системною шиною закрито."),
    ];
    for (en, want) in cases {
        assert_eq!(uk(en), want, "{en}");
        assert_eq!(translate_backend_message("en", en), en, "English stays as it is");
    }
    // The "Applied ..." line of a kept display change, saved or not.
    let applied = uk("Applied 3840x2160 at 144 Hz (200%) on HDMI-0, but not saved: disk full");
    assert!(applied.starts_with("Застосовано "), "{applied}");
    assert!(applied.contains(", але не збережено: disk full"), "{applied}");
    for en in [
        "Applied. Window frames and THANKSOS apps changed size right away; other apps change after you sign out.",
        "Applied 3840x2160 at 144 Hz (200%) on HDMI-0. Apps that are not per-monitor yet resize after you sign out.",
        "Applied 3840x2160 at 144 Hz (200%) on HDMI-0. Sign out and back in to resize apps that are open.",
        "The previous display settings are back.",
        "Waiting for the administrator password to install Orca…",
        "Preparing the Orca screen reader installation…",
        "Refreshing the package lists…",
        "Downloading the Orca screen reader: 25%",
        "Installing the language pack: 90%",
        "Orca screen reader installed.",
        "Language pack installed. Sign out and back in after install to activate Fcitx5.",
        "Not changed in an agent session.",
    ] {
        let got = uk(en);
        assert!(!has_russian_letters(&got), "{got}");
        for word in ["Applied", "Apps", "sign out", "display", "package", "install", "Orca screen", "not saved"] {
            assert!(!got.contains(word), "{en:?} -> {got:?} keeps {word:?}");
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn randr_summary_lines_are_ukrainian() {
    assert_eq!(tr_randr_line("en", "DP-0: Connected"), "DP-0: Connected");
    assert_eq!(tr_randr_line("en", "DP-0: 1920x1080 @ 144 Hz"), "DP-0: 1920x1080 @ 144 Hz");
    let connected = tr_randr_line("uk", "DP-0: Connected");
    assert!(connected.starts_with("DP-0: ") && !connected.contains("Connected"), "{connected}");
    assert_eq!(tr_randr_line("uk", "DP-0: 1920x1080 @ 144 Hz"), "DP-0: 1920x1080 @ 144 Гц");
    assert_eq!(tr_randr_line("uk", "DP-0: 1920x1080"), "DP-0: 1920x1080");
    assert_ne!(tr_randr_line("uk", "Not available"), "Not available");
}

#[ignore = "locale pack cut"]
#[test]
fn beta9_display_hdr_and_install_labels_are_ukrainian() {
    for en in [
        "Mixed scales",
        "Sharp on every display",
        "Same size for all apps",
        "Window frames and THANKSOS apps are drawn for each display. Other apps (browsers, Steam, GTK) use the main display's size everywhere.",
        "Other displays are scaled by the graphics card so every app has the same size. The main display is never scaled.",
        "Scale of this display",
        "Use HDR",
        "Off: nothing runs for HDR and the desktop is not touched.",
        "HDR runs in its own game session that drives the display directly (DRM/KMS). The X11 desktop stays SDR and uncomposited.",
        "Games there get HDR10 (BT.2020 colours, PQ, 10-bit) with the brightness data they send.",
        "HDR is off. Turn on Use HDR in Settings, Display.",
        "No connected display takes HDR10.",
        "Needs gamescope.",
        "Needs the gamescope WSI layer (part of the gamescope package).",
        "Session command:",
        "Custom frame rate cap",
        "Any cap from 5 to 2000 FPS, for example your monitor's refresh rate. Same setting as Personalise.",
        "Latency and frame-skip proof",
        "Install Orca Screen Reader…",
        "Install Input & Fonts Pack...",
        "fps",
    ] {
        let got = tr_dyn_for("uk", en);
        assert_ne!(got.as_ref(), en, "{en:?} has no Ukrainian");
        assert!(!has_russian_letters(&got), "{got}");
    }
    for (line, want) in [
        ("U32G4U: Supported (HDR10 / PQ · 12-bit · 427 nits)", "U32G4U: Підтримується (HDR10 / PQ · 12 біт · 427 ніт)"),
        ("HLG only (HLG): no HDR10 for games", "Лише HLG (HLG): без HDR10 для ігор"),
        ("Not supported by this display", "Не підтримується цим дисплеєм"),
        ("No display information (EDID) found", "Не знайдено даних дисплея (EDID)"),
    ] {
        assert_eq!(tr_hdr_capability("uk", line), want);
        assert_eq!(tr_hdr_capability("en", line), line);
    }
    // Templates keep their placeholder.
    assert_eq!(
        tr_for("uk", "The package manager stopped with exit code {0}.").matches("{0}").count(),
        1
    );
}

#[ignore = "locale pack cut"]
#[test]
fn ukrainian_sources_have_no_russian_letters() {
    // The local Ukrainian table and every file that draws or words UI text.
    for (name, src) in [
        ("l10n.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/l10n.rs"))),
        ("render.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/render.rs"))),
        ("render_live.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/render_live.rs"))),
        ("lib.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))),
        ("catalog.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/catalog.rs"))),
        ("lang_picker.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lang_picker.rs"))),
        ("a11y_page.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/a11y_page.rs"))),
        ("hdr_page.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hdr_page.rs"))),
        ("pkg_install.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pkg_install.rs"))),
        ("gpu_drivers.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gpu_drivers.rs"))),
        ("display_layout.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/display_layout.rs"))),
        ("display_scales.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/display_scales.rs"))),
        ("adv_display.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/adv_display.rs"))),
        ("mixed_hz.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mixed_hz.rs"))),
        ("mouse_esports.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mouse_esports.rs"))),
        ("mouseprops.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/mouseprops.rs"))),
        ("usb_topology.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/usb_topology.rs"))),
    ] {
        for (n, line) in src.lines().enumerate() {
            assert!(!has_russian_letters(line), "{name}:{}: {line}", n + 1);
        }
    }
}
