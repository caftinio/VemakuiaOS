//! Two supported ThanksOS UI locales (English and Arabic) and BCP-47 tag resolution.
//!
//! Policy: English (`en`, default) and Arabic (`ar`, right-to-left). Every other
//! tag resolves to English. Russian (`ru` / `ru_*` / `ru-*`) is explicitly
//! rejected and ignored.

/// Canonical fallback locale code.
pub const DEFAULT_LOCALE: &str = "en";

/// Metadata describing a supported ThanksOS UI locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocaleMeta {
    /// Canonical BCP-47 language tag (`"en"` or `"ar"`).
    pub code: &'static str,
    /// Autonym in the language's own script.
    pub native_name: &'static str,
    /// English display name.
    pub english_name: &'static str,
    /// `true` for right-to-left scripts (Arabic).
    pub rtl: bool,
    /// Recommended Noto font family for rendering this script.
    pub font_family_hint: &'static str,
    /// Standard POSIX UTF-8 locale identifier.
    pub posix_locale: &'static str,
}

/// Complete registry of supported UI locales: English (default) and Arabic.
pub const LOCALES: &[LocaleMeta] = &[
    LocaleMeta {
        code: "en",
        native_name: "English",
        english_name: "English",
        rtl: false,
        font_family_hint: "Noto Sans",
        posix_locale: "en_US.UTF-8",
    },
    LocaleMeta {
        code: "ar",
        native_name: "العربية",
        english_name: "Arabic",
        rtl: true,
        font_family_hint: "Noto Sans Arabic",
        posix_locale: "ar_SA.UTF-8",
    },
];

/// Return the index into [`LOCALES`] for a canonical locale `code`.
pub fn locale_index(code: &str) -> Option<usize> {
    LOCALES.iter().position(|m| m.code.eq_ignore_ascii_case(code))
}

/// Look up exact canonical metadata by BCP-47 `code` (case-insensitive).
pub fn find_locale(code: &str) -> Option<&'static LocaleMeta> {
    locale_index(code).map(|i| &LOCALES[i])
}

/// Normalize a BCP-47 or POSIX locale tag into lowercase hyphenated form without charset.
fn normalize_tag(raw: &str) -> Option<(String, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase().replace('_', "-");
    let has_latin_mod = lower.ends_with("@latin") || lower.contains("@latin.");
    let no_mod = lower.split('@').next().unwrap_or("");
    let base = no_mod.split('.').next().unwrap_or("").trim_matches('-');
    if base.is_empty() || base == "c" || base == "posix" {
        return None;
    }
    Some((base.to_string(), has_latin_mod))
}

/// Return `true` when `tag` refers to the excluded `ru` locale family.
pub fn is_blocked_locale_tag(tag: &str) -> bool {
    let Some((norm, _)) = normalize_tag(tag) else {
        return false;
    };
    let primary = norm.split('-').next().unwrap_or("");
    matches!(primary, "ru" | "rus")
}

/// Resolve any BCP-47 or POSIX locale string to a supported [`LocaleMeta`].
/// Returns `None` for unknown tags, `C`/`POSIX`, or excluded `ru*` tags.
pub fn try_resolve_locale(tag: &str) -> Option<&'static LocaleMeta> {
    let (norm, _) = normalize_tag(tag)?;
    let primary = norm.split('-').next().unwrap_or("");
    if matches!(primary, "ru" | "rus") {
        return None;
    }
    // Exact canonical match first, then primary base tag (`ar-SA` -> `ar`, `en-GB` -> `en`).
    find_locale(&norm).or_else(|| find_locale(primary))
}

/// Resolve any tag to a supported [`LocaleMeta`], falling back to `"en"` when
/// unknown, empty, `C`/`POSIX`, or excluded.
pub fn resolve_locale(tag: &str) -> &'static LocaleMeta {
    try_resolve_locale(tag).unwrap_or(&LOCALES[0])
}

/// Resolve any tag to its index inside [`LOCALES`], falling back to `0` (`"en"`).
pub fn resolve_locale_index(tag: &str) -> usize {
    let code = resolve_locale(tag).code;
    locale_index(code).unwrap_or(0)
}
