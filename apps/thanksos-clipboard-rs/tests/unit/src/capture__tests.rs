// Tests moved from src/capture.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_secret_hint_values() {
    for v in [
        &b"secret"[..],
        b"SECRET",
        b" secret\n",
        b"secret\0",
        b"",
        b" \n\0",
        b"1",
        b"true",
        b"TRUE",
    ] {
        assert!(is_secret_value(v), "{v:?}");
    }
    for v in [&b"0"[..], b"false", b"public", b"not secret"] {
        assert!(!is_secret_value(v), "{v:?}");
    }
    // Fail closed when a secret-hint atom was advertised in TARGETS (`!legacy`) and Refused.
    assert!(secret_hint_blocks(&ReadOutcome::Refused, false));
    assert!(!secret_hint_blocks(&ReadOutcome::Refused, true));
    assert!(secret_hint_blocks(&ReadOutcome::Data(b"".to_vec()), false));
    assert!(secret_hint_blocks(&ReadOutcome::Data(b"1".to_vec()), false));
    assert!(secret_hint_blocks(&ReadOutcome::Data(b"true".to_vec()), false));
    assert!(!secret_hint_blocks(&ReadOutcome::Data(b"public".to_vec()), false));
    assert!(SECRET_HINTS.contains(&"application/x-password"));
    assert!(SECRET_HINTS.contains(&"x-gnome-passwordManagerHint"));
    assert!(SECRET_HINTS.contains(&"application/x-copyq-hidden"));
}

#[test]
fn test_presence_markers_block_whatever_their_value() {
    for m in [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
        "application/x-thanksos-concealed",
    ] {
        assert!(PRESENCE_HINTS.contains(&m), "{m}");
        assert!(!SECRET_HINTS.contains(&m), "{m} is not read for a value");
    }
    // Advertised in TARGETS: any answer, even an innocent-looking value, blocks the copy.
    for outcome in [
        ReadOutcome::Data(b"public".to_vec()),
        ReadOutcome::Data(Vec::new()),
        ReadOutcome::Refused,
        ReadOutcome::Timeout,
    ] {
        assert!(presence_hint_blocks(&outcome, false), "{outcome:?}");
    }
    // Without TARGETS only a refusal proves the marker absent.
    assert!(!presence_hint_blocks(&ReadOutcome::Refused, true));
    assert!(presence_hint_blocks(&ReadOutcome::Data(b"x".to_vec()), true));
    assert!(presence_hint_blocks(&ReadOutcome::Timeout, true));
}

#[test]
fn test_clamp_limits_enforces_overall_copy_deadlines() {
    let now = Instant::now();
    let expired = now - Duration::from_millis(1);
    assert!(clamp_limits(SHORT, expired, now).is_none());

    let rem = Duration::from_millis(450);
    let c = clamp_limits(IMAGE, now + rem, now).expect("remaining time");
    assert!(c.first <= rem);
    assert!(c.stall <= rem);
    assert!(c.total <= rem);
    assert_eq!(c.cap, IMAGE.cap);
    assert_eq!(COPY_TEXT_DEADLINE, Duration::from_secs(3));
    assert_eq!(COPY_IMAGE_DEADLINE, Duration::from_secs(10));
}
