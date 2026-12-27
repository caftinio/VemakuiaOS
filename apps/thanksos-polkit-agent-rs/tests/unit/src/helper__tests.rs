// Tests moved from src/helper.rs (module `tests`). Compiled only in test builds.
use super::*;

fn fresh_dir(tag: &str) -> PathBuf {
    let d = env::temp_dir().join(format!("thanksos-polkit-helper-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_helper_child_starts_with_clean_signals_and_no_stray_fds() {
    // A disposition the agent might carry (ignored SIGUSR1) and a stray descriptor without
    // close-on-exec on fd 200.
    // SAFETY: Test-local signal disposition and descriptor juggling on owned fds.
    let old = unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };
    // SAFETY: Duplicating our own stdout onto a free high descriptor.
    let stray = unsafe { libc::dup2(1, 200) };
    assert_eq!(stray, 200);
    let probe = "grep -E '^Sig(Blk|Ign):' /proc/self/status; \
                 if [ -e /proc/self/fd/200 ]; then echo FD200; else echo NOFD; fi";

    let plain = Command::new("/bin/sh")
        .args(["-c", probe])
        .output()
        .unwrap();
    let plain = String::from_utf8_lossy(&plain.stdout).into_owned();

    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", probe]).stdout(Stdio::piped());
    harden_child_spawn(&mut cmd);
    let out = cmd.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    // SAFETY: Restoring what this test changed.
    unsafe {
        libc::close(200);
        libc::signal(libc::SIGUSR1, old);
    }
    assert!(
        plain.contains("FD200"),
        "the probe must see an inherited fd: {plain}"
    );
    assert!(text.contains("NOFD"), "{text}");
    let mask = |name: &str| -> u64 {
        let line = text.lines().find(|l| l.starts_with(name)).unwrap();
        u64::from_str_radix(line.split_whitespace().nth(1).unwrap(), 16).unwrap()
    };
    assert_eq!(mask("SigBlk:"), 0, "{text}");
    assert_eq!(mask("SigIgn:"), 0, "{text}");
}

#[test]
fn test_socket_connect_is_deadline_bound_and_cancellable() {
    let dir = fresh_dir("connect");
    let path = dir.join("helper.sock");
    let never = AtomicBool::new(false);
    // Nothing listens: fails at once.
    let t0 = Instant::now();
    assert!(connect_unix_deadline(&path, t0 + Duration::from_secs(5), &never).is_none());
    assert!(t0.elapsed() < Duration::from_secs(1));

    // A listener that never accepts and has its backlog full.
    // SAFETY: Plain socket call; the fd is closed at the end of the test.
    let lfd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    assert!(lfd >= 0);
    // SAFETY: `sockaddr_un` is plain old data.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (d, &b) in addr.sun_path.iter_mut().zip(path.as_os_str().as_bytes()) {
        *d = b as libc::c_char;
    }
    let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    // SAFETY: Valid address struct for bind; listen on our own socket.
    unsafe {
        assert_eq!(
            libc::bind(lfd, (&addr as *const libc::sockaddr_un).cast(), len),
            0
        );
        assert_eq!(libc::listen(lfd, 0), 0);
    }
    let mut fillers = Vec::new();
    for _ in 0..8 {
        if let Some(s) =
            connect_unix_deadline(&path, Instant::now() + Duration::from_millis(30), &never)
        {
            fillers.push(s);
        }
    }
    assert!(!fillers.is_empty());
    let t0 = Instant::now();
    assert!(connect_unix_deadline(&path, t0 + Duration::from_millis(300), &never).is_none());
    let took = t0.elapsed();
    assert!(
        took >= Duration::from_millis(250) && took < Duration::from_secs(2),
        "{took:?}"
    );

    let cancelled = AtomicBool::new(true);
    let t0 = Instant::now();
    assert!(connect_unix_deadline(&path, t0 + Duration::from_secs(5), &cancelled).is_none());
    assert!(t0.elapsed() < Duration::from_millis(200));

    drop(fillers);
    // SAFETY: Closing the listener this test opened.
    unsafe {
        libc::close(lfd);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_first_write_is_deadline_bound_and_cancellable() {
    let mut fds = [-1i32; 2];
    // SAFETY: Fresh pipe for this test.
    assert_eq!(
        unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) },
        0
    );
    let never = AtomicBool::new(false);
    // Fill the pipe: nobody reads it.
    let chunk = [0u8; 4096];
    while write_all_deadline(fds[1], &chunk, Instant::now(), &never).is_ok() {}
    let t0 = Instant::now();
    let left = write_all_deadline(fds[1], b"cookie\n", t0 + Duration::from_millis(200), &never);
    assert!(left.is_err());
    let took = t0.elapsed();
    assert!(
        took >= Duration::from_millis(150) && took < Duration::from_secs(2),
        "{took:?}"
    );
    let cancelled = AtomicBool::new(true);
    let t0 = Instant::now();
    assert!(write_all_deadline(fds[1], b"x", t0 + Duration::from_secs(5), &cancelled).is_err());
    assert!(t0.elapsed() < Duration::from_millis(100));
    // A pipe with room takes the line.
    let mut f2 = [-1i32; 2];
    // SAFETY: Second fresh pipe.
    assert_eq!(
        unsafe { libc::pipe2(f2.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) },
        0
    );
    let deadline = Instant::now() + Duration::from_secs(1);
    assert!(write_all_deadline(f2[1], b"cookie\n", deadline, &never).is_ok());
    // SAFETY: Closing this test's pipes.
    unsafe {
        for fd in fds.into_iter().chain(f2) {
            libc::close(fd);
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_refused_start_runs_no_helper_and_keeps_no_account() {
    let (_lk, _restore) = crate::test_locale_guard("uk");
    let mut s = HelperSession::new(-1);
    s.start("bad\nuser", "cookie", None);
    assert_eq!(s.active_user(), None);
    let ev = s.poll_events();
    assert!(matches!(
        &ev[..],
        [HelperEvent::Completed { ok: false, .. }]
    ));
    // The fallback failure text is translated (no English left in a Ukrainian dialog).
    assert_ne!(i18n::tr("Authentication failed."), "Authentication failed.");
}
