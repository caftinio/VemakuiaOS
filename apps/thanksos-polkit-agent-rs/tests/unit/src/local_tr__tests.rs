// Tests moved from src/local_tr.rs (module `tests`). Compiled only in test builds.
use super::*;

#[ignore = "locale pack cut"]
#[test]
fn test_every_local_text_has_ukrainian_and_no_russian_letters() {
    for en in [APP_ROWS_NOTE, KEYBOARD_BUSY, HARDENING_FAILED, DISPLAY_LOST] {
        let ua = uk(en).expect("Ukrainian text");
        assert_ne!(ua, en);
        assert!(!ua
            .chars()
            .any(|c| matches!(c, 'ы' | 'э' | 'ъ' | 'ё' | 'Ы' | 'Э' | 'Ъ' | 'Ё')));
    }
    {
        let (_lk, _restore) = crate::test_locale_guard("uk");
        assert_eq!(tr(DISPLAY_LOST), "Зв'язок із дисплеєм втрачено");
    }
    let (_lk, _restore) = crate::test_locale_guard("en");
    assert_eq!(tr(DISPLAY_LOST), DISPLAY_LOST);
}
