// Tests moved from src/ui.rs (module `qa_tests`). Compiled only in test builds.
use super::*;

fn admin_me() -> User {
    User {
        name: "qaadmin".into(),
        real_name: "Тестовий Адміністратор".into(),
        uid: 1000,
        account_type: A::ADMINISTRATOR,
        signed_in: true,
        me: true,
        autologin: true,
        ..User::default()
    }
}

#[test]
fn wrapped_row_count_matches_the_pill_layout_rule() {
    assert_eq!(wrapped_row_count(&[], 100, 6), 1);
    assert_eq!(wrapped_row_count(&[40, 40], 100, 6), 1);
    assert_eq!(wrapped_row_count(&[40, 40, 40], 100, 6), 2);
    // A single pill wider than the slot never forces an empty first row.
    assert_eq!(wrapped_row_count(&[150], 100, 6), 1);
    assert_eq!(wrapped_row_count(&[150, 150, 150], 100, 6), 3);
}

#[test]
fn user_tile_grows_so_wrapped_pills_stay_inside_the_card() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let pal = Palette::for_mode(ThemeMode::Dark, "#0a84ff");
    let scale = 2.0;
    let u = admin_me();
    // Administrator · Current Session · Auto sign-in in a half-width Other Users tile.
    let narrow = px(310.0, scale);
    let wide = px(900.0, scale);
    let h_narrow = user_tile_height(&mut text, &u, "", narrow, 52.0, scale, &pal);
    let h_wide = user_tile_height(&mut text, &u, "", wide, 52.0, scale, &pal);
    assert!(h_narrow > h_wide, "narrow {h_narrow} vs wide {h_wide}");

    // Bottom of the last pill row must sit inside the card (above the bottom padding).
    let pad = px(14.0, scale);
    let av = px(52.0, scale);
    let avail = narrow - (pad + av + px(14.0, scale)) - pad;
    let pills_h = user_role_pills_height(&mut text, &u, "", avail, scale, &pal);
    assert!(pills_h > px(22.0, scale), "pills must wrap at this width");
    let pills_bottom = pad + px(20.0, scale) + px(16.0, scale) + px(6.0, scale) + pills_h;
    assert!(pills_bottom <= h_narrow - pad, "{pills_bottom} > {}", h_narrow - pad);
}

fn hit(action: HitAction, enabled: bool) -> HitRegion {
    HitRegion {
        rect: Rect::new(0, 0, 10, 10),
        action,
        cursor: CursorKind::Pointer,
        enabled,
    }
}

#[test]
fn tab_cycles_through_enabled_fields_in_screen_order() {
    let hits = vec![
        hit(HitAction::FocusField("pw1".into()), true),
        hit(HitAction::Refresh, true),
        hit(HitAction::FocusField("pw2".into()), true),
        hit(HitAction::FocusField("locked".into()), false),
        hit(HitAction::FocusField("hint".into()), true),
        hit(HitAction::FocusField("pw2".into()), true),
    ];
    let keys = focusable_field_keys(&hits);
    assert_eq!(keys, ["pw1", "pw2", "hint"]);
    assert_eq!(cycle_field_key(&keys, Some("pw1"), false).as_deref(), Some("pw2"));
    assert_eq!(cycle_field_key(&keys, Some("hint"), false).as_deref(), Some("pw1"));
    assert_eq!(cycle_field_key(&keys, Some("pw1"), true).as_deref(), Some("hint"));
    assert_eq!(cycle_field_key(&keys, Some("gone"), false).as_deref(), Some("pw1"));
    assert_eq!(cycle_field_key(&keys, None, true).as_deref(), Some("hint"));
    assert_eq!(cycle_field_key(&[], Some("pw1"), false), None);
}

#[test]
fn w2_poll_timeout_rounds_up_and_never_overflows() {
    assert_eq!(poll_timeout_ms(Duration::ZERO), 1);
    assert_eq!(poll_timeout_ms(Duration::from_micros(1)), 1);
    assert_eq!(poll_timeout_ms(Duration::from_micros(1001)), 2);
    assert_eq!(poll_timeout_ms(Duration::from_millis(500)), 500);
    assert_eq!(poll_timeout_ms(Duration::from_secs(u64::MAX)), i32::MAX);
}

#[test]
fn w2_wait_readable_wakes_on_input_and_honours_the_timeout() {
    let mut p = [0 as libc::c_int; 2];
    // SAFETY: valid two-int array for pipe(2).
    assert_eq!(unsafe { libc::pipe(p.as_mut_ptr()) }, 0);
    let t0 = Instant::now();
    wait_readable(&[p[0], -1], 30);
    assert!(t0.elapsed() >= Duration::from_millis(25), "timeout honoured");
    // SAFETY: writing one byte from a valid buffer to the pipe's write end.
    assert_eq!(unsafe { libc::write(p[1], b"x".as_ptr().cast(), 1) }, 1);
    let t1 = Instant::now();
    wait_readable(&[p[0]], 5_000);
    assert!(t1.elapsed() < Duration::from_secs(2), "readable fd wakes at once");
    wait_readable(&[], 0);
    // SAFETY: closing the two fds this test opened.
    unsafe {
        libc::close(p[0]);
        libc::close(p[1]);
    }
}

#[test]
fn w2_cpl_scroll_stops_at_the_real_content_end() {
    // Page shorter than the window: no scrolling at all.
    assert_eq!(cpl_max_scroll(0, 500, 1280, 48), 0);
    // Content 400 px past the window bottom (+48 pad).
    assert_eq!(cpl_max_scroll(0, 1680, 1280, 48), 448);
    // Same page already scrolled by 200: the end stays put.
    assert_eq!(cpl_max_scroll(200, 1480, 1280, 48), 448);
    // Extreme values saturate instead of overflowing.
    assert_eq!(cpl_max_scroll(i32::MAX, i32::MAX, 0, i32::MAX), i32::MAX);
    assert_eq!(cpl_max_scroll(0, i32::MIN, i32::MAX, 0), 0);

    assert_eq!(clamp_scroll(-50, 300), 0);
    assert_eq!(clamp_scroll(450, 300), 300);
    assert_eq!(clamp_scroll(120, 300), 120);
    // A negative maximum (tiny / short page) never panics and pins to 0.
    assert_eq!(clamp_scroll(10, -40), 0);
}

#[test]
fn w2_lusrmgr_scroll_keeps_the_last_page_full_and_the_selection_visible() {
    assert_eq!(lusr_max_first_row(12, 12), 0);
    assert_eq!(lusr_max_first_row(30, 12), 18);
    assert_eq!(lusr_max_first_row(0, 0), 0);
    assert_eq!(lusr_first_row(-4, 30, 12), 0);
    assert_eq!(lusr_first_row(100, 30, 12), 18);
    assert_eq!(lusr_first_row(5, 0, 12), 0);
    // Selection above / inside / below the visible window.
    assert_eq!(scroll_to_show(10, 4, 12), 4);
    assert_eq!(scroll_to_show(10, 15, 12), 10);
    assert_eq!(scroll_to_show(10, 25, 12), 14);
    assert_eq!(scroll_to_show(-3, 0, 0), 0);
    assert_eq!(scroll_to_show(0, usize::MAX - 1, 1), i32::MAX);
}

#[test]
fn w2_painted_bottom_finds_the_lowest_content_row() {
    let bg = (0x20, 0x20, 0x20);
    let mut surf = ShmSurface::new_offscreen(60, 40);
    surf.clear(bg);
    assert_eq!(painted_bottom(&surf, 10, 0, 40, bg), None);
    surf.fill_rect(20, 12, 5, 4, (0xff, 0, 0));
    assert_eq!(painted_bottom(&surf, 10, 0, 40, bg), Some(16));
    // Content left of the scanned column is ignored (the sidebar is not page content).
    assert_eq!(painted_bottom(&surf, 30, 0, 40, bg), None);
    // Out-of-range bands and columns never panic.
    assert_eq!(painted_bottom(&surf, -5, -10, 400, bg), Some(16));
    assert_eq!(painted_bottom(&surf, 999, 0, 40, bg), None);
    assert_eq!(painted_bottom(&surf, 0, 30, 10, bg), None);
    // A 0x0 request becomes a 1x1 surface: one background pixel, nothing painted.
    let mut tiny = ShmSurface::new_offscreen(0, 0);
    tiny.clear(bg);
    assert_eq!(painted_bottom(&tiny, 0, 0, 10, bg), None);
}

#[test]
fn w2_spawn_reaped_reports_missing_helpers() {
    assert!(!spawn_reaped(&mut Command::new("/nonexistent/thanksos-accounts-helper")));
    assert!(spawn_reaped(&mut Command::new("true")));
}

#[test]
fn typed_text_follows_the_active_ukrainian_layout_group() {
    // keycode 42: g G Cyrillic_pe Cyrillic_PE ; keycode 43: backslash bar ґ Ґ (us,ua).
    let keys = TextKeymap::from_parts(42, 4, vec![
        0x67, 0x47, 0x06d0, 0x06f0, //
        0x5c, 0x7c, 0x06ad, 0x06bd,
    ]);
    let g2 = 1 << 13;
    assert_eq!(typed_char(&keys, 42, 0), Some('g'));
    assert_eq!(typed_char(&keys, 42, g2), Some('п'));
    assert_eq!(typed_char(&keys, 42, g2 | 1), Some('П'));
    assert_eq!(typed_char(&keys, 43, g2), Some('ґ'));
    assert_eq!(typed_char(&keys, 43, g2 | 1), Some('Ґ'));
    // Ctrl / Alt chords never insert text (Ctrl+Z, Alt+G …), in any group.
    assert_eq!(typed_char(&keys, 42, 1 << 2), None);
    assert_eq!(typed_char(&keys, 42, g2 | (1 << 3)), None);
}

#[test]
fn pill_action_row_height_tracks_wrapping() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let actions = [
        ("Change password…", true, true),
        ("Change picture…", false, false),
        ("Edit name…", false, false),
        ("Account type…", true, false),
    ];
    let h_wide = pill_action_row_height(&mut text, px(800.0, 2.0), &actions, 2.0);
    let h_narrow = pill_action_row_height(&mut text, px(320.0, 2.0), &actions, 2.0);
    assert_eq!(h_wide, px(30.0, 2.0));
    assert!(h_narrow >= px(68.0, 2.0), "narrow={h_narrow}");
}

#[test]
fn scale_change_renders_crisp_and_preserves_mode() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let opts = crate::LaunchOpts {
        mode: ViewMode::Cpl,
        ..Default::default()
    };
    let mut app = AppState::new(&opts);
    let mut icons = IconLoader::new();
    let mut ws = WindowScale::detached(1, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws
            .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
            .expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = px(900.0, ch.new) as u32;
        let h = px(640.0, ch.new) as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        render(&mut app, &mut surf, &mut text, &mut icons, ch.new);
        assert!(surf.pixels().iter().any(|&b| b != 0));
        assert_eq!(app.mode, ViewMode::Cpl);
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, win.root, win.window, scale)"));
    assert!(code.contains("win_scale.on_event(&conn, &ev)"));
}

#[test]
fn w4_lusr_vscrollbar_thumb_drag_and_resize_grow_clamp() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let opts = crate::LaunchOpts {
        mode: ViewMode::Lusrmgr,
        ..Default::default()
    };
    let mut app = AppState::new(&opts);
    app.state.users = (0..40)
        .map(|i| User {
            path: None,
            name: format!("user{i:02}"),
            uid: 1000 + i,
            real_name: format!("User {i}"),
            home: format!("/home/user{i:02}"),
            shell: "/bin/bash".into(),
            account_type: A::STANDARD,
            icon: String::new(),
            locked: false,
            password_mode: 0,
            hint_set: false,
            autologin: false,
            system: false,
            local: true,
            login_time: 0,
            groups: Vec::new(),
            signed_in: false,
            has_processes: false,
            me: i == 0,
            known: true,
        })
        .collect();
    app.lusr_scroll = 25;
    let mut icons = IconLoader::new();

    // Compact height triggers interactive VScrollbar
    let mut surf_small = ShmSurface::new_offscreen(760, 320);
    render_and_clamp(&mut app, &mut surf_small, &mut text, &mut icons, 1.0);
    let sb = app.lusr_sb.expect("lusr scrollbar expected");
    assert!(sb.hit_w >= 16, "hit width {} < 16", sb.hit_w);
    assert!(sb.thumb_h >= VScrollbar::min_thumb_px(sb.track_w, sb.track_h));

    let (grab, jumped) = sb.on_press(sb.hit_x + 1, sb.thumb_y + sb.thumb_h / 2).expect("thumb press");
    assert!(jumped.is_none());
    assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 200, grab), sb.max_scroll);

    // Resize-grow until all 40 rows fit -> clamps scroll to 0 and re-renders cleanly
    let mut surf_tall = ShmSurface::new_offscreen(900, 1800);
    render_and_clamp(&mut app, &mut surf_tall, &mut text, &mut icons, 1.0);
    assert!(app.lusr_sb.is_none());
    assert_eq!(app.lusr_scroll, 0);

    let by = text.optical_baseline_y(20, 32, 12.0, 1.0, FontRole::UiRegular);
    assert!(by > 20 && by < 52);
}

#[test]
fn w4_lusr_narrow_width_renders_without_overflow() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let opts = crate::LaunchOpts {
        mode: ViewMode::Lusrmgr,
        ..Default::default()
    };
    let mut app = AppState::new(&opts);
    let mut icons = IconLoader::new();
    let mut surf = ShmSurface::new_offscreen(420, 420);
    render_and_clamp(&mut app, &mut surf, &mut text, &mut icons, 1.0);
    assert!(surf.pixels().iter().any(|&b| b != 0));
}
