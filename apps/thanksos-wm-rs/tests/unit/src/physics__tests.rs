// Tests moved from src/physics.rs (module `tests`). Compiled only in test builds.
use super::*;

const HZ: [f64; 8] = [60.0, 144.0, 160.0, 240.0, 360.0, 1024.0, 2000.0, 4000.0];

/// Step `world` at `hz` (paced at that rate) until it is still or `limit` passed.
fn run(world: &mut PhysicsWorld, start: Instant, hz: f64, limit: Duration) -> (Vec<Rect>, Instant) {
    let mut shown = Vec::new();
    let mut settled = Vec::new();
    world.set_refresh_hz(hz);
    let frame = world.frame();
    let mut now = start;
    while world.is_active() && now - start < limit {
        now += frame;
        world.step(now, &mut settled);
        if let Some(r) = world.current(1) {
            shown.push(r);
        }
    }
    (shown, now)
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(x, y, w, h)
}

#[test]
fn modes_parse_and_off_is_the_default() {
    assert_eq!(PhysicsMode::default(), PhysicsMode::Off);
    assert_eq!(PhysicsMode::parse("springs"), PhysicsMode::Springs);
    assert_eq!(PhysicsMode::parse(" Elastic "), PhysicsMode::Elastic);
    assert_eq!(PhysicsMode::parse("off"), PhysicsMode::Off);
    assert_eq!(PhysicsMode::parse("warp-speed"), PhysicsMode::Off);
    for m in [PhysicsMode::Off, PhysicsMode::Springs, PhysicsMode::Elastic] {
        assert_eq!(PhysicsMode::parse(m.name()), m);
    }
    assert!(PhysicsMode::Off.params().is_none());
    let crisp = PhysicsMode::Springs.params().unwrap();
    assert!((crisp.zeta - 0.98).abs() < 1e-9 && (crisp.omega - 18.0).abs() < 1e-9);
    let el = PhysicsMode::Elastic.params().unwrap();
    assert!((el.zeta - 0.66).abs() < 1e-9 && (el.omega - 16.5).abs() < 1e-9);
    assert!((crisp.stiffness() - 324.0).abs() < 1e-9 && (crisp.damping() - 35.28).abs() < 1e-9);
}

#[test]
fn off_bypasses_physics_completely() {
    let mut w = PhysicsWorld::new(PhysicsMode::Off);
    let now = Instant::now();
    assert!(!w.animate(1, rect(0, 0, 100, 100), rect(500, 0, 900, 900), Some((3000.0, 0.0)), now));
    assert!(!w.appear(1, rect(0, 0, 100, 100), now));
    assert!(!w.is_active());
    assert_eq!(w.next_frame(), None);
}

#[test]
fn closed_form_matches_the_differential_equation() {
    // Fine semi-implicit Euler against the exact step for all three damping regimes.
    for p in [SpringParams::CRISP, SpringParams::ELASTIC, SpringParams { omega: 20.0, zeta: 1.6 }] {
        let mut exact = Spring1D { x: 0.0, v: 900.0, target: 1000.0 };
        let mut euler = exact;
        for _ in 0..10 {
            exact.step(p, 0.02);
        }
        let h = 1e-6;
        for _ in 0..200_000 {
            let a = -p.stiffness() * (euler.x - euler.target) - p.damping() * euler.v;
            euler.v += a * h;
            euler.x += euler.v * h;
        }
        assert!((exact.x - euler.x).abs() < 0.05, "{p:?}: {} vs {}", exact.x, euler.x);
        assert!((exact.v - euler.v).abs() < 1.0, "{p:?}: {} vs {}", exact.v, euler.v);
    }
}

#[test]
fn stable_at_every_refresh_rate_and_through_stalls() {
    for mode in [PhysicsMode::Springs, PhysicsMode::Elastic] {
        for hz in HZ {
            let mut w = PhysicsWorld::new(mode);
            let t0 = Instant::now();
            let (from, to) = (rect(100, 100, 800, 600), rect(0, 0, 1920, 1040));
            w.animate(1, from, to, Some((MAX_SPEED, -MAX_SPEED)), t0);
            let (shown, end) = run(&mut w, t0, hz, Duration::from_secs(3));
            assert!(!w.is_active(), "{mode:?} at {hz} Hz never settled");
            assert!(end - t0 < Duration::from_millis(900), "{mode:?} at {hz} Hz took {:?}", end - t0);
            for r in &shown {
                assert!(r.x.abs() < 4000 && r.y.abs() < 4000 && r.w < 4000 && r.h < 4000, "{r:?}");
            }
        }
        // A 250 ms stall in the middle (and far longer ones) never overshoots wildly or diverges.
        let mut s = Spring1D { x: 0.0, v: 0.0, target: 1000.0 };
        for _ in 0..40 {
            s.step(mode.params().unwrap(), 0.25);
            assert!(s.x.is_finite() && s.v.is_finite());
            assert!(s.x > -1.0 && s.x < 1100.0, "{s:?}");
        }
        assert!(s.at_rest(REST_DISTANCE, REST_SPEED));
        let mut w = PhysicsWorld::new(mode);
        let t0 = Instant::now();
        w.animate(1, rect(0, 0, 10, 10), rect(3000, 0, 10, 10), None, t0);
        let mut settled = Vec::new();
        w.step(t0 + Duration::from_millis(250), &mut settled);
        let r = w.current(1).unwrap_or(rect(3000, 0, 10, 10));
        assert!(r.x > 0 && r.x <= 3200, "after one 250 ms stall: {r:?}");
        // Each later step covers at most MAX_STEP: four of them (1 s of motion) settle any mode.
        for s in [30, 31, 32] {
            w.step(t0 + Duration::from_secs(s), &mut settled);
        }
        assert!(!w.is_active() && settled == [1]);
    }
}

#[test]
fn crisp_springs_converge_monotonically_onto_the_exact_integer_target() {
    for hz in HZ {
        let mut w = PhysicsWorld::new(PhysicsMode::Springs);
        let t0 = Instant::now();
        let to = rect(1920, 0, 1920, 2088);
        w.animate(1, rect(300, 400, 1200, 900), to, None, t0);
        assert!(w.is_active() && w.next_frame().is_some());
        let (shown, end) = run(&mut w, t0, hz, Duration::from_secs(2));
        assert!(!w.is_active(), "settled at {hz} Hz");
        assert_eq!(w.next_frame(), None, "no timer once still: 0 % idle CPU");
        assert!(end > t0);
        // Every edge moves monotonically, no overshoot anywhere.
        for pair in shown.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(b.x >= a.x && b.y <= a.y && b.right() >= a.right() && b.bottom() >= a.bottom(), "{a:?} -> {b:?}");
            assert!(b.x <= to.x && b.y >= to.y && b.right() <= to.right() && b.bottom() <= to.bottom(), "overshoot {b:?}");
        }
        // A glide the eye can follow, yet done fast: most of the way in ~240 ms, within 24 px of
        // a 1620 px travel in well under 400 ms.
        let frame = w.frame();
        let at = |px: i32| shown.iter().position(|r| (r.x - to.x).abs() <= px && (r.w - to.w).abs() <= px).unwrap();
        let t = |n: usize| frame * (n as u32 + 1);
        assert!(t(at(1620 / 10)) >= Duration::from_millis(120), "{hz} Hz: visible, not a jump");
        assert!(t(at(1620 / 10)) <= Duration::from_millis(260), "{hz} Hz: 90 % in ~240 ms");
        assert!(t(at(24)) <= Duration::from_millis(380), "{hz} Hz: {} frames", at(24));
    }
}

#[test]
fn elastic_overshoots_a_little_then_settles_exactly() {
    let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
    let t0 = Instant::now();
    let to = rect(1000, 0, 800, 600);
    w.animate(1, rect(0, 0, 800, 600), to, None, t0);
    let (shown, _) = run(&mut w, t0, 160.0, Duration::from_secs(3));
    let peak = shown.iter().map(|r| r.x).max().unwrap();
    let overshoot = peak - to.x;
    // zeta 0.66: exp(-pi zeta / sqrt(1 - zeta^2)) = 6.3 % of the travel.
    assert!((45..=85).contains(&overshoot), "overshoot {overshoot} px");
    assert!(!w.is_active());
    let mut settled = Vec::new();
    let mut w2 = PhysicsWorld::new(PhysicsMode::Elastic);
    w2.animate(7, rect(0, 0, 800, 600), to, None, t0);
    let mut now = t0;
    while w2.is_active() {
        now += FRAME;
        w2.step(now, &mut settled);
    }
    assert_eq!(settled, [7]);
    assert_eq!(w2.current(7), None);
}

#[test]
fn retargeting_mid_flight_never_jumps() {
    for mode in [PhysicsMode::Springs, PhysicsMode::Elastic] {
        let mut w = PhysicsWorld::new(mode);
        let t0 = Instant::now();
        w.animate(1, rect(0, 0, 800, 600), rect(1920, 0, 1920, 2000), None, t0);
        let mut settled = Vec::new();
        let mut now = t0;
        for _ in 0..12 {
            now += FRAME;
            w.step(now, &mut settled);
        }
        let before = w.body(1).unwrap().rect;
        let to = rect(0, 0, 1920, 2000);
        assert!(w.animate(1, w.current(1).unwrap(), to, None, now), "a hotkey mid-flight");
        let after = w.body(1).unwrap().rect;
        assert_eq!(before.current(), after.current(), "same place");
        assert_eq!((before.pos.x.v, before.size.x.v), (after.pos.x.v, after.size.x.v), "same speed");
        let mut last = after.current();
        while w.is_active() {
            now += FRAME;
            w.step(now, &mut settled);
            let r = w.current(1).unwrap_or(to);
            assert!((r.x - last.x).abs() < 220, "{last:?} -> {r:?}");
            last = r;
        }
        assert_eq!(last, to);
        // Cancelling (the user grabs it) reports where it is and leaves no timer.
        w.animate(2, rect(0, 0, 100, 100), rect(900, 0, 100, 100), None, now);
        now += FRAME * 4;
        w.step(now, &mut settled);
        let at = w.current(2).unwrap();
        assert_eq!(w.cancel(2), Some(at));
        assert!(!w.is_active() && w.next_frame().is_none());
    }
}

#[test]
fn going_off_ends_every_motion() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    let now = Instant::now();
    w.animate(3, rect(0, 0, 10, 10), rect(100, 0, 10, 10), None, now);
    w.animate(4, rect(0, 0, 10, 10), rect(0, 100, 10, 10), None, now);
    let mut ended = Vec::new();
    w.set_mode(PhysicsMode::Off, &mut ended);
    ended.sort_unstable();
    assert_eq!(ended, [3, 4]);
    assert!(!w.is_active() && w.next_frame().is_none());
}

#[test]
fn nothing_to_do_starts_no_timer() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    let r = rect(5, 5, 50, 50);
    assert!(!w.animate(1, r, r, None, Instant::now()));
    assert!(!w.is_active());
}

#[test]
fn drag_velocity_measures_the_last_60_ms_and_is_clamped() {
    let t0 = Instant::now();
    let mut d = DragVelocity::default();
    // Slow start, then 2000 px/s to the right and 500 px/s up for the last 80 ms (1000 Hz mouse).
    for i in 0..200u64 {
        let ms = Duration::from_millis(i);
        let (x, y) = if i < 120 { (i as i32, 500) } else { (120 + 2 * (i as i32 - 120), 500 - (i as i32 - 120) / 2) };
        d.push(x, y, t0 + ms);
    }
    let end = t0 + Duration::from_millis(199);
    let (vx, vy) = d.velocity(end);
    assert!((vx - 2000.0).abs() < 60.0, "vx {vx}");
    assert!((vy + 500.0).abs() < 60.0, "vy {vy}");
    // A pointer that stopped before the release throws nothing.
    assert_eq!(d.velocity(end + Duration::from_millis(100)), (0.0, 0.0));
    // A flick far faster than any hand is cut to MAX_THROW.
    let mut f = DragVelocity::default();
    for i in 0..8u64 {
        f.push(i as i32 * 500, 0, t0 + Duration::from_millis(i));
    }
    let (fx, fy) = f.velocity(t0 + Duration::from_millis(7));
    assert!((fx.hypot(fy) - MAX_THROW).abs() < 1e-6, "{fx} {fy}");
    // An 8000 Hz mouse: the whole 60 ms window counts (480 samples), not just the newest 8 ms.
    let mut fast = DragVelocity::default();
    let mut x = 0.0f64;
    for i in 0..1600u64 {
        // 1000 px/s, then 3000 px/s for the very last 8 ms.
        x += if i >= 1536 { 3000.0 / 8000.0 } else { 1000.0 / 8000.0 };
        fast.push(x.round() as i32, 0, t0 + Duration::from_micros(i * 125));
    }
    let (vx, _) = fast.velocity(t0 + Duration::from_micros(1599 * 125));
    assert!(vx > 1000.0 && vx < 2200.0, "the whole window, not the last 64 samples: {vx}");
    let ptr = fast.samples.as_ptr();
    fast.clear();
    assert_eq!(fast.samples.as_ptr(), ptr, "cleared in place");
    assert_eq!(fast.velocity(t0), (0.0, 0.0));
    // One sample, or none: still.
    let mut one = DragVelocity::default();
    assert_eq!(one.velocity(t0), (0.0, 0.0));
    one.push(5, 5, t0);
    assert_eq!(one.velocity(t0), (0.0, 0.0));
    one.clear();
    assert_eq!(one.velocity(t0), (0.0, 0.0));
}

#[test]
fn a_thrown_window_glides_and_bounces_but_never_leaves_the_workarea() {
    let area = rect(0, 0, 3840, 2088);
    let start = rect(3000, 900, 700, 500);
    for mode in [PhysicsMode::Springs, PhysicsMode::Elastic] {
        for v in [(MAX_THROW, 0.0), (-MAX_THROW, MAX_THROW), (4000.0, -4000.0), (MAX_SPEED, MAX_SPEED)] {
            assert!(is_throw(v));
            let to = glide_target(start, v, area);
            assert!(to.x >= area.x && to.right() <= area.right() && to.y >= area.y && to.bottom() <= area.bottom());
            let mut w = PhysicsWorld::new(mode);
            let t0 = Instant::now();
            w.animate(1, start, to, Some(v), t0);
            w.set_bounds(1, Some(area));
            let (shown, _) = run(&mut w, t0, 160.0, Duration::from_secs(3));
            assert!(!w.is_active());
            for r in shown.iter().chain([&to]) {
                assert!(
                    r.x >= area.x && r.right() <= area.right() && r.y >= area.y && r.bottom() <= area.bottom(),
                    "{mode:?} {v:?}: {r:?} left the workarea"
                );
            }
        }
    }
    assert!(!is_throw((100.0, 100.0)));
    // A gentle throw glides a short way with friction.
    let to = glide_target(rect(100, 100, 400, 300), (1000.0, 0.0), area);
    assert_eq!((to.x, to.y), (190, 100));
}

#[test]
fn only_elastic_flicks_springs_drops_a_window_where_it_is_released() {
    let area = rect(0, 0, 3840, 2088);
    let start = rect(1000, 600, 800, 600);
    // Off and springs never carry a released window, however hard it is thrown.
    for v in [(4000.0, -2000.0), (-MAX_THROW, MAX_THROW), (MAX_SPEED, 0.0), (900.0, 300.0), (100.0, 0.0)] {
        assert_eq!(flick(PhysicsMode::Off, start, v, area), None, "{v:?}");
        assert_eq!(flick(PhysicsMode::Springs, start, v, area), None, "{v:?}");
    }
    // Springs never yanks a window slid partly off-screen back inside the workarea either.
    for partly_off in [rect(-400, 600, 800, 600), rect(3400, 1800, 800, 600), rect(1000, -200, 800, 600)] {
        for v in [(4000.0, 0.0), (-4000.0, 0.0), (0.0, 3000.0), (0.0, 0.0)] {
            assert_eq!(flick(PhysicsMode::Springs, partly_off, v, area), None, "{partly_off:?} {v:?}");
        }
    }
    // Elastic keeps its playful carry at full speed...
    assert_eq!(flick(PhysicsMode::Elastic, start, (100.0, 0.0), area), None, "too slow");
    let (el, ev) = flick(PhysicsMode::Elastic, start, (4000.0, -2000.0), area).unwrap();
    assert_eq!((el.x, el.y, ev), (1360, 420, (4000.0, -2000.0)));
    // ...and its workarea edge: a hard throw toward the right edge comes to rest inside it.
    let (edge, _) = flick(PhysicsMode::Elastic, rect(2900, 1400, 900, 600), (MAX_THROW, MAX_THROW), area).unwrap();
    assert!(edge.x >= area.x && edge.right() <= area.right() && edge.y >= area.y && edge.bottom() <= area.bottom());
}

#[test]
fn an_elastic_snap_that_grows_and_moves_never_passes_the_workarea_edge() {
    let area = rect(0, 0, 3840, 2080);
    for (from, to) in [
        (rect(400, 300, 804, 664), rect(1920, 0, 1920, 2080)),
        (rect(2400, 300, 804, 664), rect(0, 0, 1920, 2080)),
        (rect(400, 1300, 804, 664), rect(0, 0, 3840, 2080)),
    ] {
      for (v, hz) in [(None, 160.0), (Some((2500.0, -1500.0)), 160.0), (None, 60.0), (None, 333.0)] {
        let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
        let t0 = Instant::now();
        w.animate(1, from, to, v, t0);
        w.set_bounds(1, Some(area));
        let (shown, _) = run(&mut w, t0, hz, Duration::from_secs(3));
        assert!(!w.is_active());
        for r in &shown {
            assert!(r.x >= 0 && r.y >= 0 && r.right() <= 3840 && r.bottom() <= 2080, "{from:?} -> {to:?} {v:?} {hz}: {r:?}");
        }
      }
    }
}

#[test]
fn a_window_that_starts_outside_the_bounds_is_never_pulled_in_with_a_jump() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    let t0 = Instant::now();
    let area = rect(0, 0, 1000, 1000);
    w.animate(1, rect(-300, 0, 500, 500), rect(0, 0, 500, 1000), None, t0);
    w.set_bounds(1, Some(area));
    let (shown, _) = run(&mut w, t0, 160.0, Duration::from_secs(2));
    assert!(shown[0].x > -300 && shown[0].x < -250, "first frame {:?}", shown[0]);
}

#[test]
fn the_open_pop_in_scales_and_fades_in_then_stops() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    let t0 = Instant::now();
    let at = rect(10, 10, 400, 300);
    assert!(w.appear(1, at, t0));
    let first = w.body(1).unwrap().appearance();
    assert_eq!(first, Appearance { scale: Appearance::FROM_SCALE, alpha: 0.0 });
    let mut settled = Vec::new();
    let mut now = t0;
    let mut last = first;
    let mut frames = 0;
    while w.is_active() {
        now += FRAME;
        frames += 1;
        w.step(now, &mut settled);
        let a = w.body(1).map_or(Appearance::SHOWN, Body::appearance);
        assert!(a.alpha >= last.alpha && a.scale >= last.scale, "monotonic");
        assert_eq!(w.current(1).unwrap_or(at), at, "the frame itself stays put");
        last = a;
    }
    assert!(last.is_shown() && settled == [1]);
    assert!(FRAME * frames <= Duration::from_millis(330), "{frames} frames");
    assert!(Appearance::at(-1.0) == Appearance { scale: 0.94, alpha: 0.0 } && Appearance::at(2.0).is_shown());
}

#[test]
fn a_window_that_only_fades_in_is_placed_not_glided() {
    let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
    let t0 = Instant::now();
    let at = rect(100, 100, 400, 300);
    w.appear(1, at, t0);
    assert!(w.only_appearing(1));
    let moved = rect(700, 100, 400, 300);
    w.place(1, moved);
    assert_eq!(w.current(1), Some(moved));
    assert!(w.only_appearing(1));
    // A snap during the pop-in glides as usual.
    w.animate(1, moved, rect(0, 0, 1920, 1000), None, t0);
    assert!(!w.only_appearing(1));
}

#[test]
fn the_frame_pace_follows_the_refresh_rate() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    assert_eq!(w.frame(), FRAME);
    w.set_refresh_hz(144.0);
    assert_eq!(w.frame(), Duration::from_nanos(6_944_444));
    w.set_frame_period(Duration::from_nanos(6_944_444));
    assert_eq!(w.frame(), Duration::from_nanos(6_944_444), "the exact period, no Hz round trip");
    w.set_refresh_hz(1024.0);
    assert_eq!(w.frame(), Duration::from_nanos(976_563));
    w.set_refresh_hz(8_000.0);
    assert_eq!(w.frame(), MOVE_PACE_MIN, "8000 Hz is the fastest pace");
    w.set_refresh_hz(10_000.0);
    assert_eq!(w.frame(), MOVE_PACE_MIN, "faster outputs still step at 125 us");
    w.set_refresh_hz(100_000.0);
    assert_eq!(w.frame(), MOVE_PACE_MIN);
    w.set_refresh_hz(200_000.0);
    assert_eq!(w.frame(), FRAME, "corrupt (beyond the sanity bound): the default");
    w.set_refresh_hz(24.0);
    assert_eq!(w.frame(), SLOWEST_FRAME, "a 24 Hz TV still steps at 60 Hz");
    w.set_frame_period(Duration::ZERO);
    assert_eq!(w.frame(), FRAME);
    w.set_refresh_hz(f64::NAN);
    assert_eq!(w.frame(), FRAME);
    let t0 = Instant::now();
    w.animate(1, rect(0, 0, 10, 10), rect(500, 0, 10, 10), None, t0);
    assert_eq!(w.next_frame(), Some(t0 + FRAME));
    assert_eq!(w.min_frame(), Some(FRAME));
    assert_eq!(w.next_frame().map(|t| t.saturating_duration_since(t0)), Some(Duration::from_micros(6_250)));
}

#[test]
fn each_body_glides_at_the_pace_of_its_own_output() {
    let mut w = PhysicsWorld::new(PhysicsMode::Springs);
    let t0 = Instant::now();
    let (hz60, hz1024) = (Duration::from_nanos(16_666_667), Duration::from_nanos(976_563));
    w.set_frame_period(hz1024);
    w.animate(1, rect(0, 0, 400, 300), rect(1500, 0, 400, 300), None, t0);
    w.animate(2, rect(4000, 0, 400, 300), rect(5000, 0, 400, 300), None, t0);
    w.set_body_period(2, hz60);
    w.set_body_period(1, hz1024);
    assert_eq!(w.min_frame(), Some(hz1024));
    assert_eq!(w.next_frame(), Some(t0 + hz1024));
    let mut settled = Vec::new();
    let (mut fast, mut slow) = (0, 0);
    let mut now = t0;
    while now < t0 + Duration::from_millis(100) {
        now = w.next_frame().unwrap();
        w.step(now, &mut settled);
        fast += usize::from(w.stepped().contains(&1));
        slow += usize::from(w.stepped().contains(&2));
    }
    assert!((100..=104).contains(&fast), "1024 Hz body: {fast} frames in 100 ms");
    assert!((5..=7).contains(&slow), "60 Hz body: {slow} frames in 100 ms");
    // The two still land exactly on their targets.
    while w.is_active() {
        now = w.next_frame().unwrap();
        w.step(now, &mut settled);
    }
    settled.sort_unstable();
    assert_eq!(settled, [1, 2]);
    // A third body on the same output joins the existing cadence instead of adding wake-ups.
    w.animate(3, rect(0, 0, 10, 10), rect(900, 0, 10, 10), None, now);
    w.animate(4, rect(0, 0, 10, 10), rect(900, 0, 10, 10), None, now + Duration::from_micros(300));
    w.set_body_period(3, hz60);
    w.set_body_period(4, hz60);
    let grids: Vec<Instant> = w.bodies.iter().map(|b| b.grid).collect();
    assert_eq!(grids[0], grids[1], "one shared grid per pace");
}

#[test]
fn stepping_allocates_nothing_once_warm() {
    let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
    let t0 = Instant::now();
    for id in 0..32 {
        w.animate(id, rect(0, 0, 10, 10), rect(1000 + id as i32, 0, 10, 10), None, t0);
    }
    let cap = w.bodies.capacity();
    let mut settled = Vec::with_capacity(64);
    let mut now = t0;
    while w.is_active() {
        now += FRAME;
        w.step(now, &mut settled);
    }
    assert_eq!(w.bodies.capacity(), cap);
    assert_eq!(settled.len(), 32);
    assert!(settled.capacity() == 64);
}

#[test]
fn bounce_with_target_outside_bounds_never_spins_and_max_duration_settles() {
    let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
    let t0 = Instant::now();
    // Window lives inside `bounds`, while its target sits outside (e.g. stale bounds on restore
    // or monitor switch): it must converge monotonically to `to` rather than bouncing forever.
    let bounds = rect(0, 0, 1920, 1080);
    let from = rect(1100, 100, 800, 600);
    let to = rect(2200, 100, 800, 600);
    w.animate(1, from, to, Some((1500.0, 0.0)), t0);
    w.set_bounds(1, Some(bounds));
    let (shown, end) = run(&mut w, t0, 160.0, Duration::from_secs(3));
    assert!(!w.is_active(), "target outside bounds must settle cleanly, got {:?}", shown.last());
    assert!(end - t0 < Duration::from_secs(2));
    // Clear bounds works cleanly too.
    w.animate(2, from, to, None, t0);
    w.set_bounds(2, Some(bounds));
    w.clear_bounds();
    assert_eq!(w.body(2).unwrap().bounds, None);

    // Even if a body somehow never met `at_rest` (e.g. oscillating near boundary), MAX_GLIDE_DURATION
    // settles it unconditionally.
    let mut s_world = PhysicsWorld::new(PhysicsMode::Springs);
    let s0 = Instant::now();
    s_world.animate(9, rect(0, 0, 100, 100), rect(2000, 0, 100, 100), None, s0);
    let mut settled = Vec::new();
    // Force a tiny non-rest perturbation and step at the max-duration boundary.
    s_world.body_mut(9).unwrap().rect.pos.x.x = 1000.0;
    s_world.step(s0 + MAX_GLIDE_DURATION, &mut settled);
    assert_eq!(settled, [9]);
    assert!(!s_world.is_active());
}

#[test]
fn nan_velocity_sanitized_to_zero_and_cadence_locks_to_160_hz() {
    let mut s = Spring1D { x: 10.0, v: f64::NAN, target: 100.0 };
    s.step(SpringParams::ELASTIC, 0.00625);
    assert!(s.x.is_finite() && s.v.is_finite());

    let mut w = PhysicsWorld::new(PhysicsMode::Elastic);
    let t0 = Instant::now();
    assert!(w.animate(1, rect(0, 0, 400, 300), rect(500, 0, 400, 300), Some((f64::NAN, f64::INFINITY)), t0));
    let b = w.body(1).unwrap();
    assert_eq!((b.rect.pos.x.v, b.rect.pos.y.v), (0.0, 0.0));
    // Retarget branch with NaN/inf velocity is also sanitized.
    assert!(w.animate(1, rect(0, 0, 400, 300), rect(700, 0, 400, 300), Some((f64::NEG_INFINITY, f64::NAN)), t0));
    let b = w.body(1).unwrap();
    assert_eq!((b.rect.pos.x.v, b.rect.pos.y.v), (0.0, 0.0));
    assert!(!is_throw((f64::NAN, 5000.0)));
    assert_eq!(glide_target(rect(100, 100, 400, 300), (f64::NAN, f64::INFINITY), rect(0, 0, 1920, 1080)), rect(100, 100, 400, 300));

    // 160 Hz cadence lock: slight 150 us timer wakeup jitter does NOT accumulate phase drift.
    let mut locked = PhysicsWorld::new(PhysicsMode::Springs);
    locked.set_refresh_hz(160.0);
    let f = locked.frame();
    assert_eq!(f, Duration::from_micros(6_250));
    locked.animate(1, rect(0, 0, 400, 300), rect(1600, 0, 400, 300), None, t0);
    let mut settled = Vec::new();
    locked.step(t0 + f + Duration::from_micros(150), &mut settled);
    assert_eq!(locked.next_frame(), Some(t0 + f * 2));
    assert_eq!(locked.stepped(), [1]);
    // A wake-up long before the next frame steps nothing (the main loop sleeps on).
    locked.step(t0 + f + Duration::from_micros(300), &mut settled);
    assert!(locked.stepped().is_empty());
    assert_eq!(locked.next_frame(), Some(t0 + f * 2));

    // X11-timestamped burst velocity survives coalescing and 45ms stillness check.
    let mut dv = DragVelocity::default();
    dv.push_x11(100, 100, 5000, t0);
    dv.push_x11(120, 100, 5005, t0);
    dv.push_x11(140, 100, 5010, t0);
    dv.note_release_x11(5012, t0);
    let (vx, vy) = dv.release_velocity(t0);
    assert!((vx - 4000.0).abs() < 50.0 && vy.abs() < 1e-6, "vx={vx} vy={vy}");
    // Still for 60 ms on X11 clock before release -> zero throw.
    dv.note_release_x11(5080, t0);
    assert_eq!(dv.release_velocity(t0), (0.0, 0.0));
}
