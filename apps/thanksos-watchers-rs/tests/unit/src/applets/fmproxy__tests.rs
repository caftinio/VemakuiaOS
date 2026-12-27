// Tests moved from src/applets/fmproxy.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_self_is_never_another_fmproxy() {
    assert!(!is_other_fmproxy(std::process::id()));
    assert!(!is_other_fmproxy(0));
    assert!(!is_other_fmproxy(999_999_999));
}

#[test]
fn test_wire_paths_from_hostile_uris() {
    // Tabs / newlines in a URI can never inject a second wire command
    let p = local_path_from_uri("file:///tmp/a%0AOPEN%09/etc").unwrap();
    assert_eq!(clean_wire_field(&p), "/tmp/a OPEN /etc");
    assert_eq!(local_path_from_uri("trash:///"), None);
    assert_eq!(local_path_from_uri("sftp://host/x"), None);
}

#[test]
fn test_single_normal_filename_validation() {
    assert!(is_single_normal_filename("readme.txt"));
    assert!(is_single_normal_filename("hello world.zip"));
    assert!(!is_single_normal_filename(""));
    assert!(!is_single_normal_filename("."));
    assert!(!is_single_normal_filename(".."));
    assert!(!is_single_normal_filename("../etc/passwd"));
    assert!(!is_single_normal_filename("/etc/passwd"));
    assert!(!is_single_normal_filename("sub/file.txt"));
    assert!(!is_single_normal_filename("a\0b"));
}

#[test]
fn test_sandbox_detection_flatpak_and_missing_pid() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-fmproxy-sb-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    // Non-existent PID fails closed as sandboxed
    assert!(is_pid_sandboxed(999999, &tmp));
    // Normal PID dir with clean cgroup is unsandboxed
    let clean = tmp.join("100");
    std::fs::create_dir_all(clean.join("root")).unwrap();
    std::fs::write(clean.join("cgroup"), "0::/user.slice/app.scope\n").unwrap();
    assert!(!is_pid_sandboxed(100, &tmp));
    // Flatpak PID dir with /.flatpak-info is sandboxed
    let fp = tmp.join("200");
    std::fs::create_dir_all(fp.join("root")).unwrap();
    std::fs::write(fp.join("root/.flatpak-info"), "[Application]\n").unwrap();
    assert!(is_pid_sandboxed(200, &tmp));
    // Snap cgroup is sandboxed
    let sn = tmp.join("300");
    std::fs::create_dir_all(sn.join("root")).unwrap();
    std::fs::write(sn.join("cgroup"), "0::/user.slice/snap.foo.bar.scope\n").unwrap();
    assert!(is_pid_sandboxed(300, &tmp));
    let _ = std::fs::remove_dir_all(&tmp);
}
