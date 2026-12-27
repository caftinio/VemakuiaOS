// Tests moved from src/ssh_firewall.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::test_bus::PrivateBus;
use std::cell::RefCell;
use zbus::blocking::MessageIterator;
use zbus::message::{Flags, Type as MsgType};
use zbus::zvariant::OwnedValue;

fn rule(id: &str, extra: Value) -> Value {
    let mut r = json!({
        "id": id, "name": "x", "direction": "in", "action": "allow", "protocol": "tcp",
        "local_ports": "22", "remote_ports": "", "local_addresses": [], "remote_addresses": [],
        "profiles": ["private", "public"], "app": "", "program": "", "interface": "", "enabled": true,
    });
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    r
}

fn state(enabled: bool, rules: Vec<Value>) -> Value {
    json!({"enabled": enabled, "categories": {"eth0": "private", "wlan0": "public"}, "rules": rules,
           "profiles": [{"name": "OpenSSH", "ports": "22/tcp"}, {"name": "Web", "ports": "80,443/tcp"}]})
}

/// Our rule as the firewall lists it.
fn ours(id: &str) -> Value {
    let mut r = ssh_rule();
    r["id"] = json!(id);
    r
}

fn with(mut r: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    r
}

#[test]
fn ownership_is_our_name_and_description() {
    assert!(is_owned_rule(&ours("r1")));
    assert!(is_owned_rule(&with(ours("r1"), json!({"name": LEGACY_RULE_NAME, "enabled": false}))));
    for extra in [
        json!({"description": "mine"}),
        json!({"description": ""}),
        json!({"name": "My SSH"}),
        json!({"id": ""}),
        json!({"id": "block-all-public"}),
    ] {
        assert!(!is_owned_rule(&with(ours("r1"), extra.clone())), "{extra}");
    }
    // An administrator's rule with our name only, or exactly equivalent traffic: not ours.
    assert!(!is_owned_rule(&rule("r2", json!({"name": RULE_NAME}))));
    assert!(!is_owned_rule(&rule("r3", json!({}))));
}

#[test]
fn our_rule_is_private_and_local_addresses_only() {
    let r = ssh_rule();
    assert_eq!(r["profiles"], json!(["private"]));
    let src: Vec<&str> = r["remote_addresses"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for net in ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "fc00::/7", "fe80::/10"] {
        assert!(src.contains(&net), "{net}");
    }
    assert!(src.len() <= 10, "the firewall takes at most 10 addresses per rule");
    assert!(!src.iter().any(|a| a.ends_with("/0")), "never any address");
    assert_eq!((r["local_ports"].as_str(), r["protocol"].as_str(), r["direction"].as_str()), (Some("22"), Some("tcp"), Some("in")));
    assert_eq!((r["name"].as_str(), r["description"].as_str()), (Some(RULE_NAME), Some(RULE_DESCRIPTION)));
    assert!(r.get("interface").is_none());
    // Only fields the firewall helper knows (its FIELDS list).
    let known = [
        "name", "description", "group", "direction", "action", "protocol", "local_ports", "remote_ports",
        "local_addresses", "remote_addresses", "profiles", "app", "program", "interface", "enabled",
    ];
    assert!(r.as_object().unwrap().keys().all(|k| known.contains(&k.as_str())));
    assert!(is_canonical(&ours("r1")));
    assert!(!is_canonical(&with(ours("r1"), json!({"profiles": ["private", "public"]}))));
    assert!(!is_canonical(&with(ours("r1"), json!({"remote_addresses": []}))));
    assert!(!is_canonical(&with(ours("r1"), json!({"enabled": false}))));
    // The order of the address list does not matter.
    let mut rev: Vec<&str> = LAN_SOURCES.to_vec();
    rev.reverse();
    assert!(is_canonical(&with(ours("r1"), json!({"remote_addresses": rev}))));
}

#[test]
fn open_adds_ours_once_and_never_touches_administrator_rules() {
    assert_eq!(plan_open(&state(false, vec![])), OpenPlan::Off);
    assert_eq!(plan_open(&state(true, vec![])), OpenPlan::Add(ssh_rule()));
    // Ours already there as it should be: nothing.
    assert_eq!(plan_open(&state(true, vec![ours("r1")])), OpenPlan::Covered);
    // Ours switched off: switched on again (no second rule).
    let off = with(ours("r1"), json!({"enabled": false}));
    assert_eq!(plan_open(&state(true, vec![off.clone()])), OpenPlan::Update("r1".into(), ssh_rule()));
    // Ours from an earlier version, open to any address: narrowed to the local network.
    let legacy = with(ours("r2"), json!({"name": LEGACY_RULE_NAME, "remote_addresses": [], "profiles": ["private", "public"]}));
    let plan = plan_open(&state(true, vec![rule("a1", json!({})), legacy]));
    assert_eq!(plan, OpenPlan::Update("r2".into(), ssh_rule()));

    // Administrator rules that already let SSH in from the local network: left alone.
    for extra in [
        json!({}),
        json!({"profiles": ["private"]}),
        json!({"local_ports": "20:30", "name": "range"}),
        json!({"local_ports": "", "protocol": "any"}),
        json!({"action": "limit"}),
        json!({"app": "OpenSSH", "protocol": "any", "local_ports": ""}),
        json!({"remote_addresses": LAN_SOURCES}),
    ] {
        assert_eq!(plan_open(&state(true, vec![rule("a1", extra.clone())])), OpenPlan::Covered, "{extra}");
        // Even with our own rule switched off next to it: no second allow.
        assert_eq!(plan_open(&state(true, vec![rule("a1", extra.clone()), off.clone()])), OpenPlan::Covered, "{extra}");
    }
    // Administrator rules that do not: ours is added; theirs is never changed or switched on.
    for extra in [
        json!({"enabled": false}),
        json!({"profiles": ["public"]}),
        json!({"remote_addresses": ["192.168.1.0/24"]}),
        json!({"interface": "eth0"}),
        json!({"program": "/usr/sbin/sshd"}),
        json!({"local_ports": "2222"}),
        json!({"protocol": "udp"}),
        json!({"action": "deny"}),
        json!({"direction": "out"}),
    ] {
        assert_eq!(plan_open(&state(true, vec![rule("a1", extra.clone())])), OpenPlan::Add(ssh_rule()), "{extra}");
    }
}

#[test]
fn close_removes_only_our_rules() {
    let st = state(
        true,
        vec![
            ours("r1"),
            with(ours("r2"), json!({"name": LEGACY_RULE_NAME, "enabled": false})),
            rule("a1", json!({})),
            rule("a2", json!({"enabled": false, "name": RULE_NAME})),
            rule("a3", json!({"local_ports": "8080"})),
            rule("block-all-public", json!({"action": "deny"})),
        ],
    );
    let (ids, still) = plan_close(&st);
    assert_eq!(ids, ["r1", "r2"]);
    assert!(still, "a1 still allows 22/tcp");
    // A source-limited administrator rule still lets SSH in too.
    let st = state(true, vec![ours("r1"), rule("a1", json!({"remote_addresses": ["10.1.0.0/16"]}))]);
    assert_eq!(plan_close(&st), (vec!["r1".to_string()], true));
    let (ids, still) = plan_close(&state(true, vec![ours("r1"), rule("a3", json!({"local_ports": "8080"}))]));
    assert_eq!((ids, still), (vec!["r1".to_string()], false));
    // Firewall off: our rule still goes, nothing "still allowed".
    assert_eq!(plan_close(&state(false, vec![ours("r1"), rule("a1", json!({}))])), (vec!["r1".to_string()], false));
    assert_eq!(plan_close(&json!({})), (vec![], false));
    // Only administrator rules: nothing to remove.
    assert_eq!(plan_close(&state(true, vec![rule("a1", json!({}))])), (vec![], true));
}

#[test]
fn ssh_stays_blocked_on_a_public_network_unless_a_rule_allows_it() {
    let st = state(true, vec![ours("r1")]);
    assert!(!blocked_here(&st, Some("eth0")), "private network");
    assert!(blocked_here(&st, Some("wlan0")), "public network");
    assert!(blocked_here(&st, Some("enp9s0")), "unknown is public to the firewall");
    assert!(!blocked_here(&st, None));
    assert!(!blocked_here(&state(false, vec![]), Some("wlan0")), "firewall off");
    // An administrator's rule for public networks lets it through.
    let st = state(true, vec![ours("r1"), rule("a1", json!({"profiles": ["public"]}))]);
    assert!(!blocked_here(&st, Some("wlan0")));
}

/// Records calls and answers from a script.
#[derive(Default)]
struct FakeFw {
    st: RefCell<Option<Result<Option<Value>, PkgError>>>,
    change: RefCell<Option<PkgError>>,
    calls: RefCell<Vec<String>>,
}
impl FakeFw {
    fn with(st: Result<Option<Value>, PkgError>) -> Self {
        Self { st: RefCell::new(Some(st)), ..Default::default() }
    }
    fn failing(self, e: PkgError) -> Self {
        *self.change.borrow_mut() = Some(e);
        self
    }
    fn done(&self, what: String) -> Result<(), PkgError> {
        self.calls.borrow_mut().push(what);
        match self.change.borrow().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}
impl FirewallOps for FakeFw {
    fn state(&self) -> Result<Option<Value>, PkgError> {
        self.calls.borrow_mut().push("state".into());
        self.st.borrow().clone().unwrap()
    }
    fn add_rule(&self, rule: &Value) -> Result<String, PkgError> {
        assert_eq!(rule["remote_addresses"], json!(LAN_SOURCES), "always the local network only");
        self.done(format!("add {} {}", rule["local_ports"], rule["profiles"])).map(|()| "rnew".into())
    }
    fn update_rule(&self, id: &str, rule: &Value) -> Result<String, PkgError> {
        self.done(format!("update {id} {}", rule["profiles"])).map(|()| id.into())
    }
    fn delete_rules(&self, ids: &[String]) -> Result<(), PkgError> {
        self.done(format!("delete {}", ids.join(",")))
    }
}

#[test]
fn open_and_close_steps() {
    let fw = FakeFw::with(Ok(None));
    assert_eq!(open_port(&fw, Some("eth0")), (FwStep::Unavailable, false));
    assert_eq!(close_port(&fw), FwStep::Unavailable);
    assert_eq!(*fw.calls.borrow(), ["state", "state"]);

    let fw = FakeFw::with(Ok(Some(state(false, vec![]))));
    assert_eq!(open_port(&fw, Some("eth0")), (FwStep::Off, false));
    assert_eq!(*fw.calls.borrow(), ["state"]);

    let fw = FakeFw::with(Ok(Some(state(true, vec![]))));
    assert_eq!(open_port(&fw, Some("eth0")), (FwStep::Added("rnew".into()), false));
    assert_eq!(*fw.calls.borrow(), ["state", r#"add "22" ["private"]"#]);
    // On a public network the rule is still Private only: SSH stays blocked there.
    let fw = FakeFw::with(Ok(Some(state(true, vec![]))));
    assert_eq!(open_port(&fw, Some("wlan0")), (FwStep::Added("rnew".into()), true));
    assert_eq!(*fw.calls.borrow(), ["state", r#"add "22" ["private"]"#]);

    let fw = FakeFw::with(Ok(Some(state(true, vec![ours("r1")]))));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::AlreadyAllowed);
    assert_eq!(*fw.calls.borrow(), ["state"]);

    let fw = FakeFw::with(Ok(Some(state(true, vec![with(ours("r1"), json!({"enabled": false}))]))));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::Updated);
    assert_eq!(*fw.calls.borrow(), ["state", r#"update r1 ["private"]"#]);

    // Password dialog closed / helper refused.
    let fw = FakeFw::with(Ok(Some(state(true, vec![])))).failing(PkgError::new("Dismissed", "closed"));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::Dismissed);
    let fw = FakeFw::with(Ok(Some(state(true, vec![])))).failing(PkgError::new("Invalid", "bad rule"));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::Failed("bad rule".into()));
    let fw = FakeFw::with(Err(PkgError::new("Bus", "no bus")));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::Failed("no bus".into()));

    // Close.
    let fw = FakeFw::with(Ok(Some(state(true, vec![ours("r1"), rule("a3", json!({"local_ports": "22,80"}))]))));
    assert_eq!(close_port(&fw), FwStep::Removed { removed: 1, still_allowed: true });
    assert_eq!(*fw.calls.borrow(), ["state", "delete r1"]);
    let fw = FakeFw::with(Ok(Some(state(true, vec![rule("a5", json!({"local_ports": "8080"}))]))));
    assert_eq!(close_port(&fw), FwStep::NothingToRemove { still_allowed: false });
    assert_eq!(*fw.calls.borrow(), ["state"]);
    let fw = FakeFw::with(Ok(Some(state(true, vec![ours("r1")])))).failing(PkgError::new("NotAuthorized", "no"));
    assert_eq!(close_port(&fw), FwStep::Dismissed);
    assert!(FwStep::Dismissed.is_problem() && FwStep::Failed(String::new()).is_problem() && !FwStep::Updated.is_problem());
}

#[test]
fn administrator_rule_is_untouched_on_open_and_close() {
    // An administrator's own port-22 rule, switched off, and one for public networks.
    let admin_off = rule("a1", json!({"enabled": false, "name": "Admin SSH"}));
    let admin_pub = rule("a2", json!({"profiles": ["public"], "name": "Admin SSH public"}));
    let fw = FakeFw::with(Ok(Some(state(true, vec![admin_off.clone(), admin_pub.clone()]))));
    assert_eq!(open_port(&fw, Some("eth0")).0, FwStep::Added("rnew".into()));
    let st = state(true, vec![admin_off, admin_pub, ours("rnew")]);
    let fw2 = FakeFw::with(Ok(Some(st)));
    assert_eq!(close_port(&fw2), FwStep::Removed { removed: 1, still_allowed: true });
    for c in fw.calls.borrow().iter().chain(fw2.calls.borrow().iter()) {
        assert!(!c.contains("a1") && !c.contains("a2"), "{c}");
    }
    assert_eq!(fw2.calls.borrow().last().unwrap(), "delete rnew");
}

#[test]
fn errors_and_fields() {
    assert_eq!(error_from_reply("io.github.thanksos.Firewall1.Error.Dismissed", "x").kind, "Dismissed");
    assert!(error_from_reply("io.github.thanksos.Firewall1.Error.Dismissed", "x").dismissed());
    assert_eq!(error_from_reply("org.freedesktop.DBus.Error.ServiceUnknown", "").kind, "NotInstalled");
    assert_eq!(error_from_reply("io.github.thanksos.Firewall1.Error.Invalid", " bad ").message, "bad");
    let f = rule_fields(&ssh_rule());
    assert_eq!(f["local_ports"], ZValue::from("22"));
    assert_eq!(f["enabled"], ZValue::Bool(true));
    assert_eq!(f["profiles"], ZValue::from(vec!["private".to_string()]));
    assert_eq!(f["remote_addresses"], ZValue::from(LAN_SOURCES.iter().map(|a| a.to_string()).collect::<Vec<_>>()));
    assert_eq!(f.len(), 10);
    // A firewall that never answers is a typed "no reply", not a hang.
    let timed_out = zbus::Error::InputOutput(std::sync::Arc::new(std::io::Error::new(std::io::ErrorKind::TimedOut, "x")));
    assert_eq!(zerr(timed_out).kind, "NoReply");
}

/// Stand-in `Firewall1`: answers `GetState` with `st`, records each change call with its
/// arguments and answers it with `change` (`Ok` = success, `Err((name, detail))`).
fn fake_firewall(
    bus: &PrivateBus,
    st: Value,
    change: Result<(), (&'static str, &'static str)>,
    calls: usize,
) -> std::thread::JoinHandle<Vec<(String, bool, Value)>> {
    let conn = bus.connect();
    conn.request_name(BUS_NAME).unwrap();
    std::thread::spawn(move || {
        let mut it = MessageIterator::from(&conn);
        let mut seen = Vec::new();
        while seen.len() < calls {
            let msg = it.next().unwrap().unwrap();
            let hdr = msg.header();
            if msg.message_type() != MsgType::MethodCall || hdr.interface().map(|i| i.as_str()) != Some(IFACE) {
                continue;
            }
            let member = hdr.member().unwrap().as_str().to_string();
            let interactive = msg.primary_header().flags().contains(Flags::AllowInteractiveAuth);
            let args = match member.as_str() {
                "AddRule" => {
                    let (m,): (HashMap<String, OwnedValue>,) = msg.body().deserialize().unwrap();
                    json!(m.iter().map(|(k, v)| (k.clone(), format!("{:?}", **v))).collect::<HashMap<_, _>>())
                }
                "UpdateRule" => {
                    let (id, m): (String, HashMap<String, OwnedValue>) = msg.body().deserialize().unwrap();
                    json!({"id": id, "n": m.len()})
                }
                "DeleteRules" => json!(msg.body().deserialize::<(Vec<String>,)>().unwrap().0),
                _ => Value::Null,
            };
            match (member.as_str(), change) {
                ("GetState", _) => conn.reply(&hdr, &(st.to_string(),)).unwrap(),
                (_, Err((name, detail))) => {
                    conn.reply_error(&hdr, zbus::names::ErrorName::try_from(name).unwrap(), &(detail,)).unwrap()
                }
                ("DeleteRules", Ok(())) => conn.reply(&hdr, &()).unwrap(),
                (_, Ok(())) => conn.reply(&hdr, &("rnew",)).unwrap(),
            }
            seen.push((member, interactive, args));
        }
        seen
    })
}

#[test]
fn firewall_client_end_to_end_on_a_private_bus() {
    let Some(bus) = PrivateBus::start() else {
        eprintln!("dbus-daemon not available: skipped");
        return;
    };
    // Nobody owns the name: no firewall.
    assert_eq!(HelperFirewall::new(bus.connect()).state(), Ok(None));
    assert_eq!(open_port(&HelperFirewall::new(bus.connect()), Some("eth0")).0, FwStep::Unavailable);

    // Open: GetState (no prompt), then AddRule with the password prompt allowed.
    let server = fake_firewall(&bus, state(true, vec![]), Ok(()), 2);
    let step = open_port(&HelperFirewall::new(bus.connect()), Some("wlan0"));
    let seen = server.join().unwrap();
    assert_eq!(step, (FwStep::Added("rnew".into()), true));
    assert_eq!((seen[0].0.as_str(), seen[0].1), ("GetState", false));
    assert_eq!((seen[1].0.as_str(), seen[1].1), ("AddRule", true));
    let a = &seen[1].2;
    assert!(a["local_ports"].as_str().unwrap().contains("22"), "{a}");
    assert!(a["profiles"].as_str().unwrap().contains("private"), "{a}");
    assert!(!a["profiles"].as_str().unwrap().contains("public"), "{a}");
    assert!(a["remote_addresses"].as_str().unwrap().contains("192.168.0.0/16"), "{a}");
    assert!(a["remote_addresses"].as_str().unwrap().contains("fe80::/10"), "{a}");
    assert!(a["name"].as_str().unwrap().contains(RULE_NAME), "{a}");
    assert!(a["description"].as_str().unwrap().contains(RULE_DESCRIPTION), "{a}");

    // Switch our own rule back on through UpdateRule.
    let server = fake_firewall(&bus, state(true, vec![with(ours("r9"), json!({"enabled": false}))]), Ok(()), 2);
    assert_eq!(open_port(&HelperFirewall::new(bus.connect()), Some("eth0")).0, FwStep::Updated);
    let seen = server.join().unwrap();
    assert_eq!((seen[1].0.as_str(), seen[1].1, seen[1].2["id"].as_str()), ("UpdateRule", true, Some("r9")));

    // Close: DeleteRules with exactly our ids.
    let st = state(true, vec![ours("r1"), rule("a1", json!({"enabled": false})), rule("a5", json!({"local_ports": "8080"}))]);
    let server = fake_firewall(&bus, st, Ok(()), 2);
    assert_eq!(close_port(&HelperFirewall::new(bus.connect())), FwStep::Removed { removed: 1, still_allowed: false });
    let seen = server.join().unwrap();
    assert_eq!((seen[1].0.as_str(), seen[1].1, &seen[1].2), ("DeleteRules", true, &json!(["r1"])));

    // Password dialog closed: a typed error, reported as Dismissed.
    let server = fake_firewall(&bus, state(true, vec![]), Err(("io.github.thanksos.Firewall1.Error.Dismissed", "closed")), 2);
    assert_eq!(open_port(&HelperFirewall::new(bus.connect()), Some("eth0")).0, FwStep::Dismissed);
    server.join().unwrap();

    // The firewall refuses: its message comes through.
    let server = fake_firewall(&bus, state(true, vec![]), Err(("io.github.thanksos.Firewall1.Error.Invalid", "a rule needs a name")), 2);
    assert_eq!(open_port(&HelperFirewall::new(bus.connect()), Some("eth0")).0, FwStep::Failed("a rule needs a name".into()));
    server.join().unwrap();
}
