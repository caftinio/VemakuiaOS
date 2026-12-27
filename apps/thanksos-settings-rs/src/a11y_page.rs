//! Accessibility & Color Filters (Color Vision) backend for `thanksos-settings-rs`.
//!
//! Wires `thanksos_common_rs::a11y::{A11yConfig, ColorVisionMode, ColorVisionStrengthPreset,
//! ORCA_APT_PACKAGES, apply_config_to_gate, daltonize_rgb, load_from, save_to,
//! semantic_status_colors}` into Settings with strict sandbox/test guards so tests
//! and automation sessions never read or mutate real `$HOME/.config/thanksos/shell/a11y.json`
//! or start package installs. The optional Orca pack installs through the root helper
//! `io.github.thanksos.Install1` ([`crate::pkg_install`]): no terminal, no `pkexec`, no `sudo`.

use std::env;
use std::path::{Path, PathBuf};

use thanksos_common_rs::a11y::color_vision::Rgb;
use thanksos_common_rs::a11y::{
    self, daltonize_rgb, semantic_status_colors, A11yConfig, ColorVisionMode,
    ColorVisionStrengthPreset, ORCA_APT_PACKAGES,
};
use thanksos_common_rs::paths;

use crate::backends;
use crate::pkg_install::{install_packages, PkgError, PkgOps, Stage};

/// One preview swatch entry `(name, original_rgb, corrected_rgb)`.
pub type PreviewSwatch = (&'static str, Rgb, Rgb);

/// `(ok_rgb, warn_rgb, err_rgb)` semantic status pill RGB triple.
pub type StatusPillColors = (Rgb, Rgb, Rgb);

/// Vivid 6-color reference strip rendered in Card 1 (Original vs. Live Corrected).
pub const REFERENCE_SWATCHES: [(&str, Rgb); 6] = [
    ("Red", (239, 68, 68)),
    ("Orange", (249, 115, 22)),
    ("Yellow", (234, 179, 8)),
    ("Green", (34, 197, 94)),
    ("Cyan", (6, 182, 212)),
    ("Blue", (59, 130, 246)),
];

/// Recommended strength presets shown as 1-click chips below the strength slider.
pub const STRENGTH_PRESETS: [(ColorVisionStrengthPreset, &str); 3] = [
    (ColorVisionStrengthPreset::Mild, "Mild 35%"),
    (ColorVisionStrengthPreset::Moderate, "Moderate 65%"),
    (ColorVisionStrengthPreset::Strong, "Strong 100%"),
];

/// Outcome of persisting `a11y.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum A11ySaveOutcome {
    Saved(PathBuf),
    DryRun(String),
}

/// Canonical user path for `a11y.json` (`$THANKSOS_SHELL_A11Y_FILE` or `~/.config/thanksos/shell/a11y.json`).
pub fn a11y_config_path() -> PathBuf {
    a11y::a11y_file()
}

pub fn is_safe_temp_path(path: &Path) -> bool {
    path.starts_with("/tmp") || path.starts_with(env::temp_dir())
}

pub fn is_live_write_blocked(target: &Path) -> bool {
    !is_safe_temp_path(target)
        && (cfg!(test) || backends::is_sandboxed() || paths::in_test() || paths::in_automation())
}

fn is_live_read_blocked(target: &Path) -> bool {
    !is_safe_temp_path(target) && (cfg!(test) || paths::in_test())
}

/// Concise UI pill label matching the Accessibility page design.
pub const fn mode_pill_label(mode: ColorVisionMode) -> &'static str {
    match mode {
        ColorVisionMode::Off => "Off",
        ColorVisionMode::Protanopia => "Protanopia (Red-Weak)",
        ColorVisionMode::Deuteranopia => "Deuteranopia (Green-Weak)",
        ColorVisionMode::Tritanopia => "Tritanopia (Blue-Yellow)",
        ColorVisionMode::Grayscale => "Grayscale",
    }
}

/// Short badge label for card headers and status banners.
pub const fn mode_short_label(mode: ColorVisionMode) -> &'static str {
    match mode {
        ColorVisionMode::Off => "Off",
        ColorVisionMode::Protanopia => "Protanopia",
        ColorVisionMode::Deuteranopia => "Deuteranopia",
        ColorVisionMode::Tritanopia => "Tritanopia",
        ColorVisionMode::Grayscale => "Grayscale",
    }
}

/// Format speech rate slider readout (`-100..=+100`).
pub fn format_speech_rate(rate: i32) -> String {
    let clamped = rate.clamp(-100, 100);
    if clamped == 0 {
        "0 (Normal)".to_string()
    } else if clamped > 0 {
        format!("+{clamped}")
    } else {
        format!("{clamped}")
    }
}

/// Effective mode for semantic status pills (treats 0% strength as `Off`).
pub fn effective_status_mode(cfg: &A11yConfig) -> ColorVisionMode {
    if cfg.clamped_color_vision_strength() == 0 {
        ColorVisionMode::Off
    } else {
        cfg.color_vision_mode
    }
}

/// Return `(name, original_rgb, corrected_rgb)` for all 6 reference swatches.
pub fn preview_swatches(cfg: &A11yConfig) -> [PreviewSwatch; 6] {
    let mode = cfg.color_vision_mode;
    let strength = cfg.clamped_color_vision_strength();
    REFERENCE_SWATCHES.map(|(name, orig)| (name, orig, daltonize_rgb(orig, mode, strength)))
}

/// Return live `(ok_rgb, warn_rgb, err_rgb)` semantic status pill colors for `cfg` and polarity.
pub fn preview_status_pills(cfg: &A11yConfig, dark: bool) -> StatusPillColors {
    semantic_status_colors(effective_status_mode(cfg), dark)
}

/// Load the active [`A11yConfig`] without touching real `$HOME` during unit/harness tests.
pub fn load_config() -> A11yConfig {
    load_config_from(&a11y_config_path())
}

/// Load [`A11yConfig`] from `path` (guarded against real `$HOME` reads during tests).
pub fn load_config_from(path: &Path) -> A11yConfig {
    if is_live_read_blocked(path) {
        return A11yConfig::default();
    }
    a11y::load_from(path)
}

/// Persist `cfg` into the active `a11y.json` path (sandbox/test-guarded).
pub fn save_config(cfg: &A11yConfig) -> Result<A11ySaveOutcome, String> {
    save_config_to(&a11y_config_path(), cfg)
}

/// Persist `cfg` into `path` via [`thanksos_common_rs::a11y::save_to`] and refresh the fast gate.
/// Strictly refuses writes outside temp paths during tests / agent / automation sessions.
pub fn save_config_to(path: &Path, cfg: &A11yConfig) -> Result<A11ySaveOutcome, String> {
    let normalized = A11yConfig {
        speech_rate: cfg.clamped_speech_rate(),
        color_vision_strength: cfg.clamped_color_vision_strength(),
        ..cfg.clone()
    };
    if is_live_write_blocked(path) {
        return Ok(A11ySaveOutcome::DryRun(format!(
            "Dry-run: would save accessibility settings to {}",
            path.display()
        )));
    }
    a11y::save_to(path, &normalized)?;
    a11y::apply_config_to_gate(&normalized);
    Ok(A11ySaveOutcome::Saved(path.to_path_buf()))
}

pub fn command_exists_on_path(bin: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| dir.join(bin).is_file())
}

/// Whether the `orca` screen-reader binary is installed on `PATH`.
pub fn is_orca_installed() -> bool {
    command_exists_on_path("orca")
}

/// One-line reason shown by the package helper (and in its restore point list).
pub const ORCA_INSTALL_NOTE: &str = "Orca screen reader (from Settings)";

/// The dry-run text when this session must not install anything (tests, sandbox, automation
/// sessions), else `None`. Checked before any bus connection exists.
pub fn orca_install_gate() -> Option<String> {
    if cfg!(test) || backends::is_sandboxed() || paths::in_test() || paths::in_automation() {
        Some(format!(
            "Dry-run: would ask the package helper to install {}.",
            ORCA_APT_PACKAGES.join(" ")
        ))
    } else {
        None
    }
}

/// Install [`ORCA_APT_PACKAGES`] through `pkg` (the root helper `io.github.thanksos.Install1`:
/// polkit password, restore point, stale package lists refreshed once). Blocks; run it on a
/// worker thread.
pub fn install_orca_with(pkg: &dyn PkgOps, stage: &mut dyn FnMut(Stage)) -> Result<(), PkgError> {
    install_packages(pkg, ORCA_APT_PACKAGES, ORCA_INSTALL_NOTE, stage)
}

/// Status text for a running Orca install (English; the banner translates it).
pub fn orca_stage_text(stage: Stage) -> String {
    match stage {
        Stage::Authorizing => "Waiting for the administrator password to install Orca…".into(),
        Stage::Checking => "Preparing the Orca screen reader installation…".into(),
        Stage::Refreshing => "Refreshing the package lists…".into(),
        Stage::Downloading(p) => format!("Downloading the Orca screen reader: {}%", p.round() as u32),
        Stage::Installing(p) => format!("Installing the Orca screen reader: {}%", p.round() as u32),
    }
}

/// The banner after the install finished, or `None` when the user closed the password dialog
/// (nothing to report then). `true` = success.
pub fn orca_result_text(res: &Result<(), PkgError>) -> Option<(bool, String)> {
    match res {
        Ok(()) => Some((true, "Orca screen reader installed.".into())),
        Err(e) if e.dismissed() => None,
        Err(e) => Some((false, format!("Could not install the Orca screen reader: {}", e.summary()))),
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/a11y_page__tests.rs"]
mod tests;
