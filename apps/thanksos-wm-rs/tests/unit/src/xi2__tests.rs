// Tests moved from src/xi2.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn lone_super_taps_only() {
    let mut d = Detector::default();
    assert_eq!(d.press(Key::Super, 0), None);
    assert_eq!(d.release(Key::Super), Some(Hook::SuperTap));
    assert_eq!(d.release(Key::Super), None, "once per press");
    // Super+other key, in both release orders.
    d.press(Key::Super, 0);
    d.press(Key::Other, 0);
    assert_eq!(d.release(Key::Other), None);
    assert_eq!(d.release(Key::Super), None);
    // Super+click, Ctrl+Super and Super while a button is held.
    d.press(Key::Super, 0);
    d.button();
    assert_eq!(d.release(Key::Super), None);
    for held in [CTRL, ALT, SHIFT, 0x100] {
        d.press(Key::Super, held);
        assert_eq!(d.release(Key::Super), None);
    }
    // Caps Lock and Num Lock do not matter.
    d.press(Key::Super, 0x12);
    assert_eq!(d.release(Key::Super), Some(Hook::SuperTap));
}

#[test]
fn only_root_switches_the_security_chord_off() {
    for hooks in [false, true] {
        assert!(Hook::Security.enabled(hooks, false));
        assert!(!Hook::Security.enabled(hooks, true));
        for cad_free in [false, true] {
            assert_eq!(Hook::SuperTap.enabled(hooks, cad_free), hooks);
        }
    }
    assert!(needed(true));
}

#[test]
fn security_chord_needs_both_modifiers() {
    let mut d = Detector::default();
    assert_eq!(d.press(Key::Delete, CTRL | ALT), Some(Hook::Security));
    assert_eq!(d.press(Key::Delete, CTRL | ALT | 0x12), Some(Hook::Security));
    assert_eq!(d.press(Key::Delete, CTRL), None);
    assert_eq!(d.press(Key::Delete, ALT), None);
    assert_eq!(d.press(Key::Other, CTRL | ALT), None);
    assert_eq!(Key::from_keysym(XK_KP_DELETE), Key::Delete);
}

#[test]
fn raw_button_press_mask_is_only_selected_while_super_armed() {
    let idle = raw_event_mask(false);
    assert!(idle.contains(XIEventMask::RAW_KEY_PRESS));
    assert!(idle.contains(XIEventMask::RAW_KEY_RELEASE));
    assert!(!idle.contains(XIEventMask::RAW_BUTTON_PRESS));

    let armed = raw_event_mask(true);
    assert!(armed.contains(XIEventMask::RAW_KEY_PRESS));
    assert!(armed.contains(XIEventMask::RAW_KEY_RELEASE));
    assert!(armed.contains(XIEventMask::RAW_BUTTON_PRESS));

    let mut d = Detector::default();
    assert!(!d.is_armed());
    d.press(Key::Super, 0);
    assert!(d.is_armed());
    d.button();
    assert!(!d.is_armed());
    d.press(Key::Super, 0);
    assert!(d.is_armed());
    assert_eq!(d.release(Key::Super), Some(Hook::SuperTap));
    assert!(!d.is_armed());
}
