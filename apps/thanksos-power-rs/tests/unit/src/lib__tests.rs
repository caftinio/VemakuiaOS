// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;

use crate::TEST_ENV_LOCK as ENV_LOCK;

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-power-test-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_time_text_and_items() {
    assert_eq!(power::time_text(0), "Never");
    assert_eq!(power::time_text(1), "1 minute");
    assert_eq!(power::time_text(5), "5 minutes");
    assert_eq!(power::time_text(60), "1 hour");
    assert_eq!(power::time_text(61), "1 hour 1 minute");
    assert_eq!(power::time_text(90), "1 hour 30 minutes");
    assert_eq!(power::time_text(120), "2 hours");

    // Custom minute 7 inserted between 5 and 10, Never stays last
    let items = power::time_items(Some(7));
    let vals: Vec<i64> = items.iter().map(|(v, _)| *v).collect();
    let idx5 = vals.iter().position(|&v| v == 5).unwrap();
    let idx7 = vals.iter().position(|&v| v == 7).unwrap();
    assert_eq!(idx7, idx5 + 1);
    assert_eq!(*vals.last().unwrap(), 0);
    assert_eq!(items.last().unwrap().1, "Never");
    assert_eq!(items[0].1, "1 minute");
}

#[test]
fn test_key_for_and_plan_normalization() {
    assert_eq!(power::key_for("button", false), "button");
    assert_eq!(power::key_for("button", true), "button_battery");
    assert_eq!(power::key_for("lid", true), "lid_battery");
    assert_eq!(power::key_for("theme", true), "theme");

    assert_eq!(power::normalize_plan("high-performance"), "performance");
    assert_eq!(power::normalize_plan("saver"), "power-saver");
    assert_eq!(power::normalize_plan("balanced"), "balanced");
    for alias in [
        "max",
        "max-performance",
        "max_performance",
        "maximum",
        "maximum-performance",
        "ultimate",
        "ultimate-performance",
        "MAX-PERFORMANCE",
    ] {
        assert_eq!(power::normalize_plan(alias), "max-performance");
    }
}

#[test]
fn test_plans_order_and_labels() {
    assert_eq!(
        power::PLANS,
        &["balanced", "power-saver", "performance", "max-performance"]
    );
    assert_eq!(power::plan_text("balanced"), "Balanced");
    assert_eq!(power::plan_text("power-saver"), "Power saver");
    assert_eq!(power::plan_text("performance"), "High performance");
    assert_eq!(power::plan_text("max-performance"), "Maximum performance");
}

#[test]
fn test_plan_defaults_max_performance() {
    let d = power::plan_defaults("max-performance");
    assert_eq!(d.display_off, 0);
    assert_eq!(d.sleep_after, 0);
    assert_eq!(d.display_off_battery, 0);
    assert_eq!(d.sleep_after_battery, 0);
    assert!(!d.lock_on_idle);
    assert_eq!(d.hdd_spindown, 0);

    let td = power::plan_timeout_defaults("max-performance");
    assert!(td.iter().all(|(_, v)| *v == 0));

    // Even with non-zero top-level legacy timeouts, max-performance stays all zeros unless overridden per-plan.
    let mut raw = Map::new();
    raw.insert("display_off".into(), json!(10));
    raw.insert("sleep_after".into(), json!(30));
    let eff = power::timeouts_for_plan(Some("max-performance"), Some(&raw));
    assert_eq!(eff["display_off"], json!(0));
    assert_eq!(eff["sleep_after"], json!(0));
    assert_eq!(eff["display_off_battery"], json!(0));
    assert_eq!(eff["sleep_after_battery"], json!(0));

    let st = power::settings(Some("max-performance"), Some(&Map::new()));
    assert_eq!(st["display_off"], json!(0));
    assert_eq!(st["sleep_after"], json!(0));
    assert_eq!(st["hdd_spindown"], json!(0));
    assert_eq!(st["lock_on_idle"], json!(false));

    // PPD fallback mapping when placeholder driver omits performance
    let placeholder_ppd = vec!["balanced".to_string(), "power-saver".to_string()];
    assert_eq!(
        power::ppd_target_for_plan("max-performance", &placeholder_ppd),
        Some("balanced")
    );
    assert_eq!(
        power::ppd_target_for_plan("performance", &placeholder_ppd),
        Some("balanced")
    );
    let full_ppd = vec![
        "balanced".to_string(),
        "power-saver".to_string(),
        "performance".to_string(),
    ];
    assert_eq!(
        power::ppd_target_for_plan("max-performance", &full_ppd),
        Some("performance")
    );
    assert_eq!(cooling::plan_to_lg_fan_mode("max-performance"), Some(2));
    assert_eq!(
        cooling::profile_for_plan("max-performance", &["balanced".into(), "performance".into()]),
        Some("performance".into())
    );
}

#[test]
fn test_per_plan_timeouts_and_clear_override() {
    let mut raw = Map::new();
    raw.insert(
        "plan_timeouts".into(),
        json!({
            "balanced": {"display_off": 20, "sleep_after": 45},
            "power-saver": {"display_off": 3}
        }),
    );
    let b = power::timeouts_for_plan(Some("balanced"), Some(&raw));
    assert_eq!(b["display_off"], json!(20));
    assert_eq!(b["sleep_after"], json!(45));
    assert_eq!(b["display_off_battery"], json!(5));

    let ps = power::timeouts_for_plan(Some("power-saver"), Some(&raw));
    assert_eq!(ps["display_off"], json!(3));
    assert_eq!(ps["sleep_after"], json!(15));

    let perf = power::timeouts_for_plan(Some("performance"), Some(&raw));
    assert_eq!(perf["display_off"], json!(0));
    assert_eq!(perf["sleep_after"], json!(0));

    // Top-level --set display_off=7 clears balanced's per-plan display_off override
    let mut vals = Map::new();
    vals.insert("display_off".into(), json!(7));
    let cleared = power::clear_active_plan_overrides(&raw, &vals, "balanced").unwrap();
    assert!(cleared["balanced"].get("display_off").is_none());
    assert_eq!(cleared["balanced"]["sleep_after"], json!(45));
}

#[test]
fn test_real_ppd_set_never_runs_from_automation_or_tests() {
    // Regression: choosing a plan in the window from an automation session ran the real
    // `powerprofilesctl set` and changed the host's system-wide power profile.
    assert!(!power::may_run_ppd_set(true, false, false));
    assert!(!power::may_run_ppd_set(false, true, false));
    assert!(power::may_run_ppd_set(true, true, true));
    assert!(power::may_run_ppd_set(false, false, false));
}

#[test]
fn test_split_plan_timeout_key() {
    assert_eq!(
        split_plan_timeout_key("balanced.display_off"),
        Some(("balanced".into(), "display_off"))
    );
    assert_eq!(
        split_plan_timeout_key("plan_timeouts.saver.sleep_after_battery"),
        Some(("power-saver".into(), "sleep_after_battery"))
    );
    assert_eq!(
        split_plan_timeout_key("max-performance.display_off"),
        Some(("max-performance".into(), "display_off"))
    );
    assert_eq!(
        split_plan_timeout_key("max.sleep_after"),
        Some(("max-performance".into(), "sleep_after"))
    );
    assert_eq!(split_plan_timeout_key("unknown.display_off"), None);
    assert_eq!(split_plan_timeout_key("balanced.button"), None);
}

#[test]
fn test_guard_refused_for_ending() {
    assert!(guard::refused_for_ending(
        "Transaction for xfce4-power-manager.service/start is destructive (shutdown.target has 'start' job queued)"
    ));
    assert!(guard::refused_for_ending(
        "Transaction is destructive (exit.target has 'start' job queued)"
    ));
    assert!(guard::refused_for_ending(
        "Transaction is destructive (app.slice has 'stop' job queued)"
    ));
    assert!(!guard::refused_for_ending("Unit not found"));
    assert!(!guard::refused_for_ending("Transaction is destructive (foo.service)"));
}

#[test]
fn test_safe_system_bus_refuses_real_bus_in_hidden_test() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev_h = env::var_os("THANKSOS_COMMON_HIDDEN");
    let prev_b = env::var_os("DBUS_SYSTEM_BUS_ADDRESS");
    env::set_var("THANKSOS_COMMON_HIDDEN", "1");
    env::remove_var("DBUS_SYSTEM_BUS_ADDRESS");

    let res = power::safe_system_bus();
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("refusing the real logind"));

    match prev_h {
        Some(v) => env::set_var("THANKSOS_COMMON_HIDDEN", v),
        None => env::remove_var("THANKSOS_COMMON_HIDDEN"),
    }
    match prev_b {
        Some(v) => env::set_var("DBUS_SYSTEM_BUS_ADDRESS", v),
        None => env::remove_var("DBUS_SYSTEM_BUS_ADDRESS"),
    }
}

#[test]
fn test_cooling_three_tiers_in_temp_sysroot() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev_allow = env::var_os("THANKSOS_ALLOW_AUTOMATION_WRITE");
    env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", "1");
    cooling::clear_cache();

    let root = make_temp_dir("cooling");
    // Tier 1: ACPI platform_profile
    let acpi = root.join("sys/firmware/acpi");
    fs::create_dir_all(&acpi).unwrap();
    fs::write(acpi.join("platform_profile_choices"), "low-power balanced performance\n").unwrap();
    fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();

    // Tier 2: hwmon pwm1_enable
    let hw = root.join("sys/class/hwmon/hwmon0");
    fs::create_dir_all(&hw).unwrap();
    fs::write(hw.join("name"), "thinkpad\n").unwrap();
    let pwm = hw.join("pwm1_enable");
    fs::write(&pwm, "2\n").unwrap();

    // Tier 3: lg-laptop fan_mode
    let lg = root.join("sys/devices/platform/lg-laptop");
    fs::create_dir_all(&lg).unwrap();
    fs::write(lg.join("fan_mode"), "0\n").unwrap();

    let info = cooling::inspect(Some(&root), true);
    assert!(info.platform_profile.available);
    assert_eq!(info.platform_profile.current.as_deref(), Some("balanced"));
    assert!(info.fan_boost_available);
    assert!(!info.fan_boost_active);
    assert!(info.vendor_fan.available);
    assert_eq!(info.vendor_fan.mode, Some(0));

    // Sync to performance
    let sync = cooling::sync_for_plan("performance", Some(&root), true, "on", "auto");
    assert_eq!(sync["platform_profile"]["ok"], json!(true));
    assert_eq!(
        fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(),
        "performance"
    );
    assert_eq!(fs::read_to_string(&pwm).unwrap().trim(), "0");
    assert_eq!(fs::read_to_string(lg.join("fan_mode")).unwrap().trim(), "2");

    // Restore fan boost off
    let (ok, _) = cooling::set_hwmon_fan_boost(false, Some(&root));
    assert!(ok);
    assert_eq!(fs::read_to_string(&pwm).unwrap().trim(), "2");

    let _ = fs::remove_dir_all(&root);
    match prev_allow {
        Some(v) => env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", v),
        None => env::remove_var("THANKSOS_ALLOW_AUTOMATION_WRITE"),
    }
}

#[test]
fn test_parse_setting_values() {
    assert_eq!(
        power::parse_setting_value("display_off", &json!("never")).unwrap(),
        json!(0)
    );
    assert_eq!(
        power::parse_setting_value("display_off", &json!("7")).unwrap(),
        json!(7)
    );
    assert_eq!(
        power::parse_setting_value("fan_boost", &json!(true)).unwrap(),
        json!("on")
    );
    assert_eq!(
        power::parse_setting_value("fan_boost", &json!("auto")).unwrap(),
        json!("auto")
    );
    assert_eq!(
        power::parse_setting_value("wakeup_password", &json!("off")).unwrap(),
        json!(false)
    );
    assert_eq!(
        power::parse_setting_value("lock_on_idle", &json!(false)).unwrap(),
        json!(false)
    );
    assert_eq!(
        power::parse_setting_value("hdd_spindown", &json!("never")).unwrap(),
        json!(0)
    );
    assert_eq!(
        power::parse_setting_value("theme", &json!("light")).unwrap(),
        json!("light")
    );
    assert!(power::parse_setting_value("theme", &json!("neon")).is_err());
    assert!(power::parse_setting_value("lid", &json!("ask")).is_err());
}

#[test]
fn test_parse_ui_args() {
    let o = parse_ui_args(&[
        "--page".into(),
        "edit".into(),
        "--standalone".into(),
        "--theme".into(),
        "light".into(),
        "--show-extra".into(),
    ])
    .unwrap();
    assert_eq!(o.page, Page::Edit);
    assert!(o.standalone);
    assert_eq!(o.theme_override, Some(true));
    assert!(o.show_extra);

    let o2 = parse_ui_args(&["control".into(), "powercfg.cpl".into()]).unwrap();
    assert_eq!(o2.page, Page::Plans);
    assert!(parse_ui_args(&["control".into(), "other.cpl".into()]).is_err());
}

#[test]
fn test_cmd_do_ipc_and_validation() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev_allow = env::var_os("THANKSOS_ALLOW_AUTOMATION_WRITE");
    let prev_sock = env::var_os("THANKSOS_POWER_SOCKET");
    env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", "1");

    // Usage error when missing or extra arg
    assert_eq!(cmd_do(&[]), 2);
    assert_eq!(cmd_do(&["nothing".into(), "extra".into()]), 2);
    // Unknown action rejected cleanly
    assert_eq!(cmd_do(&["explode".into()]), 1);

    // Live IPC roundtrip via LineServer on a temporary socket
    let dir = make_temp_dir("do-ipc");
    let sock = dir.join("power.sock");
    env::set_var("THANKSOS_POWER_SOCKET", &sock);
    let mut srv = thanksos_common_rs::ipc::LineServer::bind(&sock)
        .unwrap()
        .expect("bind socket");
    let srv_thread = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut got = None;
        while std::time::Instant::now() < deadline && got.is_none() {
            srv.poll_once(|line, _pid| {
                got = Some(line.to_string());
                if line == "DO nothing" {
                    Some("OK nothing".into())
                } else {
                    Some("ERR unexpected".into())
                }
            });
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        got
    });

    let rc = cmd_do(&["nothing".into()]);
    assert_eq!(rc, 0);
    let received = srv_thread.join().unwrap();
    assert_eq!(received.as_deref(), Some("DO nothing"));

    let _ = fs::remove_dir_all(&dir);
    match prev_allow {
        Some(v) => env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", v),
        None => env::remove_var("THANKSOS_ALLOW_AUTOMATION_WRITE"),
    }
    match prev_sock {
        Some(v) => env::set_var("THANKSOS_POWER_SOCKET", v),
        None => env::remove_var("THANKSOS_POWER_SOCKET"),
    }
}

#[test]
fn test_hostile_config_values_never_panic_and_fall_back() {
    // Wrong types, negatives, huge numbers, oversized strings and nested junk in config.json.
    let big = "x".repeat(1 << 20);
    let raw: serde_json::Map<String, Value> = serde_json::from_value(json!({
        "plan": 42,
        "plan_timeouts": {"balanced": [1, 2], "power-saver": "junk", "performance": {"display_off": -7}},
        "display_off": big,
        "sleep_after": 1e300,
        "hdd_spindown": {"nested": true},
        "lock_on_idle": "maybe",
        "theme": null,
    }))
    .unwrap();
    assert_eq!(power::saved_plan(Some(&raw)), None);
    for plan in ["balanced", "power-saver", "performance", "max-performance", "../../etc", ""] {
        let t = power::timeouts_for_plan(Some(plan), Some(&raw));
        assert_eq!(t.len(), 4, "{plan}");
        let s = power::settings(Some(plan), Some(&raw));
        assert!(!s.is_empty(), "{plan}");
    }
    assert_eq!(power::all_plan_timeouts(Some(&raw)).len(), 4);
    for bad in [json!(null), json!([]), json!({}), json!(-1), json!("abc"), json!(1e300), json!("9".repeat(400))] {
        let _ = power::parse_setting_value("display_off", &bad);
        let _ = power::parse_setting_value("hdd_spindown", &bad);
        let _ = power::parse_setting_value("no_such_key", &bad);
    }
}

#[test]
fn test_corrupt_or_missing_config_file_reads_as_defaults() {
    let _g = ENV_LOCK.lock().unwrap();
    let root = make_temp_dir("corrupt-cfg");
    let prev = env::var_os("XDG_CONFIG_HOME");
    env::set_var("XDG_CONFIG_HOME", &root);
    let cfg = power::config_file();
    assert!(cfg.starts_with(&root), "config must follow XDG_CONFIG_HOME");
    let _ = fs::create_dir_all(cfg.parent().unwrap());
    let cases: [&[u8]; 6] = [b"", b"{", b"{\"plan\": \"balanced\"", b"[1,2,3]", b"\xff\xfe\x00garbage", b"null"];
    for bytes in cases {
        fs::write(&cfg, bytes).unwrap();
        assert_eq!(power::saved_plan(None), None, "{bytes:?}");
        assert_eq!(power::timeouts_for_plan(Some("balanced"), None).len(), 4);
        assert!(!power::settings(Some("power-saver"), None).is_empty());
    }
    // A directory where the file should be, and a missing file.
    fs::remove_file(&cfg).unwrap();
    assert_eq!(power::saved_plan(None), None);
    fs::create_dir_all(&cfg).unwrap();
    assert_eq!(power::saved_plan(None), None);
    match prev {
        Some(v) => env::set_var("XDG_CONFIG_HOME", v),
        None => env::remove_var("XDG_CONFIG_HOME"),
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_beta4_legacy_timeout_migration_preserves_balanced_and_power_saver() {
    let _g = ENV_LOCK.lock().unwrap();
    let root = make_temp_dir("migrate-b4");
    let prev_cfg = env::var_os("XDG_CONFIG_HOME");
    env::set_var("XDG_CONFIG_HOME", &root);

    // Beta 4 config while active plan was performance with display_off=0, sleep_after=0
    let cfg = power::config_file();
    fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    fs::write(
        &cfg,
        r#"{"plan":"performance","display_off":0,"sleep_after":0,"display_off_battery":0,"sleep_after_battery":0}"#,
    )
    .unwrap();

    // Even before on-disk migration, reading balanced / power-saver must not return 0!
    let raw = thanksos_common_rs::config::read(&cfg);
    let bal = power::timeouts_for_plan(Some("balanced"), Some(&raw));
    assert_eq!(bal["display_off"], json!(10));
    assert_eq!(bal["sleep_after"], json!(30));
    let ps = power::timeouts_for_plan(Some("power-saver"), Some(&raw));
    assert_eq!(ps["display_off"], json!(5));
    assert_eq!(ps["sleep_after"], json!(15));
    let perf = power::timeouts_for_plan(Some("performance"), Some(&raw));
    assert_eq!(perf["display_off"], json!(0));
    assert_eq!(perf["sleep_after"], json!(0));

    // On-disk migration moves legacy top-level timeouts into plan_timeouts["performance"] and strips top-level keys
    power::migrate_legacy_timeouts().unwrap();
    let migrated = thanksos_common_rs::config::read(&cfg);
    assert!(migrated.get("display_off").is_none());
    assert!(migrated.get("sleep_after").is_none());
    assert_eq!(migrated["plan_timeouts"]["performance"]["display_off"], json!(0));
    assert_eq!(migrated["plan_timeouts"]["performance"]["sleep_after"], json!(0));
    assert_eq!(power::timeouts_for_plan(Some("balanced"), Some(&migrated))["display_off"], json!(10));
    assert_eq!(power::timeouts_for_plan(Some("power-saver"), Some(&migrated))["sleep_after"], json!(15));

    let _ = fs::remove_dir_all(&root);
    match prev_cfg {
        Some(v) => env::set_var("XDG_CONFIG_HOME", v),
        None => env::remove_var("XDG_CONFIG_HOME"),
    }
}

#[test]
fn test_auto_plan_switch_preserves_lock_on_idle() {
    let _g = ENV_LOCK.lock().unwrap();
    let root = make_temp_dir("auto-lock-idle");
    let prev_cfg = env::var_os("XDG_CONFIG_HOME");
    let prev_ppctl = env::var_os("THANKSOS_POWER_PPCTL");
    env::set_var("XDG_CONFIG_HOME", &root);
    env::set_var("THANKSOS_POWER_PPCTL", "/nonexistent-ppctl-for-test");

    let cfg = power::config_file();
    fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    fs::write(&cfg, r#"{"plan":"balanced","lock_on_idle":false,"hdd_spindown":0}"#).unwrap();

    // Automatic switch (apply_plan_defaults = false) must preserve user's lock_on_idle=false
    let (ok, _) = power::set_plan_ex("power-saver", None, false);
    assert!(ok);
    let st = power::settings(None, None);
    assert_eq!(power::saved_plan(None).as_deref(), Some("power-saver"));
    assert_eq!(st["lock_on_idle"], json!(false));

    // Manual switch (apply_plan_defaults = true) applies plan default (power-saver -> true)
    let (ok2, _) = power::set_plan_ex("power-saver", None, true);
    assert!(ok2);
    assert_eq!(power::settings(None, None)["lock_on_idle"], json!(true));

    let _ = fs::remove_dir_all(&root);
    match prev_cfg {
        Some(v) => env::set_var("XDG_CONFIG_HOME", v),
        None => env::remove_var("XDG_CONFIG_HOME"),
    }
    match prev_ppctl {
        Some(v) => env::set_var("THANKSOS_POWER_PPCTL", v),
        None => env::remove_var("THANKSOS_POWER_PPCTL"),
    }
}

#[test]
fn test_lid_switch_is_in_the_key_lock_only_for_a_pc_with_a_lid() {
    assert_eq!(power::keys_what(false), power::KEYS_WHAT_BASE);
    assert_eq!(power::keys_what(true), power::KEYS_WHAT);
    assert!(power::KEYS_WHAT.contains("handle-lid-switch"));
    assert!(!power::KEYS_WHAT_BASE.contains("handle-lid-switch"));
}

#[test]
fn test_vendor_fan_helper_profile_mapping() {
    assert_eq!(cooling::lg_fan_profile_name(0), Some("normal"));
    assert_eq!(cooling::lg_fan_profile_name(1), Some("silent"));
    assert_eq!(cooling::lg_fan_profile_name(2), Some("performance"));
    assert_eq!(cooling::lg_fan_profile_name(3), Some("no-noise"));
    assert_eq!(cooling::lg_fan_profile_name(4), None);
}
