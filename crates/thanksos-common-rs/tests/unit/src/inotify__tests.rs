// Tests moved from src/inotify.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn test_inotify_detects_atomic_rename_and_write() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-inotify-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("theme.json");
    let ignored = dir.join("other.txt");

    let mut watcher = FileWatcher::new(std::slice::from_ref(&target)).unwrap();

    // Unrelated file should not trigger target.
    fs::write(&ignored, "hi").unwrap();
    assert!(watcher.drain_changes().is_empty());

    // Atomic write via temp + rename triggers IN_MOVED_TO on target.
    let tmp = dir.join(".theme.tmp");
    fs::write(&tmp, r#"{"shell":"light"}"#).unwrap();
    fs::rename(&tmp, &target).unwrap();

    let hits = watcher.drain_changes();
    assert_eq!(hits, vec![target]);

    let _ = fs::remove_dir_all(&dir);
}

/// Scratch folder removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("thanksos-inotify-swap-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn readable(w: &FileWatcher) -> bool {
    let mut p = libc::pollfd { fd: w.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    unsafe { libc::poll(&mut p, 1, 20) > 0 }
}

/// Drain like a `poll(2)` loop does and return everything reported until the queue is quiet.
fn settle(w: &mut FileWatcher) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    for _ in 0..20 {
        if !readable(w) {
            return seen;
        }
        seen.extend(w.drain_changes());
    }
    panic!("the watcher keeps waking itself up");
}

#[test]
fn test_replaced_directory_does_not_loop() {
    let base = Scratch::new();
    let (a, b) = (base.0.join("a"), base.0.join("b"));
    let (ta, tb) = (a.join("x.json"), b.join("y.json"));
    let mut w = FileWatcher::new(&[ta.clone(), tb.clone()]).unwrap();

    for round in 0..3 {
        // Another folder takes the place of the watched one.
        let fresh = base.0.join("fresh");
        fs::create_dir(&fresh).unwrap();
        fs::rename(&a, base.0.join(format!("old{round}"))).unwrap();
        fs::rename(&fresh, &a).unwrap();
        assert_eq!(settle(&mut w), std::slice::from_ref(&ta), "round {round}");

        // The new folder is watched, the one moved away is not.
        fs::write(base.0.join(format!("old{round}/x.json")), "{}").unwrap();
        assert!(settle(&mut w).is_empty());
        fs::write(&ta, "{}").unwrap();
        assert!(settle(&mut w).contains(&ta));
    }

    // Deleted: the kernel drops the watch itself and reports it.
    fs::remove_dir_all(&a).unwrap();
    assert!(settle(&mut w).contains(&ta));
    fs::write(&ta, "{}").unwrap();
    assert!(settle(&mut w).contains(&ta));

    fs::write(&tb, "{}").unwrap();
    assert!(settle(&mut w).contains(&tb));
}

#[test]
fn test_rearm_keeps_healthy_watches_and_their_queued_events() {
    let base = Scratch::new();
    let (ta, tb) = (base.0.join("a/x.json"), base.0.join("b/y.json"));
    let mut w = FileWatcher::new(&[ta, tb.clone()]).unwrap();
    fs::write(&tb, "{}").unwrap();
    w.arm_all();
    assert_eq!(settle(&mut w), [tb]);
}
