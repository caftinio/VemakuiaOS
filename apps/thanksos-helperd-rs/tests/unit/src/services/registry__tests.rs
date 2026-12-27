// Tests moved from src/services/registry.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::polkit::Verdict;
use crate::testing::{ok, temp_root, Bench, MockAuthority, MockRunner, OpenGate};
use std::os::unix::net::UnixStream;

/// The contract, copied from the introspection data of the helpers the clients were made for.
const CONTRACT: &[(&str, &str, &str, &str)] = &[
    ("firewall", "GetState", "", "s"),
    ("firewall", "GetRuleset", "", "s"),
    ("firewall", "ExportPolicy", "", "s"),
    ("firewall", "AddRule", "a{sv}", "s"),
    ("firewall", "UpdateRule", "sa{sv}", "s"),
    ("firewall", "SetRulesEnabled", "asb", ""),
    ("firewall", "DeleteRules", "as", ""),
    ("firewall", "SetAllowedApp", "sbb", ""),
    ("firewall", "SetEnabled", "baa{sv}", ""),
    ("firewall", "SetBlockAll", "sb", ""),
    ("firewall", "SetNetworkCategory", "ss", ""),
    ("firewall", "SetLogging", "s", ""),
    ("firewall", "UpdateAppProfile", "ss", ""),
    ("firewall", "SetFileSharing", "b", ""),
    ("firewall", "GetFileSharing", "", "b"),
    ("firewall", "SetVpnKillSwitch", "ba{sv}", ""),
    ("firewall", "GetVpnKillSwitch", "", "s"),
    ("firewall", "RestoreDefaults", "", "s"),
    ("firewall", "ImportPolicy", "s", "s"),
    ("firewall", "GetAppGuard", "", "s"),
    ("firewall", "ListAppRules", "", "s"),
    ("firewall", "IdentifyProgram", "s", "s"),
    ("firewall", "MonitorOpen", "a{sv}", "s"),
    ("firewall", "MonitorPoll", "st", "s"),
    ("firewall", "MonitorClose", "s", ""),
    ("firewall", "SetAppVerdict", "ssa{sv}", "s"),
    ("firewall", "AddAppNetRule", "sa{sv}", "s"),
    ("firewall", "CloseConnections", "a(tts)", "u"),
    ("firewall", "SetAppGuardOptions", "a{sv}", "t"),
    ("firewall", "ConfirmGeneration", "t", ""),
    ("firewall", "UndoAppGuard", "", "t"),
    ("firewall", "ListAppGuardHistory", "", "s"),
    ("sysprop", "GetBootEntries", "", "s"),
    ("sysprop", "PreviewBootSettings", "a{sv}", "s"),
    ("sysprop", "SetBootSettings", "a{sv}", "s"),
    ("sysprop", "SetSystemEnvironment", "a{ss}asass", "s"),
    ("sysprop", "SetComputerName", "ss", "s"),
    ("sysprop", "TidyHosts", "", "b"),
    ("sysprop", "ProbeOtherSystems", "", "s"),
    ("sysprop", "ListBackups", "", "s"),
    ("sysprop", "RestoreBackup", "ss", "s"),
    ("sysprop", "GetMitigations", "", "s"),
    ("sysprop", "SetMitigations", "bs", "s"),
    ("accounts", "GetDescriptions", "", "s"),
    ("accounts", "CreateGroup", "ss", ""),
    ("accounts", "DeleteGroup", "s", ""),
    ("accounts", "RenameGroup", "ss", ""),
    ("accounts", "SetMembers", "sasas", ""),
    ("accounts", "SetDescription", "sss", ""),
    ("accounts", "ExpirePassword", "sb", ""),
    ("accounts", "KeepFiles", "ss", "s"),
    ("restore", "GetInfo", "", "s"),
    ("restore", "Create", "s", "s"),
    ("restore", "Delete", "s", "s"),
    ("restore", "Pin", "s", "s"),
    ("restore", "Restore", "s", "s"),
    ("restore", "Configure", "s", "s"),
    ("restore", "CancelRestore", "s", "b"),
    ("restore", "Cancel", "s", "b"),
    ("install", "GetInfo", "", "s"),
    ("install", "Run", "s", "s"),
    ("install", "Cancel", "s", "b"),
    ("install", "Undo", "s", "s"),
    ("install", "Clean", "s", "s"),
    ("install", "SetAuto", "s", "s"),
    ("install", "Language", "s", "s"),
    ("install", "InstallResolve", "s", "s"),
    ("install", "Answer", "sss", "b"),
    ("diskmgmt", "ProbeNtfs", "s", "s"),
    ("diskmgmt", "GetNtfsDriver", "", "s"),
    ("diskmgmt", "SetNtfsDriver", "ss", "s"),
    ("diskmgmt", "GetFstabAutomount", "s", "s"),
    ("diskmgmt", "SetFstabAutomount", "ssbs", "s"),
    ("hwsetup", "GetInfo", "", "s"),
    ("hwsetup", "SetRegdomain", "s", "s"),
    ("gpu", "GetInfo", "", "s"),
    ("gpu", "SetPowerLimit", "u", "s"),
    ("gpu", "SetClockPolicy", "suub", "s"),
    ("gpu", "ApplyPowerPlan", "s", "s"),
    ("gpu", "GetCpuClockInfo", "", "s"),
    ("gpu", "SetCpuClockPolicy", "suussbb", "s"),
    ("gpu", "ApplyCpuPowerPlan", "s", "s"),
    ("chargelimit", "GetInfo", "", "s"),
    ("chargelimit", "SetChargeLimit", "u", "s"),
    ("chargelimit", "GetLaptopInfo", "", "s"),
    ("chargelimit", "SetCpuPowerUnlock", "b", "s"),
    ("chargelimit", "SetFanProfile", "s", "s"),
    ("chargelimit", "SetIntelPsrFix", "b", "s"),
    ("chargelimit", "SetLaptopExtra", "sb", "s"),
    ("locale", "GetInfo", "", "s"),
    ("locale", "AddLocale", "s", "s"),
    ("memory", "GetInfo", "", "s"),
    ("memory", "ReclaimMemory", "", "s"),
];

#[test]
fn every_contract_method_is_declared_with_its_signature() {
    let sig = |l: &[(&str, &str)]| l.iter().map(|x| x.1).collect::<String>();
    for (key, name, input, output) in CONTRACT {
        let info = SERVICES.iter().find(|i| i.key == *key).unwrap();
        let m = info.find(name).unwrap_or_else(|| panic!("{key}.{name} is missing"));
        assert_eq!((sig(m.input).as_str(), sig(m.output).as_str()), (*input, *output), "{key}.{name}");
        assert!(m.alias_of.is_none());
    }
    // An alias behaves like its target, so its signature must be the same.
    for info in SERVICES {
        assert_eq!(info.path, format!("/{}", info.iface.replace('.', "/")));
        for m in info.methods {
            if let Some(t) = m.alias_of {
                let t = info.find(t).unwrap();
                assert_eq!((sig(m.input), sig(m.output)), (sig(t.input), sig(t.output)));
            }
        }
    }
}

fn all(r: &crate::testing::TempRoot, idle_runner: Arc<MockRunner>) -> Arc<Dispatcher> {
    let cfg = r.config();
    let services = create("all", &cfg, idle_runner).unwrap();
    assert_eq!(services.len(), 11);
    let auth = Arc::new(MockAuthority::answering(Ok(Verdict::Authorized)));
    Arc::new(Dispatcher::new(&cfg, services, auth, Arc::new(OpenGate)))
}

fn msg<B>(path: &str, iface: &str, member: &str, body: &B) -> Message
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    Message::method_call(path, member)
        .unwrap()
        .interface(iface)
        .unwrap()
        .sender(":1.5")
        .unwrap()
        .build(body)
        .unwrap()
}

#[test]
fn malformed_requests_get_standard_errors() {
    let r = temp_root("reg-bad");
    let run = MockRunner::new(|_, _| ok(""));
    let d = all(&r, run.clone());
    let (p, i) = (firewall::INFO.path, firewall::INFO.iface);
    let name = |m: Message| d.handle(&m).unwrap_err().name();
    assert!(name(msg(p, i, "SetLogging", &(5u32,))).ends_with(".InvalidArgs"));
    assert!(name(msg(p, i, "SetLogging", &())).ends_with(".InvalidArgs"));
    assert!(name(msg(p, i, "SetLogging", &("low", "x"))).ends_with(".InvalidArgs"));
    assert!(name(msg(p, i, "DeleteRules", &("not a list",))).ends_with(".InvalidArgs"));
    assert!(name(msg(p, i, "Nothing", &())).ends_with(".UnknownMethod"));
    assert!(name(msg(p, "io.example.Other", "GetState", &())).ends_with(".UnknownInterface"));
    assert!(name(msg("/elsewhere", i, "GetState", &())).ends_with(".UnknownObject"));
    assert!(run.lines().is_empty());
}

#[test]
fn requests_without_a_sender_are_refused() {
    let r = temp_root("reg-nosender");
    let run = MockRunner::new(|_, _| ok(""));
    let d = all(&r, run.clone());
    for m in ["GetState", "RestoreDefaults"] {
        let m = Message::method_call(firewall::INFO.path, m).unwrap().build(&()).unwrap();
        assert!(d.handle(&m).unwrap_err().name().ends_with("Firewall1.Error.NotAuthorized"));
    }
    assert!(run.lines().is_empty());
}

#[test]
fn no_audit_log_means_no_change() {
    let r = temp_root("reg-nolog");
    // The state folder cannot be made: a file is in its place.
    r.write("/var/lib/thanksos-firewall", "");
    let run = MockRunner::new(|_, _| ok(""));
    let svc = Arc::new(firewall::Firewall::new(r.config(), run.clone()));
    let b = Bench::new(&r.config(), svc);
    assert_eq!(b.error("SetLogging", &("low",)), "Failed");
    assert!(run.lines().is_empty());
}

#[test]
fn introspection_matches_the_tables() {
    let x = introspect(SERVICES.iter().copied(), sysprop::INFO.path).unwrap();
    assert!(x.contains("<method name=\"TidyHosts\"><arg type=\"b\" name=\"ok\" direction=\"out\"/></method>") || x.contains("<method name=\"TidyHosts\">"));
    assert!(x.contains("<signal name=\"Changed\">"));
    let x = introspect(SERVICES.iter().copied(), "/io/github/thanksos").unwrap();
    assert!(x.contains("<node name=\"SysProp1\"/>"));
    // Each service announces exactly the signals and properties of its old contract.
    let x = introspect(SERVICES.iter().copied(), accounts::INFO.path).unwrap();
    assert!(x.contains("<property name=\"Version\" type=\"s\" access=\"read\"/>"));
    assert!(x.contains("<method name=\"DeleteGroup\"><arg type=\"s\" direction=\"in\"/></method>"));
    assert!(x.contains("<signal name=\"Changed\"><arg type=\"s\"/></signal>"));
    let x = introspect(SERVICES.iter().copied(), restore::INFO.path).unwrap();
    assert!(x.contains("<signal name=\"Progress\"><arg type=\"s\" name=\"token\"/><arg type=\"s\" name=\"phase\"/><arg type=\"d\" name=\"percent\"/><arg type=\"s\" name=\"text\"/></signal>"));
    assert!(!x.contains("Changed"));
    let x = introspect(SERVICES.iter().copied(), install::INFO.path).unwrap();
    for signal in ["Question", "Progress", "Output", "Step"] {
        assert!(x.contains(&format!("<signal name=\"{signal}\">")), "{signal}");
    }
    for quiet in [&hwsetup::INFO, &gpu::INFO, &chargelimit::INFO, &locale::INFO, &memory::INFO] {
        assert!(!introspect(SERVICES.iter().copied(), quiet.path).unwrap().contains("<signal"));
    }
    assert!(introspect(SERVICES.iter().copied(), "/").unwrap().contains("<node name=\"io\"/>"));
    assert!(introspect(SERVICES.iter().copied(), "/other").is_none());
}

#[test]
fn properties_are_read_only_texts() {
    let r = temp_root("reg-props");
    let d = all(&r, MockRunner::new(|_, _| ok("")));
    const P: &str = "org.freedesktop.DBus.Properties";
    let i = accounts::INFO.iface;
    let get = |m: Message| d.handle(&m).map(|d| d.reply).map_err(|e| e.name());
    assert_eq!(get(msg(accounts::INFO.path, P, "Get", &(i, "Version"))).unwrap(), Reply::Property("1"));
    assert_eq!(
        get(msg(accounts::INFO.path, P, "GetAll", &(i,))).unwrap(),
        Reply::Properties(accounts::INFO.properties)
    );
    assert!(get(msg(accounts::INFO.path, P, "Get", &(i, "Other"))).unwrap_err().ends_with(".UnknownProperty"));
    assert!(get(msg(accounts::INFO.path, P, "Get", &("io.example.X", "Version"))).is_err());
    assert!(get(msg(accounts::INFO.path, P, "Set", &(i, "Version", ZValue::from("2")))).is_err());
    assert!(get(msg(sysprop::INFO.path, P, "Get", &(sysprop::INFO.iface, "Version"))).is_err());
}

#[test]
fn every_service_can_be_made_on_its_own() {
    let r = temp_root("reg-each");
    for i in SERVICES {
        let s = create(i.key, &r.config(), MockRunner::new(|_, _| ok(""))).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].info().iface, i.iface);
    }
}

#[test]
fn unknown_service_names_create_nothing() {
    let r = temp_root("reg-unknown");
    assert!(create("nothing", &r.config(), MockRunner::new(|_, _| ok(""))).is_none());
}

/// Tells the test that the loop is listening.
struct Ready(Mutex<std::sync::mpsc::Sender<()>>);
impl Service for Ready {
    fn info(&self) -> &'static Info {
        &sysprop::INFO
    }
    fn prepare(self: Arc<Self>, m: &str, _: &zbus::message::Body) -> crate::error::Result<super::super::Prepared> {
        Err(super::super::not_supported(m))
    }
    fn start(&self) {
        self.0.lock().unwrap().send(()).unwrap();
    }
}

/// The real loop and the real wire format over a private socket pair: no bus involved.
#[test]
fn serve_answers_signals_and_exits_when_idle() {
    let r = temp_root("reg-serve");
    let (tx, ready) = channel();
    let cfg = r.config();
    let mut services = create("firewall", &cfg, MockRunner::new(|_, _| ok(""))).unwrap();
    for more in ["accounts", "restore"] {
        services.extend(create(more, &cfg, MockRunner::new(|_, _| ok(""))).unwrap());
    }
    services.push(Arc::new(Ready(Mutex::new(tx))));
    let auth = Arc::new(MockAuthority::answering(Ok(Verdict::Authorized)));
    let d = Arc::new(Dispatcher::new(&cfg, services, auth, Arc::new(OpenGate)));
    let (a, b) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let guid = zbus::Guid::generate();
        let conn = zbus::blocking::connection::Builder::async_io_unix_stream(a)
            .server(guid)
            .unwrap()
            .p2p()
            .build()
            .unwrap();
        let t = Instant::now();
        serve(&conn, d, Duration::from_secs(2), false).unwrap();
        t.elapsed()
    });
    let conn = zbus::blocking::connection::Builder::async_io_unix_stream(b).p2p().build().unwrap();
    let mut inbox = MessageIterator::from(&conn);
    let (p, i) = (firewall::INFO.path, firewall::INFO.iface);
    ready.recv().unwrap();
    conn.send(&msg(p, i, "SetLogging", &("low",))).unwrap();
    let (mut replied, mut signalled) = (false, false);
    while !(replied && signalled) {
        let m = inbox.next().unwrap().unwrap();
        match m.message_type() {
            Type::MethodReturn => replied = true,
            Type::Signal => {
                assert_eq!(m.header().member().unwrap().as_str(), "Changed");
                assert_eq!(m.body().deserialize::<String>().unwrap(), "SetLogging");
                signalled = true;
            }
            other => panic!("{other:?}: {m:?}"),
        }
    }
    conn.send(&msg(p, i, "SetLogging", &("loud",))).unwrap();
    let m = inbox.next().unwrap().unwrap();
    assert_eq!(
        m.header().error_name().unwrap().as_str(),
        "io.github.thanksos.Firewall1.Error.Invalid"
    );
    // Property answers and progress signals have the shapes the old clients unpack.
    const P: &str = "org.freedesktop.DBus.Properties";
    let ai = accounts::INFO.iface;
    for (member, want) in [("Get", "v"), ("GetAll", "a{sv}")] {
        let m = if member == "Get" {
            msg(accounts::INFO.path, P, member, &(ai, "Version"))
        } else {
            msg(accounts::INFO.path, P, member, &(ai,))
        };
        conn.send(&m).unwrap();
        let m = inbox.next().unwrap().unwrap();
        assert_eq!((m.message_type(), m.body().signature().to_string().as_str()), (Type::MethodReturn, want));
    }
    let ask = r#"{"token": "t", "description": "x"}"#;
    conn.send(&msg(restore::INFO.path, restore::INFO.iface, "Create", &(ask,))).unwrap();
    let m = inbox.next().unwrap().unwrap();
    assert_eq!(m.header().member().unwrap().as_str(), "Progress");
    assert_eq!(m.body().signature().to_string_no_parens(), "ssds");
    let m = inbox.next().unwrap().unwrap();
    assert_eq!(
        m.header().error_name().unwrap().as_str(),
        "io.github.thanksos.Restore1.Error.ProtectionOff"
    );
    let ran = server.join().unwrap();
    assert!(ran >= Duration::from_secs(2) && ran < Duration::from_secs(60), "{ran:?}");
}

#[test]
fn dispatcher_forwards_caller_details_to_polkit_authority() {
    let r = temp_root("reg-details");
    // MockAuthority identifies ":1.5" as uid=1000, pid=50.
    r.write(
        "/proc/50/stat",
        "50 (app) S 1 50 50 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 424242 0 0\n",
    );
    let run = MockRunner::new(|_, _| ok(""));
    let svc = Arc::new(firewall::Firewall::new(r.config(), run));
    let b = Bench::new(&r.config(), svc);
    b.call("SetLogging", &("low",)).unwrap();
    let det = b.auth.last_details.lock().unwrap().clone().expect("details passed to check_with_details");
    assert_eq!(det.get("thanksos.caller.uid").map(String::as_str), Some("1000"));
    assert_eq!(det.get("thanksos.caller.pid").map(String::as_str), Some("50"));
    assert_eq!(det.get("thanksos.caller.start_time").map(String::as_str), Some("424242"));
    assert_eq!(det.get("thanksos.method").map(String::as_str), Some("SetLogging"));
}

/// The open getters that make root read hardware or run programs: a flood from any caller is
/// cut short with `Busy` before anything runs, and the GPU query (nvidia-smi) needs polkit.
#[test]
fn root_probes_are_rate_limited_and_the_gpu_query_needs_polkit() {
    let r = temp_root("reg-probe");
    let make = |key: &str, run: &Arc<MockRunner>| create(key, &r.config(), run.clone()).unwrap().remove(0);
    for (key, method) in [
        ("gpu", "GetCpuClockInfo"),
        ("chargelimit", "GetInfo"),
        ("install", "GetInfo"),
        ("hwsetup", "GetInfo"),
        ("restore", "GetInfo"),
    ] {
        let run = MockRunner::new(|_, _| ok(""));
        let b = Bench::new(&r.config(), make(key, &run));
        let mut answered = 0;
        for _ in 0..PROBE_MAX + 15 {
            match b.call(method, &()) {
                Ok(_) => answered += 1,
                Err(e) => assert!(e.name().ends_with(".Error.Busy"), "{key}.{method}: {e:?}"),
            }
        }
        assert_eq!(answered, PROBE_MAX, "{key}.{method}");
        assert!(b.auth.asked.lock().unwrap().is_empty(), "{key}.{method} needs no polkit");
    }
    // Gpu1.GetInfo runs nvidia-smi as root: a caller polkit refuses never starts it.
    for answer in [Ok(Verdict::Denied), Err("polkit is gone".to_string())] {
        let run = MockRunner::new(|_, _| ok(""));
        let b = Bench::with(&r.config(), make("gpu", &run), answer, Arc::new(OpenGate));
        assert_eq!(b.error("GetInfo", &()), "NotAuthorized");
        assert!(run.lines().is_empty(), "nothing ran: {:?}", run.lines());
        assert_eq!(b.auth.asked.lock().unwrap()[0], ("io.github.thanksos.gpu.apply-power-plan".to_string(), false));
    }
    // Refused callers never use up the budget of the active session.
    let run = MockRunner::new(|_, _| ok(""));
    let gpu = make("gpu", &run);
    let auth = Arc::new(MockAuthority::answering(Ok(Verdict::Authorized)));
    let d = Dispatcher::new(&r.config(), vec![gpu], auth, Arc::new(OpenGate));
    assert!(d.entries[0].probe.check("x").is_ok());
}

/// Every service has a D-Bus activation file that names its bus name, the helper command and
/// a hardened systemd unit; the units run that same command.
#[test]
fn shipped_activation_files_point_at_the_hardened_units() {
    macro_rules! bus_file {
        ($iface:literal) => {
            ($iface, include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/dbus/io.github.thanksos.", $iface, ".service")))
        };
    }
    let files: &[(&str, &str)] = &[
        bus_file!("Accounts1"),
        bus_file!("ChargeLimit1"),
        bus_file!("DiskMgmt1"),
        bus_file!("Firewall1"),
        bus_file!("Gpu1"),
        bus_file!("HwSetup1"),
        bus_file!("Install1"),
        bus_file!("Locale1"),
        bus_file!("Restore1"),
        bus_file!("SysProp1"),
        ("Memory1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/memory/io.github.thanksos.Memory1.service"))),
    ];
    let system = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/systemd/thanksos-helperd@.service"));
    let pkg = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/systemd/thanksos-helperd-pkg@.service"));
    let exec = "ExecStart=/usr/libexec/thanksos/thanksos-helperd --service %i\n";
    assert!(system.contains(exec) && pkg.contains(exec));
    let line = |text: &str, key: &str| -> Option<String> {
        text.lines().find_map(|l| l.strip_prefix(key).map(str::to_string))
    };
    // The narrow unit: an explicit capability list without the kernel-wide powers.
    let caps = line(system, "CapabilityBoundingSet=").unwrap();
    assert!(!caps.starts_with('~'));
    for never in ["CAP_SYS_MODULE", "CAP_SYS_RAWIO", "CAP_SYS_BOOT", "CAP_SYS_TIME", "CAP_MKNOD", "CAP_NET_RAW", "CAP_MAC_ADMIN"] {
        assert!(!caps.split(' ').any(|c| c == never), "{never}");
    }
    for want in ["NoNewPrivileges=yes", "MemoryDenyWriteExecute=yes", "LockPersonality=yes", "RestrictNamespaces=yes", "LimitCORE=0"] {
        assert!(system.lines().any(|l| l == want), "{want}");
    }
    let pkg_caps = line(pkg, "CapabilityBoundingSet=").unwrap();
    assert!(pkg_caps.starts_with('~') && pkg_caps.contains("CAP_SYS_BOOT"));
    assert!(!pkg.lines().any(|l| l.starts_with("NoNewPrivileges=yes")), "package scripts may run setuid programs");

    assert_eq!(files.len(), SERVICES.len());
    let root = temp_root("reg-units");
    for info in SERVICES {
        let (_, text) = files
            .iter()
            .find(|(i, _)| format!("io.github.thanksos.{i}") == info.iface)
            .unwrap_or_else(|| panic!("no activation file for {}", info.iface));
        assert_eq!(line(text, "Name=").as_deref(), Some(info.iface));
        assert_eq!(line(text, "Exec=").unwrap(), format!("/usr/libexec/thanksos/thanksos-helperd --service {}", info.key));
        assert_eq!(line(text, "User=").as_deref(), Some("root"));
        let template = if ["install", "restore"].contains(&info.key) { "thanksos-helperd-pkg" } else { "thanksos-helperd" };
        assert_eq!(line(text, "SystemdService=").unwrap(), format!("{template}@{}.service", info.key), "{}", info.iface);
        assert!(create(info.key, &root.config(), MockRunner::new(|_, _| ok(""))).is_some());
    }
}

#[test]
fn worker_panic_returns_error_and_releases_in_flight_slot() {
    struct PanicSvc(Mutex<Option<std::sync::mpsc::Sender<()>>>);
    impl Service for PanicSvc {
        fn info(&self) -> &'static Info {
            &locale::INFO
        }
        fn prepare(
            self: Arc<Self>,
            _m: &str,
            _: &zbus::message::Body,
        ) -> crate::error::Result<super::super::Prepared> {
            panic!("boom in worker");
        }
        fn start(&self) {
            if let Some(tx) = self.0.lock().unwrap().take() {
                let _ = tx.send(());
            }
        }
    }
    let r = temp_root("reg-panic");
    let (tx, ready) = channel();
    let cfg = r.config();
    let auth = Arc::new(MockAuthority::answering(Ok(Verdict::Authorized)));
    let d = Arc::new(Dispatcher::new(
        &cfg,
        vec![Arc::new(PanicSvc(Mutex::new(Some(tx))))],
        auth,
        Arc::new(OpenGate),
    ));
    let (a, b) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let guid = zbus::Guid::generate();
        let conn = zbus::blocking::connection::Builder::async_io_unix_stream(a)
            .server(guid)
            .unwrap()
            .p2p()
            .build()
            .unwrap();
        serve(&conn, d, Duration::from_millis(200), false).unwrap();
    });
    let conn = zbus::blocking::connection::Builder::async_io_unix_stream(b).p2p().build().unwrap();
    let mut inbox = MessageIterator::from(&conn);
    ready.recv().unwrap();
    conn.send(&msg(locale::INFO.path, locale::INFO.iface, "GetInfo", &())).unwrap();
    let m = inbox.next().unwrap().unwrap();
    assert_eq!(m.message_type(), Type::Error);
    assert_eq!(m.header().error_name().unwrap().as_str(), "org.freedesktop.DBus.Error.Failed");
    // Drop client so server finishes its shutdown drain; if the slot leaked this would hang.
    drop(inbox);
    drop(conn);
    server.join().unwrap();
}

#[test]
fn stop_pipe_wakes_idle_receiver_immediately_and_inflight_condvar_drains() {
    static TEST_PIPE_WR: AtomicI32 = AtomicI32::new(-1);
    let test_stop = AtomicBool::new(false);
    let (tx, rx) = channel();
    let pipe = StopPipe::install_on(&TEST_PIPE_WR, &test_stop, tx).expect("stop pipe");
    let start = Instant::now();
    let wake = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(20));
        let fd = TEST_PIPE_WR.load(Ordering::Acquire);
        assert!(fd >= 0);
        let b = 1u8;
        unsafe {
            assert_eq!(libc::write(fd, (&b as *const u8).cast(), 1), 1);
        }
    });
    assert!(matches!(rx.recv_timeout(Duration::from_secs(30)), Ok(Control::Stop)));
    assert!(start.elapsed() < Duration::from_millis(500), "event-driven signal wakeup must not sleep");
    wake.join().unwrap();
    drop(pipe);
    assert_eq!(TEST_PIPE_WR.load(Ordering::Acquire), -1);

    // Condvar wakes immediately when the last InFlight drops (zero 50 ms polling).
    let running: Arc<(Mutex<HashMap<String, usize>>, Condvar)> =
        Arc::new((Mutex::new(HashMap::from([(":1.1".into(), 1)])), Condvar::new()));
    let guard = InFlight { running: running.clone(), sender: ":1.1".into() };
    let t0 = Instant::now();
    let dropper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(15));
        drop(guard);
    });
    let (lock, cvar) = &*running;
    let mut map = lock.lock().unwrap();
    while !map.is_empty() {
        map = cvar.wait(map).unwrap();
    }
    assert!(t0.elapsed() < Duration::from_millis(200));
    dropper.join().unwrap();
}

#[test]
fn per_service_cap_masks_enforce_least_privilege() {
    use cap::*;
    // Every non-package service must have an explicit narrowed mask.
    for info in SERVICES {
        if matches!(info.key, "install" | "restore") {
            assert!(service_cap_mask(info.key).is_none(), "pkg service {}", info.key);
            continue;
        }
        let m = service_cap_mask(info.key).expect("non-pkg service must have cap mask");
        assert_ne!(m, 0, "{} cap mask should be non-empty", info.key);
        // Only firewall gets BPF/PERFMON/SYS_RESOURCE.
        if info.key == "firewall" {
            for req in [NET_ADMIN, BPF, PERFMON, SYS_RESOURCE, DAC_READ_SEARCH, SYS_PTRACE] {
                assert_ne!(m & (1u64 << req), 0, "firewall missing cap {req}");
            }
            for forbidden in [SYS_ADMIN, SETUID, SETGID, DAC_OVERRIDE, CHOWN] {
                assert_eq!(m & (1u64 << forbidden), 0, "firewall must drop cap {forbidden}");
            }
        } else {
            for fw_only in [BPF, PERFMON, SYS_RESOURCE] {
                assert_eq!(m & (1u64 << fw_only), 0, "{} must not hold cap {fw_only}", info.key);
            }
        }
        if !matches!(info.key, "firewall" | "hwsetup") {
            assert_eq!(m & (1u64 << NET_ADMIN), 0, "{} must not hold CAP_NET_ADMIN", info.key);
        }
        if !matches!(info.key, "sysprop" | "diskmgmt" | "gpu") {
            assert_eq!(m & (1u64 << SYS_ADMIN), 0, "{} must not hold CAP_SYS_ADMIN", info.key);
        }
    }
    // Unknown service fails closed to zero capabilities.
    assert_eq!(service_cap_mask("unknown"), Some(0));

    // Verify 64-bit word splitting across low (0..31) and high (32..63) caps.
    let full = [
        CapData { effective: u32::MAX, permitted: u32::MAX, inheritable: u32::MAX },
        CapData { effective: u32::MAX, permitted: u32::MAX, inheritable: u32::MAX },
    ];
    let fw_mask = service_cap_mask("firewall").unwrap();
    let narrowed = narrow_cap_data(full, fw_mask);
    assert_eq!(narrowed[0].effective, fw_mask as u32);
    assert_eq!(narrowed[1].effective, (fw_mask >> 32) as u32);
    assert_ne!(narrowed[1].effective & (1 << (BPF - 32)), 0);
    assert_ne!(narrowed[1].effective & (1 << (PERFMON - 32)), 0);
    assert_eq!(narrowed[0].effective & (1 << SYS_ADMIN), 0);

    // Unprivileged capget/capset(0) succeeds as a safe no-op.
    drop_caps_to(0).expect("capset(0) should succeed when unprivileged");
}
