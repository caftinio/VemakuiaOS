// Tests moved from src/titlebar.rs (module `tests`). Compiled only in test builds.
use super::*;

const SLOP: i32 = 12;
const THRESH: i32 = 8;

#[test]
fn double_click_toggles_maximize() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    assert_eq!(s.press(t0, 500, 10, SLOP), CaptionPress::ArmMove);
    s.release();
    assert_eq!(s.press(t0 + Duration::from_millis(200), 502, 11, SLOP), CaptionPress::ToggleMaximize);
    assert!(!s.is_pending(), "a double-click must never also start a move");
}

#[test]
fn double_click_again_restores() {
    // maximize then restore: two full double-clicks in a row both toggle
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    let mut toggles = 0;
    for (ms, x) in [(0u64, 300), (150, 300), (900, 300), (1050, 301)] {
        if s.press(t0 + Duration::from_millis(ms), x, 8, SLOP) == CaptionPress::ToggleMaximize {
            toggles += 1;
        }
        s.release();
    }
    assert_eq!(toggles, 2);
}

#[test]
fn triple_click_does_not_toggle_twice() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    let r: Vec<_> = [0u64, 120, 240]
        .iter()
        .map(|&ms| {
            let k = s.press(t0 + Duration::from_millis(ms), 100, 5, SLOP);
            s.release();
            k
        })
        .collect();
    assert_eq!(r, vec![CaptionPress::ArmMove, CaptionPress::ToggleMaximize, CaptionPress::ArmMove]);
}

#[test]
fn slow_second_click_is_not_double() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    s.press(t0, 100, 5, SLOP);
    s.release();
    assert_eq!(s.press(t0 + CAPTION_DBL_CLICK + Duration::from_millis(1), 100, 5, SLOP), CaptionPress::ArmMove);
}

#[test]
fn far_second_click_is_not_double() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    s.press(t0, 100, 5, SLOP);
    s.release();
    assert_eq!(s.press(t0 + Duration::from_millis(100), 100 + SLOP + 1, 5, SLOP), CaptionPress::ArmMove);
}

#[test]
fn small_jitter_does_not_start_move() {
    let mut s = CaptionState::default();
    s.press(Instant::now(), 400, 10, SLOP);
    assert_eq!(s.motion(403, 12, THRESH), None);
    assert!(s.is_pending());
}

#[test]
fn drag_past_threshold_starts_move_once_from_press_point() {
    let mut s = CaptionState::default();
    s.press(Instant::now(), 400, 10, SLOP);
    assert_eq!(s.motion(400 + THRESH, 10, THRESH), Some(PendingCaptionMove { rx: 400, ry: 10 }));
    assert_eq!(s.motion(450, 30, THRESH), None, "move is handed over only once");
}

#[test]
fn drag_breaks_double_click_pairing() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    s.press(t0, 400, 10, SLOP);
    s.motion(400, 10 + THRESH, THRESH);
    s.release();
    assert_eq!(s.press(t0 + Duration::from_millis(100), 400, 10, SLOP), CaptionPress::ArmMove);
}

#[test]
fn release_disarms_move() {
    let mut s = CaptionState::default();
    s.press(Instant::now(), 400, 10, SLOP);
    s.release();
    assert_eq!(s.motion(600, 100, THRESH), None);
}

#[test]
fn reset_forgets_first_click() {
    let t0 = Instant::now();
    let mut s = CaptionState::default();
    s.press(t0, 400, 10, SLOP);
    s.reset();
    assert_eq!(s.press(t0 + Duration::from_millis(50), 400, 10, SLOP), CaptionPress::ArmMove);
}

#[test]
fn caption_buttons_fire_only_on_matching_mouseup() {
    let mut s = CaptionState::default();
    // Press Close, release outside -> cancelled
    s.press_button(CaptionButton::Close);
    assert_eq!(s.release_button(None), None);
    // Press Close, drag onto Max and release -> cancelled
    s.press_button(CaptionButton::Close);
    assert_eq!(s.release_button(Some("btn:max")), None);
    // Press Close, release on Close -> fires once
    s.press_button(CaptionButton::Close);
    assert_eq!(s.release_button(Some("btn:close")), Some(CaptionButton::Close));
    assert_eq!(s.release_button(Some("btn:close")), None);
    // Focus loss resets armed button
    s.press_button(CaptionButton::Min);
    s.reset();
    assert_eq!(s.release_button(Some("btn:min")), None);
}
