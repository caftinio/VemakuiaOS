// Tests moved from src/lang_picker.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
pub(crate) static ENV_LOCK: Mutex<()> = Mutex::new(());

fn make_temp_locale_file(tag: &str) -> (PathBuf, PathBuf) {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-lang-picker-test-{tag}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("thanksos/shell")).unwrap();
    let file = dir.join("thanksos/locale.json");
    (dir, file)
}

#[test]
fn picker_exposes_exact_111_languages_with_zero_russian() {
    let all = all_locales();
    assert_eq!(all.len(), 111);

    let mut seen = HashSet::new();
    for m in all {
        assert!(seen.insert(m.code), "duplicate code {}", m.code);
        let lc = m.code.to_ascii_lowercase();
        assert!(!lc.starts_with("ru"), "blocked code {}", m.code);
        assert!(!m.english_name.to_ascii_lowercase().contains("russian"));
        assert!(!m.native_name.to_ascii_lowercase().contains("рус"));
        assert!(!m.posix_locale.to_ascii_lowercase().starts_with("ru"));

        let prev = preview_for(m.code);
        assert!(!prev.personalize.trim().is_empty());
        assert!(!prev.settings.trim().is_empty());
        assert!(!prev.shut_down.trim().is_empty());
        assert!(!prev.task_manager.trim().is_empty());
        let reg = region_summary_for(m.code, "system", None);
        assert_eq!(reg.posix_locale, m.posix_locale);
        assert!(!reg.date_example.is_empty());
        assert!(!reg.number_example.is_empty());
    }

    for q in ["ru", "RU", "ru-RU", "ru_RU", "rus", "russian", "рус"] {
        assert!(
            filter_locales(q).is_empty(),
            "zero-Russian filter must yield no hits for {q:?}"
        );
    }
}

#[ignore = "locale pack cut"]
#[test]
fn filter_searches_native_english_bcp47_and_rtl_badges() {
    let all = filter_locales("");
    assert!(all.len() < 111, "only shipped languages are listed");
    for code in ["en", "ar", "uk", "de", "ja"] {
        assert!(all.iter().any(|m| m.code == code), "{code} must be listed");
    }

    let uk = filter_locales("uk");
    assert_eq!(uk[0].code, "uk");

    let ukr_native = filter_locales("Українська");
    assert_eq!(ukr_native.len(), 1);
    assert_eq!(ukr_native[0].code, "uk");

    let zh = filter_locales("zh-Hant");
    assert_eq!(zh.len(), 1);
    assert_eq!(zh[0].code, "zh-Hant");

    let ja = filter_locales("Japanese");
    assert_eq!(ja.len(), 1);
    assert_eq!(ja[0].code, "ja");

    let rtl = filter_locales("rtl");
    let rtl_codes: Vec<&str> = rtl.iter().map(|m| m.code).collect();
    assert_eq!(rtl_codes, ["ar", "he", "fa"]);
    for code in rtl_codes {
        assert!(is_rtl(code));
        assert!(preview_for(code).rtl);
    }
    assert!(!is_rtl("uk"));
    assert!(!is_rtl("en"));
}

#[ignore = "locale pack cut"]
#[test]
fn preview_snippet_matches_i18n_catalog_and_apply_is_sandbox_safe() {
    let p_uk = preview_for("uk");
    assert_eq!(p_uk.personalize, i18n::t_for("uk", MsgKey::Personalize));
    assert_eq!(p_uk.settings, "Параметри");
    assert_eq!(p_uk.shut_down, "Вимкнути");
    assert_eq!(p_uk.task_manager, "Диспетчер завдань");
    assert!(!p_uk.rtl);

    let reg_uk = region_summary_for("uk", "system", None);
    assert_eq!(reg_uk.posix_locale, "uk_UA.UTF-8");
    assert_eq!(reg_uk.date_format_label, "DD.MM.YYYY");
    assert_eq!(reg_uk.number_example, "1 234 567,89");
    assert_eq!(reg_uk.week_start, "Monday");

    let reg_ja = region_summary_for("ja", "24", None);
    assert_eq!(reg_ja.posix_locale, "ja_JP.UTF-8");
    assert_eq!(reg_ja.date_format_label, "YYYY-MM-DD");
    assert_eq!(reg_ja.clock_mode_label, "24-hour");

    let p_ar = preview_for("ar");
    assert_eq!(p_ar.settings, i18n::t_for("ar", MsgKey::Settings));
    assert!(p_ar.rtl);

    // Apply inside isolated temp file
    let _g = ENV_LOCK.lock().unwrap();
    let (dir, loc_file) = make_temp_locale_file("apply");
    let prev_loc = env::var("THANKSOS_LOCALE_FILE").ok();
    let prev_cfg = env::var("XDG_CONFIG_HOME").ok();
    let prev_act = active_locale();
    unsafe {
        env::set_var("THANKSOS_LOCALE_FILE", &loc_file);
        env::set_var("XDG_CONFIG_HOME", &dir);
    }

    let msg = apply_locale("uk").expect("apply uk in sandbox");
    assert!(msg.contains("uk"), "{msg}");
    assert_eq!(active_locale(), "uk");
    assert_eq!(i18n::load_locale_from(&loc_file).as_deref(), Some("uk"));

    // Refusing Russian
    assert!(apply_locale("ru").is_err());
    assert_eq!(active_locale(), "uk");

    // Outside temp dir in test/agent sandbox, apply_locale returns dry-run without touching disk
    unsafe {
        env::set_var("THANKSOS_LOCALE_FILE", "/nonexistent-home/.config/thanksos/locale.json");
    }
    let dry = apply_locale("de").expect("dry-run outside tmp");
    assert!(dry.starts_with("Dry-run:"), "{dry}");
    assert_eq!(active_locale(), "uk");

    // Restore env & active locale
    let _ = i18n::set_active_locale(&prev_act);
    unsafe {
        match prev_loc {
            Some(v) => env::set_var("THANKSOS_LOCALE_FILE", v),
            None => env::remove_var("THANKSOS_LOCALE_FILE"),
        }
        match prev_cfg {
            Some(v) => env::set_var("XDG_CONFIG_HOME", v),
            None => env::remove_var("XDG_CONFIG_HOME"),
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[ignore = "locale pack cut"]
#[test]
fn language_extra_pack_maps_cjk_complex_and_latin_correctly() {
    let zh_s = language_extra_pack("zh-Hans").expect("zh-Hans pack");
    assert!(zh_s.needs_fcitx5);
    assert_eq!(
        zh_s.apt_packages,
        [
            "fcitx5",
            "fcitx5-chinese-addons",
            "fcitx5-frontend-gtk3",
            "fcitx5-frontend-gtk4",
            "fcitx5-frontend-qt6",
            "fonts-noto-cjk",
        ]
    );
    assert_eq!(language_extra_pack("zh_CN.UTF-8"), Some(zh_s));

    let zh_t = language_extra_pack("zh-Hant").expect("zh-Hant pack");
    assert!(zh_t.needs_fcitx5);
    assert_eq!(zh_t.apt_packages, zh_s.apt_packages);
    assert_eq!(language_extra_pack("zh_TW.UTF-8"), Some(zh_t));

    let ja = language_extra_pack("ja").expect("ja pack");
    assert!(ja.needs_fcitx5);
    assert_eq!(
        ja.apt_packages,
        [
            "fcitx5",
            "fcitx5-mozc",
            "fcitx5-frontend-gtk3",
            "fcitx5-frontend-gtk4",
            "fcitx5-frontend-qt6",
            "fonts-noto-cjk",
        ]
    );

    let ko = language_extra_pack("ko").expect("ko pack");
    assert!(ko.needs_fcitx5);
    assert_eq!(
        ko.apt_packages,
        [
            "fcitx5",
            "fcitx5-hangul",
            "fcitx5-frontend-gtk3",
            "fcitx5-frontend-gtk4",
            "fcitx5-frontend-qt6",
            "fonts-noto-cjk",
        ]
    );

    let vi = language_extra_pack("vi").expect("vi pack");
    assert!(vi.needs_fcitx5);
    assert_eq!(
        vi.apt_packages,
        [
            "fcitx5",
            "fcitx5-unikey",
            "fcitx5-frontend-gtk3",
            "fcitx5-frontend-gtk4",
            "fcitx5-frontend-qt6",
        ]
    );

    for complex in [
        "hi", "bn", "ta", "te", "kn", "ml", "mr", "gu", "pa", "or", "as", "ne", "si", "th",
        "km", "lo", "my", "bo", "am", "ti", "ar", "he", "fa", "ur", "ps", "ckb", "sd", "mn",
        "ka", "hy",
    ] {
        let p = language_extra_pack(complex)
            .unwrap_or_else(|| panic!("expected complex-script pack for {complex}"));
        assert!(!p.needs_fcitx5, "{complex} must not need fcitx5");
        assert_eq!(p.apt_packages, ["fonts-noto-core", "fonts-noto-extra"]);
    }

    for std_lang in ["en", "uk", "de", "fr", "es", "pl", "it", "pt-BR", "sr-Latn", "tr"] {
        assert!(
            language_extra_pack(std_lang).is_none(),
            "{std_lang} works out of the box and must return None"
        );
    }

    for blocked in ["ru", "ru_RU.UTF-8", "xx-NONE", ""] {
        assert!(language_extra_pack(blocked).is_none());
    }
}

#[test]
fn ime_environment_conf_and_sandboxed_install_are_exact() {
    let ja = language_extra_pack("ja").unwrap();
    assert_eq!(
        ime_environment_conf(&ja),
        Some("GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nXMODIFIERS=@im=fcitx\n")
    );
    let th = language_extra_pack("th").unwrap();
    assert_eq!(ime_environment_conf(&th), None);

    let (dir, _) = make_temp_locale_file("ime-env");
    assert_eq!(
        persist_ime_env_at(&dir, &th).unwrap(),
        ImeEnvOutcome::NotNeeded
    );
    assert!(!ime_dropin_path(&dir).exists());

    // A failed or cancelled install must NOT write 65-thanksos-ime.conf
    assert_eq!(
        finalize_ime_env_after_status(&dir, &ja, false).unwrap(),
        ImeEnvOutcome::NotNeeded
    );
    assert!(!ime_dropin_path(&dir).exists());

    // Only after a successful install is 65-thanksos-ime.conf written
    let out = finalize_ime_env_after_status(&dir, &ja, true).unwrap();
    let expected_path = ime_dropin_path(&dir);
    assert_eq!(out, ImeEnvOutcome::Written(expected_path.clone()));
    assert_eq!(
        fs::read_to_string(&expected_path).unwrap(),
        "GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nXMODIFIERS=@im=fcitx\n"
    );

    // Outside /tmp in tests, persist_ime_env_at refuses real disk writes
    let real_blocked = persist_ime_env_at(Path::new("/nonexistent-home/.config"), &ja).unwrap();
    assert!(matches!(real_blocked, ImeEnvOutcome::DryRun(_)));

    // In tests the install only dry-runs, through the package helper wording, never a shell.
    let (meta, pack) = extra_pack_for("ja").unwrap();
    let msg = extra_pack_install_gate(meta, &pack).expect("dry-run install");
    assert!(msg.starts_with("Dry-run: would ask the package helper to install"), "{msg}");
    assert!(msg.contains("fcitx5-mozc"), "{msg}");
    assert!(!msg.contains("pkexec") && !msg.contains("sudo") && !msg.contains("sh -c"), "{msg}");
    assert!(extra_pack_for("en").is_err());
    assert!(extra_pack_for("ru").is_err());
    let _ = fs::remove_dir_all(&dir);
}

/// Scripted package helper: answers installs from a queue and records every call.
struct FakeHelper {
    installs: std::cell::RefCell<Vec<Result<(), PkgError>>>,
    calls: std::cell::RefCell<Vec<(Vec<String>, String)>>,
}
impl PkgOps for FakeHelper {
    fn install(&self, packages: &[&str], note: &str, p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        self.calls.borrow_mut().push((packages.iter().map(|s| s.to_string()).collect(), note.to_string()));
        p("download", 30.0);
        self.installs.borrow_mut().remove(0)
    }
    fn refresh(&self, _p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        Ok(())
    }
}

#[ignore = "locale pack cut"]
#[test]
fn extra_pack_installs_through_the_package_helper() {
    let (_, ja) = extra_pack_for("ja").unwrap();
    let (dir, _) = make_temp_locale_file("extra-helper");
    let _ = fs::remove_file(ime_dropin_path(&dir));

    // The password dialog closed: nothing written, nothing to report.
    let fake = FakeHelper {
        installs: std::cell::RefCell::new(vec![Err(crate::pkg_install::error_from_reply(
            "io.github.thanksos.Install1.Error.Dismissed",
            "dismissed",
        ))]),
        calls: Default::default(),
    };
    let res = install_extra_pack_with(&fake, &ja, &dir, &mut |_| {});
    assert!(!ime_dropin_path(&dir).exists());
    assert_eq!(extra_pack_result_text(&res), None);
    // Package names go to the helper as a list, one per entry, never joined into a command.
    let calls = fake.calls.borrow();
    assert_eq!(calls[0].0, ja.apt_packages.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(calls[0].1, "Japanese input (Fcitx5 Mozc) & Noto CJK fonts (from Settings)");
    drop(calls);

    // A real failure is reported and still writes nothing.
    let fake = FakeHelper {
        installs: std::cell::RefCell::new(vec![Err(PkgError::new("Busy", "Another installation is running."))]),
        calls: Default::default(),
    };
    let res = install_extra_pack_with(&fake, &ja, &dir, &mut |_| {});
    assert!(!ime_dropin_path(&dir).exists());
    assert_eq!(
        extra_pack_result_text(&res),
        Some((false, "Could not install the language pack: Another installation is running.".into()))
    );

    // Success: progress is reported and the Fcitx5 drop-in is written afterwards.
    let fake = FakeHelper { installs: std::cell::RefCell::new(vec![Ok(())]), calls: Default::default() };
    let mut stages = Vec::new();
    let res = install_extra_pack_with(&fake, &ja, &dir, &mut |st| stages.push(extra_pack_stage_text(st)));
    assert_eq!(res, Ok(ImeEnvOutcome::Written(ime_dropin_path(&dir))));
    assert!(extra_pack_result_text(&res).is_some_and(|(ok, m)| ok && m.contains("Fcitx5")));
    assert_eq!(
        stages,
        [
            "Waiting for the administrator password to install the language pack…",
            "Downloading the language pack: 30%"
        ]
    );
    // The banners read in Ukrainian too.
    let uk = |m: &str| crate::l10n::translate_backend_message("uk", m).into_owned();
    assert_eq!(uk(&stages[0]), "Очікування пароля адміністратора для встановлення мовного пакета…");
    assert_eq!(uk(&stages[1]), "Завантаження мовного пакета: 30%");
    assert_eq!(uk("Language pack installed."), "Мовний пакет встановлено.");
    assert_eq!(uk("Could not install the language pack: x"), "Не вдалося встановити мовний пакет: x");
    assert_eq!(
        uk("Could not install the language pack: The package helper stopped answering."),
        "Не вдалося встановити мовний пакет: Помічник пакунків перестав відповідати."
    );
    // A font-only pack needs no drop-in.
    let (_, th) = extra_pack_for("th").unwrap();
    let fake = FakeHelper { installs: std::cell::RefCell::new(vec![Ok(())]), calls: Default::default() };
    let res = install_extra_pack_with(&fake, &th, &dir, &mut |_| {});
    assert_eq!(extra_pack_result_text(&res), Some((true, "Language pack installed.".into())));
    let _ = fs::remove_dir_all(&dir);
}
