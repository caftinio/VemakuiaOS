// Tests moved from src/plan.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::probe::parse_lsblk_json;
use crate::probe::tests::{LSBLK_ARENA, LSBLK_INSTALLED};

pub fn live_probe() -> SystemProbe {
    let (disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_ARENA).unwrap();
    SystemProbe {
        uefi: true,
        squashfs_path: Some("/cdrom/casper/filesystem.squashfs".into()),
        squashfs_bytes: 3 * GIB,
        squashfs_unpacked_bytes: 9 * GIB,
        disks,
        live_disk,
        active_root_disk,
        gpu_vendor: "amd".into(),
        ram_gb: 16.0,
        screen_res: Some((1920, 1080)),
        safe_graphics: false,
        online: false,
    }
}

pub fn plan(mode: TargetMode) -> InstallPlan {
    InstallPlan {
        mode,
        account: AccountConfig {
            full_name: "Anna Smith".into(),
            username: "anna".into(),
            password: "secret pass".into(),
            hostname: "anna-pc".into(),
            autologin: false,
        },
        region: RegionConfig {
            locale: "uk_UA.UTF-8".into(),
            timezone: "Europe/Kyiv".into(),
            kb_layout: "us".into(),
            kb_extra: Some("ua".into()),
            kb_switch: default_kb_switch(),
        },
        locale_code: "en".into(),
        install_lang_extras: false,
        uefi: true,
        squashfs_path: "/cdrom/casper/filesystem.squashfs".into(),
        root_fs: RootFs::Btrfs,
        continue_on_shared_esp: true,
        oobe: OobeConfig::default(),
        encrypt_luks2: false,
        luks_passphrase: String::new(),
        reboot: false,
    }
}

fn errs(p: &InstallPlan, probe: &SystemProbe) -> Vec<String> {
    validate_plan(p, probe).expect_err("plan should be refused")
}

fn has(errs: &[String], needle: &str) -> bool {
    errs.iter().any(|e| e.contains(needle))
}

#[test]
fn erase_disk_ok_summary() {
    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    let s = validate_plan(&p, &live_probe()).unwrap();
    assert!(s[0].destructive && s[0].detail.contains("/dev/sda1 (Linux file system)"));
    assert!(s[1].detail.contains("512 MiB EFI"));
    assert!(s.iter().any(|x| x.title == "Account" && x.detail.contains("anna-pc")));
    assert!(s.iter().any(|x| x.title == "Region" && x.detail.contains("us + ua")));
}

#[test]
fn refuses_live_disk() {
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sdb".into() }), &live_probe());
    assert!(has(&e, "live medium"), "{e:?}");
    let e = errs(
        &plan(TargetMode::ReplacePartition { root_part: "/dev/sdb1".into(), efi_part: Some("/dev/sdb2".into()) }),
        &live_probe(),
    );
    assert!(has(&e, "System partition /dev/sdb1 is on the live medium"));
    assert!(has(&e, "EFI partition /dev/sdb2 is on the live medium"));
}

#[test]
fn refuses_active_root_disk() {
    let (disks, live_disk, active_root_disk) = parse_lsblk_json(LSBLK_INSTALLED).unwrap();
    let probe = SystemProbe { uefi: true, disks, live_disk, active_root_disk, ..Default::default() };
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &probe);
    assert!(has(&e, "holds the running system"), "{e:?}");
    assert!(has(&e, "mounted at /boot/efi"));
    // the flag alone (no active_root_disk) also blocks
    let mut probe2 = probe.clone();
    probe2.active_root_disk = None;
    assert!(has(&errs(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &probe2), "running system"));
}

#[test]
fn refuses_tiny_disk_and_unknown_disk() {
    let (disks, _, active) = parse_lsblk_json(LSBLK_INSTALLED).unwrap();
    let probe = SystemProbe { uefi: true, disks, active_root_disk: active, ..Default::default() };
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/vda".into() }), &probe);
    assert!(has(&e, "at least 16.0 GiB"), "{e:?}");
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sdq".into() }), &probe);
    assert!(has(&e, "not found"));
}

#[test]
fn replace_partition_arena_ok() {
    let p = plan(TargetMode::ReplacePartition {
        root_part: "/dev/nvme0n1p4".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
    });
    let s = validate_plan(&p, &live_probe()).unwrap();
    assert!(s.iter().any(|x| x.title == "Format" && x.destructive && x.detail.contains("/dev/nvme0n1p4")));
    let efi = s.iter().find(|x| x.title == "EFI partition").unwrap();
    assert!(!efi.destructive && efi.detail.contains("not formatted"));
}

#[test]
fn replace_partition_blocks() {
    let pr = live_probe();
    // too small
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p5".into(), efi_part: Some("/dev/nvme0n1p1".into()) }), &pr);
    assert!(has(&e, "at least 15.0 GiB"), "{e:?}");
    // ESP as root
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p1".into(), efi_part: Some("/dev/nvme0n1p1".into()) }), &pr);
    assert!(has(&e, "is an EFI System Partition"));
    assert!(has(&e, "same as the system partition"));
    // UEFI without ESP
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p4".into(), efi_part: None }), &pr);
    assert!(has(&e, "UEFI needs an EFI System Partition"));
    // not an ESP
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p4".into(), efi_part: Some("/dev/nvme0n1p3".into()) }), &pr);
    assert!(has(&e, "not an EFI System Partition"));
    // mounted
    let mut pr2 = pr.clone();
    pr2.disks[2].partitions[3].mountpoint = Some("/media/x".into());
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p4".into(), efi_part: Some("/dev/nvme0n1p1".into()) }), &pr2);
    assert!(has(&e, "mounted at /media/x"));
    // unknown partition
    let e = errs(&plan(TargetMode::ReplacePartition { root_part: "/dev/nvme9n1p1".into(), efi_part: Some("/dev/nvme0n1p1".into()) }), &pr);
    assert!(has(&e, "not found"));
}

#[test]
fn bios_rules() {
    let mut pr = live_probe();
    pr.uefi = false;
    let mut p = plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p4".into(), efi_part: None });
    p.uefi = false;
    let e = errs(&p, &pr);
    assert!(has(&e, "no BIOS boot partition"), "{e:?}");
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.uefi = false;
    let s = validate_plan(&p, &pr).unwrap();
    assert!(s.iter().any(|x| x.detail.contains("New MBR")));
    assert!(s.iter().any(|x| x.detail.contains("GRUB (BIOS) on /dev/sda")));
    // firmware mode mismatch
    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    assert!(has(&errs(&p, &pr), "started in BIOS mode"));
}

#[test]
fn account_and_region_blocks() {
    let pr = live_probe();
    let base = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    for bad in ["root", "live", "thanksos", "Anna", "1anna", "an na", "", "a".repeat(33).as_str(), "anna$", "systemd-x"] {
        let mut p = base.clone();
        p.account.username = bad.into();
        assert!(has(&errs(&p, &pr), "User name"), "{bad:?} accepted");
    }
    for good in ["anna", "_svc", "a-b_c9", &"a".repeat(32)] {
        let mut p = base.clone();
        p.account.username = good.to_string();
        assert!(validate_plan(&p, &pr).is_ok(), "{good:?} refused");
    }
    for bad in ["", "-pc", "pc-", "my pc", "a.b", &"h".repeat(64), "ПК"] {
        let mut p = base.clone();
        p.account.hostname = bad.to_string();
        assert!(has(&errs(&p, &pr), "Computer name"), "{bad:?} accepted");
    }
    let mut p = base.clone();
    p.account.password.clear();
    assert!(has(&errs(&p, &pr), "password is empty"));
    let mut p = base.clone();
    p.account.password = "a\nb".into();
    assert!(has(&errs(&p, &pr), "line break"));
    let mut p = base.clone();
    p.account.full_name = "A:B".into();
    assert!(has(&errs(&p, &pr), "full name"));
    let mut p = base.clone();
    p.region.locale = "ru_RU.UTF-8".into();
    p.region.kb_extra = Some("ru".into());
    p.region.timezone = "../../x".into();
    let e = errs(&p, &pr);
    assert!(has(&e, "Language") && has(&e, "Keyboard") && has(&e, "Time zone"));
    let mut p = base.clone();
    p.squashfs_path = PathBuf::new();
    assert!(has(&errs(&p, &pr), "squashfs"));
    // Any existing file that is not a squashfs image is refused before a disk is touched.
    let mut p = base.clone();
    p.squashfs_path = "/etc/passwd".into();
    assert!(has(&errs(&p, &pr), "/etc/passwd is not a usable system image"));
    let mut p = base.clone();
    p.squashfs_path = "/nonexistent/other.squashfs".into();
    assert!(has(&errs(&p, &pr), "not found"));
    let mut p = base.clone();
    p.squashfs_path = "/".into();
    assert!(has(&errs(&p, &pr), "not a regular file"));
    let mut p = base.clone();
    p.squashfs_path = "relative.squashfs".into();
    assert!(has(&errs(&p, &pr), "absolute"));
}

#[test]
fn manual_mode() {
    let pr = live_probe();
    let m = |format_root, format_efi, home: Option<&str>, format_home| {
        plan(TargetMode::Manual {
            root_part: "/dev/nvme0n1p4".into(),
            format_root,
            efi_part: Some("/dev/nvme0n1p1".into()),
            format_efi,
            home_part: home.map(Into::into),
            format_home,
        })
    };
    let s = validate_plan(&m(true, true, Some("/dev/sda1"), false), &pr).unwrap();
    assert!(s.iter().any(|x| x.title == "EFI partition" && x.destructive));
    assert!(s.iter().any(|x| x.title == "Home partition" && !x.destructive && x.detail.contains("files kept")));
    assert!(has(&errs(&m(false, false, None, false), &pr), "must be formatted"), "unformatted / is refused");
    let e = errs(&m(true, false, Some("/dev/nvme0n1p3"), false), &pr);
    assert!(has(&e, "no Linux file system"), "{e:?}");
    let e = errs(&m(true, false, Some("/dev/nvme0n1p4"), true), &pr);
    assert!(has(&e, "also used"));
    let e = errs(&m(true, false, Some("/dev/sdb1"), true), &pr);
    assert!(has(&e, "live medium"));
}

#[test]
fn version1_plan_from_the_iso_test() {
    let j = r#"{"version": 1, "disk": "/dev/sda", "erase_disk": true, "filesystem": "ext4", "encryption": null,
        "swap": "none", "locale": "en_US.UTF-8", "keyboard": {"layout": "us,ua", "variant": ",winkeys"},
        "timezone": "Etc/UTC", "hostname": "testu-pc",
        "user": {"full_name": "Test User", "login": "testu", "password": "pw", "autologin": true}, "reboot": true}"#;
    let pr = live_probe();
    let p = InstallPlan::from_json_any(j, &pr).unwrap();
    assert_eq!(p.mode, TargetMode::EraseDisk { disk: "/dev/sda".into() });
    assert_eq!(p.root_fs, RootFs::Ext4);
    assert_eq!((p.region.kb_layout.as_str(), p.region.kb_extra.as_deref()), ("us", Some("ua(winkeys)")));
    assert_eq!(p.region.kb_switch, "ctrl_shift_release");
    assert_eq!((p.account.username.as_str(), p.account.hostname.as_str(), p.account.autologin), ("testu", "testu-pc", true));
    assert!(p.uefi && p.reboot);
    assert_eq!(p.squashfs_path, PathBuf::from("/cdrom/casper/filesystem.squashfs"));
    assert!(validate_plan(&p, &pr).is_ok(), "{:?}", validate_plan(&p, &pr));
    let mut bios = pr.clone();
    bios.uefi = false;
    assert!(!InstallPlan::from_json_any(j, &bios).unwrap().uefi, "UEFI or BIOS is what the computer has");
    // the native schema still goes through from_json_any
    let native = serde_json::to_string(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() })).unwrap();
    assert_eq!(InstallPlan::from_json_any(&native, &pr).unwrap(), plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }));
    let v2 = j.replace("\"version\": 1", "\"version\": 2");
    assert!(InstallPlan::from_json_any(&v2, &pr).unwrap_err().contains("version 2"));
}

#[test]
fn kb_switch_and_oobe_rules() {
    let pr = live_probe();
    let base = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    for ok in ["ctrl_shift_release", "alt_shift_release", "grp:win_space_toggle", "grp:caps_toggle", ""] {
        let mut p = base.clone();
        p.region.kb_switch = ok.into();
        assert!(validate_plan(&p, &pr).is_ok(), "{ok:?} refused");
    }
    for bad in ["grp:", "grp:x;y", "alt_shift_toggle", "GRP:caps"] {
        let mut p = base.clone();
        p.region.kb_switch = bad.into();
        assert!(has(&errs(&p, &pr), "Layout switch"), "{bad:?} accepted");
    }
    assert!(KB_SWITCHES.iter().all(|s| !s.0.contains("alt_shift_toggle")));
    let mut p = base.clone();
    p.oobe = OobeConfig { scale: Some(7.0), theme: "pink".into(), ui_style: "retro".into(), apply_live_display: true, monitors: vec![
        MonitorMode { output: "a b".into(), w: 0, h: 1, rate: 60.0, x: 0, y: 0, primary: true, mm_w: 0, mm_h: 0 },
    ] };
    let e = errs(&p, &pr);
    assert!(has(&e, "Display scale") && has(&e, "Theme") && has(&e, "Shell style") && has(&e, "Monitor"), "{e:?}");
    // old plans without kb_switch / oobe / reboot keep parsing
    let j = serde_json::to_value(&base).unwrap();
    let mut old = j.clone();
    old.as_object_mut().unwrap().remove("oobe");
    old.as_object_mut().unwrap().remove("reboot");
    old["region"].as_object_mut().unwrap().remove("kb_switch");
    let back = InstallPlan::from_json(&old.to_string()).unwrap();
    assert_eq!(back.region.kb_switch, "ctrl_shift_release");
    assert_eq!(back.oobe, OobeConfig::default());
    assert!(!back.reboot);
}

#[test]
fn plan_json_roundtrip_and_defaults() {
    let j = r#"{
      "mode": {"type": "replace_partition", "root_part": "/dev/nvme0n1p4", "efi_part": "/dev/nvme0n1p1"},
      "account": {"full_name": "", "username": "anna", "password": "x", "hostname": "anna-pc", "autologin": true},
      "region": {"locale": "en_US.UTF-8", "timezone": "UTC", "kb_layout": "us"},
      "uefi": true,
      "squashfs_path": "/cdrom/casper/filesystem.squashfs"
    }"#;
    let p = InstallPlan::from_json(j).unwrap();
    assert_eq!(p.root_fs, RootFs::Btrfs);
    assert!(p.continue_on_shared_esp);
    assert_eq!(p.region.kb_extra, None);
    let back = InstallPlan::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    assert!(!p.encrypt_luks2);
    assert!(p.luks_passphrase.is_empty());
    assert!(InstallPlan::from_json("{}").is_err());
    assert_eq!(boot_disk(&p).as_deref(), Some("/dev/nvme0n1"));
}

#[test]
fn shrink_and_install_along_validation() {
    let mut pr = live_probe();
    pr.disks[2].partitions[2].used_bytes = Some(150 * GIB);
    // Valid NTFS shrink (500 GiB -> 300 GiB existing + 200 GiB THANKSOS)
    let ok = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 300 * GIB,
        thanksos_alloc_bytes: 200 * GIB,
    });
    let steps = validate_plan(&ok, &pr).unwrap();
    assert!(steps.iter().any(|s| s.title == "Shrink partition" && s.detail.contains("/dev/nvme0n1p3")));
    assert!(steps.iter().any(|s| s.title == "Create partition" && s.detail.contains("200.0 GiB")));
    assert!(steps.iter().any(|s| s.title == "EFI partition" && s.detail.contains("not formatted")));
    assert_eq!(boot_disk(&ok).as_deref(), Some("/dev/nvme0n1"));

    // Rejects shrinking below used + 10% (150 + 15 = 165 GiB)
    let too_tight = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 160 * GIB,
        thanksos_alloc_bytes: 340 * GIB,
    });
    assert!(has(&errs(&too_tight, &pr), "minimum safe size"));

    // Rejects < 20 GiB for ThanksOS
    let tiny_thanksos = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 481 * GIB,
        thanksos_alloc_bytes: 19 * GIB,
    });
    assert!(has(&errs(&tiny_thanksos, &pr), "at least 20.0 GiB"));

    // Rejects missing ESP on UEFI
    let no_esp = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: None,
        new_existing_bytes: 300 * GIB,
        thanksos_alloc_bytes: 200 * GIB,
    });
    assert!(has(&errs(&no_esp, &pr), "EFI System Partition"));

    // Rejects unknown used_bytes
    pr.disks[2].partitions[2].used_bytes = None;
    assert!(has(&errs(&ok, &pr), "Used space"));
}

#[test]
fn luks2_passphrase_strength_and_validation() {
    assert_eq!(passphrase_strength(""), PassphraseStrength::Weak);
    assert_eq!(passphrase_strength("Ab1!xyz"), PassphraseStrength::Weak);
    assert_eq!(passphrase_strength("aaaaaaaa"), PassphraseStrength::Weak);
    assert_eq!(passphrase_strength("abcd1234"), PassphraseStrength::Fair);
    assert_eq!(passphrase_strength("ThanksOS2026"), PassphraseStrength::Strong);
    assert_eq!(passphrase_strength("ThanksOS!Pass#2026$Xy"), PassphraseStrength::VeryStrong);
    assert_eq!(PassphraseStrength::VeryStrong.label(), "Very Strong");

    assert!(validate_luks_passphrase("short").is_err());
    assert!(validate_luks_passphrase("1234567").is_err());
    assert!(validate_luks_passphrase("valid\npass").is_err());
    assert!(validate_luks_passphrase("Пароль1234").unwrap_err().contains("ASCII"));
    assert!(validate_luks_passphrase("pass🔑1234").unwrap_err().contains("ASCII"));
    assert!(validate_luks_passphrase("pass\tword").unwrap_err().contains("ASCII"));
    assert!(validate_luks_passphrase("validpass").is_ok());
    assert!(validate_luks_passphrase("ThanksOS Pass!#2026").is_ok());

    let pr = live_probe();
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.encrypt_luks2 = true;
    p.luks_passphrase = "short".into();
    assert!(has(&errs(&p, &pr), "at least 8 characters"));

    p.luks_passphrase = "Пароль1234".into();
    assert!(has(&errs(&p, &pr), "ASCII"));

    p.luks_passphrase = "ThanksOSPass2026!".into();
    let steps = validate_plan(&p, &pr).unwrap();
    assert!(steps.iter().any(|s| s.title == "Partition" && s.detail.contains("1024 MiB ext4 /boot")));
    assert!(steps.iter().any(|s| s.title == "Encryption" && s.detail.contains("LUKS2") && s.detail.contains("1024 MiB ext4 /boot")));

    // BIOS + EraseDisk + LUKS2 also uses separate unencrypted 1024 MiB ext4 /boot
    let mut pr_bios = live_probe();
    pr_bios.uefi = false;
    let mut p_bios = p.clone();
    p_bios.uefi = false;
    let bios_steps = validate_plan(&p_bios, &pr_bios).unwrap();
    assert!(bios_steps.iter().any(|s| s.title == "Partition" && s.detail.contains("1024 MiB bootable ext4 /boot")));

    // Shrink, Replace, and Manual cannot encrypt (cannot safely create separate unencrypted /boot)
    let mut m = plan(TargetMode::Manual {
        root_part: "/dev/nvme0n1p4".into(),
        format_root: true,
        efi_part: Some("/dev/nvme0n1p1".into()),
        format_efi: false,
        home_part: None,
        format_home: false,
    });
    m.encrypt_luks2 = true;
    m.luks_passphrase = "ThanksOSPass2026!".into();
    assert!(has(&errs(&m, &pr), "Erase disk mode"));

    let mut rp = plan(TargetMode::ReplacePartition {
        root_part: "/dev/nvme0n1p4".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
    });
    rp.encrypt_luks2 = true;
    rp.luks_passphrase = "ThanksOSPass2026!".into();
    assert!(has(&errs(&rp, &pr), "Erase disk mode"));

    let mut pr_shrink = live_probe();
    pr_shrink.disks[2].partitions[2].used_bytes = Some(150 * GIB);
    let mut sh = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 300 * GIB,
        thanksos_alloc_bytes: 200 * GIB,
    });
    sh.encrypt_luks2 = true;
    sh.luks_passphrase = "ThanksOSPass2026!".into();
    assert!(has(&errs(&sh, &pr_shrink), "Erase disk mode"));
}

#[test]
fn mbr_4primary_and_logical_shrink_refused_in_validate_plan() {
    let mut pr = live_probe();
    pr.uefi = false;
    pr.disks[0] = DiskInfo {
        path: "/dev/sda".into(),
        pttype: "dos".into(),
        size_bytes: 500 * GIB,
        partitions: vec![
            PartInfo { path: "/dev/sda1".into(), size_bytes: 200 * GIB, fstype: "ntfs".into(), used_bytes: Some(50 * GIB), ..Default::default() },
            PartInfo { path: "/dev/sda2".into(), size_bytes: 50 * GIB, fstype: "ext4".into(), ..Default::default() },
            PartInfo { path: "/dev/sda3".into(), size_bytes: 50 * GIB, fstype: "ext4".into(), ..Default::default() },
            PartInfo { path: "/dev/sda4".into(), size_bytes: 50 * GIB, fstype: "ext4".into(), ..Default::default() },
        ],
        ..Default::default()
    };
    let mut p = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/sda1".into(),
        efi_part: None,
        new_existing_bytes: 120 * GIB,
        thanksos_alloc_bytes: 80 * GIB,
    });
    p.uefi = false;
    assert!(has(&errs(&p, &pr), "4 primary"));

    // Logical partition shrink on MBR refused
    pr.disks[0].partitions = vec![
        PartInfo { path: "/dev/sda1".into(), size_bytes: 50 * GIB, fstype: "ntfs".into(), ..Default::default() },
        PartInfo { path: "/dev/sda2".into(), size_bytes: 200 * GIB, parttype: "0x0f".into(), ..Default::default() },
        PartInfo { path: "/dev/sda5".into(), size_bytes: 200 * GIB, fstype: "ext4".into(), used_bytes: Some(40 * GIB), ..Default::default() },
    ];
    p.mode = TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/sda5".into(),
        efi_part: None,
        new_existing_bytes: 120 * GIB,
        thanksos_alloc_bytes: 80 * GIB,
    };
    assert!(has(&errs(&p, &pr), "logical partition"));
}

#[test]
fn version1_plan_supports_valid_luks2_passphrase() {
    let j = r#"{"version": 1, "disk": "/dev/sda", "erase_disk": true, "filesystem": "btrfs", "encryption": {"passphrase": "ThanksOS#Ascii2026"},
        "swap": "none", "locale": "uk_UA.UTF-8", "keyboard": {"layout": "us,ua", "variant": ","},
        "timezone": "Europe/Kyiv", "hostname": "thanksos-system",
        "user": {"full_name": "Anna", "login": "anna", "password": "pw", "autologin": false}, "reboot": false}"#;
    let pr = live_probe();
    let p = InstallPlan::from_json_any(j, &pr).unwrap();
    assert!(p.encrypt_luks2);
    assert_eq!(p.luks_passphrase, "ThanksOS#Ascii2026");
    assert!(validate_plan(&p, &pr).is_ok());

    let non_ascii = j.replace("ThanksOS#Ascii2026", "Пароль2026!");
    assert!(InstallPlan::from_json_any(&non_ascii, &pr).unwrap_err().contains("encryption"));
}

#[test]
fn locale_code_validation_accepts_50_and_rejects_russian() {
    let pr = live_probe();
    for meta in thanksos_common_rs::i18n::LOCALES {
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.locale_code = meta.code.into();
        p.region = crate::system::region_for_locale(meta.code).unwrap();
        assert!(validate_plan(&p, &pr).is_ok(), "50-lang plan refused for {}", meta.code);
    }
    for bad in ["ru", "ru-RU", "ru_RU.UTF-8", "ru_UA.UTF-8", "rus", "xx-NONE", ""] {
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.locale_code = bad.into();
        let e = errs(&p, &pr);
        assert!(has(&e, "Language code"), "{bad:?} should be refused: {e:?}");
    }
}

#[test]
fn install_lang_extras_summary_step_and_json_default() {
    let pr = live_probe();
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.locale_code = "ar".into();
    p.region = crate::system::region_for_locale("ar").unwrap();
    p.install_lang_extras = true;
    let steps = validate_plan(&p, &pr).unwrap();
    let ex = steps
        .iter()
        .find(|s| s.title == "Language extras")
        .expect("Language extras summary step");
    assert!(ex.detail.contains("fonts-noto-extra"), "{}", ex.detail);
    assert!(!ex.destructive);
}

#[test]
fn debug_redacts_passwords_and_passphrases() {
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.account.password = "SuperSecretAcct!".into();
    p.encrypt_luks2 = true;
    p.luks_passphrase = "TopSecretLuks2!".into();
    let dbg_plan = format!("{p:?}");
    assert!(!dbg_plan.contains("SuperSecretAcct!"), "{dbg_plan}");
    assert!(!dbg_plan.contains("TopSecretLuks2!"), "{dbg_plan}");
    assert!(dbg_plan.contains("[REDACTED]"), "{dbg_plan}");

    let v1_json = r#"{"version": 1, "disk": "/dev/sda", "erase_disk": true, "filesystem": "btrfs",
        "encryption": {"luks2": true, "passphrase": "V1SecretLuks!"},
        "swap": "none", "locale": "en_US.UTF-8", "keyboard": {"layout": "us", "variant": ""},
        "timezone": "Etc/UTC", "hostname": "testu-pc",
        "user": {"full_name": "Test", "login": "testu", "password": "V1UserSecret!", "autologin": false}}"#;
    let v1: PlanV1 = serde_json::from_str(v1_json).unwrap();
    let dbg_v1 = format!("{v1:?}");
    assert!(!dbg_v1.contains("V1SecretLuks!"), "{dbg_v1}");
    assert!(!dbg_v1.contains("V1UserSecret!"), "{dbg_v1}");
    assert!(dbg_v1.contains("[REDACTED]"), "{dbg_v1}");
}

#[test]
fn refuses_unmounted_active_dm_crypt_or_lvm_holders() {
    let mut pr = live_probe();
    pr.disks[0].partitions[0].active_holders = vec!["/dev/mapper/vg0-root".into()];
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &pr);
    assert!(has(&e, "active device mapping(s) (/dev/mapper/vg0-root)"), "{e:?}");

    let mut pr2 = live_probe();
    pr2.disks[2].partitions[3].active_holders = vec!["/dev/mapper/cryptroot".into()];
    let e2 = errs(
        &plan(TargetMode::ReplacePartition {
            root_part: "/dev/nvme0n1p4".into(),
            efi_part: Some("/dev/nvme0n1p1".into()),
        }),
        &pr2,
    );
    assert!(has(&e2, "active device mapping(s) (/dev/mapper/cryptroot)"), "{e2:?}");
}

#[test]
fn bios_erase_over_2tib_reports_gpt_with_bios_boot() {
    let mut pr = live_probe();
    pr.uefi = false;
    pr.disks[0].size_bytes = 4 * 1024 * GIB;
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.uefi = false;
    let s = validate_plan(&p, &pr).unwrap();
    assert!(s.iter().any(|x| x.title == "Partition" && x.detail.contains("New GPT (> 2 TiB disk): 1 MiB BIOS boot")));
}

#[test]
fn erase_disk_refuses_whole_disk_mount_and_holders() {
    let mut pr = live_probe();
    pr.disks[0].mountpoint = Some("/mnt/rawdata".into());
    let e = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &pr);
    assert!(has(&e, "/dev/sda is in use (mounted at /mnt/rawdata)"), "{e:?}");

    let mut pr2 = live_probe();
    pr2.disks[0].active_holders = vec!["/dev/mapper/cryptraw".into()];
    let e2 = errs(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &pr2);
    assert!(has(&e2, "/dev/sda is in use by active device mapping(s) (/dev/mapper/cryptraw)"), "{e2:?}");
}

#[test]
fn rejects_system_group_usernames_before_formatting() {
    let pr = live_probe();
    let base = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    for grp in [
        "autologin", "cdrom", "sudo", "adm", "audio", "video", "wheel",
        "plugdev", "netdev", "lpadmin", "docker", "users", "sambashare",
    ] {
        let mut p = base.clone();
        p.account.username = grp.into();
        assert!(has(&errs(&p, &pr), "reserved"), "group name {grp:?} should be rejected");
    }
}

#[test]
fn missing_locale_code_derives_from_region_locale() {
    let j = r#"{
      "mode": {"type": "erase_disk", "disk": "/dev/sda"},
      "account": {"full_name": "Olena", "username": "olena", "password": "pw", "hostname": "olena-pc", "autologin": false},
      "region": {"locale": "ar_SA.UTF-8", "timezone": "Asia/Riyadh", "kb_layout": "us", "kb_extra": "ara"},
      "uefi": true,
      "squashfs_path": "/cdrom/casper/filesystem.squashfs"
    }"#;
    let p = InstallPlan::from_json(j).unwrap();
    assert_eq!(p.locale_code, "ar");
    assert_eq!(crate::postinstall::target_posix_locale(&p), "ar_SA.UTF-8");

    let j_en = j.replace("ar_SA.UTF-8", "en_GB.UTF-8").replace("Asia/Riyadh", "Europe/London");
    let p_en = InstallPlan::from_json(&j_en).unwrap();
    assert_eq!(p_en.locale_code, "en");
    assert_eq!(crate::postinstall::target_posix_locale(&p_en), "en_GB.UTF-8");

    // Removed languages fall back to English, never to their old code.
    let j_uk = j.replace("ar_SA.UTF-8", "uk_UA.UTF-8");
    let p_uk = InstallPlan::from_json(&j_uk).unwrap();
    assert_eq!(p_uk.locale_code, "en");
}

#[test]
fn boot_mode_rule() {
    let mut pr = live_probe();
    for d in pr.disks.iter_mut() {
        for part in d.partitions.iter_mut() {
            part.os_hint = None;
        }
    }
    let erase = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    assert_eq!(boot_mode(&erase, &pr), BootMode::SdBoot, "own fresh 512 MiB ESP");
    let mut bios = erase.clone();
    bios.uefi = false;
    assert_eq!(boot_mode(&bios, &pr), BootMode::Bios);
    let shrink = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 300 * GIB,
        thanksos_alloc_bytes: 200 * GIB,
    });
    assert_eq!(boot_mode(&shrink, &pr), BootMode::GrubLean, "dual boot");
    let replace = plan(TargetMode::ReplacePartition { root_part: "/dev/sda2".into(), efi_part: Some("/dev/sda1".into()) });
    assert_eq!(boot_mode(&replace, &pr), BootMode::GrubLean, "kept (shared) ESP");
    // another system on a partition the plan keeps
    let full = live_probe();
    if other_os_present(&erase, &full) {
        assert_eq!(boot_mode(&erase, &full), BootMode::GrubLean);
    }
}

/// The summary names the boot loader the installer really puts on the disk: on the live ISO
/// (`install-step` does the boot steps) that is GRUB through shim, never systemd-boot.
#[test]
fn boot_loader_line_matches_what_gets_installed() {
    let mut pr = live_probe();
    for d in pr.disks.iter_mut() {
        for part in d.partitions.iter_mut() {
            part.os_hint = None;
        }
    }
    let erase = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    assert_eq!(boot_mode(&erase, &pr), BootMode::SdBoot);
    let fast = boot_loader_line(&erase, &pr, BootSetup::Fast);
    assert!(fast.starts_with("systemd-boot + unified kernel image"), "{fast}");
    let live = boot_loader_line(&erase, &pr, BootSetup::Grub);
    assert!(live.starts_with("GRUB (UEFI, Secure Boot through the signed shim)"), "{live}");
    assert!(!live.contains("systemd-boot") && !live.contains("unified kernel image"), "{live}");
    assert!(live.contains("firmware entry \"ThanksOS\""));
    let mut bios = erase.clone();
    bios.uefi = false;
    for setup in [BootSetup::Fast, BootSetup::Grub] {
        assert_eq!(boot_loader_line(&bios, &pr, setup), "GRUB (BIOS) on /dev/sda");
    }
    let shrink = plan(TargetMode::ShrinkAndInstallAlong {
        source_part: "/dev/nvme0n1p3".into(),
        efi_part: Some("/dev/nvme0n1p1".into()),
        new_existing_bytes: 300 * GIB,
        thanksos_alloc_bytes: 200 * GIB,
    });
    assert!(boot_loader_line(&shrink, &pr, BootSetup::Grub).contains("with the other systems in its menu"));
    // The summary itself uses the installer's own choice for this computer.
    let line = validate_plan(&erase, &pr).unwrap().into_iter().find(|s| s.title == "Boot loader").unwrap();
    assert_eq!(line.detail, boot_loader_line(&erase, &pr, BootSetup::detect()));
}
