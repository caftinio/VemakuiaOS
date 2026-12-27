//! Built-in `Personalization` dialog for `thanksos-desktop-rs`.
//!
//! Styled with the official ThanksOS **C6 — Titanium Neon** (Code C Shapes) design
//! system via `thanksos_common_rs::modern_ui` at 100–200% HiDPI in both Dark and Light themes
//! (`840×620` Fitts's-law landscape studio, single-column fallback below `700` logical px):
//! - Tab 1 (`Themes`): Curated 1-click Themes Gallery (`All (10)` | `Signature` | `Cozy Warm` |
//!   `Soft Pastel` | `Dark` | `Classic`) with live miniature desktop previews, mood & `Active`
//!   badges, and instant full-shell live application.
//! - Tab 2 (`Background`): `Background & Source` (`Picture` / `Solid color` / `Slideshow` /
//!   `Live wallpaper`, scene & colour theme pills) + `Motion, Fit & Power` (speed, 5–2000 FPS
//!   cap with custom stepper/input, auto-pause toggles).
//! - Tab 3 (`Colors`):
//!   - Left card (`Appearance & Preview`, ~40%): `Appearance` (`Light` | `Dark` | `Custom` with
//!     shell/app split), `Accent colour on taskbar and title bars` toggle, and a live miniature
//!     desktop preview mirroring theme, accent, window frames, taskbar, corners & alignment.
//!   - Right card (`Color & Palette`, ~60%): unified color-picking zone with `Colour palette
//!     target` (`Accent colour` | `Window frames` | `Taskbar`), compact status readout, 37-swatch
//!     grid (`8×4` hues + full-width neutral row) immediately below, and `Custom colour...` /
//!     `Follow accent` / `Reset to default` actions right below the swatches.
//! - Tab 4 (`Layout & Style`): `Shell Layout` (`Taskbar alignment`, `Corners`, `Shell UI style`,
//!   `Start menu style`) + `Window Frames & Taskbar` (`Taskbar look`, button side/style,
//!   `Window physics`, `More color settings`).
//! - Tab 5 (`Desktop & Icons`): `Icons & Folders` (`Icon & folder style`, `Icon size`, toggles)
//!   + `Desktop System Icons` (`Desktop icon settings`, related Studio/Settings links).
//! - Sleek pinned bottom footer with right-aligned full-pill `Close` button.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::BufWriter;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::keytext::TextKeymap;
use thanksos_common_rs::config;
use thanksos_common_rs::i18n::{self, MsgKey};
use thanksos_common_rs::icon_loader::{decode_png_bytes, IconLoader, IconPixmap};
use thanksos_common_rs::ipc;
use thanksos_common_rs::modern_ui::{
    draw_card, draw_toggle_switch, fill_rounded_rect, fill_rounded_rect_alpha, mix_rgb,
    stroke_rounded_rect, ModernTokens,
};
use thanksos_common_rs::clipboard::ClipboardManager;
use thanksos_common_rs::paths::{self, XdgKind};
use thanksos_common_rs::shm_surface::{
    self, detect_scale_strict, PhysicalKeys, ShmSurface, THANKSOS_LOGO_BLUE, THANKSOS_LOGO_YELLOW,
    XK_DELETE, XK_DOWN, XK_END, XK_ESCAPE, XK_HOME, XK_LEFT, XK_RETURN, XK_RIGHT, XK_TAB, XK_UP,
};
use thanksos_common_rs::text::{FontRole, TextEngine, TextMode};
use thanksos_common_rs::theme::{self, FontSmoothing, ThemeMode, UiStyle, COLOR_SWATCHES, DEFAULT_ACCENT};
use thanksos_common_rs::themes_gallery::{
    self, all_themes, CustomTheme, ThemeCategory, ThemePreset, WallpaperPresetHint,
};
use thanksos_common_rs::wheel::WheelCoalescer;
use thanksos_common_rs::window_geom;
use thanksos_common_rs::window_icon;
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use serde_json::{json, Map, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, EventMask, PropMode, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

const XK_BACKSPACE: u32 = 0xff08;
const XK_KP_ENTER: u32 = 0xff8d;
const XK_KP_HOME: u32 = 0xff95;
const XK_KP_LEFT: u32 = 0xff96;
const XK_KP_RIGHT: u32 = 0xff98;
const XK_KP_END: u32 = 0xff9c;
const XK_KP_DELETE: u32 = 0xff9f;

/// Reusable caret + selection + multi-click + drag state for Personalization single-line inputs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextFieldCursor {
    pub cursor: usize,
    pub sel_anchor: usize,
    pub dragging: bool,
    click_streak: Option<(std::time::Instant, usize, u8)>,
}

fn tf_is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn tf_char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices()
        .nth(ci)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

pub fn text_field_word_bounds(s: &str, ci: usize) -> (usize, usize) {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if n == 0 {
        return (0, 0);
    }
    let idx = ci.min(n - 1);
    let target = tf_is_word_char(chars[idx]);
    let mut start = idx;
    while start > 0 && tf_is_word_char(chars[start - 1]) == target {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < n && tf_is_word_char(chars[end]) == target {
        end += 1;
    }
    (start, end)
}

fn tf_word_left(s: &str, ci: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut p = ci.min(chars.len());
    while p > 0 && !tf_is_word_char(chars[p - 1]) {
        p -= 1;
    }
    while p > 0 && tf_is_word_char(chars[p - 1]) {
        p -= 1;
    }
    p
}

fn tf_word_right(s: &str, ci: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut p = ci.min(n);
    while p < n && tf_is_word_char(chars[p]) {
        p += 1;
    }
    while p < n && !tf_is_word_char(chars[p]) {
        p += 1;
    }
    p
}

impl TextFieldCursor {
    pub fn at_end(s: &str) -> Self {
        let n = s.chars().count();
        Self {
            cursor: n,
            sel_anchor: n,
            dragging: false,
            click_streak: None,
        }
    }

    pub fn sel_range(&self, s: &str) -> (usize, usize) {
        let n = s.chars().count();
        let a = self.sel_anchor.min(n);
        let b = self.cursor.min(n);
        if a <= b { (a, b) } else { (b, a) }
    }

    pub fn has_selection(&self, s: &str) -> bool {
        let (a, b) = self.sel_range(s);
        a < b
    }

    pub fn selected_text<'a>(&self, s: &'a str) -> &'a str {
        let (a, b) = self.sel_range(s);
        if a >= b {
            return "";
        }
        &s[tf_char_to_byte(s, a)..tf_char_to_byte(s, b)]
    }

    pub fn select_all(&mut self, s: &str) {
        self.sel_anchor = 0;
        self.cursor = s.chars().count();
    }

    pub fn set_end(&mut self, s: &str) {
        let n = s.chars().count();
        self.cursor = n;
        self.sel_anchor = n;
        self.dragging = false;
    }

    /// 1st click: caret / Shift+extend + arm drag; 2nd click: word select; 3rd click: select all.
    pub fn click_at(&mut self, s: &str, ci: usize, shift: bool, now: std::time::Instant) {
        let clamped = ci.min(s.chars().count());
        let count = match self.click_streak {
            Some((ts, prev_ci, prev_cnt))
                if !shift
                    && now.duration_since(ts) <= Duration::from_millis(420)
                    && prev_ci.abs_diff(clamped) <= 1 =>
            {
                if prev_cnt >= 3 { 1 } else { prev_cnt + 1 }
            }
            _ => 1,
        };
        self.click_streak = Some((now, clamped, count));
        match count {
            2 => {
                let (wa, wb) = text_field_word_bounds(s, clamped);
                self.sel_anchor = wa;
                self.cursor = wb;
                self.dragging = false;
            }
            3 => {
                self.select_all(s);
                self.dragging = false;
            }
            _ => {
                self.cursor = clamped;
                if !shift {
                    self.sel_anchor = clamped;
                }
                self.dragging = true;
            }
        }
    }

    pub fn drag_to(&mut self, s: &str, ci: usize) {
        self.cursor = ci.min(s.chars().count());
    }

    pub fn move_left(&mut self, s: &str, ctrl: bool, shift: bool) {
        let n = s.chars().count();
        self.cursor = self.cursor.min(n);
        self.sel_anchor = self.sel_anchor.min(n);
        if ctrl {
            self.cursor = tf_word_left(s, self.cursor);
            if !shift {
                self.sel_anchor = self.cursor;
            }
            return;
        }
        if !shift && self.has_selection(s) {
            let (a, _) = self.sel_range(s);
            self.cursor = a;
            self.sel_anchor = a;
            return;
        }
        self.cursor = self.cursor.saturating_sub(1);
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_right(&mut self, s: &str, ctrl: bool, shift: bool) {
        let n = s.chars().count();
        self.cursor = self.cursor.min(n);
        self.sel_anchor = self.sel_anchor.min(n);
        if ctrl {
            self.cursor = tf_word_right(s, self.cursor);
            if !shift {
                self.sel_anchor = self.cursor;
            }
            return;
        }
        if !shift && self.has_selection(s) {
            let (_, b) = self.sel_range(s);
            self.cursor = b;
            self.sel_anchor = b;
            return;
        }
        self.cursor = (self.cursor + 1).min(n);
        if !shift {
            self.sel_anchor = self.cursor;
        }
    }

    pub fn move_home(&mut self, shift: bool) {
        self.cursor = 0;
        if !shift {
            self.sel_anchor = 0;
        }
    }

    pub fn move_end(&mut self, s: &str, shift: bool) {
        let n = s.chars().count();
        self.cursor = n;
        if !shift {
            self.sel_anchor = n;
        }
    }

    pub fn delete_selection(&mut self, s: &mut String) -> bool {
        let (a, b) = self.sel_range(s);
        if a >= b {
            return false;
        }
        let ba = tf_char_to_byte(s, a);
        let bb = tf_char_to_byte(s, b);
        s.replace_range(ba..bb, "");
        self.cursor = a;
        self.sel_anchor = a;
        true
    }

    pub fn insert_filtered(
        &mut self,
        s: &mut String,
        input: &str,
        max_chars: usize,
        mut map_char: impl FnMut(char) -> Option<char>,
    ) -> bool {
        let filtered: Vec<char> = input.chars().filter_map(&mut map_char).collect();
        if filtered.is_empty() {
            return false;
        }
        let (a, b) = self.sel_range(s);
        let cur_len = s.chars().count();
        let after_del = cur_len - (b - a);
        let room = max_chars.saturating_sub(after_del);
        if room == 0 {
            return false;
        }
        let take_n = filtered.len().min(room);
        if a < b {
            let ba = tf_char_to_byte(s, a);
            let bb = tf_char_to_byte(s, b);
            s.replace_range(ba..bb, "");
            self.cursor = a;
            self.sel_anchor = a;
        }
        let insert_idx = self.cursor.min(s.chars().count());
        let byte_idx = tf_char_to_byte(s, insert_idx);
        let piece: String = filtered[..take_n].iter().collect();
        s.insert_str(byte_idx, &piece);
        self.cursor = insert_idx + take_n;
        self.sel_anchor = self.cursor;
        true
    }

    pub fn backspace(&mut self, s: &mut String, ctrl: bool, min_len: usize) -> bool {
        if self.has_selection(s) {
            let (a, b) = self.sel_range(s);
            let clamped_a = a.max(min_len);
            if clamped_a < b {
                let ba = tf_char_to_byte(s, clamped_a);
                let bb = tf_char_to_byte(s, b);
                s.replace_range(ba..bb, "");
                self.cursor = clamped_a;
                self.sel_anchor = clamped_a;
                return true;
            }
            self.cursor = clamped_a;
            self.sel_anchor = clamped_a;
            return false;
        }
        let cur = self.cursor.min(s.chars().count());
        if cur <= min_len {
            return false;
        }
        let target = if ctrl {
            tf_word_left(s, cur).max(min_len)
        } else {
            cur - 1
        };
        if target >= cur {
            return false;
        }
        let ba = tf_char_to_byte(s, target);
        let bb = tf_char_to_byte(s, cur);
        s.replace_range(ba..bb, "");
        self.cursor = target;
        self.sel_anchor = target;
        true
    }

    pub fn delete_forward(&mut self, s: &mut String, ctrl: bool, min_len: usize) -> bool {
        if self.has_selection(s) {
            let (a, b) = self.sel_range(s);
            let clamped_a = a.max(min_len);
            if clamped_a < b {
                let ba = tf_char_to_byte(s, clamped_a);
                let bb = tf_char_to_byte(s, b);
                s.replace_range(ba..bb, "");
                self.cursor = clamped_a;
                self.sel_anchor = clamped_a;
                return true;
            }
            return false;
        }
        let n = s.chars().count();
        let cur = self.cursor.min(n).max(min_len);
        if cur >= n {
            return false;
        }
        let target = if ctrl { tf_word_right(s, cur) } else { cur + 1 };
        let ba = tf_char_to_byte(s, cur);
        let bb = tf_char_to_byte(s, target);
        s.replace_range(ba..bb, "");
        self.cursor = cur;
        self.sel_anchor = cur;
        true
    }

    pub fn cut_selected(&mut self, s: &mut String, min_len: usize) -> Option<String> {
        let (a, b) = self.sel_range(s);
        if a >= b {
            return None;
        }
        let sel = self.selected_text(s).to_string();
        let clamped_a = a.max(min_len);
        if clamped_a < b {
            let ba = tf_char_to_byte(s, clamped_a);
            let bb = tf_char_to_byte(s, b);
            s.replace_range(ba..bb, "");
            self.cursor = clamped_a;
            self.sel_anchor = clamped_a;
        }
        Some(sel)
    }
}

fn text_input_scroll_x(
    text: &mut TextEngine,
    val: &str,
    cursor: usize,
    font_lpx: f32,
    role: FontRole,
    inner_w: i32,
    scale: f32,
) -> i32 {
    let cb = tf_char_to_byte(val, cursor.min(val.chars().count()));
    let cur_px = text.measure_width(&val[..cb], font_lpx, scale, role);
    let pad = sp(6, scale);
    if cur_px > inner_w - pad {
        (cur_px - inner_w + pad * 2).max(0)
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn text_input_char_from_x(
    text: &mut TextEngine,
    val: &str,
    cursor: usize,
    font_lpx: f32,
    role: FontRole,
    text_x: i32,
    inner_w: i32,
    mx: i32,
    scale: f32,
) -> usize {
    let scroll_x = text_input_scroll_x(text, val, cursor, font_lpx, role, inner_w, scale);
    let rel_x = mx - text_x + scroll_x;
    if rel_x <= 0 {
        return 0;
    }
    let mut prev_w = 0;
    for (ci, (b, ch)) in val.char_indices().enumerate() {
        let end = b + ch.len_utf8();
        let w = text.measure_width(&val[..end], font_lpx, scale, role);
        let mid = prev_w + (w - prev_w) / 2;
        if rel_x < mid {
            return ci;
        }
        prev_w = w;
    }
    val.chars().count()
}

fn fps_field_text_origin(
    text: &mut TextEngine,
    num: &str,
    field_r: Rect,
    editing: bool,
    scale: f32,
) -> i32 {
    let t1 = sp(1, scale).max(1);
    let nw = text.measure_width(num, 11.5, scale, FontRole::UiBold);
    let sw = text.measure_width(" FPS", 11.5, scale, FontRole::UiRegular);
    let caret_w = if editing { t1 + sp(2, scale) } else { 0 };
    field_r.x + ((field_r.w - (nw + caret_w + sw)) / 2).max(sp(6, scale))
}

/// Exact 24 solid background swatches (8x3 grid), matching `wallpaper.py` `COLORS`.
pub const BG_COLORS: [&str; 24] = [
    "#ff8c00", "#e81123", "#d13438", "#c30052", "#bf0077", "#9a0089", "#881798", "#744da9",
    "#10893e", "#107c10", "#018574", "#2d7d9a", "#0063b1", "#6b69d6", "#8e8cd8", "#8764b8",
    "#038387", "#486860", "#525e54", "#7e735f", "#4c4a48", "#515c6b", "#4a5459", "#000000",
];

/// Exact 37 unified color palette swatches (9x4 + Pure Black) from the shared list.
pub const PALETTE_SWATCHES: [&str; 37] = COLOR_SWATCHES;

pub const WP_MODES: [(&str, &str); 2] = [
    ("picture", "Picture"),
    ("color", "Solid color"),
];

/// Localized label for a background mode key (`picture`, `color`, `slideshow`).
pub fn wp_mode_label(key: &str) -> &'static str {
    match key {
        "picture" => i18n::t(MsgKey::StaticWallpaper),
        "color" => i18n::t(MsgKey::SolidColor),
        "live" => i18n::t(MsgKey::LiveWallpaper),
        _ => i18n::tr("Slideshow"),
    }
}

/// Screensaver idle wait time presets (`screensaver.minutes`, 0 = Off).
pub const SCREENSAVER_MINUTES: [(u32, &str); 6] = [
    (0, "Off"),
    (5, "5 min"),
    (10, "10 min"),
    (20, "20 min"),
    (30, "30 min"),
    (60, "60 min"),
];

/// Screensaver scene choices (`screensaver.scene`): `"same"` or any of the 11 procedural scenes.
pub const SCREENSAVER_SCENES: [(&str, &str); 12] = [
    ("same", "Same as desktop"),
    ("solar-system", "Solar System"),
    ("aurora-silk", "Aurora Silk"),
    ("polyhedra", "Polyhedra"),
    ("midnight-rain", "Midnight Rain"),
    ("sakura-night", "Sakura Night"),
    ("twilight-comets", "Twilight Comets"),
    ("cozy-embers", "Cozy Embers"),
    ("synthwave-grid", "Synthwave Grid"),
    ("bioluminescent", "Bioluminescent"),
    ("digital-rain", "Digital Rain"),
    ("constellation", "Constellation"),
];

pub const WP_STYLES: [(&str, &str); 6] = [
    ("fill", "Fill"),
    ("fit", "Fit"),
    ("stretch", "Stretch"),
    ("tile", "Tile"),
    ("center", "Center"),
    ("span", "Span"),
];

pub const SLIDE_INTERVALS: [(u32, &str); 6] = [
    (1, "1 minute"),
    (10, "10 minutes"),
    (30, "30 minutes"),
    (60, "1 hour"),
    (360, "6 hours"),
    (1440, "1 day"),
];

pub const HUE_SHIFT_MODES: [(&str, &str); 4] = [
    ("off", "Off"),
    ("slow", "Slow"),
    ("medium", "Medium"),
    ("fast", "Fast"),
];

/// `Live wallpaper scene` pills, three exact rows of four (12 scenes). `hue-shift` animates the
/// wallpaper picture in place (see `HUE_SHIFT_MODES`); the retired `starfield` is no pill but
/// still runs when a config names it.
pub const LIVE_PRESETS: [(&str, &str); 0] = [];

/// Scene pills per row in the `Background` tab.
const LIVE_PRESETS_PER_ROW: usize = 4;

/// Localize a UI string via `i18n::tr`.
#[inline]
fn tr_personalize(raw: &'static str) -> &'static str {
    i18n::tr(raw)
}

// ---------------------------------------------------------------------------
// Lazy In-Memory 16:9 Live Scene Thumbnail Cache (zero PNG asset bloat!)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LiveThumbKey {
    scene: String,
    color: String,
    accent: [u8; 3],
    w: u32,
    h: u32,
}

struct LiveThumbCache {
    engines: crate::live_engine::LiveEngines,
    entries: HashMap<LiveThumbKey, IconPixmap>,
    order: Vec<LiveThumbKey>,
}

impl LiveThumbCache {
    fn new() -> Self {
        Self {
            engines: crate::live_engine::LiveEngines::new(),
            entries: HashMap::new(),
            order: Vec::new(),
        }
    }
}

fn live_thumb_cache() -> &'static std::sync::Mutex<LiveThumbCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<LiveThumbCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(LiveThumbCache::new()))
}

/// Hero showcase phase for each procedural scene so every gallery thumbnail looks vivid and balanced.
fn live_thumb_phase(scene: &str) -> f32 {
    match scene {
        "aurora-silk" => 12.5,
        "polyhedra" => 9.4,
        "midnight-rain" => 15.0,
        "sakura-night" => 18.0,
        "twilight-comets" => 7.6,
        "cozy-embers" => 14.0,
        "synthwave-grid" => 6.2,
        "bioluminescent" => 11.8,
        "digital-rain" => 16.5,
        "constellation" => 10.2,
        "solar-system" => 28.0,
        _ => 12.0,
    }
}

/// Render a moody, dark-cinematic 16:9 twilight preview for `Ambient Hue-Shift` matching the
/// tone of the other 11 live scenes (deep night sky + soft cyan→violet→amber horizon shift +
/// rolling dark mountain silhouettes).
fn render_hue_shift_thumb(w: u32, h: u32, live_color: &str, accent: [u8; 3]) -> IconPixmap {
    let iw = w.max(1) as usize;
    let ih = h.max(1) as usize;
    let mut rgba = vec![255u8; iw * ih * 4];
    let (ar, ag, ab) = (f32::from(accent[0]), f32::from(accent[1]), f32::from(accent[2]));
    let accent_mix = if live_color == "accent" { 0.30 } else { 0.0 };
    for y in 0..ih {
        let v = (y as f32 + 0.5) / ih as f32;
        for x in 0..iw {
            let u = (x as f32 + 0.5) / iw as f32;
            // Deep obsidian-navy night sky gradient
            let mut r = 9.0 + 10.0 * v;
            let mut g = 13.0 + 12.0 * v;
            let mut b = 26.0 + 18.0 * v;

            // Smooth horizontal ambient hue-shift ribbon near horizon (cool teal -> violet -> warm dusk amber)
            let h_band = (-((v - (0.64 - 0.04 * (u * std::f32::consts::PI).sin())) / 0.28).powi(2)).exp();
            let (tr, tg, tb) = if u < 0.5 {
                let t = u * 2.0;
                // Cool cyan-blue -> soft indigo-violet
                (
                    38.0 * (1.0 - t) + 128.0 * t,
                    148.0 * (1.0 - t) + 74.0 * t,
                    206.0 * (1.0 - t) + 188.0 * t,
                )
            } else {
                let t = (u - 0.5) * 2.0;
                // Soft indigo-violet -> warm twilight coral/amber
                (
                    128.0 * (1.0 - t) + 216.0 * t,
                    74.0 * (1.0 - t) + 118.0 * t,
                    188.0 * (1.0 - t) + 78.0 * t,
                )
            };
            let glow_k = h_band * 0.72;
            r += tr * glow_k;
            g += tg * glow_k;
            b += tb * glow_k;

            // Subtle upper atmospheric veil
            let veil = (-((v - (0.34 + 0.06 * (u * 5.0).cos())) / 0.18).powi(2)).exp() * 0.20;
            r += tr * veil;
            g += tg * veil;
            b += tb * veil;

            // Distant and foreground dark mountain silhouettes for crisp wallpaper framing
            let far_ridge = 0.69 - 0.07 * (u * 4.4 + 0.6).sin() - 0.03 * (u * 10.5).cos();
            let near_ridge = 0.80 - 0.055 * (u * 3.2 + 2.3).sin() - 0.025 * (u * 8.1 + 1.1).cos();
            if v > far_ridge {
                let depth = ((v - far_ridge) * 14.0).clamp(0.0, 1.0);
                let mr = 14.0 + tr * 0.10;
                let mg = 16.0 + tg * 0.10;
                let mb = 26.0 + tb * 0.12;
                r = r * (1.0 - depth) + mr * depth;
                g = g * (1.0 - depth) + mg * depth;
                b = b * (1.0 - depth) + mb * depth;
            }
            if v > near_ridge {
                let depth = ((v - near_ridge) * 18.0).clamp(0.0, 1.0);
                r = r * (1.0 - depth) + 9.0 * depth;
                g = g * (1.0 - depth) + 11.0 * depth;
                b = b * (1.0 - depth) + 17.0 * depth;
            }

            // Gentle vignette matching the other 11 cards
            let dx = (u - 0.5) * 1.4;
            let dy = (v - 0.5) * 1.4;
            let vig = (1.0 - 0.28 * (dx * dx + dy * dy)).clamp(0.60, 1.0);
            r *= vig;
            g *= vig;
            b *= vig;

            if accent_mix > 0.0 {
                r = r * (1.0 - accent_mix) + ar * accent_mix;
                g = g * (1.0 - accent_mix) + ag * accent_mix;
                b = b * (1.0 - accent_mix) + ab * accent_mix;
            }
            let o = (y * iw + x) * 4;
            rgba[o] = r.round().clamp(0.0, 255.0) as u8;
            rgba[o + 1] = g.round().clamp(0.0, 255.0) as u8;
            rgba[o + 2] = b.round().clamp(0.0, 255.0) as u8;
            rgba[o + 3] = 255;
        }
    }
    IconPixmap { w, h, rgba }
}

/// Borrow or lazily render a crisp 16:9 miniature preview for a live scene, cached by
/// `(scene, color_theme, accent, size)`.
fn with_live_thumb<R>(
    scene: &str,
    live_color: &str,
    accent: [u8; 3],
    w: u32,
    h: u32,
    f: impl FnOnce(&IconPixmap) -> R,
) -> R {
    let tw = w.clamp(16, 480);
    let th = h.clamp(9, 270);
    let color_key = if scene == "hue-shift" && live_color != "accent" {
        "default"
    } else {
        live_color
    };
    let accent_key = if color_key == "accent" { accent } else { [0, 0, 0] };
    let key = LiveThumbKey {
        scene: scene.to_string(),
        color: color_key.to_string(),
        accent: accent_key,
        w: tw,
        h: th,
    };
    let mut cache = live_thumb_cache().lock().unwrap_or_else(|e| e.into_inner());
    if !cache.entries.contains_key(&key) {
        let pix = if scene == "hue-shift" {
            render_hue_shift_thumb(tw, th, color_key, accent)
        } else {
            let ls = crate::live_engine::LiveScene::parse(scene, "off");
            let lc = crate::live_engine::LiveColor::parse(live_color);
            cache.engines.set_color(lc, accent);
            let mut bgra = vec![0u8; (tw * th * 4) as usize];
            let rendered = cache
                .engines
                .render_bgra(&ls, &mut bgra, tw, th, live_thumb_phase(scene));
            if rendered {
                // Convert BGRA -> RGBA in place.
                for px in bgra.as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                    px[3] = 255;
                }
                IconPixmap { w: tw, h: th, rgba: bgra }
            } else {
                render_hue_shift_thumb(tw, th, color_key, accent)
            }
        };
        if cache.order.len() >= 96 {
            let evict = cache.order.remove(0);
            cache.entries.remove(&evict);
        }
        cache.order.push(key.clone());
        cache.entries.insert(key.clone(), pix);
    }
    let pix = cache.entries.get(&key).expect("live thumb just inserted");
    f(pix)
}

/// `wallpaper.live` values of the procedural scenes (they take a `Color theme`).
pub fn is_procedural_live_scene(key: &str) -> bool {
    matches!(
        key,
        "aurora-silk"
            | "polyhedra"
            | "midnight-rain"
            | "sakura-night"
            | "twilight-comets"
            | "cozy-embers"
            | "synthwave-grid"
            | "bioluminescent"
            | "digital-rain"
            | "constellation"
            | "solar-system"
            | "starfield"
    )
}

/// One-line description under the scene pills.
fn live_scene_blurb(key: &str) -> &'static str {
    let raw = match key {
        "hue-shift" => "Ambient Hue-Shift: gently cycles the colors of your wallpaper picture.",
        "aurora-silk" => "Aurora Silk: ribbons of light; Northern Lights theme hangs real auroral curtains.",
        "polyhedra" => "Polyhedra: glowing wireframe solids turning in space.",
        "midnight-rain" => "Midnight Rain: neon bokeh and slanted rain over a wet midnight street.",
        "sakura-night" => "Sakura Night: cherry blossom petals tumbling under a full moon.",
        "twilight-comets" => "Twilight Comets: a glowing comet glides across a starry dusk sky.",
        "cozy-embers" => "Cozy Embers: warm hearth glow, rising sparks, and soft bokeh that swirl gently around your cursor.",
        "synthwave-grid" => "Synthwave Grid: sliced retro sunset sun, 4K starfield, and a glowing perspective neon grid.",
        "bioluminescent" => "Bioluminescent: deep ocean caustic rays and luminous plankton reacting to pointer motion.",
        "digital-rain" => "Digital Rain: ultra-crisp 4K cascading cipher glyphs with glowing heads and fading trails.",
        "constellation" => "Constellation: cursor-reactive neon star web with distance-faded threads and light ripple rings.",
        "solar-system" => "Solar System: all 8 spinning NASA-mapped planets plus Pluto orbiting an animated Sun.",
        "starfield" => "Starfield: a calm flight through softly twinkling stars.",
        _ => "Pick a scene to bring the desktop to life; it costs nothing while paused.",
    };
    tr_personalize(raw)
}

/// Size + FNV-1a hash of the first 64 KiB: the same picture copied under another name.
fn picture_identity(p: &Path) -> Option<(u64, u64)> {
    use std::io::Read;
    let f = File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    let mut head = Vec::with_capacity(64 * 1024);
    f.take(64 * 1024).read_to_end(&mut head).ok()?;
    let mut h: u64 = 0xcbf29ce484222325;
    for b in head {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    Some((len, h))
}

/// Existing picture files in order, each file once (same path, symlink, or identical copy), at most `max`.
fn dedup_pictures(candidates: impl IntoIterator<Item = PathBuf>, max: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_files = HashSet::new();
    for p in candidates {
        if out.len() >= max {
            break;
        }
        if !p.is_file() {
            continue;
        }
        let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if !seen_paths.insert(canon) {
            continue;
        }
        if let Some(id) = picture_identity(&p) {
            if !seen_files.insert(id) {
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// Whether `a` and `b` name the same picture file (symlinks and `..` resolved when they exist).
fn same_picture(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Animation speed pills (`wallpaper.live_speed`, multiplier of the procedural scenes' clock).
pub const LIVE_SPEEDS: [(f64, &str); 4] = [
    (0.25, "Zen (0.25\u{d7})"),
    (0.5, "Calm (0.5\u{d7})"),
    (1.0, "Normal (1\u{d7})"),
    (2.0, "Fast (2\u{d7})"),
];

/// One `Color theme` pill: config value, label, dot colour (`None` = the shell accent).
pub type LiveColorPill = (&'static str, &'static str, Option<(u8, u8, u8)>);

/// Colour theme pills of the procedural scenes (`wallpaper.live_color`), in two rows of four:
/// config value, label, and the dot colour that previews it (`None` = the shell accent).
pub const LIVE_COLORS: [LiveColorPill; 8] = [
    ("default", "Default", Some((0, 200, 255))),
    ("borealis", "Northern Lights", Some((0x14, 0xf1, 0x95))),
    ("accent", "Follow Accent", None),
    ("hue_shift", "Hue Shift", Some((0xff, 0x6e, 0xc8))),
    ("crimson", "Crimson", Some((0xff, 0x2e, 0x63))),
    ("emerald", "Emerald", Some((0x10, 0xe8, 0x7a))),
    ("violet", "Violet", Some((0xb0, 0x4c, 0xff))),
    ("gold", "Solar Gold", Some((0xff, 0xb7, 0x03))),
];

/// Frame rate cap pills (`wallpaper.live_fps`). Followed by a dynamic `Sync (<Hz>)` pill matching
/// the primary display's refresh rate and a trailing `Custom` pill for any cap in `MIN_LIVE_FPS..=MAX_LIVE_FPS`.
pub const LIVE_FPS_CAPS: [(i32, &str); 3] = [(30, "30 FPS"), (60, "60 FPS"), (144, "144 FPS")];

/// Accepted `wallpaper.live_fps` range (shared with the desktop daemon's key table).
pub const MIN_LIVE_FPS: i32 = crate::MIN_LIVE_FPS;
pub const MAX_LIVE_FPS: i32 = crate::MAX_LIVE_FPS;

/// Stops the custom `−` / `+` stepper walks through: common display refresh rates plus round
/// numbers, so 160/165/240/360/540/1000 Hz panels are one or two clicks away. Any other value can
/// be typed.
pub const LIVE_FPS_STEPS: [i32; 35] = [
    5, 10, 15, 20, 24, 25, 30, 40, 48, 50, 60, 72, 75, 90, 100, 120, 144, 160, 165, 180, 200, 240,
    280, 300, 360, 400, 480, 500, 540, 600, 720, 1000, 1024, 1500, 2000,
];

/// Most digits the custom FPS field accepts (`MAX_LIVE_FPS` = 2000).
pub const LIVE_FPS_MAX_DIGITS: usize = 4;

/// Whether `fps` is one of the fixed `LIVE_FPS_CAPS` presets.
pub fn is_preset_live_fps(fps: i32) -> bool {
    LIVE_FPS_CAPS.iter().any(|(v, _)| *v == fps)
}

/// Next stepper stop strictly above (`dir > 0`) or below (`dir < 0`) `cur`, clamped to the range.
pub fn step_live_fps_value(cur: i32, dir: i32) -> i32 {
    let cur = cur.clamp(MIN_LIVE_FPS, MAX_LIVE_FPS);
    let next = if dir > 0 {
        LIVE_FPS_STEPS.iter().copied().find(|&v| v > cur)
    } else if dir < 0 {
        LIVE_FPS_STEPS.iter().rev().copied().find(|&v| v < cur)
    } else {
        None
    };
    next.unwrap_or(cur).clamp(MIN_LIVE_FPS, MAX_LIVE_FPS)
}

/// Parse a typed custom FPS (digits, optional ` FPS` suffix); out-of-range values are clamped,
/// empty / non-numeric input yields `None`.
pub fn parse_custom_live_fps(input: &str) -> Option<i32> {
    let t = input.trim();
    let t = t
        .strip_suffix("FPS")
        .or_else(|| t.strip_suffix("fps"))
        .unwrap_or(t)
        .trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Saturate absurdly long digit strings instead of failing.
    let n = t.parse::<i64>().unwrap_or(i64::MAX);
    Some(crate::clamp_live_fps(n))
}

pub const ICON_SIZES: [(i32, &str); 3] = [
    (96, "Large icons"),
    (48, "Medium icons"),
    (32, "Small icons"),
];

pub const FOLDER_STYLES: [(&str, &str); 2] = [
    ("classic", "Classic / Rounded"),
    ("esports", "Esports"),
];

const BUNDLED_NAMES: [&str; 0] = [];

const BUNDLED_EXTS: [&str; 5] = [".jpg", ".jpeg", ".png", ".webp", ".bmp"];

/// Category filter pills shown at the top of the `Themes` gallery tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeFilter {
    All,
    Signature,
    CozyWarm,
    SoftPastel,
    Dark,
    Classic,
    Custom,
}

impl ThemeFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Signature,
        Self::CozyWarm,
        Self::SoftPastel,
        Self::Dark,
        Self::Classic,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        let raw = match self {
            Self::All => "All (10)",
            Self::Signature => "Signature",
            Self::CozyWarm => "Cozy Warm",
            Self::SoftPastel => "Soft Pastel",
            Self::Dark => return i18n::t(MsgKey::Dark),
            Self::Classic => "Classic",
            Self::Custom => return i18n::t(MsgKey::Custom),
        };
        i18n::tr(raw)
    }

    pub const fn matches(self, preset: &ThemePreset) -> bool {
        match self {
            Self::All => true,
            Self::Signature => matches!(preset.category, ThemeCategory::Signature),
            Self::CozyWarm => matches!(preset.category, ThemeCategory::CozyWarm),
            Self::SoftPastel => matches!(preset.category, ThemeCategory::PastelSoft),
            Self::Dark => preset.dark_mode,
            Self::Classic => !preset.rounded_corners,
            Self::Custom => false,
        }
    }

    pub fn matches_custom(self, custom: &CustomTheme) -> bool {
        match self {
            Self::All | Self::Custom => true,
            Self::Signature => matches!(custom.category, ThemeCategory::Signature),
            Self::CozyWarm => matches!(custom.category, ThemeCategory::CozyWarm),
            Self::SoftPastel => matches!(custom.category, ThemeCategory::PastelSoft),
            Self::Dark => custom.dark_mode,
            Self::Classic => !custom.rounded_corners,
        }
    }
}

/// Return `(global_index, preset)` pairs matching `filter`, preserving gallery order.
pub fn filtered_themes(filter: ThemeFilter) -> Vec<(usize, &'static ThemePreset)> {
    all_themes()
        .iter()
        .enumerate()
        .filter(|(_, p)| filter.matches(p))
        .collect()
}

/// Compact mood pill label displayed on each curated theme card.
pub fn theme_badge_label(preset: &ThemePreset) -> &'static str {
    if !preset.rounded_corners {
        i18n::tr("Sharp")
    } else if matches!(preset.category, ThemeCategory::PastelSoft) {
        i18n::tr("Pastel")
    } else if !preset.dark_mode {
        i18n::tr("Warm Light")
    } else {
        i18n::t(MsgKey::Dark)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteTarget {
    Accent,
    Frames,
    Taskbar,
}

impl PaletteTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Accent => i18n::t(MsgKey::AccentColor),
            Self::Frames => i18n::tr("Window frames"),
            Self::Taskbar => i18n::tr("Taskbar"),
        }
    }
}

/// Returns `true` when external helper commands (`thanksos-theme`, `thanksos-taskbar`, `thanksos-wm`, etc.)
/// must NOT be spawned (unit tests, `THANKSOS_DESKTOP_TEST=1`, or automated agent session).
pub fn is_external_spawn_blocked() -> bool {
    cfg!(test)
        || env::var("THANKSOS_DESKTOP_TEST").ok().as_deref() == Some("1")
        || paths::in_automation()
}

fn app_cfg_path(app_id: &str) -> PathBuf {
    if app_id == "desktop" {
        if let Ok(s) = env::var("THANKSOS_DESKTOP_CONFIG_DIR") {
            if !s.is_empty() {
                return PathBuf::from(s).join("config.json");
            }
        }
    }
    paths::app_dir(XdgKind::Config, app_id)
        .unwrap_or_else(|_| paths::xdg_base(XdgKind::Config).join("thanksos").join(app_id))
        .join("config.json")
}

/// Window button styles: stored word and label.
pub const BUTTON_STYLES: [(&str, &str); 3] = [("classic", "Classic"), ("modern", "Modern Pills"), ("dots", "Color Dots")];

/// A known button style word, else `classic`.
pub fn normalize_button_style(s: &str) -> &'static str {
    let s = s.trim().to_ascii_lowercase();
    BUTTON_STYLES.iter().map(|(id, _)| *id).find(|id| *id == s).unwrap_or("classic")
}

/// Window physics modes: stored word and label.
pub const WINDOW_PHYSICS_MODES: [(&str, &str); 3] = [
    ("off", "Instant (Off)"),
    ("springs", "Crisp Springs"),
    ("elastic", "Elastic"),
];

/// A known window physics mode, else `off`.
pub fn normalize_window_physics(s: &str) -> &'static str {
    let s = s.trim().to_ascii_lowercase();
    WINDOW_PHYSICS_MODES.iter().map(|(id, _)| *id).find(|id| *id == s).unwrap_or("off")
}

/// Control 1 — taskbar alignment (`taskbar/config.json` `alignment`): stored word and label.
pub const TASKBAR_ALIGNMENTS: [(&str, &str); 2] = [("left", "Left"), ("center", "Centered")];

/// Control 2 — window corners (`frames/config.json` `corner_radius`, logical px): value and label.
/// Same steps as the Settings `Window frames` page.
pub const CORNER_SIZES: [(i32, &str); 4] = [(0, "Sharp (Square)"), (4, "Small"), (8, "Medium"), (12, "Large")];

/// Control 3 — shell UI style (`theme.json` `ui_style`): value and label.
pub const SHELL_UI_STYLES: [(UiStyle, &str); 2] = [(UiStyle::Classic, "Classic"), (UiStyle::Modern, "Titanium Neon")];

/// Control 4 — Start menu layout (`startmenu/config.json` `layout`): stored word and label.
pub const START_MENU_LAYOUTS: [(&str, &str); 2] = [("classic", "Classic (2-column)"), ("modern", "Modern (Grid)")];

/// The `CORNER_SIZES` step closest to `radius` (ties go to the smaller step; any rounding at all
/// never reads as `Sharp`).
pub fn corner_size_index(radius: i32) -> usize {
    if radius <= 0 {
        return 0;
    }
    CORNER_SIZES
        .iter()
        .enumerate()
        .skip(1)
        .min_by_key(|(_, (v, _))| (v - radius).abs())
        .map(|(i, _)| i)
        .unwrap_or(0)
}

/// A known Start menu layout word, else `classic` (the Start menu's own default).
pub fn normalize_startmenu_layout(s: &str) -> &'static str {
    if s.trim().eq_ignore_ascii_case("modern") {
        "modern"
    } else {
        "classic"
    }
}

fn write_dotted(path: &Path, key: &str, val: Value) -> Result<(), String> {
    let mut root = config::read(path);
    config::set_in(&mut root, key, val);
    config::atomic_write_json(path, &root).map_err(|e| e.to_string())
}

fn write_dotted_batch(path: &Path, pairs: &[(&str, Value)]) -> Result<(), String> {
    let mut root = config::read(path);
    for (k, v) in pairs {
        config::set_in(&mut root, k, v.clone());
    }
    config::atomic_write_json(path, &root).map_err(|e| e.to_string())
}

fn spawn_detached_safe(prog: &str, args: &[&str]) {
    if is_external_spawn_blocked() {
        return;
    }
    let _ = paths::spawn_reaped(
        Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );
}

/// `prog` is an executable file in one of the `$PATH` folders.
fn on_path(prog: &str) -> bool {
    env::var_os("PATH").is_some_and(|dirs| {
        env::split_paths(&dirs).any(|d| {
            let f = d.join(prog);
            fs::metadata(&f).is_ok_and(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            })
        })
    })
}

/// The commands that make window frames show a frames-settings change: `thanksos-wm --reload` (the window
/// manager reads `frames/config.json` itself), plus the older frames tool with its own arguments only
/// where it is still installed.
pub fn frames_reload_commands(legacy_args: &[&str], legacy_installed: bool) -> Vec<(String, Vec<String>)> {
    let mut out = vec![("thanksos-wm".to_string(), vec!["--reload".to_string()])];
    if legacy_installed && !legacy_args.is_empty() {
        out.push(("thanksos-frames".to_string(), legacy_args.iter().map(|a| (*a).to_string()).collect()));
    }
    out
}

/// Ask the window manager to show the frames settings that were just written.
fn notify_frames(legacy_args: &[&str]) {
    if is_external_spawn_blocked() {
        return;
    }
    for (prog, args) in frames_reload_commands(legacy_args, on_path("thanksos-frames")) {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        spawn_detached_safe(&prog, &args);
    }
}

/// Icon names for the Personalization window, best first. Only THANKSOS names: `thanksos-personalize`
/// always resolves (an installed THANKSOS file, else the built-in native vector icon), so the window
/// never inherits a wallpaper / theme / desktop icon from the active third-party icon theme.
pub const PERSONALIZE_ICON_KEYS: &[&str] = &["thanksos-personalize", "thanksos-settings-cp-personalization"];

/// `WM_CLASS` instance of the Personalization window. The taskbar groups and picks button icons by
/// the `thanksos-*` instance, so this must name the personalization icon, not the desktop's.
pub const PERSONALIZE_WM_INSTANCE: &str = "thanksos-personalize";

/// `_NET_WM_ICON` sizes: up to 128 px so the title bar and the task switcher stay sharp at 200 %+.
pub const PERSONALIZE_ICON_SIZES: &[u32] = &[16, 24, 32, 48, 64, 96, 128];

/// The first of `keys` that `has(key)` finds; one name for every size, so all sizes show the same icon.
pub fn pick_icon_key<'a>(keys: &[&'a str], mut has: impl FnMut(&str) -> bool) -> Option<&'a str> {
    keys.iter().copied().find(|k| has(k))
}

/// `_NET_WM_PID` and a crisp multi-size `_NET_WM_ICON` for the Personalization window.
fn set_personalize_icon(conn: &RustConnection, win: Window) {
    let mut loader = IconLoader::new();
    let Some(key) = pick_icon_key(PERSONALIZE_ICON_KEYS, |k| loader.load(k, 64).is_some()) else {
        window_geom::set_wm_pid(conn, win);
        return;
    };
    let icons: Vec<IconPixmap> =
        PERSONALIZE_ICON_SIZES.iter().filter_map(|&sz| loader.load(key, sz).cloned()).collect();
    let refs: Vec<&IconPixmap> = icons.iter().collect();
    let payload = window_icon::encode_net_wm_icon(&refs);
    window_geom::set_wm_pid(conn, win);
    if payload.is_empty() {
        return;
    }
    let atom = conn.intern_atom(false, b"_NET_WM_ICON").ok().and_then(|c| c.reply().ok());
    if let Some(a) = atom {
        let _ = conn.change_property32(PropMode::REPLACE, win, a.atom, AtomEnum::CARDINAL, &payload);
    }
}

fn notify_desktop_daemon_reload() {
    if is_external_spawn_blocked() {
        return;
    }
    let sock = crate::socket_path();
    let _ = ipc::ask(&sock, "reload", Duration::from_millis(200));
}

pub fn discover_bundled_wallpapers() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(d) = env::var("THANKSOS_DESKTOP_BACKGROUNDS_DIR") {
        if !d.is_empty() {
            dirs.push(PathBuf::from(d));
        }
    }
    dirs.push(PathBuf::from("/usr/share/backgrounds/thanksos"));
    dirs.push(paths::xdg_base(XdgKind::Data).join("backgrounds/thanksos"));
    if let Ok(exe) = env::current_exe() {
        for anc in exe.ancestors().take(5) {
            dirs.push(anc.join("thanksos-backgrounds/artwork"));
        }
    }
    for d in dirs {
        if !d.is_dir() {
            continue;
        }
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for stem in BUNDLED_NAMES {
            for ext in BUNDLED_EXTS {
                let p = d.join(format!("{stem}{ext}"));
                if p.is_file() {
                    if let Some(bn) = p.file_name().and_then(|s| s.to_str()) {
                        seen.insert(bn.to_ascii_lowercase());
                    }
                    found.push(p);
                    break;
                }
            }
        }
        if !found.is_empty() {
            if let Ok(rd) = fs::read_dir(&d) {
                let mut extra: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.file_name()
                                .and_then(|s| s.to_str())
                                .map(|n| {
                                    let low = n.to_ascii_lowercase();
                                    !n.starts_with('.')
                                        && !seen.contains(&low)
                                        && BUNDLED_EXTS.iter().any(|e| low.ends_with(e))
                                })
                                .unwrap_or(false)
                    })
                    .collect();
                extra.sort();
                found.extend(extra);
            }
            return found;
        }
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// PersonalizeState (100% pure & unit-testable state + config writers)
// ---------------------------------------------------------------------------

fn reload_theme_daemons() {
    if !is_external_spawn_blocked() {
        theme::reload_shell_daemons(&["thanksos-wm", "thanksos-taskbar", "thanksos-desktop", "thanksos-startmenu"]);
    }
}

fn color_is_light(rgb: (u8, u8, u8)) -> bool {
    (u32::from(rgb.0) * 299 + u32::from(rgb.1) * 587 + u32::from(rgb.2) * 114) >= 128_000
}

fn hover_accent_fill(tok: &ModernTokens, amount: f32) -> (u8, u8, u8) {
    if color_is_light(tok.accent_ink) {
        mix_rgb(tok.accent, (0, 0, 0), amount)
    } else {
        mix_rgb(tok.accent, (255, 255, 255), amount)
    }
}

fn tok_radius(tok: &ModernTokens, logical_r: i32, w: i32, h: i32, scale: f32) -> i32 {
    if tok.r_card == 0 && tok.r_pill == 0 {
        0
    } else {
        ModernTokens::radius_px(logical_r, w, h, scale)
    }
}

fn resolve_mode_tokens(is_light: bool, accent_hex: &str) -> ModernTokens {
    let palette = thanksos_common_rs::modern_ui::current_palette_id();
    let mut tok = ModernTokens::for_palette(palette, is_light, accent_hex);
    let overrides = thanksos_common_rs::modern_ui::current_custom_colors();
    if !overrides.is_empty() {
        let get = |k: &str| {
            overrides
                .get(k)
                .and_then(Value::as_str)
                .and_then(theme::hex_to_rgb)
        };
        let override_light = get("canvas")
            .or_else(|| get("card"))
            .map(color_is_light);
        if is_light {
            if override_light == Some(true) {
                if let Some(c) = get("canvas") { tok.canvas = c; }
                if let Some(c) = get("sidebar") { tok.sidebar = c; }
                if let Some(c) = get("card") { tok.card = c; }
                if let Some(c) = get("card2") { tok.card2 = c; }
                if let Some(c) = get("hover") { tok.hover = c; }
                if let Some(c) = get("border") { tok.border = c; }
                if let Some(c) = get("border_strong") { tok.border_strong = c; }
                if let Some(c) = get("text") { tok.text = c; }
                if let Some(c) = get("muted") { tok.muted = c; }
                if let Some(c) = get("success") { tok.success = c; }
                if let Some(c) = get("warning") { tok.warning = c; }
                if let Some(c) = get("danger") { tok.danger = c; }
                tok.accent = theme::ensure_visible_on_bg(tok.accent, tok.card, 3.5);
                if theme::contrast_ratio_rgb(tok.accent, tok.canvas) < 3.5 {
                    tok.accent = theme::ensure_visible_on_bg(tok.accent, tok.canvas, 3.5);
                }
                tok.accent_ink = theme::contrast_ink(tok.accent);
                tok.accent_soft = mix_rgb(tok.card, tok.accent, 0.14);
                tok.text = theme::ensure_visible_on_bg(tok.text, tok.card, 4.5);
                tok.muted = theme::ensure_visible_on_bg(tok.muted, tok.card, 4.5);
            }
        } else if override_light != Some(true) {
            tok.apply_overrides(&overrides);
        }
    }
    if is_light {
        tok.success = theme::ensure_visible_on_bg(tok.success, tok.card, 4.5);
        if theme::contrast_ratio_rgb(tok.success, tok.card2) < 4.5 {
            tok.success = theme::ensure_visible_on_bg(tok.success, tok.card2, 4.5);
        }
        tok.danger = theme::ensure_visible_on_bg(tok.danger, tok.card, 4.5);
        if theme::contrast_ratio_rgb(tok.danger, tok.card2) < 4.5 {
            tok.danger = theme::ensure_visible_on_bg(tok.danger, tok.card2, 4.5);
        }
    }
    tok
}

fn resolve_studio_tokens(st: &PersonalizeState) -> ModernTokens {
    let mut tok = resolve_mode_tokens(st.is_light(), &st.accent);
    if st.ui_style == UiStyle::Classic || st.frames_corner_radius == 0 {
        tok.r_window = 0;
        tok.r_card = 0;
        tok.r_tile = 0;
        tok.r_input = 0;
        tok.r_pill = 0;
    }
    tok
}

const DELETE_ARM_TIMEOUT: Duration = Duration::from_secs(5);

/// Snapshot of appearance config files captured when Personalize opens so the user can revert
/// any session experiments in a single click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSnapshot {
    files: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl SessionSnapshot {
    pub fn capture() -> Self {
        let paths = [
            theme::theme_file(),
            app_cfg_path("frames"),
            app_cfg_path("taskbar"),
            app_cfg_path("desktop"),
            app_cfg_path("startmenu"),
            app_cfg_path("explorer"),
            app_cfg_path("settings"),
        ];
        let files = paths
            .into_iter()
            .map(|p| {
                let bytes = fs::read(&p).ok();
                (p, bytes)
            })
            .collect();
        Self { files }
    }

    pub fn restore(&self) -> Result<(), String> {
        for (path, orig) in &self.files {
            match orig {
                Some(bytes) => {
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                    }
                    let tmp = path.with_extension("json.revert.tmp");
                    fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
                    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
                }
                None => {
                    if path.exists() {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Default active window title bar RGB for a UI style & apps theme mode when no explicit
/// `title_active` or `title_follow_accent` override is set in `frames/config.json`.
fn default_frame_title_rgb_for(ui_style: UiStyle, apps_mode: ThemeMode, accent_hex: &str) -> (u8, u8, u8) {
    match (ui_style, apps_mode) {
        (UiStyle::Modern, _) => {
            let palette = thanksos_common_rs::modern_ui::current_palette_id();
            let tok = resolve_mode_tokens(apps_mode == ThemeMode::Light, accent_hex);
            let stock = ModernTokens::for_palette(palette, tok.is_light, "#38bdf8");
            if palette == thanksos_common_rs::modern_ui::ModernPaletteId::TitaniumNeon
                && !tok.is_light
                && tok.sidebar == stock.sidebar
            {
                (0x0d, 0x14, 0x20)
            } else {
                tok.sidebar
            }
        }
        (UiStyle::Classic, ThemeMode::Light) => (0xff, 0xff, 0xff),
        (UiStyle::Classic, ThemeMode::Dark) => (0x00, 0x00, 0x00),
    }
}

#[derive(Debug, Clone)]
pub struct PersonalizeState {
    // Section 1: Background
    pub wp_mode: String,
    pub wp_color: String,
    pub wp_image: String,
    pub wp_style: String,
    pub wp_history: Vec<String>,
    pub slide_folder: String,
    pub slide_interval_min: u32,
    pub slide_shuffle: bool,
    pub hue_shift: String,
    pub live_mode: String,
    /// `wallpaper.live_speed` (default 1.0 = sweet-spot Normal) and `wallpaper.live_fps` (default: monitor Hz, else 60).
    pub live_speed: f64,
    pub live_fps: i32,
    /// Detected primary display refresh rate (Hz) for the one-click `Sync (<Hz>)` FPS pill.
    pub monitor_hz: i32,
    /// `wallpaper.live_color` (one of `LIVE_COLORS`, default `"default"`).
    pub live_color: String,
    /// UI-only: the `Custom` FPS pill is selected (stepper row visible) even if the value
    /// currently matches a preset.
    pub fps_custom_open: bool,
    /// UI-only: digits being typed into the custom FPS field (`Some` while it has focus).
    pub fps_edit: Option<String>,
    /// Caret & selection state for `fps_edit`.
    pub fps_sel: TextFieldCursor,
    pub pause_on_covered: bool,
    pub pause_on_battery: bool,
    pub pause_in_games: bool,
    pub solar_orbits: bool,
    pub solar_asteroids: bool,
    pub screensaver_minutes: u32,
    pub screensaver_scene: String,
    pub avail_pictures: Vec<PathBuf>,

    // Section 2: Colors & Shell Style
    pub apps_mode: ThemeMode,
    pub shell_mode: ThemeMode,
    pub ui_style: UiStyle,
    pub custom_mode_open: bool,
    pub accent: String,
    pub palette_target: PaletteTarget,
    pub frames_title_active: String,
    /// Explicit custom `title_active` hex from `frames/config.json`, or `None` when using theme default.
    pub frames_title_custom: Option<String>,
    pub frames_follow_accent: bool,
    pub frames_corner_radius: i32,
    pub frames_button_side: String,
    /// `classic`, `modern` or `dots` (frames `button_style`).
    pub frames_button_style: String,
    /// `off`, `springs` or `elastic` (frames `window_physics`).
    pub frames_window_physics: String,
    pub taskbar_accent_on: bool,
    pub taskbar_accent_color: Option<String>,
    pub taskbar_style: String,
    pub taskbar_alignment: String,
    /// `classic` or `modern` (`startmenu/config.json` `layout`).
    pub startmenu_layout: String,

    // Section 3: Desktop icons
    pub icon_size: i32,
    pub show_icons: bool,
    pub auto_arrange: bool,
    pub align_to_grid: bool,
    pub folder_style: String,
    pub special_pc: bool,
    pub special_home: bool,
    pub special_trash: bool,
    pub special_network: bool,
    pub special_control_panel: bool,
    pub hide_duplicates: bool,
    pub shortcut_arrow: bool,

    // Section 0: Curated Themes Gallery & User Custom Themes
    pub active_theme_id: Option<String>,
    pub theme_filter: ThemeFilter,
    pub user_themes: Vec<CustomTheme>,

    // Transient UI status message & session state
    pub status_msg: String,
    pub status_is_error: bool,
    pub armed_delete_theme: Option<(String, std::time::Instant)>,
    session_snapshot: Option<SessionSnapshot>,
    pub session_dirty: bool,
}

impl PersonalizeState {
    pub fn load() -> Self {
        let _ = i18n::reload_active_locale();
        let dmap = config::read(&app_cfg_path("desktop"));
        let get_s = |m: &Map<String, Value>, k: &str, def: &str| -> String {
            config::get_in(m, k)
                .and_then(Value::as_str)
                .unwrap_or(def)
                .to_string()
        };
        let get_b = |m: &Map<String, Value>, k: &str, def: bool| -> bool {
            config::get_in(m, k).and_then(Value::as_bool).unwrap_or(def)
        };
        let get_i = |m: &Map<String, Value>, k: &str, def: i32| -> i32 {
            config::get_in(m, k)
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)))
                .map(|n| n as i32)
                .unwrap_or(def)
        };

        let wp_image = get_s(&dmap, "wallpaper.image", "");
        let wp_color = theme::parse_hex(&get_s(&dmap, "wallpaper.color", "#000000"))
            .unwrap_or_else(|| "#000000".into());
        let wp_style = get_s(&dmap, "wallpaper.style", "fill");
        let hue_shift = "off".to_string();
        let live_mode = "off".to_string();
        let raw_mode = get_s(&dmap, "wallpaper.mode", "color");
        let wp_mode = if raw_mode == "live" || raw_mode == "slideshow" || raw_mode.is_empty() {
            "color".to_string()
        } else if raw_mode == "picture" && !wp_image.is_empty() {
            "picture".to_string()
        } else {
            "color".to_string()
        };
        let wp_image = if wp_mode == "picture" { wp_image } else { String::new() };

        let wp_history: Vec<String> = config::get_in(&dmap, "wallpaper_history")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        // Available pictures (bundled + current + history, deduplicated, max 10)
        let mut candidates = discover_bundled_wallpapers();
        if !wp_image.is_empty() {
            candidates.push(PathBuf::from(&wp_image));
        }
        candidates.extend(wp_history.iter().map(PathBuf::from));
        let avail_pictures = dedup_pictures(candidates, 10);

        // Theme & global shell UI style
        let th = theme::current_theme();
        let ui_style = theme::ui_style();
        let custom_mode_open = th.apps_mode != th.shell_mode;

        // Window frames config
        let fmap = config::read(&app_cfg_path("frames"));
        let frames_follow_accent = get_b(&fmap, "title_follow_accent", false);
        let frames_title_custom = config::get_in(&fmap, "title_active")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
            .and_then(theme::parse_hex);
        let frames_title_active = frames_title_custom.clone().unwrap_or_else(|| {
            themes_gallery::rgb_to_hex(default_frame_title_rgb_for(ui_style, th.apps_mode, &th.accent))
        });
        let frames_corner_radius = get_i(&fmap, "corner_radius", 0).clamp(0, 24);
        let frames_button_side = {
            let s = get_s(&fmap, "button_side", "right");
            if s == "left" {
                "left".to_string()
            } else {
                "right".to_string()
            }
        };
        let frames_button_style = normalize_button_style(&get_s(&fmap, "button_style", "classic")).to_string();
        let frames_window_physics = normalize_window_physics(&get_s(&fmap, "window_physics", "off")).to_string();

        // Taskbar config
        let tmap = config::read(&app_cfg_path("taskbar"));
        let taskbar_accent_on = get_b(&tmap, "accent", false);
        let taskbar_accent_color = config::get_in(&tmap, "colors.accent")
            .and_then(Value::as_str)
            .and_then(theme::parse_hex);
        let taskbar_style = {
            let s = get_s(&tmap, "style", "classic");
            if s == "modern" {
                "modern".to_string()
            } else {
                "classic".to_string()
            }
        };
        let taskbar_alignment = {
            let s = get_s(&tmap, "alignment", "center");
            if s == "left" {
                "left".to_string()
            } else {
                "center".to_string()
            }
        };

        // Start menu layout
        let smap = config::read(&app_cfg_path("startmenu"));
        let startmenu_layout = normalize_startmenu_layout(&get_s(&smap, "layout", "classic")).to_string();

        // Explorer folder style
        let emap = config::read(&app_cfg_path("explorer"));
        let folder_style = {
            let s = get_s(&emap, "folder_icons", "esports");
            if s == "classic" {
                "classic".to_string()
            } else {
                "esports".to_string()
            }
        };

        Self {
            wp_mode,
            wp_color,
            wp_image,
            wp_style,
            wp_history,
            slide_folder: get_s(&dmap, "wallpaper.slideshow.folder", ""),
            slide_interval_min: get_i(&dmap, "wallpaper.slideshow.interval_min", 30).clamp(1, 1440)
                as u32,
            slide_shuffle: get_b(&dmap, "wallpaper.slideshow.shuffle", false),
            hue_shift,
            live_mode,
            live_speed: config::get_in(&dmap, "wallpaper.live_speed")
                .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok())))
                .filter(|v| v.is_finite())
                .unwrap_or(1.0)
                .clamp(0.1, 4.0),
            live_fps: crate::clamp_live_fps(get_i(&dmap, "wallpaper.live_fps", crate::default_live_fps()) as i64),
            monitor_hz: crate::clamp_live_fps(crate::default_live_fps() as i64),
            live_color: crate::live_engine::LiveColor::parse(&get_s(&dmap, "wallpaper.live_color", "default"))
                .key()
                .to_string(),
            fps_custom_open: false,
            fps_edit: None,
            fps_sel: TextFieldCursor::default(),
            pause_on_covered: get_b(&dmap, "wallpaper.pause_on_covered", true),
            pause_on_battery: get_b(&dmap, "wallpaper.pause_on_battery", true),
            pause_in_games: get_b(&dmap, "wallpaper.pause_in_games", true),
            solar_orbits: get_b(&dmap, "wallpaper.solar_orbits", true),
            solar_asteroids: get_b(&dmap, "wallpaper.solar_asteroids", true),
            screensaver_minutes: get_i(&dmap, "screensaver.minutes", 0).clamp(0, 1440) as u32,
            screensaver_scene: {
                let s = get_s(&dmap, "screensaver.scene", "same");
                if s.trim().is_empty() {
                    "same".to_string()
                } else {
                    s
                }
            },
            avail_pictures,
            apps_mode: th.apps_mode,
            shell_mode: th.shell_mode,
            ui_style,
            custom_mode_open,
            accent: th.accent,
            palette_target: PaletteTarget::Accent,
            frames_title_active,
            frames_title_custom,
            frames_follow_accent,
            frames_corner_radius,
            frames_button_side,
            frames_button_style,
            frames_window_physics,
            taskbar_accent_on,
            taskbar_accent_color,
            taskbar_style,
            taskbar_alignment,
            startmenu_layout,
            icon_size: get_i(&dmap, "icon_size", 48).clamp(8, 512),
            show_icons: get_b(&dmap, "show_icons", true),
            auto_arrange: get_b(&dmap, "auto_arrange", false),
            align_to_grid: get_b(&dmap, "align_to_grid", true),
            folder_style,
            special_pc: get_b(&dmap, "special.pc", true),
            special_home: get_b(&dmap, "special.home", true),
            special_trash: get_b(&dmap, "special.trash", true),
            special_network: get_b(&dmap, "special.network", false),
            special_control_panel: get_b(&dmap, "special.control_panel", false),
            hide_duplicates: get_b(&dmap, "hide_duplicates", true),
            shortcut_arrow: get_b(&dmap, "shortcut_arrow", true),
            active_theme_id: themes_gallery::active_theme_id(),
            theme_filter: ThemeFilter::All,
            user_themes: themes_gallery::load_user_themes(),
            status_msg: String::new(),
            status_is_error: false,
            armed_delete_theme: None,
            session_snapshot: None,
            session_dirty: false,
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_is_error = false;
    }

    pub fn set_error_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_is_error = true;
    }

    pub fn clear_status(&mut self) {
        self.status_msg.clear();
        self.status_is_error = false;
    }

    /// Snapshot initial appearance config files so the footer `Revert` button can undo any
    /// changes made during this Personalize session in one click.
    pub fn capture_session_snapshot(&mut self) {
        self.session_snapshot = Some(SessionSnapshot::capture());
        self.session_dirty = false;
    }

    pub fn can_revert(&self) -> bool {
        self.session_dirty && self.session_snapshot.is_some()
    }

    fn mark_session_dirty(&mut self) {
        if self.session_snapshot.is_some() {
            self.session_dirty = true;
        }
    }

    fn clear_active_theme_badge(&mut self) {
        let had = self.active_theme_id.take().is_some();
        if had || config::read(&theme::theme_file()).contains_key("active_preset") {
            let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["active_preset"], true);
        }
    }

    /// Restore the exact initial appearance snapshot captured when Personalize was opened.
    pub fn revert_session(&mut self) -> Result<bool, String> {
        let Some(snap) = self.session_snapshot.clone() else {
            return Ok(false);
        };
        snap.restore()?;
        let prev_filter = self.theme_filter;
        let prev_target = self.palette_target;
        *self = Self::load();
        self.theme_filter = prev_filter;
        self.palette_target = prev_target;
        self.session_snapshot = Some(snap);
        self.session_dirty = false;
        self.set_status(i18n::tr("Reverted to initial session look"));
        reload_theme_daemons();
        notify_frames(&["--sync-accent"]);
        notify_desktop_daemon_reload();
        Ok(true)
    }

    pub fn is_delete_armed(&self, theme_id: &str) -> bool {
        self.armed_delete_theme
            .as_ref()
            .is_some_and(|(id, at)| id.eq_ignore_ascii_case(theme_id) && at.elapsed() < DELETE_ARM_TIMEOUT)
    }

    pub fn clear_delete_arm(&mut self) -> bool {
        self.armed_delete_theme.take().is_some()
    }

    pub fn expire_delete_arm(&mut self) -> bool {
        if let Some((_, at)) = self.armed_delete_theme.as_ref() {
            if at.elapsed() >= DELETE_ARM_TIMEOUT {
                self.armed_delete_theme = None;
                return true;
            }
        }
        false
    }

    /// Inline 2-click delete confirmation handler for custom theme cards: first click arms
    /// `"Delete?"`; second click within [`DELETE_ARM_TIMEOUT`] deletes the theme file.
    pub fn click_delete_custom_theme(&mut self, idx: usize) -> Result<bool, String> {
        let Some(entry) = self.user_themes.get(idx).cloned() else {
            self.armed_delete_theme = None;
            return Ok(false);
        };
        if self.is_delete_armed(&entry.id) {
            self.armed_delete_theme = None;
            return self.delete_custom_theme(idx);
        }
        self.armed_delete_theme = Some((entry.id.clone(), std::time::Instant::now()));
        self.set_status(
            i18n::tr("Click \"Delete?\" again to remove \"{name}\"").replace("{name}", &entry.name),
        );
        Ok(false)
    }

    pub fn is_light(&self) -> bool {
        self.apps_mode == ThemeMode::Light
    }

    pub fn color_mode_index(&self) -> usize {
        if self.custom_mode_open || self.apps_mode != self.shell_mode {
            2
        } else if self.apps_mode == ThemeMode::Light {
            0
        } else {
            1
        }
    }

    /// Default active window title bar colour for the current UI style & apps theme mode
    /// (mirrors `thanksos-wm-rs`'s `Palette::for_look` default when no custom `title_active` is set).
    pub fn default_frame_title_rgb(&self) -> (u8, u8, u8) {
        default_frame_title_rgb_for(self.ui_style, self.apps_mode, &self.accent)
    }

    fn sync_default_frame_title(&mut self) {
        if self.frames_title_custom.is_none() {
            self.frames_title_active = themes_gallery::rgb_to_hex(self.default_frame_title_rgb());
        }
    }

    pub fn target_bar_color(&self, target: PaletteTarget) -> (u8, u8, u8) {
        match target {
            PaletteTarget::Accent => theme::hex_to_rgb(&self.accent).unwrap_or((0, 0, 0)),
            PaletteTarget::Frames => {
                if self.frames_follow_accent {
                    theme::hex_to_rgb(&self.accent).unwrap_or((0, 0, 0))
                } else if let Some(ref c) = self.frames_title_custom {
                    theme::hex_to_rgb(c).unwrap_or_else(|| self.default_frame_title_rgb())
                } else {
                    self.default_frame_title_rgb()
                }
            }
            PaletteTarget::Taskbar => {
                let hex = if !self.taskbar_accent_on {
                    "#000000"
                } else if let Some(ref c) = self.taskbar_accent_color {
                    c.as_str()
                } else {
                    self.accent.as_str()
                };
                theme::hex_to_rgb(hex).unwrap_or((0, 0, 0))
            }
        }
    }

    pub fn target_current_color(&self) -> Option<String> {
        match self.palette_target {
            PaletteTarget::Accent => Some(self.accent.clone()),
            PaletteTarget::Frames => {
                if self.frames_follow_accent {
                    Some(self.accent.clone())
                } else {
                    self.frames_title_custom.clone()
                }
            }
            PaletteTarget::Taskbar => {
                if !self.taskbar_accent_on {
                    None
                } else if let Some(ref c) = self.taskbar_accent_color {
                    Some(c.clone())
                } else {
                    Some(self.accent.clone())
                }
            }
        }
    }

    pub fn can_follow_target(&self) -> bool {
        match self.palette_target {
            PaletteTarget::Accent => false,
            PaletteTarget::Frames => !self.frames_follow_accent,
            PaletteTarget::Taskbar => !(self.taskbar_accent_on && self.taskbar_accent_color.is_none()),
        }
    }

    pub fn can_reset_target(&self) -> bool {
        match self.palette_target {
            PaletteTarget::Accent => self.accent != DEFAULT_ACCENT,
            PaletteTarget::Frames => self.frames_follow_accent || self.frames_title_custom.is_some(),
            PaletteTarget::Taskbar => self.taskbar_accent_on || self.taskbar_accent_color.is_some(),
        }
    }

    /// `Accent colour on taskbar and title bars` reads as on only when both surfaces use it.
    pub fn accent_on_bars(&self) -> bool {
        self.taskbar_accent_on && self.frames_follow_accent
    }

    // ---- Section 0 mutations (Curated Themes Gallery) ----

    pub fn set_theme_filter(&mut self, filter: ThemeFilter) {
        self.theme_filter = filter;
    }

    /// Apply a curated theme preset atomically across shell/frames/taskbar/desktop configs,
    /// reload `PersonalizeState`, and notify live shell daemons via existing IPC hooks.
    pub fn apply_theme_preset(&mut self, preset: &ThemePreset) -> Result<(), String> {
        themes_gallery::apply_theme(preset)?;
        let prev_filter = self.theme_filter;
        let prev_target = self.palette_target;
        let prev_snap = self.session_snapshot.clone();
        *self = Self::load();
        self.theme_filter = prev_filter;
        self.palette_target = prev_target;
        self.session_snapshot = prev_snap;
        self.mark_session_dirty();
        self.set_status(i18n::tr("Applied theme: {name}").replace("{name}", preset.name));
        reload_theme_daemons();
        notify_frames(&["--sync-accent"]);
        notify_desktop_daemon_reload();
        Ok(())
    }

    /// Reload saved user/community `.thanksos-theme.json` themes from `$XDG_CONFIG_HOME/thanksos/themes`.
    pub fn reload_user_themes(&mut self) {
        self.user_themes = themes_gallery::load_user_themes();
    }

    /// Snapshot the user's current live desktop configuration into `$XDG_CONFIG_HOME/thanksos/themes`
    /// so they can safely test themes and revert in one click.
    pub fn save_current_as_custom(&mut self) -> Result<CustomTheme, String> {
        let mut captured = themes_gallery::CustomTheme::capture_current("My Custom Look", "User");
        let existing = themes_gallery::load_user_themes();
        if existing.iter().any(|t| t.id == captured.id) {
            for n in 2u32..=999 {
                let cand_name = format!("My Custom Look {n}");
                let cand_id = themes_gallery::slugify_theme_id(&cand_name);
                if !existing.iter().any(|t| t.id == cand_id) {
                    captured.name = cand_name;
                    captured.id = cand_id;
                    break;
                }
            }
        }
        themes_gallery::save_user_theme(&captured)?;
        self.reload_user_themes();
        if !self.theme_filter.matches_custom(&captured) {
            self.theme_filter = ThemeFilter::All;
        }
        self.set_status(
            i18n::tr("Saved current look as \"{name}\"").replace("{name}", &captured.name),
        );
        Ok(captured)
    }

    /// Apply a saved or created [`CustomTheme`] across all shell configs and reload live daemons.
    pub fn apply_custom_theme(&mut self, custom: &CustomTheme) -> Result<(), String> {
        themes_gallery::apply_custom_theme(custom)?;
        let prev_filter = self.theme_filter;
        let prev_target = self.palette_target;
        let prev_snap = self.session_snapshot.clone();
        *self = Self::load();
        self.theme_filter = prev_filter;
        self.palette_target = prev_target;
        self.session_snapshot = prev_snap;
        self.mark_session_dirty();
        self.set_status(i18n::tr("Applied theme: {name}").replace("{name}", &custom.name));
        reload_theme_daemons();
        notify_frames(&["--sync-accent"]);
        notify_desktop_daemon_reload();
        Ok(())
    }

    /// Validate, deduplicate slug (preserving `editing_id` when editing an existing custom theme),
    /// save, and apply a custom theme from the Theme Creator.
    pub fn save_and_apply_custom_theme(
        &mut self,
        mut custom: CustomTheme,
        editing_id: Option<&str>,
    ) -> Result<CustomTheme, String> {
        let existing_ids: Vec<&str> = self.user_themes.iter().map(|t| t.id.as_str()).collect();
        custom.id = themes_gallery::unique_custom_theme_id(&custom.name, &existing_ids, editing_id);
        themes_gallery::validate_custom_theme(&custom)?;
        themes_gallery::save_user_theme(&custom)?;
        if let Some(old_id) = editing_id {
            if !old_id.eq_ignore_ascii_case(&custom.id) {
                let _ = themes_gallery::delete_user_theme(old_id);
            }
        }
        self.apply_custom_theme(&custom)?;
        Ok(custom)
    }

    /// Delete a saved user custom theme by index in `self.user_themes`.
    pub fn delete_custom_theme(&mut self, idx: usize) -> Result<bool, String> {
        let Some(entry) = self.user_themes.get(idx).cloned() else {
            return Ok(false);
        };
        let deleted = themes_gallery::delete_user_theme(&entry.id)?;
        self.reload_user_themes();
        if deleted {
            if self.active_theme_id.as_deref() == Some(entry.id.as_str()) {
                self.active_theme_id = None;
                let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["active_preset"], true);
            }
            self.set_status(
                i18n::tr("Deleted custom theme: {name}").replace("{name}", &entry.name),
            );
        }
        Ok(deleted)
    }

    /// Parse, validate, import into `$XDG_CONFIG_HOME/thanksos/themes`, and apply a `.thanksos-theme.json` file.
    pub fn import_and_apply_theme_file(&mut self, src_path: &Path) -> Result<CustomTheme, String> {
        let config_root = paths::xdg_base(XdgKind::Config);
        let imported = themes_gallery::import_theme_file_into(src_path, &config_root)?;
        self.apply_custom_theme(&imported)?;
        self.set_status(
            i18n::tr("Imported & applied: {name}").replace("{name}", &imported.name),
        );
        Ok(imported)
    }

    // ---- Section 1 mutations ----

    pub fn set_wp_mode(&mut self, mode: &str) {
        let mode = if mode == "live" || mode == "slideshow" { "color" } else { mode };
        self.wp_mode = mode.to_string();
        let dpath = app_cfg_path("desktop");
        match mode {
            "color" => {
                self.live_mode = "off".into();
                self.hue_shift = "off".into();
                let _ = write_dotted_batch(
                    &dpath,
                    &[
                        ("wallpaper.mode", json!("color")),
                        ("wallpaper.image", json!("")),
                        ("wallpaper.live", json!("off")),
                        ("wallpaper_hue_shift", json!("off")),
                    ],
                );
            }
            "picture" => {
                self.live_mode = "off".into();
                self.hue_shift = "off".into();
                if self.wp_image.is_empty() {
                    if let Some(first) = self.avail_pictures.first() {
                        self.wp_image = first.to_string_lossy().to_string();
                    }
                }
                let _ = write_dotted_batch(
                    &dpath,
                    &[
                        ("wallpaper.mode", json!("picture")),
                        ("wallpaper.image", json!(self.wp_image)),
                        ("wallpaper.live", json!("off")),
                        ("wallpaper_hue_shift", json!("off")),
                    ],
                );
            }
            "slideshow" => {
                self.live_mode = "off".into();
                self.hue_shift = "off".into();
                let _ = write_dotted_batch(
                    &dpath,
                    &[
                        ("wallpaper.mode", json!("slideshow")),
                        ("wallpaper.live", json!("off")),
                        ("wallpaper_hue_shift", json!("off")),
                    ],
                );
            }
            "live" => {
                if !is_procedural_live_scene(&self.live_mode) {
                    self.live_mode = "aurora-silk".into();
                }
                self.hue_shift = "off".into();
                let _ = write_dotted_batch(
                    &dpath,
                    &[
                        ("wallpaper.live", json!(self.live_mode)),
                        ("wallpaper_hue_shift", json!("off")),
                    ],
                );
            }
            _ => {}
        }
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_live_color(&mut self, key: &str) {
        self.live_color = crate::live_engine::LiveColor::parse(key).key().to_string();
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_color", json!(self.live_color));
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }
    pub fn set_bg_color(&mut self, hex: &str) {
        if let Some(norm) = theme::parse_hex(hex) {
            self.wp_color = norm.clone();
            self.wp_mode = "color".into();
            self.live_mode = "off".into();
            self.hue_shift = "off".into();
            let _ = write_dotted_batch(
                &app_cfg_path("desktop"),
                &[
                    ("wallpaper.color", json!(norm)),
                    ("wallpaper.mode", json!("color")),
                    ("wallpaper.image", json!("")),
                    ("wallpaper.live", json!("off")),
                    ("wallpaper_hue_shift", json!("off")),
                ],
            );
            self.clear_active_theme_badge();
            self.mark_session_dirty();
            notify_desktop_daemon_reload();
        }
    }

    pub fn set_picture(&mut self, path: &str) {
        self.wp_image = path.to_string();
        self.wp_mode = "picture".into();
        self.live_mode = "off".into();
        self.hue_shift = "off".into();
        let pbuf = PathBuf::from(path);
        self.wp_history.retain(|p| !same_picture(Path::new(p), &pbuf));
        self.wp_history.insert(0, path.to_string());
        self.wp_history.truncate(5);
        if pbuf.is_file() && !self.avail_pictures.iter().any(|x| same_picture(x, &pbuf)) {
            let mut all = std::mem::take(&mut self.avail_pictures);
            all.push(pbuf);
            self.avail_pictures = dedup_pictures(all, 10);
        }
        let _ = write_dotted_batch(
            &app_cfg_path("desktop"),
            &[
                ("wallpaper.mode", json!("picture")),
                ("wallpaper.image", json!(path)),
                ("wallpaper.live", json!("off")),
                ("wallpaper_hue_shift", json!("off")),
                ("wallpaper_history", json!(self.wp_history)),
            ],
        );
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_wp_style(&mut self, style: &str) {
        self.wp_style = style.to_string();
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.style", json!(style));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    /// One click on `Ambient hue shift` (under Picture): the desktop shows the picture again
    /// (any procedural scene stops) and the hue shift animates it in place.
    pub fn set_hue_shift(&mut self, _mode: &str) {
        self.hue_shift = "off".to_string();
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper_hue_shift", json!("off"));
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live", json!("off"));
        notify_desktop_daemon_reload();
    }

    /// One click on a `Live wallpaper scene` pill. A scene switches the background to Live at
    /// once (a picture hue shift stops); `Ambient Hue-Shift` animates the wallpaper picture at
    /// its current speed (`slow` when off) while keeping `wp_mode == "live"` so the Live scene
    /// panel never jumps away from under the cursor; `"off"` called programmatically restores
    /// Static Wallpaper.
    pub fn set_live_mode(&mut self, _preset: &str) {
        self.live_mode = "off".to_string();
        self.hue_shift = "off".to_string();
        self.wp_mode = "color".to_string();
        let _ = write_dotted_batch(
            &app_cfg_path("desktop"),
            &[
                ("wallpaper.mode", json!("color")),
                ("wallpaper.image", json!("")),
                ("wallpaper.live", json!("off")),
                ("wallpaper_hue_shift", json!("off")),
            ],
        );
        notify_desktop_daemon_reload();
    }

    pub fn set_slide_folder(&mut self, folder: &str) {
        self.slide_folder = folder.to_string();
        self.wp_mode = "slideshow".into();
        let _ = write_dotted_batch(
            &app_cfg_path("desktop"),
            &[
                ("wallpaper.mode", json!("slideshow")),
                ("wallpaper.slideshow.folder", json!(folder)),
                ("wallpaper.slideshow.source", json!("folder")),
            ],
        );
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_slide_interval(&mut self, mins: u32) {
        self.slide_interval_min = mins.clamp(1, 1440);
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "wallpaper.slideshow.interval_min",
            json!(self.slide_interval_min),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_slide_shuffle(&mut self, on: bool) {
        self.slide_shuffle = on;
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "wallpaper.slideshow.shuffle",
            json!(on),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_live_speed(&mut self, speed: f64) {
        self.live_speed = speed.clamp(0.1, 4.0);
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_speed", json!(self.live_speed));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    /// Pick the live scenes' colour theme; unknown values fall back to `"default"`.
    pub fn set_live_fps(&mut self, fps: i32) {
        self.live_fps = fps.clamp(MIN_LIVE_FPS, MAX_LIVE_FPS);
        let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_fps", json!(self.live_fps));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    /// `Sync (<Hz>)` pill shown as active when the cap matches a non-preset display refresh rate
    /// (e.g. 160, 165, 180, 240 Hz) and the user hasn't explicitly opened `Custom`.
    pub fn live_fps_sync_active(&self) -> bool {
        !self.fps_custom_open && self.live_fps == self.monitor_hz && !is_preset_live_fps(self.live_fps)
    }

    /// `Custom` pill shown as active: explicitly opened, or the saved cap matches neither a preset
    /// nor the live monitor refresh rate.
    pub fn live_fps_custom_active(&self) -> bool {
        self.fps_custom_open || (!is_preset_live_fps(self.live_fps) && self.live_fps != self.monitor_hz)
    }

    /// Preset pill clicked: leave custom mode and apply the preset.
    pub fn choose_preset_live_fps(&mut self, fps: i32) {
        self.fps_custom_open = false;
        self.fps_edit = None;
        self.fps_sel = TextFieldCursor::default();
        self.set_live_fps(fps);
    }

    /// `Custom` pill clicked: show the stepper and focus the typed field with the current cap.
    pub fn open_custom_live_fps(&mut self) {
        self.fps_custom_open = true;
        let s = self.live_fps.to_string();
        self.fps_sel = TextFieldCursor::at_end(&s);
        self.fps_edit = Some(s);
    }

    /// `−` / `+` stepper (also Up/Down while typing). Commits any pending typed value first.
    pub fn step_live_fps(&mut self, dir: i32) {
        self.commit_fps_edit();
        self.fps_custom_open = true;
        let next = step_live_fps_value(self.live_fps, dir);
        if next != self.live_fps {
            self.set_live_fps(next);
        }
    }

    /// Insert a typed digit into the focused custom FPS field at the caret (max 4 digits: `2000`).
    pub fn fps_edit_push(&mut self, c: char) -> bool {
        let Some(buf) = self.fps_edit.as_mut() else {
            return false;
        };
        let mut ch_buf = [0u8; 4];
        let s = c.encode_utf8(&mut ch_buf);
        self.fps_sel
            .insert_filtered(buf, s, LIVE_FPS_MAX_DIGITS, |ch| ch.is_ascii_digit().then_some(ch))
    }

    pub fn fps_edit_paste(&mut self, pasted: &str) -> bool {
        let Some(buf) = self.fps_edit.as_mut() else {
            return false;
        };
        self.fps_sel
            .insert_filtered(buf, pasted, LIVE_FPS_MAX_DIGITS, |ch| ch.is_ascii_digit().then_some(ch))
    }

    pub fn fps_edit_backspace(&mut self) -> bool {
        let Some(buf) = self.fps_edit.as_mut() else {
            return false;
        };
        self.fps_sel.backspace(buf, false, 0)
    }

    pub fn fps_edit_backspace_word(&mut self) -> bool {
        let Some(buf) = self.fps_edit.as_mut() else {
            return false;
        };
        self.fps_sel.backspace(buf, true, 0)
    }

    pub fn fps_edit_delete(&mut self, ctrl: bool) -> bool {
        let Some(buf) = self.fps_edit.as_mut() else {
            return false;
        };
        self.fps_sel.delete_forward(buf, ctrl, 0)
    }

    /// Unfocus the typed field, applying its value (clamped to `5..=2000`). Returns `true` when
    /// the saved cap changed. Empty input simply restores the current value.
    pub fn commit_fps_edit(&mut self) -> bool {
        self.fps_sel = TextFieldCursor::default();
        let Some(buf) = self.fps_edit.take() else {
            return false;
        };
        match parse_custom_live_fps(&buf) {
            Some(v) if v != self.live_fps => {
                self.fps_custom_open = true;
                self.set_live_fps(v);
                true
            }
            _ => false,
        }
    }

    pub fn set_pause_on_covered(&mut self, on: bool) {
        self.pause_on_covered = on;
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "wallpaper.pause_on_covered",
            json!(on),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_pause_on_battery(&mut self, on: bool) {
        self.pause_on_battery = on;
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "wallpaper.pause_on_battery",
            json!(on),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_solar_display(&mut self, orbits: bool, asteroids: bool) {
        self.solar_orbits = orbits;
        self.solar_asteroids = asteroids;
        let cfg_p = app_cfg_path("desktop");
        let _ = write_dotted(&cfg_p, "wallpaper.solar_orbits", json!(orbits));
        let _ = write_dotted(&cfg_p, "wallpaper.solar_asteroids", json!(asteroids));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_pause_in_games(&mut self, on: bool) {
        self.pause_in_games = on;
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "wallpaper.pause_in_games",
            json!(on),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_screensaver_minutes(&mut self, minutes: u32) {
        let clamped = minutes.min(1440);
        self.screensaver_minutes = clamped;
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "screensaver.minutes",
            json!(clamped),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_screensaver_scene(&mut self, scene: &str) {
        let normalized = if scene.trim().is_empty() || scene.eq_ignore_ascii_case("same") {
            "same".to_string()
        } else if is_procedural_live_scene(scene) {
            scene.to_string()
        } else {
            "same".to_string()
        };
        self.screensaver_scene = normalized.clone();
        let _ = write_dotted(
            &app_cfg_path("desktop"),
            "screensaver.scene",
            json!(normalized),
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    /// Trigger an immediate fullscreen live screensaver preview via `thanksos-desktop` IPC,
    /// falling back to spawning `thanksos-desktop --preview-screensaver` if the daemon is not running.
    pub fn preview_screensaver(&self) {
        if is_external_spawn_blocked() {
            return;
        }
        let sock = crate::socket_path();
        if matches!(
            ipc::ask(&sock, "PREVIEW-SCREENSAVER", Duration::from_millis(300)),
            ipc::AskResult::NoServer
        ) {
            let _ = paths::spawn_reaped(
                paths::self_command(crate::APP)
                    .arg("--preview-screensaver")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null()),
            );
        }
    }

    // ---- Section 2 mutations ----

    /// Clear curated Theme Preset taskbar color overrides (`colors.background`, `colors.text` in
    /// `taskbar/config.json`, and `taskbar_bg` in `shell/theme.json`) so user edits to Taskbar
    /// colors or Light/Dark mode are never silently shadowed.
    fn clear_taskbar_preset_overrides() {
        let tpath = app_cfg_path("taskbar");
        let _ = config::merge_write(&tpath, &Map::new(), &["colors.background", "colors.text"], true);
        let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["taskbar_bg"], true);
    }

    fn write_theme_file(&self) {
        let mut obj = Map::new();
        obj.insert("apps".into(), json!(self.apps_mode.as_str()));
        obj.insert("shell".into(), json!(self.shell_mode.as_str()));
        obj.insert("accent".into(), json!(self.accent));
        let _ = config::merge_write(&theme::theme_file(), &obj, &[], true);
        reload_theme_daemons();
    }

    /// Atomically update `"ui_style"` (`"classic"` | `"modern"`) in `theme.json`,
    /// preserving `apps`, `shell`, `accent`, and any sibling keys, then notify live daemons.
    pub fn set_ui_style(&mut self, style: UiStyle) {
        self.ui_style = style;
        self.sync_default_frame_title();
        let mut obj = Map::new();
        obj.insert("ui_style".into(), json!(style.as_str()));
        let _ = config::merge_write(&theme::theme_file(), &obj, &[], true);
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        reload_theme_daemons();
        notify_frames(&["--sync-accent"]);
        notify_desktop_daemon_reload();
    }

    pub fn set_color_mode(&mut self, idx: usize) {
        match idx {
            0 => {
                self.custom_mode_open = false;
                self.apps_mode = ThemeMode::Light;
                self.shell_mode = ThemeMode::Light;
                self.sync_default_frame_title();
                Self::clear_taskbar_preset_overrides();
                self.clear_active_theme_badge();
                self.mark_session_dirty();
                self.write_theme_file();
                spawn_detached_safe(
                    "thanksos-taskbar",
                    &["--set", "colors.background=null", "colors.text=null"],
                );
            }
            1 => {
                self.custom_mode_open = false;
                self.apps_mode = ThemeMode::Dark;
                self.shell_mode = ThemeMode::Dark;
                self.sync_default_frame_title();
                Self::clear_taskbar_preset_overrides();
                self.clear_active_theme_badge();
                self.mark_session_dirty();
                self.write_theme_file();
                spawn_detached_safe(
                    "thanksos-taskbar",
                    &["--set", "colors.background=null", "colors.text=null"],
                );
            }
            _ => {
                self.custom_mode_open = true;
            }
        }
    }

    pub fn set_shell_mode(&mut self, mode: ThemeMode) {
        self.custom_mode_open = true;
        self.shell_mode = mode;
        Self::clear_taskbar_preset_overrides();
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        self.write_theme_file();
        spawn_detached_safe(
            "thanksos-taskbar",
            &["--set", "colors.background=null", "colors.text=null"],
        );
    }

    pub fn set_apps_mode(&mut self, mode: ThemeMode) {
        self.custom_mode_open = true;
        self.apps_mode = mode;
        self.sync_default_frame_title();
        Self::clear_taskbar_preset_overrides();
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        self.write_theme_file();
        spawn_detached_safe(
            "thanksos-taskbar",
            &["--set", "colors.background=null", "colors.text=null"],
        );
    }

    pub fn set_palette_target(&mut self, target: PaletteTarget) {
        self.palette_target = target;
        self.clear_status();
    }

    /// Pick a color for the active `palette_target`:
    /// - `None` => Reset to default
    /// - `Some("follow")` => Follow shell accent (Frames / Taskbar)
    /// - `Some("#rrggbb")` => Set explicit hex color
    pub fn pick_palette_color(&mut self, choice: Option<&str>) {
        match self.palette_target {
            PaletteTarget::Accent => {
                let next = choice
                    .and_then(theme::parse_hex)
                    .unwrap_or_else(|| DEFAULT_ACCENT.to_string());
                self.accent = next;
                self.write_theme_file();
                notify_frames(&["--sync-accent"]);
            }
            PaletteTarget::Frames => {
                let fpath = app_cfg_path("frames");
                match choice {
                    Some("follow") => {
                        self.frames_follow_accent = true;
                        let _ = write_dotted(&fpath, "title_follow_accent", json!(true));
                        notify_frames(&["--set", "title_follow_accent", "true"]);
                    }
                    None => {
                        self.frames_follow_accent = false;
                        self.frames_title_custom = None;
                        self.frames_title_active = themes_gallery::rgb_to_hex(self.default_frame_title_rgb());
                        let _ = write_dotted_batch(
                            &fpath,
                            &[
                                ("title_follow_accent", json!(false)),
                                ("title_active", Value::Null),
                            ],
                        );
                        notify_frames(&["--set", "title_follow_accent", "false", "title_active", "default"]);
                    }
                    Some(hex) => {
                        if let Some(norm) = theme::parse_hex(hex) {
                            self.frames_follow_accent = false;
                            self.frames_title_custom = Some(norm.clone());
                            self.frames_title_active = norm.clone();
                            let _ = write_dotted_batch(
                                &fpath,
                                &[
                                    ("title_follow_accent", json!(false)),
                                    ("title_active", json!(norm)),
                                ],
                            );
                            notify_frames(&[
                                "--set",
                                "title_follow_accent",
                                "false",
                                "title_active",
                                &self.frames_title_active,
                            ]);
                        }
                    }
                }
            }
            PaletteTarget::Taskbar => {
                let tpath = app_cfg_path("taskbar");
                match choice {
                    None => {
                        self.taskbar_accent_on = false;
                        self.taskbar_accent_color = None;
                        let mut patch = Map::new();
                        patch.insert("accent".into(), json!(false));
                        patch.insert("colors.accent".into(), Value::Null);
                        let _ = config::merge_write(
                            &tpath,
                            &patch,
                            &["colors.background", "colors.text"],
                            true,
                        );
                        let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["taskbar_bg"], true);
                        spawn_detached_safe(
                            "thanksos-taskbar",
                            &[
                                "--set",
                                "accent=false",
                                "colors.accent=null",
                                "colors.background=null",
                                "colors.text=null",
                            ],
                        );
                    }
                    Some("follow") => {
                        self.taskbar_accent_on = true;
                        self.taskbar_accent_color = None;
                        let mut patch = Map::new();
                        patch.insert("accent".into(), json!(true));
                        patch.insert("colors.accent".into(), Value::Null);
                        let _ = config::merge_write(
                            &tpath,
                            &patch,
                            &["colors.background", "colors.text"],
                            true,
                        );
                        let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["taskbar_bg"], true);
                        spawn_detached_safe(
                            "thanksos-taskbar",
                            &[
                                "--set",
                                "accent=true",
                                "colors.accent=null",
                                "colors.background=null",
                                "colors.text=null",
                            ],
                        );
                    }
                    Some(hex) => {
                        if let Some(norm) = theme::parse_hex(hex) {
                            self.taskbar_accent_on = true;
                            self.taskbar_accent_color = Some(norm.clone());
                            let mut patch = Map::new();
                            patch.insert("accent".into(), json!(true));
                            patch.insert("colors.accent".into(), json!(norm));
                            let _ = config::merge_write(
                                &tpath,
                                &patch,
                                &["colors.background", "colors.text"],
                                true,
                            );
                            let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["taskbar_bg"], true);
                            let arg = format!("colors.accent={norm}");
                            spawn_detached_safe(
                                "thanksos-taskbar",
                                &[
                                    "--set",
                                    "accent=true",
                                    &arg,
                                    "colors.background=null",
                                    "colors.text=null",
                                ],
                            );
                        }
                    }
                }
            }
        }
        self.clear_active_theme_badge();
        self.mark_session_dirty();
    }

    /// Turn `Accent colour on taskbar and title bars` on or off. Writes the taskbar `accent`
    /// flag (clearing curated theme preset overrides so the toggle always takes effect) and
    /// the frames `title_follow_accent` flag.
    pub fn set_accent_on_bars(&mut self, on: bool) {
        self.taskbar_accent_on = on;
        self.frames_follow_accent = on;
        let mut tpatch = Map::new();
        tpatch.insert("accent".into(), json!(on));
        let _ = config::merge_write(
            &app_cfg_path("taskbar"),
            &tpatch,
            &["colors.background", "colors.text"],
            true,
        );
        let _ = config::merge_write(&theme::theme_file(), &Map::new(), &["taskbar_bg"], true);
        let _ = write_dotted(&app_cfg_path("frames"), "title_follow_accent", json!(on));
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        let targ = format!("accent={on}");
        spawn_detached_safe(
            "thanksos-taskbar",
            &["--set", &targ, "colors.background=null", "colors.text=null"],
        );
        let fval = if on { "true" } else { "false" };
        notify_frames(&["--set", "title_follow_accent", fval]);
    }

    /// Control 2: window corner radius. Writes only frames `corner_radius`.
    pub fn set_corner_radius(&mut self, radius: i32) {
        let val = radius.clamp(0, 24);
        self.frames_corner_radius = val;
        let _ = write_dotted(&app_cfg_path("frames"), "corner_radius", json!(val));
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        let s = val.to_string();
        notify_frames(&["--set", "corner_radius", &s]);
    }

    pub fn set_buttons_left(&mut self, on: bool) {
        let side = if on { "left" } else { "right" };
        self.frames_button_side = side.into();
        let _ = write_dotted(&app_cfg_path("frames"), "button_side", json!(side));
        self.mark_session_dirty();
        notify_frames(&["--set", "button_side", side]);
    }

    pub fn set_button_style(&mut self, style: &str) {
        let style = normalize_button_style(style);
        self.frames_button_style = style.into();
        let _ = write_dotted(&app_cfg_path("frames"), "button_style", json!(style));
        self.mark_session_dirty();
        // Only the window manager knows the button styles: no arguments for the older frames tool.
        notify_frames(&[]);
    }

    pub fn set_window_physics(&mut self, mode: &str) {
        let mode = normalize_window_physics(mode);
        self.frames_window_physics = mode.into();
        let _ = write_dotted(&app_cfg_path("frames"), "window_physics", json!(mode));
        self.mark_session_dirty();
        notify_frames(&[]);
    }

    pub fn set_taskbar_style(&mut self, style: &str) {
        if style != "classic" && style != "modern" {
            return;
        }
        self.taskbar_style = style.into();
        let _ = write_dotted(&app_cfg_path("taskbar"), "style", json!(style));
        self.clear_active_theme_badge();
        self.mark_session_dirty();
        let arg = format!("style={style}");
        spawn_detached_safe("thanksos-taskbar", &["--set", &arg]);
    }

    pub fn set_taskbar_alignment(&mut self, align: &str) {
        if align != "left" && align != "center" {
            return;
        }
        self.taskbar_alignment = align.into();
        let _ = write_dotted(&app_cfg_path("taskbar"), "alignment", json!(align));
        self.mark_session_dirty();
        let arg = format!("alignment={align}");
        spawn_detached_safe("thanksos-taskbar", &["--set", &arg]);
    }

    /// Control 4: Start menu layout. Writes only startmenu `layout`.
    pub fn set_startmenu_layout(&mut self, layout: &str) {
        let layout = layout.trim();
        if layout != "classic" && layout != "modern" {
            return;
        }
        self.startmenu_layout = layout.into();
        let _ = write_dotted(&app_cfg_path("startmenu"), "layout", json!(layout));
        self.mark_session_dirty();
        let arg = format!("layout={layout}");
        spawn_detached_safe("thanksos-startmenu", &["--set", &arg]);
    }

    // ---- Section 3 mutations ----

    pub fn set_icon_size(&mut self, px: i32) {
        self.icon_size = px.clamp(8, 512);
        let _ = write_dotted(&app_cfg_path("desktop"), "icon_size", json!(self.icon_size));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_show_icons(&mut self, on: bool) {
        self.show_icons = on;
        let _ = write_dotted(&app_cfg_path("desktop"), "show_icons", json!(on));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_auto_arrange(&mut self, on: bool) {
        self.auto_arrange = on;
        let _ = write_dotted(&app_cfg_path("desktop"), "auto_arrange", json!(on));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_align_to_grid(&mut self, on: bool) {
        self.align_to_grid = on;
        let _ = write_dotted(&app_cfg_path("desktop"), "align_to_grid", json!(on));
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }

    pub fn set_folder_style(&mut self, style: &str) {
        if style != "classic" && style != "esports" {
            return;
        }
        self.folder_style = style.into();
        let _ = write_dotted(&app_cfg_path("explorer"), "folder_icons", json!(style));
        let settings_icon = if style == "esports" { "sharp" } else { "line" };
        let _ = write_dotted(&app_cfg_path("settings"), "icon_style", json!(settings_icon));
        self.mark_session_dirty();
        let earg = format!("folder_icons={style}");
        spawn_detached_safe("thanksos-explorer", &["--set", &earg]);
        let sarg = format!("icon_style={settings_icon}");
        spawn_detached_safe("thanksos-settings", &["--set", &sarg]);
        notify_desktop_daemon_reload();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_desktop_icon_settings(
        &mut self,
        pc: bool,
        home: bool,
        trash: bool,
        network: bool,
        control_panel: bool,
        hide_duplicates: bool,
        shortcut_arrow: bool,
    ) {
        self.special_pc = pc;
        self.special_home = home;
        self.special_trash = trash;
        self.special_network = network;
        self.special_control_panel = control_panel;
        self.hide_duplicates = hide_duplicates;
        self.shortcut_arrow = shortcut_arrow;
        let _ = write_dotted_batch(
            &app_cfg_path("desktop"),
            &[
                ("special.pc", json!(pc)),
                ("special.home", json!(home)),
                ("special.trash", json!(trash)),
                ("special.network", json!(network)),
                ("special.control_panel", json!(control_panel)),
                ("hide_duplicates", json!(hide_duplicates)),
                ("shortcut_arrow", json!(shortcut_arrow)),
            ],
        );
        self.mark_session_dirty();
        notify_desktop_daemon_reload();
    }
}

// ---------------------------------------------------------------------------
// Modern Design Tokens (C6 — Titanium Neon) & Code C Drawing Primitives
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

fn sp(logical: i32, scale: f32) -> i32 {
    ((logical as f32) * scale).round() as i32
}

fn clamp_hit(r: Rect, top: i32, bot: i32) -> Option<Rect> {
    let y0 = r.y.max(top);
    let y1 = (r.y + r.h).min(bot);
    if y1 > y0 && r.w > 0 {
        Some(Rect::new(r.x, y0, r.w, y1 - y0))
    } else {
        None
    }
}

fn push_hit(hits: &mut Vec<(HitId, Rect)>, id: HitId, r: Rect, view_h: i32, dry_run: bool) {
    if !dry_run {
        if let Some(cr) = clamp_hit(r, 0, view_h) {
            hits.push((id, cr));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropdownKind {
    WpStyle,
    SlideInterval,
    IconSize,
    ScreensaverScene,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitId {
    ThemeFilter(ThemeFilter),
    ThemeCard(usize),
    ThemesSaveCurrent,
    ThemesCreateOpen,
    ThemesImport,
    CustomThemeCard(usize),
    CustomThemeEdit(usize),
    CustomThemeExport(usize),
    CustomThemeDelete(usize),
    CreatorCancel,
    CreatorNameField,
    CreatorMode(usize),
    CreatorCorners(usize),
    CreatorColorSlot(usize),
    CreatorHexField,
    CreatorSwatch(usize),
    CreatorWpSolid(usize),
    CreatorAutoFixInk,
    CreatorSaveApply,
    CreatorExport,
    Dropdown(DropdownKind),
    PopupOption(DropdownKind, usize),
    BgMode(usize),
    BgSwatch(usize),
    BgCustomColor,
    PictureThumb(usize),
    PictureBrowse,
    HueShift(usize),
    SlideBrowseFolder,
    SlideShuffle,
    SlideNext,
    LivePreset(usize),
    LiveSpeed(usize),
    LiveColor(usize),
    LiveFps(usize),
    LiveFpsSync,
    LiveFpsCustom,
    LiveFpsDec,
    LiveFpsInc,
    LiveFpsField,
    PauseCovered,
    PauseBattery,
    PauseInGames,
    SolarDisplay(usize),
    ScreensaverMinutes(usize),
    ScreensaverPreview,
    ColorMode(usize),
    ShellMode(usize),
    AppsMode(usize),
    PaletteTarget(PaletteTarget),
    PaletteSwatch(usize),
    PaletteCustom,
    PaletteFollow,
    PaletteReset,
    AccentOnBars,
    UiStyle(usize),
    CornerSize(usize),
    StartLayout(usize),
    ButtonsLeft,
    ButtonStyle(usize),
    WindowPhysics(usize),
    TaskbarStyle(usize),
    TaskbarAlign(usize),
    MoreColorSettings,
    Tab(usize),
    ShowIcons,
    AutoArrange,
    AlignGrid,
    FolderStyle(usize),
    DesktopIconSettings,
    FooterLink(usize),
    RevertBtn,
    CloseBtn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatorTextField {
    Name,
    CanvasHex,
    CardHex,
    AccentHex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatorColorSlot {
    Canvas,
    Card,
    Accent,
}

impl CreatorColorSlot {
    pub const ALL: [Self; 3] = [Self::Canvas, Self::Card, Self::Accent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Canvas => i18n::tr("Canvas"),
            Self::Card => i18n::tr("Card"),
            Self::Accent => i18n::tr("Accent"),
        }
    }

    pub const fn text_field(self) -> CreatorTextField {
        match self {
            Self::Canvas => CreatorTextField::CanvasHex,
            Self::Card => CreatorTextField::CardHex,
            Self::Accent => CreatorTextField::AccentHex,
        }
    }
}

pub const CREATOR_CANVAS_SWATCHES: [&str; 10] = [
    "#07090c", "#0b1018", "#0a0b16", "#1c232b", "#1c1714", "#181818", "#faf5eb", "#f3ece1",
    "#fdf5f7", "#f2f7fc",
];

pub const CREATOR_CARD_SWATCHES: [&str; 10] = [
    "#14181f", "#101826", "#131528", "#252e38", "#26201b", "#222222", "#fffdf8", "#fcf8f2",
    "#ffffff", "#eef4fc",
];

pub const CREATOR_ACCENT_SWATCHES: [&str; 10] = [
    "#000000", "#00d4ff", "#14f195", "#64b5f6", "#c85a32", "#5e7a52", "#d96b90", "#e53935",
    "#f59e0b", "#8b5cf6",
];

pub const CREATOR_SOLID_COLORS: [&str; 8] = [
    "#07090c", "#0b1526", "#1b2432", "#2b1c14", "#4a372d", "#3e4a3c", "#334e73", "#181818",
];

/// Interactive state for the inline/modal Custom Theme Creator inside Personalization.
#[derive(Debug, Clone)]
pub struct ThemeCreatorState {
    pub theme: CustomTheme,
    pub editing_id: Option<String>,
    existing_ids: Vec<String>,
    pub scroll_y: i32,
    pub focused_field: Option<CreatorTextField>,
    pub active_color_slot: CreatorColorSlot,
    pub hex_buf: String,
    pub name_sel: TextFieldCursor,
    pub hex_sel: TextFieldCursor,
    pub saved_solid_hex: String,
    pub status_msg: String,
    pub is_error: bool,
}

impl ThemeCreatorState {
    fn from_theme_inner(
        theme: CustomTheme,
        st: &PersonalizeState,
        editing_id: Option<String>,
        initial_name: Option<String>,
    ) -> Self {
        let existing_ids: Vec<String> = st.user_themes.iter().map(|t| t.id.clone()).collect();
        let saved_solid_hex = if theme.wallpaper_mode == "color" {
            theme
                .wallpaper_color
                .clone()
                .unwrap_or_else(|| st.wp_color.clone())
        } else {
            themes_gallery::rgb_to_hex(theme.surface_bg)
        };

        let hex_buf = themes_gallery::rgb_to_hex(theme.surface_bg);
        let name_sel = TextFieldCursor::at_end(&theme.name);
        let hex_sel = TextFieldCursor::at_end(&hex_buf);
        let mut s = Self {
            theme,
            editing_id,
            existing_ids,
            scroll_y: 0,
            focused_field: None,
            active_color_slot: CreatorColorSlot::Canvas,
            hex_buf,
            name_sel,
            hex_sel,
            saved_solid_hex,
            status_msg: String::new(),
            is_error: false,
        };
        if let Some(name) = initial_name {
            s.set_name(&name);
        } else {
            s.refresh_slug();
        }
        s.sync_derived();
        s
    }

    /// Seed a new Custom Theme Creator session from the user's current live desktop setup.
    pub fn from_current(st: &PersonalizeState) -> Self {
        let mut theme = CustomTheme::capture_current("My Custom Theme", "User");
        let existing_ids: HashSet<&str> = st.user_themes.iter().map(|t| t.id.as_str()).collect();
        let mut initial_name = theme.name.clone();
        if existing_ids.contains(theme.id.as_str()) {
            for n in 2u32..=999 {
                let cand_name = format!("My Custom Theme {n}");
                let cand_id = themes_gallery::slugify_theme_id(&cand_name);
                if !existing_ids.contains(cand_id.as_str()) {
                    initial_name = cand_name;
                    break;
                }
            }
        }
        theme.tagline = "Custom theme designed in Personalization Studio".to_string();
        Self::from_theme_inner(theme, st, None, Some(initial_name))
    }

    /// Open an existing saved [`CustomTheme`] in the Custom Theme Creator for editing in place.
    pub fn from_custom(custom: &CustomTheme, st: &PersonalizeState) -> Self {
        Self::from_theme_inner(custom.clone(), st, Some(custom.id.clone()), None)
    }

    pub fn contrast_report(&self) -> themes_gallery::ThemeContrastReport {
        themes_gallery::contrast_report(&self.theme)
    }

    pub fn min_primary_contrast(&self) -> f64 {
        let rep = self.contrast_report();
        rep.surface_contrast.min(rep.card_contrast)
    }

    pub fn slot_rgb(&self, slot: CreatorColorSlot) -> (u8, u8, u8) {
        match slot {
            CreatorColorSlot::Canvas => self.theme.surface_bg,
            CreatorColorSlot::Card => self.theme.card_bg,
            CreatorColorSlot::Accent => theme::hex_to_rgb(&self.theme.accent_hex).unwrap_or((0, 120, 215)),
        }
    }

    pub fn slot_hex(&self, slot: CreatorColorSlot) -> String {
        match slot {
            CreatorColorSlot::Canvas => themes_gallery::rgb_to_hex(self.theme.surface_bg),
            CreatorColorSlot::Card => themes_gallery::rgb_to_hex(self.theme.card_bg),
            CreatorColorSlot::Accent => self.theme.accent_hex.clone(),
        }
    }

    pub fn slot_swatches(&self) -> [&'static str; 10] {
        match self.active_color_slot {
            CreatorColorSlot::Canvas => CREATOR_CANVAS_SWATCHES,
            CreatorColorSlot::Card => CREATOR_CARD_SWATCHES,
            CreatorColorSlot::Accent => CREATOR_ACCENT_SWATCHES,
        }
    }

    fn sync_derived(&mut self) {
        let accent_rgb = theme::hex_to_rgb(&self.theme.accent_hex).unwrap_or((0, 120, 215));
        let wp_rgb = match self.theme.wallpaper_mode.as_str() {
            "color" => self
                .theme
                .wallpaper_color
                .as_deref()
                .and_then(theme::hex_to_rgb)
                .unwrap_or(self.theme.surface_bg),
            "live" => LIVE_COLORS
                .iter()
                .find(|(k, _, _)| Some(*k) == self.theme.wallpaper_color.as_deref())
                .and_then(|(_, _, dot)| *dot)
                .unwrap_or(accent_rgb),
            _ => mix_rgb(self.theme.surface_bg, accent_rgb, 0.35),
        };
        self.theme.preview_swatches = [wp_rgb, self.theme.surface_bg, self.theme.card_bg, accent_rgb];
        self.theme.category = if !self.theme.rounded_corners {
            if self.theme.dark_mode && self.theme.surface_bg.0 <= 0x12 {
                ThemeCategory::EsportsDark
            } else {
                ThemeCategory::ClassicCrisp
            }
        } else if !self.theme.dark_mode {
            if self.theme.surface_bg.0 > self.theme.surface_bg.2.saturating_add(6) {
                ThemeCategory::CozyWarm
            } else {
                ThemeCategory::PastelSoft
            }
        } else {
            ThemeCategory::Signature
        };
    }

    fn refresh_slug(&mut self) {
        let refs: Vec<&str> = self.existing_ids.iter().map(String::as_str).collect();
        self.theme.id = themes_gallery::unique_custom_theme_id(
            &self.theme.name,
            &refs,
            self.editing_id.as_deref(),
        );
    }

    pub fn set_name(&mut self, name: &str) {
        let mut clean = String::new();
        for ch in name.chars() {
            if ch.is_control()
                || matches!(ch, '<' | '>')
                || ('\u{202A}'..='\u{202E}').contains(&ch)
                || ('\u{2066}'..='\u{2069}').contains(&ch)
            {
                continue;
            }
            if clean.chars().count() >= 40 {
                break;
            }
            clean.push(ch);
        }
        self.theme.name = clean;
        self.name_sel.set_end(&self.theme.name);
        self.refresh_slug();
        self.status_msg.clear();
        self.is_error = false;
    }

    fn is_valid_name_char(ch: char) -> bool {
        !ch.is_control()
            && !matches!(ch, '<' | '>')
            && !('\u{202A}'..='\u{202E}').contains(&ch)
            && !('\u{2066}'..='\u{2069}').contains(&ch)
    }

    pub fn push_name_char(&mut self, ch: char) -> bool {
        let mut buf = [0u8; 4];
        self.insert_name_str(ch.encode_utf8(&mut buf))
    }

    pub fn insert_name_str(&mut self, s: &str) -> bool {
        let changed = self.name_sel.insert_filtered(
            &mut self.theme.name,
            s,
            40,
            |ch| Self::is_valid_name_char(ch).then_some(ch),
        );
        if changed {
            self.refresh_slug();
            self.status_msg.clear();
            self.is_error = false;
        }
        changed
    }

    pub fn backspace_name(&mut self) -> bool {
        self.backspace_name_ex(false)
    }

    pub fn backspace_name_ex(&mut self, ctrl: bool) -> bool {
        let changed = self.name_sel.backspace(&mut self.theme.name, ctrl, 0);
        if changed {
            self.refresh_slug();
            self.status_msg.clear();
            self.is_error = false;
        }
        changed
    }

    pub fn delete_name_ex(&mut self, ctrl: bool) -> bool {
        let changed = self.name_sel.delete_forward(&mut self.theme.name, ctrl, 0);
        if changed {
            self.refresh_slug();
            self.status_msg.clear();
            self.is_error = false;
        }
        changed
    }

    pub fn focus_name(&mut self) {
        self.focused_field = Some(CreatorTextField::Name);
        self.name_sel.set_end(&self.theme.name);
    }

    pub fn focus_hex(&mut self) {
        self.hex_buf = self.slot_hex(self.active_color_slot);
        self.hex_sel.set_end(&self.hex_buf);
        self.focused_field = Some(self.active_color_slot.text_field());
    }

    pub fn select_slot(&mut self, slot: CreatorColorSlot) {
        self.active_color_slot = slot;
        self.hex_buf = self.slot_hex(slot);
        self.hex_sel.set_end(&self.hex_buf);
        if matches!(
            self.focused_field,
            Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
        ) {
            self.focused_field = Some(slot.text_field());
        }
    }

    pub fn set_slot_hex(&mut self, slot: CreatorColorSlot, hex: &str) -> bool {
        let Some(norm) = theme::parse_hex(hex) else {
            return false;
        };
        let Some(rgb) = theme::hex_to_rgb(&norm) else {
            return false;
        };
        match slot {
            CreatorColorSlot::Canvas => self.theme.surface_bg = rgb,
            CreatorColorSlot::Card => self.theme.card_bg = rgb,
            CreatorColorSlot::Accent => self.theme.accent_hex = norm.clone(),
        }
        if slot == self.active_color_slot {
            self.hex_buf = norm;
            self.hex_sel.set_end(&self.hex_buf);
        }
        self.sync_derived();
        self.status_msg.clear();
        self.is_error = false;
        true
    }

    pub fn push_hex_char(&mut self, ch: char) -> bool {
        let mut buf = [0u8; 4];
        self.insert_hex_str(ch.encode_utf8(&mut buf))
    }

    pub fn insert_hex_str(&mut self, s: &str) -> bool {
        if !matches!(
            self.focused_field,
            Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
        ) {
            return false;
        }
        let cleaned: String = s
            .chars()
            .filter_map(|c| {
                if c == '#' {
                    Some('#')
                } else if c.is_ascii_hexdigit() {
                    Some(c.to_ascii_lowercase())
                } else {
                    None
                }
            })
            .collect();
        if cleaned.is_empty() {
            return false;
        }
        if self.hex_sel.has_selection(&self.hex_buf) {
            let (a, _) = self.hex_sel.sel_range(&self.hex_buf);
            self.hex_sel.delete_selection(&mut self.hex_buf);
            if a == 0 && !cleaned.starts_with('#') && !self.hex_buf.starts_with('#') {
                self.hex_buf.insert(0, '#');
                self.hex_sel.cursor = 1;
                self.hex_sel.sel_anchor = 1;
            }
        }
        let mut changed = false;
        for ch in cleaned.chars() {
            if ch == '#' {
                if !self.hex_buf.starts_with('#') && self.hex_buf.len() < 7 {
                    self.hex_buf.insert(0, '#');
                    self.hex_sel.cursor = (self.hex_sel.cursor + 1).min(self.hex_buf.len());
                    self.hex_sel.sel_anchor = self.hex_sel.cursor;
                    changed = true;
                }
                continue;
            }
            if self.hex_buf.is_empty() {
                self.hex_buf.push('#');
                self.hex_sel.cursor = 1;
                self.hex_sel.sel_anchor = 1;
            } else if self.hex_buf.starts_with('#') && self.hex_sel.cursor == 0 {
                self.hex_sel.cursor = 1;
                self.hex_sel.sel_anchor = 1;
            }
            if self.hex_buf.len() >= 7 {
                break;
            }
            let pos = self.hex_sel.cursor.min(self.hex_buf.len());
            self.hex_buf.insert(pos, ch);
            self.hex_sel.cursor = pos + 1;
            self.hex_sel.sel_anchor = self.hex_sel.cursor;
            changed = true;
        }
        if changed && self.hex_buf.len() == 7 {
            let candidate = self.hex_buf.clone();
            self.set_slot_hex(self.active_color_slot, &candidate);
        }
        changed
    }

    pub fn backspace_hex(&mut self) -> bool {
        self.backspace_hex_ex(false)
    }

    pub fn backspace_hex_ex(&mut self, ctrl: bool) -> bool {
        if !matches!(
            self.focused_field,
            Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
        ) {
            return false;
        }
        self.hex_sel.backspace(&mut self.hex_buf, ctrl, 1)
    }

    pub fn delete_hex_ex(&mut self, ctrl: bool) -> bool {
        if !matches!(
            self.focused_field,
            Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
        ) {
            return false;
        }
        self.hex_sel.delete_forward(&mut self.hex_buf, ctrl, 1)
    }

    pub fn set_dark_mode(&mut self, dark: bool) {
        if self.theme.dark_mode != dark {
            self.theme.dark_mode = dark;
            if dark {
                if color_is_light(self.theme.surface_bg) {
                    self.theme.surface_bg = (0x0b, 0x10, 0x18);
                }
                if color_is_light(self.theme.card_bg) {
                    self.theme.card_bg = (0x12, 0x18, 0x26);
                }
                self.theme.frame_tint_hex = None;
                self.theme.taskbar_tint_hex = None;
            } else {
                if !color_is_light(self.theme.surface_bg) {
                    self.theme.surface_bg = (0xf5, 0xf6, 0xf9);
                }
                if !color_is_light(self.theme.card_bg) {
                    self.theme.card_bg = (0xff, 0xff, 0xff);
                }
                let frame_tint = mix_rgb(self.theme.surface_bg, (0x00, 0x00, 0x00), 0.05);
                let tb_tint = mix_rgb(self.theme.surface_bg, (0x00, 0x00, 0x00), 0.04);
                self.theme.frame_tint_hex = Some(themes_gallery::rgb_to_hex(frame_tint));
                self.theme.taskbar_tint_hex = Some(themes_gallery::rgb_to_hex(tb_tint));
            }
            themes_gallery::auto_fix_ink(&mut self.theme);
            self.hex_buf = self.slot_hex(self.active_color_slot);
            self.sync_derived();
        }
        self.status_msg.clear();
        self.is_error = false;
    }

    pub fn set_rounded_corners(&mut self, rounded: bool) {
        self.theme.rounded_corners = rounded;
        self.sync_derived();
        self.status_msg.clear();
        self.is_error = false;
    }

    pub fn set_solid_color(&mut self, hex: &str) {
        if let Some(norm) = theme::parse_hex(hex) {
            self.saved_solid_hex = norm.clone();
            self.theme.wallpaper_mode = "color".to_string();
            self.theme.wallpaper_scene = None;
            self.theme.wallpaper_color = Some(norm);
            self.sync_derived();
            self.status_msg.clear();
            self.is_error = false;
        }
    }

    pub fn auto_fix_ink(&mut self) {
        themes_gallery::auto_fix_ink(&mut self.theme);
        self.status_msg =
            i18n::tr("Adjusted text & muted ink to pass WCAG AA (>= 4.5:1)").to_string();
        self.is_error = false;
    }

    pub fn export_to_path(&mut self, dst: &Path) -> Result<(), String> {
        self.refresh_slug();
        themes_gallery::export_theme_file(&self.theme, dst)?;
        self.status_msg =
            i18n::tr("Exported to {path}").replace("{path}", &dst.display().to_string());
        self.is_error = false;
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct OpenDropdown {
    kind: DropdownKind,
    anchor: Rect,
    options: Vec<String>,
    selected: usize,
}

#[derive(Clone, Copy)]
struct FrameStyle<'a> {
    tok: &'a ModernTokens,
    scale: f32,
    view_h: i32,
    hover: Option<HitId>,
    pressed: Option<HitId>,
    open_dd: Option<&'a OpenDropdown>,
}

impl<'a> FrameStyle<'a> {
    fn is_pressed(&self, hit: HitId) -> bool {
        self.pressed == Some(hit) && self.hover == Some(hit)
    }
}

struct SegItem<'a> {
    label: &'a str,
    hit: HitId,
    active: bool,
    dot: Option<(u8, u8, u8)>,
}

fn draw_chevron(surf: &mut ShmSurface, cx: i32, cy: i32, scale: f32, col: (u8, u8, u8), up: bool) {
    let half = (3.5 * scale).round().max(2.0) as i32;
    for d in 0..=half {
        let span = if up { d } else { half - d };
        let w = span * 2 + 1;
        surf.fill_rect(cx - span, cy - half / 2 + d, w.max(1), 1, col);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_swatch_dot(
    surf: &mut ShmSurface,
    cx: i32,
    cy: i32,
    diam: i32,
    dot: (u8, u8, u8),
    bg_is_accent: bool,
    tok: &ModernTokens,
    scale: f32,
) {
    let r = diam / 2;
    let dx = cx - r;
    let dy = cy - r;
    fill_rounded_rect(surf, dx, dy, diam, diam, r, dot);
    let t1 = sp(1, scale).max(1);
    let ring = if bg_is_accent {
        Some(tok.accent_ink)
    } else {
        swatch_outline(dot, tok.is_light, false, scale).map(|(c, _)| c)
    };
    if let Some(rc) = ring {
        stroke_rounded_rect(surf, dx, dy, diam, diam, r, t1, rc);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_label_line(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    x: i32,
    y: i32,
    max_w: i32,
    lpx: f32,
    role: FontRole,
    s: &str,
    col: (u8, u8, u8),
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let (asc, _, lh) = text.line_metrics(lpx, fs.scale, role);
    if !dry_run && y + lh > 0 && y < fs.view_h {
        let el = text.elide_right(s, max_w, lpx, fs.scale, role);
        surf.draw_text(text, x, y + asc, x + max_w, &el, lpx, fs.scale, role, col);
    }
    lh
}

/// Muted paragraph wrapped at word boundaries to `max_w` (an over-long word is elided).
/// Returns the total height of its lines.
#[allow(clippy::too_many_arguments)]
fn draw_wrapped_lines(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    x: i32,
    y: i32,
    max_w: i32,
    lpx: f32,
    s: &str,
    col: (u8, u8, u8),
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let role = FontRole::UiRegular;
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || text.measure_width(&cand, lpx, fs.scale, role) <= max_w {
            cur = cand;
        } else {
            lines.push(std::mem::replace(&mut cur, word.to_string()));
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let mut h = 0;
    for line in &lines {
        h += draw_label_line(surf, text, x, y + h, max_w, lpx, role, line, col, fs, dry_run);
    }
    h
}

#[allow(clippy::too_many_arguments)]
fn draw_card_header(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    x: i32,
    y: i32,
    inner_w: i32,
    title: &str,
    subtitle: &str,
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let bar_w = sp(3, scale).max(2);
    let bar_gap = sp(9, scale);
    let (asc, _, title_lh) = text.line_metrics(14.5, scale, FontRole::UiBold);
    if !dry_run && y + title_lh > 0 && y < fs.view_h {
        let bar_h = (title_lh - sp(4, scale)).max(sp(12, scale));
        let bar_y = y + (title_lh - bar_h) / 2;
        let bar_rad = if fs.tok.r_pill == 0 { 0 } else { bar_w / 2 };
        fill_rounded_rect(surf, x, bar_y, bar_w, bar_h, bar_rad, fs.tok.accent);
        let tx = x + bar_w + bar_gap;
        let el = text.elide_right(title, inner_w - bar_w - bar_gap, 14.5, scale, FontRole::UiBold);
        surf.draw_text(
            text,
            tx,
            y + asc,
            x + inner_w,
            &el,
            14.5,
            scale,
            FontRole::UiBold,
            fs.tok.text,
        );
    }
    let sub_y = y + title_lh + sp(2, scale);
    let sub_lh = draw_label_line(
        surf,
        text,
        x + bar_w + bar_gap,
        sub_y,
        inner_w - bar_w - bar_gap,
        11.0,
        FontRole::UiRegular,
        subtitle,
        fs.tok.muted,
        fs,
        dry_run,
    );
    title_lh + sp(2, scale) + sub_lh + sp(10, scale)
}

fn draw_divider(
    surf: &mut ShmSurface,
    x: i32,
    y: i32,
    w: i32,
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let h = sp(14, fs.scale);
    let t1 = sp(1, fs.scale).max(1);
    let ly = y + h / 2;
    if !dry_run && ly + t1 > 0 && ly < fs.view_h {
        surf.fill_rect(x, ly, w, t1, fs.tok.border);
    }
    h
}

#[allow(clippy::too_many_arguments)]
fn draw_modern_combo(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    r: Rect,
    value: &str,
    fs: &FrameStyle<'_>,
    hovered: bool,
    open: bool,
    dry_run: bool,
) {
    if dry_run || r.y + r.h <= 0 || r.y >= fs.view_h {
        return;
    }
    let scale = fs.scale;
    let tok = fs.tok;
    let rad = ModernTokens::radius_px(tok.r_input, r.w, r.h, scale);
    let t1 = sp(1, scale).max(1);
    let t2 = sp(2, scale).max(2);
    let bg = if hovered || open { tok.hover } else { tok.card2 };
    let bdr = if open {
        tok.accent
    } else if hovered {
        tok.border_strong
    } else {
        tok.border
    };
    let bw = if open { t2 } else { t1 };
    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg);
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bw, bdr);

    let (asc, desc, _) = text.line_metrics(12.0, scale, FontRole::UiRegular);
    let ty = r.y + (r.h + asc - desc) / 2;
    let pad_l = sp(12, scale);
    let pad_r = sp(28, scale);
    let el = text.elide_right(value, (r.w - pad_l - pad_r).max(16), 12.0, scale, FontRole::UiRegular);
    surf.draw_text(
        text,
        r.x + pad_l,
        ty,
        r.x + r.w - pad_r + sp(4, scale),
        &el,
        12.0,
        scale,
        FontRole::UiRegular,
        tok.text,
    );
    draw_chevron(
        surf,
        r.x + r.w - sp(14, scale),
        r.y + r.h / 2,
        scale,
        if open { tok.accent } else { tok.muted },
        open,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_button_ex(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    r: Rect,
    label: &str,
    tok: &ModernTokens,
    scale: f32,
    hovered: bool,
    pressed: bool,
    active: bool,
    enabled: bool,
    dot_col: Option<(u8, u8, u8)>,
    clip_top: i32,
    clip_bot: i32,
    dry_run: bool,
) {
    if dry_run || r.y + r.h <= clip_top || r.y >= clip_bot {
        return;
    }
    let rad = ModernTokens::radius_px(tok.r_pill, r.w, r.h, scale);
    let t1 = sp(1, scale).max(1);
    let (bg, bdr, fg) = if !enabled {
        (
            mix_rgb(tok.card, tok.canvas, 0.35),
            tok.border,
            mix_rgb(tok.muted, tok.card, 0.45),
        )
    } else if active {
        let fill = if pressed {
            hover_accent_fill(tok, 0.22)
        } else if hovered {
            hover_accent_fill(tok, 0.14)
        } else {
            tok.accent
        };
        (fill, fill, tok.accent_ink)
    } else if pressed {
        (mix_rgb(tok.hover, tok.border_strong, 0.38), tok.border_strong, tok.text)
    } else if hovered {
        (tok.hover, tok.border_strong, tok.text)
    } else {
        (tok.card2, tok.border, tok.text)
    };

    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg);
    if !active || !enabled {
        stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t1, bdr);
    }

    let role = if active && enabled {
        FontRole::UiBold
    } else {
        FontRole::UiRegular
    };
    let (asc, desc, _) = text.line_metrics(11.5, scale, role);
    let tw = text.measure_width(label, 11.5, scale, role);
    let diam = sp(10, scale);
    let dot_gap = sp(7, scale);
    let content_w = tw + if dot_col.is_some() { diam + dot_gap } else { 0 };
    let mut cx = r.x + ((r.w - content_w) / 2).max(sp(10, scale));
    if let Some(dc) = dot_col {
        draw_swatch_dot(surf, cx + diam / 2, r.y + r.h / 2, diam, dc, active && enabled, tok, scale);
        cx += diam + dot_gap;
    }
    let ty = r.y + (r.h + asc - desc) / 2;
    let el = text.elide_right(label, (r.x + r.w - sp(8, scale) - cx).max(12), 11.5, scale, role);
    surf.draw_text(
        text,
        cx,
        ty,
        r.x + r.w - sp(6, scale),
        &el,
        11.5,
        scale,
        role,
        fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_button(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    r: Rect,
    label: &str,
    tok: &ModernTokens,
    scale: f32,
    hovered: bool,
    active: bool,
    enabled: bool,
    dot_col: Option<(u8, u8, u8)>,
    clip_top: i32,
    clip_bot: i32,
    dry_run: bool,
) {
    draw_pill_button_ex(
        surf, text, r, label, tok, scale, hovered, false, active, enabled, dot_col, clip_top,
        clip_bot, dry_run,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_segmented_pills(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    x: i32,
    y: i32,
    max_w: i32,
    items: &[SegItem<'_>],
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> (i32, i32) {
    let scale = fs.scale;
    let tok = fs.tok;
    let seg_h = sp(26, scale);
    let pad = sp(3, scale);

    let mut measure_row = |side_pad: i32, gap: i32, diam: i32, dot_gap: i32, min_w: i32| -> (Vec<i32>, i32) {
        let widths: Vec<i32> = items
            .iter()
            .map(|it| {
                let tw = text.measure_width(it.label, 11.5, scale, FontRole::UiBold);
                let extra = if it.dot.is_some() { diam + dot_gap } else { 0 };
                (tw + extra + side_pad).max(min_w)
            })
            .collect();
        let total = pad * 2 + widths.iter().sum::<i32>() + gap * (items.len().saturating_sub(1) as i32);
        (widths, total)
    };

    let (mut widths, mut total_w) = measure_row(
        sp(22, scale),
        sp(3, scale),
        sp(10, scale),
        sp(6, scale),
        sp(46, scale),
    );
    let mut gap = sp(3, scale);
    let mut diam = sp(10, scale);
    let mut dot_gap = sp(6, scale);

    // If normal horizontal padding just barely exceeds `max_w`, tighten pill side padding cleanly
    // before wrapping so 4-7 pill rows stay aligned on one horizontal track.
    if total_w > max_w && items.len() <= 7 {
        let c_gap = sp(2, scale);
        let c_diam = sp(9, scale);
        let c_dgap = sp(5, scale);
        let (cw, ct) = measure_row(sp(14, scale), c_gap, c_diam, c_dgap, sp(38, scale));
        if ct <= max_w {
            widths = cw;
            total_w = ct;
            gap = c_gap;
            diam = c_diam;
            dot_gap = c_dgap;
        } else {
            let (uw, ut) = measure_row(sp(10, scale), c_gap, c_diam, c_dgap, sp(34, scale));
            if ut <= max_w {
                widths = uw;
                total_w = ut;
                gap = c_gap;
                diam = c_diam;
                dot_gap = c_dgap;
            }
        }
    }

    if total_w <= max_w {
        let track_h = seg_h + pad * 2;
        let track_r = Rect::new(x, y, total_w, track_h);
        if !dry_run && track_r.y + track_r.h > 0 && track_r.y < fs.view_h {
            let rad = ModernTokens::radius_px(tok.r_pill, track_r.w, track_r.h, scale);
            let track_bg = if tok.is_light { tok.card2 } else { tok.sidebar };
            let t1 = sp(1, scale).max(1);
            fill_rounded_rect(surf, track_r.x, track_r.y, track_r.w, track_r.h, rad, track_bg);
            stroke_rounded_rect(surf, track_r.x, track_r.y, track_r.w, track_r.h, rad, t1, tok.border);
        }
        let mut sx = x + pad;
        let sy = y + pad;
        for (it, &sw) in items.iter().zip(widths.iter()) {
            let sr = Rect::new(sx, sy, sw, seg_h);
            let is_hov = fs.hover == Some(it.hit);
            let is_prs = fs.is_pressed(it.hit);
            if !dry_run && sr.y + sr.h > 0 && sr.y < fs.view_h {
                let srad = ModernTokens::radius_px(tok.r_pill, sr.w, sr.h, scale);
                if it.active {
                    let fill = if is_prs {
                        hover_accent_fill(tok, 0.22)
                    } else if is_hov {
                        hover_accent_fill(tok, 0.12)
                    } else {
                        tok.accent
                    };
                    fill_rounded_rect(surf, sr.x, sr.y, sr.w, sr.h, srad, fill);
                } else if is_prs {
                    fill_rounded_rect(
                        surf,
                        sr.x,
                        sr.y,
                        sr.w,
                        sr.h,
                        srad,
                        mix_rgb(tok.hover, tok.border_strong, 0.35),
                    );
                } else if is_hov {
                    fill_rounded_rect(surf, sr.x, sr.y, sr.w, sr.h, srad, tok.hover);
                }
                let role = if it.active {
                    FontRole::UiBold
                } else {
                    FontRole::UiRegular
                };
                let fg = if it.active {
                    tok.accent_ink
                } else if is_hov || it.dot.is_some() {
                    tok.text
                } else {
                    tok.muted
                };
                let (asc, desc, _) = text.line_metrics(11.5, scale, role);
                let tw = text.measure_width(it.label, 11.5, scale, role);
                let cw = tw + if it.dot.is_some() { diam + dot_gap } else { 0 };
                let mut cx = sr.x + ((sr.w - cw) / 2).max(sp(6, scale));
                if let Some(dc) = it.dot {
                    draw_swatch_dot(surf, cx + diam / 2, sr.y + sr.h / 2, diam, dc, it.active, tok, scale);
                    cx += diam + dot_gap;
                }
                surf.draw_text(
                    text,
                    cx,
                    sr.y + (sr.h + asc - desc) / 2,
                    sr.x + sr.w - sp(5, scale),
                    it.label,
                    11.5,
                    scale,
                    role,
                    fg,
                );
            }
            push_hit(hits, it.hit, sr, fs.view_h, dry_run);
            sx += sw + gap;
        }
        (total_w, track_h)
    } else {
        // Wrap cleanly onto multiple rows of full-pill buttons when narrow
        let btn_h = sp(28, scale);
        let wgap = sp(6, scale);
        let mut rx = x;
        let mut ry = y;
        let mut max_rx = x;
        for (it, &bw) in items.iter().zip(widths.iter()) {
            let clamped_w = bw.min(max_w);
            if rx > x && rx + clamped_w > x + max_w {
                rx = x;
                ry += btn_h + wgap;
            }
            let r = Rect::new(rx, ry, clamped_w, btn_h);
            draw_pill_button_ex(
                surf,
                text,
                r,
                it.label,
                tok,
                scale,
                fs.hover == Some(it.hit),
                fs.is_pressed(it.hit),
                it.active,
                true,
                it.dot,
                0,
                fs.view_h,
                dry_run,
            );
            push_hit(hits, it.hit, r, fs.view_h, dry_run);
            rx += clamped_w + wgap;
            max_rx = max_rx.max(rx - wgap);
        }
        (max_rx - x, (ry - y) + btn_h)
    }
}

/// `−  [ 160 FPS ]  +` row under the `Custom` FPS pill. The field accepts typed digits while
/// focused (`st.fps_edit`), showing a caret; returns the row height.
#[allow(clippy::too_many_arguments)]
fn draw_custom_fps_stepper(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    st: &PersonalizeState,
    fs: &FrameStyle<'_>,
    x: i32,
    y: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let h = sp(28, scale);
    let btn_w = sp(32, scale);
    let gap = sp(6, scale);
    let field_w = sp(96, scale).min((inner_w - 2 * (btn_w + gap)).max(sp(48, scale)));

    let dec_r = Rect::new(x, y, btn_w, h);
    let field_r = Rect::new(x + btn_w + gap, y, field_w, h);
    let inc_r = Rect::new(field_r.x + field_w + gap, y, btn_w, h);
    let dec_enabled = st.live_fps > MIN_LIVE_FPS;
    let inc_enabled = st.live_fps < MAX_LIVE_FPS;

    draw_pill_button(
        surf,
        text,
        dec_r,
        "\u{2212}",
        tok,
        scale,
        fs.hover == Some(HitId::LiveFpsDec),
        false,
        dec_enabled,
        None,
        0,
        fs.view_h,
        dry_run,
    );
    draw_pill_button(
        surf,
        text,
        inc_r,
        "+",
        tok,
        scale,
        fs.hover == Some(HitId::LiveFpsInc),
        false,
        inc_enabled,
        None,
        0,
        fs.view_h,
        dry_run,
    );
    push_hit(hits, HitId::LiveFpsDec, dec_r, fs.view_h, dry_run);
    push_hit(hits, HitId::LiveFpsInc, inc_r, fs.view_h, dry_run);
    push_hit(hits, HitId::LiveFpsField, field_r, fs.view_h, dry_run);

    if !dry_run && field_r.y + field_r.h > 0 && field_r.y < fs.view_h {
        let editing = st.fps_edit.is_some();
        let rad = ModernTokens::radius_px(tok.r_pill, field_r.w, field_r.h, scale);
        let t1 = sp(1, scale).max(1);
        let bg = if editing { tok.card } else { tok.card2 };
        let bdr = if editing {
            tok.accent
        } else if fs.hover == Some(HitId::LiveFpsField) {
            tok.border_strong
        } else {
            tok.border
        };
        fill_rounded_rect(surf, field_r.x, field_r.y, field_r.w, field_r.h, rad, bg);
        stroke_rounded_rect(surf, field_r.x, field_r.y, field_r.w, field_r.h, rad, t1, bdr);
        if editing {
            stroke_rounded_rect(surf, field_r.x, field_r.y, field_r.w, field_r.h, rad, t1 * 2, bdr);
        }

        let role = FontRole::UiBold;
        let num = match &st.fps_edit {
            Some(buf) => buf.clone(),
            None => st.live_fps.to_string(),
        };
        let suffix = " FPS";
        let (asc, desc, _) = text.line_metrics(11.5, scale, role);
        let nw = text.measure_width(&num, 11.5, scale, role);
        let mut cx = fps_field_text_origin(text, &num, field_r, editing, scale);
        let ty = field_r.y + (field_r.h + asc - desc) / 2;
        let clip_r = field_r.x + field_r.w - sp(4, scale);
        if editing {
            let (sa, sb) = st.fps_sel.sel_range(&num);
            let ba = tf_char_to_byte(&num, sa);
            let bb = tf_char_to_byte(&num, sb);
            let mut x = cx;
            for (seg, is_sel) in [(&num[..ba], false), (&num[ba..bb], true), (&num[bb..], false)] {
                if seg.is_empty() {
                    continue;
                }
                let seg_w = text.measure_width(seg, 11.5, scale, role);
                if is_sel {
                    let rx0 = x.max(field_r.x + sp(2, scale));
                    let rx1 = (x + seg_w).min(clip_r);
                    if rx1 > rx0 {
                        surf.fill_rect(rx0, ty - asc, rx1 - rx0, (asc + desc).max(1), tok.accent);
                    }
                }
                let col = if is_sel { tok.accent_ink } else { tok.text };
                surf.draw_text(text, x, ty, clip_r, seg, 11.5, scale, role, col);
                x += seg_w;
            }
            let cb = tf_char_to_byte(&num, st.fps_sel.cursor.min(num.chars().count()));
            let caret_x = (cx + text.measure_width(&num[..cb], 11.5, scale, role))
                .clamp(field_r.x + sp(2, scale), clip_r - t1);
            let caret_col = if sa < sb && st.fps_sel.cursor > sa && st.fps_sel.cursor <= sb {
                tok.accent_ink
            } else {
                tok.accent
            };
            surf.fill_rect(caret_x, ty - asc, t1, (asc + desc).max(1), caret_col);
            cx += nw + t1 + sp(2, scale);
        } else {
            surf.draw_text(text, cx, ty, clip_r, &num, 11.5, scale, role, tok.text);
            cx += nw;
        }
        surf.draw_text(text, cx, ty, clip_r, suffix, 11.5, scale, FontRole::UiRegular, tok.muted);

        // Range hint to the right of the stepper when there is room.
        let hint = format!("{MIN_LIVE_FPS}\u{2013}{MAX_LIVE_FPS} FPS");
        let hx = inc_r.x + inc_r.w + sp(10, scale);
        let hw = text.measure_width(&hint, 11.0, scale, FontRole::UiRegular);
        if hx + hw <= x + inner_w {
            let (ha, hd, _) = text.line_metrics(11.0, scale, FontRole::UiRegular);
            surf.draw_text(
                text,
                hx,
                y + (h + ha - hd) / 2,
                x + inner_w,
                &hint,
                11.0,
                scale,
                FontRole::UiRegular,
                tok.muted,
            );
        }
    }
    h
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    x: i32,
    y: i32,
    w: i32,
    label: &str,
    on: bool,
    hit: HitId,
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let sw_w = sp(38, scale);
    let sw_h = sp(20, scale);
    let max_tw = (w - sw_w - sp(12, scale)).max(40);
    let role = FontRole::UiRegular;
    let (asc, desc, lh) = text.line_metrics(12.0, scale, role);

    // Wrap cleanly to 2 lines if a long label would otherwise truncate inside narrow cards.
    let mut lines: Vec<String> = Vec::new();
    if text.measure_width(label, 12.0, scale, role) <= max_tw {
        lines.push(label.to_string());
    } else {
        let mut cur = String::new();
        for word in label.split_whitespace() {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if cur.is_empty() || text.measure_width(&cand, 12.0, scale, role) <= max_tw {
                cur = cand;
            } else {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        if lines.len() > 2 {
            let rest = lines.split_off(1).join(" ");
            lines.push(text.elide_right(&rest, max_tw, 12.0, scale, role));
        }
    }

    let text_h = (lines.len() as i32) * lh;
    let row_h = if lines.len() > 1 {
        sp(30, scale).max(text_h + sp(6, scale))
    } else {
        sp(28, scale)
    };
    let row_r = Rect::new(x, y, w, row_h);
    let is_hov = fs.hover == Some(hit);

    if !dry_run && row_r.y + row_r.h > 0 && row_r.y < fs.view_h {
        if is_hov {
            let rad = tok_radius(tok, 8, row_r.w, row_r.h, scale);
            let hbg = if fs.is_pressed(hit) {
                mix_rgb(tok.hover, tok.border_strong, 0.28)
            } else {
                mix_rgb(tok.card, tok.hover, 0.72)
            };
            fill_rounded_rect(
                surf,
                row_r.x - sp(6, scale),
                row_r.y,
                row_r.w + sp(12, scale),
                row_r.h,
                rad,
                hbg,
            );
        }
        let block_y = row_r.y + (row_r.h - text_h) / 2;
        for (li, line) in lines.iter().enumerate() {
            let el = text.elide_right(line, max_tw, 12.0, scale, role);
            let baseline = if lines.len() == 1 {
                row_r.y + (row_r.h + asc - desc) / 2
            } else {
                block_y + (li as i32) * lh + asc
            };
            surf.draw_text(
                text,
                x,
                baseline,
                x + max_tw,
                &el,
                12.0,
                scale,
                role,
                tok.text,
            );
        }
        let sx = x + w - sw_w;
        let sy = row_r.y + (row_r.h - sw_h) / 2;
        draw_toggle_switch(surf, sx, sy, sw_w, sw_h, on, tok);
    }
    push_hit(hits, hit, row_r, fs.view_h, dry_run);
    row_h
}

/// Outline of a swatch that would melt into the page: near-black ones (`R+G+B < 75`, Pure Black
/// included) on a dark page get a light slate ring, near-white ones on a light page a dark slate
/// ring, a bit stronger under the pointer. `(colour, width in px)`, at least 2 px (3 px at 200 %).
pub fn swatch_outline(rgb: (u8, u8, u8), page_is_light: bool, hovered: bool, scale: f32) -> Option<((u8, u8, u8), i32)> {
    let sum = u32::from(rgb.0) + u32::from(rgb.1) + u32::from(rgb.2);
    let width = ((1.5 * scale).round() as i32).max(2);
    if !page_is_light && sum < 75 {
        Some((if hovered { (0xc4, 0xce, 0xdc) } else { (0x9a, 0xa6, 0xb8) }, width))
    } else if page_is_light && sum > 3 * 230 {
        Some((if hovered { (0x2d, 0x37, 0x48) } else { (0x5a, 0x67, 0x7a) }, width))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_color_swatch(
    surf: &mut ShmSurface,
    r: Rect,
    rgb: (u8, u8, u8),
    is_cur: bool,
    is_hov: bool,
    fs: &FrameStyle<'_>,
    dry_run: bool,
) {
    if dry_run || r.y + r.h <= 0 || r.y >= fs.view_h {
        return;
    }
    let scale = fs.scale;
    let tok = fs.tok;
    let t1 = sp(1, scale).max(1);
    let t2 = sp(2, scale).max(2);
    let rad = tok_radius(tok, 6, r.w, r.h, scale);
    let outline = swatch_outline(rgb, tok.is_light, is_hov, scale);

    if is_cur {
        // Outer accent ring + card-toned inner separator ring + swatch fill
        stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t2, tok.accent);
        let mid_in = t2;
        let mid_r = if rad == 0 { 0 } else { (rad - mid_in).max(2) };
        stroke_rounded_rect(
            surf,
            r.x + mid_in,
            r.y + mid_in,
            r.w - mid_in * 2,
            r.h - mid_in * 2,
            mid_r,
            t1,
            tok.card,
        );
        let fill_in = t2 + t1;
        let fill_r = if rad == 0 { 0 } else { (rad - fill_in).max(1) };
        fill_rounded_rect(
            surf,
            r.x + fill_in,
            r.y + fill_in,
            r.w - fill_in * 2,
            r.h - fill_in * 2,
            fill_r,
            rgb,
        );
    } else {
        fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, rgb);
        if let Some((ring, w)) = outline {
            stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, w, ring);
        } else if is_hov {
            let hov_ring = if tok.is_light { tok.text } else { (255, 255, 255) };
            stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t2, hov_ring);
        }
    }
}

fn blit_thumb_rounded(
    surf: &mut ShmSurface,
    r: Rect,
    rad: i32,
    pix: &IconPixmap,
    view_h: i32,
) {
    if pix.w == 0 || pix.h == 0 || r.w <= 0 || r.h <= 0 {
        return;
    }
    let sw = surf.width() as i32;
    let sh = surf.height() as i32;
    let max_y = view_h.min(sh);
    let rf = rad.clamp(0, (r.w.min(r.h) / 2).max(0)) as f32;
    let cx_l = r.x as f32 + rf;
    let cx_r = (r.x + r.w) as f32 - rf;
    let cy_t = r.y as f32 + rf;
    let cy_b = (r.y + r.h) as f32 - rf;
    let dst = surf.pixels_mut();

    // Aspect-fill (center-crop) so 16:9, 4:3, and portrait wallpapers never stretch or distort
    let src_w = pix.w as f32;
    let src_h = pix.h as f32;
    let dst_aspect = r.w as f32 / r.h as f32;
    let src_aspect = src_w / src_h;
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let cw = src_h * dst_aspect;
        ((src_w - cw) * 0.5, 0.0, cw, src_h)
    } else {
        let ch = src_w / dst_aspect;
        (0.0, (src_h - ch) * 0.5, src_w, ch)
    };

    for dy in 0..r.h {
        let py = r.y + dy;
        if py < 0 || py >= max_y {
            continue;
        }
        let fy = py as f32 + 0.5;
        let cdy = if fy < cy_t {
            cy_t - fy
        } else if fy > cy_b {
            fy - cy_b
        } else {
            0.0
        };
        let sy = (crop_y + ((dy as f32 + 0.5) / r.h as f32) * crop_h)
            .clamp(0.0, src_h - 1.0) as u32;
        for dx in 0..r.w {
            let px = r.x + dx;
            if px < 0 || px >= sw {
                continue;
            }
            if cdy > 0.0 {
                let fx = px as f32 + 0.5;
                let cdx = if fx < cx_l {
                    cx_l - fx
                } else if fx > cx_r {
                    fx - cx_r
                } else {
                    0.0
                };
                if cdx > 0.0 && (cdx * cdx + cdy * cdy).sqrt() > rf {
                    continue;
                }
            }
            let sx = (crop_x + ((dx as f32 + 0.5) / r.w as f32) * crop_w)
                .clamp(0.0, src_w - 1.0) as u32;
            let si = ((sy * pix.w + sx) * 4) as usize;
            let di = ((py as usize) * (sw as usize) + (px as usize)) * 4;
            if di + 3 < dst.len() && si + 3 < pix.rgba.len() {
                dst[di] = pix.rgba[si + 2];
                dst[di + 1] = pix.rgba[si + 1];
                dst[di + 2] = pix.rgba[si];
                dst[di + 3] = 255;
            }
        }
    }
}

fn load_thumb_cached<'a>(
    cache: &'a mut HashMap<PathBuf, Option<IconPixmap>>,
    path: &Path,
    w: u32,
    h: u32,
) -> Option<&'a IconPixmap> {
    if !cache.contains_key(path) {
        let target = w.max(h).max(64);
        let pix = fs::read(path)
            .ok()
            .and_then(|bytes| decode_png_bytes(&bytes, target))
            .or_else(|| {
                crate::wallpaper::decode_thumbnail_rgba(path, target).map(|(pw, ph, rgba)| {
                    IconPixmap {
                        w: pw,
                        h: ph,
                        rgba,
                    }
                })
            });
        cache.insert(path.to_path_buf(), pix);
    }
    cache.get(path).and_then(|o| o.as_ref())
}

// ---------------------------------------------------------------------------
// 4 Elevated Cards (Dry-Run Measure + Crisp Render)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_card_background(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Background & Source"),
        tr_personalize("Pick a picture, solid color, or slideshow in one click"),
        fs,
        dry_run,
    );

    let combo_h = sp(30, scale);
    let btn_h = sp(28, scale);

    // Background mode 1-click segmented pills
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Background mode"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);

    let bg_mode_items: Vec<SegItem<'_>> = WP_MODES
        .iter()
        .enumerate()
        .map(|(idx, (k, _))| SegItem {
            label: wp_mode_label(k),
            hit: HitId::BgMode(idx),
            active: st.wp_mode == *k,
            dot: None,
        })
        .collect();
    let (_, bg_seg_h) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &bg_mode_items, fs, dry_run);
    y += bg_seg_h + sp(8, scale);

    match st.wp_mode.as_str() {
        "color" => {
            y += draw_label_line(
                surf,
                text,
                x,
                y,
                inner_w,
                11.5,
                FontRole::UiRegular,
                i18n::tr("Choose your background color"),
                tok.muted,
                fs,
                dry_run,
            ) + sp(6, scale);

            let sw_gap = sp(5, scale);
            let sw_sz = sp(26, scale).min((inner_w - 7 * sw_gap) / 8).max(sp(20, scale));
            for (i, hex) in BG_COLORS.iter().enumerate() {
                let col_i = (i % 8) as i32;
                let row_i = (i / 8) as i32;
                let r = Rect::new(
                    x + col_i * (sw_sz + sw_gap),
                    y + row_i * (sw_sz + sw_gap),
                    sw_sz,
                    sw_sz,
                );
                let chosen = st.wp_color.eq_ignore_ascii_case(hex);
                let is_hov = fs.hover == Some(HitId::BgSwatch(i));
                let rgb = theme::hex_to_rgb(hex).unwrap_or((0, 0, 0));
                draw_color_swatch(surf, r, rgb, chosen, is_hov, fs, dry_run);
                push_hit(hits, HitId::BgSwatch(i), r, fs.view_h, dry_run);
            }
            y += 3 * sw_sz + 2 * sw_gap + sp(10, scale);

            let cc_lbl = i18n::tr("Custom color...");
            let btn_w = (text.measure_width(cc_lbl, 11.5, scale, FontRole::UiRegular) + sp(42, scale))
                .clamp(sp(124, scale), inner_w);
            let btn_r = Rect::new(x, y, btn_w, btn_h);
            draw_pill_button(
                surf,
                text,
                btn_r,
                cc_lbl,
                tok,
                scale,
                fs.hover == Some(HitId::BgCustomColor),
                false,
                true,
                theme::hex_to_rgb(&st.wp_color),
                0,
                fs.view_h,
                dry_run,
            );
            push_hit(hits, HitId::BgCustomColor, btn_r, fs.view_h, dry_run);
            y += btn_h + sp(6, scale);
        }
        "picture" => {
            y += draw_label_line(
                surf,
                text,
                x,
                y,
                inner_w,
                11.5,
                FontRole::UiRegular,
                i18n::tr("Choose your picture"),
                tok.muted,
                fs,
                dry_run,
            ) + sp(6, scale);

            let tgap = sp(6, scale);
            let tw = ((inner_w - 4 * tgap) / 5).clamp(sp(60, scale), sp(128, scale));
            let th_px = (tw * 9 / 16).max(sp(44, scale));
            let count = st.avail_pictures.len().min(10);
            if count > 0 {
                let rows = count.div_ceil(5) as i32;
                let t1 = sp(1, scale).max(1);
                let t2 = sp(2, scale).max(2);
                let rad = tok_radius(tok, 8, tw, th_px, scale);
                for (idx, p) in st.avail_pictures.iter().take(10).enumerate() {
                    let c = (idx % 5) as i32;
                    let rw = (idx / 5) as i32;
                    let r = Rect::new(x + c * (tw + tgap), y + rw * (th_px + tgap), tw, th_px);
                    let chosen = !st.wp_image.is_empty() && Path::new(&st.wp_image) == p.as_path();
                    let is_hov = fs.hover == Some(HitId::PictureThumb(idx));
                    if !dry_run && r.y + r.h > 0 && r.y < fs.view_h {
                        fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, tok.card2);
                        if let Some(pix) = load_thumb_cached(thumbs, p, tw as u32, th_px as u32) {
                            blit_thumb_rounded(surf, r, rad, pix, fs.view_h);
                        } else {
                            let stem = p
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(i18n::tr("Image"));
                            let el = text.elide_right(stem, r.w - sp(10, scale), 9.5, scale, FontRole::UiRegular);
                            let (a, d, _) = text.line_metrics(9.5, scale, FontRole::UiRegular);
                            surf.draw_text(
                                text,
                                r.x + sp(5, scale),
                                r.y + (r.h + a - d) / 2,
                                r.x + r.w - sp(5, scale),
                                &el,
                                9.5,
                                scale,
                                FontRole::UiRegular,
                                tok.muted,
                            );
                        }
                        if chosen {
                            stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t2, tok.accent);
                            stroke_rounded_rect(
                                surf,
                                r.x + t2,
                                r.y + t2,
                                r.w - t2 * 2,
                                r.h - t2 * 2,
                                (rad - t2).max(2),
                                t1,
                                (255, 255, 255),
                            );
                        } else if is_hov {
                            let hc = if tok.is_light { tok.text } else { (255, 255, 255) };
                            stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t2, hc);
                        } else {
                            stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t1, tok.border);
                        }
                    }
                    push_hit(hits, HitId::PictureThumb(idx), r, fs.view_h, dry_run);
                }
                y += rows * th_px + (rows - 1).max(0) * tgap + sp(10, scale);
            }

            let br_lbl = i18n::tr("Browse...");
            let br_w = (text.measure_width(br_lbl, 11.5, scale, FontRole::UiRegular) + sp(28, scale))
                .clamp(sp(104, scale), inner_w);
            let br_r = Rect::new(x, y, br_w, combo_h);
            draw_pill_button(
                surf,
                text,
                br_r,
                br_lbl,
                tok,
                scale,
                fs.hover == Some(HitId::PictureBrowse),
                false,
                true,
                None,
                0,
                fs.view_h,
                dry_run,
            );
            push_hit(hits, HitId::PictureBrowse, br_r, fs.view_h, dry_run);
            y += combo_h + sp(12, scale);

            y += draw_divider(surf, x, y, inner_w, fs, dry_run);
            y += draw_label_line(
                surf,
                text,
                x,
                y,
                inner_w,
                11.5,
                FontRole::UiRegular,
                i18n::tr("Ambient hue shift"),
                tok.muted,
                fs,
                dry_run,
            ) + sp(6, scale);
            let hue_items: Vec<SegItem<'_>> = HUE_SHIFT_MODES
                .iter()
                .enumerate()
                .map(|(idx, (k, lbl))| SegItem {
                    label: i18n::tr(lbl),
                    hit: HitId::HueShift(idx),
                    active: st.hue_shift == *k,
                    dot: None,
                })
                .collect();
            let (_, sh) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &hue_items, fs, dry_run);
            y += sh + sp(6, scale);
            y += draw_wrapped_lines(
                surf,
                text,
                x,
                y,
                inner_w,
                10.5,
                i18n::tr("Gently cycles the colors of your static wallpaper in real time."),
                tok.muted,
                fs,
                dry_run,
            ) + sp(4, scale);
        }
        "slideshow" => {
            let folder_txt = if st.slide_folder.is_empty() {
                i18n::tr("No folder selected")
            } else {
                st.slide_folder.as_str()
            };
            let fb_lbl = i18n::tr("Browse folder...");
            let btn_w = (text.measure_width(fb_lbl, 11.5, scale, FontRole::UiRegular) + sp(26, scale))
                .clamp(sp(124, scale), (inner_w - sp(120, scale)).max(sp(124, scale)));
            let path_r = Rect::new(x, y, (inner_w - btn_w - sp(8, scale)).max(sp(120, scale)), combo_h);
            if !dry_run && path_r.y + path_r.h > 0 && path_r.y < fs.view_h {
                let rad = ModernTokens::radius_px(tok.r_input, path_r.w, path_r.h, scale);
                let t1 = sp(1, scale).max(1);
                fill_rounded_rect(surf, path_r.x, path_r.y, path_r.w, path_r.h, rad, tok.card2);
                stroke_rounded_rect(surf, path_r.x, path_r.y, path_r.w, path_r.h, rad, t1, tok.border);
                let (a, d, _) = text.line_metrics(11.5, scale, FontRole::UiRegular);
                let el = text.elide_right(folder_txt, path_r.w - sp(18, scale), 11.5, scale, FontRole::UiRegular);
                surf.draw_text(
                    text,
                    path_r.x + sp(10, scale),
                    path_r.y + (path_r.h + a - d) / 2,
                    path_r.x + path_r.w - sp(8, scale),
                    &el,
                    11.5,
                    scale,
                    FontRole::UiRegular,
                    tok.muted,
                );
            }
            let fb_r = Rect::new(x + inner_w - btn_w, y, btn_w, combo_h);
            draw_pill_button(
                surf,
                text,
                fb_r,
                fb_lbl,
                tok,
                scale,
                fs.hover == Some(HitId::SlideBrowseFolder),
                false,
                true,
                None,
                0,
                fs.view_h,
                dry_run,
            );
            push_hit(hits, HitId::SlideBrowseFolder, fb_r, fs.view_h, dry_run);
            y += combo_h + sp(10, scale);

            // Interval dropdown + Next picture pill
            let np_lbl = i18n::tr("Next picture");
            let np_w = (text.measure_width(np_lbl, 11.5, scale, FontRole::UiRegular) + sp(26, scale))
                .clamp(sp(112, scale), (inner_w - sp(110, scale)).max(sp(112, scale)));
            let iv_w = sp(148, scale).min((inner_w - np_w - sp(8, scale)).max(sp(96, scale)));
            let iv_r = Rect::new(x, y, iv_w, combo_h);
            let iv_lbl = SLIDE_INTERVALS
                .iter()
                .find(|(m, _)| *m == st.slide_interval_min)
                .map(|(_, l)| i18n::tr(l).to_string())
                .unwrap_or_else(|| format!("{} min", st.slide_interval_min));
            draw_modern_combo(
                surf,
                text,
                iv_r,
                &iv_lbl,
                fs,
                fs.hover == Some(HitId::Dropdown(DropdownKind::SlideInterval)),
                fs.open_dd.is_some_and(|d| d.kind == DropdownKind::SlideInterval),
                dry_run,
            );
            push_hit(hits, HitId::Dropdown(DropdownKind::SlideInterval), iv_r, fs.view_h, dry_run);

            let np_r = Rect::new(iv_r.x + iv_r.w + sp(8, scale), y, np_w, combo_h);
            draw_pill_button(
                surf,
                text,
                np_r,
                np_lbl,
                tok,
                scale,
                fs.hover == Some(HitId::SlideNext),
                false,
                !st.slide_folder.is_empty(),
                None,
                0,
                fs.view_h,
                dry_run,
            );
            if !st.slide_folder.is_empty() {
                push_hit(hits, HitId::SlideNext, np_r, fs.view_h, dry_run);
            }
            y += combo_h + sp(8, scale);

            // Shuffle toggle row
            y += draw_toggle_row(
                surf,
                text,
                hits,
                x,
                y,
                inner_w,
                i18n::tr("Shuffle slideshow order"),
                st.slide_shuffle,
                HitId::SlideShuffle,
                fs,
                dry_run,
            ) + sp(6, scale);
        }
        "live" => {
            y += draw_wrapped_lines(
                surf,
                text,
                x,
                y,
                inner_w,
                11.5,
                tr_personalize(
                    "A live wallpaper is active. Pick a static mode above or customize it in Live Wallpapers.",
                ),
                tok.muted,
                fs,
                dry_run,
            ) + sp(6, scale);
        }
        _ => {}
    }

    y - y_start
}

/// `Color theme` of the procedural scenes: two rows of four pills, each with a dot previewing
/// its colour (the accent pill shows the live shell accent). Returns the height used.
#[allow(clippy::too_many_arguments)]
fn draw_live_color_pills(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let mut y = y_start;
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Color theme"),
        fs.tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);
    let items: Vec<SegItem<'_>> = LIVE_COLORS
        .iter()
        .enumerate()
        .map(|(idx, (k, lbl, dot))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::LiveColor(idx),
            active: st.live_color == *k,
            dot: Some(dot.unwrap_or(fs.tok.accent)),
        })
        .collect();
    for (i, row) in items.chunks(4).enumerate() {
        if i > 0 {
            y += sp(4, scale);
        }
        let (_, rh) = draw_segmented_pills(surf, text, hits, x, y, inner_w, row, fs, dry_run);
        y += rh;
    }
    y - y_start
}

/// Right half of the `Background` tab: picture fit, ambient hue shift, and a clean desktop preview
/// (zero live-wallpaper clutter — all live scenes and controls live on the `Live Wallpapers` tab).
#[allow(clippy::too_many_arguments)]
fn draw_card_bg_fit(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        tr_personalize("Fit & Ambient Hue"),
        tr_personalize("Choose how pictures fit the screen or gently shift hues"),
        fs,
        dry_run,
    );

    if matches!(st.wp_mode.as_str(), "picture" | "slideshow") {
        y += draw_label_line(
            surf,
            text,
            x,
            y,
            inner_w,
            11.5,
            FontRole::UiRegular,
            i18n::tr("Choose a fit"),
            tok.muted,
            fs,
            dry_run,
        ) + sp(4, scale);
        let combo_h = sp(28, scale);
        let fit_r = Rect::new(x, y, sp(200, scale).min(inner_w), combo_h);
        let fit_lbl = WP_STYLES
            .iter()
            .find(|(k, _)| *k == st.wp_style.as_str())
            .map(|(_, l)| i18n::tr(l))
            .unwrap_or_else(|| i18n::tr("Fill"));
        draw_modern_combo(
            surf,
            text,
            fit_r,
            fit_lbl,
            fs,
            fs.hover == Some(HitId::Dropdown(DropdownKind::WpStyle)),
            fs.open_dd.is_some_and(|d| d.kind == DropdownKind::WpStyle),
            dry_run,
        );
        push_hit(hits, HitId::Dropdown(DropdownKind::WpStyle), fit_r, fs.view_h, dry_run);
        y += combo_h + sp(12, scale);
    }

    let prev_w = inner_w;
    let prev_h = (prev_w * 9 / 16).clamp(sp(110, scale), sp(196, scale));
    if !dry_run {
        draw_live_desktop_preview(surf, st, thumbs, fs, x, y, prev_w, prev_h);
    }
    y += prev_h + sp(4, scale);

    y - y_start
}

/// Top card of the dedicated `Live Wallpapers` tab: 4x3 visual thumbnail gallery rendered lazily
/// via `LiveEngines`, Color theme pills, fixed-height scene description, and Speed / FPS / Auto-pause.
#[allow(clippy::too_many_arguments)]
fn draw_card_live_gallery(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    two_col: bool,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        tr_personalize("Live Wallpapers"),
        tr_personalize("Animated 4K procedural scenes rendered natively at your monitor refresh rate"),
        fs,
        dry_run,
    );

    // 4x3 cinematic visual gallery of all 12 live scenes with in-card gradient title overlays
    // (saves ~185 lpx vs separate footer bars so Gallery + Color theme + Speed + FPS all fit
    // above the fold at the default window size without scrolling!).
    let cols: i32 = if inner_w >= sp(520, scale) {
        LIVE_PRESETS_PER_ROW as i32
    } else if inner_w >= sp(340, scale) {
        3
    } else {
        2
    };
    let gap = sp(7, scale);
    let card_w = ((inner_w - gap * (cols - 1)) / cols).max(sp(96, scale));
    let card_h = (card_w * 9 / 21).clamp(sp(52, scale), sp(74, scale));
    let rows = (LIVE_PRESETS.len() as i32 + cols - 1) / cols;
    let rad = tok_radius(tok, 8, card_w, card_h, scale);
    let t1 = sp(1, scale).max(1);
    let t2 = sp(2, scale).max(2);
    let accent_rgb = theme::hex_to_rgb(&st.accent).unwrap_or(tok.accent);
    let accent_arr = [accent_rgb.0, accent_rgb.1, accent_rgb.2];
    let active_badge_txt = tr_personalize("Active");

    for (idx, (scene_key, scene_lbl)) in LIVE_PRESETS.iter().enumerate() {
        let col_i = (idx as i32) % cols;
        let row_i = (idx as i32) / cols;
        let rx = x + col_i * (card_w + gap);
        let ry = y + row_i * (card_h + gap);
        let card_r = Rect::new(rx, ry, card_w, card_h);
        let is_active = st.wp_mode == "live" && st.live_mode == *scene_key;
        let is_hov = fs.hover == Some(HitId::LivePreset(idx));

        if !dry_run && card_r.y + card_r.h > 0 && card_r.y < fs.view_h {
            // Card base fill
            fill_rounded_rect(surf, card_r.x, card_r.y, card_r.w, card_r.h, rad, tok.card2);

            // Lazily cached full-card miniature live scene preview
            with_live_thumb(
                scene_key,
                &st.live_color,
                accent_arr,
                card_r.w.max(16) as u32,
                card_r.h.max(9) as u32,
                |pix| {
                    blit_thumb_rounded(surf, card_r, rad, pix, fs.view_h);
                },
            );

            // Smooth dark bottom scrim inside the card so the overlaid scene title is always crisp
            let scrim_h = sp(24, scale).min(card_r.h / 2).max(sp(16, scale));
            let scrim_y0 = card_r.y + card_r.h - scrim_h;
            let sw = surf.width() as i32;
            let sh = surf.height() as i32;
            let px = surf.pixels_mut();
            let sx0 = (card_r.x + t1).max(0);
            let sx1 = (card_r.x + card_r.w - t1).min(sw);
            let sy0 = scrim_y0.max(0);
            let sy1 = (card_r.y + card_r.h - t1).min(fs.view_h).min(sh);
            for py_i in sy0..sy1 {
                let t = ((py_i - scrim_y0) as f32 / scrim_h as f32).clamp(0.0, 1.0);
                // Quadratic ease-in dark scrim (0% -> 82% opacity)
                let a = (t * t * 0.84).clamp(0.0, 0.84);
                let inv = 1.0 - a;
                let row_off = (py_i as usize) * (sw as usize) * 4;
                for px_i in sx0..sx1 {
                    let o = row_off + (px_i as usize) * 4;
                    px[o] = (px[o] as f32 * inv + 10.0 * a) as u8;
                    px[o + 1] = (px[o + 1] as f32 * inv + 8.0 * a) as u8;
                    px[o + 2] = (px[o + 2] as f32 * inv + 6.0 * a) as u8;
                }
            }

            // Crisp "Active" badge in top-right corner of the active card
            if is_active {
                let badge_pt = 8.5;
                let bw = text.measure_width(active_badge_txt, badge_pt, scale, FontRole::UiBold)
                    + sp(10, scale);
                let bh = sp(15, scale);
                let bx = card_r.x + card_r.w - bw - sp(5, scale);
                let by = card_r.y + sp(5, scale);
                if by + bh > 0 && by < fs.view_h {
                    let brad = ModernTokens::radius_px(tok.r_pill, bw, bh, scale);
                    fill_rounded_rect(surf, bx, by, bw, bh, brad, tok.accent);
                    let (ba, bd, _) = text.line_metrics(badge_pt, scale, FontRole::UiBold);
                    let tw_b = text.measure_width(active_badge_txt, badge_pt, scale, FontRole::UiBold);
                    surf.draw_text(
                        text,
                        bx + (bw - tw_b) / 2,
                        by + (bh + ba - bd) / 2,
                        bx + bw - sp(3, scale),
                        active_badge_txt,
                        badge_pt,
                        scale,
                        FontRole::UiBold,
                        tok.accent_ink,
                    );
                }
            }

            // Scene title overlaid inside the bottom scrim of the card
            let title_str = tr_personalize(scene_lbl);
            let role = if is_active { FontRole::UiBold } else { FontRole::UiRegular };
            let pt = 10.0;
            let pad_lbl = sp(8, scale);
            let max_lbl_w = (card_w - pad_lbl * 2).max(sp(24, scale));
            let elided = text.elide_right(title_str, max_lbl_w, pt, scale, role);
            let tw_lbl = text.measure_width(&elided, pt, scale, role);
            let (la, ld, _) = text.line_metrics(pt, scale, role);
            let ly = card_r.y + card_r.h - sp(6, scale) - ld;
            if ly - la < fs.view_h && ly + ld > 0 {
                let txt_col = if is_active { (255, 255, 255) } else { (232, 238, 248) };
                surf.draw_text(
                    text,
                    rx + (card_w - tw_lbl) / 2,
                    ly,
                    rx + card_w - pad_lbl,
                    &elided,
                    pt,
                    scale,
                    role,
                    txt_col,
                );
            }

            // Crisp active / hover / default border around full card
            if is_active {
                stroke_rounded_rect(surf, card_r.x, card_r.y, card_r.w, card_r.h, rad, t2, tok.accent);
                stroke_rounded_rect(
                    surf,
                    card_r.x + t2,
                    card_r.y + t2,
                    card_r.w - t2 * 2,
                    card_r.h - t2 * 2,
                    if rad == 0 { 0 } else { (rad - t2).max(2) },
                    t1,
                    if tok.is_light { (255, 255, 255) } else { (220, 232, 255) },
                );
            } else if is_hov {
                stroke_rounded_rect(surf, card_r.x, card_r.y, card_r.w, card_r.h, rad, t2, tok.border_strong);
            } else {
                stroke_rounded_rect(surf, card_r.x, card_r.y, card_r.w, card_r.h, rad, t1, tok.border);
            }
        }
        push_hit(hits, HitId::LivePreset(idx), card_r, fs.view_h, dry_run);
    }

    y += rows * card_h + (rows - 1).max(0) * gap + sp(10, scale);

    // Speed + FPS helper (reused side-by-side next to Color theme on wide viewports so Gallery +
    // Color theme + Speed + FPS all fit cleanly above the fold!).
    let draw_speed_fps = |surf: &mut ShmSurface,
                          text: &mut TextEngine,
                          hits: &mut Vec<(HitId, Rect)>,
                          cx: i32,
                          cy_start: i32,
                          cw: i32|
     -> i32 {
        let mut cy = cy_start;
        cy += draw_label_line(
            surf,
            text,
            cx,
            cy,
            cw,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Animation speed"),
            tok.muted,
            fs,
            dry_run,
        ) + sp(4, scale);
        let speed_items: Vec<SegItem<'_>> = LIVE_SPEEDS
            .iter()
            .enumerate()
            .map(|(idx, (v, lbl))| SegItem {
                label: i18n::tr(lbl),
                hit: HitId::LiveSpeed(idx),
                active: (st.live_speed - v).abs() < 1e-6,
                dot: None,
            })
            .collect();
        let (_, sh_seg) = draw_segmented_pills(surf, text, hits, cx, cy, cw, &speed_items, fs, dry_run);
        cy += sh_seg + sp(6, scale);

        cy += draw_label_line(
            surf,
            text,
            cx,
            cy,
            cw,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Frame rate cap"),
            tok.muted,
            fs,
            dry_run,
        ) + sp(4, scale);
        let custom_fps = st.live_fps_custom_active();
        let sync_fps_active = st.live_fps_sync_active();
        let sync_fps_label = format!("Sync ({} Hz)", st.monitor_hz);
        let mut fps_items: Vec<SegItem<'_>> = LIVE_FPS_CAPS
            .iter()
            .enumerate()
            .map(|(idx, (v, lbl))| SegItem {
                label: i18n::tr(lbl),
                hit: HitId::LiveFps(idx),
                active: !custom_fps && !sync_fps_active && st.live_fps == *v,
                dot: None,
            })
            .collect();
        fps_items.push(SegItem {
            label: sync_fps_label.as_str(),
            hit: HitId::LiveFpsSync,
            active: sync_fps_active,
            dot: None,
        });
        fps_items.push(SegItem {
            label: i18n::t(MsgKey::Custom),
            hit: HitId::LiveFpsCustom,
            active: custom_fps,
            dot: None,
        });
        let (_, fh_seg) = draw_segmented_pills(surf, text, hits, cx, cy, cw, &fps_items, fs, dry_run);
        cy += fh_seg + sp(4, scale);
        if custom_fps {
            cy += draw_custom_fps_stepper(surf, text, hits, st, fs, cx, cy, cw, dry_run) + sp(4, scale);
        }
        cy - cy_start
    };

    // Place Color theme (left 54%) and Animation speed + Frame rate cap (right 46%) side-by-side
    // directly under the 4x3 gallery so every primary control is immediately visible above the fold.
    if two_col && inner_w >= sp(600, scale) {
        let col_gap = sp(14, scale);
        let lw = (inner_w - col_gap) * 56 / 100;
        let rw = inner_w - col_gap - lw;
        let lh = draw_live_color_pills(surf, text, st, hits, fs, x, y, lw, dry_run);
        let rh = draw_speed_fps(surf, text, hits, x + lw + col_gap, y, rw);
        y += lh.max(rh) + sp(8, scale);
    } else {
        y += draw_live_color_pills(surf, text, st, hits, fs, x, y, inner_w, dry_run) + sp(8, scale);
        y += draw_speed_fps(surf, text, hits, x, y, inner_w) + sp(8, scale);
    }

    // Fixed-height scene description strip below Color theme / Speed+FPS so switching scenes NEVER
    // shifts any control above it vertically!
    let (_, _, desc_lh) = text.line_metrics(10.5, scale, FontRole::UiRegular);
    let desc_pad_x = sp(10, scale);
    let desc_pad_y = sp(5, scale);
    let desc_box_h = desc_lh * 2 + desc_pad_y * 2;
    let desc_r = Rect::new(x, y, inner_w, desc_box_h);
    if !dry_run && desc_r.y + desc_r.h > 0 && desc_r.y < fs.view_h {
        let drad = tok_radius(tok, 6, desc_r.w, desc_r.h, scale);
        fill_rounded_rect(surf, desc_r.x, desc_r.y, desc_r.w, desc_r.h, drad, tok.card2);
        stroke_rounded_rect(surf, desc_r.x, desc_r.y, desc_r.w, desc_r.h, drad, t1, tok.border);
    }
    let _ = draw_wrapped_lines(
        surf,
        text,
        x + desc_pad_x,
        y + desc_pad_y,
        (inner_w - desc_pad_x * 2).max(sp(80, scale)),
        10.5,
        live_scene_blurb(&st.live_mode),
        tok.muted,
        fs,
        dry_run,
    );
    y += desc_box_h + sp(8, scale);

    y += draw_divider(surf, x, y, inner_w, fs, dry_run);

    // Auto-pause toggles cleanly side-by-side
    if two_col && inner_w >= sp(560, scale) {
        let col_gap = sp(18, scale);
        let lw = (inner_w - col_gap) / 2;
        let rw = inner_w - col_gap - lw;
        let h1 = draw_toggle_row(
            surf,
            text,
            hits,
            x,
            y,
            lw,
            i18n::tr("Pause when covered"),
            st.pause_on_covered,
            HitId::PauseCovered,
            fs,
            dry_run,
        );
        let h2 = draw_toggle_row(
            surf,
            text,
            hits,
            x + lw + col_gap,
            y,
            rw,
            i18n::tr("Pause on battery"),
            st.pause_on_battery,
            HitId::PauseBattery,
            fs,
            dry_run,
        );
        y += h1.max(h2) + sp(4, scale);
        let h3 = draw_toggle_row(
            surf,
            text,
            hits,
            x,
            y,
            lw,
            i18n::tr("Pause in games"),
            st.pause_in_games,
            HitId::PauseInGames,
            fs,
            dry_run,
        );
        y += h3 + sp(6, scale);
    } else {
        y += draw_toggle_row(
            surf,
            text,
            hits,
            x,
            y,
            inner_w,
            i18n::tr("Pause when covered"),
            st.pause_on_covered,
            HitId::PauseCovered,
            fs,
            dry_run,
        ) + sp(4, scale);
        y += draw_toggle_row(
            surf,
            text,
            hits,
            x,
            y,
            inner_w,
            i18n::tr("Pause on battery"),
            st.pause_on_battery,
            HitId::PauseBattery,
            fs,
            dry_run,
        ) + sp(4, scale);
        y += draw_toggle_row(
            surf,
            text,
            hits,
            x,
            y,
            inner_w,
            i18n::tr("Pause in games"),
            st.pause_in_games,
            HitId::PauseInGames,
            fs,
            dry_run,
        ) + sp(6, scale);
    }
    // 4-position Solar System display selector: Show all | Hide rings | Hide belt | Hide all
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.0,
        FontRole::UiRegular,
        i18n::tr("Solar System"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(4, scale);
    let solar_items = [
        SegItem {
            label: i18n::tr("Show all"),
            hit: HitId::SolarDisplay(0),
            active: st.solar_orbits && st.solar_asteroids,
            dot: None,
        },
        SegItem {
            label: i18n::tr("Hide rings"),
            hit: HitId::SolarDisplay(1),
            active: !st.solar_orbits && st.solar_asteroids,
            dot: None,
        },
        SegItem {
            label: i18n::tr("Hide belt"),
            hit: HitId::SolarDisplay(2),
            active: st.solar_orbits && !st.solar_asteroids,
            dot: None,
        },
        SegItem {
            label: i18n::tr("Hide all"),
            hit: HitId::SolarDisplay(3),
            active: !st.solar_orbits && !st.solar_asteroids,
            dot: None,
        },
    ];
    let (_, solar_h) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &solar_items, fs, dry_run);
    y += solar_h + sp(6, scale);
    y += draw_wrapped_lines(
        surf,
        text,
        x,
        y,
        inner_w,
        10.5,
        i18n::tr("Auto-pauses at 0.00% CPU in fullscreen, Lock Screen, or games. Turn off 'Pause in games' & 'Pause when covered' to keep animating while gaming."),
        tok.muted,
        fs,
        dry_run,
    );

    y - y_start
}

/// Bottom card of the dedicated `Live Wallpapers` tab: Screensaver wait time, scene selector,
/// and instant fullscreen Preview button.
#[allow(clippy::too_many_arguments)]
fn draw_card_screensaver(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        tr_personalize("Screensaver"),
        tr_personalize("Launch a fullscreen live scene automatically after inactivity"),
        fs,
        dry_run,
    );

    // Wait time segmented pills: Off | 5 min | 10 min | 20 min | 30 min | 60 min
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        tr_personalize("Wait time"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let wait_items: Vec<SegItem<'_>> = SCREENSAVER_MINUTES
        .iter()
        .enumerate()
        .map(|(idx, (mins, lbl))| SegItem {
            label: tr_personalize(lbl),
            hit: HitId::ScreensaverMinutes(idx),
            active: st.screensaver_minutes == *mins,
            dot: None,
        })
        .collect();
    let (_, wh) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &wait_items, fs, dry_run);
    y += wh + sp(10, scale);

    // Screensaver scene selector + Preview button
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        tr_personalize("Screensaver scene"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let combo_h = sp(30, scale);
    let prev_lbl = tr_personalize("Preview");
    let prev_w = (text.measure_width(prev_lbl, 11.5, scale, FontRole::UiBold) + sp(32, scale))
        .clamp(sp(96, scale), sp(160, scale));
    let dd_w = (inner_w - prev_w - sp(10, scale)).clamp(sp(140, scale), sp(320, scale));
    let dd_r = Rect::new(x, y, dd_w, combo_h);
    let scene_lbl = SCREENSAVER_SCENES
        .iter()
        .find(|(k, _)| *k == st.screensaver_scene.as_str())
        .map(|(_, l)| tr_personalize(l))
        .unwrap_or_else(|| tr_personalize("Same as desktop"));
    draw_modern_combo(
        surf,
        text,
        dd_r,
        scene_lbl,
        fs,
        fs.hover == Some(HitId::Dropdown(DropdownKind::ScreensaverScene)),
        fs.open_dd.is_some_and(|d| d.kind == DropdownKind::ScreensaverScene),
        dry_run,
    );
    push_hit(hits, HitId::Dropdown(DropdownKind::ScreensaverScene), dd_r, fs.view_h, dry_run);

    let prev_r = Rect::new(dd_r.x + dd_r.w + sp(10, scale), y, prev_w, combo_h);
    draw_pill_button(
        surf,
        text,
        prev_r,
        prev_lbl,
        tok,
        scale,
        fs.hover == Some(HitId::ScreensaverPreview),
        true,
        true,
        None,
        0,
        fs.view_h,
        dry_run,
    );
    push_hit(hits, HitId::ScreensaverPreview, prev_r, fs.view_h, dry_run);
    y += combo_h + sp(4, scale);

    y - y_start
}

/// Live miniature THANKSOS desktop preview reflecting `apps_mode`, `shell_mode`, `accent`,
/// `frames_title_active` / `frames_follow_accent`, `taskbar_accent_on` / `taskbar_accent_color`,
/// `frames_corner_radius`, `frames_button_side`, `frames_button_style`, `taskbar_alignment`,
/// and background wallpaper state.
#[allow(clippy::too_many_arguments)]
fn draw_live_desktop_preview(
    surf: &mut ShmSurface,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    fs: &FrameStyle<'_>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    if w < 24 || h < 24 || y + h <= 0 || y >= fs.view_h {
        return;
    }
    let scale = fs.scale;
    let tok = fs.tok;
    let t1 = sp(1, scale).max(1);
    let r = Rect::new(x, y, w, h);
    let rad = tok_radius(tok, 8, w, h, scale);

    // 1. Desktop backdrop (solid color, picture thumbnail, or live theme tint)
    let mut painted_thumb = false;
    if st.wp_mode == "color" {
        let col = theme::hex_to_rgb(&st.wp_color).unwrap_or((14, 18, 28));
        fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, col);
    } else if st.wp_mode == "live" {
        let accent_rgb = theme::hex_to_rgb(&st.accent).unwrap_or(tok.accent);
        with_live_thumb(
            &st.live_mode,
            &st.live_color,
            [accent_rgb.0, accent_rgb.1, accent_rgb.2],
            w.max(16) as u32,
            h.max(9) as u32,
            |pix| {
                blit_thumb_rounded(surf, r, rad, pix, fs.view_h);
            },
        );
        painted_thumb = true;
    } else if (st.wp_mode == "picture" || st.wp_mode == "slideshow") && !st.wp_image.is_empty() {
        let img_path = Path::new(&st.wp_image);
        if let Some(pix) = load_thumb_cached(thumbs, img_path, w as u32, h as u32) {
            blit_thumb_rounded(surf, r, rad, pix, fs.view_h);
            painted_thumb = true;
        }
    }
    if st.wp_mode != "color" && !painted_thumb {
        let tint = if st.wp_mode == "live" {
            LIVE_COLORS
                .iter()
                .find(|(k, _, _)| *k == st.live_color.as_str())
                .and_then(|(_, _, dot)| *dot)
                .unwrap_or(tok.accent)
        } else {
            tok.accent
        };
        let bg_base = mix_rgb((14, 18, 30), tint, 0.22);
        fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg_base);
        let glow_h = (h * 45 / 100).max(10);
        let glow_r = rad.min(glow_h / 2);
        let glow_col = mix_rgb((22, 28, 46), tint, 0.36);
        fill_rounded_rect(
            surf,
            r.x + sp(6, scale),
            r.y + h / 4,
            (w - sp(12, scale)).max(4),
            glow_h,
            glow_r,
            glow_col,
        );
    }

    let app_tok = resolve_mode_tokens(st.apps_mode == ThemeMode::Light, &st.accent);
    let shell_tok = resolve_mode_tokens(st.shell_mode == ThemeMode::Light, &st.accent);

    // 2. Tiny desktop icons on the left when desktop icons are enabled
    let tb_h = (h / 6).clamp(sp(18, scale), sp(24, scale));
    let work_h = (h - tb_h).max(16);
    if st.show_icons {
        let ic_sz = sp(10, scale).max(6);
        let ic_x = r.x + sp(9, scale);
        for idx in 0..3 {
            let ic_y = r.y + sp(10, scale) + idx * (ic_sz + sp(11, scale));
            if ic_y + ic_sz + sp(5, scale) >= r.y + work_h {
                break;
            }
            let ic_col = match idx {
                0 => (0x38, 0xbd, 0xf8),
                1 => (0xf5, 0xb9, 0x42),
                _ => (0x94, 0xa3, 0xb8),
            };
            let irad = sp(2, scale).max(1);
            fill_rounded_rect(surf, ic_x, ic_y, ic_sz, ic_sz, irad, ic_col);
            let lbl_w = ic_sz + sp(4, scale);
            fill_rounded_rect(
                surf,
                ic_x - sp(2, scale),
                ic_y + ic_sz + sp(2, scale),
                lbl_w,
                sp(2, scale).max(1),
                1,
                (235, 240, 248),
            );
        }
    }

    // Scaled corner radius mirroring `frames_corner_radius` (`0` -> sharp 90deg corners)
    let win_r = if st.frames_corner_radius <= 0 {
        0
    } else {
        sp((st.frames_corner_radius * 2 / 3).max(3), scale)
    };

    // 3. Secondary background window (adds layered depth)
    let bw_x = r.x + (w * 20 / 100);
    let bw_y = r.y + sp(10, scale);
    let bw_w = (w * 54 / 100).max(24);
    let bw_h = (work_h * 58 / 100).max(20);
    fill_rounded_rect(surf, bw_x, bw_y, bw_w, bw_h, win_r, app_tok.sidebar);
    stroke_rounded_rect(surf, bw_x, bw_y, bw_w, bw_h, win_r, t1, app_tok.border);

    // 4. Foreground active app window (shows apps_mode, window frame tint, corner radius & accent)
    let wx = r.x + (w * 28 / 100);
    let wy = r.y + sp(22, scale);
    let ww = (w - (wx - r.x) - sp(10, scale)).max(36);
    let wh = (work_h - sp(30, scale)).max(28);
    fill_rounded_rect(surf, wx, wy, ww, wh, win_r, app_tok.card);

    let title_h = sp(17, scale).min(wh / 2);
    let title_bg = st.target_bar_color(PaletteTarget::Frames);
    let title_ink = theme::contrast_ink(title_bg);
    if win_r > 0 {
        fill_rounded_rect(surf, wx, wy, ww, title_h, win_r, title_bg);
        let sq = win_r.min(title_h / 2);
        surf.fill_rect(wx, wy + title_h - sq, ww, sq, title_bg);
    } else {
        surf.fill_rect(wx, wy, ww, title_h, title_bg);
    }

    // Window buttons (left or right, classic / modern / dots) + mini title bar line
    let btn_sz = sp(5, scale).max(3);
    let btn_gap = sp(3, scale).max(2);
    let btns_w = btn_sz * 3 + btn_gap * 2;
    let btns_y = wy + (title_h - btn_sz) / 2;
    let left_btns = st.frames_button_side == "left";
    let btns_x0 = if left_btns {
        wx + sp(6, scale)
    } else {
        wx + ww - sp(6, scale) - btns_w
    };
    let bar_x = if left_btns {
        btns_x0 + btns_w + sp(7, scale)
    } else {
        wx + sp(8, scale)
    };
    let bar_w = (ww - btns_w - sp(22, scale)).clamp(8, sp(46, scale));
    let bar_h = sp(3, scale).max(2);
    fill_rounded_rect(
        surf,
        bar_x,
        wy + (title_h - bar_h) / 2,
        bar_w,
        bar_h,
        bar_h / 2,
        mix_rgb(title_bg, title_ink, 0.72),
    );
    for bi in 0..3 {
        let bx = btns_x0 + bi * (btn_sz + btn_gap);
        let is_close = if left_btns { bi == 0 } else { bi == 2 };
        let col = if st.frames_button_style == "dots" {
            let idx = if left_btns { bi } else { 2 - bi };
            match idx {
                0 => (0xef, 0x44, 0x44),
                1 => (0xf5, 0x9e, 0x0b),
                _ => (0x22, 0xc5, 0x5e),
            }
        } else if is_close {
            (0xe8, 0x3b, 0x48)
        } else {
            mix_rgb(title_bg, title_ink, 0.65)
        };
        let brad = if st.frames_button_style == "dots" || st.frames_button_style == "modern" {
            btn_sz / 2
        } else {
            0
        };
        fill_rounded_rect(surf, bx, btns_y, btn_sz, btn_sz, brad, col);
    }

    // Active window body: mini sidebar + card + accent pill & toggle
    let body_y = wy + title_h + sp(5, scale);
    let body_h = (wh - title_h - sp(10, scale)).max(8);
    let side_w = (ww * 27 / 100).max(12);
    let side_x = wx + sp(5, scale);
    let card_r = win_r.min(sp(4, scale));
    fill_rounded_rect(surf, side_x, body_y, side_w, body_h, card_r, app_tok.sidebar);
    let nav_h = sp(7, scale).max(4);
    if body_h > nav_h + sp(6, scale) {
        fill_rounded_rect(
            surf,
            side_x + sp(3, scale),
            body_y + sp(4, scale),
            (side_w - sp(6, scale)).max(4),
            nav_h,
            card_r.min(nav_h / 2),
            app_tok.accent,
        );
        if body_h > nav_h * 2 + sp(12, scale) {
            fill_rounded_rect(
                surf,
                side_x + sp(3, scale),
                body_y + sp(4, scale) + nav_h + sp(4, scale),
                (side_w - sp(8, scale)).max(4),
                sp(4, scale).max(2),
                1,
                app_tok.border_strong,
            );
        }
    }

    let c_x = side_x + side_w + sp(5, scale);
    let c_w = (wx + ww - sp(5, scale) - c_x).max(12);
    fill_rounded_rect(surf, c_x, body_y, c_w, body_h, card_r, app_tok.card2);
    if c_w > sp(16, scale) && body_h > sp(20, scale) {
        let sk_x = c_x + sp(6, scale);
        let sk_w = (c_w - sp(12, scale)).max(6);
        let line_h = sp(3, scale).max(2);
        fill_rounded_rect(surf, sk_x, body_y + sp(6, scale), (sk_w * 3 / 4).max(6), line_h, 1, app_tok.text);
        fill_rounded_rect(surf, sk_x, body_y + sp(13, scale), sk_w, line_h, 1, app_tok.muted);
        let pill_y = body_y + body_h - sp(14, scale);
        if pill_y > body_y + sp(18, scale) {
            let pw = (sk_w / 2).clamp(sp(16, scale), sp(32, scale));
            let ph = sp(8, scale).max(5);
            fill_rounded_rect(surf, sk_x, pill_y, pw, ph, ph / 2, app_tok.accent);
            let tw = sp(14, scale);
            if sk_w > pw + tw + sp(6, scale) {
                draw_toggle_switch(surf, c_x + c_w - sp(6, scale) - tw, pill_y, tw, ph, true, &app_tok);
            }
        }
    }
    stroke_rounded_rect(surf, wx, wy, ww, wh, win_r, t1, app_tok.border_strong);

    // 5. Taskbar at bottom (reflects shell_mode, taskbar_accent_on/color, and alignment)
    let tb_y = r.y + r.h - tb_h;
    let tb_bg = if st.taskbar_accent_on {
        st.target_bar_color(PaletteTarget::Taskbar)
    } else {
        shell_tok.sidebar
    };
    fill_rounded_rect(surf, r.x, tb_y, r.w, tb_h, rad, tb_bg);
    if rad > 0 {
        surf.fill_rect(r.x, tb_y, r.w, rad.min(tb_h / 2), tb_bg);
    }
    let tb_sep = if st.taskbar_accent_on {
        mix_rgb(tb_bg, (255, 255, 255), 0.20)
    } else {
        shell_tok.border
    };
    surf.fill_rect(r.x, tb_y, r.w, t1, tb_sep);

    // THANKSOS 3x3 square-grid Start logo (Iron Rule #1: strict 90deg sharp corners!) + 3 app tiles
    let sq = sp(2, scale).max(2);
    let sq_gap = sp(1, scale).max(1);
    let logo_sz = sq * 3 + sq_gap * 2;
    let item_sz = logo_sz + sp(3, scale);
    let item_gap = sp(5, scale);
    let group_w = logo_sz + item_gap + 3 * item_sz + 2 * item_gap;
    let gx = if st.taskbar_alignment == "center" {
        r.x + (r.w - group_w) / 2
    } else {
        r.x + sp(8, scale)
    };
    let ly = tb_y + (tb_h - logo_sz) / 2;

    if thanksos_common_rs::theme::contrast_ratio_rgb(THANKSOS_LOGO_BLUE, tb_bg) < 2.2 {
        let pad = sp(2, scale).max(1);
        surf.fill_rect(gx - pad, ly - pad, logo_sz + pad * 2, logo_sz + pad * 2, (0x0c, 0x10, 0x18));
    }
    for row in 0..3 {
        for col_i in 0..3 {
            let c = if row == 1 && col_i == 1 {
                THANKSOS_LOGO_YELLOW
            } else {
                THANKSOS_LOGO_BLUE
            };
            surf.fill_rect(
                gx + col_i * (sq + sq_gap),
                ly + row * (sq + sq_gap),
                sq,
                sq,
                c,
            );
        }
    }

    let tb_ink = theme::contrast_ink(tb_bg);
    let ind_col = if st.taskbar_accent_on { tb_ink } else { shell_tok.accent };
    let mut ax = gx + logo_sz + item_gap;
    let ay = tb_y + (tb_h - item_sz) / 2;
    for ai in 0..3 {
        let fill = if ai == 0 {
            mix_rgb(tb_bg, tb_ink, 0.24)
        } else {
            mix_rgb(tb_bg, tb_ink, 0.12)
        };
        let ir = sp(3, scale).max(1);
        fill_rounded_rect(surf, ax, ay, item_sz, item_sz, ir, fill);
        if ai == 0 {
            let ind_h = sp(2, scale).max(1);
            surf.fill_rect(
                ax + sp(2, scale),
                tb_y + tb_h - ind_h - t1,
                (item_sz - sp(4, scale)).max(3),
                ind_h,
                ind_col,
            );
        }
        ax += item_sz + item_gap;
    }

    let clk_w = sp(18, scale);
    let clk_h = sp(4, scale).max(2);
    fill_rounded_rect(
        surf,
        r.x + r.w - sp(8, scale) - clk_w,
        tb_y + (tb_h - clk_h) / 2,
        clk_w,
        clk_h,
        clk_h / 2,
        mix_rgb(tb_bg, tb_ink, 0.55),
    );

    // 6. Outer preview bezel border
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t1, tok.border_strong);
}

#[allow(clippy::too_many_arguments)]
fn draw_card_colors(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Appearance & Preview"),
        i18n::tr("Theme mode, bar tint, and live desktop look"),
        fs,
        dry_run,
    );

    // Light | Dark | Custom segmented selector
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::t(MsgKey::Appearance),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let light_lbl = i18n::t(MsgKey::Light);
    let dark_lbl = i18n::t(MsgKey::Dark);
    let custom_lbl = i18n::t(MsgKey::Custom);
    let cm_idx = st.color_mode_index();
    let mode_items = [
        SegItem {
            label: light_lbl,
            hit: HitId::ColorMode(0),
            active: cm_idx == 0,
            dot: None,
        },
        SegItem {
            label: dark_lbl,
            hit: HitId::ColorMode(1),
            active: cm_idx == 1,
            dot: None,
        },
        SegItem {
            label: custom_lbl,
            hit: HitId::ColorMode(2),
            active: cm_idx == 2,
            dot: None,
        },
    ];
    let (_, mh) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &mode_items, fs, dry_run);
    y += mh + sp(8, scale);

    if st.custom_mode_open {
        let shell_items = [
            SegItem {
                label: light_lbl,
                hit: HitId::ShellMode(0),
                active: st.shell_mode == ThemeMode::Light,
                dot: None,
            },
            SegItem {
                label: dark_lbl,
                hit: HitId::ShellMode(1),
                active: st.shell_mode == ThemeMode::Dark,
                dot: None,
            },
        ];
        let apps_items = [
            SegItem {
                label: light_lbl,
                hit: HitId::AppsMode(0),
                active: st.apps_mode == ThemeMode::Light,
                dot: None,
            },
            SegItem {
                label: dark_lbl,
                hit: HitId::AppsMode(1),
                active: st.apps_mode == ThemeMode::Dark,
                dot: None,
            },
        ];

        let mut scratch = Vec::new();
        for (lbl, items) in [
            (i18n::tr("Choose your default shell mode"), &shell_items[..]),
            (i18n::tr("Choose your default app mode"), &apps_items[..]),
        ] {
            let lw = text.measure_width(lbl, 11.5, scale, FontRole::UiRegular);
            let (seg_w, _) = draw_segmented_pills(surf, text, &mut scratch, 0, 0, inner_w, items, fs, true);
            if lw + sp(10, scale) + seg_w <= inner_w {
                let seg_x = x + inner_w - seg_w;
                let (_, sh) = draw_segmented_pills(
                    surf,
                    text,
                    hits,
                    seg_x,
                    y,
                    seg_w,
                    items,
                    fs,
                    dry_run,
                );
                let (a, d, _) = text.line_metrics(11.5, scale, FontRole::UiRegular);
                if !dry_run && y + sh > 0 && y < fs.view_h {
                    surf.draw_text(
                        text,
                        x,
                        y + (sh + a - d) / 2,
                        seg_x - sp(6, scale),
                        lbl,
                        11.5,
                        scale,
                        FontRole::UiRegular,
                        tok.text,
                    );
                }
                y += sh + sp(6, scale);
            } else {
                y += draw_label_line(surf, text, x, y, inner_w, 11.5, FontRole::UiRegular, lbl, tok.text, fs, dry_run)
                    + sp(4, scale);
                let (_, sh) = draw_segmented_pills(surf, text, hits, x, y, inner_w, items, fs, dry_run);
                y += sh + sp(6, scale);
            }
        }
        y += sp(2, scale);
    }

    y += draw_toggle_row(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        i18n::tr("Accent colour on taskbar and title bars"),
        st.accent_on_bars(),
        HitId::AccentOnBars,
        fs,
        dry_run,
    ) + sp(4, scale);

    y += draw_divider(surf, x, y, inner_w, fs, dry_run);

    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Live desktop preview"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let prev_h = if st.custom_mode_open {
        (inner_w * 7 / 16).clamp(sp(84, scale), sp(112, scale))
    } else {
        (inner_w / 2).clamp(sp(112, scale), sp(142, scale))
    };
    if !dry_run {
        draw_live_desktop_preview(surf, st, thumbs, fs, x, y, inner_w, prev_h);
    }
    y += prev_h + sp(8, scale);

    // Compact live spec summary under preview
    let shell_lbl = if st.shell_mode == ThemeMode::Light {
        i18n::t(MsgKey::Light)
    } else {
        i18n::t(MsgKey::Dark)
    };
    let apps_lbl = if st.apps_mode == ThemeMode::Light {
        i18n::t(MsgKey::Light)
    } else {
        i18n::t(MsgKey::Dark)
    };
    let corner_lbl = i18n::tr(CORNER_SIZES[corner_size_index(st.frames_corner_radius)].1);
    let align_lbl = if st.taskbar_alignment == "left" {
        i18n::tr("Left")
    } else {
        i18n::tr("Centered")
    };
    let line1 = format!(
        "{}: {shell_lbl}  \u{b7}  {}: {apps_lbl}",
        i18n::tr("Shell"),
        i18n::tr("Apps"),
    );
    let line2 = format!(
        "{}: {corner_lbl}  \u{b7}  {}: {align_lbl}",
        i18n::tr("Corners"),
        i18n::tr("Taskbar"),
    );
    y += draw_label_line(surf, text, x, y, inner_w, 11.0, FontRole::UiRegular, &line1, tok.text, fs, dry_run)
        + sp(2, scale);
    y += draw_label_line(surf, text, x, y, inner_w, 10.5, FontRole::UiRegular, &line2, tok.muted, fs, dry_run)
        + sp(10, scale);

    // Pill button: More color settings (lives in Tab 3 `Colors` right below the preview summary)
    let btn_h = sp(28, scale);
    let mcs_lbl = i18n::tr("More color settings");
    let mcs_w = (text.measure_width(mcs_lbl, 11.5, scale, FontRole::UiRegular) + sp(28, scale)).min(inner_w);
    let mcs_r = Rect::new(x, y, mcs_w, btn_h);
    draw_pill_button_ex(
        surf,
        text,
        mcs_r,
        mcs_lbl,
        tok,
        scale,
        fs.hover == Some(HitId::MoreColorSettings),
        fs.is_pressed(HitId::MoreColorSettings),
        false,
        true,
        None,
        0,
        fs.view_h,
        dry_run,
    );
    push_hit(hits, HitId::MoreColorSettings, mcs_r, fs.view_h, dry_run);
    y += btn_h;

    y - y_start
}

/// Palette grid geometry: the 32 hues sit in an even 8 x 4 block and the five neutrals (ending
/// with pure black) form one full-width row of wider chips under it, so nothing hangs alone.
/// Returns one rect per `PALETTE_SWATCHES` entry and the block height.
fn palette_swatch_rects(x: i32, y: i32, inner_w: i32, scale: f32) -> (Vec<Rect>, i32) {
    const COLS: i32 = 8;
    const HUES: usize = 32;
    let gap = sp(7, scale).max(1);
    let cell = ((inner_w - (COLS - 1) * gap) / COLS).clamp(sp(16, scale).max(4), sp(50, scale));
    let grid_w = COLS * cell + (COLS - 1) * gap;
    let mut rects = Vec::with_capacity(PALETTE_SWATCHES.len());
    for i in 0..HUES {
        let (c, r) = ((i as i32) % COLS, (i as i32) / COLS);
        rects.push(Rect::new(x + c * (cell + gap), y + r * (cell + gap), cell, cell));
    }
    let rows = (HUES as i32) / COLS;
    let ny = y + rows * (cell + gap) + sp(4, scale);
    let n = (PALETTE_SWATCHES.len() - HUES) as i32;
    let chip_h = (cell * 3 / 4).max(sp(14, scale).max(4));
    let chip_w = (grid_w - (n - 1) * gap) / n;
    for j in 0..n {
        // The last chip absorbs rounding so the neutral row ends flush with the hue block.
        let w = if j == n - 1 { grid_w - j * (chip_w + gap) } else { chip_w };
        rects.push(Rect::new(x + j * (chip_w + gap), ny, w, chip_h));
    }
    (rects, ny + chip_h - y)
}

/// Right primary card of the `Colors` tab: unified Fitts's-law color picker placing target
/// selector, live status readout, 37-swatch grid, and action pills in one tight zone.
#[allow(clippy::too_many_arguments)]
fn draw_card_color_swatches(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Color & Palette"),
        i18n::tr("Pick a target below, then click any swatch immediately beneath"),
        fs,
        dry_run,
    );

    // 1. Colour palette target segmented pill right at the top of the Swatches card
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Colour palette target"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let tgt_items = [
        SegItem {
            label: i18n::t(MsgKey::AccentColor),
            hit: HitId::PaletteTarget(PaletteTarget::Accent),
            active: st.palette_target == PaletteTarget::Accent,
            dot: Some(st.target_bar_color(PaletteTarget::Accent)),
        },
        SegItem {
            label: i18n::tr("Window frames"),
            hit: HitId::PaletteTarget(PaletteTarget::Frames),
            active: st.palette_target == PaletteTarget::Frames,
            dot: Some(st.target_bar_color(PaletteTarget::Frames)),
        },
        SegItem {
            label: i18n::tr("Taskbar"),
            hit: HitId::PaletteTarget(PaletteTarget::Taskbar),
            active: st.palette_target == PaletteTarget::Taskbar,
            dot: Some(st.target_bar_color(PaletteTarget::Taskbar)),
        },
    ];
    let (_, th) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &tgt_items, fs, dry_run);
    y += th + sp(4, scale);

    // 2. Compact status line (hovered swatch preview or current target hex) — ~24px bridge to swatches
    let cur_col = st.target_current_color();
    let hovered_hex = match fs.hover {
        Some(HitId::PaletteSwatch(i)) => PALETTE_SWATCHES.get(i).map(|h| (*h).to_string()),
        _ => None,
    };
    let (prefix, shown) = match (&hovered_hex, &cur_col) {
        (Some(h), _) => (i18n::tr("Preview"), Some(h.clone())),
        (None, Some(c)) => (i18n::tr("Current"), Some(c.clone())),
        (None, None) => (i18n::tr("Current"), None),
    };
    let follow_suffix = if hovered_hex.is_none()
        && ((st.palette_target == PaletteTarget::Frames && st.frames_follow_accent)
            || (st.palette_target == PaletteTarget::Taskbar
                && st.taskbar_accent_on
                && st.taskbar_accent_color.is_none()))
    {
        format!(" ({})", i18n::tr("Accent"))
    } else {
        String::new()
    };
    let readout = match &shown {
        Some(hex) => format!(
            "{prefix} {}: {}{follow_suffix}",
            st.palette_target.label().to_lowercase(),
            hex.to_uppercase()
        ),
        None => format!(
            "{prefix} {}: {}",
            st.palette_target.label().to_lowercase(),
            i18n::tr("Default").to_lowercase()
        ),
    };
    let row_h = sp(20, scale);
    let chip = sp(14, scale);
    if !dry_run && y + row_h > 0 && y < fs.view_h {
        let rgb = shown
            .as_deref()
            .and_then(theme::hex_to_rgb)
            .unwrap_or_else(|| st.target_bar_color(st.palette_target));
        let cy = y + (row_h - chip) / 2;
        let rad = tok_radius(tok, 4, chip, chip, scale);
        fill_rounded_rect(surf, x, cy, chip, chip, rad, rgb);
        stroke_rounded_rect(surf, x, cy, chip, chip, rad, sp(1, scale).max(1), tok.border_strong);
        let (a, d, _) = text.line_metrics(11.5, scale, FontRole::UiBold);
        let tx = x + chip + sp(8, scale);
        let el = text.elide_right(&readout, (x + inner_w - tx).max(12), 11.5, scale, FontRole::UiBold);
        surf.draw_text(text, tx, y + (row_h + a - d) / 2, x + inner_w, &el, 11.5, scale, FontRole::UiBold, tok.text);
    }
    y += row_h + sp(6, scale);

    // 3. Color Swatches (8x4 chromatic grid + full-width neutral/black row) immediately below
    let (rects, grid_h) = palette_swatch_rects(x, y, inner_w, scale);
    for (i, (hex, r)) in PALETTE_SWATCHES.iter().zip(rects).enumerate() {
        let is_cur = cur_col.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(hex));
        let is_hov = fs.hover == Some(HitId::PaletteSwatch(i));
        let rgb = theme::hex_to_rgb(hex).unwrap_or((0, 0, 0));
        draw_color_swatch(surf, r, rgb, is_cur, is_hov, fs, dry_run);
        push_hit(hits, HitId::PaletteSwatch(i), r, fs.view_h, dry_run);
    }
    y += grid_h + sp(10, scale);

    // 4. Custom colour..., [Follow accent], Reset to default immediately below the swatches
    let btn_h = sp(28, scale);
    let bgap = sp(8, scale);
    type Action<'a> = (&'a str, HitId, bool, Option<(u8, u8, u8)>);
    let mut actions: Vec<Action<'_>> = vec![(
        i18n::tr("Custom colour..."),
        HitId::PaletteCustom,
        true,
        Some(st.target_bar_color(st.palette_target)),
    )];
    if st.palette_target != PaletteTarget::Accent {
        actions.push((i18n::tr("Follow accent"), HitId::PaletteFollow, st.can_follow_target(), None));
    }
    actions.push((i18n::t(MsgKey::Reset), HitId::PaletteReset, st.can_reset_target(), None));

    let mut bx = x;
    let mut by = y;
    for (lbl, hid, en, dot) in actions {
        let extra = if dot.is_some() { sp(16, scale) } else { 0 };
        let bw = (text.measure_width(lbl, 11.5, scale, FontRole::UiRegular) + sp(26, scale) + extra)
            .min(inner_w);
        if bx > x && bx + bw > x + inner_w {
            bx = x;
            by += btn_h + bgap;
        }
        let r = Rect::new(bx, by, bw, btn_h);
        draw_pill_button(
            surf,
            text,
            r,
            lbl,
            tok,
            scale,
            fs.hover == Some(hid),
            false,
            en,
            dot,
            0,
            fs.view_h,
            dry_run,
        );
        if en {
            push_hit(hits, hid, r, fs.view_h, dry_run);
        }
        bx += bw + bgap;
    }
    y = by + btn_h + sp(8, scale);

    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        10.5,
        FontRole::UiRegular,
        i18n::tr("Bottom row: neutral greys and pure black."),
        tok.muted,
        fs,
        dry_run,
    );

    y - y_start
}

/// One labelled control of the `Layout & Style` card: a muted caption over a segmented pill row.
/// Returns the height used, including the gap below.
#[allow(clippy::too_many_arguments)]
fn draw_labelled_segments(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    label: &str,
    items: &[SegItem<'_>],
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let mut y = y_start;
    y += draw_label_line(surf, text, x, y, inner_w, 11.5, FontRole::UiRegular, label, fs.tok.muted, fs, dry_run)
        + sp(6, scale);
    let (_, h) = draw_segmented_pills(surf, text, hits, x, y, inner_w, items, fs, dry_run);
    y += h + sp(12, scale);
    y - y_start
}

/// Card 1: four independent, live-applying controls. Each one shows its own config value and
/// writes only its own key, so any mix works (e.g. Centered + Sharp + Classic + Classic).
#[allow(clippy::too_many_arguments)]
fn draw_card_layout_style(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let mut y = y_start;
    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Shell Layout"),
        i18n::tr("Each choice applies at once and changes nothing else"),
        fs,
        dry_run,
    );

    // 1. Taskbar alignment
    let align_items: Vec<SegItem<'_>> = TASKBAR_ALIGNMENTS
        .iter()
        .enumerate()
        .map(|(i, (id, lbl))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::TaskbarAlign(i),
            active: st.taskbar_alignment == *id,
            dot: None,
        })
        .collect();
    y += draw_labelled_segments(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        i18n::tr("Taskbar alignment"),
        &align_items,
        fs,
        dry_run,
    );

    // 2. Corners
    let corner_idx = corner_size_index(st.frames_corner_radius);
    let corner_items: Vec<SegItem<'_>> = CORNER_SIZES
        .iter()
        .enumerate()
        .map(|(i, (_, lbl))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::CornerSize(i),
            active: i == corner_idx,
            dot: None,
        })
        .collect();
    y += draw_labelled_segments(surf, text, hits, x, y, inner_w, i18n::tr("Corners"), &corner_items, fs, dry_run);

    // 3. Shell UI style
    let style_items: Vec<SegItem<'_>> = SHELL_UI_STYLES
        .iter()
        .enumerate()
        .map(|(i, (style, lbl))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::UiStyle(i),
            active: st.ui_style == *style,
            dot: None,
        })
        .collect();
    y += draw_labelled_segments(surf, text, hits, x, y, inner_w, i18n::tr("Shell UI style"), &style_items, fs, dry_run);

    // 4. Start menu style
    let start_items: Vec<SegItem<'_>> = START_MENU_LAYOUTS
        .iter()
        .enumerate()
        .map(|(i, (id, lbl))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::StartLayout(i),
            active: st.startmenu_layout == *id,
            dot: None,
        })
        .collect();
    y += draw_labelled_segments(surf, text, hits, x, y, inner_w, i18n::tr("Start menu style"), &start_items, fs, dry_run);

    // No trailing gap below the last row.
    y - y_start - sp(12, fs.scale)
}

#[allow(clippy::too_many_arguments)]
fn draw_card_shell_style(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Window Frames & Taskbar"),
        i18n::tr("Title bar buttons, window motion, and the taskbar's own look"),
        fs,
        dry_run,
    );

    // Taskbar look: Classic | Modern (bar surface only; alignment lives in Layout & Style)
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Taskbar look"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);
    let tb_style_items = [
        SegItem {
            label: i18n::tr("Classic"),
            hit: HitId::TaskbarStyle(0),
            active: st.taskbar_style == "classic",
            dot: None,
        },
        SegItem {
            label: i18n::tr("Modern"),
            hit: HitId::TaskbarStyle(1),
            active: st.taskbar_style == "modern",
            dot: None,
        },
    ];
    let (_, h1) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &tb_style_items, fs, dry_run);
    y += h1 + sp(12, scale);

    let btn_h = sp(28, scale);
    let bgap = sp(8, scale);

    y += draw_toggle_row(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        i18n::tr("Window buttons on left"),
        st.frames_button_side == "left",
        HitId::ButtonsLeft,
        fs,
        dry_run,
    ) + sp(6, scale);

    // Window button style: Classic | Modern Pills | Color Dots
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Window button style"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);
    let mut px = x;
    let mut py = y;
    for (idx, (sid, lbl)) in BUTTON_STYLES.iter().enumerate() {
        let lbl = i18n::tr(lbl);
        let bw = (text.measure_width(lbl, 11.5, scale, FontRole::UiBold) + sp(26, scale)).min(inner_w);
        if px > x && px + bw > x + inner_w {
            px = x;
            py += btn_h + bgap;
        }
        let r = Rect::new(px, py, bw, btn_h);
        draw_pill_button(
            surf,
            text,
            r,
            lbl,
            tok,
            scale,
            fs.hover == Some(HitId::ButtonStyle(idx)),
            st.frames_button_style == *sid,
            true,
            None,
            0,
            fs.view_h,
            dry_run,
        );
        push_hit(hits, HitId::ButtonStyle(idx), r, fs.view_h, dry_run);
        px += bw + bgap;
    }
    y = py + btn_h + sp(10, scale);

    // Window physics: Instant (Off) | Crisp Springs | Elastic
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Window physics"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);
    let mut px = x;
    let mut py = y;
    for (idx, (pid, lbl)) in WINDOW_PHYSICS_MODES.iter().enumerate() {
        let lbl = i18n::tr(lbl);
        let bw = (text.measure_width(lbl, 11.5, scale, FontRole::UiBold) + sp(26, scale)).min(inner_w);
        if px > x && px + bw > x + inner_w {
            px = x;
            py += btn_h + bgap;
        }
        let r = Rect::new(px, py, bw, btn_h);
        draw_pill_button(
            surf,
            text,
            r,
            lbl,
            tok,
            scale,
            fs.hover == Some(HitId::WindowPhysics(idx)),
            st.frames_window_physics == *pid,
            true,
            None,
            0,
            fs.view_h,
            dry_run,
        );
        push_hit(hits, HitId::WindowPhysics(idx), r, fs.view_h, dry_run);
        px += bw + bgap;
    }
    y = py + btn_h;

    y - y_start
}

#[allow(clippy::too_many_arguments)]
fn draw_card_desktop_icons(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Icons & Folders"),
        i18n::tr("Folder artwork, icon sizing, and grid behaviour"),
        fs,
        dry_run,
    );

    // Icon & folder style full-pill segmented toggle: Classic | Esports
    let folder_items: Vec<SegItem<'_>> = FOLDER_STYLES
        .iter()
        .enumerate()
        .map(|(idx, (k, lbl))| SegItem {
            label: i18n::tr(lbl),
            hit: HitId::FolderStyle(idx),
            active: st.folder_style == *k,
            dot: None,
        })
        .collect();
    y += draw_labelled_segments(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        i18n::tr("Icon & folder style"),
        &folder_items,
        fs,
        dry_run,
    );

    // Icon size dropdown
    let combo_h = sp(30, scale);
    let sz_w = sp(200, scale).min(inner_w);
    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Icon size"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(5, scale);

    let sz_r = Rect::new(x, y, sz_w, combo_h);
    let sz_lbl = ICON_SIZES
        .iter()
        .find(|(px, _)| *px == st.icon_size)
        .map(|(_, l)| i18n::tr(l).to_string())
        .unwrap_or_else(|| format!("{} px", st.icon_size));
    draw_modern_combo(
        surf,
        text,
        sz_r,
        &sz_lbl,
        fs,
        fs.hover == Some(HitId::Dropdown(DropdownKind::IconSize)),
        fs.open_dd.is_some_and(|d| d.kind == DropdownKind::IconSize),
        dry_run,
    );
    push_hit(hits, HitId::Dropdown(DropdownKind::IconSize), sz_r, fs.view_h, dry_run);
    y += combo_h + sp(12, scale);

    // Modern pill toggle switches
    let toggles = [
        (i18n::tr("Show desktop icons"), st.show_icons, HitId::ShowIcons),
        (i18n::tr("Auto arrange"), st.auto_arrange, HitId::AutoArrange),
        (i18n::tr("Align to grid"), st.align_to_grid, HitId::AlignGrid),
    ];
    let last = toggles.len() - 1;
    for (i, (lbl, on, hid)) in toggles.into_iter().enumerate() {
        y += draw_toggle_row(surf, text, hits, x, y, inner_w, lbl, on, hid, fs, dry_run);
        if i < last {
            y += sp(2, scale);
        }
    }

    y - y_start
}

/// Wrapped row of plain pill buttons; returns the height used.
#[allow(clippy::too_many_arguments)]
fn draw_pill_row(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    x: i32,
    y: i32,
    inner_w: i32,
    items: &[(&str, HitId)],
    fs: &FrameStyle<'_>,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let btn_h = sp(28, scale);
    let bgap = sp(8, scale);
    let mut bx = x;
    let mut by = y;
    for &(lbl, hid) in items {
        let bw = (text.measure_width(lbl, 11.5, scale, FontRole::UiRegular) + sp(26, scale)).min(inner_w);
        if bx > x && bx + bw > x + inner_w {
            bx = x;
            by += btn_h + bgap;
        }
        let r = Rect::new(bx, by, bw, btn_h);
        draw_pill_button(
            surf,
            text,
            r,
            lbl,
            fs.tok,
            scale,
            fs.hover == Some(hid),
            false,
            true,
            None,
            0,
            fs.view_h,
            dry_run,
        );
        push_hit(hits, hid, r, fs.view_h, dry_run);
        bx += bw + bgap;
    }
    by + btn_h - y
}

/// Right half of the `Desktop & Icons` tab: the system icon picker and related pages.
#[allow(clippy::too_many_arguments)]
fn draw_card_desktop_links(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let mut y = y_start;

    y += draw_card_header(
        surf,
        text,
        x,
        y,
        inner_w,
        i18n::tr("Desktop System Icons"),
        i18n::tr("Choose which system icons sit on the desktop"),
        fs,
        dry_run,
    );

    let mut shown_sys = Vec::new();
    if st.special_pc { shown_sys.push(i18n::tr("My PC")); }
    if st.special_home { shown_sys.push(i18n::tr("User's Files")); }
    if st.special_trash { shown_sys.push(i18n::tr("Recycle Bin")); }
    if st.special_network { shown_sys.push(i18n::t(MsgKey::Network)); }
    if st.special_control_panel { shown_sys.push(i18n::tr("Control Panel")); }
    let active_hdr = i18n::tr("Active");
    let sys_summary = if shown_sys.is_empty() {
        format!("{active_hdr}: {}", i18n::tr("None"))
    } else {
        format!("{active_hdr}: {}", shown_sys.join(" \u{b7} "))
    };
    y += draw_wrapped_lines(
        surf,
        text,
        x,
        y,
        inner_w,
        11.0,
        &sys_summary,
        tok.text,
        fs,
        dry_run,
    ) + sp(4, scale);

    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.0,
        FontRole::UiRegular,
        i18n::tr("Computer, user files, Recycle Bin, Network, and Control Panel."),
        tok.muted,
        fs,
        dry_run,
    ) + sp(10, scale);
    y += draw_pill_row(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        &[(i18n::tr("Desktop icon settings"), HitId::DesktopIconSettings)],
        fs,
        dry_run,
    );
    y += sp(8, scale);
    y += draw_divider(surf, x, y, inner_w, fs, dry_run);

    y += draw_label_line(
        surf,
        text,
        x,
        y,
        inner_w,
        11.5,
        FontRole::UiRegular,
        i18n::tr("Related pages"),
        tok.muted,
        fs,
        dry_run,
    ) + sp(6, scale);
    y += draw_pill_row(
        surf,
        text,
        hits,
        x,
        y,
        inner_w,
        &[
            (i18n::tr("Start button & wheel"), HitId::FooterLink(1)),
            (i18n::tr("Lock screen background"), HitId::FooterLink(2)),
        ],
        fs,
        dry_run,
    );

    y - y_start
}

// ---------------------------------------------------------------------------
// Curated 1-Click Themes Gallery Card & Miniature Live Preview
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum MiniWpKind {
    Live,
    Static,
    Solid,
}

#[derive(Clone, Copy)]
struct ThemeCardSpec<'a> {
    id: &'a str,
    name: &'a str,
    tagline: &'a str,
    category: ThemeCategory,
    dark_mode: bool,
    frame_tint_hex: Option<&'a str>,
    taskbar_tint_hex: Option<&'a str>,
    text_fg: (u8, u8, u8),
    muted_fg: (u8, u8, u8),
    accent_on_bars: bool,
    rounded_corners: bool,
    preview_swatches: [(u8, u8, u8); 4],
    wp_kind: MiniWpKind,
    is_custom: bool,
    preset_badge: Option<&'static str>,
}

impl<'a> ThemeCardSpec<'a> {
    fn from_preset(p: &'a ThemePreset) -> Self {
        let wp_kind = match p.wallpaper_hint {
            WallpaperPresetHint::StaticAsset(_) => MiniWpKind::Static,
            WallpaperPresetHint::SolidColor(_) => MiniWpKind::Solid,
        };
        Self {
            id: p.id,
            name: p.name,
            tagline: p.tagline,
            category: p.category,
            dark_mode: p.dark_mode,
            frame_tint_hex: p.frame_tint_hex,
            taskbar_tint_hex: p.taskbar_tint_hex,
            text_fg: p.text_fg,
            muted_fg: p.muted_fg,
            accent_on_bars: p.accent_on_bars,
            rounded_corners: p.rounded_corners,
            preview_swatches: p.preview_swatches,
            wp_kind,
            is_custom: false,
            preset_badge: Some(theme_badge_label(p)),
        }
    }

    fn from_custom(c: &'a CustomTheme) -> Self {
        let wp_kind = match c.wallpaper_mode.as_str() {
            "live" => MiniWpKind::Live,
            "color" => MiniWpKind::Solid,
            _ => MiniWpKind::Static,
        };
        Self {
            id: &c.id,
            name: &c.name,
            tagline: &c.tagline,
            category: c.category,
            dark_mode: c.dark_mode,
            frame_tint_hex: c.frame_tint_hex.as_deref(),
            taskbar_tint_hex: c.taskbar_tint_hex.as_deref(),
            text_fg: c.text_fg,
            muted_fg: c.muted_fg,
            accent_on_bars: c.accent_on_bars,
            rounded_corners: c.rounded_corners,
            preview_swatches: c.preview_swatches,
            wp_kind,
            is_custom: true,
            preset_badge: None,
        }
    }
}

/// Render a miniature live-styled desktop preview for any theme spec using
/// `preview_swatches`, frame/taskbar tints, corner style, and the strict 90° 3×3
/// THANKSOS Start mark.
#[allow(clippy::too_many_arguments)]
fn draw_theme_mini_preview_spec(
    surf: &mut ShmSurface,
    spec: &ThemeCardSpec<'_>,
    r: Rect,
    is_active: bool,
    scale: f32,
    tok: &ModernTokens,
) {
    if r.w < 16 || r.h < 12 {
        return;
    }
    let t1 = sp(1, scale).max(1);
    let sw_bg = spec.preview_swatches[0];
    let sw_surface = spec.preview_swatches[1];
    let sw_card = spec.preview_swatches[2];
    let sw_accent = spec.preview_swatches[3];
    let sw_text = spec.text_fg;
    let sw_muted = spec.muted_fg;
    let frame_bg = spec
        .frame_tint_hex
        .and_then(theme::hex_to_rgb)
        .unwrap_or(sw_surface);
    let tb_bg = spec
        .taskbar_tint_hex
        .and_then(theme::hex_to_rgb)
        .unwrap_or_else(|| mix_rgb(sw_surface, (0, 0, 0), if spec.dark_mode { 0.22 } else { 0.05 }));

    let prev_rad = if spec.rounded_corners {
        ModernTokens::radius_px(6, r.w, r.h, scale)
    } else {
        0
    };
    let win_rad = if spec.rounded_corners {
        sp(4, scale).min(r.h / 6).max(2)
    } else {
        0
    };

    // 1. Wallpaper backdrop + scene atmospheric highlight
    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, prev_rad, sw_bg);
    match spec.wp_kind {
        MiniWpKind::Live => {
            let gw = (r.w - sp(8, scale)).max(6);
            let gh = (r.h * 38 / 100).clamp(6, (r.h / 2).max(6));
            let gr = prev_rad.min(gh / 2);
            fill_rounded_rect(
                surf,
                r.x + sp(4, scale),
                r.y + sp(4, scale),
                gw,
                gh,
                gr,
                mix_rgb(sw_bg, sw_accent, 0.34),
            );
            let gw2 = (r.w * 58 / 100).max(4);
            let gh2 = (gh * 55 / 100).max(4);
            fill_rounded_rect(
                surf,
                r.x + sp(6, scale),
                r.y + sp(6, scale),
                gw2,
                gh2,
                prev_rad.min(gh2 / 2),
                mix_rgb(sw_bg, sw_accent, 0.54),
            );
            let dot = sp(2, scale).max(1);
            surf.fill_rect(r.x + sp(9, scale), r.y + sp(8, scale), dot, dot, sw_accent);
            surf.fill_rect(
                r.x + r.w - sp(12, scale),
                r.y + sp(11, scale),
                dot,
                dot,
                mix_rgb(sw_accent, (255, 255, 255), 0.45),
            );
        }
        MiniWpKind::Static => {
            let rw = (r.w * 64 / 100).max(6);
            let rh = (r.h * 44 / 100).max(6);
            fill_rounded_rect(
                surf,
                r.x + sp(4, scale),
                r.y + sp(4, scale),
                rw,
                rh,
                win_rad.min(rh / 2),
                mix_rgb(sw_bg, sw_accent, 0.30),
            );
        }
        MiniWpKind::Solid => {
            let rw = (r.w - sp(8, scale)).max(4);
            let rh = (r.h * 35 / 100).max(4);
            fill_rounded_rect(
                surf,
                r.x + sp(4, scale),
                r.y + sp(4, scale),
                rw,
                rh,
                win_rad.min(rh / 2),
                mix_rgb(sw_bg, sw_text, if spec.dark_mode { 0.05 } else { 0.03 }),
            );
        }
    }

    // 2. Bottom taskbar with strict 90deg sharp 3x3 THANKSOS Start logo + accent pill tile
    let tb_h = (r.h * 23 / 100).clamp(sp(11, scale), sp(15, scale)).min(r.h / 2);
    let work_h = (r.h - tb_h).max(10);
    let tb_y = r.y + r.h - tb_h;
    fill_rounded_rect(surf, r.x, tb_y, r.w, tb_h, prev_rad, tb_bg);
    if prev_rad > 0 {
        surf.fill_rect(r.x, tb_y, r.w, prev_rad.min(tb_h / 2), tb_bg);
    }
    surf.fill_rect(r.x, tb_y, r.w, t1, mix_rgb(tb_bg, sw_text, 0.16));

    let sq = ((tb_h - sp(4, scale)).max(5) / 4).clamp(1, sp(2, scale).max(2));
    let sq_gap = if sq >= 3 { sp(1, scale).max(1) } else { 1 };
    let logo_sz = sq * 3 + sq_gap * 2;
    let tile_sz = (logo_sz + sp(1, scale)).min((tb_h - sp(3, scale)).max(logo_sz));
    let item_gap = sp(4, scale);
    let group_w = logo_sz + item_gap + 2 * tile_sz + item_gap;
    let gx = r.x + ((r.w - group_w) / 2).max(sp(4, scale));
    let ly = tb_y + (tb_h - logo_sz) / 2;

    if theme::contrast_ratio_rgb(THANKSOS_LOGO_BLUE, tb_bg) < 2.2 {
        let pad = sp(1, scale).max(1);
        surf.fill_rect(
            gx - pad,
            ly - pad,
            logo_sz + pad * 2,
            logo_sz + pad * 2,
            (0x0c, 0x10, 0x18),
        );
    }
    // Iron Rule #1: strict 90deg sharp corners (`fill_rect`) for every 3x3 THANKSOS logo.
    for row in 0..3 {
        for col_i in 0..3 {
            let c = if row == 1 && col_i == 1 {
                THANKSOS_LOGO_YELLOW
            } else {
                THANKSOS_LOGO_BLUE
            };
            surf.fill_rect(
                gx + col_i * (sq + sq_gap),
                ly + row * (sq + sq_gap),
                sq,
                sq,
                c,
            );
        }
    }

    let tb_ink = theme::contrast_ink(tb_bg);
    let mut ax = gx + logo_sz + item_gap;
    let ay = tb_y + (tb_h - tile_sz) / 2;
    let tile_r = if spec.rounded_corners { sp(2, scale).max(1) } else { 0 };
    for ai in 0..2 {
        if ax + tile_sz > r.x + r.w - sp(4, scale) {
            break;
        }
        let tile_col = mix_rgb(tb_bg, tb_ink, if ai == 0 { 0.22 } else { 0.11 });
        fill_rounded_rect(surf, ax, ay, tile_sz, tile_sz, tile_r, tile_col);
        if ai == 0 {
            let ind_h = sp(2, scale).max(1);
            let ind_w = (tile_sz - sp(2, scale)).max(3);
            let ind_col = if spec.accent_on_bars { tb_ink } else { sw_accent };
            surf.fill_rect(
                ax + (tile_sz - ind_w) / 2,
                tb_y + tb_h - ind_h - t1,
                ind_w,
                ind_h,
                ind_col,
            );
        }
        ax += tile_sz + item_gap;
    }

    let clk_w = sp(10, scale);
    let clk_h = sp(3, scale).max(2);
    if r.w > group_w + clk_w + sp(14, scale) {
        fill_rounded_rect(
            surf,
            r.x + r.w - sp(5, scale) - clk_w,
            tb_y + (tb_h - clk_h) / 2,
            clk_w,
            clk_h,
            if spec.rounded_corners { clk_h / 2 } else { 0 },
            mix_rgb(tb_bg, tb_ink, 0.48),
        );
    }

    // 3. Background secondary window for depth
    let bw_x = r.x + (r.w * 10 / 100).max(sp(4, scale));
    let bw_y = r.y + sp(4, scale);
    let bw_w = (r.w * 54 / 100).max(18);
    let bw_h = (work_h * 58 / 100).max(12);
    let bw_col = mix_rgb(sw_surface, sw_bg, 0.22);
    fill_rounded_rect(surf, bw_x, bw_y, bw_w, bw_h, win_rad, bw_col);
    stroke_rounded_rect(
        surf,
        bw_x,
        bw_y,
        bw_w,
        bw_h,
        win_rad,
        t1,
        mix_rgb(sw_surface, sw_text, 0.20),
    );

    // 4. Foreground miniature window frame + card + accent CTA pill
    let wx = r.x + (r.w * 20 / 100).max(sp(8, scale));
    let wy = r.y + sp(7, scale);
    let ww = (r.w - (wx - r.x) - sp(6, scale)).max(22);
    let wh = (work_h - sp(10, scale)).max(14);
    fill_rounded_rect(surf, wx, wy, ww, wh, win_rad, sw_surface);

    let title_h = sp(8, scale).min(wh / 2).max(5);
    let title_col = if spec.accent_on_bars { sw_accent } else { frame_bg };
    let title_ink = theme::contrast_ink(title_col);
    if win_rad > 0 {
        fill_rounded_rect(surf, wx, wy, ww, title_h, win_rad, title_col);
        let sq_h = win_rad.min(title_h / 2);
        surf.fill_rect(wx, wy + title_h - sq_h, ww, sq_h, title_col);
    } else {
        surf.fill_rect(wx, wy, ww, title_h, title_col);
    }

    let tbar_line_h = sp(2, scale).max(1);
    let tbar_line_w = (ww * 34 / 100).clamp(6, sp(28, scale));
    fill_rounded_rect(
        surf,
        wx + sp(5, scale),
        wy + (title_h - tbar_line_h) / 2,
        tbar_line_w,
        tbar_line_h,
        if spec.rounded_corners { tbar_line_h / 2 } else { 0 },
        mix_rgb(title_col, title_ink, 0.65),
    );

    let btn_sz = sp(3, scale).max(2);
    let btn_gap = sp(2, scale).max(1);
    let btn_r = if spec.rounded_corners { btn_sz / 2 } else { 0 };
    let bx0 = wx + ww - sp(4, scale) - (btn_sz * 3 + btn_gap * 2);
    let by0 = wy + (title_h - btn_sz) / 2;
    for bi in 0..3 {
        let col = if bi == 2 {
            (0xe8, 0x3b, 0x48)
        } else {
            mix_rgb(title_col, title_ink, 0.55)
        };
        fill_rounded_rect(surf, bx0 + bi * (btn_sz + btn_gap), by0, btn_sz, btn_sz, btn_r, col);
    }

    // Inner card inside foreground window
    let body_y = wy + title_h + sp(3, scale);
    let body_h = (wh - title_h - sp(6, scale)).max(6);
    let cx = wx + sp(4, scale);
    let cw = (ww - sp(8, scale)).max(10);
    let card_r = (win_rad / 2).max(0);
    fill_rounded_rect(surf, cx, body_y, cw, body_h, card_r, sw_card);
    if cw > sp(12, scale) && body_h > sp(10, scale) {
        let sk_x = cx + sp(4, scale);
        let sk_w = (cw - sp(8, scale)).max(6);
        let lh = sp(2, scale).max(1);
        fill_rounded_rect(surf, sk_x, body_y + sp(3, scale), (sk_w * 58 / 100).max(5), lh, 1, sw_text);
        if body_h > sp(15, scale) {
            fill_rounded_rect(surf, sk_x, body_y + sp(7, scale), (sk_w * 84 / 100).max(6), lh, 1, sw_muted);
        }
        let ph = sp(5, scale).max(3);
        let pw = (sk_w * 42 / 100).clamp(sp(10, scale), sp(24, scale));
        let py = body_y + body_h - ph - sp(3, scale);
        if py > body_y + sp(8, scale) {
            fill_rounded_rect(
                surf,
                sk_x,
                py,
                pw,
                ph,
                if spec.rounded_corners { ph / 2 } else { 0 },
                sw_accent,
            );
        }
    }
    let win_bdr = if spec.accent_on_bars {
        sw_accent
    } else {
        mix_rgb(sw_surface, sw_text, 0.28)
    };
    stroke_rounded_rect(surf, wx, wy, ww, wh, win_rad, t1, win_bdr);

    // 5. Outer preview bezel border
    let bezel = if is_active {
        mix_rgb(tok.accent, sw_accent, 0.35)
    } else {
        tok.border_strong
    };
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, prev_rad, t1, bezel);
}

#[allow(clippy::too_many_arguments)]
fn draw_small_badge_pill(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    x: i32,
    y: i32,
    h: i32,
    label: &str,
    bg: (u8, u8, u8),
    bdr: Option<(u8, u8, u8)>,
    fg: (u8, u8, u8),
    role: FontRole,
    r_pill: i32,
    scale: f32,
    view_h: i32,
    dry_run: bool,
) -> i32 {
    let tw = text.measure_width(label, 9.5, scale, role);
    let w = tw + sp(12, scale);
    if !dry_run && y + h > 0 && y < view_h {
        let rad = ModernTokens::radius_px(r_pill, w, h, scale);
        fill_rounded_rect(surf, x, y, w, h, rad, bg);
        if let Some(bc) = bdr {
            stroke_rounded_rect(surf, x, y, w, h, rad, sp(1, scale).max(1), bc);
        }
        let (asc, desc, _) = text.line_metrics(9.5, scale, role);
        surf.draw_text(
            text,
            x + sp(6, scale),
            y + (h + asc - desc) / 2,
            x + w - sp(4, scale),
            label,
            9.5,
            scale,
            role,
            fg,
        );
    }
    w
}

/// Draw a built-in or user custom theme card and register its non-overlapping hit rects
/// (custom cards expose compact `Edit`, `Export`, and 2-click `×` / `Delete?` buttons; built-in 10 never do).
#[allow(clippy::too_many_arguments)]
fn draw_theme_card_spec(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    spec: &ThemeCardSpec<'_>,
    card_hit: HitId,
    custom_hits: Option<(HitId, HitId, HitId)>,
    r: Rect,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    dry_run: bool,
) {
    let scale = fs.scale;
    let tok = fs.tok;
    let pad = sp(8, scale);
    let act_h = sp(19, scale);
    let act_gap = sp(4, scale);
    let right_edge = r.x + r.w - pad;

    let del_armed = custom_hits.is_some() && st.is_delete_armed(spec.id);
    let del_lbl = if del_armed { i18n::tr("Delete?") } else { "\u{d7}" };
    let edit_lbl = i18n::tr("Edit");
    let export_lbl = i18n::tr("Export");

    let (edit_rect, export_rect, del_rect, actions_on_bottom) = if custom_hits.is_some() {
        let del_w = if del_armed {
            (text.measure_width(del_lbl, 9.5, scale, FontRole::UiBold) + sp(12, scale))
                .max(sp(46, scale))
        } else {
            act_h
        };
        let del_r = Rect::new((right_edge - del_w).max(r.x + pad), r.y + pad, del_w, act_h);

        let exp_w = text.measure_width(export_lbl, 9.5, scale, FontRole::UiRegular) + sp(12, scale);
        let edit_w = text.measure_width(edit_lbl, 9.5, scale, FontRole::UiRegular) + sp(12, scale);
        let bot_y = r.y + r.h - pad - act_h;
        if bot_y >= del_r.y + del_r.h + sp(2, scale) {
            let exp_r = Rect::new((right_edge - exp_w).max(r.x + pad), bot_y, exp_w, act_h);
            let ed_r = Rect::new((exp_r.x - act_gap - edit_w).max(r.x + pad), bot_y, edit_w, act_h);
            (Some(ed_r), Some(exp_r), Some(del_r), true)
        } else {
            let exp_r = Rect::new((del_r.x - act_gap - exp_w).max(r.x + pad), r.y + pad, exp_w, act_h);
            let ed_r = Rect::new((exp_r.x - act_gap - edit_w).max(r.x + pad), r.y + pad, edit_w, act_h);
            (Some(ed_r), Some(exp_r), Some(del_r), false)
        }
    } else {
        (None, None, None, false)
    };

    // Keep card hit rect strictly disjoint from every custom-card action button (`Edit`, `Export`, `×`/`Delete?`).
    let card_hit_r = if let (Some(ed_r), Some(exp_r), Some(dr)) = (edit_rect, export_rect, del_rect) {
        let left_bound = ed_r.x.min(exp_r.x).min(dr.x);
        Rect::new(r.x, r.y, (left_bound - r.x - act_gap).max(1), r.h)
    } else {
        r
    };
    push_hit(hits, card_hit, card_hit_r, fs.view_h, dry_run);
    if let (Some((eh, xh, dh)), Some(er), Some(xr), Some(dr)) = (custom_hits, edit_rect, export_rect, del_rect) {
        push_hit(hits, eh, er, fs.view_h, dry_run);
        push_hit(hits, xh, xr, fs.view_h, dry_run);
        push_hit(hits, dh, dr, fs.view_h, dry_run);
    }

    if dry_run || r.y + r.h <= 0 || r.y >= fs.view_h || r.w <= 8 || r.h <= 8 {
        return;
    }

    let t1 = sp(1, scale).max(1);
    let t2 = sp(2, scale).max(2);
    let is_active = st
        .active_theme_id
        .as_deref()
        .is_some_and(|id| id.eq_ignore_ascii_case(spec.id));
    let is_hov = fs.hover == Some(card_hit);
    let is_prs = fs.is_pressed(card_hit);
    let edit_hov = custom_hits.is_some_and(|(eh, _, _)| fs.hover == Some(eh));
    let edit_prs = custom_hits.is_some_and(|(eh, _, _)| fs.is_pressed(eh));
    let exp_hov = custom_hits.is_some_and(|(_, xh, _)| fs.hover == Some(xh));
    let exp_prs = custom_hits.is_some_and(|(_, xh, _)| fs.is_pressed(xh));
    let del_hov = custom_hits.is_some_and(|(_, _, dh)| fs.hover == Some(dh));
    let del_prs = custom_hits.is_some_and(|(_, _, dh)| fs.is_pressed(dh));
    let any_btn_hov = edit_hov || exp_hov || del_hov;

    let rad = ModernTokens::radius_px(tok.r_tile, r.w, r.h, scale);
    let bg = if is_active {
        mix_rgb(tok.card2, tok.accent, if tok.is_light { 0.11 } else { 0.17 })
    } else if is_prs {
        mix_rgb(tok.hover, tok.border_strong, 0.30)
    } else if is_hov || any_btn_hov {
        tok.hover
    } else {
        tok.card2
    };
    let bdr = if is_active {
        tok.accent
    } else if is_hov || any_btn_hov {
        tok.border_strong
    } else {
        tok.border
    };
    let bw = if is_active { t2 } else { t1 };
    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg);
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bw, bdr);

    let prev_h = (r.h - pad * 2).max(sp(24, scale));
    let prev_w = (prev_h * 16 / 9)
        .clamp(sp(68, scale), sp(114, scale))
        .min((r.w * 36 / 100).max(sp(32, scale)));
    let prev_r = Rect::new(r.x + pad, r.y + (r.h - prev_h) / 2, prev_w, prev_h);
    draw_theme_mini_preview_spec(surf, spec, prev_r, is_active, scale, tok);

    let tx = prev_r.x + prev_r.w + sp(10, scale);
    let tw = right_edge - tx;
    if tw < sp(36, scale) {
        return;
    }

    let badge_h = sp(17, scale);
    let row_y = r.y + pad;
    let (_, _, name_lh) = text.line_metrics(12.5, scale, FontRole::UiBold);
    let row_h = name_lh.max(badge_h);
    let badge_y = row_y + (row_h - badge_h) / 2;

    let mut badges_left = if let Some(dr) = del_rect {
        let dr_rad = ModernTokens::radius_px(tok.r_pill, dr.w, dr.h, scale);
        let (dbg, dbdr, dfg) = if del_armed {
            let fill = if del_prs {
                mix_rgb(tok.danger, (0, 0, 0), 0.22)
            } else if del_hov {
                mix_rgb(tok.danger, (0, 0, 0), 0.12)
            } else {
                tok.danger
            };
            (fill, fill, theme::contrast_ink(fill))
        } else if del_hov {
            let fill = if del_prs {
                mix_rgb(tok.danger, (0, 0, 0), 0.16)
            } else {
                tok.danger
            };
            (fill, fill, theme::contrast_ink(fill))
        } else {
            (mix_rgb(bg, tok.card, 0.55), tok.border, tok.muted)
        };
        fill_rounded_rect(surf, dr.x, dr.y, dr.w, dr.h, dr_rad, dbg);
        stroke_rounded_rect(surf, dr.x, dr.y, dr.w, dr.h, dr_rad, t1, dbdr);
        let del_pt = if del_armed { 9.5 } else { 11.5 };
        let (da, dd, _) = text.line_metrics(del_pt, scale, FontRole::UiBold);
        let xw = text.measure_width(del_lbl, del_pt, scale, FontRole::UiBold);
        surf.draw_text(
            text,
            dr.x + (dr.w - xw) / 2,
            dr.y + (dr.h + da - dd) / 2,
            dr.x + dr.w,
            del_lbl,
            del_pt,
            scale,
            FontRole::UiBold,
            dfg,
        );
        if !actions_on_bottom {
            edit_rect.map(|er| er.x - sp(5, scale)).unwrap_or(dr.x - sp(5, scale))
        } else {
            dr.x - sp(5, scale)
        }
    } else {
        right_edge
    };

    // Compact `Edit` & `Export` buttons on custom theme cards
    for (opt_r, lbl, hov, prs) in [
        (edit_rect, edit_lbl, edit_hov, edit_prs),
        (export_rect, export_lbl, exp_hov, exp_prs),
    ] {
        if let Some(br) = opt_r {
            let br_rad = ModernTokens::radius_px(tok.r_pill, br.w, br.h, scale);
            let (bbg, bbdr, bfg) = if prs {
                (mix_rgb(tok.hover, tok.border_strong, 0.35), tok.border_strong, tok.text)
            } else if hov {
                (tok.hover, tok.accent, tok.text)
            } else {
                (mix_rgb(bg, tok.card, 0.55), tok.border, tok.text)
            };
            fill_rounded_rect(surf, br.x, br.y, br.w, br.h, br_rad, bbg);
            stroke_rounded_rect(surf, br.x, br.y, br.w, br.h, br_rad, t1, bbdr);
            let (ba, bd, _) = text.line_metrics(9.5, scale, FontRole::UiRegular);
            let lw = text.measure_width(lbl, 9.5, scale, FontRole::UiRegular);
            surf.draw_text(
                text,
                br.x + (br.w - lw) / 2,
                br.y + (br.h + ba - bd) / 2,
                br.x + br.w - sp(2, scale),
                lbl,
                9.5,
                scale,
                FontRole::UiRegular,
                bfg,
            );
        }
    }

    let name_shown: Cow<'_, str> = if spec.is_custom {
        Cow::Borrowed(spec.name)
    } else {
        i18n::tr_dyn(spec.name)
    };
    let tagline_shown: Cow<'_, str> = if spec.is_custom {
        Cow::Borrowed(spec.tagline)
    } else {
        i18n::tr_dyn(spec.tagline)
    };
    if is_active {
        let active_lbl = i18n::tr("Active");
        let active_w = text.measure_width(active_lbl, 9.5, scale, FontRole::UiBold) + sp(12, scale);
        let ax = badges_left - active_w;
        if ax > tx + sp(40, scale) {
            draw_small_badge_pill(
                surf,
                text,
                ax,
                badge_y,
                badge_h,
                active_lbl,
                tok.accent,
                None,
                tok.accent_ink,
                FontRole::UiBold,
                tok.r_pill,
                scale,
                fs.view_h,
                false,
            );
            badges_left = ax - sp(5, scale);
        }
    }

    let mood_lbl = if spec.is_custom {
        i18n::t(MsgKey::Custom)
    } else if spec.dark_mode && spec.rounded_corners && !matches!(spec.category, ThemeCategory::PastelSoft) {
        i18n::t(MsgKey::Dark)
    } else {
        spec.preset_badge.unwrap_or_else(|| i18n::t(MsgKey::Custom))
    };
    let mood_w = text.measure_width(mood_lbl, 9.5, scale, FontRole::UiRegular) + sp(12, scale);
    let mx = badges_left - mood_w;
    if mx > tx + sp(46, scale) {
        let mood_bg = mix_rgb(bg, tok.card, 0.50);
        let mood_bdr = if is_active {
            mix_rgb(tok.border, tok.accent, 0.35)
        } else {
            tok.border
        };
        draw_small_badge_pill(
            surf,
            text,
            mx,
            badge_y,
            badge_h,
            mood_lbl,
            mood_bg,
            Some(mood_bdr),
            tok.muted,
            FontRole::UiRegular,
            tok.r_pill,
            scale,
            fs.view_h,
            false,
        );
        badges_left = mx - sp(6, scale);
    }

    let name_max_w = (badges_left - tx).max(sp(24, scale));
    let (name_asc, name_desc, _) = text.line_metrics(12.5, scale, FontRole::UiBold);
    let el_name = text.elide_right(&name_shown, name_max_w, 12.5, scale, FontRole::UiBold);
    surf.draw_text(
        text,
        tx,
        row_y + (row_h + name_asc - name_desc) / 2,
        tx + name_max_w,
        &el_name,
        12.5,
        scale,
        FontRole::UiBold,
        tok.text,
    );

    // Wrapped tagline strictly budgeted so text never touches the card's bottom border or custom buttons.
    let tag_y = row_y + row_h + sp(3, scale);
    let max_tag_bot = r.y + r.h - pad + sp(1, scale);
    let (tag_asc, _, tag_lh) = text.line_metrics(10.5, scale, FontRole::UiRegular);
    let max_lines = ((max_tag_bot - tag_y) / tag_lh.max(1)).clamp(0, 2) as usize;
    let tag_max_w = if actions_on_bottom {
        edit_rect
            .map(|er| (er.x - tx - sp(6, scale)).max(0))
            .unwrap_or(tw)
    } else {
        tw
    };
    if max_lines > 0 && tag_max_w >= sp(28, scale) {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in tagline_shown.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if cur.is_empty() || text.measure_width(&cand, 10.5, scale, FontRole::UiRegular) <= tag_max_w {
                cur = cand;
            } else {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        if lines.len() > max_lines {
            let keep_head = max_lines - 1;
            let rest = lines.split_off(keep_head).join(" ");
            lines.push(text.elide_right(&rest, tag_max_w, 10.5, scale, FontRole::UiRegular));
        }
        for (li, line) in lines.iter().enumerate() {
            let ly = tag_y + (li as i32) * tag_lh;
            if ly + tag_lh > 0 && ly < fs.view_h {
                let el = text.elide_right(line, tag_max_w, 10.5, scale, FontRole::UiRegular);
                surf.draw_text(
                    text,
                    tx,
                    ly + tag_asc,
                    tx + tag_max_w,
                    &el,
                    10.5,
                    scale,
                    FontRole::UiRegular,
                    tok.muted,
                );
            }
        }
    }
}

/// Draw the compact Themes action bar (`Save Current`, `+ Create Theme`, `Import .thanksos-theme.json`,
/// and right-aligned `Community Themes ↗`) and return the total height consumed.
#[allow(clippy::too_many_arguments)]
fn draw_themes_action_bar(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y: i32,
    inner_w: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let tok = fs.tok;
    let btn_h = sp(26, scale);
    let gap = sp(6, scale);

    let save_cur_lbl = i18n::tr("Save Current");
    let create_lbl = i18n::tr("+ Create Theme");
    let import_lbl = i18n::tr("Import Theme");
    let left_actions = [
        (save_cur_lbl, HitId::ThemesSaveCurrent, false),
        (create_lbl, HitId::ThemesCreateOpen, true),
        (import_lbl, HitId::ThemesImport, false),
    ];

    let left_widths: [i32; 3] = [
        (text.measure_width(left_actions[0].0, 11.5, scale, FontRole::UiRegular) + sp(22, scale)).min(inner_w),
        (text.measure_width(left_actions[1].0, 11.5, scale, FontRole::UiBold) + sp(22, scale)).min(inner_w),
        (text.measure_width(left_actions[2].0, 11.5, scale, FontRole::UiRegular) + sp(22, scale)).min(inner_w),
    ];
    let left_total: i32 = left_widths.iter().sum::<i32>() + gap * (left_actions.len() as i32 - 1);

    if left_total <= inner_w {
        let mut bx = x;
        for ((lbl, hid, accent), bw) in left_actions.iter().zip(left_widths.iter()) {
            let r = Rect::new(bx, y, *bw, btn_h);
            draw_pill_button_ex(
                surf,
                text,
                r,
                lbl,
                tok,
                scale,
                fs.hover == Some(*hid),
                fs.is_pressed(*hid),
                *accent,
                true,
                None,
                0,
                fs.view_h,
                dry_run,
            );
            push_hit(hits, *hid, r, fs.view_h, dry_run);
            bx += *bw + gap;
        }
        btn_h
    } else {
        let mut bx = x;
        let mut by = y;
        let all = [
            (save_cur_lbl, HitId::ThemesSaveCurrent, false, false, left_widths[0]),
            (create_lbl, HitId::ThemesCreateOpen, true, false, left_widths[1]),
            (import_lbl, HitId::ThemesImport, false, false, left_widths[2]),
        ];
        for (lbl, hid, accent, subtle, bw) in all {
            if bx > x && bx + bw > x + inner_w {
                bx = x;
                by += btn_h + gap;
            }
            let r = Rect::new(bx, by, bw, btn_h);
            if subtle {
                draw_subtle_link_pill(
                    surf,
                    text,
                    r,
                    lbl,
                    tok,
                    scale,
                    fs.hover == Some(hid),
                    fs.is_pressed(hid),
                    fs.view_h,
                    dry_run,
                );
            } else {
                draw_pill_button_ex(
                    surf,
                    text,
                    r,
                    lbl,
                    tok,
                    scale,
                    fs.hover == Some(hid),
                    fs.is_pressed(hid),
                    accent,
                    true,
                    None,
                    0,
                    fs.view_h,
                    dry_run,
                );
            }
            push_hit(hits, hid, r, fs.view_h, dry_run);
            bx += bw + gap;
        }
        by + btn_h - y
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_subtle_link_pill(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    r: Rect,
    label: &str,
    tok: &ModernTokens,
    scale: f32,
    hovered: bool,
    pressed: bool,
    view_h: i32,
    dry_run: bool,
) {
    if dry_run || r.y + r.h <= 0 || r.y >= view_h {
        return;
    }
    let rad = ModernTokens::radius_px(tok.r_pill, r.w, r.h, scale);
    let t1 = sp(1, scale).max(1);
    let bg = if pressed {
        mix_rgb(tok.hover, tok.border_strong, 0.35)
    } else if hovered {
        tok.hover
    } else {
        tok.card
    };
    let bdr = if hovered { tok.accent } else { tok.border };
    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg);
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, t1, bdr);
    let (asc, desc, _) = text.line_metrics(11.5, scale, FontRole::UiRegular);
    let tw = text.measure_width(label, 11.5, scale, FontRole::UiRegular);
    let tx = r.x + ((r.w - tw) / 2).max(sp(8, scale));
    let el = text.elide_right(label, (r.x + r.w - sp(6, scale) - tx).max(12), 11.5, scale, FontRole::UiRegular);
    let link_fg = theme::ensure_visible_on_bg(tok.accent, bg, 4.5);
    surf.draw_text(
        text,
        tx,
        r.y + (r.h + asc - desc) / 2,
        r.x + r.w - sp(6, scale),
        &el,
        11.5,
        scale,
        FontRole::UiRegular,
        link_fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_card_themes(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y_start: i32,
    inner_w: i32,
    two_col: bool,
    avail_inner_h: i32,
    dry_run: bool,
) -> i32 {
    let scale = fs.scale;
    let mut y = y_start;

    let all_ten_lbl = i18n::tr("All (10)");
    let all_label = if st.user_themes.is_empty() {
        all_ten_lbl.to_string()
    } else {
        let all_word = all_ten_lbl.split(" (").next().unwrap_or("All");
        format!("{all_word} ({})", all_themes().len() + st.user_themes.len())
    };
    let custom_label = if st.user_themes.is_empty() {
        i18n::t(MsgKey::Custom).to_string()
    } else {
        format!("{} ({})", i18n::t(MsgKey::Custom), st.user_themes.len())
    };
    let filter_label_strings: Vec<String> = ThemeFilter::ALL
        .iter()
        .map(|&f| match f {
            ThemeFilter::All => all_label.clone(),
            ThemeFilter::Dark => i18n::t(MsgKey::Dark).to_string(),
            ThemeFilter::Custom => custom_label.clone(),
            _ => f.label().to_string(),
        })
        .collect();
    let filter_items: Vec<SegItem<'_>> = ThemeFilter::ALL
        .iter()
        .zip(filter_label_strings.iter())
        .map(|(&f, lbl)| SegItem {
            label: lbl.as_str(),
            hit: HitId::ThemeFilter(f),
            active: st.theme_filter == f,
            dot: None,
        })
        .collect();

    let mut scratch = Vec::new();
    let (fw, fh) = draw_segmented_pills(
        surf,
        text,
        &mut scratch,
        0,
        0,
        i32::MAX / 4,
        &filter_items,
        fs,
        true,
    );
    let title_str = i18n::tr("Themes Gallery");
    let sub_str = i18n::tr("1-click complete desktop themes");
    let bar_w = sp(3, scale).max(2) + sp(9, scale);
    let title_block_w = bar_w
        + text
            .measure_width(title_str, 14.5, scale, FontRole::UiBold)
            .max(text.measure_width(sub_str, 11.0, scale, FontRole::UiRegular));

    if title_block_w + sp(14, scale) + fw <= inner_w {
        let hdr_w = (inner_w - fw - sp(14, scale)).max(sp(100, scale));
        let hdr_full = draw_card_header(surf, text, x, y, hdr_w, title_str, sub_str, fs, dry_run);
        let hdr_text_h = (hdr_full - sp(10, scale)).max(fh);
        let fy = y + ((hdr_text_h - fh) / 2).max(0);
        let _ = draw_segmented_pills(
            surf,
            text,
            hits,
            x + inner_w - fw,
            fy,
            fw,
            &filter_items,
            fs,
            dry_run,
        );
        y += hdr_text_h.max(fh) + sp(8, scale);
    } else {
        y += draw_card_header(surf, text, x, y, inner_w, title_str, sub_str, fs, dry_run);
        let (_, f_h) = draw_segmented_pills(surf, text, hits, x, y, inner_w, &filter_items, fs, dry_run);
        y += f_h + sp(8, scale);
    }

    let action_h = draw_themes_action_bar(surf, text, hits, fs, x, y, inner_w, dry_run);
    y += action_h + sp(10, scale);

    enum GalleryEntry<'a> {
        Custom(usize, &'a CustomTheme),
        Builtin(usize, &'a ThemePreset),
    }

    let mut entries: Vec<GalleryEntry<'_>> = Vec::new();
    for (ci, ct) in st.user_themes.iter().enumerate() {
        if st.theme_filter.matches_custom(ct) {
            entries.push(GalleryEntry::Custom(ci, ct));
        }
    }
    for (bi, preset) in filtered_themes(st.theme_filter) {
        entries.push(GalleryEntry::Builtin(bi, preset));
    }

    if entries.is_empty() {
        let empty_msg = format!(
            "{}  \"{}\"  \u{b7}  \"{}\"  \u{b7}  \"{}\"",
            i18n::tr("None"),
            i18n::tr("Save Current"),
            i18n::tr("+ Create Theme"),
            i18n::tr("Import Theme"),
        );
        y += draw_wrapped_lines(
            surf,
            text,
            x,
            y + sp(8, scale),
            inner_w,
            11.5,
            &empty_msg,
            fs.tok.muted,
            fs,
            dry_run,
        ) + sp(16, scale);
        return y - y_start;
    }

    let cols = if two_col { 2 } else { 1 };
    let col_gap = sp(10, scale);
    let row_gap = sp(8, scale);
    let lw = if cols == 2 {
        ((inner_w - col_gap) / 2).max(sp(120, scale))
    } else {
        inner_w
    };
    let rw = if cols == 2 {
        (inner_w - col_gap - lw).max(sp(120, scale))
    } else {
        inner_w
    };
    let rows = entries.len().div_ceil(cols).max(1) as i32;
    let card_h = if two_col {
        let rem_h = (avail_inner_h - (y - y_start)).max(sp(60, scale));
        let fit = (rem_h - (rows - 1) * row_gap) / rows;
        fit.clamp(sp(62, scale), sp(82, scale))
    } else {
        sp(78, scale)
    };

    for (vis_i, entry) in entries.iter().enumerate() {
        let c = (vis_i % cols) as i32;
        let row_i = (vis_i / cols) as i32;
        let cx = if cols == 2 && c == 1 {
            x + lw + col_gap
        } else {
            x
        };
        let cw = if cols == 2 && c == 1 { rw } else { lw };
        let cy = y + row_i * (card_h + row_gap);
        let cr = Rect::new(cx, cy, cw, card_h);
        match entry {
            GalleryEntry::Custom(ci, ct) => {
                let spec = ThemeCardSpec::from_custom(ct);
                draw_theme_card_spec(
                    surf,
                    text,
                    st,
                    &spec,
                    HitId::CustomThemeCard(*ci),
                    Some((
                        HitId::CustomThemeEdit(*ci),
                        HitId::CustomThemeExport(*ci),
                        HitId::CustomThemeDelete(*ci),
                    )),
                    cr,
                    hits,
                    fs,
                    dry_run,
                );
            }
            GalleryEntry::Builtin(bi, preset) => {
                let spec = ThemeCardSpec::from_preset(preset);
                draw_theme_card_spec(
                    surf,
                    text,
                    st,
                    &spec,
                    HitId::ThemeCard(*bi),
                    None,
                    cr,
                    hits,
                    fs,
                    dry_run,
                );
            }
        }
    }

    y += rows * card_h + (rows - 1).max(0) * row_gap;

    y - y_start
}

// ---------------------------------------------------------------------------
// Core Layout + Renderer (used by both live dialog and deterministic PNG tests)
// ---------------------------------------------------------------------------

struct RenderOut {
    hits: Vec<(HitId, Rect)>,
    content_h: i32,
    scroll_view_h: i32,
    sb_track: Option<Rect>,
    sb_thumb: Option<Rect>,
}

const FOOTER_LPX: i32 = 48;

/// Default and minimum logical window size of the Fitts's-law landscape studio.
const STUDIO_W_LPX: i32 = 840;
const STUDIO_H_LPX: i32 = 620;
const STUDIO_MIN_W_LPX: i32 = 560;
const STUDIO_MIN_H_LPX: i32 = 460;
/// At or above this logical width each tab shows its two cards side by side.
const TWO_COLUMN_MIN_LPX: i32 = 700;

/// The six category tabs in the header.
pub const PERSONALIZE_TABS: [&str; 6] = [
    "Themes",
    "Background",
    "Live Wallpapers",
    "Colors",
    "Layout & Style",
    "Desktop & Icons",
];

/// Message keys for the six category tabs in the header.
pub const PERSONALIZE_TAB_KEYS: [MsgKey; 6] = [
    MsgKey::Themes,
    MsgKey::Background,
    MsgKey::LiveWallpaper,
    MsgKey::Colors,
    MsgKey::LayoutAndStyle,
    MsgKey::DesktopAndIcons,
];

fn personalize_tab_label(idx: usize) -> &'static str {
    match idx {
        2 => i18n::tr("Live Wallpapers"),
        i => PERSONALIZE_TAB_KEYS
            .get(i)
            .map(|&k| i18n::t(k))
            .unwrap_or(""),
    }
}

/// Next tab for `Ctrl+Tab` / `Right` (`dir > 0`) or `Ctrl+Shift+Tab` / `Left` (`dir < 0`), wrapping.
pub fn step_tab(cur: usize, dir: i32) -> usize {
    let n = PERSONALIZE_TABS.len() as i32;
    ((cur.min(PERSONALIZE_TABS.len() - 1) as i32 + dir).rem_euclid(n)) as usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKind {
    ThemesGallery,
    BgSource,
    BgFit,
    LiveGallery,
    Screensaver,
    ColorsTheme,
    ColorsSwatches,
    LayoutStyle,
    ShellStyle,
    DesktopIcons,
    DesktopLinks,
}

/// The (left, right) cards of a tab (`1..=5`) and the left card's share of the row width in percent.
fn tab_cards(tab: usize) -> (CardKind, CardKind, i32) {
    match tab {
        2 => (CardKind::LiveGallery, CardKind::Screensaver, 100),
        3 => (CardKind::ColorsTheme, CardKind::ColorsSwatches, 40),
        4 => (CardKind::LayoutStyle, CardKind::ShellStyle, 50),
        5 => (CardKind::DesktopIcons, CardKind::DesktopLinks, 50),
        _ => (CardKind::BgSource, CardKind::BgFit, 55),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_card_body(
    kind: CardKind,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    hits: &mut Vec<(HitId, Rect)>,
    fs: &FrameStyle<'_>,
    x: i32,
    y: i32,
    inner_w: i32,
    two_col: bool,
    avail_inner_h: i32,
    dry_run: bool,
) -> i32 {
    match kind {
        CardKind::ThemesGallery => {
            draw_card_themes(surf, text, st, hits, fs, x, y, inner_w, two_col, avail_inner_h, dry_run)
        }
        CardKind::BgSource => draw_card_background(surf, text, st, thumbs, hits, fs, x, y, inner_w, dry_run),
        CardKind::BgFit => draw_card_bg_fit(surf, text, st, thumbs, hits, fs, x, y, inner_w, dry_run),
        CardKind::LiveGallery => draw_card_live_gallery(surf, text, st, hits, fs, x, y, inner_w, two_col, dry_run),
        CardKind::Screensaver => draw_card_screensaver(surf, text, st, hits, fs, x, y, inner_w, dry_run),
        CardKind::ColorsTheme => draw_card_colors(surf, text, st, thumbs, hits, fs, x, y, inner_w, dry_run),
        CardKind::ColorsSwatches => draw_card_color_swatches(surf, text, st, hits, fs, x, y, inner_w, dry_run),
        CardKind::LayoutStyle => draw_card_layout_style(surf, text, st, hits, fs, x, y, inner_w, dry_run),
        CardKind::ShellStyle => draw_card_shell_style(surf, text, st, hits, fs, x, y, inner_w, dry_run),
        CardKind::DesktopIcons => draw_card_desktop_icons(surf, text, st, hits, fs, x, y, inner_w, dry_run),
        CardKind::DesktopLinks => draw_card_desktop_links(surf, text, st, hits, fs, x, y, inner_w, dry_run),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_input_box_ex(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    r: Rect,
    val: &str,
    placeholder: &str,
    focused: bool,
    hovered: bool,
    dot: Option<(u8, u8, u8)>,
    sel: Option<&TextFieldCursor>,
    font_lpx: f32,
    tok: &ModernTokens,
    scale: f32,
) {
    if r.w <= 8 || r.h <= 8 {
        return;
    }
    let rad = ModernTokens::radius_px(tok.r_input, r.w, r.h, scale);
    let t1 = sp(1, scale).max(1);
    let t2 = sp(2, scale).max(2);
    let bg = if focused {
        tok.card
    } else if hovered {
        tok.hover
    } else {
        tok.card2
    };
    let bdr = if focused {
        tok.accent
    } else if hovered {
        tok.border_strong
    } else {
        tok.border
    };
    fill_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, bg);
    stroke_rounded_rect(surf, r.x, r.y, r.w, r.h, rad, if focused { t2 } else { t1 }, bdr);

    let mut tx = r.x + sp(10, scale);
    if let Some(dc) = dot {
        let diam = sp(12, scale);
        draw_swatch_dot(surf, tx + diam / 2, r.y + r.h / 2, diam, dc, false, tok, scale);
        tx += diam + sp(7, scale);
    }
    let clip_r = r.x + r.w - sp(8, scale);
    let max_w = (clip_r - tx).max(12);
    let (asc, desc, _) = text.line_metrics(font_lpx, scale, FontRole::UiRegular);
    let ty = r.y + (r.h + asc - desc) / 2;

    if !focused {
        let shown = if val.is_empty() { placeholder } else { val };
        let fg = if val.is_empty() { tok.muted } else { tok.text };
        let el = text.elide_right(shown, max_w, font_lpx, scale, FontRole::UiRegular);
        surf.draw_text(text, tx, ty, clip_r, &el, font_lpx, scale, FontRole::UiRegular, fg);
        return;
    }

    let fallback = TextFieldCursor::at_end(val);
    let cur = sel.unwrap_or(&fallback);
    let scroll_x = text_input_scroll_x(text, val, cur.cursor, font_lpx, FontRole::UiRegular, max_w, scale);
    let (sa, sb) = cur.sel_range(val);
    let ba = tf_char_to_byte(val, sa);
    let bb = tf_char_to_byte(val, sb);

    if sa < sb {
        let x0 = (tx + text.measure_width(&val[..ba], font_lpx, scale, FontRole::UiRegular) - scroll_x)
            .clamp(tx, clip_r);
        let x1 = (tx + text.measure_width(&val[..bb], font_lpx, scale, FontRole::UiRegular) - scroll_x)
            .clamp(tx, clip_r);
        if x1 > x0 {
            surf.fill_rect(x0, ty - asc, x1 - x0, (asc + desc).max(1), tok.accent);
        }
    }

    let mut pen_x = tx - scroll_x;
    for (ci, ch) in val.chars().enumerate() {
        let mut ch_buf = [0u8; 4];
        let s = ch.encode_utf8(&mut ch_buf);
        let cw = text.measure_width(s, font_lpx, scale, FontRole::UiRegular);
        if pen_x + cw > tx && pen_x < clip_r {
            let is_sel = ci >= sa && ci < sb;
            let fg = if is_sel { tok.accent_ink } else { tok.text };
            surf.draw_text(text, pen_x.max(tx), ty, clip_r, s, font_lpx, scale, FontRole::UiRegular, fg);
        }
        pen_x += cw;
    }

    let cb = tf_char_to_byte(val, cur.cursor.min(val.chars().count()));
    let caret_x = (tx + text.measure_width(&val[..cb], font_lpx, scale, FontRole::UiRegular) - scroll_x)
        .clamp(tx, clip_r - t1);
    let caret_col = if sa < sb && cur.cursor > sa && cur.cursor <= sb {
        tok.accent_ink
    } else {
        tok.accent
    };
    surf.fill_rect(caret_x, ty - asc, t1, (asc + desc).max(1), caret_col);
}

/// Render the inline/modal Custom Theme Creator overlay centered over the Personalization window.
/// Supports vertical scrolling + scrollbar at narrow/short widths so Live Preview, WCAG AA, and
/// Auto-Fix Ink are never clipped off, and returns `(content_h, view_h, sb_track, sb_thumb)`.
#[allow(clippy::too_many_arguments)]
fn draw_theme_creator_overlay(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    cr: &ThemeCreatorState,
    hits: &mut Vec<(HitId, Rect)>,
    scale: f32,
    tok: &ModernTokens,
    hover: Option<HitId>,
    pressed: Option<HitId>,
) -> (i32, i32, Option<Rect>, Option<Rect>) {
    let w = surf.width() as i32;
    let h = surf.height() as i32;
    if w < 32 || h < 32 {
        return (0, 1, None, None);
    }
    hits.clear();

    // Scrim backdrop
    fill_rounded_rect_alpha(
        surf,
        0,
        0,
        w,
        h,
        0,
        (0, 0, 0),
        if tok.is_light { 0.36 } else { 0.56 },
    );

    let t1 = sp(1, scale).max(1);
    let mw = (w - sp(40, scale)).min(sp(784, scale)).max(sp(240, scale));
    let mh = (h - sp(28, scale)).min(sp(584, scale)).max(sp(220, scale));
    let mx = (w - mw) / 2;
    let my = (h - mh) / 2;
    let mrad = ModernTokens::radius_px(tok.r_card, mw, mh, scale);
    draw_card(surf, mx, my, mw, mh, scale, tok);
    stroke_rounded_rect(surf, mx, my, mw, mh, mrad, t1, tok.border_strong);

    let pad = sp(16, scale);
    let ix = mx + pad;
    let inner_w = (mw - pad * 2).max(sp(160, scale));
    let mfooter_h = sp(46, scale).min((mh / 4).max(sp(30, scale)));
    let mfooter_y = my + mh - mfooter_h;

    // Measure header height first (painted after scrolling body so it pins cleanly over scrolled content).
    let hdr_y0 = my + sp(12, scale);
    let close_sz = sp(26, scale);
    let close_x_r = Rect::new((mx + mw - pad - close_sz).max(ix), hdr_y0, close_sz, close_sz);
    let hdr_fs = FrameStyle {
        tok,
        scale,
        view_h: h,
        hover,
        pressed,
        open_dd: None,
    };
    let hdr_w = (close_x_r.x - ix - sp(10, scale)).max(sp(80, scale));
    let hdr_h = draw_card_header(
        surf,
        text,
        ix,
        hdr_y0,
        hdr_w,
        i18n::tr("Custom Theme Creator"),
        i18n::tr("Design your palette, check WCAG AA contrast, save & apply, or export"),
        &hdr_fs,
        true,
    );
    let div_h = draw_divider(surf, ix, hdr_y0 + hdr_h - sp(4, scale), inner_w, &hdr_fs, true);
    let body_top = hdr_y0 + hdr_h - sp(4, scale) + div_h;
    let body_bot = (mfooter_y - sp(6, scale)).max(body_top + 16);
    let body_view_h = (body_bot - body_top).max(16);

    let two_col = mw >= sp(620, scale);
    let col_gap = sp(16, scale);
    let sb_w = sp(10, scale);
    let (_, _, lbl_lh) = text.line_metrics(11.0, scale, FontRole::UiRegular);
    let is_prs = |id: HitId| pressed == Some(id) && hover == Some(id);

    // Unified body layout + renderer: pass 1 dry-runs to compute `body_content_h` and decide
    // whether to reserve a right scrollbar; pass 2 paints scrolled by `eff_scroll` and emits hits
    // clamped strictly inside `[body_top, body_bot]`.
    let layout_creator_body = |surf: &mut ShmSurface,
                                   text: &mut TextEngine,
                                   out_hits: &mut Vec<(HitId, Rect)>,
                                   avail_w: i32,
                                   scroll: i32,
                                   dry_run: bool|
     -> i32 {
        let fs = FrameStyle {
            tok,
            scale,
            view_h: body_bot,
            hover,
            pressed,
            open_dd: None,
        };
        let (lx, lw, rx, ry0, rw) = if two_col {
            let lw = (avail_w * 58 / 100).max(sp(240, scale));
            let rw = (avail_w - lw - col_gap).max(sp(180, scale));
            (ix, lw, ix + lw + col_gap, body_top - scroll, rw)
        } else {
            (ix, avail_w, ix, body_top - scroll, avail_w)
        };
        let mut raw_hits: Vec<(HitId, Rect)> = Vec::with_capacity(64);
        let vis = |r: Rect| !dry_run && r.y + r.h > body_top && r.y < body_bot;

        // ---- Left Column: Name, Mode/Corners, Canvas/Card/Accent, Wallpaper ----
        let mut ly = body_top - scroll;
        let slug_lbl = format!("id: {}", cr.theme.id);
        let slug_w = text.measure_width(&slug_lbl, 10.5, scale, FontRole::UiRegular);
        let name_lbl_w = (lw - slug_w - sp(8, scale)).max(sp(60, scale));
        let _ = draw_label_line(
            surf,
            text,
            lx,
            ly,
            name_lbl_w,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Theme name"),
            tok.muted,
            &fs,
            dry_run || ly + lbl_lh <= body_top,
        );
        let slug_x = (lx + lw - slug_w).max(lx + name_lbl_w + sp(4, scale));
        let _ = draw_label_line(
            surf,
            text,
            slug_x,
            ly,
            (lx + lw - slug_x).max(20),
            10.5,
            FontRole::UiRegular,
            &slug_lbl,
            tok.muted,
            &fs,
            dry_run || ly + lbl_lh <= body_top,
        );
        ly += lbl_lh + sp(4, scale);

        let inp_h = sp(28, scale);
        let name_r = Rect::new(lx, ly, lw, inp_h);
        if vis(name_r) {
            draw_text_input_box_ex(
                surf,
                text,
                name_r,
                &cr.theme.name,
                i18n::tr("Enter theme name..."),
                cr.focused_field == Some(CreatorTextField::Name),
                hover == Some(HitId::CreatorNameField),
                None,
                Some(&cr.name_sel),
                11.5,
                tok,
                scale,
            );
        }
        if !dry_run {
            raw_hits.push((HitId::CreatorNameField, name_r));
        }
        ly += inp_h + sp(8, scale);

        // Mode (Dark | Light) + Corners (Rounded | Sharp) side-by-side
        let dark_lbl = i18n::t(MsgKey::Dark);
        let light_lbl = i18n::t(MsgKey::Light);
        let mode_items = [
            SegItem {
                label: dark_lbl,
                hit: HitId::CreatorMode(0),
                active: cr.theme.dark_mode,
                dot: None,
            },
            SegItem {
                label: light_lbl,
                hit: HitId::CreatorMode(1),
                active: !cr.theme.dark_mode,
                dot: None,
            },
        ];
        let corner_items = [
            SegItem {
                label: i18n::tr("Rounded"),
                hit: HitId::CreatorCorners(0),
                active: cr.theme.rounded_corners,
                dot: None,
            },
            SegItem {
                label: i18n::tr("Sharp"),
                hit: HitId::CreatorCorners(1),
                active: !cr.theme.rounded_corners,
                dot: None,
            },
        ];
        let mut scratch = Vec::new();
        let (mw_seg, _) = draw_segmented_pills(surf, text, &mut scratch, 0, 0, lw, &mode_items, &fs, true);
        let (cw_seg, _) = draw_segmented_pills(surf, text, &mut scratch, 0, 0, lw, &corner_items, &fs, true);
        if mw_seg + sp(12, scale) + cw_seg <= lw {
            let mode_x = lx;
            let corn_x = lx + mw_seg + sp(12, scale);
            let _ = draw_label_line(surf, text, mode_x, ly, mw_seg, 11.0, FontRole::UiRegular, i18n::t(MsgKey::Appearance), tok.muted, &fs, dry_run);
            let _ = draw_label_line(surf, text, corn_x, ly, lw - (corn_x - lx), 11.0, FontRole::UiRegular, i18n::tr("Corners"), tok.muted, &fs, dry_run);
            ly += lbl_lh + sp(4, scale);
            let (_, h1) = draw_segmented_pills(surf, text, &mut raw_hits, mode_x, ly, mw_seg, &mode_items, &fs, dry_run);
            let (_, h2) = draw_segmented_pills(surf, text, &mut raw_hits, corn_x, ly, lw - (corn_x - lx), &corner_items, &fs, dry_run);
            ly += h1.max(h2) + sp(9, scale);
        } else {
            ly += draw_label_line(surf, text, lx, ly, lw, 11.0, FontRole::UiRegular, i18n::t(MsgKey::Appearance), tok.muted, &fs, dry_run) + sp(4, scale);
            let (_, h1) = draw_segmented_pills(surf, text, &mut raw_hits, lx, ly, lw, &mode_items, &fs, dry_run);
            ly += h1 + sp(6, scale);
            ly += draw_label_line(surf, text, lx, ly, lw, 11.0, FontRole::UiRegular, i18n::tr("Corners"), tok.muted, &fs, dry_run) + sp(4, scale);
            let (_, h2) = draw_segmented_pills(surf, text, &mut raw_hits, lx, ly, lw, &corner_items, &fs, dry_run);
            ly += h2 + sp(9, scale);
        }

        // Palette slot selector (Canvas | Card | Accent) + Hex input + 10 quick swatches
        ly += draw_label_line(
            surf,
            text,
            lx,
            ly,
            lw,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Palette colors"),
            tok.muted,
            &fs,
            dry_run,
        ) + sp(4, scale);
        let slot_items = [
            SegItem {
                label: CreatorColorSlot::Canvas.label(),
                hit: HitId::CreatorColorSlot(0),
                active: cr.active_color_slot == CreatorColorSlot::Canvas,
                dot: Some(cr.slot_rgb(CreatorColorSlot::Canvas)),
            },
            SegItem {
                label: CreatorColorSlot::Card.label(),
                hit: HitId::CreatorColorSlot(1),
                active: cr.active_color_slot == CreatorColorSlot::Card,
                dot: Some(cr.slot_rgb(CreatorColorSlot::Card)),
            },
            SegItem {
                label: CreatorColorSlot::Accent.label(),
                hit: HitId::CreatorColorSlot(2),
                active: cr.active_color_slot == CreatorColorSlot::Accent,
                dot: Some(cr.slot_rgb(CreatorColorSlot::Accent)),
            },
        ];
        let (_, slot_h) = draw_segmented_pills(surf, text, &mut raw_hits, lx, ly, lw, &slot_items, &fs, dry_run);
        ly += slot_h + sp(6, scale);

        let hex_h = sp(26, scale);
        let hex_w = sp(132, scale).min(lw);
        let hex_r = Rect::new(lx, ly, hex_w, hex_h);
        let hex_focused = matches!(
            cr.focused_field,
            Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
        );
        let hex_val = if hex_focused {
            cr.hex_buf.clone()
        } else {
            cr.slot_hex(cr.active_color_slot)
        };
        if vis(hex_r) {
            draw_text_input_box_ex(
                surf,
                text,
                hex_r,
                &hex_val,
                "#rrggbb",
                hex_focused,
                hover == Some(HitId::CreatorHexField),
                Some(cr.slot_rgb(cr.active_color_slot)),
                Some(&cr.hex_sel),
                11.5,
                tok,
                scale,
            );
            let hex_hint_x = hex_r.x + hex_r.w + sp(10, scale);
            if hex_hint_x + sp(60, scale) <= lx + lw {
                let slot_hint = format!("{} hex", cr.active_color_slot.label());
                let (ha, hd, _) = text.line_metrics(10.5, scale, FontRole::UiRegular);
                let el = text.elide_right(&slot_hint, lx + lw - hex_hint_x, 10.5, scale, FontRole::UiRegular);
                surf.draw_text(
                    text,
                    hex_hint_x,
                    ly + (hex_h + ha - hd) / 2,
                    lx + lw,
                    &el,
                    10.5,
                    scale,
                    FontRole::UiRegular,
                    tok.muted,
                );
            }
        }
        if !dry_run {
            raw_hits.push((HitId::CreatorHexField, hex_r));
        }
        ly += hex_h + sp(6, scale);

        let sw_gap = sp(5, scale).max(1);
        let sw_w = ((lw - 9 * sw_gap) / 10).clamp(sp(16, scale), sp(32, scale));
        let sw_h = sp(22, scale);
        let cur_slot_hex = cr.slot_hex(cr.active_color_slot);
        for (si, shex) in cr.slot_swatches().iter().enumerate() {
            let sr = Rect::new(lx + (si as i32) * (sw_w + sw_gap), ly, sw_w, sw_h);
            if vis(sr) {
                let rgb = theme::hex_to_rgb(shex).unwrap_or((0, 0, 0));
                let is_cur = cur_slot_hex.eq_ignore_ascii_case(shex);
                let is_hov = hover == Some(HitId::CreatorSwatch(si));
                draw_color_swatch(surf, sr, rgb, is_cur, is_hov, &fs, false);
            }
            if !dry_run {
                raw_hits.push((HitId::CreatorSwatch(si), sr));
            }
        }
        ly += sw_h + sp(9, scale);

        // Wallpaper mode + sub-picker
        ly += draw_label_line(
            surf,
            text,
            lx,
            ly,
            lw,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Wallpaper"),
            tok.muted,
            &fs,
            dry_run,
        ) + sp(4, scale);

                        let cur_solid = cr.theme.wallpaper_color.as_deref().unwrap_or("#07090c");
                let s_gap = sp(6, scale);
                let s_sz = sp(26, scale).min((lw - 7 * s_gap) / 8).max(sp(16, scale));
                for (si, hex) in CREATOR_SOLID_COLORS.iter().enumerate() {
                    let sr = Rect::new(lx + (si as i32) * (s_sz + s_gap), ly, s_sz, s_sz);
                    if vis(sr) {
                        let rgb = theme::hex_to_rgb(hex).unwrap_or((0, 0, 0));
                        draw_color_swatch(
                            surf,
                            sr,
                            rgb,
                            cur_solid.eq_ignore_ascii_case(hex),
                            hover == Some(HitId::CreatorWpSolid(si)),
                            &fs,
                            false,
                        );
                    }
                    if !dry_run {
                        raw_hits.push((HitId::CreatorWpSolid(si), sr));
                    }
                }
                ly += s_sz;

        // ---- Right Column: Live Miniature Preview + WCAG AA Contrast Audit + Auto-Fix Ink ----
        let mut ry = if two_col { ry0 } else { ly + sp(12, scale) };
        ry += draw_label_line(
            surf,
            text,
            rx,
            ry,
            rw,
            11.0,
            FontRole::UiRegular,
            i18n::tr("Live theme preview"),
            tok.muted,
            &fs,
            dry_run,
        ) + sp(5, scale);

        let prev_h = if two_col {
            (rw * 9 / 16).clamp(sp(120, scale), sp(166, scale))
        } else {
            sp(120, scale)
        };
        let prev_r = Rect::new(rx, ry, rw, prev_h);
        let preview_spec = ThemeCardSpec::from_custom(&cr.theme);
        if vis(prev_r) {
            draw_theme_mini_preview_spec(surf, &preview_spec, prev_r, true, scale, tok);
        }
        ry += prev_h + sp(10, scale);

        // WCAG 2.1 Contrast Panel (full natural height so Auto-Fix Ink is never squished or hidden!)
        let rep = cr.contrast_report();
        let min_aa = cr.min_primary_contrast();
        let status_badge = if rep.passes_aa {
            format!("{min_aa:.1}:1 AA \u{2713}")
        } else {
            format!("{min_aa:.1}:1 AA \u{2717}")
        };
        let panel_h = sp(146, scale);
        let panel_r = Rect::new(rx, ry, rw, panel_h);
        let ppad = sp(10, scale);
        let px = panel_r.x + ppad;
        let pw = (panel_r.w - ppad * 2).max(40);
        let mut py = panel_r.y + ppad;
        let badge_h = sp(20, scale);
        let samp_h = sp(26, scale);
        let (_, _, det_lh) = text.line_metrics(10.5, scale, FontRole::UiRegular);
        let fix_y = py + badge_h + sp(8, scale) + samp_h + sp(8, scale) + det_lh + sp(8, scale);
        let fix_lbl = i18n::tr("Auto-Fix Ink");
        let fix_w = (text.measure_width(fix_lbl, 11.5, scale, FontRole::UiBold) + sp(24, scale)).min(pw);
        let fix_h = sp(26, scale);
        let fix_r = Rect::new(px, fix_y, fix_w, fix_h);

        if vis(panel_r) {
            let p_rad = ModernTokens::radius_px(tok.r_tile, panel_r.w, panel_r.h, scale);
            let p_bdr = if rep.passes_aa { tok.success } else { tok.danger };
            fill_rounded_rect(surf, panel_r.x, panel_r.y, panel_r.w, panel_r.h, p_rad, tok.card2);
            stroke_rounded_rect(surf, panel_r.x, panel_r.y, panel_r.w, panel_r.h, p_rad, t1, p_bdr);

            let badge_col = if rep.passes_aa { tok.success } else { tok.danger };
            let badge_ink = theme::contrast_ink(badge_col);
            let bw = text.measure_width(&status_badge, 10.5, scale, FontRole::UiBold) + sp(14, scale);
            let bx = (px + pw - bw).max(px + sp(60, scale));
            let (wa, wd, _) = text.line_metrics(12.0, scale, FontRole::UiBold);
            let el_wtitle = text.elide_right(i18n::tr("WCAG AA Contrast"), (bx - px - sp(6, scale)).max(24), 12.0, scale, FontRole::UiBold);
            surf.draw_text(
                text,
                px,
                py + (badge_h + wa - wd) / 2,
                bx - sp(4, scale),
                &el_wtitle,
                12.0,
                scale,
                FontRole::UiBold,
                tok.text,
            );
            let brad = ModernTokens::radius_px(tok.r_pill, bw, badge_h, scale);
            fill_rounded_rect(surf, bx, py, bw, badge_h, brad, badge_col);
            let (ba, bd, _) = text.line_metrics(10.5, scale, FontRole::UiBold);
            surf.draw_text(
                text,
                bx + sp(7, scale),
                py + (badge_h + ba - bd) / 2,
                bx + bw - sp(5, scale),
                &status_badge,
                10.5,
                scale,
                FontRole::UiBold,
                badge_ink,
            );
            py += badge_h + sp(8, scale);

            // Live ink sample bar (Canvas vs Card)
            let half_w = ((pw - sp(6, scale)) / 2).max(20);
            let s1_r = Rect::new(px, py, half_w, samp_h);
            let s2_r = Rect::new(px + half_w + sp(6, scale), py, pw - half_w - sp(6, scale), samp_h);
            let srad = tok_radius(tok, 6, half_w, samp_h, scale);
            fill_rounded_rect(surf, s1_r.x, s1_r.y, s1_r.w, s1_r.h, srad, cr.theme.surface_bg);
            stroke_rounded_rect(surf, s1_r.x, s1_r.y, s1_r.w, s1_r.h, srad, t1, tok.border);
            fill_rounded_rect(surf, s2_r.x, s2_r.y, s2_r.w, s2_r.h, srad, cr.theme.card_bg);
            stroke_rounded_rect(surf, s2_r.x, s2_r.y, s2_r.w, s2_r.h, srad, t1, tok.border);
            let (sa, sd, _) = text.line_metrics(10.5, scale, FontRole::UiBold);
            let s_ty = py + (samp_h + sa - sd) / 2;
            surf.draw_text(text, s1_r.x + sp(8, scale), s_ty, s1_r.x + s1_r.w - sp(4, scale), i18n::tr("Aa Canvas"), 10.5, scale, FontRole::UiBold, cr.theme.text_fg);
            surf.draw_text(text, s2_r.x + sp(8, scale), s_ty, s2_r.x + s2_r.w - sp(4, scale), i18n::tr("Aa Card"), 10.5, scale, FontRole::UiBold, cr.theme.text_fg);
            py += samp_h + sp(8, scale);

            let detail = format!(
                "{} {:.1}:1  \u{b7}  {} {:.1}:1  \u{b7}  {} {:.1}:1",
                i18n::tr("Canvas"),
                rep.surface_contrast,
                i18n::tr("Card"),
                rep.card_contrast,
                i18n::tr("Muted text"),
                rep.muted_contrast
            );
            let _ = draw_label_line(surf, text, px, py, pw, 10.5, FontRole::UiRegular, &detail, tok.muted, &fs, false);

            draw_pill_button_ex(
                surf,
                text,
                fix_r,
                fix_lbl,
                tok,
                scale,
                hover == Some(HitId::CreatorAutoFixInk),
                is_prs(HitId::CreatorAutoFixInk),
                !rep.passes_aa,
                true,
                None,
                body_top,
                body_bot,
                false,
            );

            let req_lbl = if rep.passes_aa {
                i18n::tr("Passes WCAG AA (>= 4.5:1)")
            } else {
                i18n::tr("Needs >= 4.5:1 for AA")
            };
            let rx_hint = fix_r.x + fix_r.w + sp(8, scale);
            if rx_hint + sp(40, scale) <= px + pw {
                let (ra, rd, _) = text.line_metrics(10.5, scale, FontRole::UiRegular);
                let el = text.elide_right(req_lbl, px + pw - rx_hint, 10.5, scale, FontRole::UiRegular);
                surf.draw_text(
                    text,
                    rx_hint,
                    fix_y + (fix_h + ra - rd) / 2,
                    px + pw,
                    &el,
                    10.5,
                    scale,
                    FontRole::UiRegular,
                    if rep.passes_aa { tok.success } else { tok.danger },
                );
            }
        }
        if !dry_run {
            raw_hits.push((HitId::CreatorAutoFixInk, fix_r));
        }
        ry += panel_h + sp(8, scale);

        if !cr.status_msg.is_empty() {
            let msg_col = if cr.is_error { tok.danger } else { tok.success };
            ry += draw_wrapped_lines(surf, text, rx, ry, rw, 10.5, &cr.status_msg, msg_col, &fs, dry_run)
                + sp(4, scale);
        }

        if !dry_run {
            for (hid, r) in raw_hits {
                if let Some(cr_hit) = clamp_hit(r, body_top, body_bot) {
                    out_hits.push((hid, cr_hit));
                }
            }
        }

        let max_end = ly.max(ry) + sp(8, scale);
        (max_end - (body_top - scroll)).max(body_view_h)
    };

    // Pass 1: measure natural height at full inner_w, reserve scrollbar width if scrollable
    let mut scratch_hits = Vec::new();
    let mut body_content_h = layout_creator_body(surf, text, &mut scratch_hits, inner_w, 0, true);
    let body_w = if body_content_h > body_view_h {
        let bw = (inner_w - sb_w - sp(4, scale)).max(sp(140, scale));
        body_content_h = layout_creator_body(surf, text, &mut scratch_hits, bw, 0, true);
        bw
    } else {
        inner_w
    };
    let max_scroll = (body_content_h - body_view_h).max(0);
    let eff_scroll = cr.scroll_y.clamp(0, max_scroll);

    // Pass 2: paint scrolled body
    let _ = layout_creator_body(surf, text, hits, body_w, eff_scroll, false);

    // Pinned modal header (occludes any pixels scrolled above `body_top`)
    if mrad > 0 {
        let top_h = (body_top - my).max(1);
        let top_rad = mrad.min(top_h / 2);
        fill_rounded_rect(surf, mx, my, mw, top_h, top_rad, tok.card);
        surf.fill_rect(mx, my + top_rad, mw, (top_h - top_rad).max(0), tok.card);
    } else {
        surf.fill_rect(mx, my, mw, (body_top - my).max(1), tok.card);
    }
    let _ = draw_card_header(
        surf,
        text,
        ix,
        hdr_y0,
        hdr_w,
        i18n::tr("Custom Theme Creator"),
        i18n::tr("Design your palette, check WCAG AA contrast, save & apply, or export"),
        &hdr_fs,
        false,
    );
    draw_pill_button_ex(
        surf,
        text,
        close_x_r,
        "\u{d7}",
        tok,
        scale,
        hover == Some(HitId::CreatorCancel),
        is_prs(HitId::CreatorCancel),
        false,
        true,
        None,
        0,
        h,
        false,
    );
    hits.push((HitId::CreatorCancel, close_x_r));
    let _ = draw_divider(surf, ix, hdr_y0 + hdr_h - sp(4, scale), inner_w, &hdr_fs, false);

    // Modal right scrollbar when body overflows
    let (sb_track, sb_thumb) = if body_content_h > body_view_h {
        let track = Rect::new(
            mx + mw - pad - sb_w + sp(2, scale),
            body_top + sp(2, scale),
            sb_w,
            (body_view_h - sp(4, scale)).max(sp(24, scale)),
        );
        let thumb_h = ((track.h as i64 * body_view_h as i64) / body_content_h.max(1) as i64)
            .clamp(0, i64::from(i32::MAX)) as i32;
        let thumb_h = thanksos_common_rs::scrollbar::clamp_len(thumb_h, sp(28, scale), track.h);
        let thumb_y = track.y
            + ((eff_scroll as i64 * (track.h - thumb_h) as i64) / max_scroll.max(1) as i64) as i32;
        let thumb_w = sp(6, scale).max(4);
        let thumb = Rect::new(track.x + (track.w - thumb_w) / 2, thumb_y, thumb_w, thumb_h);
        let th_rad = if tok.r_pill == 0 { 0 } else { thumb_w / 2 };
        fill_rounded_rect(surf, thumb.x, thumb.y, thumb.w, thumb.h, th_rad, tok.border_strong);
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };

    // Occlude any body overflow between `body_bot` and `mfooter_y`
    if mfooter_y > body_bot {
        surf.fill_rect(mx + t1, body_bot, (mw - t1 * 2).max(1), mfooter_y - body_bot, tok.card);
    }

    // ---- Modal Pinned Bottom Footer ----
    surf.fill_rect(mx + t1, mfooter_y, (mw - t1 * 2).max(1), (mfooter_h - t1).max(1), tok.sidebar);
    if mrad > 0 {
        let bot_rad = mrad.min(mfooter_h / 2);
        fill_rounded_rect(surf, mx, mfooter_y, mw, mfooter_h, bot_rad, tok.sidebar);
        surf.fill_rect(mx, mfooter_y, mw, bot_rad, tok.sidebar);
    }
    stroke_rounded_rect(surf, mx, my, mw, mh, mrad, t1, tok.border_strong);
    surf.fill_rect(mx + t1, mfooter_y, (mw - t1 * 2).max(1), t1, tok.border);

    let fbtn_h = sp(28, scale);
    let fbtn_y = mfooter_y + (mfooter_h - fbtn_h) / 2;
    let export_lbl = i18n::tr("Export Theme");
    let cancel_lbl = i18n::t(MsgKey::Cancel);
    let save_lbl = i18n::tr("Save & Apply");

    // Guaranteed non-overlapping widths for Export / Cancel / Save & Apply even at narrow widths
    let gap = sp(8, scale);
    let mut export_w = text.measure_width(export_lbl, 11.5, scale, FontRole::UiRegular) + sp(22, scale);
    let mut cancel_w = text.measure_width(cancel_lbl, 11.5, scale, FontRole::UiRegular) + sp(22, scale);
    let mut save_w = text.measure_width(save_lbl, 11.5, scale, FontRole::UiBold) + sp(24, scale);
    let avail_w = (inner_w - gap * 2).max(sp(90, scale));
    let sum_w = export_w + cancel_w + save_w;
    if sum_w > avail_w {
        let min_w = (avail_w / 4).max(sp(36, scale));
        export_w = ((export_w as i64 * avail_w as i64 / sum_w.max(1) as i64) as i32).max(min_w);
        cancel_w = ((cancel_w as i64 * avail_w as i64 / sum_w.max(1) as i64) as i32).max(min_w);
        save_w = (avail_w - export_w - cancel_w).max(min_w);
        let over = (export_w + cancel_w + save_w) - avail_w;
        if over > 0 {
            let trim_e = (over / 2).min((export_w - sp(24, scale)).max(0));
            export_w -= trim_e;
            let rem = over - trim_e;
            let trim_c = rem.min((cancel_w - sp(24, scale)).max(0));
            cancel_w -= trim_c;
            save_w = (avail_w - export_w - cancel_w).max(sp(24, scale));
        }
    }

    let export_r = Rect::new(ix, fbtn_y, export_w, fbtn_h);
    let save_r = Rect::new(ix + inner_w - save_w, fbtn_y, save_w, fbtn_h);
    let cancel_r = Rect::new(save_r.x - gap - cancel_w, fbtn_y, cancel_w, fbtn_h);

    draw_pill_button_ex(
        surf,
        text,
        export_r,
        export_lbl,
        tok,
        scale,
        hover == Some(HitId::CreatorExport),
        is_prs(HitId::CreatorExport),
        false,
        true,
        None,
        0,
        h,
        false,
    );
    draw_pill_button_ex(
        surf,
        text,
        cancel_r,
        cancel_lbl,
        tok,
        scale,
        hover == Some(HitId::CreatorCancel),
        is_prs(HitId::CreatorCancel),
        false,
        true,
        None,
        0,
        h,
        false,
    );
    draw_pill_button_ex(
        surf,
        text,
        save_r,
        save_lbl,
        tok,
        scale,
        hover == Some(HitId::CreatorSaveApply),
        is_prs(HitId::CreatorSaveApply),
        true,
        true,
        None,
        0,
        h,
        false,
    );
    hits.push((HitId::CreatorExport, export_r));
    hits.push((HitId::CreatorCancel, cancel_r));
    hits.push((HitId::CreatorSaveApply, save_r));

    (body_content_h, body_view_h, sb_track, sb_thumb)
}

#[allow(clippy::too_many_arguments)]
fn render_personalize_frame(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    scale: f32,
    scroll_y: i32,
    tab: usize,
    hover: Option<HitId>,
    open_dd: Option<&OpenDropdown>,
) -> RenderOut {
    render_personalize_frame_full(surf, text, st, thumbs, scale, scroll_y, tab, hover, None, open_dd, None)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render_personalize_frame_with_creator(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    scale: f32,
    scroll_y: i32,
    tab: usize,
    hover: Option<HitId>,
    open_dd: Option<&OpenDropdown>,
    creator: Option<&ThemeCreatorState>,
) -> RenderOut {
    render_personalize_frame_full(surf, text, st, thumbs, scale, scroll_y, tab, hover, None, open_dd, creator)
}

#[allow(clippy::too_many_arguments)]
fn render_personalize_frame_full(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    st: &PersonalizeState,
    thumbs: &mut HashMap<PathBuf, Option<IconPixmap>>,
    scale: f32,
    scroll_y: i32,
    tab: usize,
    hover: Option<HitId>,
    pressed: Option<HitId>,
    open_dd: Option<&OpenDropdown>,
    creator: Option<&ThemeCreatorState>,
) -> RenderOut {
    let w = surf.width() as i32;
    let h = surf.height() as i32;
    let tok = resolve_studio_tokens(st);
    let t1 = sp(1, scale).max(1);
    let tab = tab.min(PERSONALIZE_TABS.len() - 1);

    let footer_h = sp(FOOTER_LPX, scale);
    let view_h = (h - footer_h).max(sp(80, scale));
    let sb_w = sp(10, scale);
    let pad_x = sp(16, scale);
    let full_row_w = (w - pad_x * 2).max(sp(240, scale));
    let card_pad_x = sp(16, scale);
    let card_pad_y = sp(14, scale);
    let card_gap = sp(12, scale);

    surf.fill_rect(0, 0, w, h, tok.canvas);

    // Header geometry (measured first; painted after the body so it pins over scrolled content).
    let head_top = sp(10, scale);
    let (h_asc, _, h_lh) = text.line_metrics(20.0, scale, FontRole::UiBold);
    let title_str = i18n::t(MsgKey::Personalize);
    let title_w = text.measure_width(title_str, 20.0, scale, FontRole::UiBold);
    let tab_items: Vec<SegItem<'_>> = (0..PERSONALIZE_TABS.len())
        .map(|i| SegItem {
            label: personalize_tab_label(i),
            hit: HitId::Tab(i),
            active: i == tab,
            dot: None,
        })
        .collect();
    let head_w = full_row_w;
    let measure_fs = FrameStyle {
        tok: &tok,
        scale,
        view_h,
        hover,
        pressed,
        open_dd,
    };
    let mut scratch = Vec::new();
    let (tabs_w, tabs_h) =
        draw_segmented_pills(surf, text, &mut scratch, 0, 0, i32::MAX / 4, &tab_items, &measure_fs, true);
    let title_right = pad_x + sp(2, scale) + title_w;
    let inline_tabs = title_right + sp(18, scale) + tabs_w <= pad_x + head_w;
    let (tabs_x, tabs_y, title_y, header_h) = if inline_tabs {
        let row_h = h_lh.max(tabs_h);
        let hh = head_top + row_h + sp(10, scale);
        let min_tabs_x = title_right + sp(18, scale);
        let max_tabs_x = (pad_x + head_w - tabs_w).max(min_tabs_x);
        let cx = ((w - tabs_w) / 2).clamp(min_tabs_x, max_tabs_x);
        (cx, head_top + (row_h - tabs_h) / 2, head_top + (row_h - h_lh) / 2, hh)
    } else {
        // Narrow: tabs wrap onto their own row(s) under the title.
        let (_, wrapped_h) =
            draw_segmented_pills(surf, text, &mut scratch, 0, 0, head_w, &tab_items, &measure_fs, true);
        let ty = head_top + h_lh + sp(8, scale);
        (pad_x, ty, head_top, ty + wrapped_h + sp(10, scale))
    };
    let header_h = header_h.min(view_h);

    let fs = FrameStyle {
        tok: &tok,
        scale,
        view_h,
        hover,
        pressed,
        open_dd,
    };

    // Body: measure at full symmetric width first; reserve `sb_w` only if scrolling is needed,
    // then clamp `scroll_y` strictly to `0..=(content_h - view_h).max(0)` BEFORE painting!
    let mut body_hits: Vec<(HitId, Rect)> = Vec::with_capacity(96);
    let body_top = header_h + sp(4, scale);
    let (left, right, left_pct) = tab_cards(tab);
    let two_col = w >= sp(TWO_COLUMN_MIN_LPX, scale);
    let fill_h = view_h - body_top - sp(14, scale);
    let avail_inner_h = (fill_h - card_pad_y * 2).max(sp(120, scale));

    struct PlannedCard {
        kind: CardKind,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        inner_w: i32,
    }

    let mut plan_cards = |rw_avail: i32| -> (Vec<PlannedCard>, i32) {
        let mut out = Vec::with_capacity(2);
        let mut cy = body_top;
        let mut dry_hits = Vec::new();
        if tab == 0 {
            let inner_w = (rw_avail - card_pad_x * 2).max(sp(120, scale));
            let ih = draw_card_body(
                CardKind::ThemesGallery,
                surf,
                text,
                st,
                thumbs,
                &mut dry_hits,
                &fs,
                pad_x + card_pad_x,
                cy + card_pad_y,
                inner_w,
                two_col,
                avail_inner_h,
                true,
            );
            let ch = ih + card_pad_y * 2;
            let row_h = if two_col { ch.max(fill_h) } else { ch };
            out.push(PlannedCard {
                kind: CardKind::ThemesGallery,
                x: pad_x,
                y: cy,
                w: rw_avail,
                h: row_h,
                inner_w,
            });
            cy += row_h;
        } else if two_col && tab != 2 {
            let lw = ((rw_avail - card_gap) * left_pct / 100).max(sp(160, scale));
            let rw = (rw_avail - card_gap - lw).max(sp(160, scale));
            let mut max_h = 0;
            for (kind, cx, cw) in [(left, pad_x, lw), (right, pad_x + lw + card_gap, rw)] {
                let inner_w = (cw - card_pad_x * 2).max(sp(120, scale));
                let ih = draw_card_body(
                    kind,
                    surf,
                    text,
                    st,
                    thumbs,
                    &mut dry_hits,
                    &fs,
                    cx + card_pad_x,
                    cy + card_pad_y,
                    inner_w,
                    two_col,
                    avail_inner_h,
                    true,
                );
                max_h = max_h.max(ih + card_pad_y * 2);
                out.push(PlannedCard { kind, x: cx, y: cy, w: cw, h: 0, inner_w });
            }
            // Both cards share one height and stretch to the bottom of the view, like a studio panel.
            let row_h = max_h.max(fill_h);
            for c in &mut out {
                c.h = row_h;
            }
            cy += row_h;
        } else {
            let inner_w = (rw_avail - card_pad_x * 2).max(sp(120, scale));
            for (i, kind) in [left, right].into_iter().enumerate() {
                if i > 0 {
                    cy += card_gap;
                }
                let ih = draw_card_body(
                    kind,
                    surf,
                    text,
                    st,
                    thumbs,
                    &mut dry_hits,
                    &fs,
                    pad_x + card_pad_x,
                    cy + card_pad_y,
                    inner_w,
                    two_col,
                    avail_inner_h,
                    true,
                );
                let ch = ih + card_pad_y * 2;
                out.push(PlannedCard { kind, x: pad_x, y: cy, w: rw_avail, h: ch, inner_w });
                cy += ch;
            }
        }
        let content_h = (cy + sp(14, scale)).max(view_h);
        (out, content_h)
    };

    let (mut cards, mut content_h) = plan_cards(full_row_w);
    let row_w = if content_h > view_h {
        let rw = (full_row_w - sb_w).max(sp(240, scale));
        let (c2, ch2) = plan_cards(rw);
        cards = c2;
        content_h = ch2;
        rw
    } else {
        full_row_w
    };

    let max_scroll = (content_h - view_h).max(0);
    let scroll_y = scroll_y.clamp(0, max_scroll);

    for mut c in cards {
        c.y -= scroll_y;
        if c.y + c.h > header_h && c.y < view_h {
            draw_card(surf, c.x, c.y, c.w, c.h, scale, &tok);
            let _ = draw_card_body(
                c.kind,
                surf,
                text,
                st,
                thumbs,
                &mut body_hits,
                &fs,
                c.x + card_pad_x,
                c.y + card_pad_y,
                c.inner_w,
                two_col,
                avail_inner_h,
                false,
            );
        }
    }

    // Body controls are only clickable where they show between the header and the footer.
    let mut hits: Vec<(HitId, Rect)> = body_hits
        .into_iter()
        .filter_map(|(id, r)| clamp_hit(r, header_h, view_h).map(|cr| (id, cr)))
        .collect();

    // Pinned header: title + segmented category tabs.
    surf.fill_rect(0, 0, w, header_h, tok.canvas);
    if scroll_y > 0 {
        surf.fill_rect(0, header_h - t1, w, t1, tok.border);
    }
    if h_lh > 0 && title_y < header_h {
        let max_title = if inline_tabs { tabs_x - sp(16, scale) } else { pad_x + head_w };
        let el = text.elide_right(title_str, (max_title - pad_x).max(12), 20.0, scale, FontRole::UiBold);
        surf.draw_text(
            text,
            pad_x + sp(2, scale),
            title_y + h_asc,
            max_title,
            &el,
            20.0,
            scale,
            FontRole::UiBold,
            tok.text,
        );
    }
    let mut tab_hits = Vec::with_capacity(PERSONALIZE_TABS.len());
    let tabs_max_w = if inline_tabs { tabs_w } else { head_w };
    let _ = draw_segmented_pills(surf, text, &mut tab_hits, tabs_x, tabs_y, tabs_max_w, &tab_items, &fs, false);
    hits.extend(
        tab_hits
            .into_iter()
            .filter_map(|(id, r)| clamp_hit(r, 0, header_h).map(|cr| (id, cr))),
    );

    // Sleek pill-rounded (or sharp 90deg in Classic Sharp) right scrollbar when content exceeds viewport
    let (sb_track, sb_thumb) = if content_h > view_h {
        let track_y = header_h + sp(4, scale);
        let track = Rect::new(w - sb_w, track_y, sb_w, (view_h - track_y - sp(6, scale)).max(sp(24, scale)));
        let max_scroll = (content_h - view_h).max(1);
        let body_view = (view_h - header_h).max(1);
        let body_total = (content_h - header_h).max(1);
        let thumb_h = ((track.h as i64 * body_view as i64) / body_total as i64)
            .clamp(0, i64::from(i32::MAX)) as i32;
        // A short window gives a track below the 30 px minimum thumb: never `min > max`.
        let thumb_h = thanksos_common_rs::scrollbar::clamp_len(thumb_h, sp(30, scale), track.h);
        let thumb_y =
            track.y + ((scroll_y.clamp(0, max_scroll) as i64 * (track.h - thumb_h) as i64) / max_scroll as i64) as i32;
        let thumb_w = sp(6, scale).max(4);
        let thumb = Rect::new(
            track.x + (track.w - thumb_w) / 2,
            thumb_y,
            thumb_w,
            thumb_h,
        );
        let th_rad = if tok.r_pill == 0 { 0 } else { thumb_w / 2 };
        fill_rounded_rect(surf, thumb.x, thumb.y, thumb.w, thumb.h, th_rad, tok.border_strong);
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };

    // Sleek pinned bottom footer (occludes scrolled overflow cleanly)
    surf.fill_rect(0, view_h, w, footer_h, tok.sidebar);
    surf.fill_rect(0, view_h, w, t1, tok.border);

    let close_lbl = i18n::t(MsgKey::Close);
    let close_w = (text.measure_width(close_lbl, 11.5, scale, FontRole::UiRegular) + sp(28, scale))
        .max(sp(92, scale));
    let close_h = sp(30, scale);
    let close_r = Rect::new(
        (pad_x + row_w - close_w).min(w - pad_x - close_w),
        view_h + (footer_h - close_h) / 2,
        close_w,
        close_h,
    );

    let mut left_btn_x = close_r.x;
    if st.can_revert() {
        let rev_lbl = i18n::tr("Revert");
        let rev_w = (text.measure_width(rev_lbl, 11.5, scale, FontRole::UiRegular) + sp(26, scale))
            .max(sp(80, scale));
        let rev_x = (close_r.x - sp(8, scale) - rev_w).max(pad_x);
        if rev_x + rev_w + sp(4, scale) <= close_r.x {
            let rev_r = Rect::new(rev_x, close_r.y, rev_w, close_h);
            draw_pill_button_ex(
                surf,
                text,
                rev_r,
                rev_lbl,
                &tok,
                scale,
                hover == Some(HitId::RevertBtn),
                fs.is_pressed(HitId::RevertBtn),
                false,
                true,
                None,
                0,
                h,
                false,
            );
            hits.push((HitId::RevertBtn, rev_r));
            left_btn_x = rev_r.x;
        }
    }

    if !st.status_msg.is_empty() {
        let role = if st.status_is_error {
            FontRole::UiBold
        } else {
            FontRole::UiRegular
        };
        let col = if st.status_is_error { tok.danger } else { tok.muted };
        let (a, d, _) = text.line_metrics(11.0, scale, role);
        let max_sw = (left_btn_x - pad_x - sp(12, scale)).max(40);
        let el = text.elide_right(&st.status_msg, max_sw, 11.0, scale, role);
        surf.draw_text(
            text,
            pad_x,
            view_h + (footer_h + a - d) / 2,
            pad_x + max_sw,
            &el,
            11.0,
            scale,
            role,
            col,
        );
    }

    draw_pill_button_ex(
        surf,
        text,
        close_r,
        close_lbl,
        &tok,
        scale,
        hover == Some(HitId::CloseBtn),
        fs.is_pressed(HitId::CloseBtn),
        false,
        true,
        None,
        0,
        h,
        false,
    );
    hits.push((HitId::CloseBtn, close_r));

    // Open dropdown popup overlay (Code C rounded card on top of everything, zero extra X11 window)
    if let Some(dd) = open_dd {
        let pad_pop = sp(4, scale);
        let item_h = sp(28, scale);
        let pop_h = (dd.options.len() as i32) * item_h + pad_pop * 2;
        let mut pop_y = dd.anchor.y + dd.anchor.h + sp(4, scale);
        if pop_y + pop_h > h - sp(8, scale) {
            pop_y = (dd.anchor.y - pop_h - sp(4, scale)).max(sp(4, scale));
        }
        let pop_r = Rect::new(dd.anchor.x, pop_y, dd.anchor.w, pop_h);
        let pop_rad = ModernTokens::radius_px(tok.r_input, pop_r.w, pop_r.h, scale);
        fill_rounded_rect(surf, pop_r.x, pop_r.y, pop_r.w, pop_r.h, pop_rad, tok.card);
        stroke_rounded_rect(surf, pop_r.x, pop_r.y, pop_r.w, pop_r.h, pop_rad, t1, tok.border_strong);

        let item_rad = tok_radius(&tok, 7, pop_r.w - pad_pop * 2, item_h, scale);
        for (idx, opt) in dd.options.iter().enumerate() {
            let ir = Rect::new(
                pop_r.x + pad_pop,
                pop_r.y + pad_pop + (idx as i32) * item_h,
                pop_r.w - pad_pop * 2,
                item_h,
            );
            let is_hov = hover == Some(HitId::PopupOption(dd.kind, idx));
            let is_sel = idx == dd.selected;
            if is_sel {
                let bg = if is_hov {
                    hover_accent_fill(&tok, 0.12)
                } else {
                    tok.accent
                };
                fill_rounded_rect(surf, ir.x, ir.y, ir.w, ir.h, item_rad, bg);
            } else if is_hov {
                fill_rounded_rect(surf, ir.x, ir.y, ir.w, ir.h, item_rad, tok.hover);
            }
            let role = if is_sel {
                FontRole::UiBold
            } else {
                FontRole::UiRegular
            };
            let tc = if is_sel { tok.accent_ink } else { tok.text };
            let (a, d, _) = text.line_metrics(12.0, scale, role);
            surf.draw_text(
                text,
                ir.x + sp(10, scale),
                ir.y + (ir.h + a - d) / 2,
                ir.x + ir.w - sp(8, scale),
                opt,
                12.0,
                scale,
                role,
                tc,
            );
            hits.push((HitId::PopupOption(dd.kind, idx), ir));
        }
    }

    if let Some(cr) = creator {
        let (cr_content_h, cr_view_h, cr_track, cr_thumb) =
            draw_theme_creator_overlay(surf, text, cr, &mut hits, scale, &tok, hover, pressed);
        return RenderOut {
            hits,
            content_h: cr_content_h,
            scroll_view_h: cr_view_h,
            sb_track: cr_track,
            sb_thumb: cr_thumb,
        };
    }

    RenderOut {
        hits,
        content_h,
        scroll_view_h: view_h,
        sb_track,
        sb_thumb,
    }
}

// ---------------------------------------------------------------------------
// Built-in Sub-Dialogs: Hex Color Picker & Desktop Icon Settings
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn show_hex_color_dialog(
    conn: &RustConnection,
    screen_num: usize,
    parent: Window,
    text: &mut TextEngine,
    scale: f32,
    title: &str,
    initial_hex: &str,
    tok: &ModernTokens,
    repaint_parent: &mut dyn FnMut(),
) -> Option<String> {
    thanksos_common_rs::color_picker::show_color_picker_dialog(
        conn,
        screen_num,
        parent,
        text,
        scale,
        title,
        initial_hex,
        tok,
        repaint_parent,
    )
}

#[allow(clippy::too_many_arguments)]
fn show_icon_settings_dialog(
    conn: &RustConnection,
    screen_num: usize,
    parent: Window,
    text: &mut TextEngine,
    scale: f32,
    st: &mut PersonalizeState,
    repaint_parent: &mut dyn FnMut(),
) -> bool {
    let screen = &conn.setup().roots[screen_num];
    let w_req = sp(468, scale) as u32;
    let h_req = sp(372, scale) as u32;
    let cx = (screen.width_in_pixels as i32 - w_req as i32) / 2;
    let cy = (screen.height_in_pixels as i32 - h_req as i32) / 2;
    let (x, y, cw, ch) = window_geom::clamp_client_to_workarea(conn, screen_num, cx, cy, w_req, h_req, w_req, h_req);
    let Ok(zfw) = window_geom::create_zero_flicker_window(
        conn,
        screen_num,
        x,
        y,
        cw,
        ch,
        cw,
        ch,
        Some((cw, ch)),
        EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY,
    ) else {
        return false;
    };
    let win = zfw.window;
    let gc = zfw.gc;
    let depth = zfw.depth;
    let wm_delete = zfw.wm_delete_window;
    window_geom::set_window_title(conn, win, i18n::tr("Desktop Icon Settings"));
    window_geom::set_wm_class(conn, win, "thanksos-desktop", "ThanksOSDesktopDialog");
    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[parent],
    );

    let mut surf = ShmSurface::new(conn);
    surf.ensure_size(conn, cw, ch);
    let pkeys = PhysicalKeys::from_connection(conn);
    let tok = resolve_studio_tokens(st);

    let mut vals = [
        st.special_pc,
        st.special_home,
        st.special_trash,
        st.special_network,
        st.special_control_panel,
        st.hide_duplicates,
        st.shortcut_arrow,
    ];
    let labels = [
        i18n::tr("Computer (My PC)"),
        i18n::tr("User's Files"),
        i18n::tr("Recycle Bin"),
        i18n::t(MsgKey::Network),
        i18n::tr("Control Panel"),
        i18n::tr("Hide launcher files matching system icons"),
        i18n::tr("Show shortcut arrow on links & launchers"),
    ];

    let mut hover_btn: u8 = 0;
    let mut hover_row: Option<usize> = None;
    let mut pressed_btn: u8 = 0;
    let mut pressed_row: Option<usize> = None;
    let mut mapped = false;
    let mut need_draw = true;
    let mut accepted = false;
    let t1 = sp(1, scale).max(1);

    'dlg: loop {
        let w = cw as i32;
        let h = ch as i32;
        let pad = sp(14, scale);
        let footer_h = sp(50, scale);
        let row_h = sp(30, scale);
        let btn_w = text
            .measure_width(i18n::t(MsgKey::Ok), 11.5, scale, FontRole::UiBold)
            .max(text.measure_width(i18n::t(MsgKey::Cancel), 11.5, scale, FontRole::UiRegular))
            .saturating_add(sp(28, scale))
            .clamp(sp(88, scale), sp(132, scale));
        let btn_h = sp(30, scale);
        let btn_y = h - footer_h + (footer_h - btn_h) / 2;
        let cancel_r = Rect::new(w - pad - btn_w, btn_y, btn_w, btn_h);
        let ok_r = Rect::new(cancel_r.x - sp(8, scale) - btn_w, btn_y, btn_w, btn_h);

        let card_x = pad;
        let card_y = pad;
        let card_w = w - pad * 2;
        let card_h = (h - footer_h - pad * 2).max(sp(120, scale));
        let ix = card_x + sp(14, scale);
        let iw = card_w - sp(28, scale);
        let (hdr_a, _, hdr_lh) = text.line_metrics(13.5, scale, FontRole::UiBold);
        let rows_y0 = card_y + sp(14, scale) + hdr_lh + sp(10, scale);

        let mut cb_rects = [Rect::default(); 7];
        {
            let mut cy = rows_y0;
            for (i, slot) in cb_rects.iter_mut().enumerate() {
                if i == 5 {
                    cy += sp(12, scale);
                }
                *slot = Rect::new(ix, cy, iw, row_h);
                cy += row_h + sp(2, scale);
            }
        }

        if need_draw {
            need_draw = false;
            surf.fill_rect(0, 0, w, h, tok.canvas);
            draw_card(&mut surf, card_x, card_y, card_w, card_h, scale, &tok);

            let bar_w = sp(3, scale).max(2);
            let bar_h = (hdr_lh - sp(4, scale)).max(sp(12, scale));
            fill_rounded_rect(
                &mut surf,
                ix,
                card_y + sp(14, scale) + (hdr_lh - bar_h) / 2,
                bar_w,
                bar_h,
                bar_w / 2,
                tok.accent,
            );
            surf.draw_text(
                text,
                ix + bar_w + sp(8, scale),
                card_y + sp(14, scale) + hdr_a,
                ix + iw,
                i18n::tr("Desktop Icons"),
                13.5,
                scale,
                FontRole::UiBold,
                tok.text,
            );

            let sw_w = sp(38, scale);
            let sw_h = sp(20, scale);
            let (la, ld, _) = text.line_metrics(12.0, scale, FontRole::UiRegular);
            for (i, r) in cb_rects.iter().enumerate() {
                if i == 5 {
                    let div_y = r.y - sp(6, scale);
                    surf.fill_rect(ix, div_y, iw, t1, tok.border);
                }
                if hover_row == Some(i) {
                    let rad = tok_radius(&tok, 8, r.w, r.h, scale);
                    let hbg = mix_rgb(tok.card, tok.hover, 0.72);
                    fill_rounded_rect(
                        &mut surf,
                        r.x - sp(6, scale),
                        r.y,
                        r.w + sp(12, scale),
                        r.h,
                        rad,
                        hbg,
                    );
                }
                let max_tw = (r.w - sw_w - sp(12, scale)).max(40);
                let el = text.elide_right(labels[i], max_tw, 12.0, scale, FontRole::UiRegular);
                surf.draw_text(
                    text,
                    r.x,
                    r.y + (r.h + la - ld) / 2,
                    r.x + max_tw,
                    &el,
                    12.0,
                    scale,
                    FontRole::UiRegular,
                    tok.text,
                );
                draw_toggle_switch(
                    &mut surf,
                    r.x + r.w - sw_w,
                    r.y + (r.h - sw_h) / 2,
                    sw_w,
                    sw_h,
                    vals[i],
                    &tok,
                );
            }

            surf.fill_rect(0, h - footer_h, w, footer_h, tok.sidebar);
            surf.fill_rect(0, h - footer_h, w, t1, tok.border);
            draw_pill_button(&mut surf, text, ok_r, i18n::t(MsgKey::Ok), &tok, scale, hover_btn == 1, true, true, None, 0, h, false);
            draw_pill_button(&mut surf, text, cancel_r, i18n::t(MsgKey::Cancel), &tok, scale, hover_btn == 2, false, true, None, 0, h, false);

            let _ = surf.present(conn, win, gc, depth);
            if !mapped {
                let _ = conn.map_window(win);
                let _ = surf.present(conn, win, gc, depth);
                mapped = true;
            }
            let _ = conn.flush();
        }

        while let Ok(Some(ev)) = conn.poll_for_event() {
            match ev {
                Event::Expose(ex) => {
                    if ex.window == win {
                        let _ = surf.present(conn, win, gc, depth);
                        let _ = conn.flush();
                    } else if ex.window == parent {
                        repaint_parent();
                    }
                }
                Event::ClientMessage(cm) if cm.window == win && cm.data.as_data32()[0] == wm_delete => {
                    break 'dlg;
                }
                Event::MotionNotify(m) if m.event == win => {
                    let (mx, my) = (m.event_x as i32, m.event_y as i32);
                    let nh = if ok_r.contains(mx, my) {
                        1
                    } else if cancel_r.contains(mx, my) {
                        2
                    } else {
                        0
                    };
                    let nr = cb_rects.iter().position(|r| r.contains(mx, my));
                    if nh != hover_btn || nr != hover_row {
                        hover_btn = nh;
                        hover_row = nr;
                        need_draw = true;
                    }
                }
                Event::ButtonPress(b) if b.event == win && b.detail == 1 => {
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    pressed_btn = if ok_r.contains(mx, my) {
                        1
                    } else if cancel_r.contains(mx, my) {
                        2
                    } else {
                        0
                    };
                    pressed_row = if pressed_btn == 0 {
                        cb_rects.iter().position(|r| r.contains(mx, my))
                    } else {
                        None
                    };
                }
                Event::ButtonRelease(b) if b.event == win && b.detail == 1 => {
                    let was_btn = std::mem::take(&mut pressed_btn);
                    let was_row = pressed_row.take();
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    if was_btn == 1 && ok_r.contains(mx, my) {
                        accepted = true;
                        break 'dlg;
                    } else if was_btn == 2 && cancel_r.contains(mx, my) {
                        break 'dlg;
                    } else if let Some(i) = cb_rects.iter().position(|r| r.contains(mx, my)) {
                        if was_row == Some(i) {
                            vals[i] = !vals[i];
                            need_draw = true;
                        }
                    }
                }
                Event::KeyPress(k) if k.event == win => {
                    if pkeys.is_keycode(k.detail, XK_ESCAPE) {
                        break 'dlg;
                    } else if pkeys.is_keycode(k.detail, XK_RETURN) || pkeys.group0_keysym(k.detail) == XK_KP_ENTER {
                        accepted = true;
                        break 'dlg;
                    }
                }
                _ => {}
            }
        }
        if need_draw {
            continue;
        }
        let xfd = conn.stream().as_raw_fd();
        let mut pfd = libc::pollfd {
            fd: xfd,
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe {
            libc::poll(&mut pfd, 1, 100);
        }
    }

    surf.release(conn);
    let _ = conn.destroy_window(win);
    let _ = conn.free_gc(gc);
    let _ = conn.flush();

    if accepted {
        st.set_desktop_icon_settings(
            vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6],
        );
    }
    accepted
}

fn parse_filedialog_json_path(stdout: &[u8]) -> Option<String> {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(stdout) {
        if let Some(first) = v.get("paths").and_then(|p| p.as_array()).and_then(|a| a.first()).and_then(|x| x.as_str()) {
            if !first.is_empty() {
                return Some(first.to_string());
            }
        }
        return None;
    }
    let s = String::from_utf8_lossy(stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn pick_path_via_filedialog(folder: bool, start_dir: &str) -> Option<String> {
    if is_external_spawn_blocked() {
        return None;
    }
    let mut cmd = Command::new("thanksos-filedialog");
    if folder {
        cmd.args(["--open", "--folder", "--json"]);
    } else {
        cmd.args(["--open", "--json"]);
    }
    if !start_dir.is_empty() && Path::new(start_dir).is_dir() {
        cmd.args(["--dir", start_dir]);
    }
    let out = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_filedialog_json_path(&out.stdout)
}

/// Fallback text-path prompt modal when `thanksos-filedialog` is unavailable on `$PATH`.
#[allow(clippy::too_many_arguments)]
fn show_path_input_dialog(
    conn: &RustConnection,
    screen_num: usize,
    parent: Window,
    text: &mut TextEngine,
    scale: f32,
    title: &str,
    prompt_label: &str,
    initial_path: &str,
    tok: &ModernTokens,
    repaint_parent: &mut dyn FnMut(),
) -> Option<String> {
    let screen = &conn.setup().roots[screen_num];
    let w_req = sp(468, scale) as u32;
    let h_req = sp(196, scale) as u32;
    let cx = (screen.width_in_pixels as i32 - w_req as i32) / 2;
    let cy = (screen.height_in_pixels as i32 - h_req as i32) / 2;
    let (x, y, cw, ch) = window_geom::clamp_client_to_workarea(conn, screen_num, cx, cy, w_req, h_req, w_req, h_req);
    let Ok(zfw) = window_geom::create_zero_flicker_window(
        conn,
        screen_num,
        x,
        y,
        cw,
        ch,
        cw,
        ch,
        Some((cw, ch)),
        EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY,
    ) else {
        return None;
    };
    let win = zfw.window;
    let gc = zfw.gc;
    let depth = zfw.depth;
    let wm_delete = zfw.wm_delete_window;
    window_geom::set_window_title(conn, win, title);
    window_geom::set_wm_class(conn, win, "thanksos-desktop", "ThanksOSDesktopDialog");
    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[parent],
    );

    let mut surf = ShmSurface::new(conn);
    surf.ensure_size(conn, cw, ch);
    let pkeys = PhysicalKeys::from_connection(conn);
    let mut text_km = TextKeymap::from_connection(conn);
    let mut clipboard = ClipboardManager::new(conn).ok();
    let mut cursors = CursorManager::new(conn, screen_num, scale);
    let mut input = initial_path.to_string();
    let mut sel = TextFieldCursor::at_end(&input);
    let mut hover_btn: u8 = 0;
    let mut pressed_btn: u8 = 0;
    let mut mapped = false;
    let mut need_draw = true;
    let mut result: Option<String> = None;
    let t1 = sp(1, scale).max(1);

    'dlg: loop {
        let w = cw as i32;
        let h = ch as i32;
        let pad = sp(14, scale);
        let footer_h = sp(50, scale);
        let btn_w = text
            .measure_width(i18n::t(MsgKey::Ok), 11.5, scale, FontRole::UiBold)
            .max(text.measure_width(i18n::t(MsgKey::Cancel), 11.5, scale, FontRole::UiRegular))
            .saturating_add(sp(28, scale))
            .clamp(sp(88, scale), sp(132, scale));
        let btn_h = sp(30, scale);
        let btn_y = h - footer_h + (footer_h - btn_h) / 2;
        let cancel_r = Rect::new(w - pad - btn_w, btn_y, btn_w, btn_h);
        let ok_r = Rect::new(cancel_r.x - sp(8, scale) - btn_w, btn_y, btn_w, btn_h);
        let valid = !input.trim().is_empty();

        let ix = pad + sp(14, scale);
        let iw = w - pad * 2 - sp(28, scale);
        let iy = pad + sp(14, scale);
        let (a, _, lh) = text.line_metrics(12.5, scale, FontRole::UiBold);
        let inp_r = Rect::new(ix, iy + lh + sp(12, scale), iw, sp(34, scale));

        if need_draw {
            need_draw = false;
            surf.fill_rect(0, 0, w, h, tok.canvas);
            let card_h = (h - footer_h - pad * 2).max(sp(80, scale));
            draw_card(&mut surf, pad, pad, w - pad * 2, card_h, scale, tok);

            let el_lbl = text.elide_right(prompt_label, iw, 12.5, scale, FontRole::UiBold);
            surf.draw_text(text, ix, iy + a, ix + iw, &el_lbl, 12.5, scale, FontRole::UiBold, tok.text);

            draw_text_input_box_ex(
                &mut surf,
                text,
                inp_r,
                &input,
                "/path/to/theme.thanksos-theme.json",
                true,
                false,
                None,
                Some(&sel),
                11.5,
                tok,
                scale,
            );

            let (ha, _, _) = text.line_metrics(10.5, scale, FontRole::UiRegular);
            surf.draw_text(
                text,
                ix,
                inp_r.y + inp_r.h + sp(10, scale) + ha,
                ix + iw,
                i18n::tr("Press Enter or OK to confirm."),
                10.5,
                scale,
                FontRole::UiRegular,
                tok.muted,
            );

            surf.fill_rect(0, h - footer_h, w, footer_h, tok.sidebar);
            surf.fill_rect(0, h - footer_h, w, t1, tok.border);
            draw_pill_button(&mut surf, text, ok_r, i18n::t(MsgKey::Ok), tok, scale, hover_btn == 1, valid, valid, None, 0, h, false);
            draw_pill_button(&mut surf, text, cancel_r, i18n::t(MsgKey::Cancel), tok, scale, hover_btn == 2, false, true, None, 0, h, false);

            let _ = surf.present(conn, win, gc, depth);
            if !mapped {
                let _ = conn.map_window(win);
                let _ = surf.present(conn, win, gc, depth);
                mapped = true;
            }
            let _ = conn.flush();
        }

        while let Ok(Some(ev)) = conn.poll_for_event() {
            if crate::keytext::is_keymap_change(&ev) {
                text_km = TextKeymap::from_connection(conn);
                continue;
            }
            match ev {
                Event::Expose(ex) => {
                    if ex.window == win {
                        let _ = surf.present(conn, win, gc, depth);
                        let _ = conn.flush();
                    } else if ex.window == parent {
                        repaint_parent();
                    }
                }
                Event::ClientMessage(cm) if cm.window == win && cm.data.as_data32()[0] == wm_delete => {
                    break 'dlg;
                }
                Event::SelectionRequest(req) => {
                    if let Some(ref cm) = clipboard {
                        cm.handle_selection_request(conn, &req);
                    }
                }
                Event::MotionNotify(m) if m.event == win => {
                    let (mx, my) = (m.event_x as i32, m.event_y as i32);
                    if sel.dragging {
                        if (u16::from(m.state) & 256) == 0 {
                            sel.dragging = false;
                        } else {
                            let tx = inp_r.x + sp(10, scale);
                            let inner_w = (inp_r.w - sp(18, scale)).max(12);
                            let ci = text_input_char_from_x(text, &input, sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                            if sel.cursor != ci {
                                sel.drag_to(&input, ci);
                                need_draw = true;
                            }
                        }
                        continue;
                    }
                    let nh = if ok_r.contains(mx, my) { 1 } else if cancel_r.contains(mx, my) { 2 } else { 0 };
                    cursors.set(
                        conn,
                        win,
                        if inp_r.contains(mx, my) {
                            CursorKind::Text
                        } else if nh != 0 {
                            CursorKind::Pointer
                        } else {
                            CursorKind::Arrow
                        },
                    );
                    if nh != hover_btn {
                        hover_btn = nh;
                        need_draw = true;
                    }
                }
                Event::ButtonPress(b) if b.event == win && b.detail == 1 => {
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    let shift = (u16::from(b.state) & 1) != 0;
                    if inp_r.contains(mx, my) {
                        let tx = inp_r.x + sp(10, scale);
                        let inner_w = (inp_r.w - sp(18, scale)).max(12);
                        let ci = text_input_char_from_x(text, &input, sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                        sel.click_at(&input, ci, shift, std::time::Instant::now());
                        pressed_btn = 0;
                        need_draw = true;
                        continue;
                    }
                    pressed_btn = if ok_r.contains(mx, my) { 1 } else if cancel_r.contains(mx, my) { 2 } else { 0 };
                }
                Event::ButtonRelease(b) if b.event == win && b.detail == 1 => {
                    if sel.dragging {
                        let tx = inp_r.x + sp(10, scale);
                        let inner_w = (inp_r.w - sp(18, scale)).max(12);
                        let ci = text_input_char_from_x(text, &input, sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, b.event_x as i32, scale);
                        sel.drag_to(&input, ci);
                        sel.dragging = false;
                        need_draw = true;
                        continue;
                    }
                    let was = std::mem::take(&mut pressed_btn);
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    if was == 1 && ok_r.contains(mx, my) && valid {
                        result = Some(input.trim().to_string());
                        break 'dlg;
                    } else if was == 2 && cancel_r.contains(mx, my) {
                        break 'dlg;
                    }
                }
                Event::KeyPress(k) if k.event == win => {
                    let kc = k.detail;
                    let st_bits = u16::from(k.state);
                    let shift = (st_bits & 1) != 0;
                    let ctrl = (st_bits & 4) != 0;
                    let sym0 = pkeys.group0_keysym(kc);
                    if pkeys.is_keycode(kc, XK_ESCAPE) {
                        break 'dlg;
                    } else if pkeys.is_keycode(kc, XK_RETURN) || sym0 == XK_KP_ENTER {
                        if valid {
                            result = Some(input.trim().to_string());
                            break 'dlg;
                        }
                    } else if ctrl && (sym0 == u32::from(b'a') || sym0 == u32::from(b'A')) {
                        sel.select_all(&input);
                        need_draw = true;
                    } else if ctrl && (sym0 == u32::from(b'c') || sym0 == u32::from(b'C')) {
                        if let Some(ref mut cm) = clipboard {
                            let s = sel.selected_text(&input);
                            cm.set_text(conn, win, if s.is_empty() { input.clone() } else { s.to_string() });
                        }
                    } else if ctrl && (sym0 == u32::from(b'x') || sym0 == u32::from(b'X')) {
                        if let Some(cut) = sel.cut_selected(&mut input, 0) {
                            if let Some(ref mut cm) = clipboard {
                                cm.set_text(conn, win, cut);
                            }
                            need_draw = true;
                        }
                    } else if ctrl && (sym0 == u32::from(b'v') || sym0 == u32::from(b'V')) {
                        if let Some(ref mut cm) = clipboard {
                            if let Some(pasted) = cm.read_text(conn, win, false, Duration::from_millis(150)) {
                                if sel.insert_filtered(&mut input, &pasted, 512, |c| (!c.is_control()).then_some(c)) {
                                    need_draw = true;
                                }
                            }
                        }
                    } else if pkeys.is_keycode(kc, XK_LEFT) || sym0 == XK_KP_LEFT {
                        sel.move_left(&input, ctrl, shift);
                        need_draw = true;
                    } else if pkeys.is_keycode(kc, XK_RIGHT) || sym0 == XK_KP_RIGHT {
                        sel.move_right(&input, ctrl, shift);
                        need_draw = true;
                    } else if pkeys.is_keycode(kc, XK_HOME) || sym0 == XK_KP_HOME {
                        sel.move_home(shift);
                        need_draw = true;
                    } else if pkeys.is_keycode(kc, XK_END) || sym0 == XK_KP_END {
                        sel.move_end(&input, shift);
                        need_draw = true;
                    } else if sym0 == XK_BACKSPACE {
                        if sel.backspace(&mut input, ctrl, 0) {
                            need_draw = true;
                        }
                    } else if pkeys.is_keycode(kc, XK_DELETE) || sym0 == XK_KP_DELETE {
                        if sel.delete_forward(&mut input, ctrl, 0) {
                            need_draw = true;
                        }
                    } else if let Some(ch) = text_km.typed_char(kc, st_bits) {
                        let mut buf = [0u8; 4];
                        if sel.insert_filtered(&mut input, ch.encode_utf8(&mut buf), 512, |c| (!c.is_control()).then_some(c)) {
                            need_draw = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if need_draw {
            continue;
        }
        let xfd = conn.stream().as_raw_fd();
        let mut pfd = libc::pollfd {
            fd: xfd,
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe {
            libc::poll(&mut pfd, 1, 100);
        }
    }

    cursors.release(conn);
    surf.release(conn);
    let _ = conn.destroy_window(win);
    let _ = conn.free_gc(gc);
    let _ = conn.flush();
    result
}

#[allow(clippy::too_many_arguments)]
fn pick_theme_import_path(
    conn: &RustConnection,
    screen_num: usize,
    parent: Window,
    text: &mut TextEngine,
    scale: f32,
    tok: &ModernTokens,
    repaint_parent: &mut dyn FnMut(),
) -> Option<PathBuf> {
    if is_external_spawn_blocked() {
        return None;
    }
    let start_dir = paths::home_dir();
    let mut cmd = Command::new("thanksos-filedialog");
    cmd.args([
        "--open",
        "--json",
        "--title",
        i18n::tr("Import THANKSOS Theme"),
        "--dir",
        &start_dir.to_string_lossy(),
        "--filter",
        "THANKSOS Theme (*.thanksos-theme.json)|*.thanksos-theme.json;*.json",
    ]);
    match cmd.stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(out) => {
            if !out.status.success() {
                return None;
            }
            parse_filedialog_json_path(&out.stdout).map(PathBuf::from)
        }
        Err(_) => {
            let init = start_dir.join("theme.thanksos-theme.json").to_string_lossy().into_owned();
            show_path_input_dialog(
                conn,
                screen_num,
                parent,
                text,
                scale,
                i18n::tr("Import Theme"),
                i18n::tr("Enter path to .thanksos-theme.json file"),
                &init,
                tok,
                repaint_parent,
            )
            .map(PathBuf::from)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pick_theme_export_path(
    conn: &RustConnection,
    screen_num: usize,
    parent: Window,
    text: &mut TextEngine,
    scale: f32,
    theme_id: &str,
    tok: &ModernTokens,
    repaint_parent: &mut dyn FnMut(),
) -> Option<PathBuf> {
    if is_external_spawn_blocked() {
        return None;
    }
    let start_dir = paths::home_dir();
    let def_name = format!(
        "{}{}",
        if theme_id.is_empty() { "custom-theme" } else { theme_id },
        themes_gallery::THEME_FILE_EXT
    );
    let ensure_ext = |raw: &str| -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let s = if trimmed.ends_with(themes_gallery::THEME_FILE_EXT) {
            trimmed.to_string()
        } else {
            format!("{trimmed}{}", themes_gallery::THEME_FILE_EXT)
        };
        Some(PathBuf::from(s))
    };
    let mut cmd = Command::new("thanksos-filedialog");
    cmd.args([
        "--save",
        "--json",
        "--title",
        i18n::tr("Export THANKSOS Theme"),
        "--dir",
        &start_dir.to_string_lossy(),
        "--name",
        &def_name,
        "--filter",
        "THANKSOS Theme (*.thanksos-theme.json)|*.thanksos-theme.json",
    ]);
    match cmd.stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(out) => {
            if !out.status.success() {
                return None;
            }
            let picked = parse_filedialog_json_path(&out.stdout)?;
            ensure_ext(&picked)
        }
        Err(_) => {
            let init = start_dir.join(&def_name).to_string_lossy().into_owned();
            show_path_input_dialog(
                conn,
                screen_num,
                parent,
                text,
                scale,
                i18n::tr("Export Theme"),
                i18n::tr("Save .thanksos-theme.json file to"),
                &init,
                tok,
                repaint_parent,
            )
            .and_then(|s| ensure_ext(&s))
        }
    }
}

// ---------------------------------------------------------------------------
// Public Interactive Window Entry Points + Deterministic Screenshot Helper
// ---------------------------------------------------------------------------

fn write_surface_png(surf: &ShmSurface, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let w = surf.width();
    let h = surf.height();
    let file = File::create(out_path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    let src = surf.pixels();
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for (s, d) in src.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
    writer.write_image_data(&rgba).map_err(|e| e.to_string())
}

/// Render an offscreen deterministic screenshot of any `Personalization` tab (`0..5`) to `out_path`.
#[cfg(test)]
fn save_offscreen_tab_png(
    text: &mut TextEngine,
    st: &PersonalizeState,
    scale: f32,
    tab: usize,
    out_path: &Path,
) -> Result<(), String> {
    let w = sp(STUDIO_W_LPX, scale) as u32;
    let h = sp(STUDIO_H_LPX, scale) as u32;
    let mut surf = ShmSurface::new_offscreen(w, h);
    let mut thumbs = HashMap::new();
    let _ = render_personalize_frame(&mut surf, text, st, &mut thumbs, scale, 0, tab, None, None);
    write_surface_png(&surf, out_path)
}

/// Render a deterministic screenshot of the `Personalization` dialog to `out_path`.
pub fn save_personalize_png(
    conn: &RustConnection,
    text: &mut TextEngine,
    st: &PersonalizeState,
    scale: f32,
    out_path: &Path,
) -> Result<(), String> {
    let w = sp(STUDIO_W_LPX, scale) as u32;
    let h = sp(STUDIO_H_LPX, scale) as u32;
    let mut surf = ShmSurface::new(conn);
    surf.ensure_size(conn, w, h);
    let mut thumbs = HashMap::new();
    let _ = render_personalize_frame(&mut surf, text, st, &mut thumbs, scale, 0, 0, None, None);
    let res = write_surface_png(&surf, out_path);
    surf.release(conn);
    res
}

/// Applies a click on a plain setting control (pills, swatches, toggles) to `st`, writing its
/// config key at once. Returns `Some(desktop_changed)` when handled, `None` for controls that open
/// a dialog, a dropdown, another app, or switch tabs.
fn apply_setting_hit(st: &mut PersonalizeState, hid: HitId) -> Option<bool> {
    if !matches!(hid, HitId::CustomThemeDelete(_)) {
        st.clear_delete_arm();
    }
    if !matches!(
        hid,
        HitId::ThemeCard(_)
            | HitId::ThemesSaveCurrent
            | HitId::CustomThemeCard(_)
            | HitId::CustomThemeDelete(_)
    ) {
        st.clear_status();
    }
    let desktop_changed = match hid {
        HitId::ThemeFilter(filter) => {
            st.set_theme_filter(filter);
            false
        }
        HitId::ThemeCard(idx) => {
            let preset = all_themes().get(idx)?;
            if let Err(e) = st.apply_theme_preset(preset) {
                st.set_error_status(format!("{}: {e}", i18n::tr("Apply failed")));
                false
            } else {
                true
            }
        }
        HitId::ThemesSaveCurrent => {
            if let Err(e) = st.save_current_as_custom() {
                st.set_error_status(format!("{}: {e}", i18n::tr("Save failed")));
            }
            false
        }
        HitId::CustomThemeCard(idx) => {
            let custom = st.user_themes.get(idx)?.clone();
            if let Err(e) = st.apply_custom_theme(&custom) {
                st.set_error_status(format!("{}: {e}", i18n::tr("Apply failed")));
                false
            } else {
                true
            }
        }
        HitId::CustomThemeDelete(idx) => {
            if let Err(e) = st.click_delete_custom_theme(idx) {
                st.set_error_status(format!("{}: {e}", i18n::tr("Delete failed")));
            }
            false
        }
        HitId::BgSwatch(idx) => {
            st.set_bg_color(BG_COLORS.get(idx)?);
            true
        }
        HitId::PictureThumb(idx) => {
            let p = st.avail_pictures.get(idx)?.clone();
            st.set_picture(&p.to_string_lossy());
            true
        }
        HitId::HueShift(idx) => {
            st.set_hue_shift(HUE_SHIFT_MODES.get(idx)?.0);
            true
        }
        HitId::SlideShuffle => {
            st.set_slide_shuffle(!st.slide_shuffle);
            true
        }
        HitId::BgMode(idx) => {
            st.set_wp_mode(WP_MODES.get(idx)?.0);
            true
        }
        HitId::LivePreset(idx) => {
            st.set_live_mode(LIVE_PRESETS.get(idx)?.0);
            true
        }
        HitId::LiveSpeed(idx) => {
            st.set_live_speed(LIVE_SPEEDS.get(idx)?.0);
            true
        }
        HitId::LiveColor(idx) => {
            st.set_live_color(LIVE_COLORS.get(idx)?.0);
            true
        }
        HitId::LiveFps(idx) => {
            st.choose_preset_live_fps(LIVE_FPS_CAPS.get(idx)?.0);
            true
        }
        HitId::LiveFpsSync => {
            st.choose_preset_live_fps(st.monitor_hz);
            true
        }
        HitId::LiveFpsCustom | HitId::LiveFpsField => {
            if st.fps_edit.is_none() {
                st.open_custom_live_fps();
            }
            false
        }
        HitId::LiveFpsDec | HitId::LiveFpsInc => {
            st.step_live_fps(if hid == HitId::LiveFpsInc { 1 } else { -1 });
            true
        }
        HitId::PauseCovered => {
            st.set_pause_on_covered(!st.pause_on_covered);
            true
        }
        HitId::PauseBattery => {
            st.set_pause_on_battery(!st.pause_on_battery);
            true
        }
        HitId::PauseInGames => {
            st.set_pause_in_games(!st.pause_in_games);
            true
        }
        HitId::SolarDisplay(idx) => {
            match idx {
                0 => st.set_solar_display(true, true),
                1 => st.set_solar_display(false, true),
                2 => st.set_solar_display(true, false),
                _ => st.set_solar_display(false, false),
            }
            true
        }
        HitId::ScreensaverMinutes(idx) => {
            st.set_screensaver_minutes(SCREENSAVER_MINUTES.get(idx)?.0);
            true
        }
        HitId::ScreensaverPreview => {
            st.preview_screensaver();
            false
        }
        HitId::ColorMode(idx) => {
            st.set_color_mode(idx);
            true
        }
        HitId::ShellMode(idx) => {
            st.set_shell_mode(if idx == 0 { ThemeMode::Light } else { ThemeMode::Dark });
            true
        }
        HitId::AppsMode(idx) => {
            st.set_apps_mode(if idx == 0 { ThemeMode::Light } else { ThemeMode::Dark });
            true
        }
        HitId::PaletteTarget(tgt) => {
            st.set_palette_target(tgt);
            false
        }
        HitId::PaletteSwatch(idx) => {
            st.pick_palette_color(Some(PALETTE_SWATCHES.get(idx)?));
            true
        }
        HitId::PaletteFollow => {
            st.pick_palette_color(Some("follow"));
            true
        }
        HitId::PaletteReset => {
            st.pick_palette_color(None);
            true
        }
        HitId::UiStyle(idx) => {
            st.set_ui_style(SHELL_UI_STYLES.get(idx).map_or(UiStyle::Classic, |(s, _)| *s));
            true
        }
        HitId::CornerSize(idx) => {
            st.set_corner_radius(CORNER_SIZES.get(idx)?.0);
            false
        }
        HitId::StartLayout(idx) => {
            st.set_startmenu_layout(START_MENU_LAYOUTS.get(idx)?.0);
            false
        }
        HitId::AccentOnBars => {
            st.set_accent_on_bars(!st.accent_on_bars());
            false
        }
        HitId::ButtonsLeft => {
            st.set_buttons_left(st.frames_button_side != "left");
            false
        }
        HitId::ButtonStyle(idx) => {
            st.set_button_style(BUTTON_STYLES.get(idx)?.0);
            false
        }
        HitId::WindowPhysics(idx) => {
            st.set_window_physics(WINDOW_PHYSICS_MODES.get(idx)?.0);
            false
        }
        HitId::TaskbarStyle(idx) => {
            st.set_taskbar_style(if idx == 0 { "classic" } else { "modern" });
            false
        }
        HitId::TaskbarAlign(idx) => {
            st.set_taskbar_alignment(TASKBAR_ALIGNMENTS.get(idx)?.0);
            false
        }
        HitId::ShowIcons => {
            st.set_show_icons(!st.show_icons);
            true
        }
        HitId::AutoArrange => {
            st.set_auto_arrange(!st.auto_arrange);
            true
        }
        HitId::AlignGrid => {
            st.set_align_to_grid(!st.align_to_grid);
            true
        }
        HitId::FolderStyle(idx) => {
            st.set_folder_style(FOLDER_STYLES.get(idx)?.0);
            true
        }
        _ => return None,
    };
    Some(desktop_changed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreatorAction {
    Redraw,
    Close,
    SavedAndApplied,
    Export,
}

fn apply_creator_hit(
    st: &mut PersonalizeState,
    cr: &mut ThemeCreatorState,
    hid: HitId,
) -> Option<CreatorAction> {
    match hid {
        HitId::CreatorCancel => Some(CreatorAction::Close),
        HitId::CreatorNameField => {
            cr.focus_name();
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorHexField => {
            cr.focus_hex();
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorMode(idx) => {
            cr.set_dark_mode(idx == 0);
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorCorners(idx) => {
            cr.set_rounded_corners(idx == 0);
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorColorSlot(idx) => {
            let slot = *CreatorColorSlot::ALL.get(idx)?;
            cr.select_slot(slot);
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorSwatch(idx) => {
            let hex = *cr.slot_swatches().get(idx)?;
            cr.set_slot_hex(cr.active_color_slot, hex);
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorWpSolid(idx) => {
            let hex = CREATOR_SOLID_COLORS.get(idx)?;
            cr.set_solid_color(hex);
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorAutoFixInk => {
            cr.auto_fix_ink();
            Some(CreatorAction::Redraw)
        }
        HitId::CreatorSaveApply => {
            cr.refresh_slug();
            match st.save_and_apply_custom_theme(cr.theme.clone(), cr.editing_id.as_deref()) {
                Ok(_) => Some(CreatorAction::SavedAndApplied),
                Err(e) => {
                    cr.status_msg = e;
                    cr.is_error = true;
                    Some(CreatorAction::Redraw)
                }
            }
        }
        HitId::CreatorExport => Some(CreatorAction::Export),
        _ => None,
    }
}

/// Callback events emitted by [`show_personalize_dialog`] to the hosting desktop window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalizeEvent {
    /// Desktop wallpaper, icon size/flags, or theme changed on disk -> reload & repaint live.
    DesktopChanged,
    /// Parent desktop window received an `Expose` event while the dialog was open -> re-present.
    RepaintParent,
}

/// Open the built-in `Personalization` dialog inside `thanksos-desktop-rs`.
#[allow(clippy::too_many_arguments)]
pub fn show_personalize_dialog(
    conn: &RustConnection,
    screen_num: usize,
    parent: Option<Window>,
    text: &mut TextEngine,
    scale: f32,
    on_event: &mut dyn FnMut(PersonalizeEvent, &mut TextEngine),
) {
    let mut st = PersonalizeState::load();
    st.capture_session_snapshot();
    let screen = &conn.setup().roots[screen_num];
    let w_req = sp(STUDIO_W_LPX, scale) as u32;
    let h_req = sp(STUDIO_H_LPX, scale) as u32;
    let min_w = sp(STUDIO_MIN_W_LPX, scale) as u32;
    let min_h = sp(STUDIO_MIN_H_LPX, scale) as u32;
    let cx = (screen.width_in_pixels as i32 - w_req as i32) / 2;
    let cy = (screen.height_in_pixels as i32 - h_req as i32) / 2;
    let (x, y, mut cw, mut ch) =
        window_geom::clamp_client_to_workarea(conn, screen_num, cx, cy, w_req, h_req, min_w, min_h);

    let Ok(zfw) = window_geom::create_zero_flicker_window(
        conn,
        screen_num,
        x,
        y,
        cw,
        ch,
        min_w,
        min_h,
        None,
        EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY,
    ) else {
        return;
    };
    let win = zfw.window;
    let gc = zfw.gc;
    let depth = zfw.depth;
    let wm_delete = zfw.wm_delete_window;
    window_geom::set_window_title(conn, win, i18n::t(MsgKey::Personalize));
    window_geom::set_wm_class(conn, win, PERSONALIZE_WM_INSTANCE, "ThanksOSDesktopPersonalize");
    set_personalize_icon(conn, win);
    // Follow refresh-rate switches (even at the same size) for the `Sync (<Hz>)` pill.
    let _ = x11rb::protocol::randr::ConnectionExt::randr_select_input(
        conn,
        win,
        x11rb::protocol::randr::NotifyMask::SCREEN_CHANGE | x11rb::protocol::randr::NotifyMask::CRTC_CHANGE,
    );
    if let Some(p) = parent {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_TRANSIENT_FOR,
            AtomEnum::WINDOW,
            &[p],
        );
    }

    let mut surf = ShmSurface::new(conn);
    surf.ensure_size(conn, cw, ch);
    let mut cursors = CursorManager::new(conn, screen_num, scale);
    let pkeys = PhysicalKeys::from_connection(conn);
    crate::keytext::announce_xkb(conn);
    let mut text_km = TextKeymap::from_connection(conn);
    let mut wheel = WheelCoalescer::new();
    let mut thumbs: HashMap<PathBuf, Option<IconPixmap>> = HashMap::new();

    let mut scroll_y: i32 = 0;
    let mut tab: usize = 0;
    let mut hover: Option<HitId> = None;
    let mut pressed_hit: Option<HitId> = None;
    let mut pressed_sb_track = false;
    let mut open_dd: Option<OpenDropdown> = None;
    let mut creator: Option<ThemeCreatorState> = None;
    let mut last_render = RenderOut {
        hits: Vec::new(),
        content_h: ch as i32,
        scroll_view_h: ch as i32,
        sb_track: None,
        sb_thumb: None,
    };
    let mut dragging_sb: Option<(i32, i32)> = None;
    let mut dragging_text_field: Option<(HitId, Rect)> = None;
    let mut clipboard = ClipboardManager::new(conn).ok();
    let mut mapped = false;
    let mut need_draw = true;
    let mut display_changed = false;
    let locale_path = i18n::locale_file();
    let mut locale_mtime = fs::metadata(&locale_path).and_then(|m| m.modified()).ok();
    let mut last_locale_check = std::time::Instant::now();

    'dlg: loop {
        if st.expire_delete_arm() {
            need_draw = true;
        }
        // One re-read per burst of RandR events (a mode switch sends several).
        if std::mem::take(&mut display_changed) {
            let hz = crate::clamp_live_fps(crate::default_live_fps() as i64);
            if hz != st.monitor_hz {
                st.monitor_hz = hz;
                need_draw = true;
            }
        }
        if last_locale_check.elapsed() >= Duration::from_secs(1) {
            last_locale_check = std::time::Instant::now();
            let cur_mtime = fs::metadata(&locale_path).and_then(|m| m.modified()).ok();
            if cur_mtime != locale_mtime {
                locale_mtime = cur_mtime;
                let _ = i18n::reload_active_locale();
                window_geom::set_window_title(conn, win, i18n::t(MsgKey::Personalize));
                need_draw = true;
            }
        }
        let active_view_h = last_render.scroll_view_h.max(1);
        let max_scroll = (last_render.content_h - active_view_h).max(0);
        if let Some(ref mut cr) = creator {
            cr.scroll_y = cr.scroll_y.clamp(0, max_scroll);
        } else {
            scroll_y = scroll_y.clamp(0, max_scroll);
        }

        if need_draw {
            need_draw = false;
            surf.ensure_size(conn, cw, ch);
            last_render = render_personalize_frame_full(
                &mut surf,
                text,
                &st,
                &mut thumbs,
                scale,
                scroll_y,
                tab,
                hover,
                pressed_hit,
                open_dd.as_ref(),
                creator.as_ref(),
            );
            let clamped_max = (last_render.content_h - last_render.scroll_view_h.max(1)).max(0);
            if let Some(ref mut cr) = creator {
                cr.scroll_y = cr.scroll_y.clamp(0, clamped_max);
            } else {
                scroll_y = scroll_y.clamp(0, clamped_max);
            }
            let _ = surf.present(conn, win, gc, depth);
            if !mapped {
                let _ = conn.map_window(win);
                let _ = surf.present(conn, win, gc, depth);
                mapped = true;
            }
            let _ = conn.flush();
        }

        let mut pending_motion: Option<(i32, i32)> = None;
        while let Ok(Some(ev)) = conn.poll_for_event() {
            if crate::keytext::is_keymap_change(&ev) {
                text_km = TextKeymap::from_connection(conn);
                continue;
            }
            match ev {
                Event::Expose(ex) => {
                    if ex.window == win {
                        let _ = surf.present(conn, win, gc, depth);
                        let _ = conn.flush();
                    } else if parent == Some(ex.window) {
                        on_event(PersonalizeEvent::RepaintParent, text);
                    }
                }
                Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => {
                    display_changed = true;
                }
                Event::ConfigureNotify(cfg) if cfg.window == win => {
                    let nw = (cfg.width as u32).max(1);
                    let nh = (cfg.height as u32).max(1);
                    if nw != cw || nh != ch {
                        cw = nw;
                        ch = nh;
                        open_dd = None;
                        pressed_hit = None;
                        pressed_sb_track = false;
                        need_draw = true;
                    }
                }
                Event::ClientMessage(cm) if cm.window == win && cm.data.as_data32()[0] == wm_delete => {
                    break 'dlg;
                }
                Event::SelectionRequest(req) => {
                    if let Some(ref cm) = clipboard {
                        cm.handle_selection_request(conn, &req);
                    }
                }
                Event::MotionNotify(m) if m.event == win => {
                    pending_motion = Some((m.event_x as i32, m.event_y as i32));
                }
                Event::ButtonPress(b) if b.event == win => {
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    if let Some(dir) = WheelCoalescer::dir_from_button(b.detail) {
                        let _ = &mut wheel;
                        open_dd = None;
                        // dir > 0 = wheel UP (Button 4) -> scroll up (-step);
                        // dir < 0 = wheel DOWN (Button 5) -> scroll down (+step).
                        // Process every event so system 3x scroll bursts (thanksos-scroll) apply at full 3x speed.
                        let step = sp(38, scale);
                        let max_s = (last_render.content_h - last_render.scroll_view_h.max(1)).max(0);
                        let delta = if dir > 0 { -step } else { step };
                        if let Some(ref mut cr) = creator {
                            cr.scroll_y = (cr.scroll_y + delta).clamp(0, max_s);
                        } else {
                            scroll_y = (scroll_y + delta).clamp(0, max_s);
                        }
                        need_draw = true;
                    } else if b.detail == 1 {
                        let cur_s = creator.as_ref().map_or(scroll_y, |cr| cr.scroll_y);
                        if let Some(thumb) = last_render.sb_thumb {
                            if thumb.contains(mx, my) {
                                dragging_sb = Some((my, cur_s));
                                pressed_hit = None;
                                pressed_sb_track = false;
                                continue;
                            }
                        }
                        if let Some(track) = last_render.sb_track {
                            if track.contains(mx, my) {
                                let max_s = (last_render.content_h - last_render.scroll_view_h.max(1)).max(0);
                                let frac = ((my - track.y) as f32 / track.h.max(1) as f32).clamp(0.0, 1.0);
                                let next_s = (frac * max_s as f32).round() as i32;
                                if let Some(ref mut cr) = creator {
                                    cr.scroll_y = next_s;
                                } else {
                                    scroll_y = next_s;
                                }
                                pressed_hit = None;
                                pressed_sb_track = true;
                                need_draw = true;
                                continue;
                            }
                        }
                        let hit_pair = last_render
                            .hits
                            .iter()
                            .rev()
                            .find(|(_, r)| r.contains(mx, my))
                            .map(|(id, r)| (*id, *r));
                        let shift = (u16::from(b.state) & 1) != 0;
                        if let Some((HitId::CreatorNameField, r)) = hit_pair {
                            if let Some(ref mut cr) = creator {
                                cr.focused_field = Some(CreatorTextField::Name);
                                let tx = r.x + sp(10, scale);
                                let inner_w = (r.w - sp(18, scale)).max(12);
                                let ci = text_input_char_from_x(text, &cr.theme.name, cr.name_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                                cr.name_sel.click_at(&cr.theme.name, ci, shift, std::time::Instant::now());
                                dragging_text_field = cr.name_sel.dragging.then_some((HitId::CreatorNameField, r));
                                pressed_hit = None;
                                pressed_sb_track = false;
                                cursors.set(conn, win, CursorKind::Text);
                                need_draw = true;
                                continue;
                            }
                        } else if let Some((HitId::CreatorHexField, r)) = hit_pair {
                            if let Some(ref mut cr) = creator {
                                if !matches!(
                                    cr.focused_field,
                                    Some(CreatorTextField::CanvasHex | CreatorTextField::CardHex | CreatorTextField::AccentHex)
                                ) {
                                    cr.focus_hex();
                                }
                                let tx = r.x + sp(10, scale) + sp(12, scale) + sp(7, scale);
                                let inner_w = (r.x + r.w - sp(8, scale) - tx).max(12);
                                let ci = text_input_char_from_x(text, &cr.hex_buf, cr.hex_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                                cr.hex_sel.click_at(&cr.hex_buf, ci, shift, std::time::Instant::now());
                                dragging_text_field = cr.hex_sel.dragging.then_some((HitId::CreatorHexField, r));
                                pressed_hit = None;
                                pressed_sb_track = false;
                                cursors.set(conn, win, CursorKind::Text);
                                need_draw = true;
                                continue;
                            }
                        } else if let Some((HitId::LiveFpsField, r)) = hit_pair {
                            if creator.is_none() && open_dd.is_none() {
                                if st.fps_edit.is_none() {
                                    st.open_custom_live_fps();
                                }
                                if let Some(ref buf) = st.fps_edit {
                                    let tx = fps_field_text_origin(text, buf, r, true, scale);
                                    let inner_w = (r.x + r.w - sp(4, scale) - tx).max(12);
                                    let ci = text_input_char_from_x(text, buf, st.fps_sel.cursor, 11.5, FontRole::UiBold, tx, inner_w, mx, scale);
                                    st.fps_sel.click_at(buf, ci, shift, std::time::Instant::now());
                                    dragging_text_field = st.fps_sel.dragging.then_some((HitId::LiveFpsField, r));
                                }
                                pressed_hit = None;
                                pressed_sb_track = false;
                                cursors.set(conn, win, CursorKind::Text);
                                need_draw = true;
                                continue;
                            }
                        }
                        let hit_id = hit_pair.map(|(id, _)| id);
                        pressed_hit = hit_id;
                        pressed_sb_track = false;
                        if hit_id.is_some() {
                            need_draw = true;
                        }
                    }
                }
                Event::ButtonRelease(b) if b.event == win && b.detail == 1 => {
                    if let Some((df_hit, df_r)) = dragging_text_field.take() {
                        let mx = b.event_x as i32;
                        match df_hit {
                            HitId::CreatorNameField => {
                                if let Some(ref mut cr) = creator {
                                    let tx = df_r.x + sp(10, scale);
                                    let inner_w = (df_r.w - sp(18, scale)).max(12);
                                    let ci = text_input_char_from_x(text, &cr.theme.name, cr.name_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                                    cr.name_sel.drag_to(&cr.theme.name, ci);
                                    cr.name_sel.dragging = false;
                                }
                            }
                            HitId::CreatorHexField => {
                                if let Some(ref mut cr) = creator {
                                    let tx = df_r.x + sp(10, scale) + sp(12, scale) + sp(7, scale);
                                    let inner_w = (df_r.x + df_r.w - sp(8, scale) - tx).max(12);
                                    let ci = text_input_char_from_x(text, &cr.hex_buf, cr.hex_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                                    cr.hex_sel.drag_to(&cr.hex_buf, ci);
                                    cr.hex_sel.dragging = false;
                                }
                            }
                            HitId::LiveFpsField => {
                                if let Some(ref buf) = st.fps_edit {
                                    let tx = fps_field_text_origin(text, buf, df_r, true, scale);
                                    let inner_w = (df_r.x + df_r.w - sp(4, scale) - tx).max(12);
                                    let ci = text_input_char_from_x(text, buf, st.fps_sel.cursor, 11.5, FontRole::UiBold, tx, inner_w, mx, scale);
                                    st.fps_sel.drag_to(buf, ci);
                                }
                                st.fps_sel.dragging = false;
                            }
                            _ => {}
                        }
                        need_draw = true;
                        continue;
                    }
                    let was_sb_track = std::mem::take(&mut pressed_sb_track);
                    let was_pressed = pressed_hit.take();
                    if dragging_sb.take().is_some() || was_sb_track {
                        if was_pressed.is_some() {
                            need_draw = true;
                        }
                        continue;
                    }
                    let (mx, my) = (b.event_x as i32, b.event_y as i32);
                    // Search hits in reverse so popup overlay options win over underlying widgets!
                    let hit = last_render
                        .hits
                        .iter()
                        .rev()
                        .find(|(_, r)| r.contains(mx, my))
                        .map(|(id, r)| (*id, *r));

                    if open_dd.is_some() {
                        match hit {
                            Some((HitId::PopupOption(kind, idx), _))
                                if was_pressed == Some(HitId::PopupOption(kind, idx)) =>
                            {
                                open_dd = None;
                                st.clear_status();
                                match kind {
                                    DropdownKind::WpStyle => {
                                        if let Some((k, _)) = WP_STYLES.get(idx) {
                                            st.set_wp_style(k);
                                            on_event(PersonalizeEvent::DesktopChanged, text);
                                        }
                                    }
                                    DropdownKind::SlideInterval => {
                                        if let Some((m, _)) = SLIDE_INTERVALS.get(idx) {
                                            st.set_slide_interval(*m);
                                            on_event(PersonalizeEvent::DesktopChanged, text);
                                        }
                                    }
                                    DropdownKind::IconSize => {
                                        if let Some((px, _)) = ICON_SIZES.get(idx) {
                                            st.set_icon_size(*px);
                                            on_event(PersonalizeEvent::DesktopChanged, text);
                                        }
                                    }
                                    DropdownKind::ScreensaverScene => {
                                        if let Some((k, _)) = SCREENSAVER_SCENES.get(idx) {
                                            st.set_screensaver_scene(k);
                                            on_event(PersonalizeEvent::DesktopChanged, text);
                                        }
                                    }
                                }
                                need_draw = true;
                                continue;
                            }
                            _ => {
                                open_dd = None;
                                need_draw = true;
                                continue;
                            }
                        }
                    }

                    // Clicking anywhere outside the custom FPS field commits what was typed.
                    if st.fps_edit.is_some()
                        && !matches!(
                            hit,
                            Some((HitId::LiveFpsField | HitId::LiveFpsDec | HitId::LiveFpsInc, _))
                        )
                    {
                        if st.commit_fps_edit() {
                            on_event(PersonalizeEvent::DesktopChanged, text);
                        }
                        need_draw = true;
                    }

                    let Some((hid, hrect)) = hit else {
                        if st.clear_delete_arm() {
                            need_draw = true;
                        }
                        if let Some(ref mut cr) = creator {
                            cr.focused_field = None;
                            need_draw = true;
                        }
                        if was_pressed.is_some() {
                            need_draw = true;
                        }
                        continue;
                    };

                    // Press-drag-release safety: only fire when release matches the exact pressed target.
                    if was_pressed != Some(hid) {
                        if was_pressed.is_some() {
                            need_draw = true;
                        }
                        continue;
                    }

                    if let Some(ref mut cr) = creator {
                        if !matches!(hid, HitId::CreatorNameField | HitId::CreatorHexField) {
                            cr.focused_field = None;
                        }
                        if let Some(act) = apply_creator_hit(&mut st, cr, hid) {
                            match act {
                                CreatorAction::Redraw => {}
                                CreatorAction::Close => {
                                    creator = None;
                                    hover = None;
                                }
                                CreatorAction::SavedAndApplied => {
                                    creator = None;
                                    hover = None;
                                    on_event(PersonalizeEvent::DesktopChanged, text);
                                }
                                CreatorAction::Export => {
                                    cr.refresh_slug();
                                    if let Err(e) = themes_gallery::validate_custom_theme(&cr.theme) {
                                        cr.status_msg = e;
                                        cr.is_error = true;
                                    } else {
                                        let tok = resolve_studio_tokens(&st);
                                        let mut repaint = || {
                                            let _ = surf.present(conn, win, gc, depth);
                                            let _ = conn.flush();
                                        };
                                        if let Some(dst) = pick_theme_export_path(
                                            conn,
                                            screen_num,
                                            win,
                                            text,
                                            scale,
                                            &cr.theme.id,
                                            &tok,
                                            &mut repaint,
                                        ) {
                                            if let Err(e) = cr.export_to_path(&dst) {
                                                cr.status_msg = e;
                                                cr.is_error = true;
                                            }
                                        }
                                    }
                                }
                            }
                            need_draw = true;
                        }
                        continue;
                    }
                    if let Some(changed) = apply_setting_hit(&mut st, hid) {
                        if matches!(hid, HitId::ThemeFilter(_) | HitId::BgMode(_)) {
                            scroll_y = 0;
                        }
                        if changed {
                            on_event(PersonalizeEvent::DesktopChanged, text);
                        }
                        need_draw = true;
                        continue;
                    }
                    st.clear_delete_arm();
                    match hid {
                        HitId::CloseBtn => break 'dlg,
                        HitId::RevertBtn => {
                            match st.revert_session() {
                                Ok(true) => on_event(PersonalizeEvent::DesktopChanged, text),
                                Ok(false) => {}
                                Err(e) => st.set_error_status(format!("{}: {e}", i18n::tr("Revert failed"))),
                            }
                            need_draw = true;
                        }
                        HitId::ThemesCreateOpen => {
                            st.clear_status();
                            creator = Some(ThemeCreatorState::from_current(&st));
                            hover = None;
                            need_draw = true;
                        }
                        HitId::CustomThemeEdit(idx) => {
                            if let Some(ct) = st.user_themes.get(idx).cloned() {
                                st.clear_status();
                                creator = Some(ThemeCreatorState::from_custom(&ct, &st));
                                hover = None;
                                need_draw = true;
                            }
                        }
                        HitId::CustomThemeExport(idx) => {
                            if let Some(ct) = st.user_themes.get(idx).cloned() {
                                let tok = resolve_studio_tokens(&st);
                                let mut repaint = || {
                                    let _ = surf.present(conn, win, gc, depth);
                                    let _ = conn.flush();
                                };
                                if let Some(dst) = pick_theme_export_path(
                                    conn,
                                    screen_num,
                                    win,
                                    text,
                                    scale,
                                    &ct.id,
                                    &tok,
                                    &mut repaint,
                                ) {
                                    match themes_gallery::export_theme_file(&ct, &dst) {
                                        Ok(()) => st.set_status(
                                            i18n::tr("Exported to {path}")
                                                .replace("{path}", &dst.display().to_string()),
                                        ),
                                        Err(e) => {
                                            st.set_error_status(format!("{}: {e}", i18n::tr("Export failed")))
                                        }
                                    }
                                    need_draw = true;
                                }
                            }
                        }
                        HitId::ThemesImport => {
                            let tok = resolve_studio_tokens(&st);
                            let mut repaint = || {
                                let _ = surf.present(conn, win, gc, depth);
                                let _ = conn.flush();
                            };
                            if let Some(src) =
                                pick_theme_import_path(conn, screen_num, win, text, scale, &tok, &mut repaint)
                            {
                                match st.import_and_apply_theme_file(&src) {
                                    Ok(_) => on_event(PersonalizeEvent::DesktopChanged, text),
                                    Err(e) => {
                                        st.set_error_status(format!("{}: {e}", i18n::tr("Import failed")))
                                    }
                                }
                                need_draw = true;
                            }
                        }
                        HitId::Tab(idx) => {
                            if idx != tab {
                                tab = idx;
                                scroll_y = 0;
                                hover = None;
                                st.clear_status();
                            }
                            need_draw = true;
                        }
                        HitId::Dropdown(kind) => {
                            let (opts, sel) = match kind {
                                DropdownKind::WpStyle => (
                                    WP_STYLES.iter().map(|(_, l)| i18n::tr(l).to_string()).collect(),
                                    WP_STYLES
                                        .iter()
                                        .position(|(k, _)| *k == st.wp_style.as_str())
                                        .unwrap_or(0),
                                ),
                                DropdownKind::SlideInterval => (
                                    SLIDE_INTERVALS.iter().map(|(_, l)| i18n::tr(l).to_string()).collect(),
                                    SLIDE_INTERVALS
                                        .iter()
                                        .position(|(m, _)| *m == st.slide_interval_min)
                                        .unwrap_or(2),
                                ),
                                DropdownKind::IconSize => (
                                    ICON_SIZES.iter().map(|(_, l)| i18n::tr(l).to_string()).collect(),
                                    ICON_SIZES
                                        .iter()
                                        .position(|(px, _)| *px == st.icon_size)
                                        .unwrap_or(1),
                                ),
                                DropdownKind::ScreensaverScene => (
                                    SCREENSAVER_SCENES
                                        .iter()
                                        .map(|(_, l)| tr_personalize(l).to_string())
                                        .collect(),
                                    SCREENSAVER_SCENES
                                        .iter()
                                        .position(|(k, _)| *k == st.screensaver_scene.as_str())
                                        .unwrap_or(0),
                                ),
                            };
                            open_dd = Some(OpenDropdown {
                                kind,
                                anchor: hrect,
                                options: opts,
                                selected: sel,
                            });
                            need_draw = true;
                        }
                        HitId::PopupOption(_, _) => {}
                        HitId::BgCustomColor => {
                            let tok = resolve_studio_tokens(&st);
                            let mut repaint = || {
                                let _ = surf.present(conn, win, gc, depth);
                                let _ = conn.flush();
                            };
                            if let Some(hex) = show_hex_color_dialog(
                                conn,
                                screen_num,
                                win,
                                text,
                                scale,
                                i18n::tr("Pick a background color"),
                                &st.wp_color,
                                &tok,
                                &mut repaint,
                            ) {
                                st.clear_status();
                                st.set_bg_color(&hex);
                                on_event(PersonalizeEvent::DesktopChanged, text);
                            }
                            need_draw = true;
                        }
                        HitId::PictureBrowse => {
                            let start = Path::new(&st.wp_image)
                                .parent()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_else(|| {
                                    paths::home_dir().join("Pictures").to_string_lossy().to_string()
                                });
                            if let Some(picked) = pick_path_via_filedialog(false, &start) {
                                st.set_picture(&picked);
                                on_event(PersonalizeEvent::DesktopChanged, text);
                                need_draw = true;
                            }
                        }
                        HitId::SlideBrowseFolder => {
                            let start = if !st.slide_folder.is_empty() {
                                st.slide_folder.clone()
                            } else {
                                paths::home_dir().join("Pictures").to_string_lossy().to_string()
                            };
                            if let Some(folder) = pick_path_via_filedialog(true, &start) {
                                st.set_slide_folder(&folder);
                                on_event(PersonalizeEvent::DesktopChanged, text);
                                need_draw = true;
                            }
                        }
                        HitId::SlideNext => {
                            if !is_external_spawn_blocked() {
                                let _ = ipc::ask(&crate::socket_path(), "nextbg", Duration::from_millis(200));
                            }
                            on_event(PersonalizeEvent::DesktopChanged, text);
                            need_draw = true;
                        }
                        HitId::PaletteCustom => {
                            let init = st
                                .target_current_color()
                                .unwrap_or_else(|| st.accent.clone());
                            let title = format!("{} {}", i18n::t(MsgKey::Custom), st.palette_target.label().to_lowercase());
                            let tok = resolve_studio_tokens(&st);
                            let mut repaint = || {
                                let _ = surf.present(conn, win, gc, depth);
                                let _ = conn.flush();
                            };
                            if let Some(hex) = show_hex_color_dialog(
                                conn,
                                screen_num,
                                win,
                                text,
                                scale,
                                &title,
                                &init,
                                &tok,
                                &mut repaint,
                            ) {
                                st.clear_status();
                                st.pick_palette_color(Some(&hex));
                                on_event(PersonalizeEvent::DesktopChanged, text);
                            }
                            need_draw = true;
                        }
                        HitId::MoreColorSettings => {
                            spawn_detached_safe("thanksos-settings", &["--page", "colours"]);
                        }
                        HitId::DesktopIconSettings => {
                            let mut repaint = || {
                                let _ = surf.present(conn, win, gc, depth);
                                let _ = conn.flush();
                            };
                            if show_icon_settings_dialog(
                                conn,
                                screen_num,
                                win,
                                text,
                                scale,
                                &mut st,
                                &mut repaint,
                            ) {
                                st.clear_status();
                                on_event(PersonalizeEvent::DesktopChanged, text);
                            }
                            need_draw = true;
                        }
                        HitId::FooterLink(idx) => match idx {
                            1 => spawn_detached_safe("thanksos-settings", &["--page", "start"]),
                            _ => spawn_detached_safe("thanksos-settings", &["--page", "lockscreen"]),
                        },
                        _ => {}
                    }
                }
                Event::KeyPress(k) if k.event == win && creator.is_some() => {
                    let kc = k.detail;
                    let sym0 = pkeys.group0_keysym(kc);
                    let state = u16::from(k.state);
                    let ctrl = (state & 4) != 0;
                    let shift = (state & 1) != 0;
                    let mut close_creator = false;
                    if let Some(ref mut cr) = creator {
                        if pkeys.is_keycode(kc, XK_ESCAPE) {
                            if cr.focused_field.take().is_none() {
                                close_creator = true;
                            }
                        } else if pkeys.is_keycode(kc, XK_RETURN) || sym0 == XK_KP_ENTER {
                            cr.focused_field = None;
                        } else if pkeys.is_keycode(kc, XK_TAB) {
                            cr.focused_field = match cr.focused_field {
                                Some(CreatorTextField::Name) => {
                                    cr.focus_hex();
                                    cr.focused_field
                                }
                                Some(_) | None => {
                                    cr.focus_name();
                                    cr.focused_field
                                }
                            };
                        } else if let Some(field) = cr.focused_field {
                            let is_name = matches!(field, CreatorTextField::Name);
                            if ctrl && (sym0 == u32::from(b'a') || sym0 == u32::from(b'A')) {
                                if is_name {
                                    cr.name_sel.select_all(&cr.theme.name);
                                } else {
                                    cr.hex_sel.select_all(&cr.hex_buf);
                                }
                            } else if ctrl && (sym0 == u32::from(b'c') || sym0 == u32::from(b'C')) {
                                if let Some(ref mut cm) = clipboard {
                                    let txt = if is_name {
                                        let s = cr.name_sel.selected_text(&cr.theme.name);
                                        if s.is_empty() { cr.theme.name.clone() } else { s.to_string() }
                                    } else {
                                        let s = cr.hex_sel.selected_text(&cr.hex_buf);
                                        if s.is_empty() { cr.hex_buf.clone() } else { s.to_string() }
                                    };
                                    cm.set_text(conn, win, txt);
                                }
                            } else if ctrl && (sym0 == u32::from(b'x') || sym0 == u32::from(b'X')) {
                                let cut = if is_name {
                                    let c = cr.name_sel.cut_selected(&mut cr.theme.name, 0);
                                    if c.is_some() {
                                        cr.refresh_slug();
                                    }
                                    c
                                } else {
                                    cr.hex_sel.cut_selected(&mut cr.hex_buf, 1)
                                };
                                if let (Some(txt), Some(ref mut cm)) = (cut, &mut clipboard) {
                                    cm.set_text(conn, win, txt);
                                }
                            } else if ctrl && (sym0 == u32::from(b'v') || sym0 == u32::from(b'V')) {
                                if let Some(ref mut cm) = clipboard {
                                    if let Some(pasted) = cm.read_text(conn, win, false, Duration::from_millis(150)) {
                                        if is_name {
                                            cr.insert_name_str(&pasted);
                                        } else {
                                            cr.insert_hex_str(&pasted);
                                        }
                                    }
                                }
                            } else if pkeys.is_keycode(kc, XK_LEFT) || sym0 == XK_KP_LEFT {
                                if is_name {
                                    cr.name_sel.move_left(&cr.theme.name, ctrl, shift);
                                } else {
                                    cr.hex_sel.move_left(&cr.hex_buf, ctrl, shift);
                                }
                            } else if pkeys.is_keycode(kc, XK_RIGHT) || sym0 == XK_KP_RIGHT {
                                if is_name {
                                    cr.name_sel.move_right(&cr.theme.name, ctrl, shift);
                                } else {
                                    cr.hex_sel.move_right(&cr.hex_buf, ctrl, shift);
                                }
                            } else if pkeys.is_keycode(kc, XK_HOME) || sym0 == XK_KP_HOME {
                                if is_name {
                                    cr.name_sel.move_home(shift);
                                } else {
                                    cr.hex_sel.move_home(shift);
                                }
                            } else if pkeys.is_keycode(kc, XK_END) || sym0 == XK_KP_END {
                                if is_name {
                                    cr.name_sel.move_end(&cr.theme.name, shift);
                                } else {
                                    cr.hex_sel.move_end(&cr.hex_buf, shift);
                                }
                            } else if sym0 == XK_BACKSPACE {
                                if is_name {
                                    if ctrl {
                                        cr.backspace_name_ex(true);
                                    } else {
                                        cr.backspace_name();
                                    }
                                } else if ctrl {
                                    cr.backspace_hex_ex(true);
                                } else {
                                    cr.backspace_hex();
                                }
                            } else if pkeys.is_keycode(kc, XK_DELETE) || sym0 == XK_KP_DELETE {
                                if is_name {
                                    cr.delete_name_ex(ctrl);
                                } else {
                                    cr.delete_hex_ex(ctrl);
                                }
                            } else if let Some(ch) = text_km.typed_char(kc, state) {
                                if is_name {
                                    cr.push_name_char(ch);
                                } else {
                                    cr.push_hex_char(ch);
                                }
                            }
                        }
                    }
                    if close_creator {
                        creator = None;
                        hover = None;
                    }
                    need_draw = true;
                }
                Event::KeyPress(k) if k.event == win && st.fps_edit.is_some() => {
                    // Typing into the custom FPS field (full cursor, selection, clipboard & NumPad).
                    let kc = k.detail;
                    let state = u16::from(k.state);
                    let ctrl = (state & 4) != 0;
                    let shift = (state & 1) != 0;
                    let sym0 = pkeys.group0_keysym(kc);
                    let sym_s = pkeys.shifted_keysym(kc, shift);
                    if pkeys.is_keycode(kc, XK_ESCAPE) {
                        st.fps_edit = None;
                        st.fps_sel = TextFieldCursor::default();
                    } else if pkeys.is_keycode(kc, XK_RETURN) || sym0 == XK_KP_ENTER {
                        if st.commit_fps_edit() {
                            on_event(PersonalizeEvent::DesktopChanged, text);
                        }
                    } else if pkeys.is_keycode(kc, XK_UP) || pkeys.is_keycode(kc, XK_DOWN) {
                        st.step_live_fps(if pkeys.is_keycode(kc, XK_UP) { 1 } else { -1 });
                        let s = st.live_fps.to_string();
                        st.fps_sel = TextFieldCursor::at_end(&s);
                        st.fps_edit = Some(s);
                        on_event(PersonalizeEvent::DesktopChanged, text);
                    } else if ctrl && (sym0 == u32::from(b'a') || sym0 == u32::from(b'A')) {
                        if let Some(ref buf) = st.fps_edit {
                            st.fps_sel.select_all(buf);
                        }
                    } else if ctrl && (sym0 == u32::from(b'c') || sym0 == u32::from(b'C')) {
                        if let (Some(ref buf), Some(ref mut cm)) = (&st.fps_edit, &mut clipboard) {
                            let s = st.fps_sel.selected_text(buf);
                            cm.set_text(conn, win, if s.is_empty() { buf.clone() } else { s.to_string() });
                        }
                    } else if ctrl && (sym0 == u32::from(b'x') || sym0 == u32::from(b'X')) {
                        if let Some(ref mut buf) = st.fps_edit {
                            if let Some(cut) = st.fps_sel.cut_selected(buf, 0) {
                                if let Some(ref mut cm) = clipboard {
                                    cm.set_text(conn, win, cut);
                                }
                            }
                        }
                    } else if ctrl && (sym0 == u32::from(b'v') || sym0 == u32::from(b'V')) {
                        if let Some(ref mut cm) = clipboard {
                            if let Some(pasted) = cm.read_text(conn, win, false, Duration::from_millis(150)) {
                                st.fps_edit_paste(&pasted);
                            }
                        }
                    } else if pkeys.is_keycode(kc, XK_LEFT) || sym0 == XK_KP_LEFT {
                        if let Some(ref buf) = st.fps_edit {
                            st.fps_sel.move_left(buf, ctrl, shift);
                        }
                    } else if pkeys.is_keycode(kc, XK_RIGHT) || sym0 == XK_KP_RIGHT {
                        if let Some(ref buf) = st.fps_edit {
                            st.fps_sel.move_right(buf, ctrl, shift);
                        }
                    } else if pkeys.is_keycode(kc, XK_HOME) || sym0 == XK_KP_HOME {
                        st.fps_sel.move_home(shift);
                    } else if pkeys.is_keycode(kc, XK_END) || sym0 == XK_KP_END {
                        if let Some(ref buf) = st.fps_edit {
                            st.fps_sel.move_end(buf, shift);
                        }
                    } else if sym0 == XK_BACKSPACE {
                        if ctrl {
                            st.fps_edit_backspace_word();
                        } else {
                            st.fps_edit_backspace();
                        }
                    } else if pkeys.is_keycode(kc, XK_DELETE) || sym0 == XK_KP_DELETE {
                        st.fps_edit_delete(ctrl);
                    } else if !ctrl {
                        let digit = text_km
                            .typed_char(kc, state)
                            .filter(|c| c.is_ascii_digit())
                            .or_else(|| match sym_s {
                                0x30..=0x39 => Some((sym_s as u8) as char),
                                0xffb0..=0xffb9 => Some((b'0' + (sym_s - 0xffb0) as u8) as char),
                                _ => None,
                            });
                        if let Some(c) = digit {
                            st.fps_edit_push(c);
                        }
                    }
                    need_draw = true;
                }
                Event::KeyPress(k) if k.event == win => {
                    let kc = k.detail;
                    if pkeys.is_keycode(kc, XK_ESCAPE) {
                        if open_dd.take().is_some() || st.clear_delete_arm() {
                            need_draw = true;
                        } else {
                            break 'dlg;
                        }
                    } else if open_dd.is_none() {
                        let state = u16::from(k.state);
                        let ctrl = state & 4 != 0;
                        let shift = state & 1 != 0;
                        let sym = pkeys.group0_keysym(kc);
                        let next = if pkeys.is_keycode(kc, XK_TAB) && ctrl {
                            Some(step_tab(tab, if shift { -1 } else { 1 }))
                        } else if pkeys.is_keycode(kc, XK_LEFT) {
                            Some(step_tab(tab, -1))
                        } else if pkeys.is_keycode(kc, XK_RIGHT) {
                            Some(step_tab(tab, 1))
                        } else {
                            match sym {
                                0x31..=0x36 => Some((sym - 0x31) as usize),
                                0xffb1..=0xffb6 => Some((sym - 0xffb1) as usize),
                                _ => None,
                            }
                        };
                        if let Some(nt) = next {
                            if nt != tab {
                                tab = nt;
                                scroll_y = 0;
                                hover = None;
                                st.clear_delete_arm();
                                st.clear_status();
                                need_draw = true;
                            }
                        }
                    } else if let Some(ref mut dd) = open_dd {
                        if pkeys.is_keycode(kc, XK_UP) {
                            dd.selected = dd.selected.saturating_sub(1);
                            need_draw = true;
                        } else if pkeys.is_keycode(kc, XK_DOWN) {
                            dd.selected = (dd.selected + 1).min(dd.options.len().saturating_sub(1));
                            need_draw = true;
                        } else if pkeys.is_keycode(kc, XK_RETURN) || pkeys.group0_keysym(kc) == XK_KP_ENTER {
                            let kind = dd.kind;
                            let idx = dd.selected;
                            open_dd = None;
                            match kind {
                                DropdownKind::WpStyle => {
                                    if let Some((k, _)) = WP_STYLES.get(idx) {
                                        st.set_wp_style(k);
                                        on_event(PersonalizeEvent::DesktopChanged, text);
                                    }
                                }
                                DropdownKind::SlideInterval => {
                                    if let Some((m, _)) = SLIDE_INTERVALS.get(idx) {
                                        st.set_slide_interval(*m);
                                        on_event(PersonalizeEvent::DesktopChanged, text);
                                    }
                                }
                                DropdownKind::IconSize => {
                                    if let Some((px, _)) = ICON_SIZES.get(idx) {
                                        st.set_icon_size(*px);
                                        on_event(PersonalizeEvent::DesktopChanged, text);
                                    }
                                }
                                DropdownKind::ScreensaverScene => {
                                    if let Some((k, _)) = SCREENSAVER_SCENES.get(idx) {
                                        st.set_screensaver_scene(k);
                                        on_event(PersonalizeEvent::DesktopChanged, text);
                                    }
                                }
                            }
                            need_draw = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some((mx, my)) = pending_motion {
            if let Some((df_hit, df_r)) = dragging_text_field {
                match df_hit {
                    HitId::CreatorNameField => {
                        if let Some(ref mut cr) = creator {
                            let tx = df_r.x + sp(10, scale);
                            let inner_w = (df_r.w - sp(18, scale)).max(12);
                            let ci = text_input_char_from_x(text, &cr.theme.name, cr.name_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                            if cr.name_sel.cursor != ci {
                                cr.name_sel.drag_to(&cr.theme.name, ci);
                                need_draw = true;
                            }
                        }
                    }
                    HitId::CreatorHexField => {
                        if let Some(ref mut cr) = creator {
                            let tx = df_r.x + sp(10, scale) + sp(12, scale) + sp(7, scale);
                            let inner_w = (df_r.x + df_r.w - sp(8, scale) - tx).max(12);
                            let ci = text_input_char_from_x(text, &cr.hex_buf, cr.hex_sel.cursor, 11.5, FontRole::UiRegular, tx, inner_w, mx, scale);
                            if cr.hex_sel.cursor != ci {
                                cr.hex_sel.drag_to(&cr.hex_buf, ci);
                                need_draw = true;
                            }
                        }
                    }
                    HitId::LiveFpsField => {
                        if let Some(ref buf) = st.fps_edit {
                            let tx = fps_field_text_origin(text, buf, df_r, true, scale);
                            let inner_w = (df_r.x + df_r.w - sp(4, scale) - tx).max(12);
                            let ci = text_input_char_from_x(text, buf, st.fps_sel.cursor, 11.5, FontRole::UiBold, tx, inner_w, mx, scale);
                            if st.fps_sel.cursor != ci {
                                st.fps_sel.drag_to(buf, ci);
                                need_draw = true;
                            }
                        }
                    }
                    _ => {}
                }
                cursors.set(conn, win, CursorKind::Text);
            } else if let Some((drag_y0, start_scroll)) = dragging_sb {
                if let (Some(track), Some(thumb)) = (last_render.sb_track, last_render.sb_thumb) {
                    let max_s = (last_render.content_h - last_render.scroll_view_h.max(1)).max(1);
                    let avail = (track.h - thumb.h).max(1);
                    let dy = my - drag_y0;
                    let next_s = (start_scroll + (dy as i64 * max_s as i64 / avail as i64) as i32)
                        .clamp(0, max_s);
                    if let Some(ref mut cr) = creator {
                        cr.scroll_y = next_s;
                    } else {
                        scroll_y = next_s;
                    }
                    need_draw = true;
                }
            } else {
                let nh = last_render
                    .hits
                    .iter()
                    .rev()
                    .find(|(_, r)| r.contains(mx, my))
                    .map(|(id, _)| *id);
                if nh != hover {
                    hover = nh;
                    let kind = match nh {
                        Some(HitId::CreatorNameField | HitId::CreatorHexField | HitId::LiveFpsField) => {
                            CursorKind::Text
                        }
                        Some(_) => CursorKind::Pointer,
                        None => CursorKind::Arrow,
                    };
                    cursors.set(conn, win, kind);
                    need_draw = true;
                }
            }
        }

        if need_draw {
            continue;
        }
        let xfd = conn.stream().as_raw_fd();
        let mut pfd = libc::pollfd {
            fd: xfd,
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe {
            libc::poll(&mut pfd, 1, 100);
        }
    }

    cursors.release(conn);
    surf.release(conn);
    let _ = conn.destroy_window(win);
    let _ = conn.free_gc(gc);
    let _ = conn.flush();
    shm_surface::trim_heap();
}

/// Standalone entry point for `thanksos-desktop --personalize` (and optional `--personalize-shot FILE`).
pub fn run_personalize_standalone(shot_path: Option<&Path>) -> i32 {
    let Ok((conn, screen_num)) = RustConnection::connect(None) else {
        eprintln!("thanksos-desktop: cannot connect to X11 display");
        return 1;
    };
    let scale = detect_scale_strict(Some(&conn), screen_num);
    let mode = match theme::font_smoothing() {
        FontSmoothing::Off => TextMode::HardPixel,
        FontSmoothing::On => TextMode::Smooth,
    };
    let Some(mut text) = TextEngine::new(None) else {
        eprintln!("thanksos-desktop: failed to initialize text engine");
        return 1;
    };
    text.set_mode(mode);

    if let Some(out) = shot_path {
        let st = PersonalizeState::load();
        if let Err(e) = save_personalize_png(&conn, &mut text, &st, scale, out) {
            eprintln!("thanksos-desktop: personalize shot failed: {e}");
            return 1;
        }
        return 0;
    }

    let mut noop = |_ev: PersonalizeEvent, _text: &mut TextEngine| {};
    show_personalize_dialog(
        &conn,
        screen_num,
        None,
        &mut text,
        scale,
        &mut noop,
    );
    0
}

#[cfg(test)]
#[path = "../tests/unit/src/personalize__tests.rs"]
mod tests;
