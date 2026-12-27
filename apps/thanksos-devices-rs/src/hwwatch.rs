//! Recovery after a monitor was switched off and on.
//!
//! One thread sleeps in `poll()` on two sources, RandR notifications and `pactl subscribe`, lets
//! bursts settle ([`SETTLE`]) and then compares what is with what should be:
//! - **Display**: after a reconnect, or when the saved resolution silently fell to 60 Hz, run
//!   `thanksos-settings --apply-display-mode`. Nothing runs while the mode already matches (no black
//!   blink), nor when a display tool is open (that is the user choosing a mode).
//! - **Sound**: the default output that vanished with the monitor becomes the default again when
//!   it returns, unless the user picked another one meanwhile.
//!
//! Decisions are plain state machines ([`DisplayTracker`], [`AudioTracker`]); real changes go
//! through [`HwActions`] and are refused in automation and test sessions.

use crate::{eject, hw};
use thanksos_common_rs::{config, paths};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// Quiet time after the last event before anything is judged (EDID renegotiation comes in bursts).
pub const SETTLE: Duration = Duration::from_millis(1200);
/// Look again after a mode was applied, also when no event follows.
const VERIFY: Duration = Duration::from_secs(3);
/// A link that cannot hold the mode must not blink forever.
const MAX_APPLIES: usize = 3;
const APPLY_WINDOW: Duration = Duration::from_secs(60);
/// A sound output that vanishes this close to a monitor disconnect went away with the monitor.
const SAME_CAUSE: Duration = Duration::from_secs(30);
const CMD_TIMEOUT: Duration = Duration::from_secs(20);
const PACTL_RETRY: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------
// Debounce
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Debounce {
    due: Option<Instant>,
}

impl Debounce {
    /// (Re)start the quiet time.
    pub fn arm(&mut self, now: Instant, delay: Duration) {
        self.due = Some(now + delay);
    }

    /// True once when the quiet time is over.
    pub fn fire(&mut self, now: Instant) -> bool {
        let hit = self.due.is_some_and(|d| now >= d);
        if hit {
            self.due = None;
        }
        hit
    }
}

// ---------------------------------------------------------------------------
// Display decisions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub rate: f64,
}

impl Mode {
    pub fn same(&self, o: &Mode) -> bool {
        self.same_size(o) && (self.rate - o.rate).abs() <= 0.5
    }

    fn same_size(&self, o: &Mode) -> bool {
        self.w == o.w && self.h == o.h
    }

    /// `self` is the saved mode; `live` is the same picture at the 60 Hz fallback rate.
    pub fn fell_to_60(&self, live: &Mode) -> bool {
        self.same_size(live) && (live.rate - 60.0).abs() <= 0.5 && self.rate > live.rate + 1.0
    }

    fn json(&self) -> Value {
        json!({"w": self.w, "h": self.h, "rate": (self.rate * 100.0).round() / 100.0})
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedMode {
    pub output: String,
    pub mode: Mode,
}

pub fn parse_saved(m: &Map<String, Value>) -> Option<SavedMode> {
    let dim = |k: &str| m.get(k)?.as_u64().filter(|n| (1..=16384).contains(n)).map(|n| n as u32);
    Some(SavedMode {
        output: m.get("output")?.as_str().filter(|s| !s.is_empty())?.to_string(),
        mode: Mode {
            w: dim("w")?,
            h: dim("h")?,
            rate: m.get("rate")?.as_f64().filter(|r| r.is_finite() && *r > 0.0)?,
        },
    })
}

fn read_saved() -> Option<SavedMode> {
    let path = std::env::var_os("THANKSOS_SETTINGS_DISPLAY_MODE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(paths::config_dir("settings").ok()?.join("display-mode.json")))?;
    parse_saved(&config::read(&path))
}

#[derive(Debug, Clone, Default)]
pub struct LiveOutput {
    pub connected: bool,
    pub mode: Option<Mode>,
    pub offered: Vec<Mode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Keep(&'static str),
    Reapply(&'static str),
}

/// Follows the output the saved mode belongs to.
#[derive(Debug, Default)]
pub struct DisplayTracker {
    /// Seen disconnected and not back in the saved mode since.
    was_down: bool,
    /// The saved mode was active and the user did not leave it on purpose.
    was_good: bool,
    applies: Vec<Instant>,
}

impl DisplayTracker {
    pub fn note_disconnected(&mut self) {
        self.was_down = true;
    }

    /// Judge the settled state. `user_tool`: a display tool was open while the events came.
    pub fn settle(
        &mut self,
        now: Instant,
        saved: &SavedMode,
        live: Option<&LiveOutput>,
        user_tool: bool,
    ) -> Verdict {
        let Some(live) = live.filter(|l| l.connected) else {
            self.was_down = true;
            return Verdict::Keep("disconnected");
        };
        if live.mode.is_some_and(|m| m.same(&saved.mode)) {
            self.was_down = false;
            self.was_good = true;
            return Verdict::Keep("already in the saved mode");
        }
        if !live.offered.iter().any(|m| m.same(&saved.mode)) {
            // Another monitor, or its mode list is not complete yet: the next event decides.
            return Verdict::Keep("saved mode is not offered");
        }
        let fell = live.mode.is_some_and(|m| saved.mode.fell_to_60(&m));
        let why = if self.was_down {
            "monitor reconnected"
        } else if user_tool {
            self.was_good = false;
            return Verdict::Keep("changed with a display tool");
        } else if fell && self.was_good {
            "refresh rate fell to 60 Hz"
        } else {
            // A game's own resolution is temporary; another rate at this size is a choice.
            if live.mode.is_some_and(|m| m.same_size(&saved.mode)) {
                self.was_good = false;
            }
            return Verdict::Keep("other mode chosen");
        };
        self.applies.retain(|t| now.duration_since(*t) < APPLY_WINDOW);
        if self.applies.len() >= MAX_APPLIES {
            self.was_down = false;
            self.was_good = false;
            return Verdict::Keep("gave up: the mode does not hold");
        }
        self.applies.push(now);
        Verdict::Reapply(why)
    }
}

// ---------------------------------------------------------------------------
// Sound decisions
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Lost {
    at: Instant,
    fallback: String,
    sinks: Vec<String>,
}

#[derive(Debug, Default)]
pub struct AudioTracker {
    preferred: Option<String>,
    lost: Option<Lost>,
    monitor_down: Option<Instant>,
}

impl AudioTracker {
    pub fn note_monitor_down(&mut self, now: Instant) {
        self.monitor_down = Some(now);
    }

    /// Take in the settled state; returns the output to make the default again, if any.
    pub fn observe(&mut self, now: Instant, default: &str, sinks: &[String]) -> Option<String> {
        let exists = |n: &str| sinks.iter().any(|s| s == n);
        let usable = exists(default) && default != "auto_null";
        let Some(pref) = self.preferred.clone() else {
            self.preferred = usable.then(|| default.to_string());
            return None;
        };
        if !exists(&pref) {
            match &mut self.lost {
                None => {
                    self.lost = Some(Lost {
                        at: now,
                        fallback: default.to_string(),
                        sinks: sinks.to_vec(),
                    });
                }
                Some(l) => {
                    // The default moved between outputs that were both there all along: that was
                    // the user, not the sound server reacting to a plug.
                    let chosen = usable
                        && default != l.fallback
                        && exists(&l.fallback)
                        && l.sinks.iter().any(|s| s == default);
                    if chosen {
                        self.preferred = Some(default.to_string());
                        self.lost = None;
                    } else {
                        l.fallback = default.to_string();
                        l.sinks = sinks.to_vec();
                    }
                }
            }
            return None;
        }
        if let Some(l) = self.lost.take() {
            let with_monitor = self
                .monitor_down
                .is_some_and(|d| l.at.max(d).duration_since(l.at.min(d)) <= SAME_CAUSE);
            if default != pref && with_monitor {
                return Some(pref);
            }
        }
        if usable {
            self.preferred = Some(default.to_string());
        }
        None
    }
}

/// Second column of `pactl list short sinks`.
pub fn parse_sinks(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split('\t').nth(1))
        .map(str::to_string)
        .collect()
}

/// Outputs coming or going and default changes matter; volume changes do not.
pub fn audio_event_matters(line: &str) -> bool {
    line.contains(" on server")
        || (line.contains(" on sink #") && (line.contains("'new'") || line.contains("'remove'")))
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

pub trait HwActions {
    fn apply_display_mode(&mut self) -> Result<(), String>;
    fn set_default_sink(&mut self, name: &str) -> Result<(), String>;
}

struct LiveActions;

impl HwActions for LiveActions {
    fn apply_display_mode(&mut self) -> Result<(), String> {
        if let Some(why) = eject::refusal() {
            return Err(why);
        }
        // Checks the live mode once more itself before it touches anything.
        let argv = hw::find_peer_command(
            "THANKSOS_DEVICES_SETTINGS_CMD",
            "thanksos-settings",
            &["--apply-display-mode"],
        )
        .ok_or("thanksos-settings was not found")?;
        run_ok(&argv)
    }

    fn set_default_sink(&mut self, name: &str) -> Result<(), String> {
        if let Some(why) = eject::refusal() {
            return Err(why);
        }
        run_ok(&["pactl", "set-default-sink", name].map(String::from))
    }
}

fn run_ok(argv: &[String]) -> Result<(), String> {
    match run_limited(argv, CMD_TIMEOUT)? {
        (true, _) => Ok(()),
        (false, text) => Err(text),
    }
}

/// Run a command with C messages and a time limit; returns success and its trimmed output.
/// Meant for short outputs only (they must fit the pipe).
pub fn run_limited(argv: &[String], limit: Duration) -> Result<(bool, String), String> {
    let (exe, args) = argv.split_first().ok_or("empty command")?;
    let mut child = Command::new(exe)
        .args(args)
        .env("LC_ALL", "C")
        .env_remove("THANKSOS_SHELL_APPLET")
        .env_remove("THANKSOS_SHELL_APPLET_PID")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{exe}: {e}"))?;
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{exe} did not finish"));
            }
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = if out.status.success() { &out.stdout } else { &out.stderr };
    Ok((out.status.success(), String::from_utf8_lossy(text).trim().to_string()))
}

/// Default output and all outputs; `None` when the sound server does not answer.
fn read_audio() -> Option<(String, Vec<String>)> {
    let ask = |args: &[&str]| {
        let argv: Vec<String> = std::iter::once(&"pactl").chain(args).map(|s| (*s).into()).collect();
        run_limited(&argv, CMD_TIMEOUT).ok().filter(|r| r.0).map(|r| r.1)
    };
    let default = ask(&["get-default-sink"])?;
    Some((default, parse_sinks(&ask(&["list", "short", "sinks"])?)))
}

/// The user has a program open that changes display modes. `thanksos-project` is not listed: it is
/// resident, so seeing it says nothing.
fn display_tool_open() -> bool {
    const TOOLS: &[&str] = &[
        "thanksos-settings", "thanksos-settings-rs", "nvidia-settings", "xrandr", "arandr",
    ];
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        let Ok(cmd) = fs::read(e.path().join("cmdline")) else {
            return false;
        };
        let exe = cmd.split(|b| *b == 0).next().unwrap_or_default();
        let base = exe.rsplit(|b| *b == b'/').next().unwrap_or_default();
        TOOLS.iter().any(|t| t.as_bytes() == base)
    })
}

// ---------------------------------------------------------------------------
// RandR
// ---------------------------------------------------------------------------

fn refresh_rate(m: &randr::ModeInfo) -> f64 {
    let mut lines = f64::from(m.vtotal);
    if m.mode_flags.contains(randr::ModeFlag::DOUBLE_SCAN) {
        lines *= 2.0;
    }
    if m.mode_flags.contains(randr::ModeFlag::INTERLACE) {
        lines /= 2.0;
    }
    let total = f64::from(m.htotal) * lines;
    if total > 0.0 { f64::from(m.dot_clock) / total } else { 0.0 }
}

type Outputs = HashMap<String, (randr::Output, LiveOutput)>;

/// Reads what the X server knows already (no probing, so no flicker).
fn read_outputs(conn: &RustConnection, root: u32) -> Result<Outputs, Box<dyn std::error::Error>> {
    let res = conn.randr_get_screen_resources_current(root)?.reply()?;
    let modes: HashMap<u32, Mode> = res
        .modes
        .iter()
        .map(|m| {
            (m.id, Mode { w: m.width.into(), h: m.height.into(), rate: refresh_rate(m) })
        })
        .collect();
    let mut out = HashMap::new();
    for &id in &res.outputs {
        let info = conn.randr_get_output_info(id, res.config_timestamp)?.reply()?;
        let mode = if info.crtc == 0 {
            None
        } else {
            let crtc = conn.randr_get_crtc_info(info.crtc, res.config_timestamp)?.reply()?;
            modes.get(&crtc.mode).copied()
        };
        out.insert(
            String::from_utf8_lossy(&info.name).into_owned(),
            (
                id,
                LiveOutput {
                    connected: info.connection != randr::Connection::DISCONNECTED,
                    mode,
                    offered: info.modes.iter().filter_map(|m| modes.get(m).copied()).collect(),
                },
            ),
        );
    }
    Ok(out)
}

fn connect() -> Result<(RustConnection, u32), Box<dyn std::error::Error>> {
    let (conn, n) = x11rb::connect(None)?;
    let root = conn.setup().roots[n].root;
    conn.randr_query_version(1, 5)?.reply()?;
    Ok((conn, root))
}

// ---------------------------------------------------------------------------
// Watcher
// ---------------------------------------------------------------------------

/// State and decisions, without any event source.
pub struct Recovery<A: HwActions> {
    actions: A,
    display: DisplayTracker,
    audio: AudioTracker,
    display_due: Debounce,
    audio_due: Debounce,
    user_tool: bool,
}

impl<A: HwActions> Recovery<A> {
    pub fn new(actions: A) -> Self {
        Self {
            actions,
            display: DisplayTracker::default(),
            audio: AudioTracker::default(),
            display_due: Debounce::default(),
            audio_due: Debounce::default(),
            user_tool: false,
        }
    }

    pub fn display_event(&mut self, now: Instant, user_tool: bool) {
        self.user_tool |= user_tool;
        self.display_due.arm(now, SETTLE);
    }

    /// `saved_output`: the output of the saved mode went away (else another one did).
    pub fn output_gone(&mut self, now: Instant, saved_output: bool) {
        if saved_output {
            self.display.note_disconnected();
        }
        self.audio.note_monitor_down(now);
    }

    pub fn display_settled(&mut self, now: Instant, saved: &SavedMode, live: Option<&LiveOutput>) {
        let tool = std::mem::take(&mut self.user_tool);
        if let Verdict::Reapply(why) = self.display.settle(now, saved, live, tool) {
            match self.actions.apply_display_mode() {
                Ok(()) => eprintln!("display: {why}, saved mode applied again"),
                Err(e) => eprintln!("display: {why}, not applied: {e}"),
            }
            self.display_due.arm(now, VERIFY);
        }
    }

    pub fn audio_settled(&mut self, now: Instant, default: &str, sinks: &[String]) {
        if let Some(name) = self.audio.observe(now, default, sinks) {
            match self.actions.set_default_sink(&name) {
                Ok(()) => eprintln!("sound: {name} is back and the default again"),
                Err(e) => eprintln!("sound: {name} is back, not made the default: {e}"),
            }
        }
    }

    fn timeout_ms(&self, now: Instant, other: Option<Instant>) -> i32 {
        [self.display_due.due, self.audio_due.due, other]
            .into_iter()
            .flatten()
            .min()
            .map_or(-1, |t| t.saturating_duration_since(now).as_millis() as i32 + 1)
    }
}

/// `pactl subscribe`, read without blocking; dies with this thread.
struct AudioEvents {
    child: Child,
    buf: Vec<u8>,
}

impl AudioEvents {
    fn start() -> Option<Self> {
        let mut cmd = Command::new("pactl");
        cmd.arg("subscribe")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // SAFETY: prctl is async-signal-safe and only affects the new child.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let ev = Self { child: cmd.spawn().ok()?, buf: Vec::new() };
        // SAFETY: the descriptor is the child's open stdout pipe.
        unsafe { libc::fcntl(ev.fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        Some(ev)
    }

    fn fd(&self) -> i32 {
        self.child.stdout.as_ref().map_or(-1, |o| o.as_raw_fd())
    }

    /// `Some(true)`: something relevant happened; `None`: the stream ended.
    fn drain(&mut self) -> Option<bool> {
        let mut chunk = [0u8; 4096];
        loop {
            match self.child.stdout.as_mut()?.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => return None,
            }
        }
        let end = self.buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let lines: Vec<u8> = self.buf.drain(..end).collect();
        Some(String::from_utf8_lossy(&lines).lines().any(audio_event_matters))
    }
}

impl Drop for AudioEvents {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn watch(conn: &RustConnection, root: u32) -> Result<(), Box<dyn std::error::Error>> {
    use randr::NotifyMask as M;
    conn.randr_select_input(root, M::SCREEN_CHANGE | M::CRTC_CHANGE | M::OUTPUT_CHANGE)?;
    conn.flush()?;

    let mut rec = Recovery::new(LiveActions);
    let mut outputs = read_outputs(conn, root)?;
    let mut audio = None;
    let mut audio_retry = Some(Instant::now());
    // Learn the starting state; a mode that differs already is not touched.
    rec.display_due.arm(Instant::now(), Duration::ZERO);

    loop {
        while let Some(ev) = conn.poll_for_event()? {
            let now = Instant::now();
            match ev {
                Event::RandrNotify(n) => {
                    if n.sub_code == randr::Notify::OUTPUT_CHANGE {
                        let oc = n.u.as_oc();
                        if oc.connection == randr::Connection::DISCONNECTED {
                            let saved = read_saved().is_some_and(|s| {
                                outputs.get(&s.output).is_some_and(|o| o.0 == oc.output)
                            });
                            // Ports that were empty all along also send this.
                            let was = outputs.values().any(|o| o.0 == oc.output && o.1.connected);
                            if was {
                                rec.output_gone(now, saved);
                            }
                        }
                    }
                }
                Event::RandrScreenChangeNotify(_) => {}
                _ => continue,
            }
            let tool = !rec.user_tool && display_tool_open();
            rec.display_event(now, tool);
        }

        let now = Instant::now();
        if audio.is_none() && audio_retry.is_some_and(|t| now >= t) {
            audio = AudioEvents::start();
            audio_retry = None;
            if audio.is_some() {
                rec.audio_due.arm(now, SETTLE);
            } else {
                audio_retry = Some(now + PACTL_RETRY);
            }
        }
        if rec.display_due.fire(now) {
            let before = std::mem::replace(&mut outputs, read_outputs(conn, root)?);
            // A disconnect may also show only here, without its own event.
            for (name, _) in before.iter().filter(|(_, o)| o.1.connected) {
                if !outputs.get(name).is_some_and(|o| o.1.connected) {
                    rec.output_gone(now, read_saved().is_some_and(|s| s.output == *name));
                }
            }
            if let Some(saved) = read_saved() {
                rec.display_settled(now, &saved, outputs.get(&saved.output).map(|o| &o.1));
            }
            // Reading replies may have queued events that poll() below would not report any more.
            continue;
        }
        if rec.audio_due.fire(now) {
            if let Some((default, sinks)) = read_audio() {
                rec.audio_settled(now, &default, &sinks);
            }
        }

        let mut fds = [conn.stream().as_raw_fd(), audio.as_ref().map_or(-1, AudioEvents::fd)]
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: valid array of two pollfd; negative descriptors are ignored.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, rec.timeout_ms(Instant::now(), audio_retry)) };
        if fds[1].revents != 0 {
            match audio.as_mut().and_then(AudioEvents::drain) {
                Some(true) => rec.audio_due.arm(Instant::now(), SETTLE),
                Some(false) => {}
                None => {
                    audio = None;
                    audio_retry = Some(Instant::now() + PACTL_RETRY);
                }
            }
        }
    }
}

/// Watch until the X session ends. Only one watcher runs per user.
pub fn run() -> i32 {
    let lock = paths::runtime_dir().join("thanksos-devices-hardware.lock");
    let Ok(lk) = OpenOptions::new().create(true).append(true).open(lock) else {
        return 1;
    };
    // SAFETY: valid open file descriptor, kept open until this function returns.
    if unsafe { libc::flock(lk.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        eprintln!("the hardware watcher runs already");
        return 0;
    }
    // At sign-in the X server may need a moment.
    for _ in 0..10 {
        if let Ok((conn, root)) = connect() {
            if let Err(e) = watch(&conn, root) {
                eprintln!("hardware watcher stopped: {e}");
            }
            return 0;
        }
        thread::sleep(Duration::from_secs(3));
    }
    eprintln!("hardware watcher: no X display with RandR");
    1
}

/// Run the watcher in the background of a resident daemon.
pub fn spawn() {
    let _ = thread::Builder::new().name("hardware-watch".into()).spawn(run);
}

/// `--hw-status`: read-only.
pub fn print_status() -> i32 {
    let saved = read_saved();
    let live = connect().and_then(|(c, root)| read_outputs(&c, root)).unwrap_or_default();
    let cur = saved.as_ref().and_then(|s| live.get(&s.output)).map(|o| &o.1);
    let mode = cur.and_then(|c| c.mode);
    let audio = read_audio();
    let st = json!({
        "saved": saved.as_ref().map(|s| json!({"output": s.output, "mode": s.mode.json()})),
        "connected": cur.is_some_and(|c| c.connected),
        "live_mode": mode.map(|m| m.json()),
        "saved_mode_offered": saved.as_ref().zip(cur)
            .is_some_and(|(s, c)| c.offered.iter().any(|m| m.same(&s.mode))),
        "matches": saved.as_ref().zip(mode).is_some_and(|(s, m)| m.same(&s.mode)),
        "default_sink": audio.as_ref().map(|a| &a.0),
        "sinks": audio.as_ref().map(|a| &a.1),
        "changes_refused": eject::refusal(),
    });
    println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
    0
}

#[cfg(test)]
#[path = "../tests/unit/src/hwwatch__tests.rs"]
mod tests;
