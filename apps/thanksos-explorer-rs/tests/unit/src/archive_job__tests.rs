// Tests moved from src/archive_job.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::fs_ops::JobKind;

#[test]
fn questions_wait_on_the_handle_and_cancel_ends_them() {
    let h = Arc::new(FileJobHandle::new(JobKind::Extract, &[PathBuf::from("/a.zip")], Path::new("/d")));
    let ev = serde_json::json!({"text": "This archive expands to 20 GB"});
    let (h2, ev2) = (Arc::clone(&h), ev.clone());
    let t = std::thread::spawn(move || ask_on_handle(&h2, &ev2));
    while h.pending_question().is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(h.pending_question().as_deref(), Some("This archive expands to 20 GB"));
    h.answer_question(true);
    assert!(t.join().unwrap());
    assert!(h.pending_question().is_none(), "cleared once answered");
    // Cancel while waiting is a "no".
    let h2 = Arc::clone(&h);
    let t = std::thread::spawn(move || ask_on_handle(&h2, &ev));
    while h.pending_question().is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    h.cancelled.store(true, Ordering::SeqCst);
    assert!(!t.join().unwrap());
}

#[test]
fn a_failed_extraction_leaves_no_folder_it_made() {
    let root = std::env::temp_dir().join(format!("thanksos-explorer-arcjob-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("bad.zip"), b"PK\x03\x04 not really").unwrap();
    let dest = root.join("new/deeper");
    let h = FileJobHandle::new(JobKind::Extract, &[root.join("bad.zip")], &dest);
    assert!(extract(&h, &root.join("bad.zip"), &dest, None, None).is_err());
    assert!(!root.join("new").exists(), "the folders made for it are gone");
    let _ = std::fs::remove_dir_all(&root);
}
