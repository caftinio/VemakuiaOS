//! Keyboard layouts of the session and the layout switch that works on key release.
//!
//! The layouts live in `~/.config/thanksos/session/keyboard.json`:
//!
//! ```json
//! {"layouts": ["us", "ua"], "variants": ["", ""], "switch": "ctrl_shift_release",
//!  "options": ["compose:menu"], "model": ""}
//! ```
//!
//! The X server forgets them when it ends, so they are set again with `setxkbmap` at sign-in, on
//! `--reload` / `--reload-keyboard`, when the file changes and when a keyboard is plugged in.
//!
//! `switch` is one of:
//! - `ctrl_shift_release` / `alt_shift_release`: [`LayoutSwitcher`] locks the next layout when the two
//!   keys are let go without any other key or mouse button in between, so Ctrl+Shift+Esc,
//!   Ctrl+Shift+T or Ctrl+Shift+click never change the layout. No `grp:` option is set then, so
//!   nothing switches twice.
//! - `grp:…`: an XKB option that switches by itself; the switcher stays out of it.
//! - empty: no switch key (the taskbar's layout button still works).
//!
//! A missing `switch` means `ctrl_shift_release`; a missing `options` keeps the options the X server
//! has now (only `grp:` ones are replaced).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use thanksos_common_rs::config as store;
use serde::{Deserialize, Serialize};
use x11rb::connection::Connection;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ModMask, Window};
use x11rb::rust_connection::RustConnection;

use crate::hotkeys::xml_properties;

type AnyError = Box<dyn std::error::Error>;

pub const CTRL_SHIFT_RELEASE: &str = "ctrl_shift_release";
pub const ALT_SHIFT_RELEASE: &str = "alt_shift_release";
/// XKB knows at most four groups.
pub const MAX_LAYOUTS: usize = 4;
const USE_CORE_KEYBOARD: xkb::DeviceSpec = 0x100;
/// Longest wait for `setxkbmap`.
pub const SETXKBMAP_WAIT: Duration = Duration::from_secs(5);
/// Longest run of `thanksos-keybinder --apply-remaps` (`setxkbmap -print` and `xkbcomp`).
pub const REMAPS_WAIT: Duration = Duration::from_secs(20);

fn default_switch() -> String {
    CTRL_SHIFT_RELEASE.into()
}

/// The contents of `keyboard.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardConfig {
    #[serde(default)]
    pub layouts: Vec<String>,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default = "default_switch")]
    pub switch: String,
    /// `None`: keep the X server's present options (except `grp:`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub model: String,
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self { layouts: Vec::new(), variants: Vec::new(), switch: default_switch(), options: None, model: String::new() }
    }
}

/// How layouts are switched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchMode {
    None,
    /// Two keys, switching when they are let go.
    Release(Pair),
    /// An XKB `grp:` option.
    Xkb(String),
}

/// The two keys of a release switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    CtrlShift,
    AltShift,
}

impl SwitchMode {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            CTRL_SHIFT_RELEASE => Self::Release(Pair::CtrlShift),
            ALT_SHIFT_RELEASE => Self::Release(Pair::AltShift),
            g if is_grp_option(g) => Self::Xkb(g.to_string()),
            _ => Self::None,
        }
    }
}

/// `grp:` and a name of lowercase letters, digits and `_`.
pub fn is_grp_option(s: &str) -> bool {
    s.strip_prefix("grp:").is_some_and(|n| {
        !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    })
}

/// A layout, variant, model or option name `setxkbmap` can take as one argument.
pub fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '(' | ')' | '+' | '.'))
}

impl KeyboardConfig {
    /// Drop what `setxkbmap` cannot take; variants get one entry per layout.
    pub fn sanitized(&self) -> Self {
        let mut layouts = Vec::new();
        let mut variants = Vec::new();
        for (i, l) in self.layouts.iter().enumerate() {
            let l = l.trim();
            if !is_token(l) || layouts.len() == MAX_LAYOUTS {
                continue;
            }
            let v = self.variants.get(i).map_or("", |v| v.trim());
            layouts.push(l.to_string());
            variants.push(if is_token(v) { v.to_string() } else { String::new() });
        }
        let options = self.options.as_ref().map(|list| {
            let mut out: Vec<String> = Vec::new();
            for o in list.iter().map(|o| o.trim()) {
                if is_token(o) && !o.starts_with("grp:") && !out.iter().any(|x| x == o) {
                    out.push(o.to_string());
                }
            }
            out
        });
        let model = if is_token(self.model.trim()) { self.model.trim().to_string() } else { String::new() };
        let switch = match SwitchMode::parse(&self.switch) {
            SwitchMode::None => String::new(),
            _ => self.switch.trim().to_string(),
        };
        Self { layouts, variants, switch, options, model }
    }

    pub fn mode(&self) -> SwitchMode {
        SwitchMode::parse(&self.switch)
    }
}

// ------------------------------------------------------------------------------ file

/// `Ok(None)` when there is no file yet.
pub fn load(path: &Path) -> Result<Option<KeyboardConfig>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<KeyboardConfig>(&text)
            .map(|c| Some(c.sanitized()))
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Write the file in one step: a reader sees the old or the new contents, never half of it.
pub fn save(path: &Path, cfg: &KeyboardConfig) -> io::Result<()> {
    let text = serde_json::to_string_pretty(cfg).map_err(io::Error::other)?;
    store::atomic_write_text(path, &format!("{text}\n"))
}

// ------------------------------------------------------------------------------ old desktop

/// What a `grp:` option of the old desktop becomes.
pub fn switch_from_group(grp: &str) -> String {
    match grp.trim() {
        "grp:ctrl_shift_toggle" => CTRL_SHIFT_RELEASE.into(),
        "grp:alt_shift_toggle" => ALT_SHIFT_RELEASE.into(),
        other => other.into(),
    }
}

/// Read the keyboard layout file of the previous desktop (`keyboard-layout.xml`). `Ok(None)` when it
/// leaves the keyboard to the system (`XkbDisable`) or names no layout.
pub fn parse_legacy_layouts(text: &str) -> Result<Option<KeyboardConfig>, String> {
    let props = xml_properties(text)?;
    let get = |path: &[&str]| props.iter().find(|p| p.path == path).map(|p| p.value.trim().to_string());
    if get(&["Default", "XkbDisable"]).is_some_and(|v| v.eq_ignore_ascii_case("true")) {
        return Ok(None);
    }
    let split = |s: Option<String>| -> Vec<String> {
        s.map(|s| s.split(',').map(|x| x.trim().to_string()).collect()).unwrap_or_default()
    };
    let layouts: Vec<String> = split(get(&["Default", "XkbLayout"])).into_iter().filter(|l| !l.is_empty()).collect();
    if layouts.is_empty() {
        return Ok(None);
    }
    let mut variants = split(get(&["Default", "XkbVariant"]));
    variants.resize(layouts.len(), String::new());

    let mut switch = None;
    let mut options = Vec::new();
    // Group first, then Compose, then whatever else the options folder holds.
    let mut opts: Vec<&crate::hotkeys::XmlProp> = props
        .iter()
        .filter(|p| p.path.len() == 3 && p.path[0] == "Default" && p.path[1] == "XkbOptions")
        .collect();
    opts.sort_by_key(|p| match p.path[2].as_str() {
        "Group" => 0,
        "Compose" => 1,
        _ => 2,
    });
    for p in opts {
        for o in p.value.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            if o.starts_with("grp:") {
                switch.get_or_insert_with(|| switch_from_group(o));
            } else if !options.iter().any(|x| x == o) {
                options.push(o.to_string());
            }
        }
    }
    let cfg = KeyboardConfig {
        layouts,
        variants,
        // Without a group option the old shell switched on Ctrl+Shift release by itself.
        switch: switch.unwrap_or_else(default_switch),
        options: (!options.is_empty()).then_some(options),
        model: get(&["Default", "XkbModel"]).unwrap_or_default(),
    };
    Ok(Some(cfg.sanitized()))
}

/// Create `target` from the old desktop's file once. `Ok(None)` when there was nothing to do.
pub fn migrate(xml: &Path, target: &Path) -> Result<Option<KeyboardConfig>, String> {
    if target.exists() || !xml.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(xml).map_err(|e| format!("{}: {e}", xml.display()))?;
    let Some(cfg) = parse_legacy_layouts(&text).map_err(|e| format!("{}: {e}", xml.display()))? else {
        return Ok(None);
    };
    save(target, &cfg).map_err(|e| format!("{}: {e}", target.display()))?;
    Ok(Some(cfg))
}

// ------------------------------------------------------------------------------ setxkbmap

/// What the X server says it uses (root property `_XKB_RULES_NAMES`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveNames {
    pub model: String,
    pub layouts: Vec<String>,
    pub options: Vec<String>,
}

impl LiveNames {
    /// From the property: rules, model, layout, variant and options, each ended by a zero byte.
    pub fn parse(bytes: &[u8]) -> Self {
        let parts: Vec<String> = bytes.split(|&b| b == 0).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
        let list = |i: usize| -> Vec<String> {
            parts
                .get(i)
                .map(|s| s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect())
                .unwrap_or_default()
        };
        Self { model: parts.get(1).cloned().unwrap_or_default(), layouts: list(2), options: list(4) }
    }

    pub fn read(conn: &RustConnection, root: Window) -> Self {
        let atom = conn.intern_atom(true, b"_XKB_RULES_NAMES").ok().and_then(|c| c.reply().ok()).map(|r| r.atom);
        let Some(atom) = atom.filter(|&a| a != 0) else { return Self::default() };
        conn.get_property(false, root, atom, AtomEnum::STRING, 0, 1024)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| Self::parse(&r.value))
            .unwrap_or_default()
    }

    pub fn has_grp(&self) -> bool {
        self.options.iter().any(|o| o.starts_with("grp:"))
    }
}

/// Arguments for `setxkbmap`, or `None` when the file names no layouts: then XKB stays as it is.
pub fn setxkbmap_args(cfg: &KeyboardConfig, live: &LiveNames) -> Option<Vec<String>> {
    let cfg = cfg.sanitized();
    if cfg.layouts.is_empty() {
        return None;
    }
    let mut args = Vec::new();
    if !cfg.model.is_empty() {
        args.extend(["-model".to_string(), cfg.model.clone()]);
    }
    args.extend([
        "-layout".to_string(),
        cfg.layouts.join(","),
        "-variant".to_string(),
        cfg.variants.join(","),
        // Clear first: options add up otherwise.
        "-option".to_string(),
        String::new(),
    ]);
    let mut opts: Vec<String> = match &cfg.options {
        Some(list) => list.clone(),
        None => live.options.iter().filter(|o| !o.starts_with("grp:") && is_token(o)).cloned().collect(),
    };
    if let SwitchMode::Xkb(grp) = cfg.mode() {
        opts.push(grp);
    }
    if !opts.is_empty() {
        args.extend(["-option".to_string(), opts.join(",")]);
    }
    Some(args)
}

/// Run a program, killing it after `wait`.
fn run_bounded(mut cmd: Command, wait: Duration) -> io::Result<ExitStatus> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).spawn()?;
    let end = Instant::now() + wait;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "took too long"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Start `setxkbmap` without waiting for it (the session loop reaps it). Returns its pid.
pub fn spawn_setxkbmap(args: &[String]) -> io::Result<i32> {
    Command::new("setxkbmap")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map(|c| c.id() as i32)
}

/// The key remaps of the keyboard settings app (`thanksos-keybinder`):
/// `$XDG_CONFIG_HOME/thanksos/keybinder/remaps.json`.
///
/// Kept in step with `store::remaps_file` of `thanksos-keybinder-rs` by hand: that crate depends on
/// this one, so the path cannot be shared the other way round.
pub fn keybinder_remaps_file() -> std::path::PathBuf {
    thanksos_common_rs::paths::xdg_base(thanksos_common_rs::paths::XdgKind::Config)
        .join(thanksos_common_rs::paths::ROOT)
        .join("keybinder/remaps.json")
}

/// The remaps file names at least one remap (`{"remaps": {"CAPS": "Menu", ...}}`). `setxkbmap`
/// drops them from the keymap, so they are loaded again after it.
pub fn has_keybinder_remaps(file: &Path) -> bool {
    let Ok(text) = fs::read_to_string(file) else { return false };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("remaps").and_then(|r| r.as_object()).map(|m| !m.is_empty()))
        .unwrap_or(false)
}

/// Set the layouts with `setxkbmap`. `Ok(false)` when the file leaves XKB alone.
pub fn apply(cfg: &KeyboardConfig, live: &LiveNames) -> Result<bool, String> {
    let Some(args) = setxkbmap_args(cfg, live) else { return Ok(false) };
    let mut cmd = Command::new("setxkbmap");
    cmd.args(&args);
    match run_bounded(cmd, SETXKBMAP_WAIT) {
        Ok(s) if s.success() => Ok(true),
        Ok(s) => Err(format!("setxkbmap {}: {s}", args.join(" "))),
        Err(e) => Err(format!("setxkbmap: {e}")),
    }
}

// ------------------------------------------------------------------------------ switcher

/// What a key is to the switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    Ctrl,
    Shift,
    Alt,
    Other,
}

const XK_SHIFT_L: u32 = 0xffe1;
const XK_SHIFT_R: u32 = 0xffe2;
const XK_CONTROL_L: u32 = 0xffe3;
const XK_CONTROL_R: u32 = 0xffe4;
const XK_ALT_L: u32 = 0xffe9;
const XK_ALT_R: u32 = 0xffea;

pub fn kind_of_keysym(sym: u32) -> KeyKind {
    match sym {
        XK_CONTROL_L | XK_CONTROL_R => KeyKind::Ctrl,
        XK_SHIFT_L | XK_SHIFT_R => KeyKind::Shift,
        XK_ALT_L | XK_ALT_R => KeyKind::Alt,
        _ => KeyKind::Other,
    }
}

/// Modifier keycodes from a keyboard mapping (`per` keysyms per keycode, starting at `min`). The first
/// keysym that is set decides.
pub fn modifier_codes(min: u8, per: usize, syms: &[u32]) -> HashMap<u32, KeyKind> {
    let per = per.max(1);
    syms.chunks(per)
        .enumerate()
        .filter_map(|(i, row)| {
            let first = row.iter().copied().find(|&s| s != 0)?;
            let kind = kind_of_keysym(first);
            (kind != KeyKind::Other).then(|| (u32::from(min) + i as u32, kind))
        })
        .collect()
}

/// Age (ms) after which a key that is no longer down counts as released.
pub const STALE_MS: u32 = 1000;

/// The release state machine, free of any X connection.
#[derive(Debug, Clone)]
pub struct ReleaseSwitch {
    pair: Pair,
    /// Keys down now, with what they are and the server time of their press.
    held: Vec<(u32, KeyKind, u32)>,
    armed: bool,
    dirty: bool,
}

impl ReleaseSwitch {
    pub fn new(pair: Pair) -> Self {
        Self { pair, held: Vec::new(), armed: false, dirty: false }
    }

    pub fn pair(&self) -> Pair {
        self.pair
    }

    pub fn armed(&self) -> bool {
        self.armed
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    fn is_trigger(&self, k: KeyKind) -> bool {
        match self.pair {
            Pair::CtrlShift => matches!(k, KeyKind::Ctrl | KeyKind::Shift),
            Pair::AltShift => matches!(k, KeyKind::Alt | KeyKind::Shift),
        }
    }

    fn holds(&self, k: KeyKind) -> bool {
        self.held.iter().any(|&(_, h, _)| h == k)
    }

    pub fn trigger_held(&self) -> bool {
        self.held.iter().any(|&(_, k, _)| self.is_trigger(k))
    }

    fn both_held(&self) -> bool {
        let first = match self.pair {
            Pair::CtrlShift => KeyKind::Ctrl,
            Pair::AltShift => KeyKind::Alt,
        };
        self.holds(first) && self.holds(KeyKind::Shift)
    }

    pub fn has_other_held(&self) -> bool {
        self.held.iter().any(|&(_, k, _)| !self.is_trigger(k))
    }

    /// Worth asking the server which keys are down: any held key has been down longer than [`STALE_MS`].
    pub fn has_stale(&self, now: u32) -> bool {
        self.held.iter().any(|&(_, _, t)| now.wrapping_sub(t) > STALE_MS)
    }

    pub fn is_held(&self, code: u32) -> bool {
        self.held.iter().any(|&(c, _, _)| c == code)
    }

    /// Forget keys that are no longer down although their release never arrived. Other keys go at once;
    /// Ctrl, Shift and Alt only after [`STALE_MS`], as their release may simply still be queued behind
    /// the press handled now. Keys confirmed still down refresh their timestamp to `now` so holding
    /// WASD > `STALE_MS` does not trigger a `QueryKeymap` round trip on every modifier tap.
    pub fn forget_stale(&mut self, now: u32, is_down: impl Fn(u32) -> bool) {
        let pair = self.pair;
        let trigger = |k| Self::new(pair).is_trigger(k);
        self.held.retain_mut(|(c, k, t)| {
            if is_down(*c) {
                *t = now;
                true
            } else {
                trigger(*k) && now.wrapping_sub(*t) <= STALE_MS
            }
        });
        if !self.trigger_held() {
            (self.armed, self.dirty) = (false, false);
        }
    }

    /// A key went down at server time `time`.
    pub fn press(&mut self, code: u32, kind: KeyKind, time: u32) {
        if self.is_held(code) {
            return; // auto-repeat
        }
        self.held.push((code, kind, time));
        if self.is_trigger(kind) {
            if self.both_held() && !self.dirty && !self.has_other_held() {
                self.armed = true;
            }
        } else if self.trigger_held() {
            // Ctrl+Shift+Esc, Ctrl+Shift+T, Alt+Shift+Tab…: a shortcut, not a switch.
            self.dirty = true;
            self.armed = false;
        }
    }

    /// Any mouse button while a trigger key is down spoils the switch (Ctrl+Shift+click).
    pub fn button(&mut self) {
        if self.trigger_held() {
            self.dirty = true;
            self.armed = false;
        }
    }

    /// A key was let go. `true`: switch to the next layout now.
    pub fn release(&mut self, code: u32) -> bool {
        let Some(at) = self.held.iter().position(|&(c, _, _)| c == code) else { return false };
        let (_, kind, _) = self.held.remove(at);
        let mut fire = false;
        if self.is_trigger(kind) && self.armed && !self.dirty {
            fire = true;
            // The second key's release must not switch again.
            self.armed = false;
        }
        if !self.trigger_held() {
            (self.armed, self.dirty) = (false, false);
        }
        fire
    }
}

/// The layout after `current` of `count`.
pub fn next_group(current: u8, count: u8) -> u8 {
    if count == 0 {
        0
    } else {
        (current.min(count - 1) + 1) % count
    }
}

/// Snapshot of the active XKB layout group and Num Lock latch state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XkbLiveState {
    pub group: u8,
    pub numlock: bool,
}

/// Clamp `group` into `0..num_groups` (or `None` when the keymap reports zero groups).
pub fn clamp_group(group: u8, num_groups: u8) -> Option<u8> {
    (num_groups > 0).then(|| group.min(num_groups - 1))
}

/// `(affect_mod_locks, mod_locks)` arguments for `xkb_latch_lock_state`.
pub fn numlock_lock_args(mask: ModMask, want: Option<bool>) -> (ModMask, ModMask) {
    match want {
        Some(true) => (mask, mask),
        Some(false) => (mask, ModMask::default()),
        None => (ModMask::default(), ModMask::default()),
    }
}

/// Switches layouts on the release of Ctrl+Shift or Alt+Shift, fed with raw XInput 2 events.
#[derive(Default)]
pub struct LayoutSwitcher {
    machine: Option<ReleaseSwitch>,
    codes: HashMap<u32, KeyKind>,
    /// A connection of its own for XKB: announcing XKB changes how the main connection's key events
    /// look, and the hotkeys need them as they are.
    xkb: Option<RustConnection>,
    pub switches: u64,
}

impl LayoutSwitcher {
    pub fn active(&self) -> bool {
        self.machine.is_some()
    }

    /// True while a trigger key of the active release switcher is currently held.
    pub fn trigger_held(&self) -> bool {
        self.machine.as_ref().is_some_and(ReleaseSwitch::trigger_held)
    }

    /// Turn the switcher on for `pair`, or off.
    pub fn set_mode(&mut self, pair: Option<Pair>) {
        if self.machine.as_ref().map(ReleaseSwitch::pair) != pair {
            self.machine = pair.map(ReleaseSwitch::new);
        }
    }

    /// Read the modifier keycodes again (at start and after a MappingNotify).
    pub fn refresh_codes(&mut self, conn: &RustConnection) -> Result<(), AnyError> {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let count = max.checked_sub(min).and_then(|d| d.checked_add(1)).ok_or("bad keycode range")?;
        let kb = conn.get_keyboard_mapping(min, count)?.reply()?;
        self.codes = modifier_codes(min, usize::from(kb.keysyms_per_keycode), &kb.keysyms);
        Ok(())
    }

    fn kind(&self, code: u32) -> KeyKind {
        self.codes.get(&code).copied().unwrap_or(KeyKind::Other)
    }

    pub fn on_press(&mut self, conn: &RustConnection, code: u32, time: u32) {
        let kind = self.kind(code);
        let Some(m) = &mut self.machine else { return };
        if kind != KeyKind::Other && (m.has_stale(time) || m.has_other_held()) {
            // A round trip only when another key or a long-held one is on the list: was its release missed?
            if let Some(keys) = conn.query_keymap().ok().and_then(|c| c.reply().ok()) {
                m.forget_stale(time, |c| key_down(&keys.keys, c));
            }
        }
        m.press(code, kind, time);
    }

    pub fn on_button(&mut self) {
        if let Some(m) = &mut self.machine {
            m.button();
        }
    }

    /// `Ok(true)` when the layout was switched.
    pub fn on_release(&mut self, code: u32) -> Result<bool, AnyError> {
        let Some(m) = &mut self.machine else { return Ok(false) };
        if !m.release(code) {
            return Ok(false);
        }
        let first = self.lock_next();
        let done = match first {
            Ok(v) => v,
            Err(_) => {
                // The private connection may be stale: try once more with a fresh one.
                self.xkb = None;
                self.lock_next()?
            }
        };
        if done {
            self.switches += 1;
        }
        Ok(done)
    }

    fn ensure_xkb(&mut self) -> Result<&RustConnection, AnyError> {
        if self.xkb.is_none() {
            let (conn, _) = x11rb::connect(None)?;
            if !conn.xkb_use_extension(1, 0)?.reply()?.supported {
                return Err("the X server has no XKB".into());
            }
            self.xkb = Some(conn);
        }
        Ok(self.xkb.as_ref().expect("just initialized"))
    }

    /// Read current active layout group and Num Lock state over our dedicated XKB connection.
    pub fn read_xkb_state(&mut self) -> Option<XkbLiveState> {
        for attempt in 0..2 {
            let res: Result<XkbLiveState, AnyError> = (|| {
                let conn = self.ensure_xkb()?;
                let num_mask = crate::hotkeys::numlock_mod_mask(conn);
                let state = conn.xkb_get_state(USE_CORE_KEYBOARD)?.reply()?;
                Ok(XkbLiveState {
                    group: u8::from(state.locked_group) & 0x03,
                    numlock: (u16::from(state.locked_mods) & u16::from(num_mask)) != 0,
                })
            })();
            match res {
                Ok(st) => return Some(st),
                Err(_) if attempt == 0 => self.xkb = None,
                Err(_) => return None,
            }
        }
        None
    }

    /// Apply active layout group and/or Num Lock state via XKB `latch_lock_state`.
    pub fn apply_xkb_state(&mut self, group: Option<u8>, numlock: Option<bool>) -> Result<(), AnyError> {
        if group.is_none() && numlock.is_none() {
            return Ok(());
        }
        for attempt in 0..2 {
            let res: Result<(), AnyError> = (|| {
                let conn = self.ensure_xkb()?;
                let groups = conn.xkb_get_controls(USE_CORE_KEYBOARD)?.reply()?.num_groups;
                let num_mask = crate::hotkeys::numlock_mod_mask(conn);
                let (affect_mods, lock_mods) = numlock_lock_args(num_mask, numlock);
                let (lock_group, target_group) = match group.and_then(|g| clamp_group(g, groups)) {
                    Some(g) => (true, xkb::Group::from(g)),
                    None => (false, xkb::Group::from(0u8)),
                };
                if affect_mods == ModMask::default() && !lock_group {
                    return Ok(());
                }
                let none = ModMask::default();
                conn.xkb_latch_lock_state(
                    USE_CORE_KEYBOARD,
                    affect_mods,
                    lock_mods,
                    lock_group,
                    target_group,
                    none,
                    false,
                    0,
                )?
                .check()?;
                Ok(())
            })();
            match res {
                Ok(()) => return Ok(()),
                Err(_) if attempt == 0 => self.xkb = None,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn lock_next(&mut self) -> Result<bool, AnyError> {
        let conn = self.ensure_xkb()?;
        let groups = conn.xkb_get_controls(USE_CORE_KEYBOARD)?.reply()?.num_groups;
        if groups < 2 {
            return Ok(false);
        }
        let state = conn.xkb_get_state(USE_CORE_KEYBOARD)?.reply()?;
        let next = next_group(u8::from(state.locked_group), groups);
        let none = ModMask::default();
        conn.xkb_latch_lock_state(USE_CORE_KEYBOARD, none, none, true, xkb::Group::from(next), none, false, 0)?
            .check()?;
        Ok(true)
    }
}

fn key_down(bitmap: &[u8], code: u32) -> bool {
    let i = (code / 8) as usize;
    bitmap.get(i).is_some_and(|b| b & (1 << (code % 8)) != 0)
}

/// Whether the switcher should run: a release mode, at least two layouts (from the file or the X
/// server) and no `grp:` option in force that would switch as well.
pub fn switcher_pair(cfg: &KeyboardConfig, live: &LiveNames) -> Option<Pair> {
    let SwitchMode::Release(pair) = cfg.mode() else { return None };
    let layouts = if cfg.layouts.is_empty() { live.layouts.len() } else { cfg.layouts.len() };
    (layouts >= 2 && !live.has_grp()).then_some(pair)
}

#[cfg(test)]
#[path = "../tests/unit/src/keyboard__tests.rs"]
mod tests;
