// Tests moved from src/applets/powerd.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_plan_and_docked_lid_mapping() {
    assert_eq!(normalize_plan(Some("power-saver")), Some("power-saver"));
    assert_eq!(normalize_plan(Some("Balanced")), Some("balanced"));
    assert_eq!(normalize_plan(Some("PERFORMANCE")), Some("performance"));
    assert_eq!(normalize_plan(Some("turbo")), None);

    assert_eq!(map_docked_lid_rule("suspend"), "sleep");
    assert_eq!(map_docked_lid_rule("hybrid-sleep"), "sleep");
    assert_eq!(map_docked_lid_rule("hibernate"), "hibernate");
    assert_eq!(map_docked_lid_rule("poweroff"), "shutdown");
    assert_eq!(map_docked_lid_rule("ignore"), "nothing");
}

#[test]
fn test_press_debounce_and_actions() {
    let table = key_table();
    let mut st = DaemonState {
        started: Instant::now(),
        live: false,
        cfg_data: Map::new(),
        keys_fd: None,
        idle_fd: None,
        upower: UpowerState::default(),
        active_plan: "balanced".into(),
        lid_display_off: false,
        key_devices: Map::new(),
        last_press: HashMap::new(),
        presses: Vec::new(),
        lid_events: Vec::new(),
        warned: Vec::new(),
        errors: Vec::new(),
        xset_applied: None,
        last_cooling_key: None,
        cooling_sync: Value::Null,
        resumes: 0,
        last_resume: None,
    };
    st.cfg_data.insert("button".into(), json!("nothing"));
    st.handle_press("power", "test", &table, None);
    assert_eq!(st.presses.len(), 1);
    assert_eq!(st.presses[0]["action"], "nothing");
    // Immediate second press is debounced within 1s
    st.handle_press("power", "test", &table, None);
    assert_eq!(st.presses.len(), 1);
    // Different key ("sleep") is not blocked by "power"'s debounce
    st.cfg_data.insert("sleep_button".into(), json!("nothing"));
    st.handle_press("sleep", "test", &table, None);
    assert_eq!(st.presses.len(), 2);

    // Resume increments counter & updates status_map
    st.handle_resume(&table, None);
    assert_eq!(st.resumes, 1);
    assert!(st.last_resume.is_some());
    let sm = st.status_map(&table, None);
    assert_eq!(sm["resumes"], json!(1));

    // Direct DO action dispatch
    assert_eq!(st.perform_action("nothing", &table, None), (true, "nothing".into()));
    assert!(!st.perform_action("bogus", &table, None).0);
}

#[test]
fn test_cooling_sync_three_tiers() {
    let prev_allow = env::var_os("THANKSOS_ALLOW_AUTOMATION_WRITE");
    env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", "1");

    let root = env::temp_dir().join(format!(
        "thanksos-powerd-cooling-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let acpi = root.join("sys/firmware/acpi");
    let hw = root.join("sys/class/hwmon/hwmon0");
    let lg = root.join("sys/devices/platform/lg-laptop");
    fs::create_dir_all(&acpi).unwrap();
    fs::create_dir_all(&hw).unwrap();
    fs::create_dir_all(&lg).unwrap();
    fs::write(acpi.join("platform_profile_choices"), "low-power balanced performance\n").unwrap();
    fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();
    fs::write(hw.join("pwm1_enable"), "2\n").unwrap();
    fs::write(lg.join("fan_mode"), "0\n").unwrap();

    let res = sync_cooling_for_plan("max-performance", Some(&root), "auto", "auto");
    assert_eq!(res["platform_profile"]["ok"], json!(true));
    assert_eq!(
        fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(),
        "performance"
    );
    assert_eq!(fs::read_to_string(hw.join("pwm1_enable")).unwrap().trim(), "0");
    assert_eq!(fs::read_to_string(lg.join("fan_mode")).unwrap().trim(), "2");

    let _ = fs::remove_dir_all(&root);
    match prev_allow {
        Some(v) => env::set_var("THANKSOS_ALLOW_AUTOMATION_WRITE", v),
        None => env::remove_var("THANKSOS_ALLOW_AUTOMATION_WRITE"),
    }
}

#[test]
fn test_do_action_automation_gate() {
    // Harmless actions are never gated
    assert!(!do_action_refused("nothing", 0));
    assert!(!do_action_refused("display_off", 0));
    assert!(!do_action_refused("ask", 0));
    // Power actions from an unknown peer fail closed (stand-ins inside the test harness)
    for a in ["sleep", "hibernate", "shutdown"] {
        assert_eq!(do_action_refused(a, 0), !in_hidden_test());
        assert_eq!(do_action_refused(a, 999_999_999), !in_hidden_test());
    }
}

#[test]
fn test_plan_normalization_malformed() {
    assert_eq!(normalize_plan(None), None);
    assert_eq!(normalize_plan(Some("")), None);
    assert_eq!(normalize_plan(Some("  Max  ")), Some("max-performance"));
    assert_eq!(normalize_plan(Some("\u{0}")), None);
    assert_eq!(cooling_profile_for_plan("balanced", &[]), None);
    assert_eq!(
        cooling_profile_for_plan("power-saver", &["quiet".to_string()]),
        Some("quiet".to_string())
    );
    assert_eq!(plan_to_lg_fan_mode("bogus"), None);
}
