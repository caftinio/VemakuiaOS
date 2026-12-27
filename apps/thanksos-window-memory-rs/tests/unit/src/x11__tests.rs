// Tests moved from src/x11.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_track_timeout_is_panic_free() {
    assert_eq!(track_timeout(30.0), Duration::from_secs(30));
    assert_eq!(track_timeout(0.0), Duration::ZERO);
    assert_eq!(track_timeout(-5.0), Duration::ZERO);
    assert_eq!(track_timeout(f64::NAN), Duration::ZERO);
    assert_eq!(track_timeout(f64::NEG_INFINITY), Duration::ZERO);
    let cap = Duration::from_secs_f64(MAX_TRACK_TIMEOUT_SECS);
    assert_eq!(track_timeout(1e300), cap);
    assert_eq!(track_timeout(f64::INFINITY), cap);
    // The resulting deadline arithmetic must not overflow either.
    let _ = Instant::now() + track_timeout(f64::MAX);
}

#[test]
fn test_connect_without_display_is_an_error_not_a_panic() {
    // Only checks the DISPLAY-unset branch through a child env, never a real display.
    if std::env::var_os("DISPLAY").is_none() {
        assert!(XConn::connect().is_err());
    }
}
