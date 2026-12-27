// Tests moved from src/backlight.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_backlight_floor_and_ddc_scaling() {
    assert_eq!(floor_raw(96000), 4800);
    assert_eq!(floor_raw(4882), 245);
    assert_eq!(floor_raw(10), 1);
    assert_eq!(to_raw(0, 96000), 4800);
    assert_eq!(to_raw(50, 96000), 48000);
    assert_eq!(to_raw(100, 96000), 96000);

    assert_eq!(ddc_raw(35, Some(255)), 89);
    assert_eq!(ddc_raw(0, Some(100)), 0);
    assert_eq!(ddc_percent(89, Some(255)), 35);

    // 10-level panel rounding: stepping 5% never gets stuck on same raw value
    assert_eq!(step_raw_and_percent(4, 10, 5, true), (5, 50));
    assert_eq!(step_raw_and_percent(5, 10, 5, false), (4, 40));
    assert_eq!(step_raw_and_percent(2, 10, 4, true), (3, 30));

    // Keyboard backlight stepping on discrete 0..3 LEDs
    assert_eq!(step_kbd_raw_and_percent(0, 3, true), (1, 33));
    assert_eq!(step_kbd_raw_and_percent(1, 3, true), (2, 67));
    assert_eq!(step_kbd_raw_and_percent(1, 3, false), (0, 0));
}

#[test]
fn test_dpms_off_reads_brightness_and_kbd_backlight_enumeration() {
    let _g = crate::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = env::var_os("THANKSOS_OSD_SYSFS");
    let dir = env::temp_dir().join(format!("thanksos-osd-bl-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let bl = dir.join("class/backlight/intel_backlight");
    fs::create_dir_all(&bl).unwrap();
    fs::write(bl.join("max_brightness"), "1000\n").unwrap();
    fs::write(bl.join("brightness"), "1000\n").unwrap();
    fs::write(bl.join("actual_brightness"), "0\n").unwrap();
    fs::write(bl.join("bl_power"), "4\n").unwrap();
    fs::write(bl.join("type"), "raw\n").unwrap();

    let led = dir.join("class/leds/tpacpi::kbd_backlight");
    fs::create_dir_all(&led).unwrap();
    fs::write(led.join("max_brightness"), "2\n").unwrap();
    fs::write(led.join("brightness"), "1\n").unwrap();

    env::set_var("THANKSOS_OSD_SYSFS", &dir);
    let p = panels();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].level, 100, "DPMS off must read brightness instead of actual_brightness=0");
    assert_eq!(p[0].raw, 1000);

    let kbds = kbd_backlights();
    assert_eq!(kbds.len(), 1);
    assert_eq!(kbds[0].id, "kbd:tpacpi::kbd_backlight");
    assert_eq!(kbds[0].raw, 1);
    assert_eq!(kbds[0].max, Some(2));

    match prev {
        Some(v) => env::set_var("THANKSOS_OSD_SYSFS", v),
        None => env::remove_var("THANKSOS_OSD_SYSFS"),
    }
    let _ = fs::remove_dir_all(&dir);
}
