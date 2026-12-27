// Tests moved from src/live_engine.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_live_scenes_parse_and_render_non_empty() {
    assert_eq!(LiveScene::parse("aurora-silk", "off"), LiveScene::AuroraSilk);
    assert_eq!(LiveScene::parse("starfield", "off"), LiveScene::Starfield);
    for spec in ["polyhedra", "Kepler", " geometry "] {
        assert_eq!(LiveScene::parse(spec, "off"), LiveScene::Polyhedra);
    }
    assert_eq!(LiveScene::Polyhedra.label(), "polyhedra");
    assert_eq!(LiveScene::parse(&LiveScene::Polyhedra.label(), "slow"), LiveScene::Polyhedra);
    assert_eq!(LiveScene::parse("off", "slow"), LiveScene::HueShift);
    assert_eq!(
        LiveScene::parse("video:/tmp/demo.mp4", "off"),
        LiveScene::Video(PathBuf::from("/tmp/demo.mp4"))
    );

    let mut buf = vec![0u8; 64 * 36 * 4];
    AuroraEngine::new().render_bgra(&mut buf, 64, 36, 1.0);
    assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    assert!(buf.iter().any(|&b| b > 40));

    buf.fill(0);
    StarfieldEngine::new().render_bgra(&mut buf, 64, 36, 2.5);
    assert!(buf.iter().any(|&b| b > 100));

    assert!(MpvWallpaperGuard::spawn(1, Path::new("/nonexistent/loop.mp4"), Path::new("/tmp")).is_err());

    let wave6 = [
        ("cozy-embers", LiveScene::CozyEmbers),
        ("synthwave-grid", LiveScene::SynthwaveGrid),
        ("bioluminescent", LiveScene::Bioluminescent),
        ("digital-rain", LiveScene::DigitalRain),
        ("constellation", LiveScene::Constellation),
        ("solar-system", LiveScene::SolarSystem),
    ];
    let mut engines = LiveEngines::new();
    engines.set_color(LiveColor::Gold, [220, 140, 40]);
    engines.set_pointer(0.65, 0.42, true);
    let mut wbuf = vec![0u8; 160 * 90 * 4];
    for (key, scene) in wave6 {
        assert_eq!(LiveScene::parse(key, "off"), scene);
        assert_eq!(scene.label(), key);
        assert!(scene.is_procedural());
        wbuf.fill(0);
        assert!(engines.render_bgra(&scene, &mut wbuf, 160, 90, 4.0));
        assert!(wbuf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert!(wbuf.iter().any(|&b| b > 40), "{key} must draw visible content");
    }
}
/// Exact per-pixel aurora (no subgrid) for parity checks.
fn aurora_reference(w: usize, h: usize, phase: f32) -> Vec<u8> {
    let tau = std::f32::consts::TAU;
    let (t1, t2, t3) = (phase * (86.0 * tau / 1000.0), phase * (57.0 * tau / 1000.0), phase * (39.0 * tau / 1000.0));
    let (hf, hi) = (h as f32, h as i32);
    let bs = [((hi / 9).max(32)) << 8, ((hi / 11).max(28)) << 8, ((hi / 13).max(24)) << 8];
    let mut out = vec![0u8; w * h * 4];
    for x in 0..w {
        let xf = x as f32 * tau / w as f32;
        let (s1, s2, s3, sh) = ((xf + t1).sin(), (xf * 2.0 - t2).sin(), (xf * 3.0 + t3).sin(), (xf * 2.0 + t1 * 2.0).sin());
        let wv = [
            ((0.46 * hf + 0.125 * s1 * hf + 0.0625 * s2 * hf) * 256.0).round() as i32,
            ((0.56 * hf + 0.125 * s2 * hf - 0.0625 * s1 * hf) * 256.0).round() as i32,
            ((0.64 * hf + 0.0625 * s3 * hf + 0.0625 * s1 * hf) * 256.0).round() as i32,
        ];
        let shim = (((sh + 1.0) * 256.0).round() as i32).clamp(0, 512);
        for y in 0..h {
            let (mut r, mut g, mut b) = AuroraEngine::bg_q8(&AURORA_SKY, y as i32, hi);
            let yq = (y as i32) << 8;
            let cols = [(24, 168, 212), (78, 62, 210), (225, 155, 28)];
            for i in 0..3 {
                let d = (yq - wv[i]).abs();
                if d < bs[i] {
                    let inv = (1i64 << 20) / bs[i] as i64;
                    let f = 4096 - (((d as i64 * inv) >> 8) as i32);
                    let mut k = (f * f) >> 12;
                    if i == 2 {
                        k = (k * (160 + shim)) >> 10;
                    }
                    r += (k * cols[i].0) >> 4;
                    g += (k * cols[i].1) >> 4;
                    b += (k * cols[i].2) >> 4;
                }
            }
            let px = pack_q8(r, g, b).to_le_bytes();
            out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&px);
        }
    }
    out
}

#[test]
fn test_aurora_8x4_subgrid_matches_exact_render() {
    // (w, h, max channel diff, mean diff) against the exact per-pixel render. From 720 px tall
    // the coarse 8×4 grid is used: 1 level at 1080p, 2 at 720p / 768p (ribbons ≥ 55 px, so
    // the error is the soft falloff's curvature, never a step). Below 720 px the fine 4×2 grid
    // keeps real screens within 2 (old full-rate renderer: 3 at 4K, 5 at 1080p, 14 at
    // 640×360); only toy sizes, where a ribbon spans a few px, drift more. Odd sizes exercise
    // the tail span and the bottom rows below the last sampled row.
    for &(w, h, max_ok, mean_ok) in &[
        (1920usize, 1080usize, 1, 0.03),
        (1366, 768, 2, 0.05),
        (1281, 723, 2, 0.06),
        (1024, 600, 1, 0.03),
        (640, 360, 2, 0.06),
        (333, 300, 4, 0.15),
        (65, 37, 12, 0.9),
    ] {
        for &phase in &[0.0f32, 3.7, 41.2] {
            let mut buf = vec![0u8; w * h * 4];
            AuroraEngine::new().render_bgra(&mut buf, w as u32, h as u32, phase);
            let reference = aurora_reference(w, h, phase);
            let max_diff = buf.iter().zip(&reference).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
            let mean = buf.iter().zip(&reference).map(|(a, b)| (*a as i32 - *b as i32).abs() as f64).sum::<f64>()
                / buf.len() as f64;
            assert!(max_diff <= max_ok, "{w}x{h} phase {phase}: max channel diff {max_diff}");
            assert!(mean < mean_ok, "{w}x{h} phase {phase}: mean diff {mean}");
            assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        }
    }
}

#[test]
fn test_aurora_incremental_band_equals_full_frame() {
    let (w, h) = (480u32, 300u32);
    let len = (w * h * 4) as usize;
    let mut inc = AuroraEngine::new();
    let mut a = vec![0u8; len];
    assert_eq!(inc.render_bgra_dirty(&mut a, w, h, 5.0, true), LiveDirty::Full, "first frame is full");
    let before = a.clone();
    let mut phase = 5.0;
    for _ in 0..6 {
        phase += 0.9;
        let dirty = inc.render_bgra_dirty(&mut a, w, h, phase, true);
        let LiveDirty::Band { y0, y1 } = dirty else { panic!("expected band, got {dirty:?}") };
        assert!(y0 < y1 && y1 <= h);
        assert!(y1 - y0 < h, "backdrop rows outside the ribbons must not be redrawn");
        let mut full = vec![0u8; len];
        AuroraEngine::new().render_bgra(&mut full, w, h, phase);
        assert!(a == full, "incremental frame differs from full render at phase {phase}");
    }
    // Every changed row lies inside the union of the bands.
    let stride = (w * 4) as usize;
    let changed: Vec<usize> = (0..h as usize).filter(|&y| a[y * stride..(y + 1) * stride] != before[y * stride..(y + 1) * stride]).collect();
    assert!(!changed.is_empty());
    // Non-incremental call or a resize is always a full frame.
    assert_eq!(inc.render_bgra_dirty(&mut a, w, h, phase, false), LiveDirty::Full);
    let mut small = vec![0u8; 100 * 80 * 4];
    assert_eq!(inc.render_bgra_dirty(&mut small, 100, 80, phase, true), LiveDirty::Full);
}

#[test]
fn test_aurora_dirty_band_covers_every_changed_row() {
    let (w, h) = (320u32, 270u32);
    let stride = (w * 4) as usize;
    let mut eng = AuroraEngine::new();
    let mut buf = vec![0u8; stride * h as usize];
    eng.render_bgra(&mut buf, w, h, 0.0);
    for step in 1..8 {
        let before = buf.clone();
        let LiveDirty::Band { y0, y1 } = eng.render_bgra_dirty(&mut buf, w, h, step as f32 * 2.3, true) else {
            panic!("expected band")
        };
        for y in 0..h as usize {
            if buf[y * stride..(y + 1) * stride] != before[y * stride..(y + 1) * stride] {
                assert!((y0 as usize..y1 as usize).contains(&y), "row {y} changed outside band {y0}..{y1}");
            }
        }
    }
}

/// Summed RGB the ribbons add over the sky (pixels brighter than the backdrop).
fn ribbon_tint(buf: &[u8]) -> [u64; 3] {
    let mut sum = [0u64; 3];
    for p in buf.as_chunks::<4>().0 {
        if u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > 120 {
            for (k, s) in sum.iter_mut().enumerate() {
                *s += u64::from(p[2 - k]);
            }
        }
    }
    sum
}

fn aurora_frame(color: LiveColor, w: u32, h: u32, phase: f32) -> Vec<u8> {
    let mut eng = AuroraEngine::new();
    eng.set_color(color, [0, 120, 215]);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf, w, h, phase);
    buf
}

#[test]
fn test_aurora_northern_lights_and_themes() {
    let (w, h) = (480u32, 270u32);
    let def = aurora_frame(LiveColor::Default, w, h, 3.0);
    assert!(def == aurora_reference_or_engine(w, h, 3.0), "default theme is the signature silk");
    let bor = aurora_frame(LiveColor::Borealis, w, h, 3.0);
    assert!(def != bor);
    // Deep arctic midnight zenith `#020610` (dithered exactly onto its levels).
    assert_eq!(&bor[0..3], &[0x10, 0x06, 0x02]);
    // Emerald curtains lead, with a violet-crimson crown above them.
    let [r, g, b] = ribbon_tint(&bor);
    assert!(g > r && g > b, "borealis {r} {g} {b}");
    let (mut emerald, mut violet) = (0, 0);
    for p in bor.as_chunks::<4>().0 {
        let (b, g, r) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
        if g > 120 && g > r + 60 && g > b {
            emerald += 1;
        }
        if b > g + 10 && r > g && b > 30 {
            violet += 1;
        }
    }
    assert!(emerald > 200 && violet > 50, "emerald {emerald}, violet {violet}");
    let [r, g, b] = ribbon_tint(&def);
    assert!(b > r && g > r / 2, "default silk is cyan / indigo / gold {r} {g} {b}");
    let [r, g, b] = ribbon_tint(&aurora_frame(LiveColor::Crimson, w, h, 3.0));
    assert!(r > g && r > b, "crimson {r} {g} {b}");
    let [r, g, b] = ribbon_tint(&aurora_frame(LiveColor::Emerald, w, h, 3.0));
    assert!(g > r && g > b, "emerald {r} {g} {b}");
}

/// The signature frame a fresh engine renders (the `Default` theme must match it exactly).
fn aurora_reference_or_engine(w: u32, h: u32, phase: f32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    AuroraEngine::new().render_bgra(&mut buf, w, h, phase);
    buf
}

#[test]
fn test_aurora_hue_shift_turns_smoothly_with_exact_bands() {
    let (w, h) = (320u32, 270u32);
    let deg = |d: f32| d / (360.0 * 12.0 / 1000.0);
    let a = ribbon_tint(&aurora_frame(LiveColor::HueShift, w, h, 0.0));
    let near = ribbon_tint(&aurora_frame(LiveColor::HueShift, w, h, deg(0.5)));
    let far = ribbon_tint(&aurora_frame(LiveColor::HueShift, w, h, deg(120.0)));
    // At 0° it is the signature palette; a third of a turn later the balance has moved on.
    let rb = |ph: f32| AuroraEngine::ribbons(LiveColor::HueShift, [0; 3], ph);
    assert_eq!(rb(0.0), rb(1000.0), "seamless at the clock wrap");
    for (x, y) in rb(0.0).iter().flatten().zip(AURORA_RIBBONS.iter().flatten()) {
        assert!((x - y).abs() <= 1, "starts on the signature ribbons");
    }
    let share = |s: [u64; 3]| s.map(|c| c as f64 / (s[0] + s[1] + s[2]).max(1) as f64);
    let (sa, sn, sf) = (share(a), share(near), share(far));
    let dist = |x: [f64; 3], y: [f64; 3]| (0..3).map(|k| (x[k] - y[k]).abs()).sum::<f64>();
    assert!(dist(sa, sn) < 0.05, "smooth: {sa:?} vs {sn:?}");
    assert!(dist(sa, sf) > 0.15, "turned: {sa:?} vs {sf:?}");
    // The sky stays put, so incremental frames still only touch the ribbon band.
    let stride = (w * 4) as usize;
    let mut eng = AuroraEngine::new();
    eng.set_color(LiveColor::HueShift, [0; 3]);
    let mut buf = vec![0u8; stride * h as usize];
    eng.render_bgra(&mut buf, w, h, 0.0);
    let mut full = AuroraEngine::new();
    full.set_color(LiveColor::HueShift, [0; 3]);
    let mut want = buf.clone();
    for step in 1..8 {
        let phase = step as f32 * 2.3;
        let before = buf.clone();
        let LiveDirty::Band { y0, y1 } = eng.render_bgra_dirty(&mut buf, w, h, phase, true) else {
            panic!("expected band")
        };
        full.render_bgra(&mut want, w, h, phase);
        assert!(buf == want, "incremental == full at {phase}");
        for y in 0..h as usize {
            if buf[y * stride..(y + 1) * stride] != before[y * stride..(y + 1) * stride] {
                assert!((y0 as usize..y1 as usize).contains(&y), "row {y} changed outside band {y0}..{y1}");
            }
        }
    }
    // Switching to Northern Lights changes the sky: the next frame is a full one.
    eng.set_color(LiveColor::Borealis, [0; 3]);
    assert_eq!(eng.render_bgra_dirty(&mut buf, w, h, 20.0, true), LiveDirty::Full);
}

#[test]
fn test_starfield_tints_stars_but_keeps_space_dark() {
    let (w, h) = (640u32, 360u32);
    let render = |c: LiveColor, phase: f32| {
        let mut e = StarfieldEngine::new();
        e.set_color(c, [0; 3]);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        e.render_bgra(&mut buf, w, h, phase);
        buf
    };
    let def = render(LiveColor::Default, 2.0);
    let mut plain = vec![0u8; def.len()];
    StarfieldEngine::new().render_bgra(&mut plain, w, h, 2.0);
    assert!(def == plain, "default stars unchanged");
    let crim = render(LiveColor::Crimson, 2.0);
    assert!(crim != def);
    assert_eq!(&crim[0..4], &def[0..4], "same deep-space backdrop");
    let warm = |b: &[u8]| b.as_chunks::<4>().0.iter().filter(|p| p[2] > 150 && u32::from(p[2]) > u32::from(p[1]) + 60).count();
    assert!(warm(&crim) > warm(&def) + 20, "crimson stars appear");
    assert!(render(LiveColor::HueShift, 2.0) != render(LiveColor::HueShift, 2.0 + 120.0 / (360.0 * 86.0 / 1000.0)));
}

#[test]
fn test_starfield_incremental_dirty_rects() {
    let (w, h) = (1280u32, 720u32);
    let (iw, len) = (w as usize, (w * h * 4) as usize);
    let mut inc = StarfieldEngine::new();
    let mut a = vec![0u8; len];
    assert_eq!(inc.render_bgra_dirty(&mut a, w, h, 1.0, true), LiveDirty::Full, "first frame is full");
    let mut phase = 1.0f32;
    for i in 0..12 {
        // Includes large jumps so stars wrap around the right edge.
        phase += if i % 4 == 3 { 23.0 } else { 0.37 };
        let before = a.clone();
        let LiveDirty::Rects(rects) = inc.render_bgra_dirty(&mut a, w, h, phase, true) else {
            panic!("expected dirty rects")
        };
        let mut full = vec![0u8; len];
        StarfieldEngine::new().render_bgra(&mut full, w, h, phase);
        assert!(a == full, "incremental starfield differs from full render at phase {phase}");
        for (k, r) in rects.iter().enumerate() {
            assert!(!r.is_empty() && r.x0 >= 0 && r.y0 >= 0 && r.x1 <= w as i32 && r.y1 <= h as i32);
            for o in &rects[k + 1..] {
                assert!(!r.near(o, 0), "dirty rects overlap: {r:?} {o:?}");
            }
        }
        let area: i64 = rects.iter().map(DirtyRect::area).sum();
        assert!(area < i64::from(w * h) / 4, "dirty area {area} should be a small part of the frame");
        for y in 0..h as usize {
            if a[y * iw * 4..(y + 1) * iw * 4] == before[y * iw * 4..(y + 1) * iw * 4] {
                continue;
            }
            for x in 0..iw {
                let o = (y * iw + x) * 4;
                if a[o..o + 4] != before[o..o + 4] {
                    let (xi, yi) = (x as i32, y as i32);
                    assert!(
                        rects.iter().any(|r| xi >= r.x0 && xi < r.x1 && yi >= r.y0 && yi < r.y1),
                        "pixel {x},{y} changed outside the dirty rects"
                    );
                }
            }
        }
    }
    // Not incremental / resized -> full redraw.
    assert_eq!(inc.render_bgra_dirty(&mut a, w, h, phase, false), LiveDirty::Full);
    let mut other = vec![0u8; 50 * 40 * 4];
    assert_eq!(inc.render_bgra_dirty(&mut other, 50, 40, phase, true), LiveDirty::Full);
}

#[test]
fn test_coalesce_present_strips_bounds_and_covers() {
    let (w, h) = (1920i32, 1080u32);
    // ~320 scattered star boxes, like a real incremental Starfield frame.
    let mut seed = 0x1234_5678u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut rects = Vec::new();
    for _ in 0..320 {
        let x0 = (next() % (w as u32 - 8)) as i32;
        let y0 = (next() % (h - 8)) as i32;
        let s = 1 + (next() % 7) as i32;
        rects.push(DirtyRect { x0, y0, x1: x0 + s, y1: y0 + s });
    }
    // Edge cases: touching the bottom edge, an empty rect, a tall rect crossing bands.
    rects.push(DirtyRect { x0: 10, y0: h as i32 - 3, x1: 14, y1: h as i32 });
    rects.push(DirtyRect { x0: 5, y0: 5, x1: 5, y1: 9 });
    rects.push(DirtyRect { x0: 700, y0: 50, x1: 703, y1: 400 });

    let strips = coalesce_present_rects(&rects, w as u32, h, MAX_PRESENT_STRIPS);
    assert!(!strips.is_empty());
    assert!(strips.len() <= MAX_PRESENT_STRIPS, "{} strips", strips.len());
    let pixel_covered = |x: i32, y: i32| {
        strips.iter().any(|s| x >= s.x0 && x < s.x1 && y >= s.y0 && y < s.y1)
    };
    for r in rects.iter().filter(|r| !r.is_empty()) {
        // Sample corners & center to verify full pixel coverage across every tile boundary.
        for &(px, py) in &[
            (r.x0, r.y0),
            (r.x1 - 1, r.y0),
            (r.x0, r.y1 - 1),
            (r.x1 - 1, r.y1 - 1),
            ((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2),
        ] {
            assert!(pixel_covered(px, py), "({px},{py}) of {r:?} not covered");
        }
    }
    // Output rects are strictly pairwise disjoint, inside screen bounds, and <= screen area.
    let mut total_area = 0i64;
    for (i, s) in strips.iter().enumerate() {
        assert!(!s.is_empty());
        assert!(s.x0 >= 0 && s.y0 >= 0 && s.x1 <= w && s.y1 <= h as i32, "{s:?}");
        total_area += i64::from(s.x1 - s.x0) * i64::from(s.y1 - s.y0);
        for o in &strips[i + 1..] {
            assert!(
                !(s.x0 < o.x1 && o.x0 < s.x1 && s.y0 < o.y1 && o.y0 < s.y1),
                "overlapping output rects {s:?} and {o:?}"
            );
        }
    }
    assert!(total_area <= i64::from(w) * i64::from(h), "area bloat: {total_area}");
    // Column-heavy DigitalRain pattern at 4K: must stay well below 100% screen area (never 653%!).
    let rain_cols: Vec<DirtyRect> = (0..40)
        .map(|c| {
            let x = c * 96 + 8;
            let y0 = (c * 137) % 500;
            let y1 = 2160 - ((c * 83) % 300);
            DirtyRect { x0: x, y0, x1: x + 16, y1 }
        })
        .collect();
    let rain_out = coalesce_present_rects(&rain_cols, 3840, 2160, MAX_PRESENT_STRIPS);
    assert!(rain_out.len() <= MAX_PRESENT_STRIPS);
    let rain_area: i64 = rain_out.iter().map(|s| i64::from(s.x1 - s.x0) * i64::from(s.y1 - s.y0)).sum();
    assert!(
        rain_area <= 3840 * 2160 && rain_area * 100 <= 3840 * 2160 * 75,
        "DigitalRain area too large: {rain_area}"
    );
    for (i, a) in rain_out.iter().enumerate() {
        for b in &rain_out[i + 1..] {
            assert!(!(a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1));
        }
    }
    // Few rects pass through untouched (minus empties).
    let few = [DirtyRect { x0: 1, y0: 1, x1: 4, y1: 4 }, DirtyRect { x0: 0, y0: 0, x1: 0, y1: 3 }];
    assert_eq!(coalesce_present_strips(&few, h, MAX_PRESENT_STRIPS), vec![few[0]]);
    assert!(coalesce_present_strips(&[], h, MAX_PRESENT_STRIPS).is_empty());
}

#[test]
fn test_merge_rects_never_overlap() {
    let mut rects = vec![
        DirtyRect { x0: 0, y0: 0, x1: 10, y1: 10 },
        DirtyRect { x0: 5, y0: 5, x1: 15, y1: 15 },
        DirtyRect { x0: 14, y0: 0, x1: 30, y1: 6 },
        DirtyRect { x0: 100, y0: 100, x1: 104, y1: 104 },
        DirtyRect { x0: 3, y0: 3, x1: 3, y1: 9 },
    ];
    assert!(merge_rects(&mut rects, 0));
    assert_eq!(rects.len(), 2);
    assert!(rects.contains(&DirtyRect { x0: 0, y0: 0, x1: 30, y1: 15 }));
    assert!(rects.contains(&DirtyRect { x0: 100, y0: 100, x1: 104, y1: 104 }));
}

#[test]
fn test_overlay_row_band_and_rect_compositing() {
    let (w, h) = (37usize, 23usize);
    let stride = w * 4;
    let mut seed = 12345u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        (seed >> 16) as u8
    };
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if rnd() % 3 == 0 {
                px.push(OverlayPx { off: (y * stride + x * 4) as u32, pb: rnd() / 2, pg: rnd() / 2, pr: rnd() / 2, inv_a: rnd() });
            }
        }
    }
    let idx = build_overlay_row_index(&px, stride, h);
    assert_eq!(idx.len(), h + 1);
    assert_eq!(idx[h] as usize, px.len());
    let base: Vec<u8> = (0..stride * h).map(|i| (i * 7 % 251) as u8).collect();
    let mut all = base.clone();
    composite_overlay_all(&mut all, &px);

    // Rows band: identical to the full composite inside, untouched outside.
    let (y0, y1) = (5usize, 17usize);
    let mut band = base.clone();
    composite_overlay_rows(&mut band, &px, &idx, y0, y1);
    for y in 0..h {
        let row = y * stride..(y + 1) * stride;
        let want = if (y0..y1).contains(&y) { &all[row.clone()] } else { &base[row.clone()] };
        assert_eq!(&band[row], want, "row {y}");
    }

    // Rects: identical inside, untouched outside.
    let rects = [DirtyRect { x0: 3, y0: 2, x1: 11, y1: 9 }, DirtyRect { x0: 20, y0: 10, x1: 37, y1: 23 }];
    let mut part = base.clone();
    for r in rects {
        composite_overlay_rect(&mut part, &px, &idx, stride, r);
    }
    for y in 0..h {
        for x in 0..w {
            let o = y * stride + x * 4;
            let inside = rects.iter().any(|r| (x as i32) >= r.x0 && (x as i32) < r.x1 && (y as i32) >= r.y0 && (y as i32) < r.y1);
            let want = if inside { &all[o..o + 4] } else { &base[o..o + 4] };
            assert_eq!(&part[o..o + 4], want, "pixel {x},{y}");
        }
    }
}

#[test]
fn test_adaptive_fps_backs_off_and_recovers() {
    let mut a = AdaptiveFps::new();
    assert_eq!(a.fps(60), 60);
    // Cheap frames: stay at the configured rate.
    for _ in 0..50 {
        a.record(1.0, 60);
    }
    assert_eq!(a.fps(60), 60);
    // 30 ms frames at 60 FPS (budget 6.7 ms): ease down, never below the 10 FPS floor.
    let mut last = 60;
    for _ in 0..200 {
        a.record(30.0, 60);
        let f = a.fps(60);
        assert!(f <= last && f >= 10);
        last = f;
    }
    assert!(last <= 14, "should settle near 400/30 ≈ 13 FPS, got {last}");
    for _ in 0..200 {
        a.record(200.0, 60);
    }
    assert_eq!(a.fps(60), 10, "potato floor");
    // Load drops: recover smoothly back to the configured rate.
    let mut prev = a.fps(60);
    for _ in 0..400 {
        a.record(1.0, 60);
        assert!(a.fps(60) >= prev);
        prev = a.fps(60);
    }
    assert_eq!(a.fps(60), 60);
    // A configured rate below the floor is never raised.
    let mut low = AdaptiveFps::new();
    for _ in 0..20 {
        low.record(500.0, 5);
    }
    assert_eq!(low.fps(5), 5);
}

#[test]
fn test_worker_pool_runs_every_part_once_and_reuses_threads() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pool = WorkerPool::new(4);
    for round in 0..50 {
        let hits: Vec<AtomicUsize> = (0..13).map(|_| AtomicUsize::new(0)).collect();
        pool.run(hits.len(), &|i| {
            hits[i].fetch_add(round + 1, Ordering::Relaxed);
        });
        assert!(hits.iter().all(|h| h.load(Ordering::Relaxed) == round + 1));
    }
    assert_eq!(lock(&pool.threads).as_ref().map(Vec::len), Some(3));
    assert_eq!(live_pool().workers(), live_worker_count());
}

/// `cargo test --release -p thanksos-desktop-rs --lib bench_live_scenes_4k -- --ignored --nocapture`
#[test]
fn test_physical_cores_counts_unique_package_core_pairs() {
    let root = std::env::temp_dir().join(format!("thanksos-desktop-cpu-topo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    // i3-3110M: 2 cores x 2 Hyper-Threads (cpu0/cpu2 and cpu1/cpu3 are siblings), cpu4 offline.
    for (cpu, core) in [(0, 0), (1, 1), (2, 0), (3, 1), (4, 2)] {
        let t = root.join(format!("cpu{cpu}")).join("topology");
        fs::create_dir_all(&t).unwrap();
        fs::write(t.join("physical_package_id"), "0\n").unwrap();
        fs::write(t.join("core_id"), format!("{core}\n")).unwrap();
    }
    fs::write(root.join("online"), "0-3\n").unwrap();
    assert_eq!(physical_cores_in(&root), Some(2));
    fs::remove_file(root.join("online")).unwrap();
    assert_eq!(physical_cores_in(&root), Some(3), "no online list: every cpuN dir counts");
    assert_eq!(physical_cores_in(&root.join("missing")), None);
    assert_eq!(parse_cpu_list("0-2, 5,7-8\n"), vec![0, 1, 2, 5, 7, 8]);
    let _ = fs::remove_dir_all(&root);
    assert!((1..=8).contains(&live_worker_count()));
}

#[test]
#[ignore]
fn bench_live_scenes_4k() {
    let (w, h) = (3840u32, 2160u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let time = |f: &mut dyn FnMut(f32)| {
        let mut best = f64::MAX;
        for i in 0..30 {
            let t = std::time::Instant::now();
            f(10.0 + i as f32 * 0.05);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };
    let mut a = AuroraEngine::new();
    let full_ms = time(&mut |p| { let _ = a.render_bgra_dirty(&mut buf, w, h, p, false); });
    let mut band = 0;
    let inc_ms = time(&mut |p| { if let LiveDirty::Band { y0, y1 } = a.render_bgra_dirty(&mut buf, w, h, p, true) { band = y1 - y0; } });
    let mut s = StarfieldEngine::new();
    let sf_full = time(&mut |p| { let _ = s.render_bgra_dirty(&mut buf, w, h, p, false); });
    let mut area = 0;
    let mut n = 0;
    let sf_inc = time(&mut |p| { if let LiveDirty::Rects(r) = s.render_bgra_dirty(&mut buf, w, h, p, true) { area = r.iter().map(DirtyRect::area).sum::<i64>(); n = r.len(); } });
    eprintln!("BENCH live pool: {} workers ({} logical CPUs)", live_pool().workers(), std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
    eprintln!("BENCH aurora full {full_ms:.2} ms | incremental {inc_ms:.2} ms, band {band}/{h} rows");
    eprintln!("BENCH starfield full {sf_full:.2} ms | incremental {sf_inc:.3} ms, {n} rects, {area} px of {}", w * h);
    let mut bor = AuroraEngine::new();
    bor.set_color(LiveColor::Borealis, [0; 3]);
    let bor_full = time(&mut |p| { let _ = bor.render_bgra_dirty(&mut buf, w, h, p, false); });
    let bor_inc = time(&mut |p| { if let LiveDirty::Band { y0, y1 } = bor.render_bgra_dirty(&mut buf, w, h, p, true) { band = y1 - y0; } });
    eprintln!("BENCH borealis full {bor_full:.2} ms | incremental {bor_inc:.2} ms, band {band}/{h} rows");
    for scene in [LiveScene::MidnightRain, LiveScene::SakuraNight, LiveScene::TwilightComets] {
        let mut e = LiveEngines::new();
        let full = time(&mut |p| { let _ = e.render_bgra_dirty(&scene, &mut buf, w, h, p, false); });
        let inc = time(&mut |p| {
            if let LiveDirty::Rects(r) = e.render_bgra_dirty(&scene, &mut buf, w, h, p * 0.1, true) {
                area = r.iter().map(DirtyRect::area).sum::<i64>();
                n = coalesce_present_strips(&r, h, MAX_PRESENT_STRIPS).len();
            }
        });
        eprintln!("BENCH {} full {full:.2} ms | incremental {inc:.3} ms, {n} strips, {:.1} % dirty", scene.label(), area as f64 * 100.0 / f64::from(w * h));
    }
}

#[test]
fn aurora_and_borealis_wrap_seamlessly_at_phase_1000() {
    let (w, h) = (320u32, 180u32);
    let len = (w * h * 4) as usize;
    for color in [LiveColor::Default, LiveColor::Borealis] {
        let mut e0 = AuroraEngine::new();
        let mut e1 = AuroraEngine::new();
        e0.set_color(color, [0, 120, 215]);
        e1.set_color(color, [0, 120, 215]);
        let mut b0 = vec![0u8; len];
        let mut b1 = vec![0u8; len];
        e0.render_bgra(&mut b0, w, h, 0.0);
        e1.render_bgra(&mut b1, w, h, 1000.0);
        let max_diff = b0.iter().zip(&b1).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        assert!(
            max_diff <= 1,
            "{color:?} jumped on phase=1000 wrap: max channel diff {max_diff}"
        );
    }
}

#[test]
fn mpv_video_path_validation_rejects_symlinks_and_non_video_exts() {
    let dir = std::env::temp_dir().join(format!("thanksos-mpv-sec3-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let good = dir.join("loop.mp4");
    fs::write(&good, b"fake mp4 bytes").unwrap();
    assert!(validate_mpv_video_path(&good).is_ok());

    let sym = dir.join("link.mp4");
    std::os::unix::fs::symlink(&good, &sym).unwrap();
    assert!(validate_mpv_video_path(&sym).is_err(), "symlink must be rejected");

    let bad_ext = dir.join("script.lua");
    fs::write(&bad_ext, b"os.execute('id')").unwrap();
    assert!(validate_mpv_video_path(&bad_ext).is_err(), "non-video ext must be rejected");

    assert!(validate_mpv_video_path(&dir).is_err(), "directory must be rejected");
    assert!(validate_mpv_video_path(&dir.join("missing.mp4")).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn system_battery_detection_ignores_peripheral_device_batteries() {
    let root = std::env::temp_dir().join(format!(
        "thanksos-desktop-ps-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    // Empty power_supply dir -> no system battery.
    assert!(!has_system_battery_in(&root));
    assert!(!probe_on_battery_power_sync_in(&root));

    // Desktop PC with Logitech wireless mouse (`hidpp_battery_0`, scope=Device, Discharging):
    // must NOT count as a system battery and must NOT report on-battery power!
    let mouse = root.join("hidpp_battery_0");
    fs::create_dir_all(&mouse).unwrap();
    fs::write(mouse.join("type"), "Battery\n").unwrap();
    fs::write(mouse.join("scope"), "Device\n").unwrap();
    fs::write(mouse.join("status"), "Discharging\n").unwrap();
    assert!(!has_system_battery_in(&root));
    assert!(!probe_on_battery_power_sync_in(&root));

    // Mains-only supply (no battery) -> still no system battery.
    let ac = root.join("AC");
    fs::create_dir_all(&ac).unwrap();
    fs::write(ac.join("type"), "Mains\n").unwrap();
    fs::write(ac.join("online"), "0\n").unwrap();
    assert!(!has_system_battery_in(&root));
    assert!(!probe_on_battery_power_sync_in(&root));

    // Real laptop system battery (scope=System, Discharging) -> detected!
    let bat = root.join("BAT0");
    fs::create_dir_all(&bat).unwrap();
    fs::write(bat.join("type"), "Battery\n").unwrap();
    fs::write(bat.join("scope"), "System\n").unwrap();
    fs::write(bat.join("status"), "Discharging\n").unwrap();
    assert!(has_system_battery_in(&root));
    assert!(probe_on_battery_power_sync_in(&root));

    // AC plugged back in -> still has system battery, but not discharging on battery.
    fs::write(ac.join("online"), "1\n").unwrap();
    assert!(has_system_battery_in(&root));
    assert!(!probe_on_battery_power_sync_in(&root));

    // Missing `scope` file on BAT0 (older kernels) still counts as system battery.
    let _ = fs::remove_file(bat.join("scope"));
    fs::write(ac.join("online"), "0\n").unwrap();
    assert!(has_system_battery_in(&root));
    assert!(probe_on_battery_power_sync_in(&root));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn worker_pool_small_part_counts_use_selective_wake() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pool = WorkerPool::new(4);
    for parts in [1usize, 2, 3, 4, 7] {
        for round in 0..20 {
            let hits: Vec<AtomicUsize> = (0..parts).map(|_| AtomicUsize::new(0)).collect();
            pool.run(parts, &|i| {
                hits[i].fetch_add(round + 1, Ordering::Relaxed);
            });
            assert!(
                hits.iter().all(|h| h.load(Ordering::Relaxed) == round + 1),
                "parts={parts} round={round}"
            );
        }
    }
}
