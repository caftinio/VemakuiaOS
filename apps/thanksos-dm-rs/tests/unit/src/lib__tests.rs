// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mk_passwd_root(tag: &str, passwd: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("thanksos-dm-guser-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("etc")).unwrap();
    fs::write(dir.join("etc/passwd"), passwd).unwrap();
    dir
}

#[test]
fn test_shell_words_quoting() {
    assert_eq!(shell_words("  /bin/x  -a b "), vec!["/bin/x", "-a", "b"]);
    assert_eq!(
        shell_words(r#"/usr/bin/hook "arg with space" 'single $X' a\ b"#),
        vec!["/usr/bin/hook", "arg with space", "single $X", "a b"]
    );
    assert_eq!(shell_words(r#""esc \" q" ''"#), vec!["esc \" q", ""]);
    assert!(shell_words("   ").is_empty());
}

#[test]
fn test_find_session_fallback_prefers_default_then_thanksos() {
    let mk = |k: &str| XSession {
        key: k.into(),
        name: k.into(),
        exec: k.into(),
        try_exec: String::new(),
        desktop_names: String::new(),
    };
    let s = vec![mk("lightdm-xsession"), mk("thanksos-rust"), mk("other-desktop")];
    assert_eq!(find_session(&s, "other-desktop", "thanksos-rust").unwrap().key, "other-desktop");
    assert_eq!(find_session(&s, "gone", "thanksos-rust").unwrap().key, "thanksos-rust");
    assert_eq!(find_session(&s, "gone", "also-gone").unwrap().key, "thanksos-rust");
    let s2 = vec![mk("lightdm-xsession")];
    assert_eq!(find_session(&s2, "", "").unwrap().key, "lightdm-xsession");
}

#[test]
fn test_resolve_greeter_user_rejects_root_nobody_and_uid0_gid0() {
    // Only root, nobody, and a human user exist -> MUST fail closed!
    let r1 = mk_passwd_root(
        "only-bad",
        "root:x:0:0:root:/root:/bin/bash\n\
         nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\n\
         alice:x:1000:1000:Alice:/home/alice:/bin/bash\n",
    );
    assert!(resolve_greeter_user(&r1, "_thanksos-dm").is_err());
    assert!(resolve_greeter_user(&r1, "root").is_err());
    assert!(resolve_greeter_user(&r1, "nobody").is_err());
    assert!(resolve_greeter_user(&r1, "alice").is_err());
    assert!(resolve_greeter_user(&r1, "").is_err());
    let _ = fs::remove_dir_all(&r1);

    // Dedicated names with uid==0 or gid==0 MUST be rejected!
    let r2 = mk_passwd_root(
        "zero-ids",
        "_thanksos-dm:x:0:125:Bad UID0:/var/lib/thanksos-dm:/usr/sbin/nologin\n\
         thanksos-dm:x:115:0:Bad GID0:/var/lib/thanksos-dm:/usr/sbin/nologin\n\
         lightdm:x:0:0:Bad Both:/var/lib/lightdm:/usr/sbin/nologin\n",
    );
    assert!(resolve_greeter_user(&r2, "_thanksos-dm").is_err());
    assert!(resolve_greeter_user(&r2, "thanksos-dm").is_err());
    assert!(resolve_greeter_user(&r2, "lightdm").is_err());
    let _ = fs::remove_dir_all(&r2);

    // Valid dedicated account passes, while explicit "root"/"nobody" STILL fail closed!
    let r3 = mk_passwd_root(
        "good",
        "root:x:0:0:root:/root:/bin/bash\n\
         nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\n\
         _thanksos-dm:x:115:125:THANKSOS DM::/usr/sbin/nologin\n\
         lightdm:x:116:126:LightDM:/var/lib/lightdm:/usr/sbin/nologin\n",
    );
    let u = resolve_greeter_user(&r3, "_thanksos-dm").unwrap();
    assert_eq!(u.name, "_thanksos-dm");
    assert_eq!(u.uid, 115);
    assert_eq!(u.gid, 125);
    assert_eq!(greeter_home_dir(&u), "/nonexistent");

    let u2 = resolve_greeter_user(&r3, "lightdm").unwrap();
    assert_eq!(u2.name, "lightdm");
    assert_eq!(greeter_home_dir(&u2), "/var/lib/lightdm");

    assert!(resolve_greeter_user(&r3, "root").is_err());
    assert!(resolve_greeter_user(&r3, "nobody").is_err());
    let _ = fs::remove_dir_all(&r3);
}

#[test]
fn test_pam_service_exists_rejects_paths() {
    let r = mk_passwd_root("pamsvc", "");
    fs::create_dir_all(r.join("etc/pam.d")).unwrap();
    fs::write(r.join("etc/pam.d/lightdm-greeter"), "").unwrap();
    assert!(pam_service_exists(&r, "lightdm-greeter"));
    assert!(!pam_service_exists(&r, "thanksos-dm-greeter"));
    assert!(!pam_service_exists(&r, "../pam.d/lightdm-greeter"));
    assert!(!pam_service_exists(&r, ""));
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn test_greeter_direct_stop_kills_entire_setsid_process_group() {
    let dir = env::temp_dir().join(format!("thanksos-dm-pgrp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let pid_file = dir.join("grandchild.pid");
    let script = format!("sleep 60 & echo $! > '{}'; wait", pid_file.display());
    let env = [("PATH".to_string(), session::DEFAULT_USER_PATH.to_string())]
        .into_iter()
        .collect();
    let p = session::spawn_session_process(
        "/bin/sh",
        &["-c".into(), script],
        &env,
        &SpawnOpts {
            die_with_parent: true,
            ..SpawnOpts::default()
        },
    )
    .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut gc_pid: libc::pid_t = 0;
    while std::time::Instant::now() < deadline {
        if let Ok(Ok(p)) = fs::read_to_string(&pid_file).map(|t| t.trim().parse::<libc::pid_t>()) {
            gc_pid = p;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(gc_pid > 1, "grandchild should have started");
    let gc_fd = supervise::PidFd::open(gc_pid).unwrap();
    GreeterProc::Direct(p).stop();
    assert!(gc_fd.wait_exit(Duration::from_secs(2)), "grandchild in greeter pgrp must be killed");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_shipped_pam_stacks_and_unit_keep_their_invariants() {
    let main = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/pam.d/thanksos-dm"));
    let auto = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/pam.d/thanksos-dm-autologin"));
    let greeter = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/pam.d/thanksos-dm-greeter"));
    let unit = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/systemd/thanksos-dm.service"));
    let pos = |hay: &str, needle: &str| hay.find(needle).unwrap_or_else(|| panic!("missing {needle:?}"));
    // Password login: distro auth/session stacks, keyring unlock, logind before keyring.
    pos(main, "@include common-auth");
    pos(main, "-auth  optional pam_gnome_keyring.so");
    assert!(pos(main, "@include common-session") < pos(main, "-session optional        pam_gnome_keyring.so auto_start"));
    pos(main, "@include common-password");
    // Autologin: no keyring modules (the user's own unlock flow owns the keyring).
    assert!(!auto.contains("pam_gnome_keyring"));
    pos(auto, "pam_succeed_if.so user != root");
    pos(auto, "password  required pam_deny.so");
    // Greeter: logind session, no real authentication.
    pos(greeter, "auth      required pam_permit.so");
    pos(greeter, "pam_systemd.so");
    // Unit: restarts go straight back (no OnFailure per restart), a crash loop trips the
    // start limit, giving up is terminal, the text login takes VT7 and is removed again by
    // a later good start; no tty1 conflict.
    for needle in [
        "Restart=always",
        "RestartMode=direct",
        "StartLimitIntervalSec=300",
        "StartLimitBurst=3",
        &format!("RestartPreventExitStatus={EXIT_GIVE_UP}"),
        "Conflicts=plymouth-quit.service getty@tty7.service",
        "OnFailure=plymouth-quit.service getty@tty7.service",
        "Alias=display-manager.service",
    ] {
        pos(unit, needle);
    }
    assert!(!unit.contains("getty@tty1"));
}

/// Every X server start in the display loop goes through the splash handoff: a start that
/// switched VTs while plymouth still owned the console would hang on the boot splash.
#[test]
fn test_every_display_start_releases_the_boot_splash_first() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = &src[src.find("fn run_daemon(").unwrap()..src.find("/// CLI entry point").unwrap()];
    let starts = body.matches("XServer::start(").count();
    let wrapped = body
        .matches("start_after_splash(&mut splash, || XServer::start(")
        .count();
    assert!(starts >= 2, "display loop starts: {starts}");
    assert_eq!(starts, wrapped, "an X server start skips the splash handoff");
    assert!(!body.contains("\"deactivate\""), "plymouth deactivate keeps the console in graphics mode");
}

#[test]
fn test_failure_tracker_resets_only_on_healthy_phases() {
    let mut t = FailureTracker::new();
    for _ in 1..MAX_CONSECUTIVE_FAILURES {
        assert!(!t.failed());
    }
    assert!(t.failed(), "the sixth consecutive failure gives up");
    t.healthy();
    assert_eq!(t.next_backoff(), Duration::from_secs(1));
    assert_eq!(t.next_backoff(), Duration::from_secs(2));
    assert_eq!(t.next_backoff(), Duration::from_secs(4));
    assert_eq!(t.next_backoff(), Duration::from_secs(5));
    assert_eq!(t.next_backoff(), Duration::from_secs(5));
    // Worst case to give up: the backoff sum stays well inside the unit's start-limit
    // interval, so the fallback trips in one daemon run.
    let total: u64 = (0..MAX_CONSECUTIVE_FAILURES)
        .scan(1u64, |b, _| {
            let d = *b;
            *b = (*b * 2).min(5);
            Some(d)
        })
        .sum();
    assert!(total < 60, "backoff sum {total}s");
}

#[test]
fn test_session_verdicts_count_early_abnormal_exits() {
    let r = |end, ran: Option<u64>| SessionReport {
        end,
        ran_for: ran.map(Duration::from_secs),
    };
    let crash = SessionEnd::Exited { code: 0, signal: 11 };
    let nonzero = SessionEnd::Exited { code: 1, signal: 0 };
    let clean = SessionEnd::Exited { code: 0, signal: 0 };
    assert_eq!(session_verdict(&r(crash.clone(), Some(1))), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(nonzero.clone(), Some(2))), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(clean.clone(), Some(1))), PhaseVerdict::Healthy);
    assert_eq!(session_verdict(&r(crash, Some(3600))), PhaseVerdict::Healthy);
    assert_eq!(session_verdict(&r(SessionEnd::XServerDied, Some(2))), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(SessionEnd::WorkerLost, None)), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(SessionEnd::Failed("x".into()), None)), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(clean, None)), PhaseVerdict::Failed);
    assert_eq!(session_verdict(&r(SessionEnd::Stopped, Some(1))), PhaseVerdict::Neutral);
}
