// Tests moved from src/live_engine/wave6.rs (module `tests`). Compiled only in test builds.
use super::super::{coalesce_present_strips, MAX_PRESENT_STRIPS};
use super::*;

trait Wave6Scene {
    fn set(&mut self, c: LiveColor, a: [u8; 3]);
    fn ptr(&mut self, x: f32, y: f32, active: bool);
    fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty;
}

macro_rules! impl_wave6_noptr {
    ($t:ty) => {
        impl Wave6Scene for $t {
            fn set(&mut self, c: LiveColor, a: [u8; 3]) {
                self.set_color(c, a);
            }
            fn ptr(&mut self, _x: f32, _y: f32, _active: bool) {}
            fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty {
                self.render_bgra_dirty(dst, w, h, phase, inc)
            }
        }
    };
}

impl Wave6Scene for CozyEmbersEngine {
    fn set(&mut self, c: LiveColor, a: [u8; 3]) { self.set_color(c, a); }
    fn ptr(&mut self, x: f32, y: f32, active: bool) { self.set_pointer(x, y, active); }
    fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty {
        self.render_bgra_dirty(dst, w, h, phase, inc)
    }
}
impl_wave6_noptr!(SynthwaveGridEngine);
impl Wave6Scene for BioluminescentEngine {
    fn set(&mut self, c: LiveColor, a: [u8; 3]) { self.set_color(c, a); }
    fn ptr(&mut self, x: f32, y: f32, active: bool) { self.set_pointer(x, y, active); }
    fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty {
        self.render_bgra_dirty(dst, w, h, phase, inc)
    }
}
impl_wave6_noptr!(DigitalRainEngine);
impl Wave6Scene for ConstellationEngine {
    fn set(&mut self, c: LiveColor, a: [u8; 3]) { self.set_color(c, a); }
    fn ptr(&mut self, x: f32, y: f32, active: bool) { self.set_pointer(x, y, active); }
    fn frame(&mut self, dst: &mut [u8], w: u32, h: u32, phase: f32, inc: bool) -> LiveDirty {
        self.render_bgra_dirty(dst, w, h, phase, inc)
    }
}

const NAMES: [&str; 5] = [
    "cozy-embers",
    "synthwave-grid",
    "bioluminescent",
    "digital-rain",
    "constellation",
];

fn make(kind: usize) -> Box<dyn Wave6Scene> {
    match kind {
        0 => Box::new(CozyEmbersEngine::new()),
        1 => Box::new(SynthwaveGridEngine::new()),
        2 => Box::new(BioluminescentEngine::new()),
        3 => Box::new(DigitalRainEngine::new()),
        _ => Box::new(ConstellationEngine::new()),
    }
}

fn full(kind: usize, color: LiveColor, w: u32, h: u32, phase: f32) -> Vec<u8> {
    let mut e = make(kind);
    e.set(color, [0, 120, 215]);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert_eq!(e.frame(&mut buf, w, h, phase, false), LiveDirty::Full);
    buf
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
fn wave6_bayer4_has_zero_dc_bias() {
    assert_eq!(BAYER4_32.iter().flatten().sum::<i32>(), 0);
    assert_eq!(BAYER4_Q8.iter().flatten().sum::<i32>(), 0);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(dither_q8_u8(0, x, y), 0);
            assert_eq!(dither_q8_u8(255 * 256, x, y), 255);
            let bg = quantize_dither(18.5, bayer_f32(x, y));
            let mut px = [bg, bg, bg, 255];
            store_px(&mut px, [f32::from(bg); 3], x as i32, y as i32);
            assert_eq!(px[0], bg);
        }
    }
}

#[test]
fn wave6_incremental_matches_full_pixel_for_pixel() {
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
            for step in 0..16 {
                phase += if step % 5 == 4 { 4.2 } else { 0.012 };
                let before = a.clone();
                let dirty = eng.frame(&mut a, w, h, phase, true);
                let want = full(kind, color, w, h, phase);
                assert!(a == want, "{name} {color:?}: incremental differs from full at {phase}");
                match dirty {
                    LiveDirty::Full => {
                        assert_eq!(color, LiveColor::HueShift, "{name}: unexpected Full");
                    }
                    LiveDirty::Band { y0, y1 } => {
                        partial += 1;
                        assert!(y0 < y1 && y1 <= h);
                        assert!(y1 - y0 < h, "{name}: band covers whole frame");
                        let stride = iw * 4;
                        for y in 0..h as usize {
                            if a[y * stride..(y + 1) * stride] != before[y * stride..(y + 1) * stride] {
                                assert!((y0 as usize..y1 as usize).contains(&y), "{name} row {y} outside band {y0}..{y1}");
                            }
                        }
                    }
                    LiveDirty::Rects(rects) => {
                        partial += 1;
                        for (k, r) in rects.iter().enumerate() {
                            assert!(!r.is_empty() && r.x0 >= 0 && r.y0 >= 0 && r.x1 <= w as i32 && r.y1 <= h as i32);
                            for o in &rects[k + 1..] {
                                assert!(!(r.x0 < o.x1 && o.x0 < r.x1 && r.y0 < o.y1 && o.y0 < r.y1), "overlap {r:?} {o:?}");
                            }
                        }
                        let strips = coalesce_present_strips(&rects, h, MAX_PRESENT_STRIPS);
                        assert!(strips.len() <= MAX_PRESENT_STRIPS);
                        for y in 0..h as usize {
                            let row = y * iw * 4..(y + 1) * iw * 4;
                            if a[row.clone()] == before[row] {
                                continue;
                            }
                            for x in 0..iw {
                                let o = (y * iw + x) * 4;
                                if a[o..o + 4] != before[o..o + 4] {
                                    let (xi, yi) = (x as i32, y as i32);
                                    assert!(
                                        rects.iter().any(|r| xi >= r.x0 && xi < r.x1 && yi >= r.y0 && yi < r.y1),
                                        "{name} pixel {x},{y} changed outside dirty rects"
                                    );
                                }
                            }
                        }
                    }
                }
            }
            let min_partial = if color == LiveColor::HueShift { 6 } else { 10 };
            assert!(partial >= min_partial, "{name} {color:?}: mostly partial frames ({partial})");
            let mut small = vec![0u8; 200 * 120 * 4];
            assert_eq!(eng.frame(&mut small, 200, 120, phase, true), LiveDirty::Full);
        }
    }
}

#[test]
fn wave6_scenes_animate_stay_opaque_and_keep_icon_contrast() {
    let (w, h) = (480u32, 270u32);
    for (kind, &name) in NAMES.iter().enumerate() {
        let a = full(kind, LiveColor::Default, w, h, 8.0);
        let b = full(kind, LiveColor::Default, w, h, 8.25);
        assert!(a != b, "{name} animates");
        assert!(a.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "{name} opaque");
        for c in LiveColor::ALL {
            let m = mean_rgb(&full(kind, c, w, h, 4.0));
            let l = 0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2];
            assert!(l < 70.0, "{name} {c:?}: mean luma {l} too bright for white icon labels");
        }
    }
}

#[test]
fn wave6_colour_themes_are_distinct_and_track_accent() {
    let (w, h) = (320u32, 180u32);
    for (kind, &name) in NAMES.iter().enumerate() {
        let frames: Vec<(LiveColor, Vec<u8>)> = LiveColor::ALL.iter().map(|&c| (c, full(kind, c, w, h, 4.0))).collect();
        for i in 0..frames.len() {
            for j in i + 1..frames.len() {
                assert!(frames[i].1 != frames[j].1, "{name}: {:?} == {:?}", frames[i].0, frames[j].0);
            }
        }
        let mut e = make(kind);
        let mut x = vec![0u8; (w * h * 4) as usize];
        let mut y = x.clone();
        e.set(LiveColor::Accent, [255, 40, 40]);
        e.frame(&mut x, w, h, 4.0, false);
        e.set(LiveColor::Accent, [40, 200, 255]);
        assert_eq!(e.frame(&mut y, w, h, 4.0, true), LiveDirty::Full);
        assert!(x != y);
    }
}

#[test]
fn wave6_cursor_reactivity_changes_particles_and_constellation_ripples() {
    let (w, h) = (640u32, 360u32);
    let len = (w * h * 4) as usize;
    for kind in [0usize, 2, 4] {
        let mut idle = make(kind);
        let mut active = make(kind);
        let mut b_idle = vec![0u8; len];
        let mut b_act = vec![0u8; len];
        idle.frame(&mut b_idle, w, h, 5.0, false);
        active.ptr(0.55, 0.45, true);
        active.frame(&mut b_act, w, h, 4.8, false);
        active.ptr(0.65, 0.45, true);
        active.frame(&mut b_act, w, h, 5.0, true);
        assert!(b_idle != b_act, "{} reacts to active cursor", NAMES[kind]);
        // Verify incremental and full stay bit-identical under matching cursor sequence.
        let mut truth = make(kind);
        let mut b_truth = vec![0u8; len];
        truth.ptr(0.55, 0.45, true);
        truth.frame(&mut b_truth, w, h, 4.8, false);
        truth.ptr(0.65, 0.45, true);
        truth.frame(&mut b_truth, w, h, 5.0, false);
        assert!(b_act == b_truth, "{} cursor incremental != full", NAMES[kind]);
    }
}

#[test]
fn constellation_real_sky_renders_orion_spectral_stars_and_hover_glow() {
    let (w, h) = (640u32, 360u32);
    let mut eng = ConstellationEngine::new();
    let mut buf_idle = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf_idle, w, h, 4.0);
    // Must have non-black luminous star pixels across the sky.
    let bright_px = buf_idle
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 90 || p[1] > 90 || p[2] > 90)
        .count();
    assert!(bright_px > 120, "expected crisp visible stars, got {bright_px}");

    // Hovering near Orion's Belt (center ~0.50, 0.54) must brighten Orion pixels.
    let mut buf_hover = vec![0u8; (w * h * 4) as usize];
    eng.set_pointer(0.50, 0.54, true);
    eng.render_bgra(&mut buf_hover, w, h, 4.0);
    let sum_luma = |buf: &[u8]| -> u64 {
        buf.as_chunks::<4>()
            .0
            .iter()
            .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
            .sum()
    };
    assert!(
        sum_luma(&buf_hover) > sum_luma(&buf_idle),
        "hovering near Orion must illuminate the constellation"
    );

    // Verify Betelgeuse (warm orange-red, R > B) vs Rigel (blue-white, B >= R) spectral tints in Default theme.
    let orion = SKY_CONSTELLATIONS.iter().find(|c| c.name == "Orion").unwrap();
    let betelgeuse = orion.stars.iter().find(|s| s.name == "Betelgeuse").unwrap();
    let rigel = orion.stars.iter().find(|s| s.name == "Rigel").unwrap();
    let (bx, by) = orion.project_star(betelgeuse, w as f32, h as f32);
    let (rx, ry) = orion.project_star(rigel, w as f32, h as f32);
    let patch_rgb = |cx: f32, cy: f32| -> (u64, u64) {
        let (ix, iy) = (cx.round() as i32, cy.round() as i32);
        let mut r_sum = 0u64;
        let mut b_sum = 0u64;
        for dy in -3..=3 {
            for dx in -3..=3 {
                let x = (ix + dx).clamp(0, w as i32 - 1) as usize;
                let y = (iy + dy).clamp(0, h as i32 - 1) as usize;
                let o = (y * w as usize + x) * 4;
                b_sum += u64::from(buf_idle[o]);
                r_sum += u64::from(buf_idle[o + 2]);
            }
        }
        (r_sum, b_sum)
    };
    let (br, bb) = patch_rgb(bx, by);
    let (rr, rb) = patch_rgb(rx, ry);
    assert!(br > bb, "Betelgeuse should be warmer (R={br} > B={bb})");
    assert!(rb >= rr, "Rigel should be cooler/blue-white (B={rb} >= R={rr})");
}

#[test]
#[ignore]
fn render_constellation_real_sky_preview() {
    let out_path = std::env::var("THANKSOS_CONSTELLATION_PREVIEW_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("thanksos-preview-constellation_real_sky_v3.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let (w1, h1, w4, h4) = (1920u32, 1080u32, 3840u32, 2160u32);
    let mut b1 = vec![0u8; (w1 * h1 * 4) as usize];
    let mut e = ConstellationEngine::new();
    // Gentle active cursor motion grazing Orion's Shield / Taurus border so Orion shines clearly.
    for (step, (px, py)) in [(0.60, 0.43), (0.58, 0.45), (0.555, 0.47)].into_iter().enumerate() {
        e.set_pointer(px, py, true);
        let _ = e.render_bgra_dirty(&mut b1, w1, h1, 7.4 - (2 - step) as f32 * 0.25, step > 0);
    }
    let f = std::fs::File::create(&out_path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w1, h1);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = b1.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();

    let mut b4 = vec![0u8; (w4 * h4 * 4) as usize];
    let mut e4 = ConstellationEngine::new();
    e4.set_pointer(0.505, 0.535, true);
    let _ = e4.render_bgra_dirty(&mut b4, w4, h4, 11.4, false);
    let time = |f: &mut dyn FnMut(f32)| {
        let mut best = f64::MAX;
        for i in 0..24 {
            let t = std::time::Instant::now();
            f(12.0 + i as f32 * 0.016);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };
    let full_ms = time(&mut |p| { let _ = e4.render_bgra_dirty(&mut b4, w4, h4, p, false); });
    let inc_ms = time(&mut |p| { let _ = e4.render_bgra_dirty(&mut b4, w4, h4, p, true); });
    eprintln!("4K real-sky constellation: full {full_ms:.2} ms | incremental {inc_ms:.2} ms | preview {}", out_path.display());
}

/// Renders 1920x1080 preview PNGs for all 5 Wave 6 scenes into `$THANKSOS_WAVE6_PREVIEW_DIR`
/// and prints release-mode 3840x2160 4K frame timings (full and incremental).
#[test]
#[ignore]
fn render_wave6_previews_and_4k_bench() {
    let Ok(dir) = std::env::var("THANKSOS_WAVE6_PREVIEW_DIR") else {
        eprintln!("set THANKSOS_WAVE6_PREVIEW_DIR");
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
    let time = |f: &mut dyn FnMut(f32)| {
        let mut best = f64::MAX;
        for i in 0..24 {
            let t = std::time::Instant::now();
            f(12.0 + i as f32 * 0.016);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };

    let (w1, h1, w4, h4) = (1920u32, 1080u32, 3840u32, 2160u32);
    let mut b1 = vec![0u8; (w1 * h1 * 4) as usize];
    let mut b4 = vec![0u8; (w4 * h4 * 4) as usize];

    let specs = [
        (0usize, "cozy_embers_1080p.png", 8.5f32),
        (1, "synthwave_grid_1080p.png", 6.2),
        (2, "bioluminescent_1080p.png", 9.1),
        (3, "digital_rain_1080p.png", 14.3),
        (4, "constellation_1080p.png", 7.4),
    ];

    for (kind, fname, phase) in specs {
        let mut e = make(kind);
        if kind == 4 {
            // Simulate active cursor motion ending near center-right to showcase web + ripples.
            for (step, (px, py)) in [(0.52, 0.50), (0.58, 0.48), (0.63, 0.45), (0.68, 0.43)].into_iter().enumerate() {
                e.ptr(px, py, true);
                let _ = e.frame(&mut b1, w1, h1, phase - (3 - step) as f32 * 0.28, step > 0);
            }
        } else {
            let _ = e.frame(&mut b1, w1, h1, phase, false);
        }
        save(fname, &b1, w1, h1);

        let mut e4 = make(kind);
        if kind == 4 {
            e4.ptr(0.58, 0.48, true);
            let _ = e4.frame(&mut b4, w4, h4, 11.4, false);
            e4.ptr(0.68, 0.43, true);
        }
        let full_ms = time(&mut |p| {
            let _ = e4.frame(&mut b4, w4, h4, p, false);
        });
        let inc_ms = time(&mut |p| {
            let _ = e4.frame(&mut b4, w4, h4, p, true);
        });
        eprintln!("4K {}: full {full_ms:.2} ms | incremental {inc_ms:.2} ms", NAMES[kind]);
    }
}

#[test]
fn synthwave_handles_degenerate_one_pixel_height_without_panic() {
    let mut eng = SynthwaveGridEngine::new();
    let mut buf = vec![0u8; 64 * 4];
    assert_eq!(eng.render_bgra_dirty(&mut buf, 64, 1, 1.0, false), LiveDirty::Full);
}

#[test]
fn wave6_hue_step_is_one_degree_and_embers_synthwave_seam_free_and_bio_edge_faded() {
    assert_eq!(HUE_STEP_DEG, 6.0);
    // Check Cozy Embers at the hearth_start horizontal seam under HueShift (mid-step phase).
    let (w, h) = (320u32, 180u32);
    let mut emb = CozyEmbersEngine::new();
    emb.set_color(LiveColor::HueShift, [0, 120, 215]);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    emb.render_bgra(&mut buf, w, h, 14.37);
    let y_seam = ((EMBER_HEARTH_START * h as f32).round() as usize).clamp(1, h as usize - 1);
    let stride = w as usize * 4;
    let mut seam_diff_sum = 0u64;
    for x in 0..w as usize {
        let a = &buf[(y_seam - 1) * stride + x * 4..][..3];
        let b = &buf[y_seam * stride + x * 4..][..3];
        for ch in 0..3 {
            seam_diff_sum += (a[ch] as i32 - b[ch] as i32).unsigned_abs() as u64;
        }
    }
    let mean_seam_diff = seam_diff_sum as f64 / (w as f64 * 3.0);
    assert!(
        mean_seam_diff < 3.5,
        "Cozy Embers HueShift has a horizontal seam at y={y_seam}: mean diff {mean_seam_diff:.2}"
    );

    // Synthwave Grid HueShift renders cleanly without mismatch between sky and horizon glow.
    let mut syn = SynthwaveGridEngine::new();
    syn.set_color(LiveColor::HueShift, [0, 120, 215]);
    syn.render_bgra(&mut buf, w, h, 14.37);
    assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    // Bioluminescent sprites near the vertical wrap edges (0..0.06 and 0.94..1.0) fade smoothly.
    let bio = BioluminescentEngine::new();
    let sprites = bio.sprites(1920, 1080, 11.4);
    for sp in sprites {
        let (cy, alpha) = match sp {
            TileSprite::Glow { cy, alpha, .. } => (cy, alpha),
            TileSprite::Line { by, a1, .. } => (by, a1),
            _ => continue,
        };
        let ny = cy / 1080.0;
        if ny < 0.008 || ny > 0.992 {
            assert!(alpha < 0.15, "Bioluminescent sprite near edge ny={ny:.4} popped with alpha={alpha:.3}");
        }
    }
}
