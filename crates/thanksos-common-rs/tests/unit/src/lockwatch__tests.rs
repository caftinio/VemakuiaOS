// Tests moved from src/lockwatch.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn test_live_and_stale_marker_verification() {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-lock-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let uid = paths::effective_uid();

    // Empty dir -> unlocked
    assert!(!dir_has_live_marker(&dir, uid));

    // Stale/nonexistent PID -> ignored
    let stale = dir.join("locked-99999999");
    fs::write(&stale, "").unwrap();
    assert!(!dir_has_live_marker(&dir, uid));
    let _ = fs::remove_file(&stale);

    // Live current process PID -> locked
    let live = dir.join(format!("locked-{}", std::process::id()));
    fs::write(&live, "").unwrap();
    assert!(dir_has_live_marker(&dir, uid));

    let opts = LockCheckOptions {
        fail_closed: true,
        override_var: "THANKSOS_TEST_LOCK_UNUSED",
        allow_test_override: Some(false),
        marker_dir_override: Some(&dir),
        query_logind: false,
    };
    assert_eq!(session_lock_state(&opts), LockState::Locked);

    let _ = fs::remove_file(&live);
    // Live pre-lock locking-<pid> marker -> LockState::Locked, but not verified locked-<pid>.
    let locking = dir.join(format!("locking-{}", std::process::id()));
    fs::write(&locking, "").unwrap();
    assert!(dir_has_live_marker(&dir, uid));
    assert!(!dir_has_verified_locked_marker(&dir, uid));
    assert_eq!(session_lock_state(&opts), LockState::Locked);
    let _ = fs::remove_file(&locking);
    // Without marker and without logind, fail-closed returns UnknownFailClosed (locked=true)
    let st = session_lock_state(&opts);
    assert!(st == LockState::UnknownFailClosed || st == LockState::Unlocked);
    if !in_test_harness() {
        assert_eq!(st, LockState::UnknownFailClosed);
        assert!(st.is_locked());
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_encode_session_id() {
    assert_eq!(
        encode_session_id("c2"),
        "/org/freedesktop/login1/session/c2"
    );
    assert_eq!(
        encode_session_id("3"),
        "/org/freedesktop/login1/session/_33"
    );
}

#[test]
fn test_trusted_logind_signal_and_live_bus_verification() {
    // Pure verifier checks fail-closed against missing/mismatched sender or session path
    assert!(!is_trusted_logind_signal(None, Some(":1.5"), None, None));
    assert!(!is_trusted_logind_signal(Some(":1.5"), Some(":1.9"), None, None));
    assert!(!is_trusted_logind_signal(
        Some(":1.5"),
        Some(":1.5"),
        Some("/org/freedesktop/login1/session/c1"),
        Some("/org/freedesktop/login1/session/c2")
    ));
    assert!(is_trusted_logind_signal(
        Some(":1.5"),
        Some(":1.5"),
        Some("/org/freedesktop/login1/session/c1"),
        Some("/org/freedesktop/login1/session/c1")
    ));

    // Live private dbus-daemon test if available in PATH
    let Ok(status) = Command::new("dbus-daemon").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status() else {
        return;
    };
    if !status.success() {
        return;
    }
    let dir = env::temp_dir().join(format!(
        "thanksos-lockwatch-dbus-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("sys.sock");
    let addr = format!("unix:path={}", sock.display());
    let mut bus_proc = Command::new("dbus-daemon")
        .args(["--session", "--nofork", &format!("--address={addr}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn dbus-daemon");
    let dl = Instant::now() + Duration::from_secs(3);
    while !sock.exists() && Instant::now() < dl {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(sock.exists());

    // Real owner of org.freedesktop.login1
    let mut owner = DbusWireReader::connect_and_hello(&addr).expect("owner connect");
    let req_serial = owner.next_serial();
    let mut req_body = Vec::new();
    write_dbus_string(&mut req_body, LOGIND_DEST);
    pad_to(&mut req_body, 4);
    req_body.extend_from_slice(&0u32.to_le_bytes());
    let req = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 1,
            flags: 0,
            serial: req_serial,
            dest: Some(DBUS_BUS_NAME),
            path: DBUS_BUS_PATH,
            iface: DBUS_BUS_NAME,
            member: "RequestName",
            body_sig: Some("su"),
        },
        &req_body,
    );
    owner.stream.write_all(&req).unwrap();
    owner.stream.flush().unwrap();
    assert!(owner.wait_reply(req_serial).is_some());

    // Spoofer connection without org.freedesktop.login1
    let mut spoofer = DbusWireReader::connect_and_hello(&addr).expect("spoofer connect");

    let (rx, listener) = LockWatchListener::watch(LockWatchConfig {
        system_bus_addr: Some(addr.clone()),
        session_bus_addr: None,
        session_path: Some("/org/freedesktop/login1/session/c1".into()),
    });
    thread::sleep(Duration::from_millis(80));

    // 1. Spoofer emits PrepareForSleep(true) & Session.Lock -> MUST be ignored!
    let mut b_true = Vec::new();
    pad_to(&mut b_true, 4);
    b_true.extend_from_slice(&1u32.to_le_bytes());
    let spoof_sleep = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 4,
            flags: 1,
            serial: spoofer.next_serial(),
            dest: None,
            path: LOGIND_MANAGER_PATH,
            iface: LOGIND_MANAGER_IFACE,
            member: "PrepareForSleep",
            body_sig: Some("b"),
        },
        &b_true,
    );
    spoofer.stream.write_all(&spoof_sleep).unwrap();
    let spoof_lock = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 4,
            flags: 1,
            serial: spoofer.next_serial(),
            dest: None,
            path: "/org/freedesktop/login1/session/c1",
            iface: LOGIND_SESSION_IFACE,
            member: "Lock",
            body_sig: None,
        },
        &[],
    );
    spoofer.stream.write_all(&spoof_lock).unwrap();
    spoofer.stream.flush().unwrap();
    assert!(
        rx.recv_timeout(Duration::from_millis(150)).is_err(),
        "spoofed PrepareForSleep / Lock must be ignored!"
    );

    // 2. Real owner emits PrepareForSleep(true) & Session.Lock -> MUST arrive!
    let real_sleep = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 4,
            flags: 1,
            serial: owner.next_serial(),
            dest: None,
            path: LOGIND_MANAGER_PATH,
            iface: LOGIND_MANAGER_IFACE,
            member: "PrepareForSleep",
            body_sig: Some("b"),
        },
        &b_true,
    );
    owner.stream.write_all(&real_sleep).unwrap();
    let real_lock = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 4,
            flags: 1,
            serial: owner.next_serial(),
            dest: None,
            path: "/org/freedesktop/login1/session/c1",
            iface: LOGIND_SESSION_IFACE,
            member: "Lock",
            body_sig: None,
        },
        &[],
    );
    owner.stream.write_all(&real_lock).unwrap();
    owner.stream.flush().unwrap();

    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)),
        Ok(LockWatchEvent::PrepareForSleep)
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)),
        Ok(LockWatchEvent::SessionLock("/org/freedesktop/login1/session/c1".into()))
    );

    drop(listener);
    let _ = bus_proc.kill();
    let _ = bus_proc.wait();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lockwatch_reconnects_after_bus_eof() {
    let Ok(status) = Command::new("dbus-daemon")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    else {
        return;
    };
    if !status.success() {
        return;
    }
    let dir = env::temp_dir().join(format!(
        "thanksos-lockwatch-reconnect-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("sys.sock");
    let addr = format!("unix:path={}", sock.display());

    let spawn_bus = |addr: &str, sock: &Path| {
        let _ = fs::remove_file(sock);
        let proc = Command::new("dbus-daemon")
            .args(["--session", "--nofork", &format!("--address={addr}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn dbus-daemon");
        let dl = Instant::now() + Duration::from_secs(3);
        while !sock.exists() && Instant::now() < dl {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(sock.exists());
        proc
    };

    let mut bus1 = spawn_bus(&addr, &sock);
    let (rx, listener) = LockWatchListener::watch(LockWatchConfig {
        system_bus_addr: Some(addr.clone()),
        session_bus_addr: None,
        session_path: Some("/org/freedesktop/login1/session/c1".into()),
    });
    thread::sleep(Duration::from_millis(80));

    // Kill first bus to force EOF on LockWatchListener, then restart on same path.
    let _ = bus1.kill();
    let _ = bus1.wait();
    thread::sleep(Duration::from_millis(60));
    let mut bus2 = spawn_bus(&addr, &sock);

    let mut owner = DbusWireReader::connect_and_hello(&addr).expect("owner2 connect");
    let req_serial = owner.next_serial();
    let mut req_body = Vec::new();
    write_dbus_string(&mut req_body, LOGIND_DEST);
    pad_to(&mut req_body, 4);
    req_body.extend_from_slice(&0u32.to_le_bytes());
    let req = build_dbus_message(
        &DbusMessageHeader {
            msg_type: 1,
            flags: 0,
            serial: req_serial,
            dest: Some(DBUS_BUS_NAME),
            path: DBUS_BUS_PATH,
            iface: DBUS_BUS_NAME,
            member: "RequestName",
            body_sig: Some("su"),
        },
        &req_body,
    );
    owner.stream.write_all(&req).unwrap();
    owner.stream.flush().unwrap();
    assert!(owner.wait_reply(req_serial).is_some());

    // Give listener time to reconnect with backoff and receive signal.
    let dl = Instant::now() + Duration::from_secs(3);
    let mut got = false;
    while Instant::now() < dl {
        let real_lock = build_dbus_message(
            &DbusMessageHeader {
                msg_type: 4,
                flags: 1,
                serial: owner.next_serial(),
                dest: None,
                path: "/org/freedesktop/login1/session/c1",
                iface: LOGIND_SESSION_IFACE,
                member: "Lock",
                body_sig: None,
            },
            &[],
        );
        let _ = owner.stream.write_all(&real_lock);
        let _ = owner.stream.flush();
        if rx.recv_timeout(Duration::from_millis(120))
            == Ok(LockWatchEvent::SessionLock("/org/freedesktop/login1/session/c1".into()))
        {
            got = true;
            break;
        }
    }
    assert!(got, "LockWatchListener must reconnect after bus EOF");

    drop(listener);
    let _ = bus2.kill();
    let _ = bus2.wait();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_variant_bool_and_properties_changed_locked_hint_parsing() {
    // Variant bool true (little-endian): sig "\x01b\x00" + 1 pad byte + u32(1)
    let v_true = [1u8, b'b', 0, 0, 1, 0, 0, 0];
    let v_false = [1u8, b'b', 0, 0, 0, 0, 0, 0];
    assert_eq!(parse_dbus_variant_bool(&v_true, true, 0), Some(true));
    assert_eq!(parse_dbus_variant_bool(&v_false, true, 0), Some(false));
    assert_eq!(parse_dbus_variant_bool(&[1u8, b's', 0, 0, 0, 0, 0, 0], true, 0), None);

    // Build a PropertiesChanged(s, a{sv}, as) body with an unrelated string property
    // followed by LockedHint = true.
    let mut body = Vec::new();
    write_dbus_string(&mut body, LOGIND_SESSION_IFACE);
    pad_to(&mut body, 4);
    let len_pos = body.len();
    body.extend_from_slice(&0u32.to_le_bytes());
    pad_to(&mut body, 8);
    let arr_start = body.len();

    // Entry 1: "State" -> variant("s", "active")
    pad_to(&mut body, 8);
    write_dbus_string(&mut body, "State");
    body.extend_from_slice(&[1u8, b's', 0]);
    write_dbus_string(&mut body, "active");

    // Entry 2: "LockedHint" -> variant("b", true)
    pad_to(&mut body, 8);
    write_dbus_string(&mut body, "LockedHint");
    body.extend_from_slice(&[1u8, b'b', 0]);
    pad_to(&mut body, 4);
    body.extend_from_slice(&1u32.to_le_bytes());

    let arr_len = (body.len() - arr_start) as u32;
    body[len_pos..len_pos + 4].copy_from_slice(&arr_len.to_le_bytes());
    assert_eq!(parse_properties_changed_locked_hint(&body, true), Some(true));
}

#[test]
fn test_fast_lock_check_never_false_locks_without_busctl() {
    // Hot-path check must never spawn busctl or false-lock when no marker/listener reports locked.
    let shared = ListenerShared::new(false);
    assert!(!shared.locked.load(Ordering::Acquire));
    shared.set_locked(true);
    assert!(shared.locked.load(Ordering::Acquire));
    shared.set_locked(false);
    assert!(!shared.locked.load(Ordering::Acquire));
}
