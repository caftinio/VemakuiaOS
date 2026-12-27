// Tests moved from src/inputprefs.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

fn prefs(v: serde_json::Value) -> InputPrefs {
    InputPrefs::from_config(&SessionConfig::from_map(v.as_object().unwrap()))
}

#[test]
fn nothing_is_touched_unless_asked_for() {
    let none = prefs(json!({}));
    assert_eq!(none, InputPrefs::default());
    assert!(!none.has_pointer());
    assert_eq!(none.controls(), (BoolCtrl::default(), BoolCtrl::default()));
    // No display is needed to find out that there is nothing to do.
    assert_eq!((none.apply_keys().unwrap(), none.apply_pointers().unwrap()), (false, 0));
    assert_eq!(prefs(json!({"mouse_left_handed": "auto", "pointer_speed": 0, "a11y_slow_keys": 7})), none);
    assert_eq!(prefs(json!({"pointer_speed": 12})), none, "out of range");
}

#[test]
fn values_come_from_the_config() {
    let p = prefs(json!({"mouse_left_handed": "on", "touchpad_enabled": "off", "pointer_speed": 11,
                         "a11y_sticky_keys": "on", "a11y_bounce_keys": "off"}));
    assert_eq!((p.left_handed, p.touchpad, p.speed), (Some(true), Some(false), Some(1.0)));
    assert_eq!(p.keys, [Some(true), None, Some(false), None]);
    assert_eq!(p.controls(), (BoolCtrl::STICKY_KEYS | BoolCtrl::BOUNCE_KEYS, BoolCtrl::STICKY_KEYS));
    assert_eq!(prefs(json!({"pointer_speed": 6})).speed, Some(0.0));
    assert_eq!(prefs(json!({"pointer_speed": 1})).speed, Some(-1.0));
}

#[test]
fn touchpad_persistence_keys_and_udev_marker() {
    let p = prefs(json!({
        "touchpad_tap_to_click": "on",
        "touchpad_natural_scroll": "off",
        "touchpad_disable_while_typing": "on"
    }));
    assert!(p.has_pointer());
    assert_eq!(p.touchpad_tap_to_click, Some(true));
    assert_eq!(p.touchpad_natural_scroll, Some(false));
    assert_eq!(p.touchpad_disable_while_typing, Some(true));

    let dir = std::env::temp_dir().join(format!("thanksos-session-udev-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("c13:68"), "E:ID_INPUT_MOUSE=1\nE:ID_INPUT_TOUCHPAD=1\n").unwrap();
    fs::write(dir.join("c13:69"), "E:ID_INPUT_MOUSE=1\n").unwrap();
    assert!(udev_data_has_touchpad(&dir, 13, 68));
    assert!(!udev_data_has_touchpad(&dir, 13, 69));
    assert!(!udev_data_has_touchpad(&dir, 13, 99));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mouse_keys_bring_their_acceleration() {
    let both = BoolCtrl::MOUSE_KEYS | BoolCtrl::MOUSE_KEYS_ACCEL;
    assert_eq!(prefs(json!({"a11y_mouse_keys": "on"})).controls(), (both, both));
    let off = (BoolCtrl::MOUSE_KEYS, BoolCtrl::default());
    assert_eq!(prefs(json!({"a11y_mouse_keys": "off"})).controls(), off);
}

#[test]
fn only_a_new_keyboard_sets_the_layouts_again() {
    use xinput::{DeviceType, HierarchyEvent, HierarchyInfo, HierarchyMask};
    let ev = |type_: DeviceType, flags: HierarchyMask| HierarchyEvent {
        response_type: 35,
        extension: 0,
        sequence: 0,
        length: 0,
        event_type: 11,
        deviceid: 0,
        time: 0,
        flags,
        infos: vec![HierarchyInfo { deviceid: 12, attachment: 3, type_, enabled: true, flags }],
    };
    let kbd = DeviceType::SLAVE_KEYBOARD;
    assert!(keyboard_added(&ev(kbd, HierarchyMask::SLAVE_ATTACHED | HierarchyMask::DEVICE_ENABLED)));
    assert!(keyboard_added(&ev(kbd, HierarchyMask::SLAVE_ADDED)));
    assert!(!keyboard_added(&ev(kbd, HierarchyMask::SLAVE_REMOVED)));
    assert!(!keyboard_added(&ev(DeviceType::SLAVE_POINTER, HierarchyMask::DEVICE_ENABLED)), "a mouse");
    assert!(!keyboard_added(&ev(DeviceType::FLOATING_SLAVE, HierarchyMask::SLAVE_ADDED)));
    assert!(device_added(&ev(DeviceType::SLAVE_POINTER, HierarchyMask::SLAVE_ADDED)));
}
