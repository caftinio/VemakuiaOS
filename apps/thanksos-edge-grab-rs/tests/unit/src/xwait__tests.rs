// Tests moved from src/xwait.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_fatal_display_checks() {
    assert_eq!(check_fatal_display(None, None).as_deref(), Some("no DISPLAY"));
    assert_eq!(
        check_fatal_display(Some(""), None).as_deref(),
        Some("no DISPLAY")
    );
    assert!(check_fatal_display(Some("bogus"), None)
        .unwrap()
        .contains("cannot read DISPLAY"));
    assert!(check_fatal_display(Some("::1"), None)
        .unwrap()
        .contains("cannot read DISPLAY"));
    assert!(check_fatal_display(Some("/tmp/x.sock"), None).is_none());
    assert!(check_fatal_display(Some(":0"), None).is_none());
    assert!(check_fatal_display(Some(":0"), Some("test"))
        .unwrap()
        .contains("only :100 and up"));
    assert!(check_fatal_display(Some(":99"), Some("1"))
        .unwrap()
        .contains("only :100 and up"));
    assert!(check_fatal_display(Some(":100"), Some("test")).is_none());
    assert!(check_fatal_display(Some(":470.0"), Some("test")).is_none());
}

#[test]
fn test_fmt_g() {
    assert_eq!(fmt_g(8.0), "8");
    assert_eq!(fmt_g(0.2), "0.2");
    assert_eq!(fmt_g(0.3), "0.3");
    assert_eq!(fmt_g(1.0), "1");
    assert_eq!(fmt_g(0.0), "0");
}
