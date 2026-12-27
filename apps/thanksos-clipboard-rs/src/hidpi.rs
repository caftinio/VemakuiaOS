//! Scale of the flyout, resolved again every time it opens.
//!
//! Order (the desktop-wide rule; hotkey launches may lack the env and the live `Xft.dpi` is
//! often a stale `96`):
//! 1. `GPUI_X11_SCALE_FACTOR`, then `THANKSOS_SCALE_FACTOR` / `THANKSOS_SCALE`
//! 2. the monitor the flyout opens on, from the window manager's per-monitor table
//! 3. `~/.config/thanksos/shell/scale.json` (`XDG_CONFIG_HOME` respected)
//! 4. `Xft.dpi / 96` from the root `RESOURCE_MANAGER`
//! 5. `GDK_SCALE` / `QT_*` / XSETTINGS through the shared strict detection

use thanksos_common_rs::config;
use thanksos_common_rs::monitor_scale::ScaleMap;
use thanksos_common_rs::paths;
use thanksos_common_rs::shm_surface::detect_scale_strict;
use serde_json::Value;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

const ENV_ORDER: [&str; 3] = ["GPUI_X11_SCALE_FACTOR", "THANKSOS_SCALE_FACTOR", "THANKSOS_SCALE"];

fn sane(v: f32) -> Option<f32> {
    (v.is_finite() && (0.5..=4.0).contains(&v)).then_some(v)
}

fn parse_scale(raw: &str) -> Option<f32> {
    sane(raw.trim().replace(',', ".").parse().ok()?)
}

/// `Xft.dpi` of an X resource database string, as a scale (`192` -> `2.0`).
pub fn xft_dpi_scale(resources: &str) -> Option<f32> {
    resources.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if !k.trim().eq_ignore_ascii_case("Xft.dpi") {
            return None;
        }
        let dpi: f32 = v.trim().parse().ok()?;
        sane(dpi / 96.0)
    })
}

/// `scale.json` (`{"scale": 2.0}` or `"2.0"`).
pub fn scale_json(map: &serde_json::Map<String, Value>) -> Option<f32> {
    thanksos_common_rs::monitor_scale::shell_scale_of(map).map(|s| s as f32)
}

/// The pure order: `env` answers variable lookups, the other steps are already read.
pub fn resolve(
    env: impl Fn(&str) -> Option<String>,
    monitor: Option<f32>,
    json: Option<f32>,
    xft: Option<f32>,
    fallback: impl FnOnce() -> f32,
) -> f32 {
    ENV_ORDER
        .iter()
        .find_map(|k| env(k).as_deref().and_then(parse_scale))
        .or(monitor.and_then(sane))
        .or(json)
        .or(xft)
        .unwrap_or_else(fallback)
}

fn root_xft_scale(conn: &RustConnection, root: Window) -> Option<f32> {
    let rep = conn
        .get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 16384)
        .ok()?
        .reply()
        .ok()?;
    xft_dpi_scale(&String::from_utf8_lossy(&rep.value))
}

/// Scale for a flyout whose centre is at `at` (root coordinates). `None` = the pointer.
pub fn popup_scale(conn: &RustConnection, screen_num: usize, at: Option<(i32, i32)>) -> f32 {
    let root = conn.setup().roots[screen_num].root;
    let env = |k: &str| std::env::var(k).ok();
    if let Some(s) = ENV_ORDER.iter().find_map(|k| env(k).as_deref().and_then(parse_scale)) {
        return s;
    }
    let monitor = ScaleMap::read(conn, root).and_then(|table| {
        let (x, y) = at.or_else(|| {
            let p = conn.query_pointer(root).ok()?.reply().ok()?;
            Some((i32::from(p.root_x), i32::from(p.root_y)))
        })?;
        Some(table.at_point(x, y))
    });
    resolve(
        env,
        monitor,
        scale_json(&config::read(&paths::shell_file("scale.json"))),
        root_xft_scale(conn, root),
        || detect_scale_strict(Some(conn), screen_num),
    )
}

#[cfg(test)]
#[path = "../tests/unit/src/hidpi__tests.rs"]
mod tests;
