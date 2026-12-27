// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::model::{
        check_smart_implausible, format_byte_count, format_commas, format_gb, format_pct,
        parse_udisks_dump, SmartInfo, GIB, MIB,
    };
    use crate::ui::compute_segment_widths;

    #[test]
    fn test_embed_hello_uses_standard_proto1_wid_pid() {
        let mut out = Vec::new();
        cli::write_embed_hello(&mut out, 0x2a0_0007, APP, EMBED_CAPS).unwrap();
        let line = String::from_utf8(out).unwrap();
        let payload = line.trim_end().strip_prefix("EMBED ").expect("EMBED prefix");
        let v: Value = serde_json::from_str(payload).unwrap();
        assert_eq!(v["proto"], json!(1));
        assert_eq!(v["wid"], json!(0x2a0_0007u32));
        assert_eq!(v["pid"], json!(std::process::id()));
        assert_eq!(v["app"], json!(APP));
        assert!(v.get("window").is_none(), "legacy key must be gone");
        assert_eq!(v["toolbar"], json!(false));
    }

    fn mock_source() -> Source {
        Source {
            lsblk_cmd: None,
            udisksctl: "true".into(),
            smart_attrs_dir: None,
            swaps_path: PathBuf::from("/nonexistent"),
            explorer_cfg: PathBuf::from("/nonexistent"),
            protected_path: PathBuf::from("/nonexistent"),
            keep_path: PathBuf::from("/nonexistent"),
            root_prefix: String::new(),
            restart_script: PathBuf::new(),
            proc_dir: PathBuf::from("/proc"),
            efivars_dir: PathBuf::from("/nonexistent"),
            fstab_path: PathBuf::from("/nonexistent"),
            user: "testuser".into(),
        }
    }

    fn build_three_tier_layout() -> Layout {
        // Disk 0 (NVMe): running system (Tier A) -> EFI + root "/" + active swap
        // Disk 1 (SATA): bootable Linux clone (Tier B) -> EFI + ext4 clone
        // Disk 2 (SATA): plain data volume (Tier C) -> NTFS Data + 100 GiB unallocated
        // Disk 3 (USB): removable 64 GiB with 40 GiB NTFS (Tier C)
        // Disk 4 (SATA): blank uninitialized 250 GiB disk (Tier C)
        let nodes = vec![
            json!({
                "name": "nvme0n1", "kname": "nvme0n1", "path": "/dev/nvme0n1", "type": "disk",
                "size": 1500 * GIB, "pttype": "gpt", "ptuuid": "pt-nvme", "model": "NVMe System 1.5TB",
                "tran": "nvme", "rota": false, "rm": false, "ro": false, "log-sec": 512,
                "children": [
                    {
                        "name": "nvme0n1p1", "kname": "nvme0n1p1", "path": "/dev/nvme0n1p1", "type": "part",
                        "size": 512 * MIB, "fstype": "vfat", "label": "EFI_NVME", "uuid": "EFI-1",
                        "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "parttypename": "EFI System",
                        "mountpoints": ["/boot/efi"], "fsavail": 500 * MIB, "start": 2048, "log-sec": 512
                    },
                    {
                        "name": "nvme0n1p2", "kname": "nvme0n1p2", "path": "/dev/nvme0n1p2", "type": "part",
                        "size": 1400 * GIB, "fstype": "ext4", "label": "os_root", "uuid": "ROOT-1",
                        "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "parttypename": "Linux filesystem",
                        "mountpoints": ["/"], "fsavail": 1100 * GIB, "start": 1050624, "log-sec": 512
                    },
                    {
                        "name": "nvme0n1p3", "kname": "nvme0n1p3", "path": "/dev/nvme0n1p3", "type": "part",
                        "size": 16 * GIB, "fstype": "swap", "uuid": "SWAP-1",
                        "parttype": "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", "parttypename": "Linux swap",
                        "mountpoints": [], "start": 2937061376u64, "log-sec": 512
                    }
                ]
            }),
            json!({
                "name": "sda", "kname": "sda", "path": "/dev/sda", "type": "disk",
                "size": 2000 * GIB, "pttype": "gpt", "ptuuid": "pt-clone", "model": "Backup Clone SSD 2TB",
                "tran": "sata", "rota": false, "rm": false, "ro": false, "log-sec": 512,
                "children": [
                    {
                        "name": "sda1", "kname": "sda1", "path": "/dev/sda1", "type": "part",
                        "size": GIB, "fstype": "vfat", "label": "EFI_CLONE", "uuid": "EFI-2",
                        "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "parttypename": "EFI System",
                        "mountpoints": [], "start": 2048, "log-sec": 512
                    },
                    {
                        "name": "sda2", "kname": "sda2", "path": "/dev/sda2", "type": "part",
                        "size": 1998 * GIB, "fstype": "ext4", "label": "linux_clone", "uuid": "CLONE-1",
                        "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "parttypename": "Linux filesystem",
                        "mountpoints": ["/run/media/testuser/linux_clone"], "fsavail": 1200 * GIB,
                        "start": 2099200, "log-sec": 512
                    }
                ]
            }),
            json!({
                "name": "sdb", "kname": "sdb", "path": "/dev/sdb", "type": "disk",
                "size": 1000 * GIB, "pttype": "gpt", "ptuuid": "pt-data", "model": "Data SSD 1TB",
                "tran": "sata", "rota": false, "rm": false, "ro": false, "log-sec": 512,
                "children": [
                    {
                        "name": "sdb1", "kname": "sdb1", "path": "/dev/sdb1", "type": "part",
                        "size": 900 * GIB, "fstype": "ntfs", "label": "Archive", "uuid": "DATA-1",
                        "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "parttypename": "Basic data",
                        "mountpoints": ["/run/media/testuser/Archive"], "fsavail": 600 * GIB,
                        "start": 2048, "log-sec": 512
                    }
                ]
            }),
            json!({
                "name": "sdc", "kname": "sdc", "path": "/dev/sdc", "type": "disk",
                "size": 64 * GIB, "pttype": "gpt", "ptuuid": "pt-usb", "model": "USB Stick 64GB",
                "tran": "usb", "rota": false, "rm": true, "hotplug": true, "ro": false, "log-sec": 512,
                "children": [
                    {
                        "name": "sdc1", "kname": "sdc1", "path": "/dev/sdc1", "type": "part",
                        "size": 40 * GIB, "fstype": "exfat", "label": "STICK", "uuid": "USB-1",
                        "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
                        "mountpoints": [], "start": 2048, "log-sec": 512
                    }
                ]
            }),
            json!({
                "name": "sdd", "kname": "sdd", "path": "/dev/sdd", "type": "disk",
                "size": 250 * GIB, "pttype": null, "ptuuid": null, "model": "Blank Disk 250GB",
                "tran": "sata", "rota": false, "rm": false, "ro": false, "log-sec": 512,
                "children": []
            }),
        ];

        let mut letters = HashMap::new();
        letters.insert("/".into(), "C".into());
        letters.insert("CLONE-1".into(), "F".into());
        letters.insert("DATA-1".into(), "D".into());

        let swaps = vec![("/dev/nvme0n1p3".into(), "partition".into())];
        let src = mock_source();
        Layout::from_nodes(
            nodes,
            swaps,
            letters,
            std::collections::HashSet::new(),
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &src,
        )
        .expect("build layout")
    }

    #[test]
    fn test_formatting_helpers() {
        assert_eq!(format_gb(512 * MIB), "512 MB");
        assert_eq!(format_gb(GIB), "1.00 GB");
        assert_eq!(format_gb(1500 * GIB), "1500.00 GB");
        assert_eq!(format_pct(Some(76 * GIB), 100 * GIB), "76 %");
        assert_eq!(format_pct(None, 100 * GIB), "");
        assert_eq!(format_commas(1234567), "1,234,567");
        assert_eq!(format_byte_count(1024), "1,024 bytes");
    }

    #[test]
    fn test_tier_a_refusal_system_esp_and_swap() {
        let lay = build_three_tier_layout();
        // Disk 0 (running system) is Tier A
        let d0 = lay.disk("nvme0n1").unwrap();
        assert_eq!(d0.tier(), SafetyTier::A);
        assert!(d0.protected());

        // Root volume "/" is Tier A and refused for format/delete/unmount/shrink/paths
        let root = lay.volume("nvme0n1p2").unwrap();
        assert_eq!(root.tier(), SafetyTier::A);
        assert_eq!(root.letter, "C");
        for act in ["format", "delete", "unmount", "shrink", "extend", "paths", "letter"] {
            let why = available(&lay, &ItemRef::Volume(root), act);
            assert!(why.is_some(), "Tier A root must refuse {act}");
            assert!(make_plan(&lay, act, "nvme0n1p2", &HashMap::new()).is_err());
        }

        // Active /boot/efi ESP is Tier A
        let efi = lay.volume("nvme0n1p1").unwrap();
        assert_eq!(efi.tier(), SafetyTier::A);
        assert!(make_plan(&lay, "delete", "nvme0n1p1", &HashMap::new()).is_err());

        // Active swap partition is Tier A
        let swap = lay.volume("nvme0n1p3").unwrap();
        assert_eq!(swap.tier(), SafetyTier::A);
        assert!(swap.swap);
        assert!(make_plan(&lay, "format", "nvme0n1p3", &HashMap::new()).is_err());
    }

    #[test]
    fn test_tier_b_bootable_clone_requires_typed_confirm() {
        let lay = build_three_tier_layout();
        let clone = lay.volume("sda2").unwrap();
        assert_eq!(clone.tier(), SafetyTier::B);
        assert_eq!(clone.letter, "F");
        assert!(!clone.danger.is_empty());

        let plan = make_plan(&lay, "delete", "sda2", &HashMap::new()).expect("plan tier B delete");
        assert_eq!(plan.tier, SafetyTier::B);
        assert_eq!(plan.confirm_word, "linux_clone");
        assert!(plan.dry_run_lines().iter().any(|s| s.contains("Unmount")));
        assert!(plan.dry_run_lines().iter().any(|s| s.contains("Partition.Delete")));
        // After map turns deleted partition into Unallocated gap
        assert!(plan.after.iter().any(|s| s.kind == "gap" && s.hl));

        // EFI on clone disk is also Tier B
        let efi2 = lay.volume("sda1").unwrap();
        assert_eq!(efi2.tier(), SafetyTier::B);
        let p2 = make_plan(&lay, "delete", "sda1", &HashMap::new()).expect("plan clone EFI");
        assert_eq!(p2.tier, SafetyTier::B);
        assert_eq!(p2.confirm_word, "EFI_CLONE");
    }

    #[test]
    fn test_tier_c_data_volume_normal_confirm_and_gap_extend() {
        let lay = build_three_tier_layout();
        let data = lay.volume("sdb1").unwrap();
        assert_eq!(data.tier(), SafetyTier::C);
        assert_eq!(data.letter, "D");

        // Data volume can be formatted, extended into trailing unallocated space, shrunk, unmounted
        let mut params = HashMap::new();
        params.insert("fs".into(), "ext4".into());
        params.insert("label".into(), "Archive2".into());
        let pfmt = make_plan(&lay, "format", "sdb1", &params).expect("format tier C");
        assert_eq!(pfmt.tier, SafetyTier::C);
        assert!(pfmt.confirm_word.is_empty());
        assert!(!pfmt.question.is_empty());

        let pext = make_plan(&lay, "extend", "sdb1", &HashMap::new()).expect("extend into gap");
        assert_eq!(pext.tier, SafetyTier::C);
        assert!(pext.dry_run_lines().iter().any(|s| s.contains("Partition.Resize")));

        // Blank disk can be initialized as GPT
        let pinit = make_plan(&lay, "initialize", "sdd", &HashMap::new()).expect("init blank");
        assert_eq!(pinit.tier, SafetyTier::C);
        assert!(pinit.dry_run_lines().iter().any(|s| s.contains("Block.Format")));

        // Removable USB supports offline & wipe
        let poff = make_plan(&lay, "offline", "sdc", &HashMap::new()).expect("offline usb");
        assert_eq!(poff.tier, SafetyTier::C);
        assert!(poff.dry_run_lines().iter().any(|s| s.contains("PowerOff")));
    }

    #[test]
    fn test_smart_dump_parsing_and_plausibility() {
        let dump = "\
/org/freedesktop/UDisks2/block_devices/sda:
  org.freedesktop.UDisks2.Block:
    Device: /dev/sda
    Drive: '/org/freedesktop/UDisks2/drives/TestDrive'

/org/freedesktop/UDisks2/drives/TestDrive:
  org.freedesktop.UDisks2.Drive:
    Revision: FW1.0
  org.freedesktop.UDisks2.Drive.Ata:
    SmartSupported: true
    SmartEnabled: true
    SmartUpdated: 1700000000
    SmartFailing: false
    SmartNumBadSectors: 0
    SmartNumAttributesFailing: 0
    SmartNumAttributesFailedInThePast: 0
    SmartTemperature: 305.15
    SmartPowerOnSeconds: 360000
    SmartSelftestStatus: success
";
        let objs = parse_udisks_dump(dump);
        let src = mock_source();
        let info = crate::model::smart_of(&objs, "/dev/sda", &src, 1000 * GIB, Some(1_750_000_000.0));
        assert!(info.available);
        assert_eq!(info.health, "OK");
        assert_eq!(info.temperature_c, Some(32));
        assert_eq!(info.power_on_hours, Some(100));

        // Implausible temperature (0 C) and 0 power cycles with hours
        let bad_smart = SmartInfo {
            available: true,
            kind: "ATA".into(),
            health: "OK".into(),
            temperature_c: Some(0),
            power_on_hours: Some(500),
            attributes_failing: 42,
            ..Default::default()
        };
        let attrs = json!([[12, "power-cycle-count", 0, 100, 100, 0, 0, 0, {}]]);
        let reasons = check_smart_implausible(&bad_smart, Some(&attrs), 100 * GIB, Some(1_750_000_000.0));
        assert!(reasons.len() >= 3, "expected 3 implausible reasons, got {reasons:?}");
    }

    #[test]
    fn test_segment_widths_exact_sum() {
        let w = compute_segment_widths(&[512 * MIB, 1400 * GIB], 1200, 192, 4);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0] + w[1] + 4, 1200);
        assert!(w[0] >= 192);
        assert!(w[1] > w[0]);
    }

    #[test]
    fn test_counts_and_find() {
        let lay = build_three_tier_layout();
        let c = lay.counts_json();
        assert_eq!(c["disks"], 5);
        assert_eq!(c["volumes"], 7);
        assert_eq!(c["tier_a"], 3);
        assert_eq!(c["tier_b"], 2);
        assert_eq!(c["tier_c"], 2);
        assert!(lay.find("C:").is_some());
        assert!(lay.find("F").is_some());
        assert!(lay.find("Disk 0").is_some());
        assert!(lay.find("Archive").is_some());
    }

    #[test]
    fn test_protected_list_and_readonly_gate() {
        let mut extra = std::collections::HashSet::new();
        extra.insert("ser-extra".into());
        let nodes = vec![json!({
            "name": "sde", "kname": "sde", "path": "/dev/sde", "type": "disk",
            "size": 120 * GIB, "pttype": "gpt", "ptuuid": "pt-ext",
            "model": "Protected Data SSD", "serial": "SER-EXTRA",
            "tran": "sata", "rota": false, "rm": false, "ro": false, "log-sec": 512,
            "children": [{
                "name": "sde1", "kname": "sde1", "path": "/dev/sde1", "type": "part",
                "size": 100 * GIB, "fstype": "exfat", "label": "VAULT", "uuid": "V-1",
                "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
                "mountpoints": [], "start": 2048, "log-sec": 512
            }]
        })];
        let src = mock_source();
        let lay = Layout::from_nodes(
            nodes,
            Vec::new(),
            HashMap::new(),
            extra,
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &src,
        )
        .expect("build protected layout");
        let v = lay.volume("sde1").unwrap();
        assert_eq!(v.tier(), SafetyTier::B);
        let p = make_plan(&lay, "delete", "sde1", &HashMap::new()).unwrap();
        assert_eq!(p.tier, SafetyTier::B);
        assert_eq!(p.confirm_word, "VAULT");
    }

    #[test]
    fn test_new_simple_volume_and_convert_tier_rules() {
        let lay = build_three_tier_layout();
        // Trailing unallocated gap on Disk 2 (Data SSD) allows New Simple Volume (Tier C)
        let d2 = lay.disk("sdb").unwrap();
        let gap_id = d2
            .segments
            .iter()
            .find_map(|s| match s {
                crate::model::Segment::Gap(g) => Some(g.id.clone()),
                _ => None,
            })
            .expect("Disk 2 should have trailing unallocated space");
        let mut params = HashMap::new();
        params.insert("fs".into(), "ext4".into());
        params.insert("label".into(), "ExtraData".into());
        let pnew = make_plan(&lay, "new", &gap_id, &params).expect("plan new volume");
        assert_eq!(pnew.tier, SafetyTier::C);
        assert!(pnew.dry_run_lines()[0].contains("CreatePartitionAndFormat"));

        // Converting a disk that holds volumes is Tier B!
        let pconv = make_plan(&lay, "convert", "sdb", &HashMap::new()).expect("plan convert");
        assert_eq!(pconv.tier, SafetyTier::B);
        assert_eq!(pconv.confirm_word, "Data SSD 1TB");

        // Converting system disk (Disk 0) is Tier A refused!
        assert!(make_plan(&lay, "convert", "nvme0n1", &HashMap::new()).is_err());
    }

    #[test]
    fn test_system_c_letter_never_modifiable() {
        let lay = build_three_tier_layout();
        let mut p = HashMap::new();
        p.insert("letter".into(), "C".into());
        // Cannot assign C: to a data volume
        assert!(make_plan(&lay, "letter", "sdb1", &p).is_err());
        // Cannot change letter of system volume
        p.insert("letter".into(), "Z".into());
        assert!(make_plan(&lay, "letter", "nvme0n1p2", &p).is_err());
    }

    #[test]
    fn test_cli_argv0_usbwriter_and_write_image_flags() {
        // argv[0] == "thanksos-usbwriter" (bare or full path) launches USB Image Writer directly
        assert!(is_usbwriter_argv0("thanksos-usbwriter"));
        assert!(is_usbwriter_argv0("/usr/local/bin/thanksos-usbwriter"));
        assert!(is_usbwriter_argv0("thanksos-usbwriter-rs"));
        assert!(!is_usbwriter_argv0("thanksos-diskmgmt"));

        let args1: Vec<String> = vec!["/path/to/test.iso".into(), "--to".into(), "/dev/sde".into()];
        let parsed1 = parse_gui_entry("thanksos-usbwriter", &args1).expect("parse thanksos-usbwriter");
        assert_eq!(
            parsed1,
            ParsedEntry::UsbWriter(WriterCliCmd::Gui {
                image: Some("/path/to/test.iso".into()),
                to_disk: Some("/dev/sde".into()),
                standalone: false,
                theme_override: None,
                shot_path: None,
                shot_modal: None,
            })
        );

        // --write-image /path/to/test.iso --to /dev/sde
        let args2: Vec<String> = vec![
            "--write-image".into(),
            "/path/to/test.iso".into(),
            "--to".into(),
            "/dev/sde".into(),
        ];
        let parsed2 = parse_gui_entry("thanksos-diskmgmt", &args2).expect("parse --write-image");
        assert_eq!(parsed2, parsed1);

        // --write-iso alias
        let args3: Vec<String> = vec![
            "--write-iso".into(),
            "/path/to/test.iso".into(),
            "--to".into(),
            "/dev/sde".into(),
            "--theme".into(),
            "light".into(),
        ];
        let parsed3 = parse_gui_entry("thanksos-diskmgmt", &args3).expect("parse --write-iso");
        assert_eq!(
            parsed3,
            ParsedEntry::UsbWriter(WriterCliCmd::Gui {
                image: Some("/path/to/test.iso".into()),
                to_disk: Some("/dev/sde".into()),
                standalone: false,
                theme_override: Some(true),
                shot_path: None,
                shot_modal: None,
            })
        );

        // --format VOLUME and --wipe DISK remain intact
        let pf = parse_gui_entry("thanksos-diskmgmt", &["--format".into(), "/dev/sdb1".into()])
            .expect("parse --format");
        match pf {
            ParsedEntry::DiskMgmt(o) => assert_eq!(o.format_target.as_deref(), Some("/dev/sdb1")),
            _ => panic!("expected DiskMgmt"),
        }
        let pw = parse_gui_entry("thanksos-diskmgmt", &["--wipe".into(), "/dev/sdc".into()])
            .expect("parse --wipe");
        match pw {
            ParsedEntry::DiskMgmt(o) => assert_eq!(o.wipe_target.as_deref(), Some("/dev/sdc")),
            _ => panic!("expected DiskMgmt"),
        }
    }

    #[test]
    fn test_usbwriter_target_filter_rejects_internal_and_system_disks() {
        let lay = build_three_tier_layout();
        let map: HashMap<String, Option<String>> = usbwriter::targets(&lay)
            .into_iter()
            .map(|(d, why)| (d.kname.clone(), why))
            .collect();

        // System NVMe (Tier A): strictly refused
        let sys_why = map.get("nvme0n1").and_then(|x| x.as_ref()).expect("nvme0n1 refused");
        assert!(sys_why.contains("Refused"), "expected Tier A refusal, got {sys_why}");

        // Internal SATA disks (clone, data, blank): strictly refused
        for k in ["sda", "sdb", "sdd"] {
            let why = map.get(k).and_then(|x| x.as_ref()).expect("internal SATA refused");
            assert!(
                why.contains("removable or USB"),
                "expected removable/USB refusal for {k}, got {why}"
            );
        }

        // Removable USB stick (sdc): accepted!
        assert_eq!(map.get("sdc").and_then(|x| x.as_ref()), None);

        // Protected / read-only / system-mounted USB sticks are still strictly refused
        let mut extra = std::collections::HashSet::new();
        extra.insert("ser-prot-usb".into());
        let extra_nodes = vec![
            json!({
                "name": "sde", "kname": "sde", "path": "/dev/sde", "type": "disk",
                "size": 128 * GIB, "pttype": "gpt", "ptuuid": "pt-usb2",
                "model": "External USB SSD 128GB", "serial": "SER-OK",
                "tran": "usb", "rota": false, "rm": false, "hotplug": true, "ro": false, "log-sec": 512,
                "children": []
            }),
            json!({
                "name": "sdf", "kname": "sdf", "path": "/dev/sdf", "type": "disk",
                "size": 16 * GIB, "pttype": "dos", "ptuuid": "pt-ro",
                "model": "Locked SD Card", "serial": "SER-RO",
                "tran": "mmc", "rota": false, "rm": true, "ro": true, "log-sec": 512,
                "children": []
            }),
            json!({
                "name": "sdg", "kname": "sdg", "path": "/dev/sdg", "type": "disk",
                "size": 32 * GIB, "pttype": "dos", "ptuuid": "pt-prot",
                "model": "Protected USB Stick", "serial": "SER-PROT-USB",
                "tran": "usb", "rota": false, "rm": true, "ro": false, "log-sec": 512,
                "children": []
            }),
        ];
        let src = mock_source();
        let lay2 = Layout::from_nodes(
            extra_nodes,
            Vec::new(),
            HashMap::new(),
            extra,
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &src,
        )
        .expect("build extra layout");
        assert!(usbwriter::target_why(&lay2, lay2.disk("sde").unwrap()).is_none());
        let ro_why = usbwriter::target_why(&lay2, lay2.disk("sdf").unwrap()).unwrap();
        assert!(ro_why.contains("write-protected"), "got {ro_why}");
        let prot_why = usbwriter::target_why(&lay2, lay2.disk("sdg").unwrap()).unwrap();
        assert!(prot_why.contains("Protected"), "got {prot_why}");
    }

    #[test]
    fn test_usbwriter_image_inspection_sha256_and_size_guard() {
        // Verify pure-Rust SHA-256 against NIST test vectors
        assert_eq!(
            usbwriter::sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            usbwriter::sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let tmp_dir = std::env::temp_dir().join(format!(
            "thanksos-rust-lab-usbwriter-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        // 1. Missing file and empty / tiny file are strictly rejected
        assert!(usbwriter::inspect_image("").is_err());
        assert!(usbwriter::inspect_image(tmp_dir.join("missing.iso").to_str().unwrap()).is_err());

        let zero_path = tmp_dir.join("empty.img");
        fs::write(&zero_path, b"").unwrap();
        assert!(usbwriter::inspect_image(zero_path.to_str().unwrap()).is_err());

        let tiny_path = tmp_dir.join("tiny.img");
        fs::write(&tiny_path, vec![0u8; 512]).unwrap();
        assert!(usbwriter::inspect_image(tiny_path.to_str().unwrap()).is_err());

        // 2. Hybrid ISO (ISO 9660 CD001 + MBR + EFI partition 0xef)
        let mut hyb = vec![0u8; 2 * MIB as usize];
        hyb[510] = 0x55;
        hyb[511] = 0xaa;
        // Partition 1: bootable type 0x17
        hyb[446] = 0x80;
        hyb[450] = 0x17;
        hyb[458..462].copy_from_slice(&(4096u32).to_le_bytes());
        // Partition 2: EFI System Partition 0xef
        hyb[466] = 0xef;
        hyb[474..478].copy_from_slice(&(2048u32).to_le_bytes());
        // ISO 9660 primary volume descriptor
        hyb[0x8000..0x8006].copy_from_slice(b"\x01CD001");
        let lbl = b"THANKSOS_LIVE_TEST              ";
        hyb[0x8028..0x8048].copy_from_slice(lbl);

        let hyb_path = tmp_dir.join("thanksos-live.iso");
        fs::write(&hyb_path, &hyb).unwrap();
        let info = usbwriter::inspect_image(hyb_path.to_str().unwrap()).expect("inspect hybrid");
        assert_eq!(info.kind, usbwriter::ImageKind::Hybrid);
        assert_eq!(info.label, "THANKSOS_LIVE_TEST");
        assert!(info.efi);
        assert!(info.bios_boot);
        assert_eq!(info.size, Some(2 * MIB));
        assert!(info.size_exact);
        assert_eq!(
            usbwriter::sha256_file(&hyb_path, None).unwrap().unwrap(),
            usbwriter::sha256_bytes(&hyb)
        );

        // 3. Plain ISO without boot record -> inspected as Iso, refused by make_write_plan
        let mut plain = vec![0u8; 128 * 1024];
        plain[0x8000..0x8006].copy_from_slice(b"\x01CD001");
        let plain_path = tmp_dir.join("plain.iso");
        fs::write(&plain_path, &plain).unwrap();
        let plain_info =
            usbwriter::inspect_image(plain_path.to_str().unwrap()).expect("inspect plain");
        assert_eq!(plain_info.kind, usbwriter::ImageKind::Iso);

        // 4. Image larger than target USB disk is strictly refused; >64 GB requires typed confirm
        let nodes = vec![
            json!({
                "name": "sdm", "kname": "sdm", "path": "/dev/sdm", "type": "disk",
                "size": MIB, "pttype": "dos", "ptuuid": "pt-tiny",
                "model": "Tiny Card", "serial": "SER-TINY",
                "tran": "mmc", "rota": false, "rm": true, "ro": false, "log-sec": 512,
                "children": []
            }),
            json!({
                "name": "sde", "kname": "sde", "path": "/dev/sde", "type": "disk",
                "size": 128 * GIB, "pttype": "gpt", "ptuuid": "pt-big",
                "model": "Fast USB 128GB", "serial": "SER-BIG",
                "tran": "usb", "rota": false, "rm": true, "ro": false, "log-sec": 512,
                "children": []
            }),
        ];
        let src = mock_source();
        let lay = Layout::from_nodes(
            nodes,
            Vec::new(),
            HashMap::new(),
            std::collections::HashSet::new(),
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &src,
        )
        .expect("build usb layout");

        // Plain ISO refused
        let err_plain = usbwriter::make_write_plan(&lay, &plain_info, "/dev/sde", true)
            .expect_err("plain ISO must be refused");
        assert!(err_plain.contains("without a USB boot record"));

        // Oversized image (2 MiB > 1 MiB card) strictly refused
        let err_big = usbwriter::make_write_plan(&lay, &info, "/dev/sdm", true)
            .expect_err("oversized image must be refused");
        assert!(err_big.contains("larger than"), "got {err_big}");

        // Valid plan on 128 GB USB requires typed confirmation with model name
        let plan =
            usbwriter::make_write_plan(&lay, &info, "/dev/sde", true).expect("plan 128 GB USB");
        assert!(plan.typed);
        assert_eq!(plan.confirm_word, "Fast USB 128GB");
        assert!(plan.steps.iter().any(|s| s.contains("OpenForRestore")));
        assert!(plan.steps.iter().any(|s| s.contains("OpenForBackup")));

        // 5. Automation gate refuses real writes fail-closed
        // (Inside agent/test environment without THANKSOS_DISKMGMT_UDISKS_BUS, mutation_gate returns Some)
        if actions::standin_bus_address().is_none() {
            assert!(
                actions::mutation_gate().is_some(),
                "automation gate must fail-closed without stand-in bus"
            );
            let cancel = AtomicBool::new(false);
            let res = usbwriter::execute_write(&plan, &src, |_, _, _, _| {}, &cancel);
            assert!(!res.ok);
            assert_eq!(res.written, 0);
            assert!(!res.message.is_empty());
            assert!(usbwriter::eject_drive("/dev/sde", &src).is_err());
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_resize_bounds_presets_and_tier_a_protection() {
        use crate::modals::{
            apply_resize_preset, compute_resize_bounds, snap_resize_target, ResizePreset,
        };

        let lay = build_three_tier_layout();

        // Tier A running system root volume: neither shrink nor extend allowed!
        let root = lay.volume("nvme0n1p2").unwrap();
        let rb = compute_resize_bounds(&lay, root);
        assert!(!rb.can_shrink);
        assert!(!rb.can_extend);
        assert_eq!(rb.min_bytes, rb.current_bytes);
        assert_eq!(rb.max_bytes, rb.current_bytes);

        // Tier C data volume (sdb1: 900 GiB total, 600 GiB free, 100 GiB trailing unallocated)
        let data = lay.volume("sdb1").unwrap();
        let db = compute_resize_bounds(&lay, data);
        assert!(db.can_shrink);
        assert!(db.can_extend);
        assert!(db.used_known);
        assert!(db.min_bytes < db.current_bytes);
        assert!(db.max_bytes > db.current_bytes);
        assert_eq!(snap_resize_target(&db, 0), db.min_bytes);
        assert_eq!(snap_resize_target(&db, u64::MAX), db.max_bytes);

        // Every shrink preset produces a valid plan accepted by make_plan("shrink")
        for preset in [
            ResizePreset::Minimum,
            ResizePreset::Drop10,
            ResizePreset::Drop25,
            ResizePreset::Drop50,
        ] {
            let target = apply_resize_preset(&db, preset);
            assert!(target >= db.min_bytes && target < db.current_bytes);
            let amt = db.current_bytes - target;
            assert_eq!(amt % MIB, 0);
            let mut params = HashMap::new();
            params.insert("amount".into(), amt.to_string());
            let plan = make_plan(&lay, "shrink", "sdb1", &params).expect("shrink preset plan");
            assert_eq!(plan.tier, SafetyTier::C);
            assert!(plan.dry_run_lines().iter().any(|s| s.contains("Partition.Resize")));
        }

        // Max preset produces a valid extend plan accepted by make_plan("extend")
        let max_target = apply_resize_preset(&db, ResizePreset::Max);
        assert!(max_target > db.current_bytes && max_target <= db.max_bytes);
        let add = max_target - db.current_bytes;
        assert_eq!(add % MIB, 0);
        let mut params = HashMap::new();
        params.insert("amount".into(), add.to_string());
        let plan = make_plan(&lay, "extend", "sdb1", &params).expect("extend max plan");
        assert_eq!(plan.tier, SafetyTier::C);
        assert!(plan.dry_run_lines().iter().any(|s| s.contains("Partition.Resize")));
    }

    #[test]
    fn test_ntfs_driver_parsing_hiber_magic_and_explorer_hook() {
        assert_eq!(ntfs_fstab::read_driver_from_text(None), "ntfs3");
        assert_eq!(
            ntfs_fstab::read_driver_from_text(Some("[defaults]\nntfs_drivers=ntfs3,ntfs\n")),
            "ntfs3"
        );
        assert_eq!(
            ntfs_fstab::read_driver_from_text(Some("[defaults]\nntfs_drivers=ntfs,ntfs3\n")),
            "ntfs-3g"
        );
        assert_eq!(
            ntfs_fstab::read_driver_from_text(Some("# commented\n[defaults]\n#ntfs_drivers=ntfs\n")),
            "ntfs3"
        );

        assert!(ntfs_fstab::hiber_magic_state(b"hibr", 8192));
        assert!(ntfs_fstab::hiber_magic_state(b"HIBR", 8192));
        assert!(ntfs_fstab::hiber_magic_state(b"rstr", 8192));
        assert!(ntfs_fstab::hiber_magic_state(b"RSTR", 8192));
        assert!(ntfs_fstab::hiber_magic_state(b"\0\0\0\0", 512));
        assert!(!ntfs_fstab::hiber_magic_state(b"\0\0\0\0", 8192));

        let lay = build_three_tier_layout();
        // Non-NTFS volume (ext4 system root) returns state = "not-ntfs"
        let hook_ext4 = ntfs_fstab::explorer_hook(&lay, "nvme0n1p2").expect("ext4 hook");
        assert_eq!(hook_ext4["ntfs"], false);
        assert_eq!(hook_ext4["state"], "not-ntfs");
        // NTFS volume returns ntfs = true
        let hook_ntfs = ntfs_fstab::explorer_hook(&lay, "sdb1").expect("ntfs hook");
        assert_eq!(hook_ntfs["ntfs"], true);
        // Missing target returns None
        assert!(ntfs_fstab::explorer_hook(&lay, "nonexistent_vol").is_none());

        // Read-only mount plan includes ro option
        let mut ro_params = HashMap::new();
        ro_params.insert("ro".into(), "1".into());
        let mut lay_unmounted = lay.clone();
        if let Some(v) = lay_unmounted.volumes.iter_mut().find(|v| v.id == "sdb1") {
            v.mounts.clear();
            v.mount_why.clear();
        }
        let plan = make_plan(&lay_unmounted, "mount", "sdb1", &ro_params).expect("ro mount plan");
        assert!(plan.result_text.contains("read-only"));
        assert!(plan.dry_run_lines().iter().any(|s| s.contains("\"ro\"")));
    }

    #[test]
    fn test_fstab_automount_eligibility_slugs_and_gate() {
        let lay = build_three_tier_layout();
        // System root volume is not eligible
        let root = lay.volume("nvme0n1p2").unwrap();
        assert!(ntfs_fstab::automount_eligible_why(root).is_some());
        // EFI volume is not eligible
        let efi = lay.volume("nvme0n1p1").unwrap();
        assert!(ntfs_fstab::automount_eligible_why(efi).is_some());
        // Data volume with UUID is eligible
        let mut data = lay.volume("sdb1").unwrap().clone();
        data.uuid = "1234-ABCD".into();
        data.label = "My Data Drive!".into();
        assert!(ntfs_fstab::automount_eligible_why(&data).is_none());

        let mut used = std::collections::HashSet::new();
        let s1 = ntfs_fstab::slug_for_volume(&data, &used);
        assert_eq!(s1, "My-Data-Drive");
        used.insert(format!("{}/{s1}", ntfs_fstab::AUTOMOUNT_DIR));
        let s2 = ntfs_fstab::slug_for_volume(&data, &used);
        assert_ne!(s1, s2);
        assert!(s2.starts_with("My-Data-Drive-"));

        // Write operations must be gated in test/agent context
        assert!(ntfs_fstab::set_ntfs_driver("ntfs3", "").is_err());
        assert!(ntfs_fstab::set_fstab_automount(&data, true).is_err());
    }

    /// QA 2026-12-03: keyboard / cross-pane selection must scroll its row into view.
    #[test]
    fn test_reveal_scroll_brings_selection_into_view() {
        use crate::ui::reveal_scroll;
        // Row below the viewport: bottom-align it.
        assert_eq!(reveal_scroll(0, 7 * 56, 56, 392, 56), 56);
        // Row above the viewport: top-align it.
        assert_eq!(reveal_scroll(300, 112, 56, 392, 500), 112);
        // Row already fully visible: leave the scroll alone.
        assert_eq!(reveal_scroll(40, 112, 56, 392, 500), 40);
        // Clamped to the scroll range.
        assert_eq!(reveal_scroll(0, 900, 56, 392, 200), 200);
        // Row taller than the viewport: show its top.
        assert_eq!(reveal_scroll(0, 300, 152, 100, 1000), 300);
    }

    #[test]
    fn test_reveal_skips_clicked_pane_and_maps_items_to_disk_rows() {
        use crate::ui::{disk_index_of, wants_reveal};
        let lay = build_three_tier_layout();
        let disks: Vec<_> = lay.all_disks().collect();
        // A volume, a gap and a disk all resolve to their disk's row.
        let vol = lay.find("linux_clone").expect("clone volume").id().to_string();
        let clone_row = disks.iter().position(|d| d.id == "sda").unwrap();
        assert_eq!(disk_index_of(&lay, &disks, &vol), Some(clone_row));
        assert_eq!(disk_index_of(&lay, &disks, "sda"), Some(clone_row));
        let gap_disk = disks
            .iter()
            .position(|d| d.segments.iter().any(|s| matches!(s, model::Segment::Gap(_))))
            .unwrap();
        let gap_id = disks[gap_disk]
            .segments
            .iter()
            .find(|s| matches!(s, model::Segment::Gap(_)))
            .unwrap()
            .id()
            .to_string();
        assert_eq!(disk_index_of(&lay, &disks, &gap_id), Some(gap_disk));
        assert_eq!(disk_index_of(&lay, &disks, "no-such-item"), None);

        let mut ui = UiState { selected: Some(vol.clone()), ..Default::default() };
        assert!(wants_reveal(&ui, FocusPane::Top));
        assert!(wants_reveal(&ui, FocusPane::Bottom));
        // The pane the user clicked in is not scrolled (double-click stays on target).
        ui.reveal_skip_pane = Some(FocusPane::Top);
        assert!(!wants_reveal(&ui, FocusPane::Top));
        assert!(wants_reveal(&ui, FocusPane::Bottom));
        // Once revealed, wheel scrolling is no longer overridden.
        ui.last_revealed = Some(vol);
        ui.reveal_skip_pane = None;
        assert!(!wants_reveal(&ui, FocusPane::Bottom));
    }

    /// QA 2026-12-03: View > Bottom > (top's view) while Bottom was Hidden blanked the top pane.
    #[test]
    fn test_view_menu_never_hides_top_pane() {
        use PaneView::*;
        assert_eq!(choose_pane_view(Volumes, Hidden, false, Volumes), (Graph, Volumes));
        assert_eq!(choose_pane_view(Graph, Hidden, false, Graph), (Volumes, Graph));
        // Plain swaps keep working.
        assert_eq!(choose_pane_view(Volumes, Graph, false, Volumes), (Graph, Volumes));
        assert_eq!(choose_pane_view(Volumes, Graph, true, Graph), (Graph, Volumes));
        assert_eq!(choose_pane_view(Volumes, Graph, true, Disks), (Disks, Graph));
        assert_eq!(choose_pane_view(Volumes, Graph, false, Hidden), (Volumes, Hidden));
        // Top can never be set to Hidden.
        assert_eq!(choose_pane_view(Volumes, Graph, true, Hidden), (Volumes, Graph));
        for t in [Volumes, Disks, Graph] {
            for b in [Volumes, Disks, Graph, Hidden] {
                if t == b {
                    continue;
                }
                for v in [Volumes, Disks, Graph, Hidden] {
                    for top in [true, false] {
                        let (nt, nb) = choose_pane_view(t, b, top, v);
                        assert_ne!(nt, Hidden, "{t:?}/{b:?} pick {v:?} top={top}");
                        assert_ne!(nt, nb, "{t:?}/{b:?} pick {v:?} top={top}");
                    }
                }
            }
        }
    }

    /// QA 2026-12-03: a disk with more partitions than fit at the minimum width drew
    /// every segment equally wide (600 GB looked like 100 MB).
    #[test]
    fn test_segment_widths_stay_proportional_when_crowded() {
        let sizes = [
            100 * MIB,
            300 * MIB,
            600 * GIB,
            50 * GIB,
            8 * GIB,
            GIB,
            2 * GIB,
            300 * GIB,
            38 * GIB,
        ];
        let (avail, min_w, sep) = (1450, 208, 12);
        let w = compute_segment_widths(&sizes, avail, min_w, sep);
        assert_eq!(w.iter().sum::<i32>() + sep * 8, avail);
        assert!(w[2] > w[7] && w[7] > w[3] && w[3] > w[0], "{w:?}");
        assert!(w[2] >= 2 * w[0], "{w:?}");
        assert!(w.iter().all(|&x| x > 0));
        // Degenerate room still sums exactly and never goes to zero.
        let w = compute_segment_widths(&sizes, 20, min_w, sep);
        assert_eq!(w.len(), 9);
        assert!(w.iter().all(|&x| x >= 1));
    }

    #[test]
    fn test_label_keys_type_ukrainian_and_refuse_shortcuts() {
        use crate::modals::{label_text_char, push_label_char};
        use thanksos_common_rs::xkb::CoreKeymap;
        // keycode 10: us a/A, ua ф/Ф (legacy Cyrillic keysyms); 4 columns per keycode.
        let map = CoreKeymap::from_parts(10, 4, vec![0x61, 0x41, 0x06c6, 0x06e6]);
        let g1: u16 = 1 << 13;
        assert_eq!(label_text_char(&map, 0x80, 10, 0, 0), Some('a'));
        assert_eq!(label_text_char(&map, 0x80, 10, 1, 0), Some('A'));
        assert_eq!(label_text_char(&map, 0x80, 10, g1, 0), Some('ф'));
        assert_eq!(label_text_char(&map, 0x80, 10, g1 | 1, 0), Some('Ф'));
        // Ctrl / Alt shortcuts never type into the label.
        assert_eq!(label_text_char(&map, 0x80, 10, 1 << 2, 0), None);
        assert_eq!(label_text_char(&map, 0x80, 10, 1 << 3, 0), None);
        // Unknown keycodes give nothing; an unreadable keymap falls back to the US keysym.
        assert_eq!(label_text_char(&map, 0x80, 200, 0, 0x61), None);
        let empty = CoreKeymap::default();
        assert_eq!(label_text_char(&empty, 0x80, 10, 0, 0x62), Some('b'));
        assert_eq!(label_text_char(&empty, 0x80, 10, 0, 0xff0d), None);

        // Byte-capped: a two-byte letter never splits or overflows the limit.
        let mut label = "x".repeat(31);
        assert!(!push_label_char(&mut label, 'ф', 32));
        assert_eq!(label.len(), 31);
        assert!(push_label_char(&mut label, 'y', 32));
        assert!(!push_label_char(&mut label, 'z', 32));
        assert_eq!(label.len(), 32);
    }

    #[test]
    fn test_main_poll_timeout_honours_deadlines() {
        let now = Instant::now();
        assert_eq!(main_poll_timeout_ms(now, IDLE_POLL_MS, [None, None]), IDLE_POLL_MS);
        let soon = now + Duration::from_millis(100);
        let t = main_poll_timeout_ms(now, IDLE_POLL_MS, [Some(soon), None]);
        assert!((100..=101).contains(&t), "{t}");
        let t2 = main_poll_timeout_ms(now, IDLE_POLL_MS, [Some(soon), Some(now + Duration::from_millis(30))]);
        assert!((30..=31).contains(&t2), "{t2}");
        // Overdue deadlines poll (almost) immediately, never negative.
        let past = now.checked_sub(Duration::from_secs(5)).unwrap_or(now);
        let t3 = main_poll_timeout_ms(now, IDLE_POLL_MS, [Some(past), None]);
        assert!((0..=1).contains(&t3), "{t3}");
        // A far deadline never lengthens the idle tick; a bogus base is floored at 0.
        let far = now + Duration::from_secs(3600 * 24 * 365);
        assert_eq!(main_poll_timeout_ms(now, IDLE_POLL_MS, [Some(far), None]), IDLE_POLL_MS);
        assert_eq!(main_poll_timeout_ms(now, -5, [None, None]), 0);
    }

    #[test]
    fn test_wake_pipe_wakes_poll_and_drains() {
        let wp = WakePipe::new().expect("pipe");
        let poll_ready = |ms: i32| -> bool {
            let mut pfd = libc::pollfd {
                fd: wp.read_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe { libc::poll(&mut pfd, 1, ms) > 0 }
        };
        assert!(!poll_ready(0));
        let w = wp.waker();
        let w2 = w.clone();
        std::thread::spawn(move || w2.wake()).join().unwrap();
        for _ in 0..10_000 {
            w.wake(); // a full non-blocking pipe must never block the sender
        }
        assert!(poll_ready(1000));
        wp.drain();
        assert!(!poll_ready(0));
        // The write end outlives the WakePipe while a thread still holds a Waker.
        drop(wp);
        w.wake();
    }

    #[test]
    fn test_luks2_root_btrfs_uuid_lvm_and_4k_gap_protection() {
        let mut src = mock_source();
        let tmp = std::env::temp_dir().join(format!("thanksos-dm-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        // Fake efivars LoaderDevicePartUUID matching nvme1n1p1
        let efi_dir = tmp.join("efivars");
        fs::create_dir_all(&efi_dir).unwrap();
        let guid = "deadbeef-1111-2222-3333-444455556666";
        let mut efi_bytes = vec![7, 0, 0, 0];
        for cu in guid.encode_utf16() {
            efi_bytes.extend_from_slice(&cu.to_le_bytes());
        }
        efi_bytes.extend_from_slice(&[0, 0]);
        fs::write(
            efi_dir.join("LoaderDevicePartUUID-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f"),
            efi_bytes,
        )
        .unwrap();
        src.efivars_dir = efi_dir;

        let nodes = vec![
            // Disk 0: LUKS2 holding root "/" + LUKS2 swap + unmounted booted ESP
            json!({
                "name": "nvme1n1", "kname": "nvme1n1", "path": "/dev/nvme1n1", "type": "disk",
                "size": 1000 * GIB, "pttype": "gpt", "ptuuid": "pt-luks", "serial": "SER-LUKS",
                "tran": "nvme", "log-sec": 512, "diskseq": 7,
                "children": [
                    {
                        "name": "nvme1n1p1", "kname": "nvme1n1p1", "path": "/dev/nvme1n1p1", "type": "part",
                        "size": 512 * MIB, "fstype": "vfat", "parttype": crate::model::EFI_TYPE,
                        "partuuid": guid, "mountpoints": [], "start": 2048, "log-sec": 512
                    },
                    {
                        "name": "nvme1n1p2", "kname": "nvme1n1p2", "path": "/dev/nvme1n1p2", "type": "part",
                        "size": 900 * GIB, "fstype": "crypto_LUKS", "uuid": "LUKS-1",
                        "mountpoints": [], "start": 1050624, "log-sec": 512,
                        "children": [{
                            "name": "cryptroot", "kname": "dm-0", "path": "/dev/mapper/cryptroot", "type": "crypt",
                            "fstype": "ext4", "mountpoints": ["/"]
                        }]
                    }
                ]
            }),
            // Disk 1 & Disk 2: multi-device Btrfs root (mounted only on sdy1, sdz1 shares UUID)
            json!({
                "name": "sdy", "kname": "sdy", "path": "/dev/sdy", "type": "disk",
                "size": 200 * GIB, "pttype": "gpt", "ptuuid": "pt-b1", "serial": "SER-B1",
                "tran": "sata", "log-sec": 512,
                "children": [{
                    "name": "sdy1", "kname": "sdy1", "path": "/dev/sdy1", "type": "part",
                    "size": 100 * GIB, "fstype": "btrfs", "uuid": "BTRFS-SHARED-1",
                    "mountpoints": ["/home"], "start": 2048, "log-sec": 512
                }]
            }),
            json!({
                "name": "sdz", "kname": "sdz", "path": "/dev/sdz", "type": "disk",
                "size": 200 * GIB, "pttype": "gpt", "ptuuid": "pt-b2", "serial": "SER-B2",
                "tran": "sata", "log-sec": 512,
                "children": [{
                    "name": "sdz1", "kname": "sdz1", "path": "/dev/sdz1", "type": "part",
                    "size": 100 * GIB, "fstype": "btrfs", "uuid": "BTRFS-SHARED-1",
                    "mountpoints": [], "start": 2048, "log-sec": 512
                }]
            }),
            // Disk 3: LVM2_member must make disk refuse Convert & Offline
            json!({
                "name": "sdx", "kname": "sdx", "path": "/dev/sdx", "type": "disk",
                "size": 200 * GIB, "pttype": "gpt", "ptuuid": "pt-lvm", "serial": "SER-LVM",
                "tran": "usb", "rm": true, "log-sec": 512,
                "children": [{
                    "name": "sdx1", "kname": "sdx1", "path": "/dev/sdx1", "type": "part",
                    "size": 100 * GIB, "fstype": "LVM2_member", "mountpoints": [], "start": 2048, "log-sec": 512
                }]
            }),
            // Disk 4: 4K logical sector disk (start=2048 in 512B units = 1 MiB, NOT 8 MiB!)
            json!({
                "name": "sdw", "kname": "sdw", "path": "/dev/sdw", "type": "disk",
                "size": 20 * GIB, "pttype": "gpt", "ptuuid": "pt-4k", "serial": "SER-4K",
                "tran": "sata", "log-sec": 4096,
                "children": [{
                    "name": "sdw1", "kname": "sdw1", "path": "/dev/sdw1", "type": "part",
                    "size": 10 * GIB, "fstype": "ext4", "label": "4KDATA", "uuid": "U-4K",
                    "mountpoints": [], "start": 2048, "log-sec": 4096
                }]
            }),
        ];

        let lay = Layout::from_nodes(
            nodes,
            Vec::new(),
            HashMap::new(),
            std::collections::HashSet::new(),
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &src,
        )
        .unwrap();

        // 1. LUKS2 root partition AND disk AND booted ESP are ALL Tier A refused!
        let luks_p = lay.volume("nvme1n1p2").unwrap();
        assert_eq!(luks_p.tier(), SafetyTier::A);
        for act in ["format", "delete"] {
            assert!(make_plan(&lay, act, "nvme1n1p2", &HashMap::new()).is_err());
        }
        assert_eq!(lay.disk("nvme1n1").unwrap().tier(), SafetyTier::A);
        for act in ["convert", "wipe", "offline"] {
            assert!(make_plan(&lay, act, "nvme1n1", &HashMap::new()).is_err());
        }
        assert_eq!(lay.volume("nvme1n1p1").unwrap().tier(), SafetyTier::A);
        assert!(make_plan(&lay, "delete", "nvme1n1p1", &HashMap::new()).is_err());

        // 2. Multi-device Btrfs sibling inherits /home mount -> Tier A
        assert_eq!(lay.volume("sdz1").unwrap().tier(), SafetyTier::A);
        assert!(make_plan(&lay, "format", "sdz1", &HashMap::new()).is_err());

        // 3. LVM member propagates d.refuse -> Convert & Offline refused
        assert_eq!(lay.disk("sdx").unwrap().tier(), SafetyTier::A);
        assert!(make_plan(&lay, "convert", "sdx", &HashMap::new()).is_err());
        assert!(make_plan(&lay, "offline", "sdx", &HashMap::new()).is_err());

        // 4. 4Kn gap math in bytes: start=2048*512 = 1 MiB -> NO bogus 7 MiB leading gap, trailing gap starts at 1 MiB + 10 GiB!
        let sdw = lay.disk("sdw").unwrap();
        let gaps: Vec<_> = sdw
            .segments
            .iter()
            .filter_map(|s| match s {
                crate::model::Segment::Gap(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].start, MIB + 10 * GIB);
        let plan_new = make_plan(&lay, "new", &gaps[0].id, &HashMap::new()).unwrap();
        if let crate::actions::PlanStepKind::UdisksCreateAndFormat { offset, .. } = plan_new.steps[0].kind {
            assert_eq!(offset, MIB + 10 * GIB);
        } else {
            panic!("expected CreatePartitionAndFormat");
        }

        // 5. Revalidation rejects target if disk serial changed (device swap)
        let mut lay_swapped = lay.clone();
        if let Some(d) = lay_swapped.disks.iter_mut().find(|d| d.id == "sdw") {
            d.serial = "DIFFERENT-SERIAL".into();
        }
        assert!(actions::revalidate_plan(&plan_new, &lay_swapped).is_err());
        assert!(actions::revalidate_plan(&plan_new, &lay).is_ok());

        // 6. Stand-in bus check rejects symlink to real system bus socket (if present)
        if Path::new("/run/dbus/system_bus_socket").exists() {
            let evil_sock = tmp.join("evil_bus.sock");
            std::os::unix::fs::symlink("/run/dbus/system_bus_socket", &evil_sock).unwrap();
            let addr = format!("unix:path={}", evil_sock.display());
            assert!(actions::verify_standin_bus_socket(&addr, "test").is_err());
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scale_change_renders_crisp_and_preserves_state() {
        use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let lay = Layout::from_nodes(
            Vec::new(),
            Vec::new(),
            HashMap::new(),
            std::collections::HashSet::new(),
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            String::new(),
            HashMap::new(),
            false,
            &Source::from_env(),
        )
        .expect("empty layout");
        let mut ui = UiState {
            top_view: PaneView::Volumes,
            bottom_view: PaneView::Graph,
            selected: Some("nvme0n1p1".into()),
            ..Default::default()
        };
        let (_, pal) = load_palette(Some(true));
        let mut ws = WindowScale::detached(1, 2.0);
        for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
            let ch = ws
                .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
                .expect("scale change");
            assert!((ch.new - want).abs() < 1e-4);
            let w = px(940, ch.new) as u32;
            let h = px(640, ch.new) as u32;
            let mut surf = ShmSurface::new_offscreen(w, h);
            let _hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, ch.new, &pal);
            assert!(surf.pixels().iter().any(|&b| b != 0));
            assert_eq!(ui.selected.as_deref(), Some("nvme0n1p1"));
            assert_eq!(ui.top_view, PaneView::Volumes);
        }
        let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
        let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
        assert!(code.contains("WindowScale::attach(&conn, zwin.root, zwin.window, scale)"));
        assert!(code.contains("win_scale.on_event(&conn, &ev)"));
        let wsrc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/usbwriter.rs"));
        assert!(wsrc.contains("WindowScale::attach(&conn, zwin.root, zwin.window, scale)"));
        assert!(wsrc.contains("win_scale.on_event(&conn, &ev)"));
    }
