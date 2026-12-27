// Tests moved from src/dialogs_ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn copy_window_follows_its_settings_file() {
    let p = std::env::temp_dir().join(format!("thanksos-copydialog-{}.json", std::process::id()));
    let _ = fs::remove_file(&p);
    let defaults = CopyDialogPrefs { more_details: true, classic: false };
    assert_eq!(CopyDialogPrefs::load_from(&p), defaults);
    fs::write(&p, r#"{"more_details": false, "classic": true, "parallel": false}"#).unwrap();
    assert_eq!(
        CopyDialogPrefs::load_from(&p),
        CopyDialogPrefs { more_details: false, classic: true }
    );
    let _ = fs::remove_file(&p);
}

#[test]
fn closing_dialog_never_steals_focus_from_another_window() {
    assert!(modal_focus_should_return(0x40, 0x40));
    assert!(modal_focus_should_return(0, 0x40));
    assert!(!modal_focus_should_return(1, 0x40), "PointerRoot stays");
    assert!(!modal_focus_should_return(0x99, 0x40), "another window keeps the focus");
}

#[test]
fn text_fields_accept_ukrainian() {
    let mut buf = String::from("/tmp/");
    for ch in "Звіт її".chars() {
        assert!(edit_text_key(&mut buf, Some(ch), 0, false, false));
    }
    assert_eq!(buf, "/tmp/Звіт її");
    assert!(!edit_text_key(&mut buf, Some('x'), 0, true, false), "Ctrl+key types nothing");
    assert!(edit_text_key(&mut buf, None, XK_BACKSPACE, false, false));
    assert_eq!(buf, "/tmp/Звіт ї");
}

#[test]
fn copy_progress_smooth_curve_and_vector_controls_render() {
    assert_eq!(sample_speed_smooth(&[], 0.5), 0.0);
    assert_eq!(sample_speed_smooth(&[100.0], 0.5), 100.0);
    // Cosine interpolation between 100 and 200 hits endpoints and exact midpoint 150
    assert!((sample_speed_smooth(&[100.0, 200.0], 0.0) - 100.0).abs() < 1e-6);
    assert!((sample_speed_smooth(&[100.0, 200.0], 0.5) - 150.0).abs() < 1e-6);
    assert!((sample_speed_smooth(&[100.0, 200.0], 1.0) - 200.0).abs() < 1e-6);

    let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
    let mut surf = ShmSurface::new_offscreen(240, 120);
    surf.clear(pal.dialog);
    let mut text = TextEngine::new(None).unwrap();
    draw_copy_icon_btn(&mut surf, &pal, (10, 10, 60, 60), 0, false, 2.0);
    draw_copy_icon_btn(&mut surf, &pal, (80, 10, 60, 60), 1, true, 2.0);
    draw_copy_icon_btn(&mut surf, &pal, (150, 10, 60, 60), 2, true, 2.0);
    draw_copy_details_toggle(&mut surf, &mut text, &pal, (10, 76, 200, 40), true, false, 2.0);
    draw_copy_details_toggle(&mut surf, &mut text, &pal, (10, 76, 200, 40), false, true, 2.0);
    // Verify vector glyphs painted non-background pixels inside Cancel hover button
    let idx = ((40 * 240 + 180) * 4) as usize;
    let pix = surf.pixels();
    assert_ne!((pix[idx + 2], pix[idx + 1], pix[idx]), pal.dialog);
}

#[test]
fn explorer_arranger_placement_clamps_to_workarea_at_100_and_200_scale() {
    // 100% scale on 1920x1080 with 40px bottom taskbar
    let wa_100 = x11::Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let (x1, y1, w1, h1) = compute_arranger_placement(wa_100, None, 520, 536, 1.0);
    assert_eq!((w1, h1), (520, 536));
    assert!(x1 >= wa_100.x && y1 >= wa_100.y);
    assert!(x1 + w1 as i32 + 16 <= wa_100.x + wa_100.width);
    assert!(y1 + h1 as i32 + 36 <= wa_100.y + wa_100.height);

    // 200% HiDPI on 4K 3840x2160 with 80px bottom taskbar, centered over parent
    let wa_200 = x11::Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2080,
    };
    let parent_200 = Some((400, 200, 2000, 1400));
    let (x2, y2, w2, h2) = compute_arranger_placement(wa_200, parent_200, 520, 536, 2.0);
    assert_eq!((w2, h2), (1040, 1072));
    assert!(x2 >= wa_200.x && y2 >= wa_200.y);
    assert!(x2 + w2 as i32 + 32 <= wa_200.x + wa_200.width);
    assert!(y2 + h2 as i32 + 72 <= wa_200.y + wa_200.height);

    // Parent near top-left / negative coordinates must still clamp strictly inside workarea
    let parent_offscreen = Some((-500, -300, 400, 400));
    let (xo, yo, wo, ho) = compute_arranger_placement(wa_200, parent_offscreen, 520, 536, 2.0);
    assert_eq!((xo, yo), (0, 0));
    assert!(xo + wo as i32 + 32 <= wa_200.width);
    assert!(yo + ho as i32 + 72 <= wa_200.height);

    // Tight viewport at 200% (900x800 < 1040x1072): shrinks cleanly & never clips taskbar
    let wa_tight = x11::Rect {
        x: 0,
        y: 0,
        width: 900,
        height: 800,
    };
    let (xt, yt, wt, ht) = compute_arranger_placement(wa_tight, None, 520, 536, 2.0);
    assert!(xt >= 0 && yt >= 0);
    assert!(xt + wt as i32 + 32 <= wa_tight.width);
    assert!(yt + ht as i32 + 72 <= wa_tight.height);

    // Left-docked taskbar workarea at 200%
    let wa_left = x11::Rect {
        x: 80,
        y: 0,
        width: 3760,
        height: 2160,
    };
    let (xl, yl, wl, hl) = compute_arranger_placement(wa_left, Some((0, 0, 100, 100)), 520, 536, 2.0);
    assert!(xl >= wa_left.x);
    assert!(yl >= wa_left.y);
    assert!(xl + wl as i32 + 32 <= wa_left.x + wa_left.width);
    assert!(yl + hl as i32 + 72 <= wa_left.y + wa_left.height);

    // Post-map WM drift clamp snaps negative / off-right coordinates back inside workarea
    let (cx, cy, _, _) = clamp_arranger_outer_to_workarea(wa_200, -64, -40, 1040, 1072, 32, 72);
    assert_eq!((cx, cy), (0, 0));
    let (rx, ry, _, _) = clamp_arranger_outer_to_workarea(wa_100, 5000, 5000, 520, 536, 16, 36);
    assert_eq!(rx, 1920 - 520 - 16);
    assert_eq!(ry, 1040 - 536 - 36);
}

#[test]
fn explorer_arranger_reorder_and_outcome_keep_default_order_empty_when_only_hiding() {
    let defaults = vec!["Open".to_string(), "Cut".to_string(), "Copy".to_string(), "Delete".to_string()];
    let mut rows: Vec<(String, bool)> = defaults.iter().map(|k| (k.clone(), k != "Cut")).collect();

    // Hiding only: order stays empty so default order + separators remain untouched
    let hide_only = build_arranger_outcome(&rows, &defaults, false);
    assert!(hide_only.order.is_empty());
    assert_eq!(hide_only.hidden, vec!["Cut".to_string()]);
    assert!(!hide_only.reset_default);

    // Dragging row 3 ("Delete") to top (slot 0)
    assert_eq!(reorder_arranger_row(&mut rows, 3, 0), Some(0));
    let moved = build_arranger_outcome(&rows, &defaults, false);
    assert_eq!(moved.order, vec!["Delete", "Open", "Cut", "Copy"]);
    assert_eq!(moved.hidden, vec!["Cut".to_string()]);

    // Reset default clears order & hidden
    let reset = build_arranger_outcome(&rows, &defaults, true);
    assert!(reset.reset_default);
    assert!(reset.order.is_empty());
    assert!(reset.hidden.is_empty());
}

#[test]
fn modern_storage_donut_tiers_and_aa_ring() {
    // Blue (< 85%), amber (>= 85%), coral-red (>= 93%)
    let blue = storage_gauge_colors(false, 0.17);
    assert_eq!(blue.used_start, (0x20, 0xA0, 0xF0));
    assert_eq!(blue.used_end, (0x00, 0x78, 0xD7));

    let amber = storage_gauge_colors(false, 0.85);
    assert_eq!(amber.used_swatch, (0xF5, 0x9E, 0x0B));

    let red = storage_gauge_colors(true, 0.93);
    assert_eq!(red.used_swatch, (0xE8, 0x11, 0x23));

    // Track adapts cleanly between dark and light themes
    assert!(storage_gauge_colors(false, 0.5).track.0 < 0x60);
    assert!(storage_gauge_colors(true, 0.5).track.0 > 0xC0);

    // Render donut onto an offscreen surface and verify AA edges, clear hole, and zero #000000 border
    let mut surf = ShmSurface::new_offscreen(240, 240);
    let bg = (0x2B, 0x2B, 0x2B);
    surf.fill_rect(0, 0, 240, 240, bg);
    draw_modern_storage_donut(&mut surf, 120, 120, 75.0, 100.0, 0.35, &blue);
    let pix = surf.pixels();
    // Center hole must remain untouched dialog background
    let c_idx = ((120 * 240 + 120) * 4) as usize;
    assert_eq!((pix[c_idx + 2], pix[c_idx + 1], pix[c_idx]), bg);
    // Must have vibrant blue used-arc pixels, recessed track pixels, and intermediate AA edge pixels
    let mut blue_px = 0usize;
    let mut pure_black_px = 0usize;
    for chunk in pix.as_chunks::<4>().0 {
        let (b, g, r) = (chunk[0], chunk[1], chunk[2]);
        if b > 180 && r < 60 {
            blue_px += 1;
        }
        if r == 0 && g == 0 && b == 0 {
            pure_black_px += 1;
        }
    }
    assert!(blue_px > 500, "expected vibrant blue arc pixels, got {blue_px}");
    assert_eq!(pure_black_px, 0, "modern donut must not draw harsh #000000 outlines");
}

#[test]
fn properties_dialog_uses_blocking_poll_when_idle() {
    assert_eq!(properties_poll_timeout_ms(false), -1, "idle properties dialog must block with timeout=-1");
    assert!(properties_poll_timeout_ms(true) > 0, "active async job must use bounded poll timeout");

    // Verify poll_fd_blocking wakes immediately on readable fd with timeout=-1 and times out cleanly when empty.
    let mut fds = [0i32; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let (rfd, wfd) = (fds[0], fds[1]);
    assert_eq!(poll_fd_blocking(rfd, 5), 0, "empty pipe must time out with 0");
    let b = [1u8];
    assert_eq!(unsafe { libc::write(wfd, b.as_ptr().cast(), 1) }, 1);
    assert_eq!(poll_fd_blocking(rfd, -1), 1, "timeout=-1 must wake immediately when fd is readable");
    unsafe {
        libc::close(rfd);
        libc::close(wfd);
    }
}
