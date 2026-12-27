// Tests moved from src/scrollbar.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_clamp_len_never_panics_on_tiny_tracks() {
    assert_eq!(clamp_len(50, 24, 200), 50);
    assert_eq!(clamp_len(5, 24, 200), 24);
    assert_eq!(clamp_len(500, 24, 200), 200);
    // min > max: capped instead of panicking
    assert_eq!(clamp_len(3, 48, 10), 10);
    assert_eq!(clamp_len(3, 48, 0), 1);
    assert_eq!(clamp_len(3, 48, -7), 1);
}

#[test]
fn test_vscrollbar_thumb_and_track_drag() {
    let sb = VScrollbar::compute(290, 100, 6, 400, 400, 1200, 0, 24, 14).unwrap();
    assert_eq!(sb.max_scroll, 800);
    assert_eq!(sb.hit_w, 14);
    assert_eq!(sb.hit_x, 282);
    assert_eq!(sb.thumb_y, 100);
    // Click on thumb (inside wider hit strip to the left of visual track)
    let (grab, jump) = sb.on_press(284, 120).unwrap();
    assert_eq!(grab, 20);
    assert_eq!(jump, None);
    // Drag down to bottom
    assert_eq!(sb.drag_scroll(500, grab), 800);
    // Drag above top clamps to 0
    assert_eq!(sb.drag_scroll(50, grab), 0);
    // Click on track below thumb jumps immediately
    let (grab2, jump2) = sb.on_press(292, 400).unwrap();
    assert_eq!(grab2, sb.thumb_h / 2);
    assert!(jump2.unwrap() > 400);
}

#[test]
fn test_vscrollbar_none_when_content_fits() {
    assert!(VScrollbar::compute(100, 0, 6, 400, 400, 400, 0, 24, 14).is_none());
    assert!(VScrollbar::compute(100, 0, 6, 400, 400, 200, 0, 24, 14).is_none());
}

#[test]
fn test_hscrollbar_drag() {
    let sb = HScrollbar::compute(0, 500, 400, 6, 400, 1000, 0, 24, 14).unwrap();
    assert_eq!(sb.max_scroll, 600);
    assert_eq!(sb.hit_h, 14);
    let (grab, jump) = sb.on_press(300, 495).unwrap();
    assert!(jump.unwrap() > 300);
    assert_eq!(sb.drag_scroll(400, grab), 600);
}

#[test]
fn test_vscrollbar_min_thumb_px_floors_and_caps_to_track() {
    assert_eq!(VScrollbar::MIN_THUMB_PX, 24);
    assert_eq!(VScrollbar::min_thumb_px(6, 400), 24);
    assert_eq!(VScrollbar::min_thumb_px(16, 400), 32);
    // Tiny track caps below 24 px cleanly without underflow.
    assert_eq!(VScrollbar::min_thumb_px(6, 10), 10);
    // Zero and negative tracks return 0.
    assert_eq!(VScrollbar::min_thumb_px(6, 0), 0);
    assert_eq!(VScrollbar::min_thumb_px(6, -12), 0);
}

#[test]
fn test_vscrollbar_clamp_scroll_px_and_optional() {
    assert_eq!(VScrollbar::clamp_scroll_px(-40, 400, 1200), 0);
    assert_eq!(VScrollbar::clamp_scroll_px(350, 400, 1200), 350);
    assert_eq!(VScrollbar::clamp_scroll_px(9999, 400, 1200), 800);
    assert_eq!(VScrollbar::clamp_scroll_px(250, 400, 300), 0);

    let sb = VScrollbar::compute(290, 0, 6, 400, 400, 1200, 500, 24, 14).unwrap();
    let mut scroll = 950;
    VScrollbar::clamp_to_optional(&mut scroll, Some(&sb));
    assert_eq!(scroll, 800);

    scroll = -25;
    VScrollbar::clamp_to_optional(&mut scroll, Some(&sb));
    assert_eq!(scroll, 0);

    // Resize-grow so content fits -> scrollbar becomes None and stale scroll resets to 0.
    scroll = 450;
    let fitted = VScrollbar::compute(290, 0, 6, 1200, 1200, 1200, scroll, 24, 14);
    assert!(fitted.is_none());
    VScrollbar::clamp_to_optional(&mut scroll, fitted.as_ref());
    assert_eq!(scroll, 0);
}
