// Tests moved from src/worker.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_excluded_names_match_class_instance_and_process() {
    let names = split_wm_class(b"keepassxc\0KeePassXC\0");
    assert_eq!(names, vec!["keepassxc".to_string(), "keepassxc".to_string()]);
    let excluded = vec!["keepassxc".to_string(), "bitwarden".to_string()];
    assert!(is_excluded(&names, &excluded));
    assert!(!is_excluded(&split_wm_class(b"gedit\0Gedit\0"), &excluded));
    assert!(!is_excluded(&[], &excluded));
    // The test process itself: its name comes from /proc.
    let me = process_names(std::process::id());
    assert!(!me.is_empty());
    assert!(me.iter().all(|n| *n == n.to_lowercase()));
}

#[test]
fn test_worker_coalesces_index_writes_and_keeps_removals() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-clip-worker-{}-{}",
        std::process::id(),
        crate::store::now_secs_f64().to_bits()
    ));
    fs::create_dir_all(dir.join("data/aaaaaaaaaaaaaaaa")).unwrap();
    fs::create_dir_all(dir.join("data/bbbbbbbbbbbbbbbb")).unwrap();
    let w = Worker::start().unwrap();
    let sink = w.index_sink();
    sink(IndexWrite {
        root: dir.clone(),
        bytes: br#"{"version":1,"items":[]}"#.to_vec(),
        then_remove: vec![dir.join("data/aaaaaaaaaaaaaaaa")],
    });
    sink(IndexWrite {
        root: dir.clone(),
        bytes: br#"{"version":1,"items":[],"n":2}"#.to_vec(),
        then_remove: vec![dir.join("data/bbbbbbbbbbbbbbbb")],
    });
    assert!(w.finish().is_empty());
    let idx = fs::read_to_string(dir.join("index.json")).unwrap();
    assert!(idx.contains("\"n\":2"), "{idx}");
    assert!(!dir.join("data/aaaaaaaaaaaaaaaa").exists());
    assert!(!dir.join("data/bbbbbbbbbbbbbbbb").exists());
    let _ = fs::remove_dir_all(&dir);
}
