//! The few texts of this agent that the shared phrase table does not carry yet.
//!
//! Ukrainian here, English for every other locale. Everything else goes through
//! `thanksos_common_rs::i18n::tr`.

use thanksos_common_rs::i18n;

pub const APP_ROWS_NOTE: &str = "sent by the requesting app";
pub const KEYBOARD_BUSY: &str =
    "Another program holds the keyboard. Typing stays off until this window gets it.";
pub const HARDENING_FAILED: &str =
    "Password prompts are off: the password could not be protected in memory.";
pub const DISPLAY_LOST: &str = "The connection to the display was lost";

fn uk(en: &str) -> Option<&'static str> {
    Some(match en {
        APP_ROWS_NOTE => "надіслала програма, що просить дозвіл",
        KEYBOARD_BUSY => {
            "Клавіатуру захопила інша програма. Введення вимкнено, доки це вікно її не отримає."
        }
        HARDENING_FAILED => "Запити пароля вимкнено: пароль не вдалося захистити в пам'яті.",
        DISPLAY_LOST => "Зв'язок із дисплеєм втрачено",
        _ => return None,
    })
}

/// Translate one of the texts above for the active locale.
pub fn tr(en: &'static str) -> &'static str {
    if i18n::current_locale() == "uk" {
        uk(en).unwrap_or(en)
    } else {
        en
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/local_tr__tests.rs"]
mod tests;
