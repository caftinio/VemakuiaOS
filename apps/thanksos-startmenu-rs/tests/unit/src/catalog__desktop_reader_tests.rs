// Tests moved from src/catalog.rs (module `desktop_reader_tests`). Compiled only in test builds.
use super::*;
use std::sync::mpsc;

const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Foo\nExec=/bin/true\n";

fn scratch(tag: &str) -> PathBuf {
    let base = env::temp_dir().join(format!("thanksos-sm-reader-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    base
}

/// Run `f` on a thread and fail (instead of hanging the suite) if it blocks.
fn within<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(5)).expect("desktop reader blocked")
}

fn walk(dir: &Path) -> HashMap<String, Option<DesktopApp>> {
    let d = dir.to_path_buf();
    within(move || {
        let mut seen = HashMap::new();
        walk_desktop_dir(&d, &d, 4, &mut seen);
        seen
    })
}

#[test]
fn fifo_named_desktop_does_not_block() {
    let base = scratch("fifo");
    let fifo = base.join("x.desktop");
    let c = CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    std::os::unix::fs::symlink(&fifo, base.join("via-link.desktop")).unwrap();
    fs::write(base.join("ok.desktop"), ENTRY).unwrap();

    let seen = walk(&base);
    assert!(matches!(seen.get("x.desktop"), Some(None)), "FIFO must be skipped");
    assert!(matches!(seen.get("via-link.desktop"), Some(None)));
    assert!(matches!(seen.get("ok.desktop"), Some(Some(_))));
    let f2 = fifo.clone();
    assert!(within(move || read_text_bounded(&f2, DESKTOP_FILE_MAX)).is_none());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn oversized_and_device_entries_are_skipped() {
    let base = scratch("big");
    let mut big = String::from(ENTRY);
    big.push_str(&format!("Comment={}\n", "x".repeat(DESKTOP_FILE_MAX as usize)));
    fs::write(base.join("big.desktop"), big).unwrap();
    std::os::unix::fs::symlink("/dev/zero", base.join("zero.desktop")).unwrap();
    let mut edge = String::from(ENTRY);
    edge.push_str(&"#".repeat(DESKTOP_FILE_MAX as usize - edge.len()));
    fs::write(base.join("edge.desktop"), &edge).unwrap();

    let seen = walk(&base);
    assert!(matches!(seen.get("big.desktop"), Some(None)), "oversized file must be skipped");
    assert!(matches!(seen.get("zero.desktop"), Some(None)), "/dev/zero must be skipped");
    assert!(matches!(seen.get("edge.desktop"), Some(Some(_))), "a file at the cap is fine");
    assert!(read_text_bounded(Path::new("/dev/zero"), DESKTOP_FILE_MAX).is_none());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn subdir_entries_use_the_xdg_desktop_file_id() {
    let user = scratch("id-user");
    let sys = scratch("id-sys");
    fs::create_dir_all(sys.join("kde4")).unwrap();
    fs::create_dir_all(sys.join("other")).unwrap();
    fs::write(sys.join("kde4/foo.desktop"), ENTRY).unwrap();
    fs::write(sys.join("kde4/same.desktop"), ENTRY).unwrap();
    fs::write(sys.join("other/same.desktop"), ENTRY).unwrap();
    fs::write(sys.join("kde4/hidden.desktop"), ENTRY).unwrap();
    // A user override by ID shadows the system subdir entry with the same ID.
    fs::write(
        user.join("kde4-hidden.desktop"),
        "[Desktop Entry]\nType=Application\nName=x\nHidden=true\n",
    )
    .unwrap();

    assert_eq!(
        desktop_file_id(&sys, &sys.join("kde4/foo.desktop")).as_deref(),
        Some("kde4-foo.desktop")
    );
    let mut seen = HashMap::new();
    walk_desktop_dir(&user, &user, 4, &mut seen);
    walk_desktop_dir(&sys, &sys, 4, &mut seen);
    let ids: HashSet<String> = seen.into_values().flatten().map(|a| a.id).collect();
    assert!(ids.contains("kde4-foo.desktop"));
    // Same file name in two subdirs: two distinct IDs, neither hides the other.
    assert!(ids.contains("kde4-same.desktop") && ids.contains("other-same.desktop"));
    assert!(!ids.contains("kde4-hidden.desktop"));
    assert!(!ids.contains("foo.desktop"));

    assert_eq!(
        resolve_desktop_id_in(&sys, "kde4-foo.desktop", 4),
        Some(sys.join("kde4/foo.desktop"))
    );
    assert_eq!(resolve_desktop_id_in(&sys, "kde4-nope.desktop", 4), None);
    let _ = fs::remove_dir_all(&user);
    let _ = fs::remove_dir_all(&sys);
}
