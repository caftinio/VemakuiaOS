// Tests moved from src/shm_surface.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_normalize_xft_dpi() {
    assert!((normalize_xft_dpi(98304.0) - 96.0).abs() < 1e-3);
    assert!((normalize_xft_dpi(196608.0) - 192.0).abs() < 1e-3);
    assert!((normalize_xft_dpi(96.0) - 96.0).abs() < 1e-3);
    assert!((normalize_xft_dpi(0.0) - 96.0).abs() < 1e-3);
}

#[test]
fn test_parse_qt_screen_factors() {
    assert_eq!(parse_qt_screen_factors("2"), Some(2.0));
    assert_eq!(parse_qt_screen_factors("HDMI-0=2;DP-0=1"), Some(2.0));
    assert_eq!(parse_qt_screen_factors("DP-1=1.5"), Some(1.5));
    assert_eq!(parse_qt_screen_factors(""), None);
}

#[test]
fn test_parse_resource_manager_xft_scale() {
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi:\t120\n"), Some(1.25));
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi: 144\n"), Some(1.5));
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi: 168\n"), Some(1.75));
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi: 192\n"), Some(2.0));
    // Default 96 DPI should return None so scale.json fallback can still apply
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi: 96\n"), None);
    assert_eq!(parse_resource_manager_xft_scale("! Xft.dpi: 144\n"), None);
}

fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
}

const XSETTINGS_96: Option<(f32, f32)> = Some((1.0, 98304.0));

#[test]
fn stale_xsettings_96_never_masks_scale_json() {
    let env = env_of(&[]);
    let s = resolve_scale(&env, || Some(2.0), || XSETTINGS_96, || None);
    assert_eq!(s, 2.0);
}

#[test]
fn stale_resource_manager_96_never_masks_scale_json() {
    let env = env_of(&[]);
    // RESOURCE_MANAGER parsing already reports 96 DPI as None; a raw 1.0 is ignored too.
    let s = resolve_scale(&env, || Some(2.0), || XSETTINGS_96, || Some(1.0));
    assert_eq!(s, 2.0);
    assert_eq!(parse_resource_manager_xft_scale("Xft.dpi: 96\n"), None);
}

#[test]
fn scale_json_beats_a_real_xft_value_and_toolkit_env() {
    let env = env_of(&[("GDK_SCALE", "3"), ("QT_SCALE_FACTOR", "3")]);
    let s = resolve_scale(&env, || Some(1.75), || Some((1.0, 192.0 * 1024.0)), || Some(1.5));
    assert_eq!(s, 1.75);
}

#[test]
fn env_order_is_gpui_then_thanksos_factor_then_thanksos_scale() {
    let all = env_of(&[
        ("GPUI_X11_SCALE_FACTOR", "1.5"),
        ("THANKSOS_SCALE_FACTOR", "2"),
        ("THANKSOS_SCALE", "1.25"),
    ]);
    let json_unused = || -> Option<f32> { panic!("scale.json must not be read when env is set") };
    assert_eq!(resolve_scale(&all, json_unused, || None, || None), 1.5);
    let two = env_of(&[("THANKSOS_SCALE_FACTOR", "2"), ("THANKSOS_SCALE", "1.25")]);
    assert_eq!(resolve_scale(&two, || Some(1.0), || None, || None), 2.0);
    let one = env_of(&[("THANKSOS_SCALE", "1.25")]);
    assert_eq!(resolve_scale(&one, || Some(2.0), || None, || None), 1.25);
    // Garbage env values fall through to the next source.
    let bad = env_of(&[("GPUI_X11_SCALE_FACTOR", "abc"), ("THANKSOS_SCALE_FACTOR", "0")]);
    assert_eq!(resolve_scale(&bad, || Some(1.75), || None, || None), 1.75);
}

#[test]
fn without_scale_json_xft_then_resource_manager_then_toolkits() {
    let none = env_of(&[]);
    // XSETTINGS 120 DPI (in 1024ths) -> 1.25x.
    assert_eq!(resolve_scale(&none, || None, || Some((1.0, 122880.0)), || None), 1.25);
    // Window scaling factor 2 with plain 96 DPI is a real 2x, not a stale default.
    assert_eq!(resolve_scale(&none, || None, || Some((2.0, 98304.0)), || None), 2.0);
    // Stale XSETTINGS 96 falls through to RESOURCE_MANAGER 144 DPI.
    assert_eq!(resolve_scale(&none, || None, || XSETTINGS_96, || Some(1.5)), 1.5);
    // Everything X says is default -> GDK, then QT.
    let gdk = env_of(&[("GDK_SCALE", "2"), ("QT_SCALE_FACTOR", "1.5")]);
    assert_eq!(resolve_scale(&gdk, || None, || XSETTINGS_96, || None), 2.0);
    let gdk_one = env_of(&[("GDK_SCALE", "1"), ("QT_SCREEN_SCALE_FACTORS", "HDMI-0=1.75")]);
    assert_eq!(resolve_scale(&gdk_one, || None, || XSETTINGS_96, || None), 1.75);
    let qt = env_of(&[("QT_SCALE_FACTOR", "1.5")]);
    assert_eq!(resolve_scale(&qt, || None, || None, || None), 1.5);
    assert_eq!(resolve_scale(&none, || None, || XSETTINGS_96, || None), 1.0);
}

#[test]
fn scale_json_is_read_from_xdg_config_home() {
    let _g = crate::theme::lock_theme_env_for_test();
    let dir = std::env::temp_dir().join(format!("thanksos-scale-json-{}", std::process::id()));
    let shell = dir.join("thanksos").join("shell");
    std::fs::create_dir_all(&shell).unwrap();
    std::fs::write(shell.join("scale.json"), br#"{"scale": 2.0}"#).unwrap();
    let prev = std::env::var_os("XDG_CONFIG_HOME");
    // Test-only env mutation, serialised by the crate's shared env lock.
    std::env::set_var("XDG_CONFIG_HOME", &dir);
    let got = read_shell_scale_json();
    match prev {
        Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
        None => std::env::remove_var("XDG_CONFIG_HOME"),
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(got, Some(2.0));
}

#[test]
fn scale_json_rejects_out_of_range_and_accepts_strings() {
    let dir = std::env::temp_dir().join(format!("thanksos-scale-json-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("scale.json");
    std::fs::write(&p, br#"{"scale": 9}"#).unwrap();
    assert_eq!(read_scale_json_at(&p), None);
    // Absurd values are ignored, never clamped to 400 %: with nothing else set that is 100 %.
    std::fs::write(&p, br#"{"scale": 99.0}"#).unwrap();
    assert_eq!(read_scale_json_at(&p), None);
    let none = |_: &str| -> Option<String> { None };
    assert_eq!(resolve_scale(&none, || read_scale_json_at(&p), || None, || None), 1.0);
    std::fs::write(&p, br#"{"scale": "1.5"}"#).unwrap();
    assert_eq!(read_scale_json_at(&p), Some(1.5));
    std::fs::write(&p, b"not json").unwrap();
    assert_eq!(read_scale_json_at(&p), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_draw_thanksos_logo_3x3_never_overflows_and_uses_sharp_corners() {
    let sentinel = (11, 22, 33);
    let px = |surf: &ShmSurface, x: i32, y: i32| -> (u8, u8, u8) {
        let idx = ((y as usize) * (surf.width() as usize) + (x as usize)) * 4;
        let buf = surf.pixels();
        (buf[idx + 2], buf[idx + 1], buf[idx])
    };

    for size_px in [18, 22, 28, 48] {
        let mut surf = ShmSurface::new_offscreen(100, 100);
        surf.clear(sentinel);
        let ox = 20;
        let oy = 20;
        surf.draw_thanksos_logo_3x3(ox, oy, size_px);

        let mut blue_count = 0usize;
        let mut yellow_count = 0usize;
        for py in 0..100 {
            for px_i in 0..100 {
                let c = px(&surf, px_i, py);
                let inside = px_i >= ox
                    && px_i < ox + size_px
                    && py >= oy
                    && py < oy + size_px;
                if !inside {
                    assert_eq!(
                        c, sentinel,
                        "logo size={size_px} overflowed at ({px_i},{py})"
                    );
                } else if c == THANKSOS_LOGO_BLUE {
                    blue_count += 1;
                } else if c == THANKSOS_LOGO_YELLOW {
                    yellow_count += 1;
                } else {
                    assert_eq!(
                        c, sentinel,
                        "logo size={size_px} has anti-aliased/unexpected pixel {c:?} at ({px_i},{py})"
                    );
                }
            }
        }
        // Exact 8:1 outer-blue to center-yellow area ratio proves strict 90-degree sharp squares
        assert!(yellow_count > 0, "size={size_px} missing center yellow square");
        assert_eq!(
            blue_count,
            yellow_count * 8,
            "size={size_px} expected 8x blue area vs yellow"
        );
    }
}

#[test]
fn test_shm_present_sync_60_frames_zero_corruption() {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut xvfb = None;
    let mut disp = String::new();
    for d in 160..195 {
        if !Path::new(&format!("/tmp/.X{d}-lock")).exists()
            && !Path::new(&format!("/tmp/.X11-unix/X{d}")).exists()
        {
            if let Ok(mut ch) = Command::new("Xvfb")
                .args([&format!(":{d}"), "-screen", "0", "800x600x24", "-noreset"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let dl = Instant::now() + Duration::from_secs(3);
                let mut ok = false;
                while Instant::now() < dl {
                    if Path::new(&format!("/tmp/.X11-unix/X{d}")).exists() {
                        ok = true;
                        break;
                    }
                    if ch.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                if ok {
                    disp = format!(":{d}");
                    xvfb = Some(ch);
                    break;
                }
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }
    let Some(mut ch) = xvfb else {
        return;
    };

    let res = std::panic::catch_unwind(|| {
        let (conn, screen_num) = RustConnection::connect(Some(&disp)).unwrap();
        let depth = conn.setup().roots[screen_num].root_depth;
        let (win, gc) = create_popup_window(
            &conn,
            screen_num,
            0,
            0,
            320,
            240,
            EventMask::EXPOSURE,
        )
        .unwrap();
        let attrs = conn.get_window_attributes(win).unwrap().reply().unwrap();
        assert!(attrs.override_redirect);
        assert!(attrs.save_under);
        conn.map_window(win).unwrap();
        conn.sync().unwrap();

        let mut surf = ShmSurface::new(&conn);
        surf.ensure_size(&conn, 320, 240);
        for frame in 0u8..60 {
            // Deliberately flash white first then overwrite with target color:
            // if present() raced with next frame's clear(), Xorg would read white!
            surf.clear((255, 255, 255));
            let target = (20 + frame, 80, 180 - frame);
            surf.fill_rect(0, 0, 320, 240, target);
            surf.present(&conn, win, gc, depth).unwrap();
        }
        // Immediately mutate SHM after last present() and verify the window STILL holds frame 59!
        surf.clear((255, 255, 255));
        let img = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 160, 120, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        let (b, g, r) = (img.data[0], img.data[1], img.data[2]);
        assert_eq!(
            (r, g, b),
            (20 + 59, 80, 180 - 59),
            "SHM present raced with subsequent clear()!"
        );

        // Verify single-buffered present_rect auto-marks pending_sync and sync_if_pending clears it.
        surf.clear((12, 99, 210));
        surf.present_rect(&conn, win, gc, depth, 10, 10, 64, 64)
            .unwrap();
        if surf.uses_shm() {
            assert!(surf.needs_sync());
            assert!(surf.sync_if_pending(&conn).unwrap());
            assert!(!surf.needs_sync());
            assert!(!surf.sync_if_pending(&conn).unwrap());
        }

        // Verify enable_double_buffer() works cleanly on an already-allocated surface.
        surf.enable_double_buffer(&conn);
        assert!(surf.is_double_buffered());
        assert!(surf.is_allocated());

        // Verify ping-pong double-buffered mode: mutating the swapped backbuffer right after
        // present()+swap_buffers() without any post-present conn.sync() never tears frame 59!
        let mut dbl = ShmSurface::new_double_buffered(&conn);
        dbl.ensure_size(&conn, 320, 240);
        for frame in 0u8..60 {
            dbl.sync_before_draw(&conn).unwrap();
            dbl.clear((255, 255, 255));
            let target = (40 + frame, 110, 200 - frame);
            dbl.fill_rect(0, 0, 320, 240, target);
            dbl.present(&conn, win, gc, depth).unwrap();
            if dbl.uses_shm() {
                assert!(dbl.needs_sync());
            }
            dbl.swap_buffers();
        }
        // Expose repair via present_rect right after swap_buffers() reads the front buffer
        // (Frame 59), not the stale previous backbuffer!
        dbl.present_rect(&conn, win, gc, depth, 0, 0, 320, 240)
            .unwrap();
        let _ = conn.flush();
        // Mutate the newly active backbuffer immediately with zero sync: front buffer is intact!
        dbl.clear((255, 255, 255));
        let img2 = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 160, 120, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            (img2.data[2], img2.data[1], img2.data[0]),
            (40 + 59, 110, 200 - 59),
            "Double-buffered ping-pong SHM raced with backbuffer clear!"
        );
        dbl.sync_if_pending(&conn).unwrap();
        assert!(!dbl.needs_sync());
        dbl.release(&conn);
        surf.release(&conn);
    });

    unsafe {
        libc::kill(ch.id() as libc::pid_t, libc::SIGTERM);
    }
    let _ = ch.wait();
    if let Err(e) = res {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn test_popup_window_aux_enables_save_under_and_override_redirect() {
    let mask = EventMask::EXPOSURE | EventMask::POINTER_MOTION | EventMask::BUTTON_PRESS;
    let aux = popup_window_aux(mask);
    assert_eq!(aux.override_redirect, Some(1));
    assert_eq!(aux.save_under, Some(1));
    assert_eq!(aux.background_pixmap, Some(BackPixmap::NONE.into()));
    assert_eq!(aux.bit_gravity, Some(Gravity::NORTH_WEST));
    assert_eq!(aux.event_mask, Some(mask));
}

#[test]
fn test_shm_surface_double_buffer_offscreen_swap_and_isolation() {
    let mut surf = ShmSurface::new_offscreen(16, 16);
    assert!(!surf.is_double_buffered());
    assert!(!surf.uses_shm());
    assert!(surf.is_allocated());
    assert_eq!(surf.active_buffer_index(), 0);
    assert_eq!(surf.front_buffer_index(), 0);
    assert!(!surf.needs_sync());

    // Single-buffered swap_buffers is a safe no-op.
    surf.clear((10, 20, 30));
    surf.swap_buffers();
    assert_eq!(surf.active_buffer_index(), 0);
    assert_eq!(&surf.pixels()[0..4], &[30, 20, 10, 255]);

    // Enabling double buffering allocates the second buffer cleanly without altering slot 0.
    surf.enable_double_buffer_offscreen();
    assert!(surf.is_double_buffered());
    assert!(surf.is_allocated());
    assert_eq!(surf.active_buffer_index(), 0);
    assert_eq!(&surf.pixels()[0..4], &[30, 20, 10, 255]);

    // Idempotent re-enable keeps both buffers intact.
    surf.enable_double_buffer_offscreen();
    assert_eq!(&surf.pixels()[0..4], &[30, 20, 10, 255]);

    // Swap to buffer 1 and paint a distinct color; buffer 0 must remain untouched.
    surf.swap_buffers();
    assert_eq!(surf.active_buffer_index(), 1);
    surf.clear((99, 88, 77));
    assert_eq!(&surf.pixels()[0..4], &[77, 88, 99, 255]);

    surf.swap_buffers();
    assert_eq!(surf.active_buffer_index(), 0);
    assert_eq!(&surf.pixels()[0..4], &[30, 20, 10, 255]);

    // Constructor directly in double-buffered offscreen mode also allocates both slots cleanly.
    let mut dbl = ShmSurface::new_double_buffered_offscreen(8, 8);
    assert!(dbl.is_double_buffered());
    assert!(dbl.is_allocated());
    dbl.clear((1, 2, 3));
    dbl.swap_buffers();
    assert_eq!(&dbl.pixels()[0..4], &[0, 0, 0, 0]);
    dbl.clear((4, 5, 6));
    dbl.swap_buffers();
    assert_eq!(&dbl.pixels()[0..4], &[3, 2, 1, 255]);
}

#[test]
fn test_shm_surface_pending_sync_and_expose_slot_state_transitions() {
    let mut surf = ShmSurface::new_double_buffered_offscreen(32, 32);
    assert!(!surf.needs_sync());
    assert!(!surf.needs_draw_sync());
    assert_eq!(surf.rect_source_slot_index(), 0);

    // Simulate Frame 0 draw -> present on slot 0 -> swap to slot 1.
    surf.clear((12, 34, 56));
    assert_eq!(surf.rect_source_slot_index(), 0);
    surf.slots[0].pending_sync.store(true, Ordering::Release);
    surf.front_idx.set(0);
    surf.back_dirty.set(false);
    assert!(surf.needs_sync());
    assert!(surf.needs_draw_sync());

    surf.swap_buffers();
    assert_eq!(surf.active_buffer_index(), 1);
    assert_eq!(surf.front_buffer_index(), 0);
    // After swap before drawing, Expose repairs MUST read from front buffer (slot 0), not stale slot 1!
    assert_eq!(surf.rect_source_slot_index(), 0);
    // Active draw buffer (slot 1) is idle, so sync_before_draw skips stalling even while slot 0 is pending!
    assert!(surf.needs_sync());
    assert!(!surf.needs_draw_sync());

    // Simulate Frame 1 drawing into slot 1: dirty-rect present_rect now reads slot 1!
    surf.fill_rect(0, 0, 10, 10, (70, 80, 90));
    assert_eq!(surf.rect_source_slot_index(), 1);
    surf.slots[1].pending_sync.store(true, Ordering::Release);
    surf.front_idx.set(1);
    surf.back_dirty.set(false);

    // Swap back to slot 0: now BOTH needs_sync() and needs_draw_sync() are true (slot 0 was pending!).
    surf.swap_buffers();
    assert_eq!(surf.active_buffer_index(), 0);
    assert_eq!(surf.rect_source_slot_index(), 1);
    assert!(surf.needs_sync());
    assert!(surf.needs_draw_sync());

    // Sync barrier clears both slots cleanly.
    surf.clear_all_pending_sync();
    assert!(!surf.needs_sync());
    assert!(!surf.needs_draw_sync());
}

#[test]
fn test_shm_surface_unrendered_flag_lifecycle_offscreen() {
    let mut surf = ShmSurface::new_offscreen(16, 16);
    assert!(surf.is_unrendered());

    surf.clear((10, 20, 30));
    assert!(!surf.is_unrendered());

    let mut surf_px = ShmSurface::new_offscreen(16, 16);
    assert!(surf_px.is_unrendered());
    surf_px.pixels_mut()[0..4].copy_from_slice(&[1, 2, 3, 255]);
    assert!(!surf_px.is_unrendered());

    let mut surf_rect = ShmSurface::new_offscreen(16, 16);
    assert!(surf_rect.is_unrendered());
    surf_rect.fill_rect(0, 0, 4, 4, (50, 60, 70));
    assert!(!surf_rect.is_unrendered());

    // Double-buffered slots track unrendered independently until each slot is painted.
    let mut dbl = ShmSurface::new_double_buffered_offscreen(16, 16);
    assert!(dbl.is_unrendered());
    dbl.clear((1, 2, 3));
    assert!(!dbl.is_unrendered());
    dbl.swap_buffers();
    assert!(dbl.is_unrendered());
    dbl.fill_rect(0, 0, 2, 2, (4, 5, 6));
    assert!(!dbl.is_unrendered());
    dbl.swap_buffers();
    assert!(!dbl.is_unrendered());
}

#[test]
fn test_shm_surface_unrendered_resize_skips_black_blit() {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut xvfb = None;
    let mut disp = String::new();
    for d in 200..240 {
        if !Path::new(&format!("/tmp/.X{d}-lock")).exists()
            && !Path::new(&format!("/tmp/.X11-unix/X{d}")).exists()
        {
            if let Ok(mut ch) = Command::new("Xvfb")
                .args([&format!(":{d}"), "-screen", "0", "800x600x24", "-noreset"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let dl = Instant::now() + Duration::from_secs(3);
                let mut ok = false;
                while Instant::now() < dl {
                    if Path::new(&format!("/tmp/.X11-unix/X{d}")).exists() {
                        ok = true;
                        break;
                    }
                    if ch.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                if ok {
                    disp = format!(":{d}");
                    xvfb = Some(ch);
                    break;
                }
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }
    let Some(mut ch) = xvfb else {
        return;
    };

    let res = std::panic::catch_unwind(|| {
        let (conn, screen_num) = RustConnection::connect(Some(&disp)).unwrap();
        let depth = conn.setup().roots[screen_num].root_depth;
        let (win, gc) = create_popup_window(
            &conn,
            screen_num,
            0,
            0,
            240,
            180,
            EventMask::EXPOSURE,
        )
        .unwrap();
        conn.map_window(win).unwrap();
        conn.sync().unwrap();

        // 1. ensure_size marks a freshly allocated surface as unrendered.
        let mut surf = ShmSurface::new(&conn);
        surf.ensure_size(&conn, 160, 120);
        assert!(surf.is_unrendered());

        // 2. clear() marks it rendered, and present() blits the color normally.
        surf.clear((123, 45, 67));
        assert!(!surf.is_unrendered());
        surf.present(&conn, win, gc, depth).unwrap();
        let img = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 40, 40, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!((img.data[2], img.data[1], img.data[0]), (123, 45, 67));

        // 3. ensure_size with the SAME (w, h) preserves rendered state.
        surf.ensure_size(&conn, 160, 120);
        assert!(!surf.is_unrendered());

        // 4. ensure_size with a NEW (w, h) marks it unrendered and prevents Expose present()
        //    from blitting a zeroed black frame before the next paint!
        surf.ensure_size(&conn, 200, 150);
        assert!(surf.is_unrendered());
        surf.present(&conn, win, gc, depth).unwrap();
        surf.present_rect(&conn, win, gc, depth, 0, 0, 200, 150)
            .unwrap();
        conn.sync().unwrap();
        let img_after = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 40, 40, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            (img_after.data[2], img_after.data[1], img_after.data[0]),
            (123, 45, 67),
            "present() after resize blitted an unrendered black frame!"
        );

        // 5. pixels_mut() and fill_rect() clear unrendered and re-enable blitting.
        surf.pixels_mut()[0..4].copy_from_slice(&[1, 2, 3, 255]);
        assert!(!surf.is_unrendered());
        surf.ensure_size(&conn, 220, 160);
        assert!(surf.is_unrendered());
        surf.fill_rect(0, 0, 220, 160, (11, 22, 33));
        assert!(!surf.is_unrendered());
        surf.present(&conn, win, gc, depth).unwrap();
        let img_repainted = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 40, 40, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            (img_repainted.data[2], img_repainted.data[1], img_repainted.data[0]),
            (11, 22, 33)
        );

        // 6. Double-buffered present_and_swap skips unrendered buffer without swapping or blitting black.
        let mut dbl = ShmSurface::new_double_buffered(&conn);
        dbl.ensure_size(&conn, 200, 150);
        assert!(dbl.is_unrendered());
        dbl.present_and_swap(&conn, win, gc, depth).unwrap();
        assert_eq!(dbl.active_buffer_index(), 0);
        assert!(dbl.is_unrendered());
        conn.sync().unwrap();
        let img_dbl_skip = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 40, 40, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            (img_dbl_skip.data[2], img_dbl_skip.data[1], img_dbl_skip.data[0]),
            (11, 22, 33),
            "present_and_swap() blitted an unrendered black frame!"
        );
        dbl.clear((90, 100, 110));
        assert!(!dbl.is_unrendered());
        dbl.present_and_swap(&conn, win, gc, depth).unwrap();
        assert_eq!(dbl.active_buffer_index(), 1);
        assert!(dbl.is_unrendered());
        dbl.sync_if_pending(&conn).unwrap();
        let img_dbl_drawn = conn
            .get_image(ImageFormat::Z_PIXMAP, win, 40, 40, 1, 1, !0u32)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            (img_dbl_drawn.data[2], img_dbl_drawn.data[1], img_dbl_drawn.data[0]),
            (90, 100, 110)
        );

        dbl.release(&conn);
        surf.release(&conn);
    });

    unsafe {
        libc::kill(ch.id() as libc::pid_t, libc::SIGTERM);
    }
    let _ = ch.wait();
    if let Err(e) = res {
        std::panic::resume_unwind(e);
    }
}
