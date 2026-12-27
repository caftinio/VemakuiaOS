//! Per-monitor scale math of the window manager, free of X so it can be tested exhaustively.
//!
//! The WM only ever *reads* RandR. It never sets a CRTC transform, a scaling filter, panning or a
//! mode: every output scans out 1:1, the main (gaming) output included. A frame on a 100 % monitor is
//! drawn by the same code a 100 %-only session uses, so it is pixel-identical to it.

use thanksos_common_rs::monitor_scale::rescale_len;

/// Client size at `to` for a window whose logical size is `logical`.
pub fn client_size(logical: (f64, f64), to: f32) -> (i32, i32) {
    (rescale_len(logical.0, f64::from(to)), rescale_len(logical.1, f64::from(to)))
}

/// Frame origin after a dragged window changed scale from `from` to `to` under the pointer.
///
/// The pointer stays on the same logical point of the title bar: the grab offset from the frame
/// corner is kept in logical px. `follow_x` is false for windows whose client keeps its size (not
/// per-monitor aware): their width barely changes, so the horizontal offset stays as it is.
pub fn drag_anchor(pointer: (i32, i32), frame: (i32, i32), from: f32, to: f32, follow_x: bool) -> (i32, i32) {
    let r = f64::from(to) / f64::from(from);
    let off = |p: i32, o: i32| (f64::from(p - o) * r).round() as i32;
    let x = if follow_x { pointer.0 - off(pointer.0, frame.0) } else { frame.0 };
    (x, pointer.1 - off(pointer.1, frame.1))
}

/// Logical offset from the corner of monitor `a` placed at the same logical spot of monitor `b`
/// (programmatic moves between monitors of different scale).
pub fn transfer_point(p: (i32, i32), a: (i32, i32), b: (i32, i32), from: f32, to: f32) -> (i32, i32) {
    let r = f64::from(to) / f64::from(from);
    (b.0 + (f64::from(p.0 - a.0) * r).round() as i32, b.1 + (f64::from(p.1 - a.1) * r).round() as i32)
}

#[cfg(test)]
#[path = "../tests/unit/src/dpi__tests.rs"]
mod tests;
