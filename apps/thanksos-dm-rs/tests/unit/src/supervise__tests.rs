// Tests moved from src/supervise.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_children_never_inherit_blocked_signals() {
    // Block SIGUSR2 in a helper thread (thread-local mask) and spawn from there.
    let out = std::thread::spawn(|| {
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGUSR2);
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        }
        let mut c = Command::new("/bin/grep");
        c.args(["SigBlk", "/proc/self/status"]);
        run_helper(&mut c, Duration::from_secs(5)).unwrap().1
    })
    .join()
    .unwrap();
    let line = String::from_utf8_lossy(&out);
    assert_eq!(
        line.trim(),
        "SigBlk:\t0000000000000000",
        "child inherited a blocked mask"
    );
}

#[test]
fn test_pidfd_reports_exit_without_polling_sleeps() {
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg("exit 3");
    let mut s = Supervised::spawn(&mut c).unwrap();
    let st = s
        .wait_timeout(Duration::from_secs(5))
        .expect("child must exit");
    assert_eq!(st.code(), Some(3));
    assert!(s.has_exited());
}

#[test]
fn test_terminate_kills_process_group_grandchildren() {
    let mut c = Command::new("/bin/sh");
    // Ignore SIGTERM in the shell and its child so the SIGKILL escalation is exercised.
    c.arg("-c")
        .arg("trap '' TERM; sleep 60 & echo $!; wait")
        .stdout(Stdio::piped());
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut s = Supervised::spawn(&mut c).unwrap();
    let mut line = String::new();
    {
        use std::io::BufRead;
        let out = s.child.stdout.take().unwrap();
        std::io::BufReader::new(out).read_line(&mut line).unwrap();
    }
    let gc: libc::pid_t = line.trim().parse().unwrap();
    let t0 = Instant::now();
    let st = s.terminate(Duration::from_millis(300), true);
    assert!(st.is_some());
    assert!(t0.elapsed() < Duration::from_secs(3));
    let gone_by = Instant::now() + Duration::from_secs(2);
    let gc_pidfd = PidFd::open(gc);
    // Either already reaped by init (ESRCH) or exits promptly after the group SIGKILL.
    if let Ok(p) = gc_pidfd {
        assert!(
            p.wait_exit(remaining(gone_by)),
            "grandchild survived group kill"
        );
    }
}

#[test]
fn test_run_helper_times_out_and_reaps() {
    let mut c = Command::new("/bin/sleep");
    c.arg("30");
    let t0 = Instant::now();
    let err = run_helper(&mut c, Duration::from_millis(200)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(t0.elapsed() < Duration::from_secs(2));

    let mut c2 = Command::new("/bin/echo");
    c2.arg("hello");
    let (st, out) = run_helper(&mut c2, Duration::from_secs(5)).unwrap();
    assert!(st.success());
    assert_eq!(out, b"hello\n");
}
