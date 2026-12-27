// Tests moved from src/ssh_install.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::test_bus::PrivateBus;
use std::cell::RefCell;
use zbus::blocking::MessageIterator;
use std::time::{Duration, Instant};

#[test]
fn tokens_requests_and_results() {
    let t = new_token();
    assert_eq!(t.len(), 32);
    assert!(t.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_ne!(t, new_token());

    let r = run_request(&t, "install", &["openssh-server"]);
    assert_eq!(r["op"], "install");
    assert_eq!(r["packages"], json!(["openssh-server"]));
    assert_eq!(r["restore"], json!({"type": "Install"}));
    // Only keys the helper's check_request knows.
    let keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
    for k in keys {
        assert!(["token", "op", "packages", "note", "restore"].contains(&k), "{k}");
    }
    assert_eq!(run_request(&t, "refresh", &[]), json!({"token": t, "op": "refresh"}));

    assert!(parse_result(r#"{"ok":true,"rc":0,"tail":[]}"#).is_ok());
    let e = parse_result(r#"{"ok":false,"rc":100,"cancelled":false,"tail":["E: Failed to fetch x  404  Not Found"],"note":""}"#)
        .unwrap_err();
    assert_eq!(e.kind, "Failed");
    assert!(e.stale_lists());
    assert!(e.message.contains("100"));
    assert_eq!(parse_result(r#"{"ok":false,"cancelled":true}"#).unwrap_err().kind, "Cancelled");
    assert_eq!(parse_result("nonsense").unwrap_err().kind, "Failed");

    let e = error_from_reply("io.github.thanksos.Install1.Error.Dismissed", "Authorization was dismissed");
    assert!(e.dismissed());
    assert_eq!(error_from_reply("io.github.thanksos.Install1.Error.Busy", "another job").kind, "Busy");
    assert_eq!(error_from_reply("org.freedesktop.DBus.Error.ServiceUnknown", "").kind, "NotInstalled");
}

/// Stand-in `Install1`: checks the request, emits Progress for its token (plus one for a
/// foreign token), then answers with `reply`.
fn fake_helper(bus: &PrivateBus, reply: Result<&'static str, (&'static str, &'static str)>) -> std::thread::JoinHandle<Value> {
    let conn = bus.connect();
    conn.request_name(BUS_NAME).unwrap();
    std::thread::spawn(move || {
        let mut it = MessageIterator::from(&conn);
        loop {
            let msg = it.next().unwrap().unwrap();
            let hdr = msg.header();
            if msg.message_type() != MsgType::MethodCall || hdr.member().map(|m| m.as_str()) != Some("Run") {
                continue;
            }
            assert!(msg.primary_header().flags().contains(Flags::AllowInteractiveAuth), "polkit may prompt");
            let req: Value = serde_json::from_str(&msg.body().deserialize::<String>().unwrap()).unwrap();
            let tok = req["token"].as_str().unwrap().to_string();
            for (t, phase, pct) in [("0000000000000000", "download", 99.0), (tok.as_str(), "download", 50.0), (tok.as_str(), "install", 80.0)] {
                conn.emit_signal(None::<&str>, OBJ_PATH, IFACE, "Progress", &(t, phase, pct, "text")).unwrap();
            }
            match reply {
                Ok(body) => conn.reply(&hdr, &(body.to_string(),)).unwrap(),
                Err((name, detail)) => {
                    let en = zbus::names::ErrorName::try_from(name).unwrap();
                    conn.reply_error(&hdr, en, &(detail,)).unwrap()
                }
            }
            return req;
        }
    })
}

#[test]
fn helper_client_end_to_end_on_a_private_bus() {
    let Some(bus) = PrivateBus::start() else {
        eprintln!("dbus-daemon not available: skipped");
        return;
    };
    // Success, with this job's progress only.
    let server = fake_helper(&bus, Ok(r#"{"ok":true,"rc":0,"tail":[]}"#));
    let pkg = HelperPkg::new(bus.connect());
    let seen = RefCell::new(Vec::new());
    pkg.install("openssh-server", &mut |p, pct| seen.borrow_mut().push((p.to_string(), pct))).unwrap();
    let req = server.join().unwrap();
    assert_eq!(req["op"], "install");
    assert_eq!(req["packages"], json!(["openssh-server"]));
    assert_eq!(*seen.borrow(), [("download".to_string(), 50.0), ("install".to_string(), 80.0)]);

    // Password dialog closed: a typed error.
    let server = fake_helper(&bus, Err(("io.github.thanksos.Install1.Error.Dismissed", "Authorization was dismissed")));
    let pkg = HelperPkg::new(bus.connect());
    let e = pkg.install("openssh-server", &mut |_, _| {}).unwrap_err();
    server.join().unwrap();
    assert!(e.dismissed(), "{e:?}");

    // Job ran and failed: tail comes through.
    let server = fake_helper(&bus, Ok(r#"{"ok":false,"rc":100,"tail":["E: Unable to fetch some archives"],"note":""}"#));
    let e = HelperPkg::new(bus.connect()).refresh(&mut |_, _| {}).unwrap_err();
    assert_eq!(server.join().unwrap()["op"], "refresh");
    assert!(e.stale_lists());

    // Nobody owns the name: NotInstalled (auto-start is impossible on this bus).
    let e = HelperPkg::new(bus.connect()).install("openssh-server", &mut |_, _| {}).unwrap_err();
    assert_eq!(e.kind, "NotInstalled", "{e:?}");

    // A helper that takes the call and never answers: the wait ends instead of hanging.
    let silent = bus.connect();
    silent.request_name(BUS_NAME).unwrap();
    let t = new_token();
    let t0 = Instant::now();
    let e = HelperPkg::new(bus.connect())
        .run_bounded(&run_request(&t, "refresh", &[]), &t, &mut |_, _| {}, Duration::from_millis(300))
        .unwrap_err();
    assert_eq!((e.kind.as_str(), e.message.as_str()), ("NoReply", HELPER_SILENT));
    assert!(t0.elapsed() < Duration::from_secs(5));
    drop(silent);
}

#[test]
fn job_wakes_the_main_loop_and_reports_the_result() {
    use crate::remote_ssh::{AccessAction, AccessOutcome, AccessStage};
    use crate::ssh_firewall::FwStep;

    fn wait(job: &mut SshAccessJob) -> Option<Result<AccessOutcome, PkgError>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let mut pfd = libc::pollfd { fd: job.wake_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            unsafe { libc::poll(&mut pfd, 1, 1000) };
            job.drain();
            if let Some(r) = job.take_result() {
                return Some(r);
            }
        }
        None
    }

    let done = AccessOutcome {
        action: AccessAction::Enable,
        installed: true,
        units_changed: true,
        firewall: FwStep::Added("r1".into()),
        blocked_here: false,
    };
    let out = done.clone();
    let mut job = SshAccessJob::start(
        None,
        AccessAction::Enable,
        Box::new(move |stage| {
            stage(AccessStage::Downloading(10.0));
            stage(AccessStage::OpeningPort);
            Ok(out)
        }),
    )
    .unwrap();
    assert_eq!(job.action(), AccessAction::Enable);
    assert_eq!(wait(&mut job), Some(Ok(done)));
    assert_eq!(job.stage(), Some(AccessStage::OpeningPort));

    // Gate: refused on the worker before the work (and its D-Bus clients) runs.
    let mut job = SshAccessJob::start(
        Some("Started from an automation session".into()),
        AccessAction::Disable,
        Box::new(|_| panic!("no clients may be built under the gate")),
    )
    .unwrap();
    assert_eq!(wait(&mut job).unwrap().unwrap_err().kind, "AutomationSession");
    assert_eq!(job.stage(), None);
}
