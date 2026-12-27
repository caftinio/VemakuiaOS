// Tests moved from src/layout.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn layout_v2_mount_order_parents_first() {
    for (i, a) in LAYOUT_V2.iter().enumerate() {
        for b in &LAYOUT_V2[i + 1..] {
            assert!(!a.mount.starts_with(&format!("{}/", b.mount.trim_end_matches('/'))), "{} before {}", a.mount, b.mount);
        }
    }
    assert_eq!(LAYOUT_V2[0].name, "@");
    assert_eq!(LAYOUT_V2.iter().filter(|s| s.in_rollback).count(), 1);
    let names: Vec<&str> = LAYOUT_V2.iter().map(|s| s.name).collect();
    assert_eq!(names, ["@", "@home", "@var_log", "@var_cache", "@snapshots"]);
}

#[test]
fn detection_from_mounts() {
    assert_eq!(Layout::detect(Some("/@"), [("/", "/@"), ("/.snapshots", "/@snapshots")]), Layout::V2);
    assert_eq!(Layout::detect(Some("/@"), [("/", "/@"), ("/var/lib/thanksos-restore/snapshots", "/@restore")]), Layout::V1);
    assert_eq!(Layout::detect(Some("/@"), [("/", "/@")]), Layout::TopLevel);
    assert_eq!(Layout::detect(Some("/"), [("/", "/")]), Layout::None);
    assert_eq!(Layout::detect(None, []), Layout::None);
    assert_eq!(Layout::V2.store_subvol(), "@snapshots");
    assert_eq!(Layout::V1.store_mount(), Some("/var/lib/thanksos-restore/snapshots"));
}

#[test]
fn fstab_lines_never_use_subvolid() {
    let l = fstab_line("abc", &LAYOUT_V2[4]);
    assert_eq!(l, "UUID=abc  /.snapshots  btrfs  defaults,noatime,compress=zstd:1,subvol=@snapshots,nosuid,nodev,noexec  0 0");
    assert!(LAYOUT_V2.iter().chain(LAYOUT_V1).all(|s| !fstab_line("x", s).contains("subvolid")));
}
