// Tests moved from src/framesync.rs (module `tests`). Compiled only in test builds.
use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn counter_values_keep_their_sign_and_width() {
    assert_eq!(join(Int64 { hi: 1, lo: 2 }), (1 << 32) + 2);
    assert_eq!(join(Int64 { hi: -1, lo: u32::MAX }), -1);
}

#[test]
fn frame_messages_carry_both_halves_low_first() {
    let value = (7 << 32) | 0xffff_fff0;
    assert_eq!(drawn_data(value, (3 << 32) | 9), [0xffff_fff0, 7, 9, 3, 0]);
    assert_eq!(timings_data(value, Duration::from_micros(6250)), [0xffff_fff0, 7, 0, 6250, 0]);
    assert_eq!(timings_data(1, Duration::from_nanos(976_563))[3], 977, "1024 Hz rounds, never truncates");
    assert_eq!(timings_data(1, Duration::from_nanos(250_000))[3], 250);
    assert_eq!(timings_data(1, Duration::from_nanos(6_944_444))[3], 6944);
    let (a, b) = (monotonic_us(), monotonic_us());
    assert!(a > 0 && b >= a);
}

#[test]
fn answers_come_at_once_after_a_pause_and_paced_in_a_row() {
    let t = Instant::now();
    let mut p = Pace::default();
    p.finished(2, DIRECT, None, t);
    assert_eq!(p.take(t), Some(2), "first frame: no waiting");
    p.finished(4, DIRECT, None, t + ms(1));
    assert_eq!(p.take(t + ms(16)), None, "a fast client is held to the pace");
    assert_eq!(p.take(t + ms(18)), Some(4));
    p.finished(6, DIRECT, None, t + ms(19));
    assert_eq!(p.owed.unwrap().at, t + 2 * DIRECT, "a late wake-up does not slow the pace down");
    assert_eq!(p.take(t + ms(60)), Some(6));
    p.finished(8, DIRECT, None, t + ms(200));
    assert_eq!(p.take(t + ms(200)), Some(8), "after a pause at once again");
    assert_eq!(p.take(t + ms(900)), None, "one answer per frame");
}

#[test]
fn a_presented_frame_is_answered_when_shown_or_after_the_limit() {
    let t = Instant::now();
    let mut p = Pace::default();
    p.finished(2, ms(6), Some(u32::MAX), t);
    p.shown(u32::MAX - 1, t + ms(1));
    assert_eq!(p.take(t + ms(2)), None, "an older presentation");
    p.shown(0, t + ms(3));
    assert_eq!(p.take(t + ms(3)), Some(2), "a newer one counts, across the wrap too");
    p.finished(4, ms(6), Some(5), t + ms(4));
    assert_eq!(p.take(t + ms(53)), None);
    assert_eq!(p.take(t + ms(4) + LATEST), Some(4), "never shown: the client is not left frozen");
}

#[test]
fn refresh_interval_of_modes() {
    let mode = |dot_clock, htotal, vtotal| randr::ModeInfo { dot_clock, htotal, vtotal, ..Default::default() };
    assert_eq!(mode_interval(&mode(148_500_000, 2200, 1125)), Some(Duration::from_nanos(16_666_667)));
    assert_eq!(mode_interval(&mode(1_425_600_000, 4000, 2227)), Some(Duration::from_nanos(6_248_597)));
    assert_eq!(mode_interval(&mode(0, 0, 0)), None, "virtual screens");
    assert_eq!(mode_interval(&mode(1, 4000, 2000)), None);
    let twice = randr::ModeInfo { mode_flags: ModeFlag::INTERLACE, ..mode(74_250_000, 2200, 1125) };
    assert_eq!(mode_interval(&twice), Some(Duration::from_nanos(16_666_667)));
    // Faster than 1000 Hz is a real mode, never rejected (the GTK pace would drop to 60 Hz).
    assert_eq!(mode_interval(&mode(2_304_000_000, 2000, 1125)), Some(Duration::from_nanos(976_563)));
    assert_eq!(mode_interval(&mode(1_680_000_000, 800, 525)), Some(Duration::from_nanos(250_000)));
    // Slower than 20 Hz keeps the 60 Hz brake.
    assert_eq!(mode_interval(&mode(10_000_000, 2200, 1125)), None);
}

fn crtc(x: i32, w: u32, period_ns: u64) -> CrtcRate {
    CrtcRate { x, y: 0, w, h: 2160, period_ns }
}

fn watch(extended: bool, value: i64) -> Watch {
    Watch {
        counter: 10,
        alarm: 20,
        extended,
        value,
        pace: Pace::default(),
        pending_sync: None,
        last_requested: None,
        rect: None,
    }
}

#[test]
fn each_output_paces_its_own_windows_and_the_fastest_is_the_fallback() {
    let outputs = vec![crtc(0, 3840, 6_944_444), crtc(3840, 1920, 16_666_667), crtc(5760, 1920, 976_563)];
    assert_eq!(fastest_interval(&outputs), Duration::from_nanos(976_563));
    assert_eq!(fastest_interval(&[]), DIRECT, "no RandR: direct drawing pace");
    assert_eq!(fastest_interval(&[crtc(0, 10, 0), crtc(0, 10, 2_000_000_000)]), DIRECT, "corrupt periods");
    let on = |x, w| interval_for_rect(&outputs, Rect::new(x, 100, w, 800));
    assert_eq!(on(100, 1200), Duration::from_nanos(6_944_444), "144 Hz monitor");
    assert_eq!(on(4000, 1200), Duration::from_nanos(16_666_667), "60 Hz monitor");
    assert_eq!(on(6000, 800), Duration::from_nanos(976_563), "1024 Hz monitor");
    assert_eq!(on(3000, 1200), Duration::from_nanos(6_944_444), "mostly on the 144 Hz one");
    assert_eq!(on(-9000, 100), Duration::from_nanos(976_563), "off every output: the fastest");
    // The same through a FrameSync: per window, from its rect; unknown rect = fastest.
    let mut fs = FrameSync { available: true, refresh: DIRECT, crtcs: Vec::new(), watches: HashMap::new() };
    fs.set_outputs(outputs);
    assert_eq!(fs.refresh(), Duration::from_nanos(976_563));
    fs.watches.insert(5, watch(true, 0));
    let t = Instant::now();
    fs.finished(5, 2, false, None, t);
    assert_eq!(fs.owed_period(), Some(Duration::from_nanos(976_563)), "unknown rect: the fastest");
    fs.watches.get_mut(&5).unwrap().pace.take(t);
    fs.place(5, Rect::new(4000, 0, 800, 600));
    assert_eq!(fs.owed_period(), None);
    fs.finished(5, 4, false, None, t);
    assert_eq!(fs.due(), Some(t + Duration::from_nanos(16_666_667)), "a 60 Hz window is not answered at 1024 Hz");
    assert_eq!(fs.owed_period(), Some(Duration::from_nanos(16_666_667)));
    // One output: no lookup at all, the single period.
    fs.set_outputs(vec![crtc(0, 3840, 6_944_444)]);
    assert_eq!(fs.period_for_rect(Rect::new(-50_000, 0, 1, 1)), Duration::from_nanos(6_944_444));
}

#[test]
fn sync_request_values_stay_monotonic_and_respect_timeout() {
    // Basic counter: 0 -> 1, and if a timeout occurs before ack, the next request advances to 2
    // so a late ack of 1 cannot prematurely unlock resize 2.
    let hz144 = Duration::from_nanos(6_944_444);
    assert_eq!(next_sync_value(0, None, false, hz144), 1);
    assert_eq!(next_sync_value(0, Some(1), false, hz144), 2);
    assert_eq!(next_sync_value(5, Some(2), false, hz144), 6);

    // Extended counter: always even and strictly advancing even across odd in-flight values.
    assert_eq!(next_sync_value(0, None, true, hz144), 240);
    assert_eq!(next_sync_value(5, None, true, hz144), 244);
    assert_eq!(next_sync_value(5, Some(244), true, hz144), 246);
    assert_eq!(next_sync_value(0, None, true, Duration::from_nanos(6_250_000)), 240, "160 Hz keeps 240");
    // At 4000 Hz a client counts 160 frames (320 steps) inside the 40 ms timeout on its own:
    // the lead must be larger, so the request is never "reached" before the client answers.
    let lead = next_sync_value(0, None, true, Duration::from_nanos(250_000));
    assert!(lead >= 322 && lead % 2 == 0, "{lead}");
    assert_eq!(next_sync_value(0, None, true, Duration::from_nanos(976_563)), 240);
    assert!(next_sync_value(0, None, true, Duration::ZERO) > 0, "a zero period cannot overflow");

    // Completion rule: basic accepts >= target; extended requires even >= target.
    assert!(!sync_reached(0, 1, false));
    assert!(sync_reached(1, 1, false));
    assert!(sync_reached(2, 1, false));
    assert!(!sync_reached(239, 240, true));
    assert!(!sync_reached(241, 240, true), "odd means still painting");
    assert!(sync_reached(240, 240, true));
    assert!(sync_reached(242, 240, true));

    // Watch state machine: holds new requests during timeout, releases on ack or expiry.
    let t0 = Instant::now();
    let timeout = ms(40);
    let mut fs = FrameSync { available: true, refresh: DIRECT, crtcs: Vec::new(), watches: HashMap::new() };
    fs.watches.insert(77, watch(true, 4));
    // Unredirected window still paces at `self.refresh` (e.g. 160 Hz, never forced down to 60 Hz).
    fs.set_refresh(Duration::from_micros(6_250));
    fs.finished(77, 6, false, None, t0);
    let pace_msg_due = fs.due();
    assert_eq!(pace_msg_due, Some(t0));
    fs.watches.get_mut(&77).unwrap().pace.take(t0);
    fs.finished(77, 8, false, None, t0 + Duration::from_millis(1));
    assert_eq!(fs.due(), Some(t0 + Duration::from_micros(6_250)));
    fs.watches.get_mut(&77).unwrap().pace = Pace::default();
    fs.watches.get_mut(&77).unwrap().value = 4;
    assert_eq!(fs.resize_request(77, t0, timeout), Some((244, true)));
    assert_eq!(fs.resize_request(77, t0 + ms(16), timeout), None, "in flight within 40 ms timeout");
    assert_eq!(fs.resize_request(77, t0 + ms(39), timeout), None);
    // Timeout fallback at 40 ms produces a strictly higher even counter.
    assert_eq!(fs.resize_request(77, t0 + ms(40), timeout), Some((246, true)));
    // Stale odd/earlier counter updates do not clear the newer request.
    {
        let w = fs.watches.get_mut(&77).unwrap();
        w.value = 244;
        assert!(!sync_reached(w.value, w.pending_sync.unwrap().0, true));
        w.value = 247;
        assert!(!sync_reached(w.value, w.pending_sync.unwrap().0, true));
        w.value = 248;
        if w.pending_sync.is_some_and(|(target, _)| sync_reached(w.value, target, w.extended)) {
            w.pending_sync = None;
        }
    }
    assert_eq!(fs.resize_request(77, t0 + ms(41), timeout), Some((488, true)), "ack unlocked immediately");
}
