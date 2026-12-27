// Tests moved from src/editor.rs (module `tests`). Compiled only in test builds.
use super::*;

const BLUE: (u8, u8, u8) = (0x00, 0x63, 0xe1);
const RED: (u8, u8, u8) = (0xe8, 0x11, 0x23);

/// 120x40 grey BGRA test image.
fn grey_canvas() -> StrokeCanvas {
    let (w, h) = (120u32, 40u32);
    let base = [0x80u8, 0x80, 0x80, 0xff].repeat((w * h) as usize);
    StrokeCanvas::new(base, w, h, 8.0)
}

fn px(c: &StrokeCanvas, x: u32, y: u32) -> (u8, u8, u8) {
    let i = ((y * c.w + x) * 4) as usize;
    (c.composited[i + 2], c.composited[i + 1], c.composited[i])
}

#[test]
fn test_release_point_keeps_stroke_tail_without_motion() {
    // A quick flick: press at x=10, release at x=100, no motion processed in between
    // (they were coalesced into the same batch as the release). The whole line must exist.
    let mut c = grey_canvas();
    c.begin((10.0, 20.0), BLUE);
    assert!(c.end((100.0, 20.0)), "release point must extend the stroke");
    assert!(!c.is_drawing());
    assert_eq!(px(&c, 55, 20), BLUE, "middle of the flick");
    assert_eq!(px(&c, 98, 20), BLUE, "tail of the flick");
    assert_eq!(c.stroke_count(), 1);
    // A release on the same spot as the last point paints nothing new.
    c.begin((10.0, 5.0), RED);
    assert!(!c.end((10.0, 5.0)));
    assert_eq!(c.stroke_count(), 2);
}

#[test]
fn test_undo_redo_restore_exact_pixels() {
    let mut c = grey_canvas();
    let blank = c.composited.clone();
    c.begin((10.0, 10.0), BLUE);
    c.extend((60.0, 30.0));
    c.end((110.0, 10.0));
    let one = c.composited.clone();
    c.begin((5.0, 35.0), RED);
    c.end((115.0, 35.0));
    let two = c.composited.clone();
    assert_ne!(one, two);

    assert!(c.undo());
    assert_eq!(c.composited, one, "undo #1 restores the 1-stroke pixels exactly");
    assert!(c.undo());
    assert_eq!(c.composited, blank, "undo #2 restores the original image exactly");
    assert!(!c.undo(), "nothing left to undo");
    assert!(c.can_redo());
    assert!(c.redo());
    assert_eq!(c.composited, one, "redo #1");
    assert!(c.redo());
    assert_eq!(c.composited, two, "redo #2");
    assert!(!c.redo(), "nothing left to redo");
}

#[test]
fn test_new_stroke_clears_redo_and_undo_waits_for_release() {
    let mut c = grey_canvas();
    c.begin((10.0, 10.0), BLUE);
    c.end((50.0, 10.0));
    assert!(c.undo());
    assert!(c.can_redo());
    c.begin((10.0, 30.0), RED);
    assert!(!c.can_redo(), "a new stroke ends the redo history");
    assert!(!c.undo(), "no undo in the middle of a stroke");
    assert!(!c.redo(), "no redo in the middle of a stroke");
    c.end((60.0, 30.0));
    assert!(!c.redo());
    assert_eq!(c.stroke_count(), 1);
    assert!(!c.extend((70.0, 30.0)), "extend after release must not paint");
}

#[test]
fn test_fit_pinned_size_keeps_aspect_and_never_panics() {
    // 4K full-screen snip at 200 %: max 3600x2400 -> must stay 16:9, not 3600x2160.
    let (w, h) = fit_pinned_size(3840, 2160, 1.0, 96, 72, 3600, 2400);
    assert_eq!((w, h), (3600, 2025));
    // Small snips stay 1:1, tiny ones grow to the minimum.
    assert_eq!(fit_pinned_size(400, 300, 1.0, 96, 72, 3600, 2400), (400, 300));
    assert_eq!(fit_pinned_size(10, 10, 1.0, 96, 72, 3600, 2400), (96, 72));
    // Zoom 4x is capped by the max box with one factor (still 2:1).
    assert_eq!(fit_pinned_size(1000, 500, 4.0, 96, 72, 3600, 2400), (3600, 1800));
    // Screen smaller than the minimum, zero / NaN inputs: no panic, never 0.
    assert_eq!(fit_pinned_size(500, 500, 1.0, 96, 72, 50, 40), (50, 40));
    let (w, h) = fit_pinned_size(0, 0, f32::NAN, 96, 72, 0, 0);
    assert!(w >= 1 && h >= 1);
}

#[test]
fn test_toolbar_min_width_fits_swatches_and_buttons() {
    let n = EDITOR_BUTTONS.len() as i32;
    for &(s, scale) in &[(58, 2.0f32), (29, 1.0), (16, 1.0), (90, 3.0)] {
        let min_w = editor_toolbar_min_width(s, scale);
        let pad_x = (s / 3).max(6);
        let gap = (s / 5).max(4);
        let swatches_end = pad_x + 6 * (s + gap);
        let btn_w = (64.0 * scale).round() as i32;
        let btn_gap = (6.0 * scale).round() as i32;
        let total_btns = n * btn_w + (n - 1) * btn_gap;
        let bx = (min_w - pad_x - total_btns).max(swatches_end + gap);
        assert!(bx >= swatches_end + gap, "buttons must not overlap the swatches");
        assert!(bx + total_btns <= min_w, "Paint button clipped at s={s}");
    }
}

#[test]
fn test_undo_enabled_tracks_strokes() {
    let mut c = grey_canvas();
    assert_eq!(c.stroke_count(), 0, "fresh editor: Undo greyed");
    c.begin((10.0, 10.0), BLUE);
    c.end((40.0, 10.0));
    assert_eq!(c.stroke_count(), 1);
    assert!(c.undo());
    assert_eq!(c.stroke_count(), 0, "after the last undo Undo is greyed again");
}

#[test]
fn test_redo_key_chords() {
    assert!(!is_redo_key(0x007a, false)); // Ctrl+Z = undo
    assert!(!is_redo_key(0x005a, false));
    assert!(is_redo_key(0x007a, true)); // Ctrl+Shift+Z
    assert!(is_redo_key(0x005a, true));
    assert!(is_redo_key(0x0079, false)); // Ctrl+Y
    assert!(is_redo_key(0x0059, true));
}

#[test]
fn test_pinned_close_fires_only_on_matching_mouseup() {
    let rc = PxRect::new(170, 4, 22, 22);
    assert!(pinned_close_should_fire(true, 1, rc, 180, 14));
    assert!(!pinned_close_should_fire(true, 1, rc, 20, 14));
    assert!(!pinned_close_should_fire(false, 1, rc, 180, 14));
    assert!(!pinned_close_should_fire(true, 3, rc, 180, 14));
}
