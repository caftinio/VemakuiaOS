// Tests moved from src/window_geom.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_store(name: &str) -> (PathBuf, WindowGeomStore) {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-wgeom-{}-{}-{}",
        name,
        std::process::id(),
        TEST_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("windows.json");
    (dir, WindowGeomStore::from_path(path))
}

#[test]
fn test_window_geom_store_hidpi_zero_drift_and_siblings() {
    let (dir, store) = temp_store("hidpi");

    // Odd physical pixels at 200% scale: logical rounds to 121/91/551/351,
    // but physical `px` block must round-trip with ZERO drift!
    let main = SavedGeom::new(241, 181, 1101, 701, false, 2.0);
    let props = SavedGeom::new(600, 320, 480, 540, true, 2.0);
    store.save("main", main).unwrap();
    store.save("properties", props).unwrap();

    let loaded_main = store.load("main", 2.0).unwrap();
    assert_eq!(loaded_main, main);
    let loaded_props = store.load("properties", 2.0).unwrap();
    assert_eq!(loaded_props, props);

    // When desktop scale changes to 1.0, falls back cleanly to logical coords.
    let scaled_down = store.load("main", 1.0).unwrap();
    assert_eq!(scaled_down.x, 121);
    assert_eq!(scaled_down.y, 91);
    assert_eq!(scaled_down.w, 551);
    assert_eq!(scaled_down.h, 351);
    assert!(!scaled_down.maximized);

    store.remove("properties").unwrap();
    assert!(store.load("properties", 2.0).is_none());
    assert_eq!(store.load("main", 2.0), Some(main));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_window_geom_store_legacy_array_format() {
    let (dir, store) = temp_store("legacy");
    fs::write(store.path(), r#"{"main": [100, 80, 640, 480, true]}"#).unwrap();
    let g = store.load("main", 2.0).unwrap();
    assert_eq!(g.x, 200);
    assert_eq!(g.y, 160);
    assert_eq!(g.w, 1280);
    assert_eq!(g.h, 960);
    assert!(g.maximized);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_clamp_rect_to_workarea() {
    let wa = Rect {
        x: 0,
        y: 40,
        width: 3840,
        height: 2040,
    };
    assert_eq!(
        clamp_rect_to_workarea(wa, 240, 180, 1100, 700, 320, 240),
        (240, 180, 1100, 700)
    );
    // Oversized & out-of-bounds clamped cleanly
    assert_eq!(
        clamp_rect_to_workarea(wa, 5000, -100, 4500, 100, 320, 240),
        (0, 40, 3840, 240)
    );
}

#[test]
fn test_clamp_client_rect_to_workarea_laptop_and_fractional() {
    // 1366x768 @ 100% with 40px taskbar -> workarea 1366x728 -> client <= 1350x692
    let wa_laptop = Rect {
        x: 0,
        y: 0,
        width: 1366,
        height: 728,
    };
    assert_eq!(
        clamp_client_rect_to_workarea(wa_laptop, 80, 60, 1480, 920, 900, 560),
        (0, 0, 1350, 692)
    );
    // Window taller than (728 - 36) = 692 gets clamped cleanly
    assert_eq!(
        clamp_client_rect_to_workarea(wa_laptop, 80, 60, 1130, 800, 500, 400),
        (80, 0, 1130, 692)
    );

    // 1920x1080 @ 150% with 60px taskbar -> workarea 1920x1020 -> client <= 1904x984
    let wa_1080_150 = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1020,
    };
    assert_eq!(
        clamp_client_rect_to_workarea(wa_1080_150, 80, 60, 2220, 1380, 1350, 840),
        (0, 0, 1904, 984)
    );
    // 4K @ 200% with 80px taskbar -> workarea 3840x2080 -> normal defaults untouched
    let wa_4k = Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2080,
    };
    assert_eq!(
        clamp_client_rect_to_workarea(wa_4k, 160, 120, 2260, 1600, 1000, 800),
        (160, 120, 2260, 1600)
    );
}

#[test]
fn test_build_normal_hints_flags_and_gravity() {
    let h = build_normal_hints(120, 80, 900, 600, 320, 240, Some((1600, 1000)));
    let expected_flags =
        US_POSITION | P_POSITION | US_SIZE | P_SIZE | P_MIN_SIZE | P_MAX_SIZE | P_WIN_GRAVITY;
    assert_eq!(h[0], expected_flags);
    assert_eq!(h[1], 120);
    assert_eq!(h[2], 80);
    assert_eq!(h[3], 900);
    assert_eq!(h[4], 600);
    assert_eq!(h[5], 320);
    assert_eq!(h[6], 240);
    assert_eq!(h[7], 1600);
    assert_eq!(h[8], 1000);
    assert_eq!(h[17], u32::from(Gravity::NORTH_WEST));

    let h_nomax = build_normal_hints(10, 20, 400, 300, 200, 150, None);
    assert_eq!(h_nomax[0] & P_MAX_SIZE, 0);
    assert_eq!(h_nomax[7], 0);
    assert_eq!(h_nomax[8], 0);
}

fn mk_motion(win: Window, x: i16, y: i16, time: u32) -> MotionNotifyEvent {
    MotionNotifyEvent {
        event: win,
        event_x: x,
        event_y: y,
        root_x: x,
        root_y: y,
        time,
        ..Default::default()
    }
}

fn mk_expose(
    win: Window,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    count: u16,
) -> x11rb::protocol::xproto::ExposeEvent {
    x11rb::protocol::xproto::ExposeEvent {
        window: win,
        x,
        y,
        width,
        height,
        count,
        ..Default::default()
    }
}

#[test]
fn test_motion_coalescer_retains_newest_and_tracks_counts() {
    let mut mc = MotionCoalescer::new();
    assert!(!mc.has_pending());
    assert!(mc.take().is_none());

    mc.push(mk_motion(1, 10, 20, 100));
    mc.push(mk_motion(1, 30, 40, 101));
    mc.push(mk_motion(1, 55, 65, 102));

    assert!(mc.has_pending());
    assert_eq!(mc.received_count(), 3);
    assert_eq!(mc.coalesced_count(), 2);
    let took = mc.take().expect("latest motion");
    assert_eq!((took.event_x, took.event_y, took.time), (55, 65, 102));
    assert!(!mc.has_pending());

    mc.reset();
    assert_eq!(mc.received_count(), 0);
    assert_eq!(mc.coalesced_count(), 0);
}

#[test]
fn test_high_rate_drain_policy_8000hz_flood_never_starves_expose() {
    let win: Window = 0x1234;
    // Build a 1000-event simulated 8000 Hz flood (125 us apart):
    // ~90% MotionNotify interleaved with Expose, NoExposure, and GraphicsExposure.
    let mut flood: std::collections::VecDeque<Event> = std::collections::VecDeque::new();
    for i in 0..1000u32 {
        if i % 16 == 5 {
            let x = ((i * 7) % 1800) as u16;
            let y = ((i * 3) % 1000) as u16;
            flood.push_back(Event::Expose(mk_expose(win, x, y, 40, 24, 1)));
        } else if i % 32 == 11 {
            flood.push_back(Event::NoExposure(Default::default()));
        } else if i % 64 == 23 {
            flood.push_back(Event::GraphicsExposure(
                x11rb::protocol::xproto::GraphicsExposureEvent {
                    drawable: win,
                    x: 10,
                    y: 12,
                    width: 20,
                    height: 15,
                    ..Default::default()
                },
            ));
        } else {
            flood.push_back(Event::MotionNotify(mk_motion(
                win,
                (i % 1920) as i16,
                (i % 1080) as i16,
                1000 + i,
            )));
        }
    }

    let mut policy = HighRateDrainPolicy::new();
    assert_eq!(policy.budget(), 256);

    let mut pass_count = 0usize;
    let mut total_drained = 0usize;
    let mut expose_passes = 0usize;
    let mut last_motion_time = 0u32;

    while !flood.is_empty() {
        policy.begin_pass();
        while policy.can_continue() {
            let Some(ev) = flood.pop_front() else {
                break;
            };
            match policy.step_x11(ev, Some(win)) {
                DrainDecision::Absorbed => {}
                other => panic!("unexpected dispatch during motion/expose flood: {other:?}"),
            }
        }
        let summary = policy.finish_pass();
        pass_count += 1;
        total_drained += summary.drained_events;

        // Every bounded pass MUST stay <= 256 events so Expose repaints NEVER wait on all 1000!
        assert!(summary.drained_events <= 256);
        if summary.expose_bounds.is_some() {
            expose_passes += 1;
        }
        if let Some(m) = summary.trailing_motion {
            assert!(m.time > last_motion_time);
            last_motion_time = m.time;
        }
        if pass_count < 4 {
            assert_eq!(summary.drained_events, 256);
            assert!(summary.budget_reached);
            assert_eq!(summary.recommended_poll_timeout_ms(-1), 0);
        } else {
            assert_eq!(summary.drained_events, 232);
            assert!(!summary.budget_reached);
            assert_eq!(summary.recommended_poll_timeout_ms(-1), -1);
        }
    }

    assert_eq!(pass_count, 4);
    assert_eq!(total_drained, 1000);
    // Every pass delivered merged Expose damage promptly without starvation.
    assert_eq!(expose_passes, 4);
    assert_eq!(last_motion_time, 1000 + 999);
    assert!(policy.total_motion_coalesced() > 880);

    // Exact-budget pass reports `budget_reached == true` (timeout 0) so the next empty pass
    // confirms queue exhaustion cleanly.
    let mut exact = HighRateDrainPolicy::<i32>::with_budget(4);
    exact.begin_pass();
    for i in 0..4 {
        assert!(exact.can_continue());
        exact.push_motion(i);
    }
    assert!(!exact.can_continue());
    let s1 = exact.finish_pass();
    assert!(s1.budget_reached);
    assert_eq!(s1.trailing_motion, Some(3));
    assert_eq!(s1.recommended_poll_timeout_ms(-1), 0);
    exact.begin_pass();
    let s2 = exact.finish_pass();
    assert!(!s2.budget_reached);
    assert_eq!(s2.recommended_poll_timeout_ms(-1), -1);
}

#[test]
fn test_high_rate_drain_policy_order_sensitive_flush_and_window_isolation() {
    let win_main: Window = 0x100;
    let win_ghost: Window = 0x200;

    let mut policy = HighRateDrainPolicy::with_budget(64);
    policy.begin_pass();

    let btn_press = x11rb::protocol::xproto::ButtonPressEvent {
        event: win_main,
        detail: 1,
        event_x: 150,
        event_y: 250,
        time: 505,
        ..Default::default()
    };
    let btn_release = x11rb::protocol::xproto::ButtonReleaseEvent {
        event: win_main,
        detail: 1,
        event_x: 350,
        event_y: 450,
        time: 520,
        ..Default::default()
    };

    let events = vec![
        // Burst 1 across Expose/NoExposure/GraphicsExposure -> must coalesce to (150, 250, t=504)
        Event::MotionNotify(mk_motion(win_main, 10, 20, 500)),
        Event::Expose(mk_expose(win_main, 10, 20, 30, 40, 1)),
        Event::NoExposure(Default::default()),
        Event::MotionNotify(mk_motion(win_main, 80, 90, 502)),
        // Non-target window Expose must dispatch immediately WITHOUT flushing main motion or altering main bounds!
        Event::Expose(mk_expose(win_ghost, 0, 0, 64, 64, 0)),
        Event::GraphicsExposure(Default::default()),
        Event::MotionNotify(mk_motion(win_main, 150, 250, 504)),
        // ButtonPress MUST flush (150, 250, t=504) immediately before dispatching ButtonPress!
        Event::ButtonPress(btn_press),
        // Switch between windows flushes prior window's latest motion first
        Event::MotionNotify(mk_motion(win_main, 200, 300, 510)),
        Event::MotionNotify(mk_motion(win_ghost, 15, 25, 512)),
        Event::MotionNotify(mk_motion(win_main, 350, 450, 518)),
        // ButtonRelease flushes (350, 450, t=518) before release!
        Event::ButtonRelease(btn_release),
    ];

    let mut trace: Vec<(&'static str, Window, i16, i16)> = Vec::new();
    for ev in events {
        match policy.step_x11(ev, Some(win_main)) {
            DrainDecision::Absorbed => {}
            DrainDecision::CoalescedSwitch(prev) => {
                trace.push(("motion", prev.event, prev.event_x, prev.event_y));
            }
            DrainDecision::Dispatch {
                flush_motion,
                event,
            } => {
                if let Some(m) = flush_motion {
                    trace.push(("motion", m.event, m.event_x, m.event_y));
                }
                match event {
                    Event::Expose(e) => trace.push(("expose", e.window, e.x as i16, e.y as i16)),
                    Event::ButtonPress(b) => {
                        trace.push(("press", b.event, b.event_x, b.event_y))
                    }
                    Event::ButtonRelease(b) => {
                        trace.push(("release", b.event, b.event_x, b.event_y))
                    }
                    _ => trace.push(("other", 0, 0, 0)),
                }
            }
        }
    }
    let summary = policy.finish_pass();
    assert!(summary.trailing_motion.is_none());
    assert_eq!(
        summary.expose_bounds,
        Some(ExposeBounds {
            x0: 10,
            y0: 20,
            x1: 40,
            y1: 60,
        })
    );
    assert_eq!(summary.expose_events, 1);
    assert_eq!(summary.motion_events, 6);
    assert_eq!(summary.coalesced_motion_events, 2);
    assert!(!summary.budget_reached);

    assert_eq!(
        trace,
        vec![
            ("expose", win_ghost, 0, 0),
            ("motion", win_main, 150, 250),
            ("press", win_main, 150, 250),
            ("motion", win_main, 200, 300),
            ("motion", win_ghost, 15, 25),
            ("motion", win_main, 350, 450),
            ("release", win_main, 350, 450),
        ]
    );
}

#[test]
fn test_classify_x11_event_and_zero_expose_ignored() {
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::MotionNotify(Default::default())),
        DrainEventKind::Motion
    );
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::Expose(Default::default())),
        DrainEventKind::Expose
    );
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::NoExposure(Default::default())),
        DrainEventKind::BenignExposure
    );
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::GraphicsExposure(Default::default())),
        DrainEventKind::BenignExposure
    );
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::KeyPress(Default::default())),
        DrainEventKind::OrderSensitive
    );
    assert_eq!(
        HighRateDrainPolicy::classify_x11_event(&Event::ButtonPress(Default::default())),
        DrainEventKind::OrderSensitive
    );

    let mut policy = HighRateDrainPolicy::<(i32, i32)>::new();
    policy.begin_pass();
    policy.push_expose(10, 20, 0, 50);
    policy.push_expose(10, 20, 50, 0);
    assert_eq!(policy.expose_bounds(), None);
    policy.push_expose(10, 20, 30, 40);
    policy.push_expose(25, 10, 25, 45);
    let bounds = policy.expose_bounds().expect("merged bounds");
    assert_eq!(
        bounds,
        ExposeBounds {
            x0: 10,
            y0: 10,
            x1: 50,
            y1: 60,
        }
    );
    assert_eq!((bounds.width(), bounds.height()), (40, 50));
}
