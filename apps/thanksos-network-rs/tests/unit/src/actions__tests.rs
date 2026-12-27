// Tests moved from src/actions.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_wifi_and_hotspot_profile_builders() {
    let wp = wifi::new_profile_raw("HomeNet", "wpa-psk", "supersecret", true, true);
    assert_eq!(
        wp.get("connection").and_then(|c| c.get("type")).and_then(nm::val_str).as_deref(),
        Some("802-11-wireless")
    );
    assert_eq!(
        wp.get("802-11-wireless").and_then(|w| w.get("hidden")).and_then(nm::val_bool),
        Some(true)
    );
    assert_eq!(
        wp.get("802-11-wireless-security").and_then(|s| s.get("key-mgmt")).and_then(nm::val_str).as_deref(),
        Some("wpa-psk")
    );

    let hp = wifi::hotspot_profile_raw("MyHotspot", "pass12345", "bg", "wlan0");
    assert_eq!(
        hp.get("802-11-wireless").and_then(|w| w.get("mode")).and_then(nm::val_str).as_deref(),
        Some("ap")
    );
    assert_eq!(
        hp.get("ipv4").and_then(|w| w.get("method")).and_then(nm::val_str).as_deref(),
        Some("shared")
    );
}

#[test]
fn test_vpn_dns_leak_and_allow_lan_raw_transforms() {
    let mut raw: RawProfile = HashMap::new();
    raw.insert("ipv4".into(), HashMap::new());
    apply_vpn_dns_leak_raw(&mut raw, true);
    assert_eq!(
        raw.get("ipv4").and_then(|s| s.get("dns-priority")).and_then(nm::val_i32),
        Some(-50)
    );
    assert_eq!(
        raw.get("ipv4").and_then(|s| s.get("dns-search")).map(nm::val_str_vec),
        Some(vec!["~.".to_string()])
    );
    apply_vpn_dns_leak_raw(&mut raw, false);
    assert_eq!(
        raw.get("ipv4").and_then(|s| s.get("dns-priority")).and_then(nm::val_i32),
        Some(0)
    );
    assert!(raw.get("ipv4").and_then(|s| s.get("dns-search")).map(nm::val_str_vec).unwrap().is_empty());

    apply_vpn_allow_lan_raw(&mut raw, false);
    assert_eq!(
        raw.get("user").and_then(|s| s.get("data")).map(nm::val_dict_str).and_then(|m| m.get("thanksos.allow-lan").cloned()).as_deref(),
        Some("0")
    );
    apply_vpn_allow_lan_raw(&mut raw, true);
    assert_eq!(
        raw.get("user").and_then(|s| s.get("data")).map(nm::val_dict_str).and_then(|m| m.get("thanksos.allow-lan").cloned()).as_deref(),
        Some("1")
    );
}

#[test]
fn test_rfkill_sysfs_reader() {
    let dir = std::env::temp_dir().join(format!("thanksos-rfkill-test-{}", std::process::id()));
    let r0 = dir.join("class/rfkill/rfkill0");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&r0).unwrap();
    fs::write(r0.join("index"), "0\n").unwrap();
    fs::write(r0.join("type"), "wlan\n").unwrap();
    fs::write(r0.join("name"), "phy0\n").unwrap();
    fs::write(r0.join("soft"), "1\n").unwrap();
    fs::write(r0.join("hard"), "0\n").unwrap();

    let list = read_rfkill_radios(Some(dir.to_str().unwrap()));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].idx, 0);
    assert_eq!(list[0].kind, "wlan");
    assert!(list[0].soft);
    assert!(!list[0].hard);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_kill_switch_allowlist_and_server_validation() {
    let mut p = ProfileSummary {
        id: "Work VPN".into(),
        kind: "vpn".into(),
        interface: "enp5s0".into(),
        device_iface: "wlan0".into(),
        server: "203.0.113.9:51820/udp, [2001:db8::1]:443/tcp".into(),
        ..Default::default()
    };
    let (name, ifaces, eps) = build_kill_switch_targets(Some(&p)).unwrap();
    assert_eq!(name, "Work VPN");
    assert_eq!(ifaces, vec!["tun+", "wg+"]);
    assert!(!ifaces.contains(&"enp5s0".to_string()));
    assert!(!ifaces.contains(&"wlan0".to_string()));
    assert_eq!(eps, vec!["203.0.113.9:51820/udp", "[2001:db8::1]:443/tcp"]);

    // Real tunnel interface is included
    p.interface = "wg0".into();
    p.device_iface = "tun0".into();
    let (_, ifaces2, _) = build_kill_switch_targets(Some(&p)).unwrap();
    assert!(ifaces2.contains(&"wg0".to_string()));
    assert!(ifaces2.contains(&"tun0".to_string()));

    // Dangerous or unvalidated VPN server addresses must be rejected
    for bad in [
        "0.0.0.0",
        "0.0.0.0/0",
        "::",
        "::/0",
        "any",
        "127.0.0.1:1194",
        "1.2.3.4:99999",
        "vpn.example.com",
        "1.2.3.4;rm",
    ] {
        p.server = bad.into();
        assert!(
            build_kill_switch_targets(Some(&p)).is_err(),
            "expected rejection for server {bad:?}"
        );
    }
}

#[test]
fn test_extract_imported_uuid() {
    assert_eq!(
        extract_imported_uuid("Connection 'office' (12345678-1234-1234-1234-123456789abc) successfully added."),
        Some("12345678-1234-1234-1234-123456789abc".to_string())
    );
    assert_eq!(extract_imported_uuid("no uuid here"), None);
}
