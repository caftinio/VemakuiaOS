// Tests moved from src/render.rs (module `sdf_icon_tests`). Compiled only in test builds.
use super::*;

#[test]
fn sdf_footer_icons_render_antialiased_ring_and_chevrons() {
    let mut surf = ShmSurface::new_offscreen(120, 60);
    surf.fill_rect(0, 0, 120, 60, (255, 255, 255));
    draw_sdf_circled_chevron(&mut surf, 30.0, 30.0, 14.5, true, (0, 0, 0), (0, 0, 0), None, 2.0);
    draw_sdf_dropdown_chevron(&mut surf, 90.0, 30.0, (0, 0, 0), 2.0);

    let px = surf.pixels();
    let mut solid_circled = 0usize;
    let mut aa_circled = 0usize;
    for y in 10..50 {
        for x in 10..50 {
            let r = px[(y * 120 + x) * 4 + 2];
            if r == 0 {
                solid_circled += 1;
            } else if r < 255 {
                aa_circled += 1;
            }
        }
    }
    assert!(solid_circled > 40, "expected solid ring+chevron core pixels, got {solid_circled}");
    assert!(aa_circled > 20, "expected smooth AA edge pixels on circled chevron, got {aa_circled}");

    let mut solid_drop = 0usize;
    let mut aa_drop = 0usize;
    for y in 20..40 {
        for x in 75..105 {
            let r = px[(y * 120 + x) * 4 + 2];
            if r == 0 {
                solid_drop += 1;
            } else if r < 255 {
                aa_drop += 1;
            }
        }
    }
    assert!(solid_drop > 10, "expected solid dropdown chevron pixels, got {solid_drop}");
    assert!(aa_drop > 10, "expected smooth AA edge pixels on dropdown chevron, got {aa_drop}");
}
