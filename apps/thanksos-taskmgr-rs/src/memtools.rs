//! Memory page tools: "Free RAM" (the root helper's `Memory1.ReclaimMemory`), its button state and the
//! app's own EN + Ukrainian strings (the Memory page, and the dialogs whose text is built here
//! rather than taken from the shared catalog).
//!
//! Everything here is testable without X or a real system bus: the helper call takes any
//! connection, and the worker wakes the main loop through an eventfd.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::mpsc;

use thanksos_common_rs::i18n;

// ---------------------------------------------------------------------------------------------
// Strings (this app's own EN + Ukrainian table)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Str {
    FreeRam,
    Freeing,
    FreeRamTip,
    TrimApps,
    TrimTitle,
    TrimHeading,
    TrimEmpty,
    TrimDone,
    Close,
    Closing,
    CloseBody,
    Skipped,
    SkippedBody,
    CompactSkipped,
    NotAuthorized,
    TooSoon,
    Running,
    NotInstalled,
    Automation,
    FailedPrefix,
    EndHeading,
    EndBody,
    EndTreeHeading,
    EndTreeBody,
    ForceKillHeading,
    ForceKillBody,
    EndGroupBody,
    CannotOpen,
    PkexecFailed,
    AdminBlockedBody,
    VerbStart,
    VerbStop,
    VerbRestart,
    ServiceFailed,
    ServiceBlocked,
    ServiceAuthFailed,
    ServiceCallFailed,
    SessionBusFailed,
    SystemBusFailed,
    SignOutBlocked,
    SignOutBlockedBody,
    UsageSince,
    AffinityPrompt,
    ScopeUser,
    ScopeSystem,
    ServiceHost,
}

/// `(key, English, Ukrainian)`.
const STRINGS: &[(Str, &str)] = &[
    (Str::FreeRam, "Free RAM"),
    (Str::Freeing, "Freeing…"),
    (
        Str::FreeRamTip,
        "Drops clean file caches and compacts memory. It does not make the system faster in the long run: the kernel refills the caches as needed, and disk reads may be slower for a short while."
    ),
    (Str::TrimApps, "Trim Idle Apps..."),
    (Str::TrimTitle, "Trim Idle Apps"),
    (Str::TrimHeading, "Apps using the most memory"),
    (
        Str::TrimEmpty,
        "No apps to close: only system processes are using memory."
    ),
    (Str::TrimDone, "Done"),
    (Str::Close, "Close"),
    (Str::Closing, "Closing…"),
    (
        Str::CloseBody,
        "\"{name}\" will be asked to close, as if you clicked its X button. If it has unsaved work, it may ask you to save it first."
    ),
    (Str::Skipped, "Skipped"),
    (
        Str::SkippedBody,
        "\"{name}\" was not closed: it has changed or became a game since this list was made, or it cannot be asked to close safely."
    ),
    (
        Str::CompactSkipped,
        "not compacted: a game is running"
    ),
    (Str::NotAuthorized, "Not authorized to free memory"),
    (
        Str::TooSoon,
        "Memory was freed a moment ago; try again in a few seconds"
    ),
    (
        Str::Running,
        "Memory is already being freed; wait for it to finish"
    ),
    (
        Str::NotInstalled,
        "The memory service is not installed"
    ),
    (
        Str::Automation,
        "Blocked in an automation or test session"
    ),
    (Str::FailedPrefix, "Could not free memory"),
    // End task / end process tree / force kill confirmations.
    (Str::EndHeading, "Do you want to end \"{name}\"?"),
    (
        Str::EndBody,
        "If an open program is associated with \"{name}\" (PID {pid}), it will close and you will lose any unsaved data."
    ),
    (Str::EndTreeHeading, "End process tree for \"{name}\"?"),
    (
        Str::EndTreeBody,
        "Ending the process tree of \"{name}\" (PID {pid}) will terminate it and all of its child processes. Unsaved data will be lost."
    ),
    (Str::ForceKillHeading, "Force kill \"{name}\" (SIGKILL)?"),
    (
        Str::ForceKillBody,
        "Force killing \"{name}\" (PID {pid}) immediately terminates the process without saving data."
    ),
    (
        Str::EndGroupBody,
        "This will end {count} process(es) belonging to \"{name}\". Any unsaved data will be lost."
    ),
    // Run new task.
    (Str::CannotOpen, "Cannot find or open \"{name}\": {error}"),
    (Str::PkexecFailed, "\"{name}\" could not be started via pkexec: {error}"),
    (
        Str::AdminBlockedBody,
        "Tasks with administrative privileges are not started from an automation session ({marker} is set). Start them from your own desktop session."
    ),
    // Services: the verb goes into the templates below.
    (Str::VerbStart, "start"),
    (Str::VerbStop, "stop"),
    (Str::VerbRestart, "restart"),
    (Str::ServiceFailed, "Could not {verb} {name}"),
    (
        Str::ServiceBlocked,
        "System service changes are blocked in an automation/test session ({marker}). Open Task Manager directly in your desktop session."
    ),
    (
        Str::ServiceAuthFailed,
        "Authentication failed or was cancelled while trying to {verb} {name}."
    ),
    (Str::ServiceCallFailed, "Failed to {verb} {name} via systemd1 D-Bus: {error}"),
    (Str::SessionBusFailed, "Session D-Bus connection failed: {error}"),
    (Str::SystemBusFailed, "System D-Bus connection failed: {error}"),
    // Users page.
    (Str::SignOutBlocked, "Sign out blocked in automation session"),
    (
        Str::SignOutBlockedBody,
        "Cannot sign out from an automation/test session ({marker})."
    ),
    // App history, affinity, startup details.
    (
        Str::UsageSince,
        "Resource usage since {date} for the current user account and the system."
    ),
    (Str::AffinityPrompt, "Which processors are allowed to run \"{name}\"?"),
    (Str::ScopeUser, "Current user (~/.config/autostart)"),
    (Str::ScopeSystem, "System-wide (/etc/xdg/autostart)"),
    // Processes page: a system service's group.
    (Str::ServiceHost, "Service Host: {name}"),
];

/// `(English, Ukrainian)` templates of the "Analyze wait chain" texts the telemetry builds in
/// English (`{x}` / `{y}` = kernel names, fds, paths that stay as they are). First match wins,
/// so a longer fixed text comes before a template that would also match it.
const WAIT_CHAIN: &[&str] = &[];

/// The parts of `s` that fill the `{x}` / `{y}` holes of `tpl`, if `s` has its shape.
fn match_template<'a>(tpl: &str, s: &'a str) -> Option<Vec<&'a str>> {
    let mut lits: Vec<&str> = Vec::new();
    let mut rest = tpl;
    while let Some(i) = rest.find('{') {
        let j = rest[i..].find('}')? + i;
        lits.push(&rest[..i]);
        rest = &rest[j + 1..];
    }
    lits.push(rest);
    let (first, last) = (lits[0], lits[lits.len() - 1]);
    if lits.len() == 1 {
        return (s == tpl).then(Vec::new);
    }
    let mut body = s.strip_prefix(first)?.strip_suffix(last)?;
    let mut holes = Vec::new();
    for lit in &lits[1..lits.len() - 1] {
        let at = body.find(lit)?;
        holes.push(&body[..at]);
        body = &body[at + lit.len()..];
    }
    holes.push(body);
    holes.iter().all(|h| !h.is_empty()).then_some(holes)
}

/// A wait chain text (row or summary) in the active language.
pub fn wait_chain_text(s: &str) -> String {
    s.to_string()
}

pub fn wait_chain_text_in(s: &str, _uk: bool) -> String {
    s.to_string()
}

/// `tr(key)` with each `{name}`-style placeholder replaced by its value.
pub fn tr_with(key: Str, args: &[(&str, &str)]) -> String {
    let mut out = tr(key).to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

pub fn tr_in(key: Str) -> &'static str {
    STRINGS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, en)| *en)
        .unwrap_or("")
}

pub fn tr(key: Str) -> &'static str {
    i18n::tr(tr_in(key))
}

// ---------------------------------------------------------------------------------------------
// Free RAM: the helper call
// ---------------------------------------------------------------------------------------------

pub const MEMORY_DEST: &str = "io.github.thanksos.Memory1";
pub const MEMORY_PATH: &str = "/io/github/thanksos/Memory1";
pub const MEMORY_IFACE: &str = "io.github.thanksos.Memory1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reclaimed {
    pub before_kb: u64,
    pub after_kb: u64,
    pub freed_kb: u64,
    /// The helper dropped caches but left out compaction because a game is running.
    pub compact_skipped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReclaimError {
    /// The user closed the password prompt: nothing to show.
    Dismissed,
    NotAuthorized,
    TooSoon,
    /// Another reclaim is still open (from this or another client).
    Running,
    NotInstalled,
    Automation,
    Failed(String),
}

impl ReclaimError {
    pub fn message(&self, _uk: bool) -> String {
        match self {
            ReclaimError::Dismissed => String::new(),
            ReclaimError::NotAuthorized => tr_in(Str::NotAuthorized).into(),
            ReclaimError::TooSoon => tr_in(Str::TooSoon).into(),
            ReclaimError::Running => tr_in(Str::Running).into(),
            ReclaimError::NotInstalled => tr_in(Str::NotInstalled).into(),
            ReclaimError::Automation => tr_in(Str::Automation).into(),
            ReclaimError::Failed(m) => {
                let m: String = m.chars().take(160).collect();
                format!("{}: {m}", tr_in(Str::FailedPrefix))
            }
        }
    }
}

/// The helper's JSON answer.
pub fn parse_reclaim_reply(json: &str) -> Result<Reclaimed, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("unreadable answer: {e}"))?;
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).ok_or_else(|| format!("answer has no {k}"));
    let (before_kb, after_kb) = (n("before_kb")?, n("after_kb")?);
    // An older helper does not send it.
    let compact_skipped = v.get("compact_skipped").and_then(serde_json::Value::as_bool).unwrap_or(false);
    // Recomputed here, so a client never shows more than the two readings support.
    Ok(Reclaimed { before_kb, after_kb, freed_kb: after_kb.saturating_sub(before_kb), compact_skipped })
}

/// Start of the helper's `Busy` message while another reclaim is open; the cooldown `Busy` differs.
const RUNNING_PREFIX: &str = "Memory is being freed right now";

/// A D-Bus error name (`io.github.thanksos.Memory1.Error.Busy`, `org.freedesktop.DBus.Error.*`) and
/// message, as the user should read it.
pub fn classify_error(name: &str, message: &str) -> ReclaimError {
    let kind = name.rsplit('.').next().unwrap_or("");
    let ours = name.starts_with(&format!("{MEMORY_IFACE}.Error."));
    match (ours, kind) {
        (true, "Dismissed") => ReclaimError::Dismissed,
        (true, "NotAuthorized") => ReclaimError::NotAuthorized,
        (true, "Busy") if message.starts_with(RUNNING_PREFIX) => ReclaimError::Running,
        (true, "Busy") => ReclaimError::TooSoon,
        (true, "AutomationSession") => ReclaimError::Automation,
        (false, "ServiceUnknown" | "NameHasNoOwner" | "UnknownObject" | "UnknownMethod" | "UnknownInterface") => {
            ReclaimError::NotInstalled
        }
        (false, "AccessDenied") => ReclaimError::NotAuthorized,
        _ => ReclaimError::Failed(if message.is_empty() { name.to_string() } else { message.to_string() }),
    }
}

/// `ReclaimMemory()` on `conn`. Blocks while the password prompt is open: call it off the UI thread.
pub fn reclaim_memory_on(conn: &zbus::blocking::Connection) -> Result<Reclaimed, ReclaimError> {
    let proxy = zbus::blocking::proxy::Builder::<zbus::blocking::Proxy>::new(conn)
        .destination(MEMORY_DEST)
        .and_then(|b| b.path(MEMORY_PATH))
        .and_then(|b| b.interface(MEMORY_IFACE))
        .map(|b| b.cache_properties(zbus::proxy::CacheProperties::No))
        .and_then(|b| b.build())
        .map_err(|e| ReclaimError::Failed(e.to_string()))?;
    let reply: Result<String, zbus::Error> = proxy
        .call_with_flags::<_, _, String>("ReclaimMemory", zbus::proxy::MethodFlags::AllowInteractiveAuth.into(), &())
        .map(|r| r.unwrap_or_default());
    match reply {
        Ok(json) => parse_reclaim_reply(&json).map_err(ReclaimError::Failed),
        Err(zbus::Error::MethodError(name, msg, _)) => Err(classify_error(name.as_str(), msg.as_deref().unwrap_or(""))),
        Err(zbus::Error::FDO(e)) => {
            let name = zbus::DBusError::name(&*e).to_string();
            let msg = zbus::DBusError::description(&*e).unwrap_or("").to_string();
            Err(classify_error(&name, &msg))
        }
        Err(e) => Err(ReclaimError::Failed(e.to_string())),
    }
}

/// `ReclaimMemory()` on the system bus; refused here already inside an automation session.
pub fn reclaim_memory() -> Result<Reclaimed, ReclaimError> {
    if crate::in_automation_session().is_some() || thanksos_common_rs::agent_gate::current_env_is_agent() {
        return Err(ReclaimError::Automation);
    }
    let conn = crate::bus::system().map_err(|e| ReclaimError::Failed(e.to_string()))?;
    reclaim_memory_on(&conn)
}

// ---------------------------------------------------------------------------------------------
// Free RAM: the button
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FreeRamState {
    #[default]
    Idle,
    Running,
    Done(Reclaimed),
    Failed(String),
}

impl FreeRamState {
    pub fn running(&self) -> bool {
        matches!(self, FreeRamState::Running)
    }

    /// `false` (and no change) while a request is already running.
    pub fn start(&mut self) -> bool {
        if self.running() {
            return false;
        }
        *self = FreeRamState::Running;
        true
    }

    pub fn finish(&mut self, result: Result<Reclaimed, ReclaimError>, uk: bool) {
        *self = match result {
            Ok(r) => FreeRamState::Done(r),
            // Closing the prompt is an answer, not an error: back to how it was.
            Err(ReclaimError::Dismissed) => FreeRamState::Idle,
            Err(e) => FreeRamState::Failed(e.message(false)),
        };
    }

    pub fn button_label(&self) -> &'static str {
        tr(if self.running() { Str::Freeing } else { Str::FreeRam })
    }

    /// The line next to the button, and whether it is an error.
    pub fn status(&self) -> Option<(String, bool)> {
        match self {
            FreeRamState::Idle | FreeRamState::Running => None,
            FreeRamState::Done(r) if r.compact_skipped => {
                Some((format!("{}; {}", format_freed(r.freed_kb, false), tr_in(Str::CompactSkipped)), false))
            }
            FreeRamState::Done(r) => Some((format_freed(r.freed_kb, false), false)),
            FreeRamState::Failed(m) => Some((m.clone(), true)),
        }
    }
}

/// `Freed 640 MB` (MB = kB / 1024, rounded); under half a megabyte says so honestly.
pub fn format_freed(freed_kb: u64, _uk: bool) -> String {
    let mb = (freed_kb + 512) / 1024;
    if mb == 0 {
        "Freed 0 MB — nothing to reclaim".into()
    } else {
        format!("Freed {mb} MB")
    }
}

/// One background call whose answer wakes the main loop's `poll()` through an eventfd: no timer,
/// no polling while it runs.
pub struct BgCall<T> {
    fd: OwnedFd,
    rx: mpsc::Receiver<T>,
}

impl<T: Send + 'static> BgCall<T> {
    pub fn spawn(name: &str, work: impl FnOnce() -> T + Send + 'static) -> std::io::Result<Self> {
        // SAFETY: plain syscall; the descriptor is owned right below.
        let raw = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if raw < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `raw` is a fresh descriptor nobody else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let wake = fd.try_clone()?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(work());
            let one = 1u64.to_ne_bytes();
            // SAFETY: writes 8 bytes from a live buffer to an eventfd we own.
            unsafe { libc::write(wake.as_raw_fd(), one.as_ptr().cast(), one.len()) };
        })?;
        Ok(Self { fd, rx })
    }
}

impl<T> BgCall<T> {
    /// Add to the main loop's `poll()` set.
    pub fn fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// The answer once it is there. Never blocks.
    pub fn take(&self) -> Option<T> {
        let mut buf = [0u8; 8];
        // SAFETY: reads at most 8 bytes into a live buffer; non-blocking.
        unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        self.rx.try_recv().ok()
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/memtools__tests.rs"]
mod tests;
