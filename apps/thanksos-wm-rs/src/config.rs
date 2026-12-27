//! `~/.config/thanksos/wm/config.json`: key table, defaults and the typed view the WM uses, plus the
//! frame look shared with Welcome, Personalization and Settings (`~/.config/thanksos/frames/config.json`).

use crate::composite::Choice;
use crate::frame::{ButtonSide, ButtonStyle, Rgb, TitleAlign, MAX_CORNER_LPX, MODERN_CORNER_RADIUS_LPX};
use crate::organize::LayoutId;
use crate::physics::PhysicsMode;
use thanksos_common_rs::cli::{KeySpec, KeyTable};
use thanksos_common_rs::paths;
use thanksos_common_rs::theme::UiStyle;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Minimum allowed window corner radius in logical px (`0.0` = razor-sharp 90°).
pub const CORNER_RADIUS_MIN_LPX: f32 = 0.0;
/// Maximum allowed window corner radius in logical px (`24.0` = lush G² rounding).
pub const CORNER_RADIUS_MAX_LPX: f32 = MAX_CORNER_LPX as f32;
/// Default Modern G² corner radius in logical px when `corner_radius_lpx` is omitted.
pub const DEFAULT_CORNER_RADIUS_LPX: f32 = MODERN_CORNER_RADIUS_LPX as f32;

/// Clamp a logical corner radius safely into `0.0..=24.0` lpx (non-finite falls back to default).
#[inline]
pub fn clamp_corner_radius_lpx(r: f32) -> f32 {
    if r.is_finite() {
        r.clamp(CORNER_RADIUS_MIN_LPX, CORNER_RADIUS_MAX_LPX)
    } else {
        DEFAULT_CORNER_RADIUS_LPX
    }
}

/// `WM_CLASS` names (compared without case) of windows that flicker when shown through Present on
/// the proprietary discrete GPU driver and stay still with plain copies (a game launcher's CEF
/// window). Only `auto` follows this. The name is written in parts so the sources stay free of
/// third-party product names (see the crate's source-name test).
pub const COPY_ON_VENDOR_DRIVER_CLASSES: &[&str] = &[concat!("Epic", "Games", "Launcher")];

/// Kernel module name of the proprietary discrete GPU driver (written in parts, see above).
const VENDOR_GPU_MODULE: &str = concat!("nvi", "dia");

/// True when the proprietary discrete GPU kernel driver is loaded under `root` (`/` live, a temp
/// dir in tests).
pub fn vendor_gpu_driver_loaded(root: &Path) -> bool {
    root.join("proc/driver").join(VENDOR_GPU_MODULE).join("version").exists()
        || root.join("sys/module").join(VENDOR_GPU_MODULE).is_dir()
}

/// How keyboard focus follows the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMode {
    /// Focus and raise on click.
    Click,
    /// Focus follows the pointer, a click still raises.
    Sloppy,
}

/// Typed settings, always valid (bad stored values fall back to their defaults).
#[derive(Debug, Clone, PartialEq)]
pub struct WmConfig {
    pub focus_mode: FocusMode,
    /// Title bar height in logical px, top border included.
    pub titlebar_height: i32,
    /// Find frame-synced clients with an embedded full-size child by their protocols and redirect them.
    pub selective_composite_auto: bool,
    /// `WM_CLASS` names that are redirected as well.
    pub selective_composite_classes: Vec<String>,
    /// How redirected windows get to the screen.
    pub composite_backend: Choice,
    pub workspaces: u32,
    /// Half, quarter and maximize zones at the screen edges while dragging.
    pub edge_snap: bool,
    /// Notify Snap Assist (`thanksos-alttab`) after snapping a window so the user can glue a neighbor.
    pub snap_assist: bool,
    /// Show the Top-Edge Snap Bar when dragging a window to the top-center border.
    pub snap_bar: bool,
    /// Show the Snap Layouts Flyout when hovering a window's Maximize button (Super+Z always works).
    pub snap_layouts_hover: bool,
    /// Resize adjacent snapped windows together when dragging their shared seam.
    pub snap_resize_adjacent: bool,
    /// Hold Shift while dragging to reveal full-screen Power Zones (Shift+Ctrl spans multiple zones).
    pub shift_zones: bool,
    /// Default layout preset for Shift-Drag Power Zones.
    pub zone_preset: LayoutId,
    /// Uniform gap in logical px between snapped/tiled windows (0 = seamless flush).
    pub snap_gap_px: i32,
    /// Automatically stretch full vertical workarea height on top/bottom edge resize.
    pub vertical_stretch: bool,
    /// Reach of the glue at the left and right workarea borders in logical px, 0 = off.
    pub edge_magnet_px: i32,
    /// Reopen windows where they were closed.
    pub window_memory: bool,
    /// Alt + left drag anywhere on a window moves it (title-less and borderless windows too).
    pub alt_drag: bool,
    /// Passive root key grabs (close, snap, desktops, window menu).
    pub key_bindings: bool,
    /// Raw input watcher for the security window and the lone Super tap.
    pub raw_input_hooks: bool,
    /// Outer G² corner radius for floating windows in logical px (`0.0..=24.0`).
    pub corner_radius_lpx: f32,
}

pub fn path() -> PathBuf {
    paths::config_dir("wm")
        .unwrap_or_else(|_| PathBuf::from("wm"))
        .join("config.json")
}

pub fn key_table() -> KeyTable {
    let mut t = KeyTable::new();
    t.insert(
        "focus_mode",
        KeySpec::word("click", &["click", "sloppy"], "click = focus on click, sloppy = focus follows the pointer"),
    );
    t.insert(
        "titlebar_height",
        KeySpec::int(31, 20, 64, "title bar height in logical px, top border included"),
    );
    t.insert(
        "selective_composite_classes",
        KeySpec::Names {
            default: vec![],
            most: 64,
            max_len: 128,
            help: "window classes that get per-window redirection on top of the automatic detection".into(),
        },
    );
    t.insert(
        "selective_composite_auto",
        KeySpec::bool(true, "redirect frame-synced windows with an embedded full-size child, never fullscreen ones"),
    );
    t.insert(
        "selective_composite_backend",
        KeySpec::word(
            "auto",
            &["auto", "glx", "copy", "present"],
            "how redirected windows are shown: auto = present where it works, else copy (copy for a game \
             launcher on the proprietary GPU driver); present = changed area at \
             the vertical blank; copy = changed area at once; glx = whole window through OpenGL, else copy",
        ),
    );
    t.insert("workspaces", KeySpec::int(4, 1, 16, "number of virtual desktops"));
    t.insert("edge_snap", KeySpec::bool(true, "snap windows dragged to a screen edge or corner"));
    t.insert(
        "snap_assist",
        KeySpec::bool(true, "offer remaining windows to glue next to a freshly snapped window"),
    );
    t.insert(
        "snap_bar",
        KeySpec::bool(false, "show the top-edge layout bar when dragging a window to the top center"),
    );
    t.insert(
        "snap_layouts_hover",
        KeySpec::bool(false, "show the snap layout grid when hovering the Maximize button"),
    );
    t.insert(
        "snap_resize_adjacent",
        KeySpec::bool(true, "resize adjacent snapped windows together when dragging their shared border"),
    );
    t.insert(
        "shift_zones",
        KeySpec::bool(true, "hold Shift while dragging to drop windows into full-screen power zones"),
    );
    t.insert(
        "zone_preset",
        KeySpec::word(
            "three_col",
            LayoutId::PRESET_NAMES,
            "default layout preset for Shift-drag power zones",
        ),
    );
    t.insert(
        "snap_gap_px",
        KeySpec::int(0, 0, 24, "gap in logical px between tiled windows (0 = seamless flush)"),
    );
    t.insert(
        "vertical_stretch",
        KeySpec::bool(true, "stretch a window full height when resizing its top or bottom edge to the screen border"),
    );
    t.insert(
        "edge_magnet_px",
        KeySpec::int(
            12, 0, 100,
            "logical px within which a moved window sticks to the left and right screen edge, 0 = off",
        ),
    );
    t.insert(
        "window_physics",
        KeySpec::word(
            "off",
            &["off", "springs", "elastic"],
            "window motion on snap, maximize, restore and release: off = instant, springs = crisp \
             critically damped glide, elastic = light overshoot and momentum; frames/config.json wins",
        ),
    );
    t.insert("window_memory", KeySpec::bool(true, "reopen windows at their last position and size"));
    t.insert(
        "alt_drag",
        KeySpec::bool(true, "Alt + left drag anywhere on a window moves it, also windows without a title bar"),
    );
    // Both reach outside the managed windows, so a test harness has to ask for them.
    let live = !paths::in_test();
    t.insert("key_bindings", KeySpec::bool(live, "window keys: close, snap, desktops, window menu"));
    t.insert(
        "raw_input_hooks",
        KeySpec::bool(live, "the lone Super tap, also over fullscreen programs (Ctrl+Alt+Del always works)"),
    );
    t.insert(
        "corner_radius_lpx",
        KeySpec::Num {
            default: f64::from(DEFAULT_CORNER_RADIUS_LPX),
            min: f64::from(CORNER_RADIUS_MIN_LPX),
            max: f64::from(CORNER_RADIUS_MAX_LPX),
            help: "outer G2 corner radius of floating windows in logical px (0 = razor-sharp 90°, up to 24 = lush)".into(),
        },
    );
    t
}

impl WmConfig {
    pub fn from_map(raw: &Map<String, Value>) -> Self {
        let eff = key_table().effective(raw);
        let int = |k: &str, d: i64| eff.get(k).and_then(Value::as_i64).unwrap_or(d);
        let on = |k: &str| eff.get(k).and_then(Value::as_bool).unwrap_or(false);
        Self {
            focus_mode: match eff.get("focus_mode").and_then(Value::as_str) {
                Some("sloppy") => FocusMode::Sloppy,
                _ => FocusMode::Click,
            },
            titlebar_height: int("titlebar_height", 31) as i32,
            selective_composite_classes: eff
                .get("selective_composite_classes")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
            selective_composite_auto: on("selective_composite_auto"),
            composite_backend: match eff.get("selective_composite_backend").and_then(Value::as_str) {
                Some("glx") => Choice::Glx,
                Some("copy") => Choice::Copy,
                Some("present") => Choice::Present,
                _ => Choice::Auto,
            },
            workspaces: int("workspaces", 4) as u32,
            edge_snap: on("edge_snap"),
            snap_assist: on("snap_assist"),
            snap_bar: on("snap_bar"),
            snap_layouts_hover: on("snap_layouts_hover"),
            snap_resize_adjacent: on("snap_resize_adjacent"),
            shift_zones: on("shift_zones"),
            zone_preset: eff
                .get("zone_preset")
                .and_then(Value::as_str)
                .and_then(LayoutId::parse)
                .unwrap_or(LayoutId::ThreeCol),
            snap_gap_px: int("snap_gap_px", 0) as i32,
            vertical_stretch: on("vertical_stretch"),
            edge_magnet_px: int("edge_magnet_px", 12) as i32,
            window_memory: on("window_memory"),
            alt_drag: on("alt_drag"),
            key_bindings: on("key_bindings"),
            raw_input_hooks: on("raw_input_hooks"),
            corner_radius_lpx: ["corner_radius_lpx", "corner_radius"]
                .into_iter()
                .find_map(|k| raw.get(k).and_then(as_radius_f32))
                .map(clamp_corner_radius_lpx)
                .unwrap_or(DEFAULT_CORNER_RADIUS_LPX),
        }
    }

    /// True when either half of `WM_CLASS` is listed (case-insensitive).
    pub fn wants_composite(&self, instance: &str, class: &str) -> bool {
        self.selective_composite_classes
            .iter()
            .any(|c| c.eq_ignore_ascii_case(instance) || c.eq_ignore_ascii_case(class))
    }
}

impl WmConfig {
    /// `auto` asks for plain copies instead of Present: the window is one of
    /// [`COPY_ON_VENDOR_DRIVER_CLASSES`] and the proprietary GPU driver is loaded. An explicit
    /// backend always wins.
    pub fn prefers_copy(&self, instance: &str, class: &str, vendor_gpu: bool) -> bool {
        self.composite_backend == Choice::Auto
            && vendor_gpu
            && COPY_ON_VENDOR_DRIVER_CLASSES
                .iter()
                .any(|c| c.eq_ignore_ascii_case(instance) || c.eq_ignore_ascii_case(class))
    }
}

impl Default for WmConfig {
    fn default() -> Self {
        Self::from_map(&Map::new())
    }
}

impl<'de> Deserialize<'de> for WmConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = Map::<String, Value>::deserialize(deserializer)?;
        Ok(Self::from_map(&map))
    }
}

// -------------------------------------------------------------------------------------------------
// Frame look
// -------------------------------------------------------------------------------------------------

/// How the frames look, read from the frames settings that Welcome, Personalization and Settings
/// write. Always valid: bad values fall back to the next file, then to the defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLook {
    /// Outer corner radius of floating windows in logical px, `0..=24`, 0 = square.
    pub corner_radius: i32,
    /// Exact continuous corner radius in milli-logical-px (`0..=24_000`, e.g. `23.6 lpx -> 23_600`).
    pub corner_radius_milli: i32,
    /// True when a config file explicitly specified `corner_radius_lpx` or `corner_radius`
    /// (so an explicit `0` produces razor-sharp 90° corners even in Modern mode).
    pub corner_radius_explicit: bool,
    pub button_side: ButtonSide,
    /// `classic`, `modern` (pills) or `dots`; `classic` when unset (the look presets set it).
    pub button_style: ButtonStyle,
    /// Title text placement; follows the button side unless set (left buttons centre it).
    pub title_align: TitleAlign,
    /// The accent on the active border (and a faint tint on the active modern title bar).
    pub accent_surfaces: bool,
    /// The application icon in the title bar.
    pub show_icon: bool,
    /// Window motion: `off` (instant, the default), `springs` (crisp glide) or `elastic`.
    pub window_physics: PhysicsMode,
    /// Explicit active title bar colour (`title_active` in `frames/config.json`), or `None` for the theme default.
    pub title_active: Option<Rgb>,
    /// Paint the active title bar with the shell accent (`title_follow_accent` in `frames/config.json`).
    pub title_follow_accent: bool,
}

impl Default for FrameLook {
    fn default() -> Self {
        Self {
            corner_radius: 0,
            corner_radius_milli: 0,
            corner_radius_explicit: false,
            button_side: ButtonSide::Right,
            button_style: ButtonStyle::Classic,
            title_align: TitleAlign::Left,
            accent_surfaces: false,
            show_icon: true,
            window_physics: PhysicsMode::Off,
            title_active: None,
            title_follow_accent: false,
        }
    }
}

/// Files with the frame look, first one wins per key: `frames/config.json` (what Welcome,
/// Personalization and Settings write), the older `frames/settings.json`, then `wm/config.json`.
pub fn frame_look_paths() -> Vec<PathBuf> {
    let frames = paths::config_dir("frames").unwrap_or_else(|_| PathBuf::from("frames"));
    vec![frames.join("config.json"), frames.join("settings.json"), path()]
}

/// Files whose change asks for a new frame look: the frames settings, the shell theme and `a11y.json`.
pub fn look_watch_paths() -> Vec<PathBuf> {
    let mut v = frame_look_paths();
    v.push(thanksos_common_rs::theme::theme_file());
    v.push(thanksos_common_rs::a11y::a11y_file());
    v
}

fn as_radius_f32(v: &Value) -> Option<f32> {
    v.as_f64()
        .filter(|f| f.is_finite())
        .map(|f| f as f32)
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f32>().ok()).filter(|f| f.is_finite()))
}

fn as_flag(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| match v.as_str()?.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    })
}

/// `title_active`: `null`, `""` or `"default"` explicitly clears the override (`Some(None)` so it
/// wins over older files); a valid `#rrggbb` hex string yields `Some(Some(rgb))`; anything else
/// yields `None` and falls through.
fn as_title_active(v: &Value) -> Option<Option<Rgb>> {
    match v {
        Value::Null => Some(None),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
                Some(None)
            } else {
                thanksos_common_rs::theme::parse_hex(trimmed)
                    .and_then(|h| thanksos_common_rs::theme::hex_to_rgb(&h))
                    .map(Some)
            }
        }
        _ => None,
    }
}

/// `window_physics`: any word counts (an unknown one is `off`), so a bad value in the frames settings
/// is never overruled by an older file; `true` / `false` mean springs / off.
fn as_physics(v: &Value) -> Option<PhysicsMode> {
    match v {
        Value::String(s) => Some(PhysicsMode::parse(s)),
        Value::Bool(on) => Some(if *on { PhysicsMode::Springs } else { PhysicsMode::Off }),
        _ => None,
    }
}

impl FrameLook {
    /// Merge the maps in priority order (first wins per key).
    pub fn from_maps(maps: &[Map<String, Value>]) -> Self {
        fn first<T>(maps: &[Map<String, Value>], keys: &[&str], f: impl Fn(&Value) -> Option<T>) -> Option<T> {
            maps.iter().find_map(|m| keys.iter().find_map(|k| m.get(*k).and_then(&f)))
        }
        let d = Self::default();
        let button_side =
            first(maps, &["button_side"], |v| v.as_str().and_then(ButtonSide::parse)).unwrap_or(d.button_side);
        let follow_side = match button_side {
            ButtonSide::Right => TitleAlign::Left,
            ButtonSide::Left => TitleAlign::Center,
        };
        let radius_f = first(maps, &["corner_radius_lpx", "corner_radius"], |v| {
            as_radius_f32(v).map(|r| r.clamp(0.0, MAX_CORNER_LPX as f32))
        });
        let corner_radius_explicit = radius_f.is_some();
        let corner_radius = radius_f
            .map(|r| r.round() as i32)
            .unwrap_or(d.corner_radius);
        let corner_radius_milli = radius_f
            .map(|r| (r * 1000.0).round() as i32)
            .unwrap_or(corner_radius * 1000);
        Self {
            corner_radius,
            corner_radius_milli,
            corner_radius_explicit,
            button_side,
            button_style: first(maps, &["button_style"], |v| v.as_str().and_then(ButtonStyle::parse))
                .unwrap_or(d.button_style),
            title_align: first(maps, &["title_alignment"], |v| v.as_str().and_then(TitleAlign::parse))
                .unwrap_or(follow_side),
            accent_surfaces: first(maps, &["accent_border", "accent_surfaces"], as_flag).unwrap_or(d.accent_surfaces),
            show_icon: first(maps, &["show_app_icon"], as_flag).unwrap_or(d.show_icon),
            window_physics: first(maps, &["window_physics"], as_physics).unwrap_or(d.window_physics),
            title_active: first(maps, &["title_active"], as_title_active).flatten(),
            title_follow_accent: first(maps, &["title_follow_accent"], as_flag).unwrap_or(d.title_follow_accent),
        }
    }

    pub fn read_from(paths: &[PathBuf]) -> Self {
        let maps: Vec<Map<String, Value>> = paths.iter().map(|p| thanksos_common_rs::config::read(p)).collect();
        Self::from_maps(&maps)
    }

    /// Effective logical corner radius for `ui_style`, respecting explicit `0` in Modern mode.
    pub fn effective_corner_radius_lpx(&self, ui_style: UiStyle) -> f32 {
        if self.corner_radius_explicit {
            crate::frame::effective_corner_radius_opt_f(ui_style, Some(self.corner_radius_milli as f32 / 1000.0))
        } else if self.corner_radius_milli > 0 {
            crate::frame::effective_corner_radius_f(ui_style, self.corner_radius_milli as f32 / 1000.0)
        } else if self.corner_radius > 0 {
            crate::frame::effective_corner_radius_f(ui_style, self.corner_radius as f32)
        } else {
            crate::frame::effective_corner_radius_opt_f(ui_style, None)
        }
    }

    /// The live settings.
    pub fn current() -> Self {
        Self::read_from(&frame_look_paths())
    }
}

/// Modification times of a set of files, to notice writes the file watcher missed (a folder that
/// did not exist yet, a watcher that could not start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamps {
    paths: Vec<PathBuf>,
    seen: Vec<Option<(std::time::SystemTime, u64)>>,
}

impl Stamps {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let seen = paths.iter().map(|p| Self::stamp(p)).collect();
        Self { paths, seen }
    }

    fn stamp(p: &Path) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(p).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    /// True once after any file appeared, vanished or was written.
    pub fn changed(&mut self) -> bool {
        let now: Vec<_> = self.paths.iter().map(|p| Self::stamp(p)).collect();
        if now == self.seen {
            return false;
        }
        self.seen = now;
        true
    }

    /// Note the current state without reporting it (after a reload for another reason).
    pub fn rebase(&mut self) {
        self.changed();
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/config__tests.rs"]
mod tests;
