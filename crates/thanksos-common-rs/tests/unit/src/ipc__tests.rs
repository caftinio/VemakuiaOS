// Tests moved from src/ipc.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-ipc-{}-{}-{}",
        name,
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_instance_lock_and_lock_pid() {
    let dir = temp_dir("lock");
    let lp = dir.join("app.lock");

    assert_eq!(lock_pid_at(&lp), None);
    let guard = InstanceLock::acquire_at(&lp, Duration::from_millis(20))
        .unwrap()
        .expect("first lock succeeds");
    assert_eq!(lock_pid_at(&lp), Some(std::process::id()));

    // Second acquisition while held returns None immediately (OFD mark set).
    let second = InstanceLock::acquire_at(&lp, Duration::from_millis(20)).unwrap();
    assert!(second.is_none());

    drop(guard);
    assert_eq!(lock_pid_at(&lp), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_line_server_ping_custom_and_long_path() {
    // Create a deep directory path > 115 bytes to verify ReachPath works.
    let base = temp_dir("sock");
    let deep = base
        .join("aaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .join("bbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        .join("cccccccccccccccccccccccccccc");
    fs::create_dir_all(&deep).unwrap();
    let sock = deep.join("srv.sock");
    assert!(sock.as_os_str().as_bytes().len() > SUN_PATH_MAX);

    let mut server = LineServer::bind(&sock).unwrap().expect("bound");

    let sock_clone = sock.clone();
    let client = std::thread::spawn(move || {
        let r1 = ask(&sock_clone, PING, Duration::from_secs(2));
        let r2 = ask(&sock_clone, "ECHO hello", Duration::from_secs(2));
        (r1, r2)
    });

    let start = Instant::now();
    let mut count = 0;
    while count < 2 && start.elapsed() < Duration::from_secs(2) {
        if server.poll_once(|line, pid| {
            assert_eq!(pid, std::process::id());
            line.strip_prefix("ECHO ").map(|rest| format!("OK {rest}"))
        }) {
            count += 1;
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    let (r1, r2) = client.join().unwrap();
    assert_eq!(r1, AskResult::Reply(PONG.to_string()));
    assert_eq!(r2, AskResult::Reply("OK hello".to_string()));

    drop(server);
    assert!(!sock.exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_ipc_security_lock_nofollow_socket_0600_and_max_clients() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("sec");
    let real_target = dir.join("real.lock");
    fs::write(&real_target, b"").unwrap();
    let sym_lock = dir.join("sym.lock");
    symlink(&real_target, &sym_lock).unwrap();
    assert!(InstanceLock::acquire_at(&sym_lock, Duration::from_millis(5)).is_err());

    let lp = dir.join("owned.lock");
    let _guard = InstanceLock::acquire_at(&lp, Duration::from_millis(5))
        .unwrap()
        .unwrap();
    let lmode = fs::symlink_metadata(&lp).unwrap().permissions().mode() & 0o777;
    assert_eq!(lmode, 0o600);

    let sock = dir.join("srv.sock");
    let mut server = LineServer::bind(&sock).unwrap().unwrap();
    let smode = fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(smode, 0o600);

    // Hold MAX_CLIENTS + 2 simultaneous connections; server must stay capped at MAX_CLIENTS.
    let mut held = Vec::new();
    for _ in 0..(MAX_CLIENTS + 4) {
        if let Ok(s) = UnixStream::connect(&sock) {
            held.push(s);
        }
    }
    server.poll_once(|_, _| None);
    assert!(server.client_fds().len() <= MAX_CLIENTS);
    drop(held);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_peer_is_automation_fail_closed() {
    let dir = temp_dir("peer_auto");
    // pid <= 1 fails closed.
    assert!(peer_is_automation_in(&dir, 0, 500));
    assert!(peer_is_automation_in(&dir, 1, 500));
    // Missing / unreadable /proc/<pid>/environ fails closed.
    assert!(peer_is_automation_in(&dir, 100, 500));

    // Clean peer whose parent is daemon (500) -> not automation.
    let p100 = dir.join("100");
    fs::create_dir_all(&p100).unwrap();
    fs::write(p100.join("comm"), "thanksos-cli\n").unwrap();
    fs::write(p100.join("environ"), b"HOME=/home/user\0THANKSOS_AUTOMATION=0\0").unwrap();
    fs::write(p100.join("stat"), "100 (thanksos-cli) S 500 100 100 0 -1\n").unwrap();
    assert!(!peer_is_automation_in(&dir, 100, 500));

    // Peer with a built-in agent-session env var -> automation.
    let p101 = dir.join("101");
    fs::create_dir_all(&p101).unwrap();
    fs::write(p101.join("comm"), "cli\n").unwrap();
    fs::write(p101.join("environ"), b"HOME=/home/user\0CLAUDECODE=1\0").unwrap();
    fs::write(p101.join("stat"), "101 (cli) S 500 101 101 0 -1\n").unwrap();
    assert!(peer_is_automation_in(&dir, 101, 500));

    // Clean child of automation parent -> automation.
    let p102 = dir.join("102");
    fs::create_dir_all(&p102).unwrap();
    fs::write(p102.join("comm"), "sub\n").unwrap();
    fs::write(p102.join("environ"), b"HOME=/home/user\0").unwrap();
    fs::write(p102.join("stat"), "102 (sub) S 101 102 102 0 -1\n").unwrap();
    assert!(peer_is_automation_in(&dir, 102, 500));

    // Clean peer whose ancestor is root-owned display manager (unreadable environ) -> not automation.
    let p200 = dir.join("200");
    fs::create_dir_all(&p200).unwrap();
    fs::write(p200.join("comm"), "lightdm\n").unwrap();
    fs::write(p200.join("status"), "Name:\tlightdm\nUid:\t0\t0\t0\t0\n").unwrap();
    fs::write(p200.join("stat"), "200 (lightdm) S 1 200 200 0 -1\n").unwrap();
    let p201 = dir.join("201");
    fs::create_dir_all(&p201).unwrap();
    fs::write(p201.join("comm"), "xterm\n").unwrap();
    fs::write(p201.join("environ"), b"DISPLAY=:0\0").unwrap();
    fs::write(p201.join("stat"), "201 (xterm) S 200 201 201 0 -1\n").unwrap();
    assert!(!peer_is_automation_in(&dir, 201, 500));

    // Clean peer whose same-UID ancestor has missing/unreadable environ -> fails closed.
    let p300 = dir.join("300");
    fs::create_dir_all(&p300).unwrap();
    fs::write(p300.join("comm"), "helper\n").unwrap();
    fs::write(p300.join("status"), "Name:\thelper\nUid:\t1000\t1000\t1000\t1000\n").unwrap();
    fs::write(p300.join("stat"), "300 (helper) S 1 300 300 0 -1\n").unwrap();
    let p301 = dir.join("301");
    fs::create_dir_all(&p301).unwrap();
    fs::write(p301.join("comm"), "child\n").unwrap();
    fs::write(p301.join("environ"), b"DISPLAY=:0\0").unwrap();
    fs::write(p301.join("stat"), "301 (child) S 300 301 301 0 -1\n").unwrap();
    assert!(peer_is_automation_in(&dir, 301, 500));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn user_service_manager_needs_comm_ppid_and_cmdline() {
    let dir = temp_dir("user_systemd");
    let mk = |pid: u32, comm: &str, ppid: u32, cmdline: &[u8]| {
        let d = dir.join(pid.to_string());
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("stat"), format!("{pid} ({comm}) S {ppid} {pid} {pid} 0 -1\n")).unwrap();
        fs::write(d.join("cmdline"), cmdline).unwrap();
        d
    };
    assert!(is_user_service_manager_in(&mk(10, "systemd", 1, b"/usr/lib/systemd/systemd\0--user\0")));
    assert!(is_user_service_manager_in(&mk(11, "systemd", 1, b"/lib/systemd/systemd\0--user\0")));
    // The system instance, a renamed process, a non-init parent, or a lookalike path: no.
    assert!(!is_user_service_manager_in(&mk(12, "systemd", 1, b"/usr/lib/systemd/systemd\0--system\0")));
    assert!(!is_user_service_manager_in(&mk(13, "systemd", 1, b"/tmp/systemd\0--user\0")));
    assert!(!is_user_service_manager_in(&mk(14, "systemd", 77, b"/usr/lib/systemd/systemd\0--user\0")));
    assert!(!is_user_service_manager_in(&mk(15, "bash", 1, b"/usr/lib/systemd/systemd\0--user\0")));
    assert!(!is_user_service_manager_in(&mk(16, "systemd", 1, b"/usr/lib/systemd/systemd\0")));
    assert!(!is_user_service_manager_in(&dir.join("404")), "missing process");

    // Spoofed `comm == "systemd"` ancestor under an automation parent MUST NOT stop the walk.
    let p400 = dir.join("400");
    fs::create_dir_all(&p400).unwrap();
    fs::write(p400.join("comm"), "agent\n").unwrap();
    fs::write(p400.join("environ"), b"CLAUDECODE=1\0").unwrap();
    fs::write(p400.join("stat"), "400 (agent) S 1 400 400 0 -1\n").unwrap();

    let p401 = dir.join("401");
    fs::create_dir_all(&p401).unwrap();
    fs::write(p401.join("comm"), "systemd\n").unwrap();
    fs::write(p401.join("cmdline"), b"/tmp/spoofed\0").unwrap();
    fs::write(p401.join("environ"), b"HOME=/home/user\0").unwrap();
    fs::write(p401.join("stat"), "401 (systemd) S 400 401 401 0 -1\n").unwrap();

    let p402 = dir.join("402");
    fs::create_dir_all(&p402).unwrap();
    fs::write(p402.join("comm"), "cli\n").unwrap();
    fs::write(p402.join("environ"), b"HOME=/home/user\0").unwrap();
    fs::write(p402.join("stat"), "402 (cli) S 401 402 402 0 -1\n").unwrap();
    assert!(peer_is_automation_in(&dir, 402, 500));

    // Genuine `systemd --user` (ppid 1 + real binary + --user) stops the walk cleanly.
    let p501 = dir.join("501");
    fs::create_dir_all(&p501).unwrap();
    fs::write(p501.join("comm"), "cli\n").unwrap();
    fs::write(p501.join("environ"), b"HOME=/home/user\0").unwrap();
    fs::write(p501.join("stat"), "501 (cli) S 10 501 501 0 -1\n").unwrap();
    assert!(!peer_is_automation_in(&dir, 501, 500));

    let _ = fs::remove_dir_all(&dir);
}
