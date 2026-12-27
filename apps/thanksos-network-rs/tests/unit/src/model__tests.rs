// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_formatting_helpers() {
    assert_eq!(prefix_to_mask(24), "255.255.255.0");
    assert_eq!(prefix_to_mask(16), "255.255.0.0");
    assert_eq!(prefix_to_mask(32), "255.255.255.255");
    assert_eq!(speed_text(0), "");
    assert_eq!(speed_text(100), "100 Mbps");
    assert_eq!(speed_text(1000), "1 Gbps");
    assert_eq!(speed_text(2500), "2.5 Gbps");
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(127 * 1024 * 1024), "127 MB");
    assert_eq!(format_num(9876543), "9,876,543");
    assert_eq!(bars(80), 4);
    assert_eq!(bars(55), 3);
    assert_eq!(bars(30), 2);
    assert_eq!(bars(10), 1);
    assert_eq!(bars(0), 0);
}

fn eth(iface: &str, state: u32, conn_id: &str) -> Device {
    Device {
        iface: iface.to_string(),
        kind: "ethernet".to_string(),
        state,
        managed: true,
        real: true,
        connection_id: conn_id.to_string(),
        ip4_connectivity: K::CONN_FULL,
        ..Default::default()
    }
}

#[test]
fn adapter_status_line_never_repeats_the_name() {
    // Details view's Status column used to show "Wired connection 1" again for a
    // connected adapter while the tile showed "Network".
    let d = eth("enp1s0", K::ACTIVATED, "Wired connection 1");
    assert_eq!(adapter_status_line(&d), "Network");
    assert_eq!(adapter_status_line(&d), connected_line(&d));
    let mut off = eth("enp2s0", K::UNAVAILABLE, "");
    off.carrier = false;
    assert_eq!(adapter_status_line(&off), "Network cable unplugged");
}

#[test]
fn unplugged_adapter_named_after_its_profile() {
    // The Ethernet page and the Status title showed "enp2s0" while Network
    // Connections showed the profile name for the same adapter.
    let off = eth("enp2s0", K::UNAVAILABLE, "");
    let snap = NetworkSnapshot {
        devices: vec![off.clone()],
        profiles: vec![ProfileSummary {
            path: "/p/2".to_string(),
            id: "Wired connection 2".to_string(),
            prof_type: "802-3-ethernet".to_string(),
            interface: "enp2s0".to_string(),
            autoconnect: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(tile_name(&snap, &off), "Wired connection 2");
    let bare = NetworkSnapshot::default();
    assert_eq!(tile_name(&bare, &off), "enp2s0");
}

#[test]
fn adapter_keyboard_navigation() {
    let l: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(adapter_nav_step(&l, None, AdapterNav::Next).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&l, None, AdapterNav::Prev).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&l, Some("a"), AdapterNav::Next).as_deref(), Some("b"));
    assert_eq!(adapter_nav_step(&l, Some("c"), AdapterNav::Next).as_deref(), Some("c"));
    assert_eq!(adapter_nav_step(&l, Some("b"), AdapterNav::Prev).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&l, Some("a"), AdapterNav::Prev).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&l, Some("b"), AdapterNav::Last).as_deref(), Some("c"));
    assert_eq!(adapter_nav_step(&l, Some("c"), AdapterNav::First).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&l, Some("gone"), AdapterNav::Next).as_deref(), Some("a"));
    assert_eq!(adapter_nav_step(&[], Some("a"), AdapterNav::Next), None);
}

#[test]
fn test_security_detection() {
    assert_eq!(security_of(0, 0, 0), "open");
    assert_eq!(security_of(K::AP_PRIVACY, 0, 0), "wep");
    assert_eq!(security_of(0, K::SEC_KEY_MGMT_PSK, 0), "wpa-psk");
    assert_eq!(security_of(0, 0, K::SEC_KEY_MGMT_SAE), "sae");
    assert_eq!(security_of(0, 0, K::SEC_KEY_MGMT_8021X), "wpa-eap");
}

#[test]
fn test_tunnel_iface_allowlist_rejects_physical_adapters() {
    assert!(is_valid_tunnel_iface("tun+"));
    assert!(is_valid_tunnel_iface("tun0"));
    assert!(is_valid_tunnel_iface("wg+"));
    assert!(is_valid_tunnel_iface("wg-office"));
    assert!(is_valid_tunnel_iface("tap0"));
    assert!(is_valid_tunnel_iface("ppp0"));
    assert!(!is_valid_tunnel_iface("enp5s0"));
    assert!(!is_valid_tunnel_iface("wlan0"));
    assert!(!is_valid_tunnel_iface("eth0"));
    assert!(!is_valid_tunnel_iface("lo"));
    assert!(!is_valid_tunnel_iface("+"));
    assert!(!is_valid_tunnel_iface("tun0;id"));
    assert!(!is_valid_tunnel_iface("tunnel_eth0"));

    assert!(!is_tunnel_device(&eth("enp5s0", K::ACTIVATED, "Wired")));
    let wg_dev = Device {
        iface: "wg0".into(),
        ip_iface: "wg0".into(),
        kind: "wireguard".into(),
        ..Default::default()
    };
    assert!(is_tunnel_device(&wg_dev));
}

#[test]
fn test_vpn_allow_lan_safe_by_default_and_dns_leak_checks_v4_v6_and_search() {
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedValue, Value};

    let mut raw: RawProfile = HashMap::new();
    let mut conn = HashMap::new();
    conn.insert("id".into(), OwnedValue::try_from(Value::from("Work VPN")).unwrap());
    conn.insert("uuid".into(), OwnedValue::try_from(Value::from("vpn-uuid-1")).unwrap());
    conn.insert("type".into(), OwnedValue::try_from(Value::from("wireguard")).unwrap());
    raw.insert("connection".into(), conn);

    // Safe-by-default: no user.data["thanksos.allow-lan"] => allow_lan == false, dns_leak == false.
    let s0 = summarize_profile("/p/vpn", &raw);
    assert!(!s0.allow_lan, "allow_lan must default to false");
    assert!(!s0.dns_leak, "dns_leak must default to false");

    // Explicit user.data["thanksos.allow-lan"] = "1" => true, "0" => false.
    crate::actions::apply_vpn_allow_lan_raw(&mut raw, true);
    assert!(summarize_profile("/p/vpn", &raw).allow_lan);
    crate::actions::apply_vpn_allow_lan_raw(&mut raw, false);
    assert!(!summarize_profile("/p/vpn", &raw).allow_lan);

    // IPv4 dns-priority < 0 alone WITHOUT "~." search or IPv6 must NOT claim dns_leak == true.
    let mut v4 = HashMap::new();
    v4.insert("dns-priority".into(), OwnedValue::try_from(Value::from(-50i32)).unwrap());
    raw.insert("ipv4".into(), v4);
    assert!(!summarize_profile("/p/vpn", &raw).dns_leak);

    // Full DNS leak protection via apply_vpn_dns_leak_raw sets both ipv4 & ipv6 + "~.".
    crate::actions::apply_vpn_dns_leak_raw(&mut raw, true);
    assert!(summarize_profile("/p/vpn", &raw).dns_leak);

    // Disabling IPv6 still counts as protected when IPv4 has prio < 0 and "~.".
    raw.remove("ipv6");
    let mut v6_off = HashMap::new();
    v6_off.insert("method".into(), OwnedValue::try_from(Value::from("disabled")).unwrap());
    raw.insert("ipv6".into(), v6_off);
    assert!(summarize_profile("/p/vpn", &raw).dns_leak);
}
