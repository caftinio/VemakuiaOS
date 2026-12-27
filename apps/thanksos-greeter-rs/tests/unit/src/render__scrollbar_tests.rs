// Tests moved from src/render.rs (module `scrollbar_tests`). Compiled only in test builds.
use super::*;

#[test]
#[ignore = "locale list cut"]
fn lang_picker_scrollbar_supports_thumb_drag_and_track_jump() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut model = GreeterModel::new(1920, 1080, 1.5, GreeterConfig::default());
    model.state = ViewState::Signin;
    model.slide = 1.0;
    model.open_menu = OpenMenu::Language;
    model.recompute_rects(&mut text);
    let sb = model.lang_scrollbar.expect("language menu scrollbar");
    assert!(sb.max_scroll > 0);
    assert_eq!(model.hit(sb.track_x + 1, sb.thumb_y + 2).as_deref(), Some("langmenu_sb"));

    // Press on thumb: no jump, smooth drag to end and back to top (even horizontally off-track)
    assert!(model.lang_sb_press(sb.track_x + 1, sb.thumb_y + 2));
    assert_eq!(model.lang_scroll, 0);
    assert!(model.lang_sb_drag(sb.track_y + sb.track_h + 40));
    assert_eq!(model.lang_scroll, sb.max_scroll as usize);
    assert!(model.lang_sb_drag(sb.track_y - 40));
    assert_eq!(model.lang_scroll, 0);
    assert!(model.lang_sb_release());

    // Press on lower track jumps immediately
    model.recompute_rects(&mut text);
    let sb2 = model.lang_scrollbar.expect("language menu scrollbar after reset");
    assert!(model.lang_sb_press(sb2.hit_x + 1, sb2.track_y + sb2.track_h - 2));
    assert!(model.lang_scroll > 0);
    assert!(model.lang_sb_release());
}
