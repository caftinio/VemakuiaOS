// Tests moved from src/mounts.rs (module `tests`). Compiled only in test builds.
    use super::*;

    const SAMPLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
35 22 0:33 / /mnt rw,relatime shared:9 - tmpfs tmpfs rw
50 35 0:40 / /mnt/desktop/16TB\\040Share rw,relatime shared:21 - autofs systemd-1 rw,fd=60,direct
51 35 0:41 / /mnt/desktop/CAMERA rw,relatime shared:22 - autofs systemd-1 rw,fd=62,direct
90 51 0:77 / /mnt/desktop/CAMERA rw,relatime shared:40 - cifs //10.0.0.2/CAMERA rw,vers=3.1.1
60 22 0:50 / /home/u/nas rw,relatime master:3 shared:7 - nfs4 srv:/export rw
61 22 0:51 / /home/u/nas-local rw,relatime - ext4 /dev/sdb1 rw
62 22 0:52 / /run/user/1000/gvfs rw,nosuid - fuse.gvfsd-fuse gvfsd-fuse rw
63 22 0:53 / /srv/tab\\011and\\134slash rw - sshfs u@h:/ rw
garbage line
64 22 0:54 / relative rw - cifs x rw
";

    #[test]
    fn parses_fields_and_optional_tags() {
        let t = MountTable::parse(SAMPLE);
        assert_eq!(
            t.entries.len(),
            9,
            "garbage and relative mount points are skipped"
        );
        assert_eq!(t.fs_type_for(Path::new("/etc/passwd")), Some("ext4"));
        assert_eq!(t.fs_type_for(Path::new("/home/u/nas/a.txt")), Some("nfs4"));
        assert_eq!(
            t.fs_type_for(Path::new("/run/user/1000/gvfs/smb-share:x/y")),
            Some("fuse.gvfsd-fuse")
        );
    }

    #[test]
    fn octal_escaped_mount_points_match() {
        let t = MountTable::parse(SAMPLE);
        assert!(t.is_remote(Path::new("/mnt/desktop/16TB Share/movie.mkv")));
        assert!(t.is_remote(Path::new("/mnt/desktop/16TB Share")));
        assert!(!t.is_remote(Path::new("/mnt/desktop/16TB\\040Share/x")));
        assert!(t.is_remote(Path::new("/srv/tab\tand\\slash/f")));
        assert_eq!(
            unescape_octal("a\\040b\\012c\\9"),
            OsString::from("a b\nc\\9")
        );
        assert_eq!(unescape_octal("end\\04"), OsString::from("end\\04"));
    }

    #[test]
    fn longest_prefix_is_component_wise_and_stacked_mount_wins() {
        let t = MountTable::parse(SAMPLE);
        // `/home/u/nas-local` shares a string prefix with `/home/u/nas` but not a path prefix.
        assert_eq!(
            t.fs_type_for(Path::new("/home/u/nas-local/f")),
            Some("ext4")
        );
        assert!(!t.is_remote(Path::new("/home/u/nas-local/f")));
        // cifs is stacked on the automount point: the later line wins.
        assert_eq!(
            t.fs_type_for(Path::new("/mnt/desktop/CAMERA/a.jpg")),
            Some("cifs")
        );
        // The parent of the automount points is a local tmpfs.
        assert!(!t.is_remote(Path::new("/mnt/desktop")));
        assert!(!t.is_remote(Path::new("/mnt/desktop/Torrent")));
    }

    #[test]
    fn probe_never_touches_remote_paths_and_follows_local_symlinks() {
        let base = std::env::temp_dir().join(format!("thanksos-sm-mounts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("real")).unwrap();
        fs::write(base.join("real/f.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
        std::os::unix::fs::symlink("../share/deep", base.join("real/to-share")).unwrap();
        std::os::unix::fs::symlink(base.join("loop"), base.join("loop")).unwrap();
        let text = format!(
            "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 0:9 / {} rw - cifs //h/s rw\n",
            base.join("share").display()
        );
        let t = MountTable::parse(&text);

        assert!(matches!(probe_with(&t, &base.join("link/f.txt")), Probe::Local(m) if m.is_file()));
        assert!(probe_with(&t, &base.join("link")).is_dir());
        assert!(probe_with(&t, &base.join("real/../real")).is_dir());
        // The share dir does not even exist: a Remote answer proves nothing was stat'ed.
        assert!(matches!(
            probe_with(&t, &base.join("share/x.mkv")),
            Probe::Remote
        ));
        assert!(matches!(
            probe_with(&t, &base.join("link/to-share/a")),
            Probe::Remote
        ));
        assert!(matches!(
            probe_with(&t, &base.join("real/nope")),
            Probe::Missing
        ));
        assert!(matches!(
            probe_with(&t, &base.join("loop/x")),
            Probe::Missing
        ));
        assert!(matches!(
            probe_with(&t, Path::new("relative/x")),
            Probe::Missing
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn live_table_is_cached_until_mounts_change() {
        let a = current();
        let b = current();
        assert!(
            Arc::ptr_eq(&a, &b),
            "unchanged mounts must reuse the parsed table"
        );
        assert!(a.fs_type_for(Path::new("/")).is_some());
    }
