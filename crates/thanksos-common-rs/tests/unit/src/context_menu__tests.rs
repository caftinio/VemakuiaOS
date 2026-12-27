// Tests moved from src/context_menu.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_trailing_release_detection() {
    use x11rb::protocol::xproto::{ButtonPressEvent, ButtonReleaseEvent};
    let rel1 = Event::ButtonRelease(ButtonReleaseEvent { detail: 1, ..Default::default() });
    let rel3 = Event::ButtonRelease(ButtonReleaseEvent { detail: 3, ..Default::default() });
    let press1 = Event::ButtonPress(ButtonPressEvent { detail: 1, ..Default::default() });
    assert!(is_release_of(&rel1, 1));
    assert!(!is_release_of(&rel3, 1), "other button's release is not the trailing one");
    assert!(!is_release_of(&press1, 1), "a press is never the trailing release");
    assert!(is_release_of(&rel3, 3));
}

const LATE: Duration = Duration::from_millis(500);
const EARLY: Duration = Duration::from_millis(30);

#[test]
fn test_press_on_action_arms_without_activating() {
    let mut c = MenuClickState::new();
    assert_eq!(c.on_press(1, MenuHit::Action), MenuClickStep::Stay);
    assert_eq!(c.armed_button(), Some(1));
}

#[test]
fn test_release_on_action_activates() {
    let mut c = MenuClickState::new();
    c.on_press(1, MenuHit::Action);
    assert_eq!(c.on_release(1, MenuHit::Action, LATE), MenuClickStep::Activate);
    assert_eq!(c.armed_button(), None);
}

#[test]
fn test_press_on_action_drag_off_release_does_not_activate() {
    let mut c = MenuClickState::new();
    c.on_press(1, MenuHit::Action);
    c.on_motion(MenuHit::Inert, true, (0, 40), LATE);
    assert_eq!(c.on_release(1, MenuHit::Inert, LATE), MenuClickStep::Stay, "separator / disabled: stay open");
    c.on_press(1, MenuHit::Action);
    assert_eq!(c.on_release(1, MenuHit::Outside, LATE), MenuClickStep::Dismiss, "released outside: close, no pick");
    c.on_press(1, MenuHit::Action);
    assert_eq!(c.on_release(1, MenuHit::Submenu, LATE), MenuClickStep::Stay);
}

#[test]
fn test_press_outside_dismisses() {
    let mut c = MenuClickState::new();
    assert_eq!(c.on_press(1, MenuHit::Outside), MenuClickStep::Dismiss);
    assert_eq!(c.on_press(3, MenuHit::Outside), MenuClickStep::Dismiss);
}

#[test]
fn test_press_on_inert_or_submenu_stays_unarmed() {
    let mut c = MenuClickState::new();
    assert_eq!(c.on_press(1, MenuHit::Inert), MenuClickStep::Stay);
    assert_eq!(c.armed_button(), None);
    assert_eq!(c.on_press(1, MenuHit::Submenu), MenuClickStep::Stay);
    assert_eq!(c.armed_button(), None);
    assert_eq!(c.on_release(1, MenuHit::Submenu, LATE), MenuClickStep::Stay);
}

#[test]
fn test_opening_click_release_keeps_menu_open() {
    // Menubar title / right-click: the opening press's release arrives unarmed.
    let mut c = MenuClickState::new();
    assert_eq!(c.on_release(1, MenuHit::Outside, EARLY), MenuClickStep::Stay);
    assert_eq!(c.on_release(3, MenuHit::Outside, LATE), MenuClickStep::Stay, "held without dragging: stay");
    // Right-click menu opens under the pointer: a release on the first row without a drag stays.
    assert_eq!(c.on_release(3, MenuHit::Action, EARLY), MenuClickStep::Stay);
    assert_eq!(c.on_release(3, MenuHit::Action, LATE), MenuClickStep::Stay);
    // Plain motion without a held button is hover, not a drag.
    c.on_motion(MenuHit::Action, false, (400, 400), LATE);
    assert_eq!(c.on_release(1, MenuHit::Action, LATE), MenuClickStep::Stay);
}

#[test]
fn test_opening_drag_release_never_activates_without_fresh_press() {
    // Right-clicking and dragging onto a row (e.g. `Open`) then releasing MUST NOT activate!
    let mut c = MenuClickState::opened_at(100, 100, 1.0);
    c.on_motion(MenuHit::Action, true, (100, 140), LATE);
    assert_eq!(c.on_release(3, MenuHit::Action, LATE), MenuClickStep::Stay);
    assert_eq!(c.on_release(1, MenuHit::Action, LATE), MenuClickStep::Stay);
    // Dragging onto a row then outside while still holding the opening click also keeps menu open.
    c.on_motion(MenuHit::Action, true, (100, 140), LATE);
    assert_eq!(c.on_release(1, MenuHit::Outside, LATE), MenuClickStep::Stay);
    // Only a fresh Mouse-Down -> Mouse-Up on a row activates!
    assert_eq!(c.on_press(1, MenuHit::Action), MenuClickStep::Stay);
    assert_eq!(c.on_release(1, MenuHit::Action, LATE), MenuClickStep::Activate);
}

/// Right-click on a bottom taskbar: the menu opens upward with its last row
/// (`Taskbar settings`) right under the pointer at root (1200, 2150).
const TASKBAR_CLICK: (i32, i32) = (1200, 2150);
const fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

#[test]
fn test_taskbar_right_click_jitter_release_never_activates() {
    let (x, y) = TASKBAR_CLICK;
    for jitter in [(1, 0), (0, -1), (2, 1), (-3, 3), (3, -2)] {
        let mut c = MenuClickState::opened_at(x, y, 1.0);
        c.on_motion(MenuHit::Action, true, (x + jitter.0, y + jitter.1), ms(50));
        let step = c.on_release(3, MenuHit::Action, ms(80));
        assert_eq!(step, MenuClickStep::Stay, "jitter {jitter:?}: the opening right-click's release");
        // The menu stays open; a clean left click on the row then picks it.
        assert_eq!(c.on_press(1, MenuHit::Action), MenuClickStep::Stay);
        assert_eq!(c.on_release(1, MenuHit::Action, ms(600)), MenuClickStep::Activate);
    }
}

#[test]
fn test_right_click_held_long_with_jitter_still_never_activates() {
    // A slow right-click (held past the guard) that only jitters is still not a drag.
    let (x, y) = TASKBAR_CLICK;
    for scale in [1.0, 1.5, 2.0] {
        let mut c = MenuClickState::opened_at(x, y, scale);
        for (t, d) in [(40, 1), (120, 3), (200, -4), (300, 9)] {
            c.on_motion(MenuHit::Action, true, (x + d, y - d.abs()), ms(t));
        }
        assert_eq!(c.on_release(3, MenuHit::Action, ms(350)), MenuClickStep::Stay, "scale {scale}");
        assert_eq!(c.on_release(3, MenuHit::Outside, ms(400)), MenuClickStep::Stay, "scale {scale}");
    }
    // The threshold scales: 12 px is a drag at 1x but jitter at 2x (20 px threshold).
    let mut hi = MenuClickState::opened_at(x, y, 2.0);
    hi.on_motion(MenuHit::Action, true, (x, y - 12), ms(300));
    assert_eq!(hi.on_release(3, MenuHit::Action, ms(350)), MenuClickStep::Stay);
}

#[test]
fn test_deliberate_opening_drag_onto_row_still_requires_fresh_click() {
    let (x, y) = TASKBAR_CLICK;
    let mut c = MenuClickState::opened_at(x, y, 1.0);
    c.on_motion(MenuHit::Action, true, (x + 1, y), ms(50));
    c.on_motion(MenuHit::Action, true, (x + 2, y - 40), ms(260));
    assert_eq!(c.on_release(3, MenuHit::Action, ms(300)), MenuClickStep::Stay);
    // A genuine press-then-release on the row activates it.
    assert_eq!(c.on_press(1, MenuHit::Action), MenuClickStep::Stay);
    assert_eq!(c.on_release(1, MenuHit::Action, ms(400)), MenuClickStep::Activate);
}

#[test]
fn test_other_button_release_does_not_fire_armed_item() {
    let mut c = MenuClickState::new();
    c.on_press(1, MenuHit::Action);
    assert_eq!(c.on_release(3, MenuHit::Action, LATE), MenuClickStep::Stay);
    assert_eq!(c.on_release(1, MenuHit::Action, LATE), MenuClickStep::Activate);
}

#[test]
fn test_classify_menu_point() {
    let items = vec![
        MenuItem::action("save_as", "Save As..."),
        MenuItem::Separator,
        MenuItem::submenu("More", vec![MenuItem::action("inner", "Inner")]),
        MenuItem::action("off", "Off").with_enabled(false),
    ];
    let row = |y: i32, h: i32| (y, h);
    let geom = MenuGeometry { width: 100, height: 80, row_rects: vec![row(2, 20), row(22, 6), row(28, 20), row(48, 20)] };
    let sub_items = vec![MenuItem::action("inner", "Inner")];
    let sgeom = MenuGeometry { width: 50, height: 24, row_rects: vec![row(2, 20)] };
    let (mx, my) = (10, 10);
    let c = |rx, ry, sub: SubView<'_>| classify_menu_point(&items, &geom, mx, my, sub, rx, ry);
    assert_eq!(c(20, 15, None), (MenuHit::Action, Some("save_as".into()), Some(0)));
    assert_eq!(c(20, 34, None), (MenuHit::Inert, None, Some(1)));
    assert_eq!(c(20, 40, None), (MenuHit::Submenu, None, Some(2)));
    assert_eq!(c(20, 60, None), (MenuHit::Inert, None, Some(3)));
    assert_eq!(c(5, 5, None).0, MenuHit::Outside);
    let sv: SubView<'_> = Some((sub_items.as_slice(), &sgeom, 108, 38));
    assert_eq!(c(120, 45, sv), (MenuHit::Action, Some("inner".into()), None));
    assert_eq!(c(120, 61, sv), (MenuHit::Inert, None, None));
}

fn pipe() -> (i32, i32) {
    let mut fds = [0i32; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    (fds[0], fds[1])
}

#[test]
fn test_tick_fires_on_poll_timeout() {
    let (r, w) = pipe();
    let mut ticker = PopupTicker::new(Some(Duration::from_millis(16)), Instant::now());
    let mut ticks = 0;
    let t0 = Instant::now();
    while ticks < 3 && t0.elapsed() < Duration::from_secs(2) {
        // Nothing is ever written: every wake-up is a poll timeout.
        assert!(!poll_fd_then_tick(r, &mut ticker, None, || ticks += 1));
    }
    assert_eq!(ticks, 3);
    assert!(t0.elapsed() >= Duration::from_millis(45), "ticks keep their 16 ms pace");
    unsafe {
        libc::close(r);
        libc::close(w);
    }
}

#[test]
fn test_readable_fd_wakes_without_early_tick() {
    let (r, w) = pipe();
    assert_eq!(unsafe { libc::write(w, b"x".as_ptr().cast(), 1) }, 1);
    let mut ticker = PopupTicker::new(Some(Duration::from_millis(500)), Instant::now());
    let mut ticked = false;
    assert!(poll_fd_then_tick(r, &mut ticker, None, || ticked = true));
    assert!(!ticked, "an event is not a tick");
    unsafe {
        libc::close(r);
        libc::close(w);
    }
}

#[test]
fn test_ticker_wait_and_no_tick_mode() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let t = PopupTicker::new(Some(ms(16)), t0);
    assert_eq!(t.wait(t0, None), ms(16));
    assert_eq!(t.wait(t0 + ms(10), None), ms(6));
    assert_eq!(t.wait(t0 + ms(20), None), Duration::ZERO, "overdue tick: no sleep");
    assert_eq!(t.wait(t0, Some(t0 + ms(5))), ms(5), "deadline wins");
    // Nanosecond waits: a 540 Hz frame is not rounded to a whole millisecond.
    let fast = PopupTicker::new(Some(Duration::from_nanos(1_851_852)), t0);
    assert_eq!(fast.wait(t0 + Duration::from_nanos(500_000), None), Duration::from_nanos(1_351_852));
    // Default ticks stay 100 ms; no ticks still wakes for max_wait checks.
    let d = PopupTicker::new(Some(POPUP_TICK_DEFAULT), t0);
    assert_eq!(d.wait(t0, None), ms(100));
    let mut off = PopupTicker::new(None, t0);
    assert_eq!(off.wait(t0, None), ms(100));
    assert!(!off.fire_if_due(t0 + Duration::from_secs(5), || panic!("no ticks without interval")));
    // Silly intervals are clamped instead of spinning: 1 ms (1 kHz) .. 1 s.
    assert_eq!(POPUP_MIN_TICK, ms(1));
    for garbage in [Duration::ZERO, Duration::from_nanos(1), Duration::from_micros(10), Duration::from_nanos(250_000), Duration::from_nanos(999_999)] {
        assert_eq!(PopupTicker::new(Some(garbage), t0).interval(), Some(POPUP_MIN_TICK), "{garbage:?}");
    }
    assert_eq!(PopupTicker::new(Some(ms(1)), t0).interval(), Some(ms(1)), "1000 Hz ticks are kept");
    assert_eq!(PopupTicker::new(Some(Duration::from_secs(9)), t0).interval(), Some(Duration::from_secs(1)));
    // A garbage interval cannot fire faster than the floor.
    let mut spin = PopupTicker::new(Some(Duration::from_nanos(10)), t0);
    let mut n = 0;
    for k in 0..1000u64 {
        spin.fire_if_due(t0 + Duration::from_micros(k), || n += 1);
    }
    assert!(n <= 1, "{n} ticks in 1 ms");
}

#[test]
fn test_ticker_schedule_does_not_drift() {
    let t0 = Instant::now();
    let iv = Duration::from_nanos(1_851_852);
    let mut t = PopupTicker::new(Some(iv), t0);
    let mut fired = 0u32;
    // Every wake-up lands 40 µs late; the schedule still advances by whole intervals.
    for k in 1..=1000u32 {
        let now = t0 + iv * k + Duration::from_micros(40);
        assert!(t.fire_if_due(now, || fired += 1), "tick {k}");
    }
    assert_eq!(fired, 1000);
    assert_eq!(t.last, t0 + iv * 1000, "no accumulated wake-up lateness");
    // A stall of more than two intervals restarts from now instead of bursting catch-up ticks.
    let stalled = t0 + iv * 1000 + iv * 5;
    assert!(t.fire_if_due(stalled, || {}));
    assert_eq!(t.last, stalled);
    assert!(!t.fire_if_due(stalled + iv / 2, || panic!("no burst after a stall")));
}

#[test]
fn test_menu_builder_and_selectability() {
    let items = [
        MenuItem::action("open", "Open").with_shortcut("Enter"),
        MenuItem::Separator,
        MenuItem::submenu("View", vec![MenuItem::action("details", "Details").with_mark(MenuMark::Radio)]),
        MenuItem::action("del", "Delete").with_danger().with_enabled(false),
    ];
    assert!(items[0].is_selectable());
    assert!(!items[1].is_selectable());
    assert!(items[2].is_selectable());
    assert!(!items[3].is_selectable());
}

#[test]
fn test_context_menu_live_glass_hybrid_refresh_preserves_occlusion_and_zero_seam() {
    let dir = std::env::temp_dir().join(format!("thanksos-ctx-glass-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let shm_path = dir.join("desktop-live.shm");

    let (scr_w, scr_h) = (640u32, 480u32);
    let frame_a = vec![24u8; (scr_w as usize) * (scr_h as usize) * 4];
    let mut frame_b = vec![0u8; (scr_w as usize) * (scr_h as usize) * 4];
    for px in frame_b.as_chunks_mut::<4>().0 {
        px[0] = 210; // B
        px[1] = 235; // G
        px[2] = 16;  // R
        px[3] = 255;
    }

    let scale = 2.0f32;
    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = IconLoader::new();
    let items = vec![
        MenuItem::action("open", "Open"),
        MenuItem::Separator,
        MenuItem::action("props", "Properties"),
    ];
    let geom = measure_menu(&items, &mut text, scale);
    let pad = glass::shadow_pad_px(scale, true, true);
    let pr = glass::compute_padded_window_rect(120, 120, geom.width, geom.height, scr_w as i32, scr_h as i32, pad);

    // Initial capture: left half Frame A desktop, right half opaque white window.
    let split_lx = (pr.win_w / 2) as i32;
    let mut init_bgra = vec![0u8; (pr.win_w as usize) * (pr.win_h as usize) * 4];
    for y in 0..pr.win_h as i32 {
        for x in 0..pr.win_w as i32 {
            let o = ((y as usize) * (pr.win_w as usize) + (x as usize)) * 4;
            if x < split_lx {
                init_bgra[o..o + 4].copy_from_slice(&[24, 24, 24, 255]);
            } else {
                init_bgra[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    let cap = glass::BackdropCapture {
        width: pr.win_w,
        height: pr.win_h,
        bgra: init_bgra,
    };
    let cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: glass::GlassStrength::Balanced,
        glass_live_wallpaper: glass::GlassLiveMode::Live144Hz,
    };
    let corner_r = glass::popup_corner_radius(true, geom.width as i32, geom.height as i32, scale);

    let mut live_pub = glass::DesktopLivePublisher::at_path(shm_path.clone());
    live_pub.publish(&frame_a, scr_w, scr_h, glass::DESKTOP_LIVE_FLAG_LIVE).unwrap();

    let mut cache = glass::PopupGlassCache::new();
    assert!(cache.prepare_card_with_context(
        &cap,
        pr.win_x,
        pr.win_y,
        pr.card_ox,
        pr.card_oy,
        geom.width,
        geom.height,
        corner_r,
        scale,
        false,
        cfg,
        true,
        vec![[split_lx, 0, pr.win_w as i32, pr.win_h as i32]],
    ));
    cache.set_live_shm_path(shm_path);

    live_pub.publish(&frame_b, scr_w, scr_h, glass::DESKTOP_LIVE_FLAG_LIVE).unwrap();
    assert!(cache.refresh_from_live_shm(cfg));

    let mut surf = ShmSurface::new_offscreen(pr.win_w, pr.win_h);
    render_menu_into_glass_cache(
        &mut surf,
        &mut text,
        &mut icons,
        &items,
        &geom,
        Some(0),
        scale,
        Some(false),
        Some(&cache),
    );

    let px_at = |x: u32, y: u32| -> (u8, u8, u8) {
        let o = ((y * pr.win_w + x) * 4) as usize;
        let p = surf.pixels();
        (p[o + 2], p[o + 1], p[o])
    };
    assert_eq!(px_at(2, 0), (16, 235, 210), "left outer shadow_pad perimeter must match Frame B to 0 LSB");
    assert_eq!(px_at(pr.win_w - 2, 0), (255, 255, 255), "right outer shadow_pad perimeter over occluded window must stay pure white");

    live_pub.cleanup();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_submenu_glass_zero_parent_overlap_and_zero_ghost_switch_on_xvfb() {
    use std::process::{Child, Command, Stdio};
    use x11rb::protocol::xproto::{CreateGCAux, CreateWindowAux, ImageFormat, StackMode, WindowClass};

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

    let scale = 2.0f32;
    let shadow_pad = glass::shadow_pad_px(scale, true, true);
    let mut text = TextEngine::new(None).expect("TextEngine");
    let items = vec![
        MenuItem::submenu("Taskbar size", vec![MenuItem::action("s", "Small"), MenuItem::action("m", "Medium")]),
        MenuItem::submenu("Icon position", vec![MenuItem::action("c", "Centered"), MenuItem::action("l", "Left"), MenuItem::action("r", "Right")]),
    ];
    let geom = measure_menu(&items, &mut text, scale);
    let mx = 200i32;
    let my = 160i32;

    // 1. Check submenu geometry on BOTH right and left sides: padded window NEVER overlaps parent card!
    let sg0 = measure_menu(
        match &items[0] {
            MenuItem::Submenu { items: s, .. } => s,
            _ => unreachable!(),
        },
        &mut text,
        scale,
    );
    let (sx_r, _, pr_r) = compute_submenu_window_rect(
        mx,
        my,
        geom.width,
        geom.row_rects[0].0,
        sg0.width,
        sg0.height,
        scr_w as i32,
        scr_h as i32,
        scale,
        shadow_pad,
        true,
    );
    assert!(
        pr_r.win_x >= mx + geom.width as i32,
        "right-side submenu padded win_x={} must never overlap parent right edge {}",
        pr_r.win_x,
        mx + geom.width as i32
    );
    assert!(sx_r > mx + geom.width as i32, "right-side submenu card must start past parent right edge with gap");

    let right_edge_mx = scr_w as i32 - geom.width as i32 - 20;
    let (sx_l, _, pr_l) = compute_submenu_window_rect(
        right_edge_mx,
        my,
        geom.width,
        geom.row_rects[0].0,
        sg0.width,
        sg0.height,
        scr_w as i32,
        scr_h as i32,
        scale,
        shadow_pad,
        true,
    );
    assert!(
        pr_l.win_x + pr_l.win_w as i32 <= right_edge_mx,
        "left-side submenu padded right edge {} must never overlap parent left edge {}",
        pr_l.win_x + pr_l.win_w as i32,
        right_edge_mx
    );
    assert!(sx_l + sg0.width as i32 <= right_edge_mx);

    // 2. Paint a clean white background window (simulating Chrome) behind the submenu zone.
    let bg_win = conn.generate_id().unwrap();
    let bg_gc = conn.generate_id().unwrap();
    conn.create_window(
        depth,
        bg_win,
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
    conn.create_gc(bg_gc, bg_win, &CreateGCAux::new().graphics_exposures(0))
        .unwrap();
    conn.map_window(bg_win).unwrap();
    let white_row = vec![255u8; (scr_w as usize) * 4];
    for y in 0..scr_h {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            bg_win,
            bg_gc,
            scr_w as u16,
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

    // Capture CleanSubmenuBackdrop BEFORE any submenu maps.
    let clean = CleanSubmenuBackdrop::capture_for_menu(
        &conn,
        screen_num,
        root,
        &mut text,
        &items,
        &geom,
        mx,
        my,
        scr_w as i32,
        scr_h as i32,
        scale,
        shadow_pad,
        true,
    )
    .expect("CleanSubmenuBackdrop");

    // Map a bright RED "Submenu A corpse" window right over Submenu B's area (without repainting bg_win!),
    // simulating an unrepainted X11 window ghost during fast submenu switching.
    let (_, _, pr_b) = compute_submenu_window_rect(
        mx,
        my,
        geom.width,
        geom.row_rects[1].0,
        sg0.width,
        sg0.height,
        scr_w as i32,
        scr_h as i32,
        scale,
        shadow_pad,
        true,
    );
    let ghost_win = conn.generate_id().unwrap();
    let ghost_gc = conn.generate_id().unwrap();
    conn.create_window(
        depth,
        ghost_win,
        root,
        pr_b.win_x as i16,
        pr_b.win_y as i16,
        pr_b.win_w as u16,
        pr_b.win_h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new().override_redirect(1),
    )
    .unwrap();
    conn.create_gc(ghost_gc, ghost_win, &CreateGCAux::new().graphics_exposures(0))
        .unwrap();
    conn.map_window(ghost_win).unwrap();
    conn.configure_window(ghost_win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))
        .unwrap();
    let mut red_row = vec![0u8; (pr_b.win_w as usize) * 4];
    for px in red_row.as_chunks_mut::<4>().0 {
        px[0] = 0;   // B
        px[1] = 0;   // G
        px[2] = 255; // R
        px[3] = 255;
    }
    for y in 0..pr_b.win_h {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            ghost_win,
            ghost_gc,
            pr_b.win_w as u16,
            1,
            0,
            y as i16,
            0,
            depth,
            &red_row,
        )
        .unwrap();
    }
    conn.sync().unwrap();

    // Cropping Submenu B from `clean` MUST return pure white (ZERO red ghost pixels from Submenu A)!
    let (sub_b_cap, _) = clean.crop(pr_b).expect("crop Submenu B");
    for (i, px) in sub_b_cap.bgra.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            (px[2], px[1], px[0]),
            (255, 255, 255),
            "Submenu B crop pixel {i} must contain ZERO ghost pixels from Submenu A"
        );
    }

    let _ = conn.destroy_window(ghost_win);
    let _ = conn.destroy_window(bg_win);
    let _ = conn.sync();
}
