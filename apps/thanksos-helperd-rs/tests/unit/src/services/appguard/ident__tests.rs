// Tests moved from src/services/appguard/ident.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn deleted_suffix_is_split() {
    assert_eq!(parse_exe_link("/usr/bin/x (deleted)"), ("/usr/bin/x".into(), true));
    assert_eq!(parse_exe_link("/usr/bin/x"), ("/usr/bin/x".into(), false));
}

#[test]
fn stat_ident_of_a_real_file() {
    let k = ident_stat(Path::new("/proc/self/exe")).unwrap();
    assert!(k.ino > 0);
    let again = ident_stat(&std::fs::read_link("/proc/self/exe").unwrap()).unwrap();
    assert_eq!(k, again);
    assert!(ident_stat(Path::new("/nonexistent/x")).is_err());
    assert!(ident_stat(Path::new("/")).is_err());
    assert!(ident_stat(Path::new("/dev/null")).is_err(), "a device node is no program");
}

#[test]
fn a_fifo_is_refused_without_waiting_for_a_writer() {
    let dir = std::env::temp_dir().join(format!("thanksos-ident-fifo-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let fifo = dir.join("exe");
    let c = std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let f = fifo.clone();
    std::thread::spawn(move || {
        let _ = tx.send(ident_stat(&f).is_err());
    });
    // A plain open would wait here forever for a writer.
    let refused = rx.recv_timeout(std::time::Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(refused, Ok(true), "ident_stat waited on a FIFO or accepted it");
}

#[test]
fn update_adds_a_key_and_keeps_the_running_one() {
    let mut c = Cache::default();
    let (a, b) = (FwIdent::new(1, 10, 0), FwIdent::new(1, 11, 0));
    assert!(c.refresh("/opt/app", Ok(a), false, || None, &|_| false));
    assert_eq!(c.keys("/opt/app"), vec![a]);
    // Updated while the old build still runs: both keys match.
    assert!(c.refresh("/opt/app", Ok(b), false, || None, &|k| *k == a));
    assert_eq!(c.keys("/opt/app"), vec![a, b]);
    // The old process ended: only the new key stays.
    assert!(c.refresh("/opt/app", Ok(b), false, || None, &|_| false));
    assert_eq!(c.keys("/opt/app"), vec![b]);
    assert!(!c.refresh("/opt/app", Ok(b), false, || None, &|_| false));
}

#[test]
fn pinned_build_sends_a_changed_file_to_review() {
    let mut c = Cache::default();
    let (a, b) = (FwIdent::new(1, 10, 0), FwIdent::new(1, 11, 0));
    c.programs.insert(
        "/opt/app".into(),
        Entry { keys: vec![a], sha256: "aa".into(), pinned: true, review: false },
    );
    assert!(c.refresh("/opt/app", Ok(b), false, || Some("bb".into()), &|_| false));
    assert_eq!(c.keys("/opt/app"), vec![a]);
    assert_eq!(c.health("/opt/app", &Ok(b), false), Health::Replaced);
    // The same bytes again (reinstall): the new inode is accepted.
    let mut c2 = Cache::default();
    c2.programs.insert("/opt/app".into(), Entry { keys: vec![a], sha256: "aa".into(), pinned: true, review: false });
    c2.refresh("/opt/app", Ok(b), false, || Some("aa".into()), &|_| false);
    assert_eq!(c2.keys("/opt/app"), vec![b]);
}

#[test]
fn health_states() {
    let mut c = Cache::default();
    let a = FwIdent::new(1, 10, 0);
    c.refresh("/x", Ok(a), false, || None, &|_| false);
    assert_eq!(c.health("/x", &Ok(a), false), Health::Ok);
    assert_eq!(c.health("/x", &Ok(FwIdent::new(1, 12, 0)), false), Health::Replaced);
    let gone: io::Result<FwIdent> = Err(io::Error::from(io::ErrorKind::NotFound));
    assert_eq!(c.health("/x", &gone, false), Health::Missing);
    assert_eq!(c.health("/x", &gone, true), Health::Deleted);
}

#[test]
fn names_and_units() {
    assert_eq!(display_name("/usr/bin/firefox"), "Firefox");
    assert_eq!(display_name("/home/u/Apps/Tool.AppImage"), "Tool");
    assert!(valid_unit("systemd-resolved.service"));
    assert!(valid_unit("getty@tty1.service"));
    assert!(!valid_unit("x.socket"));
    assert!(!valid_unit("-x.service"));
    assert!(!valid_unit("a b.service"));
}

#[test]
fn file_sha256_streams_multi_chunk_and_enforces_size_limit() {
    let dir = std::env::temp_dir().join(format!("thanksos-ident-sha-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("blob.bin");
    // > 64 KiB to exercise multiple streaming chunks.
    let data: Vec<u8> = (0..(HASH_CHUNK_BYTES * 2 + 137)).map(|i| (i % 251) as u8).collect();
    std::fs::write(&p, &data).unwrap();
    assert_eq!(file_sha256(&p).unwrap(), crate::hash::sha256_hex(&data));
    let err = file_sha256_bounded(&p, (HASH_CHUNK_BYTES as u64) - 1).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    let _ = std::fs::remove_dir_all(&dir);
}
