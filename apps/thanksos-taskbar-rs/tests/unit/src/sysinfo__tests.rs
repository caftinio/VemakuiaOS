// Tests moved from src/sysinfo.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::symlink;

#[ignore = "locale pack cut"]
#[test]
fn test_usb_tethering_and_ethernet_tooltip_labels() {
    let base = std::env::temp_dir().join(format!(
        "thanksos-taskbar-usb-net-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);

    // 1. iPhone USB (ipheth)
    let sys_ip = base.join("iphone");
    let ip_if = sys_ip.join("class/net/enp0s20f0u1c4i2");
    let ip_dev = sys_ip.join("devices/usb1/1-1/1-1:4.2");
    fs::create_dir_all(&ip_if).unwrap();
    fs::create_dir_all(&ip_dev).unwrap();
    fs::write(ip_if.join("operstate"), "up\n").unwrap();
    symlink("../../../../bus/usb/drivers/ipheth", ip_dev.join("driver")).unwrap();
    symlink(&ip_dev, ip_if.join("device")).unwrap();

    // 2. Android USB (rndis_host)
    let sys_and = base.join("android");
    let and_if = sys_and.join("class/net/usb0");
    let and_dev = sys_and.join("devices/usb1/1-2/1-2:1.0");
    fs::create_dir_all(&and_if).unwrap();
    fs::create_dir_all(&and_dev).unwrap();
    fs::write(and_if.join("operstate"), "up\n").unwrap();
    symlink("../../../../bus/usb/drivers/rndis_host", and_dev.join("driver")).unwrap();
    symlink(&and_dev, and_if.join("device")).unwrap();

    // 3. Normal PCI Ethernet (r8169)
    let sys_eth = base.join("pci_eth");
    let eth_if = sys_eth.join("class/net/enp4s0");
    let eth_dev = sys_eth.join("devices/pci0/0000:04:00.0");
    fs::create_dir_all(&eth_if).unwrap();
    fs::create_dir_all(&eth_dev).unwrap();
    fs::write(eth_if.join("operstate"), "up\n").unwrap();
    symlink("../../../bus/pci/drivers/r8169", eth_dev.join("driver")).unwrap();
    symlink(&eth_dev, eth_if.join("device")).unwrap();

    {
        let _g = crate::tests::LocaleTestGuard::acquire("en");
        let mut st = NetworkState::default();
        st.refresh_from_sysfs(&sys_ip);
        assert_eq!(st.label, "iPhone USB: Connected");
        assert!(matches!(st.kind, NetKind::Wired));

        st.refresh_from_sysfs(&sys_and);
        assert_eq!(st.label, "USB Tethering: Connected");
        assert!(matches!(st.kind, NetKind::Wired));

        st.refresh_from_sysfs(&sys_eth);
        assert_eq!(st.label, "Ethernet: Connected");
        assert!(matches!(st.kind, NetKind::Wired));
    }

    {
        let _g = crate::tests::LocaleTestGuard::acquire("uk");
        let mut st = NetworkState::default();
        st.refresh_from_sysfs(&sys_ip);
        assert_eq!(st.label, "iPhone USB: Підключено");

        st.refresh_from_sysfs(&sys_and);
        assert_eq!(st.label, "USB-модем: Підключено");

        st.refresh_from_sysfs(&sys_eth);
        assert_eq!(st.label, i18n::tr("Ethernet: Connected"));
    }

    // Airplane mode detection via both software (soft=1) and hardware (hard=1) rfkill
    let sys_air_soft = base.join("air_soft");
    fs::create_dir_all(sys_air_soft.join("class/net")).unwrap();
    fs::create_dir_all(sys_air_soft.join("class/rfkill/rfkill0")).unwrap();
    fs::write(sys_air_soft.join("class/rfkill/rfkill0/soft"), "1\n").unwrap();
    fs::write(sys_air_soft.join("class/rfkill/rfkill0/hard"), "0\n").unwrap();

    let sys_air_hard = base.join("air_hard");
    fs::create_dir_all(sys_air_hard.join("class/net")).unwrap();
    fs::create_dir_all(sys_air_hard.join("class/rfkill/rfkill0")).unwrap();
    fs::write(sys_air_hard.join("class/rfkill/rfkill0/soft"), "0\n").unwrap();
    fs::write(sys_air_hard.join("class/rfkill/rfkill0/hard"), "1\n").unwrap();

    let mut st = NetworkState::default();
    st.refresh_from_sysfs(&sys_air_soft);
    assert_eq!(st.kind, NetKind::Airplane);
    st.refresh_from_sysfs(&sys_air_hard);
    assert_eq!(st.kind, NetKind::Airplane);

    let _ = fs::remove_dir_all(&base);
}
