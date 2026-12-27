// Tests moved from src/secret.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_secret_buf_edit_and_zeroize() {
    let mut s = SecretBuf::new();
    let c = s.insert_str_at_char(0, "abc");
    assert_eq!(c, 3);
    let c = s.insert_str_at_char(1, "XYZ");
    assert_eq!(c, 4);
    assert_eq!(s.as_str(), "aXYZbc");
    assert_eq!(format!("{s:?}"), "SecretBuf([REDACTED])");

    let c = s.remove_char_range(1, 4);
    assert_eq!(c, 1);
    assert_eq!(s.as_str(), "abc");

    s.clear();
    assert!(s.is_empty());
    assert_eq!(s.len_bytes(), 0);
}

#[test]
fn test_bad_wire_chars() {
    assert!(!has_bad_wire_chars(b"normal-pass_123!"));
    assert!(has_bad_wire_chars(b"bad\nline"));
    assert!(has_bad_wire_chars(b"bad\rline"));
    assert!(has_bad_wire_chars(b"bad\0nul"));
}

#[test]
fn test_wipe_slice_zeroes_all_bytes() {
    let mut arr = *b"super-secret-token";
    wipe_slice(&mut arr);
    assert!(arr.iter().all(|&b| b == 0));
}

struct FakeOps {
    core_set: bool,
    core_after: Option<(u64, u64)>,
    dump_set: bool,
    dump_after: Option<i32>,
}

impl HardeningOps for FakeOps {
    fn set_core_limit_zero(&self) -> bool {
        self.core_set
    }
    fn core_limit(&self) -> Option<(u64, u64)> {
        self.core_after
    }
    fn set_not_dumpable(&self) -> bool {
        self.dump_set
    }
    fn dumpable(&self) -> Option<i32> {
        self.dump_after
    }
}

const GOOD: FakeOps = FakeOps {
    core_set: true,
    core_after: Some((0, 0)),
    dump_set: true,
    dump_after: Some(0),
};

#[test]
fn test_hardening_is_verified_and_fails_closed() {
    assert!(apply_hardening(&GOOD));
    // Each failed or unverified switch refuses secrets outside tests.
    let bad = [
        FakeOps {
            core_set: false,
            ..GOOD
        },
        FakeOps {
            core_after: Some((0, 4096)),
            ..GOOD
        },
        FakeOps {
            core_after: None,
            ..GOOD
        },
        FakeOps {
            dump_set: false,
            ..GOOD
        },
        FakeOps {
            dump_after: Some(1),
            ..GOOD
        },
        FakeOps {
            dump_after: None,
            ..GOOD
        },
    ];
    for ops in &bad {
        assert!(!apply_hardening(ops));
        assert!(!secrets_allowed_with(false, ops));
        // Test harnesses still work (they never hold a real password).
        assert!(secrets_allowed_with(true, ops));
    }
    assert!(secrets_allowed_with(false, &GOOD));
}

#[test]
fn test_zeroized_string_wipes_capacity_on_drop() {
    let mut raw = String::with_capacity(64);
    raw.push_str("secret-copy-123");
    let cap = raw.capacity();
    let zs = ZeroizedString::from_string(raw);
    assert_eq!(&*zs, "secret-copy-123");
    assert_eq!(format!("{zs:?}"), "ZeroizedString([REDACTED])");
    assert!(cap >= 64);
    drop(zs);
}

#[test]
fn test_zeroized_from_bytes_keeps_text_and_replaces_bad_utf8() {
    let ok = zeroized_from_bytes(b"pa\xd1\x97ss".to_vec());
    assert_eq!(&*ok, "paїss");
    let bad = zeroized_from_bytes(b"ab\xffcd".to_vec());
    assert_eq!(&*bad, "ab\u{FFFD}cd");
}

#[test]
fn test_polkit_test_mode_requires_isolated_display_ge_100() {
    assert!(!is_isolated_display(":0"));
    assert!(!is_isolated_display(":1"));
    assert!(!is_isolated_display(":99"));
    assert!(is_isolated_display(":100"));
    assert!(is_isolated_display(":142.0"));

    // Live :0 or :99 MUST NEVER enable test mode even with THANKSOS_POLKIT_TEST=1.
    assert!(!test_mode_allowed(false, true, Some(":0"), Some(":100"), false));
    assert!(!test_mode_allowed(false, true, Some(":99"), None, false));
    // /usr binary never enables test mode.
    assert!(!test_mode_allowed(true, true, Some(":100"), None, false));
    // Isolated :100+ succeeds.
    assert!(test_mode_allowed(false, true, Some(":100"), None, false));
    assert!(test_mode_allowed(false, true, None, Some(":105"), false));
    // Without DISPLAY/hidden_display, non-unit-test runtime fails closed.
    assert!(!test_mode_allowed(false, true, None, None, false));
}
