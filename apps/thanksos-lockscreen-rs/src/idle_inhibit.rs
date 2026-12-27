//! Fullscreen application & gamepad activity idle inhibition for `thanksos-lockscreen-rs`.
//!
//! Prevents automatic idle screen locking while a fullscreen application is active on X11
//! (`_THANKSOS_FULLSCREEN_ACTIVE == 1`, with `_NET_ACTIVE_WINDOW` + `_NET_WM_STATE_FULLSCREEN`
//! fallback) or while recent gamepad input has been observed on `/dev/input/js0..js3`
//! within the last 60 seconds. Manual Lock and `PrepareForSleep` remain unaffected.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, MapState, Window};
use x11rb::rust_connection::RustConnection;

/// How long a real gamepad button/axis event inhibits idle locking.
pub const GAMEPAD_INHIBIT_DURATION: Duration = Duration::from_secs(60);

/// Linux joystick event types (`<linux/joystick.h>`).
pub const JS_EVENT_BUTTON: u8 = 0x01;
pub const JS_EVENT_AXIS: u8 = 0x02;
pub const JS_EVENT_INIT: u8 = 0x80;

/// Analog stick deadzone (out of 32767) so minor stick drift does not inhibit idle forever.
pub const AXIS_DEADZONE: u16 = 4096;

/// Number of `/dev/input/jsN` slots inspected (`js0..js3`).
const MAX_JS_SLOTS: usize = 4;

/// Maximum packets drained per device per poll to stay bounded even on noisy streams.
const MAX_PACKETS_PER_POLL: usize = 256;

/// Linux `struct js_event` (8 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsEvent {
    pub time: u32,
    pub value: i16,
    pub event_type: u8,
    pub number: u8,
}

impl JsEvent {
    pub fn from_bytes(raw: [u8; 8]) -> Self {
        Self {
            time: u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]),
            value: i16::from_ne_bytes([raw[4], raw[5]]),
            event_type: raw[6],
            number: raw[7],
        }
    }

    #[cfg(test)]
    pub fn to_bytes(self) -> [u8; 8] {
        let t = self.time.to_ne_bytes();
        let v = self.value.to_ne_bytes();
        [t[0], t[1], t[2], t[3], v[0], v[1], self.event_type, self.number]
    }

    /// True when this event represents real user gamepad input (ignoring synthetic
    /// `JS_EVENT_INIT` bursts sent on device open and tiny analog stick deadzone jitter).
    pub fn is_real_activity(&self) -> bool {
        if (self.event_type & JS_EVENT_INIT) != 0 {
            return false;
        }
        match self.event_type {
            JS_EVENT_BUTTON => true,
            JS_EVENT_AXIS => self.value.unsigned_abs() > AXIS_DEADZONE,
            _ => false,
        }
    }
}

/// Snapshot of current idle inhibition reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InhibitState {
    pub fullscreen: bool,
    pub gamepad: bool,
}

impl InhibitState {
    pub fn any(self) -> bool {
        self.fullscreen || self.gamepad
    }
}

/// Pure idle inhibition predicate for unit testing.
pub fn should_inhibit_idle(
    fullscreen: bool,
    last_gamepad_activity: Option<Instant>,
    now: Instant,
) -> bool {
    fullscreen
        || last_gamepad_activity
            .is_some_and(|t| now.saturating_duration_since(t) < GAMEPAD_INHIBIT_DURATION)
}

/// Non-blocking tracker for `/dev/input/js0..js3` controller activity.
pub struct GamepadTracker {
    input_dir: PathBuf,
    slots: [Option<File>; MAX_JS_SLOTS],
    last_activity: Option<Instant>,
}

impl Default for GamepadTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl GamepadTracker {
    pub fn new() -> Self {
        Self::with_dir(PathBuf::from("/dev/input"))
    }

    pub fn with_dir(input_dir: PathBuf) -> Self {
        Self {
            input_dir,
            slots: [None, None, None, None],
            last_activity: None,
        }
    }

    #[cfg(test)]
    pub fn last_activity(&self) -> Option<Instant> {
        self.last_activity
    }

    pub fn is_active(&self, now: Instant) -> bool {
        should_inhibit_idle(false, self.last_activity, now)
    }

    /// Drain pending non-blocking `js_event` packets from `js0..js3` and report whether
    /// controller input occurred within [`GAMEPAD_INHIBIT_DURATION`].
    pub fn poll(&mut self, now: Instant) -> bool {
        for idx in 0..MAX_JS_SLOTS {
            if self.slots[idx].is_none() {
                let path = self.input_dir.join(format!("js{idx}"));
                if let Ok(file) = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                    .open(&path)
                {
                    self.slots[idx] = Some(file);
                }
            }
            if let Some(ref mut file) = self.slots[idx] {
                let mut close_slot = false;
                let mut buf = [0u8; 8];
                for _ in 0..MAX_PACKETS_PER_POLL {
                    match file.read(&mut buf) {
                        Ok(8) => {
                            let ev = JsEvent::from_bytes(buf);
                            if ev.is_real_activity() {
                                self.last_activity = Some(now);
                            }
                        }
                        Ok(0) => {
                            close_slot = true;
                            break;
                        }
                        Ok(_) => break,
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => {
                            close_slot = true;
                            break;
                        }
                    }
                }
                if close_slot {
                    self.slots[idx] = None;
                }
            }
        }
        self.is_active(now)
    }
}

/// Cached X11 atoms used to detect fullscreen clients.
#[derive(Debug, Clone, Copy)]
pub struct FullscreenAtoms {
    pub thanksos_fullscreen_active: u32,
    pub net_supporting_wm_check: u32,
    pub net_active_window: u32,
    pub net_wm_state: u32,
    pub net_wm_state_fullscreen: u32,
}

impl FullscreenAtoms {
    pub fn intern(conn: &RustConnection) -> Option<Self> {
        let intern = |name: &[u8]| conn.intern_atom(false, name).ok()?.reply().ok().map(|r| r.atom);
        Some(Self {
            thanksos_fullscreen_active: intern(b"_THANKSOS_FULLSCREEN_ACTIVE")?,
            net_supporting_wm_check: intern(b"_NET_SUPPORTING_WM_CHECK")?,
            net_active_window: intern(b"_NET_ACTIVE_WINDOW")?,
            net_wm_state: intern(b"_NET_WM_STATE")?,
            net_wm_state_fullscreen: intern(b"_NET_WM_STATE_FULLSCREEN")?,
        })
    }
}

/// Verify that an EWMH-compliant WM is live via the round-trip `_NET_SUPPORTING_WM_CHECK` window.
fn has_valid_supporting_wm(
    conn: &RustConnection,
    root: Window,
    atoms: &FullscreenAtoms,
) -> bool {
    let Some(wm_win) = conn
        .get_property(false, root, atoms.net_supporting_wm_check, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .filter(|&w| w != 0)
    else {
        return false;
    };
    conn.get_property(false, wm_win, atoms.net_supporting_wm_check, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        == Some(wm_win)
}

/// Query X11 for whether a fullscreen window is currently active.
///
/// Never blindly trusts root `_THANKSOS_FULLSCREEN_ACTIVE` (which any X11 client could write):
/// requires a live `_NET_SUPPORTING_WM_CHECK` window AND a currently viewable
/// `_NET_ACTIVE_WINDOW` bearing `_NET_WM_STATE_FULLSCREEN`. An explicit
/// `_THANKSOS_FULLSCREEN_ACTIVE == 0` from the WM still suppresses inhibition.
pub fn is_fullscreen_active_on(
    conn: &RustConnection,
    root: Window,
    atoms: &FullscreenAtoms,
) -> bool {
    if !has_valid_supporting_wm(conn, root, atoms) {
        return false;
    }

    if let Ok(cookie) = conn.get_property(
        false,
        root,
        atoms.thanksos_fullscreen_active,
        AtomEnum::CARDINAL,
        0,
        1,
    ) {
        if let Ok(reply) = cookie.reply() {
            if let Some(0) = reply.value32().and_then(|mut it| it.next()) {
                return false;
            }
        }
    }

    let active_win = conn
        .get_property(false, root, atoms.net_active_window, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .unwrap_or(0);
    if active_win == 0 {
        return false;
    }
    let viewable = conn
        .get_window_attributes(active_win)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|a| a.map_state == MapState::VIEWABLE);
    if !viewable {
        return false;
    }
    conn.get_property(false, active_win, atoms.net_wm_state, AtomEnum::ATOM, 0, 64)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect::<Vec<_>>()))
        .is_some_and(|states| states.contains(&atoms.net_wm_state_fullscreen))
}

/// Persistent lightweight X11 connection for fullscreen probing in `thanksos-lockscreen`.
pub struct X11FullscreenProbe {
    conn: RustConnection,
    root: Window,
    atoms: FullscreenAtoms,
}

impl X11FullscreenProbe {
    pub fn open(display: Option<&str>) -> Option<Self> {
        #[cfg(test)]
        if !crate::settings::test_fence::hidden_display(display) {
            return None;
        }
        let (conn, screen_num) = RustConnection::connect(display).ok()?;
        let root = conn.setup().roots.get(screen_num)?.root;
        let atoms = FullscreenAtoms::intern(&conn)?;
        Some(Self { conn, root, atoms })
    }

    pub fn is_fullscreen_active(&self) -> bool {
        is_fullscreen_active_on(&self.conn, self.root, &self.atoms)
    }
}

/// Combined fullscreen + gamepad idle inhibitor for the lock screen daemon.
pub struct IdleInhibitor {
    x11: Option<X11FullscreenProbe>,
    gamepad: GamepadTracker,
}

impl Default for IdleInhibitor {
    fn default() -> Self {
        Self::new()
    }
}

impl IdleInhibitor {
    pub fn new() -> Self {
        Self {
            x11: X11FullscreenProbe::open(None),
            gamepad: GamepadTracker::new(),
        }
    }

    pub fn check(&mut self, now: Instant) -> InhibitState {
        let fullscreen = self
            .x11
            .as_ref()
            .is_some_and(X11FullscreenProbe::is_fullscreen_active);
        let gamepad = self.gamepad.poll(now);
        InhibitState { fullscreen, gamepad }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/idle_inhibit__tests.rs"]
mod tests;
