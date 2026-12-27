// Tests moved from src/daemon.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn term_signal_wakes_the_poll_loop_and_drop_disarms_it() {
    let term = TermSignals::install().expect("self-pipe");
    assert!(!TermSignals::requested());
    // SAFETY: The handler installed above only sets a flag and writes one byte.
    unsafe {
        libc::raise(libc::SIGTERM);
    }
    assert!(TermSignals::requested());
    let mut pfd = libc::pollfd {
        fd: term.read_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: Valid single pollfd, zero timeout.
    let rc = unsafe { libc::poll(&mut pfd, 1, 0) };
    assert_eq!(rc, 1, "the signal must wake poll(2)");
    term.drain();
    drop(term);
    assert_eq!(SIG_WRITE_FD.load(Ordering::SeqCst), -1, "a late signal must not hit a reused fd");
    TERM_FLAG.store(false, Ordering::SeqCst);
    // SAFETY: Restore the default disposition for the rest of the test binary.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::signal(libc::SIGINT, libc::SIG_DFL);
        libc::signal(libc::SIGHUP, libc::SIG_DFL);
    }
}

#[test]
fn peer_automation_gate_and_mutating_commands() {
    assert!(is_mutating_ipc_cmd("DO sleep"));
    assert!(is_mutating_ipc_cmd("SET display_off 5"));
    assert!(is_mutating_ipc_cmd("SETMANY {}"));
    assert!(is_mutating_ipc_cmd("SET_PLAN_TIMEOUTS {}"));
    assert!(is_mutating_ipc_cmd("QUIT"));
    assert!(!is_mutating_ipc_cmd("STATUS"));
    assert!(!is_mutating_ipc_cmd("GET display_off"));
    assert!(!is_mutating_ipc_cmd("PING"));

    assert!(!environ_is_automation_with(b"HOME=/tmp\0DISPLAY=:0\0", false));
    assert!(environ_is_automation_with(b"THANKSOS_AGENT_READONLY=1\0", false));
    assert!(environ_is_automation_with(b"THANKSOS_AUTOMATION=1\0", false));
    assert!(!environ_is_automation_with(b"THANKSOS_AUTOMATION=0\0", false));
    assert!(!environ_is_automation_with(b"THANKSOS_AGENT_READONLY=\0", false));
    // Production (allow_override=false) must NEVER allow THANKSOS_ALLOW_AUTOMATION_WRITE=1 to bypass
    assert!(environ_is_automation_with(
        b"THANKSOS_AGENT_READONLY=1\0THANKSOS_ALLOW_AUTOMATION_WRITE=1\0",
        false
    ));
    // Tests (allow_override=true) can opt in
    assert!(!environ_is_automation_with(
        b"THANKSOS_AGENT_READONLY=1\0THANKSOS_ALLOW_AUTOMATION_WRITE=1\0",
        true
    ));
    assert!(peer_is_automation(0));
    assert!(peer_is_automation(999_999_999));
}

#[test]
fn logind_signal_trust_filter_rejects_spoofed_senders() {
    assert!(is_trusted_logind_signal(Some(":1.5"), Some(":1.5")));
    assert!(!is_trusted_logind_signal(Some(":1.5"), Some(":1.99")));
    assert!(!is_trusted_logind_signal(Some(":1.5"), None));
    assert!(!is_trusted_logind_signal(None, Some(":1.5")));
    assert!(!is_trusted_logind_signal(Some(""), Some("")));
}

#[test]
fn critical_battery_fallback_prefers_hibernate_then_sleep_then_shutdown() {
    assert_eq!(
        critical_battery_fallback_order(true, true),
        vec!["hibernate", "sleep", "shutdown"]
    );
    assert_eq!(
        critical_battery_fallback_order(false, true),
        vec!["sleep", "shutdown"]
    );
    assert_eq!(
        critical_battery_fallback_order(true, false),
        vec!["hibernate", "shutdown"]
    );
    assert_eq!(critical_battery_fallback_order(false, false), vec!["shutdown"]);
}

#[test]
fn closed_lid_retry_is_bounded_and_cancels_on_open() {
    let mut h = Handler::new(Arc::new(SleepCoordinator::new()));
    let t0 = Instant::now();
    assert_eq!(h.next_poll_timeout_ms(t0), -1, "idle without timers or lid retry");
    for i in 1..=LID_RETRY_MAX {
        assert!(h.schedule_lid_retry("sleep", t0), "retry {i}");
        assert_eq!(h.lid_retry_count, i);
        let ms = h.next_poll_timeout_ms(t0);
        assert!(ms > 0 && ms <= LID_RETRY_INTERVAL.as_millis() as i32, "ms={ms}");
    }
    assert!(!h.schedule_lid_retry("sleep", t0), "retries must be bounded");
    assert_eq!(h.next_poll_timeout_ms(t0), -1);

    // Opening the lid cancels any pending retry cleanly.
    assert!(!h.schedule_lid_retry("sleep", t0));
    h.clear_lid_retry();
    assert!(h.schedule_lid_retry("sleep", t0));
    h.handle_lid(false);
    assert!(h.lid_retry_action.is_none());
    assert!(h.lid_retry_at.is_none());
    assert_eq!(h.lid_retry_count, 0);
    assert_eq!(h.next_poll_timeout_ms(t0), -1);
}

#[test]
fn every_verb_but_the_read_only_ones_is_gated() {
    assert!(is_mutating_ipc_cmd("PLAN_CHANGED"));
    assert!(is_mutating_ipc_cmd("PRESS power"));
    assert!(is_mutating_ipc_cmd("SOMETHING_NEW"));
    assert!(is_mutating_ipc_cmd(""));
    assert!(!is_mutating_ipc_cmd("STATUS"));
    assert!(!is_mutating_ipc_cmd("GET plan"));
}

fn up(reachable: bool, lid: bool, closed: bool, on_battery: bool) -> UpowerState {
    UpowerState {
        reachable,
        lid_present: lid,
        lid_closed: closed,
        on_battery,
        ..UpowerState::default()
    }
}

#[test]
fn a_failed_upower_read_keeps_every_known_fact() {
    let prev = up(true, true, true, true);
    let merged = merge_upower(&prev, UpowerState::default());
    assert!(!merged.reachable);
    assert!(merged.lid_present && merged.lid_closed && merged.on_battery);
    let fresh = up(true, true, false, false);
    assert_eq!(merge_upower(&prev, fresh.clone()), fresh);
}

#[test]
fn lid_capability_is_sticky_across_failed_reads() {
    assert!(next_lid_capable(true, &UpowerState::default()));
    assert!(!next_lid_capable(false, &UpowerState::default()));
    assert!(!next_lid_capable(true, &up(true, false, false, false)));
    assert!(next_lid_capable(false, &up(true, true, false, false)));
}

#[test]
fn transient_upower_failure_never_narrows_the_lid_lock() {
    let mut h = Handler::new(Arc::new(SleepCoordinator::new()));
    h.active_plan = "balanced".into();
    h.up = up(true, true, false, false);
    h.lid_capable = true;
    h.keys_include_lid = true;
    h.apply_upower(UpowerState::default(), false);
    assert!(h.lid_capable, "lid capability survives a failed read");
    assert!(h.keys_include_lid, "the lock still covers the lid");
    assert!(h.up.lid_present);
    assert!(h.lid_events.is_empty(), "no fake lid transition");
}

#[test]
fn acpi_lid_hint_reads_the_proc_tree() {
    let dir = env::temp_dir().join(format!("thanksos-power-lid-hint-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert!(!acpi_lid_hint(&dir));
    fs::create_dir_all(dir.join("acpi/button/lid/LID0")).unwrap();
    assert!(!acpi_lid_hint(&dir));
    fs::write(dir.join("acpi/button/lid/LID0/state"), "state:      open\n").unwrap();
    assert!(acpi_lid_hint(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reconnect_backoff_doubles_up_to_the_cap_and_resets() {
    let t0 = Instant::now();
    let mut b = Backoff::new(Duration::from_millis(500), Duration::from_secs(2));
    assert!(!b.due(t0));
    assert_eq!(b.remaining_ms(t0), None);
    b.failed(t0);
    assert_eq!(b.remaining_ms(t0), Some(500));
    b.failed(t0);
    assert_eq!(b.remaining_ms(t0), Some(1000));
    b.failed(t0);
    b.failed(t0);
    assert_eq!(b.remaining_ms(t0), Some(2000), "capped");
    b.arm_now(t0);
    assert!(b.due(t0));
    b.succeeded();
    assert!(!b.due(t0 + Duration::from_secs(60)));
    b.failed(t0);
    assert_eq!(b.remaining_ms(t0), Some(500), "delay reset after success");
}

#[test]
fn idle_timers_add_no_periodic_wakeup() {
    let mut h = Handler::new(Arc::new(SleepCoordinator::new()));
    h.dpms_active = true;
    h.limit_sleep = 600.0;
    assert!(h.has_active_idle_timers());
    assert_eq!(h.next_poll_timeout_ms(Instant::now()), -1);
    let now = Instant::now();
    h.gamepad_quiet_until = Some(now + GAMEPAD_QUIET);
    let ms = h.next_poll_timeout_ms(now);
    assert!(ms > 0 && ms <= GAMEPAD_QUIET.as_millis() as i32);
    h.gamepad_quiet_until = None;
    h.x_retry.failed(now);
    assert_eq!(h.next_poll_timeout_ms(now), X_RETRY_MIN.as_millis() as i32);
}

#[test]
fn pre_blank_check_runs_before_the_server_blanks() {
    assert_eq!(precheck_seconds(0.0), 0.0);
    assert_eq!(precheck_seconds(600.0), 590.0);
    assert_eq!(precheck_seconds(20.0), 10.0);
    assert_eq!(precheck_seconds(1.0), 1.0);
}

#[test]
fn forced_display_off_voids_the_cached_blanking_policy() {
    let _g = crate::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = env::temp_dir().join(format!("thanksos-power-xset-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let log = dir.join("calls");
    let fake = dir.join("xset");
    fs::write(
        &fake,
        format!("#!/bin/sh\necho \"$*\" >> '{}'\n", log.display()),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let prev_path = env::var_os("PATH");
    env::set_var("PATH", &dir);

    let mut h = Handler::new(Arc::new(SleepCoordinator::new()));
    h.dpms_active = false;
    h.apply_blanking();
    h.apply_blanking();
    assert_eq!(h.xset_applied, Some(vec![json!("off")]));
    let (ok, _) = h.force_display_off();
    assert!(ok);
    assert_eq!(h.xset_applied, None, "force off turns DPMS on: cache must not be trusted");
    h.display_back_on();
    assert_eq!(h.xset_applied, Some(vec![json!("off")]));

    match prev_path {
        Some(p) => env::set_var("PATH", p),
        None => env::remove_var("PATH"),
    }
    let calls = fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(
        lines,
        vec!["s off -dpms s noblank", "dpms force off", "s off -dpms s noblank"],
        "policy applied once, forced off, then re-applied once the display is back"
    );
    let _ = fs::remove_dir_all(&dir);
}
