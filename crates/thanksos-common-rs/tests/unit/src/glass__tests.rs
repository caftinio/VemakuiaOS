// Tests moved from src/glass.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-glass-test-{tag}-{}-{}",
        std::process::id(),
        TEST_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .unwrap();
    dir
}

fn make_colorful_bgra(w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let r = ((x * 255) / w.max(1)) as u8;
            let g = ((y * 255) / h.max(1)) as u8;
            let b = (((x + y) * 180) / (w + h).max(1)) as u8;
            buf[o] = b;
            buf[o + 1] = g;
            buf[o + 2] = r;
            buf[o + 3] = 255;
        }
    }
    buf
}

#[test]
fn test_old_theme_json_upgrade_defaults_glass_off() {
    let dir = temp_dir("upgrade");
    let path = dir.join("theme.json");
    fs::write(
        &path,
        r##"{"shell":"dark","apps":"dark","accent":"#000000","ui_style":"classic"}"##,
    )
    .unwrap();

    let cfg = read_config_from(&path);
    assert!(!cfg.glass_enabled, "upgrade must default glass_enabled=false");
    assert_eq!(cfg.glass_strength, GlassStrength::Balanced);
    assert_eq!(cfg.glass_live_wallpaper, GlassLiveMode::Live144Hz);

    // Corrupt JSON also falls back cleanly to OFF.
    fs::write(&path, "{bad json").unwrap();
    let corrupt = read_config_from(&path);
    assert!(!corrupt.glass_enabled);

    // Round-trip write preserves sibling keys.
    fs::write(
        &path,
        r##"{"shell":"dark","apps":"dark","accent":"#38bdf8","custom_keep":42}"##,
    )
    .unwrap();
    let next = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Frosted,
        glass_live_wallpaper: GlassLiveMode::StaticSnapshot,
    };
    write_config_to(&path, next).unwrap();
    assert_eq!(read_config_from(&path), next);
    let raw = config::read(&path);
    assert_eq!(raw.get("accent"), Some(&json!("#38bdf8")));
    assert_eq!(raw.get("custom_keep"), Some(&json!(42)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_dark_and_light_glass_contrast_over_extremes() {
    // Dark Smoked Glass over pure white backdrop must stay dark enough for crisp white text (WCAG >= 4.5:1).
    let w = 240u32;
    let h = 160u32;
    let white_bg = vec![255u8; (w * h * 4) as usize];
    let black_bg = vec![0u8; (w * h * 4) as usize];

    for strength in [GlassStrength::Subtle, GlassStrength::Balanced, GlassStrength::Frosted] {
        let mut dark_surf = ShmSurface::new_offscreen(w, h);
        assert!(render_glass_backdrop_into(
            &mut dark_surf,
            &white_bg,
            w,
            h,
            0,
            0,
            w as i32,
            h as i32,
            0,
            2.0,
            false,
            strength,
        ));
        let c_off = ((h / 2) * w + (w / 2)) as usize * 4;
        let px = dark_surf.pixels();
        let dark_rgb = (px[c_off + 2], px[c_off + 1], px[c_off]);
        let cr_dark = theme::contrast_ratio_rgb((255, 255, 255), dark_rgb);
        assert!(
            cr_dark >= 4.5,
            "Dark glass ({strength:?}) over white must keep white text readable: rgb={dark_rgb:?} cr={cr_dark:.2}"
        );

        let mut light_surf = ShmSurface::new_offscreen(w, h);
        assert!(render_glass_backdrop_into(
            &mut light_surf,
            &black_bg,
            w,
            h,
            0,
            0,
            w as i32,
            h as i32,
            0,
            2.0,
            true,
            strength,
        ));
        let lpx = light_surf.pixels();
        let light_rgb = (lpx[c_off + 2], lpx[c_off + 1], lpx[c_off]);
        let cr_light = theme::contrast_ratio_rgb((16, 16, 16), light_rgb);
        assert!(
            cr_light >= 4.5,
            "Light glass ({strength:?}) over black must keep dark text readable: rgb={light_rgb:?} cr={cr_light:.2}"
        );
    }
}

#[test]
fn test_wallpaper_blur_shm_atomic_seq_nofollow_and_cleanup() {
    let dir = temp_dir("shm");
    let shm_path = dir.join("wallpaper-blur.shm");

    // Symlink attack must be rejected by reader (O_NOFOLLOW).
    let decoy = dir.join("decoy.bin");
    fs::write(&decoy, vec![0u8; 4096]).unwrap();
    symlink(&decoy, &shm_path).unwrap();
    let mut reader = WallpaperBlurReader::at_path(shm_path.clone());
    let mut bar_surf = ShmSurface::new_offscreen(384, 48);
    assert!(
        !reader.sample_into_surface(&mut bar_surf, 0, 168, false, GlassStrength::Balanced),
        "symlink wallpaper-blur.shm must be rejected"
    );
    let _ = fs::remove_file(&shm_path);

    // Publish real wallpaper frame and read screen-aligned strip.
    let mut pubw = WallpaperBlurPublisher::at_path(shm_path.clone());
    let wp = make_colorful_bgra(640, 360);
    let s1 = pubw
        .publish_full(
            &wp,
            640,
            360,
            GlassStrength::Balanced,
            WALLPAPER_BLUR_FLAG_STATIC_SNAPSHOT,
        )
        .unwrap();
    assert_eq!(s1, 1);
    let meta = fs::symlink_metadata(&shm_path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);

    assert!(reader.sample_into_surface(&mut bar_surf, 0, 312, false, GlassStrength::Balanced));
    let seq_after_1 = reader.last_seq();
    assert!(seq_after_1 >= 2 && (seq_after_1 & 1) == 0);

    // Second live frame bumps atomic seqlock.
    let s2 = pubw
        .publish_full(&wp, 640, 360, GlassStrength::Balanced, WALLPAPER_BLUR_FLAG_LIVE)
        .unwrap();
    assert_eq!(s2, 2);
    assert!(reader.sample_into_surface(&mut bar_surf, 0, 312, false, GlassStrength::Balanced));
    assert!(reader.last_seq() > seq_after_1);

    // Cleanup removes SHM file cleanly.
    pubw.cleanup();
    assert!(!shm_path.exists());
    assert!(!reader.sample_into_surface(&mut bar_surf, 0, 312, false, GlassStrength::Balanced));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_blur_4k_200_popup_and_taskbar_strip_performance() {
    // Measure 4K 200% popup (680x760) blur + shade and 1/4-res 4K taskbar strip (3840x96 -> 960x24).
    let pop_w = 680u32;
    let pop_h = 760u32;
    let pop_cap = make_colorful_bgra(pop_w, pop_h);
    let mut pop_surf = ShmSurface::new_offscreen(pop_w, pop_h);

    // Warm up
    let _ = render_glass_backdrop_into(
        &mut pop_surf,
        &pop_cap,
        pop_w,
        pop_h,
        0,
        0,
        pop_w as i32,
        pop_h as i32,
        16,
        2.0,
        false,
        GlassStrength::Balanced,
    );

    let iters = 5;
    let t0 = Instant::now();
    for _ in 0..iters {
        assert!(render_glass_backdrop_into(
            &mut pop_surf,
            &pop_cap,
            pop_w,
            pop_h,
            0,
            0,
            pop_w as i32,
            pop_h as i32,
            16,
            2.0,
            false,
            GlassStrength::Balanced,
        ));
    }
    let popup_ms = t0.elapsed().as_secs_f64() * 1000.0 / (iters as f64);

    // 1/4-res 4K taskbar strip blur (960x24) and taskbar SHM upsample+shade (3840x96)
    let strip_w = 3840u32;
    let strip_h = 96u32;
    let strip_raw = make_colorful_bgra(strip_w, strip_h);
    let mut small = Vec::new();
    let mut scratch = Vec::new();
    let mut bar_surf = ShmSurface::new_offscreen(strip_w, strip_h);
    let (bw, bh) = downsample_4x_bgra(&strip_raw, strip_w, strip_h, &mut small);
    let (r, p) = GlassStrength::Balanced.blur_params();

    let t1 = Instant::now();
    for _ in 0..iters {
        let (dw, dh) = downsample_4x_bgra(&strip_raw, strip_w, strip_h, &mut small);
        blur_bgra_separable(&mut small, &mut scratch, dw, dh, r, p);
    }
    let strip_blur_ms = t1.elapsed().as_secs_f64() * 1000.0 / (iters as f64);

    let t2 = Instant::now();
    for _ in 0..iters {
        upsample_and_shade_glass_rect(
            &small,
            bw,
            bh,
            bar_surf.pixels_mut(),
            strip_w,
            strip_h,
            0,
            0,
            strip_w as i32,
            strip_h as i32,
            0.0,
            0.0,
            bw as f32,
            bh as f32,
            0,
            false,
            GlassStrength::Balanced,
        );
    }
    let taskbar_sample_ms = t2.elapsed().as_secs_f64() * 1000.0 / (iters as f64);

    eprintln!(
        "[glass-bench] popup_ms={popup_ms:.3} strip_blur_ms={strip_blur_ms:.3} taskbar_sample_ms={taskbar_sample_ms:.3}"
    );
    // Debug builds are ~10-20x slower than release; enforce tight budget in release and generous sanity in debug.
    #[cfg(not(debug_assertions))]
    {
        assert!(
            popup_ms < 1.5,
            "4K 200% popup glass blur+shade exceeded 1.5 ms: {popup_ms:.3} ms"
        );
        assert!(
            strip_blur_ms < 0.6,
            "4K 200% 1/4-res taskbar strip blur exceeded 0.6 ms: {strip_blur_ms:.3} ms"
        );
        assert!(
            taskbar_sample_ms < 0.8,
            "4K 200% taskbar SHM sample+shade exceeded 0.8 ms: {taskbar_sample_ms:.3} ms"
        );
    }
    #[cfg(debug_assertions)]
    {
        assert!(popup_ms < 120.0, "debug popup_ms={popup_ms:.3}");
        assert!(strip_blur_ms < 120.0, "debug strip_blur_ms={strip_blur_ms:.3}");
        assert!(taskbar_sample_ms < 120.0, "debug taskbar_sample_ms={taskbar_sample_ms:.3}");
    }
}

#[test]
fn test_fullscreen_suspend_glass_gate() {
    assert!(should_refresh_glass(true, false));
    assert!(!should_refresh_glass(true, true), "fullscreen_suspend must block all glass refresh");
    assert!(!should_refresh_glass(false, false));
    assert!(!should_refresh_glass(false, true));
}

#[test]
fn test_modern_soft_rounded_glass_vs_classic_90_deg() {
    let card_w = 240u32;
    let card_h = 180u32;
    let pad = shadow_pad_px(2.0, true, true);
    assert_eq!(pad, 0, "Design lock: Modern Soft Glass uses 0 outer shadow pad, got {pad}");
    assert_eq!(shadow_pad_px(2.0, false, true), 0, "Classic 90° must have 0 outer shadow pad");
    assert_eq!(shadow_pad_px(2.0, true, false), 0, "Disabled glass must have 0 shadow pad");

    let r_modern = popup_corner_radius(true, card_w as i32, card_h as i32, 2.0);
    let r_classic = popup_corner_radius(false, card_w as i32, card_h as i32, 2.0);
    assert!(r_modern >= 20, "200% Modern Soft corner radius should be >= 20 px, got {r_modern}");
    assert_eq!(r_classic, 0, "Classic 90° corner radius must be 0");

    // Bright white backdrop so dark smoked glass & G2 rounded outer corner triangles are unmistakable.
    let pr = compute_padded_window_rect(100, 100, card_w, card_h, 3840, 2160, pad);
    assert_eq!((pr.win_w, pr.win_h, pr.card_ox, pr.card_oy), (card_w, card_h, 0, 0));
    let cap_modern = BackdropCapture {
        width: pr.win_w,
        height: pr.win_h,
        bgra: vec![255u8; (pr.win_w as usize) * (pr.win_h as usize) * 4],
    };
    let cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::Live144Hz,
    };
    let mut cache_modern = PopupGlassCache::new();
    assert!(cache_modern.prepare_card_from_capture(
        &cap_modern,
        pr.card_ox,
        pr.card_oy,
        card_w,
        card_h,
        r_modern,
        2.0,
        false,
        cfg,
    ));
    assert!(!cache_modern.has_pad());
    assert_eq!(cache_modern.window_size(), (card_w, card_h));
    assert_eq!(cache_modern.card_offset(), (0, 0));

    // Paint onto card_surf and composite onto win_surf.
    let mut card_surf = ShmSurface::new_offscreen(card_w, card_h);
    assert!(cache_modern.blit_card_into(&mut card_surf));
    let mut win_surf = ShmSurface::new_offscreen(pr.win_w, pr.win_h);
    assert!(cache_modern.composite_card_into(&card_surf, &mut win_surf));

    let px_at = |s: &ShmSurface, x: u32, y: u32| -> (u8, u8, u8) {
        let o = ((y * s.width() + x) * 4) as usize;
        let p = s.pixels();
        (p[o + 2], p[o + 1], p[o])
    };

    // Top-left corner `(0, 0)` is OUTSIDE the G2 rounded arc, so it stays exact (255, 255, 255)
    // backdrop with zero shadow pad and zero corner box!
    let corner_out = px_at(&win_surf, 0, 0);
    let center_in = px_at(&win_surf, card_w / 2, card_h / 2);
    assert_eq!(corner_out, (255, 255, 255), "Modern Soft G2 outer corner must reveal pure backdrop");
    assert!(
        corner_out.0 > center_in.0 + 40,
        "Modern Soft rounded corner should reveal outer backdrop: out={corner_out:?} in={center_in:?}"
    );

    // Classic 90° glass: corner `(0, 0)` IS strictly inside the sharp card!
    let cap_classic = BackdropCapture {
        width: card_w,
        height: card_h,
        bgra: vec![255u8; (card_w as usize) * (card_h as usize) * 4],
    };
    let mut cache_classic = PopupGlassCache::new();
    assert!(cache_classic.prepare_from_capture(&cap_classic, r_classic, 2.0, false, cfg));
    assert!(!cache_classic.has_pad());
    let mut classic_surf = ShmSurface::new_offscreen(card_w, card_h);
    assert!(cache_classic.blit_into(&mut classic_surf));
    let classic_corner = px_at(&classic_surf, 0, 0);
    let classic_center = px_at(&classic_surf, card_w / 2, card_h / 2);
    assert!(
        classic_corner.0 < classic_center.0 + 10,
        "Classic 90° corner (0,0) must be dark glass hairline, not unclipped white: corner={classic_corner:?} center={classic_center:?}"
    );
}

#[test]
fn test_dark_and_light_glass_hover_pill_legibility_all_presets() {
    let w = 200u32;
    let h = 100u32;
    let white_bg = vec![255u8; (w * h * 4) as usize];
    let black_bg = vec![0u8; (w * h * 4) as usize];
    let accent = (0, 120, 215);

    for strength in [GlassStrength::Subtle, GlassStrength::Balanced, GlassStrength::Frosted] {
        // Dark Smoked Glass + hover pill over white backdrop -> white text >= 4.5:1
        let mut dark_surf = ShmSurface::new_offscreen(w, h);
        assert!(render_glass_backdrop_into(
            &mut dark_surf, &white_bg, w, h, 0, 0, w as i32, h as i32, 12, 2.0, false, strength,
        ));
        blend_rounded_rect_rgba(
            &mut dark_surf, 20, 20, 160, 60, 10, glass_hover_pill_rgba(false, accent),
        );
        let o = ((h / 2) * w + (w / 2)) as usize * 4;
        let p = dark_surf.pixels();
        let drgb = (p[o + 2], p[o + 1], p[o]);
        let cr_d = theme::contrast_ratio_rgb((255, 255, 255), drgb);
        assert!(cr_d >= 4.5, "Dark glass hover pill ({strength:?}) contrast too low: rgb={drgb:?} cr={cr_d:.2}");

        // Light Frosted Glass + hover pill over black backdrop -> dark text >= 4.5:1
        let mut light_surf = ShmSurface::new_offscreen(w, h);
        assert!(render_glass_backdrop_into(
            &mut light_surf, &black_bg, w, h, 0, 0, w as i32, h as i32, 12, 2.0, true, strength,
        ));
        blend_rounded_rect_rgba(
            &mut light_surf, 20, 20, 160, 60, 10, glass_hover_pill_rgba(true, accent),
        );
        let lp = light_surf.pixels();
        let lrgb = (lp[o + 2], lp[o + 1], lp[o]);
        let cr_l = theme::contrast_ratio_rgb((14, 16, 20), lrgb);
        assert!(cr_l >= 4.5, "Light glass hover pill ({strength:?}) contrast too low: rgb={lrgb:?} cr={cr_l:.2}");
    }
}

#[test]
fn test_popup_shadow_zero_cutoff_and_g2_single_rim_over_white() {
    let cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::Live144Hz,
    };
    for scale in [1.0_f32, 1.5_f32, 2.0_f32] {
        let pad = shadow_pad_px(scale, true, true);
        assert_eq!(pad, 0, "scale={scale}: shadow_pad_px must return 0 (no-shadow design lock)");
        let analytical_pad = ((3.5 * SHADOW_AMB_SIGMA_LPX + SHADOW_AMB_OFFSET_Y_LPX + SHADOW_EDGE_FADE_LPX)
            * scale)
            .ceil()
            .max(12.0) as i32;
        // Analytical shadow alpha at analytical_pad - 1 MUST stay exact 0.0 if called directly.
        let edge_a_dark = popup_shadow_alpha(
            (analytical_pad - 1) as f32,
            (analytical_pad - 1) as f32,
            (analytical_pad - 1) as f32,
            scale,
            false,
        );
        let edge_a_light = popup_shadow_alpha(
            (analytical_pad - 1) as f32,
            (analytical_pad - 1) as f32,
            (analytical_pad - 1) as f32,
            scale,
            true,
        );
        assert_eq!(edge_a_dark, 0.0, "scale={scale}: dark shadow alpha at pad-1 must be exact 0.0");
        assert_eq!(edge_a_light, 0.0, "scale={scale}: light shadow alpha at pad-1 must be exact 0.0");

        // Render a Modern (Soft) Glass popup over pure #FFFFFF white and assert:
        // 1. Window is strictly `card_w x card_h` (`pad == 0`).
        // 2. Every outer G2 corner triangle pixel (`sdf > 0.75`) equals exact (255, 255, 255).
        // 3. Outer border is strictly a single 1px dark + 1px white Fresnel rim (no 2nd inset wall).
        let card_w = (220.0 * scale).round() as u32;
        let card_h = (160.0 * scale).round() as u32;
        let r = popup_corner_radius(true, card_w as i32, card_h as i32, scale);
        let pr = compute_padded_window_rect(200, 200, card_w, card_h, 3840, 2160, pad);
        assert_eq!((pr.win_w, pr.win_h, pr.card_ox, pr.card_oy), (card_w, card_h, 0, 0));
        let cap = BackdropCapture {
            width: pr.win_w,
            height: pr.win_h,
            bgra: vec![255u8; (pr.win_w as usize) * (pr.win_h as usize) * 4],
        };
        let mut cache = PopupGlassCache::new();
        assert!(cache.prepare_card_from_capture(
            &cap, pr.card_ox, pr.card_oy, card_w, card_h, r, scale, false, cfg
        ));
        let mut card_surf = ShmSurface::new_offscreen(card_w, card_h);
        assert!(cache.blit_card_into(&mut card_surf));
        let mut win_surf = ShmSurface::new_offscreen(pr.win_w, pr.win_h);
        assert!(cache.composite_card_into(&card_surf, &mut win_surf));

        let px_at = |x: u32, y: u32| -> (u8, u8, u8) {
            let o = ((y * pr.win_w + x) * 4) as usize;
            let p = win_surf.pixels();
            (p[o + 2], p[o + 1], p[o])
        };

        // Outer G2 corner triangles over pure white must be untouched exact (255, 255, 255).
        let mut corner_outer_count = 0usize;
        for y in 0..pr.win_h {
            for x in 0..pr.win_w {
                if g2_rounded_rect_sdf(
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                    card_w as f32,
                    card_h as f32,
                    r as f32,
                ) > 0.75
                {
                    corner_outer_count += 1;
                    assert_eq!(
                        px_at(x, y),
                        (255, 255, 255),
                        "scale={scale}: outer G2 corner ({x},{y}) must be exact white (0 shadow)"
                    );
                }
            }
        }
        assert!(corner_outer_count > 16, "expected outer G2 corner pixels at scale={scale}");

        // Single 1px+1px rim check along middle of left edge:
        // x = card_ox (1px dark hairline) < x = card_ox + 2 (clean card interior),
        // x = card_ox + 1 (1px Fresnel white highlight) > x = card_ox + 2,
        // and x = card_ox + 2..card_ox + 10 stays uniform glass (ZERO second inset border!).
        let mid_y = pr.card_oy as u32 + card_h / 2;
        let p_out = px_at(pr.card_ox as u32, mid_y).0;
        let p_rim = px_at(pr.card_ox as u32 + 1, mid_y).0;
        let p_in2 = px_at(pr.card_ox as u32 + 2, mid_y).0;
        let p_in4 = px_at(pr.card_ox as u32 + 4, mid_y).0;
        let p_in6 = px_at(pr.card_ox as u32 + 6, mid_y).0;
        assert!(p_out < p_in2, "scale={scale}: outer 1px border must be darker than interior ({p_out} vs {p_in2})");
        assert!(p_rim > p_in2, "scale={scale}: inner 1px Fresnel rim must be brighter than interior ({p_rim} vs {p_in2})");
        assert!(
            p_in2.abs_diff(p_in4) <= 2 && p_in2.abs_diff(p_in6) <= 2,
            "scale={scale}: interior past 2px must be uniform glass (no 2nd border): in2={p_in2} in4={p_in4} in6={p_in6}"
        );

        // G2 continuity sanity: at straight-edge join x = G2_CORNER_EXTENT * r, y = 0, SDF == 0.
        let join_sdf = g2_rounded_rect_sdf(G2_CORNER_EXTENT * r as f32, 0.0, card_w as f32, card_h as f32, r as f32);
        assert!(join_sdf.abs() < 1e-4, "G2 straight-to-curve join SDF must be 0, got {join_sdf}");
    }
}

#[test]
fn test_desktop_live_shm_double_buffer_seqlock_nofollow_and_cleanup() {
    let dir = temp_dir("desktop-live");
    let shm_path = dir.join("desktop-live.shm");

    // Symlink attack must be rejected by reader (O_NOFOLLOW).
    let decoy = dir.join("decoy.bin");
    fs::write(&decoy, vec![0u8; 4096]).unwrap();
    symlink(&decoy, &shm_path).unwrap();
    let mut reader = DesktopLiveReader::at_path(shm_path.clone());
    let mut rect = Vec::new();
    assert!(
        reader.read_rect(0, 0, 32, 32, &mut rect).is_none(),
        "symlink desktop-live.shm must be rejected"
    );
    let _ = fs::remove_file(&shm_path);

    let mut pubw = DesktopLivePublisher::at_path(shm_path.clone());
    let (w, h) = (320u32, 180u32);
    let frame_a = vec![40u8; (w as usize) * (h as usize) * 4];
    let mut frame_b = vec![200u8; (w as usize) * (h as usize) * 4];
    for px in frame_b.as_chunks_mut::<4>().0 {
        px[0] = 220; // B
        px[1] = 240; // G
        px[2] = 20;  // R
        px[3] = 255;
    }

    let s1 = pubw.publish(&frame_a, w, h, DESKTOP_LIVE_FLAG_LIVE).unwrap();
    assert_eq!(s1, 1);
    let meta = fs::symlink_metadata(&shm_path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);

    let rseq1 = reader.read_rect_if_newer(10, 10, 40, 40, &mut rect).unwrap();
    assert_eq!(rseq1, 2);
    assert_eq!(&rect[0..4], &[40, 40, 40, 40]);
    assert!(
        reader.read_rect_if_newer(10, 10, 40, 40, &mut rect).is_none(),
        "duplicate read without new publish must return None"
    );

    let s2 = pubw.publish(&frame_b, w, h, DESKTOP_LIVE_FLAG_LIVE).unwrap();
    assert_eq!(s2, 2);
    let rseq2 = reader.read_rect_if_newer(10, 10, 40, 40, &mut rect).unwrap();
    assert_eq!(rseq2, 4);
    assert_eq!(&rect[0..4], &[220, 240, 20, 255]);

    // Edge-clamped partial off-screen read must succeed cleanly.
    assert!(reader.read_rect(-5, -5, 20, 20, &mut rect).is_some());
    assert_eq!(&rect[0..4], &[220, 240, 20, 255]);

    pubw.cleanup();
    assert!(!shm_path.exists());
    assert!(reader.peek_seq().is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_live_glass_occlusion_hybrid_zero_seam_and_xvfb_composite_png() {
    use std::io::BufWriter;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use x11rb::protocol::xproto::{
        CreateGCAux, ImageFormat, StackMode,
    };

    // Enforce RLIMIT_CORE = 1 byte so test runs never pollute core dumps.
    // SAFETY: `rlimit` is POD and `RLIMIT_CORE` is a standard POSIX resource limit.
    unsafe {
        let lim = libc::rlimit {
            rlim_cur: 1,
            rlim_max: 1,
        };
        let _ = libc::setrlimit(libc::RLIMIT_CORE, &lim);
    }

    struct XvfbGuard(Option<Child>);
    impl Drop for XvfbGuard {
        fn drop(&mut self) {
            if let Some(mut ch) = self.0.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }

    let (scr_w, scr_h) = (1280u32, 720u32);
    let mut guard = XvfbGuard(None);
    let mut disp = String::new();
    for d in 170..198 {
        if !Path::new(&format!("/tmp/.X{d}-lock")).exists()
            && !Path::new(&format!("/tmp/.X11-unix/X{d}")).exists()
        {
            if let Ok(ch) = Command::new("Xvfb")
                .args([
                    &format!(":{d}"),
                    "-screen",
                    "0",
                    &format!("{scr_w}x{scr_h}x24"),
                    "-noreset",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                guard.0 = Some(ch);
                disp = format!(":{d}");
                break;
            }
        }
    }
    assert!(guard.0.is_some(), "failed to spawn hidden Xvfb >= :170");

    // Wait up to 3 s for Xvfb socket to accept connections.
    let t_wait = Instant::now();
    let (conn, screen_num) = loop {
        if let Ok(c) = RustConnection::connect(Some(&disp)) {
            break c;
        }
        assert!(
            t_wait.elapsed() < Duration::from_secs(3),
            "Xvfb {disp} failed to accept connections"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let depth = screen.root_depth;

    let make_aurora_frame = |bright: bool| -> Vec<u8> {
        let mut buf = vec![0u8; (scr_w as usize) * (scr_h as usize) * 4];
        for y in 0..scr_h {
            let ny = y as f32 / scr_h as f32;
            for x in 0..scr_w {
                let nx = x as f32 / scr_w as f32;
                let wave = ((nx * 9.0 + ny * 3.5).sin() * 0.5 + 0.5)
                    * ((nx * 4.0 - ny * 6.0).cos() * 0.5 + 0.5);
                let (r, g, b) = if !bright {
                    // Frame A: dark blue-green aurora
                    (
                        (8.0 + 18.0 * wave) as u8,
                        (28.0 + 52.0 * wave + 12.0 * (1.0 - ny)) as u8,
                        (44.0 + 68.0 * wave) as u8,
                    )
                } else {
                    // Frame B: vivid bright emerald-cyan aurora
                    (
                        (18.0 + 48.0 * wave) as u8,
                        (145.0 + 95.0 * wave + 15.0 * (1.0 - ny)) as u8,
                        (155.0 + 88.0 * wave) as u8,
                    )
                };
                let o = ((y * scr_w + x) * 4) as usize;
                buf[o] = b;
                buf[o + 1] = g;
                buf[o + 2] = r;
                buf[o + 3] = 255;
            }
        }
        buf
    };

    let frame_a = make_aurora_frame(false);
    let frame_b = make_aurora_frame(true);

    // 1. Create desktop window tagged `_NET_WM_WINDOW_TYPE_DESKTOP` showing Frame A.
    let desk_win = conn.generate_id().unwrap();
    let desk_gc = conn.generate_id().unwrap();
    conn.create_window(
        depth,
        desk_win,
        root,
        0,
        0,
        scr_w as u16,
        scr_h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new(),
    )
    .unwrap();
    conn.create_gc(desk_gc, desk_win, &CreateGCAux::new().graphics_exposures(0))
        .unwrap();
    let atom_type = conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE").unwrap().reply().unwrap().atom;
    let atom_desk = conn
        .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DESKTOP")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    conn.change_property32(PropMode::REPLACE, desk_win, atom_type, AtomEnum::ATOM, &[atom_desk])
        .unwrap();
    conn.map_window(desk_win).unwrap();
    conn.configure_window(desk_win, &x11rb::protocol::xproto::ConfigureWindowAux::new().stack_mode(StackMode::BELOW))
        .unwrap();
    let chunk_rows = 120u32;
    let stride = (scr_w as usize) * 4;
    for y0 in (0..scr_h).step_by(chunk_rows as usize) {
        let rows = chunk_rows.min(scr_h - y0);
        let slice = &frame_a[(y0 as usize) * stride..((y0 + rows) as usize) * stride];
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            desk_win,
            desk_gc,
            scr_w as u16,
            rows as u16,
            0,
            y0 as i16,
            0,
            depth,
            slice,
        )
        .unwrap();
    }

    // 2. Create opaque white normal window covering right half of popup area.
    let white_x = 520i32;
    let white_y = 120i32;
    let white_w = 520u32;
    let white_h = 480u32;
    let white_win = conn.generate_id().unwrap();
    let white_gc = conn.generate_id().unwrap();
    conn.create_window(
        depth,
        white_win,
        root,
        white_x as i16,
        white_y as i16,
        white_w as u16,
        white_h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new(),
    )
    .unwrap();
    conn.create_gc(white_gc, white_win, &CreateGCAux::new().graphics_exposures(0))
        .unwrap();
    conn.map_window(white_win).unwrap();
    conn.configure_window(
        white_win,
        &x11rb::protocol::xproto::ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
    )
    .unwrap();
    let white_row = vec![255u8; (white_w as usize) * 4];
    for y in 0..white_h {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            white_win,
            white_gc,
            white_w as u16,
            1,
            0,
            y as i16,
            0,
            depth,
            &white_row,
        )
        .unwrap();
    }
    conn.sync().unwrap();

    // 3. Capture 200% Modern Soft Glass popup straddling exposed desktop (left) and white window (right).
    let scale = 2.0f32;
    let card_x = 340i32;
    let card_y = 180i32;
    let card_w = 360u32;
    let card_h = 320u32;
    let corner_r = popup_corner_radius(true, card_w as i32, card_h as i32, scale);
    let cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::Live144Hz,
    };

    let dir = temp_dir("xvfb-seam");
    let live_shm = dir.join("desktop-live.shm");
    let blur_shm = dir.join("wallpaper-blur.shm");
    let mut live_pub = DesktopLivePublisher::at_path(live_shm.clone());
    let _ = live_pub.publish(&frame_a, scr_w, scr_h, DESKTOP_LIVE_FLAG_LIVE).unwrap();

    let mut cache = PopupGlassCache::new();
    let pr = cache
        .capture_card_with_pad(
            &conn,
            screen_num,
            card_x,
            card_y,
            card_w,
            card_h,
            true,
            corner_r,
            scale,
            false,
            cfg,
        )
        .expect("capture_card_with_pad must succeed on Xvfb");
    cache.set_live_shm_path(live_shm.clone());

    // Verify `_THANKSOS_GLASS_LIVE_USERS` was automatically registered by PopupGlassCache!
    let atom_users = conn
        .intern_atom(false, ATOM_GLASS_LIVE_USERS)
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    let active_users = read_glass_live_users(&conn, root, atom_users);
    assert!(
        !active_users.is_empty(),
        "_THANKSOS_GLASS_LIVE_USERS must be non-empty while PopupGlassCache is active"
    );
    assert!(
        !cache.occluded_rects().is_empty(),
        "white right-side window must be detected in occluded_rects"
    );

    // 4. Advance live desktop from Frame A -> Frame B and trigger refresh_from_wallpaper_shm!
    live_pub.publish(&frame_b, scr_w, scr_h, DESKTOP_LIVE_FLAG_LIVE).unwrap();
    let mut blur_reader = WallpaperBlurReader::at_path(blur_shm);
    assert!(
        cache.refresh_from_wallpaper_shm(&mut blur_reader, card_x, card_y, cfg),
        "refresh_from_wallpaper_shm must advance from Frame A to Frame B"
    );

    // Composite card + Fresnel rim onto win_surf.
    let mut card_surf = ShmSurface::new_offscreen(card_w, card_h);
    assert!(cache.blit_card_into(&mut card_surf));
    // Paint subtle glass hover pill on card so QC PNG clearly shows the popup card UI.
    blend_rounded_rect_rgba(
        &mut card_surf,
        16,
        64,
        card_w as i32 - 32,
        52,
        14,
        glass_hover_pill_rgba(false, (56, 189, 248)),
    );
    let mut win_surf = ShmSurface::new_offscreen(pr.win_w, pr.win_h);
    assert!(cache.composite_card_into(&card_surf, &mut win_surf));

    let px_win = |x: u32, y: u32| -> (u8, u8, u8) {
        let o = ((y * pr.win_w + x) * 4) as usize;
        let p = win_surf.pixels();
        (p[o + 2], p[o + 1], p[o])
    };
    let px_frame_b = |sx: i32, sy: i32| -> (u8, u8, u8) {
        let o = ((sy as usize) * (scr_w as usize) + (sx as usize)) * 4;
        (frame_b[o + 2], frame_b[o + 1], frame_b[o])
    };

    assert!(!cache.has_pad());
    assert_eq!((pr.win_w, pr.win_h, pr.card_ox, pr.card_oy), (card_w, card_h, 0, 0));

    // 5. Verify EXACT <= 1 LSB corner seam over exposed Frame B aurora on left G2 outer corners
    // AND exact (255, 255, 255) over the right-side opaque WHITE window G2 outer corners!
    let split_lx = (white_x - pr.win_x).clamp(0, pr.win_w as i32) as u32;
    assert!(split_lx > 32 && split_lx < pr.win_w - 32);
    let mut left_corner_px = 0usize;
    let mut right_corner_px = 0usize;
    for y in 0..pr.win_h {
        for x in 0..pr.win_w {
            if g2_rounded_rect_sdf(
                x as f32 + 0.5,
                y as f32 + 0.5,
                card_w as f32,
                card_h as f32,
                corner_r as f32,
            ) > 0.75
            {
                let got = px_win(x, y);
                if x < split_lx {
                    left_corner_px += 1;
                    let exp = px_frame_b(pr.win_x + x as i32, pr.win_y + y as i32);
                    assert!(
                        got.0.abs_diff(exp.0) <= 1
                            && got.1.abs_diff(exp.1) <= 1
                            && got.2.abs_diff(exp.2) <= 1,
                        "left outer G2 corner ({x},{y}) seam mismatch: got={got:?} exp={exp:?}"
                    );
                } else {
                    right_corner_px += 1;
                    assert_eq!(
                        got,
                        (255, 255, 255),
                        "right outer G2 corner ({x},{y}) must stay exact white"
                    );
                }
            }
        }
    }
    assert!(left_corner_px > 20 && right_corner_px > 20);

    let right_interior = px_win(pr.win_w - 36, pr.win_h / 2);
    let left_interior = px_win(36, pr.win_h / 2);
    assert!(
        right_interior.0.abs_diff(right_interior.1) <= 8
            && right_interior.1.abs_diff(right_interior.2) <= 8,
        "right glass interior over white window must stay neutral (no aurora bleed!): {right_interior:?}"
    );
    assert!(
        left_interior.1 > left_interior.0 + 18 && left_interior.2 > left_interior.0 + 18,
        "left glass interior must reflect bright Frame B emerald-cyan aurora: {left_interior:?}"
    );

    // 7. Dump full 1280x720 200% composite PNG to `/tmp/glass_live_seam_verify.png` for Gate 4 Vision QC.
    let mut scene_bgra = frame_b.clone();
    for y in white_y..(white_y + white_h as i32) {
        for x in white_x..(white_x + white_w as i32) {
            let o = ((y as usize) * (scr_w as usize) + (x as usize)) * 4;
            scene_bgra[o] = 255;
            scene_bgra[o + 1] = 255;
            scene_bgra[o + 2] = 255;
            scene_bgra[o + 3] = 255;
        }
    }
    let wbuf = win_surf.pixels();
    for ly in 0..pr.win_h as i32 {
        let sy = pr.win_y + ly;
        if sy < 0 || sy >= scr_h as i32 {
            continue;
        }
        for lx in 0..pr.win_w as i32 {
            let sx = pr.win_x + lx;
            if sx < 0 || sx >= scr_w as i32 {
                continue;
            }
            let so = ((ly as usize) * (pr.win_w as usize) + (lx as usize)) * 4;
            let do_ = ((sy as usize) * (scr_w as usize) + (sx as usize)) * 4;
            scene_bgra[do_..do_ + 3].copy_from_slice(&wbuf[so..so + 3]);
            scene_bgra[do_ + 3] = 255;
        }
    }
    let mut rgba = vec![0u8; scene_bgra.len()];
    for (s, d) in scene_bgra.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
    let png_file = fs::File::create("/tmp/glass_live_seam_verify.png").unwrap();
    let mut enc = png::Encoder::new(BufWriter::new(png_file), scr_w, scr_h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();

    // 8. Clearing PopupGlassCache unregisters `_THANKSOS_GLASS_LIVE_USERS`, and dead windows are pruned!
    cache.clear();
    assert!(
        read_glass_live_users(&conn, root, atom_users).is_empty(),
        "_THANKSOS_GLASS_LIVE_USERS must be empty after PopupGlassCache::clear()"
    );
    assert!(register_glass_live_user(&conn, root, 0x7fff_fffe));
    let pruned = prune_dead_glass_live_users(&conn, root, atom_users);
    assert!(pruned.is_empty(), "dead window ID must be pruned from _THANKSOS_GLASS_LIVE_USERS");

    live_pub.cleanup();
    let _ = fs::remove_dir_all(&dir);
}
