// Tests moved from src/hotplug.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::removable::fixture::Machine;
use std::os::unix::fs::symlink;

const USB_BUS: &str = "pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/host6/target6:0:0/6:0:0:0";
const STICK_32G: u64 = 60_063_744;

fn add_usb_device(
    root: &Path,
    dev_name: &str,
    vid: &str,
    pid: &str,
    serial: &str,
    product: &str,
    ifaces: &[(&str, &str, &str, &str)],
) {
    let base = root.join("sys/bus/usb/devices").join(dev_name);
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("idVendor"), format!("{vid}\n")).unwrap();
    fs::write(base.join("idProduct"), format!("{pid}\n")).unwrap();
    if !serial.is_empty() {
        fs::write(base.join("serial"), format!("{serial}\n")).unwrap();
    }
    if !product.is_empty() {
        fs::write(base.join("product"), format!("{product}\n")).unwrap();
    }
    for (idx, (cls, sub, proto, name)) in ifaces.iter().enumerate() {
        let idir = base.join(format!("{dev_name}:1.{idx}"));
        fs::create_dir_all(&idir).unwrap();
        fs::write(idir.join("bInterfaceClass"), format!("{cls}\n")).unwrap();
        fs::write(idir.join("bInterfaceSubClass"), format!("{sub}\n")).unwrap();
        fs::write(idir.join("bInterfaceProtocol"), format!("{proto}\n")).unwrap();
        if !name.is_empty() {
            fs::write(idir.join("interface"), format!("{name}\n")).unwrap();
        }
    }
}

#[test]
fn test_usb_mount_and_phone_formatting_and_no_initial_boot_spam() {
    let m = Machine::new();
    m.disk(USB_BUS, "sde", true, STICK_32G, &["sde1"]);
    m.mounts("/dev/sde1 /run/media/user/BACKUP vfat rw 0 0\n");
    symlink("../../sde1", m.0.join("dev/disk/by-label/BACKUP")).unwrap();

    add_usb_device(
        &m.0,
        "1-3",
        "18d1",
        "4ee1",
        "PIXEL123",
        "Pixel Phone",
        &[("06", "01", "01", "MTP")],
    );

    let now = Instant::now();
    let mut tracker = HotplugTracker::new(Duration::from_secs(10));

    // Initial daemon seed MUST produce zero toasts (no boot spam).
    let initial_drives = scan_mounted_drives_in(&m.0);
    let initial_phones = scan_usb_phones_in(&m.0);
    assert_eq!(initial_drives.len(), 1);
    assert_eq!(initial_phones.len(), 1);
    let first = tracker.poll_snapshot(now, &initial_drives, &initial_phones);
    assert!(first.is_empty(), "initial seed must never spam toasts");

    // Plug in a second USB stick and an Apple iPhone after startup.
    m.disk(
        "pci0000:00/0000:00:14.0/usb1/1-4/1-4:1.0/host7/target7:0:0/7:0:0:0",
        "sdf",
        true,
        STICK_32G,
        &["sdf1"],
    );
    m.mounts(
        "/dev/sde1 /run/media/user/BACKUP vfat rw 0 0\n\
         /dev/sdf1 /run/media/user/PHOTOS vfat rw 0 0\n",
    );
    symlink("../../sdf1", m.0.join("dev/disk/by-label/PHOTOS")).unwrap();

    add_usb_device(
        &m.0,
        "1-5",
        "05ac",
        "12a8",
        "APPLE999",
        "iPhone",
        &[("06", "01", "01", "PTP"), ("ff", "fe", "02", "usbmux")],
    );

    // Also add an Apple USB keyboard (`05ac`, HID class `03`) — must NOT trigger phone toast.
    add_usb_device(
        &m.0,
        "1-6",
        "05ac",
        "024f",
        "KBD1",
        "Aluminum Keyboard",
        &[("03", "01", "01", "HID")],
    );

    let t1 = now + Duration::from_secs(2);
    let drives_t1 = scan_mounted_drives_in(&m.0);
    let phones_t1 = scan_usb_phones_in(&m.0);
    assert_eq!(phones_t1.len(), 2, "only MTP phone + iPhone, not HID keyboard");

    let toasts = tracker.poll_snapshot(t1, &drives_t1, &phones_t1);
    assert_eq!(toasts.len(), 2);

    let drive_toast = toasts.iter().find(|t| t.title == "USB Drive Connected").unwrap();
    assert_eq!(drive_toast.app_name, "Devices");
    assert_eq!(drive_toast.icon, "drive-removable-media");
    assert_eq!(drive_toast.body, "PHOTOS (32 GB) mounted at /run/media/user/PHOTOS");

    let phone_toast = toasts.iter().find(|t| t.title == "Phone Connected").unwrap();
    assert_eq!(phone_toast.app_name, "Devices");
    assert_eq!(phone_toast.icon, "phone");
    assert_eq!(
        phone_toast.body,
        "Tap 'File Transfer' on your phone to browse photos and files."
    );
}

#[test]
fn test_multipartition_usb_stick_deduplicates_within_cooldown() {
    let m = Machine::new();
    // Give the USB device a real sysfs serial so all partitions share the same key.
    let usb_dev_dir = m.0.join("sys/devices/pci0000:00/0000:00:14.0/usb1/1-2");
    fs::create_dir_all(&usb_dev_dir).unwrap();
    fs::write(usb_dev_dir.join("idVendor"), "0781\n").unwrap();
    fs::write(usb_dev_dir.join("idProduct"), "5583\n").unwrap();
    fs::write(usb_dev_dir.join("serial"), "STICK-SER-42\n").unwrap();

    let now = Instant::now();
    let mut tracker = HotplugTracker::new(Duration::from_secs(10));
    // Empty seed
    assert!(tracker.poll_snapshot(now, &[], &[]).is_empty());

    // Stick with 3 partitions mounts all 3 at once: only ONE toast may fire!
    m.disk(USB_BUS, "sde", true, STICK_32G, &["sde1", "sde2", "sde3"]);
    m.mounts(
        "/dev/sde1 /run/media/user/PART1 vfat rw 0 0\n\
         /dev/sde2 /run/media/user/PART2 ext4 rw 0 0\n\
         /dev/sde3 /run/media/user/PART3 exfat rw 0 0\n",
    );
    symlink("../../sde1", m.0.join("dev/disk/by-label/PART1")).unwrap();
    symlink("../../sde2", m.0.join("dev/disk/by-label/PART2")).unwrap();
    symlink("../../sde3", m.0.join("dev/disk/by-label/PART3")).unwrap();

    let drives = scan_mounted_drives_in(&m.0);
    assert_eq!(drives.len(), 3);
    assert_eq!(drives[0].device_key, "usb:0781:5583:STICK-SER-42");
    assert_eq!(drives[1].device_key, drives[0].device_key);
    assert_eq!(drives[2].device_key, drives[0].device_key);

    let t1 = now + Duration::from_secs(1);
    let toasts = tracker.poll_snapshot(t1, &drives, &[]);
    assert_eq!(toasts.len(), 1, "multi-partition stick must emit only 1 toast");
    assert_eq!(toasts[0].title, "USB Drive Connected");
    assert!(toasts[0].body.contains("PART1 (32 GB) mounted at /run/media/user/PART1"));

    // Rapid unmount + remount within cooldown is suppressed.
    let t2 = t1 + Duration::from_secs(2);
    assert!(tracker.poll_snapshot(t2, &[], &[]).is_empty());
    let t3 = t1 + Duration::from_secs(4);
    assert!(
        tracker.poll_snapshot(t3, &drives, &[]).is_empty(),
        "re-mount inside cooldown must not spam"
    );

    // Unmount and re-plug AFTER cooldown fires cleanly again.
    let t4 = t1 + Duration::from_secs(11);
    assert!(tracker.poll_snapshot(t4, &[], &[]).is_empty());
    let t5 = t1 + Duration::from_secs(12);
    let again = tracker.poll_snapshot(t5, &drives, &[]);
    assert_eq!(again.len(), 1);
}

#[test]
fn test_adb_and_mtp_interface_strings_detected_and_dispatch_guarded() {
    let m = Machine::new();
    add_usb_device(
        &m.0,
        "2-1",
        "04e8",
        "6860",
        "GALAXY77",
        "Android Phone",
        &[("ff", "ff", "00", "Android MTP Interface")],
    );
    add_usb_device(
        &m.0,
        "2-2",
        "18d1",
        "4ee7",
        "ADB88",
        "Debug Phone",
        &[("ff", "42", "01", "ADB Interface")],
    );
    let phones = scan_usb_phones_in(&m.0);
    assert_eq!(phones.len(), 2);
    assert!(!may_notify_live(), "unit tests must never dispatch live notifications");
    let toast = format_phone_toast(&phones[0]);
    assert!(!dispatch_toast(&toast));
}

#[test]
fn test_uevent_classification_filters_block_and_usb_actions() {
    assert_eq!(
        classify_uevent(b"add@/devices/pci/block/sde1\0ACTION=add\0SUBSYSTEM=block\0"),
        UeventScope { block: true, usb: false }
    );
    assert_eq!(
        classify_uevent(b"change@/devices/pci/block/sde\0ACTION=change\0SUBSYSTEM=block\0"),
        UeventScope { block: true, usb: false }
    );
    for act in ["add", "bind", "remove"] {
        let msg = format!("{act}@/devices/pci/usb1/1-2\0ACTION={act}\0SUBSYSTEM=usb\0");
        assert_eq!(
            classify_uevent(msg.as_bytes()),
            UeventScope { block: false, usb: true },
            "usb {act} must trigger usb scan"
        );
    }
    assert_eq!(
        classify_uevent(b"change@/devices/pci/usb1/1-2\0ACTION=change\0SUBSYSTEM=usb\0"),
        UeventScope::default(),
        "usb change must not trigger usb scan"
    );
    assert_eq!(
        classify_uevent(b"change@/devices/LNXSYSTM/power_supply/BAT0\0ACTION=change\0SUBSYSTEM=power_supply\0"),
        UeventScope::default(),
        "unrelated subsystem uevents must be ignored"
    );
}

#[test]
fn test_partial_poll_preserves_unscanned_categories() {
    let now = Instant::now();
    let drive = MountedDriveEvent {
        device_key: "usb:0781:5583:SER1".into(),
        label: "STICK".into(),
        size_text: "32 GB".into(),
        mount_point: "/run/media/user/STICK".into(),
    };
    let phone = UsbPhoneDevice {
        device_key: "phone:18d1:4ee1:PIX1".into(),
        vendor_id: "18d1".into(),
        product_id: "4ee1".into(),
        product_name: "Pixel".into(),
    };
    let printer = UsbPrinterDevice {
        device_key: "printer:03f0:1234:PR1".into(),
        product_name: "HP LaserJet".into(),
    };

    let mut tracker = HotplugTracker::new(Duration::from_secs(10));
    assert!(tracker
        .poll_snapshot_all(now, std::slice::from_ref(&drive), std::slice::from_ref(&phone), std::slice::from_ref(&printer))
        .is_empty());

    // Drive-only scan must not wipe known phones/printers.
    let t1 = now + Duration::from_secs(20);
    assert!(tracker.poll_partial(t1, Some(&[]), None, None).is_empty());
    // Subsequent USB-only scan with existing phone & printer must emit zero duplicate toasts.
    let t2 = now + Duration::from_secs(25);
    assert!(tracker
        .poll_partial(t2, None, Some(std::slice::from_ref(&phone)), Some(std::slice::from_ref(&printer)))
        .is_empty());
    // Re-mounting drive after cooldown fires only the drive toast.
    let t3 = now + Duration::from_secs(30);
    let toasts = tracker.poll_partial(t3, Some(std::slice::from_ref(&drive)), None, None);
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].device_key, drive.device_key);
}
