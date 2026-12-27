// Tests moved from src/fs_robust.rs (module `tests`). Compiled only in test builds.
use super::faults::{self, Fault};
use super::*;
use std::os::unix::fs::PermissionsExt;

struct TempDir(PathBuf);
impl TempDir {
    fn new(base: &str, tag: &str) -> Self {
        let p = PathBuf::from(base).join(format!("thanksos-fsrobust-{tag}-{}", std::process::id()));
        let _ = remove_tree(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = remove_tree(&self.0);
    }
}

fn tree(root: &Path) {
    for d in ["a/b/c", "a/e", "f"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    for (i, f) in ["a/1.txt", "a/b/2.txt", "a/b/c/3.txt", "a/e/4.txt", "f/5.txt", "6.txt"].iter().enumerate() {
        fs::write(root.join(f), vec![b'x'; i * 10]).unwrap();
    }
}

#[test]
fn remove_tree_counts_files_and_never_follows_symlinks() {
    let t = TempDir::new("/tmp", "symlink");
    let keep = t.0.join("keep");
    fs::create_dir_all(&keep).unwrap();
    fs::write(keep.join("precious.txt"), b"x").unwrap();
    let victim = t.0.join("victim");
    tree(&victim);
    std::os::unix::fs::symlink(&keep, victim.join("a/link_to_keep")).unwrap();
    std::os::unix::fs::symlink("/nonexistent/dangling", victim.join("dangling")).unwrap();
    let mut n = 0;
    let mut bytes = 0;
    remove_tree_with(&victim, None, &mut |b| {
        n += 1;
        bytes += b;
    })
    .unwrap();
    // Files 0+10+..+50 bytes; a symlink's size is the length of its target.
    let link_sizes = keep.as_os_str().len() as u64 + "/nonexistent/dangling".len() as u64;
    assert_eq!(bytes, 150 + link_sizes);
    assert!(fs::symlink_metadata(&victim).is_err());
    assert_eq!(n, 8, "6 files + 2 symlinks");
    assert!(keep.join("precious.txt").is_file(), "symlink target must survive");
    // A plain file and a symlink as the item itself.
    let f = t.0.join("lone.txt");
    fs::write(&f, b"1").unwrap();
    remove_tree(&f).unwrap();
    assert!(!f.exists());
    let l = t.0.join("lone_link");
    std::os::unix::fs::symlink(&keep, &l).unwrap();
    remove_tree(&l).unwrap();
    assert!(fs::symlink_metadata(&l).is_err() && keep.is_dir());
    // Missing item: NotFound, and "/" style paths are refused.
    assert_eq!(remove_tree(&t.0.join("missing")).unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(remove_tree(Path::new("/")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn remove_tree_opens_up_read_only_folders() {
    if unsafe { libc::geteuid() } == 0 {
        return; // root ignores the bits; nothing to prove
    }
    let t = TempDir::new("/tmp", "readonly");
    let victim = t.0.join("ro");
    tree(&victim);
    // Folders without owner write (and one without read/exec) - like CIFS read-only folders.
    fs::set_permissions(victim.join("a/b"), fs::Permissions::from_mode(0o555)).unwrap();
    fs::set_permissions(victim.join("a/e"), fs::Permissions::from_mode(0o000)).unwrap();
    fs::set_permissions(victim.join("6.txt"), fs::Permissions::from_mode(0o444)).unwrap();
    remove_tree(&victim).unwrap();
    assert!(fs::symlink_metadata(&victim).is_err());
}

#[test]
fn remove_tree_retries_delete_pending_and_skipped_entries() {
    // CIFS: the first rmdir sees an entry the first listing did not return (skipped during
    // an SMB enumeration / still "delete pending"); the next pass must pick it up.
    let t = TempDir::new("/tmp", "pending");
    let victim = t.0.join("pend_victim");
    fs::create_dir_all(victim.join("pend_sub/deeper")).unwrap();
    fs::write(victim.join("pend_sub/deeper/x.bin"), b"x").unwrap();
    let late = victim.join("pend_sub/late.bin");
    let late2 = late.clone();
    faults::add(Fault {
        op: Op::Rmdir,
        name: "pend_sub".into(),
        errno: None,
        times: 1,
        before: Some(Box::new(move || {
            let _ = fs::write(&late2, b"late");
        })),
    });
    remove_tree(&victim).unwrap();
    faults::clear("pend_sub");
    assert!(fs::symlink_metadata(&victim).is_err());

    // ENOTEMPTY from the server a few times (delete pending) and a file busy twice, then
    // both clear.
    let victim = t.0.join("pend_busy_srv");
    fs::create_dir_all(victim.join("d")).unwrap();
    fs::write(victim.join("d/pend_busy_file.txt"), b"x").unwrap();
    faults::add(Fault { op: Op::Rmdir, name: "pend_busy_srv".into(), errno: Some(libc::ENOTEMPTY), times: 3, before: None });
    faults::add(Fault { op: Op::Unlink, name: "pend_busy_file.txt".into(), errno: Some(libc::EBUSY), times: 2, before: None });
    remove_tree(&victim).unwrap();
    faults::clear("pend_busy_srv");
    faults::clear("pend_busy_file.txt");
    assert!(fs::symlink_metadata(&victim).is_err());
}

#[test]
fn remove_tree_reports_a_file_that_stays_busy() {
    let t = TempDir::new("/tmp", "staybusy");
    let victim = t.0.join("stay");
    fs::create_dir_all(victim.join("sub")).unwrap();
    fs::write(victim.join("sub/locked_movie.mkv"), b"x").unwrap();
    fs::write(victim.join("free.txt"), b"x").unwrap();
    faults::add(Fault {
        op: Op::Unlink,
        name: "locked_movie.mkv".into(),
        errno: Some(libc::EBUSY),
        times: u32::MAX,
        before: None,
    });
    let err = remove_tree(&victim).unwrap_err();
    faults::clear("locked_movie.mkv");
    let msg = err.to_string();
    assert!(msg.contains("busy"), "{msg}");
    assert!(msg.contains("sub/locked_movie.mkv"), "error names the entry: {msg}");
    // Everything else is gone, the busy file stays for the Busy Unlocker retry.
    assert!(!victim.join("free.txt").exists());
    assert!(victim.join("sub/locked_movie.mkv").exists());
}

#[test]
fn remove_tree_stops_when_cancelled() {
    let t = TempDir::new("/tmp", "cancel");
    let victim = t.0.join("c");
    tree(&victim);
    let cancel = AtomicBool::new(false);
    let mut n = 0;
    let err = remove_tree_with(&victim, Some(&cancel), &mut |_| {
        n += 1;
        if n == 2 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert!(victim.exists());
}

#[test]
fn rename_no_clobber_refuses_existing_and_handles_case_alias() {
    let t = TempDir::new("/tmp", "rename");
    let a = t.0.join("Photo.JPG");
    let b = t.0.join("other.txt");
    fs::write(&a, b"a").unwrap();
    fs::write(&b, b"b").unwrap();
    let err = rename_no_clobber(&a, &b).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&b).unwrap(), b"b");
    // Dangling symlink at the destination is not overwritten either.
    let dl = t.0.join("dl");
    std::os::unix::fs::symlink("/nonexistent", &dl).unwrap();
    assert!(rename_no_clobber(&a, &dl).is_err());

    // A case-insensitive share: "photo.jpg" resolves to the same inode as "Photo.JPG" (a
    // hard link stands in for the server's case-insensitive lookup) and stops resolving
    // once "Photo.JPG" is gone (the hook drops the link right before the first rename).
    let alias = t.0.join("photo.jpg");
    fs::hard_link(&a, &alias).unwrap();
    assert!(is_case_alias(&a, &alias));
    assert!(!is_case_alias(&a, &b));
    let alias2 = alias.clone();
    faults::add(Fault {
        op: Op::Rename,
        name: "Photo.JPG".into(),
        errno: None,
        times: 1,
        before: Some(Box::new(move || {
            let _ = fs::remove_file(&alias2);
        })),
    });
    rename_no_clobber(&a, &alias).unwrap();
    faults::clear("Photo.JPG");
    assert!(!a.exists());
    assert_eq!(fs::read(&alias).unwrap(), b"a");
    let names = |d: &Path| -> Vec<String> {
        fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    };
    assert!(names(&t.0).contains(&"photo.jpg".to_string()));
    assert!(!names(&t.0).iter().any(|n| n.starts_with(".thanksos-rename-")));

    // A stale alias that keeps resolving makes the kernel skip the second rename (POSIX:
    // rename between two links of one inode does nothing): detected and rolled back.
    let up = t.0.join("CLIP.MKV");
    let low = t.0.join("clip.mkv");
    fs::write(&up, b"v").unwrap();
    fs::hard_link(&up, &low).unwrap();
    let err = rename_no_clobber(&up, &low).unwrap_err();
    assert!(err.to_string().contains("case-only"), "{err}");
    assert_eq!(fs::read(&up).unwrap(), b"v", "original name restored");
    assert!(!names(&t.0).iter().any(|n| n.starts_with(".thanksos-rename-")));
    fs::remove_file(&low).unwrap();

    // Plain rename.
    let c = t.0.join("c.txt");
    rename_no_clobber(&up, &c).unwrap();
    assert!(c.is_file() && !up.exists());
}

#[test]
fn mounts_parse_overmounts_and_escapes() {
    let text = "systemd-1 /mnt/desktop/16TB\\040Share autofs rw 0 0\n\
                /dev/nvme0n1p2 / ext4 rw 0 0\n\
                //srv/16TB\\040Share /mnt/desktop/16TB\\040Share cifs rw 0 0\n\
                /dev/sda1 /run/media/u/Torrent ext4 rw 0 0\n";
    let m = parse_mounts(text);
    assert_eq!(m.len(), 3);
    let share = mount_of(Path::new("/mnt/desktop/16TB Share/x/y.mkv"), &m).unwrap();
    assert_eq!(share.fstype, "cifs");
    assert_eq!(mount_of(Path::new("/run/media/u/Torrent/a"), &m).unwrap().fstype, "ext4");
    assert_eq!(mount_of(Path::new("/home/u"), &m).unwrap().mount_point, PathBuf::from("/"));
    assert!(is_network_fstype("cifs") && is_network_fstype("autofs") && !is_network_fstype("ext4"));
    assert!(is_local_trash_fstype("ntfs3") && !is_local_trash_fstype("tmpfs"));
}

#[test]
fn trash_refuses_network_shares_without_copying() {
    let home = TempDir::new("/tmp", "nethome");
    let share = TempDir::new("/dev/shm", "netshare");
    let f = share.0.join("movie.mkv");
    fs::write(&f, b"data").unwrap();
    let mounts = vec![MountEntry { mount_point: share.0.clone(), fstype: "cifs".into() }];
    let err = trash_bin_for(&f, &home.0.join("Trash"), &mounts, true).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Unsupported);
    assert!(f.is_file(), "source untouched");
    assert!(!home.0.join("Trash/files").exists(), "nothing copied into the home trash");
}

#[test]
fn trash_home_same_device_and_topdir_on_other_drive() {
    let home = TempDir::new("/tmp", "home");
    let home_trash = home.0.join("Trash");
    // Same device as the home trash: home trash, absolute Path=.
    let f = home.0.join("doc one.txt");
    fs::write(&f, b"1").unwrap();
    let bin = trash_bin_for(&f, &home_trash, &[], true).unwrap();
    assert_eq!(bin, TrashBin { root: home_trash.clone(), topdir: None });
    let (dest, info) = trash_into(&f, &bin).unwrap();
    assert!(dest.is_file() && !f.exists());
    let txt = fs::read_to_string(&info).unwrap();
    assert!(txt.contains(&format!("Path={}", percent_encode(f.as_os_str().as_bytes()))), "{txt}");
    assert!(txt.contains("%20"));
    // Same name again gets "name.1" and its own info file.
    fs::write(&f, b"2").unwrap();
    let (dest2, info2) = trash_into(&f, &bin).unwrap();
    assert_ne!(dest, dest2);
    assert!(info2.to_string_lossy().ends_with("doc one.txt.1.trashinfo"));

    // Another device (/dev/shm is its own tmpfs): with a local disk type in the mount table
    // the per-volume trash is used, with a Path= relative to $topdir, and rename is instant.
    let vol = TempDir::new("/dev/shm", "vol");
    fs::create_dir_all(vol.0.join("Movies")).unwrap();
    let big = vol.0.join("Movies/big folder");
    tree(&big);
    let mounts = vec![MountEntry { mount_point: vol.0.clone(), fstype: "ext4".into() }];
    assert!(trash_bin_for(&big, &home_trash, &mounts, false).is_ok(), "would work without creating");
    assert!(!vol.0.join(format!(".Trash-{}", uid())).exists(), "probe creates nothing");
    let vbin = trash_bin_for(&big, &home_trash, &mounts, true).unwrap();
    assert_eq!(vbin.root, vol.0.join(format!(".Trash-{}", uid())));
    let (vdest, vinfo) = trash_into(&big, &vbin).unwrap();
    assert!(vdest.join("a/b/c/3.txt").is_file());
    let vtxt = fs::read_to_string(&vinfo).unwrap();
    assert!(vtxt.contains("Path=Movies/big%20folder\n"), "{vtxt}");
    assert_eq!(vbin.resolve_orig(Path::new("Movies/big folder")), big);
    assert_eq!(topdir_bins(&home_trash, &mounts), vec![vbin.clone()]);
    assert_eq!(fs::metadata(&vbin.root).unwrap().permissions().mode() & 0o777, 0o700);

    // Another device without a usable trash (tmpfs, or not in the mount table): Unsupported,
    // never a copy into the home trash.
    let g = vol.0.join("loose.txt");
    fs::write(&g, b"x").unwrap();
    let tmpfs = vec![MountEntry { mount_point: vol.0.clone(), fstype: "tmpfs".into() }];
    assert_eq!(trash_bin_for(&g, &home_trash, &tmpfs, true).unwrap_err().kind(), io::ErrorKind::Unsupported);
    assert_eq!(trash_bin_for(&g, &home_trash, &[], true).unwrap_err().kind(), io::ErrorKind::Unsupported);
    assert!(g.is_file());
}

#[test]
fn trash_into_undoes_its_claim_when_rename_crosses_devices() {
    let home = TempDir::new("/tmp", "exdev");
    let bin = TrashBin { root: home.0.join("Trash"), topdir: None };
    fs::create_dir_all(bin.files()).unwrap();
    fs::create_dir_all(bin.info()).unwrap();
    let f = home.0.join("exdev_victim.bin");
    fs::write(&f, b"x").unwrap();
    faults::add(Fault { op: Op::Rename, name: "exdev_victim.bin".into(), errno: Some(libc::EXDEV), times: 1, before: None });
    let err = trash_into(&f, &bin).unwrap_err();
    faults::clear("exdev_victim.bin");
    assert_eq!(err.kind(), io::ErrorKind::Unsupported);
    assert!(f.is_file());
    assert_eq!(fs::read_dir(bin.info()).unwrap().count(), 0, "no orphan .trashinfo");
    assert_eq!(fs::read_dir(bin.files()).unwrap().count(), 0);
}

#[test]
fn info_path_values_follow_the_spec() {
    let home = TrashBin { root: PathBuf::from("/h/.local/share/Trash"), topdir: None };
    assert_eq!(home.info_path_value(Path::new("/x/y")), PathBuf::from("/x/y"));
    assert_eq!(home.resolve_orig(Path::new("docs/a")), PathBuf::from("/h/.local/share/docs/a"));
    let vol = TrashBin { root: PathBuf::from("/media/d/.Trash-1000"), topdir: Some(PathBuf::from("/media/d")) };
    assert_eq!(vol.info_path_value(Path::new("/media/d/m/a")), PathBuf::from("m/a"));
    assert_eq!(vol.resolve_orig(Path::new("m/a")), PathBuf::from("/media/d/m/a"));
    assert_eq!(vol.resolve_orig(Path::new("/abs")), PathBuf::from("/abs"));
    assert_eq!(unescape_mount_field("a\\040b\\011c"), "a b\tc");
}
