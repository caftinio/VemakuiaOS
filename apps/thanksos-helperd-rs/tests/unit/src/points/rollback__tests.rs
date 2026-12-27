// Tests moved from src/points/rollback.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn patterns_match_one_part_at_a_time() {
    assert!(part_matches("*.wants", "multi-user.target.wants"));
    assert!(part_matches("thanksos-restore-*", "thanksos-restore-boot.service"));
    assert!(!part_matches("thanksos-restore-*", "other.service"));
    assert!(!part_matches("*", ".."));
    let r = crate::testing::temp_root("rb-glob");
    r.write("/etc/systemd/system/multi-user.target.wants/thanksos-restore-x.service", "");
    r.write("/etc/systemd/system/thanksos-restore-boot.service", "");
    r.write("/etc/systemd/system/other.service", "");
    r.write("/etc/thanksos-restore/restore.json", "{}");
    let base = r.path("/");
    assert_eq!(expand(&base, "/etc/systemd/system/*.wants/thanksos-restore-*"), ["etc/systemd/system/multi-user.target.wants/thanksos-restore-x.service"]);
    assert_eq!(expand(&base, "/etc/systemd/system/thanksos-restore-*"), ["etc/systemd/system/thanksos-restore-boot.service"]);
    assert_eq!(expand(&base, "/etc/thanksos-restore/*"), ["etc/thanksos-restore/restore.json"]);
    assert_eq!(expand(&base, "/var/log"), Vec::<String>::new());
    assert!(plain_rel("var/lib/docker") && !plain_rel("../x") && !plain_rel("/x") && !plain_rel("a//b"));
}

/// The restored tree (staging) has a link where a parent folder should be: the carry-over stops
/// there; nothing outside the staged tree is removed or written. Identity files keep their mode.
#[test]
fn carry_over_never_leaves_the_staged_tree() {
    use crate::testing::{ok, MockRunner};
    let r = crate::testing::temp_root("rb-carry-confined");
    let (old, new) = (r.path("/old"), r.path("/new"));
    r.write("/old/etc/shadow", "u:TODAY:1::::::\n");
    fs::set_permissions(old.join("etc/shadow"), fs::Permissions::from_mode(0o640)).unwrap();
    r.write("/old/var/log/syslog", "today");
    r.write("/outside/shadow", "must stay");
    r.write("/outside-log/log/keep", "must stay");
    fs::create_dir_all(&new).unwrap();
    std::os::unix::fs::symlink(r.path("/outside"), new.join("etc")).unwrap();
    std::os::unix::fs::symlink(r.path("/outside-log"), new.join("var")).unwrap();
    let run = MockRunner::new(|_, _| ok(""));
    let p = Points::new(&r.config(), run.clone(), Arc::new(|| Ok((1 << 40, 1 << 39))));
    assert!(p.carry_one(&old, &new, "etc/shadow").is_err());
    assert!(p.carry_one(&old, &new, "var/log").is_err());
    assert_eq!(r.read("/outside/shadow"), "must stay");
    assert_eq!(r.read("/outside-log/log/keep"), "must stay");
    assert!(run.lines().is_empty(), "cp never ran");
    // A plain staged tree: identity copied with its mode; a tree goes through the pinned folders.
    fs::remove_file(new.join("etc")).unwrap();
    fs::remove_file(new.join("var")).unwrap();
    p.carry_one(&old, &new, "etc/shadow").unwrap();
    assert_eq!(r.read("/new/etc/shadow"), "u:TODAY:1::::::\n");
    assert_eq!(fs::metadata(new.join("etc/shadow")).unwrap().permissions().mode() & 0o777, 0o640);
    p.carry_one(&old, &new, "var/log").unwrap();
    let cp = run.lines().into_iter().find(|l| l.starts_with("Cp")).unwrap();
    assert!(cp.contains("/proc/self/fd/") && cp.ends_with("/log"), "{cp}");
}
