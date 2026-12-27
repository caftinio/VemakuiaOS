// Tests moved from src/ui_dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn double_click_needs_the_same_row_within_the_window() {
    assert!(is_double_click(Some(("user", 2, 1000)), ("user", 2, 1400)));
    assert!(is_double_click(Some(("list", 0, u32::MAX - 100)), ("list", 0, 200)), "server time wraps");
    assert!(!is_double_click(None, ("user", 2, 1000)));
    assert!(!is_double_click(Some(("user", 2, 1000)), ("user", 3, 1100)));
    assert!(!is_double_click(Some(("user", 2, 1000)), ("system", 2, 1100)));
    assert!(!is_double_click(Some(("user", 2, 1000)), ("user", 2, 1000 + DOUBLE_CLICK_MS + 1)));
}

#[test]
fn enter_becomes_a_left_click_in_the_default_button() {
    let Event::ButtonPress(bp) = click_at_center(42, Rect::new(100, 200, 150, 48), 7) else {
        panic!("not a button press");
    };
    assert_eq!((bp.event, bp.detail, bp.time), (42, 1, 7));
    assert_eq!((bp.event_x, bp.event_y), (175, 224));
    assert!(Rect::new(100, 200, 150, 48).contains(bp.event_x as i32, bp.event_y as i32));
}

#[test]
fn group_frames_grow_with_their_text() {
    // Fits: the designed height stays.
    assert_eq!(fit_group_height(344, 100, 380, 20), 344);
    // A three-line clock error pushed the note to 520: the frame now reaches past it.
    assert_eq!(fit_group_height(344, 100, 520, 20), 440);
}

#[test]
fn helper_hint_reads_as_one_sentence() {
    let t = helper_reason_text(sysbus::INSTALL_HINT);
    assert!(t.ends_with("installer (it reads the boot menu, which only root may read, and changes it)."), "{t}");
    assert!(!t.contains(". ("));
    assert_eq!(helper_reason_text("No helper"), "No helper (it reads the boot menu, which only root may read, and changes it).");
}

#[test]
fn visual_effects_scrollbar_supports_thumb_drag_and_track_jump() {
    let mut st = EffScrollState {
        scroll: 0,
        max_scroll: 10,
        list: Rect::new(20, 100, 400, 200),
        sb: VScrollbar::from_counts(404, 103, 12, 194, 8, 18, 0, 20, 14),
        hover: false,
        drag: None,
    };
    let sb = st.sb.expect("effects scrollbar");
    assert!(st.on_press(sb.track_x + 2, sb.thumb_y + 4));
    assert!(st.drag.is_some());
    assert!(st.on_motion(sb.track_x - 40, sb.track_y + sb.track_h + 30));
    assert_eq!(st.scroll, 10);
    assert!(st.on_motion(sb.track_x + 40, sb.track_y - 30));
    assert_eq!(st.scroll, 0);
    assert!(st.on_release(sb.track_x, sb.track_y));
    assert!(st.drag.is_none());
    assert!(st.on_press(sb.hit_x + 1, sb.track_y + sb.track_h - 4));
    assert!(st.scroll > 5);
    assert!(st.on_release(sb.hit_x + 1, sb.track_y + sb.track_h - 4));
}
