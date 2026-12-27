// Tests moved from src/probe.rs (module `tests`). Compiled only in test builds.
    use super::*;

    pub const GIB: u64 = 1024 * 1024 * 1024;

    /// NVMe with a shared ESP, another system's NTFS partitions and a free Linux partition, a SATA
    /// data disk, and the live USB stick mounted at /cdrom.
    pub const LSBLK_ARENA: &str = r#"{
   "blockdevices": [
      {"name":"loop0","path":"/dev/loop0","size":3221225472,"type":"loop","fstype":"squashfs","label":null,"partlabel":null,"mountpoint":"/rofs","uuid":null,"model":null,"tran":null,"rm":false,"parttype":null,"pttype":null},
      {"name":"sda","path":"/dev/sda","size":1000204886016,"type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoint":null,"uuid":null,"model":"Data HDD 1TB","tran":"sata","rm":false,"parttype":null,"pttype":"gpt",
         "children": [
            {"name":"sda1","path":"/dev/sda1","size":1000203837440,"type":"part","fstype":"ext4","label":"data","partlabel":"","mountpoint":null,"uuid":"aaaa-1111","model":null,"tran":null,"rm":false,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","pttype":"gpt"}
         ]
      },
      {"name":"sdb","path":"/dev/sdb","size":15376318464,"type":"disk","fstype":"iso9660","label":"ThanksOS 26.04","partlabel":null,"mountpoint":null,"uuid":"2026-12-01-10-00-00-00","model":"USB Stick","tran":"usb","rm":"1","parttype":null,"pttype":"dos",
         "children": [
            {"name":"sdb1","path":"/dev/sdb1","size":4294967296,"type":"part","fstype":"iso9660","label":"ThanksOS 26.04","partlabel":null,"mountpoint":"/cdrom","uuid":"2026-12-01-10-00-00-00","model":null,"tran":null,"rm":"1","parttype":"0x0","pttype":"dos"},
            {"name":"sdb2","path":"/dev/sdb2","size":5242880,"type":"part","fstype":"vfat","label":"ESP","partlabel":null,"mountpoint":null,"uuid":"ABCD-0001","model":null,"tran":null,"rm":"1","parttype":"0xef","pttype":"dos"}
         ]
      },
      {"name":"nvme0n1","path":"/dev/nvme0n1","size":1024209543168,"type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoint":null,"uuid":null,"model":"Fast NVMe 1TB","tran":"nvme","rm":false,"parttype":null,"pttype":"gpt",
         "children": [
            {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","size":272629760,"type":"part","fstype":"vfat","label":"SYSTEM","partlabel":"EFI system partition","mountpoint":null,"uuid":"1234-ABCD","model":null,"tran":null,"rm":false,"parttype":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B","pttype":"gpt"},
            {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","size":16777216,"type":"part","fstype":null,"label":null,"partlabel":"Reserved partition","mountpoint":null,"uuid":null,"model":null,"tran":null,"rm":false,"parttype":"e3c9e316-0b5c-4db8-817d-f92df00215ae","pttype":"gpt"},
            {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","size":536870912000,"type":"part","fstype":"ntfs","label":"OS","partlabel":"Basic data partition","mountpoint":null,"uuid":"01D9AAAA","model":null,"tran":null,"rm":false,"parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7","pttype":"gpt"},
            {"name":"nvme0n1p4","path":"/dev/nvme0n1p4","size":107374182400,"type":"part","fstype":"ext4","label":"arena","partlabel":"","mountpoint":null,"uuid":"bbbb-2222","model":null,"tran":null,"rm":false,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","pttype":"gpt"},
            {"name":"nvme0n1p5","path":"/dev/nvme0n1p5","size":10737418240,"type":"part","fstype":"ext4","label":"small","partlabel":"","mountpoint":null,"uuid":"cccc-3333","model":null,"tran":null,"rm":false,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","pttype":"gpt"}
         ]
      },
      {"name":"zram0","path":"/dev/zram0","size":4294967296,"type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoint":"[SWAP]","uuid":null,"model":null,"tran":null,"rm":false,"parttype":null,"pttype":null}
   ]
}"#;

    /// An installed machine (not live): the system runs from sda (LUKS + `/` on a crypt child),
    /// a tiny virtio disk and an mmc card. Old lsblk style (numbers as strings, `mountpoints`).
    pub const LSBLK_INSTALLED: &str = r#"{
   "blockdevices": [
      {"name":"sda","path":"/dev/sda","size":"256060514304","type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoints":[null],"uuid":null,"model":"SATA SSD","tran":"sata","rm":"0","parttype":null,"pttype":"gpt",
         "children": [
            {"name":"sda1","path":"/dev/sda1","size":"536870912","type":"part","fstype":"vfat","label":"","partlabel":"","mountpoints":["/boot/efi"],"uuid":"EEEE-0001","model":null,"tran":null,"rm":"0","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b","pttype":"gpt"},
            {"name":"sda2","path":"/dev/sda2","size":"255522586624","type":"part","fstype":"crypto_LUKS","label":null,"partlabel":"","mountpoints":[null],"uuid":"luks-1","model":null,"tran":null,"rm":"0","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","pttype":"gpt",
               "children": [
                  {"name":"cryptroot","path":"/dev/mapper/cryptroot","size":"255505809408","type":"crypt","fstype":"btrfs","label":null,"partlabel":null,"mountpoints":["/home","/"],"uuid":"r00t","model":null,"tran":null,"rm":"0","parttype":null,"pttype":null}
               ]
            }
         ]
      },
      {"name":"vda","path":"/dev/vda","size":"8589934592","type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoints":[null],"uuid":null,"model":"","tran":"virtio","rm":"0","parttype":null,"pttype":null},
      {"name":"mmcblk0","path":"/dev/mmcblk0","size":"63864569856","type":"disk","fstype":null,"label":null,"partlabel":null,"mountpoints":[null],"uuid":null,"model":null,"tran":"","rm":"1","parttype":null,"pttype":"dos",
         "children": [
            {"name":"mmcblk0p1","path":"/dev/mmcblk0p1","size":"63863521280","type":"part","fstype":"exfat","label":"CARD","partlabel":null,"mountpoints":[null],"uuid":"CA-RD","model":null,"tran":null,"rm":"1","parttype":"0x7","pttype":"dos"}
         ]
      }
   ]
}"#;

    #[test]
    fn partition_paths() {
        assert_eq!(partition_path("/dev/nvme0n1", 1), "/dev/nvme0n1p1");
        assert_eq!(partition_path("/dev/mmcblk0", 2), "/dev/mmcblk0p2");
        assert_eq!(partition_path("/dev/loop7", 3), "/dev/loop7p3");
        assert_eq!(partition_path("/dev/sda", 1), "/dev/sda1");
        assert_eq!(partition_path("/dev/vda", 2), "/dev/vda2");
        assert_eq!(partition_path("/dev/xvdb", 10), "/dev/xvdb10");
        assert_eq!(partition_path("sdc", 4), "sdc4");
        assert_eq!(partition_path("nvme1n1", 4), "nvme1n1p4");
    }

    #[test]
    fn disk_and_number_of_partition() {
        assert_eq!(disk_of_partition("/dev/nvme0n1p3").as_deref(), Some("/dev/nvme0n1"));
        assert_eq!(disk_of_partition("/dev/mmcblk0p1").as_deref(), Some("/dev/mmcblk0"));
        assert_eq!(disk_of_partition("/dev/sda12").as_deref(), Some("/dev/sda"));
        assert_eq!(disk_of_partition("/dev/vdb1").as_deref(), Some("/dev/vdb"));
        assert_eq!(disk_of_partition("/dev/sda"), None);
        assert_eq!(partition_number("/dev/nvme0n1p3"), Some(3));
        assert_eq!(partition_number("/dev/sda12"), Some(12));
        assert_eq!(partition_number("/dev/sda"), None);
        for (d, n) in [("/dev/nvme0n1", 7), ("/dev/sda", 2), ("/dev/loop3", 1), ("/dev/vda", 15)] {
            let p = partition_path(d, n);
            assert_eq!(disk_of_partition(&p).as_deref(), Some(d));
            assert_eq!(partition_number(&p), Some(n));
        }
    }

    #[test]
    fn lsblk_arena_live_usb() {
        let (disks, live, active) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        // loop and zram are not disks
        let names: Vec<&str> = disks.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["sda", "sdb", "nvme0n1"]);
        assert_eq!(live.as_deref(), Some("/dev/sdb"));
        assert_eq!(active, None, "a live session has no active root disk");
        let usb = &disks[1];
        assert!(usb.is_live_media && usb.removable && !usb.is_active_root);
        assert_eq!(usb.transport, "usb");
        let nv = &disks[2];
        assert_eq!(nv.model, "Fast NVMe 1TB");
        assert_eq!(nv.size_bytes, 1024209543168);
        assert_eq!(nv.pttype, "gpt");
        assert_eq!(nv.partitions.len(), 5);
        let esp = &nv.partitions[0];
        assert!(esp.is_esp, "upper-case GPT ESP type detected");
        assert_eq!(esp.parttype, ESP_PARTTYPE);
        assert_eq!(esp.os_hint.as_deref(), Some("EFI system"));
        assert!(!nv.partitions[1].is_esp);
        assert_eq!(nv.partitions[1].os_hint.as_deref(), Some("Reserved (other system)"));
        assert_eq!(nv.partitions[2].fstype, "ntfs");
        assert_eq!(nv.partitions[2].os_hint.as_deref(), Some("NTFS data / other system"));
        let arena = &nv.partitions[3];
        assert_eq!(arena.path, "/dev/nvme0n1p4");
        assert_eq!(arena.label, "arena");
        assert_eq!(arena.uuid, "bbbb-2222");
        assert_eq!(arena.size_bytes, 100 * GIB);
        assert_eq!(arena.mountpoint, None);
        assert!(!disks[0].removable && !disks[0].is_live_media);
        assert_eq!(disks[0].partitions[0].os_hint.as_deref(), Some("Linux file system"));
    }

    #[test]
    fn lsblk_installed_system_and_old_format() {
        let (disks, live, active) = parse_lsblk_json(LSBLK_INSTALLED).unwrap();
        assert_eq!(live, None);
        assert_eq!(active.as_deref(), Some("/dev/sda"), "`/` on a crypt child marks its disk");
        let sda = &disks[0];
        assert!(sda.is_active_root);
        assert_eq!(sda.size_bytes, 256060514304, "sizes given as strings parse");
        assert!(sda.partitions[0].is_esp);
        assert_eq!(sda.partitions[0].mountpoint.as_deref(), Some("/boot/efi"));
        assert_eq!(sda.partitions[1].mountpoint.as_deref(), Some("/home"), "crypt child's mount is reported");
        assert_eq!(sda.partitions[1].os_hint.as_deref(), Some("Encrypted (LUKS)"));
        let vda = &disks[1];
        assert!(vda.partitions.is_empty() && !vda.removable);
        assert_eq!(vda.transport, "virtio");
        let mmc = &disks[2];
        assert!(mmc.removable);
        assert_eq!(mmc.partitions[0].path, partition_path("/dev/mmcblk0", 1));
    }

    #[test]
    fn lsblk_minimal_columns_and_errors() {
        let j = r#"{"blockdevices":[{"name":"sdz","size":20000000000,"type":"disk","children":[{"name":"sdz1","size":1000,"type":"part","fstype":"vfat","label":"EFI"}]}]}"#;
        let (d, _, _) = parse_lsblk_json(j).unwrap();
        assert_eq!(d[0].path, "/dev/sdz");
        assert_eq!(d[0].partitions[0].path, "/dev/sdz1");
        assert!(d[0].partitions[0].is_esp, "vfat labelled EFI counts as ESP");
        assert!(parse_lsblk_json("{}").is_err());
        assert!(parse_lsblk_json("not json").is_err());
    }

    #[test]
    fn esp_detection_real_ventoy_layout() {
        // Real hardware: Ventoy stick + GPT disk with custom-labelled ESP.
        let j = r#"{"blockdevices":[
          {"name":"sdb","path":"/dev/sdb","size":500107862016,"type":"disk","pttype":"gpt","children":[
            {"name":"sdb2","path":"/dev/sdb2","size":536870912,"type":"part","fstype":"vfat","label":"EFI_ARENA","partlabel":"EFI_ARENA","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b"},
            {"name":"sdb3","path":"/dev/sdb3","size":161061273600,"type":"part","fstype":"ext4","label":"","partlabel":"THANKSOS_ARENA","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4"},
            {"name":"sdb5","path":"/dev/sdb5","size":536870912,"type":"part","fstype":"vfat","label":"EFI_QVO","partlabel":"","parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"}]},
          {"name":"sdc","path":"/dev/sdc","size":64023257088,"type":"disk","pttype":"gpt","children":[
            {"name":"sdc2","path":"/dev/sdc2","size":33554432,"type":"part","fstype":"vfat","label":"VTOYEFI","partlabel":"VTOYEFI","parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"}]}]}"#;
        let (d, _, _) = parse_lsblk_json(j).unwrap();
        assert!(d[0].partitions[0].is_esp, "EFI_ARENA with the real ESP GUID");
        assert!(!d[0].partitions[1].is_esp);
        assert!(d[0].partitions[2].is_esp, "vfat labelled EFI_* counts as ESP");
        assert!(!d[1].partitions[0].is_esp, "Ventoy's VTOYEFI is not an ESP");
        // pinned to the UEFI spec (both once had a 1-digit typo that reached sfdisk)
        assert_eq!(ESP_PARTTYPE, "c12a7328-f81f-11d2-ba4b-00a0c93ec93b");
        assert_eq!(LINUX_PARTTYPE, "0fc63daf-8483-4772-8e79-3d69d8477de4");
        assert!(is_esp("", "vfat", "", "EFI System Partition", &[]));
        assert!(!is_esp("", "ext4", "EFI_X", "", &[]), "non-vfat never by name");
        assert_eq!(d[0].partitions[0].display_name(), "EFI_ARENA");
        assert_eq!(d[0].partitions[1].display_name(), "THANKSOS_ARENA", "partlabel when the label is empty");
        let generic = PartInfo { partlabel: "Basic data partition".into(), ..Default::default() };
        assert_eq!(generic.display_name(), "");
    }

    #[test]
    fn probe_lookups() {
        let (disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        let p = SystemProbe { disks, live_disk, active_root_disk, ..Default::default() };
        assert!(p.disk("/dev/sda").is_some());
        let (d, part) = p.partition("/dev/nvme0n1p4").unwrap();
        assert_eq!((d.name.as_str(), part.label.as_str()), ("nvme0n1", "arena"));
        let targets: Vec<&str> = p.target_disks().map(|d| d.name.as_str()).collect();
        assert_eq!(targets, ["sda", "nvme0n1"]);
        let esps: Vec<&str> = p.esp_candidates().iter().map(|p| p.path.as_str()).collect();
        assert_eq!(esps, ["/dev/nvme0n1p1"], "the live stick's ESP is not offered");
    }

    #[test]
    fn os_prober_parse_and_apply() {
        let out = "/dev/nvme0n1p1@/efi/Boot/bootmgfw.efi:Other System Boot Manager:Other:efi\n\
                   /dev/sda1:Some Linux 1.0 (1.0):Linux:linux\nbroken line\n";
        let e = parse_os_prober(out);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].device, "/dev/nvme0n1p1");
        assert_eq!(e[0].kind, "efi");
        assert_eq!(e[1].short_name, "Linux");
        let (mut disks, _, _) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        apply_os_prober(&mut disks, &e);
        assert_eq!(disks[0].partitions[0].os_hint.as_deref(), Some("Some Linux 1.0 (1.0)"));
    }

    #[test]
    fn small_parsers() {
        assert!((parse_meminfo_gb("MemTotal:       16303324 kB\nMemFree: 1 kB\n") - 15.548).abs() < 0.01);
        assert_eq!(parse_meminfo_gb(""), 0.0);
        assert_eq!(parse_mode("2560x1440\n"), Some((2560, 1440)));
        assert_eq!(parse_mode("1920x1080i"), Some((1920, 1080)));
        assert_eq!(parse_mode("junk"), None);
        assert_eq!(gpu_vendor_name("0x10de"), "nvidia");
        assert_eq!(gpu_vendor_name("0x1002"), "amd");
        assert_eq!(gpu_vendor_name("0x8086"), "intel");
        assert_eq!(gpu_vendor_name("0x1234"), "virtual");
        assert_eq!(gpu_vendor_name("0xabcd"), "other");
    }

    #[test]
    fn fake_sysfs_gpu_and_screen() {
        let t = crate::testutil::TempDir::new("probe-sys");
        let pci = t.path().join("bus/pci/devices");
        for (dev, class, vendor) in [("0000:00:02.0", "0x030000", "0x8086"), ("0000:01:00.0", "0x030200", "0x10de"), ("0000:00:1f.3", "0x040300", "0x8086")] {
            std::fs::create_dir_all(pci.join(dev)).unwrap();
            std::fs::write(pci.join(dev).join("class"), class).unwrap();
            std::fs::write(pci.join(dev).join("vendor"), vendor).unwrap();
        }
        assert_eq!(detect_gpu_vendor(t.path()), "nvidia", "the discrete card wins");
        let drm = t.path().join("class/drm");
        for (c, st, modes) in [("card0-eDP-1", "disconnected", ""), ("card0-HDMI-A-1", "connected", "3840x2160\n1920x1080\n")] {
            std::fs::create_dir_all(drm.join(c)).unwrap();
            std::fs::write(drm.join(c).join("status"), st).unwrap();
            std::fs::write(drm.join(c).join("modes"), modes).unwrap();
        }
        std::fs::create_dir_all(drm.join("card0")).unwrap();
        assert_eq!(detect_screen(t.path()), Some((3840, 2160)));
        assert_eq!(detect_gpu_vendor(&t.path().join("none")), "unknown");
    }

    #[test]
    fn used_space_parsers_and_lsblk_fsused() {
        let ntfs_out = "\
ntfsresize v2022.10.3 (libntfs-3g)\n\
Current volume size: 536870912000 bytes (536871 MB)\n\
Space in use       : 180000 MB (33.5%)\n\
Collecting resizing constraints ...\n\
You might resize at 184320000000 bytes or 184320 MB (freeing 352551 MB).\n";
        assert_eq!(parse_ntfsresize_info_bytes(ntfs_out), Some(184_320_000_000));
        assert_eq!(parse_ntfsresize_info_bytes("Space in use       : 45000 MB (22,1%)\n"), Some(45_000_000_000));
        assert_eq!(parse_ntfsresize_info_bytes("nothing useful\n"), None);

        let ext4_out = "\
dumpe2fs 1.47.2\n\
Block count:              26214400\n\
Free blocks:              19660800\n\
Block size:               4096\n";
        assert_eq!(parse_dumpe2fs_used_bytes(ext4_out), Some(6_553_600 * 4096));
        assert_eq!(parse_dumpe2fs_used_bytes("Block count: 10\nFree blocks: 20\nBlock size: 4096\n"), None);

        let lsblk = r#"{"blockdevices":[{"name":"nvme0n1","size":500107862016,"type":"disk","pttype":"gpt","children":[
            {"name":"nvme0n1p1","size":536870912,"type":"part","fstype":"vfat","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b","fsused":null},
            {"name":"nvme0n1p2","size":499570000000,"type":"part","fstype":"ext4","fsused":85899345920}
        ]}]}"#;
        let (disks, _, _) = parse_lsblk_json(lsblk).unwrap();
        assert_eq!(disks[0].partitions[0].used_bytes, None);
        assert_eq!(disks[0].partitions[1].used_bytes, Some(85_899_345_920));
    }

    #[test]
    fn route_table_online_detection() {
        let up = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
                  wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                  wlan0\t0001A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n";
        assert!(parse_proc_net_route_has_default_gw(up));

        let lan_only = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
                        eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert!(!parse_proc_net_route_has_default_gw(lan_only));
        assert!(!parse_proc_net_route_has_default_gw(""));
    }

    #[test]
    fn sanitize_strips_ansi_control_and_bidi_and_verify_target_catches_changes() {
        assert_eq!(
            sanitize_probed_text("  Samsung\x1b[31m\u{202E} SSD\x1b]0;title\x07\n\r\t "),
            "Samsung SSD"
        );
        let j = r#"{"blockdevices":[{"name":"sda","size":100000000000,"type":"disk","model":"Bad\u001b[31mDisk\u202e","pttype":"gpt","children":[
            {"name":"sda1","size":500000000,"type":"part","fstype":"ext4","label":"Lbl\u202aX\nY","uuid":"u1"}
        ]}]}"#;
        let (disks, _, _) = parse_lsblk_json(j).unwrap();
        assert_eq!(disks[0].model, "BadDisk");
        assert_eq!(disks[0].partitions[0].label, "LblXY");
        let e = parse_os_prober("/dev/sda1:Fake\x1b[1mOS\u{202E}:OS\x07:linux\n");
        assert_eq!((e[0].long_name.as_str(), e[0].short_name.as_str()), ("FakeOS", "OS"));

        let (base_disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        let planned = SystemProbe { disks: base_disks, live_disk, active_root_disk, ..Default::default() };
        let mode = crate::plan::TargetMode::EraseDisk { disk: "/dev/sda".into() };
        assert!(verify_target_disk_unchanged(&planned, &planned, &mode).is_ok());

        let mut changed_uuid = planned.clone();
        changed_uuid.disks[0].partitions[0].uuid = "different-uuid".into();
        assert!(verify_target_disk_unchanged(&planned, &changed_uuid, &mode).unwrap_err().contains("changed before install"));

        let mut swapped_model = planned.clone();
        swapped_model.disks[0].model = "Completely Different Disk".into();
        assert!(verify_target_disk_unchanged(&planned, &swapped_model, &mode).unwrap_err().contains("changed before install"));
    }

    #[test]
    fn apply_enrichment_merges_os_hints_and_used_bytes() {
        let (disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        let mut probe = SystemProbe { disks, live_disk, active_root_disk, ..Default::default() };
        let mut ids = std::collections::HashMap::new();
        for d in &probe.disks {
            for p in &d.partitions {
                ids.insert(
                    p.path.clone(),
                    PartIdentity {
                        uuid: p.uuid.clone(),
                        partuuid: p.partuuid.clone(),
                        start_sector: p.start_sector,
                        size_bytes: p.size_bytes,
                        fstype: p.fstype.clone(),
                    },
                );
            }
        }
        let enr = ProbeEnrichment {
            os_entries: parse_os_prober("/dev/nvme0n1p3:CachyOS Linux:CachyOS:linux\n"),
            used_bytes: vec![("/dev/nvme0n1p3".into(), 90 * GIB), ("/dev/nvme0n1p4".into(), 12 * GIB)],
            part_identities: ids,
        };
        apply_enrichment(&mut probe, &enr);
        let (_, p3) = probe.partition("/dev/nvme0n1p3").unwrap();
        assert_eq!(p3.os_hint.as_deref(), Some("CachyOS Linux"));
        assert_eq!(p3.used_bytes, Some(90 * GIB));
        let (_, p4) = probe.partition("/dev/nvme0n1p4").unwrap();
        assert_eq!(p4.used_bytes, Some(12 * GIB));
    }

    #[test]
    fn apply_enrichment_rejects_identity_mismatch() {
        let (disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        let mut probe = SystemProbe { disks, live_disk, active_root_disk, ..Default::default() };
        let orig_hint = probe.partition("/dev/nvme0n1p3").unwrap().1.os_hint.clone();

        // Stale UUID mismatch -> must NOT stamp os_hint or used_bytes
        let mut bad_ids = std::collections::HashMap::new();
        bad_ids.insert(
            "/dev/nvme0n1p3".into(),
            PartIdentity { uuid: "WRONG-UUID".into(), size_bytes: 536870912000, fstype: "ntfs".into(), ..Default::default() },
        );
        // Stale size mismatch -> must NOT stamp used_bytes
        bad_ids.insert(
            "/dev/nvme0n1p4".into(),
            PartIdentity { uuid: "bbbb-2222".into(), size_bytes: 999, fstype: "ext4".into(), ..Default::default() },
        );
        let stale = ProbeEnrichment {
            os_entries: parse_os_prober("/dev/nvme0n1p3:Wrong OS:Wrong:linux\n"),
            used_bytes: vec![("/dev/nvme0n1p3".into(), 10 * GIB), ("/dev/nvme0n1p4".into(), 5 * GIB)],
            part_identities: bad_ids,
        };
        apply_enrichment(&mut probe, &stale);
        let (_, p3) = probe.partition("/dev/nvme0n1p3").unwrap();
        assert_eq!(p3.os_hint, orig_hint);
        assert_eq!(p3.used_bytes, None);
        let (_, p4) = probe.partition("/dev/nvme0n1p4").unwrap();
        assert_eq!(p4.used_bytes, None);

        // Missing identity entry (fail-closed) -> must NOT stamp
        let empty_ids = ProbeEnrichment {
            os_entries: parse_os_prober("/dev/nvme0n1p3:Ghost OS:Ghost:linux\n"),
            used_bytes: vec![("/dev/nvme0n1p3".into(), 10 * GIB)],
            part_identities: std::collections::HashMap::new(),
        };
        apply_enrichment(&mut probe, &empty_ids);
        let (_, p3) = probe.partition("/dev/nvme0n1p3").unwrap();
        assert_eq!(p3.os_hint, orig_hint);
        assert_eq!(p3.used_bytes, None);
    }

    #[test]
    fn verify_target_disk_unchanged_rejects_newly_mounted_and_active_holders_and_ignores_os_prober_mount() {
        let (base_disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
        let planned = SystemProbe { disks: base_disks, live_disk, active_root_disk, ..Default::default() };

        // EraseDisk: newly mounted partition on target disk -> rejected
        let mut newly_mounted = planned.clone();
        newly_mounted.disks[0].partitions[0].mountpoint = Some("/mnt/usb".into());
        let erase = crate::plan::TargetMode::EraseDisk { disk: "/dev/sda".into() };
        assert!(
            verify_target_disk_unchanged(&planned, &newly_mounted, &erase)
                .unwrap_err()
                .contains("is now mounted at /mnt/usb")
        );

        // ReplacePartition: newly mounted target root -> rejected
        let mut mounted_root = planned.clone();
        mounted_root.disks[2].partitions[3].mountpoint = Some("/media/arena".into());
        let repl = crate::plan::TargetMode::ReplacePartition {
            root_part: "/dev/nvme0n1p4".into(),
            efi_part: Some("/dev/nvme0n1p1".into()),
        };
        assert!(
            verify_target_disk_unchanged(&planned, &mounted_root, &repl)
                .unwrap_err()
                .contains("is now mounted at /media/arena")
        );

        // Active unmounted dm-crypt holder -> rejected
        let mut with_holder = planned.clone();
        with_holder.disks[2].partitions[3].active_holders = vec!["/dev/mapper/cryptroot".into()];
        assert!(
            verify_target_disk_unchanged(&planned, &with_holder, &repl)
                .unwrap_err()
                .contains("active device mapping(s)")
        );

        // Transient /var/lib/os-prober/mount is stripped by parse_lsblk_json & ignored by verify_target_disk_unchanged
        let j_osprober = r#"{"blockdevices":[{"name":"sda","size":100000000000,"type":"disk","pttype":"gpt","children":[
            {"name":"sda1","size":500000000,"type":"part","fstype":"ext4","mountpoint":"/var/lib/os-prober/mount","uuid":"u1"},
            {"name":"sda2","size":500000000,"type":"part","fstype":"crypto_LUKS","mountpoint":null,"uuid":"u2",
             "children":[{"name":"crypttest","path":"/dev/mapper/crypttest","type":"crypt","fstype":"btrfs","mountpoint":null}]}
        ]}]}"#;
        let (parsed, _, _) = parse_lsblk_json(j_osprober).unwrap();
        assert_eq!(parsed[0].partitions[0].mountpoint, None, "transient os-prober mount ignored");
        assert_eq!(parsed[0].partitions[1].mountpoint, None);
        assert_eq!(parsed[0].partitions[1].active_holders, vec!["/dev/mapper/crypttest"]);

        let mut os_prober_live = planned.clone();
        os_prober_live.disks[0].partitions[0].mountpoint = Some("/var/lib/os-prober/mount".into());
        assert!(verify_target_disk_unchanged(&planned, &os_prober_live, &erase).is_ok());
    }

    #[test]
    fn dev_to_parent_disk_resolves_partition_and_dm_slave() {
        let t = crate::testutil::TempDir::new("sys-dev-parent");
        let sys = t.path();
        // Regular partition: 8:17 -> devices/block/sdb/sdb1 (has `partition` file)
        let sdb1 = sys.join("devices/pci0/block/sdb/sdb1");
        std::fs::create_dir_all(&sdb1).unwrap();
        std::fs::write(sdb1.join("partition"), "1\n").unwrap();
        std::fs::write(sdb1.join("dev"), "8:17\n").unwrap();
        std::fs::create_dir_all(sys.join("dev/block")).unwrap();
        std::os::unix::fs::symlink(&sdb1, sys.join("dev/block/8:17")).unwrap();
        assert_eq!(dev_to_parent_disk(sys, 8, 17).as_deref(), Some("/dev/sdb"));

        // Stacked Ventoy dm-0: 253:0 -> slaves/sdb1 -> /dev/sdb
        let dm0 = sys.join("devices/virtual/block/dm-0");
        std::fs::create_dir_all(dm0.join("slaves")).unwrap();
        std::os::unix::fs::symlink(&sdb1, dm0.join("slaves/sdb1")).unwrap();
        std::os::unix::fs::symlink(&dm0, sys.join("dev/block/253:0")).unwrap();
        assert_eq!(dev_to_parent_disk(sys, 253, 0).as_deref(), Some("/dev/sdb"));

        // Anonymous tmpfs major 0 -> None
        assert_eq!(dev_to_parent_disk(sys, 0, 42), None);
        assert!(dev_to_parent_disks(sys, 0, 42).is_empty());
    }

    #[test]
    fn dev_to_parent_disks_collects_all_multi_slaves_and_breaks_cycles() {
        let t = crate::testutil::TempDir::new("sys-dev-multislave");
        let sys = t.path();
        std::fs::create_dir_all(sys.join("dev/block")).unwrap();

        let sdb1 = sys.join("devices/pci0/block/sdb/sdb1");
        std::fs::create_dir_all(&sdb1).unwrap();
        std::fs::write(sdb1.join("partition"), "1\n").unwrap();
        std::fs::write(sdb1.join("dev"), "8:17\n").unwrap();
        std::os::unix::fs::symlink(&sdb1, sys.join("dev/block/8:17")).unwrap();

        let sdc1 = sys.join("devices/pci0/block/sdc/sdc1");
        std::fs::create_dir_all(&sdc1).unwrap();
        std::fs::write(sdc1.join("partition"), "1\n").unwrap();
        std::fs::write(sdc1.join("dev"), "8:33\n").unwrap();
        std::os::unix::fs::symlink(&sdc1, sys.join("dev/block/8:33")).unwrap();

        // Multi-slave RAID/LVM device md0 backed by BOTH sdb1 and sdc1
        let md0 = sys.join("devices/virtual/block/md0");
        std::fs::create_dir_all(md0.join("slaves")).unwrap();
        std::fs::write(md0.join("dev"), "9:0\n").unwrap();
        std::os::unix::fs::symlink(&sdb1, md0.join("slaves/sdb1")).unwrap();
        std::os::unix::fs::symlink(&sdc1, md0.join("slaves/sdc1")).unwrap();
        std::os::unix::fs::symlink(&md0, sys.join("dev/block/9:0")).unwrap();
        assert_eq!(dev_to_parent_disks(sys, 9, 0), vec!["/dev/sdb", "/dev/sdc"]);

        // Cyclic slave graph: dm-0 -> dm-1 -> dm-0 + sdb1 (must terminate cleanly and collect /dev/sdb)
        let dm0 = sys.join("devices/virtual/block/dm-0");
        let dm1 = sys.join("devices/virtual/block/dm-1");
        std::fs::create_dir_all(dm0.join("slaves")).unwrap();
        std::fs::create_dir_all(dm1.join("slaves")).unwrap();
        std::fs::write(dm0.join("dev"), "253:0\n").unwrap();
        std::fs::write(dm1.join("dev"), "253:1\n").unwrap();
        std::os::unix::fs::symlink(&dm1, dm0.join("slaves/dm-1")).unwrap();
        std::os::unix::fs::symlink(&dm0, dm1.join("slaves/dm-0")).unwrap();
        std::os::unix::fs::symlink(&sdb1, dm1.join("slaves/sdb1")).unwrap();
        std::os::unix::fs::symlink(&dm0, sys.join("dev/block/253:0")).unwrap();
        std::os::unix::fs::symlink(&dm1, sys.join("dev/block/253:1")).unwrap();
        assert_eq!(dev_to_parent_disks(sys, 253, 0), vec!["/dev/sdb"]);
    }

    #[test]
    fn whole_disk_mounts_holders_and_stable_identity_are_retained_and_checked() {
        let j = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","size":100000000000,"type":"disk","fstype":"ext4","mountpoint":"/mnt/rawdisk","model":"Blank SSD","serial":"SER-111","wwn":"0x5000000000000001","pttype":""},
          {"name":"sdb","path":"/dev/sdb","size":100000000000,"type":"disk","fstype":"crypto_LUKS","mountpoint":null,"model":"Blank SSD","serial":"SER-222","wwn":"0x5000000000000002","pttype":"",
           "children":[
             {"name":"cryptraw","path":"/dev/mapper/cryptraw","type":"crypt","fstype":"btrfs","mountpoint":null}
           ]},
          {"name":"sdc","path":"/dev/sdc","size":100000000000,"type":"disk","model":"Blank SSD","serial":"SER-333","wwn":"0x5000000000000003","pttype":"gpt",
           "children":[
             {"name":"sdc1","path":"/dev/sdc1","size":50000000000,"type":"part","fstype":"ext4","uuid":"u1","partuuid":"pu-1111","start":2048}
           ]}
        ]}"#;
        let (disks, _, _) = parse_lsblk_json(j).unwrap();
        assert_eq!(disks[0].mountpoint.as_deref(), Some("/mnt/rawdisk"));
        assert!(disks[0].active_holders.is_empty());
        assert_eq!(disks[0].serial, "SER-111");
        assert_eq!(disks[0].wwn, "0x5000000000000001");
        assert_eq!(disks[1].mountpoint, None);
        assert_eq!(disks[1].active_holders, vec!["/dev/mapper/cryptraw"]);
        assert_eq!(disks[2].partitions[0].partuuid, "pu-1111");
        assert_eq!(disks[2].partitions[0].start_sector, Some(2048));

        let planned = SystemProbe { disks: disks.clone(), ..Default::default() };
        let erase_c = crate::plan::TargetMode::EraseDisk { disk: "/dev/sdc".into() };
        assert!(verify_target_disk_unchanged(&planned, &planned, &erase_c).is_ok());

        // Identical size/model blank disk swapped (different WWN or serial) -> rejected!
        let mut swapped_wwn = planned.clone();
        swapped_wwn.disks[2].wwn = "0x5000000000009999".into();
        assert!(verify_target_disk_unchanged(&planned, &swapped_wwn, &erase_c).unwrap_err().contains("changed before install"));

        let mut swapped_serial = planned.clone();
        swapped_serial.disks[2].serial = "SER-999".into();
        assert!(verify_target_disk_unchanged(&planned, &swapped_serial, &erase_c).unwrap_err().contains("changed before install"));

        // Partition PARTUUID or start_sector changed -> rejected!
        let mut moved_start = planned.clone();
        moved_start.disks[2].partitions[0].start_sector = Some(4096);
        assert!(verify_target_disk_unchanged(&planned, &moved_start, &erase_c).unwrap_err().contains("changed before install"));

        let mut changed_partuuid = planned.clone();
        changed_partuuid.disks[2].partitions[0].partuuid = "pu-9999".into();
        assert!(verify_target_disk_unchanged(&planned, &changed_partuuid, &erase_c).unwrap_err().contains("changed before install"));

        // Whole-disk mount or holder appearing before erase -> rejected!
        let mut raw_mounted = planned.clone();
        raw_mounted.disks[2].mountpoint = Some("/mnt/whole".into());
        assert!(verify_target_disk_unchanged(&planned, &raw_mounted, &erase_c).unwrap_err().contains("mounted at /mnt/whole"));

        let mut raw_holder = planned.clone();
        raw_holder.disks[2].active_holders = vec!["/dev/mapper/cryptraw".into()];
        assert!(verify_target_disk_unchanged(&planned, &raw_holder, &erase_c).unwrap_err().contains("active device mapping(s)"));
    }
