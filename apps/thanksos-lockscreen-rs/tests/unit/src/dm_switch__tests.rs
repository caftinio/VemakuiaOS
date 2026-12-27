// Tests moved from src/dm_switch.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn decide_fails_closed() {
    assert!(decide(true, Some(true)));
    assert!(!decide(true, Some(false)));
    assert!(!decide(true, None));
    assert!(!decide(false, Some(true)));
}

#[test]
fn missing_tool_and_failing_tool_are_bounded_failures() {
    let missing = run_switch_to_greeter("/nonexistent/thanksos-test/dm-tool", SWITCH_TIMEOUT);
    assert!(matches!(missing, SwitchResult::Failed(_)));

    let failing = run_switch_to_greeter("/bin/false", SWITCH_TIMEOUT);
    assert!(matches!(failing, SwitchResult::Failed(_)));
    assert_eq!(run_switch_to_greeter("/bin/true", SWITCH_TIMEOUT), SwitchResult::Switched);
}

#[test]
fn hung_tool_is_killed_at_the_limit() {
    let dir = env::temp_dir().join(format!("thanksos-lock-dmtool-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tool = dir.join("dm-tool");
    std::fs::write(&tool, "#!/bin/sh\nexec sleep 30\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let t0 = Instant::now();
    let res = run_switch_to_greeter(tool.to_str().unwrap(), Duration::from_millis(300));
    assert!(matches!(res, SwitchResult::Failed(_)));
    assert!(t0.elapsed() < Duration::from_secs(3), "hung dm-tool must be killed promptly");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lock screen must map in 0 ms: the probe returns at once even when the bus takes
/// its full timeout, and the answer arrives later through the callback.
#[test]
fn probe_never_delays_the_caller() {
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    assert!(spawn_probe_with(
        || {
            thread::sleep(Duration::from_millis(800));
            true
        },
        move |v| {
            let _ = tx.send(v);
        },
    ));
    assert!(t0.elapsed() < Duration::from_millis(50), "probe blocked the caller: {:?}", t0.elapsed());
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true));
    assert!(t0.elapsed() >= Duration::from_millis(800));
    // The real probe also returns at once.
    let (tx2, rx2) = mpsc::channel();
    let t1 = Instant::now();
    assert!(spawn_probe("/nonexistent/thanksos-test/dm-tool".into(), move |v| {
        let _ = tx2.send(v);
    }));
    assert!(t1.elapsed() < Duration::from_millis(50));
    assert_eq!(rx2.recv_timeout(Duration::from_secs(5)), Ok(false));
}

#[test]
fn tool_resolution_is_shared_and_strict() {
    assert_eq!(resolve_tool("/bin/true"), Some(PathBuf::from("/bin/true")));
    assert_eq!(resolve_tool("/nonexistent/dm-tool"), None);
    assert_eq!(resolve_tool("relative/dm-tool"), None);
    assert_eq!(resolve_tool(""), None);
    // A bare name resolves through PATH to the same executable the switch would run.
    let sh = resolve_tool("sh").expect("sh on PATH");
    assert!(sh.is_absolute());
    // A non-executable file is not "present".
    let dir = env::temp_dir().join(format!("thanksos-lock-resolve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("dm-tool");
    std::fs::write(&f, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(resolve_tool(f.to_str().unwrap()), None);
    assert!(matches!(run_switch_to_greeter(f.to_str().unwrap(), SWITCH_TIMEOUT), SwitchResult::Failed(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unowned_bus_name_is_not_available() {
    // A name nobody can own: the probe answers false (or nothing without a bus), never true.
    let ans = name_has_owner_bounded("org.thanksos.Test.NobodyOwnsThis", PROBE_TIMEOUT);
    assert_ne!(ans, Some(true));
}
