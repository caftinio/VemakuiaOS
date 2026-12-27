// Tests moved from src/session.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_build_session_env_merges_pam_and_xdg() {
    let user = DmUser {
        name: "alice".into(),
        display_name: "Alice".into(),
        uid: 1000,
        gid: 1000,
        home: "/home/alice".into(),
        shell: "/bin/bash".into(),
        image: String::new(),
        session: "thanksos-rust".into(),
        logged_in: false,
        login_time: 0,
    };
    let sess = XSession {
        key: "thanksos-rust".into(),
        name: "ThanksOS (Pure Rust)".into(),
        exec: "/usr/bin/thanksos-sessiond --start".into(),
        try_exec: String::new(),
        desktop_names: "THANKSOS".into(),
    };
    let pam_env = vec![
        ("LANG".into(), "uk_UA.UTF-8".into()),
        ("XDG_RUNTIME_DIR".into(), "/run/user/1000".into()),
    ];
    let env = build_session_env(
        &pam_env,
        &user,
        &sess,
        ":0",
        7,
        Path::new("/home/alice/.Xauthority"),
    );
    assert_eq!(env.get("LANG").map(String::as_str), Some("uk_UA.UTF-8"));
    assert_eq!(
        env.get("XDG_RUNTIME_DIR").map(String::as_str),
        Some("/run/user/1000")
    );
    assert_eq!(env.get("DISPLAY").map(String::as_str), Some(":0"));
    assert_eq!(env.get("XDG_SESSION_TYPE").map(String::as_str), Some("x11"));
    assert_eq!(
        env.get("XDG_CURRENT_DESKTOP").map(String::as_str),
        Some("THANKSOS")
    );
    assert_eq!(
        env.get("XDG_SESSION_DESKTOP").map(String::as_str),
        Some("thanksos-rust")
    );
    assert_eq!(env.get("USER").map(String::as_str), Some("alice"));
    assert_eq!(env.get("HOME").map(String::as_str), Some("/home/alice"));
    assert_eq!(env.get("XDG_VTNR").map(String::as_str), Some("7"));

    // PAM can never inject invalid names; overrides beat PAM; PAM PATH survives.
    let env2 = build_session_env(
        &[
            ("DISPLAY".into(), ":9".into()),
            ("BAD=NAME".into(), "x".into()),
            ("1BAD".into(), "x".into()),
            ("NUL".into(), "a\0b".into()),
            ("PATH".into(), "/opt/bin:/usr/bin".into()),
        ],
        &user,
        &sess,
        ":0",
        7,
        Path::new("/run/thanksos-dm/user-auth-1000-0-x"),
    );
    assert_eq!(env2.get("DISPLAY").map(String::as_str), Some(":0"));
    assert!(!env2.contains_key("BAD=NAME"));
    assert!(!env2.contains_key("1BAD"));
    assert!(!env2.contains_key("NUL"));
    assert_eq!(env2.get("PATH").map(String::as_str), Some("/opt/bin:/usr/bin"));
    assert_eq!(env.get("PATH").map(String::as_str), Some(DEFAULT_USER_PATH));

    let cfg = DmConfig {
        session_wrapper: "/nonexistent/lightdm-session".into(),
        ..Default::default()
    };
    let (prog, args) = resolve_session_launch_cmd(&cfg, &sess);
    assert!(prog == "/etc/X11/Xsession" || prog == "/bin/sh");
    assert!(args.contains(&sess.exec));
}

#[test]
fn test_resolve_user_xauth_path_never_uses_user_home() {
    let user = DmUser {
        name: "alice".into(),
        display_name: "Alice".into(),
        uid: 1000,
        gid: 1000,
        home: "/tmp".into(), // even when home exists, must NOT be used!
        shell: "/bin/bash".into(),
        image: String::new(),
        session: "thanksos-rust".into(),
        logged_in: false,
        login_time: 0,
    };
    let run_dir = Path::new("/run/thanksos-dm");
    let p1 = resolve_user_xauth_path(&user, run_dir, 0).unwrap();
    let p2 = resolve_user_xauth_path(&user, run_dir, 0).unwrap();
    assert!(p1.starts_with(run_dir));
    assert!(p2.starts_with(run_dir));
    assert_ne!(p1, p2, "randomized Xauthority paths must be unique");
    let name = p1.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("user-auth-1000-0-"));
    assert!(!p1.starts_with("/tmp"));
}

#[test]
fn test_merge_xauthority_replaces_only_same_display() {
    let c_old = MagicCookie::from_bytes([1u8; 16]);
    let c_new = MagicCookie::from_bytes([2u8; 16]);
    let mut existing = xauth::cookie_entries(0, &c_old);
    existing.extend(xauth::cookie_entries(5, &c_old));
    let fresh = xauth::cookie_entries(0, &c_new);
    let merged = merge_xauthority_entries(existing, &fresh, 0);
    assert_eq!(merged.len(), 4);
    assert!(merged.iter().filter(|e| e.number == b"0").all(|e| e.data == [2u8; 16]));
    assert!(merged.iter().filter(|e| e.number == b"5").all(|e| e.data == [1u8; 16]));
    assert!(merged.iter().any(|e| e.family == xauth::FAMILY_WILD && e.number == b"0"));
}

#[test]
fn test_merge_xauthority_main_refuses_symlink_target() {
    let dir = std::env::temp_dir().join(format!("thanksos-dm-xmerge-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src-auth");
    let cookie = MagicCookie::from_bytes([7u8; 16]);
    xauth::write_xauthority_atomic(&src, &xauth::cookie_entries(3, &cookie), None).unwrap();
    let victim = dir.join("victim");
    fs::write(&victim, b"keep").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join(".Xauthority")).unwrap();
    let ok = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "session::tests::merge_helper_probe", "--nocapture"])
        .env("THANKSOS_DM_TEST_MERGE", format!("{}|{}", src.display(), dir.display()))
        .status()
        .unwrap();
    assert!(ok.success());
    assert_eq!(fs::read(&victim).unwrap(), b"keep", "symlink target must never be written");
    fs::remove_file(dir.join(".Xauthority")).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

/// A worker that never reports `SessionStarted` (stuck in a PAM module) is killed at the
/// startup deadline and reported as `Failed`, instead of a black screen forever.
#[test]
fn test_session_startup_deadline_kills_a_stalled_worker() {
    use std::sync::atomic::AtomicBool;
    static STOP: AtomicBool = AtomicBool::new(false);
    let dir = std::env::temp_dir().join(format!("thanksos-dm-stall-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("stalled-worker");
    // Ignores its socket and SIGTERM, like a worker blocked inside pam_open_session.
    fs::write(&exe, "#!/bin/sh\ntrap '' TERM\nexec sleep 30\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    let launch = crate::worker::WorkerLaunch {
        exe: Some(exe),
        sandbox_password: None,
    };
    let begin = crate::worker::BeginAuth {
        service: "x".into(),
        user: Some("tester".into()),
        interactive: false,
        tty: ":150".into(),
        xdisplay: ":150".into(),
    };
    let mut w = WorkerHandle::spawn(&launch, &begin, None).unwrap();
    let wpid = w.pid();
    let signals = Signals::install(&STOP).unwrap();
    let t0 = Instant::now();
    let report = supervise_worker_session(&mut w, None, &signals, Duration::from_millis(300));
    assert!(matches!(report.end, SessionEnd::Failed(ref m) if m.contains("did not start")), "{report:?}");
    assert_eq!(report.ran_for, None);
    assert!(t0.elapsed() < Duration::from_secs(5), "teardown took {:?}", t0.elapsed());
    assert!(w.has_exited(), "stalled worker {wpid} must be gone");
    let _ = fs::remove_dir_all(&dir);
}

/// The daemon's original core limit comes back in the session; only the soft limit was
/// zeroed in the daemon, the hard limit was never touched.
#[test]
fn test_session_gets_original_core_limit_back() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "session::tests::core_limit_probe", "--nocapture", "--test-threads=1"])
        .env("THANKSOS_DM_TEST_CORE", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("CORE-OK"), "{text}");
}

/// Re-executed by the test above in its own process (it lowers this process's limits).
#[test]
fn core_limit_probe() {
    if std::env::var_os("THANKSOS_DM_TEST_CORE").is_none() {
        return;
    }
    let (soft0, hard0) = current_core_limit();
    harden_core_limit();
    let (soft1, hard1) = current_core_limit();
    assert_eq!(soft1, 0, "daemon soft core limit must be zero");
    assert_eq!(hard1, hard0, "daemon hard core limit must be kept");
    let env = [("PATH".to_string(), DEFAULT_USER_PATH.to_string())].into_iter().collect();
    let dir = std::env::temp_dir().join(format!("thanksos-dm-core-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let out = dir.join("limits");
    let mut p = spawn_session_process(
        "/bin/sh",
        &["-c".into(), format!("ulimit -Sc > '{0}'; ulimit -Hc >> '{0}'", out.display())],
        &env,
        &SpawnOpts::default(),
    )
    .unwrap();
    assert!(p.wait_timeout(Duration::from_secs(5)).is_some_and(|s| s.success()));
    let got = fs::read_to_string(&out).unwrap();
    let fmt = |v: libc::rlim_t| if v == libc::RLIM_INFINITY { "unlimited".to_string() } else { (v / 512).to_string() };
    let fmt_k = |v: libc::rlim_t| if v == libc::RLIM_INFINITY { "unlimited".to_string() } else { (v / 1024).to_string() };
    let lines: Vec<&str> = got.lines().collect();
    assert!(lines[0] == fmt(soft0) || lines[0] == fmt_k(soft0), "session soft core {got:?} vs {soft0}");
    assert!(lines[1] == fmt(hard0) || lines[1] == fmt_k(hard0), "session hard core {got:?} vs {hard0}");
    let _ = fs::remove_dir_all(&dir);
    println!("CORE-OK");
}

/// Helper entry re-executed by the test above (no-op in a normal test run).
#[test]
fn merge_helper_probe() {
    let Ok(spec) = std::env::var("THANKSOS_DM_TEST_MERGE") else {
        return;
    };
    let (src, home) = spec.split_once('|').unwrap();
    std::env::set_var("HOME", home);
    let code = merge_xauthority_main(src, "3");
    assert_eq!(code, std::process::ExitCode::from(1));
}

fn scratch(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("thanksos-dm-sess-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn me() -> u32 {
    unsafe { libc::getuid() }
}

#[test]
fn test_runtime_env_is_filled_for_every_login() {
    use std::os::unix::fs::PermissionsExt;
    let run_user = scratch("rt");
    let uid = me();
    let dir = run_user.join(uid.to_string());
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let want = dir.to_string_lossy().into_owned();
    let bus = format!("unix:path={want}/bus");
    let get = |v: &[(String, String)], k: &str| env_get(v, k).map(str::to_string);

    // pam_systemd gave nothing (the old "2nd login" symptom): both are filled in.
    let mut v = vec![("XDG_SESSION_ID".to_string(), "7".to_string())];
    let notes = ensure_runtime_env(&mut v, uid, &run_user);
    assert_eq!(get(&v, "XDG_RUNTIME_DIR"), Some(want.clone()));
    assert_eq!(get(&v, "DBUS_SESSION_BUS_ADDRESS"), Some(bus.clone()));
    assert_eq!(notes.len(), 1);
    assert!(crate::worker::check_logind_registration(&v).is_ok());

    // A stale runtime dir / bus of another uid is replaced.
    let mut v = vec![
        ("XDG_RUNTIME_DIR".to_string(), format!("{}/120", run_user.display())),
        ("DBUS_SESSION_BUS_ADDRESS".to_string(), format!("unix:path={}/120/bus", run_user.display())),
    ];
    ensure_runtime_env(&mut v, uid, &run_user);
    assert_eq!(get(&v, "XDG_RUNTIME_DIR"), Some(want.clone()));
    assert_eq!(get(&v, "DBUS_SESSION_BUS_ADDRESS"), Some(bus.clone()));
    assert_eq!(v.iter().filter(|(k, _)| k == "XDG_RUNTIME_DIR").count(), 1);

    // Correct values stay untouched, a user-chosen bus elsewhere is kept.
    let mut v = vec![
        ("XDG_RUNTIME_DIR".to_string(), want.clone()),
        ("DBUS_SESSION_BUS_ADDRESS".to_string(), "unix:abstract=/tmp/custom".to_string()),
    ];
    assert!(ensure_runtime_env(&mut v, uid, &run_user).is_empty());
    assert_eq!(get(&v, "DBUS_SESSION_BUS_ADDRESS").as_deref(), Some("unix:abstract=/tmp/custom"));

    // Never invented: a missing, open, linked or foreign runtime dir changes nothing.
    let mut v = Vec::new();
    assert!(ensure_runtime_env(&mut v, uid.wrapping_add(1), &run_user).is_empty());
    assert!(v.is_empty());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ensure_runtime_env(&mut v, uid, &run_user).is_empty() && v.is_empty());
    fs::remove_dir(&dir).unwrap();
    std::os::unix::fs::symlink("/tmp", &dir).unwrap();
    assert!(ensure_runtime_env(&mut v, uid, &run_user).is_empty() && v.is_empty());
    assert!(crate::worker::check_logind_registration(&v).is_err());
    let _ = fs::remove_dir_all(&run_user);
}

#[test]
fn test_session_scope_names() {
    assert!(is_session_scope("/user.slice/user-1000.slice/session-3.scope"));
    assert!(is_session_scope("/user.slice/user-1000.slice/session-c2.scope"));
    assert!(!is_session_scope("/system.slice/thanksos-dm.service"));
    assert!(!is_session_scope("/user.slice/user-1000.slice/user@1000.service/app.slice"));
    assert!(!is_session_scope("/user.slice/user-1000.slice/session-.scope"));
    assert!(!is_session_scope("/user.slice/user-1000.slice/session-3/../x.scope"));
}

#[test]
fn test_leftover_keyring_daemons_only_in_own_scope_and_uid() {
    let root = scratch("cg");
    let proc_root = root.join("proc");
    let cg_root = root.join("cgroup");
    let scope = "/user.slice/user-1000.slice/session-5.scope";
    let other = "/user.slice/user-1000.slice/session-6.scope";
    let put = |pid: u32, comm: &str, cg: &str| {
        let d = proc_root.join(pid.to_string());
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
        fs::write(d.join("cgroup"), format!("0::{cg}\n")).unwrap();
    };
    put(100, "thanksos-dm", scope); // the worker itself
    put(101, "gnome-keyring-d", scope); // left by pam_gnome_keyring
    put(102, "tmux: server", scope); // lingering on purpose: never touched
    put(103, "gnome-keyring-d", other); // another login's keyring
    put(104, "gnome-keyring-d", scope); // listed, but moved away since
    fs::write(proc_root.join("104/cgroup"), format!("0::{other}\n")).unwrap();
    let procs = cg_root.join(scope.trim_start_matches('/'));
    fs::create_dir_all(&procs).unwrap();
    fs::write(procs.join("cgroup.procs"), "100\n101\n102\n104\n1\n").unwrap();

    let uid = me();
    assert_eq!(read_cgroup_path(&proc_root, 101).as_deref(), Some(scope));
    assert_eq!(leftover_secret_daemons(&proc_root, &cg_root, scope, uid, 100), vec![101]);
    // Another uid's process is never a match.
    assert!(leftover_secret_daemons(&proc_root, &cg_root, scope, uid.wrapping_add(1), 100).is_empty());
    // Outside a logind session scope (the daemon's own service): nothing at all.
    assert!(leftover_secret_daemons(&proc_root, &cg_root, "/system.slice/thanksos-dm.service", uid, 100).is_empty());
    let _ = fs::remove_dir_all(&root);
}
