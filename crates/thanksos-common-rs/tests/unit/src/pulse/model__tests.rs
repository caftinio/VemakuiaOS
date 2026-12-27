// Tests moved from src/pulse/model.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn percent_round_trip() {
    for p in 0..=150u16 {
        assert_eq!(pct_of(raw_of(p)), p);
    }
    assert_eq!(raw_of(100), VOLUME_NORM);
    assert_eq!(Vol(vec![52428, 52428]).pct(), 80);
    assert_eq!(Vol(vec![]).pct(), 0);
}

#[test]
fn scaling_keeps_the_balance() {
    let v = Vol(vec![VOLUME_NORM, VOLUME_NORM / 2]);
    let s = v.scaled_to(50);
    assert_eq!(s.0, vec![VOLUME_NORM / 2, VOLUME_NORM / 4]);
    assert_eq!(s.pct(), 50);
    // Silent stays balanced at the target, more than two channels stay scaled.
    assert_eq!(Vol(vec![0, 0]).scaled_to(30).0, vec![raw_of(30); 2]);
    let six = Vol(vec![100, 200, 300, 400, 500, 600]).scaled_to(100);
    assert_eq!(six.max(), VOLUME_NORM);
    assert!(six.0.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(Vol(vec![]).scaled_to(40).0.len(), 2);
    assert_eq!(Vol::flat(0, 10).0.len(), 1);
}
