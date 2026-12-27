// Tests moved from src/removable.rs (module `tests`). Compiled only in test builds.
use super::fixture::Machine;
use super::*;

const USB: &str = "pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/host6/target6:0:0/6:0:0:0";
const SATA: &str = "pci0000:00/0000:02:00.1/ata1/host0/target0:0:0/0:0:0:0";
const STICK: u64 = 60_063_744; // a "32 GB" stick

fn devs(m: &Machine) -> Vec<String> {
    scan_in(&m.0).into_iter().map(|d| d.dev_name).collect()
}

#[test]
fn test_usb_stick_is_found_with_name_capacity_and_mounts() {
    let m = Machine::new();
    m.disk(USB, "sde", true, STICK, &["sde1"]);
    m.mounts("/dev/sde1 /run/media/user/MY\\040STICK vfat rw 0 0\n");
    std::os::unix::fs::symlink("../../sde1", m.0.join("dev/disk/by-label/MY\\x20STICK")).unwrap();
    let d = scan_in(&m.0);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].title(), "Stick Co Ultra (32 GB)");
    assert_eq!(d[0].dev_path, "/dev/sde");
    assert_eq!(d[0].partitions[0].mount_points, ["/run/media/user/MY STICK"]);
    assert_eq!(d[0].places(), "MY STICK — /run/media/user/MY STICK");
    assert_eq!(d[0].to_json()["mounted"], true);
}

#[test]
fn test_internal_and_virtual_disks_are_rejected() {
    let m = Machine::new();
    // `removable` is set everywhere on purpose: the transport and name rules must hold alone.
    m.disk("pci0000:00/0000:04:00.0/nvme/nvme0", "nvme0n1", true, STICK, &["nvme0n1p1"]);
    m.disk(SATA, "sda", true, STICK, &["sda1"]);
    m.disk("virtual", "loop0", true, STICK, &[]);
    m.disk("virtual", "zram0", true, STICK, &[]);
    m.disk("virtual", "dm-0", true, STICK, &[]);
    m.disk("pci0000:00/usb2/2-1/host8", "sr0", true, STICK, &[]);
    m.disk("pci0000:00/mmc_host/mmc0", "mmcblk0", true, STICK, &[]);
    // Non-removable SATA, a fixed USB disk and an empty card reader.
    m.disk(SATA, "sdb", false, STICK, &["sdb1"]);
    m.disk("pci0000:00/usb2/2-1/host9", "sdc", false, STICK, &["sdc1"]);
    m.disk("pci0000:00/usb2/2-2/host10", "sdd", true, 0, &[]);
    assert!(devs(&m).is_empty(), "{:?}", devs(&m));
}

#[test]
fn test_usb_word_elsewhere_in_the_path_is_not_a_usb_bus() {
    assert!(on_usb_bus(Path::new("/sys/devices/pci0/usb12/12-1/block/sde")));
    assert!(!on_usb_bus(Path::new("/sys/devices/usbstorage/ata1/block/sda")));
    assert!(!on_usb_bus(Path::new("/sys/devices/usb/ata1/block/sda")));
}

#[test]
fn test_system_disk_on_usb_is_rejected() {
    for mp in ["/", "/boot", "/boot/efi", "/home", "/usr", "/var"] {
        let m = Machine::new();
        m.disk(USB, "sde", true, STICK, &["sde1", "sde2"]);
        // The system mount is not the only one of the partition, nor the last.
        m.mounts(&format!("/dev/sde2 {mp} ext4 rw 0 0\n/dev/sde2 /mnt/x ext4 rw 0 0\n"));
        assert!(devs(&m).is_empty(), "{mp}");
    }
    let m = Machine::new();
    m.disk(USB, "sde", true, STICK, &["sde1"]);
    fs::write(m.0.join("proc/swaps"), "Filename Type\n/dev/sde1 partition 1 0 -2\n").unwrap();
    assert!(devs(&m).is_empty(), "active swap");
    fs::remove_file(m.0.join("proc/swaps")).unwrap();
    assert_eq!(devs(&m), ["sde"]);
    fs::remove_file(m.0.join("proc/mounts")).unwrap();
    assert!(devs(&m).is_empty(), "no mount table: fail closed");
}

#[test]
fn test_encrypted_volumes_follow_their_holders() {
    let m = Machine::new();
    m.disk(USB, "sde", true, STICK, &["sde1"]);
    m.disk("virtual", "dm-3", false, STICK, &[]);
    fs::create_dir_all(m.0.join("sys/block/dm-3/dm")).unwrap();
    fs::write(m.0.join("sys/block/dm-3/dm/name"), "luks-1\n").unwrap();
    fs::write(m.0.join("sys/block/sde/sde1/holders/dm-3"), "").unwrap();

    m.mounts("/dev/mapper/luks-1 /run/media/user/SAFE ext4 rw 0 0\n");
    let d = scan_in(&m.0);
    assert_eq!(d[0].partitions[0].mounted_dev, "/dev/mapper/luks-1");
    assert!(d[0].partitions[0].unlocked);

    m.mounts("/dev/mapper/luks-1 / ext4 rw 0 0\n");
    assert!(devs(&m).is_empty(), "encrypted system root on USB");
}

#[test]
fn test_whole_disk_filesystem_and_unmounted_stick() {
    let m = Machine::new();
    m.disk(USB, "sde", true, STICK, &[]);
    assert_eq!(scan_in(&m.0)[0].places(), "/dev/sde");
    m.mounts("/dev/sde /mnt/stick vfat rw 0 0\n");
    assert_eq!(scan_in(&m.0)[0].places(), "/mnt/stick");
    m.mounts("/dev/sde / vfat rw 0 0\n");
    assert!(devs(&m).is_empty());
}

#[test]
fn test_capacity_labels() {
    assert_eq!(capacity_label(30_752_636_928), "32 GB");
    assert_eq!(capacity_label(15_518_924_800), "16 GB");
    assert_eq!(capacity_label(123_060_879_360), "128 GB");
    assert_eq!(capacity_label(100_000_000_000), "100 GB");
    assert_eq!(capacity_label(1_000_204_886_016), "1 TB");
    assert_eq!(capacity_label(1_500_000_000_000), "1.5 TB");
    assert_eq!(capacity_label(64_000_000), "64 MB");
}
