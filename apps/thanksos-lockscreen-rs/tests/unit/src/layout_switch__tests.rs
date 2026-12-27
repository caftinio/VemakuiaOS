// Tests moved from src/layout_switch.rs (module `tests`). Compiled only in test builds.
use super::*;

const LCTRL: u32 = 37;
const LSHIFT: u32 = 50;
const LALT: u32 = 64;
const KEY_A: u32 = 38;

fn ctrl_shift() -> ReleaseSwitch {
    ReleaseSwitch::new(Pair::CtrlShift)
}

#[test]
fn ctrl_shift_release_cycles_the_group_once() {
    let mut m = ctrl_shift();
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LSHIFT, KeyKind::Shift);
    assert!(m.armed());
    assert!(m.release(LSHIFT));
    assert!(!m.release(LCTRL), "the second release must not switch again");
    // Shift first, then Ctrl, works the same.
    m.press(LSHIFT, KeyKind::Shift);
    m.press(LCTRL, KeyKind::Ctrl);
    assert!(m.release(LCTRL));
    assert!(!m.release(LSHIFT));
    assert_eq!(next_group(0, 2), 1);
    assert_eq!(next_group(1, 2), 0);
    assert_eq!(next_group(2, 3), 0);
    assert_eq!(next_group(7, 2), 0);
    assert_eq!(next_group(0, 0), 0);
}

#[test]
fn ctrl_shift_a_does_not_switch() {
    let mut m = ctrl_shift();
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LSHIFT, KeyKind::Shift);
    m.press(KEY_A, KeyKind::Other);
    assert!(!m.armed());
    assert!(!m.release(KEY_A));
    assert!(!m.release(LSHIFT));
    assert!(!m.release(LCTRL));
    // Clean again afterwards.
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LSHIFT, KeyKind::Shift);
    assert!(m.release(LCTRL));
}

#[test]
fn a_key_held_before_the_pair_spoils_it() {
    let mut m = ctrl_shift();
    m.press(KEY_A, KeyKind::Other);
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LSHIFT, KeyKind::Shift);
    assert!(!m.release(LSHIFT));
    assert!(!m.release(LCTRL));
    assert!(!m.release(KEY_A));
}

#[test]
fn a_click_spoils_the_switch_and_repeats_are_ignored() {
    let mut m = ctrl_shift();
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LCTRL, KeyKind::Ctrl); // auto-repeat
    m.press(LSHIFT, KeyKind::Shift);
    m.button();
    assert!(!m.release(LSHIFT));
    assert!(!m.release(LCTRL));
    assert!(!m.release(999), "unknown releases are ignored");
}

#[test]
fn alt_shift_when_configured_and_alt_spoils_ctrl_shift() {
    let mut m = ReleaseSwitch::new(Pair::AltShift);
    m.press(LALT, KeyKind::Alt);
    m.press(LSHIFT, KeyKind::Shift);
    assert!(m.release(LALT));
    assert!(!m.release(LSHIFT));
    // Ctrl+Shift does nothing in Alt+Shift mode (Ctrl is just another key).
    m.press(LCTRL, KeyKind::Ctrl);
    m.press(LSHIFT, KeyKind::Shift);
    assert!(!m.release(LSHIFT));
    assert!(!m.release(LCTRL));
    // Ctrl+Alt+Shift switches neither way.
    let mut c = ctrl_shift();
    c.press(LCTRL, KeyKind::Ctrl);
    c.press(LSHIFT, KeyKind::Shift);
    c.press(LALT, KeyKind::Alt);
    assert!(!c.release(LALT));
    assert!(!c.release(LSHIFT));
    assert!(!c.release(LCTRL));
}

#[test]
fn the_switch_key_comes_from_the_session_file() {
    let none: Vec<String> = Vec::new();
    let file = |layouts: &[&str], switch: Option<&str>| KeyboardFile {
        layouts: layouts.iter().map(|s| s.to_string()).collect(),
        switch: switch.map(str::to_string),
    };
    // No file: Ctrl+Shift with 2+ live layouts and no grp: option.
    assert_eq!(switch_pair(None, 2, &none), Some(Pair::CtrlShift));
    assert_eq!(switch_pair(None, 1, &none), None);
    assert_eq!(switch_pair(None, 2, &["grp:alt_shift_toggle".into()]), None);
    assert_eq!(switch_pair(None, 2, &["compose:menu".into()]), Some(Pair::CtrlShift));
    // A file without a switch means Ctrl+Shift.
    assert_eq!(switch_pair(Some(&file(&["us", "ua"], None)), 1, &none), Some(Pair::CtrlShift));
    assert_eq!(switch_pair(Some(&file(&[], None)), 2, &none), Some(Pair::CtrlShift));
    assert_eq!(switch_pair(Some(&file(&["us"], None)), 2, &none), None);
    assert_eq!(
        switch_pair(Some(&file(&["us", "ua"], Some("alt_shift_release"))), 2, &none),
        Some(Pair::AltShift)
    );
    assert_eq!(switch_pair(Some(&file(&["us", "ua"], Some("grp:win_space_toggle"))), 2, &none), None);
    assert_eq!(switch_pair(Some(&file(&["us", "ua"], Some(""))), 2, &none), None);
}

#[test]
fn the_file_is_read_leniently() {
    let dir = std::env::temp_dir().join(format!("thanksos-lock-kbd-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("keyboard.json");
    assert_eq!(load(&p), None);
    fs::write(&p, r#"{"layouts":["us","ua"],"variants":["",""],"switch":"alt_shift_release","options":["compose:menu"],"model":""}"#)
        .unwrap();
    let f = load(&p).unwrap();
    assert_eq!(f.layouts, ["us", "ua"]);
    assert_eq!(f.switch.as_deref(), Some("alt_shift_release"));
    fs::write(&p, "{broken").unwrap();
    assert_eq!(load(&p), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn modifier_keycodes_come_from_the_mapping() {
    // keycodes 8..=11, two keysyms each.
    let syms = [0xffe3, 0, 0, 0xffe2, 0x61, 0x41, 0xffe9, 0xffe7];
    let m = modifier_codes(8, 2, &syms);
    assert_eq!(m.get(&8), Some(&KeyKind::Ctrl));
    assert_eq!(m.get(&9), Some(&KeyKind::Shift));
    assert_eq!(m.get(&10), None);
    assert_eq!(m.get(&11), Some(&KeyKind::Alt));
}

#[test]
fn a_switch_by_the_session_daemon_is_not_doubled() {
    let t0 = Instant::now();
    let p = PendingSwitch::new(0, t0);
    assert!(!p.is_due(t0));
    assert!(p.is_due(t0 + GRACE));
    assert_eq!(p.decide(0, 2), Some(1), "nobody switched: the lock screen does");
    assert_eq!(p.decide(1, 2), None, "the layout changed already: leave it");
    assert_eq!(PendingSwitch::new(2, t0).decide(2, 3), Some(0));
    assert_eq!(PendingSwitch::new(0, t0).decide(0, 1), None);
}
