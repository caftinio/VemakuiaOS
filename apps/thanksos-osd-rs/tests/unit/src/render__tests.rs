// Tests moved from src/render.rs (module `tests`). Compiled only in test builds.
use super::*;

fn test_snapshot(mode: ThemeMode, smooth: FontSmoothing) -> ThemeSnapshot {
    ThemeSnapshot {
        apps_mode: mode,
        shell_mode: mode,
        accent: "#000000".into(),
        font_smoothing: smooth,
    }
}

#[test]
fn test_render_1x_and_2x_non_empty_crisp_pixels() {
    let mut tr = TextRenderer::new();
    for &(scale, expected_w, expected_h) in &[(1.0, 65u32, 140u32), (2.0, 130u32, 280u32)] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let state = RenderState {
                kind: OsdKind::Volume,
                level: 40,
                muted: false,
                player: None,
                text: None,
                hover: HitTarget::None,
                pressed: HitTarget::None,
                dragging: false,
                scale,
                alpha: 1.0,
            };
            let pm = render_panel(&state, &test_snapshot(mode, FontSmoothing::Off), &mut tr, None);
            assert_eq!((pm.width(), pm.height()), (expected_w, expected_h));

            // Verify we have background, border, accent fill, and text/glyph pixels.
            let mut distinct = std::collections::HashSet::new();
            for px in pm.data().as_chunks::<4>().0 {
                distinct.insert((px[0], px[1], px[2]));
            }
            assert!(
                distinct.len() >= 4,
                "expected >= 4 distinct colours (bg, border, track, accent, text), got {}",
                distinct.len()
            );
        }
    }
}

#[test]
fn test_render_brightness_muted_and_wide_media() {
    let mut tr = TextRenderer::new();
    let snap = test_snapshot(ThemeMode::Dark, FontSmoothing::Off);

    let muted_state = RenderState {
        kind: OsdKind::Volume,
        level: 40,
        muted: true,
        player: None,
        text: None,
        hover: HitTarget::None,
        pressed: HitTarget::None,
        dragging: false,
        scale: 2.0,
        alpha: 1.0,
    };
    let pm_muted = render_panel(&muted_state, &snap, &mut tr, None);
    assert_eq!((pm_muted.width(), pm_muted.height()), (130, 280));

    let bright_state = RenderState {
        kind: OsdKind::Brightness,
        level: 60,
        muted: false,
        player: None,
        text: None,
        hover: HitTarget::None,
        pressed: HitTarget::None,
        dragging: false,
        scale: 2.0,
        alpha: 1.0,
    };
    let pm_bright = render_panel(&bright_state, &snap, &mut tr, None);
    assert_eq!((pm_bright.width(), pm_bright.height()), (130, 280));
    assert_ne!(pm_muted.data(), pm_bright.data());

    let wide_state = RenderState {
        kind: OsdKind::Volume,
        level: 50,
        muted: false,
        player: Some(MediaPlayer {
            bus: "org.mpris.MediaPlayer2.test".into(),
            name: "Player".into(),
            status: "Playing".into(),
            title: "Track One".into(),
            artist: "Artist".into(),
            art: String::new(),
            can_prev: true,
            can_next: true,
            can_play: true,
        }),
        text: None,
        hover: HitTarget::None,
        pressed: HitTarget::None,
        dragging: false,
        scale: 2.0,
        alpha: 1.0,
    };
    let pm_wide = render_panel(&wide_state, &snap, &mut tr, None);
    assert_eq!((pm_wide.width(), pm_wide.height()), (710, 280));
}

#[test]
fn test_elide_is_linear_fits_and_keeps_char_boundaries() {
    let tr = TextRenderer::new();
    let ell = tr.ellipsis();
    assert_eq!(tr.elide("Short", 30.0, 10_000.0), "Short");
    // 200k Ukrainian chars: one pass, must finish fast and fit the width.
    let long = "Пісня про щастя ".repeat(12_500);
    let t0 = std::time::Instant::now();
    let out = tr.elide(&long, 30.0, 560.0);
    assert!(t0.elapsed() < std::time::Duration::from_secs(2), "elide too slow");
    assert!(out.ends_with(ell));
    assert!(tr.measure_width(&out, 30.0) <= 560.0 + 0.5, "{out}");
    assert!(out.chars().count() > ell.chars().count());
    // Narrower than the ellipsis itself: only the ellipsis, no panic.
    assert_eq!(tr.elide("Їжак", 30.0, 1.0), ell);
    assert_eq!(tr.elide("", 30.0, 0.0), "");
}

#[test]
fn test_text_panel_with_hostile_text_renders_in_both_themes() {
    let mut tr = TextRenderer::new();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for scale in [1.0, 2.0, 4.0] {
            let state = RenderState {
                kind: OsdKind::Text,
                level: 0,
                muted: false,
                player: None,
                text: Some(TextContent {
                    title: "Українська ".repeat(500),
                    sub: "\u{0}\u{7}\u{202e}\u{fffd}".repeat(50),
                    icon: "/nonexistent/../../etc/passwd".into(),
                    slot: Some("../../evil".into()),
                    ms: None,
                }),
                hover: HitTarget::None,
                pressed: HitTarget::None,
                dragging: false,
                scale,
                alpha: 0.5,
            };
            let backdrop_wrong_size = vec![0u8; 16];
            let (pm, rep) = render_panel_with_report(
                &state,
                &test_snapshot(mode, FontSmoothing::Off),
                &mut tr,
                Some(&backdrop_wrong_size),
            )
            .unwrap();
            assert_eq!(pm.width(), (f64::from(TEXT_W) * scale).round() as u32);
            assert!(!rep.icon_loaded);
            assert_eq!(rep.slot_drawn, "");
        }
    }
}

#[test]
fn test_level_and_hit_test_never_panic_out_of_range() {
    let state = RenderState {
        kind: OsdKind::Volume,
        level: i32::MAX,
        muted: false,
        player: None,
        text: None,
        hover: HitTarget::None,
        pressed: HitTarget::None,
        dragging: false,
        scale: 1.0,
        alpha: 1.0,
    };
    assert_eq!(state.level_at_y(i32::MIN / 2), 100);
    assert_eq!(state.level_at_y(i32::MAX / 2), 0);
    assert_eq!(state.hit_test(-5, -5), HitTarget::None);
    let mut tr = TextRenderer::new();
    let pm = render_panel(&state, &test_snapshot(ThemeMode::Dark, FontSmoothing::On), &mut tr, None);
    assert_eq!((pm.width(), pm.height()), (65, 140));
}

fn write_png(path: &std::path::Path, color: png::ColorType, data: &[u8], side: u32) {
    let f = fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(f, side, side);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(data).unwrap();
}

#[test]
fn test_png_loader_handles_gray_and_rejects_garbage() {
    let dir = std::env::temp_dir().join(format!("thanksos-osd-png-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();

    let ga = dir.join("ga.png");
    write_png(&ga, png::ColorType::GrayscaleAlpha, &[200, 255, 100, 0, 50, 128, 0, 255], 2);
    let pm = load_png_pixmap(&ga).expect("gray+alpha loads");
    assert_eq!(&pm.data()[0..4], &[200, 200, 200, 255]);
    assert_eq!(&pm.data()[4..8], &[0, 0, 0, 0]);
    assert_eq!(pm.data()[11], 128);

    let g = dir.join("g.png");
    write_png(&g, png::ColorType::Grayscale, &[9, 8, 7, 6], 2);
    let pm = load_png_pixmap(&g).expect("gray loads");
    assert_eq!(&pm.data()[12..16], &[6, 6, 6, 255]);

    let junk = dir.join("junk.png");
    fs::write(&junk, b"\x89PNG\r\n\x1a\nnot really").unwrap();
    assert!(load_png_pixmap(&junk).is_none());
    fs::write(&junk, b"").unwrap();
    assert!(load_png_pixmap(&junk).is_none());
    assert!(load_png_pixmap(&dir.join("missing.png")).is_none());
    assert!(load_png_pixmap(&dir).is_none()); // a directory

    let _ = fs::remove_dir_all(&dir);
}
