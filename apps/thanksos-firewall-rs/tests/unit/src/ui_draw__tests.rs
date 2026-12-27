// Tests moved from src/ui_draw.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::shm_surface::ShmSurface;

#[test]
fn test_stroke_rounded_rect_clipped_all_four_edges_card_and_pill() {
    let bg = (0x06, 0x07, 0x09);
    let border = (0x38, 0x98, 0xff);
    let px_rgb = |surf: &ShmSurface, x: usize, y: usize| -> (u8, u8, u8) {
        let idx = (y * surf.width() as usize + x) * 4;
        let buf = surf.pixels();
        (buf[idx + 2], buf[idx + 1], buf[idx])
    };

    for (label, radius) in [("card (r=12)", 12), ("full pill (r=30)", 30)] {
        // Test both unclipped fast path and clipped SDF path (via slightly smaller clip on one corner)
        let mut surf = ShmSurface::new_offscreen(200, 60);
        surf.clear(bg);
        let rect = UiRect::new(0, 0, 200, 60);
        let clip = UiRect::new(0, 0, 199, 60); // forces local SDF loop (vis != rect)
        stroke_rounded_rect_clipped(&mut surf, rect, radius, 2, clip, border);

        for (edge, x, y) in [
            ("top-center", 100usize, 0usize),
            ("bottom-center", 100, 59),
            ("left-center", 0, 30),
        ] {
            let got = px_rgb(&surf, x, y);
            assert!(
                got.0.abs_diff(border.0) <= 2
                    && got.1.abs_diff(border.1) <= 2
                    && got.2.abs_diff(border.2) <= 2,
                "{label} clipped {edge} ({x},{y}) expected {border:?}, got {got:?}"
            );
        }

        // Full unclipped check including right-center (199, 30)
        let mut surf2 = ShmSurface::new_offscreen(200, 60);
        surf2.clear(bg);
        stroke_rounded_rect_clipped(&mut surf2, rect, radius, 2, rect, border);
        let right_px = px_rgb(&surf2, 199, 30);
        assert!(
            right_px.0.abs_diff(border.0) <= 2
                && right_px.1.abs_diff(border.1) <= 2
                && right_px.2.abs_diff(border.2) <= 2,
            "{label} unclipped right-center (199,30) expected {border:?}, got {right_px:?}"
        );
    }
}
