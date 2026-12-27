// Tests moved from src/client.rs (module `tests`). Compiled only in test builds.
use super::*;
use x11rb::properties::AspectRatio;

#[test]
fn motif_hints_decide_decorations_and_functions() {
    assert_eq!(Motif::parse(&[]), Motif::default());
    assert!(!Motif::parse(&[2, 0, 0, 0, 0]).decorated, "borderless request");
    assert!(Motif::parse(&[2, 0, 1, 0, 0]).decorated);
    assert!(Motif::parse(&[0, 0, 0, 0, 0]).decorated, "decorations field not flagged");
    // Explicit function list: only resize and move.
    let m = Motif::parse(&[1, (1 << 1) | (1 << 2), 0, 0, 0]);
    assert!(m.resize && !m.minimize && !m.maximize && m.decorated);
    // ALL minus maximize.
    let m = Motif::parse(&[1, 1 | (1 << 4), 0, 0, 0]);
    assert!(m.resize && m.minimize && !m.maximize);
}

#[test]
fn size_hints_survive_hostile_values() {
    let mut h = WmSizeHints::new();
    h.min_size = Some((-5, 0));
    h.max_size = Some((0, -1));
    h.size_increment = Some((0, 0));
    h.aspect = Some((AspectRatio::new(0, 0), AspectRatio::new(1, 0)));
    let s = size_hints(&h);
    assert_eq!((s.min, s.max, s.inc, s.aspect), ((1, 1), (MAX_DIM, MAX_DIM), (1, 1), None));
    assert_eq!(s.constrain(100, 100, true), (100, 100));
    h.min_size = Some((500, 400));
    h.max_size = Some((100, 100));
    assert_eq!(size_hints(&h).max, (500, 400), "max below min is raised to min");
    h.position = Some((WmSizeHintsSpecification::UserSpecified, 1, 1));
    let s = size_hints(&h);
    assert!(s.positioned && s.user_position && !s.user_size);
    h.position = Some((WmSizeHintsSpecification::ProgramSpecified, 1, 1));
    assert!(size_hints(&h).positioned && !size_hints(&h).user_position);
}

#[test]
fn adoption_keeps_every_recorded_state_and_trusts_the_newer_write() {
    let fs = State { fullscreen: true, above: true, ..State::default() };
    let max = State { max_h: true, max_v: true, sticky: true, ..State::default() };
    let min = State { hidden: true, max_h: true, max_v: true, ..State::default() };
    for s in [fs, max, min, State::default()] {
        for iconic in [false, true] {
            let got = State::adopted(Some(s), iconic);
            assert_eq!(got, s, "{s:?} iconic {iconic}: nothing recorded is lost or added");
        }
    }
    // Killed after `_NET_WM_STATE` (restored) but before `WM_STATE`: shown, as asked last.
    assert!(!State::adopted(Some(State::default()), true).hidden);
    // Killed after `_NET_WM_STATE` (minimized) but before `WM_STATE`: minimized.
    assert!(State::adopted(Some(State { hidden: true, ..State::default() }), false).hidden);
    // No `_NET_WM_STATE` ever written: `WM_STATE` decides, nothing else is invented.
    assert_eq!(State::adopted(None, true), State { hidden: true, ..State::default() });
    assert_eq!(State::adopted(None, false), State::default());
}

#[test]
fn only_the_exact_security_class_names_count() {
    assert!(is_secure_class("thanksos-polkit-agent", "thanksos-polkit-agent"));
    assert!(is_secure_class("thanksos-cad", ""));
    assert!(is_secure_class("", "thanksos-lockscreen"));
    for (i, c) in [("thanksos-polkit-agent-x", "x"), ("THANKSOS-POLKIT-AGENT", "ThanksOS-polkit-agent"), ("polkit", "Polkit"), ("", "")] {
        assert!(!is_secure_class(i, c), "{i} {c}");
    }
}

#[test]
fn titles_are_single_line() {
    assert_eq!(clean_title(" a\nb\tc\u{0} "), "a b c");
    assert_eq!(clean_title("Привіт їжак"), "Привіт їжак");
}
