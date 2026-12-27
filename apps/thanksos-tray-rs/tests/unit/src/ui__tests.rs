// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_fit_size_matches_python_suite() {
    // 4K at 200% (1920 x 1034 free) -> 720 x 860
    assert_eq!(fit_size(720, 860, 1920, 1034, 0.9), (720, 860));
    // 1080p at 100% (1920 x 1040) -> 720 x 860
    assert_eq!(fit_size(720, 860, 1920, 1040, 0.9), (720, 860));
    // 1366 x 728 laptop -> 720 x 655
    assert_eq!(fit_size(720, 860, 1366, 728, 0.9), (720, 655));
    // 1280 x 720 at 150% (853 x 450 free) -> 720 x 405
    assert_eq!(fit_size(720, 860, 853, 450, 0.9), (720, 405));
}

#[test]
fn test_popup_spot_below_and_above_clamping() {
    let area = LRect::new(0, 0, 1366, 768);
    // Room below -> opens directly beneath field
    let field_top = LRect::new(400, 120, 250, 36);
    assert_eq!(popup_spot(field_top, 250, 74, area), (400, 156));
    // Near bottom edge -> opens ABOVE field, inside screen!
    let field_bot = LRect::new(400, 720, 250, 36);
    let (px, py) = popup_spot(field_bot, 250, 74, area);
    assert_eq!(px, 400);
    assert_eq!(py, 720 - 74);
    assert!(py >= area.y && py + 74 <= area.bottom());
    // Near right edge -> clamped inside right edge
    let field_right = LRect::new(1200, 200, 250, 36);
    let (rx, _) = popup_spot(field_right, 250, 74, area);
    assert_eq!(rx, 1366 - 250);
}

#[test]
fn test_strips_dynamic_height_for_40_icons_never_cuts_off() {
    // Mirrors Wave B2 test: 40 icons (27 bar, 13 overflow) at width 900 then 600
    let l900 = Layout::compute(900, 420, false, 27, 13, 40, 2);
    let per900 = (((l900.content_w - 16) / 2 - 12) / STRIP_CELL).max(1) as usize;
    let rows900 = 27usize.div_ceil(per900) as i32;
    assert_eq!(24 + l900.tb_box.h + 4, 24 + 12 + rows900 * STRIP_CELL + 4);

    let l600 = Layout::compute(600, 420, false, 27, 13, 40, 2);
    let per600 = (((l600.content_w - 16) / 2 - 12) / STRIP_CELL).max(1) as usize;
    let rows600 = 27usize.div_ceil(per600) as i32;
    assert!(rows600 > rows900);
    assert_eq!(24 + l600.tb_box.h + 4, 24 + 12 + rows600 * STRIP_CELL + 4);
    assert!(l600.scrollbar_visible);
}

#[test]
fn test_tiny_and_huge_windows_never_panic() {
    // Window shrunk below the min-size hint by the WM while content still scrolls
    for vh in [0, 1, 5, 23, 24, 25] {
        for vw in [0, 1, 50, 119] {
            let l = Layout::compute(vw, vh, true, 40, 40, 100, 6);
            assert!(l.scrollbar_visible);
            for sy in [-10, 0, l.max_scroll(), l.max_scroll() + 999] {
                let t = l.scrollbar_thumb(sy);
                assert!(t.h >= 0 && t.h <= vh.max(1), "vw {vw} vh {vh} sy {sy}: {t:?}");
            }
        }
    }
    // Empty everything
    let l = Layout::compute(720, 860, false, 0, 0, 0, 0);
    assert_eq!(l.max_scroll(), 0);
    assert_eq!(l.scrollbar_thumb(0).h, 860);
    // Huge lists
    let big = Layout::compute(320, 240, false, 5000, 5000, 5000, 5000);
    assert!(big.content_h > 0 && big.max_scroll() > 0);
    assert_eq!(fit_size(720, 860, 0, 0, 0.9), (320, 240));
    assert_eq!(fit_size(720, 860, -50, -50, 0.9), (320, 240));
}

#[test]
fn test_popup_spot_bigger_than_area_stays_on_top_left() {
    let area = LRect::new(100, 50, 300, 200);
    let (x, y) = popup_spot(LRect::new(150, 100, 250, 36), 900, 900, area);
    assert_eq!((x, y), (100, 50));
}

#[test]
fn test_main_loop_timeout_sleeps_until_refresh_not_500ms() {
    assert_eq!(main_loop_timeout_ms(true, Duration::ZERO), -1);
    assert_eq!(main_loop_timeout_ms(false, Duration::ZERO), 2500);
    assert_eq!(main_loop_timeout_ms(false, Duration::from_millis(1000)), 1500);
    // Sub-ms remainder rounds up instead of a 0 ms spin
    assert_eq!(main_loop_timeout_ms(false, Duration::from_micros(2_499_400)), 1);
    assert_eq!(main_loop_timeout_ms(false, Duration::from_secs(60)), 1);
}

#[test]
fn test_demo_interactions_toggle_choose_place_forget() {
    let mut app = TrayApp::new(2.0, true, Some(ThemeMode::Dark));
    assert!(app.state.as_ref().unwrap().hide_new);
    app.on_toggle_hide_new();
    assert!(!app.state.as_ref().unwrap().hide_new);

    // Move alpha to overflow
    app.on_choose("alpha", Choice::Notify, false);
    assert_eq!(
        app.apps.iter().find(|a| a.id == "alpha").unwrap().choice,
        Choice::Notify
    );

    // Place alpha back on taskbar first
    app.on_place("alpha", vec!["alpha".into(), "gamma".into()]);
    assert_eq!(
        app.apps.iter().find(|a| a.id == "alpha").unwrap().choice,
        Choice::Show
    );
    assert_eq!(app.apps[0].id, "alpha");

    // Turn system icon solarclock on
    app.on_choose("bar:solarclock", Choice::Show, true);
    assert_eq!(
        app.sysi
            .iter()
            .find(|s| s.id == "bar:solarclock")
            .unwrap()
            .choice,
        Choice::Show
    );

    // Forget offline beta
    app.on_forget("beta");
    assert!(app.apps.iter().all(|a| a.id != "beta"));
}
