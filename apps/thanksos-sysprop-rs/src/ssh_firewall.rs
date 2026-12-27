//! Port 22/tcp in the THANKSOS firewall for "Enable SSH access".
//!
//! * Pure planning over the firewall's own `GetState` JSON. Only the rule System Properties
//!   added is ever changed or removed: it carries our name and description. Rules an
//!   administrator made (any other name or description) are never touched; when one already
//!   lets SSH in from the local network, no second rule is added.
//! * The rule we add answers on Private networks only, and only to local addresses (RFC 1918,
//!   IPv4 link-local, IPv6 ULA and link-local). Anything wider is the user's own rule to make.
//! * [`HelperFirewall`]: `io.github.thanksos.Firewall1` (`thanksos-helperd`) over the system bus. Reads
//!   never prompt; every change asks polkit (the helper itself refuses automation sessions).
//!   Every call has a bounded wait.

use std::collections::HashMap;

use serde_json::{json, Value};
use zbus::blocking::Connection;
use zbus::zvariant::Value as ZValue;

use crate::remote_ssh::{ports_cover, proto_has_tcp, PkgError};
use crate::sysbus::{bounded, CHANGE_TIMEOUT, NO_ANSWER, QUERY_TIMEOUT};

pub const BUS_NAME: &str = "io.github.thanksos.Firewall1";
pub const OBJ_PATH: &str = "/io/github/thanksos/Firewall1";
pub const IFACE: &str = "io.github.thanksos.Firewall1";
const ERR_PREFIX: &str = "io.github.thanksos.Firewall1.Error.";

/// Name of the rule System Properties adds (shown in the firewall's rule list).
pub const RULE_NAME: &str = "SSH from local network (System Properties)";
/// Name the rule had in earlier versions (same description): still ours.
pub const LEGACY_RULE_NAME: &str = "SSH (port 22)";
pub const RULE_GROUP: &str = "SSH";
/// Together with the name, marks the rule as ours.
pub const RULE_DESCRIPTION: &str = "Added by System Properties (Enable SSH access).";
/// Sources our rule lets in: private IPv4 (RFC 1918), IPv4 link-local, IPv6 ULA and link-local.
pub const LAN_SOURCES: &[&str] =
    &["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "fc00::/7", "fe80::/10"];
/// Network type our rule covers.
pub const RULE_PROFILES: &[&str] = &["private"];
const SSH_PORT: u16 = 22;
/// Rule ids owned by a built-in switch (Block all, VPN kill switch): never ours to change.
const PROTECTED: &[&str] = &["block-all-", "killswitch-"];

/// The firewall calls "Enable SSH access" needs.
pub trait FirewallOps {
    /// `GetState` as JSON; `Ok(None)` when no firewall service is installed.
    fn state(&self) -> Result<Option<Value>, PkgError>;
    /// Returns the new rule's id.
    fn add_rule(&self, rule: &Value) -> Result<String, PkgError>;
    fn update_rule(&self, id: &str, rule: &Value) -> Result<String, PkgError>;
    fn delete_rules(&self, ids: &[String]) -> Result<(), PkgError>;
}

/// What happened to port 22/tcp in the firewall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FwStep {
    /// No firewall service on this system: nothing filters the port here.
    Unavailable,
    /// The firewall is switched off: nothing to open.
    Off,
    /// Our rule, or an administrator's rule, already lets SSH in from the local network.
    AlreadyAllowed,
    /// Our rule was added (its id).
    Added(String),
    /// Our earlier rule was switched back on or brought back to the local-network scope.
    Updated,
    /// None of our rules to remove; `still_allowed`: other rules allow 22/tcp.
    NothingToRemove { still_allowed: bool },
    /// `removed` rules of ours were deleted; `still_allowed`: other rules allow 22/tcp.
    Removed { removed: usize, still_allowed: bool },
    /// The password dialog was closed: the firewall was not changed.
    Dismissed,
    /// The firewall refused or failed (its message).
    Failed(String),
}

impl FwStep {
    /// The firewall part did not do what was asked.
    #[cfg(test)]
    pub fn is_problem(&self) -> bool {
        matches!(self, Self::Dismissed | Self::Failed(_))
    }
}

fn s<'a>(r: &'a Value, k: &str) -> &'a str {
    r.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

fn list(r: &Value, k: &str) -> Vec<String> {
    match r.get(k) {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        Some(Value::String(t)) => t.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => Vec::new(),
    }
}

fn protected(r: &Value) -> bool {
    let id = s(r, "id");
    PROTECTED.iter().any(|p| id.starts_with(p))
}

fn any_ports(p: &str) -> bool {
    p.is_empty() || p.eq_ignore_ascii_case("any")
}

/// The rule System Properties added (now or in an earlier version): our description and one of
/// our names. Nothing else is ever changed or removed.
pub fn is_owned_rule(r: &Value) -> bool {
    s(r, "description") == RULE_DESCRIPTION
        && matches!(s(r, "name"), RULE_NAME | LEGACY_RULE_NAME)
        && !s(r, "id").is_empty()
        && !protected(r)
}

/// The rule System Properties adds.
pub fn ssh_rule() -> Value {
    json!({
        "name": RULE_NAME,
        "description": RULE_DESCRIPTION,
        "group": RULE_GROUP,
        "direction": "in",
        "action": "allow",
        "protocol": "tcp",
        "local_ports": "22",
        "remote_addresses": LAN_SOURCES,
        "profiles": RULE_PROFILES,
        "enabled": true,
    })
}

fn same_set(a: &[String], b: &[&str]) -> bool {
    a.len() == b.len() && b.iter().all(|x| a.iter().any(|y| y == x))
}

/// Our rule exactly as [`ssh_rule`] makes it (switched on, local network, Private only).
fn is_canonical(r: &Value) -> bool {
    is_owned_rule(r)
        && s(r, "name") == RULE_NAME
        && s(r, "group") == RULE_GROUP
        && r.get("enabled").and_then(Value::as_bool) == Some(true)
        && s(r, "direction") == "in"
        && s(r, "action") == "allow"
        && s(r, "protocol") == "tcp"
        && s(r, "local_ports") == "22"
        && any_ports(s(r, "remote_ports"))
        && list(r, "local_addresses").is_empty()
        && same_set(&list(r, "remote_addresses"), LAN_SOURCES)
        && same_set(&list(r, "profiles"), RULE_PROFILES)
        && s(r, "app").is_empty()
        && s(r, "program").is_empty()
        && s(r, "interface").is_empty()
}

/// An application profile (`ports` like `22/tcp` or `80,443/tcp|53/udp`) that covers 22/tcp.
fn profile_covers(st: &Value, app: &str) -> bool {
    st.get("profiles").and_then(Value::as_array).is_some_and(|ps| {
        ps.iter().any(|p| {
            s(p, "name") == app
                && s(p, "ports").split('|').any(|part| {
                    let (ports, proto) = part.split_once('/').unwrap_or((part, ""));
                    proto_has_tcp(proto) && ports_cover(ports, SSH_PORT)
                })
        })
    })
}

/// An enabled inbound allow rule whose ports and protocol include 22/tcp (any other condition).
fn allows_22(st: &Value, r: &Value) -> bool {
    if r.get("enabled").and_then(Value::as_bool) != Some(true)
        || s(r, "direction") != "in"
        || !matches!(s(r, "action"), "allow" | "limit")
        || protected(r)
    {
        return false;
    }
    let app = s(r, "app");
    if !app.is_empty() {
        return profile_covers(st, app);
    }
    let proto = s(r, "protocol").to_ascii_lowercase();
    let ports = s(r, "local_ports");
    matches!(proto.as_str(), "" | "any" | "tcp") && (any_ports(ports) || ports_cover(ports, SSH_PORT))
}

/// Lets SSH in on every network type in `need`, from at least every local address, with no
/// interface, program, source-port or local-address condition.
fn covers_lan(st: &Value, r: &Value, need: &[&str]) -> bool {
    let remote = list(r, "remote_addresses");
    let profiles = list(r, "profiles");
    allows_22(st, r)
        && any_ports(s(r, "remote_ports"))
        && list(r, "local_addresses").is_empty()
        && s(r, "program").is_empty()
        && s(r, "interface").is_empty()
        && (remote.is_empty() || LAN_SOURCES.iter().all(|a| remote.iter().any(|x| x == a)))
        && need.iter().all(|n| profiles.iter().any(|p| p == n))
}

fn rules(st: &Value) -> impl Iterator<Item = &Value> {
    st.get("rules").and_then(Value::as_array).into_iter().flatten()
}

/// The firewall is on, the default-route interface `iface` is not a Private network (unknown
/// counts as public, as the firewall treats it), and no rule lets SSH in on public networks:
/// SSH stays blocked on this network until the user decides otherwise in the firewall.
pub fn blocked_here(st: &Value, iface: Option<&str>) -> bool {
    let Some(i) = iface else { return false };
    let on = st.get("enabled").and_then(Value::as_bool) == Some(true);
    let category = st.get("categories").and_then(|c| c.get(i)).and_then(Value::as_str);
    on && category != Some("private") && !rules(st).any(|r| allows_22(st, r) && list(r, "profiles").iter().any(|p| p == "public"))
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpenPlan {
    /// Firewall switched off.
    Off,
    /// Already allowed (by our rule as it should be, or by an administrator's rule).
    Covered,
    Add(Value),
    /// Bring our rule `id` back to [`ssh_rule`] (switched on, local network only).
    Update(String, Value),
}

pub fn plan_open(st: &Value) -> OpenPlan {
    if st.get("enabled").and_then(Value::as_bool) != Some(true) {
        return OpenPlan::Off;
    }
    let owned: Vec<&Value> = rules(st).filter(|r| is_owned_rule(r)).collect();
    if owned.iter().any(|r| is_canonical(r)) {
        return OpenPlan::Covered;
    }
    let update = |r: &Value| OpenPlan::Update(s(r, "id").to_string(), ssh_rule());
    // Ours and switched on, but wider than the local network (an earlier version): narrow it.
    if let Some(r) = owned.iter().find(|r| r.get("enabled").and_then(Value::as_bool) == Some(true)) {
        return update(r);
    }
    // An administrator's rule already does it: no second rule.
    if rules(st).any(|r| !is_owned_rule(r) && covers_lan(st, r, RULE_PROFILES)) {
        return OpenPlan::Covered;
    }
    // Ours but switched off: switch it back on rather than adding another.
    if let Some(r) = owned.first() {
        return update(r);
    }
    OpenPlan::Add(ssh_rule())
}

/// Ids of our rules to delete, and whether other enabled rules would still let 22/tcp in (only
/// while the firewall is on).
pub fn plan_close(st: &Value) -> (Vec<String>, bool) {
    let ids: Vec<String> = rules(st).filter(|r| is_owned_rule(r)).map(|r| s(r, "id").to_string()).collect();
    let on = st.get("enabled").and_then(Value::as_bool) == Some(true);
    let still = on && rules(st).any(|r| !is_owned_rule(r) && allows_22(st, r));
    (ids, still)
}

fn step_err(e: PkgError) -> FwStep {
    if e.dismissed() {
        FwStep::Dismissed
    } else {
        FwStep::Failed(e.message)
    }
}

/// Make sure SSH gets through the firewall from the local network (when it is on). Never fails
/// the caller: the outcome says what happened. Also says whether SSH stays blocked on the
/// current network (see [`blocked_here`]).
pub fn open_port(fw: &dyn FirewallOps, iface: Option<&str>) -> (FwStep, bool) {
    let st = match fw.state() {
        Ok(None) => return (FwStep::Unavailable, false),
        Ok(Some(st)) => st,
        Err(e) => return (step_err(e), false),
    };
    let here = blocked_here(&st, iface);
    let step = match plan_open(&st) {
        OpenPlan::Off => FwStep::Off,
        OpenPlan::Covered => FwStep::AlreadyAllowed,
        OpenPlan::Add(rule) => fw.add_rule(&rule).map_or_else(step_err, FwStep::Added),
        OpenPlan::Update(id, rule) => fw.update_rule(&id, &rule).map_or_else(step_err, |_| FwStep::Updated),
    };
    (step, here)
}

/// Remove the rules System Properties added, never anything else.
pub fn close_port(fw: &dyn FirewallOps) -> FwStep {
    let st = match fw.state() {
        Ok(None) => return FwStep::Unavailable,
        Ok(Some(st)) => st,
        Err(e) => return step_err(e),
    };
    let (ids, still_allowed) = plan_close(&st);
    if ids.is_empty() {
        return FwStep::NothingToRemove { still_allowed };
    }
    match fw.delete_rules(&ids) {
        Ok(()) => FwStep::Removed { removed: ids.len(), still_allowed },
        Err(e) => step_err(e),
    }
}

// ---------------------------------------------------------------------------
// D-Bus client
// ---------------------------------------------------------------------------

/// A D-Bus error as a [`PkgError`] (`kind` from `...Firewall1.Error.<Kind>`).
pub fn error_from_reply(name: &str, detail: &str) -> PkgError {
    let kind = if let Some(k) = name.strip_prefix(ERR_PREFIX) {
        k
    } else {
        match name {
            "org.freedesktop.DBus.Error.ServiceUnknown" | "org.freedesktop.DBus.Error.NameHasNoOwner" => "NotInstalled",
            "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" => {
                "NotAuthorized"
            }
            "org.freedesktop.DBus.Error.NoReply" => "NoReply",
            _ => "Bus",
        }
    };
    let message = if detail.trim().is_empty() { name.to_string() } else { detail.trim().to_string() };
    PkgError::new(kind, message)
}

fn zerr(e: zbus::Error) -> PkgError {
    if crate::sysbus::is_timeout(&e) {
        return PkgError::new("NoReply", NO_ANSWER);
    }
    match &e {
        zbus::Error::MethodError(name, detail, _) => error_from_reply(name.as_str(), detail.as_deref().unwrap_or("")),
        _ => PkgError::new("Bus", e.to_string()),
    }
}

/// JSON rule fields as the `a{sv}` the firewall takes (texts, booleans, lists of texts).
pub fn rule_fields(rule: &Value) -> HashMap<String, ZValue<'static>> {
    let mut out = HashMap::new();
    for (k, v) in rule.as_object().into_iter().flatten() {
        let zv = match v {
            Value::Bool(b) => ZValue::Bool(*b),
            Value::String(t) => ZValue::from(t.clone()),
            Value::Array(a) => ZValue::from(a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect::<Vec<String>>()),
            Value::Null => continue,
            other => ZValue::from(other.to_string()),
        };
        out.insert(k.clone(), zv);
    }
    out
}

/// `io.github.thanksos.Firewall1` on a bus connection.
pub struct HelperFirewall {
    conn: Connection,
}

impl HelperFirewall {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// The system bus (or the stand-in bus of the test harness).
    pub fn system() -> Result<Self, PkgError> {
        crate::sysbus::system_connection().map(Self::new).map_err(|e| PkgError::new("Bus", e.message))
    }

    fn proxy(&self) -> Result<zbus::blocking::Proxy<'_>, PkgError> {
        zbus::blocking::Proxy::new(&self.conn, BUS_NAME, OBJ_PATH, IFACE).map_err(zerr)
    }

    /// A change: polkit may show the password dialog. Bounded by [`CHANGE_TIMEOUT`].
    fn change<B, R>(&self, method: &str, body: &B) -> Result<R, PkgError>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let proxy = self.proxy()?;
        let flags = zbus::proxy::MethodFlags::AllowInteractiveAuth.into();
        bounded(proxy.inner().call_with_flags::<_, _, R>(method, flags, body), CHANGE_TIMEOUT)
            .map_err(zerr)?
            .ok_or_else(|| PkgError::new("NoReply", "empty D-Bus reply"))
    }
}

impl FirewallOps for HelperFirewall {
    fn state(&self) -> Result<Option<Value>, PkgError> {
        let proxy = self.proxy()?;
        let text: String = match bounded(proxy.inner().call("GetState", &()), QUERY_TIMEOUT) {
            Ok(t) => t,
            Err(e) => {
                let e = zerr(e);
                return if e.kind == "NotInstalled" { Ok(None) } else { Err(e) };
            }
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|_| PkgError::new("Failed", "The firewall gave an unreadable answer."))
    }

    fn add_rule(&self, rule: &Value) -> Result<String, PkgError> {
        self.change("AddRule", &(rule_fields(rule),))
    }

    fn update_rule(&self, id: &str, rule: &Value) -> Result<String, PkgError> {
        self.change("UpdateRule", &(id, rule_fields(rule)))
    }

    fn delete_rules(&self, ids: &[String]) -> Result<(), PkgError> {
        let proxy = self.proxy()?;
        let flags = zbus::proxy::MethodFlags::AllowInteractiveAuth.into();
        let _: Option<()> =
            bounded(proxy.inner().call_with_flags::<_, _, ()>("DeleteRules", flags, &(ids,)), CHANGE_TIMEOUT).map_err(zerr)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/ssh_firewall__tests.rs"]
mod tests;
