// Tests moved from src/daemon.rs (module `tests`). Compiled only in test builds.
use super::{clamp_card, is_thanksos_wm_name, should_gate_active};

#[test]
fn test_clamp_card_bounds_hostile_cardinals() {
    assert_eq!(clamp_card(0), 0);
    assert_eq!(clamp_card(92), 92);
    assert_eq!(clamp_card(0xFFFF), 0xFFFF);
    assert_eq!(clamp_card(0x1_0000), 0xFFFF);
    assert_eq!(clamp_card(u32::MAX), 0xFFFF);
    // Worst-case frame arithmetic stays far from i32 overflow.
    let w = 0xFFFF + 2 * 0xFFFF;
    assert!(w - clamp_card(u32::MAX) - clamp_card(u32::MAX) > i32::MIN);
}

#[test]
fn test_thanksos_wm_detection_and_gate_predicates() {
    assert!(is_thanksos_wm_name(b"thanksos-wm"));
    assert!(is_thanksos_wm_name(b"thanksos-wm\0"));
    assert!(!is_thanksos_wm_name(b"Xfwm4"));
    assert!(!is_thanksos_wm_name(b"thanksos-wm-other"));
    assert!(!is_thanksos_wm_name(b""));

    // Any of thanksos-wm active, _THANKSOS_FULLSCREEN_ACTIVE == 1, or EWMH fullscreen gates edge-grab.
    assert!(!should_gate_active(false, false, false));
    assert!(should_gate_active(true, false, false));
    assert!(should_gate_active(false, true, false));
    assert!(should_gate_active(false, false, true));
    assert!(should_gate_active(true, true, true));
}
