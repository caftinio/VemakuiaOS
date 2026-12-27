// Tests moved from src/services/diskmgmt.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{fail, fake_pc, ok, refusals, snapshot, Bench, MockRunner, TempRoot, DISK, USB_STICK};

const FS: &str = "# table\nUUID=ROOT-1 / ext4 defaults 0 1\nUUID=swap-1 none swap sw 0 0\n";
const DIR: &str = "/mnt/thanksos-disks/stick";

/// The fake PC with a volume on the USB stick, the system's partitions and a layered one.
fn pc(tag: &str) -> TempRoot {
    let r = fake_pc(tag);
    r.write(FSTAB, FS);
    let stick = format!("{USB_STICK}/block/sdb");
    for (uuid, name, dev) in [
        ("ROOT-1", "nvme0n1p2", format!("{DISK}/nvme0n1p2")),
        ("ESP-1", "nvme0n1p1", format!("{DISK}/nvme0n1p1")),
        ("DATA-ON-SYSTEM", "nvme0n1p5", format!("{DISK}/nvme0n1p5")),
        ("Stick-1", "sdb1", format!("{stick}/sdb1")),
    ] {
        r.write(&format!("/sys{dev}/uevent"), "");
        r.link(&format!("/sys/class/block/{name}"), r.path(&format!("/sys{dev}")).to_str().unwrap());
        r.link(&format!("/dev/disk/by-uuid/{uuid}"), &format!("../../{name}"));
    }
    r
}

fn bench(r: &TempRoot, run: Arc<MockRunner>) -> Bench {
    let mut d = DiskMgmt::new(r.config(), run);
    d.block_only = false;
    Bench::new(&r.config(), Arc::new(d))
}
fn quiet() -> Arc<MockRunner> {
    MockRunner::new(|_, _| ok(""))
}
fn base(b: &Bench, uuid: &str) -> String {
    b.json("GetFstabAutomount", &(uuid,))["base"].as_str().unwrap().to_string()
}

#[test]
fn a_data_volume_is_added_and_removed() {
    let (r, run) = (pc("dk-add"), quiet());
    let b = bench(&r, run.clone());
    let st = b.json("GetFstabAutomount", &("stick-1",));
    assert_eq!((&st["enabled"], &st["critical"], &st["tier"]), (&json!(false), &json!(false), &json!("data")));
    let v = b.json("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, "Stick-1")));
    assert_eq!((&v["changed"], &v["mountpoint"]), (&json!(true), &json!(DIR)));
    assert_eq!(r.read(FSTAB), format!("{FS}UUID=Stick-1  {DIR}  auto  {OPTIONS}  0  0\n"));
    assert!(r.path(DIR).is_dir());
    assert_eq!(r.read(v["backup"].as_str().unwrap()), FS);
    assert_eq!(fs::metadata(r.path(FSTAB_BACKUPS)).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(run.lines()[0].starts_with("Findmnt --verify --tab-file ") && run.lines()[1] == "Systemctl daemon-reload");
    // The same again changes nothing.
    assert_eq!(b.json("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, "Stick-1")))["changed"], false);
    assert_eq!(b.json("GetFstabAutomount", &("stick-1",))["mountpoint"], DIR);
    b.json("SetFstabAutomount", &("stick-1", "", false, base(&b, "Stick-1")));
    assert_eq!(r.read(FSTAB), FS);
    assert!(!r.path(DIR).exists());
    assert!(!fs::read_dir(r.path("/etc")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("check")));
}

#[test]
fn system_disks_are_hard_blocked() {
    let r = pc("dk-system");
    r.write("/proc/1/mountinfo", "1 0 259:2 / / rw - ext4 /dev/nvme0n1p2 rw\n2 1 259:1 / /boot/efi rw - vfat /dev/nvme0n1p1 rw\n");
    r.link("/sys/dev/block/259:1", r.path(&format!("/sys{DISK}/nvme0n1p1")).to_str().unwrap());
    r.write("/proc/swaps", "Filename Type Size Used Priority\n/dev/sdb1 partition 1 0 -2\n");
    let (before, run) = (snapshot(&r.path("/etc")), quiet());
    let b = bench(&r, run.clone());
    // The root, the ESP, a data partition beside them, the active swap, and swap known from fstab.
    for uuid in ["ROOT-1", "root-1", "ESP-1", "DATA-ON-SYSTEM", "Stick-1", "swap-1"] {
        assert_eq!(b.error("SetFstabAutomount", &(uuid, DIR, true, base(&b, uuid))), "Blocked", "{uuid}");
        assert_eq!(b.json("GetFstabAutomount", &(uuid,))["critical"], true, "{uuid}");
    }
    for uuid in ["ROOT-1", "ESP-1", "Stick-1"] {
        assert_eq!(b.error("SetFstabAutomount", &(uuid, "", false, base(&b, uuid))), "Blocked", "{uuid}");
    }
    assert!(run.lines().is_empty());
    assert_eq!(before, snapshot(&r.path("/etc")));
}

#[test]
fn an_encrypted_system_drive_is_followed_to_its_disk() {
    let r = pc("dk-luks");
    r.use_mapper_root();
    r.link("/sys/class/block/dm-0", r.path("/sys/devices/virtual/block/dm-0").to_str().unwrap());
    r.link("/dev/disk/by-uuid/INNER", "../../dm-0");
    let b = bench(&r, quiet());
    for uuid in ["INNER", "DATA-ON-SYSTEM"] {
        assert_eq!(b.error("SetFstabAutomount", &(uuid, DIR, true, "")), "Blocked", "{uuid}");
    }
    assert_eq!(b.json("GetFstabAutomount", &("Stick-1",))["tier"], "data");
}

#[test]
fn what_cannot_be_told_is_blocked() {
    let r = pc("dk-unknown");
    r.write("/proc/1/mountinfo", "1 0 0:30 / / rw - overlay overlay rw\n");
    assert_eq!(bench(&r, quiet()).error("SetFstabAutomount", &("Stick-1", DIR, true, "")), "Blocked");
    let r = pc("dk-nouuid");
    fs::remove_dir_all(r.path("/dev/disk")).unwrap();
    assert_eq!(bench(&r, quiet()).error("SetFstabAutomount", &("Stick-1", DIR, true, "")), "Blocked");
    // A drive that is not connected cannot be newly added (its tier cannot be verified),
    // though an existing stale automount line can still be removed.
    let r = pc("dk-absent");
    let b = bench(&r, quiet());
    assert_eq!(b.error("SetFstabAutomount", &("GONE-1", DIR, true, base(&b, ""))), "Blocked");
    r.write(FSTAB, &format!("{FS}UUID=GONE-1  {DIR}  auto  {OPTIONS}  0  0\n"));
    assert_eq!(b.json("SetFstabAutomount", &("GONE-1", "", false, base(&b, "GONE-1")))["changed"], true);

    // Critical fstab entries specified by PARTUUID=, LABEL=, quoted UUID, or /dev/disk/by-* are matched and blocked.
    for (line, link) in [
        ("PARTUUID=\"PART-STICK\" /var ext4 defaults 0 2\n", Some("/dev/disk/by-partuuid/PART-STICK")),
        ("LABEL=\"MySys\" /opt ext4 defaults 0 2\n", Some("/dev/disk/by-label/MySys")),
        ("/dev/sdb1 /srv ext4 defaults 0 2\n", None),
        ("/dev/disk/by-uuid/Stick-1 /efi vfat defaults 0 2\n", None),
    ] {
        let r = pc("dk-spec");
        if let Some(l) = link {
            r.link(l, "../../sdb1");
        }
        r.write(FSTAB, &format!("{FS}{line}"));
        let b = bench(&r, quiet());
        assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, "Stick-1"))), "Blocked", "{line}");
        assert_eq!(b.json("GetFstabAutomount", &("Stick-1",))["critical"], true, "{line}");
    }
}

#[test]
fn another_bootable_drive_is_named_so() {
    let r = pc("dk-boot");
    r.write(&format!("/sys{USB_STICK}/block/sdb/sdb1/dev"), "8:17\n");
    r.write("/run/udev/data/b8:17", &format!("E:ID_PART_ENTRY_TYPE={ESP}\n"));
    let b = bench(&r, quiet());
    assert_eq!(b.json("GetFstabAutomount", &("Stick-1",))["tier"], "bootable");
    assert_eq!(b.json("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, "")))["changed"], true);
}

#[test]
fn bad_names_links_and_stale_files_change_nothing() {
    let (r, run) = (pc("dk-bad"), quiet());
    let b = bench(&r, run.clone());
    let now = base(&b, "");
    for (uuid, dir) in [
        ("", DIR), ("-x", DIR), ("a b", DIR), ("a\n/ x", DIR), ("--", DIR), ("Stick-1", "/mnt/thanksos-disks"),
        ("Stick-1", "/mnt/thanksos-disks/"), ("Stick-1", "/mnt/thanksos-disks/../x"), ("Stick-1", "/mnt/thanksos-disks/a/b"),
        ("Stick-1", "/home"), ("Stick-1", "/mnt/thanksos-disks/a b"), ("Stick-1", "/mnt/thanksos-disks/a#"),
    ] {
        assert_eq!(b.error("SetFstabAutomount", &(uuid, dir, true, now.as_str())), "Invalid", "{uuid:?} {dir:?}");
    }
    assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, "old")), "Changed");
    r.link("/mnt/thanksos-disks", r.path("/home").to_str().unwrap());
    assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, now.as_str())), "Invalid");
    fs::remove_file(r.path("/mnt/thanksos-disks")).unwrap();
    r.write(&format!("{DIR}/file"), "x");
    assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, now.as_str())), "Invalid");
    // The table itself is a link.
    fs::rename(r.path(FSTAB), r.path("/etc/other")).unwrap();
    r.link(FSTAB, r.path("/etc/other").to_str().unwrap());
    assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, now.as_str())), "Invalid");
    assert_eq!(r.read("/etc/other"), FS);
    assert!(run.lines().is_empty());
}

#[test]
fn a_table_that_fails_its_check_or_the_reload_comes_back() {
    for broken in [Tool::Findmnt, Tool::Systemctl] {
        let r = pc("dk-undo");
        let b = bench(&r, MockRunner::new(move |t, _| if t == broken { fail("[E] no") } else { ok("") }));
        assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, ""))), "Failed");
        assert_eq!(r.read(FSTAB), FS);
        assert!(!r.path(DIR).exists(), "{broken:?}");
    }
    assert!(verify_text("UUID=a /x ext4\nUUID=b /x ext4\n").is_err());
    assert!(verify_text("one\n").is_err() && verify_text("a /b c d 0 10\n").is_err() && verify_text(FS).is_ok());
    // Trailing `#` comments and multi-digit dump frequencies are valid fstab syntax.
    assert!(verify_text("UUID=a /mnt/data ext4 defaults 14 2 # backup volume\n").is_ok());
    // PARTUUID= automount line is matched consistently across GetFstabAutomount and SetFstabAutomount.
    let r = pc("dk-partuuid");
    r.link("/dev/disk/by-partuuid/PART-STICK", "../../sdb1");
    r.write(FSTAB, &format!("{FS}PARTUUID=PART-STICK  {DIR}  auto  {OPTIONS}  0  0 # comment\n"));
    let b = bench(&r, quiet());
    assert_eq!(b.json("GetFstabAutomount", &("Stick-1",))["enabled"], true);
    let del = b.json("SetFstabAutomount", &("Stick-1", "", false, base(&b, "Stick-1")));
    assert_eq!(del["changed"], true);
    assert_eq!(r.read(FSTAB), FS);
    // Custom PARTUUID= mount prevents duplicate UUID= automount entry.
    r.write(FSTAB, &format!("{FS}PARTUUID=PART-STICK /media/custom ext4 defaults 0 2\n"));
    assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, base(&b, "Stick-1"))), "Invalid");
}

#[test]
fn driver_line_is_edited_in_place() {
    let r = pc("dk-driver");
    let b = bench(&r, quiet());
    let get = || b.json("GetNtfsDriver", &());
    assert_eq!((&get()["driver"], &get()["exists"]), (&json!("ntfs3"), &json!(false)));
    assert_eq!(b.json("SetNtfsDriver", &("ntfs-3g", ""))["changed"], true);
    assert_eq!((&get()["driver"], &get()["line"]), (&json!("ntfs-3g"), &json!("ntfs_drivers=ntfs,ntfs3")));
    assert_eq!(b.error("SetNtfsDriver", &("ntfs3", "")), "Changed");
    let v = b.json("SetNtfsDriver", &("ntfs3", get()["base"].as_str().unwrap()));
    assert_eq!(v["removed"], true);
    assert!(!r.path(MOUNT_OPTIONS).exists() && r.read(v["backup"].as_str().unwrap()).contains("ntfs,ntfs3"));
    // A file of the user keeps everything else.
    let own = "[defaults]\na=1\n# ntfs_drivers=x\n\n[/dev/x]\nntfs_drivers=ntfs3\n";
    r.write(MOUNT_OPTIONS, own);
    b.json("SetNtfsDriver", &("ntfs-3g", get()["base"].as_str().unwrap()));
    assert_eq!(r.read(MOUNT_OPTIONS), "[defaults]\na=1\n# ntfs_drivers=x\nntfs_drivers=ntfs,ntfs3\n\n[/dev/x]\nntfs_drivers=ntfs3\n");
    assert_eq!(b.error("SetNtfsDriver", &("other", "")), "Invalid");
}

#[test]
fn only_disk_devices_are_probed() {
    let r = pc("dk-probe");
    r.write("/dev/sdb1", "");
    fs::write(r.path("/dev/sdb1"), ntfs::tests::image(0, 0xFFFF, Some(b"hibr"))).unwrap();
    r.write("/secret", "x");
    r.link("/dev/mapper/out", r.path("/secret").to_str().unwrap());
    let b = bench(&r, quiet());
    let v = b.json("ProbeNtfs", &("/dev/sdb1",));
    assert_eq!((&v["state"], &v["device"]), (&json!("hibernated"), &json!("/dev/sdb1")));
    for no in ["", "/dev/", "/dev/mem", "/dev/../etc/shadow", "/etc/shadow", "sda", "/dev/sda/../mem", "/dev/mapper/..", "/dev/mapper/out", "/dev/sdz9"] {
        assert_eq!(b.error("ProbeNtfs", &(no,)), "Invalid", "{no}");
    }
    // As root sees it: a plain file is not a disk.
    let b = Bench::new(&r.config(), Arc::new(DiskMgmt::new(r.config(), quiet())));
    assert_eq!(b.error("ProbeNtfs", &("/dev/sdb1",)), "Invalid");
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let (r, run) = (pc("dk-deny"), quiet());
        let now = sha256_hex(FS.as_bytes());
        let b = Bench::with(&r.config(), Arc::new(DiskMgmt::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("SetFstabAutomount", &("Stick-1", DIR, true, now.as_str())), kind);
        assert_eq!(b.error("SetNtfsDriver", &("ntfs-3g", "")), kind);
        assert_eq!(r.read(FSTAB), FS);
        assert!(run.lines().is_empty() && !r.path(MOUNT_OPTIONS).exists() && !r.path(DIR).exists());
    }
}
