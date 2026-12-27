// Tests moved from src/xserver.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::net::UnixListener;

fn tmp(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("thanksos-dm-xdisp-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("X11-unix")).unwrap();
    fs::create_dir_all(base.join("locks")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    for d in ["X11-unix", "locks"] {
        fs::set_permissions(base.join(d), fs::Permissions::from_mode(0o755)).unwrap();
    }
    base
}

/// A pid that is guaranteed dead (spawned and reaped).
fn dead_pid() -> libc::pid_t {
    let mut c = Command::new("/bin/true").spawn().unwrap();
    let pid = c.id() as libc::pid_t;
    c.wait().unwrap();
    pid
}

#[test]
fn test_build_xorg_args_defaults_and_tcp() {
    let cfg = DmConfig::default();
    let (bin, extra) = resolve_xserver_command("/usr/lib/xorg/Xorg -keeptty");
    assert_eq!(bin, PathBuf::from("/usr/lib/xorg/Xorg"));
    assert_eq!(extra, vec!["-keeptty"]);
    let args = build_xorg_args(&cfg, &extra, 0, 7, Path::new("/run/thanksos-dm/auth-0"));
    assert_eq!(args[0], ":0");
    assert_eq!(args[1], "vt7");
    assert!(args.windows(2).any(|w| w == ["-nolisten", "tcp"]));
    assert!(args.contains(&"-novtswitch".to_string()));
    assert!(args.windows(2).any(|w| w == ["-auth", "/run/thanksos-dm/auth-0"]));
    assert_eq!(args.last().map(String::as_str), Some("-keeptty"));

    // Virtual server (no VT): no vtN / -novtswitch.
    let a2 = build_xorg_args(&cfg, &[], 150, 0, Path::new("/x"));
    assert!(!a2.iter().any(|a| a.starts_with("vt") || a == "-novtswitch"));
}

#[test]
fn test_live_socket_is_never_reclaimed() {
    let base = tmp("live");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    // :0 has a listening socket (a live server) and a lock naming a dead pid.
    let _listener = UnixListener::bind(x11.join("X0")).unwrap();
    fs::write(locks.join(".X0-lock"), format!("{:>10}\n", dead_pid())).unwrap();
    // :1 lock names a live X-looking pid? use our own pid (not an X server -> stale unless
    // socket accepts). Give :1 a live listener too so it is busy.
    let _l1 = UnixListener::bind(x11.join("X1")).unwrap();
    assert_eq!(find_free_display_in(0, 10, &x11, &locks).unwrap(), 2);
    assert!(locks.join(".X0-lock").exists(), "live display lock must not be touched");
    assert!(x11.join("X0").exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_dead_pid_lock_and_refusing_socket_are_reclaimed_on_display_zero() {
    let base = tmp("stale");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    fs::write(locks.join(".X0-lock"), format!("{:>10}\n", dead_pid())).unwrap();
    {
        // Bound then dropped: the socket file remains but refuses connections.
        let _l = UnixListener::bind(x11.join("X0")).unwrap();
    }
    assert!(x11.join("X0").exists());
    assert_eq!(find_free_display_in(0, 10, &x11, &locks).unwrap(), 0);
    assert!(!locks.join(".X0-lock").exists());
    assert!(!x11.join("X0").exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_recycled_pid_lock_is_reclaimed_but_live_x_pid_is_not() {
    let base = tmp("recycled");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    let proc_root = base.join("proc");
    let me = std::process::id() as libc::pid_t;
    fs::create_dir_all(proc_root.join(me.to_string())).unwrap();

    // Our (live) pid is not an X server -> recycled pid -> stale.
    fs::write(proc_root.join(format!("{me}/comm")), "cargo-test\n").unwrap();
    fs::write(locks.join(".X0-lock"), format!("{me:>10}\n")).unwrap();
    let me_trust = XTrust::current();
    assert_eq!(probe_display(0, &x11, &locks, &proc_root, me_trust), Ok(DisplayState::Reclaimed));

    // Same live pid but comm says Xorg -> busy, never touched.
    fs::write(proc_root.join(format!("{me}/comm")), "Xorg\n").unwrap();
    fs::write(locks.join(".X0-lock"), format!("{me:>10}\n")).unwrap();
    assert_eq!(probe_display(0, &x11, &locks, &proc_root, me_trust), Ok(DisplayState::Busy));
    assert!(locks.join(".X0-lock").exists());

    // display-exact: busy :0 is an error, not a drift to :1.
    assert!(find_free_display_with(0, 10, &x11, &locks, &proc_root, true, me_trust).is_err());
    assert_eq!(find_free_display_with(0, 10, &x11, &locks, &proc_root, false, me_trust).unwrap(), 1);
    let _ = fs::remove_dir_all(&base);
}

/// A listener whose accept queue is full must read as busy at once (a blocking connect
/// would hang the daemon outside its signalfd loop).
#[test]
fn test_full_accept_queue_probe_is_nonblocking_and_busy() {
    let base = tmp("fullq");
    let path = base.join("X11-unix/X0");
    let c = CString::new(path.as_os_str().as_bytes()).unwrap();
    let lfd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    assert!(lfd >= 0);
    let _listener = unsafe { OwnedFd::from_raw_fd(lfd) };
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (d, s) in addr.sun_path.iter_mut().zip(c.as_bytes()) {
        *d = *s as libc::c_char;
    }
    let alen = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    assert_eq!(unsafe { libc::bind(lfd, (&addr as *const libc::sockaddr_un).cast(), alen) }, 0);
    assert_eq!(unsafe { libc::listen(lfd, 0) }, 0);
    // Fill the queue (never accepted) until the kernel says EAGAIN.
    let mut held = Vec::new();
    let mut full = false;
    for _ in 0..64 {
        let fd = unsafe {
            libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC, 0)
        };
        let rc = unsafe { libc::connect(fd, (&addr as *const libc::sockaddr_un).cast(), alen) };
        held.push(unsafe { OwnedFd::from_raw_fd(fd) });
        if rc != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN) {
            full = true;
            break;
        }
    }
    assert!(full, "accept queue never filled");
    let t0 = Instant::now();
    assert_eq!(probe_socket(&path), SocketProbe::Busy);
    assert!(t0.elapsed() < Duration::from_millis(500), "probe blocked: {:?}", t0.elapsed());
    // Through the display probe too: a full queue is a live server, never reclaimed.
    let t1 = Instant::now();
    let st = probe_display(0, &base.join("X11-unix"), &base.join("locks"), Path::new("/proc"), XTrust::current());
    assert_eq!(st, Ok(DisplayState::Busy));
    assert!(t1.elapsed() < Duration::from_millis(500));
    assert!(path.exists());
    drop(held);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_probe_socket_classifies_refused_and_absent() {
    let base = tmp("sockcls");
    let path = base.join("X11-unix/X3");
    assert_eq!(probe_socket(&path), SocketProbe::Absent);
    drop(UnixListener::bind(&path).unwrap());
    // A concurrent test's fork() can hold the dropped listener until its exec: allow that
    // window to close.
    let t0 = Instant::now();
    while probe_socket(&path) != SocketProbe::Refused && t0.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(probe_socket(&path), SocketProbe::Refused);
    let _l = { let _ = fs::remove_file(&path); UnixListener::bind(&path).unwrap() };
    assert_eq!(probe_socket(&path), SocketProbe::Accepting);
    let _ = fs::remove_dir_all(&base);
}

/// A local user can plant a listening `X0` socket and a `.X0-lock` naming a live process
/// called `Xorg`; neither is owned by the trusted uid, so both are removed and `:0` stays
/// usable (no lockout with `display-exact=true`).
#[test]
fn test_hostile_non_root_lock_and_socket_are_reclaimed() {
    let base = tmp("hostile");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    let proc_root = base.join("proc");
    let me = std::process::id() as libc::pid_t;
    fs::create_dir_all(proc_root.join(me.to_string())).unwrap();
    fs::write(proc_root.join(format!("{me}/comm")), "Xorg\n").unwrap();
    let _hostile_listener = UnixListener::bind(x11.join("X0")).unwrap();
    fs::write(locks.join(".X0-lock"), format!("{me:>10}\n")).unwrap();
    // Trusted owner is root; every planted entry here is owned by the (non-root) test uid.
    let root_trust = XTrust { uid: 0 };
    assert_ne!(XTrust::current().uid, 0, "run the test suite unprivileged");
    assert_eq!(
        find_free_display_with(0, 0, &x11, &locks, &proc_root, true, root_trust),
        Ok(0)
    );
    assert!(!locks.join(".X0-lock").exists(), "hostile lock must be removed");
    assert!(!x11.join("X0").exists(), "hostile socket must be removed");
    // A non-socket entry in the socket dir is debris as well.
    fs::write(x11.join("X0"), "not a socket").unwrap();
    assert_eq!(probe_display(0, &x11, &locks, &proc_root, XTrust::current()), Ok(DisplayState::Reclaimed));
    // A live process named Xorg but not owned by the trusted uid is not a server.
    assert!(!pid_is_live_x_server(me, &proc_root, root_trust));
    assert!(pid_is_live_x_server(me, &proc_root, XTrust::current()));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_untrusted_parent_dirs_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let base = tmp("dirs");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    // World-writable without the sticky bit: anyone could swap entries.
    fs::set_permissions(&x11, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(probe_display(0, &x11, &locks, Path::new("/proc"), XTrust::current()).is_err());
    fs::set_permissions(&x11, fs::Permissions::from_mode(0o1777)).unwrap();
    assert_eq!(probe_display(0, &x11, &locks, Path::new("/proc"), XTrust::current()), Ok(DisplayState::Free));
    // A symlinked directory is never followed.
    let link = base.join("x11-link");
    std::os::unix::fs::symlink(&x11, &link).unwrap();
    assert!(probe_display(0, &link, &locks, Path::new("/proc"), XTrust::current()).is_err());
    // A missing socket dir simply has no entries.
    assert_eq!(
        probe_display(0, &base.join("missing"), &locks, Path::new("/proc"), XTrust::current()),
        Ok(DisplayState::Free)
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_unlink_never_removes_a_replaced_entry() {
    let base = tmp("swap");
    let locks = base.join("locks");
    let dir = PinnedDir::open(&locks).unwrap().unwrap();
    let name = CString::new(".X5-lock").unwrap();
    fs::write(locks.join(".X5-lock"), "1\n").unwrap();
    let seen = dir.lstat(&name).unwrap();
    // Replaced between inspection and unlink (new inode): must survive.
    fs::remove_file(locks.join(".X5-lock")).unwrap();
    fs::write(locks.join(".X5-lock-new"), "2\n").unwrap();
    fs::rename(locks.join(".X5-lock-new"), locks.join(".X5-lock")).unwrap();
    assert!(!dir.unlink_if_same(&name, &seen));
    assert!(locks.join(".X5-lock").exists());
    let seen2 = dir.lstat(&name).unwrap();
    assert!(dir.unlink_if_same(&name, &seen2));
    assert!(!locks.join(".X5-lock").exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_xorg_env_is_minimal() {
    let env = xorg_env();
    assert_eq!(env, vec![("PATH", crate::session::DEFAULT_USER_PATH)]);
}

#[test]
fn test_find_free_display_exhausted_range_is_err() {
    let base = tmp("exhaust");
    let x11 = base.join("X11-unix");
    let locks = base.join("locks");
    let _a = UnixListener::bind(x11.join("X0")).unwrap();
    let _b = UnixListener::bind(x11.join("X1")).unwrap();
    assert!(find_free_display_in(0, 1, &x11, &locks).is_err());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_wait_vt_active_is_bounded() {
    let base = tmp("vt");
    let attr = base.join("active");
    fs::write(&attr, "tty1\n").unwrap();
    let t0 = Instant::now();
    assert!(!wait_vt_active(&attr, 7, Duration::from_millis(150)));
    assert!(t0.elapsed() < Duration::from_secs(1));
    fs::write(&attr, "tty7\n").unwrap();
    assert!(wait_vt_active(&attr, 7, Duration::from_millis(150)));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_only_a_splash_style_console_drops_switch_requests() {
    // VT_AUTO + KD_GRAPHICS: plymouth holding tty1, the case the kernel silently drops.
    assert!(switch_request_dropped(0, 1));
    // Text console, or a VT_PROCESS owner (an X server) that handles the switch itself.
    assert!(!switch_request_dropped(0, 0));
    assert!(!switch_request_dropped(1, 1));
    assert!(!switch_request_dropped(1, 0));
}

/// A model of the kernel VT layer (`set_console()` / `change_console()` / `vt_kdsetmode()`).
struct FakeVt {
    fg: u32,
    /// `(vt_mode.mode, KD mode)` per console; absent = `VT_AUTO` + `KD_TEXT`.
    modes: std::collections::HashMap<u32, (u8, libc::c_int)>,
    /// `KDSETMODE` is refused (an unprivileged caller).
    text_mode_denied: bool,
    /// After this many waits, something else (a getty's tty reset) puts `fg` into text mode.
    reset_after_waits: Option<u32>,
    requests: u32,
    dropped: u32,
    owner_signals: u32,
    text_mode_calls: u32,
    waits: u32,
}

const KD_TEXT: libc::c_int = 0;
const KD_GRAPHICS: libc::c_int = 1;
const VT_PROCESS: u8 = 1;

impl FakeVt {
    fn new(fg: u32, mode: (u8, libc::c_int)) -> Self {
        Self {
            fg,
            modes: [(fg, mode)].into_iter().collect(),
            text_mode_denied: false,
            reset_after_waits: None,
            requests: 0,
            dropped: 0,
            owner_signals: 0,
            text_mode_calls: 0,
            waits: 0,
        }
    }
    fn mode(&self, n: u32) -> (u8, libc::c_int) {
        self.modes.get(&n).copied().unwrap_or((VT_AUTO, KD_TEXT))
    }
}

impl VtControl for FakeVt {
    fn active(&mut self) -> Option<u32> {
        Some(self.fg)
    }
    fn modes(&mut self, n: u32) -> Option<(u8, libc::c_int)> {
        Some(self.mode(n))
    }
    fn set_text_mode(&mut self, n: u32) -> io::Result<()> {
        self.text_mode_calls += 1;
        if self.text_mode_denied {
            return Err(io::Error::from_raw_os_error(libc::EPERM));
        }
        let vm = self.mode(n).0;
        self.modes.insert(n, (vm, KD_TEXT));
        Ok(())
    }
    fn request(&mut self, vt: u32) -> io::Result<()> {
        self.requests += 1;
        match self.mode(self.fg) {
            (VT_AUTO, KD_GRAPHICS) => self.dropped += 1,
            (VT_PROCESS, _) => self.owner_signals += 1,
            _ => self.fg = vt,
        }
        Ok(())
    }
    fn wait_active(&mut self, vt: u32, timeout: Duration) -> bool {
        self.waits += 1;
        if self.reset_after_waits == Some(self.waits) {
            let vm = self.mode(self.fg).0;
            self.modes.insert(self.fg, (vm, KD_TEXT));
        }
        if self.fg != vt {
            std::thread::sleep(timeout);
        }
        self.fg == vt
    }
}

/// The Beta 9.0 boot: the splash quit with its frame retained, so tty1 is `VT_AUTO` +
/// `KD_GRAPHICS`. The old code sent a request the kernel dropped and then sat out the whole
/// 3 s timeout. Now tty1 goes back to text mode first and the one and only request lands.
#[test]
fn test_a_console_the_splash_left_in_graphics_never_burns_the_timeout() {
    let mut k = FakeVt::new(1, (VT_AUTO, KD_GRAPHICS));
    let t0 = Instant::now();
    activate_vt_with(&mut k, 7, VT_SWITCH_TIMEOUT).unwrap();
    assert!(t0.elapsed() < Duration::from_millis(50), "took {:?}", t0.elapsed());
    assert_eq!(k.fg, 7);
    assert_eq!((k.requests, k.dropped, k.text_mode_calls), (1, 0, 1));
    assert_eq!(k.mode(1), (VT_AUTO, KD_TEXT));
}

/// The installed-disk variant of the same stall: the first request was dropped, then a getty
/// reset tty1 to text mode while we waited. A text-mode `VT_AUTO` console has no owner to
/// keep the request, so it is asked again and the switch lands on the next round.
#[test]
fn test_a_dropped_request_is_sent_again_once_the_console_is_back_in_text_mode() {
    let mut k = FakeVt::new(1, (VT_AUTO, KD_GRAPHICS));
    k.text_mode_denied = true;
    k.reset_after_waits = Some(1);
    let t0 = Instant::now();
    activate_vt_with(&mut k, 7, VT_SWITCH_TIMEOUT).unwrap();
    assert!(t0.elapsed() < Duration::from_millis(500), "took {:?}", t0.elapsed());
    assert_eq!(k.fg, 7);
    assert_eq!((k.requests, k.dropped), (2, 1));
}

/// A text console switches at once: no mode change, one request, no wait.
#[test]
fn test_a_text_console_switches_with_one_request() {
    let mut k = FakeVt::new(1, (VT_AUTO, KD_TEXT));
    activate_vt_with(&mut k, 7, VT_SWITCH_TIMEOUT).unwrap();
    assert_eq!((k.fg, k.requests, k.text_mode_calls, k.waits), (7, 1, 0, 1));
    // Already there: nothing is sent at all.
    let mut k = FakeVt::new(7, (VT_PROCESS, KD_GRAPHICS));
    activate_vt_with(&mut k, 7, VT_SWITCH_TIMEOUT).unwrap();
    assert_eq!((k.requests, k.owner_signals, k.text_mode_calls), (0, 0, 0));
}

/// An X server owning the console (`VT_PROCESS`) is asked once and never re-signalled, its
/// graphics mode is never touched, and the wait stays bounded.
#[test]
fn test_a_vt_process_owner_is_signalled_once_and_never_forced_to_text() {
    let mut k = FakeVt::new(2, (VT_PROCESS, KD_GRAPHICS));
    let t0 = Instant::now();
    let e = activate_vt_with(&mut k, 7, Duration::from_millis(350)).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::TimedOut);
    assert!(t0.elapsed() < Duration::from_secs(1));
    assert_eq!((k.requests, k.owner_signals, k.text_mode_calls), (1, 1, 0));
    assert_eq!(k.mode(2), (VT_PROCESS, KD_GRAPHICS));
}

/// A console that stays stuck (text mode refused, nobody resets it) still ends at the timeout.
#[test]
fn test_a_stuck_console_is_still_bounded() {
    let mut k = FakeVt::new(1, (VT_AUTO, KD_GRAPHICS));
    k.text_mode_denied = true;
    let t0 = Instant::now();
    assert!(activate_vt_with(&mut k, 7, Duration::from_millis(350)).is_err());
    assert!(t0.elapsed() < Duration::from_secs(1));
    assert_eq!(k.fg, 1);
    assert!(k.requests >= 3 && k.requests == k.dropped, "{} requests", k.requests);
}

#[test]
fn test_parse_active_tty() {
    assert_eq!(parse_active_tty("tty7\n"), Some(7));
    assert_eq!(parse_active_tty("tty1"), Some(1));
    assert_eq!(parse_active_tty("tty0"), None);
    assert_eq!(parse_active_tty("ttyS0"), None);
    assert_eq!(parse_active_tty(""), None);
}
