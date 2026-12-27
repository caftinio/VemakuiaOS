// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_local_path_from_uri() {
    assert_eq!(
        local_path_from_uri("file:///tmp/hello%20world/test%231.txt").as_deref(),
        Some("/tmp/hello world/test#1.txt")
    );
    assert_eq!(
        local_path_from_uri("file://localhost/tmp/a%20b").as_deref(),
        Some("/tmp/a b")
    );
    assert_eq!(local_path_from_uri("/var/log").as_deref(), Some("/var/log"));
    assert_eq!(local_path_from_uri("smb://server/share"), None);
    assert_eq!(local_path_from_uri("trash:///"), None);
    assert_eq!(local_path_from_uri(""), None);
}

#[test]
fn test_percent_encode_component() {
    assert_eq!(percent_encode_component("Office Laser"), "Office%20Laser");
    assert_eq!(percent_encode_component("Lab_Pro-400.1~"), "Lab_Pro-400.1~");
    assert_eq!(percent_encode_component(""), "");
    assert_eq!(percent_encode_component("ü"), "%C3%BC");
    assert_eq!(percent_encode_component("a/b?c#d"), "a%2Fb%3Fc%23d");
}

#[test]
fn test_percent_decode_malformed_never_panics() {
    assert_eq!(percent_decode("%"), "%");
    assert_eq!(percent_decode("%2"), "%2");
    assert_eq!(percent_decode("a%zzb"), "a%zzb");
    assert_eq!(percent_decode("%20"), " ");
    // Invalid UTF-8 after decoding is replaced, never a panic
    assert_eq!(percent_decode("%FF%FE"), "\u{FFFD}\u{FFFD}");
    assert_eq!(local_path_from_uri("file://"), None);
    assert_eq!(local_path_from_uri("file:"), None);
    assert_eq!(local_path_from_uri("file://otherhost/etc"), None);
}

#[test]
fn test_environ_is_automation_gate() {
    assert!(!environ_is_automation(b""));
    assert!(!environ_is_automation(b"HOME=/tmp\0PATH=/bin\0"));
    assert!(environ_is_automation(b"HOME=/tmp\0CLAUDECODE=1\0"));
    assert!(environ_is_automation(b"THANKSOS_AUTOMATION=yes\0"));
    // Empty values do not mark a session
    assert!(!environ_is_automation(b"CLAUDECODE=\0"));
    // Explicit opt-in overrides the gate, in any order
    assert!(!environ_is_automation(b"CLAUDECODE=1\0THANKSOS_ALLOW_AUTOMATION_WRITE=1\0"));
    assert!(!environ_is_automation(b"THANKSOS_ALLOW_AUTOMATION_WRITE=1\0CLAUDECODE=1"));
    // Garbage without '=' is ignored
    assert!(!environ_is_automation(b"\xff\xfe\0==\0"));
    // Fail closed on unknown pids
    assert!(peer_is_automation(0));
    assert!(peer_is_automation(999_999_999));
}

#[test]
fn test_signal_rules_build() {
    let r = signal_rule(
        None,
        "org.freedesktop.login1.Manager",
        "PrepareForSleep",
        Some("/org/freedesktop/login1"),
        None,
    )
    .expect("rule");
    let txt = r.to_string();
    assert!(txt.contains("type='signal'"));
    assert!(txt.contains("member='PrepareForSleep'"));
    let n = name_owner_rule("org.freedesktop.Avahi").expect("rule");
    assert!(n.to_string().contains("arg0='org.freedesktop.Avahi'"));
    // Invalid names are refused instead of panicking
    assert!(signal_rule(None, "not an iface", "X", None, None).is_none());
    assert!(signal_rule(None, "a.b", "M", Some("relative/path"), None).is_none());
}

#[test]
fn test_merged_streams_round_robin_and_drop_on_error() {
    use futures_lite::stream;
    let a = stream::iter(vec![Ok::<i32, ()>(1), Ok(2), Ok(3)]);
    let b = stream::iter(vec![Ok::<i32, ()>(10), Err(()), Ok(99)]);
    let c = stream::iter(Vec::<Result<i32, ()>>::new());
    let got = zbus::block_on(async move {
        let mut m = MergedStreams::new(vec![
            Box::pin(a) as std::pin::Pin<Box<dyn futures_lite::Stream<Item = _>>>,
            Box::pin(b),
            Box::pin(c),
        ]);
        let mut out = Vec::new();
        while let Some(v) = m.next_ok().await {
            out.push(v);
        }
        assert!(m.into_streams().is_empty());
        out
    });
    // Fair interleave; `b` is dropped at its error (99 never arrives), `c` ends at once.
    assert_eq!(got, vec![1, 10, 2, 3]);
}

#[test]
fn test_unix_socket_of_address() {
    use zbus::address::transport::UnixSocket;
    assert_eq!(
        unix_socket_of_address("unix:path=/run/user/1000/bus"),
        Some(UnixSocket::File(PathBuf::from("/run/user/1000/bus")))
    );
    assert_eq!(
        unix_socket_of_address(" unix:path=/tmp/sock,guid=0123456789abcdef0123456789abcdef "),
        Some(UnixSocket::File(PathBuf::from("/tmp/sock")))
    );
    assert_eq!(
        unix_socket_of_address("unix:abstract=/tmp/dbus-x"),
        Some(UnixSocket::Abstract("/tmp/dbus-x".into()))
    );
    // Everything else falls back to zbus' own resolution.
    assert_eq!(unix_socket_of_address("tcp:host=127.0.0.1,port=1"), None);
    assert_eq!(unix_socket_of_address("unix:tmpdir=/tmp"), None);
    assert_eq!(unix_socket_of_address("unix:path=/a;unix:path=/b"), None);
    assert_eq!(unix_socket_of_address("garbage"), None);
    assert_eq!(unix_socket_of_address(""), None);
    assert!(system_bus_address().starts_with("unix:") || env::var("DBUS_SYSTEM_BUS_ADDRESS").is_ok());
}

/// Count this process's threads whose name is exactly `name`.
fn threads_named(name: &str) -> usize {
    fs::read_dir("/proc/self/task")
        .map(|d| {
            d.flatten()
                .filter(|e| {
                    fs::read_to_string(e.path().join("comm"))
                        .map(|c| c.trim_end() == name)
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

/// Wait up to `ms` for `name` to have exactly `want` threads, then report the count.
/// A new thread sets its name (comm) shortly after spawn returns, so poll for it.
fn wait_threads_named(name: &str, want: usize, ms: u64) -> usize {
    let mut n = 0;
    for _ in 0..(ms / 10) {
        n = threads_named(name);
        if n == want {
            return n;
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }
    n
}

#[test]
fn test_signal_fanin_uses_one_thread_for_many_rules() {
    // Private throw-away bus on its own socket (never the real session/system bus).
    let Some(daemon) = which_exe("dbus-daemon") else {
        eprintln!("dbus-daemon missing; NOT TESTED");
        return;
    };
    let dir = env::temp_dir().join(format!("thanksos-fanin-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let sock = dir.join("bus");
    let addr = format!("unix:path={}", sock.display());
    let conf = dir.join("bus.conf");
    let _ = fs::write(
        &conf,
        format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><type>session</type><listen>{addr}</listen>\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>\n"
        ),
    );
    let mut child = std::process::Command::new(daemon)
        .arg(format!("--config-file={}", conf.display()))
        .arg("--nofork")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn private dbus-daemon");
    let mut conn = None;
    for _ in 0..100 {
        if sock.exists() {
            if let Ok(c) = connect_address(&addr) {
                conn = Some(c);
                break;
            }
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    let conn = conn.expect("connect to private bus");
    let rules: Vec<_> = (0..9)
        .map(|i| {
            signal_rule(
                None,
                "io.github.thanksos.FaninTest",
                &format!("Ping{i}"),
                Some("/io/github/thanksos/FaninTest"),
                None,
            )
        })
        .collect();
    let rx = spawn_signal_fanin(&conn, rules, "fanin9t").expect("subscribed");
    assert_eq!(wait_threads_named("fanin9t-signals", 1, 2000), 1, "one thread for all 9 rules");
    // The pool-free connect never started zbus' immortal 500 ms `blocking-N` pool thread.
    assert_eq!(threads_named("blocking-1"), 0, "no blocking pool thread");
    // Unrelated signal (no rule matches) must not arrive; matching ones from any rule do.
    for member in ["Unrelated", "Ping0", "Ping8", "Ping4"] {
        conn.emit_signal(
            None::<&str>,
            "/io/github/thanksos/FaninTest",
            "io.github.thanksos.FaninTest",
            member,
            &(),
        )
        .expect("emit");
    }
    let mut got = Vec::new();
    for _ in 0..3 {
        let m = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("signal");
        got.push(m.header().member().map(|m| m.to_string()).unwrap_or_default());
    }
    got.sort();
    assert_eq!(got, vec!["Ping0", "Ping4", "Ping8"]);
    assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err());
    // Bus gone -> the single thread ends and the channel closes.
    let pid = child.id() as libc::pid_t;
    // SAFETY: plain kill(2) of our own child by pid.
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let _ = child.wait();
    drop(conn);
    assert!(matches!(
        rx.recv_timeout(std::time::Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_clean_wire_field() {
    assert_eq!(clean_wire_field("a\tb\nc\rd"), "a b c d");
}

#[test]
fn test_proc_helpers_self() {
    let me = std::process::id();
    assert!(proc_alive(me));
    assert!(!proc_alive(0));
    assert!(!proc_alive(999_999_999));
    assert!(proc_descends(me, me, 4));
    if let Some(ppid) = proc_ppid(me) {
        if ppid > 1 {
            assert!(proc_descends(me, ppid, 4));
        }
    }
}

#[test]
fn test_time_formatters() {
    let iso = format_local_iso8601(1_700_000_000_123_456, true);
    assert!(iso.contains('T'));
    assert!(iso.contains(".123456"));
    let stem = format_local_stem_ts(1_700_000_000_000_042);
    assert!(stem.ends_with("-000042"));
}

#[test]
fn test_which_exe_skips_empty_path_segments() {
    let tmp = env::temp_dir().join(format!("thanksos-which-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let bin_name = format!("thanksos-which-probe-{}", std::process::id());
    let good_dir = tmp.join("good");
    fs::create_dir_all(&good_dir).unwrap();
    let good_exe = good_dir.join(&bin_name);
    fs::write(&good_exe, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&good_exe, fs::Permissions::from_mode(0o755)).unwrap();

    // Empty PATH or empty segments must never resolve "." (even if a file exists in cwd)
    let cwd_probe = env::current_dir().ok().map(|d| d.join(&bin_name));
    let empty_only = which_exe_in_path(&bin_name, Some(":::"), false);
    assert!(
        empty_only.is_none(),
        "empty PATH segments must not resolve '.' (cwd={cwd_probe:?})"
    );
    assert_eq!(
        which_exe_in_path(&bin_name, Some(""), false),
        None
    );

    // Leading/double/trailing empty segments are skipped while valid directory still resolves
    let mixed = format!("::{}::", good_dir.display());
    assert_eq!(
        which_exe_in_path(&bin_name, Some(&mixed), false),
        Some(good_exe.clone())
    );

    let _ = fs::remove_dir_all(&tmp);
}
