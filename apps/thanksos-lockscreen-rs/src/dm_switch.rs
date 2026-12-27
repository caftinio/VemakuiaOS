//! "Other user" (switch to the login screen) gate.
//!
//! Switching needs a display manager that serves `org.freedesktop.DisplayManager` on the system
//! bus (`dm-tool switch-to-greeter` talks to it). Without one the tile is hidden, the CLI refuses
//! before it locks anything, and a click can never leave a hung helper behind: every step is
//! bounded and every failure keeps the session locked.
//!
//! The lock screen never waits for this: it maps with the tile hidden and [`spawn_probe`]
//! reveals it from a background thread once the bus has answered. The probe and the switch
//! resolve the helper the same way ([`resolve_tool`]), so "available" always means "the very
//! executable that would run".

use std::env;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::settings;

/// Well-known bus name a switch-capable display manager owns.
pub(crate) const DM_BUS_NAME: &str = "org.freedesktop.DisplayManager";
/// Longest the lock screen waits for the bus to answer `NameHasOwner`.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);
/// Longest `dm-tool switch-to-greeter` may run before it is killed.
pub(crate) const SWITCH_TIMEOUT: Duration = Duration::from_secs(5);

/// Test-only override (`THANKSOS_LOCK_TEST_DM_AVAILABLE=0|1`), honoured only outside a packaged
/// install, so a real lock screen always asks the bus.
fn test_override() -> Option<bool> {
    if settings::is_packaged_path(None) {
        return None;
    }
    match env::var("THANKSOS_LOCK_TEST_DM_AVAILABLE").ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Resolve `tool` to the executable that would actually run: an absolute path must be an
/// executable regular file; a bare name is looked up in `PATH`. `None` = nothing to run.
pub(crate) fn resolve_tool(tool: &str) -> Option<PathBuf> {
    let is_exec = |p: &Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if tool.is_empty() {
        return None;
    }
    if tool.contains('/') {
        let p = PathBuf::from(tool);
        return (p.is_absolute() && is_exec(&p)).then_some(p);
    }
    let path = env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(tool))
        .find(|p| is_exec(p))
}

/// `NameHasOwner(name)` on the system bus; the call is bounded by `timeout`.
fn name_has_owner(name: &str, timeout: Duration) -> Option<bool> {
    let conn = zbus::blocking::connection::Builder::system()
        .ok()?
        .method_timeout(timeout)
        .build()
        .ok()?;
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(name,),
        )
        .ok()?;
    reply.body().deserialize::<bool>().ok()
}

/// [`name_has_owner`] for a caller that must not wait past `timeout` (the CLI).
fn name_has_owner_bounded(name: &str, timeout: Duration) -> Option<bool> {
    let (tx, rx) = mpsc::channel();
    let name = name.to_string();
    thread::Builder::new()
        .name("dm-probe".into())
        .spawn(move || {
            let _ = tx.send(name_has_owner(&name, timeout));
        })
        .ok()?;
    rx.recv_timeout(timeout).ok().flatten()
}

/// Decide from the probe results: the helper must exist and the bus must confirm an owner.
/// Anything unknown (no bus, timeout, error) hides the switch (fail closed).
pub(crate) fn decide(tool_present: bool, owner: Option<bool>) -> bool {
    tool_present && owner == Some(true)
}

/// True when "Other user" can work: `dm_tool` resolves to an executable and a display manager
/// owns [`DM_BUS_NAME`]. Blocks up to [`PROBE_TIMEOUT`] (CLI use).
pub(crate) fn switch_to_greeter_available(dm_tool: &str) -> bool {
    if let Some(v) = test_override() {
        return v;
    }
    let tool_present = resolve_tool(dm_tool).is_some();
    if !tool_present {
        return false;
    }
    decide(tool_present, name_has_owner_bounded(DM_BUS_NAME, PROBE_TIMEOUT))
}

/// Run `probe` on a background thread and hand its answer to `done`. Returns at once: the
/// lock screen maps with the tile hidden and never waits for the bus.
pub(crate) fn spawn_probe_with<P, D>(probe: P, done: D) -> bool
where
    P: FnOnce() -> bool + Send + 'static,
    D: FnOnce(bool) + Send + 'static,
{
    thread::Builder::new()
        .name("dm-probe".into())
        .spawn(move || done(probe()))
        .is_ok()
}

/// The lock UI's asynchronous availability check for `dm_tool`.
pub(crate) fn spawn_probe<D>(dm_tool: String, done: D) -> bool
where
    D: FnOnce(bool) + Send + 'static,
{
    spawn_probe_with(
        move || {
            if let Some(v) = test_override() {
                return v;
            }
            let tool_present = resolve_tool(&dm_tool).is_some();
            // Already off the paint path: call the bus directly (bounded by the method
            // timeout), no extra helper thread left behind.
            tool_present && decide(tool_present, name_has_owner(DM_BUS_NAME, PROBE_TIMEOUT))
        },
        done,
    )
}

/// Outcome of one bounded `switch-to-greeter` run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SwitchResult {
    Switched,
    Failed(String),
}

/// Wait for `child` until `limit` (woken by its pidfd the moment it exits), killing and
/// reaping it on timeout.
fn wait_bounded(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + limit;
    let pidfd = {
        let rc = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id() as libc::pid_t, 0 as libc::c_uint) };
        (rc >= 0).then(|| unsafe { OwnedFd::from_raw_fd(rc as i32) })
    };
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Some(st),
            Ok(None) if Instant::now() < deadline => {
                let rem = deadline.saturating_duration_since(Instant::now());
                match &pidfd {
                    Some(fd) => {
                        let mut p = libc::pollfd {
                            fd: fd.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        let ms = rem.as_millis().clamp(1, i32::MAX as u128) as i32;
                        unsafe { libc::poll(&mut p, 1, ms) };
                    }
                    None => thread::sleep(rem.min(Duration::from_millis(50))),
                }
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Run `<dm_tool> switch-to-greeter` with a hard time limit. Never touches the lock state.
pub(crate) fn run_switch_to_greeter(dm_tool: &str, limit: Duration) -> SwitchResult {
    let Some(tool) = resolve_tool(dm_tool) else {
        return SwitchResult::Failed(format!("{dm_tool} is not installed"));
    };
    let mut child = match Command::new(&tool)
        .arg("switch-to-greeter")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return SwitchResult::Failed(format!("cannot run {dm_tool}: {e}")),
    };
    match wait_bounded(&mut child, limit) {
        Some(st) if st.success() => SwitchResult::Switched,
        Some(st) => SwitchResult::Failed(format!("switch-to-greeter exited with {:?}", st.code())),
        None => SwitchResult::Failed(format!("switch-to-greeter gave no answer in {limit:?}")),
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/dm_switch__tests.rs"]
mod tests;
