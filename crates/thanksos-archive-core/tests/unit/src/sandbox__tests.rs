// Tests moved from src/sandbox.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;

/// Runs in a child copy of the test binary (see the test below), never in the harness.
#[test]
fn child_side() {
    let Some(dir) = std::env::var_os("THANKSOS_LANDLOCK_CHILD") else { return };
    let dir = Path::new(&dir);
    let allowed = dir.join("allowed");
    let input = dir.join("input.txt");
    // Things to try once confined, set up before.
    let abstract_name = format!("thanksos-landlock-test-{}", std::process::id());
    let abs = {
        use std::os::linux::net::SocketAddrExt;
        let a = std::os::unix::net::SocketAddr::from_abstract_name(abstract_name.as_bytes()).unwrap();
        std::os::unix::net::UnixListener::bind_addr(&a).unwrap()
    };
    let path_sock = dir.join("sock");
    let _ps = std::os::unix::net::UnixListener::bind(&path_sock).unwrap();
    let dfd = fs::File::open(&allowed).unwrap();
    use std::os::fd::AsRawFd;
    let st = confine(&[&input, dir], &[dfd.as_raw_fd()]).unwrap();
    assert!(matches!(st, Status::Enforced(_)));
    fs::write(allowed.join("ok.txt"), "x").expect("write inside");
    fs::create_dir(allowed.join("sub")).expect("mkdir inside");
    assert_eq!(fs::read_to_string(&input).unwrap(), "in");
    let e = fs::write(dir.join("outside.txt"), "x").unwrap_err();
    assert_eq!(e.raw_os_error(), Some(libc::EACCES), "{e}");
    // Nothing written may be run, and readable data may not be run either.
    let e = std::process::Command::new(allowed.join("tool")).status().unwrap_err();
    assert_eq!(e.raw_os_error(), Some(libc::EACCES), "exec from the write folder: {e}");
    let e = std::process::Command::new(dir.join("tool")).status().unwrap_err();
    assert_eq!(e.raw_os_error(), Some(libc::EACCES), "exec from a read folder: {e}");
    assert!(std::process::Command::new("/usr/bin/true").status().unwrap().success(), "system programs still run");
    let abi = abi_version();
    if abi >= 4 {
        let e = std::net::TcpStream::connect("127.0.0.1:9").unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EACCES), "{e}");
    }
    if abi >= 6 {
        use std::os::linux::net::SocketAddrExt;
        let a = std::os::unix::net::SocketAddr::from_abstract_name(abstract_name.as_bytes()).unwrap();
        let e = std::os::unix::net::UnixStream::connect_addr(&a).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EPERM), "abstract socket: {e}");
        // SAFETY: signal 0 only checks permission.
        let r = unsafe { libc::kill(libc::getppid(), 0) };
        assert_eq!((r, io::Error::last_os_error().raw_os_error()), (-1, Some(libc::EPERM)), "signal outside");
    }
    if abi >= 9 {
        let e = std::os::unix::net::UnixStream::connect(&path_sock).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EACCES), "pathname socket: {e}");
    }
    if abi >= 10 {
        let sent = std::net::UdpSocket::bind("127.0.0.1:0").and_then(|s| s.send_to(b"x", "127.0.0.1:9"));
        assert!(sent.is_err(), "UDP must be refused");
    }
    drop(abs);
    println!("CHILD-CHECKS-DONE");
}

#[test]
fn confinement_blocks_writes_exec_and_ipc_outside() {
    eprintln!("landlock abi {}", abi_version());
    if abi_version() == 0 {
        return;
    }
    let dir = std::env::temp_dir().join(format!("thanksos-arc-landlock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("allowed")).unwrap();
    fs::write(dir.join("input.txt"), "in").unwrap();
    fs::write(dir.join("secret.txt"), "s").unwrap();
    for p in [dir.join("tool"), dir.join("allowed/tool")] {
        fs::copy("/usr/bin/true", &p).unwrap();
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sandbox::tests::child_side", "--test-threads=1", "--nocapture"])
        .env("THANKSOS_LANDLOCK_CHILD", &dir)
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{text}");
    assert!(text.contains("CHILD-CHECKS-DONE") && text.contains("1 passed"), "{text}");
    assert!(dir.join("allowed/ok.txt").is_file());
    assert!(!dir.join("outside.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}
