// Tests moved from src/gpu_tuning.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::cell::Cell;

struct Root(PathBuf);

impl Root {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("thanksos-gput-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Root(p)
    }
    fn put(&self, rel: &str, body: &str) {
        let f = self.0.join(rel);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, body).unwrap();
    }
    fn driver(&self, card: &str, drv: &str) {
        let link = self.0.join(format!("sys/class/drm/{card}/device/driver"));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let target = self.0.join(format!("sys/bus/pci/drivers/{drv}"));
        fs::create_dir_all(&target).unwrap();
        let _ = std::os::unix::fs::symlink(target, link);
    }
    #[allow(clippy::too_many_arguments)]
    fn card(&self, card: &str, vendor: &str, device: &str, slot: &str, drv: &str, boot_vga: bool, status: &str) {
        let d = format!("sys/class/drm/{card}/device");
        self.put(&format!("{d}/vendor"), &format!("{vendor}\n"));
        self.put(&format!("{d}/device"), &format!("{device}\n"));
        self.put(&format!("{d}/uevent"), &format!("DRIVER={drv}\nPCI_SLOT_NAME={slot}\n"));
        self.put(&format!("{d}/boot_vga"), if boot_vga { "1\n" } else { "0\n" });
        self.put(&format!("{d}/power/runtime_status"), &format!("{status}\n"));
        self.driver(card, drv);
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hybrid_root(nv_status: &str) -> Root {
    let r = Root::new(&format!("hy-{nv_status}"));
    r.card("card0", "0x8086", "0xa7a0", "0000:00:02.0", "i915", true, "active");
    r.card("card1", "0x10de", "0x28e0", "0000:01:00.0", "nvidia", false, nv_status);
    // Connector folders are not cards.
    r.put("sys/class/drm/card0-eDP-1/status", "connected\n");
    r.put("sys/class/drm/card1-HDMI-A-1/device/vendor", "0x10de\n");
    r.put("sys/class/drm/card0/gt_cur_freq_mhz", "350\n");
    r.put("sys/class/drm/card0/gt_act_freq_mhz", "300\n");
    r.put("sys/class/drm/card0/gt_min_freq_mhz", "100\n");
    r.put("sys/class/drm/card0/gt_max_freq_mhz", "1400\n");
    r.put("sys/class/drm/card0/gt_boost_freq_mhz", "1400\n");
    r.put("sys/class/drm/card0/gt_RPn_freq_mhz", "100\n");
    r.put("sys/class/drm/card0/gt_RP0_freq_mhz", "1400\n");
    r.put("sys/class/power_supply/BAT0/type", "Battery\n");
    r.put("sys/class/power_supply/BAT0/scope", "System\n");
    r.put("sys/class/power_supply/BAT0/status", "Discharging\n");
    r.put("sys/class/power_supply/AC/type", "Mains\n");
    r.put("sys/class/power_supply/AC/online", "0\n");
    r
}

#[test]
fn hybrid_laptop_discovery_and_rtd3_guard() {
    let r = hybrid_root("suspended");
    let st = discover_at(&r.0);
    assert_eq!(st.gpus.len(), 2, "connectors skipped: {:?}", st.gpus.iter().map(|g| &g.card.card).collect::<Vec<_>>());
    let (i, nv) = (&st.gpus[0].card, &st.gpus[1].card);
    assert_eq!((i.vendor, i.role, i.boot_vga, i.driver.as_str()), (GpuVendor::Intel, GpuRole::Integrated, true, "i915"));
    assert_eq!(i.pci_slot, "0000:00:02.0");
    assert_eq!(i.role_label(), "Integrated / Display");
    assert_eq!((nv.vendor, nv.role, nv.suspended_rtd3), (GpuVendor::Nvidia, GpuRole::Discrete, true));
    assert_eq!(nv.driver, "nvidia");
    assert_eq!(nv.display_name(), "NVIDIA graphics (10de:28e0)", "no pci.ids: a generic name");
    assert_eq!(power_state_text(nv), SUSPENDED_BADGE);
    assert_eq!(st.default_sel, 0, "the awake display GPU is picked");
    assert_eq!(st.form_factor, FormFactor::LaptopBattery);
    assert!(st.gpus[1].amd.is_none() && st.gpus[1].intel.is_none());
    let it = st.gpus[0].intel.as_ref().unwrap();
    assert_eq!((it.cur_mhz, it.act_mhz, it.min_mhz, it.max_mhz, it.boost_mhz), (Some(350), Some(300), Some(100), Some(1400), Some(1400)));
    assert_eq!((it.rpn_mhz, it.rp0_mhz, it.xe), (Some(100), Some(1400), false));

    // RTD3: the NVIDIA probe (nvidia-smi / helper) is never run for a sleeping card.
    assert!(!st.nvidia_awake());
    assert!(all_nvidia_suspended_at(&r.0));
    let called = Cell::new(false);
    assert!(if_nvidia_awake(&st, || called.set(true)).is_none());
    assert!(!called.get(), "nvidia-smi must not run while the card sleeps");

    // Awake: the probe runs.
    let r = hybrid_root("active");
    let st = discover_at(&r.0);
    assert!(st.nvidia_awake() && !all_nvidia_suspended_at(&r.0));
    assert_eq!(if_nvidia_awake(&st, || 7), Some(7));
    assert_eq!(st.default_sel, 0, "still the display GPU first");
}

#[test]
fn desktop_nvidia_only_and_no_gpu() {
    let r = Root::new("desk");
    r.card("card1", "0x10de", "0x2782", "0000:2b:00.0", "nvidia", true, "active");
    r.put("sys/class/drm/card1-DP-1/status", "connected\n");
    r.put("usr/share/misc/pci.ids", "# list\n10de  NVIDIA Corporation\n\t2782  AD104 [GeForce RTX 4070 Ti]\n\t\t1043 8888  sub\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n");
    let st = discover_at(&r.0);
    assert_eq!(st.gpus.len(), 1);
    let c = &st.gpus[0].card;
    assert_eq!(c.display_name(), "NVIDIA GeForce RTX 4070 Ti");
    assert_eq!(c.role_label(), "Discrete / Display");
    assert_eq!(st.form_factor, FormFactor::DesktopAc);
    assert!(st.nvidia_awake() && !all_nvidia_suspended_at(&r.0));

    let empty = Root::new("none");
    let st = discover_at(&empty.0);
    assert!(st.gpus.is_empty() && st.selected(None).is_none());
    assert!(!all_nvidia_suspended_at(&empty.0), "no NVIDIA card: nothing is suspended");
}

#[ignore = "locale pack cut"]
#[test]
fn amd_sysfs_parsing() {
    let r = Root::new("amd");
    r.card("card0", "0x1002", "0x744c", "0000:03:00.0", "amdgpu", true, "active");
    let d = "sys/class/drm/card0/device";
    r.put(&format!("{d}/pp_dpm_sclk"), "0: 500Mhz\n1: 1900Mhz *\n2: 2526Mhz\n");
    r.put(&format!("{d}/pp_dpm_mclk"), "0: 96Mhz\n1: 456Mhz *\n2: 772Mhz\n3: 1249Mhz\n");
    r.put(&format!("{d}/power_dpm_force_performance_level"), "auto\n");
    r.put(&format!("{d}/mem_info_vram_total"), "25753026560\n");
    let h = format!("{d}/hwmon/hwmon3");
    r.put(&format!("{h}/temp1_input"), "45000\n");
    r.put(&format!("{h}/fan1_input"), "812\n");
    r.put(&format!("{h}/pwm1"), "51\n");
    r.put(&format!("{h}/pwm1_max"), "255\n");
    r.put(&format!("{h}/power1_average"), "21000000\n");
    r.put(&format!("{h}/power1_cap"), "263000000\n");
    r.put(&format!("{h}/power1_cap_min"), "200000000\n");
    r.put(&format!("{h}/power1_cap_max"), "303000000\n");
    let st = discover_at(&r.0);
    let e = &st.gpus[0];
    assert_eq!((e.card.vendor, e.card.role), (GpuVendor::Amd, GpuRole::Discrete));
    let t = e.amd.as_ref().unwrap();
    assert_eq!(t.sclk, DpmLevels { levels: vec![500, 1900, 2526], cur: Some(1900) });
    assert_eq!((t.sclk.max(), t.mclk.cur, t.mclk.max()), (Some(2526), Some(456), Some(1249)));
    assert_eq!((t.temp_c, t.fan_rpm), (Some(45.0), Some(812)));
    assert_eq!(t.fan_pct.map(|f| f.round()), Some(20.0));
    assert_eq!((t.power_w, t.cap_w, t.cap_min_w, t.cap_max_w), (Some(21.0), Some(263.0), Some(200.0), Some(303.0)));
    assert_eq!(t.perf_level, "auto");
    let rows = amd_rows(&e.card, t);
    let get = |k: &str| rows.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v.clone()).unwrap();
    assert_eq!(get("Thermals & Power"), "45 °C · Fan 20% (812 RPM) · 21 W");
    assert_eq!(get("Power Cap"), "263 W (range 200 – 303 W)");
    assert_eq!(get("Core Clock"), "1900 MHz live (max 2526 MHz)");
    assert_eq!(get("VRAM Clock"), "456 MHz live (max 1249 MHz · steps 96 / 456 / 772 / 1249)");
    assert_eq!(amd_active_plan(&t.perf_level), Some("balanced"));

    // An APU (small carve-out) without a power cap.
    r.put(&format!("{d}/mem_info_vram_total"), "536870912\n");
    fs::remove_file(r.0.join(format!("{h}/power1_cap"))).unwrap();
    let st = discover_at(&r.0);
    assert_eq!(st.gpus[0].card.role, GpuRole::Integrated);
    let rows = amd_rows(&st.gpus[0].card, st.gpus[0].amd.as_ref().unwrap());
    assert!(rows.iter().any(|(k, v)| *k == "Power Cap" && v == "Not exposed by this card"));

    assert_eq!(parse_pp_dpm("S: 19Mhz *\n0: 0Mhz\n1: 800MHz\n2: x\n"), DpmLevels { levels: vec![800], cur: None });
    assert_eq!(parse_pp_dpm(""), DpmLevels::default());
    for (lvl, want) in [("low", "power-saver"), ("profile_peak", "performance"), ("high", "max-performance")] {
        assert_eq!(amd_active_plan(lvl), Some(want));
    }
    assert_eq!(amd_active_plan("manual"), None);
    assert!(AMD_PLANS.iter().any(|(p, l, _)| *p == "performance" && *l == "High Performance (3D Fullscreen)"));
    assert_eq!(
        crate::l10n::tr_gpu_amd_plan_label("uk", "performance", "High Performance (3D Fullscreen)"),
        "Висока продуктивність (3D Fullscreen)"
    );
}

#[test]
fn intel_xe_layout() {
    let r = Root::new("xe");
    r.card("card0", "0x8086", "0xe20b", "0000:03:00.0", "xe", true, "active");
    let f = "sys/class/drm/card0/device/tile0/gt0/freq0";
    for (k, v) in [("cur", "1200"), ("act", "1150"), ("min", "400"), ("max", "2850"), ("rpn", "400"), ("rp0", "2850")] {
        r.put(&format!("{f}/{k}_freq"), &format!("{v}\n"));
    }
    let st = discover_at(&r.0);
    let e = &st.gpus[0];
    assert_eq!(e.card.role, GpuRole::Discrete, "Battlemage is a discrete card");
    let t = e.intel.as_ref().unwrap();
    assert!(t.xe);
    assert_eq!((t.cur_mhz, t.act_mhz, t.min_mhz, t.max_mhz, t.rp0_mhz, t.boost_mhz), (Some(1200), Some(1150), Some(400), Some(2850), Some(2850), None));
    let rows = intel_rows(&e.card, t);
    assert!(rows.iter().any(|(k, v)| *k == "GT Clock" && v == "1200 MHz requested · 1150 MHz actual"));
    assert!(rows.iter().any(|(k, v)| *k == "Allowed Range" && v == "400 MHz – 2850 MHz"));
}

#[test]
fn form_factor_ignores_wireless_mouse_batteries() {
    let r = Root::new("mouse");
    r.put("sys/class/power_supply/hidpp_battery_0/type", "Battery\n");
    r.put("sys/class/power_supply/hidpp_battery_0/scope", "Device\n");
    r.put("sys/class/power_supply/hidpp_battery_0/status", "Discharging\n");
    r.put("sys/class/dmi/id/chassis_type", "3\n");
    assert_eq!(form_factor_at(&r.0), FormFactor::DesktopAc, "a mouse battery is not a laptop");

    let r = Root::new("lap-ac");
    r.put("sys/class/power_supply/BAT1/type", "Battery\n");
    r.put("sys/class/power_supply/BAT1/status", "Charging\n");
    r.put("sys/class/power_supply/ADP1/type", "Mains\n");
    r.put("sys/class/power_supply/ADP1/online", "1\n");
    assert_eq!(form_factor_at(&r.0), FormFactor::LaptopAc);
    // Plugged in but full and "Discharging"-reporting firmware: AC wins.
    r.put("sys/class/power_supply/BAT1/status", "Discharging\n");
    assert_eq!(form_factor_at(&r.0), FormFactor::LaptopAc);
    r.put("sys/class/power_supply/ADP1/online", "0\n");
    assert_eq!(form_factor_at(&r.0), FormFactor::LaptopBattery);

    // No battery reported, but a notebook chassis.
    let r = Root::new("chassis");
    r.put("sys/class/dmi/id/chassis_type", "10\n");
    assert_eq!(form_factor_at(&r.0), FormFactor::LaptopAc);
}

#[test]
fn plan_answers_and_dry_run() {
    assert_eq!(parse_plan_answer(r#"{"plan":"balanced","vendor":"amd","level":"auto","cards":["card1"]}"#), Some(Ok("GPU performance level set to auto.".into())));
    assert!(parse_plan_answer(r#"{"skipped":true,"reason":"custom_override_active"}"#).unwrap().unwrap_err().contains("Reset to Stock"));
    assert!(parse_plan_answer(r#"{"skipped":true,"reason":"no_supported_gpu"}"#).unwrap().is_err());
    assert!(parse_plan_answer("nope").is_none());
    assert!(apply_power_plan("turbo-ultra").is_err());
    if backends::is_sandboxed() {
        assert!(apply_power_plan("balanced").unwrap().starts_with("Dry-run:"));
    }
    assert_eq!(pci_ids_lookup("10de  NVIDIA\n\t2782  AD104 [GeForce RTX 4070 Ti]\n", 0x10de, 0x2782).as_deref(), Some("GeForce RTX 4070 Ti"));
    assert_eq!(pci_ids_lookup("8086  Intel\n\ta7a0  Raptor Lake-P [Iris Xe Graphics]\n", 0x8086, 0xa7a0).as_deref(), Some("Iris Xe Graphics"));
    assert_eq!(pci_ids_lookup("8086  Intel\n\t1234  Plain name\n10de  N\n", 0x8086, 0x1234).as_deref(), Some("Plain name"));
    assert_eq!(pci_ids_lookup("8086  Intel\n10de  N\n\t1234  Other\n", 0x8086, 0x1234), None, "wrong vendor block");
}

#[test]
fn selection_falls_back_to_default() {
    let st = sample_hybrid();
    assert_eq!(st.selected(None).unwrap().0, 0);
    assert_eq!(st.selected(Some(2)).unwrap().0, 2);
    assert_eq!(st.selected(Some(9)).unwrap().0, 0, "out of range: the default");
    assert_eq!(st.gpus[1].card.pill_label(), "NVIDIA Discrete · sleeping");
    assert!(!st.nvidia_awake());
}
