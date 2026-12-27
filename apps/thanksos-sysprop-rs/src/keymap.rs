//! Layout-aware text input for every text box (computer description, variable name / value,
//! typed confirmations, list entries).
//!
//! The shared `PhysicalKeys` table only knows group 0 (the first layout), which is right for
//! shortcuts (Ctrl+C works in any layout) but wrong for typed text: with the Ukrainian layout
//! active every letter came out as its Latin twin, and legacy Cyrillic keysyms (`0x06xx`) were
//! dropped entirely. The decoding itself lives in [`thanksos_common_rs::xkb`] (all groups of the core
//! keyboard mapping, group bits of the key state, Shift / Caps / AltGr levels); this module keeps
//! one table per GUI thread in [`TEXT_KEYS`]. Every event loop passes its events through
//! [`observe`] so a reconfigured keyboard (setxkbmap, a plugged-in keyboard, a remapped spare
//! keycode) is re-read at once.

pub use thanksos_common_rs::xkb::CoreKeymap as TextKeymap;
use thanksos_common_rs::xkb::{self, enable_xkb_text_input, is_xkb_keymap_change};
#[cfg(test)]
use thanksos_common_rs::xkb::keysym_to_char;
use x11rb::rust_connection::RustConnection;

struct TextKeyState {
    map: TextKeymap,
    /// AltGr modifier mask read from the server's modifier map (usually Mod5).
    level3: u16,
    xkb_event: Option<u8>,
}

thread_local! {
    static TEXT_KEYS: std::cell::RefCell<Option<TextKeyState>> = const { std::cell::RefCell::new(None) };
}

fn load(conn: &RustConnection) -> (TextKeymap, u16) {
    let map = TextKeymap::from_connection(conn);
    let level3 = xkb::level3_mask(conn, &map);
    (map, level3)
}

/// Turn on XKB group reporting for `conn` and load the full keymap (call once per GUI thread).
pub fn init(conn: &RustConnection) {
    let xkb_event = enable_xkb_text_input(conn);
    let (map, level3) = load(conn);
    TEXT_KEYS.with(|s| *s.borrow_mut() = Some(TextKeyState { map, level3, xkb_event }));
}

/// Re-read the keymap when `ev` reports a keyboard mapping change.
pub fn observe(conn: &RustConnection, ev: &x11rb::protocol::Event) {
    use x11rb::protocol::xproto::Mapping;
    use x11rb::protocol::Event;
    TEXT_KEYS.with(|s| {
        let mut st = s.borrow_mut();
        let Some(st) = st.as_mut() else { return };
        let changed = match ev {
            Event::MappingNotify(m) => m.request != Mapping::POINTER,
            Event::Unknown(raw) => st.xkb_event.is_some_and(|code| is_xkb_keymap_change(raw, code)),
            _ => false,
        };
        if changed {
            (st.map, st.level3) = load(conn);
        }
    });
}

/// Printable character typed by `keycode` under `state` (Shift / Caps / AltGr / XKB group),
/// or `None` for function keys or before [`init`].
pub fn typed_char(keycode: u8, state: u16) -> Option<char> {
    TEXT_KEYS.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|st| xkb::keysym_to_char(st.map.lookup_with_level3(keycode, state, st.level3)))
    })
}

#[cfg(test)]
pub fn install_for_test(map: TextKeymap) {
    TEXT_KEYS.with(|s| {
        *s.borrow_mut() = Some(TextKeyState {
            map,
            level3: xkb::DEFAULT_LEVEL3_MASK,
            xkb_event: None,
        })
    });
}

#[cfg(test)]
#[path = "../tests/unit/src/keymap__tests.rs"]
mod tests;
