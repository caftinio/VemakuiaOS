// Tests moved from src/tray.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_clipboard_pixmaps_16_and_32() {
    let maps = build_clipboard_pixmaps();
    assert_eq!(maps.len(), 2);
    assert_eq!((maps[0].0, maps[0].1), (16, 16));
    assert_eq!(maps[0].2.len(), 16 * 16 * 4);
    assert_eq!((maps[1].0, maps[1].1), (32, 32));
    assert_eq!(maps[1].2.len(), 32 * 32 * 4);

    // Top-left corner pixel (0, 0) must be fully transparent
    assert_eq!(&maps[0].2[0..4], &[0, 0, 0, 0]);
    assert_eq!(&maps[1].2[0..4], &[0, 0, 0, 0]);

    // Clip top pixel at (6, 1) on 16x16 must be opaque white [A, R, G, B]
    let off16 = (16 + 6) * 4;
    assert_eq!(&maps[0].2[off16..off16 + 4], &[0xff, 0xff, 0xff, 0xff]);

    // All three interior lines at y = 6, 9, 12 on 16x16 must be opaque white at x = 6
    for y in [6usize, 9, 12] {
        let off = (y * 16 + 6) * 4;
        assert_eq!(&maps[0].2[off..off + 4], &[0xff, 0xff, 0xff, 0xff]);
    }
}

fn temp_theme_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-clip-tray-theme-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_tray_ink_dark_obsidian_vs_light_and_pastel_themes() {
    let dir = temp_theme_dir("themes");
    let shell_p = dir.join("theme.json");
    let tb_p = dir.join("taskbar-config.json");

    // 1. THANKSOS Obsidian (dark) -> light/white ink (>= 10:1 on #0b1018)
    std::fs::write(
        &shell_p,
        r##"{"shell":"dark","mode":"dark","accent":"#000000"}"##,
    )
    .unwrap();
    std::fs::write(&tb_p, r##"{"accent":false}"##).unwrap();
    let obsidian_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert_eq!(obsidian_ink, (0xff, 0xff, 0xff));
    assert!(
        theme::contrast_ratio_rgb(obsidian_ink, (0x0b, 0x10, 0x18)) >= 10.0,
        "obsidian ink contrast too low: {obsidian_ink:?}"
    );

    // 2. Sky Pastel (light) -> dark ink (>= 7:1 on #e5effb)
    std::fs::write(
        &shell_p,
        r##"{"shell":"light","mode":"light","taskbar_bg":"#e0ebf7","accent":"#5b8def"}"##,
    )
    .unwrap();
    std::fs::write(
        &tb_p,
        r##"{"accent":false,"colors":{"background":"#e5effb","text":"#1e2a38"}}"##,
    )
    .unwrap();
    let sky_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert_ne!(sky_ink, (0xff, 0xff, 0xff));
    assert!(
        theme::contrast_ratio_rgb(sky_ink, (0xe5, 0xef, 0xfb)) >= 7.0,
        "sky pastel ink contrast too low: {sky_ink:?}"
    );

    // 3. Warm Cream -> dark ink (>= 7:1 on #efe4d2)
    std::fs::write(
        &shell_p,
        r##"{"shell":"light","mode":"light","taskbar_bg":"#efe4d2","accent":"#c85a32"}"##,
    )
    .unwrap();
    std::fs::write(
        &tb_p,
        r##"{"accent":false,"colors":{"background":"#efe4d2","text":"#2c241e"}}"##,
    )
    .unwrap();
    let warm_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert!(
        theme::contrast_ratio_rgb(warm_ink, (0xef, 0xe4, 0xd2)) >= 7.0,
        "warm cream ink contrast too low: {warm_ink:?}"
    );

    // 4. Sakura Pastel -> dark ink (>= 7:1 on #fae8f0)
    std::fs::write(
        &shell_p,
        r##"{"shell":"light","mode":"light","taskbar_bg":"#fae8f0","accent":"#d96b90"}"##,
    )
    .unwrap();
    std::fs::write(
        &tb_p,
        r##"{"accent":false,"colors":{"background":"#fae8f0","text":"#2e222b"}}"##,
    )
    .unwrap();
    let sakura_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert!(
        theme::contrast_ratio_rgb(sakura_ink, (0xfa, 0xe8, 0xf0)) >= 7.0,
        "sakura pastel ink contrast too low: {sakura_ink:?}"
    );

    // 5. Latte Linen -> dark ink (>= 7:1 on #e5dac9)
    std::fs::write(
        &shell_p,
        r##"{"shell":"light","mode":"light","taskbar_bg":"#e5dac9","accent":"#5e7a52"}"##,
    )
    .unwrap();
    std::fs::write(
        &tb_p,
        r##"{"accent":false,"colors":{"background":"#e5dac9","text":"#261e18"}}"##,
    )
    .unwrap();
    let latte_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert!(
        theme::contrast_ratio_rgb(latte_ink, (0xe5, 0xda, 0xc9)) >= 7.0,
        "latte linen ink contrast too low: {latte_ink:?}"
    );

    // 6. Plain shell: "light" (no taskbar background) -> crisp dark ink (0x1a, 0x1d, 0x26)
    std::fs::write(&shell_p, r##"{"shell":"light"}"##).unwrap();
    std::fs::write(&tb_p, r##"{}"##).unwrap();
    let plain_light_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert_eq!(plain_light_ink, (0x1a, 0x1d, 0x26));
    for bg in [
        (0xe5, 0xef, 0xfb),
        (0xef, 0xe4, 0xd2),
        (0xfa, 0xe8, 0xf0),
    ] {
        assert!(
            theme::contrast_ratio_rgb(plain_light_ink, bg) >= 7.0,
            "plain light ink contrast too low on {bg:?}"
        );
    }

    // 7. Low-contrast colors.text on light taskbar falls back to contrast_ink
    std::fs::write(&shell_p, r##"{"shell":"light"}"##).unwrap();
    std::fs::write(
        &tb_p,
        r##"{"colors":{"background":"#e5effb","text":"#ffffff"}}"##,
    )
    .unwrap();
    let fallback_ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert!(theme::contrast_ratio_rgb(fallback_ink, (0xe5, 0xef, 0xfb)) >= 7.0);

    // 8. Accent taskbar uses contrast_ink(accent_rgb)
    std::fs::write(&shell_p, r##"{"shell":"dark","accent":"#ffd700"}"##).unwrap();
    std::fs::write(&tb_p, r##"{"accent":true}"##).unwrap();
    assert_eq!(
        clipboard_tray_ink_from_files(&shell_p, &tb_p),
        theme::contrast_ink((0xff, 0xd7, 0x00))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_light_theme_argb32_pixmap_paints_dark_ink_not_white() {
    let dir = temp_theme_dir("pixmap");
    let shell_p = dir.join("theme.json");
    let tb_p = dir.join("taskbar-config.json");
    std::fs::write(&shell_p, r##"{"shell":"light"}"##).unwrap();
    std::fs::write(
        &tb_p,
        r##"{"colors":{"background":"#e5effb","text":"#1e2a38"}}"##,
    )
    .unwrap();

    let ink = clipboard_tray_ink_from_files(&shell_p, &tb_p);
    assert_eq!(ink, (0x1e, 0x2a, 0x38));
    let maps = build_clipboard_pixmaps_ink(ink);
    assert_eq!(maps.len(), 2);

    // Clip top pixel (6, 1) and three interior lines (y = 6, 9, 12 at x = 6) on 16x16
    for (x, y) in [(6usize, 1usize), (6, 6), (6, 9), (6, 12)] {
        let off = (y * 16 + x) * 4;
        let px = &maps[0].2[off..off + 4];
        assert_eq!(px, &[0xff, ink.0, ink.1, ink.2]);
        assert_ne!(px, &[0xff, 0xff, 0xff, 0xff]);
    }

    // Verify 32x32 also paints dark ink (never pure white) on opaque pixels
    let opaque_32: Vec<&[u8; 4]> = maps[1]
        .2
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] == 0xff)
        .collect();
    assert!(!opaque_32.is_empty());
    assert!(opaque_32
        .iter()
        .all(|p| (p[1], p[2], p[3]) == (ink.0, ink.1, ink.2)));

    let _ = std::fs::remove_dir_all(&dir);
}
