//! Lock screen texts the shared catalog does not have, in Ukrainian.
//!
//! For `uk` the table below comes first; every other locale goes through the shared catalog
//! (English when it has no entry).

use thanksos_common_rs::i18n;

/// `(English, Українська)`.
pub const UK: &[(&str, &str)] = &[
    ("Couldn't sleep.", "Не вдалося перевести ПК у сон."),
    ("Couldn't shut down.", "Не вдалося вимкнути ПК."),
    ("Couldn't restart.", "Не вдалося перезапустити ПК."),
    ("The system did not answer.", "Система не відповіла."),
    ("The PC is still running.", "ПК досі працює."),
];

/// Translate `en` for `locale`.
pub fn tr_locale(locale: &str, en: &'static str) -> &'static str {
    if i18n::resolve_locale(locale).code == "uk" {
        if let Some((_, uk)) = UK.iter().find(|(e, _)| *e == en) {
            return uk;
        }
    }
    i18n::tr_locale(locale, en)
}

/// Translate `en` for the active locale.
pub fn tr(en: &'static str) -> &'static str {
    tr_locale(i18n::current_locale(), en)
}

/// The lock screen has its own words for a failed power action only in these languages; the
/// rest get "<action>: Failed" from the shared catalog.
pub fn has_power_texts(locale: &str) -> bool {
    matches!(i18n::resolve_locale(locale).code, "en" | "uk")
}

/// The power action's failure heading (`what` is the English menu label).
pub fn power_failed_head(what: &str) -> &'static str {
    match what {
        "Sleep" => "Couldn't sleep.",
        "Restart" => "Couldn't restart.",
        _ => "Couldn't shut down.",
    }
}

/// Label of the tile that opens the sign-in screen for another account.
pub fn other_user_label(locale: &str) -> &'static str {
    if i18n::resolve_locale(locale).code == "en" {
        "Other user"
    } else {
        i18n::tr_locale(locale, "Switch user")
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/strings__tests.rs"]
mod tests;
