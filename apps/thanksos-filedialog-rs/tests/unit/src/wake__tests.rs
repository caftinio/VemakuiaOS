// Tests moved from src/wake.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::time::{Duration, Instant};

#[test]
fn wake_unblocks_poll_from_another_thread_and_drains() {
    let w = Wake::new();
    assert!(w.is_live());
    assert!(!w.drain(), "fresh wake must not be pending");
    let w2 = w.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        w2.notify();
    });
    let t0 = Instant::now();
    poll_in(&[w.fd()], 10_000);
    assert!(t0.elapsed() < Duration::from_secs(5), "poll was not woken");
    t.join().unwrap();
    assert!(w.drain());
    assert!(!w.drain(), "second drain must be empty");
    // Several notifies collapse into one wake-up.
    w.notify();
    w.notify();
    assert!(w.drain());
    assert!(!w.drain());
}

#[test]
fn idle_poll_blocks_without_spurious_wakeups() {
    let w = Wake::new();
    let t0 = Instant::now();
    poll_in(&[w.fd()], 60);
    assert!(t0.elapsed() >= Duration::from_millis(50), "idle poll returned early");
    // A dead wake (fd -1) is ignored by poll and never claims a notification.
    let dead = Wake(None);
    dead.notify();
    assert_eq!(dead.fd(), -1);
    assert!(!dead.drain());
}
