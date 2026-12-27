//! Remote tab, "Remote Desktop & SSH" card: the "Enable SSH access (port 22)" checkbox, its
//! enable / disable flows, the port 22/tcp status line and the card layout.
//!
//! Everything here is pure (state -> checkbox / plan / rects) except [`enable_access`] and
//! [`disable_access`], which only change the system through the [`PkgOps`] / [`SshOps`] /
//! [`FirewallOps`] traits and refuse whenever the read-only gate is set (automation session,
//! test harness, `$THANKSOS_SYSPROP_READONLY`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ssh_firewall::{self, FirewallOps, FwStep};
use crate::sysinfo::ClassicRemoteState;
use crate::widgets::{spx, Rect};

/// Distribution package that provides the SSH server.
pub const SSH_PACKAGE: &str = "openssh-server";

/// Package providing the SSH server on the running distro (`openssh-server` on Debian).
pub fn ssh_package_name() -> &'static str {
    SSH_PACKAGE
}
/// Main SSH server unit (`ssh.service` on Debian / Ubuntu).
pub const SSH_SERVICE: &str = "ssh.service";
/// Socket-activation unit; turning SSH off stops it too so a new connection cannot respawn the
/// server.
pub const SSH_SOCKET: &str = "ssh.socket";

// ---------------------------------------------------------------------------
// Checkbox: Enable SSH access (port 22)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessAction {
    /// Install `openssh-server` if missing, enable + start the server, open 22/tcp in the
    /// firewall when it is on.
    Enable,
    /// Stop + disable the server (and its socket), remove the 22/tcp rule we added.
    Disable,
}

/// The server answers now: the service runs or the socket listens.
pub fn serving(ssh: &ClassicRemoteState) -> bool {
    matches!(ssh.state.as_str(), "running" | "listening")
}

/// The checkbox is ticked iff the server is installed and its service or socket is enabled or
/// active.
pub fn access_on(ssh: &ClassicRemoteState) -> bool {
    ssh.installed && (ssh.service_enabled || ssh.socket_enabled || ssh.socket_active || serving(ssh))
}

/// What a click does now.
pub fn click_action(ssh: &ClassicRemoteState) -> AccessAction {
    if access_on(ssh) {
        AccessAction::Disable
    } else {
        AccessAction::Enable
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SshCheckbox {
    pub checked: bool,
    pub enabled: bool,
}

/// `pkg_helper`: the package helper (`io.github.thanksos.Install1`) is on the system bus, so a
/// missing server can be installed from here. `busy`: the job running from this window shows
/// its target state, greyed out.
pub fn ssh_checkbox(ssh: &ClassicRemoteState, pkg_helper: bool, gate: Option<&str>, busy: Option<AccessAction>) -> SshCheckbox {
    if let Some(a) = busy {
        return SshCheckbox { checked: a == AccessAction::Enable, enabled: false };
    }
    let checked = access_on(ssh);
    SshCheckbox { checked, enabled: gate.is_none() && (checked || ssh.installed || pkg_helper) }
}

/// The systemd calls the flows need (system bus; polkit asks for the password). `start` and
/// `stop` return only once the job finished and the unit really is up or down (bounded wait).
pub trait SshOps {
    fn enable(&self, unit: &str) -> Result<(), PkgError>;
    fn disable(&self, unit: &str) -> Result<(), PkgError>;
    fn start(&self, unit: &str) -> Result<(), PkgError>;
    fn stop(&self, unit: &str) -> Result<(), PkgError>;
}

/// One systemd change on a unit (the steps of "Disable", and how a failed "Enable" is undone).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitStep {
    Stop(String),
    Disable(String),
}

impl UnitStep {
    fn text(&self) -> String {
        match self {
            Self::Stop(u) => format!("stop {u}"),
            Self::Disable(u) => format!("disable {u}"),
        }
    }
}

/// What to take back after the start part of "Enable" failed: stop the unit this run tried to
/// start (it may still be starting or restarting), then disable the unit file this run enabled.
/// Nothing this run did not change is touched.
pub fn undo_plan(enabled: Option<&str>, started: Option<&str>) -> Vec<UnitStep> {
    let mut out = Vec::new();
    if let Some(u) = started {
        out.push(UnitStep::Stop(u.to_string()));
    }
    if let Some(u) = enabled {
        out.push(UnitStep::Disable(u.to_string()));
    }
    out
}

/// Message when the password window closed after some steps ran and were taken back.
pub const ENABLE_INTERRUPTED: &str = "The password window was closed, so SSH access was not turned on. Nothing was left changed.";
/// Message when taking back the earlier steps failed too.
pub const UNDO_FAILED: &str = "SSH access could not be turned on, and the steps already done could not all be undone. Check the SSH server in Services.";
/// Message when the password window closed part-way through turning SSH off.
pub const DISABLE_INTERRUPTED: &str = "The password window was closed part-way: SSH access is only partly off. Click the checkbox again to finish.";
/// The server did not stay up after its start.
pub const NOT_SERVING: &str = "The SSH server is not running after the start.";

/// The error a failed "Enable" reports after `undo` ran (`undo_failed`: the steps that could not
/// be taken back, with their errors). A closed password dialog with nothing to undo stays
/// silent; with everything undone it becomes a quiet note (`Interrupted`).
pub fn enable_failure(err: PkgError, undo: &[UnitStep], undo_failed: &[String]) -> PkgError {
    if !undo_failed.is_empty() {
        let mut tail = vec![format!("{} ({})", err.message, err.kind)];
        tail.extend(err.tail);
        tail.extend(undo_failed.iter().map(|l| format!("Could not undo: {l}")));
        return PkgError { kind: "Failed".into(), message: UNDO_FAILED.into(), tail };
    }
    if err.dismissed() && !undo.is_empty() {
        return PkgError::new("Interrupted", ENABLE_INTERRUPTED);
    }
    err
}

/// The error a failed "Disable" reports when `done` steps already ran before it.
pub fn disable_failure(err: PkgError, done: &[String]) -> PkgError {
    if done.is_empty() {
        return err;
    }
    if err.dismissed() {
        return PkgError { kind: "Interrupted".into(), message: DISABLE_INTERRUPTED.into(), tail: Vec::new() };
    }
    let mut out = err;
    out.tail.push(format!("Already done: {}", done.join(", ")));
    out
}

/// The SSH service unit systemd knows (`ssh.service`, or `sshd.service` elsewhere).
fn service_unit(ssh: &ClassicRemoteState) -> &str {
    if ssh.unit.ends_with(".service") {
        &ssh.unit
    } else {
        SSH_SERVICE
    }
}

/// Where a job started from the Remote tab is (shown in the status line).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AccessStage {
    /// Waiting for the administrator password.
    Authorizing,
    /// The helper works out what will change.
    Checking,
    Refreshing,
    Downloading(f64),
    Installing(f64),
    /// Enabling + starting the server.
    StartingService,
    /// Opening 22/tcp in the firewall.
    OpeningPort,
    /// Stopping + disabling the server.
    StoppingService,
    /// Removing our 22/tcp rule.
    ClosingPort,
}

impl AccessStage {
    /// From a helper `Progress` signal (`phase`, `percent`).
    pub fn from_helper(phase: &str, percent: f64) -> Self {
        let p = if percent.is_finite() { percent.clamp(0.0, 100.0) } else { 0.0 };
        match phase {
            "authorize" => Self::Authorizing,
            "download" => Self::Downloading(p),
            "install" | "done" => Self::Installing(p),
            "refresh" => Self::Refreshing,
            _ => Self::Checking,
        }
    }

    /// English status text (translated by `i18n::ssh_access_status`).
    pub fn text(&self) -> (&'static str, Option<u32>) {
        match *self {
            Self::Authorizing => ("Waiting for the administrator password...", None),
            Self::Checking => ("Preparing the installation...", None),
            Self::Refreshing => ("Refreshing the package lists...", None),
            Self::Downloading(p) => ("Downloading... {0}%", Some(p.round() as u32)),
            Self::Installing(p) => ("Installing... {0}%", Some(p.round() as u32)),
            Self::StartingService => ("Starting the SSH server...", None),
            Self::OpeningPort => ("Opening port 22/tcp in the firewall...", None),
            Self::StoppingService => ("Stopping the SSH server...", None),
            Self::ClosingPort => ("Removing the firewall rule for port 22/tcp...", None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessOutcome {
    pub action: AccessAction,
    /// `openssh-server` was installed by this run.
    pub installed: bool,
    /// systemd units were changed (enabled / started, or stopped / disabled).
    pub units_changed: bool,
    pub firewall: FwStep,
    /// The firewall keeps SSH blocked on the current (public) network.
    pub blocked_here: bool,
}

/// Package changes, through the root package helper (polkit asks for the password).
pub trait PkgOps {
    /// Install `pkg`; `progress` gets the helper's (`phase`, `percent`) updates.
    fn install(&self, pkg: &str, progress: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError>;
    /// Refresh the package lists.
    fn refresh(&self, progress: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkgError {
    /// Helper error kind (`NotAuthorized`, `Dismissed`, `Busy`, ...) or `Failed` for a job that
    /// ran and failed.
    pub kind: String,
    pub message: String,
    /// Last lines of the package manager output.
    pub tail: Vec<String>,
}

impl PkgError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self { kind: kind.into(), message: message.into(), tail: Vec::new() }
    }

    /// The user closed the password dialog: not an error worth a dialog.
    pub fn dismissed(&self) -> bool {
        matches!(self.kind.as_str(), "Dismissed" | "NotAuthorized" | "Cancelled")
    }

    /// The download failed the way stale package lists make it fail (404 on an old version).
    pub fn stale_lists(&self) -> bool {
        self.kind == "Failed"
            && self.tail.iter().chain(std::iter::once(&self.message)).any(|l| {
                l.contains("Failed to fetch")
                    || l.contains("Unable to fetch some archives")
                    || l.contains("404  Not Found")
                    || l.contains("Unable to locate package")
                    || l.contains("has no installation candidate")
            })
    }

    pub fn display(&self) -> String {
        let mut out = self.message.clone();
        let tail: Vec<&String> = self.tail.iter().filter(|l| !l.trim().is_empty()).collect();
        if !tail.is_empty() {
            out.push_str("\n\n");
            let from = tail.len().saturating_sub(6);
            out.push_str(&tail[from..].iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n"));
        }
        out
    }
}

/// The clients a flow works through. `lan_iface`: the default-route interface (decides which
/// network types the firewall rule covers).
pub struct Clients<'a> {
    pub pkg: &'a dyn PkgOps,
    pub ops: &'a dyn SshOps,
    pub fw: &'a dyn FirewallOps,
    pub state: &'a dyn Fn() -> ClassicRemoteState,
    pub lan_iface: Option<&'a str>,
}

fn refuse(gate: Option<&str>, confirmed: bool, what: &str) -> Result<(), PkgError> {
    if let Some(g) = gate {
        return Err(PkgError::new("AutomationSession", g));
    }
    if !confirmed {
        return Err(PkgError::new("Refused", format!("{what} requires confirmation.")));
    }
    Ok(())
}

/// Turn SSH access on: refuses under the gate or without the user's confirmation; installs
/// `openssh-server` when missing (once more after a list refresh when the lists were stale);
/// enables + starts the server unless its service or socket already starts at boot and answers;
/// waits until it really runs; only then opens 22/tcp to the local network when the firewall is
/// on. When the start fails, what this run enabled or started is taken back and the firewall is
/// not touched. A firewall problem does not undo SSH: it comes back in
/// [`AccessOutcome::firewall`].
pub fn enable_access(
    gate: Option<&str>,
    confirmed: bool,
    c: &Clients<'_>,
    stage: &mut dyn FnMut(AccessStage),
) -> Result<AccessOutcome, PkgError> {
    refuse(gate, confirmed, "Turning on SSH access")?;
    let mut installed = false;
    if !(c.state)().installed {
        let pkg_name = ssh_package_name();
        stage(AccessStage::Authorizing);
        let mut fwd = |phase: &str, pct: f64| stage(AccessStage::from_helper(phase, pct));
        match c.pkg.install(pkg_name, &mut fwd) {
            Ok(()) => {}
            Err(e) if e.stale_lists() => {
                fwd("refresh", 0.0);
                c.pkg.refresh(&mut |_, _| fwd("refresh", 0.0))?;
                c.pkg.install(pkg_name, &mut fwd)?;
            }
            Err(e) => return Err(e),
        }
        installed = true;
    }
    let now = (c.state)();
    if !now.installed {
        return Err(PkgError::new(
            "Failed",
            "The package was installed, but systemd does not know ssh.service yet. Reopen System Properties.",
        ));
    }
    let boots = now.service_enabled || now.socket_enabled;
    let up = serving(&now);
    let svc = service_unit(&now).to_string();
    if !boots || !up {
        stage(AccessStage::StartingService);
    }
    let mut enabled: Option<&str> = None;
    if !boots {
        if let Err(e) = c.ops.enable(&svc) {
            // Refused or dismissed: nothing changed. Anything else (a failed reload) may have
            // enabled the unit file already.
            let maybe = (!e.dismissed()).then_some(svc.as_str());
            return Err(roll_back(c, e, maybe, None));
        }
        enabled = Some(&svc);
    }
    if !up {
        // An enabled socket that is merely stopped is started as it is; otherwise the service.
        let unit = if boots && now.socket_enabled && !now.service_enabled { SSH_SOCKET } else { svc.as_str() };
        if let Err(e) = c.ops.start(unit) {
            let tried = (!e.dismissed()).then_some(unit);
            return Err(roll_back(c, e, enabled, tried));
        }
        // Never open the port for a server that is not there.
        let after = (c.state)();
        if !serving(&after) {
            let e = PkgError { kind: "Failed".into(), message: NOT_SERVING.into(), tail: vec![format!("{}: {}", after.unit, after.state)] };
            return Err(roll_back(c, e, enabled, Some(unit)));
        }
    }
    stage(AccessStage::OpeningPort);
    let (firewall, blocked_here) = ssh_firewall::open_port(c.fw, c.lan_iface);
    Ok(AccessOutcome { action: AccessAction::Enable, installed, units_changed: !boots || !up, firewall, blocked_here })
}

/// Take back what a failed "Enable" changed and say what happened.
fn roll_back(c: &Clients<'_>, err: PkgError, enabled: Option<&str>, started: Option<&str>) -> PkgError {
    let undo = undo_plan(enabled, started);
    let failed: Vec<String> = undo
        .iter()
        .filter_map(|u| {
            let r = match u {
                UnitStep::Stop(x) => c.ops.stop(x),
                UnitStep::Disable(x) => c.ops.disable(x),
            };
            r.err().map(|e| format!("{}: {}", u.text(), e.message))
        })
        .collect();
    enable_failure(err, &undo, &failed)
}

/// Turn SSH access off: refuses under the gate or without confirmation; stops the socket (when
/// it is enabled or listening) and the service, disables both, then removes the 22/tcp rule
/// System Properties added (never any other rule). A step that fails part-way says what was
/// already done.
pub fn disable_access(
    gate: Option<&str>,
    confirmed: bool,
    c: &Clients<'_>,
    stage: &mut dyn FnMut(AccessStage),
) -> Result<AccessOutcome, PkgError> {
    refuse(gate, confirmed, "Turning off SSH access")?;
    let now = (c.state)();
    if now.installed {
        stage(AccessStage::StoppingService);
        let socket = now.socket.is_some() && (now.socket_enabled || now.socket_active);
        let svc = service_unit(&now);
        let mut steps: Vec<UnitStep> = Vec::new();
        if socket {
            steps.push(UnitStep::Stop(SSH_SOCKET.into()));
        }
        steps.push(UnitStep::Stop(svc.into()));
        if socket && now.socket_enabled {
            steps.push(UnitStep::Disable(SSH_SOCKET.into()));
        }
        steps.push(UnitStep::Disable(svc.into()));
        let mut done: Vec<String> = Vec::new();
        for step in &steps {
            let r = match step {
                UnitStep::Stop(u) => c.ops.stop(u),
                UnitStep::Disable(u) => c.ops.disable(u),
            };
            if let Err(e) = r {
                return Err(disable_failure(e, &done));
            }
            done.push(step.text());
        }
    }
    stage(AccessStage::ClosingPort);
    let firewall = ssh_firewall::close_port(c.fw);
    Ok(AccessOutcome { action: AccessAction::Disable, installed: false, units_changed: now.installed, firewall, blocked_here: false })
}

// ---------------------------------------------------------------------------
// Port 22/tcp status line (read-only firewall listing)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallMode {
    /// No firewall tool, harness, or the listing failed.
    #[default]
    Unknown,
    Off,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SshPortState {
    pub firewall: FirewallMode,
    /// An enabled inbound allow rule covers 22/tcp.
    pub allowed: bool,
}

/// Does a ufw-style port list ("22", "22,80", "20:30", "1000-2000", "22/tcp|53/udp") cover `port`?
pub(crate) fn ports_cover(list: &str, port: u16) -> bool {
    list.split([',', ' ']).filter(|s| !s.is_empty()).any(|tok| {
        let tok = tok.trim();
        if tok.eq_ignore_ascii_case("any") {
            return true;
        }
        if let Some((a, b)) = tok.split_once([':', '-']) {
            match (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                (Ok(a), Ok(b)) => a <= port && port <= b,
                _ => false,
            }
        } else {
            tok.parse::<u16>().ok() == Some(port)
        }
    })
}

pub(crate) fn proto_has_tcp(proto: &str) -> bool {
    let p = proto.to_ascii_lowercase();
    p.is_empty() || p.contains("tcp") || p == "any"
}

/// Read the SSH port from `thanksos-firewall --list --json` (read-only listing).
pub fn ssh_port_from_listing(v: &Value) -> SshPortState {
    if v.get("read_error").is_some_and(|e| !e.is_null()) || v.get("enabled").is_none() {
        return SshPortState::default();
    }
    let on = v.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let s = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();

    let rule_ok = v.get("inbound").and_then(Value::as_array).is_some_and(|rows| {
        rows.iter().any(|r| {
            let action = s(r, "action").to_ascii_lowercase();
            let enabled = s(r, "enabled");
            let lport = s(r, "local_port");
            matches!(action.as_str(), "allow" | "limit")
                && (enabled.is_empty() || enabled.eq_ignore_ascii_case("yes"))
                && ports_cover(&lport, 22)
                && proto_has_tcp(&s(r, "protocol"))
        })
    });
    let app_ok = v.get("allowed_apps").and_then(Value::as_array).is_some_and(|apps| {
        apps.iter().any(|a| {
            let ticked = a.get("private").and_then(Value::as_bool).unwrap_or(false)
                || a.get("public").and_then(Value::as_bool).unwrap_or(false);
            ticked
                && s(a, "ports").split('|').any(|part| {
                    let (ports, proto) = part.split_once('/').unwrap_or((part, ""));
                    proto_has_tcp(proto) && ports_cover(ports, 22)
                })
        })
    });
    SshPortState {
        firewall: if on { FirewallMode::On } else { FirewallMode::Off },
        allowed: rule_ok || app_ok,
    }
}

pub fn port_status_text(p: &SshPortState) -> &'static str {
    match (p.firewall, p.allowed) {
        (FirewallMode::On, true) => "Port 22/tcp: Allowed (firewall on)",
        (FirewallMode::On, false) => "Port 22/tcp: Blocked (firewall on)",
        (FirewallMode::Off, _) => "Port 22/tcp: Not filtered (firewall off)",
        (FirewallMode::Unknown, _) => "Port 22/tcp: Firewall status unknown",
    }
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Rects inside the card's content area (below its title).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SshCardLayout {
    /// Checkbox origin (as `draw_checkbox` takes it) and the width its label may use.
    pub chk_x: i32,
    pub chk_y: i32,
    pub chk_w: i32,
    pub btn_services: Rect,
    /// The status lines (`status_rows` of them).
    pub text_x: i32,
    pub text_y: i32,
    pub text_w: i32,
    /// The connect command row: text area and its Copy button.
    pub cmd: Rect,
    pub btn_copy: Rect,
}

/// Gap between the rows of the card.
const ROW_GAP: i32 = 6;

/// Content height of the card: checkbox row, `status_rows` status lines (two, or more while a
/// long note wraps), connect row.
pub fn ssh_card_content_h(bh: i32, line_h: i32, status_rows: i32, scale: f32) -> i32 {
    bh + spx(ROW_GAP, scale) + line_h * status_rows + spx(ROW_GAP, scale) + bh
}

/// `inner` = the card's content rect, `svc_w` / `copy_w` = the button widths.
pub fn ssh_card_layout(inner: Rect, bh: i32, line_h: i32, status_rows: i32, svc_w: i32, copy_w: i32, scale: f32) -> SshCardLayout {
    let gap = spx(10, scale);
    let btn_services = Rect::new(inner.x + inner.w - svc_w, inner.y, svc_w, bh);
    let text_y = inner.y + bh + spx(ROW_GAP, scale);
    let row_y = text_y + line_h * status_rows + spx(ROW_GAP, scale);
    let btn_copy = Rect::new(inner.x + inner.w - copy_w, row_y, copy_w, bh);
    SshCardLayout {
        chk_x: inner.x,
        chk_y: inner.y + spx(4, scale),
        chk_w: (btn_services.x - gap - inner.x).max(1),
        btn_services,
        text_x: inner.x,
        text_y,
        text_w: inner.w,
        cmd: Rect::new(inner.x, row_y, (btn_copy.x - gap - inner.x).max(1), bh),
        btn_copy,
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/remote_ssh__tests.rs"]
mod tests;
