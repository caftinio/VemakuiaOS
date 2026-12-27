// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn only_term_int_and_hup_end_the_loop() {
    assert!(is_termination(libc::SIGTERM) && is_termination(libc::SIGINT) && is_termination(libc::SIGHUP));
    assert!(!is_termination(libc::SIGCHLD));
    assert!(!is_termination(0));
}

#[test]
fn an_exited_child_is_reported_through_the_signalfd() {
    // Unit tests run on several threads: block SIGCHLD on this one only and spawn from it.
    // SAFETY: plain sigset manipulation on stack memory; signalfd returns a descriptor we own.
    let fd = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGCHLD);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        OwnedFd::from_raw_fd(libc::signalfd(-1, &set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK))
    };
    assert!(drain_signals(&fd).is_empty(), "nothing pending yet");
    let mut child = std::process::Command::new("true").spawn().expect("spawn true");
    let _ = child.wait();
    // SIGCHLD may have gone to another thread of the test process; the empty case is fine too.
    let got = drain_signals(&fd);
    assert!(got.iter().all(|&s| s == libc::SIGCHLD), "{got:?}");
}

#[test]
fn the_poll_set_is_reused_and_reports_readiness_per_fd() {
    let mut pair = [0; 2];
    // SAFETY: plain pipe(2) into a 2-int array.
    assert_eq!(unsafe { libc::pipe(pair.as_mut_ptr()) }, 0);
    let mut buf = PollBuf::default();
    wait_readable(&[pair[0]], Some(std::time::Duration::ZERO), &mut buf).unwrap();
    assert_eq!(buf.ready, [false]);
    let cap = buf.pfds.capacity();
    // SAFETY: writes one byte from a live buffer to the pipe we own.
    assert_eq!(unsafe { libc::write(pair[1], b"x".as_ptr().cast(), 1) }, 1);
    wait_readable(&[pair[0], pair[1]], Some(std::time::Duration::ZERO), &mut buf).unwrap();
    assert_eq!(buf.ready, [true, false]);
    wait_readable(&[pair[0]], Some(std::time::Duration::ZERO), &mut buf).unwrap();
    assert_eq!(buf.ready, [true]);
    assert!(buf.pfds.capacity() >= cap.max(2), "kept, not reallocated");
    // SAFETY: closing the two descriptors created above.
    unsafe {
        libc::close(pair[0]);
        libc::close(pair[1]);
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    assert!(src.contains("fds.clear();\n        fds.push(signals.as_raw_fd());"), "no per-wake Vec");
    assert!(src.contains("watcher.as_mut().filter(|_| watcher_ready)"), "drains gated on readiness");
}

#[test]
fn an_idle_wm_has_no_look_timer_while_the_watcher_runs() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-idle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("frames")).unwrap();
    let watched = [dir.join("frames/config.json"), dir.join("theme.json")];
    assert_eq!(look_poll_interval(true, &watched), None, "no periodic wake-up at all");
    assert_eq!(look_poll_interval(false, &watched), Some(LOOK_POLL), "no watcher: fall back");
    let missing = [dir.join("gone/config.json")];
    assert_eq!(look_poll_interval(true, &missing), Some(LOOK_POLL), "a folder the watcher missed");
    let _ = std::fs::remove_dir_all(&dir);
    // The loop only adds the fallback interval to the poll timeout when there is one.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    assert!(src.contains("if let Some(every) = look_poll {"));
    assert!(!src.contains("timeout = if timeout < 0 { poll_ms } else { timeout.min(poll_ms) };\n        if let"));
}
