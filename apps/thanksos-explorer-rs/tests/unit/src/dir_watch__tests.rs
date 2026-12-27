// Tests moved from src/dir_watch.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn test_dir_watcher_detects_create_and_debounces() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-explorer-dirwatch-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let mut watcher = DirWatcher::new().unwrap();
    watcher.watch(Some(&dir));
    watcher.poll_events();
    assert!(!watcher.has_pending_debounce());

    fs::write(dir.join("hello.txt"), b"hi").unwrap();
    watcher.poll_events();
    assert!(watcher.has_pending_debounce());
    assert!(!watcher.take_debounced(Duration::from_secs(10)));
    assert!(watcher.take_debounced(Duration::from_millis(0)));
    assert!(!watcher.has_pending_debounce());

    let _ = fs::remove_dir_all(&dir);
}
