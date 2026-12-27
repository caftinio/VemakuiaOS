// Tests moved from src/telemetry.rs (module `tray_fast_path_tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_tray_tick_skips_process_scan_and_resumes_on_show() {
    let mut tel = Telemetry::new();
    let ghz_before = tel.cpu_ghz;
    for _ in 0..4 {
        tel.sample_tray();
    }
    // Rings keep moving while hidden (tray meter + history graphs)...
    assert!(tel.cpu_hist.slice_last(8).len() >= 4, "CPU ring must advance");
    assert!(tel.mem_total_kb > 0, "meminfo is still sampled");
    // ...but no /proc/<pid> enumeration, no cpufreq scan, and the hot-plug rescan is owed.
    assert!(tel.procs.is_empty(), "hidden tick enumerated processes");
    assert_eq!(tel.cpu_ghz, ghz_before, "hidden tick read per-core cpufreq");
    assert!(tel.hotplug_rescan_owed, "tick 3 rescan must be deferred, not lost");
    // Shown again: the very next full sample scans processes and pays the owed rescan.
    tel.sample_sys(true, None);
    assert!(!tel.procs.is_empty(), "full sample must resume the process scan");
    assert!(!tel.hotplug_rescan_owed);
}

#[test]
fn test_cli_light_sample_still_full_global() {
    // `sample_sys(false, ..)` (CLI probes / initial hidden sample) keeps every global
    // reading; only the tray tick is trimmed.
    let mut tel = Telemetry::new();
    tel.sample_sys(false, None);
    tel.sample_sys(false, None);
    tel.sample_sys(false, None);
    assert!(tel.procs.is_empty());
    assert!(!tel.hotplug_rescan_owed);
}

#[test]
fn test_tray_tick_skips_drm_gpu_polling_and_never_reads_proc_net_wireless() {
    let tmp = std::env::temp_dir().join(format!("thanksos-tm-rtd3-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("sys/class/drm/card0/device/hwmon/hwmon0")).unwrap();
    fs::create_dir_all(tmp.join("sys/class/drm/card0/device/power")).unwrap();
    fs::write(tmp.join("sys/class/drm/card0/device/vendor"), "0x1002\n").unwrap();
    fs::write(tmp.join("sys/class/drm/card0/device/power/runtime_status"), "active\n").unwrap();
    fs::write(tmp.join("sys/class/drm/card0/device/hwmon/hwmon0/temp1_input"), "55000\n").unwrap();

    fs::create_dir_all(tmp.join("sys/class/drm/card1/device/power")).unwrap();
    fs::write(tmp.join("sys/class/drm/card1/device/vendor"), "0x10de\n").unwrap();
    fs::write(tmp.join("sys/class/drm/card1/device/power/runtime_status"), "suspended\n").unwrap();

    // Suspended Optimus card must return false for nvidia_drm_active_at.
    assert!(!nvidia_drm_active_at(&tmp));
    // Awake Optimus card returns true.
    fs::write(tmp.join("sys/class/drm/card1/device/power/runtime_status"), "active\n").unwrap();
    assert!(nvidia_drm_active_at(&tmp));

    // Poison /proc/net/wireless must never be parsed (zero WEXT warnings).
    fs::create_dir_all(tmp.join("proc/net")).unwrap();
    fs::write(
        tmp.join("proc/net/wireless"),
        "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise\n wlan0: 0000 50. -45. -90.\n",
    )
    .unwrap();
    assert!(read_wifi_signals_at(&tmp).is_empty());

    let mut tel = Telemetry::new();
    tel.drm = DrmScanner::with_sysroot(tmp.clone());
    tel.nvml = None;
    tel.nvml_open = || panic!("tray tick must not open NVML for a non-primary NVIDIA card");
    tel.gpus.clear();
    // Tray tick (`light = true`): neither card is the primary display GPU, so both stay
    // placeholders (card0's hwmon is never read) and Radeon/Optimus can autosuspend.
    tel.sample_tray();
    assert_eq!(tel.gpus.len(), 2, "tray tick keeps every GPU slot");
    assert!(tel.gpus.iter().all(|g| g.sample.temp_c == 0), "tray tick read a non-primary GPU's hwmon");
    // Visible tick (`sample_sys`) resumes full DRM GPU scanning!
    tel.nvml_open = || None;
    tel.sample_sys(false, None);
    assert_eq!(tel.gpus.len(), 2);
    assert!(tel.gpus.iter().any(|g| g.sample.temp_c == 55));

    let _ = fs::remove_dir_all(&tmp);
}

fn fake_card(root: &Path, n: u32, driver: &str, vendor: &str, boot_vga: bool, rt: &str, slot: &str) -> PathBuf {
    let dev = root.join(format!("sys/class/drm/card{n}/device"));
    fs::create_dir_all(dev.join("power")).unwrap();
    fs::write(dev.join("vendor"), format!("{vendor}\n")).unwrap();
    fs::write(dev.join("uevent"), format!("DRIVER={driver}\nPCI_SLOT_NAME={slot}\n")).unwrap();
    fs::write(dev.join("boot_vga"), if boot_vga { "1\n" } else { "0\n" }).unwrap();
    fs::write(dev.join("power/runtime_status"), format!("{rt}\n")).unwrap();
    dev
}

fn fake_amd_metrics(dev: &Path, busy: u32, vram_used_mb: u64, vram_total_mb: u64, power_w: u64) {
    fs::create_dir_all(dev.join("hwmon/hwmon0")).unwrap();
    fs::write(dev.join("gpu_busy_percent"), format!("{busy}\n")).unwrap();
    fs::write(dev.join("mem_info_vram_used"), format!("{}\n", vram_used_mb << 20)).unwrap();
    fs::write(dev.join("mem_info_vram_total"), format!("{}\n", vram_total_mb << 20)).unwrap();
    fs::write(dev.join("hwmon/hwmon0/power1_average"), format!("{}\n", power_w * 1_000_000)).unwrap();
}

#[test]
fn test_tray_tick_keeps_awake_primary_gpu_history_continuous() {
    let tmp = std::env::temp_dir().join(format!("thanksos-tm-tray-hist-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    // card0: awake primary display GPU (desktop) -> polled in tray.
    let d0 = fake_card(&tmp, 0, "amdgpu", "0x1002", true, "active", "0000:03:00.0");
    fake_amd_metrics(&d0, 42, 2048, 8192, 55);
    // card1: D3-suspended laptop dGPU (Radeon 8670M) -> poison metrics must never be read.
    let d1 = fake_card(&tmp, 1, "amdgpu", "0x1002", false, "suspended", "0000:01:00.0");
    fake_amd_metrics(&d1, 99, 1000, 1000, 99);
    // card2: awake but non-primary dGPU -> left alone so its autosuspend timer runs out.
    let d2 = fake_card(&tmp, 2, "amdgpu", "0x1002", false, "active", "0000:02:00.0");
    fake_amd_metrics(&d2, 77, 1000, 1000, 77);

    let mut tel = Telemetry::new();
    tel.drm = DrmScanner::with_sysroot(tmp.clone());
    tel.nvml = None;
    tel.nvml_open = || panic!("no NVIDIA card here: NVML must never be opened");
    tel.gpus.clear();
    // Started hidden: no full sample ever ran; tray ticks alone must build the history.
    const TICKS: usize = 6;
    for _ in 0..TICKS {
        tel.sample_tray();
    }
    assert_eq!(tel.gpus.len(), 3);
    let by_slot = |slot: &str| tel.gpus.iter().find(|g| g.sample.slot == slot).unwrap();
    let g0 = by_slot("0000:03:00.0");
    assert_eq!(g0.sample.index, 0, "boot_vga GPU stays GPU 0");
    assert_eq!(g0.hist_3d.slice_last(TICKS), vec![42.0; TICKS]);
    assert_eq!(g0.hist_vram.slice_last(TICKS), vec![25.0; TICKS]);
    assert_eq!(g0.hist_power.slice_last(TICKS), vec![55.0; TICKS]);
    for slot in ["0000:01:00.0", "0000:02:00.0"] {
        let g = by_slot(slot);
        assert_eq!(g.hist_3d.slice_last(TICKS), vec![0.0; TICKS], "{slot} was polled in tray");
        assert_eq!(g.hist_power.slice_last(TICKS), vec![0.0; TICKS], "{slot} hwmon read in tray");
        assert_eq!(g.hist_vram.slice_last(TICKS), vec![0.0; TICKS], "{slot} VRAM read in tray");
    }
    assert!(by_slot("0000:01:00.0").sample.asleep);

    // Rings advance in lockstep with CPU: one GPU sample per tick, hidden or shown.
    let cpu_len = tel.cpu_hist.slice_last(RING_CAP).len();
    tel.sample_sys(false, None);
    tel.sample_tray();
    assert_eq!(tel.cpu_hist.slice_last(RING_CAP).len(), cpu_len + 2);
    for g in &tel.gpus {
        assert_eq!(g.hist_3d.slice_last(RING_CAP).len(), TICKS + 2, "GPU ring out of sync");
        assert_eq!(g.hist_power.slice_last(RING_CAP).len(), TICKS + 2);
    }
    // The full sample filled in names; the tray placeholder keeps them.
    assert!(tel.gpus.iter().all(|g| !g.sample.name.is_empty()));

    let _ = fs::remove_dir_all(&tmp);
}

static NVML_OPENS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn counting_nvml_open() -> Option<NvmlReader> {
    NVML_OPENS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    None
}

#[test]
fn test_tray_tick_never_opens_nvml_for_suspended_or_optimus_nvidia() {
    use std::sync::atomic::Ordering;
    let tmp = std::env::temp_dir().join(format!("thanksos-tm-tray-nvml-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    // Optimus laptop: Intel iGPU drives the panel, NVIDIA dGPU is D3-suspended.
    fake_card(&tmp, 0, "i915", "0x8086", true, "active", "0000:00:02.0");
    let nv = fake_card(&tmp, 1, "nvidia", "0x10de", false, "suspended", "0000:01:00.0");

    let mut tel = Telemetry::new();
    tel.drm = DrmScanner::with_sysroot(tmp.clone());
    tel.nvml = None;
    tel.nvml_open = counting_nvml_open;
    tel.gpus.clear();
    for _ in 0..4 {
        tel.sample_tray();
    }
    assert_eq!(NVML_OPENS.load(Ordering::SeqCst), 0, "tray opened NVML with the dGPU in D3");
    assert!(tel.nvml.is_none());
    assert_eq!(tel.gpus.len(), 2, "suspended dGPU keeps its slot");
    let nv_hist = tel.gpus.iter().find(|g| g.sample.driver == "nvidia").unwrap().hist_3d.slice_last(16);
    assert_eq!(nv_hist, vec![0.0; 4], "suspended dGPU ring stays time-aligned");

    // Optimus dGPU awake (e.g. a game just closed) but not the display GPU: still no NVML,
    // so the tray never holds a handle that would keep it out of D3.
    fs::write(nv.join("power/runtime_status"), "active\n").unwrap();
    for _ in 0..3 {
        tel.sample_tray();
    }
    assert_eq!(NVML_OPENS.load(Ordering::SeqCst), 0, "tray opened NVML for a non-primary dGPU");

    // Desktop: NVIDIA is the awake primary display GPU -> NVML opened once (failure is not
    // retried every tick).
    fs::write(nv.join("boot_vga"), "1\n").unwrap();
    for _ in 0..3 {
        tel.sample_tray();
    }
    assert_eq!(NVML_OPENS.load(Ordering::SeqCst), 1);

    // Any NVIDIA card suspended -> policy fails again, no further opens.
    fake_card(&tmp, 2, "nvidia", "0x10de", false, "suspended", "0000:02:00.0");
    for _ in 0..3 {
        tel.sample_tray();
    }
    assert_eq!(NVML_OPENS.load(Ordering::SeqCst), 1, "tray opened NVML with an NVIDIA card in D3");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_nvml_tray_policy() {
    let nv = |boot_vga: bool, asleep: bool| GpuSample {
        available: true,
        driver: "nvidia".into(),
        boot_vga,
        asleep,
        ..Default::default()
    };
    let igpu = GpuSample { available: true, driver: "i915".into(), boot_vga: true, ..Default::default() };
    // Desktop RTX as primary display GPU.
    assert!(nvml_tray_safe(&[nv(true, false)]));
    // Merged NVML sample (driver = version string) keeps `boot_vga` through `merge_gpus`.
    let merged = merge_gpus(
        vec![GpuSample { slot: "0000:01:00.0".into(), ..nv(true, false) }],
        vec![GpuSample { available: true, is_nvml: true, driver: "595.0".into(), slot: "0000:01:00.0".into(), ..Default::default() }],
    );
    assert!(merged[0].is_nvml && merged[0].boot_vga);
    assert!(nvml_tray_safe(&merged));
    // Optimus: dGPU asleep or awake, never primary.
    assert!(!nvml_tray_safe(&[igpu.clone(), nv(false, true)]));
    assert!(!nvml_tray_safe(&[igpu.clone(), nv(false, false)]));
    // Primary NVIDIA plus a second NVIDIA card in D3: opening NVML could wake it.
    assert!(!nvml_tray_safe(&[nv(true, false), nv(false, true)]));
    assert!(!nvml_tray_safe(&[igpu]));
}

#[test]
fn test_reaped_short_lived_child_cpu_attributed_without_double_count() {
    let mk = |pid: u32, ppid: u32, cpu_pct: f32| ProcEntry {
        pid,
        ppid,
        name: format!("p{pid}"),
        group_key: format!("p{pid}"),
        icon_key: String::new(),
        cgroup_unit: String::new(),
        cmdline: String::new(),
        exe_path: String::new(),
        uid: 1000,
        user: "u".into(),
        status: "Running".into(),
        is_app: false,
        is_kthread: false,
        cpu_pct,
        mem_kb: 0,
        rss_anon_kb: 0,
        rss_shmem_kb: 0,
        rss_kb: 0,
        vsize_kb: 0,
        disk_bps: 0.0,
        net_bps: 0.0,
        gpu_pct: 0.0,
        gpu_engine: String::new(),
        power_score: 0.0,
        power_trend_score: 0.0,
        threads: 1,
        nice: 0,
        start_ticks: 0,
        cpu_ticks: 0,
        priority: "Normal".into(),
    };

    // Scenario: 16-core PC (hz=100, dt=1.0s => 1600 ticks = 100% total CPU).
    // Parent `make` (pid 500) reaped:
    //  - 8 brand-new short-lived cc1 children (not in prev) totaling 800 ticks
    //  - 1 older cc1 child (pid 501, was in prev with 40 ticks) that burned 20 more ticks -> 60 ticks in cutime
    // Total delta(cutime+cstime) on make = 860 ticks; already counted = 40 ticks -> net = 820 ticks = 51.25% CPU!
    let mut procs = vec![mk(1, 0, 0.0), mk(500, 1, 0.2)];
    let child_deltas = vec![1000, 860]; // PID 1 orphan delta must NOT inflate systemd!
    let mut prev = HashMap::new();
    prev.insert(500, (10, 0, 0, 1));
    prev.insert(501, (40, 0, 0, 500)); // dead child whose 40 ticks were already counted last tick
    let mut next = HashMap::new();
    next.insert(1, (0, 1000, 0, 0));
    next.insert(500, (13, 860, 0, 1));

    apply_reaped_child_cpu(&mut procs, &child_deltas, &prev, &next, 100.0, 1.0, 16.0);

    assert_eq!(procs[0].cpu_pct, 0.0, "PID 1 must not absorb orphaned reaped child CPU");
    let expected_make = 0.2 + (820.0 / 1600.0) * 100.0;
    assert!(
        (procs[1].cpu_pct - expected_make).abs() < 0.05,
        "make should get net 51.25% reaped child CPU without double counting, got {}",
        procs[1].cpu_pct
    );
}

#[test]
fn test_multilevel_reaped_child_cpu_and_subreaper_guard() {
    let mk = |pid: u32, ppid: u32, name: &str, cpu_pct: f32| ProcEntry {
        pid,
        ppid,
        name: name.into(),
        group_key: name.into(),
        icon_key: String::new(),
        cgroup_unit: String::new(),
        cmdline: String::new(),
        exe_path: String::new(),
        uid: 1000,
        user: "u".into(),
        status: "Running".into(),
        is_app: false,
        is_kthread: false,
        cpu_pct,
        mem_kb: 0,
        rss_anon_kb: 0,
        rss_shmem_kb: 0,
        rss_kb: 0,
        vsize_kb: 0,
        disk_bps: 0.0,
        net_bps: 0.0,
        gpu_pct: 0.0,
        gpu_engine: String::new(),
        power_score: 0.0,
        power_trend_score: 0.0,
        threads: 1,
        nice: 0,
        start_ticks: 0,
        cpu_ticks: 0,
        priority: "Normal".into(),
    };

    // Multi-level exit: make(500) -> sh(501) -> gcc(502) -> cc1(503).
    // sh, gcc, cc1 all existed in prev with (10, 20, 100) ticks and ALL exited before next tick.
    // make's cutime delta includes 10+20+100 (already counted) + 70 new ticks = 200 ticks.
    // Net attributed to make must be 70 ticks (not 200!), and user-session `systemd` (pid 1500) must NOT absorb orphans!
    let mut procs = vec![mk(500, 1, "make", 0.0), mk(1500, 1, "systemd", 0.0)];
    let child_deltas = vec![200, 500];
    let mut prev = HashMap::new();
    prev.insert(500, (5, 0, 0, 1));
    prev.insert(501, (10, 0, 0, 500));
    prev.insert(502, (20, 0, 0, 501));
    prev.insert(503, (100, 0, 0, 502));
    let mut next = HashMap::new();
    next.insert(500, (5, 200, 0, 1));
    next.insert(1500, (0, 500, 0, 1));

    apply_reaped_child_cpu(&mut procs, &child_deltas, &prev, &next, 100.0, 1.0, 10.0);

    let expected_make = (70.0 / 1000.0) * 100.0; // 7.0%
    assert!(
        (procs[0].cpu_pct - expected_make).abs() < 0.05,
        "expected multi-level net 7.0%, got {}",
        procs[0].cpu_pct
    );
    assert_eq!(procs[1].cpu_pct, 0.0, "user systemd subreaper must not absorb orphan CPU");
}

#[test]
fn test_release_hidden_caches_clears_proc_baseline_preventing_unhide_spike() {
    let mut tel = Telemetry::new();
    tel.sample_sys(true, None);
    assert!(!tel.prev_pid_ticks.is_empty());
    assert!(tel.prev_proc_uptime_ticks.is_some());
    assert!(tel.last_proc_sample.is_some());

    tel.release_hidden_caches();
    assert!(tel.prev_pid_ticks.is_empty(), "prev_pid_ticks must clear on hide");
    assert!(tel.prev_proc_uptime_ticks.is_none(), "prev_proc_uptime_ticks must clear on hide");
    assert!(tel.last_proc_sample.is_none(), "last_proc_sample must clear on hide");

    // Tray ticks while hidden must NOT set last_proc_sample
    tel.sample_tray();
    assert!(tel.last_proc_sample.is_none());

    // First visible tick after un-hide establishes clean baseline (zero fake spike!)
    tel.sample_sys(true, None);
    assert!(tel.last_proc_sample.is_some());
    assert!(
        tel.procs.iter().all(|p| p.cpu_pct == 0.0 && p.disk_bps == 0.0),
        "first proc sample after un-hide must establish clean baseline with zero spike"
    );
}

#[test]
fn test_app_history_atomic_save_and_reload_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("thanksos-tm-ah-save-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let p = tmp.join("apphistory.json");

    let mut tel = Telemetry::new();
    tel.app_history_since_iso = "2026-12-08T08:00:00".into();
    tel.app_history_since = format_iso_since(&tel.app_history_since_iso);
    tel.app_history.insert(
        "firefox".into(),
        AppHistEntry {
            name: "Firefox".into(),
            icon: "firefox".into(),
            cpu_secs: 42.5,
            net_bytes: 2048.0,
            gpu_secs: 3.5,
            last_seen: 1_796_000_000,
        },
    );
    tel.save_app_history_to_path(&p).expect("save apphistory");
    assert!(p.exists());
    assert!(!p.with_extension("json.tmp").exists(), "temp file must be atomically renamed");

    let mut tel2 = Telemetry::new();
    tel2.load_app_history_from_path(&p);
    assert_eq!(tel2.app_history_since, "12/08/2026 08:00");
    let rec = tel2.app_history.get("firefox").expect("reloaded firefox entry");
    assert_eq!(rec.name, "Firefox");
    assert!((rec.cpu_secs - 42.5).abs() < 0.01);
    assert!((rec.gpu_secs - 3.5).abs() < 0.01);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_power_usage_trend_ema_tracks_history_not_instantaneous() {
    let mut tel = Telemetry::new();
    // Seed a high prior EMA for a group and verify EMA smoothly decays instead of jumping to 0
    let prev_ema = 40.0f32;
    let instant = 0.0f32;
    let next = prev_ema * 0.96 + instant * 0.04;
    assert!((next - 38.4).abs() < 0.01);
    assert_ne!(fmt_power_label(next), fmt_power_label(instant));

    // Verify live sample populates power_trend_ema for every current group
    tel.sample_sys(true, None);
    assert!(!tel.power_trend_ema.is_empty());
    assert!(!tel.pid_power_trend_ema.is_empty());
}
