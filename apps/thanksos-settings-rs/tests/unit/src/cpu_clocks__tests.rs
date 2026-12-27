// Tests moved from src/cpu_clocks.rs (module `tests`). Compiled only in test builds.
use super::*;

pub(super) const UNLOCKED_JSON: &str = r#"{
    "available": true, "bios_locked_note": "", "driver": "amd-pstate-epp", "cpu_count": 16,
    "hw_min_mhz": 400, "hw_max_mhz": 5000, "cur_min_mhz": 400, "cur_max_mhz": 5000,
    "cur_mhz_min": 550, "cur_mhz_avg": 1800, "cur_mhz_max": 4900,
    "governor": "powersave", "available_governors": ["performance", "powersave"],
    "epp": "balance_performance", "available_epp": ["default", "performance", "balance_performance", "balance_power", "power"],
    "turbo_supported": true, "turbo_on": true, "form_factor": "Desktop (AC)", "on_battery": false,
    "mode": "balanced", "min_floor_mhz": 2300, "max_cap_mhz": 5000, "follow_power_plan": true, "boot_persisted": true
}"#;

struct Root(PathBuf);

impl Root {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("thanksos-cpuclk-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Root(p)
    }
    fn put(&self, rel: &str, body: &str) {
        let f = self.0.join(rel);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, body).unwrap();
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn helper_json_parses() {
    let c = parse_cpu_clock_info(UNLOCKED_JSON).unwrap();
    assert!(c.available && c.bios_locked_note.is_empty());
    assert_eq!((c.driver.as_str(), c.cpu_count, c.hw_min_mhz, c.hw_max_mhz), ("amd-pstate-epp", 16, 400, 5000));
    assert_eq!((c.cur_mhz_min, c.cur_mhz_avg, c.cur_mhz_max), (550, 1800, 4900));
    assert_eq!(c.available_governors, vec!["performance", "powersave"]);
    assert_eq!(c.available_epp.len(), 5);
    assert!(c.turbo_supported && c.turbo_on && c.follow_power_plan && c.boot_persisted);
    assert_eq!((c.mode, c.min_floor_mhz, c.max_cap_mhz), (CpuMode::Balanced, 2300, 5000));
    assert_eq!(c.form_factor, FormFactor::DesktopAc);

    let locked = parse_cpu_clock_info(r#"{"available": false, "cpu_count": 16, "cur_mhz_avg": 3998, "on_battery": true}"#).unwrap();
    assert!(!locked.available);
    assert_eq!(locked.bios_locked_note, LOCKED_NOTE, "a default note");
    assert_eq!(locked.form_factor, FormFactor::LaptopBattery);
    let fake = parse_cpu_clock_info(r#"{"available": true, "hw_min_mhz": 4000, "hw_max_mhz": 4000}"#).unwrap();
    assert!(!fake.available, "no range: nothing to tune");
    assert!(parse_cpu_clock_info("nope").is_none());
    assert!(parse_cpu_clock_info("[]").is_none());
}

#[test]
fn sysfs_unlocked_amd_pstate_epp() {
    let r = Root::new("epp");
    r.put("proc/cpuinfo", "processor\t: 0\nmodel name\t: Test Ryzen CPU\ncpu MHz\t\t: 550.000\n\nprocessor\t: 1\nmodel name\t: Test Ryzen CPU\ncpu MHz\t\t: 4900.120\n");
    for (i, cur) in [(0, "550000"), (1, "4900000")] {
        let d = format!("sys/devices/system/cpu/cpu{i}/cpufreq");
        r.put(&format!("{d}/scaling_driver"), "amd-pstate-epp\n");
        r.put(&format!("{d}/cpuinfo_min_freq"), "400000\n");
        r.put(&format!("{d}/cpuinfo_max_freq"), "5000000\n");
        r.put(&format!("{d}/scaling_min_freq"), "400000\n");
        r.put(&format!("{d}/scaling_max_freq"), "5000000\n");
        r.put(&format!("{d}/scaling_cur_freq"), &format!("{cur}\n"));
        r.put(&format!("{d}/scaling_governor"), "powersave\n");
        r.put(&format!("{d}/scaling_available_governors"), "performance powersave\n");
        r.put(&format!("{d}/energy_performance_preference"), "balance_performance\n");
        r.put(&format!("{d}/energy_performance_available_preferences"), "default performance balance_performance balance_power power \n");
    }
    r.put("sys/devices/system/cpu/cpu1/online", "1\n");
    r.put("sys/devices/system/cpu/cpufreq/boost", "1\n");
    let c = read_sysfs_at(&r.0);
    assert!(c.available && c.bios_locked_note.is_empty());
    assert_eq!((c.model.as_str(), c.driver.as_str(), c.cpu_count), ("Test Ryzen CPU", "amd-pstate-epp", 2));
    assert_eq!((c.hw_min_mhz, c.hw_max_mhz, c.cur_min_mhz, c.cur_max_mhz), (400, 5000, 400, 5000));
    assert_eq!((c.cur_mhz_min, c.cur_mhz_avg, c.cur_mhz_max), (550, 2725, 4900));
    assert_eq!((c.governor.as_str(), c.epp.as_str()), ("powersave", "balance_performance"));
    assert_eq!(c.available_epp, vec!["default", "performance", "balance_performance", "balance_power", "power"]);
    assert!(c.turbo_supported && c.turbo_on);
    assert_eq!(c.form_factor, FormFactor::DesktopAc);

    // Intel: no_turbo = 1 means Turbo off.
    r.put("sys/devices/system/cpu/intel_pstate/no_turbo", "1\n");
    let c = read_sysfs_at(&r.0);
    assert!(c.turbo_supported && !c.turbo_on);

    let st = combine(None, || c.clone());
    assert_eq!(st.source, CpuSource::Sysfs);
    assert!(!st.can_write(), "sysfs is read-only");
    let rows = telemetry_rows(&st);
    assert!(rows.iter().any(|(k, v)| *k == "Live MHz" && v == "550 / 2725 / 4900 MHz (min / avg / max)"));
    assert!(rows.iter().any(|(k, v)| *k == "Governor · EPP · Turbo" && v == "powersave · balance_performance · Turbo Off"));
    assert!(rows.iter().any(|(k, _)| *k == "Source"));
}

#[test]
fn sysfs_bios_locked_cpu() {
    let r = Root::new("locked");
    let mut info = String::new();
    for (i, mhz) in ["3997.796", "3998.100", "4001.000"].iter().enumerate() {
        info.push_str(&format!("processor\t: {i}\nmodel name\t: Test CPU 16-Core Processor\ncpu MHz\t\t: {mhz}\n\n"));
    }
    r.put("proc/cpuinfo", &info);
    for i in 0..3 {
        r.put(&format!("sys/devices/system/cpu/cpu{i}/topology/core_id"), &format!("{i}\n"));
    }
    let c = read_sysfs_at(&r.0);
    assert!(!c.available);
    assert_eq!(c.bios_locked_note, LOCKED_NOTE);
    assert_eq!((c.cpu_count, c.cur_mhz_min, c.cur_mhz_max), (3, 3998, 4001));
    assert!(!c.turbo_supported);
    let st = combine(None, || c.clone());
    let rows = telemetry_rows(&st);
    let get = |k: &str| rows.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v.clone()).unwrap();
    assert_eq!(get("CPU Model"), "Test CPU 16-Core Processor");
    assert_eq!(get("Live Fixed Clock"), "4000 MHz · 3 cores");
    assert_eq!(get("Status"), LOCKED_NOTE);
    assert_eq!(get("Profile"), "Desktop (AC)");

    // A driver with one fixed step is locked too.
    r.put("sys/devices/system/cpu/cpu0/cpufreq/scaling_driver", "acpi-cpufreq\n");
    r.put("sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq", "4000000\n");
    r.put("sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq", "4000000\n");
    let c = read_sysfs_at(&r.0);
    assert!(!c.available && c.bios_locked_note.contains("acpi-cpufreq"));

    // The helper's answer wins but borrows a model it left out.
    let st = combine(parse_cpu_clock_info(UNLOCKED_JSON), || c.clone());
    assert_eq!(st.source, CpuSource::Helper);
    assert!(st.can_write());
    assert_eq!(st.info.model, "Test CPU 16-Core Processor");
}

#[test]
fn presets_and_draft() {
    let c = parse_cpu_clock_info(UNLOCKED_JSON).unwrap();
    let cur = CpuDraft::from_info(&c);
    assert_eq!(cur.request(&c), (CpuMode::Balanced, 2300, 5000, "powersave".into(), "balance_performance".into(), true, true));
    assert!(!cur.differs(&c));
    let mut d = cur.clone();
    d.mode = CpuMode::High;
    assert_eq!(d.resolve(&c), (3300, 5000, "powersave".into(), "performance".into(), true), "65% of 5000 rounded to 100 MHz");
    d.mode = CpuMode::Max;
    assert_eq!(d.resolve(&c), (5000, 5000, "performance".into(), "performance".into(), true), "zero downclock");
    d.mode = CpuMode::PowerSaver;
    assert_eq!(d.resolve(&c), (400, 5000, "powersave".into(), "power".into(), false));
    assert!(d.differs(&c));

    // Moving a slider starts Custom from the preset's values.
    let mut d = cur.clone();
    d.mode = CpuMode::High;
    d.nudge_floor(&c, true);
    assert_eq!((d.mode, d.floor, d.cap), (CpuMode::Custom, 3400, 5000));
    d.set_cap(&c, 3000);
    assert_eq!((d.floor, d.cap), (3000, 3000), "the floor never exceeds the cap");
    d.set_floor(&c, 99_999);
    assert_eq!((d.floor, d.cap), (5000, 5000), "clamped to the hardware");
    d.nudge_cap(&c, false);
    assert_eq!((d.floor, d.cap), (4900, 4900));
    d.set_cap(&c, 10);
    assert_eq!(d.cap, 400);
    d.set_governor(&c, "performance");
    d.set_epp(&c, "power");
    assert_eq!((d.governor.as_str(), d.epp.as_str()), ("performance", "power"));
    let before = d.resolve(&c).4;
    d.toggle_turbo(&c);
    assert_eq!(d.resolve(&c).4, !before);

    let stock = CpuDraft::stock(&c);
    assert_eq!(stock.request(&c), (CpuMode::Stock, 400, 5000, "powersave".into(), "balance_performance".into(), true, false));
    assert!(describe_request(&stock.request(&c)).starts_with("Stock: 400 – 5000 MHz"));
    assert!(!CpuMode::ALL.contains(&CpuMode::Stock), "no Stock pill");
    assert_eq!(CpuMode::parse("stock"), Some(CpuMode::Stock));
}

#[test]
fn writer_dry_runs_in_sandbox() {
    let c = parse_cpu_clock_info(UNLOCKED_JSON).unwrap();
    if backends::is_sandboxed() {
        let msg = set_cpu_clock_policy(&CpuDraft::from_info(&c).request(&c)).unwrap();
        assert!(msg.starts_with("Dry-run:") && msg.contains("SetCpuClockPolicy('balanced', 2300, 5000"), "{msg}");
    }
    assert_eq!(parse_proc_cpuinfo("model name : X\ncpu MHz : abc\ncpu MHz : 100.4\n"), ("X".into(), vec![100]));
    assert_eq!(round_fixed(3998), 4000);
    assert_eq!(round_fixed(3950), 3950);
}
