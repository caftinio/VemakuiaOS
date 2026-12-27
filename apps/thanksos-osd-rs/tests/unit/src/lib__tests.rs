// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_split_shell_words_quotes_escapes_and_errors() {
    let v = |s: &str| split_shell_words(s).unwrap();
    assert_eq!(v("xset dpms force off"), ["xset", "dpms", "force", "off"]);
    assert_eq!(v("  a   'b c'  \"d e\" "), ["a", "b c", "d e"]);
    assert_eq!(v("cmd '' \"\""), ["cmd", "", ""]);
    assert_eq!(v(r"a\ b"), ["a b"]);
    assert_eq!(v(r#"'a\b' "c\"d""#), [r"a\b", "c\"d"]);
    assert_eq!(v("Їжак 'ґанок'"), ["Їжак", "ґанок"]);
    assert!(v("").is_empty());
    assert!(v(" \t\n ").is_empty());
    assert!(split_shell_words("a 'b").is_err());
    assert!(split_shell_words("a \"b").is_err());
    assert!(split_shell_words("a \\").is_err());
    // `;` and `$(...)` stay literal words: the command is exec'd, never given to a shell.
    assert_eq!(v("echo ; rm -rf $(x)"), ["echo", ";", "rm", "-rf", "$(x)"]);
}

#[test]
fn test_screen_off_delay_never_panics() {
    assert_eq!(screen_off_delay(None), Duration::from_millis(500));
    assert_eq!(screen_off_delay(Some("0")), Duration::ZERO);
    assert_eq!(screen_off_delay(Some(" 1.5 ")), Duration::from_millis(1500));
    assert_eq!(screen_off_delay(Some("-3")), Duration::ZERO);
    assert_eq!(screen_off_delay(Some("1e30")), Duration::from_secs(10));
    for bad in ["inf", "-inf", "NaN", "", "abc"] {
        assert_eq!(screen_off_delay(Some(bad)), Duration::from_millis(500), "{bad}");
    }
}

#[test]
fn test_wire_request_prefixes() {
    assert_eq!(wire_request("volume 40 0"), "SHOW volume 40 0");
    assert_eq!(wire_request("KEY up"), "KEY up");
    assert_eq!(wire_request("TEXT {}"), "TEXT {}");
}

#[ignore = "locale pack cut"]
#[test]
fn test_osd_i18n_labels_en_and_uk() {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = i18n::active_locale();

    i18n::set_active_locale("en").unwrap();
    assert_eq!(airplane_osd_title(true), "Airplane mode on");
    assert_eq!(airplane_osd_title(false), "Airplane mode off");
    assert_eq!(touchpad_osd_title(true), "Touchpad on");
    assert_eq!(touchpad_osd_title(false), "Touchpad off");
    assert_eq!(i18n::tr("No audio output device"), "No audio output device");
    assert_eq!(i18n::tr("Stopped"), "Stopped");

    i18n::set_active_locale("uk").unwrap();
    assert_eq!(airplane_osd_title(true), "Режим польоту увімкнено");
    assert_eq!(airplane_osd_title(false), "Режим польоту (Вимк.)");
    assert_eq!(touchpad_osd_title(true), "Сенсорну панель увімкнено");
    assert_eq!(touchpad_osd_title(false), "Сенсорна панель (Вимк.)");
    assert_eq!(
        i18n::tr("No audio output device"),
        "Немає пристрою виведення звуку"
    );
    assert_eq!(i18n::tr("Stopped"), "Зупинено");

    let _ = i18n::set_active_locale(&prev);
}
