// Tests moved from src/countdown.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn notice_is_never_shorter_than_five_seconds_outside_tests() {
    assert_eq!(countdown_seconds_for(None, false), 5);
    assert_eq!(countdown_seconds_for(Some("1"), false), 5);
    assert_eq!(countdown_seconds_for(Some("0"), false), 5);
    assert_eq!(countdown_seconds_for(Some("-3"), false), 5);
    assert_eq!(countdown_seconds_for(Some("nan"), false), 5);
    assert_eq!(countdown_seconds_for(Some("10"), false), 10);
    assert_eq!(countdown_seconds_for(Some("9999"), false), 60);
    assert_eq!(countdown_seconds_for(Some("1"), true), 1);
}

#[test]
fn failed_countdown_can_always_be_closed() {
    // Regression: after a refused PowerOff, Escape / the close button / Close / Enter only
    // broke the inner event loop, so the always-on-top window could never be closed.
    for input in [CdInput::Dismiss, CdInput::ClickCancel, CdInput::Activate] {
        let mut focus = FocusBtn::ShutDownNow;
        assert_eq!(cd_step(&mut focus, true, input), CdAction::Quit, "{input:?}");
        assert_eq!(focus, FocusBtn::Cancel);
    }
    let mut focus = FocusBtn::Cancel;
    assert_eq!(cd_step(&mut focus, true, CdInput::ClickNow), CdAction::Nothing);
    assert_eq!(cd_step(&mut focus, true, CdInput::Toggle), CdAction::Nothing);
    assert_eq!(focus, FocusBtn::Cancel);
}

#[test]
fn countdown_keys_before_failure() {
    let mut focus = FocusBtn::Cancel;
    // Enter on the initial focus cancels; it never powers off by accident.
    assert_eq!(cd_step(&mut focus, false, CdInput::Activate), CdAction::Quit);
    assert_eq!(cd_step(&mut focus, false, CdInput::Toggle), CdAction::Repaint);
    assert_eq!(focus, FocusBtn::ShutDownNow);
    assert_eq!(cd_step(&mut focus, false, CdInput::Activate), CdAction::PowerOff);
    assert_eq!(cd_step(&mut focus, false, CdInput::ClickNow), CdAction::PowerOff);
    assert_eq!(cd_step(&mut focus, false, CdInput::Dismiss), CdAction::Quit);
    assert_eq!(cd_step(&mut focus, false, CdInput::ClickCancel), CdAction::Quit);
}

#[test]
fn automation_session_never_powers_off_for_real() {
    assert!(power_off_gate(true, false).is_err());
    assert!(power_off_gate(true, true).is_ok());
    assert!(power_off_gate(false, false).is_ok());
}

#[test]
fn failure_text_fits_and_names_no_paths() {
    // Regression: the raw zbus error was drawn in the dialog, cut off at the edge and
    // showing a socket path.
    assert!(FAIL_TEXT.chars().count() <= 64);
    assert!(!FAIL_TEXT.contains('/'));
    assert!(FAIL_TEXT.contains("Close"));
}
