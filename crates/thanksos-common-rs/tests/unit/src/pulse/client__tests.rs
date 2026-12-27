// Tests moved from src/pulse/client.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn tests_never_reach_the_real_server() {
    assert_eq!(server_path("THANKSOS_PULSE_TEST_UNSET_VAR", true), None);
}

fn probe(vars: &[(&str, &str)], exe: &str, args: &[&str]) -> Probe {
    Probe {
        vars: vars.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect(),
        exe: Some(PathBuf::from(exe)),
        args: args.iter().map(OsString::from).collect(),
    }
}

#[test]
fn pulse_server_entries() {
    let parse = socket_from_pulse_server;
    assert_eq!(parse("tcp:host unix:/a/b"), Some(PathBuf::from("/a/b")));
    assert_eq!(parse("{abc}unix:/x"), Some(PathBuf::from("/x")));
    assert_eq!(parse("/y"), Some(PathBuf::from("/y")));
    assert_eq!(parse("tcp:host"), None);
    assert_eq!(parse("unix:relative"), None);

    // Only TCP servers named: no silent fall back to the local socket.
    let p = probe(&[("PULSE_SERVER", "tcp:host:4713"), ("XDG_RUNTIME_DIR", "/rt")], "/usr/bin/x", &[]);
    assert_eq!(real_server_path_in(&p), None);
    let p = probe(&[("PULSE_SERVER", "  "), ("XDG_RUNTIME_DIR", "/rt")], "/usr/bin/x", &[]);
    assert_eq!(real_server_path_in(&p), Some(PathBuf::from("/rt/pulse/native")));
    let p = probe(&[("PULSE_SERVER", "tcp:h {m}unix:/s")], "/usr/bin/x", &[]);
    assert_eq!(real_server_path_in(&p), Some(PathBuf::from("/s")));
}

#[test]
fn test_harnesses_are_recognised() {
    assert!(Probe::current().under_test(), "this very test binary");
    let app = "/usr/libexec/thanksos/thanksos-shell-bin";
    assert!(!probe(&[], app, &["thanksos-taskbar"]).under_test());
    assert!(probe(&[], "/w/target/debug/deps/thanksos_taskbar_rs-0123456789abcdef", &[]).under_test());
    assert!(probe(&[], "/w/target/release/deps/integration_taskbar-fedcba9876543210 (deleted)", &[]).under_test());
    let new_layout = "/w/target/debug/build/thanksos-common-rs/74e7fdebc4e045d4/out/thanksos_common_rs-74e7fdebc4e045d4";
    assert!(probe(&[], new_layout, &[]).under_test());
    assert!(!probe(&[], "/w/target/debug/build/x/0000000000000000/out/x-74e7fdebc4e045d4", &[]).under_test());
    assert!(!probe(&[], "/w/target/debug/deps/libfoo-12.so", &[]).under_test());
    assert!(!probe(&[], "/opt/deps-tool/x-0123456789abcdef", &[]).under_test());
    assert!(probe(&[], app, &["x", "--test-threads=1"]).under_test());
    assert!(probe(&[], app, &["x", "--nocapture"]).under_test());
    assert!(probe(&[("RUST_TEST_THREADS", "1")], app, &[]).under_test());
    assert!(probe(&[("THANKSOS_TEST_MODE", "1")], app, &[]).under_test());
    assert!(probe(&[("THANKSOS_HARNESS", "1")], app, &[]).under_test());
    assert!(!probe(&[("THANKSOS_TEST_MODE", "")], app, &[]).under_test());
    // The stand-in always wins, even in a test.
    let p = probe(&[("THANKSOS_X_PULSE", "unix:/tmp/s")], app, &[]);
    assert_eq!(server_path_in("THANKSOS_X_PULSE", false, &p), Some(PathBuf::from("/tmp/s")));
}

#[test]
fn stand_ins_never_get_the_real_cookie() {
    assert!(!sends_cookie(Path::new("/tmp/stand-in/native")));
    if let Some(real) = real_server_path_in(&Probe::current()) {
        assert!(!sends_cookie(&real), "not from a test either");
    }
}

#[test]
fn cookie_files_are_bounded_regular_files() {
    let d = super::super::fake::TestDir::new("cookie").unwrap();
    let good = d.path().join("cookie");
    std::fs::write(&good, [7u8; COOKIE_LEN]).unwrap();
    assert_eq!(read_cookie_file(&good), Some([7u8; COOKIE_LEN]));
    let short = d.path().join("short");
    std::fs::write(&short, [1u8; 10]).unwrap();
    assert_eq!(read_cookie_file(&short), None);
    let big = d.path().join("big");
    std::fs::write(&big, vec![1u8; 8192]).unwrap();
    assert_eq!(read_cookie_file(&big), None);
    let link = d.path().join("link");
    std::os::unix::fs::symlink(&good, &link).unwrap();
    assert_eq!(read_cookie_file(&link), None, "no symlinks");
    assert_eq!(read_cookie_file(Path::new("/dev/zero")), None, "no devices");
    let fifo = d.path().join("fifo");
    let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // SAFETY: valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let t = Instant::now();
    assert_eq!(read_cookie_file(&fifo), None, "no FIFOs, and no hang on one");
    assert!(t.elapsed() < Duration::from_secs(1));
}

/// A listener that completes the handshake, then runs `then` on the connection.
fn raw_server(
    d: &super::super::fake::TestDir,
    then: impl FnOnce(UnixStream) + Send + 'static,
) -> (PathBuf, std::thread::JoinHandle<()>) {
    let path = d.path().join("native");
    let l = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let h = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut rx = FrameBuf::new();
        let mut buf = [0u8; 4096];
        let mut seen = 0;
        while seen < 2 {
            let n = c.read(&mut buf).unwrap();
            rx.extend(&buf[..n]).unwrap();
            while let Some((_, p)) = rx.next_packet().unwrap() {
                let mut r = TagReader::new(&p);
                let (_, tag) = (r.u32().unwrap(), r.u32().unwrap());
                let mut w = TagWriter::command(cmd::REPLY, tag);
                w.u32(if tag == 0 { PROTOCOL_VERSION } else { 1 });
                c.write_all(&w.into_frame()).unwrap();
                seen += 1;
            }
        }
        then(c);
    });
    (path, h)
}

#[test]
fn a_flooding_server_cannot_hold_the_loop() {
    let d = super::super::fake::TestDir::new("flood").unwrap();
    let mut ev = TagWriter::command(cmd::SUBSCRIBE_EVENT, u32::MAX);
    ev.u32(0x10).u32(1);
    let frame = ev.into_frame();
    let flen = frame.len();
    let total = 2000;
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let (path, h) = raw_server(&d, move |mut c| {
        c.write_all(&frame.repeat(total)).unwrap();
        let _ = wait.recv();
    });
    let mut s = Session::connect(&path, "t", "t", 0).unwrap();
    let budget = 4096;
    let mut seen = 0;
    let mut calls = 0;
    while seen < total {
        let mut pfd = libc::pollfd { fd: s.fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        assert_eq!(unsafe { libc::poll(&mut pfd, 1, 2000) }, 1, "the rest wakes poll again");
        // Packets already buffered (for example from the handshake read) come out
        // with the first call, so the bound counts those bytes too.
        let buffered = s.core.rx.pending();
        let got = s.read_within(budget).unwrap();
        assert!(
            got.len() <= (buffered + budget) / flen + 1,
            "{} events in one call",
            got.len()
        );
        assert!(s.core.rx.pending() < flen, "everything read was decoded");
        seen += got.len();
        calls += 1;
    }
    assert_eq!(seen, total);
    // The socket can deliver several calls' worth at once, so the count of calls is not fixed;
    // the per-call bound above is what keeps a flooding server from holding the loop.
    assert!(calls > 0 && calls < total, "{calls} calls");
    done.send(()).unwrap();
    drop(s);
    h.join().unwrap();
}

#[test]
fn an_oversized_frame_is_refused_before_it_is_buffered() {
    let d = super::super::fake::TestDir::new("huge").unwrap();
    let (path, h) = raw_server(&d, |mut c| {
        let mut hdr = vec![0u8; crate::pulse::wire::HEADER_LEN];
        hdr[..4].copy_from_slice(&u32::MAX.to_be_bytes());
        let _ = c.write_all(&hdr);
        let _ = c.write_all(&[0u8; 4096]);
        std::thread::sleep(Duration::from_millis(300));
    });
    let mut s = Session::connect(&path, "t", "t", 0).unwrap();
    let err = s.wait_for(999, Duration::from_secs(2)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    h.join().unwrap();
}

#[test]
fn a_dribbling_server_cannot_stretch_the_handshake() {
    let d = super::super::fake::TestDir::new("dribble").unwrap();
    let path = d.path().join("native");
    let l = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let h = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        // A frame header announcing a reply, then one byte every 100 ms: each read is quick,
        // the whole never ends.
        let _ = c.write_all(&[0, 0, 1, 0]);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            if c.write_all(&[0]).is_err() {
                break;
            }
        }
    });
    let t = Instant::now();
    let err = Client::connect(&path, "t", "t").err().expect("must give up");
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(t.elapsed() < IO_TIMEOUT + Duration::from_millis(500), "{:?}", t.elapsed());
    h.join().unwrap();
}

#[test]
fn a_stuck_call_times_out_and_forgets_its_tags() {
    let d = super::super::fake::TestDir::new("stuck").unwrap();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let (path, h) = raw_server(&d, move |c| {
        // Never reads again: the client's write fills the socket buffer.
        let _ = wait.recv();
        drop(c);
    });
    let mut c = Client::connect(&path, "t", "t").unwrap();
    let many = vec![Request::SetSinkVolume(Target::Name("x".repeat(200)), vec![1; 32]); 20_000];
    let t = Instant::now();
    let err = c.call_many(&many).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(t.elapsed() < IO_TIMEOUT + Duration::from_millis(500));
    assert!(c.core.pending.is_empty(), "no tags left behind");
    assert!(c.core.out.is_empty());
    assert!(c.call(Request::ServerInfo).is_err(), "a half-written stream is closed");
    done.send(()).unwrap();
    h.join().unwrap();
}

#[test]
fn request_encodings_match_the_wire_layout() {
    let p = Request::MoveSinkInput(10, Target::Name("hp".into())).encode(3);
    let mut r = TagReader::new(p.payload());
    assert_eq!(r.u32(), Ok(cmd::MOVE_SINK_INPUT));
    assert_eq!(r.u32(), Ok(3));
    assert_eq!(r.u32(), Ok(10));
    assert_eq!(r.u32(), Ok(NO_INDEX));
    assert_eq!(r.string(), Ok(Some("hp".into())));
    assert!(r.eof());

    let p = Request::SetSinkInputVolume(4, vec![1, 2]).encode(9);
    let mut r = TagReader::new(p.payload());
    assert_eq!(r.u32(), Ok(cmd::SET_SINK_INPUT_VOLUME));
    assert_eq!(r.u32(), Ok(9));
    assert_eq!(r.u32(), Ok(4));
    assert_eq!(r.cvolume(), Ok(vec![1, 2]));
    assert!(r.eof());

    let p = Request::Sink(Target::Index(5)).encode(1);
    let mut r = TagReader::new(p.payload());
    assert_eq!(r.u32(), Ok(cmd::GET_SINK_INFO));
    r.u32().unwrap();
    assert_eq!(r.u32(), Ok(5));
    assert_eq!(r.string(), Ok(None));
    assert!(r.eof());
}
