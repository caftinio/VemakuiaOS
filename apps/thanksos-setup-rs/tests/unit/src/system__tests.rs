// Tests moved from src/system.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn lists_are_clean_and_unique() {
    let mut seen = std::collections::HashSet::new();
    for c in LOCALES {
        assert!(seen.insert(c.code), "duplicate {}", c.code);
        assert!(!c.code.starts_with("ru"), "excluded language listed");
        assert!(TIMEZONES.contains(&c.timezone), "{} suggests unlisted {}", c.code, c.timezone);
        assert!(keyboard_allowed(c.keyboard));
    }
    let mut seen = std::collections::HashSet::new();
    for kb in KEYBOARDS {
        assert!(seen.insert(kb.code), "duplicate {}", kb.code);
        assert!(!kb.code.starts_with("ru"));
    }
    assert!(!TIMEZONES.contains(&"Europe/Moscow"));
    assert_eq!(LOCALES[0].code, "en_US.UTF-8");
    assert_eq!(LOCALES[1].code, "en_GB.UTF-8");
    assert_eq!(LOCALES[2].code, "ar_SA.UTF-8");
    assert_eq!(KEYBOARDS[1].code, "ua");
}

#[test]
fn validators() {
    assert!(locale_allowed("uk_UA.UTF-8"));
    assert!(locale_allowed("eo_XX.UTF-8"), "well-formed locales pass");
    assert!(!locale_allowed("ru_RU.UTF-8"));
    assert!(!locale_allowed("ru_UA.UTF-8"));
    assert!(!locale_allowed("en_US"));
    assert!(!locale_allowed("../etc"));
    assert!(keyboard_allowed("ua(winkeys)"));
    assert!(keyboard_allowed("us"));
    assert!(!keyboard_allowed("ru"));
    assert!(!keyboard_allowed("ru(phonetic)"));
    assert!(!keyboard_allowed("US"));
    assert!(!keyboard_allowed("us;rm -rf"));
    assert!(timezone_allowed("Europe/Kyiv"));
    assert!(timezone_allowed("Etc/UTC"));
    assert!(!timezone_allowed("leapseconds"));
    assert!(!timezone_allowed("tzdata.zi"));
    assert!(!timezone_allowed("zone.tab"));
    assert!(!timezone_allowed("../../etc/passwd"));
    assert!(!timezone_allowed("/etc/passwd"));
    assert!(!timezone_allowed("Europe/Moscow"));
    let td = crate::testutil::TempDir::new("tzif-check");
    let fake_tz = td.path().join("valid");
    let fake_not_tz = td.path().join("leapseconds");
    std::fs::write(&fake_tz, b"TZif2\0\0\0rest").unwrap();
    std::fs::write(&fake_not_tz, b"# leap seconds data\n").unwrap();
    assert!(is_valid_tzif_file(&fake_tz));
    assert!(!is_valid_tzif_file(&fake_not_tz));
}

#[test]
fn suggestions() {
    let r = region_for_locale("ar_SA.UTF-8").unwrap();
    assert_eq!((r.kb_layout.as_str(), r.kb_extra.as_deref(), r.timezone.as_str()), ("us", Some("ara"), "Asia/Riyadh"));
    let r = region_for_locale("en_GB.UTF-8").unwrap();
    assert_eq!((r.kb_layout.as_str(), r.kb_extra.as_deref()), ("gb", None));
    assert!(region_for_locale("xx_YY.UTF-8").is_none());
    let d = default_region();
    assert_eq!((d.locale.as_str(), d.timezone.as_str(), d.kb_layout.as_str()), ("en_US.UTF-8", "America/New_York", "us"));
    assert_eq!(suggest_username("Anna Smith"), "anna");
    assert_eq!(suggest_username("  O'Neil  "), "oneil");
    assert_eq!(suggest_username("Олена"), "");
    assert_eq!(suggest_username("42Bob"), "bob");
    assert_eq!(suggest_hostname("anna"), "anna-pc");
    assert_eq!(suggest_hostname(""), "thanksos-system");
}

#[test]
fn two_i18n_languages_map_to_valid_region_without_russian() {
    use thanksos_common_rs::i18n;
    assert_eq!(i18n::LOCALES.len(), 2);
    for meta in i18n::LOCALES {
        assert!(!meta.code.to_ascii_lowercase().starts_with("ru"));
        assert!(!meta.posix_locale.to_ascii_lowercase().starts_with("ru"));
        let r_code = region_for_locale(meta.code)
            .unwrap_or_else(|| panic!("missing region_for_locale for {}", meta.code));
        let r_posix = region_for_locale(meta.posix_locale)
            .unwrap_or_else(|| panic!("missing region_for_locale for {}", meta.posix_locale));
        assert_eq!(r_code, r_posix, "mismatch for {}", meta.code);
        assert!(locale_allowed(&r_code.locale), "disallowed locale {}", r_code.locale);
        assert!(timezone_allowed(&r_code.timezone), "disallowed tz {}", r_code.timezone);
        assert!(keyboard_allowed(&r_code.kb_layout), "disallowed kb {}", r_code.kb_layout);
        assert!(!r_code.kb_layout.starts_with("ru"));
        if let Some(extra) = &r_code.kb_extra {
            assert!(keyboard_allowed(extra), "disallowed extra kb {extra}");
            assert!(!extra.starts_with("ru"));
        }
    }
    let ar = region_for_locale("ar").unwrap();
    assert_eq!(ar.kb_layout, "us", "Arabic should keep US primary");
    assert!(ar.kb_extra.is_some(), "Arabic should suggest secondary layout");
    assert!(region_for_locale("ru").is_none());
    assert!(region_for_locale("ru_RU.UTF-8").is_none());
    assert!(region_for_locale("uk_UA.UTF-8").is_none());
}

#[test]
fn language_extra_pack_resolver_covers_arabic_and_english() {
    let ar = language_extra_pack("ar").unwrap();
    assert!(!ar.needs_fcitx5);
    assert_eq!(ar.apt_packages, ["fonts-noto-core", "fonts-noto-extra"]);
    assert_eq!(ime_environment_conf(&ar), None);
    assert_eq!(language_extra_pack("ar_SA.UTF-8"), Some(ar));

    for std_lang in ["en", "en_US.UTF-8", "uk", "de", "ja", "zh-Hans", "ru"] {
        assert!(language_extra_pack(std_lang).is_none(), "{std_lang}");
    }
}
