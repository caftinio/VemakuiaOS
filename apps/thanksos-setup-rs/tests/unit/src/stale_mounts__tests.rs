// Tests moved from src/stale_mounts.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::probe::{DiskInfo, PartInfo};
    use crate::runner::DryExec;

    const MI: &str = "\
22 1 259:2 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw
30 22 0:25 / /tmp rw shared:5 - tmpfs tmpfs rw
101 30 252:2 / /tmp/thanksos-setup-root-0123abcd/top rw - btrfs /dev/vda2 rw
102 30 252:2 /@ /tmp/thanksos-setup-root-0123abcd/target rw - btrfs /dev/vda2 rw
103 102 252:1 / /tmp/thanksos-setup-root-0123abcd/target/boot/efi rw - vfat /dev/vda1 rw
104 102 0:5 / /tmp/thanksos-setup-root-0123abcd/target/dev rw - devtmpfs udev rw
105 104 0:6 / /tmp/thanksos-setup-root-0123abcd/target/dev/pts rw - devpts devpts rw
106 102 0:30 / /tmp/thanksos-setup-root-0123abcd/target/sys rw - sysfs sysfs rw
107 106 0:31 / /tmp/thanksos-setup-root-0123abcd/target/sys/firmware/efi/efivars rw - efivarfs efivarfs rw
108 30 252:9 / /tmp/thanksos-setup-root-own1/target rw - ext4 /dev/vdb2 rw
109 30 252:3 / /tmp/thanksos-setup-root-evil/../../etc rw - ext4 /dev/vdb3 rw
110 30 252:4 / /tmp/thanksos-setup-root-a.b/target rw - ext4 /dev/vdb4 rw
111 30 252:5 / /tmp/thanksos-setup-roots/target rw - ext4 /dev/vdb5 rw
112 30 252:6 / /tmp/thanksos-setup-root-ff rw - ext4 /dev/vdb6 rw
113 30 252:7 / /media/user/thanksos-setup-root-1/target rw - ext4 /dev/sdc1 rw
114 1 0:40 / /run/thanksos-setup/root-77/target\\040x rw - ext4 /dev/vdc1 rw
115 102 252:2 /@ /tmp/thanksos-setup-root-0123abcd/target rw - btrfs /dev/vda2 rw
";

    #[test]
    fn session_pattern_is_strict() {
        let s = |p: &str| installer_session_of(Path::new(p));
        assert_eq!(s("/tmp/thanksos-setup-root-0123abcd/target"), Some("/tmp/thanksos-setup-root-0123abcd".into()));
        assert_eq!(s("/tmp/thanksos-setup-root-aB3xYz/top/@"), Some("/tmp/thanksos-setup-root-aB3xYz".into()));
        assert_eq!(s("/run/thanksos-setup/root-77/target"), Some("/run/thanksos-setup/root-77".into()));
        for bad in [
            "/tmp/thanksos-setup-root-0123abcd",
            "/tmp/thanksos-setup-root-/target",
            "/tmp/thanksos-setup-root-a.b/target",
            "/tmp/thanksos-setup-root-ab/../etc",
            "/tmp/thanksos-setup-roots/target",
            "/var/tmp/thanksos-setup-root-1/target",
            "/run/thanksos-setup/root-77",
            "/run/thanksos-setup/other-1/x",
            "tmp/thanksos-setup-root-1/target",
            "/",
        ] {
            assert_eq!(s(bad), None, "{bad}");
        }
        assert_eq!(own_session(Path::new("/tmp/thanksos-setup-root-own1/target")), Some("/tmp/thanksos-setup-root-own1".into()));
        assert_eq!(own_session(Path::new("/run/thanksos-setup/root-9")), Some("/run/thanksos-setup/root-9".into()));
        assert_eq!(unescape_mountinfo("/a\\040b\\011c\\134d\\0"), "/a b\tc\\d\\0");
    }

    #[test]
    fn stale_mounts_deepest_first_own_session_kept() {
        let own = PathBuf::from("/tmp/thanksos-setup-root-own1");
        let got = stale_installer_mounts(MI, Some(&own));
        let s: Vec<String> = got.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(
            s,
            [
                "/tmp/thanksos-setup-root-0123abcd/target/sys/firmware/efi/efivars",
                "/tmp/thanksos-setup-root-0123abcd/target/dev/pts",
                "/tmp/thanksos-setup-root-0123abcd/target/boot/efi",
                "/run/thanksos-setup/root-77/target x",
                "/tmp/thanksos-setup-root-0123abcd/target/sys",
                "/tmp/thanksos-setup-root-0123abcd/target/dev",
                "/tmp/thanksos-setup-root-0123abcd/target",
                "/tmp/thanksos-setup-root-0123abcd/target",
                "/tmp/thanksos-setup-root-0123abcd/top",
            ]
        );
        assert_eq!(
            sessions_of(&got),
            [PathBuf::from("/run/thanksos-setup/root-77"), PathBuf::from("/tmp/thanksos-setup-root-0123abcd")]
        );
        // Without an own session even the current one is listed; a clean table lists nothing.
        assert!(stale_installer_mounts(MI, None).iter().any(|p| p.starts_with(&own)));
        assert!(stale_installer_mounts("22 1 259:2 / / rw - btrfs /dev/nvme0n1p2 rw\n", None).is_empty());
        assert!(stale_installer_mounts("garbage\n\n", None).is_empty());
    }

    #[test]
    fn unmount_goes_through_exec_and_probe_is_scrubbed() {
        let stale = stale_installer_mounts(MI, None);
        let mut ex = DryExec::default();
        assert!(unmount_all(&mut ex, &stale).is_empty());
        assert_eq!(ex.commands.len(), stale.len());
        assert_eq!(ex.commands[0], "umount /tmp/thanksos-setup-root-0123abcd/target/sys/firmware/efi/efivars");
        assert!(ex.commands.iter().all(|c| c.starts_with("umount ") && (c.contains("/tmp/thanksos-setup-root-") || c.contains("/run/thanksos-setup/root-"))));

        let part = |path: &str, m: Option<&str>| PartInfo { path: path.into(), mountpoint: m.map(Into::into), ..Default::default() };
        let probe = SystemProbe {
            disks: vec![DiskInfo {
                path: "/dev/vda".into(),
                mountpoint: Some("/tmp/thanksos-setup-root-0123abcd/x".into()),
                partitions: vec![
                    part("/dev/vda1", Some("/tmp/thanksos-setup-root-0123abcd/target/boot/efi")),
                    part("/dev/vda2", Some("/tmp/thanksos-setup-root-0123abcd/target")),
                    part("/dev/vda3", Some("/media/data")),
                    part("/dev/vda4", Some("/tmp/thanksos-setup-root-0123abcde/target")),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let clean = probe_without_sessions(&probe, &sessions_of(&stale));
        let d = &clean.disks[0];
        assert_eq!(d.mountpoint, None);
        assert_eq!(d.partitions[0].mountpoint, None);
        assert_eq!(d.partitions[1].mountpoint, None);
        assert_eq!(d.partitions[2].mountpoint.as_deref(), Some("/media/data"), "other mounts stay");
        assert_eq!(d.partitions[3].mountpoint.as_deref(), Some("/tmp/thanksos-setup-root-0123abcde/target"), "prefix match is by path, not text");
    }

    #[test]
    fn empty_session_folders_are_removed_files_kept() {
        // A fake tree outside /tmp/thanksos-setup-root-* is never touched.
        let base = std::env::temp_dir().join(format!("thanksos-setup-stale-{}", std::process::id()));
        std::fs::create_dir_all(base.join("target")).unwrap();
        remove_empty_session(&base);
        assert!(base.join("target").is_dir());
        let _ = std::fs::remove_dir_all(&base);
    }
