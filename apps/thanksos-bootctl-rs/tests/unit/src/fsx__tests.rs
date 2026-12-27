// Tests moved from src/fsx.rs (module `tests`). Compiled only in test builds.
use super::*;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-bootctl-fsx-{tag}-{}-{}", std::process::id(), crate::unique()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(d).unwrap()
}

#[test]
fn symlinks_are_resolved_inside_the_root() {
    let base = tmpdir("in");
    let root = base.join("root");
    let outside = base.join("outside");
    std::fs::create_dir_all(root.join("etc")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret"), b"host").unwrap();
    let r = Root::open(&root).unwrap();
    // an absolute symlink is re-rooted
    std::fs::write(root.join("etc/real"), b"inside").unwrap();
    std::os::unix::fs::symlink("/etc/real", root.join("etc/abs")).unwrap();
    assert_eq!(r.read(&root.join("etc/abs")).unwrap(), b"inside");
    // `..` never climbs above the root
    std::os::unix::fs::symlink("../../outside/secret", root.join("etc/up")).unwrap();
    assert!(r.read(&root.join("etc/up")).is_err());
    // a directory symlink to the outside is re-rooted: writes land inside (or fail), never outside
    std::os::unix::fs::symlink(&outside, root.join("esc")).unwrap();
    let _ = r.write(&root.join("esc/x"), b"1", 0o644);
    assert!(!outside.join("x").exists(), "nothing written outside the root");
    // recursive delete through a symlinked ancestor stays inside
    std::os::unix::fs::symlink(&outside, root.join("work")).unwrap();
    let _ = r.remove_tree(&root.join("work/secret"));
    assert!(outside.join("secret").exists(), "nothing deleted outside the root");
    // removing the symlink itself only removes the link
    assert!(r.remove_tree(&root.join("work")).unwrap());
    assert!(outside.join("secret").exists());
    // a path outside the root's path is refused lexically
    assert!(r.read(&outside.join("secret")).is_err());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn writes_are_exclusive_atomic_and_replace_symlinks() {
    let base = tmpdir("w");
    let r = Root::open(&base).unwrap();
    let target = base.join("a/b/c.txt");
    r.write(&target, b"one", 0o640).unwrap();
    r.write(&target, b"two", 0o644).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"two");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o644);
    // a final-component symlink is replaced, its target untouched
    std::fs::write(base.join("victim"), b"keep").unwrap();
    std::os::unix::fs::symlink(base.join("victim"), base.join("a/link")).unwrap();
    r.write(&base.join("a/link"), b"new", 0o644).unwrap();
    assert_eq!(std::fs::read(base.join("victim")).unwrap(), b"keep");
    assert!(!std::fs::symlink_metadata(base.join("a/link")).unwrap().file_type().is_symlink());
    // no temp files left; temp names are unique
    assert!(r.read_dir(&base.join("a/b")).unwrap().iter().all(|(n, _)| !n.contains(TMP_MARK)));
    assert_ne!(tmp_name(OsStr::new("x")), tmp_name(OsStr::new("x")));
    // remove + remove_tree
    assert!(r.remove(&target).unwrap());
    assert!(!r.remove(&target).unwrap());
    assert!(!r.remove(&base.join("nope/x")).unwrap());
    r.write(&base.join("t/u/v/w"), b"1", 0o644).unwrap();
    assert!(r.remove_tree(&base.join("t")).unwrap());
    assert!(!base.join("t").exists());
    // rename without replacing
    r.write(&base.join("a/x"), b"x", 0o644).unwrap();
    r.write(&base.join("a/y"), b"y", 0o644).unwrap();
    assert!(r.rename_noreplace(&base.join("a/x"), &base.join("a/y")).is_err());
    r.rename_noreplace(&base.join("a/x"), &base.join("a/z")).unwrap();
    assert_eq!(std::fs::read(base.join("a/z")).unwrap(), b"x");
    std::fs::remove_dir_all(&base).unwrap();
}
