//! The live session's monitors (RandR) and the scale the wizard recommends for them.

use crate::plan::{MonitorMode, OOBE_SCALES};
use x11rb::connection::Connection;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::Window;

/// Diagonal in inches from the physical size, when the size looks real (EDIDs of projectors and
/// some TVs report 0, 1 cm or the aspect ratio instead).
pub fn diagonal_inches(mm_w: u32, mm_h: u32) -> Option<f64> {
    if mm_w < 100 || mm_h < 60 || mm_w > 3000 || mm_h > 2000 {
        return None;
    }
    let ratio = mm_w as f64 / mm_h as f64;
    if !(0.9..=4.0).contains(&ratio) {
        return None;
    }
    Some(((mm_w as f64).powi(2) + (mm_h as f64).powi(2)).sqrt() / 25.4)
}

/// Pixels per inch, when the physical size is known.
pub fn dpi(w: u32, h: u32, mm_w: u32, mm_h: u32) -> Option<f64> {
    let d = diagonal_inches(mm_w, mm_h)?;
    Some(((w as f64).powi(2) + (h as f64).powi(2)).sqrt() / d)
}

/// The scale ThanksOS recommends for a monitor: 4K -> 200 % (150 % on a big TV), 1440p -> 125 %
/// (more on small laptop panels), 1080p -> 100 % (125 % / 150 % on 15" / 14" laptop panels).
pub fn recommended_scale(w: u32, h: u32, mm_w: u32, mm_h: u32) -> f64 {
    let (long, short) = (w.max(h), w.min(h));
    let d = dpi(w, h, mm_w, mm_h);
    if long >= 3800 || short >= 2100 {
        return if d.is_some_and(|d| d < 120.0) { 1.5 } else { 2.0 };
    }
    if short >= 1400 {
        return match d {
            Some(d) if d >= 200.0 => 2.0,
            Some(d) if d >= 160.0 => 1.5,
            _ => 1.25,
        };
    }
    if short >= 1000 {
        return match d {
            Some(d) if d >= 150.0 => 1.5,
            Some(d) if d >= 130.0 => 1.25,
            _ => 1.0,
        };
    }
    1.0
}

/// The offered scale closest to `s`.
pub fn nearest_offered(s: f64) -> f64 {
    OOBE_SCALES.iter().copied().min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs())).unwrap_or(1.0)
}

/// Refresh rate of a RandR mode (Hz).
pub fn mode_rate(m: &randr::ModeInfo) -> f64 {
    let mut v = f64::from(m.vtotal);
    if m.mode_flags.contains(randr::ModeFlag::DOUBLE_SCAN) {
        v *= 2.0;
    }
    if m.mode_flags.contains(randr::ModeFlag::INTERLACE) {
        v /= 2.0;
    }
    let den = f64::from(m.htotal) * v;
    if den <= 0.0 {
        0.0
    } else {
        f64::from(m.dot_clock) / den
    }
}

/// Connected, active monitors (primary first).
pub fn detect_monitors<C: Connection>(conn: &C, root: Window) -> Vec<MonitorMode> {
    let Ok(Ok(res)) = conn.randr_get_screen_resources_current(root).map(|c| c.reply()) else { return Vec::new() };
    let primary = conn.randr_get_output_primary(root).ok().and_then(|c| c.reply().ok()).map(|r| r.output).unwrap_or(0);
    let mut out = Vec::new();
    for &o in &res.outputs {
        let Ok(Ok(info)) = conn.randr_get_output_info(o, res.config_timestamp).map(|c| c.reply()) else { continue };
        if info.connection != randr::Connection::CONNECTED || info.crtc == 0 {
            continue;
        }
        let Ok(Ok(crtc)) = conn.randr_get_crtc_info(info.crtc, res.config_timestamp).map(|c| c.reply()) else { continue };
        if crtc.width == 0 || crtc.height == 0 {
            continue;
        }
        let rate = res.modes.iter().find(|m| m.id == crtc.mode).map(mode_rate).unwrap_or(60.0);
        out.push(MonitorMode {
            output: String::from_utf8_lossy(&info.name).into_owned(),
            w: u32::from(crtc.width),
            h: u32::from(crtc.height),
            rate: if rate.is_finite() && rate > 1.0 { rate } else { 60.0 },
            x: i32::from(crtc.x),
            y: i32::from(crtc.y),
            primary: o == primary,
            mm_w: info.mm_width,
            mm_h: info.mm_height,
        });
    }
    if !out.iter().any(|m| m.primary) {
        if let Some(m) = out.first_mut() {
            m.primary = true;
        }
    }
    out.sort_by_key(|m| !m.primary);
    out
}

/// A monitor's short description: `2560 × 1440 @ 144 Hz`.
pub fn describe(m: &MonitorMode) -> String {
    format!("{} × {} @ {:.0} Hz", m.w, m.h, m.rate)
}

#[cfg(test)]
#[path = "../../tests/unit/src/ui/display__tests.rs"]
mod tests;
