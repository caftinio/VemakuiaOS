// Tests moved from src/sysbus.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::Path;

#[test]
fn test_real_path_prefix_when_harness() {
    env::set_var("THANKSOS_HARNESS", "1");
    env::set_var("THANKSOS_SYSPROP_ROOT", "/tmp/fake-root-sp");
    assert_eq!(real_path("/etc/hostname"), Path::new("/tmp/fake-root-sp/etc/hostname"));
    env::remove_var("THANKSOS_SYSPROP_ROOT");
    env::remove_var("THANKSOS_HARNESS");
}

fn snap(job_running: bool, active: &str) -> UnitSnapshot {
    UnitSnapshot { job_running, active: active.into(), sub: "x".into(), result: String::new() }
}

#[test]
fn job_verdicts_for_start_and_stop() {
    use JobVerdict::*;
    // Start: active is done; failed or a finished job short of active is a failure.
    assert_eq!(judge_job(true, &snap(true, "activating"), false), Pending);
    assert_eq!(judge_job(true, &snap(true, "active"), false), Done);
    assert_eq!(judge_job(false, &snap(false, "inactive"), true), Done, "done wins over the clock");
    assert_eq!(judge_job(true, &snap(false, "active"), false), Done);
    assert_eq!(judge_job(true, &snap(true, "failed"), false), Failed);
    assert_eq!(judge_job(true, &snap(false, "inactive"), false), Failed);
    assert_eq!(judge_job(true, &snap(false, "activating"), false), Failed, "auto-restart loop, no job");
    assert_eq!(judge_job(true, &snap(true, "activating"), true), TimedOut);
    // Stop: inactive or failed is down.
    assert_eq!(judge_job(false, &snap(true, "deactivating"), false), Pending);
    assert_eq!(judge_job(false, &snap(true, "failed"), false), Done);
    assert_eq!(judge_job(false, &snap(false, "active"), false), Failed, "started again");
    assert_eq!(judge_job(false, &snap(true, "deactivating"), true), TimedOut);
}

#[test]
fn job_wait_polls_until_done_failed_or_out_of_time() {
    let run = |want: bool, seq: Vec<UnitSnapshot>, limit_polls: u32| {
        let mut seq = seq.into_iter();
        let mut last = None;
        let polls = std::cell::Cell::new(0u32);
        let mut paused = 0u32;
        let r = wait_for_job(
            "ssh.service",
            want,
            Duration::from_secs(20),
            || {
                polls.set(polls.get() + 1);
                let s = seq.next().or(last.clone()).unwrap();
                last = Some(s.clone());
                Ok(s)
            },
            || Duration::from_secs(if polls.get() >= limit_polls { 20 } else { 0 }),
            || paused += 1,
        );
        (r, paused)
    };
    let (r, paused) = run(true, vec![snap(true, "activating"), snap(true, "activating"), snap(false, "active")], 99);
    assert!(r.is_ok());
    assert_eq!(paused, 2);
    // The unit failed: the real state comes through.
    let mut failed = snap(false, "failed");
    failed.sub = "failed".into();
    failed.result = "exit-code".into();
    let (r, _) = run(true, vec![snap(true, "activating"), failed], 99);
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.message.as_str()), ("Failed", START_FAILED));
    assert_eq!(e.detail, ["ssh.service: failed (failed, result: exit-code)"]);
    // Never finishes: bounded.
    let (r, paused) = run(true, vec![snap(true, "activating")], 5);
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.message.as_str()), ("Timeout", START_SLOW));
    assert_eq!(paused, 4);
    let (r, _) = run(false, vec![snap(true, "deactivating")], 3);
    assert_eq!(r.unwrap_err().message, STOP_SLOW);
    // The bus fails mid-wait: that error, at once.
    let r = wait_for_job("x", true, Duration::from_secs(1), || Err(ServiceError::new("Bus", "gone")), || Duration::ZERO, || {});
    assert_eq!(r.unwrap_err().kind, "Bus");
}

#[test]
fn bounded_calls_give_up_on_a_silent_service() {
    let Some(bus) = crate::test_bus::PrivateBus::start() else {
        eprintln!("dbus-daemon not available: skipped");
        return;
    };
    // Owns a name, never answers.
    let silent = bus.connect();
    silent.request_name("io.github.thanksos.Silent1").unwrap();
    let conn = bus.connect();
    let proxy = zbus::blocking::Proxy::new(&conn, "io.github.thanksos.Silent1", "/x", "io.github.thanksos.Silent1").unwrap();
    let t0 = Instant::now();
    let r: zbus::Result<String> = bounded(proxy.inner().call("Get", &()), Duration::from_millis(200));
    let e = r.unwrap_err();
    assert!(is_timeout(&e), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(5));
    let mapped = map_zbus_err(e, None);
    assert_eq!((mapped.kind.as_str(), mapped.message.as_str()), ("NoReply", NO_ANSWER));
    // A quick answer passes through unchanged.
    let ask = async {
        let reply = conn
            .inner()
            .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &("io.github.thanksos.Silent1",))
            .await?;
        reply.body().deserialize::<bool>()
    };
    assert!(bounded(ask, Duration::from_secs(5)).unwrap());
    drop(silent);
}

#[test]
fn test_agent_automation_gate() {
    let prev_bus = env::var_os("THANKSOS_SYSPROP_BUS_ADDRESS");
    env::remove_var("THANKSOS_SYSPROP_BUS_ADDRESS");
    env::set_var("CLAUDE_CODE_TEST_MARKER", "1");
    assert!(in_automation());
    assert!(gate().is_some());
    env::remove_var("CLAUDE_CODE_TEST_MARKER");
    if let Some(v) = prev_bus {
        env::set_var("THANKSOS_SYSPROP_BUS_ADDRESS", v);
    }
}
