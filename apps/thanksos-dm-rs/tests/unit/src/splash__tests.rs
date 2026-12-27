// Tests moved from src/splash.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

/// A scripted splash that records every call into a shared log.
struct FakeSplash {
    log: Rc<RefCell<Vec<String>>>,
    /// How many quit requests it ignores before it really exits.
    stubborn: u32,
    alive: bool,
}

impl BootSplash for FakeSplash {
    fn running(&mut self) -> bool {
        self.log.borrow_mut().push("ping".into());
        self.alive
    }
    fn quit(&mut self, _settle: Duration) -> bool {
        self.log.borrow_mut().push("quit".into());
        if self.stubborn > 0 {
            self.stubborn -= 1;
        } else {
            self.alive = false;
        }
        !self.alive
    }
}

fn rig(alive: bool, stubborn: u32) -> (SplashHandoff<FakeSplash>, Rc<RefCell<Vec<String>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let fake = FakeSplash {
        log: log.clone(),
        stubborn,
        alive,
    };
    (SplashHandoff::new(fake), log)
}

/// Stand-in for `XServer::start`: records the start, i.e. the first VT switch.
fn start(log: &Rc<RefCell<Vec<String>>>, ok: bool) -> impl FnOnce() -> Result<(), String> + '_ {
    move || {
        log.borrow_mut().push("activate_vt+xserver_start".into());
        if ok {
            Ok(())
        } else {
            Err("vt7 did not become active".into())
        }
    }
}

#[test]
fn splash_quits_before_the_first_vt_switch() {
    let (mut h, log) = rig(true, 0);
    start_after_splash(&mut h, start(&log, true)).unwrap();
    assert_eq!(*log.borrow(), ["ping", "quit", "activate_vt+xserver_start"]);
}

#[test]
fn a_splash_that_survived_quit_is_asked_again_before_the_retry() {
    let (mut h, log) = rig(true, 1);
    assert!(start_after_splash(&mut h, start(&log, false)).is_err());
    start_after_splash(&mut h, start(&log, true)).unwrap();
    assert_eq!(
        *log.borrow(),
        [
            "ping",
            "quit",
            "activate_vt+xserver_start",
            "ping",
            "quit",
            "activate_vt+xserver_start",
        ]
    );
}

#[test]
fn a_released_splash_is_never_asked_again() {
    let (mut h, log) = rig(true, 0);
    start_after_splash(&mut h, start(&log, true)).unwrap();
    start_after_splash(&mut h, start(&log, true)).unwrap();
    h.give_up();
    assert_eq!(
        *log.borrow(),
        ["ping", "quit", "activate_vt+xserver_start", "activate_vt+xserver_start"]
    );
    assert_eq!(h.release(), Release::AlreadyGone);
}

#[test]
fn no_splash_means_no_quit_and_a_single_check() {
    let (mut h, log) = rig(false, 0);
    start_after_splash(&mut h, start(&log, true)).unwrap();
    start_after_splash(&mut h, start(&log, true)).unwrap();
    assert_eq!(*log.borrow(), ["ping", "activate_vt+xserver_start", "activate_vt+xserver_start"]);
}

#[test]
fn giving_up_asks_a_stubborn_splash_once_more() {
    let (mut h, log) = rig(true, 1);
    assert_eq!(h.release(), Release::StillRunning);
    h.give_up();
    assert_eq!(*log.borrow(), ["ping", "quit", "ping", "quit"]);
    assert!(!h.splash().alive);
}

#[test]
fn the_sandbox_handoff_never_touches_the_splash() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut h = SplashHandoff::inert(FakeSplash {
        log: log.clone(),
        stubborn: 0,
        alive: true,
    });
    start_after_splash(&mut h, start(&log, true)).unwrap();
    h.give_up();
    assert_eq!(*log.borrow(), ["activate_vt+xserver_start"]);
}

/// `--retain-splash` leaves tty1 in `VT_AUTO` + `KD_GRAPHICS`, where the kernel drops the
/// switch to the login VT: the real quit request must never carry it.
#[test]
fn the_real_quit_never_retains_the_splash() {
    assert_eq!(QUIT_ARGS, ["quit"]);
    assert!(!QUIT_ARGS.iter().any(|a| a.contains("retain")));
}

#[test]
fn pid_file_parsing_rejects_junk_and_init() {
    let dir = std::env::temp_dir().join(format!("thanksos-dm-splash-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("pid");
    for (text, want) in [("1234\n", Some(1234)), ("1\n", None), ("0", None), ("junk", None), ("", None)] {
        fs::write(&p, text).unwrap();
        assert_eq!(read_pid_file(&p), want, "{text:?}");
    }
    assert_eq!(read_pid_file(&dir.join("missing")), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_plymouth_binary_reads_as_not_running() {
    let mut p = Plymouth {
        bin: PathBuf::from("/nonexistent/plymouth"),
        pid_file: PathBuf::from("/nonexistent/pid"),
    };
    assert!(!p.running());
    assert!(p.pin_daemon().is_none());
}
