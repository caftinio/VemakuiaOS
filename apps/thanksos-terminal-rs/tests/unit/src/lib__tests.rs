// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_idle_poll_timeout_blocks_without_deadlines() {
    let now = Instant::now();
    assert_eq!(poll_timeout_ms(now, None), -1);
    assert_eq!(poll_timeout_ms(now, Some(now)), 0);
    // Past deadlines never give a negative (= infinite) timeout.
    assert_eq!(poll_timeout_ms(now + Duration::from_secs(1), Some(now)), 0);
    assert_eq!(poll_timeout_ms(now, Some(now + Duration::from_micros(1))), 1);
    assert_eq!(poll_timeout_ms(now, Some(now + Duration::from_millis(530))), 530);
    assert_eq!(poll_timeout_ms(now, Some(now + Duration::from_secs(3600))), 60_000);
}

#[test]
fn test_blink_only_while_focused_and_recently_typed() {
    assert!(blink_active(true, true, Duration::ZERO));
    assert!(!blink_active(false, true, Duration::ZERO));
    assert!(!blink_active(true, false, Duration::ZERO));
    assert!(!blink_active(true, true, BLINK_IDLE_STOP));
}

fn test_locale_guard(lang: &str) -> std::sync::MutexGuard<'static, ()> {
    static LOCALE_MTX: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCALE_MTX.lock().unwrap_or_else(|e| e.into_inner());
    let _ = thanksos_common_rs::i18n::set_active_locale(lang);
    guard
}

#[test]
fn test_i18n_uk_terminal_labels() {
    let _lg = test_locale_guard("uk");
    assert_eq!(i18n::tr("THANKSOS Terminal"), "Термінал THANKSOS");
    assert_eq!(i18n::tr("Find in Scrollback"), "Знайти в історії буфера");
    assert_eq!(i18n::tr("Terminal Preferences"), "Параметри термінала");
    let chk = inspect_paste("sudo rm -rf /tmp/foo");
    assert!(chk.reasons.iter().any(|r| r.contains("sudo")));
    let _ = i18n::set_active_locale("en");
}
