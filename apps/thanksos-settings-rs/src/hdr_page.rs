//! Display → Brightness and colour → "Use HDR".
//!
//! Read-only probing (sysfs EDID, whether gamescope and its WSI layer are installed) and the text
//! the row shows. Turning it on writes `~/.config/thanksos/settings/hdr.json` and nothing else: no
//! daemon, no compositor, no change to the X11 desktop. HDR itself happens in the separate game
//! session whose command line [`session_command`] builds.

use std::path::Path;

use thanksos_common_rs::edid::{self, DrmConnector};
use thanksos_common_rs::hdr::{self, HdrConfig, SessionMode};
use serde_json::{json, Value};

use crate::adv_display::DisplayOutput;

/// Where the gamescope WSI layer manifest is installed.
const LAYER_DIRS: [&str; 2] = ["/usr/share/vulkan/implicit_layer.d", "/etc/vulkan/implicit_layer.d"];

/// One connected display and what its EDID says about HDR.
#[derive(Debug, Clone, PartialEq)]
pub struct HdrDisplay {
    pub connector: String,
    pub name: String,
    pub caps: Option<edid::HdrCaps>,
}

/// What the "Use HDR" row shows. Made once when the page opens (no polling).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HdrProbe {
    pub displays: Vec<HdrDisplay>,
    pub gamescope: bool,
    pub wsi_layer: bool,
    pub config: HdrConfig,
    /// Connector the session would drive (`HDMI-A-1`, what gamescope's `-O` takes).
    pub output: Option<String>,
    /// The same connector with its card (`card1-HDMI-A-1`): what the setting stores, unique even
    /// with two GPUs that both have a `DP-1`.
    pub output_id: Option<String>,
    /// Mode of that display on the desktop now (the session's output mode).
    pub mode: Option<SessionMode>,
}

impl HdrProbe {
    /// Look at the system (read-only).
    pub fn collect(outputs: &[DisplayOutput]) -> Self {
        Self::collect_with(outputs, HdrConfig::load())
    }

    /// [`Self::collect`] for a setting already read.
    pub fn collect_with(outputs: &[DisplayOutput], config: HdrConfig) -> Self {
        let connectors = edid::scan_connectors(Path::new(edid::DRM_SYSFS));
        let layer = LAYER_DIRS.iter().any(|d| has_wsi_layer(Path::new(d)));
        Self::from_parts(&connectors, outputs, find_in_path("gamescope"), layer, config)
    }

    pub fn from_parts(
        connectors: &[DrmConnector],
        outputs: &[DisplayOutput],
        gamescope: bool,
        wsi_layer: bool,
        config: HdrConfig,
    ) -> Self {
        let displays = connectors
            .iter()
            .map(|c| HdrDisplay {
                connector: c.connector.clone(),
                name: c.name().unwrap_or_else(|| c.connector.clone()),
                caps: c.hdr(),
            })
            .collect();
        let target = hdr::pick_output(&config, connectors);
        let mode = target.and_then(|c| desktop_mode(c, outputs));
        Self {
            displays,
            gamescope,
            wsi_layer,
            output: target.map(|c| c.connector.clone()),
            output_id: target.map(|c| c.sysfs_name.clone()),
            config,
            mode,
        }
    }

    /// Any connected display takes HDR10.
    pub fn supported(&self) -> bool {
        self.displays.iter().any(|d| d.caps.as_ref().is_some_and(edid::HdrCaps::hdr10))
    }

    /// The "Use HDR" switch can be used: only with a display that takes HDR10. Otherwise it is
    /// drawn disabled and a click does nothing.
    pub fn can_toggle(&self) -> bool {
        self.supported()
    }

    /// What the switch shows: a stored `enabled: true` left from another display counts as off
    /// while no connected display takes HDR10.
    pub fn shown_on(&self) -> bool {
        self.config.enabled && self.supported()
    }

    /// The setting a click on the switch saves, or `None` when the switch is disabled (nothing is
    /// written, so `{"enabled": true}` is never stored for a display without HDR).
    pub fn toggled(&self) -> Option<HdrConfig> {
        if !self.can_toggle() {
            return None;
        }
        let mut cfg = self.config.clone();
        cfg.enabled = !self.shown_on();
        if cfg.enabled && cfg.output.is_none() {
            // With its card: unique even when two GPUs both have this connector name.
            cfg.output = self.output_id.clone();
        }
        Some(cfg)
    }

    /// `U32G4U: Supported (HDR10 / PQ · 12-bit · 427 nits)` per display; one line without a name
    /// when there is one display.
    pub fn capability_lines(&self) -> Vec<String> {
        if self.displays.is_empty() {
            return vec![hdr::capability_line(None)];
        }
        let one = self.displays.len() == 1;
        self.displays
            .iter()
            .map(|d| {
                let line = hdr::capability_line(d.caps.as_ref());
                if one { line } else { format!("{}: {line}", d.name) }
            })
            .collect()
    }

    /// Why the session cannot start now; `None` when it can.
    pub fn blocker(&self) -> Option<&'static str> {
        hdr::session_blocker(&self.config, self.output.is_some(), self.gamescope, self.wsi_layer)
    }

    /// Command line of the HDR game session for `inner`: only when it can start (HDR on, an HDR10
    /// display, gamescope and its layer installed). Never a command that would fail to spawn or
    /// run HDR while it is off.
    pub fn session_command(&self, inner: &[String]) -> Option<Vec<String>> {
        if self.blocker().is_some() {
            return None;
        }
        hdr::session_argv(&self.config, self.output.as_deref(), self.mode, inner)
    }
}

/// The desktop mode of DRM connector `c`, from the X output with the same EDID identity (the
/// NVIDIA X driver calls HDMI-A-1 "HDMI-0", so names do not match). Only outputs that show a
/// picture count. Two identical panels have the same identity: then only an output of exactly the
/// connector's name says which one it is, else there is no mode (gamescope picks the panel's own)
/// rather than the other panel's.
fn desktop_mode(c: &DrmConnector, outputs: &[DisplayOutput]) -> Option<SessionMode> {
    let key = c.key()?;
    let same: Vec<&DisplayOutput> = outputs
        .iter()
        .filter(|x| x.current.is_some() && edid::edid_key(&x.edid_bytes).as_deref() == Some(key.as_str()))
        .collect();
    let x = match same.as_slice() {
        [one] => *one,
        many => many.iter().copied().find(|x| x.output == c.connector)?,
    };
    let m = x.current.as_ref()?;
    Some(SessionMode { w: m.w, h: m.h, hz: m.rate.round() as u32 })
}

/// The program the session starts by default: Steam's big-screen mode when Steam is installed.
pub fn default_inner() -> Vec<String> {
    vec!["steam".into(), "-gamepadui".into()]
}

/// `thanksos-settings --hdr-session-command [PROGRAM ARGS…]`: the command line and environment of the HDR
/// game session, as JSON, for the session launcher. Reads only; runs nothing.
///
/// `argv` is a command only when `ready` is true. While HDR is off nothing is probed at all (`probe`
/// is not called: no display query, no sysfs read) and `argv` is empty, with the reason; the same
/// when a display, gamescope or its layer is missing. A launcher can never run HDR by accident.
pub fn session_command_json(config: HdrConfig, inner: &[String], probe: impl FnOnce(HdrConfig) -> HdrProbe) -> Value {
    if !config.enabled {
        return json!({
            "enabled": false,
            "ready": false,
            "supported": Value::Null,
            "output": Value::Null,
            "argv": [],
            "env": {},
            "reason": hdr::session_blocker(&config, false, false, false),
        });
    }
    let p = probe(config);
    let inner = if inner.is_empty() { default_inner() } else { inner.to_vec() };
    let argv = p.session_command(&inner);
    let ready = argv.is_some();
    let env: serde_json::Map<String, Value> = if ready {
        hdr::session_env().iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect()
    } else {
        serde_json::Map::new()
    };
    json!({
        "enabled": true,
        "ready": ready,
        "supported": p.supported(),
        "output": p.output,
        "argv": argv.unwrap_or_default(),
        "env": env,
        "reason": p.blocker(),
    })
}

fn has_wsi_layer(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().contains("gamescope_wsi")))
        .unwrap_or(false)
}

fn find_in_path(prog: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
}

#[cfg(test)]
#[path = "../tests/unit/src/hdr_page__tests.rs"]
mod tests;
