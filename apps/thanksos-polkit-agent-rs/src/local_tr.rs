//! The few texts of this agent that the shared phrase table does not carry yet.

use thanksos_common_rs::i18n;

pub const APP_ROWS_NOTE: &str = "sent by the requesting app";
pub const KEYBOARD_BUSY: &str =
    "Another program holds the keyboard. Typing stays off until this window gets it.";
pub const HARDENING_FAILED: &str =
    "Password prompts are off: the password could not be protected in memory.";
pub const DISPLAY_LOST: &str = "The connection to the display was lost";

/// Translate one of the texts above for the active locale.
pub fn tr(en: &'static str) -> &'static str {
    i18n::tr(en)
}
