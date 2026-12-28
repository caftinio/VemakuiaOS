//! Lock screen texts.

use thanksos_common_rs::i18n;

/// Translate `en` for `locale`.
pub fn tr_locale(locale: &str, en: &'static str) -> &'static str {
    i18n::tr_locale(locale, en)
}

/// Translate `en` for the active locale.
#[inline]
pub fn tr(en: &'static str) -> &'static str {
    tr_locale(i18n::current_locale(), en)
}

/// The lock screen has its own words for a failed power action only in English.
pub fn has_power_texts(locale: &str) -> bool {
    i18n::resolve_locale(locale).code == "en"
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
pub fn other_user_label(_locale: &str) -> &'static str {
    "Other user"
}
