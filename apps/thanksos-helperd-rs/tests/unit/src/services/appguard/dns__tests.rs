// Tests moved from src/services/appguard/dns.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn varlink_frames_end_with_nul() {
    let f = frame("a.b.C", json!({"x": 1}), true);
    assert_eq!(f.last(), Some(&0));
    let v: Value = serde_json::from_slice(&f[..f.len() - 1]).unwrap();
    assert_eq!(v["method"], "a.b.C");
    assert_eq!(v["more"], true);
    let mut r = std::io::Cursor::new(b"{\"parameters\":{}}\0{\"x\":2}\0".to_vec());
    assert_eq!(read_reply(&mut r).unwrap().unwrap()["parameters"], json!({}));
    assert_eq!(read_reply(&mut r).unwrap().unwrap()["x"], 2);
    assert!(read_reply(&mut r).unwrap().is_none());
}

#[test]
fn answers_name_the_question_not_the_cname_target() {
    let v = json!({"parameters": {
        "state": "success",
        "question": [{"class": 1, "type": 1, "name": "www.example.org"}],
        "answer": [
            {"rr": {"key": {"class": 1, "type": 5, "name": "www.example.org"}, "name": "edge.cdn.net"}},
            {"rr": {"key": {"class": 1, "type": 1, "name": "edge.cdn.net"}, "address": [93, 184, 216, 34]}},
            {"rr": {"key": {"class": 1, "type": 28, "name": "edge.cdn.net"},
                    "address": [32, 1, 13, 184, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]}}
        ]}});
    let p = pairs(&v);
    assert_eq!(p.len(), 2);
    assert!(p.contains(&("93.184.216.34".parse().unwrap(), "www.example.org".into())));
    assert!(p.contains(&("2001:db8::1".parse().unwrap(), "www.example.org".into())));
}

#[test]
fn cache_dump_uses_the_record_names() {
    let v = json!({"parameters": {"dump": [{"ifindex": 2, "cache": [
        {"key": {"class": 1, "type": 1, "name": "a.test."}, "rrs": [{"rr": {"key": {"name": "a.test."}, "address": [10, 0, 0, 1]}}]},
        {"key": {"class": 1, "type": 1, "name": "b.test"}, "address": [10, 0, 0, 2]}
    ]}]}});
    let p = pairs(&v);
    assert!(p.contains(&("10.0.0.1".parse().unwrap(), "a.test".into())));
    assert!(p.contains(&("10.0.0.2".parse().unwrap(), "b.test".into())));
}

#[test]
fn names_cache_failures_for_a_while() {
    let mut n = Names::default();
    let ip: IpAddr = "1.1.1.1".parse().unwrap();
    assert!(n.wants_ptr(&ip));
    n.fail(ip);
    assert!(!n.wants_ptr(&ip));
    n.add(ip, "one.one.one.one".into());
    assert_eq!(n.get(&ip), Some("one.one.one.one"));
    assert!(!n.wants_ptr(&ip));
    assert_eq!(n.len(), 1);
}

#[test]
fn oversized_replies_are_refused() {
    let mut big = vec![b'x'; MAX_FRAME + 10];
    big.push(0);
    let mut r = std::io::Cursor::new(big);
    assert_eq!(read_reply(&mut r).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    let mut ok = std::io::Cursor::new(b"{\"a\":1}\0".to_vec());
    assert_eq!(read_reply(&mut ok).unwrap(), Some(json!({"a": 1})));
}

#[test]
fn a_slow_peer_cannot_stretch_a_call() {
    // A server that sends one byte every 100 ms and never ends its reply.
    let dir = std::env::temp_dir().join(format!("thanksos-dns-slow-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("s");
    let _ = std::fs::remove_file(&sock);
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let t = std::thread::spawn(move || {
        if let Ok((mut c, _)) = l.accept() {
            for _ in 0..30 {
                if c.write_all(b" ").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
    let t0 = Instant::now();
    let r = call(&sock, "x", json!({}), Duration::from_millis(500));
    assert!(r.is_err());
    assert!(t0.elapsed() < Duration::from_millis(1500), "{:?}", t0.elapsed());
    let _ = t.join();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_sockets_fail_quietly() {
    assert!(dump_cache(Path::new("/nonexistent/varlink")).is_empty());
    assert!(reverse(Path::new("/nonexistent/varlink"), "1.2.3.4".parse().unwrap()).is_none());
    assert!(Subscription::open(Path::new("/nonexistent/varlink")).is_err());
}
