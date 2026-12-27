// Tests moved from src/sys_backends.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn a_brightness_slider_needs_something_to_drive() {
    let not_reported = BrightnessState {
        label: "Monitor brightness not reported (DDC/CI or backlight)".into(),
        ..BrightnessState::default()
    };
    assert!(!not_reported.has_target());
    assert!(BrightnessState { level: Some(40), ..BrightnessState::default() }.has_target());
    assert!(BrightnessState { ddc_bus: Some("6".into()), ..BrightnessState::default() }.has_target());
    assert!(BrightnessState { panel_id: Some("intel_backlight".into()), ..BrightnessState::default() }.has_target());
}

struct FakeSys(PathBuf);
impl FakeSys {
    fn new(tag: &str) -> Self {
        let d = env::temp_dir().join(format!("thanksos-settings-laptop-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn put(&self, p: &str, t: &str) {
        let f = self.0.join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, t).unwrap();
    }
}
impl Drop for FakeSys {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn test_laptop_state_on_a_fake_vendor_laptop() {
    let r = FakeSys::new("lg");
    r.put("sys/class/power_supply/BAT0/type", "Battery\n");
    r.put("sys/class/dmi/id/sys_vendor", "Vendor Inc.\n");
    r.put("sys/class/dmi/id/product_name", "Laptop 16\n");
    r.put("sys/devices/platform/lg-laptop/fan_mode", "2\n");
    r.put("sys/devices/platform/lg-laptop/battery_care_limit", "80\n");
    r.put("sys/devices/platform/lg-laptop/fn_lock", "1\n");
    r.put("sys/devices/platform/lg-laptop/usb_charge", "0\n");
    r.put("sys/devices/platform/lg-laptop/reader_mode", "0\n");
    r.put("sys/class/powercap/intel-rapl-mmio:0/constraint_0_power_limit_uw", "15000000\n");
    r.put("sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw", "64000000\n");
    r.put("sys/class/powercap/intel-rapl:0/constraint_0_max_power_uw", "28000000\n");
    r.put("usr/lib/systemd/system/thermald.service", "");
    r.put("sys/module/i915/parameters/enable_psr", "1\n");
    r.put("etc/modprobe.d/99-thanksos-intel-no-psr.conf", "# managed\noptions i915 enable_psr=0\n");

    let s = load_laptop_state_at(&r.0, true);
    assert!(s.is_laptop && s.has_controls());
    assert_eq!((s.vendor.as_str(), s.product.as_str()), ("Vendor Inc.", "Laptop 16"));
    assert_eq!((s.fan.backend.as_str(), s.fan.current.as_str()), ("lg-laptop", "performance"));
    assert_eq!(s.fan.choices.len(), 4);
    let c = &s.cpu_power;
    assert_eq!((c.supported, c.unlocked, c.pl1_watts, c.max_watts), (true, false, Some(15), Some(28)));
    assert!(c.mmio_present && c.thermald_active && c.thermald_installed);
    assert_eq!((s.charge_limit.kind.as_str(), s.charge_limit.percent), ("lg-laptop", Some(80)));
    assert_eq!(s.charge_limit.choices, vec![100, 80]);
    assert_eq!(s.intel_psr, IntelPsrInfo { supported: true, disabled: true, active_now: false, needs_reboot: true });
    let keys: Vec<(&str, bool)> = s.extras.iter().map(|e| (e.key.as_str(), e.enabled)).collect();
    assert_eq!(keys, [("fn_lock", true), ("usb_charge", false), ("reader_mode", false)]);
    assert_eq!(s.capabilities(), "lg-laptop · Intel RAPL · Intel i915");

    // Unlocked: the saved state, or thermald stopped with MMIO at the rated power.
    r.put("sys/class/powercap/intel-rapl-mmio:0/constraint_0_power_limit_uw", "28000000\n");
    assert!(load_laptop_state_at(&r.0, false).cpu_power.unlocked);
    assert!(!load_laptop_state_at(&r.0, true).cpu_power.unlocked);
    r.put("etc/thanksos-settings/cpu-power-unlock", "enabled=1\nwatts=28\n");
    assert!(load_laptop_state_at(&r.0, true).cpu_power.unlocked);
}

#[test]
fn test_laptop_state_other_drivers_and_desktops() {
    let r = FakeSys::new("acpi");
    r.put("sys/class/power_supply/BAT0/type", "Battery\n");
    r.put("sys/class/power_supply/BAT0/charge_control_end_threshold", "90\n");
    r.put("sys/firmware/acpi/platform_profile", "balanced\n");
    r.put("sys/firmware/acpi/platform_profile_choices", "low-power balanced performance\n");
    let s = load_laptop_state_at(&r.0, false);
    assert_eq!((s.fan.backend.as_str(), s.fan.current.as_str()), ("acpi-platform", "balanced"));
    assert_eq!(s.fan.choices[0], FanChoice { id: "low-power".into(), label: "Low power".into() });
    assert_eq!((s.charge_limit.kind.as_str(), s.charge_limit.percent), ("standard", Some(90)));
    assert!(!s.cpu_power.supported && !s.intel_psr.supported && s.extras.is_empty());

    let r = FakeSys::new("vpc");
    r.put("sys/class/dmi/id/chassis_type", "10\n");
    r.put("sys/bus/platform/drivers/ideapad_acpi/VPC2004:00/conservation_mode", "1\n");
    r.put("sys/bus/platform/drivers/ideapad_acpi/VPC2004:00/fan_mode", "1\n");
    r.put("sys/bus/platform/drivers/ideapad_acpi/VPC2004:00/usb_charging", "1\n");
    let s = load_laptop_state_at(&r.0, false);
    assert!(s.is_laptop, "a notebook chassis without a battery file");
    assert_eq!((s.charge_limit.kind.as_str(), s.charge_limit.percent), ("ideapad-acpi", Some(60)));
    assert_eq!(s.charge_limit.choices, vec![100, 60]);
    assert_eq!((s.fan.backend.as_str(), s.fan.current.as_str()), ("ideapad-acpi", "performance"));
    assert_eq!(s.extras.len(), 1);
    assert_eq!((s.extras[0].key.as_str(), s.extras[0].enabled), ("usb_charge", true));

    let r = FakeSys::new("desktop");
    r.put("sys/class/dmi/id/chassis_type", "3\n");
    r.put("sys/class/power_supply/hid-mouse/type", "Battery\n");
    r.put("sys/class/power_supply/hid-mouse/scope", "Device\n");
    r.put("sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw", "125000000\n");
    assert!(!is_laptop_at(&r.0), "a desktop with a wireless mouse");
    let s = load_laptop_state_at(&r.0, true);
    assert!(!s.is_laptop && !s.cpu_power.supported && !s.has_controls());
    assert_eq!(s.cpu_power.max_watts, None);
    r.put("sys/class/dmi/id/chassis_type", "9\n");
    assert!(is_laptop_at(&r.0));
}

#[test]
fn test_helper_message_reads_the_gdbus_answer() {
    let out = "('{\"ok\":true,\"message\":\"Fan profile set to silent.\"}',)\n";
    assert_eq!(helper_message(out).as_deref(), Some("Fan profile set to silent."));
    assert_eq!(helper_message("()"), None);
}

#[test]
fn gpu_power_csv_is_positional_and_never_inverted() {
    assert_eq!(parse_gpu_power_csv("240.00, 285.00, 100.00, 320.00"), Some([240.0, 285.0, 100.0, 320.0]));
    // `[N/A]` used to be skipped, shifting max into min and panicking the slider clamp.
    assert_eq!(parse_gpu_power_csv("[N/A], 285.00, 300.00, 320.00, 99"), None);
    assert_eq!(parse_gpu_power_csv("240, [Not Supported], 100, 320"), None);
    assert_eq!(parse_gpu_power_csv("240, 285, 320, 100"), None, "min > max");
    assert_eq!(parse_gpu_power_csv("240, 285, 100.4, 100.6"), None, "no whole watt inside");
    assert_eq!(parse_gpu_power_csv("240, 285, NaN, 320"), None);
    assert_eq!(parse_gpu_power_csv("240, 285, -5, 320"), None);
    assert_eq!(parse_gpu_power_csv("240, 285, 100"), None, "truncated");
    assert_eq!(parse_gpu_power_csv(""), None);
    assert_eq!(parse_gpu_power_csv("garbage\u{fffd}"), None);
}

#[test]
fn timezone_list_is_parsed_validated_and_offered_with_the_current_zone() {
    let out = "Europe/Kyiv\nAmerica/New_York\n\nUTC\nEtc/GMT+3\n../../etc/shadow\n-u\nbad zone\nEurope/Kyiv\n";
    assert_eq!(parse_timezone_list(out), ["America/New_York", "Etc/GMT+3", "Europe/Kyiv", "UTC"]);
    for ok in ["UTC", "Europe/Kyiv", "America/Argentina/Buenos_Aires", "Etc/GMT-14"] {
        assert!(is_valid_timezone_name(ok), "{ok}");
    }
    for bad in ["", "/etc/localtime", "../x", "Europe/../x", "-h", ".x", "Europe/", "a//b", "a b", "a;b", &"x".repeat(65)] {
        assert!(!is_valid_timezone_name(bad), "{bad:?}");
    }
    let zones = parse_timezone_list(out);
    let o = timezone_options(&zones, "America/New_York");
    assert_eq!(o.len(), 4);
    assert!(o.contains(&("America/New_York".into(), "America/New York".into())));
    let o = timezone_options(&zones, "Asia/Tokyo");
    assert_eq!(o[0], ("Asia/Tokyo".into(), "Asia/Tokyo".into()), "the current zone is always offered");
    assert_eq!(o.len(), 5);
    assert!(set_timezone("../../etc/passwd").is_err(), "refused before anything runs");
    assert!(set_timezone("").is_err());
}

#[ignore = "locale pack cut"]
#[test]
fn typing_readout_describes_layouts_switch_and_caps_lock_from_xkb() {
    assert_eq!(describe_xkb_layouts("us,ua", ""), "English (US) + Ukrainian");
    assert_eq!(describe_xkb_layouts("us,de", ",nodeadkeys"), "English (US) + German (nodeadkeys)");
    assert_eq!(describe_xkb_layouts("xx", ""), "xx", "unknown codes stay readable");
    assert_eq!(describe_xkb_layouts("", ""), "Not reported by the X server");
    assert_eq!(describe_layout_switch("us", "grp:alt_shift_toggle"), "None (one layout)");
    assert_eq!(describe_layout_switch("us,ua", "ctrl_shift_release"), "Ctrl + Shift (on release)");
    assert_eq!(describe_layout_switch("us,ua", "alt_shift_release"), "Alt + Shift (on release)");
    assert_eq!(describe_layout_switch("us,ua", ""), "None (taskbar only)");
    assert_eq!(describe_layout_switch("us,ua", "grp:alt_shift_toggle"), "Alt + Shift");
    assert_eq!(describe_layout_switch("us,ua", "grp:win_space_toggle"), "Win + Space");
    assert_eq!(describe_layout_switch("us,ua", "grp:sclk_toggle"), "XKB grp:sclk_toggle");
    // Without keyboard.json the live options decide; no grp: option = the session's release switch.
    assert_eq!(effective_switch(None, "caps:menu,grp:alt_shift_toggle"), "grp:alt_shift_toggle");
    assert_eq!(effective_switch(None, "compose:menu"), "ctrl_shift_release");
    assert_eq!(effective_switch(Some("alt_shift_release"), "grp:caps_toggle"), "alt_shift_release");
    assert_eq!(effective_switch(Some(""), ""), "");
    assert_eq!(effective_switch(Some("bogus;x"), ""), "", "unknown = none");
    assert_eq!(switch_label("ctrl_shift_release"), "Ctrl + Shift (on release)");
    assert_eq!(switch_label(""), "None (taskbar only)");
    assert_eq!(switch_label("grp:sclk_toggle"), "XKB grp:sclk_toggle");
    assert_eq!(layouts_label("us,ua"), "English (US) + Ukrainian (us,ua)");
    assert_eq!(layouts_label("us,ee"), "English (US) + Estonian");
    assert_eq!(describe_caps_lock("caps:menu"), "Menu key");
    for (sw, label) in KEYBOARD_SWITCH_CHOICES {
        assert!(normal_switch(sw).is_some(), "{sw}");
        assert!(!label.is_empty());
    }
    assert_eq!(normal_switch("none"), Some(String::new()));
    assert_eq!(normal_switch("grp:-x"), None);
    assert_eq!(normal_switch("ctrl-shift-layout"), None);
    assert_eq!(describe_caps_lock("grp:alt_shift_toggle, ctrl:nocaps"), "Ctrl");
    assert_eq!(describe_caps_lock(""), "Caps Lock");
    assert_eq!(TimeLangState::default().numlock_source, NumlockSource::Default);
}

#[test]
fn numlock_at_sign_in_prefers_session_then_xfconf_then_login_screen() {
    let conf = "[other]\nnumlock=false\n[greeter]\n# comment\nclock-24h = true\nnumlock = false\n";
    assert_eq!(greeter_numlock(conf), Some(false));
    assert_eq!(greeter_numlock("[greeter]\nnumlock=yes\n"), Some(true));
    assert_eq!(greeter_numlock("[greeter]\nnumlock=maybe\n"), None);
    assert_eq!(greeter_numlock("numlock=false\n"), None, "only the [greeter] section counts");
    assert_eq!(resolve_numlock(Some(&json!(false)), Some(true), Some(true)), (false, NumlockSource::Session));
    assert_eq!(resolve_numlock(Some(&json!("on")), None, Some(false)), (true, NumlockSource::Session));
    assert_eq!(resolve_numlock(Some(&json!([1])), Some(false), Some(true)), (false, NumlockSource::Xfconf));
    assert_eq!(resolve_numlock(None, None, Some(false)), (false, NumlockSource::LoginScreen));
    assert_eq!(resolve_numlock(None, None, None), (true, NumlockSource::Default));
    for src in [NumlockSource::Session, NumlockSource::Xfconf, NumlockSource::LoginScreen, NumlockSource::Default] {
        assert!(!src.label().is_empty());
    }
}

#[test]
fn own_window_manager_reports_visual_effects_without_xfconf() {
    let wm = WmInfo { name: "thanksos-wm".into(), composited: true };
    let v = load_visual_effects_for(&wm);
    assert!(v.own_wm && v.show_drag && v.show_resize);
    assert!(!WmInfo::default().is_own());
    assert!(wm_info_on(Some(":59000")).is_none(), "no X server is no error");
}

thread_local! {
    /// Pretended session and the `xfconf-query` calls made in it; nothing is started.
    static XFCONF: std::cell::RefCell<Option<(session::Facts, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn fake_facts() -> Option<session::Facts> {
    XFCONF.with_borrow(|x| x.as_ref().map(|x| x.0))
}

/// `Some(answer)` inside [`in_session`].
pub(super) fn fake_xfconf(args: &[&str]) -> Option<Option<(i32, String, String)>> {
    let in_use = fake_facts()?.old_session;
    XFCONF.with_borrow_mut(|x| {
        if in_use {
            x.as_mut()?.1.push(args.join(" "));
        }
        Some(in_use.then(|| (0, "true".into(), String::new())))
    })
}

fn in_session(f: session::Facts, run: impl FnOnce()) -> Vec<String> {
    XFCONF.set(Some((f, Vec::new())));
    run();
    XFCONF.take().unwrap().1
}

#[test]
fn no_xfconf_query_in_an_thanksos_session() {
    let pages = || {
        let foreign_wm = WmInfo { name: "Other".into(), composited: true };
        assert!(!load_visual_effects_for(&foreign_wm).own_wm);
        load_mouse_state();
        load_touchpad_state();
        load_a11y_keyboard();
        known_xfconf_pointer_names();
        // The calls behind the mouse, touchpad and keyboard switches.
        let _ = xfconf_query(&["-c", "pointers", "-p", "/Mouse/Properties/x", "-n", "-t", "int", "-s", "1"]);
    };
    let own = session::Facts { sessiond: true, thanksos_desktop: true, ..Default::default() };
    for f in [own, session::Facts { thanksos_desktop: true, ..Default::default() }, session::Facts::default()] {
        assert_eq!(in_session(f, pages), Vec::<String>::new(), "{f:?}");
    }
    // While the old session manager runs its store is the right place.
    let calls = in_session(session::Facts { old_session: true, ..Default::default() }, pages);
    for channel in ["xfwm4", "xsettings", "accessibility", "pointers"] {
        assert!(calls.iter().any(|c| c.starts_with(&format!("-c {channel} "))), "{channel}: {calls:?}");
    }
}

#[ignore = "locale pack cut"]
#[test]
fn input_settings_are_kept_for_the_next_sign_in_under_thanksos() {
    let dir = env::temp_dir().join(format!("thanksos-settings-input-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let conf = dir.join("config.json");
    fs::write(&conf, r#"{"animations": false, "mouse_left_handed": "off"}"#).unwrap();
    keep_in(&conf, "mouse_left_handed", on_off(true)).unwrap();
    keep_in(&conf, "pointer_speed", json!(8)).unwrap();
    keep_in(&conf, a11y_session_key("/StickyKeys").unwrap(), on_off(false)).unwrap();
    let now = config::read(&conf);
    assert_eq!(Value::Object(now), json!({"animations": false, "mouse_left_handed": "on", "pointer_speed": 8, "a11y_sticky_keys": "off"}));
    let written = config::signature(&conf);
    keep_in(&conf, "pointer_speed", json!(8)).unwrap();
    assert_eq!(config::signature(&conf), written, "the same value is not written again");
    fs::write(&conf, "{").unwrap();
    assert!(keep_in(&conf, "pointer_speed", json!(9)).is_err(), "a broken file is not replaced");
    for prop in ["/StickyKeys", "/SlowKeys", "/BounceKeys", "/MouseKeys"] {
        assert!(a11y_session_key(prop).is_some());
    }
    assert!(a11y_session_key("/Nope").is_none());
    fs::remove_dir_all(&dir).unwrap();

    let own = session::Facts { sessiond: true, ..Default::default() };
    in_session(own, || assert!(thanksos_session() && !load_a11y_keyboard().until_sign_out));
    in_session(session::Facts { old_session: true, ..own }, || assert!(!thanksos_session()));
    in_session(session::Facts::default(), || assert!(!thanksos_session() && load_a11y_keyboard().until_sign_out));
}

#[test]
fn middle_paste_syncs_gtk3_and_gtk4_settings_ini() {
    let dir = env::temp_dir().join(format!("thanksos-settings-paste-gtk4-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("gtk-4.0")).unwrap();
    // Existing GTK4 file keeps its other keys
    fs::write(dir.join("gtk-4.0/settings.ini"), "[Settings]\ngtk-theme-name=Adwaita\n").unwrap();
    write_primary_paste_ini_files(&dir, false).unwrap();
    for sub in PRIMARY_PASTE_INI_DIRS {
        let t = fs::read_to_string(dir.join(sub).join("settings.ini")).unwrap();
        assert!(t.contains("gtk-enable-primary-paste=0"), "{sub}: {t}");
    }
    let g4 = fs::read_to_string(dir.join("gtk-4.0/settings.ini")).unwrap();
    assert!(g4.contains("gtk-theme-name=Adwaita"));
    write_primary_paste_ini_files(&dir, true).unwrap();
    for sub in PRIMARY_PASTE_INI_DIRS {
        let t = fs::read_to_string(dir.join(sub).join("settings.ini")).unwrap();
        assert!(t.contains("gtk-enable-primary-paste=1") && !t.contains("gtk-enable-primary-paste=0"));
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn middle_paste_lives_in_the_session_daemons_settings() {
    let dir = env::temp_dir().join(format!("thanksos-settings-paste-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (conf, ini) = (dir.join("config.json"), dir.join("settings.ini"));
    assert!(!session_middle_paste(&conf, &ini), "middle-click paste off by default");
    fs::write(&ini, "[Settings]\ngtk-enable-primary-paste = 1\n").unwrap();
    assert!(session_middle_paste(&conf, &ini));
    fs::write(&conf, r#"{"animations": false, "xsettings_extra": {"Gtk/MenuImages": 1}}"#).unwrap();
    set_session_middle_paste(&conf, false).unwrap();
    assert!(!session_middle_paste(&conf, &ini), "XSETTINGS win over the file");
    let now = config::read(&conf);
    assert_eq!((&now["animations"], &now["xsettings_extra"]["Gtk/MenuImages"]), (&json!(false), &json!(1)));
    set_session_middle_paste(&conf, true).unwrap();
    assert!(session_middle_paste(&conf, &ini));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn test_mouse_speed_notch_roundtrip_and_xf_name() {
    assert_eq!(speed_to_notch(0.0), 6);
    assert_eq!(speed_to_notch(-1.0), 1);
    assert_eq!(speed_to_notch(1.0), 11);
    for n in 1..=11 {
        let s = notch_to_speed(n);
        assert_eq!(speed_to_notch(s), n, "notch {n} -> speed {s}");
    }
    assert_eq!(
        xf_pointer_name("Endgame Gear HS Dongle (USB)"),
        "Endgame_Gear_HS_Dongle_USB"
    );
}

#[test]
fn test_pactl_json_parser_filters_monitors_and_computes_pct() {
    let info = r#"{"server_name":"PipeWire","default_sink_name":"sink1","default_source_name":"mic1"}"#;
    let sinks = r#"[
        {"name":"sink1","description":"USB Headphones","mute":false,"volume":{"front-left":{"value":32768},"front-right":{"value":65536}}}
    ]"#;
    let sources = r#"[
        {"name":"sink1.monitor","description":"Monitor of USB","monitor_source":"sink1","mute":false,"volume":{"front-left":{"value":65536}}},
        {"name":"mic1","description":"USB Microphone","mute":true,"volume":{"mono":{"value":49152}}}
    ]"#;
    let st = parse_pactl_state(info, sinks, sources).unwrap();
    assert_eq!(st.server, "PipeWire");
    assert_eq!(st.outputs.len(), 1);
    assert_eq!(st.outputs[0].volume, 100);
    assert!(st.outputs[0].is_default);
    assert_eq!(st.inputs.len(), 1);
    assert_eq!(st.inputs[0].name, "mic1");
    assert_eq!(st.inputs[0].volume, 75);
    assert!(st.inputs[0].mute);
}

#[test]
fn test_gio_mime_parser_and_mitigations_cmdline() {
    let sample = "Default application for 'text/plain': thanksos-notepad.desktop\n\
                  Registered applications:\n\
                  \tthanksos-notepad.desktop\n\
                  \torg.xfce.mousepad.desktop\n";
    let (def, apps) = parse_gio_mime_output(sample);
    assert_eq!(def, "thanksos-notepad.desktop");
    assert_eq!(apps, vec!["thanksos-notepad.desktop", "org.xfce.mousepad.desktop"]);

    assert!(parse_mitigations_cmdline("quiet splash"));
    assert!(!parse_mitigations_cmdline("quiet mitigations=off splash"));
    assert!(parse_mitigations_cmdline("mitigations=off mitigations=auto"));
}

#[test]
fn test_ini_update_preserves_siblings() {
    let tmp = env::temp_dir().join(format!("thanksos-settings-ini-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let ini = tmp.join("settings.ini");
    fs::write(&ini, "[Settings]\ngtk-theme-name=Dark\n").unwrap();
    update_ini_key(&ini, "Settings", "gtk-enable-primary-paste", "0").unwrap();
    let t = fs::read_to_string(&ini).unwrap();
    assert!(t.contains("gtk-theme-name=Dark"));
    assert!(t.contains("gtk-enable-primary-paste=0"));
    update_ini_key(&ini, "Settings", "gtk-enable-primary-paste", "1").unwrap();
    let t2 = fs::read_to_string(&ini).unwrap();
    assert!(t2.contains("gtk-enable-primary-paste=1"));
    assert!(!t2.contains("gtk-enable-primary-paste=0"));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_sandbox_gate_blocks_all_system_mutations() {
    let prev = env::var("THANKSOS_SETTINGS_DRY_RUN").ok();
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");

    assert!(set_mouse_left_handed(true).unwrap().starts_with("Dry-run:"));
    assert!(set_mouse_speed_notch(7, false).unwrap().starts_with("Dry-run:"));
    assert!(set_mouse_middle_paste(true).unwrap().starts_with("Dry-run:"));
    assert!(set_scroll_enabled(true).unwrap().starts_with("Dry-run:"));
    assert!(set_scroll_key("lines", "4").unwrap().starts_with("Dry-run:"));
    assert!(set_update_auto_enabled(true).unwrap().starts_with("Dry-run:"));
    assert!(set_update_auto_option("schedule", "weekly").unwrap().starts_with("Dry-run:"));
    assert!(run_update_check_now().unwrap().starts_with("Dry-run:"));
    assert!(set_brightness(&BrightnessState::default(), 70).unwrap().starts_with("Dry-run:"));
    assert!(set_gpu_power_limit(240).unwrap().starts_with("Dry-run:"));
    assert!(propagate_scale_env(2.0).unwrap().starts_with("Dry-run:"));
    assert!(set_sound_default(false, "sink1").unwrap().starts_with("Dry-run:"));
    assert!(set_sound_volume(false, "sink1", 50).unwrap().starts_with("Dry-run:"));
    assert!(set_sound_mute(false, "sink1", true).unwrap().starts_with("Dry-run:"));
    assert!(set_visual_effect_box("/general/box_move", true).unwrap().starts_with("Dry-run:"));
    assert!(set_a11y_key("/StickyKeys", true).unwrap().starts_with("Dry-run:"));
    assert!(set_battery_saver(true).unwrap().starts_with("Dry-run:"));
    assert!(set_charge_limit(80).unwrap().starts_with("Dry-run:"));
    assert!(set_cpu_power_unlock(true).unwrap().starts_with("Dry-run:"));
    assert!(set_fan_profile("performance").unwrap().starts_with("Dry-run:"));
    assert!(set_intel_psr_fix(true).unwrap().starts_with("Dry-run:"));
    assert!(set_laptop_extra("fn_lock", true).unwrap().starts_with("Dry-run:"));
    // Malformed values never reach the bus, dry run or not.
    assert!(set_fan_profile("x'; rm").is_err());
    assert!(set_laptop_extra("battery_care_limit", true).is_err());
    assert!(set_mitigations(true).unwrap().starts_with("Dry-run:"));
    assert!(set_autologin(true, "alice").unwrap().starts_with("Dry-run:"));
    assert!(set_ntp(true).unwrap().starts_with("Dry-run:"));
    assert!(set_local_rtc(true).unwrap().starts_with("Dry-run:"));
    assert!(set_default_app("thanksos-notepad.desktop", &["text/plain"]).unwrap().starts_with("Dry-run:"));
    assert!(set_default_app("thanksos-paint.desktop", &["image/png"]).is_err());
    assert!(set_touchpad_prop(TP_TAP, true).unwrap().starts_with("Dry-run:"));

    match prev {
        Some(v) => env::set_var("THANKSOS_SETTINGS_DRY_RUN", v),
        None => env::remove_var("THANKSOS_SETTINGS_DRY_RUN"),
    }
}

#[test]
fn test_conditional_sysfs_battery_touchpad_bluetooth() {
    let tmp = env::temp_dir().join(format!("thanksos-settings-sysfs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("sys/class/power_supply/BAT0")).unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/type"), "Battery\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/status"), "Discharging\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/energy_now"), "40000000\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/energy_full"), "50000000\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/energy_full_design"), "55000000\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/power_now"), "10000000\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/cycle_count"), "42\n").unwrap();
    fs::write(tmp.join("sys/class/power_supply/BAT0/charge_control_end_threshold"), "80\n").unwrap();

    fs::create_dir_all(tmp.join("run/udev/data")).unwrap();
    fs::write(tmp.join("run/udev/data/c13:64"), "E:ID_INPUT_TOUCHPAD=1\n").unwrap();

    fs::create_dir_all(tmp.join("sys/class/bluetooth/hci0")).unwrap();
    fs::create_dir_all(tmp.join("sys/class/rfkill/rfkill0")).unwrap();
    fs::write(tmp.join("sys/class/rfkill/rfkill0/type"), "bluetooth\n").unwrap();
    fs::write(tmp.join("sys/class/rfkill/rfkill0/hard"), "0\n").unwrap();
    fs::write(tmp.join("sys/class/rfkill/rfkill0/soft"), "0\n").unwrap();

    let prev = env::var("THANKSOS_SETTINGS_ROOT").ok();
    env::set_var("THANKSOS_SETTINGS_ROOT", &tmp);

    assert!(has_battery());
    let bs = load_battery_state();
    assert!(bs.present);
    assert!(bs.health_text.contains("91%"));
    assert_eq!(bs.charge_limit_current, Some(80));
    assert!(has_touchpad());
    assert!(has_bluetooth());
    let bt = load_bluetooth_state();
    assert_eq!(bt.adapters.len(), 1);
    assert_eq!(bt.adapters[0].hci, "hci0");
    assert_eq!(bt.adapters[0].blocked, None);

    match prev {
        Some(v) => env::set_var("THANKSOS_SETTINGS_ROOT", v),
        None => env::remove_var("THANKSOS_SETTINGS_ROOT"),
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_notif_sender_state_transitions_and_dry_run() {
    let mut st = NotifSendersState {
        senders: vec!["AlphaApp".into(), "BetaMail".into()],
        quiet_apps: Vec::new(),
        muted_apps: Vec::new(),
    };
    assert_eq!(
        notif_sender_mode("AlphaApp", &st.quiet_apps, &st.muted_apps),
        NotifSenderMode::On
    );

    // On -> Quiet
    set_notif_sender_mode(
        "AlphaApp",
        NotifSenderMode::Quiet,
        &mut st.quiet_apps,
        &mut st.muted_apps,
    );
    assert_eq!(
        notif_sender_mode("AlphaApp", &st.quiet_apps, &st.muted_apps),
        NotifSenderMode::Quiet
    );
    assert_eq!(st.quiet_apps, vec!["AlphaApp".to_string()]);
    assert!(st.muted_apps.is_empty());

    // Quiet -> Off
    set_notif_sender_mode(
        "AlphaApp",
        NotifSenderMode::Off,
        &mut st.quiet_apps,
        &mut st.muted_apps,
    );
    assert_eq!(
        notif_sender_mode("AlphaApp", &st.quiet_apps, &st.muted_apps),
        NotifSenderMode::Off
    );
    assert!(st.quiet_apps.is_empty());
    assert_eq!(st.muted_apps, vec!["AlphaApp".to_string()]);

    // Off -> On
    set_notif_sender_mode(
        "AlphaApp",
        NotifSenderMode::On,
        &mut st.quiet_apps,
        &mut st.muted_apps,
    );
    assert_eq!(
        notif_sender_mode("AlphaApp", &st.quiet_apps, &st.muted_apps),
        NotifSenderMode::On
    );
    assert!(st.quiet_apps.is_empty());
    assert!(st.muted_apps.is_empty());

    // Dry-run respects sandbox gate and emits thanksos-actioncenter --set command
    let prev = env::var("THANKSOS_SETTINGS_DRY_RUN").ok();
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
    let msg = apply_notif_sender_mode("BetaMail", NotifSenderMode::Quiet, &mut st).unwrap();
    assert!(msg.starts_with("Dry-run:"));
    assert!(msg.contains("thanksos-actioncenter --set"));
    assert!(msg.contains("quiet_apps=[\"BetaMail\"]"));
    assert!(msg.contains("muted_apps=[]"));
    match prev {
        Some(v) => env::set_var("THANKSOS_SETTINGS_DRY_RUN", v),
        None => env::remove_var("THANKSOS_SETTINGS_DRY_RUN"),
    }
}

#[ignore = "locale pack cut"]
#[test]
fn evdev_layout_section_parses_sorted_and_filtered() {
    let src = "! model\n  pc105   Generic 105-key PC\n\n! layout\n  us   English (US)\n  ua   Ukrainian\n  de   German\n  ru   Ru\n  by   Belarusian\n  xx   Some Russian-based layout\n  custom   A user-defined custom Layout\n  bad(x)   Junk\n  us   English (US) again\n\n! variant\n  nodeadkeys   de: German (no dead keys)\n";
    let cat = parse_evdev_layouts(src);
    let codes: Vec<&str> = cat.iter().map(|l| l.code.as_str()).collect();
    assert_eq!(codes, ["by", "us", "de", "ua"], "sorted by name, variants and models ignored");
    assert!(!codes.contains(&"ru") && !codes.contains(&"custom") && !codes.contains(&"xx"));
    assert_eq!(cat[1].name, "English (US)", "first entry of a repeated code wins");
    assert!(parse_evdev_layouts("! model\n  pc105 Generic\n").is_empty());
}

#[test]
fn missing_evdev_lst_falls_back_to_a_clean_international_list() {
    let fb = xkb_catalog_from(None);
    assert!(fb.len() >= 30, "{} layouts", fb.len());
    assert_eq!(xkb_catalog_from(Some("garbage")), fb, "an unreadable file also falls back");
    for l in &fb {
        assert!(!excluded_layout(&l.code, &l.name), "{l:?}");
        assert!(xkb_token(&l.code) && l.code.len() <= 5, "{l:?}");
    }
    for want in ["us", "ua", "de", "es", "fr", "pl", "cz", "it", "pt", "gb", "nl", "se", "no", "fi", "tr", "jp", "kr", "il", "gr", "ro", "hu", "sk", "bg", "lt", "lv", "ee", "ca", "ch"] {
        assert!(fb.iter().any(|l| l.code == want), "{want} missing");
    }
    // The real system list, when present, never offers the excluded layouts either.
    assert!(xkb_layout_catalog().iter().all(|l| !excluded_layout(&l.code, &l.name)));
}

#[test]
fn add_picker_search_finds_layouts_by_name_or_code() {
    let opts: Vec<(String, String)> =
        fallback_xkb_layouts().into_iter().map(|l| (l.code.clone(), format!("{} ({})", l.name, l.code))).collect();
    let hit = |q: &str| crate::dropdown::filter(&opts, q).into_iter().map(|i| opts[i].0.as_str()).collect::<Vec<_>>();
    for (q, code) in [("sp", "es"), ("es", "es"), ("ger", "de"), ("de", "de"), ("pol", "pl"), ("pl", "pl"), ("UKR", "ua")] {
        assert!(hit(q).contains(&code), "{q} should find {code}: {:?}", hit(q));
    }
    let active = vec![("us".to_string(), String::new()), ("ua".to_string(), String::new())];
    let add = add_layout_options(&active);
    assert!(!add.iter().any(|(c, _)| c == "us" || c == "ua"), "active layouts are not offered again");
    assert!(add.iter().all(|(c, l)| !excluded_layout(c, l)));
}

#[ignore = "locale pack cut"]
#[test]
fn layout_rows_are_numbered_and_keep_their_variants() {
    let pairs = active_layout_pairs("us,de,ua", ",nodeadkeys");
    assert_eq!(pairs, [("us".into(), "".into()), ("de".into(), "nodeadkeys".into()), ("ua".into(), "".into())]);
    assert_eq!(layout_row_label(0, &pairs[0]), "1. English (US) [us]");
    assert_eq!(layout_row_label(1, &pairs[1]), "2. German (nodeadkeys) [de]");
    assert_eq!(layout_row_label(2, &pairs[2]), "3. Ukrainian [ua]");
    assert_eq!(xkb_layout_name("hr", ""), "Croatian", "names beyond the old table come from the catalog");
    assert!(active_layout_pairs("", "").is_empty());
}

#[test]
fn layout_edits_add_remove_reorder_within_one_to_four() {
    let p = |v: &[(&str, &str)]| v.iter().map(|(l, x)| (l.to_string(), x.to_string())).collect::<Vec<LayoutPair>>();
    let cur = p(&[("us", ""), ("de", "nodeadkeys"), ("ua", "")]);
    assert_eq!(edit_layout_pairs(&cur, &LayoutEdit::Up(1)).unwrap(), p(&[("de", "nodeadkeys"), ("us", ""), ("ua", "")]), "variant moves along");
    assert_eq!(edit_layout_pairs(&cur, &LayoutEdit::Down(1)).unwrap(), p(&[("us", ""), ("ua", ""), ("de", "nodeadkeys")]));
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Up(0)).is_err());
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Down(2)).is_err());
    assert_eq!(edit_layout_pairs(&cur, &LayoutEdit::Remove(0)).unwrap(), p(&[("de", "nodeadkeys"), ("ua", "")]));
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Remove(9)).is_err());
    assert!(edit_layout_pairs(&p(&[("ua", "")]), &LayoutEdit::Remove(0)).is_err(), "never zero layouts");
    let four = edit_layout_pairs(&cur, &LayoutEdit::Add("pl".into())).unwrap();
    assert_eq!(four.last().unwrap(), &("pl".to_string(), String::new()));
    assert!(edit_layout_pairs(&four, &LayoutEdit::Add("es".into())).is_err(), "X11 keeps four groups");
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Add("de".into())).is_err(), "no duplicates");
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Add("us,ua".into())).is_err());
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Add("-x".into())).is_err());
    assert!(edit_layout_pairs(&cur, &LayoutEdit::Add("ru".into())).is_err(), "zero Russian XKB");
    assert!(set_xkb_layouts("us,ru").is_err(), "zero Russian XKB");
    assert!(set_xkb_layout_pairs(&p(&[("us", ""), ("ru", "")])).is_err());
    assert_eq!(parse_layout_edit("up:2"), Some(LayoutEdit::Up(2)));
    assert_eq!(parse_layout_edit("rm:0"), Some(LayoutEdit::Remove(0)));
    assert_eq!(parse_layout_edit("add:fr"), Some(LayoutEdit::Add("fr".into())));
    assert_eq!(parse_layout_edit("up:x"), None);
    assert_eq!(parse_layout_edit("zap:1"), None);
    assert!(set_xkb_layout_pairs(&[]).is_err());
    assert!(set_xkb_layout_pairs(&p(&[("us", ""), ("ua", ""), ("de", ""), ("pl", ""), ("fr", "")])).is_err());
}

#[test]
fn keyboard_json_becomes_setxkbmap_arguments() {
    let doc = |v: Value| v.as_object().unwrap().clone();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let release = doc(json!({"layouts": ["us", "ua"], "variants": ["", ""], "switch": "ctrl_shift_release", "options": ["compose:menu"], "model": ""}));
    assert_eq!(
        keyboard_setxkbmap_args(&release, "grp:alt_shift_toggle,caps:menu").unwrap(),
        s(&["-layout", "us,ua", "-variant", ",", "-option", "", "-option", "compose:menu"]),
        "release switch: no grp: option, the file's options replace the live ones"
    );
    let grp = doc(json!({"layouts": ["us", "de"], "variants": ["", "nodeadkeys"], "switch": "grp:win_space_toggle", "model": "pc105"}));
    assert_eq!(
        keyboard_setxkbmap_args(&grp, "caps:menu,grp:alt_shift_toggle").unwrap(),
        s(&["-model", "pc105", "-layout", "us,de", "-variant", ",nodeadkeys", "-option", "", "-option", "caps:menu,grp:win_space_toggle"]),
        "no options in the file: the live ones stay, the grp: one is replaced"
    );
    let none = doc(json!({"layouts": ["us"], "switch": "", "options": []}));
    assert_eq!(keyboard_setxkbmap_args(&none, "caps:menu").unwrap(), s(&["-layout", "us", "-variant", "", "-option", ""]));
    assert_eq!(keyboard_setxkbmap_args(&doc(json!({"layouts": []})), ""), None, "no layouts: XKB untouched");
    let junk = doc(json!({"layouts": ["us", "-display", "ua"], "switch": "grp:x;y", "options": ["a b"]}));
    assert_eq!(keyboard_setxkbmap_args(&junk, "").unwrap(), s(&["-layout", "us,ua", "-variant", ",", "-option", ""]));
    for (lays, _) in KEYBOARD_LAYOUT_CHOICES {
        assert!(lays.split(',').all(|l| l.len() == 2 && xkb_token(l)), "{lays}");
    }
}

#[test]
fn scale_env_pairs_avoids_gtk_and_qt_fractional_double_scaling() {
    assert_eq!(
        scale_env_pairs(1.5),
        vec![
            "WINIT_X11_SCALE_FACTOR=1.5",
            "QT_SCREEN_SCALE_FACTORS=1.5;1.5;1.5;1.5;1.5;1.5;1.5;1.5",
            "GDK_SCALE=1",
            "GDK_DPI_SCALE=1.5",
        ]
    );
    assert_eq!(
        scale_env_pairs(1.75),
        vec![
            "WINIT_X11_SCALE_FACTOR=1.75",
            "QT_SCREEN_SCALE_FACTORS=1.75;1.75;1.75;1.75;1.75;1.75;1.75;1.75",
            "GDK_SCALE=1",
            "GDK_DPI_SCALE=1.75",
        ]
    );
    assert_eq!(
        scale_env_pairs(2.0),
        vec![
            "WINIT_X11_SCALE_FACTOR=2",
            "QT_SCREEN_SCALE_FACTORS=2;2;2;2;2;2;2;2",
            "GDK_SCALE=2",
            "GDK_DPI_SCALE=1",
        ]
    );
    assert!(scale_env_pairs(1.25).iter().all(|p| !p.starts_with("QT_SCALE_FACTOR=")));
}

#[test]
fn touchpad_session_keys_udev_detection_and_lg_charge_priority() {
    assert_eq!(touchpad_session_key(TP_ENABLED), Some("touchpad_enabled"));
    assert_eq!(touchpad_session_key(TP_TAP), Some("touchpad_tap_to_click"));
    assert_eq!(touchpad_session_key(TP_NATURAL), Some("touchpad_natural_scroll"));
    assert_eq!(touchpad_session_key(TP_DWT), Some("touchpad_disable_while_typing"));
    assert_eq!(touchpad_session_key("Other"), None);

    let r = FakeSys::new("tp-udev");
    r.put("sys/class/input/event7/dev", "13:71\n");
    r.put("run/udev/data/c13:71", "E:ID_INPUT=1\nE:ID_INPUT_TOUCHPAD=1\n");
    r.put("sys/class/input/event8/dev", "13:72\n");
    r.put("run/udev/data/c13:72", "E:ID_INPUT=1\nE:ID_INPUT_MOUSE=1\n");

    let tp = XinputPointer {
        id: "10".into(),
        name: "SynPS/2".into(),
        props: HashMap::from([("Device Node".into(), "\"/dev/input/event7\"".into())]),
        floating: false,
    };
    let mouse_with_tap_prop = XinputPointer {
        id: "11".into(),
        name: "Gaming Mouse".into(),
        props: HashMap::from([
            ("Device Node".into(), "\"/dev/input/event8\"".into()),
            (TP_TAP.into(), "0".into()),
        ]),
        floating: false,
    };
    assert!(is_touchpad_pointer_at(&r.0, &tp));
    assert!(!is_touchpad_pointer_at(&r.0, &mouse_with_tap_prop));

    // LG Gram exposes both lg-laptop/battery_care_limit and generic charge_control_end_threshold:
    // lg-laptop MUST win so only [100, 80] are offered.
    r.put("sys/class/power_supply/BAT0/type", "Battery\n");
    r.put("sys/class/power_supply/BAT0/charge_control_end_threshold", "80\n");
    r.put("sys/devices/platform/lg-laptop/battery_care_limit", "80\n");
    let lg = lt_charge(&r.0);
    assert_eq!(lg.kind, "lg-laptop");
    assert_eq!(lg.choices, vec![100, 80]);
}

/// A fake home + runtime dir + /proc for the wheel helper.
struct WheelTree(FakeSys);
impl WheelTree {
    fn new(tag: &str) -> Self {
        Self(FakeSys::new(&format!("wheel-{tag}")))
    }
    fn p(&self, rel: &str) -> PathBuf {
        self.0 .0.join(rel)
    }
    fn env(&self, display: &str, factor: bool) -> WheelHelperEnv {
        WheelHelperEnv {
            runtime_dir: Some(self.p("run")),
            display: display.into(),
            config_file: self.p("home/.config/thanksos/scroll/config.json"),
            bin_paths: vec![
                self.p("usr/bin/thanksos-scroll-watch"),
                self.p("home/.local/bin/thanksos-scroll-watch"),
                self.p("home/.local/libexec/thanksos/thanksos-scroll-watch"),
                self.p("usr/lib/thanksos/thanksos-scroll/thanksos-scroll-watch"),
            ],
            proc_dir: self.p("proc"),
            driver_has_factor: factor,
        }
    }
    /// A running helper: its status file plus a live `/proc/<pid>/comm`.
    fn running(&self, display_num: &str, pid: u32, driver: &str) {
        self.0.put(
            &format!("run/thanksos-scroll_{display_num}.status.json"),
            &format!(r#"{{"pid": {pid}, "worker_pid": {}, "display": ":{display_num}", "driver": "{driver}", "enabled": true, "lines": 3}}"#, pid + 1),
        );
        self.0.put(&format!("proc/{pid}/comm"), "thanksos-scroll-wat\n");
    }
}

fn no_legacy() -> Option<(i32, String, String)> {
    panic!("the old thanksos-scroll tool must not run while thanksos-scroll-watch is found")
}

#[test]
fn wheel_helper_running_from_its_status_file_is_active() {
    let t = WheelTree::new("running");
    t.running("0", 4242, "patched");
    t.0.put("home/.config/thanksos/scroll/config.json", r#"{"lines": 5, "rules": ["mpv=leave"]}"#);
    let w = detect_wheel_helper(&t.env(":0", false), no_legacy);
    assert!(w.installed && w.running && w.patched && w.enabled, "{w:?}");
    assert!(w.available() && w.active());
    assert_eq!(w.lines, 5, "lines come from the settings file the helper reloads");
    assert_eq!(w.status, "Helper running · 5 lines/notch · driver patched");
    // Another display string format still finds the helper of this session.
    let w = detect_wheel_helper(&t.env("localhost:0.0", false), no_legacy);
    assert!(w.active(), "{w:?}");
    let w = detect_wheel_helper(&t.env(":7", false), no_legacy);
    assert!(w.active(), "any live status file counts: {w:?}");
}

#[test]
fn wheel_helper_found_at_every_install_path() {
    let rels = [
        "usr/bin/thanksos-scroll-watch",
        "home/.local/bin/thanksos-scroll-watch",
        "home/.local/libexec/thanksos/thanksos-scroll-watch",
        "usr/lib/thanksos/thanksos-scroll/thanksos-scroll-watch",
    ];
    for rel in rels {
        let t = WheelTree::new(&format!("bin-{}", rel.replace('/', "_")));
        t.0.put(rel, "\x7fELF");
        let w = detect_wheel_helper(&t.env(":0", true), no_legacy);
        assert!(w.installed && !w.running && w.available() && !w.active(), "{rel}: {w:?}");
        assert_eq!(w.status, "Helper stopped (values saved for next start)", "{rel}");
        assert!(!w.status.contains("not installed"), "{rel}");
    }
    // The usual layout: ~/.local/bin/thanksos-scroll-watch -> ../libexec/thanksos/thanksos-scroll-watch.
    let t = WheelTree::new("symlink");
    t.0.put("home/.local/libexec/thanksos/thanksos-scroll-watch", "\x7fELF");
    fs::create_dir_all(t.p("home/.local/bin")).unwrap();
    std::os::unix::fs::symlink(
        t.p("home/.local/libexec/thanksos/thanksos-scroll-watch"),
        t.p("home/.local/bin/thanksos-scroll-watch"),
    )
    .unwrap();
    fs::remove_file(t.p("home/.local/libexec/thanksos/thanksos-scroll-watch")).unwrap();
    let w = detect_wheel_helper(&t.env(":0", true), || None);
    assert!(!w.installed, "a dangling symlink is not an install: {w:?}");
    t.0.put("home/.local/libexec/thanksos/thanksos-scroll-watch", "\x7fELF");
    let w = detect_wheel_helper(&t.env(":0", true), no_legacy);
    assert!(w.installed && w.available(), "{w:?}");
}

#[ignore = "locale pack cut"]
#[test]
fn wheel_helper_absent_gives_the_honest_warning() {
    let t = WheelTree::new("absent");
    let w = detect_wheel_helper(&t.env(":0", true), || None);
    assert!(!w.installed && !w.running && !w.available() && !w.active(), "{w:?}");
    assert_eq!(w.status, "Wheel helper (thanksos-scroll-watch) is not installed");
    assert_ne!(
        crate::l10n::tr_scroll_status("uk", &w.status),
        w.status,
        "the warning has a Ukrainian translation"
    );
    // A stale status file (helper gone, or the pid now belongs to another program) is ignored.
    t.0.put("run/thanksos-scroll_0.status.json", r#"{"pid": 999, "driver": "patched"}"#);
    let w = detect_wheel_helper(&t.env(":0", false), || None);
    assert!(!w.installed && !w.running, "{w:?}");
    t.0.put("proc/999/comm", "bash\n");
    let w = detect_wheel_helper(&t.env(":0", false), || None);
    assert!(!w.installed && !w.running, "{w:?}");
    // No runtime dir at all.
    let mut env = t.env(":0", false);
    env.runtime_dir = None;
    assert!(!detect_wheel_helper(&env, || None).installed);
}

#[test]
fn wheel_helper_warns_when_disabled_or_driver_unpatched() {
    let t = WheelTree::new("states");
    t.running("0", 77, "without the property");
    let w = detect_wheel_helper(&t.env(":0", false), no_legacy);
    assert!(w.running && !w.patched && !w.available() && !w.active(), "{w:?}");
    assert_eq!(w.status, "X input driver has no wheel-factor property");
    // xinput shows the factor property: the driver is patched after all.
    assert!(detect_wheel_helper(&t.env(":0", true), no_legacy).active());

    t.running("0", 77, "patched");
    t.0.put("home/.config/thanksos/scroll/config.json", r#"{"enabled": false, "lines": 3}"#);
    let w = detect_wheel_helper(&t.env(":0", false), no_legacy);
    assert!(w.available() && !w.active() && !w.enabled, "{w:?}");
    assert_eq!(w.status, "Wheel scaling is off (1 step per notch)");
}

#[test]
fn wheel_helper_falls_back_to_the_old_command_line_tool() {
    let t = WheelTree::new("legacy");
    let out = r#"{"settings": {"enabled": true, "lines": 4, "modifier_once": false}, "system": {"driver_file": "patched"}, "running": true}"#;
    let w = detect_wheel_helper(&t.env(":0", false), || Some((0, out.into(), String::new())));
    assert!(w.installed && w.active() && !w.modifier_once, "{w:?}");
    assert_eq!(w.status, "Helper running · 4 lines/notch · driver patched");
    let w = detect_wheel_helper(&t.env(":0", false), || Some((2, String::new(), "no display\n".into())));
    assert!(!w.available());
    assert_eq!(w.status, "no display");
}

#[test]
fn wheel_settings_are_saved_where_the_helper_reloads_them() {
    let t = WheelTree::new("save");
    let cfg = t.p("home/.config/thanksos/scroll/config.json");
    t.0.put("home/.config/thanksos/scroll/config.json", r#"{"rules": ["mpv=leave"]}"#);
    save_wheel_setting(&cfg, "lines", "7").unwrap();
    save_wheel_setting(&cfg, "enabled", "false").unwrap();
    save_wheel_setting(&cfg, "modifier_once", "true").unwrap();
    let m = config::read(&cfg);
    assert_eq!(m.get("lines"), Some(&json!(7)));
    assert_eq!(m.get("enabled"), Some(&json!(false)));
    assert_eq!(m.get("modifier_once"), Some(&json!(true)));
    assert_eq!(m.get("rules"), Some(&json!(["mpv=leave"])), "per-program rules stay");
    for (k, v) in [("lines", "0"), ("lines", "21"), ("lines", "x"), ("enabled", "maybe"), ("factor", "3")] {
        assert!(save_wheel_setting(&cfg, k, v).is_err(), "{k}={v} refused");
    }
    assert_eq!(config::read(&cfg).get("lines"), Some(&json!(7)));
    let w = detect_wheel_helper(&t.env(":0", true), || None);
    assert_eq!((w.lines, w.enabled, w.modifier_once), (7, false, true));
}
