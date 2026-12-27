// Tests moved from src/dbus_ops.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_avahi_entry_and_merge_prefers_ipps() {
    let ipp = build_found_entry(
        "Hall Printer",
        "_ipp._tcp",
        "hall.local.",
        "192.0.2.20",
        631,
        &[b"uuid=ABCD-1234".to_vec(), b"ty=Hall Co 5".to_vec(), b"rp=ipp/print".to_vec()],
    );
    let ipps = build_found_entry(
        "Hall Printer",
        "_ipps._tcp",
        "hall.local.",
        "192.0.2.20",
        631,
        &[b"uuid=abcd-1234".to_vec(), b"ty=Hall Co 5".to_vec(), b"rp=ipp/print".to_vec()],
    );
    assert_eq!(
        ipps.uri,
        "dnssd://Hall%20Printer._ipps._tcp.local/?uuid=abcd-1234"
    );
    let merged = merge_found(vec![ipp, ipps]);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].secure);
}

#[test]
fn test_avahi_loopback_is_usb() {
    let e = build_found_entry(
        "USB Printer",
        "_ipp._tcp",
        "localhost.",
        "127.0.0.1",
        60000,
        &[b"rp=ipp/print".to_vec()],
    );
    assert!(e.usb);
    assert_eq!(e.uri, "ipp://localhost:60000/ipp/print");
}

#[test]
fn test_merge_found_caps_discovered_printers() {
    let printers: Vec<FoundPrinter> = (0..(MAX_FOUND_PRINTERS + 20))
        .map(|i| {
            build_found_entry(
                &format!("NetPrinter-{i:03}"),
                "_ipp._tcp",
                "net.local.",
                "192.0.2.10",
                631,
                &[b"rp=ipp/print".to_vec()],
            )
        })
        .collect();
    let merged = merge_found(printers);
    assert_eq!(merged.len(), MAX_FOUND_PRINTERS);
}

#[test]
fn test_real_bus_rejected_by_stand_in_validation() {
    assert!(is_real_system_bus_address("unix:path=/run/dbus/system_bus_socket"));
    assert!(is_real_system_bus_address("unix:guid=abc,path=/var/run/dbus/system_bus_socket"));
    assert!(is_real_system_bus_address("system:foo"));
    assert!(!is_real_system_bus_address("unix:path=/tmp/fake-devices-bus"));
}
