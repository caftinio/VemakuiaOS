// Tests moved from src/services/chargelimit.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{ok, refusals, temp_root, Bench, MockRunner, TempRoot};

const BAT: &str = "/sys/class/power_supply/BAT0";

fn battery(tag: &str) -> (TempRoot, Arc<MockRunner>) {
    let r = temp_root(tag);
    r.write(&format!("{BAT}/type"), "Battery\n");
    r.write(&format!("{BAT}/{END}"), "100\n");
    r.write(&format!("{BAT}/{START}"), "90\n");
    // A mouse's battery is not the computer's.
    r.write("/sys/class/power_supply/hid/type", "Battery\n");
    r.write("/sys/class/power_supply/hid/scope", "Device\n");
    r.write(&format!("/sys/class/power_supply/hid/{END}"), "100\n");
    (r, MockRunner::new(|_, _| ok("")))
}

fn bench(r: &TempRoot, run: &Arc<MockRunner>) -> Bench {
    Bench::new(&r.config(), Arc::new(ChargeLimit::new(r.config(), run.clone())))
}

#[test]
fn the_limit_is_written_kept_and_the_boot_unit_enabled_once() {
    let (r, run) = battery("cl-set");
    r.write(PACKAGED_UNIT, "[Unit]\n");
    let b = bench(&r, &run);
    let v = b.json("SetChargeLimit", &(80u32,));
    assert_eq!((&v["applied"], &v["previous"], &v["persisted"]), (&json!(80), &json!(100), &json!(true)));
    assert_eq!(v["files"], json!([format!("{BAT}/{END}")]));
    assert_eq!(r.read(&format!("{BAT}/{END}")), "80\n");
    assert_eq!(r.read(&format!("{BAT}/{START}")), "75\n");
    assert_eq!(r.read(&format!("/sys/class/power_supply/hid/{END}")), "100\n");
    assert_eq!(run.lines(), [format!("Systemctl enable {UNIT_NAME}"), "Systemctl daemon-reload".into()]);
    let i = b.json("GetInfo", &());
    assert_eq!((&i["kind"], &i["current"], &i["stored"]), (&json!("standard"), &json!(80), &json!(80)));
    b.json("SetChargeLimit", &(90u32,));
    assert_eq!(run.lines().len(), 2, "an administrator's later choice stays");
    // Lower to 60 % (start drops to 55 %), then return to 100 %: start threshold must reset!
    b.json("SetChargeLimit", &(60u32,));
    assert_eq!((r.read(&format!("{BAT}/{END}")), r.read(&format!("{BAT}/{START}"))), ("60\n".into(), "55\n".into()));
    b.json("SetChargeLimit", &(100u32,));
    assert_eq!(r.read(&format!("{BAT}/{END}")), "100\n");
    assert_eq!(r.read(&format!("{BAT}/{START}")), "0\n", "start threshold resets so 56..99% can charge");
}

#[test]
fn a_driver_that_does_not_take_the_value_gets_the_old_ones_back() {
    let (r, run) = battery("cl-undo");
    // The second battery's file cannot be written: it is read-only.
    let second = format!("/sys/class/power_supply/BAT1/{END}");
    r.write("/sys/class/power_supply/BAT1/type", "Battery\n");
    r.link(&second, "/dev/null");
    // A device file is no regular file: not a limit file at all.
    assert_eq!(bench(&r, &run).json("GetInfo", &())["files"], json!([format!("{BAT}/{END}")]));
    std::fs::remove_file(r.path(&second)).unwrap();
    r.write(&second, "100\n");
    let s = ChargeLimit::new(r.config(), run);
    let files = vec![r.path(&format!("{BAT}/{END}")), r.path("/sys/class/power_supply/BAT2/gone")];
    assert!(s.write_all(Kind::Standard, &files, 60).is_err());
    assert_eq!(r.read(&format!("{BAT}/{END}")), "100\n");
    assert_eq!(r.read(&format!("{BAT}/{START}")), "90\n");
}

#[test]
fn wrong_values_never_reach_the_prompt() {
    let (r, run) = battery("cl-bad");
    let b = bench(&r, &run);
    for n in [0u32, 101, u32::MAX] {
        assert_eq!(b.error("SetChargeLimit", &(n,)), "Invalid", "{n}");
    }
    assert!(b.auth.asked.lock().unwrap().is_empty());
    // What the battery driver takes is looked at only after polkit.
    assert_eq!(b.error("SetChargeLimit", &(19u32,)), "Invalid");
    assert_eq!(b.auth.asked.lock().unwrap().len(), 1);
    let r = temp_root("cl-none");
    assert_eq!(bench(&r, &run).error("SetChargeLimit", &(80u32,)), "Invalid");
    assert_eq!(bench(&r, &run).json("GetInfo", &())["kind"], Value::Null);
    r.write(DRIVER_FILE, "100\n");
    let b = bench(&r, &run);
    assert_eq!(b.error("SetChargeLimit", &(90u32,)), "Invalid");
    assert_eq!(b.json("SetChargeLimit", &(80u32,))["kind"], "vendor");
    assert_eq!(r.read(DRIVER_FILE), "80\n");
    assert!(run.lines().is_empty(), "no packaged unit: nothing to enable");
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let (r, run) = battery("cl-deny");
        let b = Bench::with(&r.config(), Arc::new(ChargeLimit::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("SetChargeLimit", &(80u32,)), kind);
        assert_eq!(r.read(&format!("{BAT}/{END}")), "100\n");
        assert!(!r.path("/var/lib/thanksos-settings/charge-limit.json").exists());
    }
}

#[test]
fn lg_laptop_prefers_battery_care_limit_over_generic_end_threshold() {
    // LG Gram exposes both generic charge_control_end_threshold and lg-laptop/battery_care_limit.
    let (r, run) = battery("cl-lg-both");
    r.write(DRIVER_FILE, "100\n");
    let b = bench(&r, &run);
    let info = b.json("GetInfo", &());
    assert_eq!((&info["kind"], &info["backend"], &info["choices"]), (&json!("vendor"), &json!("lg-laptop"), &json!([80, 100])));
    assert_eq!(info["files"], json!([DRIVER_FILE]));
    assert_eq!(b.error("SetChargeLimit", &(90u32,)), "Invalid");
    let applied = b.json("SetChargeLimit", &(80u32,));
    assert_eq!((&applied["backend"], &applied["applied"]), (&json!("lg-laptop"), &json!(80)));
    assert_eq!(r.read(DRIVER_FILE), "80\n");
    assert_eq!(r.read(&format!("{BAT}/{END}")), "100\n", "generic hook untouched");
    // Boot helper applies the stored 80% through the LG backend cleanly.
    r.write(DRIVER_FILE, "100\n");
    let msgs = std::sync::Mutex::new(Vec::<String>::new());
    assert_eq!(
        boot_apply_with(r.config(), run, std::time::Duration::ZERO, |_| {}, &|m| msgs.lock().unwrap().push(m.to_string())),
        0
    );
    assert_eq!(r.read(DRIVER_FILE), "80\n");
    assert!(msgs.lock().unwrap().iter().any(|m| m.contains("80 %")));
}

#[test]
fn chargelimit_boot_handles_missing_record_missing_hw_and_all_backends() {
    let r = temp_root("cl-boot-empty");
    let run = MockRunner::new(|_, _| ok(""));
    assert_eq!(boot_apply_with(r.config(), run.clone(), std::time::Duration::ZERO, |_| {}, &|_| {}), 0);
    r.write("/var/lib/thanksos-settings/charge-limit.json", r#"{"limit": 80}"#);
    assert_eq!(boot_apply_with(r.config(), run.clone(), std::time::Duration::ZERO, |_| {}, &|_| {}), 1);
    r.write("/sys/bus/platform/drivers/acer-wmi/acer-wmi/health_mode", "0\n");
    assert_eq!(boot_apply_with(r.config(), run, std::time::Duration::ZERO, |_| {}, &|_| {}), 0);
    assert_eq!(r.read("/sys/bus/platform/drivers/acer-wmi/acer-wmi/health_mode"), "1\n");
}

// ----- laptop page --------------------------------------------------------------------

const LG: &str = "/sys/devices/platform/lg-laptop";
const MMIO_PL1: &str = "/sys/class/powercap/intel-rapl-mmio:0/constraint_0_power_limit_uw";
const MSR_PL1: &str = "/sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw";
const MSR_MAX: &str = "/sys/class/powercap/intel-rapl:0/constraint_0_max_power_uw";

fn thermald(active: bool) -> Arc<MockRunner> {
    MockRunner::new(move |t, a| match (t, a) {
        (Tool::Systemctl, ["is-active", _]) => ok(if active { "active\n" } else { "inactive\n" }),
        _ => ok(""),
    })
}

/// A laptop with the lg-laptop driver, Intel RAPL (MMIO clamped to 15 W) and an i915 display.
fn vendor_laptop(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write(&format!("{BAT}/type"), "Battery\n");
    r.write("/sys/class/dmi/id/sys_vendor", "Vendor Inc.\n");
    r.write("/sys/class/dmi/id/product_name", "Laptop 16\n");
    r.write("/sys/class/dmi/id/chassis_type", "10\n");
    r.write(&format!("{LG}/fan_mode"), "0\n");
    r.write(DRIVER_FILE, "100\n");
    for k in ["fn_lock", "usb_charge", "reader_mode"] {
        r.write(&format!("{LG}/{k}"), "0\n");
    }
    r.write(MMIO_PL1, "15000000\n");
    r.write("/sys/class/powercap/intel-rapl-mmio:0/constraint_0_max_power_uw", "0\n");
    r.write(MSR_PL1, "64000000\n");
    r.write(MSR_MAX, "28000000\n");
    r.write("/usr/lib/systemd/system/thermald.service", "[Unit]\n");
    r.write("/sys/module/i915/parameters/enable_psr", "1\n");
    r
}

#[test]
fn a_vendor_laptop_reports_every_control() {
    let r = vendor_laptop("lt-info");
    let run = thermald(true);
    let i = bench(&r, &run).json("GetLaptopInfo", &());
    assert_eq!((&i["is_laptop"], &i["vendor"], &i["product"]), (&json!(true), &json!("Vendor Inc."), &json!("Laptop 16")));
    let c = &i["cpu_power"];
    assert_eq!(
        (&c["supported"], &c["unlocked"], &c["pl1_watts"], &c["max_watts"], &c["mmio_present"]),
        (&json!(true), &json!(false), &json!(15), &json!(28), &json!(true))
    );
    assert_eq!((&c["thermald_active"], &c["thermald_installed"]), (&json!(true), &json!(true)));
    let f = &i["fan"];
    assert_eq!((&f["backend"], &f["current"]), (&json!("lg-laptop"), &json!("normal")));
    let ids: Vec<&str> = f["choices"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["normal", "silent", "performance", "no-noise"]);
    let b = &i["charge_limit"];
    assert_eq!((&b["kind"], &b["percent"], &b["values"]), (&json!("lg-laptop"), &json!(100), &json!([80, 100])));
    let p = &i["intel_psr"];
    assert_eq!((&p["supported"], &p["disabled"], &p["active_now"], &p["needs_reboot"]), (&json!(true), &json!(false), &json!(false), &json!(false)));
    let keys: Vec<&str> = i["extras"].as_array().unwrap().iter().map(|e| e["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["fn_lock", "usb_charge", "reader_mode"]);
    // The standard GetInfo keeps its old answer for this driver.
    let g = bench(&r, &run).json("GetInfo", &());
    assert_eq!((&g["kind"], &g["current"], &g["choices"]), (&json!("vendor"), &json!(100), &json!([80, 100])));
}

#[test]
fn the_cpu_unlock_raises_mmio_never_lowers_msr_and_comes_back() {
    let r = vendor_laptop("lt-cpu");
    let run = thermald(true);
    let b = bench(&r, &run);
    let v = b.json("SetCpuPowerUnlock", &(true,));
    assert_eq!((&v["ok"], &v["unlocked"], &v["max_watts"], &v["pl1_watts"]), (&json!(true), &json!(true), &json!(28), &json!(28)));
    assert_eq!(r.read(MMIO_PL1), "28000000\n");
    assert_eq!(r.read(MSR_PL1), "64000000\n", "a higher MSR limit is never lowered");
    assert_eq!(r.read(CPU_STATE), "enabled=1\nwatts=28\n");
    let unit = r.read(CPU_UNIT);
    assert!(unit.contains("echo 28000000") && unit.contains("systemctl stop thermald"), "{unit}");
    assert!(unit.contains("ConditionACPower=true"), "boot unit must not stop thermald on battery: {unit}");
    assert!(unit.contains("$$(cat"), "systemd must not expand the shell's own variables");
    let lines: Vec<String> = run.lines().into_iter().filter(|l| !l.contains("is-active")).collect();
    assert!(lines.contains(&"Systemctl stop thermald.service".to_string()), "{lines:?}");
    assert!(lines.ends_with(&["Systemctl daemon-reload".into(), format!("Systemctl enable {CPU_UNIT_NAME}")]), "{lines:?}");

    run.calls.lock().unwrap().clear();
    let v = b.json("SetCpuPowerUnlock", &(false,));
    assert_eq!(v["ok"], json!(true));
    assert!(!r.path(CPU_STATE).exists() && !r.path(CPU_UNIT).exists() && !r.path(CPU_ORIG_STATE).exists());
    assert_eq!(r.read(MMIO_PL1), "15000000\n", "original MMIO PL1 restored on disable");
    assert_eq!(r.read(MSR_PL1), "64000000\n", "original MSR PL1 restored on disable");
    assert_eq!(
        run.lines().into_iter().filter(|l| !l.contains("is-active")).collect::<Vec<_>>(),
        [format!("Systemctl disable {CPU_UNIT_NAME}"), "Systemctl daemon-reload".into(), "Systemctl start thermald.service".into()]
    );
    // Polkit action ID is distinct from battery charge-limit.
    assert_eq!(
        b.auth.asked.lock().unwrap().last().map(|a| a.0.as_str()),
        Some(ACTION_CPU_UNLOCK)
    );
}

#[test]
fn a_lower_msr_limit_is_raised_too() {
    let r = vendor_laptop("lt-msr");
    r.write(MSR_PL1, "12000000\n");
    let run = thermald(false);
    bench(&r, &run).json("SetCpuPowerUnlock", &(true,));
    assert_eq!(r.read(MSR_PL1), "28000000\n");
    // Upper safety cap at 125 W still holds.
    r.write(MSR_MAX, "400000000\n");
    assert_eq!(bench(&r, &run).json("GetLaptopInfo", &())["cpu_power"]["max_watts"], json!(125));
    // A fanless 6 W laptop must NEVER be clamped upward to 15 W.
    r.write(MMIO_PL1, "4000000\n");
    r.write(MSR_PL1, "4000000\n");
    r.write(MSR_MAX, "6000000\n");
    assert_eq!(bench(&r, &run).json("GetLaptopInfo", &())["cpu_power"]["max_watts"], json!(6));
    bench(&r, &run).json("SetCpuPowerUnlock", &(true,));
    assert_eq!(r.read(MMIO_PL1), "6000000\n");
    assert_eq!(r.read(MSR_PL1), "6000000\n");
    // Unreadable or zero rated max_power_uw must return NotSupported (never default to 28 W).
    std::fs::remove_file(r.path(CPU_STATE)).unwrap();
    std::fs::remove_file(r.path(CPU_UNIT)).unwrap();
    r.write(MSR_MAX, "0\n");
    assert_eq!(bench(&r, &run).json("GetLaptopInfo", &())["cpu_power"]["supported"], json!(false));
    assert_eq!(bench(&r, &run).json("GetLaptopInfo", &())["cpu_power"]["max_watts"], Value::Null);
    assert_eq!(bench(&r, &run).error("SetCpuPowerUnlock", &(true,)), "NotSupported");
    std::fs::remove_file(r.path(MSR_MAX)).unwrap();
    assert_eq!(bench(&r, &run).error("SetCpuPowerUnlock", &(true,)), "NotSupported");
}

#[test]
fn fan_profiles_follow_the_detected_driver() {
    let r = vendor_laptop("lt-fan");
    let run = thermald(false);
    let b = bench(&r, &run);
    let v = b.json("SetFanProfile", &("performance",));
    assert_eq!((&v["backend"], &v["mode"]), (&json!("lg-laptop"), &json!("performance")));
    assert_eq!(r.read(&format!("{LG}/fan_mode")), "2\n");
    assert_eq!(r.read(FAN_STATE), "backend=lg-laptop\nmode=performance\n");
    assert_eq!(b.json("GetLaptopInfo", &())["fan"]["current"], json!("performance"));
    assert_eq!(b.error("SetFanProfile", &("turbo",)), "Invalid");
    assert_eq!(b.error("SetFanProfile", &("../../etc",)), "Invalid");
}

#[test]
fn psr_fix_writes_and_removes_the_module_option() {
    let r = vendor_laptop("lt-psr");
    r.write("/usr/sbin/update-initramfs", "");
    let run = thermald(false);
    let b = bench(&r, &run);
    let v = b.json("SetIntelPsrFix", &(true,));
    assert_eq!((&v["disabled"], &v["needs_reboot"]), (&json!(true), &json!(true)));
    assert!(v["message"].as_str().unwrap().contains("Restart required"));
    assert_eq!(r.read(PSR_CONF), PSR_TEXT);
    assert!(run.lines().contains(&"UpdateInitramfs -u".to_string()));
    r.write(PSR_PARAM, "0\n");
    let p = b.json("GetLaptopInfo", &())["intel_psr"].clone();
    assert_eq!((&p["active_now"], &p["needs_reboot"]), (&json!(true), &json!(false)));
    let v = b.json("SetIntelPsrFix", &(false,));
    assert_eq!((&v["disabled"], &v["needs_reboot"]), (&json!(false), &json!(true)));
    assert!(!r.path(PSR_CONF).exists());
    // No update-initramfs: still done, with a note.
    std::fs::remove_file(r.path("/usr/sbin/update-initramfs")).unwrap();
    assert!(b.json("SetIntelPsrFix", &(true,))["message"].as_str().unwrap().contains("not installed"));
    // An i915 card without the module folder counts too.
    let r = temp_root("lt-psr-card");
    r.link("/sys/class/drm/card1/device/driver", "../../../bus/pci/drivers/i915");
    assert_eq!(bench(&r, &run).json("GetLaptopInfo", &())["intel_psr"]["supported"], json!(true));
}

#[test]
fn vendor_switches_are_a_closed_list() {
    let r = vendor_laptop("lt-extra");
    let run = thermald(false);
    let b = bench(&r, &run);
    let v = b.json("SetLaptopExtra", &("usb_charge", true));
    assert_eq!((&v["key"], &v["enabled"]), (&json!("usb_charge"), &json!(true)));
    assert_eq!(r.read(&format!("{LG}/usb_charge")), "1\n");
    b.json("SetLaptopExtra", &("reader_mode", true));
    b.json("SetLaptopExtra", &("fn_lock", false));
    assert_eq!(r.read(&format!("{LG}/fn_lock")), "0\n");
    assert_eq!(b.error("SetLaptopExtra", &("battery_care_limit", true)), "Invalid");
    assert_eq!(b.error("SetLaptopExtra", &("../fan_mode", true)), "Invalid");
    std::fs::remove_file(r.path(&format!("{LG}/reader_mode"))).unwrap();
    assert_eq!(b.error("SetLaptopExtra", &("reader_mode", true)), "NotSupported");
    let extras = b.json("GetLaptopInfo", &())["extras"].clone();
    assert_eq!(extras.as_array().unwrap().len(), 2);
    assert_eq!(extras[0]["enabled"], json!(false));
    assert_eq!(extras[1]["enabled"], json!(true));
}

#[test]
fn a_platform_profile_laptop_with_standard_thresholds() {
    let (r, run) = battery("lt-acpi");
    r.write("/sys/firmware/acpi/platform_profile", "balanced\n");
    r.write("/sys/firmware/acpi/platform_profile_choices", "low-power balanced performance\n");
    let b = bench(&r, &run);
    let i = b.json("GetLaptopInfo", &());
    assert_eq!((&i["fan"]["backend"], &i["fan"]["current"]), (&json!("acpi-platform"), &json!("balanced")));
    assert_eq!(i["fan"]["choices"][0], json!({"id": "low-power", "label": "Low power"}));
    assert_eq!((&i["charge_limit"]["kind"], &i["charge_limit"]["percent"]), (&json!("standard"), &json!(100)));
    assert_eq!(i["charge_limit"]["values"], Value::Null);
    assert_eq!(i["cpu_power"]["supported"], json!(false), "no RAPL");
    assert_eq!(i["intel_psr"]["supported"], json!(false));
    assert_eq!(b.json("SetFanProfile", &("low-power",))["backend"], "acpi-platform");
    assert_eq!(r.read("/sys/firmware/acpi/platform_profile"), "low-power\n");
    assert_eq!(b.error("SetFanProfile", &("cool",)), "Invalid");
    assert_eq!(b.error("SetCpuPowerUnlock", &(true,)), "NotSupported");
    assert_eq!(b.error("SetIntelPsrFix", &(true,)), "NotSupported");
}

#[test]
fn other_fan_drivers_are_found_in_order() {
    let run = thermald(false);
    let r = temp_root("lt-policy");
    r.write("/sys/devices/platform/asus-nb-wmi/throttle_thermal_policy", "0\n");
    r.write("/sys/firmware/acpi/platform_profile", "balanced\n");
    r.write("/sys/firmware/acpi/platform_profile_choices", "balanced\n");
    bench(&r, &run).json("SetFanProfile", &("silent",));
    assert_eq!(r.read("/sys/devices/platform/asus-nb-wmi/throttle_thermal_policy"), "2\n");
    let r = temp_root("lt-pwm");
    r.write("/sys/class/hwmon/hwmon3/name", "dell_smm\n");
    r.write("/sys/class/hwmon/hwmon3/pwm1_enable", "2\n");
    r.write("/sys/class/hwmon/hwmon3/pwm2_enable", "3\n");
    r.write("/sys/class/hwmon/hwmon3/pwm1", "128\n");
    // Unknown / non-EC hwmon devices (GPU, Super-I/O) must NEVER be written.
    r.write("/sys/class/hwmon/hwmon4/name", "amdgpu\n");
    r.write("/sys/class/hwmon/hwmon4/pwm1_enable", "2\n");
    let b = bench(&r, &run);
    assert_eq!(b.json("GetLaptopInfo", &())["fan"]["current"], json!("auto"));
    b.json("SetFanProfile", &("max",));
    assert_eq!(
        b.auth.asked.lock().unwrap().last().map(|a| a.0.as_str()),
        Some(ACTION_FAN_PROFILE)
    );
    assert_eq!((r.read("/sys/class/hwmon/hwmon3/pwm1_enable"), r.read("/sys/class/hwmon/hwmon3/pwm2_enable")), ("0\n".into(), "0\n".into()));
    assert_eq!(r.read("/sys/class/hwmon/hwmon4/pwm1_enable"), "2\n", "non-EC hwmon untouched");
    assert_eq!(r.read("/sys/class/hwmon/hwmon3/pwm1"), "128\n");
    // Returning to auto restores each PWM channel's original value (including 3).
    b.json("SetFanProfile", &("auto",));
    assert_eq!((r.read("/sys/class/hwmon/hwmon3/pwm1_enable"), r.read("/sys/class/hwmon/hwmon3/pwm2_enable")), ("2\n".into(), "3\n".into()));
    assert!(!r.path(FAN_PWM_ORIG_STATE).exists());

    // Without any allowlisted EC hwmon driver, hwmon PWM fan control is not offered.
    let r_gpu_only = temp_root("lt-pwm-gpu-only");
    r_gpu_only.write("/sys/class/hwmon/hwmon0/name", "nct6775\n");
    r_gpu_only.write("/sys/class/hwmon/hwmon0/pwm1_enable", "2\n");
    assert_eq!(bench(&r_gpu_only, &run).error("SetFanProfile", &("max",)), "NotSupported");
    assert_eq!(r_gpu_only.read("/sys/class/hwmon/hwmon0/pwm1_enable"), "2\n");
}

#[test]
fn vpc_conservation_and_fan_mode() {
    let r = temp_root("lt-vpc");
    let vpc = "/sys/bus/platform/drivers/ideapad_acpi/VPC2004:00";
    r.write(&format!("{vpc}/conservation_mode"), "0\n");
    r.write(&format!("{vpc}/fan_mode"), "0\n");
    r.write(&format!("{vpc}/fn_lock"), "1\n");
    r.write(&format!("{vpc}/usb_charging"), "0\n");
    r.write("/sys/class/dmi/id/chassis_type", "31\n");
    let run = thermald(false);
    let b = bench(&r, &run);
    let i = b.json("GetLaptopInfo", &());
    assert_eq!(i["is_laptop"], json!(true), "a convertible chassis");
    assert_eq!((&i["charge_limit"]["kind"], &i["charge_limit"]["percent"]), (&json!("ideapad-acpi"), &json!(100)));
    assert_eq!(i["charge_limit"]["values"], json!([60, 100]));
    assert_eq!(i["fan"]["backend"], json!("ideapad-acpi"));
    assert_eq!(i["extras"][0], json!({"key": "fn_lock", "label": "Fn Lock", "description": i["extras"][0]["description"], "enabled": true}));
    assert_eq!(b.error("SetChargeLimit", &(80u32,)), "Invalid");
    assert_eq!(b.json("SetChargeLimit", &(60u32,))["backend"], "ideapad-acpi");
    assert_eq!(r.read(&format!("{vpc}/conservation_mode")), "1\n");
    assert_eq!(b.json("GetInfo", &())["current"], json!(60));
    b.json("SetChargeLimit", &(100u32,));
    assert_eq!(r.read(&format!("{vpc}/conservation_mode")), "0\n");
    b.json("SetLaptopExtra", &("usb_charge", true));
    assert_eq!(r.read(&format!("{vpc}/usb_charging")), "1\n");
    // IdeaPad fan_mode ABI: 0 = Super Silent, 1 = Standard, 4 = Efficient Cooling (NEVER 2 = Dust Cleaning!).
    b.json("SetFanProfile", &("silent",));
    assert_eq!(r.read(&format!("{vpc}/fan_mode")), "0\n");
    b.json("SetFanProfile", &("auto",));
    assert_eq!(r.read(&format!("{vpc}/fan_mode")), "1\n");
    b.json("SetFanProfile", &("performance",));
    assert_eq!(r.read(&format!("{vpc}/fan_mode")), "4\n");
    // When ACPI platform_profile is also exposed, prefer it over legacy ideapad fan_mode.
    r.write("/sys/firmware/acpi/platform_profile", "balanced\n");
    r.write("/sys/firmware/acpi/platform_profile_choices", "low-power balanced performance\n");
    assert_eq!(b.json("GetLaptopInfo", &())["fan"]["backend"], json!("acpi-platform"));
    b.json("SetFanProfile", &("low-power",));
    assert_eq!(r.read("/sys/firmware/acpi/platform_profile"), "low-power\n");
    assert_eq!(r.read(&format!("{vpc}/fan_mode")), "4\n", "legacy fan_mode untouched when platform_profile active");
}

#[test]
fn health_mode_and_threshold_pair_charge_files() {
    let run = thermald(false);
    let r = temp_root("lt-health");
    r.write("/sys/bus/platform/drivers/acer-wmi/acer-wmi/health_mode", "0\n");
    let b = bench(&r, &run);
    assert_eq!(b.json("GetInfo", &())["choices"], json!([80, 100]));
    b.json("SetChargeLimit", &(80u32,));
    assert_eq!(r.read("/sys/bus/platform/drivers/acer-wmi/acer-wmi/health_mode"), "1\n");
    let r = temp_root("lt-pair");
    r.write(HUAWEI_FILE, "0 100\n");
    let b = bench(&r, &run);
    assert_eq!(b.json("GetInfo", &())["current"], json!(100));
    b.json("SetChargeLimit", &(80u32,));
    assert_eq!(r.read(HUAWEI_FILE), "75 80\n");
    assert_eq!(b.json("GetLaptopInfo", &())["charge_limit"]["percent"], json!(80));
    assert_eq!(b.error("SetChargeLimit", &(10u32,)), "Invalid");
}

#[test]
fn a_desktop_is_no_laptop_and_every_change_is_refused() {
    let r = temp_root("lt-desktop");
    r.write("/sys/class/dmi/id/chassis_type", "3\n");
    // A desktop with RAPL and a mouse battery still has no laptop controls.
    r.write(MSR_PL1, "125000000\n");
    r.write("/sys/class/power_supply/hid/type", "Battery\n");
    r.write("/sys/class/power_supply/hid/scope", "Device\n");
    let run = thermald(true);
    let b = bench(&r, &run);
    let i = b.json("GetLaptopInfo", &());
    assert_eq!((&i["is_laptop"], &i["cpu_power"]["supported"], &i["fan"]["supported"]), (&json!(false), &json!(false), &json!(false)));
    assert_eq!((&i["charge_limit"]["supported"], &i["extras"]), (&json!(false), &json!([])));
    assert_eq!(b.error("SetCpuPowerUnlock", &(true,)), "NotSupported");
    assert_eq!(b.error("SetFanProfile", &("auto",)), "NotSupported");
    assert_eq!(b.error("SetIntelPsrFix", &(true,)), "NotSupported");
    assert_eq!(b.error("SetLaptopExtra", &("fn_lock", true)), "NotSupported");
    assert_eq!(r.read(MSR_PL1), "125000000\n");
    // Polkit comes first (GetLaptopInfo without a prompt, then the four changes); the hardware
    // is looked at only for an authorized caller.
    assert_eq!(b.auth.asked.lock().unwrap().len(), 5);
    assert!(run.lines().iter().all(|l| !l.contains("stop")));
    // Unknown switches and malformed fan names are refused before the prompt.
    assert_eq!(b.error("SetLaptopExtra", &("../x", true)), "Invalid");
    assert_eq!(b.error("SetFanProfile", &("a b",)), "Invalid");
    assert_eq!(b.auth.asked.lock().unwrap().len(), 5);
}

#[test]
fn a_refused_caller_learns_nothing_about_the_hardware() {
    // A desktop without any battery control: a refused caller gets the refusal, not
    // "this computer has no battery charge limit".
    let r = temp_root("cl-probe");
    r.write("/sys/class/dmi/id/chassis_type", "3\n");
    for (answer, gate, kind) in refusals() {
        let run = thermald(true);
        let b = Bench::with(&r.config(), Arc::new(ChargeLimit::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("SetChargeLimit", &(80u32,)), kind);
        assert_eq!(b.error("SetCpuPowerUnlock", &(true,)), kind);
        assert_eq!(b.error("SetFanProfile", &("silent",)), kind);
        assert_eq!(b.error("SetIntelPsrFix", &(true,)), kind);
        assert_eq!(b.error("SetLaptopExtra", &("fn_lock", true)), kind);
        assert!(run.lines().is_empty(), "nothing ran for a refused caller");
    }
}

#[test]
fn laptop_info_needs_an_active_session_and_is_rate_limited() {
    let r = vendor_laptop("lt-probe");
    let run = thermald(true);
    let denied = Bench::with(&r.config(), Arc::new(ChargeLimit::new(r.config(), run.clone())), Ok(crate::polkit::Verdict::Denied), Arc::new(crate::testing::OpenGate));
    assert_eq!(denied.error("GetLaptopInfo", &()), "NotAuthorized");
    assert!(run.lines().is_empty(), "systemctl never ran for a refused caller");
    let b = bench(&r, &run);
    let mut busy = 0;
    for _ in 0..40 {
        match b.call("GetLaptopInfo", &()) {
            Ok(_) => {}
            Err(e) => {
                assert!(e.name().ends_with(".Busy"), "{e:?}");
                busy += 1;
            }
        }
    }
    assert!(busy >= 10, "a flood is cut short ({busy} refused)");
    assert_eq!(b.auth.asked.lock().unwrap()[0], (ACTIVE_READ.to_string(), false), "no prompt for a read");
}

#[test]
fn refused_callers_change_no_laptop_setting() {
    for (answer, gate, kind) in refusals() {
        let r = vendor_laptop("lt-deny");
        let run = thermald(true);
        let b = Bench::with(&r.config(), Arc::new(ChargeLimit::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("SetCpuPowerUnlock", &(true,)), kind);
        assert_eq!(b.error("SetFanProfile", &("silent",)), kind);
        assert_eq!(b.error("SetIntelPsrFix", &(true,)), kind);
        assert_eq!(b.error("SetLaptopExtra", &("fn_lock", true)), kind);
        assert_eq!(r.read(MMIO_PL1), "15000000\n");
        assert_eq!(r.read(&format!("{LG}/fan_mode")), "0\n");
        assert_eq!(r.read(&format!("{LG}/fn_lock")), "0\n");
        assert!(!r.path(PSR_CONF).exists() && !r.path(CPU_STATE).exists());
        assert!(run.lines().iter().all(|l| l.contains("is-active")), "{:?}", run.lines());
    }
}
