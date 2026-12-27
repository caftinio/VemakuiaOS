//! Boot splash (plymouth) handoff before the display manager takes its VT.
//!
//! While plymouthd runs it owns the boot console (tty1, `VT_PROCESS` + `KD_GRAPHICS`) and the DRM
//! device, so the splash must quit BEFORE the first VT switch / X server start, and really be
//! gone, before the X server can take the screen.
//!
//! It quits with a plain `plymouth quit`, never `--retain-splash`. Retaining the frame only works
//! when the new display server already owns the screen before plymouthd exits (it copies the
//! frame with `-background none`). Here plymouthd exits first: the kernel removes its framebuffer
//! from the screen on close (`drm_fb_release()`), so no frame survives anyway, and
//! `--retain-splash` only leaves tty1 in `VT_AUTO` + `KD_GRAPHICS`. The kernel's `set_console()`
//! silently drops every switch away from such a console, which cost a 3 s VT switch timeout on
//! every boot. A plain quit puts tty1 back into text mode itself, so the switch to the login VT
//! lands at once (`xserver::activate_vt` still repairs a console a splash left in graphics mode).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::supervise::{self, PidFd};

/// Longest the daemon waits for plymouthd to exit after asking it to quit. Event-driven
/// (pidfd), so a normal handoff costs only the time plymouthd really needs.
pub const SPLASH_SETTLE: Duration = Duration::from_secs(1);
/// Bound on one `plymouth` client call.
const PLYMOUTH_CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// Bound on `plymouth --ping`.
const PLYMOUTH_PING_TIMEOUT: Duration = Duration::from_secs(2);
/// The quit request: plain, so plymouthd puts its console back into text mode on the way out.
const QUIT_ARGS: [&str; 1] = ["quit"];
/// Re-check cadence when plymouthd's pid cannot be pinned (no pid file).
const PING_POLL: Duration = Duration::from_millis(25);

/// A boot splash the display manager must hand the console over from.
pub trait BootSplash {
    /// True while the splash daemon answers.
    fn running(&mut self) -> bool;
    /// Ask the splash daemon to quit (giving its console back in text mode), then wait up to
    /// `settle` for it to be gone. `true` = it is gone.
    fn quit(&mut self, settle: Duration) -> bool;
}

/// What [`SplashHandoff::release`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// Released earlier (or never present in this run); nothing was asked.
    AlreadyGone,
    /// No splash daemon answered.
    NotRunning,
    /// The splash quit and is gone.
    Released,
    /// The splash was asked to quit but still answers; the next start asks again.
    StillRunning,
}

/// Tracks the splash across X server (re)starts: asked to quit before every start until it is
/// confirmed gone, then never asked again.
pub struct SplashHandoff<S: BootSplash> {
    splash: S,
    gone: bool,
}

impl<S: BootSplash> SplashHandoff<S> {
    pub fn new(splash: S) -> Self {
        Self { splash, gone: false }
    }

    /// A handoff that never touches the splash (the non-root sandbox harness).
    pub fn inert(splash: S) -> Self {
        Self { splash, gone: true }
    }

    /// Call right before every VT switch / X server start.
    pub fn release(&mut self) -> Release {
        if self.gone {
            return Release::AlreadyGone;
        }
        if !self.splash.running() {
            self.gone = true;
            return Release::NotRunning;
        }
        if self.splash.quit(SPLASH_SETTLE) {
            self.gone = true;
            Release::Released
        } else {
            Release::StillRunning
        }
    }

    /// The daemon is giving up on the display: a splash still up is asked to quit once more, so
    /// the text login that takes over is visible.
    pub fn give_up(&mut self) {
        if !self.gone && self.splash.running() {
            self.gone = self.splash.quit(SPLASH_SETTLE);
        }
    }

    pub fn splash(&self) -> &S {
        &self.splash
    }
}

/// Release the splash, then start the display. Every X server start goes through here so the
/// splash can never still own the console when the daemon asks for its VT.
pub fn start_after_splash<S: BootSplash, T>(
    handoff: &mut SplashHandoff<S>,
    start: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let t0 = Instant::now();
    match handoff.release() {
        Release::Released => crate::log_msg(&format!(
            "boot splash handed over the console in {} ms",
            t0.elapsed().as_millis()
        )),
        Release::StillRunning => {
            crate::log_msg("boot splash still running after quit; continuing (asked again on the next start)")
        }
        Release::AlreadyGone | Release::NotRunning => {}
    }
    start()
}

/// The real plymouth: `/usr/bin/plymouth` client, plymouthd's pid file for an event-driven
/// wait on its exit.
pub struct Plymouth {
    bin: PathBuf,
    pid_file: PathBuf,
}

impl Default for Plymouth {
    fn default() -> Self {
        Self {
            bin: PathBuf::from("/usr/bin/plymouth"),
            pid_file: PathBuf::from("/run/plymouth/pid"),
        }
    }
}

impl Plymouth {
    fn call(&self, args: &[&str], timeout: Duration) -> bool {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args).env_clear().stderr(Stdio::null());
        matches!(supervise::run_helper(&mut cmd, timeout), Ok((st, _)) if st.success())
    }

    /// Pin plymouthd by pidfd (pid file + `comm` check on both sides of the open, so a
    /// recycled pid is never waited on).
    fn pin_daemon(&self) -> Option<PidFd> {
        let pid = read_pid_file(&self.pid_file)?;
        if !is_plymouthd(pid) {
            return None;
        }
        let fd = PidFd::open(pid).ok()?;
        (is_plymouthd(pid) && !fd.has_exited()).then_some(fd)
    }
}

impl BootSplash for Plymouth {
    fn running(&mut self) -> bool {
        self.bin.is_file() && self.call(&["--ping"], PLYMOUTH_PING_TIMEOUT)
    }

    fn quit(&mut self, settle: Duration) -> bool {
        let pinned = self.pin_daemon();
        let deadline = Instant::now() + settle;
        let _ = self.call(&QUIT_ARGS, PLYMOUTH_CALL_TIMEOUT);
        if let Some(fd) = pinned {
            return fd.wait_exit(supervise::remaining(deadline));
        }
        // No pid file: re-ask the daemon until it stops answering (bounded).
        loop {
            if !self.call(&["--ping"], PLYMOUTH_PING_TIMEOUT) {
                return true;
            }
            let rem = supervise::remaining(deadline);
            if rem.is_zero() {
                return false;
            }
            std::thread::sleep(rem.min(PING_POLL));
        }
    }
}

fn read_pid_file(path: &Path) -> Option<libc::pid_t> {
    let s = fs::read_to_string(path).ok()?;
    s.trim().parse::<libc::pid_t>().ok().filter(|p| *p > 1)
}

fn is_plymouthd(pid: libc::pid_t) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "plymouthd")
}

#[cfg(test)]
#[path = "../tests/unit/src/splash__tests.rs"]
mod tests;
