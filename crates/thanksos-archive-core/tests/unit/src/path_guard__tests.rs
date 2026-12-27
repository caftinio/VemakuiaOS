// Tests moved from src/path_guard.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn created_links_stay_in_their_item_and_never_chain() {
    let none = |_: &str| false;
    assert!(symlink_target_ok("top/a/l", "../b/f", &none));
    assert!(!symlink_target_ok("top/l", "../other/f", &none), "another top-level item");
    assert!(!symlink_target_ok("l", "top/f", &none), "a top-level link");
    assert!(!symlink_target_ok("top/l", "..", &none));
    // `top/up -> ..` makes `top/up/../..` escape although it looks inside.
    let links = |p: &str| p == "top/d/up";
    assert!(!symlink_target_ok("top/x", "d/up/../f", &links));
    assert!(symlink_target_ok("top/x", "d/f", &links));
}

#[test]
fn zip_slip_forms_are_refused() {
    let long_seg = "a".repeat(256);
    let deep = vec!["d"; 65].join("/");
    let long_path = format!("{}/x", vec!["abcdefgh"; 460].join("/"));
    for bad in [
        "../e",
        "a/../../e",
        "a/..",
        "/etc/x",
        "C:\\x",
        "c:/x",
        "..\\..\\x",
        "\\\\host\\s\\x",
        "a\0b",
        long_seg.as_str(),
        deep.as_str(),
        long_path.as_str(),
        "",
        "./.",
        "//",
    ] {
        assert!(safe_archive_member_path(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn harmless_names_are_normalized() {
    assert_eq!(safe_archive_member_path("./a//b/./c").unwrap(), "a/b/c");
    assert_eq!(safe_archive_member_path("dir\\file.txt").unwrap(), "dir/file.txt");
    assert_eq!(safe_archive_member_path("a/b/").unwrap(), "a/b");
    assert_eq!(safe_archive_member_path("Звіт_2026/їжак ґанок є.txt").unwrap(), "Звіт_2026/їжак ґанок є.txt");
    assert_eq!(safe_archive_member_path("..a/b..").unwrap(), "..a/b..", "dots inside names are fine");
    let ok255 = "ї".repeat(127) + "a";
    assert_eq!(ok255.len(), 255);
    assert!(safe_archive_member_path(&ok255).is_ok());
    assert!(safe_archive_member_path(&vec!["d"; 64].join("/")).is_ok());
}

#[test]
fn controls_become_underscores() {
    assert_eq!(sanitize_controls("a\nb\x1b[31m"), ("a_b_[31m".to_string(), true));
    assert_eq!(sanitize_controls("plain"), ("plain".to_string(), false));
}

#[test]
fn symlink_targets() {
    assert!(symlink_stays_inside("a/b/l", "../c"));
    assert!(symlink_stays_inside("l", "x/y"));
    assert!(symlink_stays_inside("a/l", "../x"));
    assert!(!symlink_stays_inside("l", "../x"));
    assert!(!symlink_stays_inside("a/l", "../../x"));
    assert!(!symlink_stays_inside("l", "/etc"));
    assert!(!symlink_stays_inside("l", "C:/x"));
    assert!(!symlink_stays_inside("l", ""));
    assert!(!symlink_stays_inside("l", "a\0b"));
    assert!(!symlink_stays_inside("a/l", "..\\..\\x"));
}
