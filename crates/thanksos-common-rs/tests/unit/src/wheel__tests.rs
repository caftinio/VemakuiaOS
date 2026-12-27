// Tests moved from src/wheel.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_three_event_burst_coalesced_to_single_step() {
    let mut wc = WheelCoalescer::new();
    let t0 = Instant::now();
    // Simulated 3x scroll driver injecting 3 events 2 ms apart
    assert!(wc.accept_at(t0, 1, 1000));
    assert!(!wc.accept_at(t0 + Duration::from_millis(2), 1, 1002));
    assert!(!wc.accept_at(t0 + Duration::from_millis(4), 1, 1004));

    // Still within 45 ms window -> dropped
    assert!(!wc.accept_at(t0 + Duration::from_millis(44), 1, 1044));

    // Next physical notch at >= 45 ms -> accepted!
    assert!(wc.accept_at(t0 + Duration::from_millis(45), 1, 1045));
}

#[test]
fn test_instant_direction_reversal_and_x11_time_check() {
    let mut wc = WheelCoalescer::new();
    let t0 = Instant::now();
    assert!(wc.accept_at(t0, 1, 5000));
    // Immediate reversal 1 ms later -> MUST accept with zero lag!
    assert!(wc.accept_at(t0 + Duration::from_millis(1), -1, 5001));
    // Burst in the new direction -> coalesced
    assert!(!wc.accept_at(t0 + Duration::from_millis(5), -1, 5005));

    // Even if monotonic time advanced >45 ms (e.g. stalled client reading queued events),
    // an X11 server timestamp within 45 ms STILL coalesces the burst!
    assert!(!wc.accept_at(t0 + Duration::from_millis(80), -1, 5010));

    // Reset allows immediate same-direction event
    wc.reset();
    assert!(wc.accept_at(t0 + Duration::from_millis(81), -1, 5011));
    // Zero direction is always ignored
    assert!(!wc.accept_at(t0 + Duration::from_millis(200), 0, 5200));
}

#[test]
fn test_button_to_dir() {
    assert_eq!(WheelCoalescer::dir_from_button(4), Some(1));
    assert_eq!(WheelCoalescer::dir_from_button(5), Some(-1));
    assert_eq!(WheelCoalescer::dir_from_button(6), Some(-1));
    assert_eq!(WheelCoalescer::dir_from_button(7), Some(1));
    assert_eq!(WheelCoalescer::dir_from_button(1), None);
}
