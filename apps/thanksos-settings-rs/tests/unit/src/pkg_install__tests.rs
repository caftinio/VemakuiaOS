// Tests moved from src/pkg_install.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use zbus::blocking::MessageIterator;

#[test]
fn tokens_requests_and_results() {
    let t = new_token();
    assert_eq!(t.len(), 32);
    assert!(t.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_ne!(t, new_token());

    let r = run_request(&t, "install", &["orca", "espeak-ng"], "Screen reader\n(from Settings)");
    assert_eq!(r["op"], "install");
    assert_eq!(r["packages"], json!(["orca", "espeak-ng"]));
    assert_eq!(r["restore"], json!({"type": "Install"}));
    assert_eq!(r["note"], "Screen reader(from Settings)", "one line for the helper");
    // Only keys the helper's check_request knows.
    for k in r.as_object().unwrap().keys() {
        assert!(["token", "op", "packages", "note", "restore"].contains(&k.as_str()), "{k}");
    }
    assert_eq!(run_request(&t, "refresh", &[], "ignored"), json!({"token": t, "op": "refresh"}));
    let long = "x".repeat(400);
    assert_eq!(run_request(&t, "install", &["a"], &long)["note"].as_str().unwrap().len(), 300);

    assert!(parse_result(r#"{"ok":true,"rc":0,"tail":[]}"#).is_ok());
    let e = parse_result(r#"{"ok":false,"rc":100,"cancelled":false,"tail":["E: Failed to fetch x  404  Not Found"],"note":""}"#)
        .unwrap_err();
    assert_eq!(e.kind, "Failed");
    assert!(e.stale_lists());
    assert!(e.message.contains("100"));
    assert!(e.summary().contains("404"), "{}", e.summary());
    assert_eq!(parse_result(r#"{"ok":false,"cancelled":true}"#).unwrap_err().kind, "Cancelled");
    assert_eq!(parse_result("nonsense").unwrap_err().kind, "Failed");

    let e = error_from_reply("io.github.thanksos.Install1.Error.Dismissed", "Authorization was dismissed");
    assert!(e.dismissed());
    assert_eq!(error_from_reply("io.github.thanksos.Install1.Error.Busy", "another job").kind, "Busy");
    assert!(!error_from_reply("io.github.thanksos.Install1.Error.Busy", "another job").dismissed());
    assert_eq!(error_from_reply("org.freedesktop.DBus.Error.ServiceUnknown", "").kind, "NotInstalled");
    assert!(error_from_reply("org.freedesktop.DBus.Error.AccessDenied", "").dismissed());

    assert_eq!(Stage::from_helper("download", 140.0), Stage::Downloading(100.0));
    assert_eq!(Stage::from_helper("install", f64::NAN), Stage::Installing(0.0));
    assert_eq!(Stage::from_helper("authorize", 0.0), Stage::Authorizing);
    assert_eq!(Stage::from_helper("resolve", 0.0), Stage::Checking);
}

/// Scripted [`PkgOps`]: answers installs from a queue and records every call.
struct Script {
    installs: RefCell<Vec<Result<(), PkgError>>>,
    calls: RefCell<Vec<String>>,
}
impl PkgOps for Script {
    fn install(&self, packages: &[&str], note: &str, p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        self.calls.borrow_mut().push(format!("install {} [{note}]", packages.join(" ")));
        p("download", 40.0);
        self.installs.borrow_mut().remove(0)
    }
    fn refresh(&self, p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        self.calls.borrow_mut().push("refresh".into());
        p("refresh", 0.0);
        Ok(())
    }
}

#[test]
fn stale_lists_refresh_once_and_other_errors_pass_through() {
    let stale = PkgError { kind: "Failed".into(), message: "x".into(), tail: vec!["E: Unable to fetch some archives".into()] };
    let s = Script { installs: RefCell::new(vec![Err(stale.clone()), Ok(())]), calls: RefCell::default() };
    let mut stages = Vec::new();
    install_packages(&s, &["orca", "espeak-ng"], "why", &mut |st| stages.push(st)).unwrap();
    assert_eq!(*s.calls.borrow(), ["install orca espeak-ng [why]", "refresh", "install orca espeak-ng [why]"]);
    assert_eq!(stages[0], Stage::Authorizing);
    assert!(stages.contains(&Stage::Refreshing) && stages.contains(&Stage::Downloading(40.0)));

    // Still stale after the refresh: the second error is the answer, no loop.
    let s = Script { installs: RefCell::new(vec![Err(stale.clone()), Err(stale.clone())]), calls: RefCell::default() };
    assert_eq!(install_packages(&s, &["orca"], "", &mut |_| {}).unwrap_err(), stale);
    assert_eq!(s.calls.borrow().len(), 3);

    // A closed password dialog is never retried.
    let s = Script {
        installs: RefCell::new(vec![Err(error_from_reply("io.github.thanksos.Install1.Error.Dismissed", "no"))]),
        calls: RefCell::default(),
    };
    assert!(install_packages(&s, &["orca"], "", &mut |_| {}).unwrap_err().dismissed());
    assert_eq!(s.calls.borrow().len(), 1);

    let s = Script { installs: RefCell::default(), calls: RefCell::default() };
    assert_eq!(install_packages(&s, &[], "", &mut |_| {}).unwrap_err().kind, "Invalid");
    assert!(s.calls.borrow().is_empty());
}

/// A private `dbus-daemon` (its own socket in a temp dir, never the real buses), reaped by its
/// own Child handle.
struct PrivateBus {
    child: Child,
    addr: String,
    dir: std::path::PathBuf,
}
impl PrivateBus {
    fn start() -> Option<Self> {
        let dir = std::env::temp_dir().join(format!("thanksos-settings-bus-{}-{}", std::process::id(), new_token()));
        std::fs::create_dir_all(&dir).ok()?;
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .arg(format!("--address=unix:path={}", dir.join("bus").display()))
            .env("XDG_RUNTIME_DIR", &dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
        Some(Self { child, addr: line.trim().to_string(), dir })
    }
    fn connect(&self) -> Connection {
        zbus::blocking::connection::Builder::address(self.addr.as_str()).unwrap().build().unwrap()
    }
}
impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Stand-in `Install1`: checks the call, emits Progress for its token (plus one for a foreign
/// token), then answers with `reply`.
fn fake_helper(
    bus: &PrivateBus,
    reply: Result<&'static str, (&'static str, &'static str)>,
) -> std::thread::JoinHandle<Value> {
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
            for (t, phase, pct) in
                [("0000000000000000", "download", 99.0), (tok.as_str(), "download", 50.0), (tok.as_str(), "install", 80.0)]
            {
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
    pkg.install(&["orca", "espeak-ng"], "Screen reader", &mut |p, pct| seen.borrow_mut().push((p.to_string(), pct)))
        .unwrap();
    let req = server.join().unwrap();
    assert_eq!(req["op"], "install");
    assert_eq!(req["packages"], json!(["orca", "espeak-ng"]));
    assert_eq!(req["restore"], json!({"type": "Install"}));
    assert_eq!(*seen.borrow(), [("download".to_string(), 50.0), ("install".to_string(), 80.0)]);

    // Password dialog closed: a typed error.
    let server = fake_helper(&bus, Err(("io.github.thanksos.Install1.Error.Dismissed", "Authorization was dismissed")));
    let e = HelperPkg::new(bus.connect()).install(&["orca"], "", &mut |_, _| {}).unwrap_err();
    server.join().unwrap();
    assert!(e.dismissed(), "{e:?}");

    // Job ran and failed on stale lists: the whole flow refreshes and retries.
    let server = fake_helper(&bus, Ok(r#"{"ok":false,"rc":100,"tail":["E: Unable to fetch some archives"],"note":""}"#));
    let e = HelperPkg::new(bus.connect()).install(&["orca"], "", &mut |_, _| {}).unwrap_err();
    assert_eq!(server.join().unwrap()["op"], "install");
    assert!(e.stale_lists());

    // Nobody owns the name: NotInstalled (auto-start is impossible on this bus).
    let e = HelperPkg::new(bus.connect()).install(&["orca"], "", &mut |_, _| {}).unwrap_err();
    assert_eq!(e.kind, "NotInstalled", "{e:?}");

    // A helper that takes the call and never answers: the wait ends, the job is not busy forever.
    let silent = bus.connect();
    silent.request_name(BUS_NAME).unwrap();
    let t = new_token();
    let t0 = std::time::Instant::now();
    let e = HelperPkg::new(bus.connect())
        .run_bounded(&run_request(&t, "refresh", &[], ""), &t, &mut |_, _| {}, Duration::from_millis(300))
        .unwrap_err();
    assert_eq!((e.kind.as_str(), e.message.as_str()), ("NoReply", HELPER_SILENT));
    assert!(t0.elapsed() < Duration::from_secs(5));
    drop(silent);
}

struct DriverScript {
    changes: RefCell<Vec<Result<JobResult, PkgError>>>,
    undos: RefCell<Vec<Result<JobResult, PkgError>>>,
    calls: RefCell<Vec<String>>,
}
impl PkgOps for DriverScript {
    fn install(&self, _: &[&str], _: &str, _: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        Ok(())
    }
    fn refresh(&self, p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
        self.calls.borrow_mut().push("refresh".into());
        p("refresh", 0.0);
        Ok(())
    }
    fn change(
        &self,
        install: &[&str],
        remove: &[&str],
        accept_remove: &[&str],
        note: &str,
        p: &mut dyn FnMut(&str, f64),
    ) -> Result<JobResult, PkgError> {
        self.calls.borrow_mut().push(format!(
            "change +{:?} -{:?} acc={:?} [{note}]",
            install, remove, accept_remove
        ));
        p("install", 55.0);
        self.changes.borrow_mut().remove(0)
    }
    fn undo(
        &self,
        set_id: &str,
        accept_remove: &[&str],
        accept_downgrade: &[&str],
        p: &mut dyn FnMut(&str, f64),
    ) -> Result<JobResult, PkgError> {
        self.calls.borrow_mut().push(format!(
            "undo {set_id} rm={:?} dg={:?}",
            accept_remove, accept_downgrade
        ));
        p("install", 90.0);
        self.undos.borrow_mut().remove(0)
    }
}

#[test]
fn change_and_undo_driver_packages() {
    assert!(is_safe_driver_removal("nvidia-driver-595-open"));
    assert!(is_safe_driver_removal("libnvidia-gl-595:i386"));
    assert!(!is_safe_driver_removal("libgl1-mesa-dri"));
    assert!(!is_safe_driver_removal("xserver-xorg-core"));
    assert!(!is_safe_driver_removal("thanksos-shell-bin"));

    let t = new_token();
    let req = change_request(&t, &["nvidia-driver-580"], &["nvidia-driver-595-open"], &["nvidia-driver-595-open"], "Switch");
    assert_eq!(req["op"], "change");
    assert_eq!(req["restore"], json!({"type": "Driver"}));
    assert_eq!(req["packages"], json!(["nvidia-driver-580"]));
    assert_eq!(req["remove"], json!(["nvidia-driver-595-open"]));
    assert_eq!(req["accept"]["remove"], json!(["nvidia-driver-595-open"]));

    // Safe PlanChanged removal is auto-accepted and succeeds with set_id.
    let plan_err = PkgError::new(
        "PlanChanged",
        r#"{"unaccepted":{"remove":["libnvidia-gl-595"],"downgrade":[]}}"#,
    );
    let s = DriverScript {
        changes: RefCell::new(vec![Err(plan_err), Ok(JobResult { set_id: Some("set-2026-01".into()) })]),
        undos: RefCell::default(),
        calls: RefCell::default(),
    };
    let res = change_packages(&s, &["nvidia-driver-580"], &["nvidia-driver-595-open"], "Switch", &mut |_| {}).unwrap();
    assert_eq!(res.set_id.as_deref(), Some("set-2026-01"));
    assert_eq!(s.calls.borrow().len(), 2);

    // Unsafe removal (Mesa) is strictly refused!
    let unsafe_err = PkgError::new(
        "PlanChanged",
        r#"{"unaccepted":{"remove":["mesa-vulkan-drivers"],"downgrade":[]}}"#,
    );
    let s = DriverScript {
        changes: RefCell::new(vec![Err(unsafe_err)]),
        undos: RefCell::default(),
        calls: RefCell::default(),
    };
    let e = change_packages(&s, &[], &["nvidia-driver-595-open"], "Mesa", &mut |_| {}).unwrap_err();
    assert_eq!(e.kind, "PlanChanged");
    assert!(e.message.contains("Refusing unsafe"));

    // Undo handles PlanChanged for driver package downgrade/removal.
    let undo_plan_err = PkgError::new(
        "PlanChanged",
        r#"{"unaccepted":{"remove":["nvidia-driver-580"],"downgrade":["nvidia-utils-595"]}}"#,
    );
    let s = DriverScript {
        changes: RefCell::default(),
        undos: RefCell::new(vec![Err(undo_plan_err), Ok(JobResult { set_id: Some("set-2026-01".into()) })]),
        calls: RefCell::default(),
    };
    let res = undo_last_change(&s, "set-2026-01", &mut |_| {}).unwrap();
    assert_eq!(res.set_id.as_deref(), Some("set-2026-01"));
    assert_eq!(s.calls.borrow().len(), 2);
}
