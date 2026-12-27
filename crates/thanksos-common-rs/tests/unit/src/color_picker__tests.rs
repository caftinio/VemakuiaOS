// Tests moved from src/color_picker.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::modern_ui::ModernPaletteId;

#[test]
fn hsv_rgb_roundtrip_primaries_and_arbitrary() {
    let samples: &[(u8, u8, u8)] = &[
        (255, 0, 0),
        (0, 255, 0),
        (0, 0, 255),
        (255, 255, 0),
        (0, 255, 255),
        (255, 0, 255),
        (0, 0, 0),
        (255, 255, 255),
        (128, 128, 128),
        (0x00, 0x78, 0xd7),
        (0x38, 0x98, 0xff),
        (0xe8, 0x11, 0x23),
        (0x10, 0x7c, 0x10),
        (0x9a, 0x42, 0xc7),
        (0xf2, 0x8b, 0x20),
    ];
    for &(r, g, b) in samples {
        let (h, s, v) = rgb_to_hsv(r, g, b);
        assert!((0.0..360.0).contains(&h), "hue out of range: {h}");
        assert!((0.0..=1.0).contains(&s), "sat out of range: {s}");
        assert!((0.0..=1.0).contains(&v), "val out of range: {v}");
        let (r2, g2, b2) = hsv_to_rgb(h, s, v);
        assert!(
            r.abs_diff(r2) <= 1 && g.abs_diff(g2) <= 1 && b.abs_diff(b2) <= 1,
            "roundtrip mismatch for ({r},{g},{b}) -> ({h},{s},{v}) -> ({r2},{g2},{b2})"
        );
    }
}

#[test]
fn hsv_boundary_and_nan_clamping() {
    assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), (255, 0, 0));
    assert_eq!(hsv_to_rgb(360.0, 1.0, 1.0), (255, 0, 0));
    assert_eq!(hsv_to_rgb(-60.0, 1.0, 1.0), (255, 0, 255));
    assert_eq!(hsv_to_rgb(120.0, 2.5, 1.5), (0, 255, 0));
    assert_eq!(hsv_to_rgb(240.0, -0.5, 1.0), (255, 255, 255));
    assert_eq!(hsv_to_rgb(180.0, 1.0, -1.0), (0, 0, 0));
    assert_eq!(hsv_to_rgb(f32::NAN, f32::NAN, f32::NAN), (0, 0, 0));
}

#[test]
fn hex_parsing_and_invalid_handling() {
    assert_eq!(parse_hex_rgb("#000000"), Some((0x00, 0x00, 0x00)));
    assert_eq!(parse_hex_rgb("  #FFAA00 "), Some((0xff, 0xaa, 0x00)));
    assert_eq!(parse_hex_rgb("123456"), Some((0x12, 0x34, 0x56)));
    assert_eq!(parse_hex_rgb("#fff"), None);
    assert_eq!(parse_hex_rgb("#zzzzzz"), None);
    assert_eq!(parse_hex_rgb("#1234567"), None);
    assert_eq!(parse_hex_rgb(""), None);
    assert_eq!(rgb_to_hex(0x0a, 0xbc, 0xef), "#0abcef");
}

#[test]
fn two_way_sync_sv_hue_hex_rgb_and_grayscale_hue_preservation() {
    let mut st = ColorPickerState::new(crate::theme::DEFAULT_ACCENT);
    assert_eq!(st.rgb, crate::theme::DEFAULT_ACCENT_RGB);
    assert_eq!(st.valid_hex().as_deref(), Some(crate::theme::DEFAULT_ACCENT));

    // Drag SV square out-of-bounds top-left (white) -> clamps to (255, 255, 255) & preserves hue!
    let old_hue = st.hsv.0;
    let sv = PickerRect::new(28, 28, 224, 224);
    st.set_sv_from_point(sv, -100, -50);
    assert_eq!(st.rgb, (255, 255, 255));
    assert_eq!(st.hex_input, "#ffffff");
    assert!((st.hsv.0 - old_hue).abs() < 1e-3, "hue must be preserved on white");

    // Drag SV square out-of-bounds bottom-right (black) -> clamps to (0, 0, 0) & preserves hue!
    st.set_sv_from_point(sv, 999, 999);
    assert_eq!(st.rgb, (0, 0, 0));
    assert_eq!(st.hex_input, "#000000");
    assert!((st.hsv.0 - old_hue).abs() < 1e-3, "hue must be preserved on black");

    // Drag SV to top-right (s=1, v=1) and Hue bar to top (red)
    st.set_sv_from_point(sv, sv.x + sv.w + 50, sv.y - 20);
    let hue_r = PickerRect::new(264, 28, 22, 224);
    st.set_hue_from_y(hue_r, hue_r.y - 40);
    assert_eq!(st.rgb, (255, 0, 0));
    assert_eq!(st.hex_input, "#ff0000");
    assert_eq!((&st.r_input[..], &st.g_input[..], &st.b_input[..]), ("255", "0", "0"));

    // Type invalid hex -> marks invalid without corrupting RGB
    st.hex_input = "#ff0".into();
    st.apply_hex_input();
    assert!(!st.hex_valid);
    assert_eq!(st.valid_hex(), None);
    assert_eq!(st.rgb, (255, 0, 0));

    // Paste valid hex -> syncs RGB + HSV
    assert!(handle_paste(&mut st, "#107c10"));
    assert!(st.hex_valid);
    assert_eq!(st.rgb, (0x10, 0x7c, 0x10));
    assert_eq!((&st.r_input[..], &st.g_input[..], &st.b_input[..]), ("16", "124", "16"));

    // Edit RGB channel > 255 -> clamps to 255
    st.focus = PickerField::R;
    st.r_input = "999".into();
    st.apply_rgb_text_input(PickerField::R);
    assert_eq!(st.rgb.0, 255);
    assert_eq!(st.r_input, "255");
    assert_eq!(st.hex_input, "#ff7c10");

    // Revert to initial
    st.revert_to_initial();
    assert_eq!(st.rgb, crate::theme::DEFAULT_ACCENT_RGB);
    assert_eq!(st.hex_input, crate::theme::DEFAULT_ACCENT);
}

#[test]
fn render_across_all_scales_themes_and_styles() {
    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut st = ColorPickerState::new(crate::theme::DEFAULT_ACCENT);
    st.hex_input = "#e85d04".into();
    st.apply_hex_input();

    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        for is_light in [false, true] {
            for classic in [false, true] {
                let mut tok = ModernTokens::for_palette(
                    ModernPaletteId::TitaniumNeon,
                    is_light,
                    "#3898ff",
                );
                if classic {
                    tok.r_window = 0;
                    tok.r_card = 0;
                    tok.r_input = 0;
                    tok.r_tile = 0;
                    tok.r_pill = 0;
                }
                let w = edge(DIALOG_LOGICAL_W, scale) as u32;
                let h = edge(DIALOG_LOGICAL_H, scale) as u32;
                let mut surf = ShmSurface::new_offscreen(w, h);
                let lay = render_color_picker_into(&mut surf, &mut text, &st, scale, &tok);

                assert!(lay.sv_r.w > 0 && lay.sv_r.h > 0);
                assert!(lay.hue_r.w > 0 && lay.hue_r.h > 0);
                assert!(lay.ok_r.x + lay.ok_r.w < lay.cancel_r.x);
                assert!(lay.cancel_r.x + lay.cancel_r.w <= w as i32);

                // Verify Current vs New swatch pixels are distinct and accurate
                let px_at = |x: i32, y: i32| -> (u8, u8, u8) {
                    let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
                    let p = surf.pixels();
                    (p[off + 2], p[off + 1], p[off])
                };
                let cur_px = px_at(
                    lay.cur_sw_r.x + lay.cur_sw_r.w / 2,
                    lay.cur_sw_r.y + lay.cur_sw_r.h / 2,
                );
                let new_px = px_at(
                    lay.new_sw_r.x + lay.new_sw_r.w / 2,
                    lay.new_sw_r.y + lay.new_sw_r.h / 2,
                );
                assert_eq!(cur_px, crate::theme::DEFAULT_ACCENT_RGB);
                assert_eq!(new_px, (0xe8, 0x5d, 0x04));

                // Verify Hue bar top (red) vs mid (cyan) are distinct
                let hue_top = px_at(lay.hue_r.x + lay.hue_r.w / 2, lay.hue_r.y + 2);
                let hue_mid = px_at(
                    lay.hue_r.x + lay.hue_r.w / 2,
                    lay.hue_r.y + lay.hue_r.h / 2,
                );
                assert_ne!(hue_top, hue_mid);
            }
        }
    }
}

#[test]
#[ignore = "live Xvfb proof capture (run under hidden DISPLAY >= :100)"]
fn render_live_xvfb_proof_pngs() {
    let out_dir = std::path::PathBuf::from("/tmp/t98-color-picker");
    std::fs::create_dir_all(&out_dir).expect("mkdir /tmp/t98-color-picker");

    let (conn, screen_num) = RustConnection::connect(None).expect("connect hidden Xvfb");
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 2.0f32;
    let w = edge(DIALOG_LOGICAL_W, scale) as u32;
    let h = edge(DIALOG_LOGICAL_H, scale) as u32;

    let mut st = ColorPickerState::new("#000000");
    st.hex_input = "#e85d04".into();
    st.apply_hex_input();

    for (is_light, fname) in [(false, "picker-dark-200.png"), (true, "picker-light-200.png")] {
        let tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, is_light, "#3898ff");
        let zfw = window_geom::create_zero_flicker_window(
            &conn,
            screen_num,
            100,
            100,
            w,
            h,
            w,
            h,
            Some((w, h)),
            EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY,
        )
        .expect("create_zero_flicker_window");
        let mut surf = ShmSurface::new(&conn);
        surf.ensure_size(&conn, w, h);
        render_color_picker_into(&mut surf, &mut text, &st, scale, &tok);
        let _ = conn.map_window(zfw.window);
        let _ = surf.present(&conn, zfw.window, zfw.gc, zfw.depth);
        let _ = conn.flush();
        if let Ok(c) = conn.get_input_focus() {
            let _ = c.reply();
        }

        // Read back real pixels from X11 window to prove live Xvfb rendering
        let img = conn
            .get_image(
                x11rb::protocol::xproto::ImageFormat::Z_PIXMAP,
                zfw.window,
                0,
                0,
                w as u16,
                h as u16,
                !0u32,
            )
            .expect("get_image")
            .reply()
            .expect("get_image reply");
        assert_eq!(img.data.len(), (w * h * 4) as usize);

        let mut out_surf = ShmSurface::new_offscreen(w, h);
        out_surf.pixels_mut().copy_from_slice(&img.data);
        for px in out_surf.pixels_mut().as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        out_surf.save_png(&out_dir.join(fname)).expect("save_png");

        surf.release(&conn);
        let _ = conn.destroy_window(zfw.window);
        let _ = conn.free_gc(zfw.gc);
        let _ = conn.flush();
    }
}
