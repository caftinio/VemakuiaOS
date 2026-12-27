// Tests moved from src/idle_park.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn park_delay_defaults_to_three_seconds_and_zero_turns_it_off() {
    assert_eq!(parse_park_ms(None), Some(DEFAULT_PARK_AFTER));
    assert_eq!(parse_park_ms(Some("")), Some(DEFAULT_PARK_AFTER));
    assert_eq!(parse_park_ms(Some("0")), None);
    assert_eq!(parse_park_ms(Some(" 1500 ")), Some(Duration::from_millis(1500)));
    // Never a busy park/unpark loop.
    assert_eq!(parse_park_ms(Some("5")), Some(Duration::from_millis(250)));
    assert_eq!(parse_park_ms(Some("soon")), Some(DEFAULT_PARK_AFTER));
}

#[test]
fn readback_band_keeps_colour_and_makes_alpha_opaque() {
    // What GetImage returns for a depth-24 pixmap: BGR + an undefined pad byte.
    let src = [10u8, 20, 30, 0, 40, 50, 60, 0x7f, 1, 2, 3, 255, 4, 5, 6, 9];
    let mut dst = [0u8; 16];
    assert!(copy_band(&src, &mut dst, 8));
    assert_eq!(dst, [10, 20, 30, 255, 40, 50, 60, 255, 1, 2, 3, 255, 4, 5, 6, 255]);
}

#[test]
fn readback_band_refuses_a_short_or_padded_reply() {
    let mut dst = [0u8; 16];
    assert!(!copy_band(&[0u8; 12], &mut dst, 8), "short reply");
    assert!(!copy_band(&[0u8; 20], &mut dst, 8), "padded rows");
    assert_eq!(dst, [0u8; 16], "nothing half-written");
}

#[test]
fn a_fresh_park_is_not_parked() {
    let p = IdlePark::default();
    assert!(!p.is_parked());
    assert_eq!(p.parks(), 0);
}
