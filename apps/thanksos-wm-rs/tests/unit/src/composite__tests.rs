// Tests moved from src/composite.rs (module `tests`). Compiled only in test builds.
use super::*;

const MATCH: Facts = Facts {
    shown: true, normal: true, fullscreen: false, bypass: false, listed: false, sync_counter: true,
    full_child: true,
};

#[test]
fn predicate_needs_both_protocol_signs_or_a_listed_class() {
    assert!(wanted(true, MATCH));
    assert!(!wanted(false, MATCH), "automatic detection switched off");
    assert!(!wanted(true, Facts { sync_counter: false, ..MATCH }));
    assert!(!wanted(true, Facts { full_child: false, ..MATCH }));
    let listed = Facts { listed: true, sync_counter: false, full_child: false, ..MATCH };
    assert!(wanted(true, listed) && wanted(false, listed));
    assert!(!wanted(true, Facts::default()));
}

#[test]
fn fullscreen_hidden_special_and_bypassing_windows_are_never_redirected() {
    for auto in [false, true] {
        for listed in [false, true] {
            let m = Facts { listed, ..MATCH };
            assert!(!wanted(auto, Facts { fullscreen: true, ..m }));
            assert!(!wanted(auto, Facts { shown: false, ..m }));
            assert!(!wanted(auto, Facts { normal: false, ..m }));
            assert!(!wanted(auto, Facts { bypass: true, ..m }));
        }
    }
}

#[test]
fn full_size_child() {
    assert!(fills(Rect::new(0, 0, 800, 600), (800, 600)));
    assert!(fills(Rect::new(1, 1, 798, 598), (800, 600)));
    assert!(fills(Rect::new(0, 0, 4000, 3000), (800, 600)), "larger than the client");
    assert!(!fills(Rect::new(0, 0, 400, 600), (800, 600)));
    assert!(!fills(Rect::new(700, 500, 800, 600), (800, 600)), "mostly outside");
    assert!(!fills(Rect::new(-1, -1, 1, 1), (800, 600)), "focus helper");
    assert!(!fills(Rect::new(0, 0, 1, 1), (1, 1)));
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

const A: Rect = Rect::new(0, 0, 10, 10);
const B: Rect = Rect::new(20, 5, 10, 10);

#[test]
fn extended_counter_shows_whole_frames_only() {
    let t = Instant::now();
    let mut c = Clock::new(true, 4);
    assert_eq!(c.due(), None);
    assert!(!c.counter(5, t), "painting starts");
    c.damage(A, false, t);
    c.damage(B, false, t + ms(10));
    assert_eq!(c.due(), Some(t + FALLBACK), "held while the client paints");
    assert!(c.counter(6, t + ms(11)), "frame done: show it now");
    assert_eq!(c.take(), Some(Rect::new(0, 0, 30, 15)));
    assert_eq!((c.due(), c.take()), (None, None));
    assert!(!c.counter(8, t + ms(12)), "nothing new to show");
}

fn embedding(value: i64) -> Clock {
    Clock { embedded: true, ..Clock::new(true, value) }
}

/// Recorded on a toolkit window with a web view: the parent's own paint, the counter going even, and
/// only then the child's repaint in two passes of four areas each, reported for the parent too.
#[test]
fn an_embedded_child_settles_after_the_parents_counter() {
    let t = Instant::now();
    let us = |n: u64| t + Duration::from_micros(n);
    let mut c = embedding(878);
    assert!(!c.counter(879, t));
    c.damage(Rect::new(1700, 114, 760, 1228), false, us(100));
    assert!(!c.counter(880, us(13_200)), "the child has not even started");
    assert!(c.settling());
    assert_eq!(c.due(), Some(us(13_200) + SETTLE), "counted from the counter, not from the old damage");
    let bars = [
        Rect::new(0, 0, 2478, 114), Rect::new(0, 114, 1700, 1228), Rect::new(2460, 114, 18, 1228),
        Rect::new(0, 1342, 2478, 98),
    ];
    for (i, r) in bars.iter().cycle().take(16).enumerate() {
        let at = us(13_250 + 20 * i as u64);
        assert!(c.due().unwrap() > at, "nothing is taken before the last bar");
        c.damage(*r, false, at);
    }
    assert_eq!(c.due(), Some(us(13_250 + 20 * 15) + SETTLE));
    assert_eq!(c.take(), Some(Rect::new(0, 0, 2478, 1440)));
    assert!(!c.settling() && c.due().is_none());
}

/// The same window while its counter rests: one repaint stretched over 7.6 ms, the next 26 ms later.
#[test]
fn an_embedded_child_settles_without_any_counter() {
    let t = Instant::now();
    let mut c = embedding(882);
    for us in [0, 3020, 3990, 4430, 6000, 6990, 7110, 7630] {
        let at = t + Duration::from_micros(us);
        assert!(c.due().is_none_or(|d| d > at), "cut in half at {us}");
        c.damage(A, false, at);
    }
    assert_eq!(c.due(), Some(t + Duration::from_micros(7630) + SETTLE));
    assert!(c.due().unwrap() < t + ms(26));
    assert!(!c.settling(), "no frame of the parent waits");
}

/// The pointer moves at 160 Hz and the busy child clears and fills for every step.
#[test]
fn hovering_is_never_cut_between_a_clear_and_its_fill() {
    let t = Instant::now();
    let mut c = embedding(0);
    for i in 0..4 {
        c.damage(A, false, t + ms(6 * i));
        c.damage(A, false, t + ms(6 * i + 3));
    }
    assert_eq!(c.due(), Some(t + ms(21) + GAP), "a moment later than BUSY");
    c.damage(A, false, t + ms(24));
    assert_eq!(c.due(), Some(t + ms(24) + GAP), "the next clear came first");
    c.damage(A, false, t + ms(27));
    assert_eq!(c.due(), Some(t + ms(27) + GAP));
    c.damage(A, false, t + ms(48));
    assert_eq!(c.due(), Some(t + CAP), "the limit counts from the first drawing");
    // Long quiet before BUSY is over: nothing to wait for then.
    c.take();
    c.damage(A, false, t);
    c.damage(A, false, t + ms(13));
    assert_eq!(c.due(), Some(t + BUSY));
}

#[test]
fn nothing_is_shown_in_the_middle_of_a_damage_report() {
    let t = Instant::now();
    for mut c in [embedding(0), Clock::default()] {
        for i in 0..3 {
            c.damage(A, true, t + ms(10 * i));
            assert_eq!(c.due(), Some(t + CAP), "only the limit while more is announced");
        }
        c.damage(B, false, t + ms(21));
        assert_eq!(c.due(), Some(t + ms(21) + GAP));
        assert_eq!(c.take(), Some(Rect::new(0, 0, 30, 15)), "every area of the report");
        assert!(!c.more);
    }
    // A counter that moves on does not cut it either.
    let mut c = embedding(0);
    assert!(!c.counter(2, t));
    c.damage(A, true, t + ms(20));
    assert!(!c.counter(4, t + ms(30)));
    assert!(c.counter(6, t + CAP));
}

/// The parent finishes a frame without drawing anything; the child repaints right after it.
#[test]
fn an_empty_frame_is_held_for_the_childs_repaint() {
    let t = Instant::now();
    let mut c = embedding(2);
    assert!(!c.counter(3, t) && !c.settling(), "still painting");
    assert!(!c.counter(4, t + ms(1)));
    assert!(c.settling());
    assert_eq!(c.due(), Some(t + ms(1) + SETTLE));
    c.damage(A, false, t + ms(5));
    assert_eq!(c.due(), Some(t + ms(5) + SETTLE));
    assert_eq!(c.take(), Some(A));
    // And nothing at all comes.
    assert!(!c.counter(6, t + ms(50)));
    assert_eq!((c.take(), c.settling(), c.due()), (None, false, None));
    // Without an embedded child there is nothing to wait for.
    let mut plain = Clock::new(true, 2);
    assert!(!plain.counter(4, t) && !plain.settling() && plain.due().is_none());
}

#[test]
fn a_child_that_never_pauses_is_still_shown() {
    let t = Instant::now();
    let mut c = embedding(0);
    (0..40).for_each(|i| c.damage(A, false, t + ms(2 * i)));
    assert_eq!(c.due(), Some(t + CAP), "not even a short gap");
    // A client that does not wait for answers: every frame begins before the last one settled.
    let mut c = embedding(0);
    let mut shown = Vec::new();
    for i in 0..20u64 {
        let at = t + ms(8 * i);
        assert!(!c.counter(2 * i as i64 + 1, at));
        c.damage(A, false, at);
        assert!(c.due().unwrap() > at + ms(6), "never in the middle of a frame");
        if c.counter(2 * i as i64 + 2, at + ms(6)) {
            c.take();
            shown.push(i);
        }
    }
    assert_eq!(shown, [3, 7, 11, 15, 19]);
    // The same without a gap before any counter: later, but still between two frames only.
    let mut c = embedding(0);
    let mut shown = Vec::new();
    for i in 0..20u64 {
        let at = t + ms(8 * i);
        assert!(!c.counter(2 * i as i64 + 1, at));
        c.damage(A, false, at);
        c.damage(A, false, at + ms(6));
        assert!(c.due().unwrap() > at + ms(6), "never in the middle of a frame");
        if c.counter(2 * i as i64 + 2, at + ms(6)) {
            c.take();
            shown.push(i);
        }
    }
    assert_eq!(shown, [7, 15]);
}

#[test]
fn without_a_frame_signal_a_pause_decides() {
    let t = Instant::now();
    let mut c = Clock::default();
    c.damage(A, false, t);
    assert_eq!(c.due(), Some(t + ms(12)));
    c.damage(A, false, t + ms(8));
    assert_eq!(c.due(), Some(t + ms(20)), "a repaint some time after a clear is waited for");
    c.damage(A, false, t + ms(19));
    assert_eq!(c.due(), Some(t + ms(24)), "constant drawing still shows 40 frames a second");
}

const HZ144: Duration = Duration::from_nanos(6_944_444);

#[test]
fn resize_requests_hold_the_old_frame_until_answered() {
    let t = Instant::now();
    let mut c = Clock::new(false, 7);
    assert_eq!(c.request(t, HZ144), Some(8));
    assert_eq!(c.request(t + ms(5), HZ144), None, "one at a time");
    c.damage(A, false, t + ms(6));
    assert_eq!(c.due(), Some(t + ms(6) + FALLBACK));
    assert!(c.counter(8, t + ms(7)));
    c.take();
    assert_eq!(c.request(t + ms(8), HZ144), Some(9));
    let retry = c.request(t + ms(8) + FALLBACK, HZ144);
    assert!(retry.is_some_and(|v| v > 9), "timeout fallback must advance monotonically past 9, got {retry:?}");
    let mut e = Clock::new(true, 5);
    let v = e.request(t, HZ144).unwrap();
    assert!(v > 5 && v % 2 == 0);
    e.damage(A, false, t);
    assert!(!e.counter(6, t), "an ordinary frame in between is not the answer");
    assert!(e.counter(v, t));
}

#[test]
fn the_backend_falls_back_to_plain_copies() {
    use Choice::*;
    let pick = |choice| [(true, true), (false, true), (false, false)].map(|(g, p)| Backend::pick(choice, g, p, false).name());
    assert_eq!(pick(Auto), ["present", "present", "copy"], "OpenGL only on request");
    assert_eq!(pick(Glx), ["glx", "copy", "copy"]);
    assert_eq!(pick(Copy), ["copy"; 3]);
    assert_eq!(pick(Present), ["present", "present", "copy"]);
    // A window that flickers under Present on this driver: `auto` copies, explicit choices stay.
    let first = |choice| [(true, true), (false, true), (false, false)].map(|(g, p)| Backend::pick(choice, g, p, true).name());
    assert_eq!(first(Auto), ["copy"; 3]);
    assert_eq!(first(Glx), ["glx", "copy", "copy"]);
    assert_eq!(first(Present), ["present", "present", "copy"]);
    assert_eq!(redirect(true).backend(), Some(Backend::Present));
    assert_eq!(redirect(false).backend(), Some(Backend::Copy));
}

fn redirect(present: bool) -> Redirect {
    let m = Manual {
        back: 1, gc: 2, damage: 3, colormap: None, depth: 24, formats: None, pixmap: None, front: None,
        clock: Clock::default(), followed: true, surface: None, exposed: None, present, serial: 7, flight: None, lost: 0,
    };
    Redirect { win: 9, mode: Mode::Manual, size: (10, 10), manual: Some(m) }
}

#[test]
fn a_presentation_carries_the_unshown_parts_of_those_before_it() {
    let t = Instant::now();
    let f = Flight::next(None, 1, A, t);
    assert_eq!(f, Flight { serial: 1, area: A, since: t });
    let g = Flight::next(Some(f), 2, B, t + ms(3));
    assert_eq!(g, Flight { serial: 2, area: A.union(B), since: t });
    let h = Flight::next(g.after(2, t + ms(5)), 3, B, t + ms(6));
    assert_eq!(h, Flight { serial: 3, area: B, since: t + ms(6) }, "what was shown is not shown again");
    assert_eq!(g.after(1, t + ms(5)), Some(Flight { since: t + ms(5), ..g }), "skipped or shown: 2 still flies");
    assert_eq!(g.after(2, t + ms(5)), None);
    assert!(!g.expired(t + FLIGHT - ms(1)) && g.expired(t + FLIGHT));
}

fn picture(pixmap: Pixmap) -> Picture {
    Picture { pixmap, stale: None, busy: None }
}

#[test]
fn a_picture_in_flight_is_never_written() {
    let mut f = Front::new((100, 50));
    assert_eq!((f.newest(), f.slot()), (None, Slot::Add));
    f.pictures.push(picture(11));
    f.wrote(0, f.all());
    assert_eq!((f.newest(), f.slot()), (Some(11), Slot::Free(0)), "nothing reads it: stay in place");

    // Presented and waiting for its vertical blank: the next frame goes elsewhere.
    f.pictures[0].busy = Some(1);
    assert_eq!(f.slot(), Slot::Add);
    f.pictures.push(picture(12));
    f.wrote(1, A);
    f.pictures[1].busy = Some(2);
    assert_eq!(f.newest(), Some(12));
    f.idle(11, 7);
    assert_eq!(f.slot(), Slot::Add, "an answer for another presentation frees nothing");
    f.idle(11, 1);
    assert_eq!(f.slot(), Slot::Free(0), "ping-pong between the two");

    // It missed what went into the other one meanwhile.
    assert_eq!(f.pictures[0].stale, Some(A));
    f.wrote(0, B);
    assert_eq!((f.pictures[0].stale, f.pictures[1].stale), (None, Some(B)));
}

#[test]
fn pictures_the_server_keeps_are_renewed_not_overwritten() {
    let mut f = Front::new((100, 50));
    for i in 0..MAX_PICTURES {
        assert_eq!(f.slot(), Slot::Add);
        f.pictures.push(picture(20 + i as u32));
        f.wrote(i, A);
        f.pictures[i].busy = Some(i as u32);
    }
    assert_eq!(f.slot(), Slot::Renew(0), "the oldest, never the newest");
    f.idle(21, 1);
    assert_eq!(f.slot(), Slot::Free(1));
}

#[test]
fn answers_wait_for_presentations_only_where_there_are_any() {
    let t = Instant::now();
    let mut r = redirect(true);
    assert_eq!((r.vblank(), r.shown_by(), r.due()), (true, None, None));
    r.manual.as_mut().unwrap().flight = Some(Flight::next(None, 7, A, t));
    assert_eq!((r.shown_by(), r.due()), (Some(7), Some(t + FLIGHT)));
    r.damaged(Rectangle { x: 0, y: 0, width: 5, height: 5 }, false, t);
    assert_eq!(r.due(), Some(t + QUIET), "new damage does not wait for the one in flight");
    r.completed(7, t + ms(5));
    assert_eq!(r.shown_by(), None);
    // With an embedded child the frame is answered by the presentation that is still to come.
    r.set_embedded(true);
    r.manual.as_mut().unwrap().clock.counter(0, t + ms(6));
    assert_eq!((r.shown_by(), r.due()), (Some(8), Some(t + ms(6) + SETTLE)));
    let plain = redirect(false);
    assert_eq!((plain.vblank(), plain.shown_by(), plain.due()), (false, None, None));
}

#[test]
fn expect_anchors_fallback_window_against_older_damage_and_clamps_partial_pixmap() {
    let t = Instant::now();
    let mut c = Clock::new(true, 4);
    // Damage existed before the resize request at t + 35ms.
    c.damage(A, false, t);
    let v = c.request(t + ms(35), HZ144).unwrap();
    assert!(v > 4 && v % 2 == 0);
    // Full 50 ms fallback window must run from t + 35ms, not expire at t + 50ms.
    assert_eq!(c.due(), Some(t + ms(35) + FALLBACK));

    assert_eq!(
        clamp_copy_area(Rect::new(0, 0, 1200, 900), (1000, 700)),
        Some(Rect::new(0, 0, 1000, 700)),
    );
    assert_eq!(clamp_copy_area(Rect::new(1050, 0, 100, 100), (1000, 700)), None);
}

#[test]
fn fullscreen_suspend_toggles_cleanly_on_transitions_only() {
    let mut engine = Engine {
        composite: true,
        damage: true,
        present: true,
        choice: Choice::Auto,
        glx: Glx::Missing,
        screen: Screen {
            number: 0,
            depth: 24,
            root_visual: 0,
            depths: HashMap::new(),
        },
        formats: HashMap::new(),
        fullscreen_suspend: false,
    };
    assert!(!engine.is_fullscreen_suspended());
    assert!(!engine.set_fullscreen_suspend(false));
    assert!(engine.set_fullscreen_suspend(true));
    assert!(engine.is_fullscreen_suspended());
    assert!(!engine.set_fullscreen_suspend(true));
    assert!(engine.set_fullscreen_suspend(false));
    assert!(!engine.is_fullscreen_suspended());
}
