// Tests moved from src/live_engine/borealis.rs (module `tests`). Compiled only in test builds.
use super::*;

fn frame(w: u32, h: u32, phase: f32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    BorealisEngine::new().render_bgra_dirty(&mut buf, w, h, phase, false);
    buf
}

fn px(buf: &[u8], w: usize, x: usize, y: usize) -> [i32; 3] {
    let o = (y * w + x) * 4;
    [buf[o + 2] as i32, buf[o + 1] as i32, buf[o] as i32]
}

#[test]
fn emission_spectrum_follows_altitude() {
    let g = emission(0.05);
    assert!(g[1] > g[0] && g[1] > g[2], "emerald at the rim {g:?}");
    let t = emission(0.48);
    assert!(t[1] > 150.0 && t[2] > 150.0 && t[0] < 30.0, "teal {t:?}");
    let v = emission(0.75);
    assert!(v[2] > v[1] && v[0] > v[1], "violet-crimson crown {v:?}");
    // Feathered below the rim (no paper-cutout edge, but it does fade out), tall and soft above.
    let lut = CurtainLut::build(&CURTAINS[1], 1080);
    let at = |d_px: f32| {
        let i = (((d_px * 256.0) as i32 - lut.lo_q8) >> 6) as usize;
        lut.veil[i.min(lut.veil.len() - 1)][1]
    };
    assert!(at(-1.0) > 0 && at(6.0) > at(-1.0) / 2, "soft feathered rim: {} vs {}", at(6.0), at(-1.0));
    assert!(at(40.0) < at(-1.0) / 8, "fades out below: {} vs {}", at(40.0), at(-1.0));
    assert!(at(lut.hi_q8 as f32 / 256.0 - 0.5) <= 1, "bloom ends at zero");
    // The feather is monotone: no dark band under the rim.
    let mut last = at(0.0);
    for d in 1..60 {
        let v = at(d as f32);
        assert!(v <= last, "monotone feather at {d}px");
        last = v;
    }
    assert!(at(-60.0) > at(-1.0) / 4, "tall soft decay upward");
    // The ray drapes are broad and gentle: modulation within 0.72..1.08 of the veil.
    let (veil, rays) = BorealisEngine::drapes(&CURTAINS[1], 1920, 1080, 1920, 3.0);
    for x in 200..1400 {
        if veil[x] > 200 {
            let r = rays[x] as f32 / veil[x] as f32;
            assert!((0.70..=1.10).contains(&r), "ray contrast {r} at {x}");
        }
    }
}

#[test]
fn rim_is_emerald_crown_is_violet_sky_is_dark() {
    let (w, h) = (640usize, 360usize);
    let buf = frame(w as u32, h as u32, 7.0);
    // Main curtain, column in its brightest stretch.
    let (mut green_rim, mut violet_crown) = (0, 0);
    for x in (w / 8..w / 2).step_by(3) {
        let rim = BorealisEngine::rim_row(1, x, w, h, 7.0);
        let hp = BorealisEngine::curtain_height(1, h);
        // The emerald emission peaks just above the soft lower border.
        let p = px(&buf, w, x, rim.saturating_sub((hp as f32 * PEAK_HF) as usize));
        if p[1] > p[0] && p[1] > p[2] && p[1] > 60 {
            green_rim += 1;
        }
        let c = px(&buf, w, x, rim.saturating_sub(hp * 82 / 100));
        if c[2] > c[1] && c[0] > c[1] {
            violet_crown += 1;
        }
        // Well below the (feathered) rim the sky is dark again, where no lower curtain hangs.
        if (x as f32) < CURTAINS[2].x0 * w as f32 {
            let below = px(&buf, w, x, (rim + h * 8 / 100).min(h - 1));
            assert!(below.iter().all(|&v| v < 40), "dark below the rim at x={x}: {below:?}");
        }
    }
    assert!(green_rim > 25, "emerald rim columns: {green_rim}");
    assert!(violet_crown > 25, "violet crown columns: {violet_crown}");
    // The zenith stays deep midnight.
    let top = px(&buf, w, 3, 0);
    assert_eq!(top, [2, 6, 16]);
}

#[test]
fn incremental_band_matches_full_and_animates() {
    let (w, h) = (400u32, 260u32);
    let mut eng = BorealisEngine::new();
    let mut a = vec![0u8; (w * h * 4) as usize];
    assert_eq!(eng.render_bgra_dirty(&mut a, w, h, 1.0, true), LiveDirty::Full);
    let mut last = a.clone();
    for step in 1..6 {
        let phase = 1.0 + step as f32 * 0.4;
        let LiveDirty::Band { y0, y1 } = eng.render_bgra_dirty(&mut a, w, h, phase, true) else { panic!("band") };
        assert!(y1 - y0 < h);
        assert!(a == frame(w, h, phase), "incremental == full at {phase}");
        assert!(a != last, "animation advances");
        last = a.clone();
    }
}

#[test]
fn bayer4_is_balanced_and_smooths_shallow_ramp_without_clipping() {
    let sum: i32 = BAYER4.iter().flatten().sum();
    assert_eq!(sum, 0, "4x4 Bayer matrix must have zero DC bias");
    for row in &BAYER4 {
        for &v in row {
            assert!((-128..128).contains(&v), "Q8 offset {v} out of [-0.5, +0.5) LSB");
        }
    }
    // Exact bounds 0 and 255 must never clip/wrap or introduce noise.
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(dither_q8_u8(0, x, y), 0);
            assert_eq!(dither_q8_u8(255 << 8, x, y), 255);
            assert_eq!(dither_q8_u8(16 << 8, x, y), 16);
        }
    }
    // Shallow 1-step ramp from 16.0 to 17.0 in 1/16 LSB steps: spatial mean increases monotonically
    // and stays strictly within [16, 17].
    let mut prev_sum = 0u32;
    for step in 0..=16 {
        let val_q8 = (16 << 8) + step * 16;
        let mut tile_sum = 0u32;
        for y in 0..4 {
            for x in 0..4 {
                let q = dither_q8_u8(val_q8, x, y);
                assert!(q == 16 || q == 17, "unexpected value {q} at step {step}");
                tile_sum += q;
            }
        }
        assert!(tile_sum >= prev_sum, "non-monotone ramp at step {step}");
        prev_sum = tile_sum;
    }
    assert_eq!(prev_sum, 17 * 16);
}

#[test]
fn coarse_path_incremental_matches_full_and_avx2_matches_scalar() {
    use super::super::{build_overlay_row_index, composite_overlay_all, composite_overlay_rect, OverlayPx};
    // Exercise both exact-multiple and non-multiple wide dimensions (`>= HALF_RATE_MIN_W`),
    // including semi-transparent desktop icon overlays so zero pixels double-blend.
    for &(w, h) in &[(2560u32, 160u32), (2567u32, 165u32)] {
        let (iw, ih) = (w as usize, h as usize);
        let stride = iw * 4;
        let mut ov_px = Vec::new();
        for y in (10..ih.saturating_sub(10)).step_by(3) {
            for x in (16..200).step_by(5) {
                ov_px.push(OverlayPx {
                    off: (y * stride + x * 4) as u32,
                    pb: 80,
                    pg: 90,
                    pr: 100,
                    inv_a: 128,
                });
            }
        }
        let ov_idx = build_overlay_row_index(&ov_px, stride, ih);

        let mut eng = BorealisEngine::new();
        let mut buf = vec![0u8; stride * ih];
        assert_eq!(eng.render_bgra_dirty(&mut buf, w, h, 3.0, true), LiveDirty::Full);
        composite_overlay_all(&mut buf, &ov_px);

        let mut want = frame(w, h, 3.0);
        composite_overlay_all(&mut want, &ov_px);
        assert!(buf == want, "full + overlay match at {w}x{h}");

        let dt = 0.45f32 / 144.0;
        let mut prev = buf.clone();
        for step in 1..=6 {
            // Mix 0.25x-speed fine steps and larger jumps.
            let phase = 3.0 + if step <= 3 { step as f32 * dt * 0.25 } else { step as f32 * 0.35 };
            let LiveDirty::Rects(rects) = eng.render_bgra_dirty(&mut buf, w, h, phase, true) else {
                panic!("expected LiveDirty::Rects at {w}x{h} step {step}");
            };
            for r in &rects {
                assert!(!r.is_empty() && r.x0 >= 0 && r.y0 >= 0 && r.x1 <= w as i32 && r.y1 <= h as i32);
                composite_overlay_rect(&mut buf, &ov_px, &ov_idx, stride, *r);
            }
            let mut truth = frame(w, h, phase);
            composite_overlay_all(&mut truth, &ov_px);
            assert!(buf == truth, "incremental + overlay != full + overlay at {w}x{h} phase {phase}");
            assert!(buf != prev, "must advance smoothly at {w}x{h} step {step}");
            prev.copy_from_slice(&buf);
        }
        // Verify AVX2 path matches portable scalar fallback bit-for-bit.
        let mut scalar_eng = BorealisEngine::new();
        scalar_eng.has_avx2 = false;
        let mut scalar_buf = vec![0u8; stride * ih];
        scalar_eng.render_bgra_dirty(&mut scalar_buf, w, h, 4.4, false);
        assert!(scalar_buf == frame(w, h, 4.4), "AVX2 != scalar at {w}x{h}");
    }
}

#[test]
#[ignore]
fn bench_borealis_4k_cpu() {
    use super::super::{coalesce_present_rects, MAX_PRESENT_STRIPS};
    fn process_cpu_ns() -> u64 {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
        ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
    }
    let (w, h) = (3840u32, 2160u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let mut eng = BorealisEngine::new();
    let dt = 0.45f32 / 144.0;
    eng.render_bgra_dirty(&mut buf, w, h, 10.0, false);
    for i in 1..=5 {
        eng.render_bgra_dirty(&mut buf, w, h, 10.0 + i as f32 * dt, true);
    }
    let frames = 60usize;
    let mut dirty_px_total = 0u64;
    let mut shm_px_total = 0u64;
    let mut rect_count_total = 0usize;
    let t_wall0 = std::time::Instant::now();
    let t_cpu0 = process_cpu_ns();
    for i in 0..frames {
        let phase = 10.0 + (6 + i) as f32 * dt;
        match eng.render_bgra_dirty(&mut buf, w, h, phase, true) {
            LiveDirty::Rects(ref rects) => {
                rect_count_total += rects.len();
                for rc in rects {
                    dirty_px_total += (rc.x1 - rc.x0).max(0) as u64 * (rc.y1 - rc.y0).max(0) as u64;
                }
                let strips = coalesce_present_rects(rects, w, h, MAX_PRESENT_STRIPS);
                for rc in &strips {
                    shm_px_total += (rc.x1 - rc.x0).max(0) as u64 * (rc.y1 - rc.y0).max(0) as u64;
                }
            }
            LiveDirty::Band { y0, y1 } => {
                let px = u64::from(y1.saturating_sub(y0)) * u64::from(w);
                dirty_px_total += px;
                shm_px_total += px;
            }
            LiveDirty::Full => {
                let px = u64::from(w) * u64::from(h);
                dirty_px_total += px;
                shm_px_total += px;
            }
        }
    }
    let wall_ms = t_wall0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let cpu_ms = (process_cpu_ns() - t_cpu0) as f64 / 1e6 / frames as f64;
    let avg_dirty_px = dirty_px_total as f64 / frames as f64;
    let avg_shm_px = shm_px_total as f64 / frames as f64;
    let avg_rects = rect_count_total as f64 / frames as f64;
    let cpu_pct_144 = (cpu_ms * 144.0 / 1000.0) / 16.0 * 100.0;
    let cpu_pct_60 = (cpu_ms * 60.0 / 1000.0) / 16.0 * 100.0;
    eprintln!(
        "BENCH_4K_60F: cpu={cpu_ms:.3} ms/f | wall={wall_ms:.3} ms/f | dirty={avg_dirty_px:.0} px ({:.1}%, {avg_rects:.0} rects) | shm={avg_shm_px:.0} px ({:.1}%) | 16-core@144fps={cpu_pct_144:.2}% | 16-core@60fps={cpu_pct_60:.2}%",
        avg_dirty_px * 100.0 / f64::from(w * h),
        avg_shm_px * 100.0 / f64::from(w * h),
    );
    let last_phase = 10.0 + (6 + frames - 1) as f32 * dt;
    let mut full_buf = vec![0u8; (w * h * 4) as usize];
    BorealisEngine::new().render_bgra_dirty(&mut full_buf, w, h, last_phase, false);
    assert!(buf == full_buf, "4K incremental != full at phase {last_phase}");
}
