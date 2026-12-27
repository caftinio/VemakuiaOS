// Tests moved from src/ops.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn luks_block_is_idempotent_and_removable() {
    let base = "# modules\nfoo\n";
    let with = luks_modules(base, true);
    assert!(with.starts_with(base));
    assert!(with.contains("\nusbhid\n") && with.contains("\ni8042\n"));
    assert_eq!(luks_modules(&with, true), with);
    assert_eq!(luks_modules(&with, false), base);
}

#[test]
fn foreign_os_detection() {
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-esp-{}-{}", std::process::id(), crate::unique()));
    fs::create_dir_all(d.join("EFI/debian")).unwrap();
    fs::create_dir_all(d.join("EFI/BOOT")).unwrap();
    fs::create_dir_all(d.join("EFI/Linux")).unwrap();
    let c = Ctx::open(Some(&d), false, false).unwrap();
    assert_eq!(foreign_os_on_esp(&c, &c.root), None);
    fs::create_dir_all(d.join("EFI/Microsoft/Boot")).unwrap();
    assert_eq!(foreign_os_on_esp(&c, &c.root).as_deref(), Some("Microsoft"));
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn gate_refuses_the_real_root_only() {
    assert!(matches!(Ctx::open(None, true, true), Err(OpError::Refused(_))));
    assert!(Ctx::open(None, false, true).is_ok(), "read-only commands are fine");
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-gate-{}-{}", std::process::id(), crate::unique()));
    fs::create_dir_all(&d).unwrap();
    let c = Ctx::open(Some(&d), true, true).unwrap();
    assert!(!c.real);
    // a fake root that is a symlink to / is still the real root
    let l = d.join("slash");
    std::os::unix::fs::symlink("/", &l).unwrap();
    assert!(matches!(Ctx::open(Some(&l), true, true), Err(OpError::Refused(_))));
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn real_root_and_lock() {
    assert!(is_real_root(Path::new("/")));
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-lock-{}-{}", std::process::id(), crate::unique()));
    fs::create_dir_all(&d).unwrap();
    assert!(!is_real_root(&fs::canonicalize(&d).unwrap()));
    let mut a = Ctx::open(Some(&d), true, true).unwrap();
    assert_eq!(a.running, None, "a fake root has no running kernel unless given");
    a.lock().unwrap();
    a.lock().unwrap(); // re-entrant within one context
    // a second holder is refused while the first one holds it
    let f = fs::File::open(d.join("var/lib/thanksos-boot/lock")).unwrap();
    // SAFETY: flock on our own descriptor.
    assert_ne!(unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&f), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    drop(a);
    assert_eq!(unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&f), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn stale_temp_files_are_swept() {
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-sweep-{}-{}", std::process::id(), crate::unique()));
    fs::create_dir_all(d.join("esp/EFI/Linux")).unwrap();
    fs::create_dir_all(d.join("esp/thanksos/7.0.0-48-generic")).unwrap();
    fs::write(d.join("esp/EFI/Linux/.thanksos-7.3.8-thanksos2+3-0.efi.thanksos-tmp-123-4-0000"), b"x").unwrap();
    fs::write(d.join("esp/thanksos/7.0.0-48-generic/.linux.thanksos-tmp-1-1-1"), b"x").unwrap();
    fs::write(d.join("esp/EFI/Linux/thanksos-7.3.8-thanksos2+3-0.efi"), b"keep").unwrap();
    let mut c = Ctx::open(Some(&d), true, false).unwrap();
    let esp = c.p("/esp");
    sweep_tmp(&mut c, &esp).unwrap();
    assert_eq!(fs::read_dir(d.join("esp/EFI/Linux")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(d.join("esp/thanksos/7.0.0-48-generic")).unwrap().count(), 0);
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn paths_stay_inside_the_root() {
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-paths-{}-{}", std::process::id(), crate::unique()));
    fs::create_dir_all(d.join("etc")).unwrap();
    let mut c = Ctx::open(Some(&d), true, false).unwrap();
    assert_eq!(c.p("/../../etc/x"), c.root.join("etc/x"));
    // absolute symlink is re-rooted, never read from the host
    fs::create_dir_all(d.join("usr/lib")).unwrap();
    fs::write(d.join("usr/lib/os-release"), "ID=fake\n").unwrap();
    std::os::unix::fs::symlink("/usr/lib/os-release", d.join("etc/os-release")).unwrap();
    assert_eq!(c.read_text("/etc/os-release").as_deref(), Some("ID=fake\n"));
    // a directory symlink out of the root is refused for writes
    std::os::unix::fs::symlink("/tmp", d.join("escape")).unwrap();
    assert!(c.write("/escape/x", b"1", 0o644).is_err());
    let probe = format!("thanksos-bootctl-must-not-exist-{}", crate::unique());
    assert!(c.write(&format!("/escape/{probe}/x"), b"1", 0o644).is_err());
    assert!(!Path::new("/tmp").join(&probe).exists(), "no directory created outside the root");
    fs::remove_dir_all(&d).unwrap();
}
