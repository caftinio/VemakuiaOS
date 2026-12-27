//! Pure-math UI kernels: analytical signed distance fields (squircles, circles), exact
//! anti-aliased coverage, squircle scanline insets for X11 SHAPE masks, and an OKLCH
//! perceptual colour engine (Björn Ottosson's Oklab matrices, no external crates).
//!
//! Everything here is a pure function of its inputs (no X connection, no globals), so it is
//! cheap to unit-test and safe to call from any paint path.
//!
//! * **Squircles** are superellipse corners: the corner arc is the unit ball of the `L_n`
//!   norm instead of a circle. `n = 2` is the classic circular arc, `n = 4` (the default,
//!   [`SQUIRCLE_N`]) gives continuous curvature where the arc meets the straight edge, so
//!   rounded cards and pills never show the visible "kink" of a circular corner.
//! * **Coverage** is `0.5 - distance` clamped to `0..=1` at the pixel centre: fully inside
//!   pixels get exactly the fill colour, the one-pixel rim in between is blended, so curves
//!   stay crisp at 100 %, 150 % and 200 % without going soft.
//! * **OKLCH** is the cylindrical form of Oklab (L = perceived lightness `0..=1`, C = chroma,
//!   h = hue in degrees). Hover tints, borders and readable foregrounds are derived there,
//!   so extreme custom accents (neon yellow, pure black, hot pink) never turn muddy or
//!   invisible.
//!
//! Iron Rule #1: nothing here is ever used to round the THANKSOS 3x3 logo; `r <= 0` always
//! yields the exact sharp box.

use thanksos_common_rs::shm_surface::ShmSurface;

/// RGB triple (`(r, g, b)`, 8 bit per channel).
pub type Rgb = (u8, u8, u8);

/// Default superellipse exponent: continuous-curvature squircle corners.
pub const SQUIRCLE_N: f32 = 4.0;

/// Floating window contour shared by the WM and client-painted borders.
/// An exponent above two gives zero curvature at the straight-edge joins.
pub const WINDOW_N: f32 = 3.10;

/// Maximum logical window corner radius (`0.0..=23.6` lpx) supported across SSD & CSD frames.
pub const MAX_WINDOW_RADIUS_LPX: f32 = 23.6;

/// 4x4 ordered Bayer matrix for smooth 8-bit shadow dithering with zero banding.
const BAYER_4X4: [u8; 16] = [
    0, 8, 2, 10,
    12, 4, 14, 6,
    3, 11, 1, 9,
    15, 7, 13, 5,
];

/// T91 3-layer Gaussian outer drop-shadow parameters (`[ambient, mid, contact]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct T91ShadowParams {
    pub sigma1_lpx: f32,
    pub dy1_lpx: f32,
    pub amp1: f32,
    pub sigma2_lpx: f32,
    pub dy2_lpx: f32,
    pub amp2: f32,
    pub sigma0_lpx: f32,
    pub amp0: f32,
}

impl T91ShadowParams {
    pub const ACTIVE: Self = Self {
        sigma1_lpx: 3.4,
        dy1_lpx: 2.6,
        amp1: 0.16,
        sigma2_lpx: 1.1,
        dy2_lpx: 0.7,
        amp2: 0.13,
        sigma0_lpx: 0.65,
        amp0: 0.08,
    };

    pub const INACTIVE: Self = Self {
        sigma1_lpx: 2.4,
        dy1_lpx: 1.4,
        amp1: 0.09,
        sigma2_lpx: 0.85,
        dy2_lpx: 0.5,
        amp2: 0.07,
        sigma0_lpx: 0.65,
        amp0: 0.04,
    };

    #[inline]
    pub const fn for_focus(active: bool) -> Self {
        if active { Self::ACTIVE } else { Self::INACTIVE }
    }
}

/// T91 outer shadow pads `(left, right, top, bottom)` in physical pixels for `scale` (`12/8/16 lpx`).
#[inline]
pub fn t91_shadow_pads(scale: f32) -> (i32, i32, i32, i32) {
    let s = scale.max(1.0);
    let side = (12.0 * s).round() as i32;
    let top = (8.0 * s).round() as i32;
    let bottom = (16.0 * s).round() as i32;
    (side.max(4), side.max(4), top.max(4), bottom.max(6))
}

/// T91 outer edge fade span in physical pixels (`(3 * scale).max(2)`), guaranteeing literal `0`
/// alpha at the outermost strip boundary (`edge_min == 255` over `#FFFFFF`).
#[inline]
pub fn t91_edge_fade_px(scale: f32) -> i32 {
    (3.0 * scale.max(1.0)).round().max(2.0) as i32
}

/// Smooth C1 outer-edge fade multiplier `[0.0, 1.0]` at integer distance `dist_from_outer >= 0`
/// from the strip's free outer boundary (`0` -> literal `0.0`, `>= fade_px` -> `1.0`).
#[inline]
pub fn t91_edge_fade_factor(dist_from_outer: i32, fade_px: i32) -> f32 {
    if dist_from_outer <= 0 {
        return 0.0;
    }
    if fade_px <= 1 || dist_from_outer >= fade_px {
        return 1.0;
    }
    let t = (dist_from_outer as f32 / fade_px as f32).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Exact horizontal half-width at height `dy` of the superellipse `|x|^n + |y|^n = rad^n`.
#[inline]
pub fn superellipse_dx(rad: f32, dy: f32, n: f32) -> f32 {
    if rad <= 0.0 {
        return 0.0;
    }
    let dy = dy.abs();
    if dy <= 0.0 {
        return rad;
    }
    if dy >= rad {
        return 0.0;
    }
    if n == 2.0 {
        (rad * rad - dy * dy).max(0.0).sqrt()
    } else if n == 4.0 {
        let (r2, d2) = (rad * rad, dy * dy);
        (r2 * r2 - d2 * d2).max(0.0).sqrt().sqrt()
    } else {
        (rad.powf(n) - dy.powf(n)).max(0.0).powf(1.0 / n)
    }
}

/// Shared G2 window box SDF (`WINDOW_N = 3.10`, `r <= 0.0` is crisp `90°` sharp).
#[inline]
pub fn g2_window_sdf(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let (hx, hy) = (w * 0.5, h * 0.5);
    sdf_squircle_box(px, py, hx, hy, hx, hy, r, WINDOW_N)
}

/// Shared G2 upper-left corner SDF (`WINDOW_N = 3.10`) in canonical `(px, py)` corner coords.
#[inline]
pub fn g2_corner_sdf(px: f32, py: f32, r: f32) -> f32 {
    if r <= 0.0 || px >= r || py >= r {
        return -px.min(py);
    }
    sdf_squircle_box(px, py, r, r, r, r, r, WINDOW_N)
}

/// Sub-pixel integrated outer coverage of the G2 window corner at canonical `(ux, uy)` for
/// continuous radius `r` (`0.0..=23.6 * scale`). Folding about `x = y` keeps mirrors exact.
#[inline]
pub fn g2_outer_coverage(ux: i32, uy: i32, r: f32, distance: f32) -> f32 {
    if r <= 0.0 {
        return if ux >= 0 && uy >= 0 { 1.0 } else { 0.0 };
    }
    if distance.abs() > std::f32::consts::FRAC_1_SQRT_2 || (ux.max(uy) as f32) >= r {
        return aa_coverage(distance);
    }
    let u = r - ux.max(uy) as f32;
    let v = r - uy.min(ux) as f32;
    let mut area = 0.0f32;
    for i in 0..8 {
        let offset = (u - (i as f32 + 0.5) / 8.0).max(0.0);
        let span = superellipse_dx(r, offset, WINDOW_N);
        area += (span - v + 1.0).clamp(0.0, 1.0);
    }
    area / 8.0
}

/// Evaluate the T91 3-layer analytical Gaussian outer drop shadow alpha at `(lx, ly)` in window
/// coordinates (`[0..w] x [0..h]` with G2 corner radius `r`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn t91_shadow_alpha(
    lx: f32,
    ly: f32,
    w: f32,
    h: f32,
    r: f32,
    scale: f32,
    active: bool,
    edge_fade_factor: f32,
) -> f32 {
    if edge_fade_factor <= 0.0 {
        return 0.0;
    }
    let p = T91ShadowParams::for_focus(active);
    let s = scale.max(1.0);
    let d0 = g2_window_sdf(lx, ly, w, h, r).max(0.0);
    let d1 = g2_window_sdf(lx, ly - p.dy1_lpx * s, w, h, r).max(0.0);
    let d2 = g2_window_sdf(lx, ly - p.dy2_lpx * s, w, h, r).max(0.0);
    let s1 = p.sigma1_lpx * s;
    let s2 = p.sigma2_lpx * s;
    let s0 = p.sigma0_lpx * s;
    let a1 = p.amp1 * (-d1 * d1 / (2.0 * s1 * s1)).exp();
    let a2 = p.amp2 * (-d2 * d2 / (2.0 * s2 * s2)).exp();
    let a0 = p.amp0 * (-d0 * d0 / (2.0 * s0 * s0)).exp();
    let raw = 1.0 - (1.0 - a1) * (1.0 - a2) * (1.0 - a0);
    (raw * edge_fade_factor).clamp(0.0, 1.0)
}

/// Blend T91 shadow `alpha` over `bg` at screen/strip pixel `(px, py)` with 4x4 Bayer dithering.
/// Leaves `bg` bit-identical whenever `alpha <= 0.0005` (`edge_min == 255` over `#FFFFFF`).
#[inline]
pub fn t91_apply_shadow_rgb(bg: Rgb, alpha: f32, px: i32, py: i32) -> Rgb {
    if alpha <= 0.0005 {
        return bg;
    }
    let keep = (1.0 - alpha).clamp(0.0, 1.0);
    let bayer = BAYER_4X4[(((py & 3) * 4 + (px & 3)) as usize) & 15] as f32;
    let dither = (bayer - 7.5) * (1.0 / 16.0) * (alpha * 4.0).min(1.0);
    let ch = |v: u8| ((f32::from(v) * keep + dither).round().clamp(0.0, 255.0)) as u8;
    (ch(bg.0), ch(bg.1), ch(bg.2))
}

/// WCAG 2.x AA contrast for normal text.
pub const WCAG_AA: f32 = 4.5;

// -------------------------------------------------------------------------------------------------
// Analytical SDF primitives
// -------------------------------------------------------------------------------------------------

/// `(a^n + b^n)^(1/n)` for non-negative `a`, `b`, with exact fast paths for `n = 2` and `n = 4`.
#[inline]
fn ln_norm(a: f32, b: f32, n: f32) -> f32 {
    if n == 2.0 {
        a.hypot(b)
    } else if n == 4.0 {
        let (a2, b2) = (a * a, b * b);
        (a2 * a2 + b2 * b2).sqrt().sqrt()
    } else {
        (a.powf(n) + b.powf(n)).powf(1.0 / n)
    }
}

/// Signed distance from `(px, py)` to a box centred on `(cx, cy)` with half extents
/// `(hx, hy)` whose corners are superellipse arcs of radius `r` and exponent `n`
/// (negative inside, positive outside, in pixels).
///
/// * `r <= 0.0` is the exact sharp box (Iron Rule #1 / Classic geometry).
/// * `n = 2.0` is the exact circular rounded box.
/// * `n > 2.0` uses the first-order distance `(‖q‖ₙ - r) / |∇‖q‖ₙ|`, which is exact on the
///   straight edges and on the curve itself (the zero set), and within a small fraction of
///   a pixel across the anti-aliased rim. Deep inside the arc the gradient correction fades
///   out, keeping the field continuous and monotonic.
#[allow(clippy::too_many_arguments)]
pub fn sdf_squircle_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32, n: f32) -> f32 {
    let (hx, hy) = (hx.max(0.0), hy.max(0.0));
    let (ax, ay) = ((px - cx).abs(), (py - cy).abs());
    let r = r.min(hx).min(hy);
    if r <= 0.0 {
        let (qx, qy) = (ax - hx, ay - hy);
        return qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0);
    }
    let n = if n.is_finite() && n >= 1.0 { n } else { SQUIRCLE_N };
    let (qx, qy) = (ax - (hx - r), ay - (hy - r));
    if qx > 0.0 && qy > 0.0 {
        let norm = ln_norm(qx, qy, n);
        // Gradient of the L_n norm: ((qx/N)^(n-1), (qy/N)^(n-1)); its length is 1 for n = 2.
        let g = if n == 2.0 {
            1.0
        } else {
            let (u, v) = (qx / norm, qy / norm);
            let e = n - 1.0;
            let (gu, gv) = if n == 4.0 { (u * u * u, v * v * v) } else { (u.powf(e), v.powf(e)) };
            gu.hypot(gv).max(1e-6)
        };
        // Fade the gradient correction in from the arc centre (where the direction is
        // undefined and the straight branches have |∇| = 1) to the curve, so the field stays
        // continuous and monotonic inside while being first-order exact on the rim.
        let w = (norm / r).min(1.0);
        (norm - r) / (1.0 + (g - 1.0) * w)
    } else {
        qx.max(qy) - r
    }
}

/// Signed distance from `(px, py)` to the circle of radius `r` centred on `(cx, cy)`.
#[inline]
pub fn sdf_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

/// Pixel coverage of a shape whose signed distance at the pixel centre is `dist`:
/// `1.0` fully inside, `0.0` fully outside, linear across the one-pixel rim.
#[inline]
pub fn aa_coverage(dist: f32) -> f32 {
    (0.5 - dist).clamp(0.0, 1.0)
}

/// Pixels cut from the start of a corner scanline of a squircle mask.
///
/// `dy` is the vertical distance from the scanline's pixel centre to the corner arc's
/// centre row (`r - row - 0.5` for row `row` counted from the curved edge); a pixel stays
/// when its centre lies inside the curve. With `n = 2.0` this is bit-identical to the
/// circular `thanksos_common_rs::window_geom::rounded_shape_rects` scanlines, so SHAPE masks and
/// painted fills share one geometry. Pure arithmetic: a whole `r`-row corner takes well
/// under the 2 µs budget of a resize.
pub fn squircle_inset_x(dy: f32, r: f32, n: f32) -> i32 {
    if r <= 0.0 {
        return 0;
    }
    let dy = dy.abs();
    let dx = if dy >= r {
        0.0
    } else if n == 2.0 {
        (r * r - dy * dy).max(0.0).sqrt()
    } else {
        let n = if n.is_finite() && n >= 1.0 { n } else { SQUIRCLE_N };
        if n == 4.0 {
            let (r2, d2) = (r * r, dy * dy);
            (r2 * r2 - d2 * d2).max(0.0).sqrt().sqrt()
        } else {
            (r.powf(n) - dy.powf(n)).max(0.0).powf(1.0 / n)
        }
    };
    (r - dx - 0.5).ceil().max(0.0) as i32
}

// -------------------------------------------------------------------------------------------------
// Anti-aliased squircle fill / stroke on ShmSurface
// -------------------------------------------------------------------------------------------------

#[inline]
fn blend_px(buf: &mut [u8], idx: usize, col: Rgb, alpha: f32) {
    if alpha <= 0.001 {
        return;
    }
    if alpha >= 0.999 {
        buf[idx] = col.2;
        buf[idx + 1] = col.1;
        buf[idx + 2] = col.0;
        buf[idx + 3] = 255;
        return;
    }
    let mix = |d: u8, s: u8| (f32::from(d) + (f32::from(s) - f32::from(d)) * alpha).round().clamp(0.0, 255.0) as u8;
    buf[idx] = mix(buf[idx], col.2);
    buf[idx + 1] = mix(buf[idx + 1], col.1);
    buf[idx + 2] = mix(buf[idx + 2], col.0);
    buf[idx + 3] = 255;
}

/// Continue an existing rectangular client border around the four corners using the shared
/// concentric G2 window curve (`WINDOW_N = 3.10`). The WM clips the exterior and blends the
/// outer rim, so only the inner edge needs coverage here. Never repaint the rest of the client.
pub fn paint_csd_corners(surf: &mut ShmSurface, radius: i32, border: i32, color: Rgb) {
    paint_csd_corners_f(surf, radius.max(0) as f32, border, color);
}

/// Continuous-radius variant of [`paint_csd_corners`] (`radius` in physical px).
pub fn paint_csd_corners_f(surf: &mut ShmSurface, radius: f32, border: i32, color: Rgb) {
    let (w, h) = (surf.width() as i32, surf.height() as i32);
    let rf = radius.min((w.min(h) / 2) as f32).max(0.0);
    let r = rf.ceil() as i32;
    if rf <= border as f32 || border <= 0 {
        return;
    }
    let bf = border as f32;
    let buf = surf.pixels_mut();
    for y in border..r {
        for x in border..r {
            let sd_outer = g2_corner_sdf(x as f32 + 0.5, y as f32 + 0.5, rf);
            let d = sd_outer + bf;
            if d > -0.5 {
                let border_cov = aa_coverage(-d);
                for row in [y, h - 1 - y] {
                    for col in [x, w - 1 - x] {
                        blend_px(buf, (row * w + col) as usize * 4, color, border_cov);
                    }
                }
            }
        }
    }
}

/// Clip `(x, y, w, h)` to the surface: `(x0, y0, x1, y1)` or `None` when nothing is visible.
fn clip(surf: &ShmSurface, x: i32, y: i32, w: i32, h: i32) -> Option<(i32, i32, i32, i32)> {
    let (sw, sh) = (surf.width() as i32, surf.height() as i32);
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + w).min(sw), (y + h).min(sh));
    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
}

/// Anti-aliased filled squircle box (`r` physical px, exponent `n`). `r <= 0` is a plain
/// sharp rectangle; the radius is clamped to half the short side.
///
/// Rows between the corners are flat span fills; only the `2r` corner rows evaluate the
/// distance field.
#[allow(clippy::too_many_arguments)]
pub fn fill_squircle_rect(surf: &mut ShmSurface, x: i32, y: i32, w: i32, h: i32, r: i32, n: f32, col: Rgb) {
    if w <= 0 || h <= 0 {
        return;
    }
    let r = r.clamp(0, (w.min(h) / 2).max(0));
    if r == 0 {
        surf.fill_rect(x, y, w, h, col);
        return;
    }
    let Some((x0, y0, x1, y1)) = clip(surf, x, y, w, h) else { return };
    let (hx, hy) = (w as f32 * 0.5, h as f32 * 0.5);
    let (cx, cy) = (x as f32 + hx, y as f32 + hy);
    let rf = r as f32;
    let stride = surf.width() as usize;
    let mut flat_rows = Vec::new();
    {
        let buf = surf.pixels_mut();
        for py in y0..y1 {
            if py >= y + r && py < y + h - r {
                flat_rows.push(py);
                continue;
            }
            let fy = py as f32 + 0.5;
            let row = py as usize * stride;
            for px in x0..x1 {
                let d = sdf_squircle_box(px as f32 + 0.5, fy, cx, cy, hx, hy, rf, n);
                blend_px(buf, (row + px as usize) * 4, col, aa_coverage(d));
            }
        }
    }
    if let (Some(&a), Some(&b)) = (flat_rows.first(), flat_rows.last()) {
        surf.fill_rect(x0, a, x1 - x0, b - a + 1, col);
    }
}

/// Anti-aliased squircle border of `thickness` px drawn inside the box edge.
#[allow(clippy::too_many_arguments)]
pub fn stroke_squircle_rect(
    surf: &mut ShmSurface,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    thickness: i32,
    n: f32,
    col: Rgb,
) {
    if w <= 0 || h <= 0 || thickness <= 0 {
        return;
    }
    let r = r.clamp(0, (w.min(h) / 2).max(0));
    if r == 0 {
        surf.stroke_rect(x, y, w, h, thickness, col);
        return;
    }
    let Some((x0, y0, x1, y1)) = clip(surf, x, y, w, h) else { return };
    let (hx, hy) = (w as f32 * 0.5, h as f32 * 0.5);
    let (cx, cy) = (x as f32 + hx, y as f32 + hy);
    let (rf, t) = (r as f32, thickness as f32);
    // Beyond `band` px from the left / right edge (outside corner rows) coverage is zero.
    let band = r.max(thickness + 1);
    let stride = surf.width() as usize;
    let buf = surf.pixels_mut();
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let row = py as usize * stride;
        let mut px_at = |px: i32| {
            let d = sdf_squircle_box(px as f32 + 0.5, fy, cx, cy, hx, hy, rf, n);
            let cov = aa_coverage(d).min(aa_coverage(-d - t));
            blend_px(buf, (row + px as usize) * 4, col, cov);
        };
        if py < y + band || py >= y + h - band {
            (x0..x1).for_each(&mut px_at);
        } else {
            (x0..(x + band).min(x1)).for_each(&mut px_at);
            ((x + w - band).max(x0).max((x + band).min(x1))..x1).for_each(&mut px_at);
        }
    }
}

/// Anti-aliased filled circle (traffic-light dots, radio knobs).
pub fn fill_circle(surf: &mut ShmSurface, cx: f32, cy: f32, r: f32, col: Rgb) {
    if r <= 0.0 {
        return;
    }
    let reach = r.ceil() as i32 + 1;
    let (bx, by) = (cx.floor() as i32 - reach, cy.floor() as i32 - reach);
    let Some((x0, y0, x1, y1)) = clip(surf, bx, by, 2 * reach + 2, 2 * reach + 2) else { return };
    let stride = surf.width() as usize;
    let buf = surf.pixels_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sdf_circle(px as f32 + 0.5, py as f32 + 0.5, cx, cy, r);
            blend_px(buf, (py as usize * stride + px as usize) * 4, col, aa_coverage(d));
        }
    }
}

// -------------------------------------------------------------------------------------------------
// OKLCH perceptual colour engine
// -------------------------------------------------------------------------------------------------

#[inline]
fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear sRGB (`0..=1`) → Oklab `(L, a, b)`.
fn linear_to_oklab(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

/// Oklab `(L, a, b)` → linear sRGB (may fall outside `0..=1` when out of gamut).
fn oklab_to_linear(lab_l: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l = lab_l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m = lab_l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s = lab_l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    (
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    )
}

fn lch_to_linear(l: f64, c: f64, h_deg: f64) -> (f64, f64, f64) {
    let h = h_deg.to_radians();
    oklab_to_linear(l, c * h.cos(), c * h.sin())
}

fn in_gamut((r, g, b): (f64, f64, f64)) -> bool {
    const EPS: f64 = 1e-5;
    (-EPS..=1.0 + EPS).contains(&r) && (-EPS..=1.0 + EPS).contains(&g) && (-EPS..=1.0 + EPS).contains(&b)
}

/// 8-bit sRGB → OKLCH `(L 0..=1, C >= 0, h degrees 0..360)`.
pub fn srgb_to_oklch(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let lin = |c: u8| srgb_to_linear(f64::from(c) / 255.0);
    let (l, a, bb) = linear_to_oklab(lin(r), lin(g), lin(b));
    let c = a.hypot(bb);
    let h = if c < 1e-7 { 0.0 } else { bb.atan2(a).to_degrees().rem_euclid(360.0) };
    (l as f32, c as f32, h as f32)
}

/// OKLCH → 8-bit sRGB with gamut clipping that keeps lightness and hue: chroma is reduced
/// (binary search) until the colour fits the sRGB cube, so an over-saturated request never
/// shifts hue or lightness the way per-channel clamping does.
pub fn oklch_to_srgb(l: f32, c: f32, h: f32) -> (u8, u8, u8) {
    let l = f64::from(l).clamp(0.0, 1.0);
    let c = f64::from(c).max(0.0);
    let h = f64::from(h);
    let mut lin = lch_to_linear(l, c, h);
    if !in_gamut(lin) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..28 {
            let mid = (lo + hi) * 0.5;
            if in_gamut(lch_to_linear(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lin = lch_to_linear(l, lo, h);
    }
    let to8 = |v: f64| (linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to8(lin.0), to8(lin.1), to8(lin.2))
}

/// WCAG relative luminance of an 8-bit sRGB colour (`0..=1`).
pub fn relative_luminance((r, g, b): Rgb) -> f32 {
    let lin = |c: u8| srgb_to_linear(f64::from(c) / 255.0);
    (0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)) as f32
}

/// WCAG contrast ratio between two colours (`1.0..=21.0`).
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Perceptual distance (Euclidean ΔE in Oklab) between two colours; ~0.02 is just noticeable.
pub fn delta_e_ok(a: Rgb, b: Rgb) -> f32 {
    let lab = |c: Rgb| {
        let lin = |v: u8| srgb_to_linear(f64::from(v) / 255.0);
        linear_to_oklab(lin(c.0), lin(c.1), lin(c.2))
    };
    let (p, q) = (lab(a), lab(b));
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt() as f32
}

/// Foreground for text / glyphs on `bg` that always meets WCAG AA (≥ 4.5 : 1).
///
/// Prefers a near-white or near-black ink lightly tinted with the background's own hue (it
/// reads as part of the theme rather than a pasted-on grey) and falls back to pure white or
/// black, whichever contrasts more. Pure white / black reach at least 4.58 : 1 on every
/// sRGB colour, so the guarantee holds for any accent: neon yellow, cyan, hot pink, black.
pub fn readable_fg_for(bg: Rgb) -> Rgb {
    let (_, c, h) = srgb_to_oklch(bg.0, bg.1, bg.2);
    let on_white = contrast_ratio(bg, (255, 255, 255));
    let on_black = contrast_ratio(bg, (0, 0, 0));
    let tint_c = (c * 0.25).min(0.03);
    let tinted = if on_white >= on_black { oklch_to_srgb(0.985, tint_c, h) } else { oklch_to_srgb(0.16, tint_c, h) };
    if contrast_ratio(bg, tinted) >= WCAG_AA + 0.2 {
        tinted
    } else if on_white >= on_black {
        (255, 255, 255)
    } else {
        (0, 0, 0)
    }
}

/// Step `l` by `step` towards lighter (`dir > 0`) or darker; flips direction when the step
/// would leave the usable range, so a hover on pure white / pure black still shows.
fn step_lightness(l: f32, step: f32, lighter: bool) -> f32 {
    let up = (l + step).min(0.99);
    let down = (l - step).max(0.0);
    if lighter {
        if l + step <= 0.985 { up } else { down }
    } else if l - step >= 0.03 {
        down
    } else {
        up
    }
}

/// Hover tint for a surface `bg` carrying the theme `accent`: a small, perceptually uniform
/// lightness step (lighter on dark themes, darker on light ones) with a touch of the accent's
/// hue. Works for any accent: grey accents only shift lightness, neon accents are capped in
/// chroma so the hover never glows or turns muddy.
pub fn derive_hover_tint(bg: Rgb, accent: Rgb, is_dark: bool) -> Rgb {
    let (bl, bc, bh) = srgb_to_oklch(bg.0, bg.1, bg.2);
    let (_, ac, ah) = srgb_to_oklch(accent.0, accent.1, accent.2);
    let l = step_lightness(bl, if is_dark { 0.07 } else { 0.055 }, is_dark);
    let (c, h) = if ac > 0.02 {
        (bc + (ac.min(0.12) - bc) * 0.3, ah)
    } else {
        (bc, bh)
    };
    oklch_to_srgb(l, c.max(0.0), h)
}

/// Hairline border for a surface `bg`: a clear lightness step away from the surface (lighter
/// on dark themes, darker on light ones) in the surface's own hue, so borders stay visible on
/// pure black and pure white and never vanish into saturated surfaces.
pub fn derive_border_for(bg: Rgb, is_dark: bool) -> Rgb {
    let (l, c, h) = srgb_to_oklch(bg.0, bg.1, bg.2);
    let l2 = step_lightness(l, if is_dark { 0.16 } else { 0.14 }, is_dark);
    oklch_to_srgb(l2, (c * 0.8).min(0.08), h)
}

#[cfg(test)]
#[path = "../tests/unit/src/math_ui__tests.rs"]
mod tests;
