//! Layout-aware text input for the account name, password, description and group fields.
//!
//! The shared `PhysicalKeys` table only knows group 0 (the first layout), which is right for
//! shortcuts (Ctrl+C works in any layout) but wrong for typed text. The multi-group table, the
//! XKB opt-in and the Ukrainian keysym decoder live in [`thanksos_common_rs::xkb`]; this module
//! only keeps the app's historical names so the call sites stay unchanged.

pub use thanksos_common_rs::xkb::{enable_xkb_text_input, keysym_to_char};

/// Full multi-group core keymap (the shared [`thanksos_common_rs::xkb::CoreKeymap`]).
pub type TextKeymap = thanksos_common_rs::xkb::CoreKeymap;

#[cfg(test)]
#[path = "../tests/unit/src/keymap__tests.rs"]
mod tests;
