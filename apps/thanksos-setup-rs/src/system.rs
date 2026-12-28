//! Curated languages, time zones and keyboard layouts for the wizard, plus small helpers that
//! suggest a region, a user name and a computer name.
//!
//! English (default) and Arabic.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct LocaleChoice {
    /// `uk_UA.UTF-8`
    pub code: &'static str,
    /// Name in its own language.
    pub native: &'static str,
    /// Name in English.
    pub english: &'static str,
    /// Suggested keyboard layout (xkb).
    pub keyboard: &'static str,
    /// Suggested time zone.
    pub timezone: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct KeyboardChoice {
    /// xkb layout (`ua`), optionally with a variant (`ua(winkeys)`).
    pub code: &'static str,
    pub name: &'static str,
}

const fn l(code: &'static str, native: &'static str, english: &'static str, keyboard: &'static str, timezone: &'static str) -> LocaleChoice {
    LocaleChoice { code, native, english, keyboard, timezone }
}

pub const LOCALES: &[LocaleChoice] = &[
    l("en_US.UTF-8", "English (United States)", "English (United States)", "us", "America/New_York"),
    l("en_GB.UTF-8", "English (United Kingdom)", "English (United Kingdom)", "gb", "Europe/London"),
    l("ar_SA.UTF-8", "العربية", "Arabic", "ara", "Asia/Riyadh"),
];

const fn k(code: &'static str, name: &'static str) -> KeyboardChoice {
    KeyboardChoice { code, name }
}

pub const KEYBOARDS: &[KeyboardChoice] = &[
    k("us", "English (US)"),
    k("ua", "Ukrainian"),
    k("ua(winkeys)", "Ukrainian (alternative)"),
    k("ua(phonetic)", "Ukrainian (phonetic)"),
    k("us(intl)", "English (US, international)"),
    k("us(dvorak)", "English (Dvorak)"),
    k("us(colemak)", "English (Colemak)"),
    k("gb", "English (UK)"),
    k("ie", "Irish"),
    k("de", "German"),
    k("at", "German (Austria)"),
    k("ch", "German (Switzerland)"),
    k("ch(fr)", "French (Switzerland)"),
    k("fr", "French"),
    k("ca", "French (Canada)"),
    k("be", "Belgian"),
    k("es", "Spanish"),
    k("latam", "Spanish (Latin American)"),
    k("it", "Italian"),
    k("pt", "Portuguese"),
    k("br", "Portuguese (Brazil)"),
    k("nl", "Dutch"),
    k("pl", "Polish"),
    k("cz", "Czech"),
    k("sk", "Slovak"),
    k("hu", "Hungarian"),
    k("ro", "Romanian"),
    k("bg", "Bulgarian"),
    k("gr", "Greek"),
    k("hr", "Croatian"),
    k("si", "Slovenian"),
    k("rs", "Serbian"),
    k("rs(latin)", "Serbian (Latin)"),
    k("lt", "Lithuanian"),
    k("lv", "Latvian"),
    k("ee", "Estonian"),
    k("fi", "Finnish"),
    k("se", "Swedish"),
    k("dk", "Danish"),
    k("no", "Norwegian"),
    k("is", "Icelandic"),
    k("ge", "Georgian"),
    k("am", "Armenian"),
    k("az", "Azerbaijani"),
    k("kz", "Kazakh"),
    k("uz(latin)", "Uzbek (Latin)"),
    k("es(cat)", "Catalan"),
    k("tr", "Turkish"),
    k("il", "Hebrew"),
    k("ara", "Arabic"),
    k("ir", "Persian"),
    k("pk", "Urdu"),
    k("in", "Indian"),
    k("in(tam)", "Tamil"),
    k("bd", "Bengali"),
    k("th", "Thai"),
    k("jp", "Japanese"),
    k("kr", "Korean"),
    k("cn", "Chinese"),
    k("tw", "Taiwanese"),
    k("vn", "Vietnamese"),
    k("id", "Indonesian"),
    k("ph", "Filipino"),
    k("al", "Albanian"),
    k("ba", "Bosnian"),
    k("mk", "Macedonian"),
    k("mt", "Maltese"),
    k("fo", "Faroese"),
    k("gb(gla)", "Scottish Gaelic"),
    k("fr(bre)", "Breton"),
    k("fr(oci)", "Occitan"),
    k("za", "English (South Africa)"),
    k("ke", "Swahili (Kenya)"),
    k("et", "Amharic"),
    k("ng(yoruba)", "Yoruba"),
    k("ng(igbo)", "Igbo"),
    k("ng(hausa)", "Hausa"),
    k("np", "Nepali"),
    k("lk", "Sinhala"),
    k("mm", "Burmese"),
    k("kh", "Khmer"),
    k("la", "Lao"),
    k("mn", "Mongolian"),
    k("af(ps)", "Pashto"),
    k("tr(ku)", "Kurdish (Turkey)"),
    k("iq(ku_ara)", "Kurdish (Iraq, Arabic)"),
    k("pk(snd)", "Sindhi"),
    k("tm", "Turkmen"),
    k("kg", "Kyrgyz"),
    k("tj", "Tajik"),
    k("in(guru)", "Punjabi (Gurmukhi)"),
    k("in(guj)", "Gujarati"),
    k("in(marathi)", "Marathi"),
    k("in(tel)", "Telugu"),
    k("in(kan)", "Kannada"),
    k("in(mal)", "Malayalam"),
    k("in(ori)", "Odia"),
    k("in(asm-kagapa)", "Assamese"),
    k("nz(mao)", "Māori"),
    k("epo", "Esperanto"),
    k("cn(tib)", "Tibetan"),
    k("us(haw)", "Hawaiian"),
];

/// Curated time zones (the validator also accepts any zone present in the target's zoneinfo).
pub const TIMEZONES: &[&str] = &[
    "UTC",
    "Etc/UTC",
    "Europe/Kyiv",
    "Europe/London",
    "Europe/Dublin",
    "Europe/Lisbon",
    "Europe/Madrid",
    "Europe/Paris",
    "Europe/Brussels",
    "Europe/Amsterdam",
    "Europe/Berlin",
    "Europe/Zurich",
    "Europe/Vienna",
    "Europe/Rome",
    "Europe/Prague",
    "Europe/Bratislava",
    "Europe/Warsaw",
    "Europe/Budapest",
    "Europe/Ljubljana",
    "Europe/Zagreb",
    "Europe/Belgrade",
    "Europe/Bucharest",
    "Europe/Chisinau",
    "Europe/Sofia",
    "Europe/Athens",
    "Europe/Istanbul",
    "Europe/Vilnius",
    "Europe/Riga",
    "Europe/Tallinn",
    "Europe/Helsinki",
    "Europe/Stockholm",
    "Europe/Oslo",
    "Europe/Copenhagen",
    "Europe/Tirane",
    "Europe/Sarajevo",
    "Europe/Skopje",
    "Europe/Malta",
    "Europe/Luxembourg",
    "Atlantic/Reykjavik",
    "Atlantic/Faroe",
    "Asia/Tbilisi",
    "Asia/Yerevan",
    "Asia/Baku",
    "Asia/Almaty",
    "Asia/Tashkent",
    "Asia/Ashgabat",
    "Asia/Bishkek",
    "Asia/Dushanbe",
    "Asia/Kabul",
    "Asia/Baghdad",
    "Asia/Jerusalem",
    "Asia/Riyadh",
    "Asia/Dubai",
    "Asia/Tehran",
    "Asia/Karachi",
    "Asia/Kolkata",
    "Asia/Kathmandu",
    "Asia/Colombo",
    "Asia/Dhaka",
    "Asia/Yangon",
    "Asia/Bangkok",
    "Asia/Phnom_Penh",
    "Asia/Vientiane",
    "Asia/Ho_Chi_Minh",
    "Asia/Kuala_Lumpur",
    "Asia/Jakarta",
    "Asia/Singapore",
    "Asia/Manila",
    "Asia/Shanghai",
    "Asia/Taipei",
    "Asia/Ulaanbaatar",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Australia/Perth",
    "Australia/Adelaide",
    "Australia/Brisbane",
    "Australia/Sydney",
    "Pacific/Auckland",
    "Pacific/Apia",
    "Africa/Cairo",
    "Africa/Lagos",
    "Africa/Nairobi",
    "Africa/Addis_Ababa",
    "Africa/Kigali",
    "Africa/Mogadishu",
    "Africa/Harare",
    "Africa/Blantyre",
    "Africa/Johannesburg",
    "Indian/Antananarivo",
    "America/St_Johns",
    "America/Halifax",
    "America/Toronto",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Phoenix",
    "America/Los_Angeles",
    "America/Anchorage",
    "Pacific/Honolulu",
    "America/Mexico_City",
    "America/Bogota",
    "America/Lima",
    "America/Santiago",
    "America/Sao_Paulo",
    "America/Argentina/Buenos_Aires",
];

/// Language codes that are never offered.
const EXCLUDED_LANGS: &[&str] = &["ru"];
/// Keyboard layouts that are never offered.
const EXCLUDED_LAYOUTS: &[&str] = &["ru"];

/// Offline default (the shipped installer's): US English, New York, US keyboard.
pub fn default_region() -> crate::plan::RegionConfig {
    crate::plan::RegionConfig {
        locale: "en_US.UTF-8".into(),
        timezone: "America/New_York".into(),
        kb_layout: "us".into(),
        kb_extra: None,
        kb_switch: crate::plan::default_kb_switch(),
    }
}

/// Return `true` if `posix` is one of the 7 `i18n::LOCALES` raw POSIX tags missing from Ubuntu's
/// glibc `/usr/share/i18n/locales/`.
pub fn is_missing_glibc_posix_locale(posix: &str) -> bool {
    matches!(
        posix,
        "co_FR.UTF-8"
            | "jv_ID.UTF-8"
            | "ceb_PH.UTF-8"
            | "haw_US.UTF-8"
            | "sn_ZW.UTF-8"
            | "ny_MW.UTF-8"
            | "qu_PE.UTF-8"
    )
}

/// Map the 7 glibc-missing `i18n::LOCALES` `posix_locale` strings to valid Ubuntu glibc UTF-8
/// locales; all other valid locales pass through unchanged.
pub fn glibc_posix_locale(posix: &str) -> &str {
    match posix {
        "co_FR.UTF-8" => "fr_FR.UTF-8",
        "jv_ID.UTF-8" => "id_ID.UTF-8",
        "ceb_PH.UTF-8" => "tl_PH.UTF-8",
        "haw_US.UTF-8" => "en_US.UTF-8",
        "sn_ZW.UTF-8" => "en_ZW.UTF-8",
        "ny_MW.UTF-8" => "en_GB.UTF-8",
        "qu_PE.UTF-8" => "quz_PE.UTF-8",
        other => other,
    }
}

/// Canonical region defaults `(glibc_posix_locale, keyboard, timezone)` for the 7 languages whose
/// `i18n::LOCALES` `posix_locale` has no glibc definition.
fn missing_glibc_region(bcp47_code: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match bcp47_code {
        "co" => Some(("fr_FR.UTF-8", "fr", "Europe/Paris")),
        "jv" => Some(("id_ID.UTF-8", "id", "Asia/Jakarta")),
        "ceb" => Some(("tl_PH.UTF-8", "ph", "Asia/Manila")),
        "haw" => Some(("en_US.UTF-8", "us(haw)", "Pacific/Honolulu")),
        "sn" => Some(("en_ZW.UTF-8", "za", "Africa/Harare")),
        "ny" => Some(("en_GB.UTF-8", "gb", "Africa/Blantyre")),
        "qu" => Some(("quz_PE.UTF-8", "latam", "America/Lima")),
        _ => None,
    }
}

fn is_non_latin_keyboard(kb: &str) -> bool {
    matches!(
        kb,
        "ua" | "bg"
            | "mk"
            | "gr"
            | "ge"
            | "am"
            | "kz"
            | "kg"
            | "tj"
            | "mn"
            | "et"
            | "il"
            | "ara"
            | "ir"
            | "af(ps)"
            | "iq(ku_ara)"
            | "pk"
            | "pk(snd)"
            | "in"
            | "in(tam)"
            | "in(guru)"
            | "in(guj)"
            | "in(marathi)"
            | "in(tel)"
            | "in(kan)"
            | "in(mal)"
            | "in(ori)"
            | "in(asm-kagapa)"
            | "np"
            | "lk"
            | "bd"
            | "mm"
            | "kh"
            | "la"
            | "th"
            | "jp"
            | "kr"
            | "cn"
            | "cn(tib)"
            | "tw"
    )
}

fn region_from_choice(posix: &str, keyboard: &str, timezone: &str) -> crate::plan::RegionConfig {
    let latin = !is_non_latin_keyboard(keyboard);
    let (kb_layout, kb_extra) = if keyboard == "us" || latin {
        (keyboard.to_string(), None)
    } else {
        ("us".to_string(), Some(keyboard.to_string()))
    };
    crate::plan::RegionConfig {
        locale: posix.into(),
        timezone: timezone.into(),
        kb_layout,
        kb_extra,
        kb_switch: crate::plan::default_kb_switch(),
    }
}

/// The region a language suggests; a non-Latin layout gets `us` first and itself as the extra
/// layout (so passwords and shortcuts keep working), e.g. Ukrainian -> `us` + `ua`.
/// Accepts either a POSIX locale (`uk_UA.UTF-8`) or any BCP-47 tag supported by `thanksos_common_rs::i18n` (`uk`, `ja`, `sr-Latn`).
pub fn region_for_locale(code: &str) -> Option<crate::plan::RegionConfig> {
    if thanksos_common_rs::i18n::is_blocked_locale_tag(code) {
        return None;
    }
    if let Some(c) = LOCALES.iter().find(|c| c.code == code) {
        return Some(region_from_choice(c.code, c.keyboard, c.timezone));
    }
    let meta = thanksos_common_rs::i18n::try_resolve_locale(code)?;
    if let Some((posix, kb, tz)) = missing_glibc_region(meta.code) {
        return Some(region_from_choice(posix, kb, tz));
    }
    let mapped_posix = glibc_posix_locale(meta.posix_locale);
    if let Some(c) = LOCALES.iter().find(|c| c.code == mapped_posix) {
        return Some(region_from_choice(c.code, c.keyboard, c.timezone));
    }
    Some(crate::plan::RegionConfig {
        locale: mapped_posix.into(),
        timezone: "UTC".into(),
        kb_layout: "us".into(),
        kb_extra: None,
        kb_switch: crate::plan::default_kb_switch(),
    })
}

pub fn is_known_locale(code: &str) -> bool {
    !is_missing_glibc_posix_locale(code)
        && (LOCALES.iter().any(|c| c.code == code)
            || thanksos_common_rs::i18n::LOCALES
                .iter()
                .any(|m| m.posix_locale == code))
}

/// A locale the validator accepts: curated, or `ll_CC.UTF-8` shaped, never an excluded language or
/// a missing-glibc placeholder locale.
pub fn locale_allowed(code: &str) -> bool {
    if thanksos_common_rs::i18n::is_blocked_locale_tag(code) || is_missing_glibc_posix_locale(code) {
        return false;
    }
    if is_known_locale(code) {
        return true;
    }
    let Some((ll, rest)) = code.split_once('_') else { return false };
    if EXCLUDED_LANGS.contains(&ll) {
        return false;
    }
    let Some((cc, enc)) = rest.split_once('.') else { return false };
    (2..=3).contains(&ll.len())
        && ll.chars().all(|c| c.is_ascii_lowercase())
        && cc.len() == 2
        && cc.chars().all(|c| c.is_ascii_uppercase())
        && enc == "UTF-8"
}

/// A keyboard layout code the validator accepts (`ua`, `us(intl)`), never an excluded one.
pub fn keyboard_allowed(code: &str) -> bool {
    let (layout, variant) = crate::postinstall::split_layout(code);
    if layout.is_empty() || EXCLUDED_LAYOUTS.contains(&layout) {
        return false;
    }
    KEYBOARDS.iter().any(|k| k.code == code)
        || (layout.len() <= 8
            && layout.chars().all(|c| c.is_ascii_lowercase())
            && variant.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// A time zone name that is safe to use as a path below zoneinfo.
pub fn timezone_well_formed(tz: &str) -> bool {
    !tz.is_empty()
        && !tz.starts_with('/')
        && !tz.contains("..")
        && tz.chars().all(|c| c.is_ascii_alphanumeric() || "_+-/".contains(c))
        && tz != "Europe/Moscow"
}

/// True when `path` is a regular file beginning with the 4-byte `TZif` magic header
/// (rejecting metadata files such as `leapseconds`, `tzdata.zi`, `zone.tab`, or `iso3166.tab`).
pub fn is_valid_tzif_file(path: &std::path::Path) -> bool {
    use std::io::Read as _;
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let Ok(md) = f.metadata() else { return false };
    if !md.is_file() {
        return false;
    }
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == *b"TZif"
}

pub fn timezone_allowed(tz: &str) -> bool {
    TIMEZONES.contains(&tz)
        || (timezone_well_formed(tz) && is_valid_tzif_file(&std::path::Path::new("/usr/share/zoneinfo").join(tz)))
}

/// A user name from a full name: first word, ASCII lower case (`"Олена Петренко"` gives nothing
/// usable, so the wizard keeps the field empty; `"Anna Smith"` -> `anna`).
pub fn suggest_username(full_name: &str) -> String {
    let first = full_name.split_whitespace().next().unwrap_or("");
    let mut out: String = first
        .chars()
        .filter_map(|c| {
            let c = c.to_ascii_lowercase();
            (c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-').then_some(c)
        })
        .take(32)
        .collect();
    while out.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        out.remove(0);
    }
    out
}

/// The computer name template of the shipped installer: `${first}-pc`.
pub fn suggest_hostname(username: &str) -> String {
    let base: String = username.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(60).collect();
    if base.is_empty() {
        "thanksos-system".into()
    } else {
        format!("{base}-pc")
    }
}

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

const COMPLEX_SCRIPT_FONT_PACKAGES: &[&str] = &["fonts-noto-core", "fonts-noto-extra"];

/// Resolve a supported UI locale to its optional on-demand font pack.
/// English works out of the box; Arabic can add the extended Noto fonts from the official repo.
pub fn language_extra_pack(code: &str) -> Option<LanguageExtraPack> {
    if thanksos_common_rs::i18n::is_blocked_locale_tag(code) {
        return None;
    }
    let meta = thanksos_common_rs::i18n::try_resolve_locale(code)?;
    match meta.code {
        "ar" => Some(LanguageExtraPack {
            title: "Extended Noto script fonts pack",
            description: "Installs Noto Core & Extra font families for complete complex-script glyphs.",
            apt_packages: COMPLEX_SCRIPT_FONT_PACKAGES,
            needs_fcitx5: false,
        }),
        _ => None,
    }
}

/// Generate `/etc/environment.d/65-thanksos-ime.conf` content when `pack.needs_fcitx5` is true.
pub fn ime_environment_conf(pack: &LanguageExtraPack) -> Option<&'static str> {
    pack.needs_fcitx5.then_some(IME_ENV_BODY)
}

#[cfg(test)]
#[path = "../tests/unit/src/system__tests.rs"]
mod tests;
