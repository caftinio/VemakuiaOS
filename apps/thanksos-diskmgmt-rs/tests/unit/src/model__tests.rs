// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn locked_luks_and_crypttab_and_quoted_fstab_tiers() {
    let dir = env::temp_dir().join(format!("thanksos-diskmgmt-luks-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let fstab = dir.join("fstab");
    let crypttab = dir.join("crypttab");
    fs::write(
        &fstab,
        "UUID=\"QUOTED-EFI\" /efi vfat defaults 0 2\n\
         /dev/disk/by-uuid/BYUUID-VAR /var ext4 defaults 0 2\n",
    )
    .unwrap();
    fs::write(&crypttab, "cryptroot UUID=\"LUKS-SYS-1\" none luks,discard\n").unwrap();

    let src = Source {
        lsblk_cmd: None,
        udisksctl: "true".into(),
        smart_attrs_dir: None,
        swaps_path: PathBuf::from("/nonexistent"),
        explorer_cfg: PathBuf::from("/nonexistent"),
        protected_path: PathBuf::from("/nonexistent"),
        keep_path: PathBuf::from("/nonexistent"),
        root_prefix: String::new(),
        restart_script: PathBuf::new(),
        proc_dir: PathBuf::from("/nonexistent"),
        efivars_dir: PathBuf::from("/nonexistent"),
        fstab_path: fstab,
        user: "testuser".into(),
    };

    let nodes = vec![
        json!({
            "name": "sda", "kname": "sda", "path": "/dev/sda", "type": "disk",
            "size": 500 * GIB, "pttype": "gpt", "log-sec": 512,
            "children": [
                {
                    "name": "sda1", "kname": "sda1", "path": "/dev/sda1", "type": "part",
                    "size": 100 * GIB, "fstype": "crypto_LUKS", "uuid": "LUKS-SYS-1",
                    "mountpoints": [], "start": 2048, "log-sec": 512
                }
            ]
        }),
        json!({
            "name": "sdb", "kname": "sdb", "path": "/dev/sdb", "type": "disk",
            "size": 500 * GIB, "pttype": "gpt", "log-sec": 512,
            "children": [
                {
                    "name": "sdb1", "kname": "sdb1", "path": "/dev/sdb1", "type": "part",
                    "size": 100 * GIB, "fstype": "crypto_LUKS", "uuid": "LUKS-DATA-2",
                    "mountpoints": [], "start": 2048, "log-sec": 512
                }
            ]
        }),
        json!({
            "name": "sdc", "kname": "sdc", "path": "/dev/sdc", "type": "disk",
            "size": 500 * GIB, "pttype": "gpt", "log-sec": 512,
            "children": [
                {
                    "name": "sdc1", "kname": "sdc1", "path": "/dev/sdc1", "type": "part",
                    "size": 512 * MIB, "fstype": "vfat", "uuid": "QUOTED-EFI",
                    "mountpoints": [], "start": 2048, "log-sec": 512
                },
                {
                    "name": "sdc2", "kname": "sdc2", "path": "/dev/sdc2", "type": "part",
                    "size": 100 * GIB, "fstype": "ext4", "uuid": "BYUUID-VAR",
                    "mountpoints": [], "start": 1050624, "log-sec": 512
                }
            ]
        }),
    ];

    let layout = Layout::from_nodes(
        nodes,
        Vec::new(),
        HashMap::new(),
        HashSet::new(),
        Vec::new(),
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
        String::new(),
        UdisksDump::default(),
        false,
        &src,
    )
    .unwrap();
    let sda1 = layout.volumes.iter().find(|v| v.uuid == "LUKS-SYS-1").unwrap();
    assert_eq!(sda1.tier(), SafetyTier::A, "crypttab LUKS must be Tier A even when locked");
    assert!(sda1.refuse.contains("crypttab"));

    let sdb1 = layout.volumes.iter().find(|v| v.uuid == "LUKS-DATA-2").unwrap();
    assert_eq!(sdb1.tier(), SafetyTier::B, "other locked LUKS must be at least Tier B");
    assert!(!sdb1.danger.is_empty());

    let sdc1 = layout.volumes.iter().find(|v| v.uuid == "QUOTED-EFI").unwrap();
    assert_eq!(sdc1.tier(), SafetyTier::A, "quoted UUID in /etc/fstab must be Tier A");

    let sdc2 = layout.volumes.iter().find(|v| v.uuid == "BYUUID-VAR").unwrap();
    assert_eq!(sdc2.tier(), SafetyTier::A, "/dev/disk/by-uuid/ in /etc/fstab must be Tier A");

    let _ = fs::remove_dir_all(&dir);
}
