// Tests moved from src/ipconf.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_mask() {
    assert_eq!(parse_mask("255.255.255.0").unwrap(), 24);
    assert_eq!(parse_mask("24").unwrap(), 24);
    assert_eq!(parse_mask("/16").unwrap(), 16);
    assert!(parse_mask("255.0.255.0").is_err());
    assert!(parse_mask("0.0.0.0").is_err());
    assert!(parse_mask("33").is_err());
}

#[test]
fn test_check_manual_ipv4() {
    let mut form = form_of(&IpSettings::default());
    form.auto = false;
    form.addresses = vec![("192.0.2.0".into(), 24)];
    let probs = check(&form, 4);
    assert!(errors(&probs).iter().any(|p| p.field == "address0"));

    form.addresses = vec![("192.0.2.50".into(), 24)];
    form.gateway = "192.0.2.1".into();
    form.dns_auto = false;
    form.dns = vec!["1.1.1.1".into()];
    let probs = check(&form, 4);
    assert!(errors(&probs).is_empty());
}

#[test]
fn test_classful_mask() {
    assert_eq!(classful_mask("10.0.0.5"), "255.0.0.0");
    assert_eq!(classful_mask("172.16.0.5"), "255.255.0.0");
    assert_eq!(classful_mask("192.168.1.5"), "255.255.255.0");
}

#[test]
fn test_parse_route_line_and_mac_validation() {
    let rt = parse_route_line("10.0.0.0/8 via 192.168.1.1 metric 150", 4).unwrap();
    assert_eq!(rt.dest, "10.0.0.0");
    assert_eq!(rt.prefix, 8);
    assert_eq!(rt.next_hop, "192.168.1.1");
    assert_eq!(rt.metric, 150);
    assert!(parse_route_line("10.0.0.0", 4).is_err());

    assert_eq!(validate_mac("").unwrap(), "");
    assert_eq!(validate_mac("random").unwrap(), "random");
    assert_eq!(
        validate_mac("02:aa:bb:cc:dd:ee").unwrap(),
        "02:AA:BB:CC:DD:EE"
    );
    assert!(validate_mac("not-a-mac").is_err());
}

#[test]
fn test_apply_props_and_link_config_to_raw() {
    let mut raw: RawProfile = HashMap::new();
    apply_props_to_raw(&mut raw, true, false, true, false, true);
    assert_eq!(
        raw.get("connection").and_then(|c| c.get("autoconnect")).and_then(nm::val_bool),
        Some(false)
    );
    assert_eq!(
        raw.get("connection").and_then(|c| c.get("lldp")).and_then(nm::val_i32),
        Some(1)
    );
    assert_eq!(
        raw.get("ipv6").and_then(|s| s.get("method")).and_then(nm::val_str).as_deref(),
        Some("disabled")
    );

    apply_link_config_to_raw(&mut raw, Some(9000), "1000/full", true, "02:11:22:33:44:55");
    let eth = raw.get("802-3-ethernet").unwrap();
    assert_eq!(eth.get("mtu").and_then(nm::val_u32), Some(9000));
    assert_eq!(eth.get("speed").and_then(nm::val_u32), Some(1000));
    assert_eq!(eth.get("duplex").and_then(nm::val_str).as_deref(), Some("full"));
    assert_eq!(eth.get("wake-on-lan").and_then(nm::val_u32), Some(K::WOL_MAGIC));
    assert_eq!(
        eth.get("cloned-mac-address").and_then(nm::val_str).as_deref(),
        Some("02:11:22:33:44:55")
    );
}
