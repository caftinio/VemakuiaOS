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
fn picker_exposes_english_and_arabic_with_zero_russian() {
    let all = all_locales();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].code, "en");
    assert_eq!(all[1].code, "ar");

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

#[test]
fn filter_searches_native_english_bcp47_and_rtl_badges() {
    let all = filter_locales("");
    let codes: Vec<&str> = all.iter().map(|m| m.code).collect();
    assert_eq!(codes, ["en", "ar"]);

    assert_eq!(filter_locales("ar")[0].code, "ar");
    assert_eq!(filter_locales("العربية")[0].code, "ar");
    assert_eq!(filter_locales("English")[0].code, "en");
    assert!(filter_locales("uk").is_empty(), "removed languages are not listed");
    assert!(filter_locales("de").is_empty());
    assert!(filter_locales("ja").is_empty());

    let rtl = filter_locales("rtl");
    let rtl_codes: Vec<&str> = rtl.iter().map(|m| m.code).collect();
    assert_eq!(rtl_codes, ["ar"]);
    assert!(is_rtl("ar"));
    assert!(preview_for("ar").rtl);
    assert!(!is_rtl("en"));
    assert!(!is_rtl("uk"));
}

#[test]
fn preview_snippet_matches_i18n_catalog_and_apply_is_sandbox_safe() {
    let p_en = preview_for("en");
    assert_eq!(p_en.personalize, i18n::t_for("en", MsgKey::Personalize));
    assert_eq!(p_en.settings, "Settings");
    assert!(!p_en.rtl);

    let reg_en = region_summary_for("en", "system", None);
    assert_eq!(reg_en.posix_locale, "en_US.UTF-8");
    assert_eq!(reg_en.date_format_label, "MM/DD/YYYY");
    assert_eq!(reg_en.number_example, "1,234,567.89");
    assert_eq!(reg_en.week_start, "Sunday");

    let p_ar = preview_for("ar");
    assert_eq!(p_ar.personalize, i18n::t_for("ar", MsgKey::Personalize));
    assert_eq!(p_ar.settings, i18n::t_for("ar", MsgKey::Settings));
    assert!(p_ar.rtl);
    let reg_ar = region_summary_for("ar", "system", None);
    assert_eq!(reg_ar.posix_locale, "ar_SA.UTF-8");
    assert_eq!(reg_ar.week_start, "Saturday");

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

    let msg = apply_locale("ar").expect("apply ar in sandbox");
    assert!(msg.contains("ar"), "{msg}");
    assert_eq!(active_locale(), "ar");
    assert_eq!(i18n::load_locale_from(&loc_file).as_deref(), Some("ar"));

    // Refusing Russian and removed languages
    assert!(apply_locale("ru").is_err());
    assert!(apply_locale("uk").is_err());
    assert_eq!(active_locale(), "ar");

    // Outside temp dir in test/agent sandbox, apply_locale returns dry-run without touching disk
    unsafe {
        env::set_var("THANKSOS_LOCALE_FILE", "/nonexistent-home/.config/thanksos/locale.json");
    }
    let dry = apply_locale("en").expect("dry-run outside tmp");
    assert!(dry.starts_with("Dry-run:"), "{dry}");
    assert_eq!(active_locale(), "ar");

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

#[test]
fn language_extra_pack_maps_arabic_and_english_correctly() {
    let ar = language_extra_pack("ar").expect("ar font pack");
    assert!(!ar.needs_fcitx5);
    assert_eq!(ar.apt_packages, ["fonts-noto-core", "fonts-noto-extra"]);
    assert_eq!(language_extra_pack("ar_SA.UTF-8"), Some(ar));

    for std_lang in ["en", "en_US.UTF-8", "uk", "de", "ja", "zh-Hans", "vi"] {
        assert!(language_extra_pack(std_lang).is_none(), "{std_lang}");
    }
    for blocked in ["ru", "ru_RU.UTF-8", "xx-NONE", ""] {
        assert!(language_extra_pack(blocked).is_none(), "{blocked}");
    }
}

#[test]
fn ime_environment_conf_and_sandboxed_install_are_exact() {
    let ar = language_extra_pack("ar").unwrap();
    assert_eq!(ime_environment_conf(&ar), None);

    let (dir, _) = make_temp_locale_file("ime-env");
    assert_eq!(
        persist_ime_env_at(&dir, &ar).unwrap(),
        ImeEnvOutcome::NotNeeded
    );
    assert!(!ime_dropin_path(&dir).exists());

    // A failed or cancelled install must NOT write 65-thanksos-ime.conf
    assert_eq!(
        finalize_ime_env_after_status(&dir, &ar, false).unwrap(),
        ImeEnvOutcome::NotNeeded
    );
    assert!(!ime_dropin_path(&dir).exists());

    // Arabic needs no Fcitx5 drop-in even after a successful install
    let out = finalize_ime_env_after_status(&dir, &ar, true).unwrap();
    assert_eq!(out, ImeEnvOutcome::NotNeeded);
    assert!(!ime_dropin_path(&dir).exists());

    // Arabic needs no IME drop-in, so no path is written even outside /tmp.
    let real_blocked = persist_ime_env_at(Path::new("/nonexistent-home/.config"), &ar).unwrap();
    assert_eq!(real_blocked, ImeEnvOutcome::NotNeeded);

    // In tests the install only dry-runs, through the package helper wording, never a shell.
    let (meta, pack) = extra_pack_for("ar").unwrap();
    let msg = extra_pack_install_gate(meta, &pack).expect("dry-run install");
    assert!(msg.starts_with("Dry-run: would ask the package helper to install"), "{msg}");
    assert!(msg.contains("fonts-noto-extra"), "{msg}");
    assert!(!msg.contains("pkexec") && !msg.contains("sudo") && !msg.contains("sh -c"), "{msg}");
    assert!(extra_pack_for("en").is_err());
    assert!(extra_pack_for("ja").is_err());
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

#[test]
fn extra_pack_installs_through_the_package_helper() {
    let (_, ar) = extra_pack_for("ar").unwrap();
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
    let res = install_extra_pack_with(&fake, &ar, &dir, &mut |_| {});
    assert!(!ime_dropin_path(&dir).exists());
    assert_eq!(extra_pack_result_text(&res), None);
    // Package names go to the helper as a list, one per entry, never joined into a command.
    let calls = fake.calls.borrow();
    assert_eq!(calls[0].0, ar.apt_packages.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(calls[0].1, "Extended Noto script fonts pack (from Settings)");
    drop(calls);

    // A real failure is reported and still writes nothing.
    let fake = FakeHelper {
        installs: std::cell::RefCell::new(vec![Err(PkgError::new("Busy", "Another installation is running."))]),
        calls: Default::default(),
    };
    let res = install_extra_pack_with(&fake, &ar, &dir, &mut |_| {});
    assert!(!ime_dropin_path(&dir).exists());
    assert_eq!(
        extra_pack_result_text(&res),
        Some((false, "Could not install the language pack: Another installation is running.".into()))
    );

    // Success: progress is reported and the Fcitx5 drop-in is written afterwards.
    let fake = FakeHelper { installs: std::cell::RefCell::new(vec![Ok(())]), calls: Default::default() };
    let mut stages = Vec::new();
    let res = install_extra_pack_with(&fake, &ar, &dir, &mut |st| stages.push(extra_pack_stage_text(st)));
    assert_eq!(res, Ok(ImeEnvOutcome::NotNeeded));
    assert_eq!(extra_pack_result_text(&res), Some((true, "Language pack installed.".into())));
    assert_eq!(
        stages,
        [
            "Waiting for the administrator password to install the language pack…",
            "Downloading the language pack: 30%"
        ]
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&dir);
}
