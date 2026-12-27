// Tests moved from src/gpu_tune.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

#[test]
fn test_plan_to_gpu_mapping() {
    let cases = [
        ("power-saver", PowerMizer::Auto, 2, "power-saver"),
        ("balanced", PowerMizer::Auto, 2, "balanced"),
        ("performance", PowerMizer::Adaptive, 0, "performance"),
        ("max-performance", PowerMizer::PreferMaximum, 1, "max-performance"),
    ];
    for (plan, pm, val, helper) in cases {
        let g = gpu_plan_for(plan).unwrap();
        assert_eq!(g.powermizer, pm, "{plan}");
        assert_eq!(g.powermizer.value(), val, "{plan}");
        assert_eq!(g.helper_plan, helper, "{plan}");
    }
}

#[test]
fn test_plan_aliases() {
    for alias in ["ultimate-performance", "ultimate", "max", "Maximum_Performance"] {
        let g = gpu_plan_for(alias).unwrap();
        assert_eq!((g.powermizer.value(), g.helper_plan), (1, "max-performance"), "{alias}");
    }
    for alias in ["high-performance", "high_performance", " Performance "] {
        let g = gpu_plan_for(alias).unwrap();
        assert_eq!((g.powermizer.value(), g.helper_plan), (0, "performance"), "{alias}");
    }
    for alias in ["saver", "powersaver", "power_saver"] {
        let g = gpu_plan_for(alias).unwrap();
        assert_eq!((g.powermizer.value(), g.helper_plan), (2, "power-saver"), "{alias}");
    }
    assert_eq!(gpu_plan_for("BALANCED").unwrap().helper_plan, "balanced");
    assert_eq!(gpu_plan_for("turbo"), None);
    assert_eq!(gpu_plan_for(""), None);
}

#[test]
fn test_serialized_worker_coalesces_to_latest_desired_plan() {
    let log = Arc::new(Mutex::new(Vec::<(String, PowerSource)>::new()));
    let gate_rx = Arc::new((Mutex::new(false), Condvar::new()));
    let log_bg = Arc::clone(&log);
    let gate_bg = Arc::clone(&gate_rx);
    let worker = GpuWorker::start(move |job| {
        let is_first = {
            let mut l = log_bg.lock().unwrap();
            l.push((job.plan.clone(), job.src));
            l.len() == 1
        };
        if is_first {
            let (m, cv) = &*gate_bg;
            let mut g = m.lock().unwrap();
            while !*g {
                g = cv.wait(g).unwrap();
            }
        }
        Vec::new()
    });
    let mk = |plan: &str, src: PowerSource| DesiredJob {
        plan: plan.into(),
        src,
        nv: None,
        steps: plan_steps_for(plan, src, None, false).unwrap(),
    };
    let _ = worker.submit(mk("power-saver", PowerSource::LAPTOP_BATTERY), None);
    let dl = Instant::now() + Duration::from_secs(1);
    while log.lock().unwrap().is_empty() && Instant::now() < dl {
        thread::sleep(Duration::from_millis(5));
    }
    let _ = worker.submit(mk("balanced", PowerSource::LAPTOP_AC), None);
    let _ = worker.submit(mk("performance", PowerSource::LAPTOP_AC), None);
    let w_handle = {
        let w2 = Arc::clone(&worker);
        thread::spawn(move || {
            w2.submit(
                mk("max-performance", PowerSource::LAPTOP_AC),
                Some(Duration::from_secs(2)),
            )
        })
    };
    thread::sleep(Duration::from_millis(20));
    {
        let (m, cv) = &*gate_rx;
        *m.lock().unwrap() = true;
        cv.notify_all();
    }
    assert_eq!(w_handle.join().unwrap(), Outcome::Done(Vec::new()));
    let seen = log.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![
            ("power-saver".to_string(), PowerSource::LAPTOP_BATTERY),
            ("max-performance".to_string(), PowerSource::LAPTOP_AC),
        ],
        "intermediate rapid plans must coalesce to latest desired slot"
    );
}

#[test]
fn test_powermizer_follow_override() {
    assert!(powermizer_follows_plan(None));
    assert!(powermizer_follows_plan(Some(&json!({}))));
    assert!(powermizer_follows_plan(Some(&json!({"powermizer_follow_plan": true}))));
    assert!(powermizer_follows_plan(Some(&json!({"powermizer_follow_plan": "no"}))));
    assert!(powermizer_follows_plan(Some(&json!([1, 2]))));
    assert!(!powermizer_follows_plan(Some(&json!({"powermizer_follow_plan": false}))));

    let off = json!({"powermizer_follow_plan": false});
    let s = plan_steps("max-performance", Some(&off), true).unwrap();
    assert_eq!(s.nvidia_args, None, "override leaves PowerMizer alone");
    assert_eq!(s.helper_plan, "max-performance", "the helper still follows the plan");

    let s = plan_steps("max-performance", None, true).unwrap();
    assert_eq!(
        s.nvidia_args,
        Some(vec!["-a".to_string(), "[gpu:0]/GpuPowerMizerMode=1".to_string()])
    );
    let s = plan_steps("balanced", None, true).unwrap();
    assert_eq!(s.nvidia_args.unwrap()[1], "[gpu:0]/GpuPowerMizerMode=2");
    let s = plan_steps("high-performance", None, true).unwrap();
    assert_eq!(s.nvidia_args.unwrap()[1], "[gpu:0]/GpuPowerMizerMode=0");

    // No NVIDIA card / no DISPLAY / no binary: PowerMizer step dropped, helper kept.
    let s = plan_steps("performance", None, false).unwrap();
    assert_eq!(s.nvidia_args, None);
    assert_eq!(s.helper_plan, "performance");
    assert_eq!(plan_steps("nope", None, true), None);
}

#[test]
fn test_override_read_from_file() {
    let dir = std::env::temp_dir().join(format!("thanksos-power-gpu-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let f = dir.join("gpu.json");
    fs::write(&f, r#"{"powermizer_follow_plan": false}"#).unwrap();
    assert!(!powermizer_follows_plan(read_gpu_json(&f).as_ref()));
    fs::write(&f, "{ junk").unwrap();
    assert!(powermizer_follows_plan(read_gpu_json(&f).as_ref()));
    assert!(powermizer_follows_plan(read_gpu_json(&dir.join("missing.json")).as_ref()));
    let _ = fs::remove_dir_all(&dir);
    assert!(gpu_settings_file().ends_with("thanksos/settings/gpu.json"));
}

#[test]
fn test_harness_never_runs_live_tuning() {
    // Inside `cargo test` the gate always refuses, whatever the environment says.
    let g = Gate::current();
    assert!(g.unit_test);
    assert!(g.refusal().is_some());
    for plan in ["power-saver", "balanced", "performance", "max-performance"] {
        match dispatch(plan, Some(TIMEOUT)) {
            Outcome::Skipped(why) => assert!(why.contains("unit test"), "{why}"),
            other => panic!("live GPU tuning reached from a test: {other:?}"),
        }
        match dispatch_for(plan, PowerSource::LAPTOP_BATTERY, Some(TIMEOUT)) {
            Outcome::Skipped(why) => assert!(why.contains("unit test"), "{why}"),
            other => panic!("live GPU tuning reached from a test: {other:?}"),
        }
    }
    // Each gate on its own refuses.
    let each = [
        Gate { hidden_test: true, ..Gate::default() },
        Gate { automation: true, ..Gate::default() },
        Gate { power_test: true, ..Gate::default() },
        Gate { dry_run: true, ..Gate::default() },
    ];
    for g in each {
        assert!(g.refusal().is_some(), "{g:?}");
        for src in [PowerSource::DESKTOP, PowerSource::LAPTOP_AC, PowerSource::LAPTOP_BATTERY] {
            assert!(matches!(dispatch_with_gate("balanced", src, None, g), Outcome::Skipped(_)));
        }
    }
    assert_eq!(Gate::default().refusal(), None);
}

#[test]
fn test_powermizer_by_power_source() {
    let cases = [
        ("power-saver", 2, 2),
        ("balanced", 2, 2),
        ("performance", 0, 2),
        ("max-performance", 1, 0),
    ];
    for (plan, on_ac, on_bat) in cases {
        for src in [PowerSource::DESKTOP, PowerSource::LAPTOP_AC] {
            let g = gpu_plan_for_source(plan, src).unwrap();
            assert_eq!(g.powermizer.value(), on_ac, "{plan} {src:?}");
            assert_eq!(g.helper_plan, plan);
        }
        let g = gpu_plan_for_source(plan, PowerSource::LAPTOP_BATTERY).unwrap();
        assert_eq!(g.powermizer.value(), on_bat, "{plan} on battery");
        assert_ne!(g.powermizer, PowerMizer::PreferMaximum, "never P0 on battery");
        assert_eq!(g.helper_plan, plan);
        // A "desktop on battery" (UPS, wireless mouse) is still treated as AC.
        let odd = PowerSource { is_laptop: false, on_battery: true };
        assert_eq!(gpu_plan_for_source(plan, odd).unwrap().powermizer.value(), on_ac);

        let s = plan_steps_for(plan, PowerSource::LAPTOP_BATTERY, None, true).unwrap();
        assert_eq!(s.nvidia_args.unwrap()[1], format!("[gpu:0]/GpuPowerMizerMode={on_bat}"));
    }
}

#[test]
fn test_both_helper_methods_dispatched() {
    for plan in ["power-saver", "balanced", "performance", "max-performance"] {
        for src in [PowerSource::DESKTOP, PowerSource::LAPTOP_BATTERY] {
            let steps = plan_steps_for(plan, src, None, false).unwrap();
            let mut calls = Vec::new();
            let notes = run_helper_calls(&steps, |m, p| {
                calls.push((m.to_string(), p.to_string()));
                Ok(())
            });
            assert!(notes.is_empty());
            assert_eq!(
                calls,
                vec![
                    ("ApplyPowerPlan".to_string(), plan.to_string()),
                    ("ApplyCpuPowerPlan".to_string(), plan.to_string()),
                ]
            );
        }
    }
    // A failing GPU call never stops the CPU call; errors become notes.
    let steps = plan_steps("balanced", None, false).unwrap();
    let mut calls = Vec::new();
    let notes = run_helper_calls(&steps, |m, _| {
        calls.push(m.to_string());
        if m == GPU_METHOD {
            Err("gpu failed".into())
        } else {
            Ok(())
        }
    });
    assert_eq!(calls, vec![GPU_METHOD, CPU_METHOD]);
    assert_eq!(notes, vec!["gpu failed".to_string()]);
}

fn fake_supply(root: &Path, name: &str, files: &[(&str, &str)]) {
    let d = root.join(name);
    fs::create_dir_all(&d).unwrap();
    for (k, v) in files {
        fs::write(d.join(k), format!("{v}\n")).unwrap();
    }
}

#[test]
fn test_power_source_from_fake_sysfs() {
    let root = std::env::temp_dir().join(format!("thanksos-power-src-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let none = root.join("no-chassis");

    let desk = root.join("desk");
    fake_supply(&desk, "hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")]);
    assert_eq!(PowerSource::detect_in(&desk, &none), PowerSource::DESKTOP);

    let lap = root.join("lap");
    fake_supply(&lap, "BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    fake_supply(&lap, "AC", &[("type", "Mains"), ("online", "0")]);
    assert_eq!(PowerSource::detect_in(&lap, &none), PowerSource::LAPTOP_BATTERY);
    fake_supply(&lap, "AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(PowerSource::detect_in(&lap, &none), PowerSource::LAPTOP_AC);

    // No AC entry: the battery status decides.
    let bare = root.join("bare");
    fake_supply(&bare, "BAT1", &[("type", "Battery"), ("status", "Charging")]);
    assert_eq!(PowerSource::detect_in(&bare, &none), PowerSource::LAPTOP_AC);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_benign_dbus_errors() {
    assert!(is_benign_dbus_error("org.freedesktop.DBus.Error.UnknownMethod"));
    assert!(is_benign_dbus_error("org.freedesktop.DBus.Error.ServiceUnknown"));
    assert!(!is_benign_dbus_error("org.freedesktop.DBus.Error.AccessDenied"));
    assert!(is_benign_dbus_error("org.freedesktop.DBus.Error.UnknownObject"));
}

#[test]
fn test_multi_gpu_index_detection_and_fallback() {
    let root = std::env::temp_dir().join(format!("thanksos-power-nvidx-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    // Empty / missing dir falls back safely to [gpu:0].
    assert_eq!(detect_nvidia_gpu_index_in(&root, None), 0);

    // Two NVIDIA GPUs where the second drives the display (boot_vga=1) + an NVIDIA audio function.
    let mk = |bus: &str, vendor: &str, class: &str, boot: &str| {
        let d = root.join(bus);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
        fs::write(d.join("class"), format!("{class}\n")).unwrap();
        fs::write(d.join("boot_vga"), format!("{boot}\n")).unwrap();
    };
    mk("0000:00:02.0", "0x8086", "0x030000", "0"); // Intel iGPU ignored
    mk("0000:0a:00.0", "0x10de", "0x030200", "0"); // NVIDIA GPU 0 (compute)
    mk("0000:0a:00.1", "0x10de", "0x040300", "0"); // NVIDIA audio ignored
    mk("0000:2b:00.0", "0x10de", "0x030000", "1"); // NVIDIA GPU 1 (display)

    assert_eq!(detect_nvidia_gpu_index_in(&root, None), 1);
    let steps = plan_steps_for_gpu("max-performance", PowerSource::DESKTOP, None, true, 1).unwrap();
    assert_eq!(steps.nvidia_args.unwrap()[1], "[gpu:1]/GpuPowerMizerMode=1");

    // Matching card PCI bus in gpu.json overrides boot_vga.
    let pick0 = json!({"card": "00000000:0A:00.0"});
    assert_eq!(detect_nvidia_gpu_index_in(&root, Some(&pick0)), 0);

    // Explicit gpu_index overrides everything.
    let explicit = json!({"gpu_index": 2});
    assert_eq!(detect_nvidia_gpu_index_in(&root, Some(&explicit)), 2);
    let s2 = plan_steps_for("performance", PowerSource::DESKTOP, Some(&explicit), true).unwrap();
    assert_eq!(s2.nvidia_args.unwrap()[1], "[gpu:2]/GpuPowerMizerMode=0");

    let _ = fs::remove_dir_all(&root);
}
