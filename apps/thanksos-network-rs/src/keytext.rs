//! Layout-aware typing: which character a key press produces with the ACTIVE keyboard
//! layout (XKB group, AltGr level 3, Caps Lock), not just the first (Latin) group.
//!
//! Thin wrapper over the shared [`thanksos_common_rs::xkb`] decoder so every THANKSOS text field
//! uses one keysym table (Ukrainian letters only) and one set of AltGr / Caps rules.

use thanksos_common_rs::xkb::{self, CoreKeymap};
use x11rb::rust_connection::RustConnection;

/// The live keymap plus the server's AltGr modifier mask.
#[derive(Debug, Clone, Default)]
pub struct KeyText {
    keymap: CoreKeymap,
    level3_mask: u16,
}

impl KeyText {
    /// Read the core keyboard mapping (all groups) and the AltGr modifier from the server.
    pub fn load(conn: &RustConnection) -> Self {
        let keymap = CoreKeymap::from_connection(conn);
        let level3_mask = xkb::level3_mask(conn, &keymap);
        Self {
            keymap,
            level3_mask,
        }
    }

    #[cfg(test)]
    pub fn from_keymap(keymap: CoreKeymap, level3_mask: u16) -> Self {
        Self {
            keymap,
            level3_mask,
        }
    }

    /// Character typed by `keycode` with modifier/group `state`, if it is printable.
    pub fn typed_char(&self, keycode: u8, state: u16) -> Option<char> {
        let sym = self
            .keymap
            .lookup_with_level3(keycode, state, self.level3_mask);
        xkb::keysym_to_char(sym).filter(|c| !c.is_control())
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/keytext__tests.rs"]
mod tests;
