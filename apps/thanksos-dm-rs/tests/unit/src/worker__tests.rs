// Tests moved from src/worker.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_datagram_roundtrip_json_and_secret() {
    let (a, b) = seqpacket_pair().unwrap();
    send_json(a.as_raw_fd(), &ToWorker::Cancel).unwrap();
    send_dgram_flags(a.as_raw_fd(), b'S', b"hunter2", false).unwrap();
    match recv_dgram(b.as_raw_fd(), true).unwrap() {
        Some(Dgram::Json(body)) => {
            assert!(matches!(
                serde_json::from_slice::<ToWorker>(&body).unwrap(),
                ToWorker::Cancel
            ))
        }
        _ => panic!("expected JSON datagram"),
    }
    match recv_dgram(b.as_raw_fd(), true).unwrap() {
        Some(Dgram::Secret(s)) => assert_eq!(s.as_bytes(), b"hunter2"),
        _ => panic!("expected secret datagram"),
    }
    assert!(recv_dgram(b.as_raw_fd(), true).unwrap().is_none());
    drop(a);
    let err = recv_dgram(b.as_raw_fd(), true).err().unwrap();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
}

/// The worker leads its own session and group: logind's SIGHUP/SIGTERM to a login scope
/// and any terminal hangup stay with the login, never the daemon.
#[test]
fn test_worker_runs_in_its_own_session() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("thanksos-dm-worker-sid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("worker-standin");
    std::fs::write(&exe, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let launch = WorkerLaunch { exe: Some(exe), sandbox_password: None };
    let begin = BeginAuth {
        service: "x".into(),
        user: None,
        interactive: false,
        tty: ":180".into(),
        xdisplay: ":180".into(),
    };
    let mut w = WorkerHandle::spawn(&launch, &begin, None).unwrap();
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", w.pid())).unwrap();
    // Fields after "(comm)": state ppid pgrp session …
    let rest: Vec<&str> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
    let (pgrp, sid): (i32, i32) = (rest[2].parse().unwrap(), rest[3].parse().unwrap());
    let me = unsafe { libc::getsid(0) };
    w.abort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(sid, w.pid(), "worker must be a session leader");
    assert_eq!(pgrp, w.pid());
    assert_ne!(sid, me);
}

#[test]
fn test_credential_failures_are_classified_by_pam_code_not_text() {
    use crate::pam::{PAM_MAXTRIES, PAM_USER_UNKNOWN};
    // Localized text, credential code: still a credential failure.
    assert!(PamFailure::new(PAM_AUTH_ERR, PamPhase::Authenticate, "Помилка автентифікації")
        .is_credential_failure());
    assert!(PamFailure::new(PAM_USER_UNKNOWN, PamPhase::Authenticate, "x").is_credential_failure());
    assert!(PamFailure::new(PAM_MAXTRIES, PamPhase::Authenticate, "x").is_credential_failure());
    // English "Authentication failure" text from another phase/code is NOT hidden.
    assert!(!PamFailure::new(13, PamPhase::AccountMgmt, "Authentication failure").is_credential_failure());
    assert!(!PamFailure::new(PAM_AUTH_ERR, PamPhase::AccountMgmt, "x").is_credential_failure());
    assert!(!PamFailure::new(20, PamPhase::ChangeExpiredAuthtok, "x").is_credential_failure());
}

#[test]
fn test_env_allow_prefix_and_logind_check() {
    let allow: Vec<String> = ["XDG_RUNTIME_DIR", "LANG", "LC_*"].iter().map(|s| s.to_string()).collect();
    assert!(env_allowed(&allow, "LANG"));
    assert!(env_allowed(&allow, "LC_TIME"));
    assert!(env_allowed(&allow, "XDG_RUNTIME_DIR"));
    assert!(!env_allowed(&allow, "LANGUAGE_X"));
    assert!(!env_allowed(&allow, "PATH"));
    let ok = vec![
        ("XDG_SESSION_ID".to_string(), "4".to_string()),
        ("XDG_RUNTIME_DIR".to_string(), "/run/user/1000".to_string()),
    ];
    assert!(check_logind_registration(&ok).is_ok());
    assert!(check_logind_registration(&ok[..1]).is_err());
    assert!(check_logind_registration(&[("XDG_SESSION_ID".into(), " ".into())]).is_err());
}

/// A worker that stops reading must never block the daemon: sends fail fast once the
/// queue is full, and a reply is only forwarded for an outstanding prompt.
#[test]
fn test_daemon_side_sends_never_block_and_one_reply_per_prompt() {
    let (daemon_end, _worker_end) = seqpacket_pair().unwrap();
    let mut full = false;
    let t0 = Instant::now();
    for _ in 0..100_000 {
        match send_json_flags(daemon_end.as_raw_fd(), &ToWorker::Cancel, true) {
            Ok(()) => {}
            Err(e) => {
                assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
                full = true;
                break;
            }
        }
    }
    assert!(full, "queue never filled");
    assert!(t0.elapsed() < Duration::from_secs(2));

    // A WorkerAuth with no prompt outstanding refuses to forward a response at all.
    let mut wa = WorkerAuth {
        worker: None,
        pending: VecDeque::new(),
        requested_user: String::new(),
        prompt_outstanding: false,
    };
    assert!(!wa.send_reply(ConvReply::Response(SecretString::new("x".into()))));
}

#[test]
fn test_session_spec_json_roundtrip() {
    let spec = SessionSpec {
        kind: SessionKind::User,
        user: DmUser {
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
        },
        program: "/etc/X11/Xsession".into(),
        args: vec!["/usr/bin/thanksos-sessiond --start".into()],
        pam_env: vec![("XDG_SESSION_CLASS".into(), "user".into())],
        env: vec![("DISPLAY".into(), ":0".into())],
        xdisplay: ":0".into(),
        display_num: 0,
        merge_xauthority: None,
        keep_fd: None,
        pam_env_allow: None,
    };
    let enc = serde_json::to_vec(&ToWorker::OpenSession(Box::new(spec))).unwrap();
    match serde_json::from_slice::<ToWorker>(&enc).unwrap() {
        ToWorker::OpenSession(s) => {
            assert_eq!(s.user.name, "alice");
            assert_eq!(s.kind, SessionKind::User);
        }
        _ => panic!(),
    }
}
