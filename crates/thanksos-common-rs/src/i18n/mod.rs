//! Global ThanksOS multi-language internationalization (i18n) engine.
//!
//! Supports 111 global languages (Ukrainian `uk`, English `en`, and 109 other
//! languages; Russian `ru` is excluded by policy) with:
//! - Lock-free atomic fast path for [`t`]
//! - BCP-47 & POSIX tag normalization with base-tag fallback in [`t_for`]
//! - RTL detection via [`is_rtl`]
//! - Atomic persistence in `~/.config/thanksos/locale.json` (plus isolated
//!   [`load_locale_from`] / [`save_locale_to`] helpers)
//! - Safe system locale detection via [`detect_system_locale`]

pub mod catalog;
pub mod locales;
pub mod packs;
pub mod phrases;
pub mod phrases_ext;

pub use catalog::MsgKey;
pub use locales::{
    find_locale, is_blocked_locale_tag, locale_index, resolve_locale, try_resolve_locale,
    LocaleMeta, DEFAULT_LOCALE, LOCALES,
};
pub use packs::{
    clear_missing_pack_cache, has_external_pack, installed_external_packs, validate_pack_bytes,
};
pub use phrases::{has_full_translation, tr, tr_dyn, tr_dyn_locale, tr_locale};
pub use phrases_ext::EXT_PHRASE_COUNT;

use crate::config;
use crate::paths::{self, XdgKind};
use serde_json::{Map, Value};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const LOCALE_ENV: &str = "THANKSOS_LOCALE_FILE";
const UNINIT_LOCALE: usize = usize::MAX;

static ACTIVE_LOCALE_IDX: AtomicUsize = AtomicUsize::new(UNINIT_LOCALE);
static LOCALE_INIT_LOCK: Mutex<()> = Mutex::new(());

/// Path to the user's persisted locale config (`$THANKSOS_LOCALE_FILE` or `~/.config/thanksos/locale.json`).
pub fn locale_file() -> PathBuf {
    env::var_os(LOCALE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            paths::xdg_base(XdgKind::Config)
                .join(paths::ROOT)
                .join("locale.json")
        })
}

/// Read and validate a canonical locale code from an explicit JSON file path.
///
/// Returns `None` if the file is missing, unreadable, malformed JSON, or holds
/// an unsupported / excluded (`ru*`) locale tag.
pub fn load_locale_from(path: &Path) -> Option<String> {
    let map = config::read_checked(path).ok()?;
    for key in ["locale", "language", "code"] {
        if let Some(raw) = map.get(key).and_then(Value::as_str) {
            if let Some(meta) = locales::try_resolve_locale(raw) {
                return Some(meta.code.to_string());
            }
            return None;
        }
    }
    None
}

/// Validate `code` and atomically persist its canonical BCP-47 tag into `path`.
///
/// Rejects unsupported or excluded (`ru*`) locale codes without modifying `path`.
pub fn save_locale_to(path: &Path, code: &str) -> Result<(), String> {
    let meta = locales::try_resolve_locale(code)
        .ok_or_else(|| format!("unsupported locale: {code:?}"))?;
    let mut patch = Map::new();
    patch.insert("locale".into(), Value::String(meta.code.to_string()));
    config::merge_write(path, &patch, &[], true)?;
    Ok(())
}

/// Detect the preferred supported locale from explicit `THANKSOS_LANG`, `LC_ALL`, and `LANG` values.
///
/// Ignores POSIX `C`/`POSIX` and excluded `ru*` values, falling back to `"en"`.
pub fn detect_system_locale_from(
    thanksos_lang: Option<&str>,
    lc_all: Option<&str>,
    lang: Option<&str>,
) -> &'static str {
    for raw in [thanksos_lang, lc_all, lang].into_iter().flatten() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || locales::is_blocked_locale_tag(trimmed) {
            continue;
        }
        if let Some(meta) = locales::try_resolve_locale(trimmed) {
            return meta.code;
        }
    }
    DEFAULT_LOCALE
}

/// Detect the system locale safely from `THANKSOS_LANG`, `LC_ALL`, and `LANG`,
/// ignoring `ru*` and falling back to `"en"`.
pub fn detect_system_locale() -> String {
    let thanksos_lang = env::var("THANKSOS_LANG").ok();
    let lc_all = env::var("LC_ALL").ok();
    let lang = env::var("LANG").ok();
    detect_system_locale_from(thanksos_lang.as_deref(), lc_all.as_deref(), lang.as_deref()).to_string()
}

fn load_initial_locale_index() -> usize {
    if let Some(saved) = load_locale_from(&locale_file()) {
        return locales::resolve_locale_index(&saved);
    }
    let detected = detect_system_locale();
    locales::resolve_locale_index(&detected)
}

fn active_index() -> usize {
    let idx = ACTIVE_LOCALE_IDX.load(Ordering::Acquire);
    if idx < LOCALES.len() {
        return idx;
    }
    let _guard = LOCALE_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let idx = ACTIVE_LOCALE_IDX.load(Ordering::Acquire);
    if idx < LOCALES.len() {
        return idx;
    }
    let init_idx = load_initial_locale_index();
    ACTIVE_LOCALE_IDX.store(init_idx, Ordering::Release);
    init_idx
}

/// Translate `key` using the currently active cached locale (lock-free fast path).
pub fn t(key: MsgKey) -> &'static str {
    let meta = &LOCALES[active_index()];
    catalog::lookup_canonical(meta.code, key)
}

/// Translate `key` for an arbitrary BCP-47 or POSIX `lang` tag with base-tag
/// fallback and `"en"` fallback for unknown or excluded tags.
pub fn t_for(lang: &str, key: MsgKey) -> &'static str {
    let meta = locales::resolve_locale(lang);
    catalog::lookup_canonical(meta.code, key)
}

/// Format [`MsgKey::ItemsCount`] for `lang` with `{count}` substituted.
pub fn format_items_count(lang: &str, count: usize) -> String {
    t_for(lang, MsgKey::ItemsCount).replace("{count}", &count.to_string())
}

/// Return `true` when `lang` (after BCP-47 resolution) uses a right-to-left script.
pub fn is_rtl(lang: &str) -> bool {
    locales::resolve_locale(lang).rtl
}

/// Return `true` when the currently active cached locale uses a right-to-left script.
pub fn is_active_rtl() -> bool {
    LOCALES[active_index()].rtl
}

/// Return the canonical BCP-47 code of the active cached locale (lock-free fast path).
#[inline]
pub fn current_locale() -> &'static str {
    LOCALES[active_index()].code
}

/// Return the canonical BCP-47 code of the active cached locale.
pub fn active_locale() -> String {
    current_locale().to_string()
}

/// Return the [`LocaleMeta`] of the active cached locale.
pub fn active_locale_meta() -> &'static LocaleMeta {
    &LOCALES[active_index()]
}

/// Switch the in-memory cached active locale to `code` (validating against the
/// 111 supported locales and rejecting `ru*` or unknown codes).
pub fn set_active_locale(code: &str) -> Result<(), String> {
    let meta = locales::try_resolve_locale(code)
        .ok_or_else(|| format!("unsupported locale: {code:?}"))?;
    let idx = locales::locale_index(meta.code)
        .ok_or_else(|| format!("missing index for locale: {}", meta.code))?;
    let _guard = LOCALE_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ACTIVE_LOCALE_IDX.store(idx, Ordering::Release);
    Ok(())
}

/// Switch the active locale in memory AND persist it to [`locale_file`].
pub fn persist_active_locale(code: &str) -> Result<(), String> {
    let meta = locales::try_resolve_locale(code)
        .ok_or_else(|| format!("unsupported locale: {code:?}"))?;
    save_locale_to(&locale_file(), meta.code)?;
    set_active_locale(meta.code)
}

/// Reload the active cached locale from [`locale_file`] or [`detect_system_locale`].
pub fn reload_active_locale() -> String {
    let _guard = LOCALE_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let idx = load_initial_locale_index();
    ACTIVE_LOCALE_IDX.store(idx, Ordering::Release);
    LOCALES[idx].code.to_string()
}

#[cfg(test)]
#[path = "../../tests/unit/src/i18n/mod__tests.rs"]
mod tests;
