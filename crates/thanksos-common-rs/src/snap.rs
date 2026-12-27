//! Edge-snapped geometry for fractional scales (125 %, 150 %, 175 %).
//!
//! Rectangles are laid out in logical pixels and turned into physical ones by rounding each
//! *edge*, never the width on its own: two rectangles that touch in logical space then touch in
//! physical space too, with no 1-px seam or overlap, and borders stay uniform.

/// Physical `[x, y, w, h]` of the logical rectangle `lx, ly, lw, lh` at scale `s`.
pub fn snap_rect(lx: f32, ly: f32, lw: f32, lh: f32, s: f32) -> [i32; 4] {
    let x0 = (lx * s).round() as i32;
    let x1 = ((lx + lw) * s).round() as i32;
    let y0 = (ly * s).round() as i32;
    let y1 = ((ly + lh) * s).round() as i32;
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

/// Physical position of a logical coordinate.
pub fn snap(l: f32, s: f32) -> i32 {
    (l * s).round() as i32
}

/// Physical border width: at least one pixel, the same on every side.
pub fn snap_border(b: f32, s: f32) -> i32 {
    ((b * s).round() as i32).max(1)
}

#[cfg(test)]
#[path = "../tests/unit/src/snap__tests.rs"]
mod tests;
