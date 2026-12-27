// Tests moved from src/daemon.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::PathBuf;
use std::process::Child;

struct ProcChild(Option<Child>);
impl Drop for ProcChild {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Unit tests never reach the live session, even when `cargo test` inherited the real
/// `DISPLAY=:0`, `XDG_RUNTIME_DIR=/run/user/<uid>` and session bus.
#[test]
fn test_unit_fence_keeps_tests_off_the_live_session() {
    use crate::settings::test_fence;
    let base = test_fence::base_dir();
    assert!(base.starts_with("/tmp"), "{base:?}");
    for k in test_fence::SCRUBBED_ENV {
        assert!(env::var_os(k).is_none(), "{k} must be scrubbed before main");
    }
    assert_eq!(env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), Some(settings::runtime_dir()));
    assert_eq!(env::var("GIO_USE_VFS").as_deref(), Ok("local"));
    for p in [
        settings::runtime_dir(),
        settings::state_path(),
        settings::daemon_socket_path(),
        settings::ui_socket_path(None),
        settings::ui_socket_path(Some(":0")),
        settings::ui_state_path(),
        locker::until_locked_flag(),
        locker::marker_path(1),
        locker::locking_marker_path(1),
    ] {
        assert!(p.starts_with(&base), "{p:?} escapes the test fence");
        assert!(!p.starts_with("/run"), "{p:?} is under /run");
    }

    for d in [":0", ":0.0", ":1", ":99", "", "localhost:0", "unix:0", ":abc", "host:150"] {
        assert!(!test_fence::is_hidden_test_display(d), "{d:?} must not count as hidden");
    }
    for d in [":100", ":560", ":565.0"] {
        assert!(test_fence::is_hidden_test_display(d), "{d:?} is a hidden test display");
    }
    assert!(XGrabProbe::open(Some(":0")).is_none());
    assert!(crate::idle_inhibit::X11FullscreenProbe::open(Some(":0")).is_none());
    assert_eq!(settings::query_xkb_names(Some(":0")).0, vec!["us".to_string()]);

    assert_eq!(daemon_pid(), None);
    assert_eq!(locker_pid(), None);
    assert_eq!(locker::run_locker(false, 0.1), 1, "the real locker never starts in tests");

    let dir = base.join(format!("trigger-{:?}", thread::current().id()).replace(['(', ')'], ""));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let coord = LockCoordinator::new_isolated(dir.clone());
    assert!(!coord.trigger_lock("unit fence", true), "no locker may be spawned");
    assert_eq!(coord.lock_triggers.load(Ordering::Relaxed), 1);
    assert!(coord.last_error.lock().unwrap().as_deref().unwrap_or("").contains("test mode"));
    assert!(locker::until_locked_flag().starts_with(&base));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_logind_sender_and_dbus_daemon_checks() {
    assert!(!is_authorized_logind_sender(None, Some(":1.5")));
    assert!(!is_authorized_logind_sender(Some(":1.5"), None));
    assert!(!is_authorized_logind_sender(Some(""), Some("")));
    assert!(!is_authorized_logind_sender(Some(":1.5"), Some(":1.99")));
    assert!(is_authorized_logind_sender(Some(":1.5"), Some(":1.5")));
    assert!(is_dbus_daemon_sender(Some("org.freedesktop.DBus")));
    assert!(!is_dbus_daemon_sender(Some(":1.99")));
    assert!(!is_dbus_daemon_sender(None));
}

#[test]
fn test_max_performance_normalizes_and_suppresses_idle_lock() {
    assert_eq!(settings::normalize_power_plan("max-performance"), Some("max-performance"));
    assert_eq!(settings::normalize_power_plan("  Max_Performance "), Some("max-performance"));
    let dir = PathBuf::from(format!("/tmp/thanksos-ls-maxperf-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock_cfg = dir.join("lock.json");
    let power_cfg = dir.join("power.json");
    fs::write(&lock_cfg, "{}").unwrap();
    fs::write(&power_cfg, r#"{"plan":"max-performance"}"#).unwrap();
    assert_eq!(
        settings::effective_idle_minutes_with(&lock_cfg, &power_cfg, None, false, false),
        0
    );
    assert_eq!(
        settings::effective_idle_minutes_with(&lock_cfg, &power_cfg, None, true, false),
        0
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_screensaver_inhibit_cookie_and_sender_isolation() {
    let coord = LockCoordinator::new();
    let c1 = coord
        .add_ss_inhibitor(":1.10".into(), "browser".into(), "video".into())
        .expect("cookie 1");
    assert!(c1 > 0);
    assert!(coord.has_active_ss_inhibitor(None));
    // Another sender cannot uninhibit c1
    coord.remove_ss_inhibitor(Some(":1.99"), c1);
    assert!(coord.has_active_ss_inhibitor(None));
    // Original sender uninhibits c1 cleanly
    coord.remove_ss_inhibitor(Some(":1.10"), c1);
    assert!(!coord.has_active_ss_inhibitor(None));
}

#[test]
fn test_logind_listener_and_screensaver_dbus_security() {
    let dir = PathBuf::from(format!("/tmp/thanksos-ls-dbus-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("bus");
    let addr = format!("unix:path={}", sock.display());
    let dbus = Command::new("dbus-daemon")
        .args(["--session", &format!("--address={addr}"), "--nofork", "--nopidfile"])
        .env("XDG_RUNTIME_DIR", &dir)
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(child) = dbus else {
        let _ = fs::remove_dir_all(&dir);
        return;
    };
    let _dbus_guard = ProcChild(Some(child));
    let dl = Instant::now() + Duration::from_secs(3);
    while !sock.exists() && Instant::now() < dl {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(sock.exists(), "isolated dbus-daemon did not start");

    struct MockLogin1;
    #[interface(name = "org.freedesktop.login1.Manager")]
    impl MockLogin1 {
        #[zbus(name = "GetSession")]
        fn get_session(&self, _sid: &str) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/org/freedesktop/login1/session/s1").unwrap()
        }
        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/org/freedesktop/login1/session/s1").unwrap()
        }
    }

    let login_conn = ConnBuilder::address(addr.as_str())
        .unwrap()
        .name("org.freedesktop.login1")
        .unwrap()
        .serve_at("/org/freedesktop/login1", MockLogin1)
        .unwrap()
        .build()
        .unwrap();

    let attacker_conn = ConnBuilder::address(addr.as_str())
        .unwrap()
        .build()
        .unwrap();

    let coord = Arc::new(LockCoordinator::new_isolated(dir.clone()));
    *coord.session_path.lock().unwrap() =
        Some("/org/freedesktop/login1/session/s1".to_string());
    let daemon_bus = ConnBuilder::address(addr.as_str())
        .unwrap()
        .serve_at(
            "/org/freedesktop/ScreenSaver",
            ScreenSaverIface {
                coord: Arc::clone(&coord),
            },
        )
        .unwrap()
        .build()
        .unwrap();
    daemon_bus.request_name("org.freedesktop.ScreenSaver").unwrap();
    let _listener_bus = spawn_logind_listener_on(Arc::clone(&coord), daemon_bus.clone());

    // 1. Spoofed Lock / Unlock / NameOwnerChanged from attacker MUST be ignored.
    let _ = attacker_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/login1/session/s1",
        "org.freedesktop.login1.Session",
        "Lock",
        &(),
    );
    let _ = attacker_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/login1/session/s1",
        "org.freedesktop.login1.Session",
        "Unlock",
        &(),
    );
    let _ = attacker_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        &("org.freedesktop.login1", "", attacker_conn.unique_name().unwrap().as_str()),
    );
    let _ = attacker_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/login1/session/s1",
        "org.freedesktop.login1.Session",
        "Lock",
        &(),
    );
    thread::sleep(Duration::from_millis(80));
    assert_eq!(coord.lock_triggers.load(Ordering::Relaxed), 0);
    assert_eq!(coord.unlock_triggers.load(Ordering::Relaxed), 0);

    // 2. Real Lock & Unlock from verified owner MUST succeed.
    let _ = login_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/login1/session/s1",
        "org.freedesktop.login1.Session",
        "Lock",
        &(),
    );
    let _ = login_conn.emit_signal(
        None::<&str>,
        "/org/freedesktop/login1/session/s1",
        "org.freedesktop.login1.Session",
        "Unlock",
        &(),
    );
    let dl = Instant::now() + Duration::from_secs(2);
    while Instant::now() < dl
        && (coord.lock_triggers.load(Ordering::Relaxed) < 1
            || coord.unlock_triggers.load(Ordering::Relaxed) < 1)
    {
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(coord.lock_triggers.load(Ordering::Relaxed), 1);
    assert_eq!(coord.unlock_triggers.load(Ordering::Relaxed), 1);

    // 3. org.freedesktop.ScreenSaver GetActive / Inhibit / UnInhibit / Lock over D-Bus
    let client_conn = ConnBuilder::address(addr.as_str())
        .unwrap()
        .build()
        .unwrap();
    let active: bool = client_conn
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "GetActive",
            &(),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    assert!(!active);

    let cookie: u32 = client_conn
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Inhibit",
            &("chromium", "Playing video"),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    assert!(cookie > 0);
    assert!(coord.has_active_ss_inhibitor(Some(&daemon_bus)));

    client_conn
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "UnInhibit",
            &(cookie,),
        )
        .unwrap();
    assert!(!coord.has_active_ss_inhibitor(Some(&daemon_bus)));

    client_conn
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Lock",
            &(),
        )
        .unwrap();
    assert_eq!(coord.lock_triggers.load(Ordering::Relaxed), 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_trigger_lock_emits_locking_and_active_changed_signals() {
    let dir = PathBuf::from(format!("/tmp/thanksos-ls-dbus-sig-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("bus");
    let addr = format!("unix:path={}", sock.display());
    let dbus = Command::new("dbus-daemon")
        .args(["--session", &format!("--address={addr}"), "--nofork", "--nopidfile"])
        .env("XDG_RUNTIME_DIR", &dir)
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(child) = dbus else {
        let _ = fs::remove_dir_all(&dir);
        return;
    };
    let _dbus_guard = ProcChild(Some(child));
    let dl = Instant::now() + Duration::from_secs(3);
    while !sock.exists() && Instant::now() < dl {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(sock.exists());

    let coord = Arc::new(LockCoordinator::new_isolated(dir.clone()));
    let daemon_bus = ConnBuilder::address(addr.as_str())
        .unwrap()
        .name(DBUS_NAME)
        .unwrap()
        .build()
        .unwrap();
    daemon_bus.request_name("org.freedesktop.ScreenSaver").unwrap();
    coord.set_session_bus(Some(daemon_bus.clone()));

    let watcher_bus = ConnBuilder::address(addr.as_str()).unwrap().build().unwrap();
    let iter = zbus::blocking::MessageIterator::from(&watcher_bus);
    for rule in [
        "type='signal',interface='io.github.thanksos.LockScreen',member='Locking'",
        "type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
    ] {
        let _ = watcher_bus.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
            &(rule,),
        );
    }

    // Emit pre-lock signals directly via emit_locking and unlock via trigger_unlock.
    coord.emit_locking();
    coord.trigger_unlock("password");

    let mut got_locking = false;
    let mut got_active_true = false;
    let mut got_active_false = false;
    let dl = Instant::now() + Duration::from_secs(2);
    for item in iter {
        if Instant::now() >= dl {
            break;
        }
        let Ok(msg) = item else { break };
        if msg.message_type() != zbus::message::Type::Signal {
            continue;
        }
        let hdr = msg.header();
        let iface = hdr.interface().map(|i| i.as_str()).unwrap_or("");
        let member = hdr.member().map(|m| m.as_str()).unwrap_or("");
        if iface == DBUS_NAME && member == "Locking" {
            got_locking = true;
        } else if iface == "org.freedesktop.ScreenSaver" && member == "ActiveChanged" {
            if let Ok(v) = msg.body().deserialize::<bool>() {
                if v {
                    got_active_true = true;
                } else {
                    got_active_false = true;
                }
            }
        }
        if got_locking && got_active_true && got_active_false {
            break;
        }
    }
    assert!(got_locking, "expected LockScreen.Locking signal");
    assert!(got_active_true, "expected ScreenSaver.ActiveChanged(true) signal");
    assert!(got_active_false, "expected ScreenSaver.ActiveChanged(false) signal");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_probe_slot_fails_closed_and_recovers_after_backoff() {
    let mut slot: ProbeSlot<(bool, bool)> = ProbeSlot::Uninit;
    let t0 = Instant::now();
    // Transient open failure must fail closed (false), NOT latch open.
    assert!(!slot.verify_with(t0, || None, |p| *p));
    // During backoff window it stays fail-closed without calling open_fn.
    let mut called = false;
    assert!(!slot.verify_with(
        t0 + Duration::from_millis(50),
        || {
            called = true;
            Some((true, true))
        },
        |p| *p,
    ));
    assert!(!called, "should respect retry backoff");
    // After backoff elapses, probe recovers and enforces both keyboard & pointer grabs.
    assert!(!slot.verify_with(
        t0 + Duration::from_millis(300),
        || Some((true, false)),
        |p| *p,
    ));
    // Once opened with both grabs held, returns true.
    let mut slot2: ProbeSlot<(bool, bool)> = ProbeSlot::Uninit;
    assert!(!slot2.verify_with(t0, || None, |p| *p));
    assert!(slot2.verify_with(
        t0 + Duration::from_millis(300),
        || Some((true, true)),
        |p| *p,
    ));
}
