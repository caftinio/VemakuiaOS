// Tests moved from src/store.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::temp_root;

#[test]
fn rollback_restores_deleted_file_mode() {
    let r = temp_root("store-meta");
    let p = r.path("/etc/secret.conf");
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    write_atomic(&p, b"original", 0o600).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o7777, 0o600);
    let done = apply(&[Change { path: p.clone(), content: None }]).unwrap();
    assert!(!p.exists());
    assert!(done.rollback().is_empty());
    assert_eq!(fs::read(&p).unwrap(), b"original");
    assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o7777, 0o600);
}

#[test]
fn ensure_private_dir_tightens_existing_dir() {
    let r = temp_root("store-priv");
    let d = r.path("/run/thanksos-restore");
    fs::create_dir_all(&d).unwrap();
    fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
    ensure_private_dir(&d).unwrap();
    assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o7777, 0o700);
}
