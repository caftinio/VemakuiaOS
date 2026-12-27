// Tests moved from src/settings.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_normalize_display_odd_inputs() {
    assert_eq!(normalize_display("nocolon"), "nocolon");
    assert_eq!(normalize_display(":"), ":");
    assert_eq!(normalize_display("host:1.2.3"), "host:1");
    assert_eq!(normalize_display("/tmp/.X11-unix/X0"), "/tmp/.X11-unix/X0");
}

#[test]
fn test_set_key_rejects_unknown_and_invalid() {
    assert!(set_key("../../etc/passwd", "true").is_err());
    assert!(set_key(KEY_KEEP_SIZE, "maybe").is_err());
    assert!(set_key(KEY_KEEP_SIZE, "").is_err());
    assert!(get_key("nope").is_none());
}

#[test]
fn test_normalize_display() {
    assert_eq!(normalize_display(":0.0"), ":0");
    assert_eq!(normalize_display(":470"), ":470");
    assert_eq!(normalize_display("localhost:10.0"), "localhost:10");
    assert_eq!(normalize_display(""), "");
}
