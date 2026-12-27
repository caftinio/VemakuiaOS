// Tests moved from src/dirfd.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::testing::temp_root;

    #[test]
    fn names_are_never_paths_and_links_are_never_opened() {
        let r = temp_root("dirfd");
        r.write("/a/b/file", "x");
        r.link("/a/out", "/");
        let d = Dir::open(&r.path("/a")).unwrap();
        for no in ["", ".", "..", "b/file", "/etc"] {
            assert!(d.stat_at(OsStr::new(no)).is_err(), "{no}");
            assert!(d.unlink(OsStr::new(no)).is_err(), "{no}");
        }
        assert!(d.sub(OsStr::new("out")).is_err());
        assert!(Dir::open(&r.path("/a/out")).is_err());
        assert!(Dir::open_below(&r.path("/"), "/a/out/etc").is_err());
        assert!(Dir::open_below(&r.path("/"), "/a/../a").is_err());
        assert!(Dir::open_below(&r.path("/"), "/a/b").is_ok());
    }

    #[test]
    fn trees_are_removed_without_following_links() {
        let r = temp_root("dirfd-rm");
        r.write("/keep/file", "x");
        r.write("/t/x/y/file", "x");
        r.link("/t/x/link", r.path("/keep").to_str().unwrap());
        let top = Dir::open(&r.path("/")).unwrap();
        assert!(top.remove_tree(OsStr::new("t")).is_empty());
        assert!(!r.path("/t").exists());
        assert_eq!(r.read("/keep/file"), "x");
        assert!(top.remove_tree(OsStr::new("gone")).is_empty());
    }

    #[test]
    fn sub_same_mount_rejects_mount_crossings_and_symlinks() {
        let r = temp_root("dirfd-mnt");
        r.write("/a/b/file", "x");
        r.link("/a/link", "b");
        let a = Dir::open(&r.path("/a")).unwrap();
        assert!(a.sub_same_mount(OsStr::new("b")).is_ok());
        assert!(a.sub_same_mount(OsStr::new("link")).is_err());

        // Real mount crossing on Linux: "/" -> "proc" must be rejected with EXDEV by both
        // openat2(RESOLVE_NO_XDEV) and the statx/mountinfo fallback.
        if let Ok(root) = Dir::open(Path::new("/")) {
            if root.exists(OsStr::new("proc")).unwrap_or(false) {
                let err = root.sub_same_mount(OsStr::new("proc")).err().unwrap();
                assert_eq!(err.raw_os_error(), Some(libc::EXDEV));
                let fb_err = root.sub_same_mount_fallback(OsStr::new("proc")).err().unwrap();
                assert_eq!(fb_err.raw_os_error(), Some(libc::EXDEV));
                let root_mnt = root.mount_id().unwrap();
                let proc_mnt = root.mount_id_at(OsStr::new("proc")).unwrap();
                assert!(root_mnt.is_some() && proc_mnt.is_some());
                assert_ne!(root_mnt, proc_mnt);
            }
        }
    }

    #[test]
    fn mountinfo_fallback_detects_same_filesystem_bind_mounts() {
        // Two mounts sharing major:minor 259:2 (same st_dev), with different mount IDs.
        let mi = "\
28 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw\n\
91 28 259:2 /etc /var/crash/bind\\040dir rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw\n";
        let crash_id = mount_id_from_mountinfo(mi, Path::new("/var/crash"));
        let bind_id = mount_id_from_mountinfo(mi, Path::new("/var/crash/bind dir"));
        let nested_id = mount_id_from_mountinfo(mi, Path::new("/var/crash/bind dir/passwd"));
        assert_eq!(crash_id, Some(28));
        assert_eq!(bind_id, Some(91));
        assert_eq!(nested_id, Some(91));
        assert_ne!(crash_id, bind_id);
        assert_eq!(parse_fdinfo_mnt_id("pos:\t0\nflags:\t02000000\nmnt_id:\t91\n"), Some(91));
    }
