// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_idle_loop_sleeps_without_timeout() {
    // Nothing timed and inotify available: poll(2) blocks until an event (0 idle wakeups).
    assert_eq!(poll_timeout_ms(false, Duration::ZERO, false, Duration::ZERO), -1);
    assert_eq!(
        poll_timeout_ms(false, Duration::from_secs(99), false, Duration::from_secs(99)),
        -1
    );
}

#[test]
fn test_poll_timeout_tracks_next_tick() {
    assert_eq!(
        poll_timeout_ms(true, Duration::from_millis(300), false, Duration::ZERO),
        700
    );
    // Overdue tick: never 0 (busy loop) and never negative (infinite wait).
    assert_eq!(poll_timeout_ms(true, Duration::from_secs(5), false, Duration::ZERO), 1);
    // No inotify: the 500 ms theme fallback wins when it is sooner.
    assert_eq!(
        poll_timeout_ms(true, Duration::ZERO, true, Duration::from_millis(100)),
        400
    );
    assert_eq!(poll_timeout_ms(false, Duration::ZERO, true, Duration::ZERO), 500);
}

#[test]
fn w4_network_optical_baseline_vscrollbar_and_resize_clamp() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = UiState::new(
        crate::model::NetworkSnapshot::default(),
        Some("isolated".into()),
        ViewMode::Main { page: "ethernet".into() },
        "status".into(),
        "tiles".into(),
        false,
    );
    st.scroll_y = 240;
    let pal = NetPalette::resolve(Some("dark"));
    let mut icons = NetIconCache::new();

    // Overflowing viewport produces interactive VScrollbar with hit_w >= 16 and thumb >= 24
    let mut surf_small = ShmSurface::new_offscreen(760, 260);
    render::render_and_clamp(&mut surf_small, &mut text, &mut icons, &mut st, &pal, 1.0);
    if let Some(sb) = st.vscroll {
        assert!(sb.hit_w >= 16, "hit width {} < 16", sb.hit_w);
        assert!(sb.thumb_h >= thanksos_common_rs::scrollbar::VScrollbar::min_thumb_px(sb.track_w, sb.track_h));
        let (grab, jumped) = sb.on_press(sb.hit_x + 1, sb.thumb_y + sb.thumb_h / 2).expect("thumb press");
        assert!(jumped.is_none());
        assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 300, grab), sb.max_scroll);
    }

    // Tall viewport: resize-grow clamps scroll_y to 0 and re-renders non-stale frame
    let mut surf_tall = ShmSurface::new_offscreen(1000, 2000);
    render::render_and_clamp(&mut surf_tall, &mut text, &mut icons, &mut st, &pal, 1.0);
    assert!(st.vscroll.is_none());
    assert_eq!(st.scroll_y, 0);

    let by = text.optical_baseline_y(20, 30, 12.0, 1.0, thanksos_common_rs::text::FontRole::UiRegular);
    assert!(by > 20 && by < 50);
}

#[test]
fn w4_network_narrow_width_renders_cleanly() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = UiState::new(
        crate::model::NetworkSnapshot::default(),
        Some("isolated".into()),
        ViewMode::Adapters,
        "status".into(),
        "details".into(),
        false,
    );
    let pal = NetPalette::resolve(Some("dark"));
    let mut icons = NetIconCache::new();
    let mut surf = ShmSurface::new_offscreen(380, 420);
    render::render_and_clamp(&mut surf, &mut text, &mut icons, &mut st, &pal, 1.0);
    assert!(surf.pixels().iter().any(|&b| b != 0));
}
