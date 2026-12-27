// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::PathBuf;

fn temp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("thanksos-btrfs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn names_are_never_paths() {
    assert!(valid_name("snapshot") && valid_name("20261209-211400") && valid_name(&"a".repeat(4039)));
    for bad in ["", ".", "..", "a/b", "/", "a\0b"] {
        assert!(!valid_name(bad), "{bad:?}");
    }
    assert!(!valid_name(&"a".repeat(4040)));
}

#[test]
fn subvol_info_readonly_uses_root_item_bit_0() {
    // What a real kernel returns for a read-only snapshot: BTRFS_ROOT_SUBVOL_RDONLY only.
    assert!(root_item_readonly(1));
    assert!(root_item_readonly(1 | (1 << 48)), "other root-item bits (e.g. DEAD) do not hide it");
    // Bit 1 is the vol-args flag and never appears as "read-only" in root-item flags.
    assert!(!root_item_readonly(ioctl::SUBVOL_RDONLY));
    assert!(!root_item_readonly(0));
}

#[test]
fn uuid_text_form() {
    let u = [0x5f, 0x0c, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0xa, 0xb, 0xc, 0xd];
    assert_eq!(uuid_text(&u), "5f0c0001-0203-0405-0607-08090a0b0c0d");
}

#[test]
fn space_from_a_fake_sys_tree() {
    let sys = temp("sys");
    let fsid = "5f0c0001-0203-0405-0607-08090a0b0c0d";
    let base = sys.join("fs/btrfs").join(fsid);
    let put = |rel: &str, v: u64| {
        let p = base.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, format!("{v}\n")).unwrap();
    };
    put("allocation/data/total_bytes", 100 << 30);
    put("allocation/data/bytes_used", 90 << 30);
    put("allocation/data/disk_total", 100 << 30);
    put("allocation/metadata/total_bytes", 4 << 30);
    put("allocation/metadata/bytes_used", 3 << 30);
    put("allocation/metadata/disk_total", 8 << 30);
    put("allocation/system/disk_total", 64 << 20);
    put("devices/nvme0n1p2/size", (200u64 << 30) / 512);
    let s = space_from_sys(&sys, fsid).unwrap();
    assert_eq!(s.free_data, 10 << 30);
    assert_eq!(s.meta_free, 1 << 30);
    assert_eq!(s.unallocated, (200u64 << 30) - (108u64 << 30) - (64 << 20));
    assert_eq!(s.data_available(), s.free_data + s.unallocated);
    // A missing allocation figure is an error, never counted as zero.
    let saved = std::fs::read(base.join("allocation/system/disk_total")).unwrap();
    std::fs::remove_file(base.join("allocation/system/disk_total")).unwrap();
    assert!(space_from_sys(&sys, fsid).is_err());
    std::fs::write(base.join("allocation/system/disk_total"), saved).unwrap();
    assert!(space_from_sys(&sys, fsid).is_ok());
    // Garbage is an error, never a guess.
    put("allocation/data/bytes_used", 0);
    std::fs::write(base.join("allocation/data/bytes_used"), "lots").unwrap();
    assert!(space_from_sys(&sys, fsid).is_err());
    assert!(space_from_sys(&sys, "../../etc").is_err());
    let _ = std::fs::remove_dir_all(&sys);
}

#[test]
fn plain_folders_are_not_subvolumes_and_calls_refuse() {
    let d = temp("plain");
    let f = open_dir(&d).unwrap();
    // The test folder is never the root of a btrfs subvolume (inode 256 + btrfs magic together).
    assert!(!is_subvolume_root(&f).unwrap());
    assert!(subvol_info(&f).is_err());
    assert!(ino_lookup_treeid(&f).is_err());
    assert!(snapshot_ro(&f, &f, "x").is_err());
    assert!(set_readonly(&f, true).is_err());
    assert!(destroy_by_id(&f, 5).is_err());
    assert!(destroy_by_name(&f, "sub").is_err());
    std::fs::create_dir(d.join("sub")).unwrap();
    std::os::unix::fs::symlink(d.join("sub"), d.join("link")).unwrap();
    assert!(open_below(&f, "sub").is_ok());
    assert!(open_below(&f, "link").is_err(), "a link is never followed");
    assert!(open_below(&f, "..").is_err());
    assert!(open_dir(&d.join("link")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}
