//! ThanksOS zero-overhead accessibility foundation (`thanksos_common_rs::a11y`).
//!
//! Provides:
//! - Lock-free single-atomic-load [`is_a11y_active`] / [`is_enabled`] fast gate
//!   (~0.5 ns when disabled, 0 bytes / 0 threads allocated)
//! - Persistent shell config (`~/.config/thanksos/shell/a11y.json`) via [`A11yConfig`],
//!   [`load_from`], and [`save_to`]
//! - Semantic widget tree & diff events ([`tree`])
//! - Pure-Rust AT-SPI2 D-Bus bridge & introspection ([`atspi`])
//! - Pure-Rust Speech Dispatcher SSIP Unix-socket client ([`speech`])
//! - Pure-Rust LMS color-vision simulation & Daltonization ([`color_vision`])

pub mod atspi;
pub mod color_vision;
pub mod speech;
pub mod tree;

pub use atspi::{A11yBridge, AT_SPI_BUS_ENV};
pub use color_vision::{
    daltonize_bgra_inplace, daltonize_rgb, semantic_status_colors, simulate_rgb, ColorVisionMode,
    ColorVisionStrengthPreset,
};
pub use speech::SpeechClient;
pub use tree::{
    describe_for_speech, A11yBounds, A11yEvent, A11yLiveRegion, A11yNode, A11yRole, A11yState,
    A11yStateFlag, A11yTree,
};

use crate::config;
use crate::i18n;
use crate::paths;
use crate::theme;
use serde_json::{json, Map, Value};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;

/// Environment variable that forces the AT-SPI2 accessibility bridge active (`"1"`).
pub const A11Y_ENV: &str = "THANKSOS_A11Y";
/// Standard desktop environment variable that forces AT-SPI2 active (`"1"`).
pub const GNOME_A11Y_ENV: &str = "GNOME_ACCESSIBILITY";
/// Override path for `a11y.json` (used in isolated tests or custom sessions).
pub const A11Y_FILE_ENV: &str = "THANKSOS_SHELL_A11Y_FILE";

/// Optional APT packages installed on demand when the user enables Orca screen-reader
/// support online (keeping the base ISO lean).
pub const ORCA_APT_PACKAGES: &[&str] = &["orca", "speech-dispatcher", "espeak-ng", "at-spi2-core"];

const GATE_UNINIT: u8 = 0;
const GATE_DISABLED: u8 = 1;
const GATE_ENABLED: u8 = 2;

static A11Y_GATE: AtomicU8 = AtomicU8::new(GATE_UNINIT);
static A11Y_ACTIVE: AtomicBool = AtomicBool::new(false);
static COLOR_FILTER_GATE: AtomicU8 = AtomicU8::new(GATE_UNINIT);
static COLOR_FILTER_ACTIVE: AtomicBool = AtomicBool::new(false);
static COLOR_FILTER_MODE: AtomicU8 = AtomicU8::new(ColorVisionMode::Off.to_u8());
static COLOR_FILTER_STRENGTH: AtomicU8 = AtomicU8::new(100);
static A11Y_INIT_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
static A11Y_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Shell-wide accessibility configuration stored in `~/.config/thanksos/shell/a11y.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A11yConfig {
    pub screen_reader: bool,
    pub atspi_bridge: bool,
    pub high_contrast: bool,
    pub always_show_focus_ring: bool,
    pub reduce_motion: bool,
    pub speech_rate: i32,
    pub speech_locale: Option<String>,
    pub color_vision_mode: ColorVisionMode,
    pub color_vision_strength: u8,
}

impl Default for A11yConfig {
    fn default() -> Self {
        Self {
            screen_reader: false,
            atspi_bridge: false,
            high_contrast: false,
            always_show_focus_ring: false,
            reduce_motion: false,
            speech_rate: 0,
            speech_locale: None,
            color_vision_mode: ColorVisionMode::Off,
            color_vision_strength: ColorVisionStrengthPreset::Strong.percent(),
        }
    }
}

impl A11yConfig {
    /// Return whether the AT-SPI2 / screen-reader pipeline should activate,
    /// combining config toggles with `THANKSOS_A11Y` and `GNOME_ACCESSIBILITY`.
    pub fn should_enable_bridge(&self) -> bool {
        let thanksos = env::var(A11Y_ENV).ok();
        let gnome = env::var(GNOME_A11Y_ENV).ok();
        self.should_enable_bridge_with(thanksos.as_deref(), gnome.as_deref())
    }

    /// Pure helper for testing bridge activation without mutating process env vars.
    pub fn should_enable_bridge_with(
        &self,
        thanksos_a11y: Option<&str>,
        gnome_a11y: Option<&str>,
    ) -> bool {
        self.atspi_bridge
            || self.screen_reader
            || is_truthy_opt(thanksos_a11y)
            || is_truthy_opt(gnome_a11y)
    }

    /// Effective speech locale, falling back to [`i18n::active_locale`] (never Russian).
    pub fn resolved_speech_locale(&self) -> String {
        if let Some(clean) = sanitize_speech_locale(self.speech_locale.as_deref()) {
            return clean;
        }
        let active = i18n::active_locale();
        if i18n::is_blocked_locale_tag(&active) {
            i18n::DEFAULT_LOCALE.to_string()
        } else {
            active
        }
    }

    /// Clamp `speech_rate` to `[-100, 100]`.
    pub fn clamped_speech_rate(&self) -> i32 {
        self.speech_rate.clamp(-100, 100)
    }

    /// Clamp `color_vision_strength` to `[0, 100]`.
    pub fn clamped_color_vision_strength(&self) -> u8 {
        self.color_vision_strength.min(100)
    }

    /// Serialize into a normalized JSON object map.
    pub fn to_json_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("screen_reader".into(), json!(self.screen_reader));
        map.insert("atspi_bridge".into(), json!(self.atspi_bridge));
        map.insert("high_contrast".into(), json!(self.high_contrast));
        map.insert(
            "always_show_focus_ring".into(),
            json!(self.always_show_focus_ring),
        );
        map.insert("reduce_motion".into(), json!(self.reduce_motion));
        map.insert("speech_rate".into(), json!(self.clamped_speech_rate()));
        let loc_val = match sanitize_speech_locale(self.speech_locale.as_deref()) {
            Some(loc) => Value::String(loc),
            None => Value::Null,
        };
        map.insert("speech_locale".into(), loc_val);
        map.insert(
            "color_vision_mode".into(),
            json!(self.color_vision_mode.as_str()),
        );
        map.insert(
            "color_vision_strength".into(),
            json!(self.clamped_color_vision_strength()),
        );
        map
    }

    /// Parse from a JSON object map, applying defaults and sanitizing bounds/locale.
    pub fn from_json_map(map: &Map<String, Value>) -> Self {
        let def = Self::default();
        let speech_rate = map
            .get("speech_rate")
            .and_then(Value::as_i64)
            .map(|v| v.clamp(-100, 100) as i32)
            .unwrap_or(def.speech_rate);
        let speech_locale = map
            .get("speech_locale")
            .and_then(Value::as_str)
            .and_then(|s| sanitize_speech_locale(Some(s)));
        let color_vision_mode = map
            .get("color_vision_mode")
            .and_then(Value::as_str)
            .and_then(ColorVisionMode::from_str_opt)
            .unwrap_or(def.color_vision_mode);
        let color_vision_strength = map
            .get("color_vision_strength")
            .and_then(Value::as_i64)
            .map(|v| v.clamp(0, 100) as u8)
            .unwrap_or(def.color_vision_strength);

        Self {
            screen_reader: map
                .get("screen_reader")
                .and_then(Value::as_bool)
                .unwrap_or(def.screen_reader),
            atspi_bridge: map
                .get("atspi_bridge")
                .and_then(Value::as_bool)
                .unwrap_or(def.atspi_bridge),
            high_contrast: map
                .get("high_contrast")
                .and_then(Value::as_bool)
                .unwrap_or(def.high_contrast),
            always_show_focus_ring: map
                .get("always_show_focus_ring")
                .and_then(Value::as_bool)
                .unwrap_or(def.always_show_focus_ring),
            reduce_motion: map
                .get("reduce_motion")
                .and_then(Value::as_bool)
                .unwrap_or(def.reduce_motion),
            speech_rate,
            speech_locale,
            color_vision_mode,
            color_vision_strength,
        }
    }
}

fn is_truthy_opt(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Normalize a speech locale tag while enforcing the THANKSOS zero-Russian policy.
pub fn sanitize_speech_locale(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || i18n::is_blocked_locale_tag(trimmed) {
        return None;
    }
    i18n::try_resolve_locale(trimmed).map(|meta| meta.code.to_string())
}

/// Path to `a11y.json` (`$THANKSOS_SHELL_A11Y_FILE` or `~/.config/thanksos/shell/a11y.json`).
pub fn a11y_file() -> PathBuf {
    env::var_os(A11Y_FILE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::shell_file("a11y.json"))
}

/// Load [`A11yConfig`] from an explicit file path (missing or malformed returns defaults).
pub fn load_from(path: &Path) -> A11yConfig {
    let map = config::read(path);
    A11yConfig::from_json_map(&map)
}

/// Strictly load [`A11yConfig`] from `path`, surfacing JSON/IO errors.
pub fn load_checked_from(path: &Path) -> Result<A11yConfig, String> {
    let map = config::read_checked(path)?;
    Ok(A11yConfig::from_json_map(&map))
}

/// Atomically persist `cfg` into `path` under `flock` serialization.
pub fn save_to(path: &Path, cfg: &A11yConfig) -> Result<(), String> {
    let patch = cfg.to_json_map();
    config::merge_write(path, &patch, &[], true).map(|_| ())
}

/// Load the active user [`A11yConfig`] (avoiding real `$HOME` reads in tests unless
/// `THANKSOS_SHELL_A11Y_FILE` is explicitly set).
pub fn load() -> A11yConfig {
    let explicit = env::var_os(A11Y_FILE_ENV).filter(|v| !v.is_empty());
    if (cfg!(test) || paths::in_test()) && explicit.is_none() {
        return A11yConfig::default();
    }
    load_from(&a11y_file())
}

fn apply_color_filter_locked(mode: ColorVisionMode, strength: u8) {
    let clamped = strength.min(100);
    let enabled = mode != ColorVisionMode::Off && clamped > 0;
    COLOR_FILTER_MODE.store(mode.to_u8(), Ordering::Release);
    COLOR_FILTER_STRENGTH.store(clamped, Ordering::Release);
    COLOR_FILTER_ACTIVE.store(enabled, Ordering::Release);
    COLOR_FILTER_GATE.store(
        if enabled { GATE_ENABLED } else { GATE_DISABLED },
        Ordering::Release,
    );
}

fn apply_config_to_gates_locked(cfg: &A11yConfig) -> bool {
    let active = cfg.should_enable_bridge();
    A11Y_ACTIVE.store(active, Ordering::Release);
    A11Y_GATE.store(
        if active { GATE_ENABLED } else { GATE_DISABLED },
        Ordering::Release,
    );
    apply_color_filter_locked(cfg.color_vision_mode, cfg.clamped_color_vision_strength());
    active
}

#[cold]
fn init_a11y_gate_slow() -> bool {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cur = A11Y_GATE.load(Ordering::Acquire);
    if cur != GATE_UNINIT {
        return cur == GATE_ENABLED;
    }
    let cfg = load();
    apply_config_to_gates_locked(&cfg)
}

#[cold]
fn init_color_filter_gate_slow() {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if COLOR_FILTER_GATE.load(Ordering::Acquire) != GATE_UNINIT {
        return;
    }
    let cfg = load();
    apply_color_filter_locked(cfg.color_vision_mode, cfg.clamped_color_vision_strength());
}

/// Ensure the one-time `a11y.json` color-filter fast gate has been loaded.
#[inline(always)]
pub fn ensure_color_filter_initialized() {
    if COLOR_FILTER_GATE.load(Ordering::Acquire) == GATE_UNINIT {
        init_color_filter_gate_slow();
    }
}

/// Zero-overhead color-filter fast gate (`1` atomic load when disabled).
#[inline(always)]
pub fn active_color_filter() -> Option<(ColorVisionMode, u8)> {
    if !COLOR_FILTER_ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    Some((
        ColorVisionMode::from_u8(COLOR_FILTER_MODE.load(Ordering::Acquire)),
        COLOR_FILTER_STRENGTH.load(Ordering::Acquire),
    ))
}

/// Expose the lock-free `AtomicBool` gating display color-vision filtering.
pub fn color_filter_active_flag() -> &'static AtomicBool {
    &COLOR_FILTER_ACTIVE
}

/// Update the display color-vision filter directly (used on config reload & tests).
pub fn set_color_filter(mode: ColorVisionMode, strength: u8) {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    apply_color_filter_locked(mode, strength);
}

/// Ultra-fast lock-free accessibility gate: literally 1 atomic load (~0.5 ns)
/// once initialized. Returns `false` when accessibility is disabled.
#[inline(always)]
pub fn is_a11y_active() -> bool {
    let state = A11Y_GATE.load(Ordering::Acquire);
    if state != GATE_UNINIT {
        return state == GATE_ENABLED;
    }
    init_a11y_gate_slow()
}

/// Alias for [`is_a11y_active`].
#[inline(always)]
pub fn is_enabled() -> bool {
    is_a11y_active()
}

/// Explicitly update the lock-free accessibility gate state.
pub fn set_a11y_active(active: bool) {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    A11Y_ACTIVE.store(active, Ordering::Release);
    A11Y_GATE.store(
        if active { GATE_ENABLED } else { GATE_DISABLED },
        Ordering::Release,
    );
}

/// Re-read `a11y.json` and refresh both the AT-SPI2 bridge gate and color-filter gate.
pub fn reload_gate() -> bool {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = load();
    apply_config_to_gates_locked(&cfg)
}

/// Re-evaluate the accessibility gate from `cfg` plus environment overrides.
pub fn apply_config_to_gate(cfg: &A11yConfig) -> bool {
    let _guard = A11Y_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    apply_config_to_gates_locked(cfg)
}

/// Read the raw [`AtomicBool`] mirror (primarily for low-level inspection/tests).
#[inline(always)]
pub fn atomic_active_flag() -> &'static AtomicBool {
    &A11Y_ACTIVE
}

#[cfg(test)]
pub(crate) fn lock_gate_for_test() -> std::sync::MutexGuard<'static, ()> {
    A11Y_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Compute a high-legibility keyboard focus-ring RGB triple for custom-drawn widgets.
///
/// - When `high_contrast` is `true`, returns vivid amber-gold `(255, 214, 10)` on
///   dark surfaces or pure black `(0, 0, 0)` on light surfaces.
/// - Otherwise preserves `accent` whenever it meets `>= 3.5:1` WCAG contrast against
///   the target surface, lifting/darkening via [`theme::ensure_visible_on_bg`] if not.
pub fn focus_ring_color(
    dark_mode: bool,
    high_contrast: bool,
    accent: (u8, u8, u8),
) -> (u8, u8, u8) {
    if high_contrast {
        return if dark_mode {
            (255, 214, 10)
        } else {
            (0, 0, 0)
        };
    }
    let surface_bg = if dark_mode {
        (0x10, 0x18, 0x26)
    } else {
        (0xff, 0xff, 0xff)
    };
    theme::ensure_visible_on_bg(accent, surface_bg, 3.5)
}

/// Whether a widget should paint its focus outline given `cfg` and focus origin.
pub const fn should_show_focus_ring(
    cfg: &A11yConfig,
    keyboard_focused: bool,
    any_focused: bool,
) -> bool {
    keyboard_focused || (cfg.always_show_focus_ring && any_focused)
}

#[cfg(test)]
#[path = "../../tests/unit/src/a11y/mod__tests.rs"]
mod tests;
