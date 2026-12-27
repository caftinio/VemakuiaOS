// Tests moved from src/linkinfo.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::symlink;

#[test]
fn test_duration_text() {
    assert_eq!(duration_text(None), "");
    assert_eq!(duration_text(Some(3725.0)), "01:02:05");
    assert_eq!(duration_text(Some(90061.0)), "1 day 01:01:01");
    assert_eq!(duration_text(Some(172800.0)), "2 days 00:00:00");
}

#[test]
fn test_detect_usb_tether_ipheth_rndis_and_pci() {
    let base = std::env::temp_dir().join(format!(
        "thanksos-usb-tether-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);

    let sys_net = base.join("class/net");
    let usb_parent_ip = base.join("devices/pci0/usb1/1-2");
    let usb_iface_ip = usb_parent_ip.join("1-2:4.2");
    fs::create_dir_all(&usb_iface_ip).unwrap();
    fs::write(usb_parent_ip.join("product"), "iPhone\n").unwrap();
    fs::write(usb_parent_ip.join("idVendor"), "05ac\n").unwrap();
    symlink("../../../../../bus/usb/drivers/ipheth", usb_iface_ip.join("driver")).unwrap();
    fs::create_dir_all(sys_net.join("enp0s20f0u2c4i2")).unwrap();
    symlink(&usb_iface_ip, sys_net.join("enp0s20f0u2c4i2/device")).unwrap();

    let usb_parent_and = base.join("devices/pci0/usb1/1-3");
    let usb_iface_and = usb_parent_and.join("1-3:1.0");
    fs::create_dir_all(&usb_iface_and).unwrap();
    fs::write(
        usb_parent_and.join("product"),
        "  Pixel 9 Pro   \t\nWith Extra Long Product Name Over 32 Chars",
    )
    .unwrap();
    symlink("../../../../../bus/usb/drivers/rndis_host", usb_iface_and.join("driver"))
        .unwrap();
    fs::create_dir_all(sys_net.join("usb0")).unwrap();
    symlink(&usb_iface_and, sys_net.join("usb0/device")).unwrap();

    // Normal PCI Ethernet (r8169 + igc) must return None
    let pci_r8169 = base.join("devices/pci0/0000:04:00.0");
    fs::create_dir_all(&pci_r8169).unwrap();
    symlink("../../../bus/pci/drivers/r8169", pci_r8169.join("driver")).unwrap();
    fs::create_dir_all(sys_net.join("enp4s0")).unwrap();
    symlink(&pci_r8169, sys_net.join("enp4s0/device")).unwrap();

    let pci_igc = base.join("devices/pci0/0000:05:00.0");
    fs::create_dir_all(&pci_igc).unwrap();
    symlink("../../../bus/pci/drivers/igc", pci_igc.join("driver")).unwrap();
    fs::create_dir_all(sys_net.join("enp5s0")).unwrap();
    symlink(&pci_igc, sys_net.join("enp5s0/device")).unwrap();

    // USB-C Gigabit LAN dock using cdc_ncm must NOT be flagged as phone tether
    let usb_dock = base.join("devices/pci0/usb1/1-4");
    let usb_dock_if = usb_dock.join("1-4:1.0");
    fs::create_dir_all(&usb_dock_if).unwrap();
    fs::write(usb_dock.join("product"), "USB 10/100/1000 LAN").unwrap();
    fs::write(usb_dock.join("manufacturer"), "Realtek").unwrap();
    symlink("../../../../../bus/usb/drivers/cdc_ncm", usb_dock_if.join("driver")).unwrap();
    fs::create_dir_all(sys_net.join("enx001122334455")).unwrap();
    symlink(&usb_dock_if, sys_net.join("enx001122334455/device")).unwrap();

    let ip = detect_usb_tether_in(&sys_net, "enp0s20f0u2c4i2").expect("ipheth detected");
    assert_eq!(ip.kind, UsbTetherKind::IPhone);
    assert_eq!(ip.kind.as_str(), "iphone");
    assert_eq!(ip.product, "iPhone");
    assert_eq!(ip.display_title(), "iPhone USB Tethering");

    let and = detect_usb_tether_in(&sys_net, "usb0").expect("rndis_host detected");
    assert_eq!(and.kind, UsbTetherKind::Android);
    assert_eq!(and.kind.as_str(), "android");
    assert!(and.product.starts_with("Pixel 9 Pro"));
    assert!(and.product.chars().count() <= 32);

    assert!(detect_usb_tether_in(&sys_net, "enp4s0").is_none());
    assert!(detect_usb_tether_in(&sys_net, "enp5s0").is_none());
    assert!(detect_usb_tether_in(&sys_net, "enx001122334455").is_none());
    assert!(detect_usb_tether_in(&sys_net, "../bad").is_none());

    // USB iPhone presence detection (05ac:12a8)
    let usb_bus = base.join("bus/usb/devices");
    let other_dev = usb_bus.join("1-1");
    fs::create_dir_all(&other_dev).unwrap();
    fs::write(other_dev.join("idVendor"), "046d\n").unwrap();
    fs::write(other_dev.join("idProduct"), "c52b\n").unwrap();
    assert!(!detect_usb_iphone_in(&usb_bus));

    let iphone_dev = usb_bus.join("1-2");
    fs::create_dir_all(&iphone_dev).unwrap();
    fs::write(iphone_dev.join("idVendor"), "05ac\n").unwrap();
    fs::write(iphone_dev.join("idProduct"), "12a8\n").unwrap();
    assert!(detect_usb_iphone_in(&usb_bus));

    let _ = fs::remove_dir_all(&base);
}
