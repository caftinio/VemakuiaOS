// Tests moved from src/nm.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_ip4_u32_roundtrip() {
    let u = ip4_to_u32("192.168.1.111").unwrap();
    assert_eq!(u32_to_ip4(u), "192.168.1.111");
}

#[test]
fn test_ip6_bytes_roundtrip() {
    let b = ip6_to_bytes("2001:db8::50").unwrap();
    assert_eq!(bytes_to_ip6(&b).as_deref(), Some("2001:db8::50"));
}

#[test]
fn test_secret_key_detection() {
    assert!(is_secret_key("802-11-wireless-security", "psk"));
    assert!(is_secret_key("vpn", "password"));
    assert!(is_secret_key("wireguard", "private-key"));
    assert!(!is_secret_key("connection", "id"));
    assert!(!is_secret_key("ipv4", "method"));
}
