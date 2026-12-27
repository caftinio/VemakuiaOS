// Tests moved from src/live_engine/solar_system.rs (module `tests`). Compiled only in test builds.
use super::super::{coalesce_present_strips, MAX_PRESENT_STRIPS};
use super::*;

#[test]
fn bayer4_zero_dc_bias_holds() {
    assert_eq!(BAYER4_32.iter().flatten().sum::<i32>(), 0);
    for y in 0..4 {
        for x in 0..4 {
            let bg = quantize_dither(18.5, bayer_f32(x, y));
            let mut px = [bg, bg, bg, 255];
            store_px(&mut px, [f32::from(bg); 3], x as i32, y as i32);
            assert_eq!(px[0], bg);
        }
    }
}

#[test]
fn all_nine_planets_including_pluto_and_earth_moon_stay_in_frame_and_separate() {
    assert_eq!(PLANETS.len(), 9, "Mercury through Pluto = 9 worlds");
    assert_eq!(PLANETS[0].kind, PlanetKind::Mercury);
    assert_eq!(PLANETS[2].kind, PlanetKind::Earth);
    assert_eq!(PLANETS[6].kind, PlanetKind::Uranus);
    assert_eq!(PLANETS[7].kind, PlanetKind::Neptune);
    assert_eq!(PLANETS[8].kind, PlanetKind::Pluto);
    assert!(PLANETS[8].inc_deg > PLANETS[7].inc_deg && PLANETS[8].inc_deg <= 4.0, "Pluto keeps a clean outer orbit outside Neptune without slashing across inner rings");

    // Verify Pluto's 2D projected ellipse stays strictly outside Neptune's ring at every angle.
    let cam0 = Camera::from_pointer(1920, 1080, PointerState::default(), 0.0, 0.0);
    let (sun0_x, sun0_y, _, _) = cam0.project([0.0, 0.0, 0.0]);
    let neptune_pts: Vec<(f32, f32)> = (0..180)
        .map(|i| {
            let (x, y, _, _) = cam0.project(kepler_point(&PLANETS[7], i as f32 * TAU / 180.0));
            (x - sun0_x, y - sun0_y)
        })
        .collect();
    for i in 0..180 {
        let (px, py, _, _) = cam0.project(kepler_point(&PLANETS[8], i as f32 * TAU / 180.0));
        let (dx, dy) = (px - sun0_x, py - sun0_y);
        let p_ang = dy.atan2(dx);
        let p_r = (dx * dx + dy * dy).sqrt();
        let nearest_n = neptune_pts
            .iter()
            .min_by(|a, b| {
                let da = (a.1.atan2(a.0) - p_ang + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
                let db = (b.1.atan2(b.0) - p_ang + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
                da.abs().total_cmp(&db.abs())
            })
            .unwrap();
        let n_r = (nearest_n.0 * nearest_n.0 + nearest_n.1 * nearest_n.1).sqrt();
        assert!(p_r > n_r + 6.0, "Pluto ring ({p_r:.1}) must stay outside Neptune ring ({n_r:.1}) at angle {p_ang:.2}");
    }

    let (w, h) = (1920u32, 1080u32);
    for ptr in [
        PointerState { x: 0.5, y: 0.5, active: false },
        PointerState { x: 0.0, y: 0.0, active: true },
        PointerState { x: 1.0, y: 1.0, active: true },
    ] {
        let cam = Camera::from_pointer(w, h, ptr, 0.0, 0.0);
        for spec in &PLANETS {
            for step in 0..64 {
                let ea = step as f32 * TAU / 64.0;
                let (sx, sy, _, persp) = cam.project(kepler_point(spec, ea));
                let r = spec.radius * persp * cam.scale * 2.3;
                assert!(
                    sx - r > 0.0 && sx + r < w as f32 && sy - r > 0.0 && sy + r < h as f32,
                    "{:?} clipped at ({sx:.1}, {sy:.1}) r={r:.1} for ptr={ptr:?}",
                    spec.kind
                );
            }
        }
    }

    // At showcase phase, check every planet center clears the Sun and every other planet cleanly.
    let cam = Camera::from_pointer(w, h, PointerState::default(), 0.0, 0.0);
    let (sun_x, sun_y, _, sun_p) = cam.project([0.0, 0.0, 0.0]);
    let sun_r = SUN_WORLD_RADIUS * sun_p * cam.scale;
    let mut centers = Vec::new();
    for spec in &PLANETS {
        let wp = planet_world_pos(spec, 7.4);
        let (cx, cy, _, persp) = cam.project(wp);
        let r = spec.radius * persp * cam.scale;
        let ds = ((cx - sun_x).powi(2) + (cy - sun_y).powi(2)).sqrt();
        assert!(ds > sun_r + r + 8.0, "{:?} too close to Sun at phase 7.4", spec.kind);
        centers.push((spec.kind, cx, cy, r));
    }
    for i in 0..centers.len() {
        for j in i + 1..centers.len() {
            let d = ((centers[i].1 - centers[j].1).powi(2) + (centers[i].2 - centers[j].2).powi(2)).sqrt();
            assert!(
                d > centers[i].3 + centers[j].3 + 12.0,
                "{:?} and {:?} overlap at phase 7.4 (d={d:.1})",
                centers[i].0,
                centers[j].0
            );
        }
    }
}

#[test]
fn planets_spin_shade_in_3d_and_saturn_rings_occlude_cleanly() {
    let (w, h) = (1280u32, 720u32);
    let mut eng = SolarSystemEngine::new();
    let mut b0 = vec![0u8; (w * h * 4) as usize];
    let mut b1 = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut b0, w, h, 4.0);
    eng.render_bgra(&mut b1, w, h, 4.35);
    assert!(b0 != b1, "solar system must animate visibly");
    assert!(b0.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    assert!(solar_textures().is_some(), "all 13 NASA solar system textures must decode cleanly");

    // Verify NASA Earth geography texture has both continents and oceans, and NASA Jupiter LUT has a bright Equatorial Zone between darker NEB/SEB belts.
    let etex = earth_texture();
    let has_land = etex.iter().any(|p| p[3] > 0.8 && p[1] > p[2]);
    let has_sea = etex.iter().any(|p| p[3] < 0.2 && p[2] > p[0] + 40.0);
    assert!(has_land && has_sea, "Earth texture must contain real continents and blue oceans");
    let jlut = jupiter_lat_lut();
    let ez_luma = luma(jlut[JUPITER_LUT_N / 2]);
    let neb_luma = luma(jlut[(JUPITER_LUT_N as f32 * 0.60) as usize]);
    assert!(ez_luma > neb_luma + 20.0, "Jupiter butter-gold EZ ({ez_luma:.1}) must be brighter than salmon-sienna NEB ({neb_luma:.1})");

    // Check crisp non-black Sun & planet rendering and icon-safe average luma.
    let bright = b0
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] > 200 && p[1] > 140)
        .count();
    assert!(bright > 400, "blazing Sun & highlights must shine brightly, got {bright}");
    let mean_luma: f64 = b0
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.2126 * f64::from(p[2]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[0]))
        .sum::<f64>()
        / f64::from(w * h);
    assert!(mean_luma < 45.0, "space wallpaper must keep mean luma dark for white desktop icons ({mean_luma:.1})");

    // Verify 3D Sun-facing day/night contrast directly across Earth's disc.
    let cam = Camera::from_pointer(w, h, PointerState::default(), 0.0, 0.0);
    let earth = &PLANETS[2];
    let wp = planet_world_pos(earth, 7.4);
    let (ecx, ecy, _, ep) = cam.project(wp);
    let er = earth.radius * ep * cam.scale;
    let l_cam = cam.world_to_cam(norm3([-wp[0], -wp[1], -wp[2]]));
    let mut buf = vec![0u8; (w * h * 4) as usize];
    eng.render_bgra(&mut buf, w, h, 7.4);
    let sample = |ux: f32, uy: f32| -> u32 {
        let x = (ecx + ux * er * 0.68).round().clamp(0.0, w as f32 - 1.0) as usize;
        let y = (ecy + uy * er * 0.68).round().clamp(0.0, h as f32 - 1.0) as usize;
        let o = (y * w as usize + x) * 4;
        u32::from(buf[o]) + u32::from(buf[o + 1]) + u32::from(buf[o + 2])
    };
    let l_len = (l_cam[0] * l_cam[0] + l_cam[1] * l_cam[1]).sqrt().max(1e-4);
    let (lx, ly) = (l_cam[0] / l_len, l_cam[1] / l_len);
    let day_sum = sample(lx, ly);
    let night_sum = sample(-lx, -ly);
    assert!(
        day_sum > night_sum * 2 + 40,
        "Earth sunlit hemisphere ({day_sum}) must be much brighter than night hemisphere ({night_sum})"
    );

    // Verify Saturn ring spans wider than Saturn's globe along its sunlit major ring ansa.
    let saturn = &PLANETS[5];
    let swp = planet_world_pos(saturn, 7.4);
    let (scx, scy, _, sp) = cam.project(swp);
    let sr = saturn.radius * sp * cam.scale;
    let sl_cam = cam.world_to_cam(norm3([-swp[0], -swp[1], -swp[2]]));
    let (_, _, swn) = planet_spin_frame(saturn.obliquity_deg, saturn.tilt_az_deg, 0.0);
    let sn_cam = cam.world_to_cam(swn);
    let major_len = (sn_cam[0] * sn_cam[0] + sn_cam[1] * sn_cam[1]).sqrt().max(1e-4);
    let (mut mx, mut my) = (sn_cam[1] / major_len, -sn_cam[0] / major_len);
    if mx * sl_cam[0] + my * sl_cam[1] < 0.0 {
        mx = -mx;
        my = -my;
    }
    let ring_x = (scx + mx * sr * 1.72).round() as usize;
    let ring_y = (scy + my * sr * 1.72).round() as usize;
    let o = (ring_y * w as usize + ring_x) * 4;
    assert!(
        u32::from(buf[o + 2]) > 75 && u32::from(buf[o + 1]) > 65,
        "Saturn's wide sunlit ring ansa must be clearly illuminated at ({ring_x}, {ring_y}) -> rgb={:?}",
        &buf[o..o + 3]
    );
}

#[test]
fn incremental_dirty_rects_match_full_render_and_react_to_pointer_and_themes() {
    let (w, h) = (640u32, 360u32);
    let len = (w * h * 4) as usize;
    for color in [LiveColor::Default, LiveColor::HueShift] {
        let mut inc = SolarSystemEngine::new();
        inc.set_color(color, [0, 140, 255]);
        let mut a = vec![0u8; len];
        assert_eq!(inc.render_bgra_dirty(&mut a, w, h, 3.0, true), LiveDirty::Full);
        let mut phase = 3.0f32;
        let mut partial = 0usize;
        for step in 0..16 {
            phase += if step % 5 == 4 { 4.2 } else { 0.012 };
            if step == 8 {
                inc.set_pointer(0.28, 0.72, true);
            }
            let dirty = inc.render_bgra_dirty(&mut a, w, h, phase, true);
            let mut full_eng = SolarSystemEngine::new();
            full_eng.set_color(color, [0, 140, 255]);
            if step >= 8 {
                full_eng.set_pointer(0.28, 0.72, true);
            }
            let mut want = vec![0u8; len];
            full_eng.render_bgra(&mut want, w, h, phase);
            assert!(a == want, "{color:?} step {step}: incremental != full at phase {phase}");
            if let LiveDirty::Rects(rects) = dirty {
                partial += 1;
                let strips = coalesce_present_strips(&rects, h, MAX_PRESENT_STRIPS);
                assert!(strips.len() <= MAX_PRESENT_STRIPS);
            }
        }
        let min_partial = if color == LiveColor::HueShift { 6 } else { 10 };
        assert!(partial >= min_partial, "{color:?}: expected mostly partial frames, got {partial}");
    }

    // Verify pointer hysteresis ignores 1px jitter and HueShift skips unchanged hue steps for orbit tiles.
    let mut hs = SolarSystemEngine::new();
    hs.set_color(LiveColor::HueShift, [0, 140, 255]);
    hs.set_pointer(0.5, 0.5, true);
    let mut hs_buf = vec![0u8; (w * h * 4) as usize];
    assert_eq!(hs.render_bgra_dirty(&mut hs_buf, w, h, 3.0, true), LiveDirty::Full);
    let s0 = hs.pointer.sig();
    // Tiny sub-threshold jitter (0.5px on 4K width) leaves camera signature untouched.
    hs.set_pointer(0.5 + 0.5 / 3840.0, 0.5 + 0.5 / 2160.0, true);
    assert_eq!(hs.pointer.sig(), s0);
    // Same discrete hue_step (small phase step) keeps pure-orbit tiles out of dirty rects.
    if let LiveDirty::Rects(r_hs) = hs.render_bgra_dirty(&mut hs_buf, w, h, 3.005, true) {
        let pure_orbit_tile_dirtied = (0..(hs.tiles_x * hs.tiles_y)).any(|tid| {
            if hs.cur_orbit_dirty[tid] != 0 && hs.cur_dyn_dirty[tid] == 0 && hs.prev_dyn_dirty[tid] == 0 {
                let tx = (tid % hs.tiles_x) as i32 * TILE as i32;
                let ty = (tid / hs.tiles_x) as i32 * TILE as i32;
                r_hs.iter().any(|rc| rc.x0 <= tx && rc.x1 > tx && rc.y0 <= ty && rc.y1 > ty)
            } else {
                false
            }
        });
        assert!(
            !pure_orbit_tile_dirtied,
            "HueShift must not dirty pure-orbit tiles when hue_step is unchanged"
        );
    }

    // Verify all LiveColor themes produce distinct renders and pointer tilts camera cleanly.
    let frames: Vec<Vec<u8>> = LiveColor::ALL
        .iter()
        .map(|&c| {
            let mut e = SolarSystemEngine::new();
            e.set_color(c, [240, 60, 120]);
            let mut b = vec![0u8; len];
            e.render_bgra(&mut b, w, h, 5.2);
            b
        })
        .collect();
    for i in 0..frames.len() {
        for j in i + 1..frames.len() {
            assert!(frames[i] != frames[j], "theme {i} == theme {j}");
        }
    }
}

#[test]
#[ignore]
fn render_solar_system_preview_and_4k_bench() {
    let out_path = std::env::var("THANKSOS_SOLAR_PREVIEW_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("thanksos-preview-solar_system_nasa_v5.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let (w1, h1, w4, h4) = (1920u32, 1080u32, 3840u32, 2160u32);
    let mut b1 = vec![0u8; (w1 * h1 * 4) as usize];
    let mut e1 = SolarSystemEngine::new();
    e1.render_bgra(&mut b1, w1, h1, 7.4);

    let f = std::fs::File::create(&out_path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w1, h1);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = b1.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();

    let mut b4 = vec![0u8; (w4 * h4 * 4) as usize];
    let mut e4 = SolarSystemEngine::new();
    let _ = e4.render_bgra_dirty(&mut b4, w4, h4, 7.0, false);
    let time = |f: &mut dyn FnMut(f32)| {
        let mut best = f64::MAX;
        for i in 0..24 {
            let t = std::time::Instant::now();
            f(7.0 + i as f32 * 0.04);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };
    let full_ms = time(&mut |p| {
        let _ = e4.render_bgra_dirty(&mut b4, w4, h4, p, false);
    });
    let mut dirty_cnt = 0usize;
    let mut inc_area = 0i64;
    let inc_ms = time(&mut |p| {
        if let LiveDirty::Rects(r) = e4.render_bgra_dirty(&mut b4, w4, h4, p, true) {
            dirty_cnt = r.len();
            inc_area = r.iter().map(|rc| i64::from(rc.x1 - rc.x0) * i64::from(rc.y1 - rc.y0)).sum();
        }
    });
    let dyn_tiles = e4.cur_dyn_dirty.iter().filter(|&&v| v != 0).count();
    let orb_tiles = e4.cur_orbit_dirty.iter().filter(|&&v| v != 0).count();
    eprintln!(
        "4K solar-system: full {full_ms:.2} ms | incremental {inc_ms:.2} ms | rects={dirty_cnt} area={:.1}% dyn_tiles={dyn_tiles}/{} orb_tiles={orb_tiles} | preview {}",
        inc_area as f64 * 100.0 / f64::from(w4 * h4),
        e4.tiles_x * e4.tiles_y,
        out_path.display()
    );
}

#[test]
#[ignore]
fn render_solar_orbits_comparison_4k() {
    let dir = std::env::var("THANKSOS_SOLAR_COMPARE_DIR")
        .unwrap_or_else(|_| "/tmp".to_string());
    let (w, h) = (3840u32, 2160u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for (label, show) in [("with_orbits", true), ("no_orbits", false)] {
        let mut eng = SolarSystemEngine::new();
        eng.set_show_orbits(show);
        eng.render_bgra(&mut buf, w, h, 7.4);
        let out_path = std::path::Path::new(&dir).join(format!("solar_{label}_4k.png"));
        let f = std::fs::File::create(&out_path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = buf
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
        eprintln!("saved {}", out_path.display());
    }
}

#[test]
fn solar_system_orbit_rotation_clamps_resets_and_wraps_seamlessly() {
    assert_eq!(HUE_STEP_DEG, 6.0);
    let (w, h) = (320u32, 180u32);
    let len = (w * h * 4) as usize;
    let mut eng = SolarSystemEngine::new();
    let mut b0 = vec![0u8; len];
    let mut b1 = vec![0u8; len];
    eng.render_bgra(&mut b0, w, h, 0.0);
    eng.render_bgra(&mut b1, w, h, 1000.0);
    let max_wrap_diff = b0.iter().zip(&b1).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
    let mean_wrap_diff = b0
        .iter()
        .zip(&b1)
        .map(|(a, b)| (*a as i32 - *b as i32).abs() as f64)
        .sum::<f64>()
        / len as f64;
    assert!(
        max_wrap_diff <= 8 && mean_wrap_diff < 0.05,
        "solar-system wrap jump at phase=1000: max={max_wrap_diff}, mean={mean_wrap_diff:.4}"
    );

    // Interactive 3D camera rotation clamps pitch to [5°, 82°] and visibly rotates the frame.
    eng.adjust_orbit(0.85, 5.0);
    let (yaw, pitch_hi) = eng.user_orbit();
    assert!((yaw - 0.85).abs() < 1e-4);
    assert!((BASE_PITCH_DEG.to_radians() + pitch_hi - MAX_PITCH_DEG.to_radians()).abs() < 1e-4);
    let mut b_rot = vec![0u8; len];
    eng.render_bgra(&mut b_rot, w, h, 0.0);
    assert_ne!(b_rot, b0, "orbit rotation must change rendered 3D view");

    eng.adjust_orbit(0.0, -10.0);
    let (_, pitch_lo) = eng.user_orbit();
    assert!((BASE_PITCH_DEG.to_radians() + pitch_lo - MIN_PITCH_DEG.to_radians()).abs() < 1e-4);

    // Reset restores default camera bit-for-bit.
    eng.reset_orbit();
    assert_eq!(eng.user_orbit(), (0.0, 0.0));
    let mut b_reset = vec![0u8; len];
    eng.render_bgra(&mut b_reset, w, h, 0.0);
    assert_eq!(b_reset, b0, "reset_orbit restores exact default view");
}

#[test]
fn fast_trig_and_uv_math_accuracy() {
    let mut max_u_err = 0.0f32;
    for i in 0..3600 {
        let ang = (i as f32 / 3600.0) * TAU - std::f32::consts::PI;
        let (s, c) = ang.sin_cos();
        let got = fast_lon_u(s, c);
        let want = s.atan2(c) * (1.0 / TAU) + 0.5;
        // Account for periodic wrap at u = 0 / 1 around x < 0, y == 0.
        let diff = ((got - want + 0.5).rem_euclid(1.0) - 0.5).abs();
        max_u_err = max_u_err.max(diff);
    }
    assert!(max_u_err < 3e-5, "fast_lon_u max error {max_u_err} exceeds 3e-5 turns");

    let mut max_v_err = 0.0f32;
    for i in 0..=2000 {
        let z = (i as f32 / 1000.0) - 1.0;
        let got = fast_lat_v(z);
        let want = 0.5 - z.clamp(-1.0, 1.0).asin() * (1.0 / std::f32::consts::PI);
        max_v_err = max_v_err.max((got - want).abs());
    }
    assert!(max_v_err < 3e-5, "fast_lat_v max error {max_v_err} exceeds 3e-5");

    let mut max_sin_err = 0.0f32;
    let mut max_cos_err = 0.0f32;
    for i in -2000..=2000 {
        let x = i as f32 * 0.025;
        max_sin_err = max_sin_err.max((fast_sin(x) - x.sin()).abs());
        max_cos_err = max_cos_err.max((fast_cos(x) - x.cos()).abs());
    }
    assert!(max_sin_err < 3e-4, "fast_sin max error {max_sin_err}");
    assert!(max_cos_err < 3e-4, "fast_cos max error {max_cos_err}");

    for v in [-123.7_f32, -1.0, -0.001, 0.0, 0.001, 1.0, 42.3, 3839.9] {
        assert_eq!(floor_i32(v), v.floor() as i32, "floor_i32({v})");
        assert_eq!(ceil_i32(v), v.ceil() as i32, "ceil_i32({v})");
    }
}

#[test]
fn incremental_tile_sig_skips_unchanged_and_tracks_camera_orbit_with_zero_artifacts() {
    let (w, h) = (640u32, 360u32);
    let len = (w * h * 4) as usize;
    let dt = 0.25_f32 / 144.0_f32;

    let mut inc = SolarSystemEngine::new();
    let mut buf = vec![0u8; len];
    let mut want = vec![0u8; len];
    let mut phase = 7.4_f32;
    assert_eq!(inc.render_bgra_dirty(&mut buf, w, h, phase, true), LiveDirty::Full);

    let mut steady_dirty_px = 0i64;
    let mut steady_frames = 0i64;
    for step in 0..30 {
        phase += dt;
        if step == 18 {
            inc.adjust_orbit(0.32, 0.14);
        } else if step == 24 {
            inc.reset_orbit();
        }
        let dirty = inc.render_bgra_dirty(&mut buf, w, h, phase, true);
        let mut full = SolarSystemEngine::new();
        if (18..24).contains(&step) {
            full.adjust_orbit(0.32, 0.14);
        }
        full.render_bgra(&mut want, w, h, phase);
        assert!(buf == want, "step {step}: incremental output diverged from full render");

        if step < 18 {
            if let LiveDirty::Rects(rs) = dirty {
                steady_dirty_px += rs
                    .iter()
                    .map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0))
                    .sum::<i64>();
                steady_frames += 1;
            } else {
                panic!("step {step}: expected incremental LiveDirty::Rects");
            }
        }
    }
    let avg_pct = (steady_dirty_px as f64 / steady_frames as f64) * 100.0 / f64::from(w * h);
    assert!(
        avg_pct < 15.0,
        "steady-state incremental dirty area should be tiny via tile_sig skipping, got {avg_pct:.1}%"
    );
}
