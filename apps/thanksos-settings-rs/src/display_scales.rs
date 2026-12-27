//! `~/.config/thanksos/shell/display-scales.json`: the scale picked for each monitor, and whether
//! monitors of different scale are drawn natively or made the same size by the GPU.
//!
//! Settings is the only writer, `thanksos-wm` the reader: it resolves the file against the monitors it
//! sees and publishes the per-monitor table. Entries are keyed by the monitor's EDID identity, so a
//! scale follows the monitor to another port; monitors without an EDID use their output name.
//! Entries of monitors that are not connected stay, and apply again when they come back.

use std::path::{Path, PathBuf};

use thanksos_common_rs::config;
use thanksos_common_rs::edid;
use thanksos_common_rs::monitor_scale::{self as ms, ScaleMode, ScalesFile};
use serde_json::{json, Map, Value};

use crate::adv_display::DisplayOutput;
use crate::display_layout::{Monitor, Saved};

/// The file (`THANKSOS_SETTINGS_DISPLAY_SCALES` overrides it for stand-in runs).
pub fn file() -> PathBuf {
    std::env::var_os("THANKSOS_SETTINGS_DISPLAY_SCALES")
        .filter(|s| !s.is_empty())
        .map_or_else(ms::scales_file, PathBuf::from)
}

/// All keys a monitor can be stored under, most stable first (as the WM looks them up).
///
/// Two identical panels that are both on share an EDID key; theirs is qualified with the output
/// (`edid:…@DP-1`), exactly as `thanksos-wm` qualifies it, so each keeps its own scale.
fn keys_for(output: &str, outputs: &[DisplayOutput]) -> Vec<String> {
    let on: Vec<&DisplayOutput> = outputs.iter().filter(|o| o.current.is_some() || o.output == output).collect();
    let mut edids: Vec<Option<String>> = on.iter().map(|o| edid::edid_key(&o.edid_bytes)).collect();
    let places: Vec<&str> = on.iter().map(|o| o.output.as_str()).collect();
    edid::qualify_duplicate_keys(&mut edids, &places);
    let mut k = Vec::with_capacity(2);
    if let Some(e) = on.iter().position(|o| o.output == output).and_then(|i| edids[i].take()) {
        k.push(e);
    }
    k.push(format!("output:{output}"));
    k
}

/// The file as it is, `None` when there is none yet.
pub fn read(path: &Path) -> Option<ScalesFile> {
    path.is_file().then(|| ScalesFile::from_map(&config::read(path)))
}

/// Mode in use. Without a file yet: "uniform" when a monitor is GPU-scaled right now (how per-monitor
/// scales worked before), else "native".
pub fn mode_now(path: &Path, monitors: &[Monitor]) -> ScaleMode {
    read(path).map_or_else(
        || if monitors.iter().any(Monitor::scaled) { ScaleMode::Uniform } else { ScaleMode::Native },
        |f| f.mode,
    )
}

/// Mode the sign-in restore uses. Without a file yet: "uniform" when the saved monitors had different
/// scales (they were GPU-scaled then), so nothing changes for a setup made before the file existed.
pub fn mode_for_restore(saved: &[Saved]) -> ScaleMode {
    mode_for_restore_from(read(&file()), saved)
}

pub fn mode_for_restore_from(file: Option<ScalesFile>, saved: &[Saved]) -> ScaleMode {
    if let Some(f) = file {
        return f.mode;
    }
    let scales: Vec<f64> = saved.iter().filter_map(|s| s.layout.as_ref().map(|l| l.0)).collect();
    let mixed = scales.len() > 1 && scales.iter().any(|&s| (s - scales[0]).abs() > 0.001);
    if mixed { ScaleMode::Uniform } else { ScaleMode::Native }
}

/// In native mode RandR shows every monitor 1:1, so the scales come from the file: each monitor gets
/// its stored scale, the main display the session scale.
pub fn fill_native_scales(monitors: &mut [Monitor], outputs: &[DisplayOutput], file: Option<&ScalesFile>, session: f64) {
    for m in monitors.iter_mut() {
        let stored = file.and_then(|f| keys_for(&m.output, outputs).iter().find_map(|k| f.scales.get(k).copied()));
        m.scale = match stored {
            Some(pct) if !m.primary => f64::from(pct) / 100.0,
            _ => session,
        };
    }
}

/// Only the scales differ between `want` and `now` (same modes, rates, places, rotations, main
/// display, and nothing GPU-scaled): in native mode that switches no mode, so it applies at once.
pub fn scale_only(want: &[Monitor], now: &[Monitor]) -> bool {
    want.len() == now.len()
        && now.iter().all(|n| !n.scaled())
        && want.iter().all(|w| {
            now.iter().any(|n| {
                n.output == w.output
                    && (n.w, n.h, n.rect, n.primary) == (w.w, w.h, w.rect, w.primary)
                    && n.rotation == w.rotation
                    && (n.rate - w.rate).abs() < 0.06
            })
        })
}

/// Write `mode` and the scale of every monitor in `monitors`, keeping entries of monitors that are not
/// connected. A stale entry under a less stable key of the same monitor is dropped.
pub fn write(path: &Path, outputs: &[DisplayOutput], monitors: &[Monitor], mode: ScaleMode) -> Result<(), String> {
    let old = config::read(path);
    let mut list: Map<String, Value> = old.get("monitors").and_then(Value::as_object).cloned().unwrap_or_default();
    for m in monitors {
        let keys = keys_for(&m.output, outputs);
        for k in &keys[1..] {
            list.remove(k);
        }
        let label = outputs.iter().find(|o| o.output == m.output).map(|o| o.name.clone()).unwrap_or_default();
        list.insert(keys[0].clone(), json!({ "scale": m.scale, "label": label, "last_output": m.output }));
    }
    let mut ch = Map::new();
    ch.insert("version".into(), json!(1));
    ch.insert("mode".into(), json!(mode.as_str()));
    ch.insert("monitors".into(), Value::Object(list));
    config::merge_write(path, &ch, &[], true).map(|_| ())
}

/// Several monitors that do not show the same picture: only then can they differ in scale.
pub fn mixed_possible(monitors: &[Monitor]) -> bool {
    monitors.len() > 1 && !crate::display_layout::duplicated(monitors)
}

#[cfg(test)]
#[path = "../tests/unit/src/display_scales__tests.rs"]
mod tests;
