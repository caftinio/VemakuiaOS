// Tests moved from src/live_engine/anime.rs (module `tests`). Compiled only in test builds.
use super::super::{coalesce_present_strips, MAX_PRESENT_STRIPS};
use super::*;

trait AnimeScene {
    fn set(&mut self, c: LiveColor, a: [u8; 3]);
    fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty;
}
macro_rules! scene {
    ($t:ty) => {
        impl AnimeScene for $t {
            fn set(&mut self, c: LiveColor, a: [u8; 3]) {
                self.set_color(c, a);
            }
            fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty {
                self.render_bgra_dirty(dst, w, h, phase, inc)
            }
        }
    };
}
scene!(MidnightRainEngine);
scene!(SakuraNightEngine);
scene!(TwilightCometsEngine);

fn make(kind: usize) -> Box<dyn AnimeScene> {
    match kind {
        0 => Box::new(MidnightRainEngine::new()),
        1 => Box::new(SakuraNightEngine::new()),
        _ => Box::new(TwilightCometsEngine::new()),
    }
}

const NAMES: [&str; 3] = ["midnight-rain", "sakura-night", "twilight-comets"];

fn full(kind: usize, color: LiveColor, w: u32, h: u32, phase: f32) -> Vec<u8> {
    let mut e = make(kind);
    e.set(color, [0, 120, 215]);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert_eq!(e.frame(&mut buf, w, h, phase, false), LiveDirty::Full);
    buf
}

#[test]
fn incremental_frames_match_full_frames_pixel_for_pixel() {
    let (w, h) = (640u32, 360u32);
    let (iw, len) = (w as usize, (w * h * 4) as usize);
    for (kind, &name) in NAMES.iter().enumerate() {
        for color in [LiveColor::Default, LiveColor::HueShift] {
            let mut eng = make(kind);
            eng.set(color, [0, 120, 215]);
            let mut a = vec![0u8; len];
            assert_eq!(eng.frame(&mut a, w, h, 3.0, true), LiveDirty::Full, "first frame is full");
            let mut phase = 3.0f32;
            let mut partial = 0;
            for step in 0..24 {
                // 60 FPS steps plus a few big jumps (wraps, new cycles).
                phase += if step % 7 == 6 { 5.3 } else { 0.0075 };
                let before = a.clone();
                let dirty = eng.frame(&mut a, w, h, phase, true);
                let want = full(kind, color, w, h, phase);
                assert!(a == want, "{name} {color:?}: incremental differs from full at {phase}");
                let LiveDirty::Rects(rects) = dirty else {
                    // The hue-shift backdrop steps every 10°: a full frame then.
                    assert_eq!(color, LiveColor::HueShift, "{name}: {dirty:?}");
                    continue;
                };
                partial += 1;
                for (k, r) in rects.iter().enumerate() {
                    assert!(!r.is_empty() && r.x0 >= 0 && r.y0 >= 0 && r.x1 <= w as i32 && r.y1 <= h as i32);
                    for o in &rects[k + 1..] {
                        assert!(!r.near(o, 0), "overlap {r:?} {o:?}");
                    }
                }
                let strips = coalesce_present_strips(&rects, h, MAX_PRESENT_STRIPS);
                assert!(strips.len() <= MAX_PRESENT_STRIPS);
                let area: i64 = rects.iter().map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0)).sum();
                // Rain is dense at this toy size (≈ 9 % of a 4K frame); the others stay small
                // frame to frame (a 5-unit clock jump moves everything far: no bound then).
                let cap = match (kind, step % 7 == 6) {
                    (_, true) => i64::from(w * h),
                    (0, _) => i64::from(w * h) * 3 / 4,
                    _ => i64::from(w * h) / 4,
                };
                assert!(area <= cap, "{name}: dirty area {area}");
                // Every changed pixel lies inside a dirty rect.
                for y in 0..h as usize {
                    let row = y * iw * 4..(y + 1) * iw * 4;
                    if a[row.clone()] == before[row] {
                        continue;
                    }
                    for x in 0..iw {
                        let o = (y * iw + x) * 4;
                        if a[o..o + 4] != before[o..o + 4] {
                            let (xi, yi) = (x as i32, y as i32);
                            assert!(rects.iter().any(|r| xi >= r.x0 && xi < r.x1 && yi >= r.y0 && yi < r.y1), "{name} pixel {x},{y}");
                        }
                    }
                }
            }
            assert!(partial >= 12, "{name} {color:?}: mostly partial frames ({partial})");
            // Resize / non-incremental → full.
            let mut small = vec![0u8; 200 * 120 * 4];
            assert_eq!(eng.frame(&mut small, 200, 120, phase, true), LiveDirty::Full);
        }
    }
}

#[test]
fn scenes_animate_and_stay_opaque() {
    let (w, h) = (480u32, 270u32);
    for (kind, &name) in NAMES.iter().enumerate() {
        let a = full(kind, LiveColor::Default, w, h, 10.0);
        let b = full(kind, LiveColor::Default, w, h, 10.2);
        assert!(a != b, "{name} animates");
        assert!(a.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}

fn mean_rgb(buf: &[u8]) -> [f64; 3] {
    let n = (buf.len() / 4) as f64;
    let mut s = [0f64; 3];
    for p in buf.as_chunks::<4>().0 {
        s[0] += f64::from(p[2]);
        s[1] += f64::from(p[1]);
        s[2] += f64::from(p[0]);
    }
    s.map(|v| v / n)
}

#[test]
fn colour_themes_produce_distinct_palettes() {
    let (w, h) = (320u32, 180u32);
    for (kind, &name) in NAMES.iter().enumerate() {
        let frames: Vec<(LiveColor, Vec<u8>)> = LiveColor::ALL.iter().map(|&c| (c, full(kind, c, w, h, 4.0))).collect();
        for i in 0..frames.len() {
            for j in i + 1..frames.len() {
                assert!(frames[i].1 != frames[j].1, "{name}: {:?} == {:?}", frames[i].0, frames[j].0);
            }
        }
        let m = |c: LiveColor| mean_rgb(&frames.iter().find(|f| f.0 == c).unwrap().1);
        let (crim, emer) = (m(LiveColor::Crimson), m(LiveColor::Emerald));
        assert!(crim[0] - crim[1] > emer[0] - emer[1], "{name}: crimson warmer than emerald");
        // Follow Accent tracks the shell accent.
        let mut e = make(kind);
        let mut x = vec![0u8; (w * h * 4) as usize];
        let mut y = x.clone();
        e.set(LiveColor::Accent, [255, 40, 40]);
        e.frame(&mut x, w, h, 4.0, false);
        e.set(LiveColor::Accent, [40, 200, 255]);
        assert_eq!(e.frame(&mut y, w, h, 4.0, true), LiveDirty::Full, "{name}: new accent rebuilds");
        assert!(x != y);
    }
}

#[test]
fn backdrops_are_dark_enough_for_white_icon_labels() {
    let (w, h) = (480u32, 270u32);
    for (kind, &name) in NAMES.iter().enumerate() {
        for c in LiveColor::ALL {
            let m = mean_rgb(&full(kind, c, w, h, 2.0));
            let l = 0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2];
            assert!(l < 70.0, "{name} {c:?}: mean luma {l}");
        }
    }
}

#[test]
fn sakura_moon_and_petals_and_comet_glow() {
    let (w, h) = (640u32, 360u32);
    let buf = full(1, LiveColor::Default, w, h, 6.0);
    let at = |b: &[u8], x: u32, y: u32| {
        let o = ((y * w + x) * 4) as usize;
        [b[o + 2], b[o + 1], b[o]]
    };
    let moon = at(&buf, (MOON_X * w as f32) as u32, (MOON_Y * h as f32) as u32);
    assert!(moon.iter().all(|&v| v > 190), "luminous moon {moon:?}");
    let pink = buf.as_chunks::<4>().0.iter().filter(|p| p[2] > 180 && i32::from(p[2]) > i32::from(p[1]) + 30 && p[0] > p[1]).count();
    assert!(pink > 40, "pink petals: {pink}");
    // The comet head is white-hot somewhere in the upper-to-mid sky.
    let c = full(2, LiveColor::Default, w, h, 4.0);
    let hot = c.as_chunks::<4>().0.iter().filter(|p| p[0] > 230 && p[1] > 230 && p[2] > 220).count();
    assert!(hot > 3, "comet nucleus: {hot}");
    // Rain: crisp bright streaks exist over the dark sky.
    let r = full(0, LiveColor::Default, w, h, 4.0);
    let streak = r.as_chunks::<4>().0.iter().take((w * h / 2) as usize).filter(|p| p[0] > 80 && p[1] > 70).count();
    assert!(streak > 20, "rain streaks: {streak}");
}

#[test]
fn petal_shape_has_a_notch() {
    assert!(Petal::shape(0.5, 0.0) < 0.0, "inside the blade");
    assert!(Petal::shape(0.97, 0.0) > 0.0, "notch at the tip centre");
    assert!(Petal::shape(0.93, 0.15) < 0.0, "lobe beside the notch");
    assert!(Petal::shape(0.5, 0.4) > 0.0, "outside the side");
}

#[test]
fn bayer4_is_balanced_and_smooths_shallow_ramp_without_clipping() {
    let sum: i32 = BAYER4.iter().flatten().sum();
    assert_eq!(sum, 0, "4x4 Bayer matrix must have zero DC bias");
    for y in 0..4 {
        for x in 0..4 {
            let d = dither(x, y);
            assert!((-0.5..0.5).contains(&d), "dither offset {d} out of [-0.5, +0.5)");
            assert_eq!(quantize_dither(0.0, d), 0);
            assert_eq!(quantize_dither(255.0, d), 255);
            assert_eq!(quantize_dither(16.0, d), 16);
        }
    }
    // Shallow 1-step ramp from 16.0 to 17.0 in 1/16 LSB steps: spatial mean increases monotonically
    // and stays strictly within [16, 17].
    let mut prev_sum = 0u32;
    for step in 0..=16 {
        let v = 16.0 + step as f32 / 16.0;
        let mut tile_sum = 0u32;
        for y in 0..4 {
            for x in 0..4 {
                let q = u32::from(quantize_dither(v, dither(x, y)));
                assert!(q == 16 || q == 17, "unexpected value {q} at step {step}");
                tile_sum += q;
            }
        }
        assert!(tile_sum >= prev_sum, "non-monotone ramp at step {step}");
        prev_sum = tile_sum;
    }
    assert_eq!(prev_sum, 17 * 16);

    // Compositing a soft sprite over the pre-dithered backdrop preserves exact values when delta=0
    // and maintains zero mean error on a 0.5-LSB blend.
    for y in 0..4 {
        for x in 0..4 {
            let bg = quantize_dither(16.5, dither(x, y));
            let mut px = [bg, bg, bg, 255];
            store(&mut px, [f32::from(bg); 3], x as i32, y as i32);
            assert_eq!(px[0], bg, "zero-delta store must be bit-preserving");
        }
    }
    let mut sum_half = 0u32;
    for y in 0..4 {
        for x in 0..4 {
            let bg = quantize_dither(16.5, dither(x, y));
            let mut px = [bg, bg, bg, 255];
            store(&mut px, [f32::from(bg) + 0.5; 3], x as i32, y as i32);
            sum_half += u32::from(px[0]);
        }
    }
    assert_eq!(sum_half, 17 * 16);
}

/// Writes four 1280×720 preview PNGs into `$THANKSOS_LIVE_PREVIEW_DIR`.
/// `THANKSOS_LIVE_PREVIEW_DIR=/tmp/previews cargo test -p thanksos-desktop-rs --lib render_live_previews -- --ignored`
#[test]
#[ignore]
fn render_live_previews() {
    let Ok(dir) = std::env::var("THANKSOS_LIVE_PREVIEW_DIR") else {
        eprintln!("set THANKSOS_LIVE_PREVIEW_DIR");
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (1280u32, 720u32);
    let save = |name: &str, bgra: &[u8]| {
        let f = std::fs::File::create(dir.join(name)).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let mut aurora = super::super::AuroraEngine::new();
    aurora.set_color(LiveColor::Borealis, [0; 3]);
    aurora.render_bgra(&mut buf, w, h, 12.0);
    save("borealis.png", &buf);
    for (kind, name, phase) in [(0, "midnight_rain.png", 7.3f32), (1, "sakura_night.png", 9.0), (2, "twilight_comets.png", 6.2)] {
        save(name, &full(kind, LiveColor::Default, w, h, phase));
    }
}

/// 1080p frames plus 1000×1000 native-pixel crops of 4K renders (Northern Lights around the
/// main curtain's lower edge, Twilight Comets around the comet head; Midnight Rain and Sakura
/// Night crops too), written into `$THANKSOS_LIVE_PREVIEW_DIR`; prints release-build 4K frame times.
/// `THANKSOS_LIVE_PREVIEW_DIR=/tmp/previews cargo test --release -p thanksos-desktop-rs --lib render_4k_previews -- --ignored --nocapture`
#[test]
#[ignore]
fn render_4k_previews() {
    let Ok(dir) = std::env::var("THANKSOS_LIVE_PREVIEW_DIR") else {
        eprintln!("set THANKSOS_LIVE_PREVIEW_DIR");
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, bgra: &[u8], w: u32, h: u32| {
        let f = std::fs::File::create(dir.join(name)).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    };
    const C: u32 = 1000;
    let crop = |buf: &[u8], w: u32, h: u32, cx: u32, cy: u32| -> Vec<u8> {
        let x0 = cx.saturating_sub(C / 2).min(w - C) as usize;
        let y0 = cy.saturating_sub(C / 2).min(h - C) as usize;
        let mut out = Vec::with_capacity((C * C * 4) as usize);
        for y in y0..y0 + C as usize {
            let o = (y * w as usize + x0) * 4;
            out.extend_from_slice(&buf[o..o + C as usize * 4]);
        }
        out
    };
    let time = |f: &mut dyn FnMut(f32)| {
        let mut best = f64::MAX;
        for i in 0..20 {
            let t = std::time::Instant::now();
            f(12.0 + i as f32 * 0.016);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };
    let (w1, h1, w4, h4) = (1920u32, 1080u32, 3840u32, 2160u32);
    let mut b1 = vec![0u8; (w1 * h1 * 4) as usize];
    let mut b4 = vec![0u8; (w4 * h4 * 4) as usize];
    let mut aurora = super::super::AuroraEngine::new();
    aurora.set_color(LiveColor::Borealis, [0; 3]);
    aurora.render_bgra(&mut b1, w1, h1, 12.0);
    save("borealis_1080p.png", &b1, w1, h1);
    aurora.render_bgra(&mut b4, w4, h4, 12.0);
    // Around the main curtain's lower edge, left of centre.
    let rim = super::super::borealis::BorealisEngine::rim_row(1, (w4 / 3) as usize, w4 as usize, h4 as usize, 12.0) as u32;
    save("borealis_4k_crop.png", &crop(&b4, w4, h4, w4 / 3, rim.saturating_sub(C / 4)), C, C);
    let full_ms = time(&mut |p| {
        let _ = aurora.render_bgra_dirty(&mut b4, w4, h4, p, false);
    });
    let inc_ms = time(&mut |p| {
        let _ = aurora.render_bgra_dirty(&mut b4, w4, h4, p, true);
    });
    eprintln!("4K northern-lights: full {full_ms:.2} ms | incremental {inc_ms:.2} ms");
    for (kind, name, phase) in [(0usize, "midnight_rain", 7.3f32), (1, "sakura_night", 9.0), (2, "twilight_comets", 6.2)] {
        save(&format!("{name}_1080p.png"), &full(kind, LiveColor::Default, w1, h1, phase), w1, h1);
        let big = full(kind, LiveColor::Default, w4, h4, phase);
        // Comets: centre on the brightest white-hot pixel (the nucleus); others: the middle.
        let (cx, cy) = if kind == 2 {
            let mut best = (0u32, 0usize);
            for (i, p) in big.as_chunks::<4>().0.iter().enumerate() {
                let v = u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
                if v > best.0 && (i / w4 as usize) < h4 as usize * 2 / 3 {
                    best = (v, i);
                }
            }
            ((best.1 % w4 as usize) as u32, (best.1 / w4 as usize) as u32)
        } else {
            (w4 / 2, h4 / 2)
        };
        save(&format!("{name}_4k_crop.png"), &crop(&big, w4, h4, cx, cy), C, C);
        let mut e = make(kind);
        let full_ms = time(&mut |p| {
            let _ = e.frame(&mut b4, w4, h4, p, false);
        });
        let inc_ms = time(&mut |p| {
            let _ = e.frame(&mut b4, w4, h4, p, true);
        });
        eprintln!("4K {}: full {full_ms:.2} ms | incremental {inc_ms:.2} ms", NAMES[kind]);
    }
}

/// 4K (3840x2160) incremental steady-state benchmark (60 frames, dt = 0.45/144) for all 3 anime
/// scenes + PolyhedraEngine. Measures process CPU ms/frame, est. % of 16 cores @ 144 FPS, wall
/// ms/frame, dirty pixels, and optional PSNR/MAE against reference `.raw` files in
/// `$THANKSOS_LW_REF_DIR` (write with `THANKSOS_LW_REF_WRITE=1`).
#[test]
#[ignore]
fn bench_4k_all_scenes() {
    fn cpu_ms() -> f64 {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
        ts.tv_sec as f64 * 1000.0 + ts.tv_nsec as f64 / 1e6
    }
    fn psnr_mae(a: &[u8], b: &[u8]) -> (f64, f64, u8) {
        assert_eq!(a.len(), b.len());
        let mut sum_sq = 0.0f64;
        let mut sum_abs = 0.0f64;
        let mut max_err = 0u8;
        let mut count = 0u64;
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
            for ch in 0..3 {
                let d = (i32::from(pa[ch]) - i32::from(pb[ch])).unsigned_abs() as u8;
                if d > max_err {
                    max_err = d;
                }
                let df = f64::from(d);
                sum_sq += df * df;
                sum_abs += df;
                count += 1;
            }
        }
        let mse = sum_sq / count as f64;
        let mae = sum_abs / count as f64;
        let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() };
        (psnr, mae, max_err)
    }

    let (w, h) = (3840u32, 2160u32);
    let dt = 0.45f32 / 144.0;
    let frames = 60usize;
    let ref_dir = std::env::var("THANKSOS_LW_REF_DIR").ok().map(std::path::PathBuf::from);
    let write_ref = std::env::var("THANKSOS_LW_REF_WRITE").ok().as_deref() == Some("1");
    if let (Some(dir), true) = (&ref_dir, write_ref) {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];

    let mut run_scene = |name: &str, start_phase: f32, f: &mut dyn FnMut(&mut [u8], f32, bool) -> LiveDirty| {
        // Warmup: initial full frame + 3 incremental frames
        let _ = f(&mut buf, start_phase - dt * 3.0, false);
        for k in 1..=3 {
            let _ = f(&mut buf, start_phase - dt * (3 - k) as f32, true);
        }
        let mut dirty_px = 0i64;
        let mut upload_px = 0i64;
        let t0 = std::time::Instant::now();
        let c0 = cpu_ms();
        for i in 0..frames {
            let ph = start_phase + (i + 1) as f32 * dt;
            let d = f(&mut buf, ph, true);
            match d {
                LiveDirty::Rects(r) => {
                    dirty_px += r.iter().map(|x| i64::from(x.x1 - x.x0) * i64::from(x.y1 - x.y0)).sum::<i64>();
                    upload_px += coalesce_present_strips(&r, h, MAX_PRESENT_STRIPS)
                        .iter()
                        .map(|x| i64::from(x.x1 - x.x0) * i64::from(x.y1 - x.y0))
                        .sum::<i64>();
                }
                LiveDirty::Band { y0, y1 } => {
                    let a = i64::from(w) * i64::from(y1.saturating_sub(y0));
                    dirty_px += a;
                    upload_px += a;
                }
                LiveDirty::Full => {
                    dirty_px += i64::from(w) * i64::from(h);
                    upload_px += i64::from(w) * i64::from(h);
                }
            }
        }
        let cpu = (cpu_ms() - c0) / frames as f64;
        let wall = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        let pct16 = cpu * 0.9;
        let d_pct = dirty_px as f64 / frames as f64 / f64::from(w * h) * 100.0;
        let u_pct = upload_px as f64 / frames as f64 / f64::from(w * h) * 100.0;

        let mut qual = String::new();
        if let Some(dir) = &ref_dir {
            let path = dir.join(format!("{name}.raw"));
            if write_ref {
                std::fs::write(&path, &buf).unwrap();
                qual = " [saved ref]".into();
            } else if let Ok(ref_buf) = std::fs::read(&path) {
                let (psnr, mae, mx) = psnr_mae(&buf, &ref_buf);
                qual = format!(" | PSNR {psnr:.2} dB, MAE {mae:.4}/255, max_err {mx}");
            }
        }
        eprintln!(
            "{name:<22} | CPU {cpu:6.3} ms/f ({pct16:5.2}% of 16c@144) | wall {wall:6.3} ms/f | dirty {d_pct:5.2}% | upload {u_pct:5.2}%{qual}"
        );
    };

    let mut rain = MidnightRainEngine::new();
    run_scene("midnight-rain", 7.3, &mut |b, ph, inc| rain.render_bgra_dirty(b, w, h, ph, inc));

    let mut sakura = SakuraNightEngine::new();
    run_scene("sakura-night", 9.0, &mut |b, ph, inc| sakura.render_bgra_dirty(b, w, h, ph, inc));

    let mut comets = TwilightCometsEngine::new();
    run_scene("twilight-comets-2c", 2.0, &mut |b, ph, inc| comets.render_bgra_dirty(b, w, h, ph, inc));
    let mut comets1 = TwilightCometsEngine::new();
    run_scene("twilight-comets-1c", 6.2, &mut |b, ph, inc| comets1.render_bgra_dirty(b, w, h, ph, inc));

    let mut poly = super::super::PolyhedraEngine::new();
    run_scene("polyhedra-ico-star", 30.0, &mut |b, ph, inc| poly.render_bgra_dirty(b, w, h, ph, inc));
    let mut poly2 = super::super::PolyhedraEngine::new();
    run_scene("polyhedra-oct-stella", 8.0, &mut |b, ph, inc| poly2.render_bgra_dirty(b, w, h, ph, inc));
}
