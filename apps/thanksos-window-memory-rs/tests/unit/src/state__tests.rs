// Tests moved from src/state.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn tmp_state(tag: &str) -> (PathBuf, StatePaths) {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-wm-state-{}-{}-{}",
        tag,
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let sp = StatePaths::from_state_home(dir.join("state"));
    (dir, sp)
}

#[test]
fn test_spot_name_validation() {
    assert!(is_valid_spot_name("plain.name-1"));
    assert!(is_valid_spot_name("ha"));
    assert!(!is_valid_spot_name(""));
    assert!(!is_valid_spot_name("."));
    assert!(!is_valid_spot_name(".."));
    assert!(!is_valid_spot_name("../outside"));
    assert!(!is_valid_spot_name("/abs/path"));
    assert!(!is_valid_spot_name("a/b"));
    assert!(!is_valid_spot_name("a\0b"));
}

#[test]
fn test_atomic_save_and_read() {
    let (dir, sp) = tmp_state("save");
    fs::create_dir_all(&sp.spots_dir).unwrap();
    let other = sp.spots_dir.join("same.tmp");
    fs::write(&other, "half written by another recorder").unwrap();

    let s = Spot {
        x: 10,
        y: 20,
        w: 300,
        h: 400,
    };
    let f = Frame { left: 2, top: 62 };
    save_spot(&sp, "same", s, Some(f)).unwrap();
    assert_eq!(
        fs::read_to_string(sp.spots_dir.join("same")).unwrap(),
        "10 20 300 400 2 62\n"
    );
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "half written by another recorder"
    );
    assert_eq!(read_raw_spot(&sp, "same"), Some((s, Some(f))));
    assert!(save_spot(&sp, "../escape", s, None).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_migrate_move_stopped_fresh_link_exdev() {
    // 1. Move + relative symlink
    let (dir, sp) = tmp_state("move");
    fs::create_dir_all(&sp.old_state_dir).unwrap();
    fs::write(sp.old_state_dir.join("one"), "10 20 300 400 2 60\n").unwrap();
    assert_eq!(migrate(&sp), "moved");
    assert!(is_symlink(&sp.old_state_dir));
    assert_eq!(
        fs::read_link(&sp.old_state_dir).unwrap(),
        PathBuf::from("thanksos/window-memory/spots")
    );
    assert_eq!(
        fs::read_to_string(sp.spots_dir.join("one")).unwrap(),
        "10 20 300 400 2 60\n"
    );
    assert_eq!(migrate(&sp), "done");
    let _ = fs::remove_dir_all(&dir);

    // 2. Stopped run -> pending link repaired
    let (dir, sp) = tmp_state("stopped");
    fs::create_dir_all(&sp.spots_dir).unwrap();
    fs::write(sp.spots_dir.join("k"), "1 2 300 400\n").unwrap();
    write_mark(
        &sp.mark_file,
        &json!({"from": sp.old_state_dir.to_string_lossy(), "time": 1, "link": "pending"}),
    )
    .unwrap();
    assert_eq!(migrate(&sp), "linked");
    assert!(is_symlink(&sp.old_state_dir));
    assert_eq!(migrate(&sp), "done");
    let _ = fs::remove_dir_all(&dir);

    // 3. Fresh account
    let (dir, sp) = tmp_state("fresh");
    assert_eq!(migrate(&sp), "none");
    assert!(!lexists(&sp.old_state_dir));
    assert!(!lexists(&sp.spots_dir));
    let _ = fs::remove_dir_all(&dir);

    // 4. Old path is a symlink -> copied, symlink preserved
    let (dir, sp) = tmp_state("oldlink");
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("c"), "1 2 300 400\n").unwrap();
    fs::create_dir_all(&sp.state_home).unwrap();
    unix_fs::symlink(&elsewhere, &sp.old_state_dir).unwrap();
    assert_eq!(migrate(&sp), "copied");
    assert_eq!(fs::read_link(&sp.old_state_dir).unwrap(), elsewhere);
    assert_eq!(
        fs::read_to_string(sp.spots_dir.join("c")).unwrap(),
        "1 2 300 400\n"
    );
    let _ = fs::remove_dir_all(&dir);

    // 5. EXDEV -> copied, old folder preserved
    let (dir, sp) = tmp_state("exdev");
    fs::create_dir_all(&sp.old_state_dir).unwrap();
    fs::write(sp.old_state_dir.join("d"), "1 2 300 400\n").unwrap();
    let res = migrate_with_rename(&sp, |_, _| Err(io::Error::from_raw_os_error(libc::EXDEV)));
    assert_eq!(res, "copied");
    assert!(sp.old_state_dir.is_dir() && !is_symlink(&sp.old_state_dir));
    assert!(sp.spots_dir.join("d").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_spot_files_never_panic_and_are_range_limited() {
    let (dir, sp) = tmp_state("corrupt");
    fs::create_dir_all(&sp.spots_dir).unwrap();
    let cases: &[(&str, &[u8])] = &[
        ("empty", b""),
        ("short", b"1 2 3"),
        ("garbage", b"\xff\xfe not numbers at all"),
        ("letters", b"a b c d e f"),
    ];
    for (name, bytes) in cases {
        fs::write(sp.spots_dir.join(name), bytes).unwrap();
        assert_eq!(read_raw_spot(&sp, name), None, "{name}");
    }
    fs::write(
        sp.spots_dir.join("huge"),
        "2147483647 -2147483648 2147483647 2147483647 -2147483648 2147483647\n",
    )
    .unwrap();
    let (s, f) = read_raw_spot(&sp, "huge").unwrap();
    assert_eq!(
        s,
        Spot { x: COORD_LIMIT, y: -COORD_LIMIT, w: COORD_LIMIT, h: COORD_LIMIT }
    );
    assert_eq!(f, Some(Frame { left: 0, top: FRAME_LIMIT }));
    assert!(s.in_range() && f.unwrap().in_range());
    assert!(!Spot { x: i32::MAX, y: 0, w: 100, h: 100 }.in_range());
    assert!(!Frame { left: -1, top: 0 }.in_range());

    // Oversized file (> 4 KiB) and a directory named like a spot are ignored.
    let mut big = "10 20 300 400 ".to_string();
    big.push_str(&"9 ".repeat(4000));
    fs::write(sp.spots_dir.join("big"), big).unwrap();
    assert_eq!(read_raw_spot(&sp, "big"), None);
    fs::create_dir_all(sp.spots_dir.join("adir")).unwrap();
    assert_eq!(read_raw_spot(&sp, "adir"), None);
    // list_spots skips all of them without panicking and keeps the clamped valid one.
    let names: Vec<String> = list_spots(&sp).into_iter().map(|t| t.0).collect();
    assert_eq!(names, vec!["huge".to_string()]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_fifo_spot_file_does_not_block() {
    let (dir, sp) = tmp_state("fifo");
    fs::create_dir_all(&sp.spots_dir).unwrap();
    let fifo = sp.spots_dir.join("pipe");
    let c = std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).unwrap();
    // SAFETY: valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    // Opening a FIFO for reading with no writer would block forever; must return None at once.
    assert_eq!(read_raw_spot(&sp, "pipe"), None);
    assert!(list_spots(&sp).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_spots_dir_is_a_file_or_missing() {
    let (dir, sp) = tmp_state("notdir");
    assert!(list_spots(&sp).is_empty());
    assert_eq!(read_raw_spot(&sp, "x"), None);
    assert!(!delete_spot(&sp, "x").unwrap());
    fs::create_dir_all(&sp.app_dir).unwrap();
    fs::write(&sp.spots_dir, "not a dir").unwrap();
    assert!(list_spots(&sp).is_empty());
    assert!(save_spot(&sp, "x", Spot { x: 0, y: 0, w: 200, h: 200 }, None).is_err());
    // Failed save leaves no temp file behind next to the bogus spots "dir".
    let leftovers: Vec<_> = fs::read_dir(&sp.app_dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_migration_mark_is_tolerated() {
    let (dir, sp) = tmp_state("mark");
    fs::create_dir_all(&sp.spots_dir).unwrap();
    for junk in ["", "{", "[1,2]", "null", "{\"link\": 5}"] {
        fs::write(&sp.mark_file, junk).unwrap();
        assert_eq!(migrate(&sp), "done", "{junk:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}
