// Tests moved from src/touchpad.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_xinput_line_parser_attached_and_floating() {
    let attached = "⎜   ↳ SynPS/2 Synaptics TouchPad              \tid=12\t[slave  pointer  (2)]";
    assert_eq!(
        parse_xinput_line(attached),
        Some(("SynPS/2 Synaptics TouchPad".into(), "12".into(), false))
    );
    let floating = "∼ SynPS/2 Synaptics TouchPad                  \tid=12\t[floating slave]";
    assert_eq!(
        parse_xinput_line(floating),
        Some(("SynPS/2 Synaptics TouchPad".into(), "12".into(), true))
    );
    assert_eq!(xf_pointer_name("SynPS/2 Synaptics TouchPad"), "SynPS2_Synaptics_TouchPad");
}

#[test]
fn test_udev_touchpad_name_and_session_persistence() {
    let _g = crate::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev_udev = env::var_os("THANKSOS_OSD_UDEV_DATA");
    let prev_sys = env::var_os("THANKSOS_OSD_SYSFS");
    let prev_cfg = env::var_os("XDG_CONFIG_HOME");

    let dir = env::temp_dir().join(format!("thanksos-osd-tp-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let udev = dir.join("udev");
    let ev7 = dir.join("sys/class/input/event7");
    let cfg = dir.join("cfg");
    fs::create_dir_all(&udev).unwrap();
    fs::create_dir_all(ev7.join("device")).unwrap();
    fs::create_dir_all(&cfg).unwrap();
    fs::write(ev7.join("device/name"), "ELAN0678:00 04F3:3195 Touchpad\n").unwrap();
    fs::write(ev7.join("uevent"), "MAJOR=13\nMINOR=71\n").unwrap();
    fs::write(udev.join("c13:71"), "E:ID_INPUT=1\nE:ID_INPUT_TOUCHPAD=1\n").unwrap();

    env::set_var("THANKSOS_OSD_UDEV_DATA", &udev);
    env::set_var("THANKSOS_OSD_SYSFS", dir.join("sys"));
    env::set_var("XDG_CONFIG_HOME", &cfg);

    assert!(has_touchpad_udev());
    assert_eq!(
        udev_is_touchpad_by_name("ELAN0678:00 04F3:3195 Touchpad"),
        Some(true)
    );
    save_to_session(false).unwrap();
    let saved = config::read(&cfg.join("thanksos/session/config.json"));
    assert_eq!(saved.get("touchpad_enabled"), Some(&json!("off")));

    match prev_udev {
        Some(v) => env::set_var("THANKSOS_OSD_UDEV_DATA", v),
        None => env::remove_var("THANKSOS_OSD_UDEV_DATA"),
    }
    match prev_sys {
        Some(v) => env::set_var("THANKSOS_OSD_SYSFS", v),
        None => env::remove_var("THANKSOS_OSD_SYSFS"),
    }
    match prev_cfg {
        Some(v) => env::set_var("XDG_CONFIG_HOME", v),
        None => env::remove_var("XDG_CONFIG_HOME"),
    }
    let _ = fs::remove_dir_all(&dir);
}
