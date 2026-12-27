//! Runtime-dispatched SIMD span kernels for 32-bit BGRA software rendering.
//!
//! One universal binary: on `x86_64` CPUs with AVX2 (`x86-64-v3`, 2013+) the hot per-pixel
//! row loops run 8 pixels (32 bytes) per iteration; every other CPU (and every unaligned
//! tail pixel) uses the scalar reference. Both paths are **bit-for-bit identical** — the
//! unit tests below compare them directly.
//!
//! Detection runs once and is cached in an `AtomicU8`. `THANKSOS_NO_SIMD=1` forces the scalar
//! path (debugging / A-B comparisons).

use std::sync::atomic::{AtomicU8, Ordering};

const LEVEL_UNKNOWN: u8 = 0;
const LEVEL_SCALAR: u8 = 1;
const LEVEL_AVX2: u8 = 2;

static LEVEL: AtomicU8 = AtomicU8::new(LEVEL_UNKNOWN);

#[cold]
fn detect_level() -> u8 {
    let forced_off = std::env::var_os("THANKSOS_NO_SIMD").is_some_and(|v| !v.is_empty() && v != "0");
    #[cfg(target_arch = "x86_64")]
    let lvl = if !forced_off && std::arch::is_x86_feature_detected!("avx2") {
        LEVEL_AVX2
    } else {
        LEVEL_SCALAR
    };
    #[cfg(not(target_arch = "x86_64"))]
    let lvl = {
        let _ = forced_off;
        LEVEL_SCALAR
    };
    LEVEL.store(lvl, Ordering::Relaxed);
    lvl
}

/// `true` when the AVX2 kernels are active on this CPU (cached after the first call).
#[inline]
pub fn avx2_active() -> bool {
    let lvl = match LEVEL.load(Ordering::Relaxed) {
        LEVEL_UNKNOWN => detect_level(),
        l => l,
    };
    lvl == LEVEL_AVX2
}

/// Human-readable name of the active kernel set (`"avx2"` or `"scalar"`).
pub fn active_kernel_name() -> &'static str {
    if avx2_active() {
        "avx2"
    } else {
        "scalar"
    }
}

/// Exact `floor(x / 255)` for `x <= 65534`; scalar model of `avx2::div255_epu16`
/// (proved exhaustively over the blend range by the tests).
#[cfg(test)]
#[inline(always)]
fn div255(x: u32) -> u32 {
    (x + 1 + (x >> 8)) >> 8
}

// ---------------------------------------------------------------------------
// Public dispatchers
// ---------------------------------------------------------------------------

/// Fill every whole BGRA pixel of `dst` with `pat` (`[b, g, r, a]`).
#[inline]
pub fn fill_bgra(dst: &mut [u8], pat: [u8; 4]) {
    #[cfg(target_arch = "x86_64")]
    if avx2_active() && dst.len() >= 32 {
        // SAFETY: AVX2 support was verified at runtime.
        unsafe { avx2::fill_bgra(dst, pat) };
        return;
    }
    scalar::fill_bgra(dst, pat);
}

/// Blend constant `rgb` with 8-bit `alpha` over a BGRA span (alpha byte forced to 255):
/// `out = (src * a + dst * (255 - a) + 127) / 255` per channel.
#[inline]
pub fn blend_const_u8(dst: &mut [u8], rgb: (u8, u8, u8), alpha: u8) {
    #[cfg(target_arch = "x86_64")]
    if avx2_active() && dst.len() >= 32 {
        // SAFETY: AVX2 support was verified at runtime.
        unsafe { avx2::blend_const_u8(dst, rgb, alpha) };
        return;
    }
    scalar::blend_const_u8(dst, rgb, alpha);
}

/// Float blend of constant `rgb` over a BGRA span, identical to `modern_ui`'s per-pixel
/// `blend_px` for `0.001 < alpha < 0.999`: `round(dst * (1 - a) + src * a)`, alpha byte 255.
#[inline]
pub fn blend_const_f32(dst: &mut [u8], rgb: (u8, u8, u8), alpha: f32) {
    #[cfg(target_arch = "x86_64")]
    if avx2_active() && dst.len() >= 32 {
        // SAFETY: AVX2 support was verified at runtime.
        unsafe { avx2::blend_const_f32(dst, rgb, alpha) };
        return;
    }
    scalar::blend_const_f32(dst, rgb, alpha);
}

/// Composite a straight-alpha RGBA source row over a BGRA destination row of the same
/// pixel count: `a == 0` leaves the pixel untouched, otherwise
/// `out = (src * a + dst * (255 - a) + 127) / 255` with alpha byte 255.
#[inline]
pub fn blit_rgba_over_bgra(dst: &mut [u8], src_rgba: &[u8]) {
    #[cfg(target_arch = "x86_64")]
    if avx2_active() && dst.len() >= 32 && src_rgba.len() >= 32 {
        // SAFETY: AVX2 support was verified at runtime.
        unsafe { avx2::blit_rgba_over_bgra(dst, src_rgba) };
        return;
    }
    scalar::blit_rgba_over_bgra(dst, src_rgba);
}

/// Darken a BGRA span: `c = c * keep / 255` (floor) per channel, alpha byte 255.
/// `keep > 255` keeps the historical `as u8` wrap-around and always uses the scalar path.
#[inline]
pub fn dim_bgra(dst: &mut [u8], keep: u32) {
    #[cfg(target_arch = "x86_64")]
    if keep <= 255 && avx2_active() && dst.len() >= 32 {
        // SAFETY: AVX2 support was verified at runtime.
        unsafe { avx2::dim_bgra(dst, keep as u8) };
        return;
    }
    scalar::dim_bgra(dst, keep);
}

// ---------------------------------------------------------------------------
// Scalar reference kernels (also used for tails)
// ---------------------------------------------------------------------------

pub mod scalar {
    pub fn fill_bgra(dst: &mut [u8], pat: [u8; 4]) {
        for px in dst.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&pat);
        }
    }

    pub fn blend_const_u8(dst: &mut [u8], rgb: (u8, u8, u8), alpha: u8) {
        let au = alpha as u32;
        let inv = 255 - au;
        let sb = rgb.2 as u32 * au;
        let sg = rgb.1 as u32 * au;
        let sr = rgb.0 as u32 * au;
        for px in dst.as_chunks_mut::<4>().0 {
            px[0] = ((sb + px[0] as u32 * inv + 127) / 255) as u8;
            px[1] = ((sg + px[1] as u32 * inv + 127) / 255) as u8;
            px[2] = ((sr + px[2] as u32 * inv + 127) / 255) as u8;
            px[3] = 255;
        }
    }

    pub fn blend_const_f32(dst: &mut [u8], rgb: (u8, u8, u8), alpha: f32) {
        let inv = 1.0 - alpha;
        let cb = rgb.2 as f32 * alpha;
        let cg = rgb.1 as f32 * alpha;
        let cr = rgb.0 as f32 * alpha;
        for px in dst.as_chunks_mut::<4>().0 {
            px[0] = ((px[0] as f32) * inv + cb).round().clamp(0.0, 255.0) as u8;
            px[1] = ((px[1] as f32) * inv + cg).round().clamp(0.0, 255.0) as u8;
            px[2] = ((px[2] as f32) * inv + cr).round().clamp(0.0, 255.0) as u8;
            px[3] = 255;
        }
    }

    pub fn blit_rgba_over_bgra(dst: &mut [u8], src_rgba: &[u8]) {
        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src_rgba.as_chunks::<4>().0.iter()) {
            let a = s[3] as u32;
            if a == 0 {
                continue;
            }
            if a == 255 {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 255;
            } else {
                let inv = 255 - a;
                d[0] = ((s[2] as u32 * a + d[0] as u32 * inv + 127) / 255) as u8;
                d[1] = ((s[1] as u32 * a + d[1] as u32 * inv + 127) / 255) as u8;
                d[2] = ((s[0] as u32 * a + d[2] as u32 * inv + 127) / 255) as u8;
                d[3] = 255;
            }
        }
    }

    pub fn dim_bgra(dst: &mut [u8], keep: u32) {
        for px in dst.as_chunks_mut::<4>().0 {
            px[0] = ((px[0] as u32 * keep) / 255) as u8;
            px[1] = ((px[1] as u32 * keep) / 255) as u8;
            px[2] = ((px[2] as u32 * keep) / 255) as u8;
            px[3] = 255;
        }
    }
}

// ---------------------------------------------------------------------------
// AVX2 kernels (x86-64-v3)
// ---------------------------------------------------------------------------

#[cfg(target_arch = "x86_64")]
pub mod avx2 {
    use super::scalar;
    use std::arch::x86_64::*;

    /// Exact `floor(x / 255)` on u16 lanes holding `x <= 65152`.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn div255_epu16(x: __m256i) -> __m256i {
        let one = _mm256_set1_epi16(1);
        _mm256_srli_epi16::<8>(_mm256_add_epi16(_mm256_add_epi16(x, one), _mm256_srli_epi16::<8>(x)))
    }

    /// Opaque-alpha mask (`0xFF` in byte 3 of every pixel).
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn alpha_mask() -> __m256i {
        _mm256_set1_epi32(0xFF00_0000u32 as i32)
    }

    /// # Safety
    /// Caller must ensure the CPU supports AVX2.
    #[target_feature(enable = "avx2")]
    pub unsafe fn fill_bgra(dst: &mut [u8], pat: [u8; 4]) {
        let v = _mm256_set1_epi32(i32::from_le_bytes(pat));
        let n = dst.len() / 4;
        let blocks = n / 8;
        let p = dst.as_mut_ptr();
        let mut i = 0usize;
        // Unroll x4 (128 bytes) for large spans.
        while i + 4 <= blocks {
            let q = p.add(i * 32) as *mut __m256i;
            _mm256_storeu_si256(q, v);
            _mm256_storeu_si256(q.add(1), v);
            _mm256_storeu_si256(q.add(2), v);
            _mm256_storeu_si256(q.add(3), v);
            i += 4;
        }
        while i < blocks {
            _mm256_storeu_si256(p.add(i * 32) as *mut __m256i, v);
            i += 1;
        }
        scalar::fill_bgra(&mut dst[blocks * 32..n * 4], pat);
    }

    /// # Safety
    /// Caller must ensure the CPU supports AVX2.
    #[target_feature(enable = "avx2")]
    pub unsafe fn blend_const_u8(dst: &mut [u8], rgb: (u8, u8, u8), alpha: u8) {
        let a = alpha as u16;
        let inv = 255 - a;
        // Per 16-bit lane pattern [b, g, r, a] x 4 pixels: src*a + 127, and dst multiplier.
        let sb = (rgb.2 as u16 * a + 127) as i16;
        let sg = (rgb.1 as u16 * a + 127) as i16;
        let sr = (rgb.0 as u16 * a + 127) as i16;
        let src_term = _mm256_setr_epi16(
            sb, sg, sr, 0, sb, sg, sr, 0, sb, sg, sr, 0, sb, sg, sr, 0,
        );
        let mul = _mm256_set1_epi16(inv as i16);
        let zero = _mm256_setzero_si256();
        let amask = alpha_mask();
        let n = dst.len() / 4;
        let blocks = n / 8;
        let p = dst.as_mut_ptr();
        for i in 0..blocks {
            let q = p.add(i * 32) as *mut __m256i;
            let d = _mm256_loadu_si256(q);
            let lo = _mm256_unpacklo_epi8(d, zero);
            let hi = _mm256_unpackhi_epi8(d, zero);
            let lo = div255_epu16(_mm256_add_epi16(_mm256_mullo_epi16(lo, mul), src_term));
            let hi = div255_epu16(_mm256_add_epi16(_mm256_mullo_epi16(hi, mul), src_term));
            let out = _mm256_or_si256(_mm256_packus_epi16(lo, hi), amask);
            _mm256_storeu_si256(q, out);
        }
        scalar::blend_const_u8(&mut dst[blocks * 32..n * 4], rgb, alpha);
    }

    /// Exact `f32::round` (half away from zero) for non-negative finite lanes.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn round_half_away_nonneg(x: __m256) -> __m256 {
        let t = _mm256_round_ps::<{ _MM_FROUND_TO_ZERO | _MM_FROUND_NO_EXC }>(x);
        // `x - trunc(x)` is exact (Sterbenz), so the >= 0.5 test is exact too.
        let frac = _mm256_sub_ps(x, t);
        let up = _mm256_cmp_ps::<_CMP_GE_OQ>(frac, _mm256_set1_ps(0.5));
        _mm256_add_ps(t, _mm256_and_ps(up, _mm256_set1_ps(1.0)))
    }

    /// # Safety
    /// Caller must ensure the CPU supports AVX2.
    #[target_feature(enable = "avx2")]
    pub unsafe fn blend_const_f32(dst: &mut [u8], rgb: (u8, u8, u8), alpha: f32) {
        let inv = _mm256_set1_ps(1.0 - alpha);
        let cb = rgb.2 as f32 * alpha;
        let cg = rgb.1 as f32 * alpha;
        let cr = rgb.0 as f32 * alpha;
        // Two pixels per f32 vector: [b, g, r, a, b, g, r, a].
        let cterm = _mm256_setr_ps(cb, cg, cr, 0.0, cb, cg, cr, 0.0);
        let lo_clamp = _mm256_setzero_ps();
        let hi_clamp = _mm256_set1_ps(255.0);
        let fix_order = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);
        let amask = alpha_mask();
        let n = dst.len() / 4;
        let blocks = n / 8;
        let p = dst.as_mut_ptr();
        for i in 0..blocks {
            let base = p.add(i * 32);
            let mut ints = [_mm256_setzero_si256(); 4];
            for (k, slot) in ints.iter_mut().enumerate() {
                let bytes = _mm_loadl_epi64(base.add(k * 8) as *const __m128i);
                let f = _mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(bytes));
                // Separate mul + add (no FMA) to match the scalar rounding exactly.
                let v = _mm256_add_ps(_mm256_mul_ps(f, inv), cterm);
                let v = round_half_away_nonneg(v);
                let v = _mm256_min_ps(_mm256_max_ps(v, lo_clamp), hi_clamp);
                *slot = _mm256_cvttps_epi32(v);
            }
            let ab = _mm256_packus_epi32(ints[0], ints[1]);
            let cd = _mm256_packus_epi32(ints[2], ints[3]);
            let bytes = _mm256_packus_epi16(ab, cd);
            let bytes = _mm256_permutevar8x32_epi32(bytes, fix_order);
            _mm256_storeu_si256(base as *mut __m256i, _mm256_or_si256(bytes, amask));
        }
        scalar::blend_const_f32(&mut dst[blocks * 32..n * 4], rgb, alpha);
    }

    /// # Safety
    /// Caller must ensure the CPU supports AVX2.
    #[target_feature(enable = "avx2")]
    pub unsafe fn blit_rgba_over_bgra(dst: &mut [u8], src_rgba: &[u8]) {
        let n = (dst.len() / 4).min(src_rgba.len() / 4);
        let blocks = n / 8;
        let swap_rb = _mm256_setr_epi8(
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15, //
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
        );
        let bcast_a = _mm256_setr_epi8(
            3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15, //
            3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
        );
        let zero = _mm256_setzero_si256();
        let ones = _mm256_set1_epi8(-1);
        let bias = _mm256_set1_epi16(127);
        let amask = alpha_mask();
        let dp = dst.as_mut_ptr();
        let sp = src_rgba.as_ptr();
        for i in 0..blocks {
            let s = _mm256_loadu_si256(sp.add(i * 32) as *const __m256i);
            let a_only = _mm256_and_si256(s, amask);
            if _mm256_testz_si256(a_only, a_only) != 0 {
                continue; // all 8 pixels fully transparent
            }
            let q = dp.add(i * 32) as *mut __m256i;
            let sbgra = _mm256_shuffle_epi8(s, swap_rb);
            if _mm256_testc_si256(a_only, amask) != 0 {
                // All 8 opaque: straight copy.
                _mm256_storeu_si256(q, _mm256_or_si256(sbgra, amask));
                continue;
            }
            let d = _mm256_loadu_si256(q);
            let a = _mm256_shuffle_epi8(s, bcast_a);
            let inv = _mm256_xor_si256(a, ones); // 255 - a
            let mix = |sv: __m256i, dv: __m256i, av: __m256i, iv: __m256i| -> __m256i {
                let x = _mm256_add_epi16(
                    _mm256_add_epi16(_mm256_mullo_epi16(sv, av), _mm256_mullo_epi16(dv, iv)),
                    bias,
                );
                div255_epu16(x)
            };
            let lo = mix(
                _mm256_unpacklo_epi8(sbgra, zero),
                _mm256_unpacklo_epi8(d, zero),
                _mm256_unpacklo_epi8(a, zero),
                _mm256_unpacklo_epi8(inv, zero),
            );
            let hi = mix(
                _mm256_unpackhi_epi8(sbgra, zero),
                _mm256_unpackhi_epi8(d, zero),
                _mm256_unpackhi_epi8(a, zero),
                _mm256_unpackhi_epi8(inv, zero),
            );
            let out = _mm256_or_si256(_mm256_packus_epi16(lo, hi), amask);
            // Transparent pixels keep the destination untouched (including its alpha byte).
            let transparent = _mm256_cmpeq_epi32(a_only, zero);
            _mm256_storeu_si256(q, _mm256_blendv_epi8(out, d, transparent));
        }
        scalar::blit_rgba_over_bgra(&mut dst[blocks * 32..n * 4], &src_rgba[blocks * 32..n * 4]);
    }

    /// # Safety
    /// Caller must ensure the CPU supports AVX2.
    #[target_feature(enable = "avx2")]
    pub unsafe fn dim_bgra(dst: &mut [u8], keep: u8) {
        let mul = _mm256_set1_epi16(keep as i16);
        let zero = _mm256_setzero_si256();
        let amask = alpha_mask();
        let n = dst.len() / 4;
        let blocks = n / 8;
        let p = dst.as_mut_ptr();
        for i in 0..blocks {
            let q = p.add(i * 32) as *mut __m256i;
            let d = _mm256_loadu_si256(q);
            let lo = div255_epu16(_mm256_mullo_epi16(_mm256_unpacklo_epi8(d, zero), mul));
            let hi = div255_epu16(_mm256_mullo_epi16(_mm256_unpackhi_epi8(d, zero), mul));
            _mm256_storeu_si256(q, _mm256_or_si256(_mm256_packus_epi16(lo, hi), amask));
        }
        scalar::dim_bgra(&mut dst[blocks * 32..n * 4], keep as u32);
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/simd__tests.rs"]
mod tests;
