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
    assert_eq!(LOCALES[1].code, "uk_UA.UTF-8");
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
    let r = region_for_locale("uk_UA.UTF-8").unwrap();
    assert_eq!((r.kb_layout.as_str(), r.kb_extra.as_deref(), r.timezone.as_str()), ("us", Some("ua"), "Europe/Kyiv"));
    let r = region_for_locale("de_DE.UTF-8").unwrap();
    assert_eq!((r.kb_layout.as_str(), r.kb_extra.as_deref()), ("de", None));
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

#[ignore = "locale pack cut"]
#[test]
fn all_111_i18n_languages_map_to_valid_region_without_russian() {
    use thanksos_common_rs::i18n;
    assert_eq!(i18n::LOCALES.len(), 111);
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
    for non_latin in [
        "uk", "ja", "ko", "zh-Hans", "zh-Hant", "ar", "he", "bg", "el", "th", "hi", "bn", "ta",
        "ur", "fa", "ka", "hy", "kk", "mk", "am", "ti", "ne", "si", "my", "km", "lo", "mn",
        "ps", "ckb", "sd", "ky", "tg", "pa", "gu", "mr", "te", "kn", "ml", "or", "bo", "as",
    ] {
        let r = region_for_locale(non_latin).unwrap();
        assert_eq!(r.kb_layout, "us", "{non_latin} should keep US primary");
        assert!(r.kb_extra.is_some(), "{non_latin} should suggest secondary layout");
    }
    // Only Esperanto ("eo") uses UTC; every other locale has a geographic zoneinfo timezone.
    for meta in i18n::LOCALES {
        let r = region_for_locale(meta.code).unwrap();
        if meta.code != "eo" {
            assert_ne!(r.timezone, "UTC", "{} still fell back to UTC", meta.code);
        }
        assert!(!is_missing_glibc_posix_locale(&r.locale), "{} returned broken glibc locale {}", meta.code, r.locale);
        assert!(
            std::path::Path::new("/usr/share/zoneinfo").join(&r.timezone).is_file(),
            "{} zone {} missing on host",
            meta.code,
            r.timezone
        );
    }
    for (raw, mapped) in [
        ("co_FR.UTF-8", "fr_FR.UTF-8"),
        ("jv_ID.UTF-8", "id_ID.UTF-8"),
        ("ceb_PH.UTF-8", "tl_PH.UTF-8"),
        ("haw_US.UTF-8", "en_US.UTF-8"),
        ("sn_ZW.UTF-8", "en_ZW.UTF-8"),
        ("ny_MW.UTF-8", "en_GB.UTF-8"),
        ("qu_PE.UTF-8", "quz_PE.UTF-8"),
    ] {
        assert!(is_missing_glibc_posix_locale(raw));
        assert!(!locale_allowed(raw), "{raw} must not be passed raw to glibc");
        assert_eq!(glibc_posix_locale(raw), mapped);
        assert!(locale_allowed(mapped));
    }
    assert!(region_for_locale("ru").is_none());
    assert!(region_for_locale("ru_RU.UTF-8").is_none());
}

#[ignore = "locale pack cut"]
#[test]
fn language_extra_pack_resolver_covers_cjk_complex_and_standard() {
    let zh_s = language_extra_pack("zh-Hans").unwrap();
    assert!(zh_s.needs_fcitx5);
    assert!(zh_s.apt_packages.contains(&"fcitx5-chinese-addons"));
    assert!(zh_s.apt_packages.contains(&"fonts-noto-cjk"));
    assert_eq!(language_extra_pack("zh-Hant").unwrap().apt_packages, zh_s.apt_packages);

    let ja = language_extra_pack("ja").unwrap();
    assert!(ja.needs_fcitx5);
    assert!(ja.apt_packages.contains(&"fcitx5-mozc"));
    assert_eq!(
        ime_environment_conf(&ja),
        Some("GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nXMODIFIERS=@im=fcitx\n")
    );

    let ko = language_extra_pack("ko").unwrap();
    assert!(ko.needs_fcitx5);
    assert!(ko.apt_packages.contains(&"fcitx5-hangul"));

    let vi = language_extra_pack("vi").unwrap();
    assert!(vi.needs_fcitx5);
    assert!(vi.apt_packages.contains(&"fcitx5-unikey"));
    assert!(!vi.apt_packages.contains(&"fonts-noto-cjk"));

    for complex in ["th", "hi", "ar", "he", "ka", "hy", "bo", "am", "ckb"] {
        let p = language_extra_pack(complex).unwrap();
        assert!(!p.needs_fcitx5);
        assert_eq!(p.apt_packages, ["fonts-noto-core", "fonts-noto-extra"]);
        assert_eq!(ime_environment_conf(&p), None);
    }

    for std_lang in ["en", "uk", "de", "fr", "es", "pl", "ru"] {
        assert!(language_extra_pack(std_lang).is_none(), "{std_lang}");
    }
}
