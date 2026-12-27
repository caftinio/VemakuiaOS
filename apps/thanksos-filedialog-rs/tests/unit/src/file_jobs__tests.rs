// Tests moved from src/file_jobs.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::time::Instant;

fn temp_root(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-fd-jobs-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn paste_runs_off_thread_and_wakes_the_dialog() {
    let root = temp_root("wake");
    let (a, b) = (root.join("a"), root.join("b"));
    fs::create_dir_all(a.join("sub")).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("sub/x.txt"), b"x").unwrap();
    let waker = JobWaker::new();
    assert!(!waker.take_finished());
    let (src, dest) = (vec![a.join("sub")], b.clone());
    waker.spawn(move || paste_into(&src, &dest, false));
    let t0 = Instant::now();
    // The dialog blocks in poll() on the job's eventfd: no timer is needed to see the end.
    while !waker.take_finished() {
        assert!(t0.elapsed() < Duration::from_secs(10), "job never woke the dialog");
        crate::wake::poll_in(&[waker.wake().fd()], 10_000);
    }
    wait_for_all();
    assert_eq!(fs::read(b.join("sub/x.txt")).unwrap(), b"x");
    assert!(a.join("sub/x.txt").is_file(), "copy keeps the source");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn paste_never_overwrites_moves_on_cut_and_refuses_recursion() {
    let root = temp_root("names");
    let dest = root.join("dest");
    fs::create_dir_all(&dest).unwrap();
    fs::write(root.join("f.txt"), b"new").unwrap();
    fs::write(dest.join("f.txt"), b"old").unwrap();
    paste_into(&[root.join("f.txt")], &dest, true);
    assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dest.join("f.txt (2)")).unwrap(), b"new");
    assert!(!root.join("f.txt").exists());
    // A folder pasted into itself or into its own child is skipped
    fs::create_dir_all(dest.join("child")).unwrap();
    paste_into(std::slice::from_ref(&dest), &dest.join("child"), false);
    paste_into(std::slice::from_ref(&dest), &dest, false);
    assert_eq!(fs::read_dir(dest.join("child")).unwrap().count(), 0);
    assert!(!dest.join("dest").exists());

    // Symlink to a directory copied/cut never wipes the target directory.
    let target_dir = root.join("victim");
    fs::create_dir_all(&target_dir).unwrap();
    fs::write(target_dir.join("keep.txt"), b"important").unwrap();
    let link = root.join("link_to_victim");
    std::os::unix::fs::symlink(&target_dir, &link).unwrap();
    paste_into(std::slice::from_ref(&link), &dest, false);
    assert!(fs::symlink_metadata(dest.join("link_to_victim")).unwrap().file_type().is_symlink());
    assert!(target_dir.join("keep.txt").is_file());

    let _ = fs::remove_dir_all(&root);
}
