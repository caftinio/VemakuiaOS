// Tests moved from src/ssh_connect.rs (module `tests`). Compiled only in test builds.
use super::*;

const ROUTE: &str = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
    wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
    enp5s0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
    enp5s0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n\
    docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n";

#[test]
fn the_lowest_metric_default_route_wins() {
    assert_eq!(default_route_iface_v4(ROUTE).as_deref(), Some("enp5s0"));
    // A down route (flags without RTF_UP) and a non-default prefix never count.
    let down = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
        eth0\t00000000\t0101A8C0\t0002\t0\t0\t0\t00000000\n\
        eth1\t0001A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\n";
    assert_eq!(default_route_iface_v4(down), None);
    assert_eq!(default_route_iface_v4(""), None);
    assert_eq!(default_route_iface_v4("Iface\n garbage line\n"), None);
}

#[test]
fn ipv6_default_route_skips_reject_and_loopback() {
    let z = "00000000000000000000000000000000";
    let t = format!(
        "{z} 00 {z} 00 fe800000000000000000000000000001 00000400 00000001 00000000 00000003 wlan0\n\
         {z} 00 {z} 00 {z} ffffffff 00000001 00000000 00200200 lo\n\
         {z} 00 {z} 00 fe800000000000000000000000000001 00000064 00000001 00000000 00000003 enp5s0\n"
    );
    assert_eq!(default_route_iface_v6(&t).as_deref(), Some("enp5s0"));
    assert_eq!(default_route_iface_v6(""), None);
}

fn a(i: &str, s: &str) -> (String, IpAddr) {
    (i.to_string(), s.parse().unwrap())
}

#[test]
fn the_route_interface_ipv4_address_is_preferred() {
    let addrs = vec![
        a("lo", "127.0.0.1"),
        a("docker0", "172.17.0.1"),
        a("enp5s0", "fe80::1"),
        a("enp5s0", "192.168.1.50"),
        a("enp5s0", "2001:db8::50"),
    ];
    assert_eq!(pick_address(&addrs, Some("enp5s0")), Some("192.168.1.50".parse().unwrap()));
    // Without a default route, the first usable IPv4 address of a real interface.
    assert_eq!(pick_address(&addrs, None), Some("192.168.1.50".parse().unwrap()));
}

#[test]
fn container_vm_and_tunnel_interfaces_are_never_shown() {
    for name in ["lo", "docker0", "veth1a2b3c", "virbr0", "br-5f3c9a", "lxcbr0", "lxdbr0", "podman0", "cni0", "vnet3", "tun0", "tap1", "vboxnet0", "vmnet8"] {
        assert!(virtual_iface(name), "{name}");
    }
    for name in ["eth0", "enp5s0", "wlan0", "wlp2s0", "eno1", "bond0", "br0"] {
        assert!(!virtual_iface(name), "{name}");
    }
    let addrs = vec![
        a("docker0", "172.17.0.1"),
        a("veth9", "169.254.1.1"),
        a("virbr0", "192.168.122.1"),
        a("br-1234", "172.18.0.1"),
        a("tun0", "10.8.0.6"),
        a("wlan0", "192.168.1.77"),
    ];
    // Even a VPN tunnel holding the default route is skipped for the LAN address.
    assert_eq!(pick_address(&addrs, Some("tun0")), Some("192.168.1.77".parse().unwrap()));
    assert_eq!(pick_address(&addrs, None), Some("192.168.1.77".parse().unwrap()));
    // Only virtual interfaces: no line at all.
    assert_eq!(pick_address(&addrs[..5], None), None);
    assert_eq!(pick_address(&[a("virbr0", "fd00::1")], None), None);
}

#[test]
fn ipv6_only_uses_a_routable_address_never_link_local() {
    let addrs = vec![a("lo", "::1"), a("eth0", "fe80::abcd"), a("eth0", "2001:db8::7")];
    assert_eq!(pick_address(&addrs, Some("eth0")), Some("2001:db8::7".parse().unwrap()));
    assert_eq!(pick_address(&[a("lo", "127.0.0.1"), a("eth0", "fe80::1"), a("eth0", "169.254.3.4")], Some("eth0")), None);
}

#[test]
fn the_connect_line_is_plain_and_refuses_odd_names() {
    assert_eq!(connect_line("alex", "192.168.1.50".parse().unwrap()).as_deref(), Some("ssh alex@192.168.1.50"));
    assert_eq!(connect_line("svc-user.1", "2001:db8::7".parse().unwrap()).as_deref(), Some("ssh svc-user.1@2001:db8::7"));
    assert_eq!(connect_line("", "10.0.0.2".parse().unwrap()), None);
    assert_eq!(connect_line("a b", "10.0.0.2".parse().unwrap()), None);
    assert_eq!(connect_line("x;rm", "10.0.0.2".parse().unwrap()), None);
}

#[test]
fn the_live_line_has_the_expected_shape() {
    // No fixed user or address: only the shape is checked on whatever machine runs this.
    if let Some(line) = connect_command_live() {
        let rest = line.strip_prefix("ssh ").expect("starts with ssh");
        let (user, host) = rest.split_once('@').expect("user@host");
        assert!(!user.is_empty());
        assert!(host.parse::<IpAddr>().is_ok(), "{host}");
    }
}
