// Tests moved from src/display_hz.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mode(dot: u32, h: u16, v: u16, f: ModeFlag) -> randr::ModeInfo {
    randr::ModeInfo { dot_clock: dot, htotal: h, vtotal: v, mode_flags: f, ..Default::default() }
}

#[test]
fn exact_periods_any_hz() {
    let n = ModeFlag::from(0u32);
    assert_eq!(mode_period_ns(&mode(148_500_000, 2200, 1125, n)), Some(16_666_667));
    assert_eq!(mode_period_ns(&mode(1_425_600_000, 4000, 2227, n)), Some(6_248_597));
    assert_eq!(mode_period_ns(&mode(2_304_000_000, 2000, 1125, n)), Some(976_563)); // 1024 Hz
    assert_eq!(mode_period_ns(&mode(2_188_800_000, 1440, 760, n)), Some(500_000)); // 2000 Hz
    assert_eq!(mode_period_ns(&mode(1_680_000_000, 800, 525, n)), Some(250_000)); // 4000 Hz
    assert_eq!(mode_period_ns(&mode(0, 2000, 1125, n)), None);
    assert_eq!(mode_period_ns(&mode(u32::MAX, 1, 1, n)), None); // > 100 kHz
    assert_eq!(mode_period_ns(&mode(148_500_000, 0, 1125, n)), None);
    assert_eq!(mode_refresh_mhz(&mode(74_250_000, 2200, 1125, ModeFlag::INTERLACE)), Some(60_000));
    assert_eq!(mode_refresh_mhz(&mode(25_175_000, 800, 525, ModeFlag::DOUBLE_SCAN)), Some(29_970));
    assert_eq!(mode_period_ns(&mode(74_250_000, 2200, 1125, ModeFlag::INTERLACE)), Some(16_666_667));
    assert_eq!(hz_from_period(976_563), 1024);
    assert_eq!(hz_from_period(250_000), 4000);
    assert_eq!(hz_from_period(0), 1_000_000_000);
}

#[test]
fn refresh_hz_respects_flags_and_bounds() {
    let n = ModeFlag::from(0u32);
    let hz = mode_refresh_hz(&mode(2_304_000_000, 2000, 1125, n)).unwrap();
    assert!((hz - 1024.0).abs() < 1e-9);
    let hz = mode_refresh_hz(&mode(74_250_000, 2200, 1125, ModeFlag::INTERLACE)).unwrap();
    assert!((hz - 60.0).abs() < 1e-9);
    assert_eq!(mode_refresh_hz(&mode(u32::MAX, 1, 1, n)), None);
    assert_eq!(mode_refresh_hz(&mode(0, 1, 1, n)), None);
    assert!(sane_hz(100_000.0));
    assert!(!sane_hz(100_000.5));
    assert!(!sane_hz(f64::NAN));
    assert!(!sane_hz(f64::INFINITY));
    assert!(!sane_hz(0.0));
}

#[test]
fn period_from_hz_rounds_and_rejects() {
    assert_eq!(period_from_hz(1024.0), Some(Duration::from_nanos(976_563)));
    assert_eq!(period_from_hz(4000.0), Some(Duration::from_nanos(250_000)));
    assert_eq!(period_from_hz(100_000.0), Some(Duration::from_nanos(10_000)));
    assert_eq!(period_from_hz(200_000.0), None);
    assert_eq!(period_from_hz(-1.0), None);
}

#[test]
fn measured_period_overrides_wrapped_randr() {
    let mut m = MeasuredPeriod::default();
    for i in 0..40u64 {
        m.note(i * 976_563, i);
    }
    assert_eq!(m.period_ns(), Some(976_563));
    assert_eq!(m.reconcile(Some(2_000_000)), Some(976_563)); // wrapped dot clock → wrong 500 Hz
    assert_eq!(m.reconcile(Some(976_000)), Some(976_000)); // within 1 %: keep RandR
    assert_eq!(m.reconcile(None), Some(976_563));
    m.reset();
    assert_eq!(m.period_ns(), None);
    assert_eq!(m.reconcile(Some(6_944_444)), Some(6_944_444));
}

#[test]
fn measured_period_handles_skipped_vblanks_and_noise() {
    let mut m = MeasuredPeriod::default();
    let (mut t, mut msc) = (0u64, 0u64);
    for i in 0..64u64 {
        // Every 4th sample skipped two vblanks; one outlier sample jitters by 30 µs.
        let step = if i % 4 == 3 { 3 } else { 1 };
        t += 250_000 * step + if i == 10 { 30_000 } else { 0 };
        msc += step;
        m.note(t, msc);
    }
    let p = m.period_ns().unwrap();
    assert!(p.abs_diff(250_000) < 2_000, "{p}");
}

#[test]
fn crtc_lookup_per_monitor() {
    let crtcs = [
        CrtcRate { x: 0, y: 0, w: 3840, h: 2160, period_ns: 6_944_444 },
        CrtcRate { x: 3840, y: 0, w: 1920, h: 1080, period_ns: 976_563 },
    ];
    assert_eq!(period_at(&crtcs, 10, 10), Some(6_944_444));
    assert_eq!(period_at(&crtcs, 3900, 10), Some(976_563));
    assert_eq!(period_at(&crtcs, 3900, 1500), None);
    assert_eq!(period_for_rect(&crtcs, 3000, 0, 1200, 500), Some(6_944_444));
    assert_eq!(period_for_rect(&crtcs, 3700, 0, 1200, 500), Some(976_563));
    assert_eq!(period_for_rect(&crtcs, -500, -500, 10, 10), None);
}

#[test]
fn timerslack_policy() {
    assert_eq!(frame_timerslack_ns(None), 50_000);
    assert_eq!(frame_timerslack_ns(Some(Duration::from_nanos(6_944_444))), 50_000);
    assert_eq!(frame_timerslack_ns(Some(Duration::from_nanos(976_563))), 1);
    let get = || {
        // SAFETY: PR_GET_TIMERSLACK reads the calling thread's slack.
        unsafe { libc::prctl(libc::PR_GET_TIMERSLACK, 0, 0, 0, 0) }
    };
    // A thread with its own slack gets exactly that back, not 50 µs.
    // SAFETY: changes only this test thread's slack.
    assert_eq!(unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 77_000 as libc::c_ulong, 0, 0, 0) }, 0);
    set_frame_timerslack(None);
    assert_eq!(get(), 77_000, "not pacing yet: untouched");
    set_frame_timerslack(Some(Duration::from_micros(250)));
    assert_eq!(get(), 1);
    set_frame_timerslack(Some(Duration::from_micros(500)));
    assert_eq!(get(), 1);
    set_frame_timerslack(None);
    assert_eq!(get(), 77_000);
    set_frame_timerslack(None);
    assert_eq!(get(), 77_000);
}

#[test]
fn timerslack_state_saves_restores_and_caches_only_success() {
    let mut st = SlackState::default();
    let mut sets = Vec::new();
    // Leaving pacing that never started: no call at all.
    st.step(false, || panic!("no read"), |_| panic!("no write"));
    // Start: the old value is saved, the fast one set.
    st.step(true, || Some(120_000), |v| { sets.push(v); true });
    assert_eq!(st.saved, Some(120_000));
    // Again: nothing to do.
    st.step(true, || panic!("no read"), |_| panic!("no write"));
    // Stop: the saved value goes back.
    st.step(false, || panic!("no read"), |v| { sets.push(v); true });
    assert_eq!((st.saved, sets.as_slice()), (None, &[1, 120_000][..]));

    // A failing set is not cached: the next call tries again.
    let mut st = SlackState::default();
    st.step(true, || Some(50_000), |_| false);
    assert_eq!(st.saved, None);
    st.step(true, || Some(50_000), |_| true);
    assert_eq!(st.saved, Some(50_000));
    st.step(false, || None, |_| false);
    assert_eq!(st.saved, Some(50_000), "restore failed: still ours, retried later");
    st.step(false, || None, |v| v == 50_000);
    assert_eq!(st.saved, None);

    // Unknown old value: restore asks for the thread default (0).
    let mut st = SlackState::default();
    st.step(true, || None, |_| true);
    let mut back = None;
    st.step(false, || None, |v| { back = Some(v); true });
    assert_eq!(back, Some(0));
}

#[test]
fn helpers_take_any_u64_without_overflow() {
    let n = ModeFlag::from(0u32);
    let all = ModeFlag::DOUBLE_SCAN | ModeFlag::INTERLACE;
    for (clk, h, v, f) in [
        (u64::MAX, u64::MAX, u64::MAX, n),
        (u64::MAX, u64::MAX, u64::MAX, all),
        (1, u64::MAX, u64::MAX, ModeFlag::DOUBLE_SCAN),
        (u64::MAX, 1, 1, n),
        (0, u64::MAX, u64::MAX, n),
        (u64::MAX, 0, u64::MAX, n),
    ] {
        assert_eq!(period_ns_from_timings(clk, h, v, f), None, "{clk} {h} {v}");
        let _ = refresh_hz_from_timings(clk, h, v, f);
    }
    // A huge but consistent mode still has its exact period: 2^40 dots per frame at 2^40 Hz.
    assert_eq!(period_ns_from_timings(1 << 40, 1 << 20, 1 << 20, n), Some(1_000_000_000));
    assert_eq!(hz_from_period(u64::MAX), 0);
    assert_eq!(hz_from_period(1), 1_000_000_000);
    // Reconcile with any RandR period.
    let mut m = MeasuredPeriod::default();
    for i in 0..20u64 {
        m.note(i * 1_000_000, i);
    }
    assert_eq!(m.reconcile(Some(u64::MAX)), Some(1_000_000));
    assert_eq!(m.reconcile(Some(0)), Some(1_000_000));
    // Note never overflows on wrapping counters or timestamps.
    m.note(u64::MAX, u64::MAX);
    m.note(0, 0);
    // Overlap of the largest rectangles passes i64 but still fits u64.
    let c = CrtcRate { x: i32::MIN, y: i32::MIN, w: u32::MAX, h: u32::MAX, period_ns: 1 };
    assert_eq!(c.overlap(i32::MIN, i32::MIN, u32::MAX, u32::MAX), u64::from(u32::MAX) * u64::from(u32::MAX));
    assert!(c.contains(i32::MAX - 1, i32::MAX - 1));
    assert_eq!(period_from_hz(f64::MIN_POSITIVE), Some(Duration::from_nanos(u64::MAX)));
}

#[test]
fn ppoll_ns_times_out_precisely() {
    let t0 = std::time::Instant::now();
    let n = ppoll_ns(&mut [], Some(Duration::from_micros(300))).unwrap();
    assert_eq!(n, 0);
    assert!(t0.elapsed() >= Duration::from_micros(300));
}
