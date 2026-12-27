//! Layout-aware text input for the desktop's text fields (inline F2 rename, Properties name).
//!
//! The shared `PhysicalKeys` table only knows group 0 (the first layout), which is right for
//! shortcuts but wrong for typing: with a `us,ua` keymap every Ukrainian letter came out as the
//! Latin letter on the same physical key. [`TextKeymap`] wraps the shared
//! [`thanksos_common_rs::xkb::CoreKeymap`] (active XKB group from `KeyPress.state` bits 13-14, AltGr
//! levels, Caps Lock) and adds Num Lock keypad digits; [`keysym_to_char`] is the shared decoder
//! (Ukrainian alphabet) plus the keypad.

use thanksos_common_rs::xkb;
use x11rb::rust_connection::RustConnection;

/// Tell the X server this client understands XKB. Without it the server folds the active
/// layout group into a core modifier (Mod5 by the default compat map) instead of reporting it
/// in `state` bits 13-14, so the second layout could never be told apart from the first.
/// Harmless if XKB is missing (the group then simply stays 0).
pub(crate) fn announce_xkb(conn: &RustConnection) {
    use x11rb::protocol::xkb::{self, ConnectionExt as _};
    let Ok(cookie) = conn.xkb_use_extension(1, 0) else {
        return;
    };
    if !cookie.reply().is_ok_and(|r| r.supported) {
        return;
    }
    // XKB-aware clients no longer get core MappingNotify: ask for the XKB keymap-change events
    // instead so [`TextKeymap`] can be re-read when layouts are added or switched sets.
    let wanted = xkb::EventType::MAP_NOTIFY | xkb::EventType::NEW_KEYBOARD_NOTIFY;
    let _ = conn.xkb_select_events(
        u16::from(xkb::ID::USE_CORE_KBD),
        xkb::EventType::from(0u16),
        wanted,
        xkb::MapPart::KEY_SYMS,
        xkb::MapPart::KEY_SYMS,
        &xkb::SelectEventsAux::new(),
    );
}

/// True for the events after which the keyboard mapping must be re-read.
pub(crate) fn is_keymap_change(ev: &x11rb::protocol::Event) -> bool {
    use x11rb::protocol::Event;
    matches!(
        ev,
        Event::MappingNotify(_) | Event::XkbMapNotify(_) | Event::XkbNewKeyboardNotify(_)
    )
}

/// Character a keysym types: the shared THANKSOS decoder (Latin-1, Unicode keysyms, the
/// Ukrainian alphabet) plus the keypad digits / operators it leaves out.
pub(crate) fn keysym_to_char(sym: u32) -> Option<char> {
    xkb::keysym_to_char(sym).or(match sym {
        0xffb0..=0xffb9 => char::from_u32(u32::from(b'0') + (sym - 0xffb0)),
        0xffaa => Some('*'),
        0xffab => Some('+'),
        0xffac => Some(','),
        0xffad => Some('-'),
        0xffae => Some('.'),
        0xffaf => Some('/'),
        _ => None,
    })
}

/// Full keyboard mapping (all groups) for decoding typed text; a thin wrapper over
/// [`xkb::CoreKeymap`] (active group, AltGr levels, Caps Lock, Num Lock keypad digits).
#[derive(Debug, Clone, Default)]
pub(crate) struct TextKeymap {
    map: xkb::CoreKeymap,
    level3_mask: u16,
}

impl TextKeymap {
    pub(crate) fn from_connection(conn: &RustConnection) -> Self {
        let map = xkb::CoreKeymap::from_connection(conn);
        let level3_mask = xkb::level3_mask(conn, &map);
        Self { map, level3_mask }
    }

    #[cfg(test)]
    pub(crate) fn from_table(min_kc: u8, per: usize, syms: Vec<u32>) -> Self {
        Self {
            map: xkb::CoreKeymap::from_parts(min_kc, per, syms),
            level3_mask: xkb::DEFAULT_LEVEL3_MASK,
        }
    }

    /// Keysym the key produces in the active group / shift level of `state`.
    pub(crate) fn keysym(&self, detail: u8, state: u16) -> u32 {
        self.map.lookup_with_level3(detail, state, self.level3_mask)
    }

    /// Character typed by one key press, or `None` for non-text keys and for any press with
    /// Ctrl or Alt held (those are shortcuts and must never insert a letter).
    pub(crate) fn typed_char(&self, detail: u8, state: u16) -> Option<char> {
        if state & (xkb::STATE_CONTROL | xkb::STATE_MOD1) != 0 {
            return None;
        }
        keysym_to_char(self.keysym(detail, state))
    }
}

/// Num Lock's core modifier (`Mod2` in every stock XKB compat map).
#[cfg(test)]
const STATE_NUM_LOCK: u16 = 1 << 4;

#[cfg(test)]
#[path = "../tests/unit/src/keytext__tests.rs"]
mod tests;
