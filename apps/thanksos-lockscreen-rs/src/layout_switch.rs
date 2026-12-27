//! Keyboard layout switch on the release of Ctrl+Shift (or Alt+Shift) while the screen is locked.
//!
//! The session's switch key lives in `~/.config/thanksos/session/keyboard.json` (`"switch"`):
//! `ctrl_shift_release` / `alt_shift_release` switch here; a `grp:…` XKB option switches by itself and
//! an empty value means no switch key. A missing file or a missing `switch` means
//! `ctrl_shift_release`. The switch is only used with 2+ layouts and no live `grp:` option, so
//! nothing ever switches twice through XKB.
//!
//! The saver sees the keys through XInput 2 raw events (they arrive while xsecurelock holds the
//! keyboard grab). Modifier keys type nothing, so the password box never gets a character.
//! The layout is switched only when the two keys are let go with no other key or mouse button in
//! between: Ctrl+Shift+A, Ctrl+Shift+Esc or Ctrl+Shift+click never switch.
//!
//! The session daemon may run the same switch on the same raw events. [`PendingSwitch`] therefore
//! waits a moment after the release and leaves the layout alone if it has changed meanwhile.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use thanksos_common_rs::paths::{self, XdgKind};
use serde::Deserialize;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

pub const CTRL_SHIFT_RELEASE: &str = "ctrl_shift_release";
pub const ALT_SHIFT_RELEASE: &str = "alt_shift_release";

/// How long a fired switch waits for another switcher (the session daemon) to act first.
pub const GRACE: Duration = Duration::from_millis(120);

/// `~/.config/thanksos/session/keyboard.json`.
pub fn keyboard_file() -> PathBuf {
    paths::xdg_base(XdgKind::Config).join(paths::ROOT).join("session").join("keyboard.json")
}

/// The part of `keyboard.json` the lock screen needs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct KeyboardFile {
    #[serde(default)]
    pub layouts: Vec<String>,
    #[serde(default)]
    pub switch: Option<String>,
}

/// `None` when the file is missing or unreadable (then the defaults apply).
pub fn load(path: &Path) -> Option<KeyboardFile> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// The two keys of a release switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    CtrlShift,
    AltShift,
}

/// Which pair switches layouts on the lock screen, if any.
pub fn switch_pair(file: Option<&KeyboardFile>, live_layouts: usize, live_options: &[String]) -> Option<Pair> {
    let switch = file.and_then(|f| f.switch.as_deref()).unwrap_or(CTRL_SHIFT_RELEASE).trim();
    let pair = match switch {
        CTRL_SHIFT_RELEASE => Pair::CtrlShift,
        ALT_SHIFT_RELEASE => Pair::AltShift,
        _ => return None,
    };
    let file_layouts = file.map_or(0, |f| f.layouts.iter().filter(|l| !l.trim().is_empty()).count());
    let layouts = if file_layouts > 0 { file_layouts } else { live_layouts };
    let has_grp = live_options.iter().any(|o| o.trim().starts_with("grp:"));
    (layouts >= 2 && !has_grp).then_some(pair)
}

/// What a key is to the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    Ctrl,
    Shift,
    Alt,
    Other,
}

pub fn kind_of_keysym(sym: u32) -> KeyKind {
    match sym {
        0xffe3 | 0xffe4 => KeyKind::Ctrl,
        0xffe1 | 0xffe2 => KeyKind::Shift,
        0xffe9 | 0xffea => KeyKind::Alt,
        _ => KeyKind::Other,
    }
}

/// Modifier keycodes from a keyboard mapping (`per` keysyms per keycode, from keycode `min`).
pub fn modifier_codes(min: u8, per: usize, syms: &[u32]) -> HashMap<u32, KeyKind> {
    syms.chunks(per.max(1))
        .enumerate()
        .filter_map(|(i, row)| {
            let kind = kind_of_keysym(row.iter().copied().find(|&s| s != 0)?);
            (kind != KeyKind::Other).then(|| (u32::from(min) + i as u32, kind))
        })
        .collect()
}

/// Read the modifier keycodes of the X server's keyboard mapping.
pub fn read_modifier_codes(conn: &RustConnection) -> HashMap<u32, KeyKind> {
    let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let Some(count) = max.checked_sub(min).and_then(|d| d.checked_add(1)) else { return HashMap::new() };
    conn.get_keyboard_mapping(min, count)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|kb| modifier_codes(min, usize::from(kb.keysyms_per_keycode), &kb.keysyms))
        .unwrap_or_default()
}

/// The release state machine, free of any X connection.
#[derive(Debug, Clone)]
pub struct ReleaseSwitch {
    pair: Pair,
    held: Vec<(u32, KeyKind)>,
    armed: bool,
    dirty: bool,
}

impl ReleaseSwitch {
    pub fn new(pair: Pair) -> Self {
        Self { pair, held: Vec::new(), armed: false, dirty: false }
    }

    #[cfg(test)]
    pub fn armed(&self) -> bool {
        self.armed
    }

    fn is_trigger(&self, k: KeyKind) -> bool {
        match self.pair {
            Pair::CtrlShift => matches!(k, KeyKind::Ctrl | KeyKind::Shift),
            Pair::AltShift => matches!(k, KeyKind::Alt | KeyKind::Shift),
        }
    }

    fn holds(&self, k: KeyKind) -> bool {
        self.held.iter().any(|&(_, h)| h == k)
    }

    fn trigger_held(&self) -> bool {
        self.held.iter().any(|&(_, k)| self.is_trigger(k))
    }

    fn both_held(&self) -> bool {
        let first = match self.pair {
            Pair::CtrlShift => KeyKind::Ctrl,
            Pair::AltShift => KeyKind::Alt,
        };
        self.holds(first) && self.holds(KeyKind::Shift)
    }

    fn spoil(&mut self) {
        self.dirty = true;
        self.armed = false;
    }

    /// A key went down.
    pub fn press(&mut self, code: u32, kind: KeyKind) {
        if self.held.iter().any(|&(c, _)| c == code) {
            return; // auto-repeat
        }
        self.held.push((code, kind));
        if self.is_trigger(kind) {
            if self.held.iter().any(|&(_, k)| !self.is_trigger(k)) {
                self.spoil();
            } else if self.both_held() && !self.dirty {
                self.armed = true;
            }
        } else if self.trigger_held() {
            // Ctrl+Shift+A, Ctrl+Shift+Esc, Alt+Shift+Tab…: a shortcut, not a switch.
            self.spoil();
        }
    }

    /// Any mouse button while a trigger key is down spoils the switch.
    pub fn button(&mut self) {
        if self.trigger_held() {
            self.spoil();
        }
    }

    /// A key was let go. `true`: switch to the next layout now.
    pub fn release(&mut self, code: u32) -> bool {
        let Some(at) = self.held.iter().position(|&(c, _)| c == code) else { return false };
        let (_, kind) = self.held.remove(at);
        let mut fire = false;
        if self.is_trigger(kind) && self.armed && !self.dirty {
            fire = true;
            self.armed = false; // the second key's release must not switch again
        }
        if !self.trigger_held() {
            (self.armed, self.dirty) = (false, false);
        }
        fire
    }

    /// Forget every key (the role of this saver changed, the mapping changed…).
    pub fn reset(&mut self) {
        *self = Self::new(self.pair);
    }
}

/// The layout after `current` of `count`.
pub fn next_group(current: usize, count: usize) -> usize {
    if count == 0 {
        0
    } else {
        (current.min(count - 1) + 1) % count
    }
}

/// A switch that fired and waits [`GRACE`] for another switcher to act first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingSwitch {
    pub from_group: usize,
    pub due: Instant,
}

impl PendingSwitch {
    pub fn new(from_group: usize, now: Instant) -> Self {
        Self { from_group, due: now + GRACE }
    }

    pub fn is_due(&self, now: Instant) -> bool {
        now >= self.due
    }

    /// The group to lock, or `None` when the layout changed meanwhile (someone else switched).
    pub fn decide(&self, current_group: usize, count: usize) -> Option<usize> {
        (count >= 2 && current_group == self.from_group).then(|| next_group(self.from_group, count))
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/layout_switch__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/src/layout_switch__query_tests.rs"]
mod query_tests;
