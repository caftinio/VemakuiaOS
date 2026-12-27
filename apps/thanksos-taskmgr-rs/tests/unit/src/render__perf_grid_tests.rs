// Tests moved from src/render.rs (module `perf_grid_tests`). Compiled only in test builds.
use super::*;

/// Gridline columns of physical row `py` inside the box at `(x, w)`: pixels that differ from
/// both neighbours on the left and right like a 1 px line does.
fn line_cols(surf: &ShmSurface, x: i32, w: i32, py: i32) -> Vec<i32> {
    let px = surf.pixels();
    let sw = surf.width() as i32;
    let at = |cx: i32| {
        let i = ((py * sw + cx) * 4) as usize;
        (px[i], px[i + 1], px[i + 2])
    };
    (x + 2..x + w - 2).filter(|&cx| at(cx) != at(cx - 1) && at(cx - 1) == at(cx + 1)).collect()
}

#[test]
fn grid_lines_run_straight_through_the_empty_and_filled_bands() {
    let pal = TmPalette::for_mode(false);
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        for phase in [0usize, 1, 7, 33, 59] {
            let s = |v: i32| (v as f32 * scale).round() as i32;
            let (x, y, w, h) = (s(10), s(10), s(611), s(173));
            let mut surf = ShmSurface::new_offscreen((w + s(20)) as u32, (h + s(20)) as u32);
            // A flat 40 % series filling the lower part of the box.
            let data = vec![40.0f32; 60];
            draw_perf_graph(&mut surf, &pal, x, y, w, h, &data, 60, 100.0, pal.mem, pal.graph_bg, 4, 10, phase, scale, false);
            let top = line_cols(&surf, x, w, y + s(12));
            let low = line_cols(&surf, x, w, y + h - s(6));
            assert!(top.len() >= 3, "{scale} {phase}: {top:?}");
            assert_eq!(top, low, "{scale} {phase}: gridlines of the empty band and the filled band");
        }
    }
}

#[test]
fn grid_rows_sit_on_the_values_and_columns_scroll_with_the_samples() {
    for ih in [100, 171, 215, 344] {
        // Gridline r of 10 is the value (10 - r) * 10 %: where the series puts that value.
        for r in 1..10 {
            let frac = 1.0 - r as f32 / 10.0;
            let py = (ih as f32 - 1.0) - frac * (ih as f32 - 2.0);
            assert_eq!(grid_row_y(ih, r, 10), py.round() as i32, "{ih} {r}");
        }
    }
    for iw in [300, 609, 1219] {
        let dx = iw as f64 / 59.0;
        let c0 = grid_col_xs(iw, 60, 4, 0);
        let c1 = grid_col_xs(iw, 60, 4, 1);
        assert!(c0.iter().all(|&g| g > 0 && g < iw), "{iw}: {c0:?}");
        // One tick later every line moved left by one sample (whole pixels, rounding aside);
        // only a line that entered at the right edge is new.
        for &b in &c1 {
            if (b as f64 + dx) < (iw - 1) as f64 {
                assert!(c0.iter().any(|&a| ((a - b) as f64 - dx).abs() <= 1.0), "{iw}: {b} came from nowhere {c0:?}");
            }
        }
    }
    assert!(grid_col_xs(300, 60, 0, 3).is_empty());
}
