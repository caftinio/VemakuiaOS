// Tests moved from src/snap.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::io::Read;
use std::os::unix::net::UnixListener;

#[test]
fn test_default_snap_socket_format() {
    use std::os::unix::fs::PermissionsExt;
    let uid = unsafe { libc::geteuid() };
    let dir = std::env::temp_dir().join(format!("thanksos-eg-rt-{uid}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let s = default_snap_socket_with(":470.0", Some(dir.to_str().unwrap()), uid);
    assert_eq!(s, format!("{}/thanksos-alttab:470.sock", dir.display()));
    // Without a private runtime dir, Snap Assist IPC is disabled (never /tmp).
    assert_eq!(default_snap_socket_with(":470.0", None, uid), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_send_unix_nonblock_missing_and_bogus_paths() {
    assert!(!send_unix_nonblock("/nonexistent-thanksos-eg/x.sock", b"x\n"));
    assert!(!send_unix_nonblock("", b"x\n"));
    // Path longer than sun_path whose parent does not exist: clean false, no fd leak/panic.
    let long = format!("/nonexistent-thanksos-eg/{}/x.sock", "d".repeat(200));
    assert!(!send_unix_nonblock(&long, b"x\n"));
}

#[test]
fn test_seen_area_ring_wraps_without_panic() {
    let mut s = SnapAssist {
        enabled: true,
        sock_path: String::new(),
        seen: [(0, None); 128],
        seen_next: 0,
        candidate: None,
        check_ms: 0.0,
    };
    for w in 1..=300u32 {
        assert_eq!(s.seen_area(w, Some(TileArea::Left), true), None);
    }
    assert_eq!(s.seen_area(300, None, false), Some(TileArea::Left));
    assert!(!s.send_line("snap 1 left 0 0 1 1\n", 0));
}

#[test]
fn test_send_unix_nonblock_roundtrip() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-eg-snaptest-{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("thanksos-alttab:470.sock");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).expect("bind unix sock");

    let msg = "snap 12345 left 0 0 3840 2068\n";
    assert!(send_unix_nonblock(sock.to_str().unwrap(), msg.as_bytes()));

    let (mut stream, _) = listener.accept().expect("accept");
    let mut buf = String::new();
    stream.read_to_string(&mut buf).expect("read");
    assert_eq!(buf, msg);

    let _ = std::fs::remove_file(&sock);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn test_default_snap_socket_requires_0700_and_never_uses_tmp() {
    use std::os::unix::fs::PermissionsExt;

    let uid = unsafe { libc::geteuid() };
    let base = std::env::temp_dir().join(format!("thanksos-eg-rtcheck-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let priv_dir = base.join("priv");
    let wide_dir = base.join("wide");
    std::fs::create_dir_all(&priv_dir).unwrap();
    std::fs::create_dir_all(&wide_dir).unwrap();
    std::fs::set_permissions(&priv_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&wide_dir, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Private 0700 XDG_RUNTIME_DIR is accepted.
    let ok_sock = default_snap_socket_with(":470.0", priv_dir.to_str(), uid);
    assert_eq!(ok_sock, format!("{}/thanksos-alttab:470.sock", priv_dir.display()));

    // World/group-readable dir (or `/tmp`) is rejected; fallback never uses `/tmp`.
    let wide_sock = default_snap_socket_with(":470.0", wide_dir.to_str(), uid);
    assert!(!wide_sock.starts_with("/tmp/"), "must never fall back to /tmp: {wide_sock}");
    assert!(
        wide_sock.is_empty() || wide_sock == format!("/run/user/{uid}/thanksos-alttab:470.sock"),
        "unexpected fallback: {wide_sock}"
    );

    let tmp_sock = default_snap_socket_with(":470.0", Some("/tmp"), uid);
    assert!(!tmp_sock.starts_with("/tmp/"), "must reject /tmp: {tmp_sock}");

    let missing_sock = default_snap_socket_with(":470.0", None, uid);
    assert!(!missing_sock.starts_with("/tmp/"), "must never fall back to /tmp: {missing_sock}");

    // Impossible UID has no `/run/user/<uid>` -> returns empty string (disabled) instead of `/tmp`.
    let no_uid_sock = default_snap_socket_with(":470.0", None, u32::MAX - 1);
    assert_eq!(no_uid_sock, "");

    let _ = std::fs::remove_dir_all(&base);
}
