//! Archive text helpers: labels and job messages use the shared i18n catalog.

use thanksos_common_rs::i18n;

/// A menu label in the active language.
pub fn tr(en: &'static str) -> &'static str {
    i18n::tr(en)
}

/// [`tr`] for a label that is not a literal (menu keys in the menu arranger).
pub fn tr_dyn(en: &str) -> std::borrow::Cow<'_, str> {
    i18n::tr_dyn(en)
}

/// `message` in the active language.
pub fn localize(message: &str) -> String {
    i18n::tr_dyn(message).into_owned()
}

/// `message` in `locale`.
pub fn localize_for(locale: &str, message: &str) -> String {
    i18n::tr_dyn_locale(locale, message).into_owned()
}
