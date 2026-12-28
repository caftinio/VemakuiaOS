//! Localization helpers for `thanksos-settings-rs`.
//!
//! Wraps `thanksos_common_rs::i18n` (`phrases` 3,411-phrase table + `MsgKey` 111-locale catalog)
//! with app-specific UI string translations, structured card/status formatters, and
//! bilingual lookup helpers while keeping canonical backend IDs and CLI JSON untouched.

use std::borrow::Cow;

use thanksos_common_rs::dialogs::AboutInfo;
use thanksos_common_rs::i18n::{self, MsgKey};

use crate::a11y_page;
use crate::cpu_clocks::{CpuClocksState, CpuMode, CpuSource};
use crate::gpu_clocks::{ClockMode, GpuClocksState, Source as GpuClockSource};
use crate::gpu_tuning::{AmdTelemetry, FormFactor, GpuCard, GpuRole, IntelTelemetry};
use crate::lang_picker::LanguageExtraPack;
use crate::mouseprops::mouse_esports::{FlatVerdict, HidrawAccess};
use crate::mouseprops::{
    accel_profile_label, MousePropsCapabilities, MousePropsValues, CURSOR_LATENCY_NOTE,
    WHEEL_MAX, WHEEL_MIN,
};
use crate::sys_backends::{
    describe_caps_lock, describe_layout_switch, describe_xkb_layouts, BatteryState,
    MitigationsState, NumlockSource,
};
use crate::sysdata::{self, HardwareInfo};
use crate::usb_topology::{self, ControllerClass, DevClass, UsbBus, UsbDevice, UsbTopology, Verdict};

// ---------------------------------------------------------------------------
// Core Lookup
// ---------------------------------------------------------------------------

/// Canonical locale code to use when rendering `RenderView` (defaults to cached active locale).
#[inline]
pub fn view_locale(view_loc: &str) -> &str {
    if view_loc.trim().is_empty() {
        i18n::current_locale()
    } else {
        i18n::resolve_locale(view_loc).code
    }
}

/// True when the resolved locale is English (`en`).
#[inline]
pub fn is_en(locale: &str) -> bool {
    i18n::resolve_locale(locale).code == "en"
}

/// Translate a static template string via `tr_for` and substitute `{0}`.
#[inline]
fn tr_fmt1(loc: &str, en_tpl: &'static str, a0: &str) -> String {
    tr_for(loc, en_tpl).replace("{0}", a0)
}

/// Translate a static template string via `tr_for` and substitute `{0}`, `{1}`.
#[inline]
fn tr_fmt2(loc: &str, en_tpl: &'static str, a0: &str, a1: &str) -> String {
    tr_for(loc, en_tpl).replace("{0}", a0).replace("{1}", a1)
}

/// Translate a static template string via `tr_for` and substitute `{0}`, `{1}`, `{2}`.
#[inline]
fn tr_fmt3(loc: &str, en_tpl: &'static str, a0: &str, a1: &str, a2: &str) -> String {
    tr_for(loc, en_tpl)
        .replace("{0}", a0)
        .replace("{1}", a1)
        .replace("{2}", a2)
}

/// Translate a static template string via `tr_for` and substitute `{0}`, `{1}`, `{2}`, `{3}`.
#[inline]
fn tr_fmt4(loc: &str, en_tpl: &'static str, a0: &str, a1: &str, a2: &str, a3: &str) -> String {
    tr_for(loc, en_tpl)
        .replace("{0}", a0)
        .replace("{1}", a1)
        .replace("{2}", a2)
        .replace("{3}", a3)
}

/// Replace an exact English phrase inside `s` with its translation in `loc`.
#[inline]
fn rep_exact(s: String, loc: &str, en: &'static str) -> String {
    let t = tr_for(loc, en);
    if t == en || !s.contains(en) {
        s
    } else {
        s.replace(en, t)
    }
}

/// Replace `{before}{en}{after}` inside `s` with `{before}{tr_for(loc, en)}{after}`.
/// Keeps leading/trailing punctuation and spaces out of the translation catalog keys.
#[inline]
fn rep_wrap(s: String, loc: &str, before: &str, en: &'static str, after: &str) -> String {
    let t = tr_for(loc, en);
    if t == en {
        return s;
    }
    let pat = format!("{before}{en}{after}");
    if !s.contains(&pat) {
        return s;
    }
    s.replace(&pat, &format!("{before}{t}{after}"))
}

/// Translate a static English UI string using an explicit locale tag.
pub fn tr_for(locale: &str, en: &'static str) -> &'static str {
    let canon = i18n::resolve_locale(locale).code;
    if canon == "en" {
        return en;
    }
    let phrase_hit = i18n::tr_locale(canon, en);
    if !std::ptr::eq(phrase_hit, en) {
        return phrase_hit;
    }
    if let Some(key) = msgkey_for(en) {
        let k_hit = i18n::t_for(canon, key);
        if k_hit != i18n::t_for("en", key) {
            return k_hit;
        }
    }
    en
}

/// Translate a static English UI string using the globally active locale.
#[inline]
pub fn tr(en: &'static str) -> &'static str {
    tr_for(i18n::current_locale(), en)
}

/// Translate a runtime-borrowed English string using an explicit locale tag.
pub fn tr_dyn_for<'a>(locale: &str, en: &'a str) -> Cow<'a, str> {
    let canon = i18n::resolve_locale(locale).code;
    if canon == "en" {
        return Cow::Borrowed(en);
    }
    let phrase_hit = i18n::tr_dyn_locale(canon, en);
    if let Cow::Borrowed(s) = &phrase_hit {
        if !std::ptr::eq(s.as_ptr(), en.as_ptr()) {
            return Cow::Borrowed(s);
        }
    } else {
        return phrase_hit;
    }
    if let Some(key) = msgkey_for(en) {
        let k_hit = i18n::t_for(canon, key);
        if k_hit != i18n::t_for("en", key) {
            return Cow::Borrowed(k_hit);
        }
    }
    Cow::Borrowed(en)
}

/// Translate a runtime-borrowed English string using the globally active locale.
#[inline]
#[cfg(test)]
pub fn tr_dyn<'a>(en: &'a str) -> Cow<'a, str> {
    tr_dyn_for(i18n::current_locale(), en)
}

/// Map core UI labels missing from `phrases.rs` or needed across all 111 locales to [`MsgKey`].
fn msgkey_for(en: &str) -> Option<MsgKey> {
    match en {
        "OK" | "Ok" => Some(MsgKey::Ok),
        "Cancel" => Some(MsgKey::Cancel),
        "Apply" => Some(MsgKey::Apply),
        "Close" => Some(MsgKey::Close),
        "Save" => Some(MsgKey::Save),
        "Reset" => Some(MsgKey::Reset),
        "Delete" => Some(MsgKey::Delete),
        "Rename" => Some(MsgKey::Rename),
        "Copy" => Some(MsgKey::Copy),
        "Cut" => Some(MsgKey::Cut),
        "Paste" => Some(MsgKey::Paste),
        "Refresh" => Some(MsgKey::Refresh),
        "Search" => Some(MsgKey::Search),
        "Back" => Some(MsgKey::Back),
        "Next" => Some(MsgKey::Next),
        "Finish" => Some(MsgKey::Finish),
        "Yes" => Some(MsgKey::Yes),
        "No" => Some(MsgKey::No),
        "Open" => Some(MsgKey::Open),
        "Edit" => Some(MsgKey::Edit),
        "Browse" => Some(MsgKey::Browse),
        "Help" => Some(MsgKey::Help),
        "Select all" | "Select All" => Some(MsgKey::SelectAll),
        "Settings" => Some(MsgKey::Settings),
        "Home" => Some(MsgKey::Home),
        "Properties" => Some(MsgKey::Properties),
        "Name" => Some(MsgKey::Name),
        "System" => Some(MsgKey::System),
        "Display" => Some(MsgKey::Display),
        "Sound" => Some(MsgKey::Sound),
        "Network" => Some(MsgKey::Network),
        "Storage" => Some(MsgKey::Storage),
        "Language" => Some(MsgKey::Language),
        "Keyboard" => Some(MsgKey::Keyboard),
        "Accounts" => Some(MsgKey::Accounts),
        "Security" => Some(MsgKey::Security),
        "Privacy" => Some(MsgKey::Privacy),
        "Updates" => Some(MsgKey::Updates),
        "About" => Some(MsgKey::About),
        "Time & language" => Some(MsgKey::TimeAndLanguage),
        "Region" => Some(MsgKey::Region),
        "Background" => Some(MsgKey::Background),
        "Colours" | "Colors" => Some(MsgKey::Colors),
        "Themes" => Some(MsgKey::Themes),
        "Light" => Some(MsgKey::Light),
        "Dark" => Some(MsgKey::Dark),
        "Custom" => Some(MsgKey::Custom),
        "Clipboard" => Some(MsgKey::Clipboard),
        "Notifications" => Some(MsgKey::Notifications),
        "Shut down" => Some(MsgKey::ShutDown),
        "Task Manager" => Some(MsgKey::TaskManager),
        "Personalize" => Some(MsgKey::Personalize),
        _ => None,
    }
}

/// Complete Ukrainian dictionary for every UI label and string introduced after `phrases.rs` generation.
// ---------------------------------------------------------------------------
// Generic / Chrome / Dialog Formatters
// ---------------------------------------------------------------------------

pub fn on_off(loc: &str, on: bool) -> &'static str {
    tr_for(loc, if on { "On" } else { "Off" })
}

pub struct LocalizedAbout {
    app_name: &'static str,
    version: &'static str,
    summary: &'static str,
    bullets: [&'static str; 3],
    shortcuts: [(&'static str, &'static str); 5],
    footer: &'static str,
}

impl LocalizedAbout {
    pub fn as_about_info(&self) -> AboutInfo<'_> {
        AboutInfo {
            app_name: self.app_name,
            version: self.version,
            summary: self.summary,
            bullets: &self.bullets,
            shortcuts: &self.shortcuts,
            footer: self.footer,
        }
    }
}

pub fn about_info(loc: &str) -> LocalizedAbout {
    LocalizedAbout {
        app_name: tr_for(loc, "THANKSOS Settings"),
        version: tr_for(loc, "1.0.0 (Native Rust)"),
        summary: tr_for(loc, "Fast native X11 Settings Hub & Classic Control Panel > System."),
        bullets: [
            tr_for(loc, "12 categories & 66 sub-pages matching SETTINGS-MAP.md"),
            tr_for(loc, "Sub-millisecond search & zero-stall async system probes"),
            tr_for(loc, "Live Wallpapers Phase 2 & Classic System ELO Card"),
        ],
        shortcuts: [
            ("Ctrl+F", tr_for(loc, "Find a setting")),
            ("Alt+Left / Backspace", tr_for(loc, "Go back")),
            ("F5", tr_for(loc, "Refresh live settings")),
            ("F1", tr_for(loc, "About THANKSOS Settings")),
            ("Esc", tr_for(loc, "Close search / Exit")),
        ],
        footer: tr_for(loc, "ThanksOS — Public Domain (Unlicense / CC0 1.0)"),
    }
}

pub fn format_no_results(loc: &str, query: &str) -> String {
    tr_fmt1(loc, "No results for {0}", query)
}

pub fn format_revert_msg(loc: &str, secs: u64) -> String {
    let s_num = secs.to_string();
    if secs == 1 {
        tr_fmt1(loc, "Going back to the previous settings in {0} second.", &s_num)
    } else {
        tr_fmt1(loc, "Going back to the previous settings in {0} seconds.", &s_num)
    }
}

pub fn format_stored_line(loc: &str, stored: &str, reload: &str) -> String {
    if reload.is_empty() {
        tr_fmt1(loc, "Stored in: {0}", stored)
    } else {
        tr_fmt2(loc, "Stored in: {0}   ·   Applied by: {1}", stored, reload)
    }
}

pub fn format_stored_nvidia_attr(loc: &str, attr: &str, persist_note: &str) -> String {
    tr_fmt2(
        loc,
        "Stored in: X server state (nvidia-settings -a {0}) · {1}",
        attr,
        persist_note,
    )
}

pub fn format_driver_line(loc: &str, drv_lbl: &str) -> String {
    tr_fmt1(loc, "Driver: {0}", drv_lbl)
}

pub fn format_via_file(loc: &str, target: &str, file: &str) -> String {
    tr_fmt2(loc, "{0} via {1}", target, file)
}

pub fn format_fastest_display_label(
    loc: &str,
    name: &str,
    w: u32,
    h: u32,
    rate_s: &str,
    is_primary: bool,
) -> String {
    let rate_tr = tr_rate_str(loc, rate_s);
    let dim = format!("{w}×{h}");
    if is_primary {
        tr_fmt3(loc, "{0} ({1} @ {2}, primary)", name, &dim, &rate_tr)
    } else {
        format!("{name} ({dim} @ {rate_tr})")
    }
}

pub fn format_based_on(loc: &str, real_sys: &str) -> String {
    tr_fmt1(loc, "Based on {0}", real_sys)
}

pub fn format_accent_info(loc: &str, hex: &str) -> String {
    tr_fmt1(
        loc,
        "Shell accent ({0}): controls highlights, links, switches, and Settings icons.",
        hex,
    )
}

pub fn recommended_word(loc: &str) -> &'static str {
    let direct = tr_for(loc, "Recommended");
    if direct != "Recommended" || is_en(loc) {
        return direct;
    }
    let translated = tr_for(loc, "100% (Recommended)");
    if let Some(i) = translated.find('(') {
        let inner = translated[i + 1..].trim_end_matches(')').trim();
        if !inner.is_empty() && inner != "Recommended" {
            return inner;
        }
    }
    "Recommended"
}

pub fn format_resolution_label(loc: &str, rw: u32, rh: u32, recommended: bool) -> String {
    if recommended {
        format!("{rw} × {rh} ({})", recommended_word(loc))
    } else {
        format!("{rw} × {rh}")
    }
}

/// Translate a refresh-rate string formatted as `"{num} Hz"` into `loc`.
pub fn tr_rate_str(loc: &str, rate_s: &str) -> String {
    if is_en(loc) {
        return rate_s.to_string();
    }
    if let Some(num) = rate_s.strip_suffix(" Hz") {
        return tr_fmt1(loc, "{0} Hz", num);
    }
    if let Some(num) = rate_s.strip_suffix("Hz") {
        return tr_fmt1(loc, "{0} Hz", num.trim_end());
    }
    rate_s.to_string()
}

/// Translate dynamic choice labels used in dropdowns and `ItemKind::Choice` buttons.
pub fn tr_choice_label<'a>(loc: &str, lbl: &'a str) -> Cow<'a, str> {
    if let Some(prefix) = lbl.strip_suffix(" (Recommended)") {
        let rec = recommended_word(loc);
        return Cow::Owned(format!("{prefix} ({rec})"));
    }
    if !is_en(loc) {
        if let Some(num) = lbl.strip_suffix("-bit") {
            if num.trim().bytes().all(|b| b.is_ascii_digit()) {
                return Cow::Owned(tr_fmt1(loc, "{0}-bit", num.trim()));
            }
        }
        if let Some(num) = lbl.strip_suffix(" fps") {
            if num.trim().bytes().all(|b| b.is_ascii_digit()) {
                return Cow::Owned(tr_fmt1(loc, "{0} fps", num.trim()));
            }
        }
    }
    tr_dyn_for(loc, lbl)
}

pub fn format_display_mode_line(loc: &str, mon: &str, w: u32, h: u32, rate_s: &str) -> String {
    let rate = tr_rate_str(loc, rate_s);
    format!("{mon} — {w} × {h} @ {rate}")
}

pub fn format_display_no_mode(loc: &str, mon: &str) -> String {
    tr_fmt1(loc, "{0} — no active mode", mon)
}

/// `Link: Uncompressed · 40.0 Gbps…` with the badge in `loc` too.
pub fn format_display_link_line(loc: &str, badge: &str, summary: &str) -> String {
    let s = tr_adv_value(loc, "", summary);
    // "Uncompressed", "Verified", "DSC Active"… are words too.
    let badge = tr_dyn_for(loc, badge);
    tr_fmt2(loc, "Link: {0} · {1}", &badge, &s)
}

pub fn format_drive_line(
    loc: &str,
    label: &str,
    fstype: &str,
    free_gb: f64,
    total_gb: f64,
) -> String {
    tr_fmt4(
        loc,
        "{0} ({1}) — {2} GB free of {3} GB",
        label,
        fstype,
        &format!("{free_gb:.1}"),
        &format!("{total_gb:.1}"),
    )
}

pub fn format_installed_apps_hdr(loc: &str, total: usize) -> String {
    tr_fmt1(loc, "{0} installed packages (dpkg)", &total.to_string())
}

pub fn tr_start_size_dims(loc: &str, cur: &str) -> &'static str {
    tr_for(
        loc,
        match cur {
            "compact" => "407 × 443 px  ·  rows 28 px  ·  icons 22 px  ·  text 12 px",
            "large" => "470 × 560 px  ·  rows 38 px  ·  icons 30 px  ·  text 15 px",
            _ => "407 × 490 px  ·  rows 32 px  ·  icons 24 px  ·  text 13 px",
        },
    )
}

pub fn format_update_card(
    loc: &str,
    up: Option<&sysdata::UpdateSnapshot>,
) -> (bool, String, String, String, String) {
    let Some(up) = up else {
        return (
            false,
            tr_for(loc, "Reading the update state…").to_string(),
            tr_for(loc, "Scanning /var/lib/dpkg/status asynchronously...").to_string(),
            String::new(),
            String::new(),
        );
    };
    let ms_s = format!("{:.1}", up.parse_ms);
    if up.pending_updates == 0 {
        (
            true,
            tr_for(loc, "You're up to date").to_string(),
            tr_fmt3(
                loc,
                "Last checked: {0}   ·   {1} packages scanned in {2} ms",
                &up.last_checked,
                &up.installed_packages.to_string(),
                &ms_s,
            ),
            tr_for(loc, "ThanksOS (Native Rust Shell) — No updates waiting.").to_string(),
            tr_fmt1(loc, "{0} — No updates waiting.", &up.os_channel),
        )
    } else {
        let pend_s = up.pending_updates.to_string();
        let detail_tpl = if up.pending_updates == 1 {
            "{0} update waiting.   Last checked: {1}   ({2} ms)"
        } else {
            "{0} updates waiting.   Last checked: {1}   ({2} ms)"
        };
        (
            false,
            tr_for(loc, "Updates available").to_string(),
            tr_fmt3(loc, detail_tpl, &pend_s, &up.last_checked, &ms_s),
            tr_for(loc, "ThanksOS — Ready").to_string(),
            tr_fmt2(loc, "{0} — {1} package update(s) waiting", &up.os_channel, &pend_s),
        )
    }
}

pub fn format_update_history_line(loc: &str, h: &sysdata::UpdateHistoryItem) -> String {
    if is_en(loc) {
        return format!("{}  ·  {} ({})", h.date, h.action, h.summary);
    }
    let act = match h.action.as_str() {
        "Upgrade" => Cow::Borrowed(tr_for(loc, "Upgrade (history)")),
        "Install" => Cow::Borrowed(tr_for(loc, "Install (history)")),
        other => tr_dyn_for(loc, other),
    };
    let sum = if let Some(n) = h.summary.strip_suffix(" package(s) updated") {
        tr_fmt1(loc, "{0} package(s) updated", n)
    } else {
        h.summary.clone()
    };
    format!("{}  ·  {act} ({sum})", h.date)
}

pub fn tr_font_loading(loc: &str) -> String {
    tr_fmt1(loc, "{0} — loading fonts…", tr_for(loc, "Automatic (default)"))
}

pub fn tr_font_picker_label(loc: &str, raw_label: &str) -> String {
    if is_en(loc) {
        return raw_label.to_string();
    }
    if let Some(rest) = raw_label.strip_prefix("Automatic (default) — ") {
        return tr_fmt1(loc, "Automatic (default) — {0}", rest);
    }
    if let Some(cur) = raw_label.strip_suffix(" (not installed)") {
        return tr_fmt1(loc, "{0} (not installed)", cur);
    }
    raw_label.to_string()
}

pub fn tr_font_dropdown_options(loc: &str, opts: Vec<(String, String)>) -> Vec<(String, String)> {
    if is_en(loc) {
        return opts;
    }
    opts.into_iter()
        .map(|(k, lbl)| (k, tr_font_picker_label(loc, &lbl)))
        .collect()
}

pub fn format_font_smoothing_state_line(loc: &str, on: bool) -> String {
    let state_s = tr_for(loc, if on { "Smooth" } else { "Hard pixels" });
    tr_fmt1(loc, "Shell-wide setting (~/.config/thanksos/shell/fonts.json): {0}", state_s)
}

// ---------------------------------------------------------------------------
// Hardware / Classic System / Performance Index Card
// ---------------------------------------------------------------------------

pub fn tr_hw_processor(loc: &str, hw: &HardwareInfo) -> String {
    let s = hw.processor_line();
    if is_en(loc) {
        return s;
    }
    let s = rep_wrap(s, loc, " ", "GHz", "");
    rep_exact(s, loc, "Processor")
}

pub fn tr_hw_memory(loc: &str, hw: &HardwareInfo) -> String {
    let s = hw.memory_line();
    if is_en(loc) {
        return s;
    }
    let s = rep_wrap(s, loc, " ", "GB", "");
    rep_wrap(s, loc, " ", "usable", "")
}

pub fn tr_hw_arch<'a>(loc: &str, arch: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(arch);
    }
    if arch == "64-bit Operating System, x64-based processor" {
        return Cow::Borrowed(tr_for(loc, "64-bit Operating System, x64-based processor"));
    }
    if arch == "64-bit Operating System, ARM-based processor" {
        return Cow::Borrowed(tr_for(loc, "64-bit Operating System, ARM-based processor"));
    }
    if let Some(bits) = arch.strip_suffix("-bit Operating System") {
        return Cow::Owned(tr_fmt1(loc, "{0}-bit Operating System", bits));
    }
    Cow::Borrowed(arch)
}

pub fn tr_hw_pen_touch<'a>(loc: &str, pt: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(pt);
    }
    if let Some(rest) = pt.strip_prefix("Pen or Touch Input is available (") {
        let name = rest.strip_suffix(')').unwrap_or(rest);
        return Cow::Owned(tr_fmt1(loc, "Pen or Touch Input is available ({0})", name));
    }
    tr_dyn_for(loc, pt)
}

pub fn tr_bench_tier_name(loc: &str, tier_id: &str, en_name: &str) -> &'static str {
    let canonical = match tier_id {
        "potato-pc" => "Potato PC",
        "wooden-pc" => "Wooden PC",
        "toaster" => "Toaster",
        "office-pc" => "Office PC",
        "gaming-pc" => "Gaming PC",
        "esports-pc" => "Esports PC",
        "supercomputer" => "Supercomputer",
        _ => sysdata::TIERS
            .iter()
            .find(|t| t.name == en_name)
            .map(|t| t.name)
            .unwrap_or("Office PC"),
    };
    tr_for(loc, canonical)
}

pub fn tr_bench_top_pct<'a>(loc: &str, en_label: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(en_label);
    }
    // Format from sysdata: "Top X% in the world"
    if let Some(rest) = en_label
        .strip_prefix("Top ")
        .and_then(|s| s.strip_suffix(" in the world"))
    {
        return Cow::Owned(tr_fmt1(loc, "Top {0} in the world", rest));
    }
    tr_dyn_for(loc, en_label)
}

pub fn tr_bench_unit(loc: &str, is_v3: bool) -> &'static str {
    if is_v3 {
        "ELO"
    } else {
        tr_for(loc, "PTS")
    }
}

pub fn tr_classic_search_hit(loc: &str) -> String {
    tr_for(loc, "System   —   Control Panel (Classic)").to_string()
}

// ---------------------------------------------------------------------------
// Advanced Display
// ---------------------------------------------------------------------------

pub fn format_probed_fields(loc: &str, count: usize, ms: f64) -> String {
    let ms_txt = if ms < 1.0 {
        tr_for(loc, "< 1 ms").to_string()
    } else {
        tr_fmt1(loc, "{0} ms", &format!("{ms:.0}"))
    };
    tr_fmt2(loc, "{0} fields · probed in {1}", &count.to_string(), &ms_txt)
}

pub fn tr_adv_lag_summary(loc: &str, raw: &str) -> String {
    if is_en(loc) {
        return raw.to_string();
    }
    raw.lines()
        .map(|l| tr_adv_lag_line(loc, l))
        .collect::<Vec<_>>()
        .join("\n")
}

fn tr_adv_lag_line(loc: &str, line: &str) -> String {
    if line == crate::adv_display::NO_LAG_TEXT {
        return tr_for(loc, crate::adv_display::NO_LAG_TEXT).to_string();
    }
    if line == "Not everything could be read: see the lines below." {
        return tr_for(loc, "Not everything could be read: see the lines below.").to_string();
    }
    let clean = line.strip_prefix("⚠  ").unwrap_or(line);
    let prefix = if line.starts_with("⚠  ") { "⚠  " } else { "" };
    for known in [
        "Desktop compositor (xfwm4 use_compositing) is ON — adds 1–2 frames of input lag.",
        "The window compositor is on: every frame waits for compositing (extra input lag).",
        "Display VRR / G-SYNC Compatible is ON — keep Off if you notice VRR flicker or micro-latency.",
        "Variable refresh rate is on: can add latency or flicker on some panels.",
        "Driver Sync to VBlank is ON — limits OpenGL apps to the monitor refresh rate.",
        "Sync to VBlank is on: OpenGL apps deferring to the driver wait for vertical blank.",
        "Allow Flipping is OFF — full-screen OpenGL games copy frames instead of page-flipping.",
        "Allow Flipping is off: full-screen OpenGL frames are copied instead of page-flipped.",
    ] {
        if clean == known {
            return format!("{prefix}{}", tr_for(loc, known));
        }
    }
    if clean.starts_with("The monitor has no active mode (black screen):") {
        return format!(
            "{prefix}{}",
            tr_for(
                loc,
                "The monitor has no active mode (black screen): switch the monitor off and on, or unplug its cable and plug it in again.",
            )
        );
    }
    if let Some(rest) = clean.strip_prefix("Refresh rate is ") {
        if let Some((cur_r, after_offers)) = rest.split_once(" while the monitor offers ") {
            if let Some((best_r, res_tail)) = after_offers.split_once(" at ") {
                let res_clean = res_tail.trim_end_matches('.');
                let cur_tr = tr_rate_str(loc, cur_r);
                let best_tr = tr_rate_str(loc, best_r);
                return format!(
                    "{prefix}{}",
                    tr_fmt3(
                        loc,
                        "Refresh rate is {0} while the monitor offers {1} at {2}.",
                        &cur_tr,
                        &best_tr,
                        res_clean,
                    )
                );
            }
        }
    }
    line.to_string()
}

pub fn tr_adv_value<'a>(loc: &str, row_id: &str, val: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(val);
    }
    if row_id == "compositor" {
        if val == "Off (lowest input lag)" {
            return Cow::Borrowed(tr_for(loc, "Off (lowest input lag)"));
        }
        if val == "On (adds ~1–2 frames of latency)" {
            return Cow::Borrowed(tr_for(loc, "On (adds ~1–2 frames of latency)"));
        }
    }
    if row_id == "vblank" {
        if val.starts_with("Off (lowest latency") {
            return Cow::Borrowed(tr_for(
                loc,
                "Off (lowest latency; per-game V-Sync settings win)",
            ));
        }
        if val.starts_with("On (forced by driver") {
            return Cow::Borrowed(tr_for(loc, "On (forced by driver for OpenGL apps)"));
        }
    }
    if row_id == "flipping" {
        if val.starts_with("On (direct") {
            return Cow::Borrowed(tr_for(loc, "On (direct page-flipping in full-screen OpenGL)"));
        }
        if val.starts_with("Off (extra copy") {
            return Cow::Borrowed(tr_for(loc, "Off (extra frame copy — higher latency)"));
        }
    }
    if val == "None (not configured · proton-fps-limit.conf)" {
        return Cow::Borrowed(tr_for(loc, "None (not configured · proton-fps-limit.conf)"));
    }
    if let Some(rest) = val.strip_prefix("None (0 fps)") {
        return Cow::Owned(format!("{}{}", tr_for(loc, "Unlimited (0 fps)"), rest));
    }
    if val == "No monitor detected" {
        return Cow::Borrowed(tr_for(loc, "No monitor detected"));
    }
    if val == "Monitor reports no variable refresh range" {
        return Cow::Borrowed(tr_for(loc, "Monitor reports no variable refresh range"));
    }
    if val.starts_with("No mode in force (black screen):") {
        return Cow::Borrowed(tr_for(
            loc,
            "No mode in force (black screen): switch the monitor off and on or replug the cable",
        ));
    }
    let mut s = val.to_string();
    // Structured phrase substitutions (preserving hardware/driver names verbatim)
    s = rep_wrap(s, loc, " · ", "also connected", ": ");
    s = rep_wrap(s, loc, " · ", "also", ": ");
    s = rep_wrap(s, loc, " · ", "the monitor's highest here", "");
    s = rep_wrap(s, loc, " · ", "the monitor offers", " ");
    s = rep_wrap(s, loc, " (", "from EDID", ")");
    s = s.replace(" to ", " – ");
    s = rep_wrap(s, loc, " · ", "blocked in X configuration (xorg.conf.d)", "");
    s = rep_wrap(s, loc, " · ", "disabled in X metamode", "");
    s = rep_wrap(s, loc, " · ", "active now", "");
    s = rep_exact(s, loc, "G-SYNC: off");
    s = rep_exact(s, loc, "G-SYNC: on");
    s = rep_exact(s, loc, "indicator: off");
    s = rep_exact(s, loc, "indicator: on");
    s = rep_exact(s, loc, "permission: no");
    s = rep_exact(s, loc, "permission: yes");
    s = rep_exact(s, loc, "not given");
    s = rep_exact(s, loc, "not exposed");
    s = rep_wrap(s, loc, " · ", "card max", " ");
    s = rep_wrap(s, loc, "", "shell scale", " ");
    s = rep_exact(s, loc, "from next sign-in");
    s = rep_wrap(s, loc, " · ", "dithering off", "");
    s = rep_wrap(s, loc, " · ", "dithering", " ");
    s = rep_exact(s, loc, "Dithering: Off");
    s = rep_wrap(s, loc, "", "Dithering", ": ");
    s = rep_exact(s, loc, "12-bit");
    s = rep_exact(s, loc, "10-bit");
    s = rep_exact(s, loc, "8-bit");
    s = rep_exact(s, loc, "6-bit");
    s = rep_exact(s, loc, "Limited (16–235)");
    s = rep_exact(s, loc, "Full (0–255)");
    s = rep_exact(s, loc, "Limited 16:235");
    s = rep_exact(s, loc, "Full 0:255");
    s = rep_exact(s, loc, "Integrated Graphics");
    s = rep_wrap(s, loc, "", "Verified via EDID", " (");
    s = rep_wrap(s, loc, ") + ", "NVIDIA active link", " (");
    s = rep_wrap(s, loc, "", "Verified", " · HDMI 2.1 ");
    s = rep_wrap(s, loc, "", "Verified", " · HDMI ");
    s = rep_wrap(s, loc, "", "Verified", " · DisplayPort ");
    s = rep_exact(s, loc, "FRL/uncompressed");
    s = rep_exact(s, loc, "TMDS/uncompressed");
    s = rep_wrap(s, loc, " (", "EDID max", ")");
    s = rep_wrap(s, loc, " (", "EDID max", " ");
    s = rep_exact(s, loc, "stream (8–10 bpc)");
    s = rep_wrap(s, loc, " ", "Hz", "");
    s = rep_wrap(s, loc, " ", "W", "");
    s = rep_wrap(s, loc, " ", "mm", ")");
    s = rep_wrap(s, loc, " ", "fps", "");
    s = rep_exact(s, loc, "fps");
    s = rep_exact(s, loc, "at once; ~/.nvidia-settings-rc restores it at next login");
    s = rep_exact(s, loc, "at once; nothing saves it across logins");
    s = rep_wrap(s, loc, "", "Off", " (");
    s = rep_wrap(s, loc, "", "On", " (");
    if s == "Off" {
        return Cow::Borrowed(tr_for(loc, "Off"));
    }
    if s == "On" {
        return Cow::Borrowed(tr_for(loc, "On"));
    }
    if s == "Unknown" {
        return Cow::Borrowed(tr_for(loc, "Unknown"));
    }
    Cow::Owned(s)
}

pub fn tr_nv_persistence_note(loc: &str, note: &str) -> Cow<'static, str> {
    if is_en(loc) {
        return Cow::Owned(note.to_string());
    }
    let s = rep_exact(
        note.to_string(),
        loc,
        "at once; ~/.nvidia-settings-rc restores it at next login",
    );
    let s = rep_exact(s, loc, "at once; nothing saves it across logins");
    Cow::Owned(s)
}

pub fn adv_mode_is_ok(msg: &str) -> bool {
    let cur = i18n::current_locale();
    msg.starts_with("Applied")
        || msg.starts_with("The previous display settings are")
        || msg.starts_with("Link verified")
        || msg.starts_with("Display link verified")
        || msg.starts_with(tr_for(cur, "Applied"))
        || msg.starts_with(tr_for(cur, "The previous display settings are back."))
        || msg.starts_with(tr_for(cur, "Link verified:"))
}

pub fn adv_mode_is_warn(msg: &str) -> bool {
    let cur = i18n::current_locale();
    msg.starts_with("Dry-run")
        || msg.starts_with("Link probe:")
        || msg.starts_with("Link status:")
        || msg.starts_with("Display link check:")
        || msg.starts_with("Display link status:")
        || msg.contains("EDID verified on /dev/i2c-")
        || msg.starts_with(tr_for(cur, "Dry-run:"))
        || msg.starts_with(tr_for(cur, "Link probe:"))
        || msg.starts_with(tr_for(cur, "Link status:"))
        || msg.starts_with(tr_for(cur, "Display link check:"))
        || msg.starts_with(tr_for(cur, "Display link status:"))
}

// ---------------------------------------------------------------------------
// render_live.rs Helpers (GPU, CPU, Battery, Laptop, Mitigations, ZRAM, Time/Region/Lang)
// ---------------------------------------------------------------------------

pub fn tr_form_factor(loc: &str, ff: FormFactor) -> &'static str {
    tr_for(loc, ff.label())
}

pub fn tr_gpu_count(loc: &str, n: usize) -> String {
    match n {
        0 => tr_for(loc, "No GPU detected").to_string(),
        1 => tr_for(loc, "1 GPU detected").to_string(),
        n => tr_fmt1(loc, "{0} GPUs detected", &n.to_string()),
    }
}

pub fn tr_gpu_pill(loc: &str, c: &GpuCard) -> String {
    if is_en(loc) {
        return c.pill_label();
    }
    let kind = tr_for(
        loc,
        if c.role == GpuRole::Integrated {
            "Integrated"
        } else {
            "Discrete"
        },
    );
    if c.suspended_rtd3 {
        tr_fmt2(loc, "{0} {1} · sleeping", c.vendor.label(), kind)
    } else {
        format!("{} {kind}", c.vendor.label())
    }
}

pub fn tr_gpu_role(loc: &str, c: &GpuCard) -> &'static str {
    tr_for(loc, c.role_label())
}

pub fn tr_gpu_device_row(loc: &str, c: &GpuCard) -> (&'static str, String) {
    if is_en(loc) {
        return crate::gpu_tuning::device_row(c);
    }
    let mut parts = vec![c.card.clone()];
    if !c.pci_slot.is_empty() {
        parts.push(format!("PCI {}", c.pci_slot));
    }
    if !c.driver.is_empty() {
        parts.push(tr_fmt1(loc, "driver {0}", &c.driver));
    }
    parts.push(tr_gpu_role(loc, c).to_string());
    (tr_for(loc, "Device"), parts.join(" · "))
}

pub fn tr_gpu_display_name(loc: &str, c: &GpuCard) -> String {
    let raw = c.display_name();
    if is_en(loc) {
        return raw;
    }
    rep_wrap(raw, loc, " ", "graphics", " (")
}

pub fn tr_gpu_power_state(loc: &str, c: &GpuCard) -> String {
    if is_en(loc) {
        return crate::gpu_tuning::power_state_text(c);
    }
    if c.suspended_rtd3 {
        tr_for(loc, "Sleeping (RTD3 · powered off)").to_string()
    } else if c.runtime_status.is_empty() || c.runtime_status.eq_ignore_ascii_case("active") {
        tr_for(loc, "Active").to_string()
    } else {
        crate::gpu_tuning::power_state_text(c)
    }
}

pub fn tr_gpu_suspended_badge(loc: &str) -> &'static str {
    tr_for(loc, crate::gpu_tuning::SUSPENDED_BADGE)
}

pub fn tr_gpu_amd_rows(loc: &str, c: &GpuCard, t: &AmdTelemetry) -> Vec<(&'static str, String)> {
    if is_en(loc) {
        return crate::gpu_tuning::amd_rows(c, t);
    }
    let mhz = |v: Option<u32>| v.map(|m| format_mhz(loc, m)).unwrap_or_else(|| "—".into());
    let watts = |v: Option<f64>| {
        v.map(|w| tr_fmt1(loc, "{0} W", &format!("{w:.0}")))
            .unwrap_or_else(|| "—".into())
    };
    let mut rows = vec![
        (tr_for(loc, "GPU"), tr_gpu_display_name(loc, c)),
        tr_gpu_device_row(loc, c),
    ];
    let temp = t.temp_c.map(|v| format!("{v:.0} °C")).unwrap_or_else(|| "— °C".into());
    let fan = match (t.fan_pct, t.fan_rpm) {
        (Some(p), Some(r)) => tr_fmt2(loc, "Fan {0}% ({1} RPM)", &format!("{p:.0}"), &r.to_string()),
        (Some(p), None) => tr_fmt1(loc, "Fan {0}%", &format!("{p:.0}")),
        (None, Some(r)) => tr_fmt1(loc, "Fan {0} RPM", &r.to_string()),
        (None, None) => tr_for(loc, "Fan n/a").to_string(),
    };
    rows.push((tr_for(loc, "Thermals & Power"), format!("{temp} · {fan} · {}", watts(t.power_w))));
    let cap = match (t.cap_w, t.cap_min_w, t.cap_max_w) {
        (Some(c), Some(lo), Some(hi)) => tr_fmt3(
            loc,
            "{0} W (range {1} – {2} W)",
            &format!("{c:.0}"),
            &format!("{lo:.0}"),
            &format!("{hi:.0}"),
        ),
        (Some(c), _, _) => tr_fmt1(loc, "{0} W", &format!("{c:.0}")),
        _ => tr_for(loc, "Not exposed by this card").to_string(),
    };
    rows.push((tr_for(loc, "Power Cap"), cap));
    rows.push((
        tr_for(loc, "Core Clock"),
        tr_fmt2(loc, "{0} live (max {1})", &mhz(t.sclk.cur), &mhz(t.sclk.max())),
    ));
    let vram_val = if t.mclk.levels.is_empty() {
        tr_fmt2(loc, "{0} live (max {1})", &mhz(t.mclk.cur), &mhz(t.mclk.max()))
    } else {
        let lvls = t.mclk.levels.iter().map(u32::to_string).collect::<Vec<_>>().join(" / ");
        tr_fmt3(loc, "{0} live (max {1} · steps {2})", &mhz(t.mclk.cur), &mhz(t.mclk.max()), &lvls)
    };
    rows.push((tr_for(loc, "VRAM Clock"), vram_val));
    rows.push((
        tr_for(loc, "DPM Performance Level"),
        if t.perf_level.is_empty() { "—".into() } else { t.perf_level.clone() },
    ));
    rows
}

pub fn tr_gpu_amd_plan_label(loc: &str, plan: &str, en_lbl: &'static str) -> &'static str {
    let canonical = match plan {
        "power-saver" => "Power Saver (low)",
        "balanced" => "Balanced Snappy (auto)",
        "performance" => "High Performance (3D Fullscreen)",
        "max-performance" => "Max Performance (high — No Downclock)",
        _ => en_lbl,
    };
    tr_for(loc, canonical)
}

pub fn tr_gpu_amd_note(loc: &str, has_cap: bool, has_nv: bool) -> String {
    let mut note = tr_for(
        loc,
        "Sets power_dpm_force_performance_level through the GPU helper (io.github.thanksos.Gpu1.ApplyPowerPlan, password prompt). On battery the driver keeps auto.",
    )
    .to_string();
    note.push(' ');
    if !has_cap {
        note.push_str(tr_for(loc, "This card does not expose a manual power cap."));
    } else {
        note.push_str(tr_for(loc, "The power cap is shown read-only."));
    }
    if has_nv {
        note.push(' ');
        note.push_str(tr_for(
            loc,
            "With an NVIDIA card present, the helper applies power plans to the NVIDIA card first.",
        ));
    }
    note
}

pub fn tr_gpu_intel_rows(loc: &str, c: &GpuCard, t: &IntelTelemetry) -> Vec<(&'static str, String)> {
    if is_en(loc) {
        return crate::gpu_tuning::intel_rows(c, t);
    }
    let mhz = |v: Option<u32>| v.map(|m| format_mhz(loc, m)).unwrap_or_else(|| "—".into());
    let mut rows = vec![
        (tr_for(loc, "GPU"), tr_gpu_display_name(loc, c)),
        tr_gpu_device_row(loc, c),
    ];
    let live = match (t.cur_mhz, t.act_mhz) {
        (Some(cur), Some(act)) if act != cur => {
            tr_fmt2(loc, "{0} MHz requested · {1} MHz actual", &cur.to_string(), &act.to_string())
        }
        (cur, act) => tr_fmt1(loc, "{0} live", &mhz(act.or(cur))),
    };
    rows.push((tr_for(loc, "GT Clock"), live));
    rows.push((tr_for(loc, "Allowed Range"), format!("{} – {}", mhz(t.min_mhz), mhz(t.max_mhz))));
    let mut hw = format!("RPn {} · RP0 {}", mhz(t.rpn_mhz), mhz(t.rp0_mhz));
    if let Some(b) = t.boost_mhz {
        hw.push_str(" · ");
        hw.push_str(&tr_fmt1(loc, "boost {0} MHz", &b.to_string()));
    }
    rows.push((tr_for(loc, "Hardware Range"), hw));
    rows.push((
        tr_for(loc, "Driver Layout"),
        if t.xe { "xe (tile0/gt0/freq0)".into() } else { "i915 (gt_*_freq_mhz)".into() },
    ));
    rows
}

pub fn tr_gpu_clock_mode_btn(loc: &str, m: ClockMode) -> &'static str {
    tr_for(loc, m.button_label())
}

pub fn tr_gpu_clock_mode_short(loc: &str, m: ClockMode) -> &'static str {
    tr_for(loc, m.short_label())
}

pub fn tr_gpu_telemetry_rows(loc: &str, st: &GpuClocksState) -> Vec<(&'static str, String)> {
    if is_en(loc) {
        return crate::gpu_clocks::telemetry_rows(st);
    }
    let t = st.telemetry.clone().unwrap_or_default();
    let c = st.clocks.as_ref();
    let mut rows = Vec::with_capacity(6);
    let name = if t.name.is_empty() { "NVIDIA GPU".to_string() } else { t.name.clone() };
    rows.push((
        tr_for(loc, "GPU & P-State"),
        if t.pstate.is_empty() { name } else { format!("{name} · {}", t.pstate) },
    ));
    let temp = t.temp_c.map(|v| format!("{v:.0} °C")).unwrap_or_else(|| "— °C".into());
    let fan = t
        .fan_pct
        .map(|v| tr_fmt1(loc, "Fan {0}%", &format!("{v:.0}")))
        .unwrap_or_else(|| tr_for(loc, "Fan n/a").to_string());
    let pw = t
        .power_draw_w
        .map(|v| tr_fmt1(loc, "{0} W", &format!("{v:.1}")))
        .unwrap_or_else(|| tr_fmt1(loc, "{0} W", "—"));
    rows.push((tr_for(loc, "Thermals & Power"), format!("{temp} · {fan} · {pw}")));

    let mhz = |v: Option<u32>| v.map(|m| format_mhz(loc, m)).unwrap_or_else(|| "—".into());
    let max_gr = t.max_gr_mhz.or(c.map(|c| c.max_gr_mhz));
    let cap = match c.and_then(|c| c.core_cap_mhz) {
        Some(m) => tr_fmt1(loc, "cap {0} MHz", &m.to_string()),
        None => tr_for(loc, "Unlimited").to_string(),
    };
    rows.push((
        tr_for(loc, "Core Clock"),
        tr_fmt3(loc, "{0} live (max {1} · {2})", &mhz(t.cur_gr_mhz), &mhz(max_gr), &cap),
    ));
    let max_mem = t.max_mem_mhz.or(c.map(|c| c.max_mem_mhz));
    let floor = match c.and_then(|c| c.vram_floor_mhz) {
        Some(m) => tr_fmt1(loc, "floor {0} MHz", &m.to_string()),
        None => tr_for(loc, "floor stock").to_string(),
    };
    rows.push((
        tr_for(loc, "VRAM Clock"),
        tr_fmt3(loc, "{0} live ({1} · max {2})", &mhz(t.cur_mem_mhz), &floor, &mhz(max_mem)),
    ));

    if let Some(c) = c {
        let mut parts = vec![tr_gpu_clock_mode_short(loc, c.mode).to_string()];
        parts.push(
            tr_for(loc, if c.follow_power_plan { "Follows Power Plan" } else { "Manual" }).to_string(),
        );
        parts.push(
            tr_for(
                loc,
                if c.boot_persisted {
                    "Boot enabled (AC only)"
                } else {
                    "Not applied at boot"
                },
            )
            .to_string(),
        );
        if c.on_battery {
            parts.push(tr_for(loc, "On battery (boot step skipped)").to_string());
        }
        rows.push((tr_for(loc, "Mode & Boot"), parts.join(" · ")));
    }
    if st.telemetry_source == GpuClockSource::NvidiaSmi || st.clocks_source == GpuClockSource::NvidiaSmi {
        rows.push((
            tr_for(loc, "Source"),
            tr_for(
                loc,
                if st.helper_clocks {
                    "nvidia-smi (live numbers) + GPU helper (clock policy)"
                } else {
                    "nvidia-smi, read-only (the GPU helper does not report clocks yet)"
                },
            )
            .to_string(),
        ));
    }
    rows
}

pub fn format_gpu_power_boot(loc: &str, boot_w: Option<f64>) -> String {
    boot_w
        .map(|w| tr_fmt1(loc, "{0} W (gpu-power-limit.service)", &format!("{w:.0}")))
        .unwrap_or_else(|| tr_for(loc, "Not persisted at boot").to_string())
}

pub fn format_gpu_power_active(loc: &str, cur_w: f64, def_w: f64) -> String {
    tr_fmt2(loc, "{0} W (default {1} W)", &format!("{cur_w:.0}"), &format!("{def_w:.0}"))
}

pub fn format_gpu_power_range(loc: &str, min_w: f64, max_w: f64) -> String {
    tr_fmt2(loc, "{0} W – {1} W", &format!("{min_w:.0}"), &format!("{max_w:.0}"))
}

pub fn format_watts(loc: &str, w: u32) -> String {
    tr_fmt1(loc, "{0} W", &w.to_string())
}

pub fn format_mhz(loc: &str, mhz: u32) -> String {
    tr_fmt1(loc, "{0} MHz", &mhz.to_string())
}

pub fn format_gpu_vram_snappy_note(loc: &str, rec: u32, min_mem: u32) -> String {
    tr_fmt2(
        loc,
        "Keeps VRAM at {0} MHz or more. Prevents VRAM from dropping to {1} MHz (P8) on high-Hz/4K displays — kills 1-second window-drag lag at ~19 W & 0% fan.",
        &rec.to_string(),
        &min_mem.to_string(),
    )
}

pub fn format_gpu_vram_max_note(loc: &str, max_mem: u32) -> String {
    tr_fmt1(
        loc,
        "VRAM stays at its full {0} MHz all the time (most power, no downclock).",
        &max_mem.to_string(),
    )
}

pub fn format_gpu_vram_custom_note(loc: &str, min_mem: u32, max_mem: u32) -> String {
    tr_fmt2(
        loc,
        "Pick the lowest VRAM clock allowed, {0} – {1} MHz.",
        &min_mem.to_string(),
        &max_mem.to_string(),
    )
}

pub fn tr_cpu_mode_btn(loc: &str, m: CpuMode) -> &'static str {
    tr_for(loc, m.button_label())
}

pub fn tr_cpu_mode_short(loc: &str, m: CpuMode) -> &'static str {
    tr_for(
        loc,
        match m {
            CpuMode::Stock => "Stock",
            CpuMode::PowerSaver => "Power Saver",
            CpuMode::Balanced => "Balanced Snappy",
            CpuMode::High => "High Perf",
            CpuMode::Max => "Max Perf",
            CpuMode::Custom => "Custom",
        },
    )
}

pub fn tr_cpu_note(loc: &str, mode: CpuMode, floor: u32, cap: u32) -> String {
    match mode {
        CpuMode::Stock => tr_for(loc, "Stock: the driver's own range and defaults.").to_string(),
        CpuMode::PowerSaver => {
            tr_for(loc, "Lowest floor, power-saving EPP and Turbo off: coolest and quietest.").to_string()
        }
        CpuMode::Balanced => tr_fmt1(
            loc,
            "Keeps every core at {0} MHz or more so the desktop never feels sluggish after idle.",
            &floor.to_string(),
        ),
        CpuMode::High => tr_fmt1(
            loc,
            "Keeps every core at {0} MHz or more with a performance-leaning EPP.",
            &floor.to_string(),
        ),
        CpuMode::Max => tr_fmt1(
            loc,
            "Every core stays at {0} MHz: zero downclock (most power and heat).",
            &cap.to_string(),
        ),
        CpuMode::Custom => tr_for(loc, "Your own floor, cap, governor, EPP and Turbo.").to_string(),
    }
}

pub fn format_cpu_summary_note(loc: &str, gov: &str, epp: &str) -> String {
    let g = if gov.is_empty() { "—" } else { gov };
    let e = if epp.is_empty() {
        tr_for(loc, "not exposed")
    } else {
        epp
    };
    tr_fmt2(loc, "Governor {0} · EPP {1} (pick Custom to choose them yourself).", g, e)
}

pub fn tr_cpu_telemetry_rows(loc: &str, st: &CpuClocksState) -> Vec<(&'static str, String)> {
    if is_en(loc) {
        return crate::cpu_clocks::telemetry_rows(st);
    }
    let c = &st.info;
    let model = if c.model.is_empty() {
        tr_for(loc, "Processor").to_string()
    } else {
        c.model.clone()
    };
    if !c.available {
        let clock = if c.cur_mhz_avg > 0 {
            if c.cur_mhz_max.saturating_sub(c.cur_mhz_min) <= 25 {
                let r = ((c.cur_mhz_avg + 50) / 100) * 100;
                let shown = if r.abs_diff(c.cur_mhz_avg) <= 10 { r } else { c.cur_mhz_avg };
                format_mhz(loc, shown)
            } else {
                tr_fmt3(
                    loc,
                    "{0} MHz (min {1} · max {2})",
                    &c.cur_mhz_avg.to_string(),
                    &c.cur_mhz_min.to_string(),
                    &c.cur_mhz_max.to_string(),
                )
            }
        } else {
            "—".into()
        };
        let locked_note = if c.bios_locked_note == crate::cpu_clocks::LOCKED_NOTE {
            tr_for(loc, crate::cpu_clocks::LOCKED_NOTE).to_string()
        } else if let Some(drv) = c.bios_locked_note
            .strip_prefix(crate::cpu_clocks::LOCKED_NOTE)
            .and_then(|rest| rest.trim().strip_prefix('('))
            .and_then(|s| s.strip_suffix(" reports one fixed clock.)"))
        {
            let drv_tr = if drv == "The driver" { tr_for(loc, "The driver") } else { drv };
            tr_fmt1(
                loc,
                "Locked in BIOS/firmware ({0} reports one fixed clock).",
                drv_tr,
            )
        } else {
            c.bios_locked_note.clone()
        };
        let mut rows = vec![
            (tr_for(loc, "CPU Model"), model),
            (
                tr_for(loc, "Live Fixed Clock"),
                if c.cpu_count > 0 {
                    tr_fmt2(loc, "{0} · {1} cores", &clock, &c.cpu_count.to_string())
                } else {
                    clock
                },
            ),
            (tr_for(loc, "Status"), locked_note),
        ];
        if !c.driver.is_empty() {
            rows.push((tr_for(loc, "Driver"), c.driver.clone()));
        }
        rows.push((tr_for(loc, "Profile"), tr_form_factor(loc, c.form_factor).into()));
        return rows;
    }
    let mut rows = vec![
        (tr_for(loc, "CPU Model"), model),
        (
            tr_for(loc, "Driver · Cores"),
            tr_fmt2(
                loc,
                "{0} · {1} cores",
                if c.driver.is_empty() { "cpufreq" } else { &c.driver },
                &c.cpu_count.to_string(),
            ),
        ),
        (
            tr_for(loc, "Live MHz"),
            tr_fmt3(
                loc,
                "{0} / {1} / {2} MHz (min / avg / max)",
                &c.cur_mhz_min.to_string(),
                &c.cur_mhz_avg.to_string(),
                &c.cur_mhz_max.to_string(),
            ),
        ),
        (
            tr_for(loc, "Range"),
            tr_fmt4(
                loc,
                "hardware {0} – {1} MHz · now {2} – {3} MHz",
                &c.hw_min_mhz.to_string(),
                &c.hw_max_mhz.to_string(),
                &c.cur_min_mhz.to_string(),
                &c.cur_max_mhz.to_string(),
            ),
        ),
    ];
    let gov = if c.governor.is_empty() { "—" } else { &c.governor };
    let epp = if c.epp.is_empty() { tr_for(loc, "not exposed") } else { &c.epp };
    let turbo = match (c.turbo_supported, c.turbo_on) {
        (false, _) => tr_for(loc, "not supported"),
        (true, true) => tr_for(loc, "On"),
        (true, false) => tr_for(loc, "Off"),
    };
    rows.push(("Governor · EPP · Turbo", format!("{gov} · {epp} · Turbo {turbo}")));
    let prof = [
        tr_form_factor(loc, c.form_factor).to_string(),
        tr_cpu_mode_short(loc, c.mode).to_string(),
        tr_for(
            loc,
            if c.boot_persisted {
                "Boot enabled (AC only)"
            } else {
                "Not applied at boot"
            },
        )
        .to_string(),
    ];
    rows.push((tr_for(loc, "Profile"), prof.join(" · ")));
    if st.source == CpuSource::Sysfs {
        rows.push((
            tr_for(loc, "Source"),
            tr_for(loc, "sysfs, read-only (the helper does not report CPU clocks yet)").to_string(),
        ));
    }
    rows
}

pub fn format_mouse_speed_val(loc: &str, notch: i64, speed: f64, adaptive: bool) -> String {
    let prof = tr_for(loc, if adaptive { "Adaptive" } else { "Flat" });
    format!("{notch} / 11  ({speed:+.1}, {prof})")
}

pub fn format_scroll_lines(loc: &str, lines: i64) -> String {
    tr_fmt1(loc, "{0} lines", &lines.to_string())
}

pub fn tr_scroll_status<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if let Some(rest) = raw
        .strip_prefix("Helper running · ")
        .and_then(|s| s.strip_suffix(" lines/notch · driver patched"))
    {
        return Cow::Owned(tr_fmt1(loc, "Helper running · {0} lines/notch · driver patched", rest));
    }
    tr_dyn_for(loc, raw)
}

pub fn tr_brightness_label<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if raw == "Monitor brightness not reported (DDC/CI or backlight)" {
        return Cow::Borrowed(tr_for(
            loc,
            "Monitor brightness not reported (DDC/CI or backlight)",
        ));
    }
    if let Some(id) = raw.strip_prefix("Built-in display (").and_then(|s| s.strip_suffix(')')) {
        return Cow::Owned(tr_fmt1(loc, "Built-in display ({0})", id));
    }
    if let Some(rest) = raw.strip_prefix("External monitor (") {
        let translated = rep_wrap(rest.to_string(), loc, "", "DDC/CI bus", " ");
        let inner = translated.strip_suffix(')').unwrap_or(&translated);
        return Cow::Owned(tr_fmt1(loc, "External monitor ({0})", inner));
    }
    Cow::Borrowed(raw)
}

pub fn tr_battery_rows(loc: &str, bat: &BatteryState) -> Vec<(&'static str, String)> {
    if is_en(loc) {
        return vec![
            ("Battery", bat.summary.clone()),
            ("Battery health", bat.health_text.clone()),
            ("Power draw", bat.watts_text.clone()),
        ];
    }
    let mut summary = bat.summary.clone();
    summary = rep_exact(summary, loc, "plugged in, not charging");
    summary = rep_exact(summary, loc, "fully charged");
    summary = rep_exact(summary, loc, "on battery");
    summary = rep_exact(summary, loc, "charging");
    summary = rep_wrap(summary, loc, " ", "h", " ");
    summary = rep_wrap(summary, loc, " ", "min left", "");
    summary = rep_wrap(summary, loc, " ", "min to full", "");
    let health = if bat.health_text == "Health: Unknown" {
        tr_for(loc, "Health: Unknown").to_string()
    } else if let Some(rest) = bat.health_text.strip_prefix("Health: ") {
        tr_fmt1(loc, "Health: {0}", rest)
    } else {
        bat.health_text.clone()
    };
    let watts = if bat.watts_text == "Power draw now: not reported" {
        tr_for(loc, "Power draw now: not reported").to_string()
    } else if let Some(rest) = bat.watts_text.strip_prefix("Power draw now: ") {
        let rest_w = rep_wrap(rest.to_string(), loc, " ", "W", "");
        tr_fmt1(loc, "Power draw now: {0}", &rest_w)
    } else {
        rep_wrap(bat.watts_text.clone(), loc, " ", "W", "")
    };
    vec![
        (tr_for(loc, "Battery"), summary),
        (tr_for(loc, "Battery health"), health),
        (tr_for(loc, "Power draw"), watts),
    ]
}

pub fn tr_laptop_fan_label<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn tr_laptop_fan_choice<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn tr_laptop_caps(loc: &str, caps: &str) -> String {
    if is_en(loc) {
        return caps.to_string();
    }
    let s = rep_exact(caps.to_string(), loc, "charge threshold");
    rep_exact(s, loc, "Fan profile")
}

pub fn tr_laptop_cpu_status(
    loc: &str,
    unlocked: bool,
    max: u32,
    pl1: Option<u32>,
    thermald_installed: bool,
    thermald_active: bool,
) -> String {
    let daemon = tr_for(
        loc,
        if !thermald_installed {
            "not installed"
        } else if thermald_active {
            "active"
        } else {
            "paused"
        },
    );
    if unlocked {
        tr_fmt2(loc, "Unlocked to {0} W · Thermal daemon {1}", &max.to_string(), daemon)
    } else {
        let now = pl1.map_or_else(|| tr_for(loc, "unknown").to_string(), |p| format_watts(loc, p));
        tr_fmt3(
            loc,
            "Current limit: {0} · Rated TDP: {1} W · Thermal daemon: {2}",
            &now,
            &max.to_string(),
            daemon,
        )
    }
}

pub fn format_laptop_charge_now(loc: &str, pct: Option<u32>) -> String {
    match pct {
        Some(100) => tr_for(loc, "Charges to 100% (no limit)").to_string(),
        Some(p) => tr_fmt1(loc, "Stops charging at {0}%", &p.to_string()),
        None => tr_for(loc, "Current limit: unknown").to_string(),
    }
}

pub fn tr_laptop_extra_text<'a>(loc: &str, label: &'a str, desc: &'a str) -> (&'a str, &'a str) {
    if is_en(loc) {
        return (label, desc);
    }
    let lbl = match label {
        "Fn Lock" => tr_for(loc, "Fn Lock"),
        "USB charging while off" => tr_for(loc, "USB charging while off"),
        "Hardware reader mode" => tr_for(loc, "Hardware reader mode"),
        other => other,
    };
    let dsc = match desc {
        "Use the top-row keys as F1-F12 without holding Fn." => {
            tr_for(loc, "Use the top-row keys as F1-F12 without holding Fn.")
        }
        "Keep powering the USB ports while the laptop is off or asleep." => {
            tr_for(loc, "Keep powering the USB ports while the laptop is off or asleep.")
        }
        "Lower the screen's blue light in the display hardware (eye care)." => {
            tr_for(loc, "Lower the screen's blue light in the display hardware (eye care).")
        }
        other => other,
    };
    (lbl, dsc)
}

pub fn tr_mitigation_label<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn format_mitigation_next(loc: &str, m: &MitigationsState) -> String {
    let base = tr_mitigation_label(loc, &m.next_label);
    if !m.pending_reboot {
        return base.into_owned();
    }
    tr_fmt1(loc, "{0} (pending reboot)", &base)
}

pub fn format_mitigation_vulns(loc: &str, m: &MitigationsState) -> String {
    tr_fmt4(
        loc,
        "{0} total · {1} mitigated · {2} vulnerable · {3} not affected",
        &m.total_vulns.to_string(),
        &m.mitigated.to_string(),
        &m.vulnerable.to_string(),
        &m.not_affected.to_string(),
    )
}

pub fn format_ram_usage(loc: &str, used: f64, total: f64, avail: f64) -> String {
    tr_fmt3(
        loc,
        "{0} GB used / {1} GB total ({2} GB available)",
        &format!("{used:.1}"),
        &format!("{total:.1}"),
        &format!("{avail:.1}"),
    )
}

pub fn format_swap_usage(loc: &str, used: f64, total: f64) -> String {
    if total <= 0.01 {
        return tr_for(loc, "No swap active").to_string();
    }
    tr_fmt2(loc, "{0} GB used / {1} GB total", &format!("{used:.2}"), &format!("{total:.1}"))
}

pub fn format_zram_devices(loc: &str, devs: &[String]) -> String {
    if devs.is_empty() {
        return tr_for(loc, "No active ZRAM swap devices").to_string();
    }
    let joined = devs.join(" | ");
    if is_en(loc) {
        return joined;
    }
    let s = rep_wrap(joined, loc, " ", "GB", " (");
    let s = rep_wrap(s, loc, " ", "MB", " → ");
    let s = rep_wrap(s, loc, " ", "MB", " (");
    rep_wrap(s, loc, " · ", "idle", "")
}

pub fn format_autologin_desc(loc: &str, on: bool, who_opt: Option<&str>, from: &str) -> String {
    let who = who_opt.unwrap_or_else(|| tr_for(loc, "current user"));
    if on {
        let src = tr_account_source(loc, from);
        tr_fmt2(loc, "Enabled for {0} ({1}). Takes effect on next startup.", who, &src)
    } else {
        tr_fmt1(loc, "Off — LightDM asks for {0}'s password at startup.", who)
    }
}

pub fn format_autologin_blockers(loc: &str, blockers: &[String]) -> String {
    let list = blockers.join(", ");
    tr_fmt1(loc, "Blocker in lightdm.conf.d: {0}", &list)
}

fn tr_account_source<'a>(loc: &str, from: &'a str) -> Cow<'a, str> {
    match from {
        "AccountsService" => Cow::Borrowed("AccountsService"),
        "off" => Cow::Borrowed(tr_for(loc, "off")),
        other => Cow::Borrowed(other),
    }
}

pub fn tr_account_role(loc: &str, role: &str) -> &'static str {
    if role == "Administrator" {
        tr_for(loc, "Administrator")
    } else if is_en(loc) {
        "Standard"
    } else {
        tr_for(loc, "Standard user")
    }
}

pub fn format_local_account_type(loc: &str, role: &str) -> String {
    let r = tr_account_role(loc, role);
    tr_fmt1(loc, "Local Account · {0}", r)
}

pub fn format_follow_system_lang(loc: &str, sys_lang: &str) -> String {
    tr_fmt1(loc, "Follow system ({0})", sys_lang)
}

pub fn tr_week_preview(loc: &str, preview_date: &str, preview_wk: &str) -> String {
    let wk = tr_dyn_for(loc, preview_wk);
    tr_fmt2(loc, "{0}   (week starts {1})", preview_date, &wk)
}

pub fn tr_preview_units(loc: &str, imperial: bool) -> &'static str {
    tr_for(loc, if imperial { "68 °F · 10.0 mi" } else { "20 °C · 16.1 km" })
}

pub fn format_region_time_now(loc: &str, time_s: &str) -> String {
    if is_en(loc) {
        return time_s.to_string();
    }
    let s = rep_wrap(time_s.to_string(), loc, " ", "AM", "");
    rep_wrap(s, loc, " ", "PM", "")
}

pub fn tr_date_pattern(loc: &str, pattern: &str) -> String {
    if is_en(loc) {
        return pattern.to_string();
    }
    match pattern {
        "DD.MM.YYYY" | "YYYY-MM-DD" | "MM/DD/YYYY" | "DD/MM/YYYY" => {
            tr_dyn_for(loc, pattern).into_owned()
        }
        other => {
            let s = rep_exact(other.to_string(), loc, "YYYY");
            let s = rep_exact(s, loc, "MM");
            rep_exact(s, loc, "DD")
        }
    }
}

pub fn tr_region_date_option(loc: &str, k: &str, en_lbl: &'static str) -> &'static str {
    let canonical = match k {
        "DD.MM.YYYY" => "DD.MM.YYYY (02.12.2026)",
        "YYYY-MM-DD" => "YYYY-MM-DD (2026-12-02)",
        "MM/DD/YYYY" => "MM/DD/YYYY (12/02/2026)",
        "DD/MM/YYYY" => "DD/MM/YYYY (02/12/2026)",
        _ => en_lbl,
    };
    tr_for(loc, canonical)
}

pub fn tr_lang_preview_header(loc: &str, native: &str, english: &str) -> String {
    let prefix = tr_for(loc, "Live shell preview:");
    if native == english {
        format!("{prefix} {native}")
    } else {
        format!("{prefix} {native} ({english})")
    }
}

pub fn tr_lang_apply_note(
    loc: &str,
    pending: bool,
    code: &str,
    posix: &str,
    font_hint: &str,
) -> String {
    if pending {
        tr_fmt1(loc, "Selected [{0}] · click Apply to save", code)
    } else {
        tr_fmt3(loc, "Active [{0}] · {1} · {2}", code, posix, font_hint)
    }
}

pub fn tr_lang_extra_pack(loc: &str, pack: &LanguageExtraPack) -> (&'static str, &'static str) {
    (tr_for(loc, pack.title), tr_for(loc, pack.description))
}

pub fn format_lang_apt_pkgs(loc: &str, pkgs: &[&str]) -> String {
    let joined = pkgs.join(" · ");
    tr_fmt1(loc, "APT packages: {0}", &joined)
}

pub fn format_lang_ime_env(loc: &str, filename: &str) -> String {
    tr_fmt1(loc, "IME environment: ~/.config/environment.d/{0} (fcitx)", filename)
}

pub fn format_lang_clock_row(loc: &str, mode_lbl: &str, ex24: &str, ex12: &str) -> String {
    let m = tr_dyn_for(loc, mode_lbl);
    let e12 = format_region_time_now(loc, ex12);
    tr_fmt3(loc, "{0} · 24h: {1} · 12h: {2}", &m, ex24, &e12)
}

pub fn format_lang_date_row(loc: &str, fmt_lbl: &str, example: &str) -> String {
    let translated = tr_date_pattern(loc, fmt_lbl);
    format!("{translated} ({example})")
}

pub fn tr_xkb_layouts_desc(loc: &str, layout: &str, variant: &str) -> String {
    let s = describe_xkb_layouts(layout, variant);
    tr_xkb_name(loc, &s)
}

pub fn tr_xkb_layout_row(pos: usize, pair: &crate::sys_backends::LayoutPair, loc: &str) -> String {
    let raw = crate::sys_backends::layout_row_label(pos, pair);
    tr_xkb_name(loc, &raw)
}

pub fn tr_xkb_layouts_preset_label(loc: &str, layouts: &str) -> String {
    let raw = crate::sys_backends::layouts_label(layouts);
    tr_xkb_name(loc, &raw)
}

fn tr_xkb_name(loc: &str, s: &str) -> String {
    if is_en(loc) {
        return s.to_string();
    }
    if s == "Not reported by the X server" {
        return tr_for(loc, "Not reported by the X server").to_string();
    }
    let mut out = s.to_string();
    for lang in [
        "Ukrainian",
        "English (US)",
        "English (UK)",
        "German",
        "Polish",
        "French",
        "Spanish (Latin America)",
        "Spanish",
        "Czech",
        "Slovak",
        "Italian",
        "Portuguese (Brazil)",
        "Portuguese",
        "Dutch",
        "Belgian",
        "Swiss",
        "Swedish",
        "Norwegian",
        "Danish",
        "Finnish",
        "Estonian",
        "Latvian",
        "Lithuanian",
        "Hungarian",
        "Romanian",
        "Bulgarian",
        "Croatian",
        "Slovenian",
        "Serbian",
        "Greek",
        "Turkish",
        "Georgian",
        "Armenian",
        "Hebrew",
        "Arabic",
        "Japanese",
        "Korean",
        "Chinese",
        "Thai",
        "Vietnamese",
        "Indian",
        "Urdu",
        "Persian",
        "Azerbaijani",
        "Kazakh",
        "Uzbek",
        "Canadian",
        "Belarusian",
    ] {
        out = rep_exact(out, loc, lang);
    }
    rep_wrap(out, loc, " ", "only", "")
}

pub fn tr_xkb_switch_desc(loc: &str, layout: &str, switch: &str) -> String {
    let s = describe_layout_switch(layout, switch);
    if is_en(loc) {
        return s;
    }
    tr_xkb_switch_label(loc, &s).into_owned()
}

pub fn tr_xkb_switch_label<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if raw == "None (taskbar only)" {
        return Cow::Borrowed(tr_for(loc, "None (taskbar only)"));
    }
    if raw == "None (one layout)" {
        return Cow::Borrowed(tr_for(loc, "None (one layout)"));
    }
    if let Some(rest) = raw.strip_prefix("Unknown (") {
        let inner = rest.strip_suffix(')').unwrap_or(rest);
        return Cow::Owned(tr_fmt1(loc, "Unknown ({0})", inner));
    }
    let mut s = raw.to_string();
    s = rep_exact(s, loc, "(on release)");
    s = rep_exact(s, loc, "(taskbar only)");
    s = rep_exact(s, loc, "Left Alt + Left Shift");
    s = rep_exact(s, loc, "Left Ctrl + Left Shift");
    s = rep_exact(s, loc, "Right Win");
    s = rep_exact(s, loc, "Right Alt");
    Cow::Owned(s)
}

pub fn tr_xkb_caps_desc(loc: &str, options: &str) -> String {
    let s = describe_caps_lock(options);
    if is_en(loc) {
        return s;
    }
    match s.as_str() {
        "Menu" => tr_for(loc, "Menu (Caps Lock)").to_string(),
        "Standard (Caps Lock)"
        | "Disabled"
        | "Escape"
        | "Escape (swapped with Esc)"
        | "Ctrl"
        | "Ctrl (swapped with Left Ctrl)"
        | "Hyper" => tr_dyn_for(loc, &s).into_owned(),
        _ => s,
    }
}

pub fn tr_numlock_source(loc: &str, src: NumlockSource) -> String {
    tr_fmt1(loc, "Read from: {0}", tr_for(loc, src.label()))
}

pub fn format_default_app_mimes(loc: &str, mimes: &[&str]) -> String {
    let list = mimes.join(", ");
    tr_fmt1(loc, "Types: {0}", &list)
}

pub fn tr_default_app_label<'a>(loc: &str, en_lbl: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, en_lbl)
}

pub fn tr_net_summary<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn tr_net_adapter_state<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn tr_net_speed(loc: &str, speed: &str) -> String {
    if is_en(loc) {
        return speed.to_string();
    }
    let s = rep_exact(speed.to_string(), loc, "Gbps");
    rep_exact(s, loc, "Mbps")
}

pub fn tr_framepace_status(loc: &str, fp: &crate::framepace::State) -> String {
    if is_en(loc) {
        return fp.status_line();
    }
    let limit = fp.config.fps_limit;
    match (fp.hz, fp.cap()) {
        (None, _) if limit <= 0.0 => tr_for(
            loc,
            "Unavailable — no active monitor refresh rate detected (needed for Hz − 3 FPS cap)",
        )
        .to_string(),
        (None, _) => tr_fmt1(
            loc,
            "Unavailable — no active monitor refresh rate detected (custom {0} FPS cap in config)",
            &limit.to_string(),
        ),
    (Some(hz), Some(cap)) if fp.on() => tr_fmt2(
            loc,
            "Active: {0} Hz display → {1} FPS cap + Smooth VSync (hot reload)",
            &hz.to_string(),
            &cap.to_string(),
        ),
        _ if limit <= 0.0 => tr_for(loc, "Off — no FPS cap (fps_limit=0)").to_string(),
        (_, Some(cap)) => tr_fmt2(
            loc,
            "Off — custom cap {0} FPS set; toggle on for {1} FPS",
            &limit.to_string(),
            &cap.to_string(),
        ),
        _ => tr_fmt1(loc, "Off — custom cap {0} FPS set", &limit.to_string()),
    }
}

pub fn tr_mixed_hz_badge(loc: &str, rates_summary: &str, fast_name: &str, fast_hz: &str) -> String {
    tr_fmt3(
        loc,
        "Mixed refresh rates detected: {0} — Sync pinned to {1} ({2})",
        rates_summary,
        fast_name,
        fast_hz,
    )
}

pub fn tr_mixed_hz_disabled_badge(loc: &str, rates_summary: &str, fast_desc: &str) -> String {
    tr_fmt2(
        loc,
        "Mixed refresh rates detected: {0} — Sync pinning disabled (fastest: {1})",
        rates_summary,
        fast_desc,
    )
}

pub fn tr_mixed_hz_synced_badge(loc: &str, rates_summary: &str) -> String {
    tr_fmt1(
        loc,
        "Synchronized refresh rates ({0}) — no mixed-Hz lock.",
        rates_summary,
    )
}

pub fn tr_mixed_hz_single_summary<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if let Some(inner) = raw
        .strip_prefix("Single active display (")
        .and_then(|s| s.strip_suffix(") — no mixed-Hz lock."))
    {
        return Cow::Owned(tr_fmt1(loc, "Single active display ({0}) — no mixed-Hz lock.", inner));
    }
    Cow::Borrowed(raw)
}

pub fn tr_mixed_hz_sync_target<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if let Some(target) = raw.strip_suffix(" via active __GL_SYNC_DISPLAY_DEVICE") {
        return Cow::Owned(tr_fmt1(loc, "{0} via active __GL_SYNC_DISPLAY_DEVICE", target));
    }
    if raw.contains("applies on launch / next login") {
        let s = rep_wrap(raw.to_string(), loc, " ", "via", " ");
        let s = rep_exact(s, loc, "(applies on launch / next login)");
        return Cow::Owned(s);
    }
    if let Some(rest) = raw.strip_prefix("Unpinned (driver default; recommend ") {
        let rec = rest.strip_suffix(')').unwrap_or(rest);
        return Cow::Owned(tr_fmt1(loc, "Unpinned (driver default; recommend {0})", rec));
    }
    if raw.ends_with(", driver default)") {
        return Cow::Owned(rep_wrap(raw.to_string(), loc, ", ", "driver default", ")"));
    }
    Cow::Borrowed(raw)
}

pub fn tr_mixed_dpi_summary<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if let Some(rest) = raw.strip_prefix("Displays match cleanly (scale ") {
        let inner = rest.strip_suffix(").").or_else(|| rest.strip_suffix(')')).unwrap_or(rest);
        let tail = if rest.ends_with(").") { "." } else { "" };
        return Cow::Owned(format!(
            "{}{tail}",
            tr_fmt1(loc, "Displays match cleanly (scale {0})", inner)
        ));
    }
    let mut s = raw.to_string();
    s = rep_wrap(s, loc, "", "Mixed resolutions", " (");
    s = rep_wrap(s, loc, " ", "on primary vs", " ");
    s = rep_wrap(s, loc, "", "Secondary", " ");
    s = rep_wrap(s, loc, " ", "sits at", " ");
    s = rep_wrap(s, loc, " ", "with native 1×1 scale.", "");
    s = rep_wrap(s, loc, " ", "can be scaled", " ");
    s = rep_wrap(
        s,
        loc,
        " ",
        "so windows keep uniform size across monitors.",
        "",
    );
    Cow::Owned(s)
}

// ---------------------------------------------------------------------------
// a11y_page Helpers
// ---------------------------------------------------------------------------

pub fn tr_a11y_mode_pill(loc: &str, mode: thanksos_common_rs::a11y::ColorVisionMode) -> &'static str {
    tr_for(loc, a11y_page::mode_pill_label(mode))
}

pub fn tr_a11y_mode_short(loc: &str, mode: thanksos_common_rs::a11y::ColorVisionMode) -> &'static str {
    tr_for(loc, a11y_page::mode_short_label(mode))
}

pub fn tr_a11y_strength_preset(
    loc: &str,
    preset: thanksos_common_rs::a11y::ColorVisionStrengthPreset,
    en_lbl: &'static str,
) -> &'static str {
    use thanksos_common_rs::a11y::ColorVisionStrengthPreset;
    let canonical = match preset {
        ColorVisionStrengthPreset::Mild => "Mild 35%",
        ColorVisionStrengthPreset::Moderate => "Moderate 65%",
        ColorVisionStrengthPreset::Strong => "Strong 100%",
    };
    let res = tr_for(loc, canonical);
    if res == canonical && en_lbl != canonical {
        tr_for(loc, en_lbl)
    } else {
        res
    }
}

pub fn tr_a11y_swatch<'a>(loc: &str, name: &'a str) -> &'a str {
    if is_en(loc) {
        return name;
    }
    match name {
        "Red" => tr_for(loc, "Red"),
        "Orange" => tr_for(loc, "Orange"),
        "Yellow" => tr_for(loc, "Yellow"),
        "Green" => tr_for(loc, "Green"),
        "Cyan" => tr_for(loc, "Cyan"),
        "Blue" => tr_for(loc, "Blue"),
        other => other,
    }
}

pub fn tr_a11y_speech_rate(loc: &str, rate: i32) -> String {
    let clamped = rate.clamp(-100, 100);
    if clamped == 0 {
        tr_for(loc, "0 (Normal)").to_string()
    } else if clamped > 0 {
        format!("+{clamped}")
    } else {
        format!("{clamped}")
    }
}

pub fn format_a11y_active_aids(loc: &str, active: usize) -> String {
    tr_fmt1(loc, "{0} active", &active.to_string())
}

// ---------------------------------------------------------------------------
// USB Topology Helpers
// ---------------------------------------------------------------------------

pub fn tr_usb_verdict(loc: &str, v: Verdict) -> &'static str {
    tr_for(loc, v.label())
}

pub fn tr_usb_score(loc: &str, score: u32) -> String {
    tr_fmt1(loc, "Score {0}", &score.to_string())
}

pub fn tr_usb_controller(loc: &str, c: ControllerClass) -> &'static str {
    tr_for(loc, c.label())
}

pub fn tr_usb_bus_header(loc: &str, bus: &UsbBus) -> String {
    if is_en(loc) {
        return bus.header();
    }
    let place = match bus.class {
        ControllerClass::PcieXhci => "PCIe",
        c => tr_usb_controller(loc, c),
    };
    let spd = tr_usb_speed_label(loc, bus.speed_mbps);
    tr_fmt4(
        loc,
        "Bus {0} · {1} {2} · {3}",
        &format!("{:03}", bus.bus),
        place,
        bus.kind(),
        &spd,
    )
}

pub fn tr_usb_speed_label(loc: &str, mbps: f64) -> String {
    let raw = usb_topology::speed_label(mbps);
    if is_en(loc) {
        return raw;
    }
    if raw == "Unknown speed" {
        return tr_for(loc, "Unknown speed").to_string();
    }
    let s = rep_exact(raw, loc, "Gbps");
    rep_exact(s, loc, "Mbps")
}

pub fn tr_usb_irq_label(_loc: &str, bus: &UsbBus) -> String {
    bus.irq_label()
}

pub fn tr_usb_sibling_bus(loc: &str, buses: &[u32]) -> String {
    let list: Vec<String> = buses.iter().map(|b| format!("{b:03}")).collect();
    let joined = list.join(", ");
    tr_fmt1(loc, "same controller as Bus {0}", &joined)
}

pub fn tr_usb_dev_class(loc: &str, cls: DevClass) -> &'static str {
    tr_for(loc, cls.label())
}

pub fn tr_usb_port_place(loc: &str, d: &UsbDevice) -> String {
    if is_en(loc) {
        return format!("Port {} · {}", d.sysname, d.port_label());
    }
    let place = match d.depth {
        0 => tr_for(loc, "Direct").to_string(),
        1 => tr_for(loc, "Via Hub").to_string(),
        n => tr_fmt1(loc, "Via Hub ×{0}", &n.to_string()),
    };
    tr_fmt2(loc, "Port {0} · {1}", &d.sysname, &place)
}

pub fn tr_usb_poll_cap(loc: &str, hz: u32) -> String {
    if hz >= 8000 {
        tr_fmt1(loc, "{0} Hz capable", &hz.to_string())
    } else {
        tr_fmt1(loc, "{0} Hz", &hz.to_string())
    }
}

pub fn tr_usb_no_devices(loc: &str, advice: &str) -> String {
    let adv = tr_usb_bus_advice(loc, advice);
    tr_fmt1(loc, "No devices. {0}", &adv)
}

pub fn tr_usb_bus_advice<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

pub fn tr_usb_bus_reason<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if let Some(rest) = raw
        .strip_prefix("Root bus is only ")
        .and_then(|s| s.strip_suffix(" (no High-Speed)"))
    {
        let spd = rep_exact(rep_exact(rest.to_string(), loc, "Gbps"), loc, "Mbps");
        return Cow::Owned(tr_fmt1(loc, "Root bus is only {0} (no High-Speed)", &spd));
    }
    if let Some(name) = raw.strip_suffix(" is behind an external hub") {
        return Cow::Owned(tr_fmt1(loc, "{0} is behind an external hub", name));
    }
    if let Some(before_cap) = raw.strip_suffix(" (caps polling at 1000 Hz)") {
        if let Some((name, spd)) = before_cap.split_once(" runs at ") {
            let spd_tr = rep_exact(spd.to_string(), loc, "Mbps");
            return Cow::Owned(tr_fmt2(
                loc,
                "{0} runs at {1} (caps polling at 1000 Hz)",
                name,
                &spd_tr,
            ));
        }
    }
    if let Some(name) = raw.strip_suffix(" has USB autosuspend on (power/control = auto)") {
        return Cow::Owned(tr_fmt1(
            loc,
            "{0} has USB autosuspend on (power/control = auto)",
            name,
        ));
    }
    if let Some(rest) = raw.strip_prefix("Shares the controller with ") {
        let mut tr = rest.to_string();
        tr = rep_wrap(tr, loc, "(", "USB Audio", ")");
        tr = rep_wrap(tr, loc, "(", "Webcam/Video", ")");
        tr = rep_wrap(tr, loc, "(", "Storage", ")");
        tr = rep_wrap(tr, loc, "(", "Hub", ")");
        return Cow::Owned(tr_fmt1(loc, "Shares the controller with {0}", &tr));
    }
    Cow::Borrowed(raw)
}

pub fn tr_usb_tip(loc: &str, topo: &UsbTopology) -> Option<String> {
    let raw = topo.tip.as_deref()?;
    if is_en(loc) {
        return Some(raw.to_string());
    }
    // Format from usb_topology.rs:
    // "Esport tip: {name}{rate} sits on Bus {bus} ({spd}). Move it to a port on Bus {to_bus} ({ctrl} {gen}, {to_spd}) for the lowest jitter."
    if let Some(rest) = raw.strip_prefix("Esport tip: ") {
        let mut s = rest.to_string();
        s = rep_wrap(s, loc, " ", "sits on Bus", " ");
        s = rep_wrap(s, loc, "", "Move it to a port on Bus", " ");
        s = rep_wrap(s, loc, " ", "for the lowest jitter.", "");
        s = rep_exact(s, loc, "CPU-Direct");
        s = rep_exact(s, loc, "Chipset");
        s = rep_exact(s, loc, "Integrated");
        s = rep_wrap(s, loc, ", ", "empty", ")");
        s = rep_wrap(s, loc, ", ", "clean", ")");
        s = rep_exact(s, loc, "SHARED BUS");
        s = rep_exact(s, loc, "BOTTLENECK");
        s = rep_exact(s, loc, "CLEAN DIRECT");
        s = rep_exact(s, loc, "Gbps");
        s = rep_exact(s, loc, "Mbps");
        s = rep_wrap(s, loc, " ", "Hz", "");
        return Some(tr_fmt1(loc, "Esport tip: {0}", &s));
    }
    Some(raw.to_string())
}

// ---------------------------------------------------------------------------
// Mouse Properties & Esports Pro Helpers
// ---------------------------------------------------------------------------

pub fn format_dclick_status(loc: &str, ms: i64, open: bool) -> String {
    let state = tr_for(loc, if open { "open" } else { "closed" });
    tr_fmt2(loc, "{0} ms  (folder: {1})", &ms.to_string(), state)
}

pub fn tr_cursor_size_label(loc: &str, size: u32) -> String {
    match size {
        24 => tr_for(loc, "24 px (small)").to_string(),
        32 => tr_for(loc, "32 px (standard)").to_string(),
        48 => tr_for(loc, "48 px (large)").to_string(),
        64 => tr_for(loc, "64 px (extra large)").to_string(),
        96 => tr_for(loc, "96 px (huge)").to_string(),
        n => tr_px(loc, n),
    }
}

pub fn tr_px(loc: &str, px: u32) -> String {
    tr_fmt1(loc, "{0} px", &px.to_string())
}

pub fn tr_mp_theme_not_installed(loc: &str, theme: &str) -> String {
    tr_fmt1(loc, "{0} (not installed)", theme)
}

pub fn tr_mp_role_label(loc: &str, role: &'static str, has_img: bool) -> String {
    let r = tr_for(loc, role);
    if has_img {
        r.to_string()
    } else {
        tr_fmt1(loc, "{0}  (not in scheme)", r)
    }
}

pub fn format_mp_speed_desc(loc: &str, spd: f64, notch: i64, adaptive: bool) -> String {
    let desc = tr_for(
        loc,
        if adaptive {
            "Adaptive acceleration (libinput)"
        } else {
            "Flat profile (no pointer acceleration)"
        },
    );
    tr_fmt3(
        loc,
        "Speed {0} ({1}/11), {2}",
        &format!("{spd:+.1}"),
        &notch.to_string(),
        desc,
    )
}

pub fn tr_accel_profile_label(loc: &str, adaptive: bool) -> &'static str {
    tr_for(loc, accel_profile_label(adaptive))
}

pub fn tr_esports_profile_rows(
    loc: &str,
    v: &MousePropsValues,
    caps: &MousePropsCapabilities,
) -> [(&'static str, String); 3] {
    if is_en(loc) {
        return crate::mouseprops::esports_profile_rows(v, caps);
    }
    let notch = v.speed_notch.clamp(1, crate::sys_backends::MOUSE_NOTCHES);
    let speed = crate::sys_backends::notch_to_speed(notch);
    let wheel_lbl = if caps.scroll_ok && v.scroll_enabled {
        let n = v.scroll_lines.clamp(WHEEL_MIN, WHEEL_MAX);
        tr_fmt1(loc, "{0} lines / notch", &n.to_string())
    } else {
        tr_for(loc, "Application default (wheel scaling off)").to_string()
    };
    [
        (
            tr_for(loc, "Acceleration profile:"),
            tr_accel_profile_label(loc, v.adaptive_profile).to_string(),
        ),
        (
            tr_for(loc, "Raw libinput speed:"),
            tr_fmt3(
                loc,
                "{0} (notch {1}/{2})",
                &format!("{speed:+.2}"),
                &notch.to_string(),
                &crate::sys_backends::MOUSE_NOTCHES.to_string(),
            ),
        ),
        (tr_for(loc, "Wheel rate:"), wheel_lbl),
    ]
}

pub fn tr_mp_wheel_summary(
    loc: &str,
    v: &MousePropsValues,
    caps: &MousePropsCapabilities,
) -> String {
    let rate = if caps.scroll_ok && v.scroll_enabled {
        let n = v.scroll_lines.clamp(WHEEL_MIN, WHEEL_MAX);
        let tpl = if n == 1 { "{0} line / notch" } else { "{0} lines / notch" };
        tr_fmt1(loc, tpl, &n.to_string())
    } else {
        tr_for(loc, "Application default (wheel scaling off)").to_string()
    };
    tr_fmt1(loc, "Scrolling: {0}", &rate)
}

pub fn tr_mp_pointer_scheme_summary(loc: &str, v: &MousePropsValues) -> String {
    let theme = if v.cursor_theme.is_empty() {
        tr_for(loc, "Default")
    } else {
        v.cursor_theme.as_str()
    };
    let size_s = tr_px(loc, v.cursor_size);
    tr_fmt2(loc, "Pointer scheme: {0} · {1}", theme, &size_s)
}

pub fn tr_mp_latency_note(loc: &str) -> &'static str {
    tr_for(loc, CURSOR_LATENCY_NOTE)
}

pub fn format_mp_wheel_range(loc: &str) -> String {
    tr_fmt2(
        loc,
        "({0}..{1} lines per notch)",
        &WHEEL_MIN.to_string(),
        &WHEEL_MAX.to_string(),
    )
}

pub fn format_mp_wheel_helper_note(loc: &str, scroll_status: &str) -> String {
    if scroll_status.is_empty() {
        tr_for(
            loc,
            "Configured via thanksos-scroll (per-application rules remain unchanged).",
        )
        .to_string()
    } else {
        let st = tr_scroll_status(loc, scroll_status);
        tr_fmt1(loc, "Wheel helper: {0}.", &st)
    }
}

pub fn tr_mp_dev_location(loc: &str, node: &str, id: &str) -> String {
    let n = if node == "unknown" { tr_for(loc, "unknown") } else { node };
    format!("{n} (ID {id})")
}

pub fn tr_mp_dev_props<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    if is_en(loc) {
        return Cow::Borrowed(raw);
    }
    if raw == "Kernel input device (/sys/class/input)" {
        return Cow::Borrowed(tr_for(loc, "Kernel input device (/sys/class/input)"));
    }
    let mut s = raw.to_string();
    s = rep_wrap(s, loc, "", "Speed", ": ");
    s = rep_exact(s, loc, "Profile: Adaptive");
    s = rep_exact(s, loc, "Profile: Flat");
    s = rep_exact(s, loc, "Left-handed: Yes");
    s = rep_exact(s, loc, "Left-handed: No");
    s = rep_exact(s, loc, "Standard pointer");
    Cow::Owned(s)
}

pub fn tr_esports_hz(loc: &str, hz: f64) -> String {
    let num = if hz <= 0.0 {
        "0".to_string()
    } else if hz >= 995.0 {
        format!("{}", hz.round() as i64)
    } else {
        format!("{hz:.0}")
    };
    tr_fmt1(loc, "{0} Hz", &num)
}

pub fn tr_esports_hz_u32(loc: &str, hz: u32) -> String {
    tr_fmt1(loc, "{0} Hz", &hz.to_string())
}

/// Milliseconds with three decimals below 1 ms (8000 Hz polls every 0.125 ms), two above.
fn esports_ms_text(ms: f64) -> String {
    if ms < 1.0 {
        format!("{ms:.3}")
    } else {
        format!("{ms:.2}")
    }
}

pub fn tr_esports_ms(loc: &str, ms: f64) -> String {
    tr_fmt1(loc, "{0} ms", &esports_ms_text(ms))
}

pub fn tr_esports_target_ms(loc: &str, tier_hz: u32) -> String {
    let ms = 1000.0 / f64::from(tier_hz);
    tr_fmt2(loc, "target {0} ms ({1} Hz)", &esports_ms_text(ms), &tier_hz.to_string())
}

pub fn tr_esports_verdict(loc: &str, v: &FlatVerdict) -> String {
    if is_en(loc) {
        return v.label();
    }
    match *v {
        FlatVerdict::Collecting { slow, fast } => {
            let need = crate::mouseprops::mouse_esports::FLAT_MIN_SAMPLES.to_string();
            tr_fmt3(
                loc,
                "COLLECTING: slow {0}/{2} · fast {1}/{2} (smooth & flick moves)",
                &slow.to_string(),
                &fast.to_string(),
                &need,
            )
        }
        FlatVerdict::Verified { .. } => {
            tr_for(loc, "VERIFIED 1:1 FLAT — ZERO ACCEL").to_string()
        }
        FlatVerdict::Accel { ratio } => {
            tr_fmt1(loc, "ACCELERATION DETECTED (Fast/Slow = {0}x)", &format!("{ratio:.2}"))
        }
        FlatVerdict::Scaled { gain } => {
            tr_fmt1(loc, "SPEED SCALED (Gain = {0}x)", &format!("{gain:.2}"))
        }
    }
}

pub fn format_esports_probe_error(loc: &str, err: &str) -> String {
    tr_fmt1(loc, "Live test unavailable: {0}", err)
}

pub fn tr_esports_bus_label(loc: &str, raw: &str) -> String {
    if is_en(loc) {
        return raw.to_string();
    }
    let mut s = raw.to_string();
    s = rep_exact(s, loc, "Unknown bus speed");
    s = rep_exact(s, loc, "Mbps");
    s = rep_exact(s, loc, "capped at 1000 Hz");
    s = rep_exact(s, loc, "capped at 125 Hz");
    rep_exact(s, loc, "Unknown speed")
}

pub fn format_esports_device(loc: &str, name: &str, vid_pid: &str, extra: usize) -> String {
    let more = if extra > 0 {
        format!("  ({})", tr_fmt1(loc, "+{0} more", &extra.to_string()))
    } else {
        String::new()
    };
    format!("{name} · {vid_pid}{more}")
}

pub fn format_esports_accel_scaled(loc: &str, flat: usize, devs: usize, speed: f64) -> String {
    tr_fmt3(
        loc,
        "Adaptive / Scaled ({0}/{1} flat, speed {2})",
        &flat.to_string(),
        &devs.to_string(),
        &format!("{speed:.2}"),
    )
}

pub fn format_esports_autosuspend(loc: &str, other: &str) -> String {
    tr_fmt1(
        loc,
        "Autosuspend ({0} — may micro-stutter wireless receivers)",
        other,
    )
}

pub fn format_esports_hidraw(loc: &str, h: HidrawAccess) -> &'static str {
    match h {
        HidrawAccess::Ready => tr_for(loc, "WebHID / Wine Ready (hidraw read/write)"),
        HidrawAccess::Partial { .. } => tr_for(loc, "Partial hidraw"),
        HidrawAccess::Denied => tr_for(loc, "No hidraw uaccess (configurators cannot connect)"),
        HidrawAccess::NoNodes => tr_for(loc, "No hidraw node for this device"),
    }
}

pub fn format_esports_hidraw_string(loc: &str, h: HidrawAccess) -> String {
    match h {
        HidrawAccess::Partial { ok, total } => {
            tr_fmt2(loc, "Partial hidraw access ({0}/{1})", &ok.to_string(), &total.to_string())
        }
        other => format_esports_hidraw(loc, other).to_string(),
    }
}

pub fn tr_pointer_note<'a>(loc: &str, raw: &'a str) -> Cow<'a, str> {
    tr_dyn_for(loc, raw)
}

// ---------------------------------------------------------------------------
// Backend Status / Result Message Translation (preserves backend tests!)
// ---------------------------------------------------------------------------

/// Return `true` if a status banner/message represents an error or failure in any supported locale.
pub fn status_is_error(msg: &str) -> bool {
    let m = msg.to_lowercase();
    let cur = i18n::current_locale();
    let tr_err_prefix = |en: &'static str| {
        let t = tr_for(cur, en).to_lowercase();
        !t.is_empty() && m.starts_with(&t)
    };
    m.starts_with("failed")
        || m.starts_with("could not")
        || m.starts_with("cannot")
        || m.starts_with("unknown")
        || tr_err_prefix("Could not")
        || tr_err_prefix("Not everything applied:")
        || tr_err_prefix("Error")
        || m.contains("error")
        || m.contains("refused")
        || m.contains("failed")
        || m.contains("could not")
        || m.contains("couldn't")
        || m.contains("not saved")
        || m.contains("unavailable")
        || m.contains("not a valid")
        || m.contains("invalid")
        || m.contains("not installed")
        || m.contains("denied")
        || m.contains("not permitted")
        || m.contains("unsupported")
}

/// A "Use HDR" capability line (`MON: Supported (HDR10 / PQ · 427 nits)`) in `loc`.
pub fn tr_hdr_capability(loc: &str, line: &str) -> String {
    let mut s = line.to_string();
    for en in [
        "No display information (EDID) found",
        "Not supported by this display",
        "no HDR10 for games",
        "HLG only",
        "Supported",
        "nits",
        "10-bit",
        "12-bit",
    ] {
        s = rep_exact(s, loc, en);
    }
    s
}

/// "The package manager stopped with exit code N." inside `s`, with the code kept.
fn tr_exit_code(s: String, loc: &str) -> String {
    const HEAD: &str = "The package manager stopped with exit code ";
    let Some(at) = s.find(HEAD) else { return s };
    let tail = &s[at + HEAD.len()..];
    let digits = tail.bytes().take_while(|b| b.is_ascii_digit() || *b == b'-').count();
    if digits == 0 || !tail[digits..].starts_with('.') {
        return s;
    }
    let line = tr_fmt1(loc, "The package manager stopped with exit code {0}.", &tail[..digits]);
    format!("{}{line}{}", &s[..at], &tail[digits + 1..])
}

/// A RandR summary line from the display card (`DP-0: Connected`, `DP-0: 1920x1080 @ 144 Hz`) in `loc`.
pub fn tr_randr_line(loc: &str, line: &str) -> String {
    if let Some(name) = line.strip_suffix(": Connected") {
        return format!("{name}: {}", tr_for(loc, "Connected"));
    }
    if let Some(head) = line.strip_suffix(" Hz") {
        return format!("{head} {}", tr_for(loc, "Hz"));
    }
    tr_dyn_for(loc, line).into_owned()
}

/// Translate runtime status/toast/error messages returned by backend helpers into `loc`.
pub fn translate_backend_message<'a>(loc: &str, msg: &'a str) -> Cow<'a, str> {
    if is_en(loc) || msg.is_empty() {
        return Cow::Borrowed(msg);
    }
    let exact = tr_dyn_for(loc, msg);
    if matches!(exact, Cow::Owned(_)) || !std::ptr::eq(exact.as_ref().as_ptr(), msg.as_ptr()) {
        return exact;
    }

    // Dynamic message templates
    if msg.starts_with("Dry-run:") || msg.starts_with("Dry run:") {
        let mut s = msg.to_string();
        s = rep_exact(s, loc, "Dry-run:");
        s = rep_exact(s, loc, "Dry run:");
        s = rep_wrap(s, loc, "", "would save active language", " ");
        s = rep_wrap(s, loc, "", "would ask the package helper to install", " ");
        s = rep_wrap(s, loc, "", "would write", " ");
        s = rep_wrap(s, loc, "", "would open", " ");
        s = rep_wrap(s, loc, "", "would run", " ");
        s = rep_wrap(s, loc, "", "would call", " ");
        s = rep_wrap(s, loc, "", "would set", " ");
        s = rep_wrap(s, loc, "", "would save", " ");
        s = rep_exact(s, loc, "blocked writing Proton frame cap outside test sandbox.");
        s = rep_wrap(s, loc, "", "blocked", " ");
        s = rep_exact(s, loc, "in automation/sandbox session.");
        return Cow::Owned(s);
    }

    let mut s = msg.to_string();
    s = rep_wrap(s, loc, "", "Display language applied:", " ");
    s = rep_exact(s, loc, "Restart shell apps for full effect.");
    s = rep_exact(
        s,
        loc,
        "Settings will flip live; restart other shell apps for full effect.",
    );
    s = rep_wrap(s, loc, "", "Window frames colour set to", " ");
    s = rep_wrap(s, loc, "", "Taskbar tint set to", " ");
    s = rep_wrap(s, loc, "", "Live Wallpaper set to", " ");
    s = rep_wrap(s, loc, "", "Modern Color Palette set to", " ");
    s = rep_exact(s, loc, "Proton frame cap disabled (0 fps).");
    s = rep_wrap(s, loc, "", "Proton frame cap set to", " ");
    s = rep_wrap(s, loc, " ", "fps (applies at next login).", "");
    s = rep_wrap(s, loc, "", "Pinned GPU sync to fastest display", " (");
    s = rep_wrap(
        s,
        loc,
        "",
        "Disabled fastest-display GPU sync pin and removed",
        " ",
    );
    s = rep_wrap(s, loc, "", "Color filter set to", " ");
    s = rep_wrap(s, loc, "", "Color filter strength set to", " ");
    s = rep_wrap(s, loc, "", "Speech rate set to", " ");
    s = rep_wrap(s, loc, "", "Opened installer for Orca screen reader", " (");
    s = rep_wrap(s, loc, "", "Downloading the Orca screen reader:", " ");
    s = rep_wrap(s, loc, "", "Installing the Orca screen reader:", " ");
    s = rep_wrap(s, loc, "", "Could not install the Orca screen reader:", " ");
    s = rep_wrap(s, loc, "", "Downloading the language pack:", " ");
    s = rep_wrap(s, loc, "", "Installing the language pack:", " ");
    s = rep_wrap(s, loc, "", "Could not install the language pack:", " ");
    s = rep_exact(s, loc, "Language pack installed.");
    s = rep_exact(s, loc, "The package helper stopped answering.");
    for en in [
        "The installation was cancelled.",
        "The package manager failed.",
        "No package to install.",
        "The package helper gave an unreadable answer.",
        "The package helper (thanksos-helperd) is not installed, so packages cannot be installed from here.",
        "The system bus connection closed.",
    ] {
        s = rep_exact(s, loc, en);
    }
    s = tr_exit_code(s, loc);
    // Display mode and per-monitor scale results (before the generic "Could not" below).
    s = rep_wrap(s, loc, "", "Scales not saved:", " ");
    s = rep_wrap(s, loc, "", "Display settings not saved:", " ");
    s = rep_wrap(s, loc, "", "The previous display settings could not be restored:", " ");
    s = rep_wrap(s, loc, "", "Could not apply the display settings:", " ");
    s = rep_wrap(s, loc, ": ", "the main display is never scaled.", "");
    s = rep_wrap(s, loc, ": ", "the way back would scale the main display; nothing changed.", "");
    s = rep_wrap(s, loc, ": ", "invalid mode or scale", "");
    s = rep_wrap(s, loc, "", "Opened installer for", " ");
    s = rep_exact(s, loc, "Sign out and back in after install to activate Fcitx5.");
    s = rep_wrap(s, loc, "", "Not everything applied:", " ");
    s = rep_wrap(s, loc, "", "Could not", " ");
    s = rep_wrap(s, loc, "", "could not", " ");
    s = rep_wrap(s, loc, "", "Link verified:", " ");
    s = rep_wrap(s, loc, "", "Link probe:", " ");
    s = rep_wrap(s, loc, "", "Link status:", " ");
    s = rep_wrap(s, loc, "", "Display link check:", " ");
    s = rep_wrap(s, loc, "", "Display link status:", " ");
    s = rep_exact(
        s,
        loc,
        "Live HDMI cable register telemetry isn't exposed on this connector.",
    );
    s = rep_wrap(s, loc, "", "Smooth gaming is on:", " ");
    s = rep_wrap(s, loc, " ", "FPS cap with VSync. Running games follow at once.", "");
    s = rep_wrap(s, loc, "", "PowerMizer set to", " ");
    s = rep_wrap(s, loc, "", "GPU clocks applied —", " ");
    s = rep_wrap(s, loc, "", "CPU clocks applied —", " ");
    s = rep_wrap(s, loc, "", "GPU power limit set to", " ");
    s = rep_wrap(s, loc, "", "Variable refresh rate turned", " ");
    s = rep_wrap(s, loc, "", "Colour space set to", " ");
    s = rep_wrap(s, loc, "", "Colour range set to", " ");
    s = rep_wrap(s, loc, "", "Bit depth / dithering set to", " ");
    s = rep_wrap(s, loc, "", "Max bit depth set to", " ");
    s = rep_wrap(s, loc, "", "Default app set to", " ");
    s = rep_wrap(s, loc, "", "Default apps locked", " (");
    s = rep_wrap(s, loc, " ", "file types).", "");
    s = rep_wrap(s, loc, "", "Brightness set to", " ");
    s = rep_wrap(s, loc, "", "Power profile set to", " ");
    s = rep_wrap(s, loc, "", "Charge limit set to", " ");
    s = rep_wrap(s, loc, "", "CPU mitigations set to", " ");
    s = rep_wrap(s, loc, " ", "for next reboot.", "");
    s = rep_wrap(s, loc, "", "Automatic updates turned", " ");
    s = rep_wrap(s, loc, "", "Cursor speed set to", " ");
    s = rep_wrap(s, loc, "", "Primary button set to", " ");
    s = rep_wrap(s, loc, "", "Middle-click paste", " ");
    s = rep_wrap(s, loc, "", "Wheel scaling", " ");
    s = rep_wrap(s, loc, "", "Pointer scheme set to", " ");
    s = rep_wrap(s, loc, "", "Double-click interval set to", " ");
    s = rep_wrap(s, loc, "", "Pure flat 1:1 applied.", " ");
    s = rep_wrap(s, loc, "", "Automatic sign-in turned on for", " ");
    s = rep_exact(s, loc, "Automatic sign-in turned off.");
    s = rep_wrap(s, loc, "", "Regional format locale set to", " ");
    s = rep_wrap(s, loc, "", "Time zone set to", " ");
    s = rep_wrap(s, loc, "", "Hardware clock set to", " ");
    s = rep_wrap(s, loc, "", "Notifications for", " ");
    s = rep_wrap(s, loc, "", "GPU performance level set to", " ");
    s = rep_exact(s, loc, "Protanopia (Red-Weak)");
    s = rep_exact(s, loc, "Deuteranopia (Green-Weak)");
    s = rep_exact(s, loc, "Tritanopia (Blue-Yellow)");
    s = rep_exact(s, loc, "Grayscale");
    s = rep_exact(s, loc, "Off (No filter)");
    s = rep_wrap(s, loc, "", "Sync to VBlank set to", " ");
    s = rep_wrap(s, loc, "", "Allow Flipping set to", " ");
    s = rep_exact(s, loc, "Variable refresh rate (Adaptive-Sync / VRR)");
    s = rep_exact(s, loc, "Screen Reader announcements");
    s = rep_exact(s, loc, "Screen reader announcements");
    s = rep_exact(s, loc, "AT-SPI2 Accessibility Bridge");
    s = rep_exact(s, loc, "AT-SPI2 bridge");
    s = rep_exact(s, loc, "High Contrast Mode");
    s = rep_exact(s, loc, "High contrast mode");
    s = rep_exact(s, loc, "Always Show Keyboard Focus Rings");
    s = rep_exact(s, loc, "Always show keyboard focus rings");
    s = rep_exact(s, loc, "Reduce Motion");
    s = rep_exact(s, loc, "Reduce motion");
    s = rep_wrap(s, loc, " ", "turned on.", "");
    s = rep_wrap(s, loc, " ", "turned off.", "");
    s = rep_wrap(s, loc, " ", "set to On.", "");
    s = rep_wrap(s, loc, " ", "set to Off.", "");
    s = rep_exact(s, loc, "MHz");
    s = rep_wrap(s, loc, " ", "W", "");
    s = rep_wrap(s, loc, " ", "px", "");
    s = rep_wrap(s, loc, " ", "ms", "");
    s = rep_exact(s, loc, "Apps that are not per-monitor yet resize after you sign out.");
    s = rep_exact(s, loc, "Sign out and back in to resize apps that are open.");
    if let Some(rest) = s.strip_prefix("Applied ") {
        let mut formatted = rest.to_string();
        formatted = rep_wrap(formatted, loc, ", ", "but not saved:", " ");
        formatted = rep_wrap(formatted, loc, " ", "at", " ");
        formatted = rep_wrap(formatted, loc, " ", "on", " ");
        formatted = rep_wrap(formatted, loc, " ", "Hz", "");
        return Cow::Owned(tr_fmt1(loc, "Applied {0}", &formatted));
    }
    Cow::Owned(s)
}

#[cfg(test)]
#[path = "../tests/unit/src/l10n__tests.rs"]
mod tests;
