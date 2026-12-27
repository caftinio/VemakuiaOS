// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn activation_sync_never_blocks_and_ends_by_itself_or_at_its_deadline() {
    let now = Instant::now();
    assert!(!ActivationSync::default().pending(now), "nothing started: nothing to wait for");
    assert_eq!(ActivationSync::default().deadline(), None);

    // A quick helper: pending only until it has finished.
    let mut quick = ActivationSync::spawn(Command::new("true"), now + Duration::from_secs(30));
    let end = Instant::now() + Duration::from_secs(10);
    while quick.pending(Instant::now()) {
        assert!(Instant::now() < end, "`true` never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(quick.deadline(), None);

    // A hung helper: polling returns at once, and the deadline ends the wait.
    let mut cmd = Command::new("sleep");
    cmd.arg("30");
    let at = Instant::now() + Duration::from_millis(200);
    let mut hung = ActivationSync::spawn(cmd, at);
    let t = Instant::now();
    assert!(hung.pending(Instant::now()));
    assert!(t.elapsed() < Duration::from_millis(100), "pending() blocked");
    assert_eq!(hung.deadline(), Some(at));
    assert!(!hung.pending(at), "killed at the deadline");
    assert!(!hung.pending(at));

    // A missing helper never holds the session.
    let mut gone = ActivationSync::spawn(Command::new("/nonexistent/thanksos-helper"), at);
    assert!(!gone.pending(now));
}

#[test]
fn watch_survives_replaced_folders_without_spinning() {
    let base = env::temp_dir().join(format!("thanksos-session-watch-{}", std::process::id()));
    let (a, b) = (base.join("a"), base.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let mut w = Watch::new(vec![a.join("x.json"), b.join("y.json")]).unwrap();
    std::fs::rename(&a, base.join("old")).unwrap();
    assert!(w.changes().contains(&a.join("x.json")));
    let mut pfd = libc::pollfd { fd: w.inner.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    assert_eq!(unsafe { libc::poll(&mut pfd, 1, 50) }, 0, "events are left over");
    std::fs::write(a.join("x.json"), "{}").unwrap();
    assert_eq!(w.changes(), [a.join("x.json")]);
    std::fs::write(b.join("other.json"), "{}").unwrap();
    assert!(w.changes().is_empty());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn automation_peers_and_mutating_verbs_are_fail_closed() {
    assert!(!is_mutating_verb("PING"));
    assert!(!is_mutating_verb("STATUS"));
    assert!(!is_mutating_verb("GET"));
    for v in [
        "LOGOUT",
        "QUIT",
        "REBOOT",
        "POWEROFF",
        "RELOAD",
        "RELOAD-XSETTINGS",
        "RELOAD-HOTKEYS",
        "RELOAD-KEYBOARD",
        "SET",
        "SETMANY",
        "DO",
        "IMPORT-SHORTCUTS",
        "RESTART-SERVICE",
    ] {
        assert!(is_mutating_verb(v), "{v} must be gated as mutating");
    }

    let base = env::temp_dir().join(format!("thanksos-session-proc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let proc = |pid: u32, comm: &str, ppid: u32, env: &[u8]| {
        let d = base.join(pid.to_string());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
        std::fs::write(d.join("stat"), format!("{pid} ({comm}) S {ppid} 1 1 0")).unwrap();
        std::fs::write(d.join("environ"), env).unwrap();
    };
    // The neutral marker stands for every automation session the gate knows.
    proc(10, "agent", 5, b"THANKSOS_AGENT_READONLY=1\0");
    proc(11, "sh", 10, b"PATH=/bin\0");
    proc(12, "thanksos-sessiond", 11, b"PATH=/bin\0");
    proc(20, "thanksos-sessiond", 1, b"PATH=/bin\0");
    proc(21, "thanksos-startmenu", 20, b"PATH=/bin\0");
    proc(30, "systemd", 1, b"PATH=/bin\0");
    std::fs::write(base.join("30/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    proc(31, "app", 30, b"PATH=/bin\0");
    proc(32, "systemd", 10, b"PATH=/bin\0");
    proc(33, "app", 32, b"PATH=/bin\0");
    proc(40, "loop", 40, b"PATH=/bin\0");
    proc(50, "orphan", 999, b"");
    assert!(ipc::peer_is_automation_in(&base, 12, 20), "a grandparent is an agent");
    assert!(!ipc::peer_is_automation_in(&base, 21, 20), "started by this daemon");
    assert!(!ipc::peer_is_automation_in(&base, 31, 20), "the walk ends at the service manager");
    assert!(ipc::peer_is_automation_in(&base, 33, 20), "a spoofed systemd under an agent still fails closed");
    assert!(ipc::peer_is_automation_in(&base, 40, 20), "a loop fails closed");
    assert!(ipc::peer_is_automation_in(&base, 50, 20), "a vanished parent fails closed");
    assert!(ipc::peer_is_automation_in(&base, 0, 20), "unknown peer fails closed");
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn display_mode_restore_skips_in_tests_and_timeout_bounds_hung_cmd() {
    // Under cargo test (paths::in_test() == true), sign-in display restore never touches :0.
    let prev = std::env::var_os("THANKSOS_HARNESS");
    unsafe { std::env::set_var("THANKSOS_HARNESS", "1"); }
    let got = apply_saved_display_mode();
    unsafe {
        match prev {
            Some(v) => std::env::set_var("THANKSOS_HARNESS", v),
            None => std::env::remove_var("THANKSOS_HARNESS"),
        }
    }
    assert_eq!(got, "display mode: skipped in test/automation");

    // Fast helper returns stdout cleanly.
    let mut echo = Command::new("sh");
    echo.args(["-c", "printf 'Applied 3840x2160 at 144 Hz.\\n'"]);
    assert_eq!(
        run_with_timeout(echo, Duration::from_secs(1)).as_deref(),
        Some("Applied 3840x2160 at 144 Hz.")
    );

    // Hung helper is killed cleanly at deadline without stalling sign-in.
    let mut hung = Command::new("sleep");
    hung.arg("30");
    let t = Instant::now();
    assert_eq!(run_with_timeout(hung, Duration::from_millis(120)), None);
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[test]
fn the_wm_check_window_has_to_name_itself() {
    assert!(wm_check_valid(Some(0x40_0001), Some(0x40_0001)));
    assert!(!wm_check_valid(None, None), "no window manager yet");
    assert!(!wm_check_valid(Some(0x40_0001), None), "stale: the window is gone or does not say so");
    assert!(!wm_check_valid(Some(0x40_0001), Some(0x40_0002)), "names another window");
    assert!(!wm_check_valid(Some(0), Some(0)));
}
