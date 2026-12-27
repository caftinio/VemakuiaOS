// Tests moved from src/render.rs (module `line_edit_mouse_tests`). Compiled only in test builds.
use super::*;

#[test]
fn search_box_click_drag_word_select_and_partial_replace() {
    let mut text = TextEngine::new(None).expect("text engine");
    let s = "hello world";
    let tx = 100;
    let full_w = text.measure_width(s, FONT_LOGICAL_PX, 2.0, FontRole::UiRegular);
    let hello_w = text.measure_width("hello", FONT_LOGICAL_PX, 2.0, FontRole::UiRegular);
    assert_eq!(line_edit_cursor_from_x(&mut text, s, tx, 0, tx - 10, 2.0), 0);
    assert_eq!(line_edit_cursor_from_x(&mut text, s, tx, 0, tx + full_w + 20, 2.0), 11);
    let mid_idx = line_edit_cursor_from_x(&mut text, s, tx, 0, tx + hello_w, 2.0);
    assert_eq!(mid_idx, 5);
    assert_eq!(line_edit_word_bounds(s, 1), (0, 5));
    assert_eq!(line_edit_word_bounds(s, 7), (6, 11));

    let mut ed = LineEditState::from_end(s.to_string());
    // Simulate click at char 6 ('w') and drag to char 11 (end)
    ed.sel_anchor = 6;
    ed.cursor = 11;
    assert_eq!(ed.selected_text(), "world");
    ed.insert_str("thanksos");
    assert_eq!(ed.text, "hello thanksos");
}

#[test]
fn inline_rename_mouse_drag_double_triple_click_shift_and_word_nav() {
    let mut text = TextEngine::new(None).expect("text engine");
    let mut ren = InlineRename::start(0, "summer photo.png", false);
    assert_eq!(ren.selected_text(), "summer photo");

    let rect = (100, 200, 260, 28);
    let pad_x = sp(5, 2.0);
    let summer_w = text.measure_width("summer ", FONT_LOGICAL_PX, 2.0, FontRole::UiRegular);
    let ci_photo = rename_cursor_from_click(&mut text, &ren, rect, rect.0 + pad_x + summer_w, 2.0);
    assert_eq!(ci_photo, 7);

    // Single click places caret and arms drag selection
    assert!(ren.apply_mouse_click(ci_photo, false, 1));
    assert_eq!((ren.sel_anchor, ren.cursor), (7, 7));

    // Drag to end of "photo"
    ren.cursor = 12;
    assert_eq!(ren.selected_text(), "photo");

    // Shift+click extends selection to end of filename
    assert!(ren.apply_mouse_click(16, true, 1));
    assert_eq!(ren.selected_text(), "photo.png");

    // Double-click selects word "summer"
    assert!(!ren.apply_mouse_click(2, false, 2));
    assert_eq!(ren.selected_text(), "summer");

    // Triple-click selects entire filename including extension
    assert!(!ren.apply_mouse_click(2, false, 3));
    assert_eq!(ren.selected_text(), "summer photo.png");

    // Ctrl+Left/Right word navigation & delete_word_forward
    ren.move_home(false);
    ren.move_word_right(false);
    assert_eq!(ren.cursor, 7);
    assert!(ren.delete_word_forward());
    assert_eq!(ren.text, "summer png");
}
