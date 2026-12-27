//! X11 US + Ukrainian Cyrillic keyboard layout decoder.
//!
//! Decodes X11 `KeyPress` events into printable Unicode characters across XKB groups
//! (Group 0 = US Latin, Group 1 = Ukrainian Cyrillic) while keeping shortcuts
//! layout-independent via group-0 physical keysyms.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, Mapping};
use x11rb::rust_connection::RustConnection;

pub const XK_BACKSPACE: u32 = 0xff08;
pub const XK_TAB: u32 = 0xff09;
pub const XK_ISO_LEFT_TAB: u32 = 0xfe20;
pub const XK_RETURN: u32 = 0xff0d;
pub const XK_KP_ENTER: u32 = 0xff8d;
pub const XK_ESCAPE: u32 = 0xff1b;
pub const XK_HOME: u32 = 0xff50;
pub const XK_LEFT: u32 = 0xff51;
pub const XK_UP: u32 = 0xff52;
pub const XK_RIGHT: u32 = 0xff53;
pub const XK_DOWN: u32 = 0xff54;
pub const XK_PAGE_UP: u32 = 0xff55;
pub const XK_PAGE_DOWN: u32 = 0xff56;
pub const XK_END: u32 = 0xff57;
pub const XK_DELETE: u32 = 0xffff;

/// Full multi-group X11 keyboard mapping table (`min_keycode..=max_keycode`).
#[derive(Debug, Clone)]
pub struct MultiGroupKeymap {
    min_kc: u8,
    per_kc: usize,
    keysyms: Vec<u32>,
    core: thanksos_common_rs::xkb::CoreKeymap,
    level3_mask: u16,
}

impl MultiGroupKeymap {
    pub fn from_connection(conn: &RustConnection) -> Self {
        let _ = thanksos_common_rs::xkb::enable_xkb_text_input(conn);
        let min_kc = conn.setup().min_keycode;
        let max_kc = conn.setup().max_keycode;
        let count = max_kc.saturating_sub(min_kc).saturating_add(1);
        if let Ok(cookie) = conn.get_keyboard_mapping(min_kc, count) {
            if let Ok(rep) = cookie.reply() {
                let per_kc = rep.keysyms_per_keycode as usize;
                let core = thanksos_common_rs::xkb::CoreKeymap::from_parts(
                    min_kc,
                    per_kc,
                    rep.keysyms.clone(),
                );
                let level3_mask = thanksos_common_rs::xkb::level3_mask(conn, &core);
                return Self {
                    min_kc,
                    per_kc,
                    keysyms: rep.keysyms,
                    core,
                    level3_mask,
                };
            }
        }
        Self::from_parts(min_kc, 0, Vec::new())
    }

    pub fn from_parts(min_kc: u8, per_kc: usize, keysyms: Vec<u32>) -> Self {
        let core = thanksos_common_rs::xkb::CoreKeymap::from_parts(min_kc, per_kc, keysyms.clone());
        Self {
            min_kc,
            per_kc,
            keysyms,
            core,
            level3_mask: thanksos_common_rs::xkb::DEFAULT_LEVEL3_MASK,
        }
    }

    /// Physical group-0 unshifted keysym (layout-independent shortcut matching).
    pub fn group0_keysym(&self, detail: u8) -> u32 {
        self.sym_at(detail, 0)
    }

    /// Layout-independent shortcut keysym: the group-0 keysym, unless group 0 is a non-Latin
    /// layout (e.g. Ukrainian listed first), in which case the first Latin keysym found in any
    /// other group is used, so Ctrl+A / Ctrl+C / Ctrl+V keep working on that physical key.
    pub fn shortcut_keysym(&self, detail: u8) -> u32 {
        let g0 = self.group0_keysym(detail);
        if g0 == 0 || g0 < 0x100 || (0xfe00..=0xffff).contains(&g0) {
            return g0;
        }
        let mut col = 2;
        while col < self.per_kc {
            let ks = self.sym_at(detail, col);
            if (0x20..=0x7e).contains(&ks) {
                return ks;
            }
            col += 2;
        }
        g0
    }

    /// Resolve the keysym for `detail` and `state` via `thanksos_common_rs::xkb::CoreKeymap`
    /// (honoring XKB group bits 13..14, Shift, CapsLock, AltGr, and keypad NumLock).
    pub fn keysym_for_event(&self, detail: u8, state: u16) -> u32 {
        self.core.lookup_with_level3(detail, state, self.level3_mask)
    }

    /// Decode a `KeyPress` into a printable Unicode character (supports US Latin,
    /// Ukrainian Cyrillic, AltGr, and NumLock keypad).
    pub fn decode_char(&self, detail: u8, state: u16) -> Option<char> {
        let ks = self.keysym_for_event(detail, state);
        keysym_to_char(ks)
    }

    fn sym_at(&self, detail: u8, col: usize) -> u32 {
        if self.per_kc == 0 || detail < self.min_kc || col >= self.per_kc {
            return 0;
        }
        let row = (detail - self.min_kc) as usize;
        self.keysyms.get(row * self.per_kc + col).copied().unwrap_or(0)
    }
}

/// `MappingNotify` kinds that change keycode -> keysym decoding (keyboard table or modifiers).
pub fn mapping_reload_needed(request: Mapping) -> bool {
    request == Mapping::KEYBOARD || request == Mapping::MODIFIER
}

/// Convert an X11 keysym to `char`: Latin-1, Unicode `0x0100xxxx`, printable numeric keypad,
/// and Ukrainian legacy Cyrillic `0x06xx` letters via `thanksos_common_rs::xkb`.
pub fn keysym_to_char(ks: u32) -> Option<char> {
    thanksos_common_rs::xkb::keysym_to_char(ks)
}

#[cfg(test)]
#[path = "../tests/unit/src/keymap__tests.rs"]
mod tests;
