// Tests moved from src/live_engine/polyhedra.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Non-degenerate triangles of a keyframe (positions normalised for display).
fn keyframe_tris(solid: Solid, ico: bool) -> Vec<[V3; 3]> {
    let k = key(solid, ico);
    let mut v = Vec::new();
    let mesh = build_shape(k.shape, k.radius, &mut v);
    assert_eq!(v.len(), mesh.nverts);
    assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())), "{solid:?}: finite vertices");
    mesh.tris
        .iter()
        .map(|t| t.map(|i| v[i as usize]))
        .filter(|[a, b, c]| len(cross(sub(*b, *a), sub(*c, *a))) > 1e-9)
        .collect()
}

/// Distinct face planes `(unit normal, distance)` of the visible surface; every non-degenerate
/// triangle must lie exactly (1e-9) on one of them.
fn planes(tris: &[[V3; 3]]) -> Vec<(V3, f64)> {
    let mut out: Vec<(V3, f64)> = Vec::new();
    for [a, b, c] in tris {
        let mut n = normalize(cross(sub(*b, *a), sub(*c, *a)));
        let mut d = dot(n, *a);
        if d < 0.0 {
            n = mul(n, -1.0);
            d = -d;
        }
        assert!((dot(n, *b) - d).abs() < 1e-9 && (dot(n, *c) - d).abs() < 1e-9);
        if !out.iter().any(|(m, e)| dot(*m, n) > 1.0 - 1e-9 && (e - d).abs() < 1e-9) {
            out.push((n, d));
        }
    }
    out
}

fn verts_of(tris: &[[V3; 3]]) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    for t in tris {
        for p in t {
            if !out.iter().any(|q| len(sub(*p, *q)) < 1e-9) {
                out.push(*p);
            }
        }
    }
    out
}

#[test]
fn meshes_are_closed_two_manifolds() {
    for (name, mesh) in [("octahedral", jit_mesh()), ("icosahedral", ico_mesh())] {
        assert!(mesh.edges.iter().all(|e| e.f1 != u16::MAX), "{name}: every edge has two faces");
        // Euler characteristic of a sphere.
        let chi = mesh.nverts as i64 - mesh.edges.len() as i64 + mesh.tris.len() as i64;
        assert_eq!(chi, 2, "{name}: V - E + F = 2");
    }
    let g = ico_geom();
    assert_eq!((g.w.len(), g.d.len(), g.rhombi.len()), (12, 20, 30));
}

#[test]
fn keyframes_are_the_exact_solids() {
    let g = ico_geom();
    let (diag, axes): (Vec<V3>, Vec<V3>) = (
        OCTANTS.iter().map(|s| normalize(*s)).collect(),
        vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    );
    let on = |n: V3, dirs: &[V3]| dirs.iter().any(|d| dot(n, *d).abs() > 1.0 - 1e-9);
    // (solid, mesh, face planes, visible vertices, plane normals drawn from)
    let cases: [(Solid, bool, usize, usize, &[V3]); 9] = [
        // Flat octant faces keep their (centred) apex vertex: 6 + 8, 12 + 8.
        (Solid::Octahedron, false, 8, 6 + 8, &diag),
        (Solid::StellaOctangula, false, 8, 6 + 8, &diag),
        (Solid::Cuboctahedron, false, 14, 12 + 8, &[]),
        (Solid::Icosahedron, false, 20, 12 + 8, &g.d),
        (Solid::Icosahedron, true, 20, 12 + 20 + 30, &g.d),
        (Solid::SmallStellatedDodecahedron, true, 12, 12 + 20 + 30, &g.w),
        (Solid::GreatDodecahedron, true, 12, 12 + 20 + 30, &g.w),
        (Solid::GreatStellatedDodecahedron, true, 12, 12 + 20 + 30, &g.w),
        (Solid::Dodecahedron, true, 12, 12 + 20 + 30, &g.w),
    ];
    for (solid, ico, nplanes, nverts, dirs) in cases {
        let tris = keyframe_tris(solid, ico);
        let pl = planes(&tris);
        assert_eq!(pl.len(), nplanes, "{solid:?} (ico mesh {ico}): face planes");
        if solid == Solid::Cuboctahedron {
            assert!(pl.iter().all(|(n, _)| on(*n, &diag) || on(*n, &axes)));
        } else {
            assert!(pl.iter().all(|(n, _)| on(*n, dirs)), "{solid:?}: plane normals");
            // Regular solids and Kepler–Poinsot stars: all faces at one distance.
            assert!(pl.iter().all(|(_, d)| (d - pl[0].1).abs() < 1e-9), "{solid:?}: equal plane distances");
        }
        let vs = verts_of(&tris);
        assert_eq!(vs.len(), nverts, "{solid:?} (ico mesh {ico}): mesh vertices in use");
        let k = key(solid, ico);
        let maxr = vs.iter().map(|p| len(*p)).fold(0.0, f64::max);
        assert!((maxr - k.radius).abs() < 1e-9, "{solid:?}: normalised circumradius");
    }

    // Equilateral icosahedron at r = 1/φ; regular octahedron / stella tips.
    let ico: Vec<V3> = verts_of(&keyframe_tris(Solid::Icosahedron, false))
        .into_iter()
        .filter(|p| (len(*p) - 1.0).abs() < 1e-9)
        .collect();
    let dists: Vec<f64> =
        (0..12).flat_map(|i| (i + 1..12).map(move |j| (i, j))).map(|(i, j)| len(sub(ico[i], ico[j]))).collect();
    let e0 = dists.iter().copied().fold(f64::MAX, f64::min);
    assert_eq!(dists.iter().filter(|d| (*d - e0).abs() < 1e-9).count(), 30, "icosahedron: 30 equal edges");
    // Edge / circumradius of the regular icosahedron = 4 / √(10 + 2√5).
    assert!((e0 - 4.0 / (10.0 + 2.0 * 5f64.sqrt()).sqrt()).abs() < 1e-9);
    let stella = verts_of(&keyframe_tris(Solid::StellaOctangula, false));
    let tips = stella.iter().filter(|p| (len(**p) - 1.3).abs() < 1e-9).count();
    assert_eq!(tips, 8, "stella octangula: 8 tetrahedral tips");
    // Great stellated dodecahedron: 20 tips on the dodecahedron directions.
    let gsd = verts_of(&keyframe_tris(Solid::GreatStellatedDodecahedron, true));
    let tips = gsd.iter().filter(|p| (len(**p) - 1.4).abs() < 1e-9).count();
    assert_eq!(tips, 20, "great stellated dodecahedron: 20 tips");
    let ssd = verts_of(&keyframe_tris(Solid::SmallStellatedDodecahedron, true));
    let tips = ssd.iter().filter(|p| (len(**p) - 1.3).abs() < 1e-9).count();
    assert_eq!(tips, 12, "small stellated dodecahedron: 12 tips");
}

#[test]
fn mesh_swap_happens_between_identical_icosahedra() {
    let a: Vec<V3> = verts_of(&keyframe_tris(Solid::Icosahedron, false))
        .into_iter()
        .filter(|p| (len(*p) - 1.0).abs() < 1e-9)
        .collect();
    let b: Vec<V3> = verts_of(&keyframe_tris(Solid::Icosahedron, true))
        .into_iter()
        .filter(|p| (len(*p) - 1.0).abs() < 1e-9)
        .collect();
    assert_eq!(a.len(), 12);
    assert_eq!(b.len(), 12);
    assert!(a.iter().all(|p| b.iter().any(|q| len(sub(*p, *q)) < 1e-9)));
    let pa = planes(&keyframe_tris(Solid::Icosahedron, false));
    let pb = planes(&keyframe_tris(Solid::Icosahedron, true));
    assert!(pa.iter().all(|(n, d)| pb.iter().any(|(m, e)| dot(*n, *m) > 1.0 - 1e-9 && (d - e).abs() < 1e-9)));
}

#[test]
fn timeline_dwells_on_every_solid_and_moves_continuously() {
    for s in Solid::ALL {
        assert_eq!(PolyhedraEngine::solid_at(PolyhedraEngine::phase_of(s)), Some(s), "{}", s.name());
    }
    // Continuity: normalised vertex positions move little between close samples (the mesh
    // swap is compared by surface: both sides are the same icosahedron).
    let mut prev: Option<(usize, Vec<V3>)> = None;
    let n = 4000;
    for i in 0..=n {
        let (shape, r, _) = shape_at(i as f64 / n as f64);
        let mut v = Vec::new();
        let mesh = build_shape(shape, r, &mut v);
        assert!(v.iter().all(|p| p.iter().all(|c| c.is_finite())));
        if let Some((pn, pv)) = &prev {
            if *pn == mesh.nverts {
                let step = pv.iter().zip(&v).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
                assert!(step < 0.02, "sample {i}: jump {step}");
            }
        }
        prev = Some((mesh.nverts, v));
    }
    // Seamless wrap of live_phase at 1000.
    assert_eq!(shape_at(cycle_pos(0.0)), shape_at(cycle_pos(1000.0)));
}

fn bg_at(w: u32, h: u32, x: usize, y: usize) -> u32 {
    let v = View::new(w, h);
    Backdrop::new(w, h, &v, &CYAN_ICE_BACKDROP).px(x, y)
}

#[test]
fn every_solid_renders_shaded_facets_and_glowing_edges() {
    let (w, h) = (640u32, 360u32);
    let mut eng = PolyhedraEngine::new();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let reg = PolyhedraEngine::region_for(w, h);
    for s in Solid::ALL {
        eng.render_bgra(&mut buf, w, h, PolyhedraEngine::phase_of(s));
        assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let mut facet = 0;
        let mut edge = 0;
        for y in reg.y0 as usize..reg.y1 as usize {
            for x in reg.x0 as usize..reg.x1 as usize {
                let o = (y * w as usize + x) * 4;
                let px = u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
                if px != bg_at(w, h, x, y) {
                    facet += 1;
                }
                if buf[o] > 200 && buf[o + 1] > 170 {
                    edge += 1;
                }
            }
        }
        assert!(facet > 4000, "{}: {facet} drawn pixels", s.name());
        assert!(edge > 60, "{}: {edge} bright edge pixels", s.name());
        // Outside the region: untouched backdrop.
        assert_eq!(&buf[0..4], &bg_at(w, h, 0, 0).to_le_bytes());
    }
}

#[test]
fn dirty_frames_match_full_frames_pixel_for_pixel() {
    for (w, h) in [(640u32, 360u32), (1280, 720), (333, 517)] {
        let mut inc = PolyhedraEngine::new();
        let mut full = PolyhedraEngine::new();
        // `poisoned` gets every region pixel scrambled before each frame: whatever lies inside
        // the returned rectangles must still come out exact (the desktop composites its icon
        // overlay onto those pixels once, so each must be redrawn from scratch).
        let mut poisoned_eng = PolyhedraEngine::new();
        let mut a = vec![0u8; (w * h * 4) as usize];
        let mut b = a.clone();
        let mut p = a.clone();
        let reg = PolyhedraEngine::region_for(w, h);
        assert_eq!(inc.render_bgra_dirty(&mut a, w, h, 0.0, true), LiveDirty::Full);
        assert_eq!(poisoned_eng.render_bgra_dirty(&mut p, w, h, 0.0, true), LiveDirty::Full);
        // Steps across stella, the mesh swap, the stars and the wrap, then small 144 FPS
        // steps (most tiles stay untouched).
        let mut phase = 0.0f32;
        for step in 0..60 {
            phase = if step < 40 { (phase + 1.0 + step as f32 * 0.37) % 1000.0 } else { phase + 0.45 / 144.0 };
            let d = inc.render_bgra_dirty(&mut a, w, h, phase, true);
            let LiveDirty::Rects(rects) = d else { panic!("incremental frame must be Rects") };
            assert!(rects.len() <= MAX_RECTS, "{} rects", rects.len());
            for (i, r) in rects.iter().enumerate() {
                assert!(!r.is_empty() && r.x0 >= reg.x0 && r.y0 >= reg.y0 && r.x1 <= reg.x1 && r.y1 <= reg.y1);
                for o in &rects[i + 1..] {
                    let overlap = r.x0 < o.x1 && o.x0 < r.x1 && r.y0 < o.y1 && o.y0 < r.y1;
                    assert!(!overlap, "{r:?} overlaps {o:?}");
                }
            }
            full.render_bgra(&mut b, w, h, phase);
            assert!(a == b, "{w}x{h} phase {phase}: incremental frame differs from full");

            for y in reg.y0..reg.y1 {
                for x in reg.x0..reg.x1 {
                    let o = (y as usize * w as usize + x as usize) * 4;
                    p[o] ^= 0x5A;
                    p[o + 1] = p[o + 1].wrapping_add(77);
                }
            }
            let d = poisoned_eng.render_bgra_dirty(&mut p, w, h, phase, true);
            assert_eq!(d, LiveDirty::Rects(rects.clone()));
            for r in &rects {
                for y in r.y0..r.y1 {
                    let o = (y as usize * w as usize + r.x0 as usize) * 4;
                    let e = o + (r.x1 - r.x0) as usize * 4;
                    assert!(p[o..e] == b[o..e], "{w}x{h} phase {phase}: stale pixel inside {r:?}");
                }
            }
        }
    }
}

/// Summed RGB the crystal adds over the backdrop inside the region (its overall tint).
fn crystal_tint(eng: &mut PolyhedraEngine, w: u32, h: u32, phase: f32) -> [u64; 3] {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf, w, h, phase);
    let reg = PolyhedraEngine::region_for(w, h);
    let mut sum = [0u64; 3];
    for y in reg.y0 as usize..reg.y1 as usize {
        for x in reg.x0 as usize..reg.x1 as usize {
            let o = (y * w as usize + x) * 4;
            // Bright pixels only (edges, glints, rims): the shared titanium base cancels out.
            if u32::from(buf[o]) + u32::from(buf[o + 1]) + u32::from(buf[o + 2]) > 220 {
                for (k, s) in sum.iter_mut().enumerate() {
                    *s += u64::from(buf[o + 2 - k]);
                }
            }
        }
    }
    sum
}

#[test]
fn default_theme_is_the_original_cyan_ice() {
    assert_eq!(PolyPalette::new(LiveColor::Default, [255, 0, 0], 123.0), CYAN_ICE);
    assert_eq!(PolyBackdrop::new(LiveColor::Default, [255, 0, 0]), CYAN_ICE_BACKDROP);
    assert_eq!(CYAN_ICE.accent, [0.0, 200.0, 255.0]);
    assert_eq!(CYAN_ICE.core_col, [150.0, 232.0, 255.0]);
    // An explicit `Default` renders exactly like a fresh engine.
    let (w, h) = (320u32, 180u32);
    let (mut a, mut b) = (vec![0u8; (w * h * 4) as usize], vec![0u8; (w * h * 4) as usize]);
    PolyhedraEngine::new().render_bgra(&mut a, w, h, 7.0);
    let mut e = PolyhedraEngine::new();
    e.set_color(LiveColor::Crimson, [0; 3]);
    e.render_bgra(&mut b, w, h, 7.0);
    assert!(a != b);
    e.set_color(LiveColor::Default, [0; 3]);
    e.render_bgra(&mut b, w, h, 7.0);
    assert!(a == b, "back to Default restores the signature frame");
}

#[test]
fn themes_tint_the_crystal_distinctly() {
    let (w, h) = (640u32, 360u32);
    let ph = PolyhedraEngine::phase_of(Solid::SmallStellatedDodecahedron);
    let tint = |c: LiveColor, accent: [u8; 3]| {
        let mut e = PolyhedraEngine::new();
        e.set_color(c, accent);
        crystal_tint(&mut e, w, h, ph)
    };
    let [r, g, b] = tint(LiveColor::Default, [0; 3]);
    assert!(b > g && g > r * 2, "default: cyan {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Crimson, [0; 3]);
    assert!(r > g * 3 / 2 && r > b, "crimson: red-dominant {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Emerald, [0; 3]);
    assert!(g > r * 2 && g > b, "emerald: green-dominant {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Borealis, [0; 3]);
    assert!(g > r * 2 && g > b / 2, "borealis: emerald / cyan {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Violet, [0; 3]);
    assert!(b > g && r > g, "violet {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Gold, [0; 3]);
    assert!(r > b * 2 && g > b * 3 / 2, "gold {r} {g} {b}");
    // Follow Accent tracks the shell accent: a red accent gives a red crystal.
    let [r, g, b] = tint(LiveColor::Accent, [232, 17, 35]);
    assert!(r > g * 3 / 2 && r > b * 3 / 2, "accent red {r} {g} {b}");
    let [r, g, b] = tint(LiveColor::Accent, [16, 124, 16]);
    assert!(g > r * 3 / 2 && g > b * 3 / 2, "accent green {r} {g} {b}");
}

#[test]
fn hue_shift_turns_over_time_inside_the_dirty_tiles() {
    let (w, h) = (640u32, 360u32);
    let ph = PolyhedraEngine::phase_of(Solid::StellaOctangula);
    let mut e = PolyhedraEngine::new();
    e.set_color(LiveColor::HueShift, [0; 3]);
    // A third of a turn apart (same geometry: the dwell is long), the tint has moved on.
    let step = 120.0 / (360.0 * 12.0 / 1000.0);
    let a = crystal_tint(&mut e, w, h, ph);
    let b = crystal_tint(&mut e, w, h, ph + step * 0.02);
    let c = crystal_tint(&mut e, w, h, ph + step);
    let dom = |s: [u64; 3]| (0..3).max_by_key(|&k| s[k]).unwrap();
    assert_eq!(dom(a), dom(b), "small step: same hue family");
    assert_ne!(dom(a), dom(c), "{a:?} vs {c:?}");
    // The backdrop stays the neutral midnight cache: incremental frames stay exact and every
    // changed pixel lies in the returned rectangles (all inside the fixed region).
    let reg = PolyhedraEngine::region_for(w, h);
    let mut inc = PolyhedraEngine::new();
    let mut full = PolyhedraEngine::new();
    inc.set_color(LiveColor::HueShift, [0; 3]);
    full.set_color(LiveColor::HueShift, [0; 3]);
    let mut cur = vec![0u8; (w * h * 4) as usize];
    let mut want = cur.clone();
    assert_eq!(inc.render_bgra_dirty(&mut cur, w, h, ph, true), LiveDirty::Full);
    for k in 1..12 {
        let phase = ph + k as f32 * 0.4;
        let before = cur.clone();
        let LiveDirty::Rects(rects) = inc.render_bgra_dirty(&mut cur, w, h, phase, true) else {
            panic!("hue_shift frames stay incremental");
        };
        full.render_bgra(&mut want, w, h, phase);
        assert!(cur == want, "phase {phase}: incremental differs from full");
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let o = (y * w as i32 + x) as usize * 4;
                if cur[o..o + 4] != before[o..o + 4] {
                    assert!(rects.iter().any(|r| x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1), "({x},{y}) changed outside");
                    assert!(x >= reg.x0 && x < reg.x1 && y >= reg.y0 && y < reg.y1);
                }
            }
        }
    }
}

#[test]
fn switching_theme_rebuilds_the_backdrop_with_a_full_frame() {
    let (w, h) = (320u32, 180u32);
    let mut e = PolyhedraEngine::new();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert_eq!(e.render_bgra_dirty(&mut buf, w, h, 1.0, true), LiveDirty::Full);
    assert!(matches!(e.render_bgra_dirty(&mut buf, w, h, 1.1, true), LiveDirty::Rects(_)));
    e.set_color(LiveColor::Crimson, [0; 3]);
    assert_eq!(e.render_bgra_dirty(&mut buf, w, h, 1.2, true), LiveDirty::Full);
    let corner = PolyBackdrop::new(LiveColor::Crimson, [0; 3]);
    assert!(corner.center[0] > corner.center[2], "warm obsidian");
    // Hue shift over a neutral midnight: switching the hue never touches the cache.
    e.set_color(LiveColor::HueShift, [0; 3]);
    assert_eq!(e.render_bgra_dirty(&mut buf, w, h, 1.3, true), LiveDirty::Full);
    assert!(matches!(e.render_bgra_dirty(&mut buf, w, h, 30.0, true), LiveDirty::Rects(_)));
    assert_eq!(PolyBackdrop::new(LiveColor::HueShift, [0; 3]).center, [10.0, 15.0, 26.0], "#0a0f1a");
}

#[test]
fn small_steps_upload_far_less_than_the_region() {
    let (w, h) = (1920u32, 1080u32);
    let reg = PolyhedraEngine::region_for(w, h);
    let reg_area = i64::from(reg.x1 - reg.x0) * i64::from(reg.y1 - reg.y0);
    let mut eng = PolyhedraEngine::new();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let mut total = 0i64;
    let n = 40;
    for i in 0..n {
        let ph = i as f32 * (CYCLE as f32 / n as f32);
        eng.render_bgra_dirty(&mut buf, w, h, ph - 0.003, true);
        let LiveDirty::Rects(r) = eng.render_bgra_dirty(&mut buf, w, h, ph, true) else { panic!() };
        total += r.iter().map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0)).sum::<i64>();
    }
    assert!(total < reg_area * i64::from(n), "average upload {} of region {reg_area}", total / i64::from(n));
}

#[test]
fn region_is_a_quarter_of_4k_or_less_and_right_of_centre() {
    let r = PolyhedraEngine::region_for(3840, 2160);
    let area = i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0);
    assert!(area * 4 <= 3840 * 2160, "region {r:?}");
    assert!((r.x0 + r.x1) / 2 > 1920);
    let r = PolyhedraEngine::region_for(10, 6);
    assert!(r.x1 <= 10 && r.y1 <= 6);
    let mut tiny = vec![0u8; 10 * 6 * 4];
    PolyhedraEngine::new().render_bgra(&mut tiny, 10, 6, 3.0);
    assert!(tiny.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

fn process_cpu_ms() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: plain syscall writing into a local timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    ts.tv_sec as f64 * 1000.0 + ts.tv_nsec as f64 / 1e6
}

/// `cargo test --release -p thanksos-desktop-rs polyhedra_bench_4k -- --ignored --nocapture`
/// 4K incremental frames at 144 FPS steps across the whole morph cycle: wall time, process CPU
/// time (all threads) and the pixels the desktop would upload to the X server.
/// `POLYHEDRA_DUMP_DIR=dir` also writes the raw frames (for before / after comparisons).
#[test]
#[ignore]
fn polyhedra_bench_4k() {
    let (w, h) = (3840u32, 2160u32);
    let mut eng = PolyhedraEngine::new();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf, w, h, 0.0);
    let dump = std::env::var("POLYHEDRA_DUMP_DIR").ok();
    let step = 0.45f32 / 144.0;
    let n = 400;
    let (mut wall, mut cpu, mut px) = (0.0f64, 0.0f64, 0i64);
    for i in 0..n {
        let ph = i as f32 * (CYCLE as f32 / n as f32);
        eng.render_bgra_dirty(&mut buf, w, h, ph - step, true);
        let (t0, c0) = (std::time::Instant::now(), process_cpu_ms());
        let d = eng.render_bgra_dirty(&mut buf, w, h, ph, true);
        cpu += process_cpu_ms() - c0;
        wall += t0.elapsed().as_secs_f64() * 1000.0;
        px += match d {
            LiveDirty::Rects(r) => super::super::coalesce_present_strips(&r, h, super::super::MAX_PRESENT_STRIPS)
                .iter()
                .map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0))
                .sum::<i64>(),
            _ => i64::from(w) * i64::from(h),
        };
        if let (Some(dir), true) = (&dump, i % 20 == 0) {
            std::fs::write(format!("{dir}/frame-{i:03}.raw"), &buf).unwrap();
        }
    }
    let nf = f64::from(n);
    eprintln!(
        "polyhedra 4K: wall {:.3} ms/frame, process CPU {:.3} ms/frame, uploaded {:.2} % of the screen",
        wall / nf,
        cpu / nf,
        px as f64 / nf / f64::from(w * h) * 100.0
    );
}

/// `POLYHEDRA_PREVIEW_DIR=/tmp cargo test -p thanksos-desktop-rs polyhedra_preview -- --ignored`
/// writes 4K previews of three stars + a timing line.
#[test]
#[ignore]
fn polyhedra_preview() {
    let dir = std::env::var("POLYHEDRA_PREVIEW_DIR").unwrap_or_else(|_| "/tmp".into());
    let (w, h) = (3840u32, 2160u32);
    let mut eng = PolyhedraEngine::new();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf, w, h, 0.0);
    let solids =
        [Solid::StellaOctangula, Solid::SmallStellatedDodecahedron, Solid::GreatStellatedDodecahedron];
    for (i, s) in solids.into_iter().enumerate() {
        let ph = PolyhedraEngine::phase_of(s);
        let t0 = std::time::Instant::now();
        let n = 30;
        for k in 0..n {
            eng.render_bgra_dirty(&mut buf, w, h, ph + k as f32 * 0.01, true);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
        eprintln!("{}: {ms:.2} ms / incremental 4K frame", s.name());
        let mut rgba = buf.clone();
        for p in rgba.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        let path = format!("{dir}/polyhedra-preview-{}.png", i + 1);
        let f = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    }
    // Every keyframe + a few mid-morph frames at 720p.
    let (w, h) = (1280u32, 720u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let mut phases: Vec<f32> = Solid::ALL.iter().map(|s| PolyhedraEngine::phase_of(*s)).collect();
    phases.extend([3.0, 9.5, 20.0, 27.0, 37.5]);
    for (i, ph) in phases.into_iter().enumerate() {
        eng.render_bgra(&mut buf, w, h, ph);
        for p in buf.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        let f = std::fs::File::create(format!("{dir}/polyhedra-frame-{i:02}.png")).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&buf).unwrap();
    }
}
