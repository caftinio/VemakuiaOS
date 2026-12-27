// Tests moved from src/assets.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_discover_and_tint_svg_assets() {
    let mut assets = SettingsAssets::new();
    if let Some(p) = assets.find_svg("line", "settings-system") {
        let s = p.to_string_lossy().into_owned();
        let pix = assets.icons.load(&s, 64).expect("decode settings-system.svg");
        assert_eq!(pix.w, 64);
        let nonzero = pix.rgba.as_chunks::<4>().0.iter().filter(|c| c[3] > 0).count();
        assert!(nonzero > 50, "SVG should have visible stroke pixels, got {nonzero}");
    }
}

#[test]
fn test_update_status_glyph_filled_arrowheads() {
    let sz = 88u32;
    let mut surf = ShmSurface::new_offscreen(sz, sz);
    surf.clear((0, 0, 0));
    let col = (0x00, 0x78, 0xd7);
    draw_update_status_glyph(&mut surf, 0, 0, sz as i32, false, col);

    let px = |x: i32, y: i32| -> (u8, u8, u8) {
        let off = ((y as u32 * sz + x as u32) * 4) as usize;
        let p = surf.pixels();
        (p[off + 2], p[off + 1], p[off])
    };

    let s = sz as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let r = s * 0.36;
    // Centroids of top & bottom filled triangular arrowheads must be solidly filled (not hollow chevrons)
    for sign in [1.0f32, -1.0f32] {
        let mx = (cx + sign * (1.047 + 1.021 + 0.468) * r / 3.0).round() as i32;
        let my = (cy - sign * (0.235 + 0.871 + 0.499) * r / 3.0).round() as i32;
        assert_eq!(
            px(mx, my),
            col,
            "arrowhead centroid ({mx}, {my}) must be filled with glyph color"
        );
    }
    // Center stays clear
    assert_eq!(px(44, 44), (0, 0, 0));
}
