// Tests moved from src/i18n/mod.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;
use std::fs;
use std::sync::atomic::AtomicU64;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static ACTIVE_TEST_MUTEX: Mutex<()> = Mutex::new(());

fn make_temp_dir(label: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-i18n-test-{label}-{}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_locales_are_exactly_english_and_arabic() {
    assert_eq!(LOCALES.len(), 2, "expected English and Arabic only");
    let codes: Vec<&str> = LOCALES.iter().map(|m| m.code).collect();
    assert_eq!(codes, ["en", "ar"]);
    assert_eq!(DEFAULT_LOCALE, "en");
    for meta in LOCALES {
        assert!(!meta.code.is_empty());
        assert!(!meta.native_name.trim().is_empty());
        assert!(!meta.english_name.trim().is_empty());
        assert!(!meta.font_family_hint.trim().is_empty());
        assert!(!meta.posix_locale.trim().is_empty());
    }
    assert!(!find_locale("en").unwrap().rtl);
    assert!(find_locale("ar").unwrap().rtl);
    assert_eq!(find_locale("ar").unwrap().font_family_hint, "Noto Sans Arabic");
}

#[test]
fn test_no_russian_anywhere_and_removed_languages_fall_back_to_english() {
    for meta in LOCALES {
        let lower_code = meta.code.to_ascii_lowercase();
        assert!(!lower_code.starts_with("ru"));
        assert!(!meta.english_name.to_ascii_lowercase().contains("russian"));
        assert!(!meta.native_name.to_lowercase().contains("рус"));
        assert!(!meta.posix_locale.to_ascii_lowercase().starts_with("ru"));
        for &key in MsgKey::ALL {
            let lower = t_for(meta.code, key).to_lowercase();
            assert!(!lower.contains("рус") && !lower.contains("russian"));
        }
    }

    for blocked in ["ru", "RU", "ru-RU", "ru_RU", "ru_RU.UTF-8", "rus", "ru-Latn"] {
        assert!(is_blocked_locale_tag(blocked), "{blocked}");
        assert!(try_resolve_locale(blocked).is_none(), "{blocked}");
        assert_eq!(resolve_locale(blocked).code, "en");
        for &key in MsgKey::ALL {
            assert_eq!(t_for(blocked, key), t_for("en", key));
        }
    }

    // Removed UI languages must not resolve and must fall back to English.
    for removed in ["uk", "uk-UA", "uk_UA.UTF-8", "de", "fr", "ja", "zh-Hant", "he", "fa"] {
        assert!(try_resolve_locale(removed).is_none(), "{removed}");
        assert_eq!(resolve_locale(removed).code, "en", "{removed}");
        assert_eq!(t_for(removed, MsgKey::Settings), "Settings");
    }
}

#[test]
fn test_english_and_arabic_resolve_all_keys_non_empty() {
    assert_eq!(MsgKey::ALL.len(), MsgKey::COUNT);
    let mut names = HashSet::new();
    for (idx, &key) in MsgKey::ALL.iter().enumerate() {
        assert_eq!(key as usize, idx);
        assert!(names.insert(key.key_name()));
    }

    for meta in LOCALES {
        for &key in MsgKey::ALL {
            let text = t_for(meta.code, key);
            assert!(!text.trim().is_empty(), "empty translation for ({}, {:?})", meta.code, key);
        }
        assert!(t_for(meta.code, MsgKey::ItemsCount).contains("{count}"));
        assert!(t_for(meta.code, MsgKey::WelcomeToThanksOS).contains("ThanksOS"));
        assert!(t_for(meta.code, MsgKey::InstallThanksOS).contains("ThanksOS"));
    }

    assert_ne!(t_for("ar", MsgKey::Settings), t_for("en", MsgKey::Settings));
    assert_ne!(t_for("ar", MsgKey::WelcomeToThanksOS), t_for("en", MsgKey::WelcomeToThanksOS));
    assert_ne!(t_for("ar", MsgKey::ShutDown), t_for("en", MsgKey::ShutDown));
    assert_eq!(t_for("ar", MsgKey::Settings), "الإعدادات");
    assert_eq!(t_for("ar", MsgKey::Restart), "إعادة تشغيل");
}

#[test]
fn test_rtl_flags_accurate() {
    let rtl_codes: Vec<&str> = LOCALES.iter().filter(|m| m.rtl).map(|m| m.code).collect();
    assert_eq!(rtl_codes, vec!["ar"]);

    for rtl_tag in ["ar", "ar-SA", "ar_EG.UTF-8", "ar_SA.UTF-8"] {
        assert!(is_rtl(rtl_tag), "expected RTL for {rtl_tag}");
    }
    for ltr_tag in ["en", "en-US", "en_GB.UTF-8", "uk", "de", "ru", "unknown", "C.UTF-8"] {
        assert!(!is_rtl(ltr_tag), "expected LTR for {ltr_tag}");
    }
}

#[test]
fn test_bcp47_normalization_and_fallbacks() {
    assert_eq!(resolve_locale("en-GB").code, "en");
    assert_eq!(resolve_locale("en_US.UTF-8").code, "en");
    assert_eq!(resolve_locale("ar-SA").code, "ar");
    assert_eq!(resolve_locale("ar_EG.UTF-8").code, "ar");
    assert_eq!(resolve_locale("ar").code, "ar");
    assert_eq!(resolve_locale("AR").code, "ar");
    assert_eq!(resolve_locale("unknown-XX").code, "en");
    assert_eq!(resolve_locale("").code, "en");
    assert_eq!(resolve_locale("C.UTF-8").code, "en");
    assert_eq!(resolve_locale("POSIX").code, "en");

    assert_eq!(t_for("ar-SA", MsgKey::Settings), "الإعدادات");
    assert_eq!(t_for("en-GB", MsgKey::Settings), "Settings");
    assert_eq!(t_for("unknown", MsgKey::Settings), "Settings");
}

#[test]
fn test_locale_persistence_roundtrip_in_temp_dir() {
    let dir = make_temp_dir("persist");
    let cfg = dir.join("thanksos").join("locale.json");

    assert_eq!(load_locale_from(&cfg), None);

    save_locale_to(&cfg, "ar-SA").expect("save ar-SA");
    assert_eq!(load_locale_from(&cfg), Some("ar".to_string()));

    save_locale_to(&cfg, "en-GB").expect("save en-GB");
    assert_eq!(load_locale_from(&cfg), Some("en".to_string()));

    // Invalid, removed, or blocked locale writes must fail without overwriting valid config.
    assert!(save_locale_to(&cfg, "ru").is_err());
    assert!(save_locale_to(&cfg, "ru_RU.UTF-8").is_err());
    assert!(save_locale_to(&cfg, "uk").is_err());
    assert!(save_locale_to(&cfg, "xx-NONE").is_err());
    assert_eq!(load_locale_from(&cfg), Some("en".to_string()));

    let bad = dir.join("bad.json");
    fs::write(&bad, "{not-valid-json").unwrap();
    assert_eq!(load_locale_from(&bad), None);

    let blocked = dir.join("blocked.json");
    fs::write(&blocked, "{\"locale\":\"ru_RU.UTF-8\"}\n").unwrap();
    assert_eq!(load_locale_from(&blocked), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_detect_system_locale_priority_and_two_language_policy() {
    assert_eq!(
        detect_system_locale_from(Some("ar-SA"), Some("en_US.UTF-8"), Some("ar_EG.UTF-8")),
        "ar"
    );
    assert_eq!(
        detect_system_locale_from(None, Some("ar_SA.UTF-8"), Some("en_US.UTF-8")),
        "ar"
    );
    // Removed languages fall through to English.
    assert_eq!(
        detect_system_locale_from(None, Some("uk_UA.UTF-8"), Some("en_US.UTF-8")),
        "en"
    );
    assert_eq!(
        detect_system_locale_from(Some("de_DE.UTF-8"), None, Some("en_US.UTF-8")),
        "en"
    );
    assert_eq!(
        detect_system_locale_from(Some("ru_RU.UTF-8"), Some("ru"), Some("ar_SA.UTF-8")),
        "ar"
    );
    assert_eq!(detect_system_locale_from(Some("ru_RU.UTF-8"), None, Some("ru")), "en");
    assert_eq!(detect_system_locale_from(None, Some("POSIX"), Some("unknown_XX")), "en");
    assert_eq!(detect_system_locale_from(None, None, None), "en");
}

#[test]
fn test_active_locale_and_fast_path_t() {
    let _guard = ACTIVE_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let prev = active_locale();

    set_active_locale("en-US").expect("set en");
    assert_eq!(active_locale(), "en");
    assert_eq!(current_locale(), "en");
    assert_eq!(t(MsgKey::Ok), "OK");
    assert!(!is_active_rtl());

    set_active_locale("ar").expect("set ar");
    assert_eq!(active_locale(), "ar");
    assert_eq!(active_locale_meta().font_family_hint, "Noto Sans Arabic");
    assert!(is_active_rtl());
    assert_eq!(t(MsgKey::Settings), "الإعدادات");

    assert!(set_active_locale("ru").is_err());
    assert!(set_active_locale("uk").is_err());
    assert!(set_active_locale("xx-YY").is_err());
    assert_eq!(active_locale(), "ar");

    set_active_locale(&prev).expect("restore previous locale");
}
