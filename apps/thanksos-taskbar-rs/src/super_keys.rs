//! Global root-window Super shortcuts owned by `thanksos-taskbar-rs`:
//! - `Super+1..9`: open, switch to, cycle, or minimize the app on the Nth taskbar button
//!   (config `tasks.super_number_keys`, default on).
//! - `Super+Shift+1..9`: always open a new instance of the app on the Nth taskbar button
//!   (same `tasks.super_number_keys` toggle).
//! - `Super+Space` / `Super+Shift+Space`: open and cycle the Keyboard Language Switcher Overlay
//!   (always active, even if `tasks.super_number_keys` is disabled).
//!
//! Every passive grab is registered across every Caps / Num / Scroll Lock combination so the
//! shortcuts work reliably with NumLock or CapsLock active.

use thanksos_common_rs::shm_surface::{PhysicalKeys, XK_SPACE, XK_SUPER_L, XK_SUPER_R};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask, Window};
use x11rb::rust_connection::RustConnection;

pub const MOD_SHIFT: u16 = 0x0001;
const MOD_LOCK: u16 = 0x0002;
const MOD_CTRL: u16 = 0x0004;
const MOD_ALT: u16 = 0x0008;
const XK_NUM_LOCK: u32 = 0xff7f;
const XK_SCROLL_LOCK: u32 = 0xff14;
/// Keysyms `1`..`9`.
const XK_DIGITS: [u32; 9] = [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39];

/// Result of matching a `Super+1..9` or `Super+Shift+1..9` key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuperDigitAction {
    /// 0-based taskbar button index (`0..=8`).
    pub slot: usize,
    /// `true` for `Super+Shift+1..9` (always launch a fresh instance).
    pub new_instance: bool,
}

/// Direction for `Super+Space` (forward) and `Super+Shift+Space` (backward).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuperSpaceDir {
    Forward,
    Backward,
}

impl SuperSpaceDir {
    pub fn delta(self) -> isize {
        match self {
            Self::Forward => 1,
            Self::Backward => -1,
        }
    }
}

/// Every combination of the ignorable lock bits, starting with "none".
fn lock_combos(ignorable: &[u16]) -> Vec<u16> {
    let mut combos = vec![0u16];
    for &bit in ignorable {
        for i in 0..combos.len() {
            combos.push(combos[i] | bit);
        }
    }
    combos
}

/// Match `Super+1..9` (regular) or `Super+Shift+1..9` (`new_instance: true`).
/// Ctrl / Alt held as well means another shortcut, so it is left alone.
fn digit_action_for(
    state: u16,
    keycode: u8,
    super_mask: u16,
    digit_codes: &[u8; 9],
    ignorable: u16,
) -> Option<SuperDigitAction> {
    if super_mask == 0 || keycode == 0 {
        return None;
    }
    let mods = state & 0x00ff & !ignorable;
    let new_instance = if mods == super_mask {
        false
    } else if mods == (super_mask | MOD_SHIFT) {
        true
    } else {
        return None;
    };
    let slot = digit_codes.iter().position(|&c| c == keycode)?;
    Some(SuperDigitAction { slot, new_instance })
}

/// Match `Super+Space` (`Forward`) or `Super+Shift+Space` (`Backward`).
/// Ctrl / Alt held as well or bare `Space` returns `None`.
pub fn super_space_dir_for(
    state: u16,
    keycode: u8,
    super_mask: u16,
    space_code: u8,
    ignorable: u16,
) -> Option<SuperSpaceDir> {
    if super_mask == 0 || space_code == 0 || keycode != space_code {
        return None;
    }
    let mods = state & 0x00ff & !ignorable;
    if mods == super_mask {
        Some(SuperSpaceDir::Forward)
    } else if mods == (super_mask | MOD_SHIFT) {
        Some(SuperSpaceDir::Backward)
    } else {
        None
    }
}

/// Window to raise when a button with several windows is picked from the keyboard: the one
/// after the active window (cycling), or the first when none of them is active.
pub fn next_in_group(windows: &[Window], live_active: Option<Window>) -> usize {
    match live_active.and_then(|a| windows.iter().position(|&w| w == a)) {
        Some(i) if !windows.is_empty() => (i + 1) % windows.len(),
        _ => 0,
    }
}

struct ModifierInfo {
    super_mask: u16,
    ignorable_bits: Vec<u16>,
    ignorable_mask: u16,
    super_codes: Vec<u8>,
}

fn detect_modifiers(conn: &RustConnection, pkeys: &PhysicalKeys) -> ModifierInfo {
    let mod_map = read_modifier_map(conn);
    let mut super_mask = 0u16;
    let super_codes: Vec<u8> = [XK_SUPER_L, XK_SUPER_R]
        .into_iter()
        .filter_map(|s| pkeys.code_for_keysym(s))
        .collect();
    for (m, codes) in mod_map.iter().enumerate().skip(3) {
        let bit = 1u16 << m;
        if bit != MOD_ALT && super_codes.iter().any(|c| codes.contains(c)) {
            super_mask = bit;
            break;
        }
    }
    if super_mask == 0 {
        super_mask = 0x0040;
    }
    let mut ignorable_bits = vec![MOD_LOCK];
    for sym in [XK_NUM_LOCK, XK_SCROLL_LOCK] {
        let Some(kc) = pkeys.code_for_keysym(sym) else {
            continue;
        };
        for (m, codes) in mod_map.iter().enumerate() {
            let bit = 1u16 << m;
            if codes.contains(&kc)
                && !matches!(bit, MOD_SHIFT | MOD_LOCK | MOD_CTRL | MOD_ALT)
                && bit != super_mask
                && !ignorable_bits.contains(&bit)
            {
                ignorable_bits.push(bit);
            }
        }
    }
    let ignorable_mask = ignorable_bits.iter().fold(0, |a, b| a | b);
    ModifierInfo {
        super_mask,
        ignorable_bits,
        ignorable_mask,
        super_codes,
    }
}

#[derive(Default)]
pub struct SuperDigitKeys {
    grabbed: Vec<(u8, u16)>,
    super_mask: u16,
    ignorable: u16,
    digit_codes: [u8; 9],
}

impl SuperDigitKeys {
    /// Grab (`enabled`) or release `Super+1..9` and `Super+Shift+1..9`.
    /// Safe to call again after every config reload.
    pub fn sync(&mut self, conn: &RustConnection, root: Window, pkeys: &PhysicalKeys, enabled: bool) {
        self.release(conn, root);
        if !enabled {
            return;
        }
        let info = detect_modifiers(conn, pkeys);
        self.super_mask = info.super_mask;
        self.ignorable = info.ignorable_mask;
        let combos = lock_combos(&info.ignorable_bits);
        for (i, sym) in XK_DIGITS.iter().enumerate() {
            let kc = pkeys.code_for_keysym(*sym).unwrap_or(0);
            self.digit_codes[i] = kc;
            if kc == 0 {
                continue;
            }
            for &extra in &[0u16, MOD_SHIFT] {
                for &ign in &combos {
                    let mods = self.super_mask | extra | ign;
                    let ok = conn
                        .grab_key(
                            false,
                            root,
                            ModMask::from(mods),
                            kc,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                        )
                        .ok()
                        .and_then(|c| c.check().ok())
                        .is_some();
                    // Another program owning this combination just keeps it.
                    if ok {
                        self.grabbed.push((kc, mods));
                    }
                }
            }
        }
        let _ = conn.flush();
    }

    pub fn release(&mut self, conn: &RustConnection, root: Window) {
        for (kc, mods) in self.grabbed.drain(..) {
            let _ = conn.ungrab_key(kc, root, ModMask::from(mods));
        }
        let _ = conn.flush();
    }

    /// Match a root key press against `Super+1..9` or `Super+Shift+1..9`.
    pub fn action(&self, state: u16, keycode: u8) -> Option<SuperDigitAction> {
        if self.grabbed.is_empty() {
            return None;
        }
        digit_action_for(state, keycode, self.super_mask, &self.digit_codes, self.ignorable)
    }
}

/// Always-active root passive grabs for `Super+Space` and `Super+Shift+Space`.
#[derive(Default)]
pub struct SuperSpaceKeys {
    grabbed: Vec<(u8, u16)>,
    super_mask: u16,
    ignorable: u16,
    space_code: u8,
    super_codes: Vec<u8>,
}

impl SuperSpaceKeys {
    /// Grab `Super+Space` and `Super+Shift+Space` for every lock-modifier combination.
    pub fn sync(&mut self, conn: &RustConnection, root: Window, pkeys: &PhysicalKeys) {
        self.release(conn, root);
        let info = detect_modifiers(conn, pkeys);
        self.super_mask = info.super_mask;
        self.ignorable = info.ignorable_mask;
        self.super_codes = info.super_codes;
        let kc = pkeys.code_for_keysym(XK_SPACE).unwrap_or(0);
        self.space_code = kc;
        if kc == 0 {
            return;
        }
        let combos = lock_combos(&info.ignorable_bits);
        for &extra in &[0u16, MOD_SHIFT] {
            for &ign in &combos {
                let mods = self.super_mask | extra | ign;
                let ok = conn
                    .grab_key(
                        false,
                        root,
                        ModMask::from(mods),
                        kc,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )
                    .ok()
                    .and_then(|c| c.check().ok())
                    .is_some();
                if ok {
                    self.grabbed.push((kc, mods));
                }
            }
        }
        let _ = conn.flush();
    }

    pub fn release(&mut self, conn: &RustConnection, root: Window) {
        for (kc, mods) in self.grabbed.drain(..) {
            let _ = conn.ungrab_key(kc, root, ModMask::from(mods));
        }
        let _ = conn.flush();
    }

    /// Match a root key press against `Super+Space` or `Super+Shift+Space`.
    pub fn direction(&self, state: u16, keycode: u8) -> Option<SuperSpaceDir> {
        if self.grabbed.is_empty() {
            return None;
        }
        super_space_dir_for(state, keycode, self.super_mask, self.space_code, self.ignorable)
    }

    /// Detected X11 modifier bitmask for the Super key (typically Mod4 = `0x0040`).
    pub fn super_mask(&self) -> u16 {
        self.super_mask
    }

    /// Whether `keycode` corresponds to `Super_L` or `Super_R`.
    pub fn is_super_keycode(&self, keycode: u8) -> bool {
        keycode != 0 && self.super_codes.contains(&keycode)
    }
}

fn read_modifier_map(conn: &RustConnection) -> [Vec<u8>; 8] {
    let mut out: [Vec<u8>; 8] = Default::default();
    let Some(rep) = conn.get_modifier_mapping().ok().and_then(|c| c.reply().ok()) else {
        return out;
    };
    let per = rep.keycodes_per_modifier() as usize;
    if per == 0 {
        return out;
    }
    for (m, slot) in out.iter_mut().enumerate() {
        let start = m * per;
        let end = (start + per).min(rep.keycodes.len());
        for &kc in rep.keycodes.get(start..end).unwrap_or(&[]) {
            if kc != 0 && !slot.contains(&kc) {
                slot.push(kc);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/super_keys__tests.rs"]
mod tests;
