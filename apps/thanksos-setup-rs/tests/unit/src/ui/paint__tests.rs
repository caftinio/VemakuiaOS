// Tests moved from src/ui/paint.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn wrap_breaks_long_paths_and_cjk_without_truncation() {
    let Some(mut text) = TextEngine::new(None) else { return };
    let mut surf = ShmSurface::new_offscreen(400, 100);
    let mut p = Painter {
        surf: &mut surf,
        text: &mut text,
        s: 1.0,
        pal: Palette::new(false),
        modern: true,
        pointer: None,
        pressed: None,
        clip_y: None,
    };
    let path = "/tmp/thanksos-setup-root-0123456789abcdef/usr/lib/firmware/nvidia/595.45.04/gsp_tu10x.bin";
    let max_w = 180.0;
    let lines = p.wrap(path, 12.0, false, max_w);
    assert!(lines.len() >= 3, "long path should wrap across multiple lines, got {lines:?}");
    assert_eq!(lines.concat(), path, "every character of the path must be preserved");
    for l in &lines {
        assert!(p.text_w(l, 12.0, false) <= max_w + 1.0, "wrapped line {l:?} exceeds max_w={max_w}");
    }

    let prefixed = format!("Failed to write {path}");
    let lines2 = p.wrap(&prefixed, 12.0, false, max_w);
    assert!(lines2.len() >= 4, "prefixed long path should wrap cleanly: {lines2:?}");
    assert!(lines2.join(" ").contains("gsp_tu10x.bin") || lines2.concat().contains("gsp_tu10x.bin"));

    let cjk = "これはスペースを含まない長い日本語のエラーメッセージで文字境界で折り返されます";
    let cjk_lines = p.wrap(cjk, 12.0, false, 120.0);
    assert!(cjk_lines.len() >= 2, "unspaced CJK text must wrap across lines: {cjk_lines:?}");
    assert_eq!(cjk_lines.concat(), cjk, "every CJK character must be preserved");
}

#[test]
fn optical_ink_centering_within_1px_at_200_percent() {
    let Some(mut text) = TextEngine::new(None) else { return };
    let s = 2.0f32;
    let pal = Palette::new(false);
    for (lbl, r, sz, bold) in [
        ("1", Rect::new(26, 10, 24, 24), 12.5, true),
        ("en", Rect::new(10, 10, 34, 20), 11.0, true),
        ("EFI", Rect::new(10, 10, 38, 18), 10.5, true),
        ("NVMe", Rect::new(10, 10, 52, 20), 11.0, true),
        ("Dry run", Rect::new(10, 10, 140, 26), 11.5, true),
    ] {
        let mut surf = ShmSurface::new_offscreen(400, 120);
        surf.clear(pal.card);
        {
            let mut p = Painter {
                surf: &mut surf,
                text: &mut text,
                s,
                pal,
                modern: true,
                pointer: None,
                pressed: None,
                clip_y: None,
            };
            p.text_center_ink(r, lbl, sz, bold, pal.text, 4.0);
        }
        let (rx, ry, rw, rh) = ((r.x as f32 * s).round() as usize, (r.y as f32 * s).round() as usize, (r.w as f32 * s).round() as usize, (r.h as f32 * s).round() as usize);
        let stride = surf.width() as usize;
        let buf = surf.pixels();
        let mut min_y = usize::MAX;
        let mut max_y = 0usize;
        for py in ry..(ry + rh) {
            for px in rx..(rx + rw) {
                let o = (py * stride + px) * 4;
                if (buf[o + 2], buf[o + 1], buf[o]) != pal.card {
                    min_y = min_y.min(py);
                    max_y = max_y.max(py);
                }
            }
        }
        assert!(min_y <= max_y, "no ink drawn for {lbl:?}");
        let top_gap = min_y - ry;
        let bot_gap = (ry + rh - 1) - max_y;
        assert!(
            top_gap.abs_diff(bot_gap) <= 1,
            "{lbl:?}: top_gap={top_gap} vs bot_gap={bot_gap} (> 1 px at 200%)"
        );
    }
}
