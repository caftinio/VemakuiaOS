// Tests moved from src/xauth.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::env;
use std::os::unix::fs::{symlink, PermissionsExt};

#[test]
fn test_magic_cookie_randomness_and_encoding_roundtrip() {
    let c1 = MagicCookie::generate().unwrap();
    let c2 = MagicCookie::generate().unwrap();
    assert_ne!(c1.as_bytes(), c2.as_bytes());
    assert_eq!(c1.as_bytes().len(), COOKIE_LEN);

    let e1 = XauthEntry::mit_magic_cookie("thanksos-pc", ":0", &c1);
    let e2 = XauthEntry::mit_magic_cookie("thanksos-pc", "1", &c2);
    let mut raw = e1.encode().unwrap();
    e2.encode_into(&mut raw).unwrap();

    let parsed = parse_xauthority(&raw).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0], e1);
    assert_eq!(parsed[0].family, FAMILY_LOCAL);
    assert_eq!(parsed[0].address, b"thanksos-pc");
    assert_eq!(parsed[0].number, b"0");
    assert_eq!(parsed[0].name, MIT_MAGIC_COOKIE_1);
    assert_eq!(parsed[0].data, c1.as_bytes());
    assert_eq!(parsed[1], e2);
}

#[test]
fn test_atomic_write_fd_only_0600_and_zero_pathname_chmod() {
    let dir = env::temp_dir().join(format!("thanksos-dm-xauth-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("user-auth-1000-0-deadbeef");

    let c1 = MagicCookie::from_bytes([1u8; 16]);
    let c2 = MagicCookie::from_bytes([2u8; 16]);

    write_xauthority_atomic(
        &p,
        &[
            XauthEntry::mit_magic_cookie("host1", "0", &c1),
            XauthEntry::mit_magic_cookie("host1", "1", &c2),
        ],
        None,
    )
    .unwrap();

    let mode = fs::symlink_metadata(&p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let entries = parse_xauthority(&fs::read(&p).unwrap()).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|e| e.number == b"0" && e.data == [1u8; 16]));
    assert!(entries.iter().any(|e| e.number == b"1" && e.data == [2u8; 16]));

    // Truncated data returns error cleanly
    assert!(parse_xauthority(&[0x01, 0x00, 0x00, 0x05, b'a']).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_ensure_secure_run_dir_ownership_mode_and_symlink_checks() {
    let base = env::temp_dir().join(format!("thanksos-dm-rundir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let my_uid = unsafe { libc::geteuid() };

    // 1. Fresh directory created with 0755 passes for matching owner UID
    let good = base.join("good");
    ensure_secure_run_dir_owned(&good, my_uid).expect("fresh 0755 dir must pass");
    let mode = fs::symlink_metadata(&good).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o711, "run dir must not be listable");

    // 2. Wrong expected UID must fail closed (e.g. non-root dir checked for root)
    let wrong_uid = my_uid.wrapping_add(1);
    assert!(ensure_secure_run_dir_owned(&good, wrong_uid).is_err());
    if my_uid != 0 {
        assert!(ensure_secure_run_dir(&good).is_err());
    }

    // 3. Symlink at run_dir path MUST be rejected (O_NOFOLLOW)
    let link = base.join("symlink-run");
    symlink(&good, &link).unwrap();
    assert!(ensure_secure_run_dir_owned(&link, my_uid).is_err());

    // 4. Group- or world-writable directory MUST be rejected
    let writable = base.join("writable");
    fs::create_dir(&writable).unwrap();
    fs::set_permissions(&writable, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(ensure_secure_run_dir_owned(&writable, my_uid).is_err());
    fs::set_permissions(&writable, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(ensure_secure_run_dir_owned(&writable, my_uid).is_err());

    // 5. Regular file at run_dir path MUST be rejected (O_DIRECTORY)
    let file = base.join("not-a-dir");
    fs::write(&file, b"nope").unwrap();
    assert!(ensure_secure_run_dir_owned(&file, my_uid).is_err());

    let _ = fs::remove_dir_all(&base);
}
