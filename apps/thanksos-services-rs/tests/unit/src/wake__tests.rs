// Tests moved from src/wake.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn idle_loop_sleeps_until_an_event() {
    assert_eq!(loop_poll_ms(LoopNeeds::default(), Instant::now()), -1);
}

#[test]
fn poll_timeout_follows_deadlines_and_fallbacks() {
    let now = Instant::now();
    let n = LoopNeeds {
        deadline: Some(now + Duration::from_millis(250)),
        ..Default::default()
    };
    assert_eq!(loop_poll_ms(n, now), 250);
    // Past deadline: return at once (0), never negative (which would mean "forever").
    let n = LoopNeeds {
        deadline: Some(now),
        ..Default::default()
    };
    assert_eq!(loop_poll_ms(n, now + Duration::from_secs(3)), 0);
    // Far deadline is capped.
    let n = LoopNeeds {
        deadline: Some(now + Duration::from_secs(3600)),
        ..Default::default()
    };
    assert_eq!(loop_poll_ms(n, now), 5000);
    // Sub-ms deadline rounds up to 1 ms, not 0 (no spin).
    let n = LoopNeeds {
        deadline: Some(now + Duration::from_micros(300)),
        ..Default::default()
    };
    assert_eq!(loop_poll_ms(n, now), 1);
    // Fallbacks take the smallest.
    let n = LoopNeeds {
        no_wake: true,
        no_watch: true,
        ipc_clients: true,
        deadline: None,
    };
    assert_eq!(loop_poll_ms(n, now), FALLBACK_POLL_MS);
    let n = LoopNeeds {
        no_watch: true,
        ..Default::default()
    };
    assert_eq!(loop_poll_ms(n, now), NO_WATCH_POLL_MS);
}

#[test]
fn wake_notify_drain_round_trip_and_sender_wakes() {
    let w = Wake::new();
    assert!(w.is_live());
    assert!(!w.drain());
    let (tx, rx) = mpsc::channel::<u8>();
    let s = WakingSender::new(tx, w.clone());
    s.clone().send(7).unwrap();
    assert!(w.drain());
    assert!(!w.drain());
    assert_eq!(rx.try_recv().ok(), Some(7));
    drop(rx);
    // A dead receiver still reports the error and does not panic.
    assert!(s.send(1).is_err());
}

#[test]
fn signal_fd_is_idempotent_and_wakes_x_wait() {
    let a = init_signal_fd();
    assert!(a >= 0);
    assert_eq!(init_signal_fd(), a);
    assert_eq!(signal_fd(), a);
    // A pipe stands in for the X fd: nothing readable → times out → still alive.
    let mut p = [0; 2];
    assert_eq!(unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
    assert!(wait_x11(p[0], 0));
    // Peer closed → POLLHUP → reported dead (no busy loop on a lost X server).
    unsafe { libc::close(p[1]) };
    assert!(!wait_x11(p[0], 1000));
    assert!(x_fd_dead(libc::POLLHUP));
    assert!(!x_fd_dead(libc::POLLIN));
    unsafe { libc::close(p[0]) };
}
