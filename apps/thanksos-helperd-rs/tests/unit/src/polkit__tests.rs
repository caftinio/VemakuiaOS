// Tests moved from src/polkit.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{caller, temp_root, MockAuthority};

#[test]
fn polkit_answers_map_to_verdicts() {
    let none = HashMap::new();
    let dismissed = HashMap::from([("polkit.dismissed".to_string(), "true".to_string())]);
    assert_eq!(decide(true, false, &none), Verdict::Authorized);
    assert_eq!(decide(false, false, &none), Verdict::Denied);
    // A challenge that was not met is not a permission.
    assert_eq!(decide(false, true, &none), Verdict::Denied);
    assert_eq!(decide(false, true, &dismissed), Verdict::Dismissed);
}

#[test]
fn every_polkit_problem_is_a_refusal() {
    let a = MockAuthority::answering(Err("no such service".into()));
    assert_eq!(authorize(&a, ":1.5", "x", true).unwrap_err().kind, Kind::NotAuthorized);
    let a = MockAuthority::answering(Ok(Verdict::Denied));
    assert_eq!(authorize(&a, ":1.5", "x", true).unwrap_err().kind, Kind::NotAuthorized);
    let a = MockAuthority::answering(Ok(Verdict::Dismissed));
    assert_eq!(authorize(&a, ":1.5", "x", true).unwrap_err().kind, Kind::Dismissed);
    let a = MockAuthority::answering(Ok(Verdict::Authorized));
    assert!(authorize(&a, ":1.5", "x", true).is_ok());
}

#[test]
fn callers_without_identity_are_refused() {
    let a = MockAuthority::answering(Ok(Verdict::Authorized));
    assert!(identify(&a, None).is_err());
    assert!(identify(&a, Some("org.example.Name")).is_err());
    assert!(identify(&a, Some(":1.unknown")).is_err());
    assert_eq!(identify(&a, Some(":1.5")).unwrap().uid, 1000);
}

fn gate_root(env: &[(u32, &str, u32)], markers: &str) -> (crate::testing::TempRoot, AutomationGate) {
    let r = temp_root("gate");
    for (pid, env, ppid) in env {
        r.write(&format!("/proc/{pid}/environ"), env);
        r.write(&format!("/proc/{pid}/stat"), &format!("{pid} (a ) b) S {ppid} 1 1"));
    }
    if !markers.is_empty() {
        r.write("/usr/share/thanksos/automation.txt", markers);
    }
    let g = AutomationGate::new(&r.config());
    (r, g)
}

#[test]
fn automation_gate_checks_the_whole_parent_chain() {
    let c = caller(50);
    let m = "# markers\nprefix DEMOBOT_ # example\n";
    let (_r, g) = gate_root(&[(50, "HOME=/h\0", 40), (40, "A=1\0", 1)], m);
    assert!(g.check(&c).is_ok());
    let (_r, g) = gate_root(&[(50, "HOME=/h\0", 40), (40, "DEMOBOT_X=1\0", 1)], m);
    assert_eq!(g.check(&c).unwrap_err().kind, Kind::AutomationSession);
    let (_r, g) = gate_root(&[(50, "THANKSOS_AUTOMATION=1\0", 1)], m);
    assert!(g.check(&c).is_err());
    // The variable counts, not its value: empty, "0" and no value at all are refused too.
    for env in ["DEMOBOT_X=\0", "A=1\0DEMOBOT_X\0", "THANKSOS_AUTOMATION=\0", "THANKSOS_AUTOMATION=0\0"] {
        for chain in [vec![(50, env, 1)], vec![(50, "A=1\0", 40), (40, env, 1)]] {
            let (_r, g) = gate_root(&chain, m);
            assert_eq!(g.check(&c).unwrap_err().kind, Kind::AutomationSession, "{env:?}");
        }
    }
    // A marker name inside another name or a value is not one.
    let (_r, g) = gate_root(&[(50, "X=DEMOBOT_X=1\0NOT_DEMOBOT_X=1\0", 1)], m);
    assert!(g.check(&c).is_ok());
}

#[test]
fn automation_gate_fails_closed() {
    let c = caller(50);
    // An unreadable process, a broken parent chain, no pid.
    let (_r, g) = gate_root(&[], "prefix DEMOBOT_\n");
    assert!(g.check(&c).is_err());
    let (_r, g) = gate_root(&[(50, "A=1\0", 49)], "prefix DEMOBOT_\n");
    assert!(g.check(&c).is_err());
    let (_r, g) = gate_root(&[], "prefix DEMOBOT_\n");
    assert!(g.check(&caller(0)).is_err());
}

#[test]
fn built_in_markers_count_with_or_without_an_installed_list() {
    let c = caller(50);
    // The real built-in prefixes (hashed in agent_gate) and the neutral marker; the name
    // alone counts, as for every other marker.
    let marked = ["CLAUDECODE=1\0", "ANTIGRAVITY_AGENT=1\0", "AGY_X=\0", "THANKSOS_AGENT_READONLY=0\0"];
    for list in ["", "# nothing\n", "prefix DEMOBOT_\n"] {
        let (_r, g) = gate_root(&[(50, "A=1\0", 1)], list);
        assert!(g.check(&c).is_ok(), "{list:?}");
        for env in marked {
            let (_r, g) = gate_root(&[(50, "A=1\0", 40), (40, env, 1)], list);
            assert_eq!(g.check(&c).unwrap_err().kind, Kind::AutomationSession, "{list:?} {env:?}");
        }
    }
    // An installed list adds its own prefixes.
    let (_r, g) = gate_root(&[(50, "DEMOBOT_X=1\0", 1)], "prefix DEMOBOT_\n");
    assert!(g.check(&c).is_err());
    let (_r, g) = gate_root(&[(50, "DEMOBOT_X=1\0", 1)], "");
    assert!(g.check(&c).is_ok());
}

#[test]
fn family_prefixes_count_like_the_other_gates() {
    // A short key of the family set that the narrower agent set does not know, found by
    // search so no name is spelled here.
    let letters = b'A'..=b'Z';
    let key = letters
        .clone()
        .flat_map(|a| letters.clone().flat_map(move |b| (b'A'..=b'Z').map(move |c| [a, b, c])))
        .find(|k| agent_gate::is_family_env_key(k) && !agent_gate::is_agent_env_key(k))
        .expect("the family set has a three-letter prefix");
    let key = std::str::from_utf8(&key).unwrap();
    let env = format!("{key}_HOME=/x\0");
    let (_r, g) = gate_root(&[(50, "A=1\0", 40), (40, &env, 1)], "");
    assert_eq!(g.check(&caller(50)).unwrap_err().kind, Kind::AutomationSession, "{key}");
}

#[test]
fn audit_lines_are_json_and_cannot_be_forged() {
    let r = temp_root("audit");
    let dir = r.path("/var/lib/thanksos-x");
    let log = AuditLog::new(&dir);
    let c = caller(7);
    log.write("begin", &c, "M", "a.b", &json!({"name": "x\n{\"event\":\"done\"}"}), "").unwrap();
    log.write("done", &c, "M", "a.b", &json!({}), "ok").unwrap();
    let text = fs::read_to_string(dir.join("changes.log")).unwrap();
    let rows: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["event"], "begin");
    assert_eq!(rows[1]["uid"], 1000);
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(dir.join("changes.log")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn audit_log_does_not_follow_a_link() {
    let r = temp_root("auditlink");
    r.write("/victim", "keep");
    let dir = r.path("/var/lib/thanksos-x");
    fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(r.path("/victim"), dir.join("changes.log")).unwrap();
    let log = AuditLog::new(&dir);
    assert!(log.write("begin", &caller(7), "M", "a", &json!({}), "").is_err());
    assert_eq!(r.read("/victim"), "keep");
}

/// `BusAuthority` against a stand-in on a private socket pair: the exact wire format that
/// polkit and the bus daemon expect, and refusal when the answer is an error or nonsense.
#[test]
fn real_client_speaks_the_polkit_wire_format() {
    use std::os::unix::net::UnixStream;
    use zbus::blocking::{connection::Builder, MessageIterator};
    let (a, b) = UnixStream::pair().unwrap();
    let (tx, ready) = std::sync::mpsc::channel();
    let polkit = std::thread::spawn(move || {
        let conn = Builder::async_io_unix_stream(a)
            .server(zbus::Guid::from_static_str("0123456789abcdef0123456789abcdef").unwrap())
            .unwrap()
            .p2p()
            .build()
            .unwrap();
        let inbox = MessageIterator::from(&conn);
        tx.send(()).unwrap();
        let mut checks = 0;
        for m in inbox.map_while(std::result::Result::ok) {
            let h = m.header();
            match h.member().unwrap().as_str() {
                "GetConnectionUnixUser" => conn.reply(&h, &1000u32).unwrap(),
                "GetConnectionUnixProcessID" => conn.reply(&h, &77u32).unwrap(),
                "CheckAuthorization" => {
                    assert_eq!(m.body().signature().to_string_no_parens(), "(sa{sv})sa{ss}us");
                    assert_eq!(h.interface().unwrap().as_str(), POLKIT_IFACE);
                    assert_eq!(h.path().unwrap().as_str(), POLKIT_PATH);
                    type Check = (
                        (String, HashMap<String, zbus::zvariant::OwnedValue>),
                        String,
                        HashMap<String, String>,
                        u32,
                        String,
                    );
                    let body = m.body();
                    let ((kind, subject), action, _, flags, _): Check = body.deserialize().unwrap();
                    assert_eq!(kind, "system-bus-name");
                    assert_eq!(subject["name"].downcast_ref::<&str>().unwrap(), ":1.9");
                    checks += 1;
                    let none = HashMap::<&str, &str>::new();
                    let closed = HashMap::from([("polkit.dismissed", "true")]);
                    match action.as_str() {
                        "yes" => {
                            assert_eq!(flags, 1);
                            conn.reply(&h, &((true, false, none),)).unwrap();
                        }
                        "no" => {
                            assert_eq!(flags, 0);
                            conn.reply(&h, &((false, true, none),)).unwrap();
                        }
                        "closed" => conn.reply(&h, &((false, false, closed),)).unwrap(),
                        "nonsense" => conn.reply(&h, &"yes").unwrap(),
                        _ => conn
                            .reply_error(&h, "org.freedesktop.PolicyKit1.Error.Failed", &"no such action")
                            .unwrap(),
                    }
                }
                other => panic!("{other}"),
            }
            if checks == 5 {
                break;
            }
        }
        // Keep the connection until the last answer was read.
        conn.closed();
    });
    let conn = Builder::async_io_unix_stream(b).p2p().build().unwrap();
    ready.recv().unwrap();
    let auth = BusAuthority::new(conn.clone());
    assert_eq!(auth.identify(":1.9").unwrap(), Caller { sender: ":1.9".into(), uid: 1000, pid: 77 });
    assert!(authorize(&auth, ":1.9", "yes", true).is_ok());
    assert_eq!(authorize(&auth, ":1.9", "no", false).unwrap_err().kind, Kind::NotAuthorized);
    assert_eq!(authorize(&auth, ":1.9", "closed", true).unwrap_err().kind, Kind::Dismissed);
    assert_eq!(authorize(&auth, ":1.9", "nonsense", true).unwrap_err().kind, Kind::NotAuthorized);
    assert_eq!(authorize(&auth, ":1.9", "unknown", true).unwrap_err().kind, Kind::NotAuthorized);
    conn.close().unwrap();
    // Nobody answers any more: still a refusal.
    assert_eq!(authorize(&auth, ":1.9", "yes", true).unwrap_err().kind, Kind::NotAuthorized);
    drop(auth);
    polkit.join().unwrap();
}

#[test]
fn check_with_details_forwards_sanitized_context_and_start_time() {
    use std::os::unix::net::UnixStream;
    use zbus::blocking::{connection::Builder, MessageIterator};

    let r = temp_root("polkit-details");
    // 22nd field (index 19 after ')') is starttime = 987654.
    r.write(
        "/proc/77/stat",
        "77 (app ) name) S 1 77 77 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 987654 0 0\n",
    );
    let c = Caller { sender: ":1.9".into(), uid: 1000, pid: 77 };
    let det = build_details(
        &r.path("/proc"),
        &c,
        &[("thanksos.op", "set\nvalue"), ("thanksos.target", "test")],
    );
    assert_eq!(det.get("thanksos.caller.start_time").map(String::as_str), Some("987654"));
    assert_eq!(det.get("thanksos.op").map(String::as_str), Some("setvalue"));
    assert_eq!(det.get("thanksos.target").map(String::as_str), Some("test"));

    let (a, b) = UnixStream::pair().unwrap();
    let (tx, ready) = std::sync::mpsc::channel();
    let polkit = std::thread::spawn(move || {
        let conn = Builder::async_io_unix_stream(a)
            .server(zbus::Guid::from_static_str("0123456789abcdef0123456789abcdef").unwrap())
            .unwrap()
            .p2p()
            .build()
            .unwrap();
        let inbox = MessageIterator::from(&conn);
        tx.send(()).unwrap();
        if let Some(m) = inbox.map_while(std::result::Result::ok).next() {
            let h = m.header();
            type Check = (
                (String, HashMap<String, zbus::zvariant::OwnedValue>),
                String,
                HashMap<String, String>,
                u32,
                String,
            );
            let body = m.body();
            let (_, _, wire_details, _, _): Check = body.deserialize().unwrap();
            assert_eq!(wire_details.get("thanksos.caller.start_time").map(String::as_str), Some("987654"));
            assert_eq!(wire_details.get("thanksos.op").map(String::as_str), Some("setvalue"));
            let none = HashMap::<&str, &str>::new();
            conn.reply(&h, &((true, false, none),)).unwrap();
        }
        conn.closed();
    });
    let conn = Builder::async_io_unix_stream(b).p2p().build().unwrap();
    ready.recv().unwrap();
    let auth = BusAuthority::new(conn.clone());
    assert!(authorize_with_details(&auth, ":1.9", "yes", true, &det).is_ok());
    conn.close().unwrap();
    drop(auth);
    polkit.join().unwrap();
}
