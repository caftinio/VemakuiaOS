// Tests moved from src/emoji.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_rect_phys_snaps_edges_at_every_scale() {
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        // A row of cells: each starts exactly where the previous one ended.
        let mut prev_right = None;
        for i in 0..12 {
            let r = rect_phys(Rect::new(EMOJI_PAD + i * EMOJI_CELL, 7, EMOJI_CELL, 13), scale);
            if let Some(pr) = prev_right {
                assert_eq!(r.x, pr, "seam at {scale} cell {i}");
            }
            prev_right = Some(r.x + r.w);
            assert_eq!(r.y, (7.0 * scale).round() as i32);
            assert_eq!(r.y + r.h, (20.0 * scale).round() as i32);
        }
    }
}

#[test]
fn test_emoji_search_categories_tone_and_recents_persistence() {
    let tmp = std::env::temp_dir().join(format!("thanksos-clip-emoji-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut st = EmojiPickerState::open(tmp.clone());

    // Categories populated
    assert_eq!(st.cat_headers().len(), 10); // Recent + 9 emoji categories
    assert!(!st.items.is_empty());

    // Live search in Emoji tab
    st.filter = "fire".into();
    st.rebuild();
    assert!(st.items.iter().any(|i| i.text.contains('🔥')));

    // Skin tone modifier
    assert_eq!(with_tone("👋", 0), "👋");
    assert_eq!(with_tone("👋", 1), "👋🏻");
    assert_eq!(with_tone("👋", 5), "👋🏿");
    st.cycle_tone();
    assert_eq!(st.tone, 1);

    // Kaomoji tab search
    st.filter.clear();
    st.set_tab(1);
    assert!(st.items.len() >= 40);
    st.filter = "shrug".into();
    st.rebuild();
    assert!(st.items.iter().any(|i| i.text.contains("ツ")));

    // Symbols tab categories (Math, Arrows, Currency, Greek, Shapes/Box)
    st.filter.clear();
    st.set_tab(2);
    assert_eq!(st.cat_headers().len(), 9); // Recent + 8 symbol categories
    st.filter = "arrow".into();
    st.rebuild();
    assert!(st.items.iter().any(|i| i.text == "→"));

    // Recents persistence across reload
    st.remember("🔥");
    st.remember("→");
    let st2 = EmojiPickerState::open(tmp.clone());
    assert_eq!(st2.recent, vec!["→".to_string(), "🔥".to_string()]);
    assert_eq!(st2.tone, 1);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_emoji_scrollbar_hit_thumb_drag_and_track_jump() {
    let tmp = std::env::temp_dir().join(format!("thanksos-clip-emoji-sb-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut st = EmojiPickerState::open(tmp.clone());
    // Kaomoji tab has 40+ items so it always overflows the viewport
    st.set_tab(1);
    let sb = st.scrollbar().expect("scrollable kaomoji list");
    assert!(sb.max_scroll > 0);
    assert!(sb.thumb_h >= thanksos_common_rs::scrollbar::VScrollbar::MIN_THUMB_PX);
    assert!(sb.hit_w >= 16);
    // Hit test in physical pixels at 1.5x hits Scrollbar
    let scale = 1.5f32;
    assert_eq!(
        st.hit_test(((sb.track_x + 1) as f32 * scale).round() as i32, ((sb.thumb_y + 4) as f32 * scale).round() as i32, scale),
        Some(EmojiHit::Scrollbar)
    );
    // Thumb drag and clamping
    let (grab, jumped) = sb.on_press(sb.track_x + 1, sb.thumb_y + 4).expect("thumb press");
    assert_eq!(jumped, None);
    assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 100, grab), sb.max_scroll);
    assert_eq!(sb.drag_scroll(sb.track_y - 100, grab), 0);
    // Track click jump
    let (_, jumped2) = sb.on_press(sb.hit_x + 1, sb.track_y + sb.track_h - 4).expect("track press");
    assert!(jumped2.unwrap() > sb.max_scroll / 2);
    let _ = fs::remove_dir_all(&tmp);
}
