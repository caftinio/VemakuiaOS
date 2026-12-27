// Tests moved from src/audio.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_wpctl_and_pactl() {
    assert_eq!(parse_wpctl("Volume: 0.40"), Some((40, false)));
    assert_eq!(parse_wpctl("Volume: 0.40 [MUTED]"), Some((40, true)));
    assert_eq!(parse_wpctl("Volume: 1,25"), Some((125, false)));
    assert_eq!(parse_wpctl("garbage"), None);

    let pv = "Volume: front-left: 26214 /  40% / -23.88 dB,   front-right: 39321 /  60% / -13.31 dB\n        balance 0.00";
    assert_eq!(parse_pactl(pv, Some("Mute: yes")), Some((50, true)));
    assert_eq!(parse_pactl(pv, Some("Mute: no")), Some((50, false)));
}

#[test]
fn test_next_level_classic_steps() {
    assert_eq!(next_level(40, 2, true), 42);
    assert_eq!(next_level(41, 2, true), 42);
    assert_eq!(next_level(40, 2, false), 38);
    assert_eq!(next_level(41, 2, false), 40);
    assert_eq!(next_level(0, 2, false), 0);
    assert_eq!(next_level(100, 2, true), 100);
    assert_eq!(next_level(120, 2, true), 120); // never lowers >100
}

#[test]
fn test_apply_actions_unmutes_on_up() {
    assert_eq!(apply_actions((40, true), &["up"], 2), (42, false));
    assert_eq!(apply_actions((40, true), &["down"], 2), (38, true));
    assert_eq!(apply_actions((40, false), &["mute"], 2), (40, true));
}
