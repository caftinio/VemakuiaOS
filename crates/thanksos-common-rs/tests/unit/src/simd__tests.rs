// Tests moved from src/simd.rs (module `tests`). Compiled only in test builds.
use super::*;

const WIDTHS: [usize; 13] = [0, 1, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33, 100];
const ALPHAS: [u8; 7] = [0, 1, 64, 127, 128, 254, 255];
const OFFSETS: [usize; 4] = [0, 1, 3, 5];

fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            // Sprinkle exact edge values 0x00 / 0xFF.
            match i % 11 {
                0 => 0x00,
                1 => 0xFF,
                _ => (s >> 7) as u8,
            }
        })
        .collect()
}

fn colors() -> Vec<(u8, u8, u8)> {
    vec![(0, 0, 0), (255, 255, 255), (0xFF, 0x00, 0x7F), (0x38, 0xBD, 0xF8), (1, 254, 128)]
}

#[test]
fn div255_formula_is_exact_over_blend_range() {
    for x in 0..=65152u32 {
        assert_eq!(div255(x), x / 255, "x={x}");
    }
}

#[test]
fn dispatch_reports_kernel() {
    let name = active_kernel_name();
    assert!(name == "avx2" || name == "scalar");
    eprintln!("thanksos simd kernel: {name}");
}

#[cfg(target_arch = "x86_64")]
fn has_avx2() -> bool {
    if std::arch::is_x86_feature_detected!("avx2") {
        true
    } else {
        eprintln!("AVX2 not available on this CPU: parity tests skipped");
        false
    }
}

/// Run `f_scalar` and `f_avx2` on identical copies of every (offset, width) slice of a
/// noisy row and assert the whole buffer (including guard bytes) matches.
#[cfg(target_arch = "x86_64")]
fn parity(label: &str, f_scalar: &dyn Fn(&mut [u8]), f_avx2: &dyn Fn(&mut [u8])) {
    for (seed, &w) in WIDTHS.iter().enumerate() {
        for &off in &OFFSETS {
            let base = noise((w + off + 4) * 4 + 3, seed as u32 * 31 + off as u32);
            // Odd byte offset too (unaligned pointer), not just unaligned pixel X.
            for byte_shift in [0usize, 1] {
                let mut a = base.clone();
                let mut b = base.clone();
                let start = off * 4 + byte_shift;
                f_scalar(&mut a[start..start + w * 4]);
                f_avx2(&mut b[start..start + w * 4]);
                assert_eq!(a, b, "{label}: width={w} offset={off} shift={byte_shift}");
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_fill_matches_scalar() {
    if !has_avx2() {
        return;
    }
    for pat in [[0u8, 0, 0, 255], [255, 255, 255, 255], [0x12, 0x34, 0x56, 0x78]] {
        parity(
            "fill",
            &|d| scalar::fill_bgra(d, pat),
            &|d| unsafe { avx2::fill_bgra(d, pat) },
        );
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_blend_const_u8_matches_scalar() {
    if !has_avx2() {
        return;
    }
    for rgb in colors() {
        for a in ALPHAS {
            parity(
                &format!("blend_u8 rgb={rgb:?} a={a}"),
                &|d| scalar::blend_const_u8(d, rgb, a),
                &|d| unsafe { avx2::blend_const_u8(d, rgb, a) },
            );
        }
    }
    // Exhaustive: every destination byte x every alpha for the edge colors.
    let row: Vec<u8> = (0..=255u8).flat_map(|v| [v, v, v, v]).collect();
    for rgb in [(0, 0, 0), (255, 255, 255), (0, 128, 255)] {
        for a in 0..=255u8 {
            let mut s = row.clone();
            let mut v = row.clone();
            scalar::blend_const_u8(&mut s, rgb, a);
            unsafe { avx2::blend_const_u8(&mut v, rgb, a) };
            assert_eq!(s, v, "exhaustive blend_u8 rgb={rgb:?} a={a}");
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_blend_const_f32_matches_scalar() {
    if !has_avx2() {
        return;
    }
    let mut alphas: Vec<f32> = ALPHAS.iter().map(|&a| a as f32 / 255.0).collect();
    alphas.extend([0.0011, 0.5, 0.6, 0.25, 0.998_9, 1.0 / 3.0, 0.7]);
    for rgb in colors() {
        for &a in &alphas {
            parity(
                &format!("blend_f32 rgb={rgb:?} a={a}"),
                &|d| scalar::blend_const_f32(d, rgb, a),
                &|d| unsafe { avx2::blend_const_f32(d, rgb, a) },
            );
        }
    }
    // Dense alpha sweep across every destination byte (hits exact .5 rounding ties).
    let row: Vec<u8> = (0..=255u8).flat_map(|v| [v, 255 - v, v / 2, v]).collect();
    for step in 1..1000 {
        let a = step as f32 / 1000.0;
        for rgb in [(0, 0, 0), (255, 255, 255), (1, 127, 254)] {
            let mut s = row.clone();
            let mut v = row.clone();
            scalar::blend_const_f32(&mut s, rgb, a);
            unsafe { avx2::blend_const_f32(&mut v, rgb, a) };
            assert_eq!(s, v, "sweep blend_f32 rgb={rgb:?} a={a}");
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_blit_rgba_matches_scalar() {
    if !has_avx2() {
        return;
    }
    for (k, &w) in WIDTHS.iter().enumerate() {
        for &off in &OFFSETS {
            // Source alphas cycle through the edge list plus random values; also
            // all-opaque and all-transparent rows to exercise the block fast paths.
            let mut srcs = vec![noise(w * 4, 900 + k as u32)];
            let mut cyc = noise(w * 4, 77 + k as u32);
            for (i, px) in cyc.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                px[3] = ALPHAS[i % ALPHAS.len()];
            }
            srcs.push(cyc);
            for fixed in ALPHAS {
                let mut s = noise(w * 4, 5 + fixed as u32);
                for px in s.as_chunks_mut::<4>().0 {
                    px[3] = fixed;
                }
                srcs.push(s);
            }
            for src in &srcs {
                let base = noise((w + off + 2) * 4, 3 + k as u32);
                let mut a = base.clone();
                let mut b = base.clone();
                let r = off * 4..off * 4 + w * 4;
                scalar::blit_rgba_over_bgra(&mut a[r.clone()], src);
                unsafe { avx2::blit_rgba_over_bgra(&mut b[r], src) };
                assert_eq!(a, b, "blit width={w} offset={off}");
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_dim_matches_scalar() {
    if !has_avx2() {
        return;
    }
    for keep in [0u8, 1, 64, 127, 128, 200, 254, 255] {
        parity(
            &format!("dim keep={keep}"),
            &|d| scalar::dim_bgra(d, keep as u32),
            &|d| unsafe { avx2::dim_bgra(d, keep) },
        );
    }
}

/// Scalar vs AVX2 throughput on a full 4K (3840x2160) BGRA buffer.
/// Run with `--nocapture` to see the numbers (release mode for real figures).
#[cfg(target_arch = "x86_64")]
#[test]
fn bench_4k_scalar_vs_avx2() {
    use std::hint::black_box;
    use std::time::Instant;
    if !has_avx2() {
        return;
    }
    const W: usize = 3840;
    const H: usize = 2160;
    let mut buf = noise(W * H * 4, 42);
    let icon = noise(W * H * 4, 43);
    let iters = 3;
    let time = |buf: &mut Vec<u8>, f: &dyn Fn(&mut [u8])| -> f64 {
        f(buf); // warm-up
        let t = Instant::now();
        for _ in 0..iters {
            f(black_box(buf.as_mut_slice()));
        }
        t.elapsed().as_secs_f64() * 1000.0 / iters as f64
    };
    type K<'a> = (&'a str, Box<dyn Fn(&mut [u8]) + 'a>, Box<dyn Fn(&mut [u8]) + 'a>);
    let kernels: Vec<K> = vec![
        (
            "fill (clear)",
            Box::new(|d| scalar::fill_bgra(d, [1, 2, 3, 255])),
            Box::new(|d| unsafe { avx2::fill_bgra(d, [1, 2, 3, 255]) }),
        ),
        (
            "blend u8 a=128",
            Box::new(|d| scalar::blend_const_u8(d, (10, 20, 30), 128)),
            Box::new(|d| unsafe { avx2::blend_const_u8(d, (10, 20, 30), 128) }),
        ),
        (
            "blend f32 a=0.6",
            Box::new(|d| scalar::blend_const_f32(d, (10, 20, 30), 0.6)),
            Box::new(|d| unsafe { avx2::blend_const_f32(d, (10, 20, 30), 0.6) }),
        ),
        (
            "blit rgba (mixed alpha)",
            Box::new(|d| scalar::blit_rgba_over_bgra(d, &icon)),
            Box::new(|d| unsafe { avx2::blit_rgba_over_bgra(d, &icon) }),
        ),
        (
            "dim keep=160",
            Box::new(|d| scalar::dim_bgra(d, 160)),
            Box::new(|d| unsafe { avx2::dim_bgra(d, 160) }),
        ),
    ];
    eprintln!("4K 3840x2160 BGRA, mean of {iters} runs:");
    for (name, s, v) in &kernels {
        let ts = time(&mut buf, s.as_ref());
        let tv = time(&mut buf, v.as_ref());
        eprintln!("  {name:<24} scalar {ts:8.2} ms   avx2 {tv:8.2} ms   x{:.1}", ts / tv);
    }
}

// ----- End-to-end: rewired public drawing APIs vs their original per-pixel loops -----

fn noisy_surface(w: u32, h: u32, seed: u32) -> crate::shm_surface::ShmSurface {
    let mut surf = crate::shm_surface::ShmSurface::new_offscreen(w, h);
    let n = noise((w * h * 4) as usize, seed);
    surf.pixels_mut().copy_from_slice(&n);
    surf
}

fn rects() -> Vec<(i32, i32, i32, i32)> {
    let mut v = vec![(-5, -5, 300, 300), (0, 0, 0, 5), (3, 2, 1, 1), (120, 60, 50, 9)];
    for (k, &w) in WIDTHS.iter().enumerate() {
        v.push((k as i32 * 3 - 4, k as i32, w as i32, 3));
    }
    v
}

#[test]
fn surface_fill_blend_dim_match_original_loops() {
    for (x, y, w, h) in rects() {
        for rgb in colors() {
            let mut fast = noisy_surface(131, 67, 9);
            let mut refr = noisy_surface(131, 67, 9);
            fast.fill_rect(x, y, w, h, rgb);
            ref_rect(&mut refr, x, y, w, h, |p| {
                p.copy_from_slice(&[rgb.2, rgb.1, rgb.0, 255]);
            });
            assert_eq!(fast.pixels(), refr.pixels(), "fill_rect {x},{y},{w},{h}");
            for a in ALPHAS {
                let mut fast = noisy_surface(131, 67, 11);
                let mut refr = noisy_surface(131, 67, 11);
                fast.blend_rect(x, y, w, h, rgb, a);
                if a == 255 {
                    refr.fill_rect(x, y, w, h, rgb);
                } else if a > 0 {
                    let (au, inv) = (a as u32, 255 - a as u32);
                    ref_rect(&mut refr, x, y, w, h, |p| {
                        p[0] = ((rgb.2 as u32 * au + p[0] as u32 * inv + 127) / 255) as u8;
                        p[1] = ((rgb.1 as u32 * au + p[1] as u32 * inv + 127) / 255) as u8;
                        p[2] = ((rgb.0 as u32 * au + p[2] as u32 * inv + 127) / 255) as u8;
                        p[3] = 255;
                    });
                }
                assert_eq!(fast.pixels(), refr.pixels(), "blend_rect {x},{y},{w},{h} a={a}");
            }
        }
    }
    for keep in [0u32, 1, 128, 255, 300] {
        let mut fast = noisy_surface(37, 5, 13);
        let mut refr = noisy_surface(37, 5, 13);
        fast.dim_all(keep);
        for p in refr.pixels_mut().as_chunks_mut::<4>().0 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * keep) / 255) as u8;
            }
            p[3] = 255;
        }
        assert_eq!(fast.pixels(), refr.pixels(), "dim_all keep={keep}");
    }
    let mut fast = noisy_surface(33, 3, 17);
    fast.clear((0x38, 0xBD, 0xF8));
    assert!(fast.pixels().as_chunks::<4>().0.iter().all(|p| p == &[0xF8, 0xBD, 0x38, 255]));
}

fn ref_rect(
    surf: &mut crate::shm_surface::ShmSurface,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    f: impl Fn(&mut [u8]),
) {
    let (bw, bh) = (surf.width() as i32, surf.height() as i32);
    let buf = surf.pixels_mut();
    for py in y.max(0)..(y + h).min(bh) {
        for px in x.max(0)..(x + w).min(bw) {
            let o = ((py * bw + px) * 4) as usize;
            f(&mut buf[o..o + 4]);
        }
    }
}

#[test]
fn icon_blit_matches_original_loop_with_clipping() {
    use crate::icon_loader::{blit_rgba_to_bgra, IconPixmap};
    let (bw, bh) = (61u32, 23u32);
    for (k, iw) in [1u32, 7, 8, 9, 17, 33, 40].into_iter().enumerate() {
        let mut rgba = noise((iw * 9 * 4) as usize, 50 + k as u32);
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if i % 5 == 0 {
                px[3] = ALPHAS[i % ALPHAS.len()];
            }
        }
        let icon = IconPixmap { w: iw, h: 9, rgba };
        for (dx, dy) in [(0, 0), (-3, -2), (50, 18), (-40, 5), (61, 0), (13, 7)] {
            // Also a destination slice that ends mid-row (partial last row).
            for cut in [0usize, 37] {
                let base = noise((bw * bh * 4) as usize - cut, 60 + k as u32);
                let mut fast = base.clone();
                let mut refr = base.clone();
                blit_rgba_to_bgra(&mut fast, bw, bh, dx, dy, &icon);
                ref_blit(&mut refr, bw, bh, dx, dy, &icon);
                assert_eq!(fast, refr, "icon w={iw} at ({dx},{dy}) cut={cut}");
            }
        }
    }
}

fn ref_blit(dst: &mut [u8], dst_w: u32, dst_h: u32, dx: i32, dy: i32, icon: &crate::icon_loader::IconPixmap) {
    for sy in 0..icon.h as i32 {
        let py = dy + sy;
        if py < 0 || py >= dst_h as i32 {
            continue;
        }
        for sx in 0..icon.w as i32 {
            let px = dx + sx;
            if px < 0 || px >= dst_w as i32 {
                continue;
            }
            let si = ((sy as u32 * icon.w + sx as u32) * 4) as usize;
            let a = icon.rgba[si + 3] as u32;
            let di = ((py as u32 * dst_w + px as u32) * 4) as usize;
            if a == 0 || di + 3 >= dst.len() {
                continue;
            }
            let (r, g, b) = (icon.rgba[si] as u32, icon.rgba[si + 1] as u32, icon.rgba[si + 2] as u32);
            let inv = 255 - a;
            dst[di] = ((b * a + dst[di] as u32 * inv + 127) / 255) as u8;
            dst[di + 1] = ((g * a + dst[di + 1] as u32 * inv + 127) / 255) as u8;
            dst[di + 2] = ((r * a + dst[di + 2] as u32 * inv + 127) / 255) as u8;
            dst[di + 3] = 255;
        }
    }
}
