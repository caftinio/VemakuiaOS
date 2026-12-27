// Tests moved from src/render.rs (module `toast_tests`). Compiled only in test builds.
use super::*;

pub(crate) const PROBE: &str = "Link probe: EDID verified on /dev/i2c-5; live HDMI SCDC register probe unavailable on this GPU I2C bridge (using EDID-declared TMDS character rate and FRL capability only)";

/// Fixed 7 px per character: wrapping is checked without fonts.
fn mono(t: &str) -> i32 {
    t.chars().count() as i32 * 7
}

fn words(lines: &[String]) -> Vec<String> {
    lines.iter().flat_map(|l| l.split_whitespace().map(str::to_string)).collect()
}

#[test]
fn long_diagnostic_wraps_on_word_boundaries_without_truncation() {
    assert!(PROBE.chars().count() >= 160, "a 160+ character diagnostic");
    let max_w = 70 * 7;
    let lines = wrap_toast_text(&mut mono, PROBE, max_w, TOAST_MAX_LINES);
    assert!((2..=3).contains(&lines.len()), "{lines:?}");
    assert!(lines.iter().all(|l| mono(l) <= max_w), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains('…')), "nothing cut: {lines:?}");
    // Every word comes back whole and in order: no break in the middle of a word.
    let orig: Vec<String> = PROBE.split_whitespace().map(str::to_string).collect();
    assert_eq!(words(&lines), orig);
    assert!(lines.concat().contains("(using"), "the tail the old one-line toast lost");
}

#[test]
fn short_message_stays_on_one_line() {
    let lines = wrap_toast_text(&mut mono, "Display settings saved", 400, TOAST_MAX_LINES);
    assert_eq!(lines, vec!["Display settings saved".to_string()]);
}

#[test]
fn overflow_ends_with_an_ellipsis_after_a_whole_word() {
    let max_w = 30 * 7;
    let lines = wrap_toast_text(&mut mono, PROBE, max_w, 2);
    assert_eq!(lines.len(), 2);
    let last = lines.last().unwrap();
    assert!(last.ends_with('…') && mono(last) <= max_w, "{lines:?}");
    let stem = last.trim_end_matches('…');
    let orig: Vec<&str> = PROBE.split_whitespace().collect();
    let got: Vec<&str> = lines[0].split_whitespace().chain(stem.split_whitespace()).collect();
    assert_eq!(got, orig[..got.len()].to_vec(), "only whole words before the …");
}

#[test]
fn overlong_single_words_are_split_to_fit() {
    let path = "/sys/devices/pci0000:00/0000:00:03.1/0000:0b:00.0/drm/card1/card1-HDMI-A-1/i2c-5";
    let lines = wrap_toast_text(&mut mono, path, 20 * 7, TOAST_MAX_LINES);
    assert!(lines.iter().all(|l| mono(l) <= 20 * 7), "{lines:?}");
    assert_eq!(lines.len(), 3);
    assert!(lines[2].ends_with('…'));
    assert!(wrap_toast_text(&mut mono, "", 100, 3).is_empty());
    assert_eq!(wrap_toast_text(&mut mono, "word", 0, 0).len(), 1, "never panics on zero sizes");
}

#[test]
fn toast_height_grows_with_lines_and_stays_in_the_pane() {
    let Some(mut text) = TextEngine::new(None) else { return };
    for scale in [1.0_f32, 2.0] {
        let s = |v: i32| sc(v, scale);
        let one = status_toast_layout(&mut text, "Saved", s(700), s(800), scale);
        assert_eq!(one.lines.len(), 1);
        let long = status_toast_layout(&mut text, PROBE, s(560), s(800), scale);
        assert!((2..=3).contains(&long.lines.len()), "{:?}", long.lines);
        assert!(long.h > one.h);
        assert!(long.lines.iter().all(|l| !l.contains('…')), "{:?}", long.lines);
        // A very short pane keeps the toast to a strip and ends it with "…".
        let short = status_toast_layout(&mut text, PROBE, s(560), s(90), scale);
        assert_eq!(short.lines.len(), 1);
        assert!(short.h <= s(90));
    }
}

#[test]
fn pure_black_accent_swatch_gets_a_clear_ring_on_dark_pages() {
    let black = (0, 0, 0);
    let (ring, w) = swatch_outline(black, false, false, 2.0).expect("ring on a dark page");
    assert_eq!((ring, w), ((0x9a, 0xa6, 0xb8), 3));
    assert_eq!(swatch_outline(black, false, false, 1.0).unwrap().1, 2, "at least 2 px");
    let (hover, _) = swatch_outline(black, false, true, 2.0).unwrap();
    assert!(hover.0 > ring.0 && hover.1 > ring.1 && hover.2 > ring.2, "brighter on hover");
    // The ring stands out against every dark page colour and the black fill.
    for page in [(0x0b, 0x10, 0x18), (0x1e, 0x1e, 0x1e), (0x20, 0x20, 0x20), (0, 0, 0)] {
        assert!(theme::contrast_ratio_rgb(ring, page) >= 3.0, "{page:?}");
    }
    assert!(swatch_outline((0x10, 0x18, 0x20), false, false, 2.0).is_some(), "near-black too");
    assert!(swatch_outline(theme::DEFAULT_ACCENT_RGB, false, false, 2.0).is_none(), "coloured swatches stay plain");
    assert!(swatch_outline(black, true, false, 2.0).is_none());
    let (light_ring, _) = swatch_outline((0xff, 0xff, 0xff), true, false, 2.0).unwrap();
    assert!(theme::contrast_ratio_rgb(light_ring, (0xff, 0xff, 0xff)) >= 3.0, "white on a light page");
    // Every accent swatch the grid draws uses it (Pure Black is in the list).
    assert!(ACCENT_SWATCHES.contains(&"#000000"));
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/render.rs"));
    assert!(src.contains("swatch_outline(rgb, pal.light, is_hov, scale)"));
    // Rendered like the grid does: the ring pixel is light, the inside black.
    let mut surf = ShmSurface::new_offscreen(100, 100);
    surf.clear((0x1e, 0x1e, 0x1e));
    surf.fill_rect(10, 10, 80, 80, black);
    surf.stroke_rect(10, 10, 80, 80, w, ring);
    let px = |x: u32, y: u32| {
        let o = ((y * surf.width() + x) * 4) as usize;
        (surf.pixels()[o + 2], surf.pixels()[o + 1], surf.pixels()[o])
    };
    assert_eq!((px(11, 50), px(50, 50)), (ring, black));
}
