// Tests moved from src/glyphs.rs (module `net_glyph_tests`). Compiled only in test builds.
use super::*;

#[test]
fn wired_glyph_has_zero_antialiased_blur_pixels_at_all_scales() {
    let bg: Rgb = (0x10, 0x10, 0x10);
    let ink: Rgb = (0xff, 0xff, 0xff);
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let gh = glyph_height(scale);
        let mut surf = ShmSurface::new_offscreen(64, 64);
        surf.fill_rect(0, 0, 64, 64, bg);
        draw_network_glyph(&mut surf, 32, 32, gh, NetKind::Wired, ink, true);
        let px = surf.pixels();
        let mut lit = 0usize;
        for chunk in px.as_chunks::<4>().0 {
            let rgb = (chunk[2], chunk[1], chunk[0]);
            assert!(
                rgb == bg || rgb == ink,
                "wired glyph at scale={scale} (gh={gh}) produced blurry intermediate pixel {rgb:?}"
            );
            if rgb == ink {
                lit += 1;
            }
        }
        assert!(lit >= 30, "wired glyph at scale={scale} drew too few pixels: {lit}");
    }

    // Optional visual inspection sheet when THANKSOS_DUMP_NET_GLYPHS is set
    if let Ok(out_path) = std::env::var("THANKSOS_DUMP_NET_GLYPHS") {
        let scales = [1.0f32, 1.25, 1.5, 1.75, 2.0];
        let kinds = [
            NetKind::Wired,
            NetKind::Disconnected,
            NetKind::Wifi(4),
            NetKind::Airplane,
        ];
        let cell = 44i32;
        let w = (scales.len() as i32) * cell;
        let h = (kinds.len() as i32) * cell;
        let mut sheet = ShmSurface::new_offscreen(w as u32, h as u32);
        sheet.fill_rect(0, 0, w, h, (0x14, 0x14, 0x14));
        for (r, &kind) in kinds.iter().enumerate() {
            for (c, &sc) in scales.iter().enumerate() {
                let cx = c as i32 * cell + cell / 2;
                let cy = r as i32 * cell + cell / 2;
                draw_network_glyph(&mut sheet, cx, cy, glyph_height(sc), kind, ink, true);
            }
        }
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in sheet.pixels().as_chunks::<4>().0 {
            ppm.push(px[2]);
            ppm.push(px[1]);
            ppm.push(px[0]);
        }
        let _ = std::fs::write(&out_path, ppm);
    }
}
