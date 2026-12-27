// Tests moved from src/dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_event_window_routes_foreign_events_and_selection_requests() {
    use x11rb::protocol::xproto::{ExposeEvent, SelectionRequestEvent};
    let expose = Event::Expose(ExposeEvent {
        response_type: 12,
        sequence: 0,
        window: 0x42,
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        count: 0,
    });
    assert_eq!(event_window(&expose), Some(0x42));
    // Selection requests carry no "our window" and must always reach the host.
    let sel = Event::SelectionRequest(SelectionRequestEvent {
        response_type: 30,
        sequence: 0,
        time: 0,
        owner: 0x42,
        requestor: 0x77,
        selection: 1,
        target: 2,
        property: 3,
    });
    assert_eq!(event_window(&sel), None);
    // The default host drops everything and never asks the dialog to close.
    let mut h = NoHost;
    h.foreign_event(sel);
    let mut fds = Vec::new();
    h.wait_fds(&mut fds);
    assert!(fds.is_empty());
    assert!(!h.wants_close());
}

#[test]
fn test_focus_restore_target_prefers_parent_then_previous() {
    let (root, modal) = (0x100, 0x500);
    assert_eq!(focus_restore_target(0x200, root, 0x300, modal), Some(0x200));
    assert_eq!(focus_restore_target(0, root, 0x300, modal), Some(0x300));
    assert_eq!(focus_restore_target(root, root, 0x300, modal), Some(0x300));
    // PointerRoot (1) / None (0) / root / the modal itself are never focus targets
    assert_eq!(focus_restore_target(0, root, 1, modal), None);
    assert_eq!(focus_restore_target(0, root, 0, modal), None);
    assert_eq!(focus_restore_target(0, root, root, modal), None);
    assert_eq!(focus_restore_target(0, root, modal, modal), None);
}

#[test]
fn test_held_buttons_tracking_swallows_trailing_release() {
    use x11rb::protocol::xproto::{ButtonPressEvent, ButtonReleaseEvent};
    let win = 0x42;
    let press = Event::ButtonPress(ButtonPressEvent { event: win, detail: 1, ..Default::default() });
    let release = Event::ButtonRelease(ButtonReleaseEvent { event: win, detail: 1, ..Default::default() });
    let other = Event::ButtonRelease(ButtonReleaseEvent { event: 0x99, detail: 1, ..Default::default() });
    let held = update_held_buttons(0, &press, win);
    assert_eq!(held, 1 << 1);
    assert_eq!(update_held_buttons(held, &other, win), held, "other windows don't count");
    assert_eq!(update_held_buttons(held, &release, win), 0);
}

fn three_buttons() -> [DlgRect; 3] {
    [DlgRect::new(10, 10, 80, 28), DlgRect::new(100, 10, 80, 28), DlgRect::new(190, 10, 80, 28)]
}

#[test]
fn test_button_press_then_release_inside_fires() {
    let rects = three_buttons();
    let mut click = ButtonClick::default();
    click.press(hit_index(&rects, 120, 20));
    assert!(click.is_armed());
    assert_eq!(click.shown(Some(1)), Some(1), "armed button drawn pressed while hovered");
    assert_eq!(click.release(hit_index(&rects, 150, 30)), Some(1), "release on the same button fires");
    assert!(!click.is_armed(), "release always disarms");
}

#[test]
fn test_button_press_drag_off_release_cancels() {
    let rects = three_buttons();
    let mut click = ButtonClick::default();
    click.press(hit_index(&rects, 20, 20));
    assert_eq!(click.shown(None), None, "dragged off: no longer drawn pressed");
    assert_eq!(click.release(hit_index(&rects, 400, 200)), None, "release outside cancels");
    // Press on one button, release on another: nothing fires.
    click.press(hit_index(&rects, 20, 20));
    assert_eq!(click.shown(Some(2)), None);
    assert_eq!(click.release(hit_index(&rects, 200, 20)), None);
    // Drag off and back on before releasing still fires, like any push button.
    click.press(hit_index(&rects, 200, 20));
    assert_eq!(click.release(hit_index(&rects, 260, 30)), Some(2));
}

#[test]
fn test_button_release_without_press_never_fires() {
    let rects = three_buttons();
    let mut click = ButtonClick::default();
    // The trailing release of the click that opened the dialog must not activate anything.
    assert_eq!(click.release(hit_index(&rects, 20, 20)), None);
    // A press on empty space arms nothing.
    click.press(hit_index(&rects, 5, 5));
    assert!(!click.is_armed());
    assert_eq!(click.release(hit_index(&rects, 20, 20)), None);
}

#[test]
fn test_pressed_shade_differs_from_rest() {
    let pal = DlgPalette::for_mode(true);
    for (bg, style) in [(pal.btn_hover, BtnStyle::Standard), (pal.accent_hover, BtnStyle::Primary), (pal.danger_hover, BtnStyle::Danger)] {
        assert_ne!(pressed_shade(bg, pal.accent, style), bg);
    }
}

static APP_HANDLER_HITS: AtomicUsize = AtomicUsize::new(0);
extern "C" fn fake_app_handler(_: libc::c_int) {
    APP_HANDLER_HITS.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn test_term_chain_sets_abort_and_keeps_app_handler() {
    // SIGUSR2 stands in for SIGTERM so the test binary is never at risk.
    let sig = libc::SIGUSR2;
    unsafe {
        libc::signal(sig, fake_app_handler as *const () as usize as libc::sighandler_t);
    }
    clear_dialog_abort();
    assert!(chain_signal(sig), "real app handler gets chained");
    assert!(!chain_signal(sig), "chaining is idempotent");
    unsafe {
        libc::raise(sig);
    }
    assert!(dialog_abort_requested(), "abort flag set by the signal");
    assert_eq!(APP_HANDLER_HITS.load(Ordering::SeqCst), 1, "app handler still runs");
    clear_dialog_abort();
    unsafe {
        libc::signal(sig, libc::SIG_IGN);
    }
    // Ignored / default signals are never chained
    assert!(!chain_signal(sig));
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
    }
    assert!(!chain_signal(sig));
}

#[test]
fn test_dlg_palette_contrast_extremes_and_canonical_logo_colors() {
    assert_eq!(THANKSOS_LOGO_BLUE, shm_surface::THANKSOS_LOGO_BLUE);
    assert_eq!(THANKSOS_LOGO_YELLOW, shm_surface::THANKSOS_LOGO_YELLOW);
    assert_eq!(THANKSOS_LOGO_BLUE, (0x38, 0xbd, 0xf8));
    assert_eq!(THANKSOS_LOGO_YELLOW, (0xff, 0xd7, 0x00));

    // Pure black accent on Dark mode and pure white accent on Light mode must stay visible
    for (light, hex) in [
        (false, "#000000"),
        (true, "#ffffff"),
        (false, "#000000"),
        (true, "#000000"),
        (false, "#000000"),
        (true, "#000000"),
    ] {
        let pal = DlgPalette::for_mode_accent(light, hex);
        assert!(
            theme::contrast_ratio_rgb(pal.accent, pal.bg) >= 3.5,
            "light={light} accent={hex} failed bg contrast"
        );
        assert!(
            theme::contrast_ratio_rgb(pal.accent, pal.btn_bg) >= 3.5,
            "light={light} accent={hex} failed btn_bg contrast"
        );
        assert_eq!(pal.accent_ink, theme::contrast_ink(pal.accent));
    }
}
