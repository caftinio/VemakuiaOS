// Tests moved from src/applets/lockscreend.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_wakeup_password_fail_closed() {
        let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-lock-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Missing file -> fail closed (true)
        assert!(wakeup_password_from_path(&dir.join("missing.json")));

        // Corrupt JSON -> fail closed (true)
        let bad = dir.join("bad.json");
        fs::write(&bad, "{not json").unwrap();
        assert!(wakeup_password_from_path(&bad));

        // Missing key -> fail closed (true)
        let empty = dir.join("empty.json");
        fs::write(&empty, "{}").unwrap();
        assert!(wakeup_password_from_path(&empty));

        // Invalid type -> fail closed (true)
        let wrong = dir.join("wrong.json");
        fs::write(&wrong, r#"{"wakeup_password": [1,2]}"#).unwrap();
        assert!(wakeup_password_from_path(&wrong));

        // Explicit false -> false
        let off = dir.join("off.json");
        fs::write(&off, r#"{"wakeup_password": false}"#).unwrap();
        assert!(!wakeup_password_from_path(&off));

        // Explicit true -> true
        let on = dir.join("on.json");
        fs::write(&on, r#"{"wakeup_password": true}"#).unwrap();
        assert!(wakeup_password_from_path(&on));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_session_signal_filtering_fail_closed() {
        assert!(!is_our_session_signal(None, "/org/freedesktop/login1/session/_1"));
        assert!(!is_our_session_signal(Some(""), "/org/freedesktop/login1/session/_1"));
        assert!(!is_our_session_signal(
            Some("/org/freedesktop/login1/session/_1"),
            "/org/freedesktop/login1/session/_2"
        ));
        assert!(is_our_session_signal(
            Some("/org/freedesktop/login1/session/_1"),
            "/org/freedesktop/login1/session/_1"
        ));
    }

    #[test]
    fn test_lock_marker_verification() {
        let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-lock-mk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert!(!lock_marker_is_up_in(&dir, None));
        let me = std::process::id();
        fs::write(dir.join(format!("locked-{me}")), "1").unwrap();
        assert!(lock_marker_is_up_in(&dir, Some(me)));
        assert!(lock_marker_is_up_in(&dir, None));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_effective_idle_minutes_respects_explicit_and_power_never() {
        let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-lockd-idle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let table = key_table();
        let lock_cfg = dir.join("lockscreen.json");
        let power_cfg = dir.join("power.json");

        // 1. Explicit lockscreen/config.json "idle_minutes": 15 ALWAYS wins over Power = Never
        fs::write(&lock_cfg, r#"{"idle_minutes": 15}"#).unwrap();
        fs::write(
            &power_cfg,
            r#"{"display_off": 0, "sleep_after": 0, "presentation_mode": true}"#,
        )
        .unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("performance"), false, false),
            15
        );

        // Explicit "idle_minutes": 0 ALWAYS wins even when Power has active timeouts
        fs::write(&lock_cfg, r#"{"idle_minutes": 0}"#).unwrap();
        fs::write(&power_cfg, r#"{"display_off": 10, "sleep_after": 30}"#).unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), false, false),
            0
        );

        // 2. No explicit idle_minutes + power/config.json with display=0 & sleep=0 (Never) -> 0
        fs::write(&lock_cfg, r#"{"clock_24h": true}"#).unwrap();
        fs::write(&power_cfg, r#"{"display_off": 0, "sleep_after": 0}"#).unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), false, false),
            0
        );

        // Per-plan timeouts under plan_timeouts.performance override stale top-level timeouts
        fs::write(
            &power_cfg,
            r#"{"display_off": 10, "sleep_after": 30, "plan_timeouts": {"performance": {"display_off": 0, "sleep_after": 0}}}"#,
        )
        .unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("performance"), false, false),
            0
        );

        // High Performance with empty power config defaults to (0, 0) on AC -> 0,
        // and (30, 60) on battery -> default 10
        fs::write(&power_cfg, r#"{}"#).unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("performance"), false, false),
            0
        );
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("performance"), true, false),
            10
        );

        // Battery-specific Never suppresses idle lock on battery
        fs::write(
            &power_cfg,
            r#"{"display_off_battery": 0, "sleep_after_battery": 0}"#,
        )
        .unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), true, false),
            0
        );

        // presentation_mode=true suppresses idle lock
        fs::write(
            &power_cfg,
            r#"{"display_off": 10, "sleep_after": 30, "presentation_mode": true}"#,
        )
        .unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), false, false),
            0
        );

        // 3. No explicit idle_minutes + power/config.json with display=10 / sleep=30 -> default 10
        fs::write(&power_cfg, r#"{"display_off": 10, "sleep_after": 30}"#).unwrap();
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), false, false),
            10
        );

        // Live session -> 0
        assert_eq!(
            effective_idle_minutes_with(&table, &lock_cfg, &power_cfg, Some("balanced"), false, true),
            0
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_battery_detection_and_xset_idle_parser() {
        let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-lockd-psu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert!(!is_on_battery_in(&dir));

        fs::create_dir_all(dir.join("AC")).unwrap();
        fs::write(dir.join("AC/type"), "Mains\n").unwrap();
        fs::write(dir.join("AC/online"), "1\n").unwrap();
        fs::create_dir_all(dir.join("BAT0")).unwrap();
        fs::write(dir.join("BAT0/type"), "Battery\n").unwrap();
        fs::write(dir.join("BAT0/status"), "Charging\n").unwrap();
        assert!(!is_on_battery_in(&dir));

        fs::write(dir.join("AC/online"), "0\n").unwrap();
        fs::write(dir.join("BAT0/status"), "Discharging\n").unwrap();
        assert!(is_on_battery_in(&dir));

        let _ = fs::remove_dir_all(&dir);

        let xset_never = "\
Screen Saver:
  timeout:  0    cycle:  600
DPMS (Display Power Management Signaling):
  DPMS is Disabled
";
        assert!(parse_xset_q_suppresses_idle(xset_never));

        let xset_active = "\
Screen Saver:
  timeout:  0    cycle:  600
DPMS (Display Power Management Signaling):
  Standby: 0    Suspend: 0    Off: 600
  DPMS is Enabled
";
        assert!(!parse_xset_q_suppresses_idle(xset_active));
    }

    #[test]
    fn test_idle_poll_timeout_sleeps_until_limit() {
        const MIN: u64 = 60_000;
        // Pinned 10 min, 3 min idle: sleep exactly the remaining 7 min (+ slack), not 15 s
        let t = idle_poll_timeout_ms(10, MIN, Some(3 * MIN), true, false, 15_000);
        assert_eq!(t, (7 * MIN + 50) as libc::c_int);
        // Limit already reached (locked / suppressed): slow fallback, never a busy loop
        assert_eq!(idle_poll_timeout_ms(10, MIN, Some(11 * MIN), true, false, 15_000), 15_000);
        assert_eq!(idle_poll_timeout_ms(10, MIN, Some(10 * MIN), true, false, 0), 1);
        // Not pinned: capped at the 60 s power-plan re-check
        assert_eq!(idle_poll_timeout_ms(10, MIN, Some(0), false, false, 15_000), 60_000);
        assert_eq!(idle_poll_timeout_ms(0, MIN, Some(0), false, false, 15_000), 60_000);
        // Idle lock off and pinned: block forever (0.00 % idle CPU)
        assert_eq!(idle_poll_timeout_ms(0, MIN, Some(0), true, false, 15_000), -1);
        // No X11 idle probe at all: block forever unless the sleep inhibitor needs a retry
        assert_eq!(idle_poll_timeout_ms(10, MIN, None, true, false, 15_000), -1);
        assert_eq!(idle_poll_timeout_ms(10, MIN, None, true, true, 15_000), 15_000);
        assert_eq!(idle_poll_timeout_ms(10, MIN, Some(0), true, true, 15_000), 15_000);
        // Huge / hostile values saturate instead of overflowing
        let big = idle_poll_timeout_ms(i64::MAX, u64::MAX, Some(0), true, false, 15_000);
        assert_eq!(big, libc::c_int::MAX);
        assert_eq!(idle_poll_timeout_ms(-5, MIN, Some(0), true, false, 15_000), -1);
    }

    #[test]
    fn test_idle_poll_timeout_never_sub_second_when_idle() {
        const MIN: u64 = 60_000;
        // Never auto-lock (pinned 0): block forever for every observed idle time.
        for idle_now in [0, 499, 30 * MIN, u64::MAX] {
            assert_eq!(idle_poll_timeout_ms(0, MIN, Some(idle_now), true, false, 15_000), -1);
        }
        // Lock in 10 min, user active a moment ago: one wakeup at the deadline, not every 500 ms.
        let t = idle_poll_timeout_ms(10, MIN, Some(500), true, false, 15_000);
        assert_eq!(t as u64, 10 * MIN - 500 + 50);
        // Every reachable state sleeps at least ~1 s unless the deadline is truly that close.
        for (mins, idle_now, pinned, retry) in [
            (10, 0, true, false),
            (10, 0, false, false),
            (0, 0, false, false),
            (10, 10 * MIN, true, false),
            (10, 0, true, true),
        ] {
            let t = idle_poll_timeout_ms(mins, MIN, Some(idle_now), pinned, retry, 15_000);
            assert!(t == -1 || t >= 1_000, "{mins} {idle_now} {pinned} {retry} -> {t}");
        }
    }

    #[test]
    fn test_power_timeout_parsing_malformed() {
        assert_eq!(parse_power_timeout(&json!(-3)), Some(0));
        assert_eq!(parse_power_timeout(&json!(99_999)), Some(1440));
        assert_eq!(parse_power_timeout(&json!(" Never ")), Some(0));
        assert_eq!(parse_power_timeout(&json!("12")), Some(12));
        assert_eq!(parse_power_timeout(&json!("12.5")), None);
        assert_eq!(parse_power_timeout(&json!(1.5)), None);
        assert_eq!(parse_power_timeout(&json!(null)), None);
        assert_eq!(parse_power_timeout(&json!([1])), None);
        // Wrong-typed power config never suppresses the idle lock by accident
        let mut p = Map::new();
        p.insert("plan_timeouts".into(), json!("garbage"));
        p.insert("display_off".into(), json!({"x": 1}));
        assert!(!power_suppresses_idle_lock(&p, Some("balanced"), false));
        assert!(!parse_xset_q_suppresses_idle(""));
        assert!(!parse_xset_q_suppresses_idle("\u{0}\u{1}garbage\n  timeout:\n"));
    }

    #[test]
    fn test_trusted_logind_signal_and_max_performance_plan_and_screensaver_table() {
        // Fake / missing / mismatched logind sender MUST be rejected (HIGH F1 guard).
        let sp = "/org/freedesktop/login1/session/_1";
        assert!(!is_trusted_logind_signal(None, Some(":1.5"), Some(sp), Some(sp)));
        assert!(!is_trusted_logind_signal(Some(""), Some(":1.5"), Some(sp), Some(sp)));
        assert!(!is_trusted_logind_signal(Some(":1.5"), Some(":1.99"), Some(sp), Some(sp)));
        assert!(!is_trusted_logind_signal(Some(":1.5"), None, Some(sp), Some(sp)));
        assert!(!is_trusted_logind_signal(
            Some(":1.5"),
            Some(":1.5"),
            Some(sp),
            Some("/org/freedesktop/login1/session/_2")
        ));
        assert!(!is_trusted_logind_signal(Some(":1.5"), Some(":1.5"), Some(""), Some(sp)));
        assert!(is_trusted_logind_signal(Some(":1.5"), Some(":1.5"), Some(sp), Some(sp)));
        // Manager.PrepareForSleep has expected_session = None, still requires matching owner
        assert!(!is_trusted_logind_signal(Some(":1.5"), Some(":1.99"), None, None));
        assert!(is_trusted_logind_signal(Some(":1.5"), Some(":1.5"), None, None));

        // max-performance normalizes distinctly and shares AC (0, 0) Never defaults
        assert_eq!(normalize_power_plan("max-performance"), Some("max-performance"));
        assert_eq!(normalize_power_plan("  Max  "), Some("max-performance"));
        assert_eq!(plan_timeout_defaults("max-performance"), (0, 0, 30, 60));
        let p = Map::new();
        assert!(power_suppresses_idle_lock(&p, Some("max-performance"), false));
        assert!(!power_suppresses_idle_lock(&p, Some("max-performance"), true));

        // ScreenSaver inhibit table enforces caller identity when removing cookies
        let mut tbl = ScreenSaverInhibitTable::default();
        let c1 = tbl.add(Some(":1.10".into()), "chromium".into(), "video".into());
        assert_ne!(c1, 0);
        assert!(!tbl.remove(c1, Some(":1.99")), "foreign caller must not clear another app's inhibit");
        assert_eq!(tbl.entries.len(), 1);
        assert!(tbl.remove(c1, Some(":1.10")));
        assert!(tbl.entries.is_empty());
    }
