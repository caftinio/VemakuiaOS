// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::layout::sr;

fn px(s: &ShmSurface, x: i32, y: i32) -> Rgb {
    let i = ((y as u32 * s.width() + x as u32) * 4) as usize;
    let p = s.pixels();
    (p[i + 2], p[i + 1], p[i])
}

/// Toolbar buttons, list headers and the widest sizes and dates fit in English and
/// Ukrainian at every scale, also in the smallest window.
#[ignore = "locale pack cut"]
#[test]
fn labels_fit_in_en_and_uk_at_every_scale() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    text.set_mode(TextMode::HardPixel);
    let ui = FontRole::UiRegular;
    for loc in ["en", "uk"] {
        for s in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let ctx = format!("{loc} at {s}");
            let btn_w = button_widths(&mut text, s, loc);
            let (w, h) = layout::window_size(s, layout::MIN_W, layout::MIN_H);
            let lay = Layout::new(w, h, s, btn_w);
            let pad = snap(10.0, s);
            for (i, a) in ACTIONS.into_iter().enumerate() {
                let r = lay.buttons[i];
                assert!(text.measure_width(action_label_in(a, loc), 12.0, s, ui) + 2 * pad <= r.2 + 1, "{:?}, {ctx}", a);
                if i > 0 {
                    assert!(lay.buttons[i - 1].0 + lay.buttons[i - 1].2 < r.0, "buttons overlap, {ctx}");
                }
            }
            assert!(lay.buttons[3].0 + lay.buttons[3].2 < lay.search.0, "buttons run into the search field, {ctx}");
            assert!(text.measure_width(i18n::tr_locale(loc, "Search"), 12.0, s, ui) + 2 * snap(8.0, s) <= lay.search.2, "{ctx}");
            let inset = snap(8.0, s);
            for (i, head) in list_heads_in(loc).iter().enumerate() {
                assert!(text.measure_width(head, 12.0, s, ui) <= lay.cols[i].2 - 2 * inset, "{head}, {ctx}");
            }
            for n in [1023, 1023 * 1024 - 1, 99 * 1024 + 1000, 1023 * 1024 * 1024 * 1024] {
                let v = model::format_size_in(loc, n);
                assert!(text.measure_width(&v, 12.0, s, ui) <= lay.cols[1].2 - 2 * inset, "{v}, {ctx}");
            }
            let date = "2026-12-10 23:59";
            assert!(text.measure_width(date, 12.0, s, ui) <= lay.cols[3].2 - 2 * inset, "{ctx}");
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn viewer_text_is_ukrainian() {
    let russian = |t: &str| t.chars().any(|c| matches!(c, '\u{44b}' | '\u{42b}' | '\u{44d}' | '\u{42d}' | '\u{451}' | '\u{401}' | '\u{44a}' | '\u{42a}'));
    let mut pairs = 0;
    for src in [include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui.rs")), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/model.rs")), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/layout.rs"))] {
        assert!(!russian(src));
        let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
        for chunk in code.split("tl(\"").skip(1).chain(code.split("tl_in(loc, \"").skip(1)) {
            let mut it = chunk.splitn(3, "\", \"");
            let (Some(_), Some(rest)) = (it.next(), it.next()) else { continue };
            let uk = rest.split('"').next().unwrap();
            assert!(uk.chars().any(|c| ('а'..='я').contains(&c) || ('А'..='Я').contains(&c) || "іїєґІЇЄҐ".contains(c)), "{uk}");
            pairs += 1;
        }
        for marker in ["i18n::tr(\"", "i18n::tr_locale(loc, \""] {
            for chunk in code.split(marker).skip(1) {
                let en = chunk.split('"').next().unwrap();
                assert_ne!(i18n::tr_dyn_locale("uk", en), en, "{en}");
            }
        }
    }
    assert!(pairs >= 25, "{pairs}");
}

#[test]
fn glyphs_are_hard_pixel_and_symmetric() {
    for s in [1.0, 1.5, 2.0] {
        let mut surf = ShmSurface::new_offscreen(80, 80);
        surf.clear((255, 255, 255));
        lock_glyph(&mut surf, sr(0.0, 0.0, 24.0, 22.0, s), s, (0, 0, 0));
        let mut colours = HashSet::new();
        let mut ink = 0;
        for y in 0..80 {
            for x in 0..80 {
                let c = px(&surf, x, y);
                colours.insert(c);
                ink += usize::from(c == (0, 0, 0));
            }
        }
        assert_eq!(colours.len(), 2, "two colours only at {s}");
        assert!(ink > 20);
        let mut surf = ShmSurface::new_offscreen(40, 40);
        surf.clear((255, 255, 255));
        warn_glyph(&mut surf, 4, 20, 6, WARN_RED);
        assert_eq!(px(&surf, 10, 14), WARN_RED, "apex");
        assert_eq!(px(&surf, 4, 26), WARN_RED, "base left");
        assert_eq!(px(&surf, 16, 26), WARN_RED, "base right");
    }
}

#[test]
fn list_scrollbar_supports_thumb_drag_and_track_jump() {
    for s in [1.0, 1.5, 2.0] {
        let (w, h) = layout::window_size(s, layout::DEFAULT_W, layout::DEFAULT_H);
        let lay = Layout::new(w, h, s, [90.0, 90.0, 70.0, 70.0]);
        let vis = lay.list_rows();
        assert!(list_scrollbar_geom(&lay, vis, 0, s).is_none());
        let total = vis + 40;
        let sb = list_scrollbar_geom(&lay, total, 0, s).expect("scrollbar when overflowing");
        assert_eq!(sb.max_scroll, 40);
        // Press on thumb: no jump, smooth drag to bottom and back to top.
        let (grab, jumped) = sb.on_press(sb.track_x + 1, sb.thumb_y + 2).expect("thumb press");
        assert_eq!(jumped, None);
        assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 40, grab), 40);
        assert_eq!(sb.drag_scroll(sb.track_y - 40, grab), 0);
        // Press on lower track: jumps directly and hands back a valid drag grab offset.
        let (grab2, jumped2) = sb.on_press(sb.hit_x + 1, sb.track_y + sb.track_h - 4).expect("track press");
        assert!(jumped2.unwrap() > 20);
        assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h, grab2), 40);
    }
}
