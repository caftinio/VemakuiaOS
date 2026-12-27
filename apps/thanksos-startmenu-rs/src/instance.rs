//! Single-instance bookkeeping for the Start menu daemon: who owns the IPC socket, whether
//! that owner is still usable, and retiring one left behind by an earlier X server.
//!
//! The classic failure: a session ends abnormally (display manager restart, Xorg death) while
//! a Start menu daemon is running. If that daemon survives, it keeps the instance lock and the
//! `thanksos-startmenu_<display>.0.sock` path, so Win and the Start button in the next session talk
//! to a process that can never draw anything. A fresh client must notice and take over.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use thanksos_common_rs::ipc::{self, AskResult};
use thanksos_common_rs::paths;

/// Lock held, nothing listening on the socket: give a starting instance this long to bind.
const SILENT_OWNER_MIN_AGE_SECS: f64 = 3.0;
/// Lock held, socket accepts but never answers: give a slow first catalog load this long.
const WEDGED_OWNER_MIN_AGE_SECS: f64 = 10.0;

/// `(st_dev, st_ino)` of the socket inode this process bound, so shutdown only unlinks
/// the path while it still names our socket (never a successor's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SocketIdentity {
    dev: u64,
    ino: u64,
}

impl SocketIdentity {
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let m = fs::symlink_metadata(path).ok()?;
        Some(Self {
            dev: m.dev(),
            ino: m.ino(),
        })
    }

    /// True while `path` still names the socket inode recorded in `self`.
    pub(crate) fn still_owns(&self, path: &Path) -> bool {
        Self::of(path) == Some(*self)
    }
}

/// What a client learned by talking to the current socket owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Probe {
    /// Not asked yet (pre-flight check, no IPC round trip).
    Skipped,
    /// Answered the expected reply.
    Answered,
    /// Answered, but with an error or an unexpected reply.
    BadReply,
    /// Accepted the connection, then stayed silent until the timeout.
    Silent,
    /// Nothing listening on the socket path.
    NoListener,
}

impl Probe {
    pub(crate) fn from_ask(r: &AskResult, expected: &str) -> Self {
        match r {
            AskResult::Reply(s) if s.trim() == expected => Self::Answered,
            AskResult::Reply(_) => Self::BadReply,
            AskResult::NoReply => Self::Silent,
            AskResult::NoServer => Self::NoListener,
        }
    }
}

/// Facts about the process holding the instance lock. Start times are kernel boot-relative
/// clock ticks (`/proc/<pid>/stat` field 22): monotonic, so wall-clock jumps (NTP, an RTC in
/// local time) can't make a healthy owner look older than its X server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OwnerFacts {
    /// When the owner process started; `None` once it is gone.
    pub started_ticks: Option<u64>,
    /// When the X server our `$DISPLAY` points at started, if it is local and visible.
    pub x_server_started_ticks: Option<u64>,
    /// How long the owner has been running.
    pub age_secs: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Leave it alone: it is (or may still become) a working Start menu.
    Keep,
    /// Retire it: it can't serve this X server.
    Stale(&'static str),
}

/// Decide whether the lock owner is unusable. Pure, so the policy is unit-tested directly.
pub(crate) fn judge_owner(facts: OwnerFacts, probe: Probe) -> Verdict {
    let Some(started) = facts.started_ticks else {
        // Owner already gone (or unreadable): nothing to retire.
        return Verdict::Keep;
    };
    // A working daemon connects to its X server at startup, so it can't predate it.
    if facts.x_server_started_ticks.is_some_and(|x| started < x) {
        return Verdict::Stale("started before the current X server");
    }
    let age = facts.age_secs;
    match probe {
        Probe::Skipped | Probe::Answered => Verdict::Keep,
        Probe::NoListener if age >= SILENT_OWNER_MIN_AGE_SECS => {
            Verdict::Stale("holds the lock but is not listening")
        }
        Probe::Silent | Probe::BadReply if age >= WEDGED_OWNER_MIN_AGE_SECS => {
            Verdict::Stale("not answering")
        }
        _ => Verdict::Keep,
    }
}

/// `/tmp/.X<n>-lock` for a local `$DISPLAY` (`:0`, `:0.0`, `unix:0`); `None` for TCP.
/// The X server writes its PID there.
pub(crate) fn x_server_lock_path(display: &str) -> Option<PathBuf> {
    let (host, rest) = display.rsplit_once(':')?;
    if !(host.is_empty() || host == "unix") {
        return None;
    }
    let num = rest.split('.').next()?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(PathBuf::from(format!("/tmp/.X{num}-lock")))
}

/// PID from the text of an X server lock file (`"      1216\n"`).
pub(crate) fn parse_x_lock_pid(raw: &str) -> Option<u32> {
    raw.trim().parse().ok().filter(|&p| p > 0)
}

fn x_server_started_ticks(display: &str) -> Option<u64> {
    let raw = fs::read_to_string(x_server_lock_path(display)?).ok()?;
    process_start_ticks(parse_x_lock_pid(&raw)?)
}

fn clock_ticks_per_sec() -> f64 {
    // SAFETY: sysconf has no preconditions.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz > 0 {
        hz as f64
    } else {
        100.0
    }
}

/// Seconds since boot (first field of `/proc/uptime`), same basis as the start ticks.
fn uptime_secs() -> Option<f64> {
    fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// `starttime` (field 22) from the text of `/proc/<pid>/stat`; the command name may hold
/// spaces and parentheses, so fields are counted after the last `)`.
pub(crate) fn parse_stat_start_ticks(stat: &str) -> Option<u64> {
    let after = &stat[stat.rfind(')')? + 1..];
    // after ")" the fields start at #3 (state); starttime is #22 -> index 19.
    after.split_whitespace().nth(19)?.parse().ok()
}

fn process_stat(pid: u32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/stat")).ok()
}

/// Boot-relative start of `pid` in clock ticks, or `None` if it no longer exists.
pub(crate) fn process_start_ticks(pid: u32) -> Option<u64> {
    let stat = process_stat(pid)?;
    if is_zombie_stat(&stat) {
        return None;
    }
    parse_stat_start_ticks(&stat)
}

fn is_zombie_stat(stat: &str) -> bool {
    stat.rfind(')')
        .and_then(|i| stat[i + 1..].split_whitespace().next())
        .is_some_and(|s| s == "Z" || s == "X")
}

fn process_alive(pid: u32) -> bool {
    process_stat(pid).is_some_and(|s| !is_zombie_stat(&s))
}

/// True for a Start menu process of ours: same user, and its name or `argv[0]` is the
/// Start menu (standalone binary or the `thanksos-shell-bin` applet).
pub(crate) fn is_start_menu_process(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let Ok(meta) = fs::metadata(format!("/proc/{pid}")) else {
        return false;
    };
    if meta.uid() != paths::effective_uid() {
        return false;
    }
    let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    if comm.trim_end().starts_with("thanksos-startmenu") {
        return true;
    }
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let argv0 = cmdline.split(|&b| b == 0).next().unwrap_or_default();
    let base = argv0.rsplit(|&b| b == b'/').next().unwrap_or_default();
    base.starts_with(b"thanksos-startmenu")
}

fn wait_gone(pid: u32, within: Duration) -> bool {
    let end = Instant::now() + within;
    loop {
        if !process_alive(pid) {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stop the stale owner `pid` by PID: a polite `q` over IPC, then SIGTERM, then SIGKILL.
/// Returns true once it is gone.
fn retire(sock: &Path, pid: u32, why: &str) -> bool {
    eprintln!(
        "thanksos-startmenu: retiring stale instance {pid} ({why}) on {}",
        sock.display()
    );
    let _ = ipc::ask(sock, "q", Duration::from_millis(300));
    if wait_gone(pid, Duration::from_millis(500)) {
        return true;
    }
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        // Re-check identity right before each signal so a recycled PID is never hit.
        if !process_alive(pid) {
            return true;
        }
        if !is_start_menu_process(pid) {
            return !process_alive(pid);
        }
        // SAFETY: plain kill(2) on a verified PID of our own user.
        unsafe {
            libc::kill(pid as libc::pid_t, sig);
        }
        if wait_gone(pid, Duration::from_millis(1500)) {
            return true;
        }
    }
    false
}

/// Remove a socket file nobody listens on any more (the dead owner never unlinked it).
fn unlink_dead_socket(sock: &Path) {
    let Ok(meta) = fs::symlink_metadata(sock) else {
        return;
    };
    use std::os::unix::fs::FileTypeExt;
    if !meta.file_type().is_socket() || meta.uid() != paths::effective_uid() {
        return;
    }
    if std::os::unix::net::UnixStream::connect(sock)
        .err()
        .is_some_and(|e| e.kind() == io::ErrorKind::ConnectionRefused)
    {
        let _ = fs::remove_file(sock);
    }
}

/// Check the lock owner against `probe` and the current X server; retire it when it is
/// stale. Returns true when an owner was retired (the caller can now take over).
pub(crate) fn retire_stale_owner(sock: &Path, lock_path: &Path, probe: Probe) -> bool {
    let Some(pid) = ipc::lock_pid_at(lock_path) else {
        return false;
    };
    if pid == 0 || !is_start_menu_process(pid) {
        return false;
    }
    let display = std::env::var("DISPLAY").unwrap_or_default();
    let started_ticks = process_start_ticks(pid);
    let age_secs = match (started_ticks, uptime_secs()) {
        (Some(t), Some(up)) => (up - t as f64 / clock_ticks_per_sec()).max(0.0),
        _ => 0.0,
    };
    let facts = OwnerFacts {
        started_ticks,
        x_server_started_ticks: x_server_started_ticks(&display),
        age_secs,
    };
    match judge_owner(facts, probe) {
        Verdict::Keep => false,
        Verdict::Stale(why) => {
            let gone = retire(sock, pid, why);
            if gone {
                unlink_dead_socket(sock);
            }
            gone
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/instance__tests.rs"]
mod tests;
