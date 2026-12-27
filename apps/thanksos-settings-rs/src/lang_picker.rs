//! 111-language global picker logic, live preview snippets, and guarded persistence
//! wired directly to `thanksos_common_rs::i18n`.
//!
//! Strictly enforces ThanksOS's 111-language policy (zero Russian) and guards
//! `persist_active_locale()` with the automation/test sandbox check so tests
//! never write to real `$HOME`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use thanksos_common_rs::i18n::{self, LocaleMeta, MsgKey, LOCALES};
use thanksos_common_rs::paths;

use crate::pkg_install::{install_packages, PkgError, PkgOps, Stage};
use crate::{backends, sys_backends};

/// Systemd `environment.d` drop-in configuring Fcitx5 IME variables for GTK, Qt, and X11.
pub const IME_DROPIN_FILENAME: &str = "65-thanksos-ime.conf";

/// Exact `environment.d` body written when a selected language requires Fcitx5 IME.
pub const IME_ENV_BODY: &str = "GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nXMODIFIERS=@im=fcitx\n";

/// Optional on-demand input method and font pack for CJK and complex-script languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageExtraPack {
    pub title: &'static str,
    pub description: &'static str,
    pub apt_packages: &'static [&'static str],
    pub needs_fcitx5: bool,
}

const ZH_HANS_PACKAGES: &[&str] = &[
    "fcitx5",
    "fcitx5-chinese-addons",
    "fcitx5-frontend-gtk3",
    "fcitx5-frontend-gtk4",
    "fcitx5-frontend-qt6",
    "fonts-noto-cjk",
];
const ZH_HANT_PACKAGES: &[&str] = &[
    "fcitx5",
    "fcitx5-chinese-addons",
    "fcitx5-frontend-gtk3",
    "fcitx5-frontend-gtk4",
    "fcitx5-frontend-qt6",
    "fonts-noto-cjk",
];
const JA_PACKAGES: &[&str] = &[
    "fcitx5",
    "fcitx5-mozc",
    "fcitx5-frontend-gtk3",
    "fcitx5-frontend-gtk4",
    "fcitx5-frontend-qt6",
    "fonts-noto-cjk",
];
const KO_PACKAGES: &[&str] = &[
    "fcitx5",
    "fcitx5-hangul",
    "fcitx5-frontend-gtk3",
    "fcitx5-frontend-gtk4",
    "fcitx5-frontend-qt6",
    "fonts-noto-cjk",
];
const VI_PACKAGES: &[&str] = &[
    "fcitx5",
    "fcitx5-unikey",
    "fcitx5-frontend-gtk3",
    "fcitx5-frontend-gtk4",
    "fcitx5-frontend-qt6",
];
const COMPLEX_SCRIPT_FONT_PACKAGES: &[&str] = &["fonts-noto-core", "fonts-noto-extra"];

/// Resolve any supported BCP-47 or POSIX locale tag to its optional on-demand IME / font pack.
///
/// Standard Latin and Cyrillic languages return `None` because they work out of the box on the ISO.
pub fn language_extra_pack(code: &str) -> Option<LanguageExtraPack> {
    if i18n::is_blocked_locale_tag(code) {
        return None;
    }
    let meta = i18n::try_resolve_locale(code)?;
    match meta.code {
        "zh-Hans" => Some(LanguageExtraPack {
            title: "Chinese (Simplified) input (Fcitx5) & Noto CJK fonts",
            description: "Adds Fcitx5 Chinese input methods, GTK/Qt IME bridges, and Noto CJK fonts.",
            apt_packages: ZH_HANS_PACKAGES,
            needs_fcitx5: true,
        }),
        "zh-Hant" => Some(LanguageExtraPack {
            title: "Chinese (Traditional) input (Fcitx5) & Noto CJK fonts",
            description: "Adds Fcitx5 Chinese input methods, GTK/Qt IME bridges, and Noto CJK fonts.",
            apt_packages: ZH_HANT_PACKAGES,
            needs_fcitx5: true,
        }),
        "ja" => Some(LanguageExtraPack {
            title: "Japanese input (Fcitx5 Mozc) & Noto CJK fonts",
            description: "Adds Fcitx5 Mozc Japanese IME, GTK/Qt IME bridges, and Noto CJK fonts.",
            apt_packages: JA_PACKAGES,
            needs_fcitx5: true,
        }),
        "ko" => Some(LanguageExtraPack {
            title: "Korean input (Fcitx5 Hangul) & Noto CJK fonts",
            description: "Adds Fcitx5 Hangul Korean IME, GTK/Qt IME bridges, and Noto CJK fonts.",
            apt_packages: KO_PACKAGES,
            needs_fcitx5: true,
        }),
        "vi" => Some(LanguageExtraPack {
            title: "Vietnamese input (Fcitx5 Unikey)",
            description: "Adds Fcitx5 Unikey input method and GTK/Qt IME bridges.",
            apt_packages: VI_PACKAGES,
            needs_fcitx5: true,
        }),
        "hi" | "bn" | "ta" | "te" | "kn" | "ml" | "mr" | "gu" | "pa" | "or" | "as" | "ne"
        | "si" | "th" | "km" | "lo" | "my" | "bo" | "am" | "ti" | "ar" | "he" | "fa" | "ur"
        | "ps" | "ckb" | "sd" | "mn" | "ka" | "hy" => Some(LanguageExtraPack {
            title: "Extended Noto script fonts pack",
            description: "Adds Noto Core & Extra font families for full complex-script shaping and glyphs.",
            apt_packages: COMPLEX_SCRIPT_FONT_PACKAGES,
            needs_fcitx5: false,
        }),
        _ => None,
    }
}

/// Generate the `65-thanksos-ime.conf` `environment.d` drop-in body when `pack.needs_fcitx5` is true.
pub fn ime_environment_conf(pack: &LanguageExtraPack) -> Option<&'static str> {
    pack.needs_fcitx5.then_some(IME_ENV_BODY)
}

/// Path to `<config_dir>/environment.d/65-thanksos-ime.conf`.
pub fn ime_dropin_path(config_dir: &Path) -> PathBuf {
    config_dir.join("environment.d").join(IME_DROPIN_FILENAME)
}

/// Outcome of persisting `~/.config/environment.d/65-thanksos-ime.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEnvOutcome {
    NotNeeded,
    Written(PathBuf),
    DryRun(String),
}

fn is_safe_temp_path(path: &Path) -> bool {
    path.starts_with("/tmp") || path.starts_with(env::temp_dir())
}

fn is_live_write_blocked(target: &Path) -> bool {
    !is_safe_temp_path(target)
        && (cfg!(test) || backends::is_sandboxed() || paths::in_test() || paths::in_automation())
}

/// Persist `<config_dir>/environment.d/65-thanksos-ime.conf` atomically when `pack.needs_fcitx5` is true.
/// Strictly guarded against writing outside `/tmp` in tests and agent/automation sessions.
pub fn persist_ime_env_at(
    config_dir: &Path,
    pack: &LanguageExtraPack,
) -> Result<ImeEnvOutcome, String> {
    let Some(body) = ime_environment_conf(pack) else {
        return Ok(ImeEnvOutcome::NotNeeded);
    };
    let path = ime_dropin_path(config_dir);
    if is_live_write_blocked(&path) {
        return Ok(ImeEnvOutcome::DryRun(format!(
            "Dry-run: would write {IME_DROPIN_FILENAME} to {}",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("conf.tmp");
    fs::write(&tmp, body).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("could not save {}: {e}", path.display()))?;
    Ok(ImeEnvOutcome::Written(path))
}

/// Write the Fcitx5 environment drop-in ONLY after the install succeeded.
pub fn finalize_ime_env_after_status(
    config_root: &Path,
    pack: &LanguageExtraPack,
    install_succeeded: bool,
) -> Result<ImeEnvOutcome, String> {
    if !install_succeeded {
        return Ok(ImeEnvOutcome::NotNeeded);
    }
    persist_ime_env_at(config_root, pack)
}

/// The optional pack for `code`, or why there is nothing to install.
pub fn extra_pack_for(code: &str) -> Result<(&'static LocaleMeta, LanguageExtraPack), String> {
    let meta = i18n::try_resolve_locale(code)
        .ok_or_else(|| format!("Unsupported or blocked locale: {code:?}"))?;
    let pack = language_extra_pack(meta.code).ok_or_else(|| {
        format!(
            "{} ({}) works out of the box and needs no extra pack.",
            meta.native_name, meta.code
        )
    })?;
    Ok((meta, pack))
}

/// One line for the package helper (also kept in its restore point list).
pub fn extra_pack_install_note(pack: &LanguageExtraPack) -> String {
    format!("{} (from Settings)", pack.title)
}

/// The dry-run text when this session must not install anything (tests, sandbox, automation
/// sessions), else `None`. Checked before any bus connection exists.
pub fn extra_pack_install_gate(meta: &LocaleMeta, pack: &LanguageExtraPack) -> Option<String> {
    if !(cfg!(test) || backends::is_sandboxed() || paths::in_test() || paths::in_automation()) {
        return None;
    }
    let env_note = if pack.needs_fcitx5 {
        format!(" Would write ~/.config/environment.d/{IME_DROPIN_FILENAME} after install succeeds.")
    } else {
        String::new()
    };
    Some(format!(
        "Dry-run: would ask the package helper to install {} for {} [{}].{}",
        pack.apt_packages.join(" "),
        meta.english_name,
        meta.code,
        env_note
    ))
}

/// Install `pack` through `pkg` (the root helper `io.github.thanksos.Install1`: polkit password,
/// restore point, stale package lists refreshed once; package names travel as a list, never
/// through a shell), then write the Fcitx5 drop-in under `config_root` when the pack needs it.
/// Blocks; run it on a worker thread.
pub fn install_extra_pack_with(
    pkg: &dyn PkgOps,
    pack: &LanguageExtraPack,
    config_root: &Path,
    stage: &mut dyn FnMut(Stage),
) -> Result<ImeEnvOutcome, PkgError> {
    install_packages(pkg, pack.apt_packages, &extra_pack_install_note(pack), stage)?;
    finalize_ime_env_after_status(config_root, pack, true).map_err(|e| PkgError::new("Failed", e))
}

/// Status text for a running language pack install (English; the banner translates it).
pub fn extra_pack_stage_text(stage: Stage) -> String {
    match stage {
        Stage::Authorizing => "Waiting for the administrator password to install the language pack…".into(),
        Stage::Checking => "Preparing the language pack installation…".into(),
        Stage::Refreshing => "Refreshing the package lists…".into(),
        Stage::Downloading(p) => format!("Downloading the language pack: {}%", p.round() as u32),
        Stage::Installing(p) => format!("Installing the language pack: {}%", p.round() as u32),
    }
}

/// The banner after the install finished, or `None` when the user closed the password dialog
/// (nothing to report then). `true` = success.
pub fn extra_pack_result_text(res: &Result<ImeEnvOutcome, PkgError>) -> Option<(bool, String)> {
    match res {
        Ok(ImeEnvOutcome::Written(_)) => Some((
            true,
            "Language pack installed. Sign out and back in after install to activate Fcitx5.".into(),
        )),
        Ok(_) => Some((true, "Language pack installed.".into())),
        Err(e) if e.dismissed() => None,
        Err(e) => Some((false, format!("Could not install the language pack: {}", e.summary()))),
    }
}

/// `true` when `code` has 100% full UI translation (built-in flagship or bundled `.thanksoslang` pack).
pub fn has_full_translation(code: &str) -> bool {
    i18n::has_full_translation(code)
}

/// Visible language rows in the scrollable inline picker card.
pub const VISIBLE_ROWS: usize = 8;

/// Live preview snippet of shell UI strings for a selected language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalePreview {
    pub code: &'static str,
    pub native_name: &'static str,
    pub english_name: &'static str,
    pub rtl: bool,
    pub font_family_hint: &'static str,
    pub posix_locale: &'static str,
    pub personalize: &'static str,
    pub settings: &'static str,
    pub shut_down: &'static str,
    pub task_manager: &'static str,
}

/// Regional & date/time/number format summary tailored to a selected locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionLocaleSummary {
    pub code: &'static str,
    pub posix_locale: &'static str,
    pub clock_mode_label: &'static str,
    pub time_24h_example: &'static str,
    pub time_12h_example: &'static str,
    pub date_format_label: &'static str,
    pub date_example: &'static str,
    pub number_example: &'static str,
    pub week_start: &'static str,
}

/// Complete list of 111 supported global ThanksOS locales.
pub fn all_locales() -> &'static [LocaleMeta] {
    LOCALES
}

/// Canonical BCP-47 code of the currently active shell locale.
pub fn active_locale() -> String {
    i18n::active_locale()
}

/// Whether `lang` uses a right-to-left script (`ar`, `he`, `ur`, `fa`).
pub fn is_rtl(lang: &str) -> bool {
    i18n::is_rtl(lang)
}

/// Format a dropdown display label (`Українська — Ukrainian [uk]`, with `[RTL]` when applicable).
pub fn format_locale_label(meta: &LocaleMeta) -> String {
    if meta.rtl {
        format!("{} — {} [{}] [RTL]", meta.native_name, meta.english_name, meta.code)
    } else {
        format!("{} — {} [{}]", meta.native_name, meta.english_name, meta.code)
    }
}

/// `true` when `code` is English or a language pack ships with the system.
fn shipped_locale(code: &str) -> bool {
    // English and Arabic are built into the phrase table; every other language needs its pack.
    code == "en" || code == "ar" || i18n::has_external_pack(code)
}

/// Dropdown options: only languages that this system ships.
pub fn dropdown_options() -> Vec<(String, String)> {
    LOCALES
        .iter()
        .filter(|m| shipped_locale(m.code))
        .map(|m| (m.code.to_string(), format_locale_label(m)))
        .collect()
}

/// Search / filter the 111 global locales by native name, English name, BCP-47 tag,
/// POSIX locale, or `"rtl"` / `"ltr"`. Blocked `ru*` / `"russian"` queries return empty.
pub fn filter_locales(query: &str) -> Vec<&'static LocaleMeta> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return LOCALES.iter().filter(|m| shipped_locale(m.code)).collect();
    }
    if i18n::is_blocked_locale_tag(&q) || q.contains("russian") || q.contains("рус") {
        return Vec::new();
    }
    let mut ranked: Vec<(u8, usize, &'static LocaleMeta)> = LOCALES
        .iter()
        .filter(|meta| shipped_locale(meta.code))
        .enumerate()
        .filter_map(|(idx, meta)| {
            let code = meta.code.to_lowercase();
            let eng = meta.english_name.to_lowercase();
            let nat = meta.native_name.to_lowercase();
            let posix = meta.posix_locale.to_lowercase();
            let dir = if meta.rtl { "rtl" } else { "ltr" };

            let rank = if code == q {
                0
            } else if code.starts_with(&q) || eng.starts_with(&q) || nat.starts_with(&q) {
                1
            } else if eng
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w.starts_with(&q))
                || nat
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w.starts_with(&q))
                || dir == q
            {
                2
            } else if eng.contains(&q)
                || nat.contains(&q)
                || code.contains(&q)
                || posix.contains(&q)
            {
                3
            } else {
                return None;
            };
            Some((rank, idx, meta))
        })
        .collect();
    ranked.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    ranked.into_iter().map(|(_, _, m)| m).collect()
}

/// Build the live preview snippet (`Personalize`, `Settings`, `ShutDown`, `TaskManager`) for `lang`.
pub fn preview_for(lang: &str) -> LocalePreview {
    let meta = i18n::resolve_locale(lang);
    LocalePreview {
        code: meta.code,
        native_name: meta.native_name,
        english_name: meta.english_name,
        rtl: i18n::is_rtl(meta.code),
        font_family_hint: meta.font_family_hint,
        posix_locale: meta.posix_locale,
        personalize: i18n::t_for(meta.code, MsgKey::Personalize),
        settings: i18n::t_for(meta.code, MsgKey::Settings),
        shut_down: i18n::t_for(meta.code, MsgKey::ShutDown),
        task_manager: i18n::t_for(meta.code, MsgKey::TaskManager),
    }
}

/// Build the region, POSIX locale, 24h/12h clock, date, and number format summary for `lang`.
pub fn region_summary_for(
    lang: &str,
    clock_mode: &str,
    date_fmt_override: Option<&str>,
) -> RegionLocaleSummary {
    let meta = i18n::resolve_locale(lang);
    let clock_mode_label = match clock_mode {
        "24" => "24-hour",
        "12" => "12-hour (AM/PM)",
        _ => match meta.code {
            "en" => "12-hour default (AM/PM)",
            _ => "24-hour default",
        },
    };
    let (default_fmt, default_example) = match meta.code {
        "en" => ("MM/DD/YYYY", "12/06/2026"),
        "ja" | "ko" | "zh-Hans" | "zh-Hant" | "hu" | "lt" | "eu" | "sv" => {
            ("YYYY-MM-DD", "2026-12-06")
        }
        "uk" | "de" | "pl" | "cs" | "sk" | "hr" | "sr-Latn" | "sl" | "fi" | "no" | "et"
        | "lv" | "bg" | "tr" | "ro" | "ka" | "hy" | "az" | "kk" | "uz" => {
            ("DD.MM.YYYY", "06.12.2026")
        }
        _ => ("DD/MM/YYYY", "06/12/2026"),
    };
    let (date_format_label, date_example) = match date_fmt_override.map(str::trim) {
        Some("YYYY-MM-DD") => ("YYYY-MM-DD", "2026-12-06"),
        Some("MM/DD/YYYY") => ("MM/DD/YYYY", "12/06/2026"),
        Some("DD/MM/YYYY") => ("DD/MM/YYYY", "06/12/2026"),
        Some("DD.MM.YYYY") => ("DD.MM.YYYY", "06.12.2026"),
        _ => (default_fmt, default_example),
    };
    let number_example = match meta.code {
        "uk" | "fr" | "pl" | "cs" | "sk" | "fi" | "sv" | "no" | "et" | "lv" | "lt" | "hu"
        | "bg" | "az" | "kk" | "uz" => "1 234 567,89",
        "de" | "es" | "it" | "pt" | "pt-BR" | "nl" | "da" | "el" | "tr" | "ro" | "hr"
        | "sr-Latn" | "sl" | "id" | "vi" | "ca" | "eu" | "ka" | "hy" => "1.234.567,89",
        _ => "1,234,567.89",
    };
    let week_start = match meta.code {
        "ar" | "fa" => "Saturday",
        "en" | "he" | "ja" | "ko" | "zh-Hant" | "pt-BR" | "hi" | "th" | "tl" => "Sunday",
        _ => "Monday",
    };
    RegionLocaleSummary {
        code: meta.code,
        posix_locale: meta.posix_locale,
        clock_mode_label,
        time_24h_example: "14:35",
        time_12h_example: "2:35 PM",
        date_format_label,
        date_example,
        number_example,
        week_start,
    }
}

/// Persist the picked language via `thanksos_common_rs::i18n::persist_active_locale()`,
/// strictly guarded against writing outside temp sandboxes in tests / agent sessions.
pub fn apply_locale(code: &str) -> Result<String, String> {
    let meta = i18n::try_resolve_locale(code)
        .ok_or_else(|| format!("Unsupported or blocked locale: {code:?}"))?;
    let target = i18n::locale_file();
    let in_tmp = target.starts_with("/tmp") || target.starts_with(env::temp_dir());
    if !in_tmp
        && (cfg!(test)
            || backends::is_sandboxed()
            || paths::in_test()
            || paths::in_automation())
    {
        return Ok(format!(
            "Dry-run: would save active language {} — {} ({}) to {}",
            meta.native_name,
            meta.english_name,
            meta.code,
            target.display()
        ));
    }
    i18n::persist_active_locale(meta.code)?;
    let _ = sys_backends::set_display_language(meta.posix_locale);
    Ok(format!(
        "Display language applied: {} — {} ({}). Restart shell apps for full effect.",
        meta.native_name, meta.english_name, meta.code
    ))
}

#[cfg(test)]
#[path = "../tests/unit/src/lang_picker__tests.rs"]
pub(crate) mod tests;
