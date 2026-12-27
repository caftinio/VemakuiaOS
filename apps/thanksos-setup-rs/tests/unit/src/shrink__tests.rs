// Tests moved from src/shrink.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mk_part(path: &str, fstype: &str, size_gib: u64, used_gib: Option<u64>) -> PartInfo {
    PartInfo {
        path: path.into(),
        name: path.trim_start_matches("/dev/").into(),
        size_bytes: size_gib * GIB,
        fstype: fstype.into(),
        used_bytes: used_gib.map(|u| u * GIB),
        ..Default::default()
    }
}

#[test]
fn min_existing_uses_ten_percent_buffer_and_16_gib_floor() {
    // 5 GiB used -> 5.5 GiB -> clamped to 16 GiB floor
    assert_eq!(min_existing_bytes(5 * GIB), 16 * GIB);
    assert_eq!(min_existing_bytes(10 * GIB), 16 * GIB);
    // 20 GiB used -> 20 + 2 = 22 GiB (already MiB-aligned)
    assert_eq!(min_existing_bytes(20 * GIB), 22 * GIB);
    // non-MiB-aligned used rounds UP to MiB boundary above used + 10%
    let raw = 25 * GIB + 123_456;
    let min_ex = min_existing_bytes(raw);
    assert_eq!(min_ex % MIB, 0);
    assert!(min_ex >= raw + raw / 10);
}

#[test]
fn eligibility_rejects_small_full_mounted_esp_and_unsupported() {
    // Too small (< 40 GiB)
    assert!(!is_shrink_eligible(&mk_part("/dev/sda1", "ntfs", 39, Some(5))));
    // Insufficient free headroom (< 20 GiB free)
    assert!(!is_shrink_eligible(&mk_part("/dev/sda1", "ntfs", 40, Some(21))));
    // 40 GiB with 20 GiB used: +10% buffer = 22 GiB min existing -> only 18 GiB left (< 20 GiB)
    assert!(!is_shrink_eligible(&mk_part("/dev/sda1", "ntfs", 40, Some(20))));
    // 40 GiB with 15 GiB used: 16.5 GiB min existing -> 23.5 GiB left -> eligible!
    assert!(is_shrink_eligible(&mk_part("/dev/sda1", "ntfs", 40, Some(15))));
    // Unknown used bytes
    assert!(!is_shrink_eligible(&mk_part("/dev/sda1", "ext4", 100, None)));
    // Unsupported filesystem (btrfs / exfat)
    assert!(!is_shrink_eligible(&mk_part("/dev/sda1", "btrfs", 100, Some(10))));
    // Mounted partition
    let mut mounted = mk_part("/dev/sda1", "ext4", 100, Some(10));
    mounted.mountpoint = Some("/mnt/data".into());
    assert!(!is_shrink_eligible(&mounted));
    // ESP
    let mut esp = mk_part("/dev/sda1", "vfat", 100, Some(1));
    esp.is_esp = true;
    assert!(!is_shrink_eligible(&esp));
}

#[test]
fn shrink_plan_ntfs_and_ext4_commands_and_mib_alignment() {
    // Non-MiB-aligned raw size (500_000_000_000 bytes) still yields exact MiB-aligned plan
    let mut ntfs = mk_part("/dev/nvme0n1p3", "ntfs", 0, Some(150));
    ntfs.size_bytes = 500_000_000_000;
    let sp = shrink_plan(&ntfs, 100 * GIB + 777).unwrap();
    assert_eq!(sp.fs_type, ShrinkFs::Ntfs);
    assert_eq!(sp.new_existing_bytes % MIB, 0);
    assert_eq!(sp.thanksos_alloc_bytes, 100 * GIB);
    assert_eq!(sp.thanksos_alloc_bytes % MIB, 0);
    assert!(sp.new_existing_bytes + sp.thanksos_alloc_bytes <= ntfs.size_bytes);
    assert!(sp.resize_cmd_preview.iter().any(|c| c.contains("ntfsresize") && c.contains("/dev/nvme0n1p3")));
    assert!(sp.resize_cmd_preview.iter().any(|c| c.contains("sfdisk --no-reread /dev/nvme0n1")));

    let ext4 = mk_part("/dev/sda2", "ext4", 200, Some(40));
    let sp_ext = shrink_plan(&ext4, 80 * GIB).unwrap();
    assert_eq!(sp_ext.fs_type, ShrinkFs::Ext4);
    assert_eq!(sp_ext.new_existing_bytes, 120 * GIB);
    assert_eq!(sp_ext.thanksos_alloc_bytes, 80 * GIB);
    assert!(sp_ext.resize_cmd_preview.iter().any(|c| c.contains("e2fsck -f")));
    assert!(sp_ext.resize_cmd_preview.iter().any(|c| c.contains("resize2fs /dev/sda2")));
    assert!(sp_ext.resize_cmd_preview.iter().any(|c| c.contains("sfdisk --no-reread /dev/sda")));
}

#[test]
fn shrink_plan_strictly_rejects_out_of_bounds() {
    let p = mk_part("/dev/nvme0n1p3", "ntfs", 100, Some(50));
    // min_existing = 55 GiB, max_thanksos = 45 GiB, min_thanksos = 20 GiB
    assert!(shrink_plan(&p, 19 * GIB).is_err(), "< 20 GiB for THANKSOS rejected");
    assert!(shrink_plan(&p, 20 * GIB - 1).is_err(), "< 20 GiB after align rejected");
    assert!(shrink_plan(&p, 46 * GIB).is_err(), "shrinking existing below used+10% rejected");
    assert!(shrink_plan(&p, 20 * GIB).is_ok());
    assert!(shrink_plan(&p, 45 * GIB).is_ok());
    // Exact bounds mismatch
    assert!(shrink_plan_exact(&p, 55 * GIB + 1, 44 * GIB).is_err(), "unaligned rejected");
    assert!(shrink_plan_exact(&p, 60 * GIB, 41 * GIB).is_err(), "sum > size rejected");
}

#[test]
fn bounds_presets_and_clamping() {
    let p = mk_part("/dev/nvme0n1p3", "ntfs", 500, Some(100));
    let b = shrink_bounds(&p).unwrap();
    assert_eq!(b.min_existing_bytes, 110 * GIB);
    assert_eq!(b.min_thanksos_bytes, 20 * GIB);
    assert_eq!(b.max_thanksos_bytes, 390 * GIB);
    assert_eq!(b.preset_thanksos(ShrinkPreset::CompactThanksOS), 20 * GIB);
    assert_eq!(b.preset_thanksos(ShrinkPreset::MaxThanksOS), 390 * GIB);
    assert_eq!(b.preset_thanksos(ShrinkPreset::Balanced), 205 * GIB);
    assert_eq!(b.clamp_thanksos(5 * GIB), 20 * GIB);
    assert_eq!(b.clamp_thanksos(490 * GIB), 390 * GIB);
    assert_eq!(b.existing_for_thanksos(205 * GIB), 295 * GIB);
}

#[test]
fn next_unused_part_num_finds_lowest_gap() {
    let d = DiskInfo {
        path: "/dev/nvme0n1".into(),
        partitions: vec![
            mk_part("/dev/nvme0n1p1", "vfat", 1, None),
            mk_part("/dev/nvme0n1p3", "ntfs", 100, None),
            mk_part("/dev/nvme0n1p4", "ext4", 50, None),
        ],
        ..Default::default()
    };
    assert_eq!(next_unused_part_num(&d), 2);
    let d2 = DiskInfo {
        path: "/dev/sda".into(),
        partitions: vec![
            mk_part("/dev/sda1", "vfat", 1, None),
            mk_part("/dev/sda2", "ntfs", 100, None),
        ],
        ..Default::default()
    };
    assert_eq!(next_unused_part_num(&d2), 3);
}

#[test]
fn mbr_shrink_eligibility_refuses_logical_and_full_four_primary() {
    let mk_dos = |parts: Vec<PartInfo>| DiskInfo {
        path: "/dev/sda".into(),
        pttype: "dos".into(),
        size_bytes: 500 * GIB,
        partitions: parts,
        ..Default::default()
    };

    // 4 primary partitions, no extended -> refuse
    let p1 = mk_part("/dev/sda1", "ntfs", 200, Some(50));
    let p2 = mk_part("/dev/sda2", "ext4", 50, Some(10));
    let p3 = mk_part("/dev/sda3", "ext4", 50, Some(10));
    let p4 = mk_part("/dev/sda4", "ext4", 50, Some(10));
    let full4 = mk_dos(vec![p1.clone(), p2.clone(), p3.clone(), p4.clone()]);
    assert!(check_mbr_shrink_eligibility(&full4, &p1, 40 * GIB).unwrap_err().contains("4 primary"));

    // 3 primaries + extended (even with free space inside extended) + logical p5 ->
    // refuse both p1 (all 4 primary slots used, aligned with compute_shrink_sfdisk_geom) and p5 (logical)
    let mut ext_with_free = mk_part("/dev/sda4", "", 150, None);
    ext_with_free.parttype = "0x0f".into();
    let p5 = mk_part("/dev/sda5", "ntfs", 50, Some(10));
    let four_with_ext = mk_dos(vec![p1.clone(), p2.clone(), p3.clone(), ext_with_free, p5.clone()]);
    assert!(check_mbr_shrink_eligibility(&four_with_ext, &p1, 40 * GIB).unwrap_err().contains("4 primary"));
    assert!(check_mbr_shrink_eligibility(&four_with_ext, &p5, 20 * GIB).unwrap_err().contains("logical partition"));

    // 3 primaries + extended with kernel 1024B marker -> refuse
    let mut ext_k = mk_part("/dev/sda4", "", 0, None);
    ext_k.size_bytes = 1024;
    ext_k.parttype = "0x5".into();
    let kern_ext = mk_dos(vec![p1.clone(), p2.clone(), p3.clone(), ext_k, mk_part("/dev/sda5", "ntfs", 20, Some(5))]);
    assert!(check_mbr_shrink_eligibility(&kern_ext, &p1, 40 * GIB).is_err());

    // 3 primaries with free slot 4 -> allowed
    let three = mk_dos(vec![p1.clone(), p2, p3]);
    assert!(check_mbr_shrink_eligibility(&three, &p1, 40 * GIB).is_ok());

    // GPT always skips MBR rules
    let mut gpt4 = full4;
    gpt4.pttype = "gpt".into();
    assert!(check_mbr_shrink_eligibility(&gpt4, &p1, 40 * GIB).is_ok());
}

#[test]
fn sfdisk_geom_alignment_slack_and_noact_script() {
    let j = r#"{
        "partitiontable": {
            "label": "gpt",
            "firstlba": 2048,
            "lastlba": 209715166,
            "sectorsize": 512,
            "partitions": [
                {"node": "/dev/nvme0n1p1", "start": 2048, "size": 1048576, "type": "C12A7328-F81F-11D2-BA4B-00A0C93EC93B"},
                {"node": "/dev/nvme0n1p2", "start": 1050625, "size": 104857600, "type": "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"}
            ]
        }
    }"#;
    let t = parse_sfdisk_json(j).unwrap();
    // Unaligned p2 (start=1050625, 50 GiB): requesting 30 GiB + 20 GiB leaves only 20479 MiB
    // after rounding up to 1 MiB, so compute_shrink_sfdisk_geom MUST reject instead of silently
    // shrinking below requested/minimum size.
    assert!(compute_shrink_sfdisk_geom(&t, "/dev/nvme0n1p2", 30 * GIB, 20 * GIB).is_err());

    // When planned with start_sector accounted for, shrink_plan reserves the 1 MiB alignment
    // padding (30 GiB - 1 MiB existing + full 20 GiB ThanksOS), and compute_shrink_sfdisk_geom
    // produces the exact full 20 GiB!
    let mut p2 = mk_part("/dev/nvme0n1p2", "ntfs", 50, Some(10));
    p2.start_sector = Some(1_050_625);
    let sp = shrink_plan(&p2, 20 * GIB).unwrap();
    assert_eq!(sp.new_existing_bytes, 30 * GIB - MIB);
    assert_eq!(sp.thanksos_alloc_bytes, 20 * GIB);
    let g = compute_shrink_sfdisk_geom(&t, "/dev/nvme0n1p2", sp.new_existing_bytes, sp.thanksos_alloc_bytes).unwrap();
    assert_eq!(g.new_start_sector % 2048, 0);
    assert!(g.new_start_sector >= 1_050_625 + g.new_existing_sectors);
    assert_eq!(g.create_mib, 20 * 1024);
    assert_eq!(g.create_sectors, g.create_mib * 2048);

    let dump = "label: gpt\n\n/dev/nvme0n1p1 : start= 2048, size= 1048576, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EFI\"\n/dev/nvme0n1p2 : start= 1050625, size= 104857600, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name=\"size=99, Win\"\n";
    let script = build_sfdisk_noact_script(dump, "/dev/nvme0n1p2", &g).unwrap();
    assert!(script.contains(&format!("size={}, type=EBD0A0A2", g.new_existing_sectors)));
    assert!(script.contains("name=\"size=99, Win\""));
    assert!(script.contains(&format!("start={}, size={}, type={}, name=\"ThanksOS\"", g.new_start_sector, g.create_sectors, LINUX_PARTTYPE.to_ascii_uppercase())));

    // Verify MBR "All partitions used" rejection
    assert!(verify_sfdisk_noact_output("All partitions used.\n", 4).is_err());
    assert!(verify_sfdisk_noact_output("/dev/sda1: Created a new partition 1\n/dev/sda2: Created a new partition 2\n/dev/sda3: Created a new partition 3\n", 2).is_ok());

    // Verify find_new_sfdisk_partition requires exact geometry & number match (no blind fallback)
    let mut t_wrong_start = t.clone();
    t_wrong_start.partitions.push(SfdiskPart {
        node: "/dev/nvme0n1p3".into(),
        start: g.new_start_sector + 2048,
        size: g.create_sectors,
        parttype: LINUX_PARTTYPE.to_string(),
    });
    assert_eq!(find_new_sfdisk_partition(&t, &t_wrong_start, g.new_start_sector, g.create_sectors, Some(3)), None);

    let mut t_wrong_size = t.clone();
    t_wrong_size.partitions.push(SfdiskPart {
        node: "/dev/nvme0n1p3".into(),
        start: g.new_start_sector,
        size: g.create_sectors - 2048,
        parttype: LINUX_PARTTYPE.to_string(),
    });
    assert_eq!(find_new_sfdisk_partition(&t, &t_wrong_size, g.new_start_sector, g.create_sectors, Some(3)), None);

    let mut t_after = t.clone();
    t_after.partitions.push(SfdiskPart {
        node: "/dev/nvme0n1p3".into(),
        start: g.new_start_sector,
        size: g.create_sectors,
        parttype: LINUX_PARTTYPE.to_string(),
    });
    assert_eq!(find_new_sfdisk_partition(&t, &t_after, g.new_start_sector, g.create_sectors, Some(4)), None);
    assert_eq!(
        find_new_sfdisk_partition(&t, &t_after, g.new_start_sector, g.create_sectors, Some(3)).as_deref(),
        Some("/dev/nvme0n1p3")
    );
}
