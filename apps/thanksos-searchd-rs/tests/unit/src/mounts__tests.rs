// Tests moved from src/mounts.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use std::time::Instant;

    const SAMPLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
23 22 0:21 / /proc rw,nosuid shared:12 - proc proc rw
24 22 0:22 / /sys rw,nosuid shared:2 - sysfs sysfs rw
25 24 0:23 / /sys/fs/cgroup rw shared:4 - cgroup2 cgroup2 rw
26 22 0:5 / /dev rw,nosuid shared:3 - devtmpfs udev rw
27 22 0:25 / /run rw,nosuid shared:5 - tmpfs tmpfs rw
40 22 0:50 / /mnt/desktop rw,relatime shared:30 - cifs //192.0.2.10/share rw
41 27 8:17 / /run/media/u/USB\\040Stick rw shared:31 - vfat /dev/sdb1 rw
42 27 0:51 / /run/media/u/NAS rw shared:32 - nfs4 server:/export rw
43 22 0:52 / /srv/data rw shared:33 - autofs systemd-1 rw
44 43 8:33 / /srv/data rw shared:34 - ext4 /dev/sdc1 rw
45 22 0:53 / /srv/lazy rw shared:35 - autofs systemd-1 rw
46 27 0:54 / /run/user/1000/gvfs rw shared:36 - fuse.gvfsd-fuse gvfsd-fuse rw
";

    #[test]
    fn test_classifier_on_synthetic_mountinfo() {
        let t = MountTable::parse(SAMPLE);
        assert_eq!(t.classify("/home/u/Documents").0, MountClass::Local);
        assert_eq!(t.classify("/home/u").1, "ext4");
        assert_eq!(t.classify("/proc").0, MountClass::Pseudo);
        assert_eq!(t.classify("/proc/self/fd").0, MountClass::Pseudo);
        assert_eq!(t.classify("/sys/fs/cgroup/user.slice").0, MountClass::Pseudo);
        assert_eq!(t.classify("/dev/shm").0, MountClass::Pseudo);
        // `/run` itself is never a root, but it may be passed through and its tmpfs
        // children (removable media) are fine.
        assert_eq!(t.classify("/run").0, MountClass::Local);
        assert!(is_pseudo_path("/run") && is_pseudo_path("/run/") && is_pseudo_path("/sys/x"));
        assert!(!is_pseudo_path("/run/media/u") && !is_pseudo_path("/runner"));
        assert_eq!(t.classify("/run/media/u").0, MountClass::Local);
        // Network shares and everything below them, including the mount point itself.
        assert_eq!(t.classify("/mnt/desktop").0, MountClass::Network);
        assert_eq!(t.classify("/mnt/desktop/16TB Share/a.mkv").0, MountClass::Network);
        assert_eq!(t.classify("/mnt/desktopx").0, MountClass::Local);
        assert_eq!(t.classify("/run/media/u/NAS").0, MountClass::Network);
        assert_eq!(t.classify("/run/user/1000/gvfs/smb-share:x").0, MountClass::Network);
        // Escaped space in the mount point; local removable drive.
        assert_eq!(t.classify("/run/media/u/USB Stick/x").0, MountClass::Local);
        assert_eq!(t.classify("/run/media/u/USB Stick").1, "vfat");
        // An automount with the real filesystem mounted on top resolves to the later mount;
        // a still-unmounted automount point counts as network (touching it may mount a share).
        assert_eq!(t.classify("/srv/data/x").1, "ext4");
        assert_eq!(t.classify("/srv/data/x").0, MountClass::Local);
        assert_eq!(t.classify("/srv/lazy").0, MountClass::Network);

        let blocked = t.blocked_mountpoints();
        for p in ["/proc", "/sys", "/sys/fs/cgroup", "/dev", "/mnt/desktop", "/run/media/u/NAS", "/srv/lazy"] {
            assert!(blocked.contains(Path::new(p)), "{p} must be blocked");
        }
        for p in ["/", "/run", "/run/media/u/USB Stick", "/srv/data"] {
            assert!(!blocked.contains(Path::new(p)), "{p} must not be blocked");
        }
        assert_eq!(
            t.network_mountpoints(),
            vec!["/mnt/desktop", "/run/media/u/NAS", "/run/user/1000/gvfs", "/srv/lazy"]
        );

        // Missing or garbled lines are skipped, never panic.
        let junk = MountTable::parse("garbage\n1 2 3\n - \n");
        assert_eq!(junk.classify("/x").0, MountClass::Local);
        assert!(junk.blocked_mountpoints().is_empty());
    }

    #[test]
    fn test_safe_resolve_stops_at_network_mounts_and_follows_local_links() {
        let dir = std::env::temp_dir().join(format!("thanksos-searchd-mounts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("real/sub")).unwrap();
        let share = dir.join("share");
        let d = dir.to_string_lossy().into_owned();
        // Pretend `<dir>/share` is an SMB mount point (it does not even exist on disk: the
        // resolver must not need to touch it to know it is remote).
        let text = format!(
            "22 1 259:2 / / rw - ext4 /dev/root rw\n40 22 0:50 / {d}/share rw - cifs //h/s rw\n"
        );
        let t = MountTable::parse(&text);
        std::os::unix::fs::symlink(&share, dir.join("to_share")).unwrap();
        std::os::unix::fs::symlink("real/sub", dir.join("to_sub")).unwrap();

        let r = safe_resolve(&dir.join("to_share/docs"), &t);
        assert_eq!(r.class, MountClass::Network);
        assert_eq!(r.path, share.join("docs"));
        assert_eq!(r.fstype, "cifs");

        let r = safe_resolve(&dir.join("to_sub/../sub"), &t);
        assert_eq!(r.class, MountClass::Local);
        assert_eq!(r.path, dir.join("real/sub"));

        let r = safe_resolve(Path::new("/proc/self"), &t);
        assert_eq!(r.class, MountClass::Pseudo);

        // Passing through `/run` is fine; only `/run` itself is never a root.
        let sample = MountTable::parse(SAMPLE);
        assert_eq!(safe_resolve(Path::new("/run/media/u/USB Stick"), &sample).class, MountClass::Local);
        assert_eq!(safe_resolve(Path::new("/run/media/u/NAS/x"), &sample).class, MountClass::Network);
        assert_eq!(safe_resolve(Path::new("/run/user/1000/gvfs"), &sample).class, MountClass::Network);
        assert_eq!(safe_resolve(Path::new("/run"), &sample).class, MountClass::Local);

        // Symlink loops end with a bounded number of hops.
        std::os::unix::fs::symlink(dir.join("loop_b"), dir.join("loop_a")).unwrap();
        std::os::unix::fs::symlink(dir.join("loop_a"), dir.join("loop_b")).unwrap();
        let r = safe_resolve(&dir.join("loop_a/x"), &t);
        assert_eq!(r.class, MountClass::Local);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_run_with_timeout_never_waits_for_a_stuck_probe() {
        assert_eq!(run_with_timeout(Duration::from_secs(5), || 7), Some(7));
        let t0 = Instant::now();
        let stuck = run_with_timeout(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_millis(400));
            1
        });
        assert!(stuck.is_none());
        assert!(t0.elapsed() < Duration::from_millis(300));
        // The helper finishes on its own and releases its slot.
        let deadline = Instant::now() + Duration::from_secs(3);
        while probes_in_flight() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(probes_in_flight(), 0);
    }
