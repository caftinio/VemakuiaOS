//! Who is calling, may they do it, and a record of what happened.
//!
//! * `Authority` / `BusAuthority`: caller identity from the bus daemon and the decision of
//!   `org.freedesktop.PolicyKit1.Authority`. Every error on the way is a refusal.
//! * `AutomationGate`: refuses changes asked for from an automation session.
//! * `AuditLog`: one JSON object per line in `<state dir>/changes.log`.

use crate::error::{HelperError, Kind, Result};
use crate::store;
use thanksos_common_rs::agent_gate;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use zbus::blocking::Connection;
use zbus::zvariant::Value as ZValue;

/// The caller of one request, as the bus daemon knows it (never as the message claims it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// Unique bus name (`:1.42`).
    pub sender: String,
    pub uid: u32,
    pub pid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Authorized,
    Denied,
    Dismissed,
}

impl Verdict {
    pub fn into_result(self) -> Result<()> {
        match self {
            Verdict::Authorized => Ok(()),
            Verdict::Denied => {
                Err(HelperError::new(Kind::NotAuthorized, "permission was not given"))
            }
            Verdict::Dismissed => {
                Err(HelperError::new(Kind::Dismissed, "the password prompt was closed"))
            }
        }
    }
}

pub trait Authority: Send + Sync {
    fn identify(&self, sender: &str) -> std::result::Result<Caller, String>;
    /// `interactive` lets polkit show the password prompt. `Err` is treated as a refusal.
    fn check(&self, sender: &str, action: &str, interactive: bool)
        -> std::result::Result<Verdict, String>;
    /// Same as [`Authority::check`], forwarding sanitized Polkit `details` (`a{ss}`).
    fn check_with_details(
        &self,
        sender: &str,
        action: &str,
        interactive: bool,
        details: &HashMap<String, String>,
    ) -> std::result::Result<Verdict, String> {
        let _ = details;
        self.check(sender, action, interactive)
    }
}

/// Extract field 22 (`starttime` in clock ticks) from `<proc_dir>/<pid>/stat`.
pub fn proc_start_time(proc_dir: &Path, pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    let stat = fs::read_to_string(proc_dir.join(pid.to_string()).join("stat")).ok()?;
    stat.get(stat.rfind(')')? + 1..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

/// Strip control characters and cap length for Polkit detail keys/values.
pub fn sanitize_detail(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

/// Build concise, sanitized Polkit `details` containing the verified caller start time and context.
pub fn build_details(
    proc_dir: &Path,
    caller: &Caller,
    context: &[(&str, &str)],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    out.insert("thanksos.caller.uid".into(), caller.uid.to_string());
    out.insert("thanksos.caller.pid".into(), caller.pid.to_string());
    if let Some(st) = proc_start_time(proc_dir, caller.pid) {
        out.insert("thanksos.caller.start_time".into(), st.to_string());
    }
    for (k, v) in context.iter().take(16) {
        let key = sanitize_detail(k, 64);
        let val = sanitize_detail(v, 160);
        if !key.is_empty() && !val.is_empty() {
            out.insert(key, val);
        }
    }
    out
}

/// Ask, and turn every problem into a refusal.
pub fn authorize(auth: &dyn Authority, sender: &str, action: &str, interactive: bool) -> Result<()> {
    match auth.check(sender, action, interactive) {
        Ok(v) => v.into_result(),
        Err(e) => Err(HelperError::new(
            Kind::NotAuthorized,
            format!("permission could not be checked, so it was not given ({e})"),
        )),
    }
}

/// Ask with sanitized Polkit `details`, turning every problem into a refusal.
pub fn authorize_with_details(
    auth: &dyn Authority,
    sender: &str,
    action: &str,
    interactive: bool,
    details: &HashMap<String, String>,
) -> Result<()> {
    match auth.check_with_details(sender, action, interactive, details) {
        Ok(v) => v.into_result(),
        Err(e) => Err(HelperError::new(
            Kind::NotAuthorized,
            format!("permission could not be checked, so it was not given ({e})"),
        )),
    }
}

/// Identity for a request; unknown callers are refused.
pub fn identify(auth: &dyn Authority, sender: Option<&str>) -> Result<Caller> {
    let refuse = |why: String| HelperError::new(Kind::NotAuthorized, why);
    let sender = sender
        .filter(|s| s.starts_with(':'))
        .ok_or_else(|| refuse("the caller has no unique bus name".into()))?;
    auth.identify(sender)
        .map_err(|e| refuse(format!("the caller could not be identified ({e})")))
}

/// The answer of `CheckAuthorization`: (is_authorized, is_challenge, details).
pub fn decide(authorized: bool, _challenge: bool, details: &HashMap<String, String>) -> Verdict {
    if authorized {
        Verdict::Authorized
    } else if details.get("polkit.dismissed").is_some_and(|v| v == "true") {
        Verdict::Dismissed
    } else {
        Verdict::Denied
    }
}

/// The real thing, over the connection the helper already has.
pub struct BusAuthority {
    conn: Connection,
}

const POLKIT_BUS: &str = "org.freedesktop.PolicyKit1";
const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const POLKIT_IFACE: &str = "org.freedesktop.PolicyKit1.Authority";
const ALLOW_INTERACTION: u32 = 1;

impl BusAuthority {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    fn bus_u32(&self, method: &str, sender: &str) -> std::result::Result<u32, String> {
        self.conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                method,
                &(sender,),
            )
            .and_then(|m| m.body().deserialize::<u32>())
            .map_err(|e| e.to_string())
    }
}

impl Authority for BusAuthority {
    fn identify(&self, sender: &str) -> std::result::Result<Caller, String> {
        Ok(Caller {
            sender: sender.to_string(),
            uid: self.bus_u32("GetConnectionUnixUser", sender)?,
            pid: self.bus_u32("GetConnectionUnixProcessID", sender)?,
        })
    }

    fn check(
        &self,
        sender: &str,
        action: &str,
        interactive: bool,
    ) -> std::result::Result<Verdict, String> {
        self.check_with_details(sender, action, interactive, &HashMap::new())
    }

    fn check_with_details(
        &self,
        sender: &str,
        action: &str,
        interactive: bool,
        details: &HashMap<String, String>,
    ) -> std::result::Result<Verdict, String> {
        // The subject is the bus name, not a pid: a pid can be reused, a unique name never is.
        let subject: (&str, HashMap<&str, ZValue<'_>>) =
            ("system-bus-name", HashMap::from([("name", ZValue::from(sender))]));
        let mut clean_details: HashMap<String, String> = HashMap::new();
        for (k, v) in details.iter().take(24) {
            let key = sanitize_detail(k, 64);
            let val = sanitize_detail(v, 160);
            if !key.is_empty() && !val.is_empty() {
                clean_details.insert(key, val);
            }
        }
        if !clean_details.contains_key("thanksos.caller.start_time") {
            if let Some(pid) = clean_details
                .get("thanksos.caller.pid")
                .and_then(|p| p.parse::<u32>().ok())
            {
                if let Some(st) = proc_start_time(Path::new("/proc"), pid) {
                    clean_details.insert("thanksos.caller.start_time".into(), st.to_string());
                }
            }
        }
        let flags = if interactive { ALLOW_INTERACTION } else { 0 };
        let reply = self
            .conn
            .call_method(
                Some(POLKIT_BUS),
                POLKIT_PATH,
                Some(POLKIT_IFACE),
                "CheckAuthorization",
                &(subject, action, clean_details, flags, ""),
            )
            .map_err(|e| e.to_string())?;
        let body = reply.body();
        let (ok, challenge, details): (bool, bool, HashMap<String, String>) =
            body.deserialize().map_err(|e| e.to_string())?;
        Ok(decide(ok, challenge, &details))
    }
}

/// Refuses changes when the caller, or a parent of it, carries an automation marker variable.
/// The built-in agent-session prefixes are matched by hash (`agent_gate`), so no name is spelled
/// in code; `automation.txt` (`prefix NAME` lines) adds extra plain prefixes.
pub trait Gate: Send + Sync {
    /// `Err` = refuse the change.
    fn check(&self, caller: &Caller) -> Result<()>;
}

pub struct AutomationGate {
    pub proc_dir: PathBuf,
    pub marker_files: Vec<PathBuf>,
}

/// The `prefix NAME` lines of a marker list.
fn parse_markers(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split('#').next().unwrap_or("").trim().strip_prefix("prefix "))
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

const OWN_MARKER: &str = "THANKSOS_AUTOMATION";
const MAX_DEPTH: usize = 128;

impl AutomationGate {
    pub fn new(cfg: &crate::Config) -> Self {
        Self {
            proc_dir: cfg.path("/proc"),
            marker_files: vec![
                cfg.path("/usr/share/thanksos/automation.txt"),
                cfg.path("/usr/lib/python3/dist-packages/thanksos_common/data/automation.txt"),
            ],
        }
    }

    /// Extra prefixes of the first installed list that has any; the built-in hashed prefixes
    /// count with or without a list.
    fn prefixes(&self) -> Vec<String> {
        self.marker_files
            .iter()
            .filter_map(|f| fs::read_to_string(f).ok())
            .map(|text| parse_markers(&text))
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    fn parent(&self, pid: u32) -> Option<u32> {
        let stat = fs::read_to_string(self.proc_dir.join(pid.to_string()).join("stat")).ok()?;
        stat.get(stat.rfind(')')? + 1..)?.split_whitespace().nth(1)?.parse().ok()
    }
}

impl Gate for AutomationGate {
    fn check(&self, caller: &Caller) -> Result<()> {
        let refuse = |why: &str| Err(HelperError::new(Kind::AutomationSession, why));
        let prefixes = self.prefixes();
        let mut pid = caller.pid;
        for _ in 0..MAX_DEPTH {
            if pid <= 1 {
                return if caller.pid == 0 { refuse("the calling process is unknown") } else { Ok(()) };
            }
            let Ok(env) = fs::read(self.proc_dir.join(pid.to_string()).join("environ")) else {
                return refuse("the calling process could not be checked");
            };
            // The name alone counts, as in the old helpers: an empty value is a marker too.
            let marked = env.split(|b| *b == 0).any(|entry| {
                let name = entry.split(|b| *b == b'=').next().unwrap_or(entry);
                name == OWN_MARKER.as_bytes()
                    || name == agent_gate::READONLY_VAR.as_bytes()
                    || agent_gate::is_agent_env_key(name)
                    || agent_gate::is_family_env_key(name)
                    || prefixes.iter().any(|p| name.starts_with(p.as_bytes()))
            });
            if marked {
                return refuse("changes are refused for a program started from an automation session");
            }
            match self.parent(pid) {
                Some(p) => pid = p,
                None => return refuse("the calling process could not be checked"),
            }
        }
        refuse("the chain of calling processes is too long to check")
    }
}

/// Append-only JSON log of every change that was asked for.
pub struct AuditLog {
    path: PathBuf,
    lock: std::sync::Mutex<()>,
}

const ROTATE_BYTES: u64 = 4 * 1024 * 1024;

impl AuditLog {
    pub fn new(state_dir: &Path) -> Self {
        Self { path: state_dir.join("changes.log"), lock: std::sync::Mutex::new(()) }
    }

    /// `event`: `denied`, `begin`, `done` or `failed`. `request` holds names, never secret values.
    pub fn write(
        &self,
        event: &str,
        caller: &Caller,
        method: &str,
        action: &str,
        request: &Value,
        detail: &str,
    ) -> std::io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(d) = self.path.parent() {
            store::ensure_dir(d, 0o755)?;
        }
        if fs::symlink_metadata(&self.path).map(|m| m.len() > ROTATE_BYTES).unwrap_or(false) {
            if let Err(e) = fs::rename(&self.path, self.path.with_extension("log.1")) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e);
                }
            }
        }
        // One write call per line: serde escapes control characters, so no entry can fake another.
        let mut line = json!({
            "time": store::unix_now(), "event": event, "method": method, "action": action,
            "uid": caller.uid, "pid": caller.pid, "sender": caller.sender,
            "request": request, "detail": detail,
        })
        .to_string();
        line.push('\n');
        let mut f = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path)?;
        f.write_all(line.as_bytes())?;
        f.sync_data()
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/polkit__tests.rs"]
mod tests;
