// Tests moved from src/thumb_queue.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

fn drain(q: &ThumbQueue<u32, ()>) -> Vec<u32> {
    std::iter::from_fn(|| q.try_pop().map(|j| j.key)).collect()
}

#[test]
fn newest_request_decodes_first() {
    let q = ThumbQueue::new(64);
    for k in 0..5u32 {
        q.push(k, (), 1);
    }
    assert_eq!(drain(&q), vec![4, 3, 2, 1, 0]);
}

#[test]
fn repainted_pending_cell_jumps_to_front() {
    let q = ThumbQueue::new(64);
    for k in 0..4u32 {
        q.push(k, (), 1);
    }
    assert!(q.touch(&0, 2));
    assert!(!q.touch(&99, 2));
    // Re-pushing an existing key also re-prioritises it without duplicating it.
    q.push(1, (), 2);
    assert_eq!(q.len(), 4);
    assert_eq!(drain(&q), vec![1, 0, 3, 2]);
}

#[test]
fn cancel_drops_queue_and_invalidates_in_flight_jobs() {
    let q = ThumbQueue::new(64);
    for k in 0..300u32 {
        q.push(k, (), 1);
    }
    let in_flight = q.try_pop().expect("job");
    assert!(q.is_current(in_flight.gen_id));
    let new_gen = q.cancel_all();
    assert_eq!(q.len(), 0, "stale folder requests must be gone at once");
    assert!(!q.is_current(in_flight.gen_id));
    assert_eq!(q.generation(), new_gen);
    q.push(7, (), 2);
    let job = q.try_pop().expect("new job");
    assert_eq!(job.key, 7);
    assert_eq!(job.gen_id, new_gen);
}

#[test]
fn cap_evicts_oldest_offscreen_requests() {
    let q = ThumbQueue::new(3);
    let mut evicted = Vec::new();
    for k in 0..6u32 {
        evicted.extend(q.push(k, (), 1));
    }
    evicted.sort_unstable();
    assert_eq!(evicted, vec![0, 1, 2]);
    assert_eq!(drain(&q), vec![5, 4, 3]);
}

#[test]
fn prune_drops_cells_scrolled_out_of_view() {
    let q = ThumbQueue::new(4096);
    // Frame 1: the top of a 2,000-picture folder was visible.
    for k in 0..60u32 {
        q.push(k, (), 1);
    }
    // Frame 2: user dragged the scrollbar to the middle; cell 10 is still on screen.
    for k in 1000..1060u32 {
        q.push(k, (), 2);
    }
    q.touch(&10, 2);
    let mut pruned = q.prune_before(2);
    pruned.sort_unstable();
    assert_eq!(pruned.len(), 59);
    assert!(!pruned.contains(&10));
    let order = drain(&q);
    assert_eq!(order.len(), 61);
    assert_eq!(order[0], 10, "most recently painted cell first");
    assert_eq!(order[1], 1059);
    assert!(order.iter().all(|k| *k == 10 || *k >= 1000));
}

#[test]
fn close_wakes_blocked_workers() {
    let q: Arc<ThumbQueue<u32, ()>> = Arc::new(ThumbQueue::new(8));
    let qw = Arc::clone(&q);
    let h = thread::spawn(move || qw.pop_blocking().map(|j| j.key));
    thread::sleep(Duration::from_millis(20));
    q.close();
    assert_eq!(h.join().expect("worker"), None);
    q.push(1, (), 1);
    assert!(q.try_pop().is_none());
}

#[test]
fn blocked_worker_receives_pushed_job() {
    let q: Arc<ThumbQueue<u32, ()>> = Arc::new(ThumbQueue::new(8));
    let qw = Arc::clone(&q);
    let h = thread::spawn(move || qw.pop_blocking().map(|j| j.key));
    thread::sleep(Duration::from_millis(10));
    q.push(42, (), 1);
    assert_eq!(h.join().expect("worker"), Some(42));
}
