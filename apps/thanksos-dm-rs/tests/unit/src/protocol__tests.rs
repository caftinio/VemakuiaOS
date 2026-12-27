// Tests moved from src/protocol.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

#[test]
fn test_send_all_fd_exits_cleanly_on_closed_peer_and_pollhup() {
    let (a, b) = UnixStream::pair().unwrap();
    drop(b);
    let err = send_all_fd(a.as_raw_fd(), b"hello", Duration::from_millis(500), None)
        .expect_err("write to closed peer must fail cleanly");
    assert!(matches!(
        err.kind(),
        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
    ));
}

#[test]
fn test_send_all_fd_respects_cumulative_deadline_and_stop_flag() {
    let (a, _b) = UnixStream::pair().unwrap();
    // Pre-set stop flag -> aborts immediately without blocking
    let stop = AtomicBool::new(true);
    let err = send_all_fd(
        a.as_raw_fd(),
        b"payload",
        Duration::from_secs(5),
        Some(&stop),
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);

    // Fill socket buffer so writes block, then verify cumulative deadline triggers promptly
    let huge = vec![0x41u8; 4 * 1024 * 1024];
    let t0 = Instant::now();
    let err = send_all_fd(a.as_raw_fd(), &huge, Duration::from_millis(120), None).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(t0.elapsed() < Duration::from_secs(2));
}

#[test]
fn test_frame_reader_leaves_no_secret_bytes_behind() {
    let (a, b) = UnixStream::pair().unwrap();
    let secret = "Pa55-word-that-must-vanish";
    let mut frames = Vec::new();
    // Enough frames to force several buffer growths.
    for i in 0..40 {
        let body = if i == 7 {
            format!(r#"{{"type":"respond","response":"{secret}","secret":true,"auth_id":7}}"#)
        } else {
            format!(r#"{{"type":"respond","response":"filler-{i:04}-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx","secret":false}}"#)
        };
        frames.extend_from_slice(&(body.len() as u32).to_be_bytes());
        frames.extend_from_slice(body.as_bytes());
    }
    use std::io::Write;
    (&a).write_all(&frames).unwrap();
    let mut fr = FrameReader::new();
    fr.read_available(b.as_raw_fd()).unwrap();
    let mut n = 0;
    while let Some(req) = fr.next_request().unwrap() {
        if let ClientRequest::Respond { response, auth_id, .. } = req {
            if n == 7 {
                assert_eq!(response.as_bytes(), secret.as_bytes());
                assert_eq!(auth_id, Some(7));
            }
        }
        n += 1;
    }
    assert_eq!(n, 40);
    let cap = fr.buf.capacity();
    // SAFETY: the whole allocation was initialized by earlier frames or is zeroed spare.
    let raw = unsafe { std::slice::from_raw_parts(fr.buf.as_ptr(), cap.min(frames.len())) };
    assert!(
        !raw.windows(secret.len()).any(|w| w == secret.as_bytes()),
        "secret left in the reader buffer"
    );
}

#[test]
fn test_frame_size_limits_server_512k_client_64k() {
    // Server can send > 64 KiB (up to 512 KiB)
    let (srv, cli) = UnixStream::pair().unwrap();
    let big_users: Vec<WireUser> = (0..1200)
        .map(|i| WireUser {
            name: format!("user_{i:04}"),
            display_name: format!("Test User Number {i:04}"),
            image: format!("/var/lib/AccountsService/icons/user_{i:04}"),
            session: "thanksos-rust".into(),
            logged_in: false,
            login_time: 1700000000 + i as u64,
        })
        .collect();
    let msg = ServerMessage::Users { users: big_users };
    let encoded_len = serde_json::to_vec(&msg).unwrap().len();
    assert!(encoded_len > MAX_CLIENT_FRAME_BYTES);
    assert!(encoded_len <= MAX_SERVER_FRAME_BYTES);

    let reader_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut cli = cli;
        let mut hdr = [0u8; 4];
        cli.read_exact(&mut hdr).unwrap();
        let len = u32::from_be_bytes(hdr) as usize;
        let mut buf = vec![0u8; len];
        cli.read_exact(&mut buf).unwrap();
        len
    });
    send_server_msg(srv.as_raw_fd(), &msg).expect("512 KiB server frame should succeed");
    assert_eq!(reader_handle.join().unwrap(), encoded_len);

    // Client reader strictly rejects frames > 64 KiB
    let mut fr = FrameReader::new();
    let bad_len = ((MAX_CLIENT_FRAME_BYTES + 1) as u32).to_be_bytes();
    fr.buf.extend_from_slice(&bad_len);
    assert!(fr.next_request().is_err());
}
