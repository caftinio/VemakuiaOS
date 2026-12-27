//! Opt-in HDR: the setting and the launch path it opens. Dormant unless turned on.
//!
//! X11 cannot carry HDR: there is no protocol for it, and the NVIDIA X driver exposes no
//! `Colorspace` / `HDR_OUTPUT_METADATA` / `max bpc` output property. So HDR never touches the
//! desktop: no compositor, no change to how the X desktop scans out. It lives in a separate game
//! session that owns the display through DRM/KMS: gamescope with its DRM backend and HDR output.
//! There, games get HDR10 (BT.2020 primaries, PQ, 10 bit) and their own static metadata is passed on
//! through the gamescope WSI layer.
//!
//! Nothing here starts a process, opens a device or writes outside `~/.config/thanksos/settings/hdr.json`.
//! While the setting is off, nothing reads it either, except Settings when its page is shown.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::edid::{DrmConnector, HdrCaps};
use crate::paths::{self, XdgKind};

/// Set to `1` in the environment of the HDR game session (by its launcher).
pub const SESSION_ENV: &str = "THANKSOS_HDR_SESSION";
/// Turns the gamescope WSI layer on: without it Vulkan games cannot hand HDR frames to gamescope
/// (`gamescope --help`: "needs Gamescope WSI layer enabled for support from clients").
pub const WSI_ENV: (&str, &str) = ("ENABLE_GAMESCOPE_WSI", "1");
/// Lets DXVK / VKD3D-Proton (Direct3D games through Proton) offer HDR swapchains.
pub const DXVK_ENV: (&str, &str) = ("DXVK_HDR", "1");
/// Brightness of SDR content inside the HDR session when nothing else is set (gamescope's own).
pub const DEFAULT_SDR_NITS: u32 = 400;

/// `~/.config/thanksos/settings/hdr.json`.
pub fn config_file() -> PathBuf {
    paths::xdg_base(XdgKind::Config).join(paths::ROOT).join("settings").join("hdr.json")
}

/// The HDR setting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HdrConfig {
    /// "Use HDR". Off by default.
    pub enabled: bool,
    /// DRM connector the session drives (`HDMI-A-1`); `None` = the first HDR-capable one.
    pub output: Option<String>,
    /// Luminance of SDR content in the session, in nits; `None` = gamescope's default.
    pub sdr_nits: Option<u32>,
}

impl HdrConfig {
    pub fn from_map(m: &Map<String, Value>) -> Self {
        Self {
            enabled: m.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            output: m
                .get("output")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| valid_connector(s))
                .map(String::from),
            sdr_nits: m.get("sdr_nits").and_then(Value::as_u64).filter(|n| (80..=1000).contains(n)).map(|n| n as u32),
        }
    }

    pub fn load_from(path: &Path) -> Self {
        Self::from_map(&crate::config::read(path))
    }

    pub fn load() -> Self {
        Self::load_from(&config_file())
    }

    /// Changes for `config::merge_write`.
    pub fn to_changes(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("enabled".into(), json!(self.enabled));
        m.insert("output".into(), self.output.as_ref().map_or(Value::Null, |o| json!(o)));
        if let Some(n) = self.sdr_nits {
            m.insert("sdr_nits".into(), json!(n));
        }
        m
    }

    /// Write the setting atomically.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        crate::config::merge_write(path, &self.to_changes(), &[], true).map(|_| ())
    }
}

/// A DRM connector name as gamescope's `--prefer-output` takes it: letters, digits and dashes.
pub fn valid_connector(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Whether this process runs inside the HDR game session.
pub fn in_session() -> bool {
    std::env::var(SESSION_ENV).is_ok_and(|v| v == "1")
}

/// Extra environment for a game: the WSI layer and DXVK HDR, only when HDR is on *and* the game runs
/// in the HDR session. On the X11 desktop it is always empty: nothing there can show HDR.
pub fn game_env(cfg: &HdrConfig, in_session: bool) -> Vec<(&'static str, &'static str)> {
    if cfg.enabled && in_session {
        vec![WSI_ENV, DXVK_ENV]
    } else {
        Vec::new()
    }
}

/// The connector the session should drive: the configured one while it is connected *and* takes
/// HDR10, else the first connected one that takes HDR10.
///
/// The setting may name the connector alone (`HDMI-A-1`) or with its card (`card1-HDMI-A-1`, what
/// Settings stores): the bare name only counts when exactly one card has it, so with two GPUs that
/// both have a `DP-1` the wrong one is never picked.
pub fn pick_output<'a>(cfg: &HdrConfig, connectors: &'a [DrmConnector]) -> Option<&'a DrmConnector> {
    let hdr10 = |c: &&DrmConnector| c.hdr().is_some_and(|h| h.hdr10());
    if let Some(o) = cfg.output.as_deref() {
        let exact = connectors.iter().find(|c| c.sysfs_name == o);
        let by_name = || {
            let mut same = connectors.iter().filter(|c| c.connector == o);
            match (same.next(), same.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        };
        if let Some(c) = exact.or_else(by_name).filter(hdr10) {
            return Some(c);
        }
    }
    connectors.iter().find(hdr10)
}

/// The mode the session drives the display at: gamescope's output size and rate (`-W`, `-H`,
/// `-r`). Games render at the same size unless they ask for another (gamescope's `-w`/`-h`, which
/// default to the output size, are left alone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionMode {
    pub w: u32,
    pub h: u32,
    pub hz: u32,
}

/// Command line of the HDR game session: gamescope as the DRM/KMS master with HDR output, running
/// `inner` (for example Steam in Big Picture, or one game). `None` when `inner` is empty.
///
/// gamescope's DRM backend has to be the DRM master of the display: its launcher runs it on a free
/// VT (never inside the X session, whose server holds the device). Callers only get this from
/// [`session_ready`]-gated paths; while HDR is off nothing builds it.
pub fn session_argv(cfg: &HdrConfig, output: Option<&str>, mode: Option<SessionMode>, inner: &[String]) -> Option<Vec<String>> {
    if inner.is_empty() {
        return None;
    }
    let mut a: Vec<String> = ["gamescope", "--backend", "drm", "--hdr-enabled", "-f"].map(String::from).to_vec();
    if let Some(o) = output.filter(|o| valid_connector(o)) {
        a.extend(["-O".into(), o.into()]);
    }
    if let Some(m) = mode.filter(|m| m.w > 0 && m.h > 0) {
        a.extend(["-W".into(), m.w.to_string(), "-H".into(), m.h.to_string()]);
        if m.hz > 0 {
            a.extend(["-r".into(), m.hz.to_string()]);
        }
    }
    if let Some(n) = cfg.sdr_nits {
        a.extend(["--hdr-sdr-content-nits".into(), n.to_string()]);
    }
    a.push("--".into());
    a.extend(inner.iter().cloned());
    Some(a)
}

/// Why the session cannot start, or `None` when it can: HDR is turned on, a connected display
/// takes HDR10, and gamescope and its WSI layer are installed. Checked in that order, so the
/// reason is always the first thing to fix.
pub fn session_blocker(cfg: &HdrConfig, has_output: bool, gamescope: bool, wsi_layer: bool) -> Option<&'static str> {
    if !cfg.enabled {
        Some("HDR is off. Turn on Use HDR in Settings, Display.")
    } else if !has_output {
        Some("No connected display takes HDR10.")
    } else if !gamescope {
        Some("Needs gamescope.")
    } else if !wsi_layer {
        Some("Needs the gamescope WSI layer (part of the gamescope package).")
    } else {
        None
    }
}

/// [`session_blocker`] is `None`.
pub fn session_ready(cfg: &HdrConfig, has_output: bool, gamescope: bool, wsi_layer: bool) -> bool {
    session_blocker(cfg, has_output, gamescope, wsi_layer).is_none()
}

/// Environment the session launcher sets for everything inside it.
pub fn session_env() -> [(&'static str, &'static str); 3] {
    [(SESSION_ENV, "1"), WSI_ENV, DXVK_ENV]
}

/// Honest one-line capability: `Supported (HDR10 / PQ · 12-bit · 427 nits)`, or why not.
pub fn capability_line(caps: Option<&HdrCaps>) -> String {
    match caps {
        None => "No display information (EDID) found".into(),
        Some(c) if c.hdr10() => format!("Supported ({})", c.summary().unwrap_or_default()),
        Some(c) if c.any_hdr() => format!("HLG only ({}): no HDR10 for games", c.summary().unwrap_or_default()),
        Some(_) => "Not supported by this display".into(),
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/hdr__tests.rs"]
mod tests;
