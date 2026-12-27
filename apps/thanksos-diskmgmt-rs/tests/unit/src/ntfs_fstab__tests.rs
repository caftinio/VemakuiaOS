// Tests moved from src/ntfs_fstab.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::model::VolumeContents;

    fn sample_data_vol(uuid: &str, label: &str, path: &str, fstype: &str) -> Volume {
        Volume {
            id: "sdb1".into(),
            kname: "sdb1".into(),
            path: path.into(),
            disk_id: "sdb".into(),
            disk_number: 1,
            disk_pttype: "gpt".into(),
            disk_removable: false,
            disk_is_rom: false,
            disk_refuse: String::new(),
            disk_model: "Data SSD".into(),
            disk_boots: String::new(),
            size: 2_000_000_000_000,
            start: Some(2048),
            fstype: fstype.into(),
            fsver: String::new(),
            label: label.into(),
            uuid: uuid.into(),
            partuuid: "part-uuid-99".into(),
            parttype: String::new(),
            parttypename: String::new(),
            partflags: String::new(),
            mounts: vec!["/run/media/user/kubuntu_qvo".into()],
            held_mounts: Vec::new(),
            held_paths: Vec::new(),
            held_swap: false,
            fsavail: Some(500_000_000_000),
            fssize: Some(2_000_000_000_000),
            number: 1,
            whole_disk: false,
            letter: String::new(),
            flags: Vec::new(),
            swap: false,
            refuse: String::new(),
            danger: Vec::new(),
            contents: VolumeContents::default(),
            mount_why: String::new(),
            unmount_why: String::new(),
        }
    }

    #[test]
    fn test_parse_fstab_mounts_and_volume_matching() {
        let sample = "\
# /etc/fstab: static file system information.
UUID=aaaa-1111 / ext4 errors=remount-ro 0 1
UUID=bbbb-2222 /mnt/thanksos-disks/Games ext4 nofail,nosuid,nodev,x-gvfs-show 0 2
LABEL=Media\\040Drive /mnt/media ntfs3 defaults,nofail 0 0
/dev/sdc1 /mnt/extra xfs defaults 0 2
UUID=cccc-3333 /mnt/manual ext4 noauto,user 0 0
UUID=dddd-4444 none swap sw 0 0
";
        let entries = parse_fstab_mounts(sample);
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[2].spec, "LABEL=Media Drive");
        assert!(entries[4].noauto);

        // Matched by UUID (case-insensitive)
        let v_uuid = sample_data_vol("BBBB-2222", "Games", "/dev/sdb1", "ext4");
        assert!(find_volume_fstab_entry(&v_uuid, &entries).is_some());
        assert_eq!(automount_status_line(&v_uuid, &entries), AUTOMOUNT_STATUS_ENABLED);

        // Matched by LABEL=
        let v_label = sample_data_vol("9999-9999", "Media Drive", "/dev/sdd1", "ntfs3");
        assert!(find_volume_fstab_entry(&v_label, &entries).is_some());
        assert_eq!(automount_status_line(&v_label, &entries), AUTOMOUNT_STATUS_ENABLED);

        // Matched by device path
        let v_dev = sample_data_vol("8888-8888", "", "/dev/sdc1", "xfs");
        assert!(find_volume_fstab_entry(&v_dev, &entries).is_some());
        assert_eq!(automount_status_line(&v_dev, &entries), AUTOMOUNT_STATUS_ENABLED);

        // `noauto` entry does NOT count as auto-mounted at boot!
        let v_noauto = sample_data_vol("cccc-3333", "Manual", "/dev/sde1", "ext4");
        assert!(find_volume_fstab_entry(&v_noauto, &entries).is_none());
        assert_eq!(
            automount_status_line(&v_noauto, &entries),
            AUTOMOUNT_STATUS_NOT_CONFIGURED
        );

        // Unconfigured internal data drive shows clear manual-mount warning
        let v_unconf = sample_data_vol("eeee-5555", "kubuntu_qvo", "/dev/sdf1", "ext4");
        assert_eq!(
            automount_status_line(&v_unconf, &entries),
            AUTOMOUNT_STATUS_NOT_CONFIGURED
        );
        let preview = automount_dry_run_preview(&v_unconf, true);
        assert!(preview.contains("Dry run"));
        assert!(preview.contains("UUID=eeee-5555"));
    }

    #[test]
    fn test_root_owned_mount_warning_predicate_and_tier_a_guard() {
        // Root-owned (uid 0), non-root current user (uid 1000), not writable -> warn!
        assert!(is_mount_root_owned_and_unwritable_for(0, 1000, false));
        // Root-owned but user-writable (e.g. group/ACL/0777) -> no warning
        assert!(!is_mount_root_owned_and_unwritable_for(0, 1000, true));
        // Owned by current user -> no warning
        assert!(!is_mount_root_owned_and_unwritable_for(1000, 1000, false));
        // Running as root -> no warning
        assert!(!is_mount_root_owned_and_unwritable_for(0, 0, false));

        // Verify live filesystem check against a real root-owned unwritable dir (`/`)
        // vs a user-owned temp dir.
        let tmp = std::env::temp_dir().join(format!("thanksos-diskmgmt-rw-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        assert!(!is_mount_root_owned_and_unwritable(&tmp));
        let _ = fs::remove_dir_all(&tmp);

        if unsafe { libc::geteuid() } != 0 {
            assert!(is_mount_root_owned_and_unwritable(Path::new("/")));
            // Tier A protected volume mounted at `/` must NEVER emit the games tip.
            let mut sys_vol = sample_data_vol("aaaa-1111", "Root", "/dev/nvme0n1p2", "ext4");
            sys_vol.mounts = vec!["/".into()];
            sys_vol.refuse = "holds the running system (/)".into();
            assert!(root_owned_warning_for_volume(&sys_vol).is_none());
            assert!(automount_dry_run_preview(&sys_vol, true).starts_with("Refused:"));

            // Non-protected volume mounted at a root-owned unwritable path emits the exact tip.
            let mut data_ro = sample_data_vol("eeee-5555", "kubuntu_qvo", "/dev/sdf1", "ext4");
            data_ro.mounts = vec!["/".into()];
            assert_eq!(
                root_owned_warning_for_volume(&data_ro),
                Some(ROOT_OWNED_MOUNT_TIP)
            );
        }
    }
