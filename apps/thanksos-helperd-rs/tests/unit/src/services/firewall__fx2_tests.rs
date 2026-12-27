// Tests moved from src/services/firewall.rs (module `fx2_tests`). Compiled only in test builds.
use super::*;
use crate::runner::{Io, Output, Runner};
use crate::testing::{ok, temp_root, Bench};
use std::sync::Mutex;

type Fields = HashMap<&'static str, ZValue<'static>>;

/// Stateful fake `nft` + `ip` runner that stores the last loaded nftables table in memory.
struct FakeNftRunner {
    live_table: Mutex<Option<String>>,
    ip_json: Mutex<String>,
    calls: Mutex<Vec<String>>,
}

impl FakeNftRunner {
    fn new(live_active: bool, ip_json: &str) -> Arc<Self> {
        let initial = if live_active {
            Some("table inet thanksos_firewall {\n    chain input {\n        type filter hook input priority filter; policy drop;\n    }\n}\n".into())
        } else {
            None
        };
        Arc::new(Self {
            live_table: Mutex::new(initial),
            ip_json: Mutex::new(ip_json.into()),
            calls: Mutex::new(Vec::new()),
        })
    }

    fn table(&self) -> String {
        self.live_table.lock().unwrap().clone().unwrap_or_default()
    }

    fn lines(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Runner for FakeNftRunner {
    fn run_io(&self, tool: Tool, args: &[&str], io: Io<'_>) -> std::result::Result<Output, String> {
        self.calls.lock().unwrap().push(format!("{tool:?} {}", args.join(" ")));
        if tool == Tool::Ip {
            return ok(&self.ip_json.lock().unwrap());
        }
        if tool == Tool::Conntrack {
            return Err("conntrack not installed in fake runner".into());
        }
        assert_eq!(tool, Tool::Nft);
        match args {
            ["list", "table", "inet", "thanksos_firewall"] => {
                if let Some(ref t) = *self.live_table.lock().unwrap() {
                    ok(t)
                } else {
                    Ok(Output {
                        ok: false,
                        code: Some(1),
                        stdout: String::new(),
                        stderr: "Error: No such file or directory\nlist table inet thanksos_firewall\n".into(),
                    })
                }
            }
            ["-f", "-"] => {
                let script = io.stdin.unwrap_or("");
                if script.contains("delete table inet thanksos_firewall") {
                    *self.live_table.lock().unwrap() = None;
                } else {
                    *self.live_table.lock().unwrap() = Some(script.to_string());
                }
                ok("")
            }
            _ => panic!("unexpected nft args: {args:?}"),
        }
    }
}

fn setup(tag: &str, live_active: bool, ip_json: &'static str) -> (crate::testing::TempRoot, Bench, Arc<FakeNftRunner>) {
    let r = temp_root(tag);
    r.write(
        THANKSOS_FW_CONF,
        r#"{"enabled":true,"loglevel":"low","default_input":"drop","default_output":"accept","default_forward":"drop","ipv6":true}"#,
    );
    for (n, st) in [("lan0", "up"), ("wlan0", "up"), ("lo", "unknown")] {
        r.write(&format!("/sys/class/net/{n}/operstate"), st);
    }
    r.write(
        &format!("{THANKSOS_FW_APPS}/thanksos-fw-sharing"),
        "[File and Printer Sharing]\ntitle=File sharing\nports=445/tcp\n\n[Network Discovery]\nports=3702/udp\n",
    );
    r.write(&format!("{THANKSOS_FW_APPS}/thanksos-fw-web"), "[Web]\ntitle=Web\nports=80/tcp\n");
    let run = FakeNftRunner::new(live_active, ip_json);
    let b = Bench::new(&r.config(), Arc::new(Firewall::new(r.config(), run.clone())));
    (r, b, run)
}

#[test]
fn kill_switch_allow_lan_blocks_lan_dns_above_lan_allow() {
    let (_r, b, run) = setup(
        "fx2-ks-dns",
        true,
        r#"[{"ifname":"lan0","addr_info":[{"local":"192.168.1.5","prefixlen":24}]}]"#,
    );
    let opts = Fields::from([
        ("vpn_name", "Proton".into()),
        ("allow_lan", true.into()),
        ("interfaces", vec!["wg0"].into()),
    ]);
    b.call("SetVpnKillSwitch", &(true, opts)).unwrap();
    let nft = run.table();
    let wg_pos = nft.lines().position(|l| l.contains("oifname \"wg0\" accept")).expect("tunnel allow");
    let dns_tcp_pos = nft
        .lines()
        .position(|l| l.contains("ip daddr 192.168.0.0/16 tcp dport { 53, 853, 137, 5353, 5355 } drop"))
        .expect("IPv4 TCP LAN DNS/DoT/NBNS/mDNS/LLMNR drop");
    let dns_udp_pos = nft
        .lines()
        .position(|l| l.contains("ip daddr 192.168.0.0/16 udp dport { 53, 853, 137, 5353, 5355 } drop"))
        .expect("IPv4 UDP LAN DNS/DoT/NBNS/mDNS/LLMNR drop");
    let lan_allow_pos = nft
        .lines()
        .position(|l| l.contains("ip daddr 192.168.0.0/16 accept"))
        .expect("IPv4 LAN allow");
    let final_drop_pos = nft
        .lines()
        .position(|l| l.trim().starts_with("drop comment \"thanksos-ks-deny VPN Kill Switch (Proton): block outside VPN\""))
        .expect("final kill-switch drop");
    let out_start = nft.lines().position(|l| l.trim().starts_with("chain output")).expect("chain output");
    let out_estab_pos = nft
        .lines()
        .enumerate()
        .skip(out_start)
        .find(|(_, l)| l.contains("ct state established,related accept"))
        .map(|(i, _)| i)
        .expect("output ct state established,related accept");
    assert!(wg_pos < dns_tcp_pos && wg_pos < dns_udp_pos, "tunnel allow must precede LAN DNS drop");
    assert!(dns_tcp_pos < lan_allow_pos && dns_udp_pos < lan_allow_pos, "LAN DNS drop must precede LAN allow");
    assert!(lan_allow_pos < final_drop_pos, "LAN allow must precede final outbound drop");
    assert!(final_drop_pos < out_estab_pos, "killswitch-deny MUST precede ct state established,related accept:\n{nft}");

    // Forward chain also enforces non-VPN egress drop before ct state established,related accept.
    let fwd_start = nft.lines().position(|l| l.trim().starts_with("chain forward")).expect("chain forward");
    let fwd_drop_pos = nft
        .lines()
        .enumerate()
        .skip(fwd_start)
        .find(|(_, l)| l.contains("oifname != \"wg0\" drop comment \"thanksos-ks-fwd-deny\""))
        .map(|(i, _)| i)
        .expect("forward kill-switch drop");
    let fwd_estab_pos = nft
        .lines()
        .enumerate()
        .skip(fwd_start)
        .find(|(_, l)| l.contains("ct state established,related accept"))
        .map(|(i, _)| i)
        .expect("forward ct state established,related accept");
    assert!(fwd_drop_pos < fwd_estab_pos, "forward kill-switch drop must precede established,related:\n{nft}");

    let dns6_tcp_pos = nft
        .lines()
        .position(|l| l.contains("ip6 daddr fc00::/7 tcp dport { 53, 853, 137, 5353, 5355 } drop"))
        .expect("IPv6 TCP LAN DNS drop");
    let dns6_udp_pos = nft
        .lines()
        .position(|l| l.contains("ip6 daddr fc00::/7 udp dport { 53, 853, 137, 5353, 5355 } drop"))
        .expect("IPv6 UDP LAN DNS drop");
    let lan6_pos = nft
        .lines()
        .position(|l| l.contains("ip6 daddr fc00::/7 accept"))
        .expect("IPv6 LAN allow");
    assert!(dns6_tcp_pos < lan6_pos && dns6_udp_pos < lan6_pos, "IPv6 LAN DNS drop must precede IPv6 LAN allow");
}

#[test]
fn kill_switch_verifies_live_nft_and_set_enabled_false_clears_atomically() {
    // config.json has enabled=true, but live nft table is missing/inactive!
    let (_r, b, run) = setup("fx2-ks-live", false, "[]");
    b.call("SetVpnKillSwitch", &(true, Fields::from([("allow_lan", false.into())]))).unwrap();
    assert!(run.lines().contains(&"Nft -f -".to_string()), "must load nft table when live status is inactive");
    assert_eq!(b.json("GetVpnKillSwitch", &())["active"], true);

    // SetEnabled(false) must atomically clear kill_switch rules & state and flush table.
    b.call("SetEnabled", &(false, Vec::<Fields>::new())).unwrap();
    let ks = b.json("GetVpnKillSwitch", &());
    assert_eq!(ks["active"], false);
    assert_eq!(ks["configured"], false);
    assert!(run.table().is_empty(), "live nft table must be deleted when disabled");
}

#[test]
fn split_file_sharing_and_network_discovery_and_recompute_lan_cidrs() {
    let (_r, b, run) = setup(
        "fx2-split-uuid",
        true,
        r#"[{"ifname":"wlan0","addr_info":[{"local":"192.168.10.20","prefixlen":24}]}]"#,
    );
    // Set wlan0 private via connection UUID.
    b.call("SetConnectionCategory", &("uuid-home-1", "wlan0", "private")).unwrap();
    // Turning on Network Discovery MUST NOT open File and Printer Sharing (TCP 445).
    b.call("SetNetworkDiscovery", &(true,)).unwrap();
    let disc_on = match b.call("GetNetworkDiscovery", &()).unwrap().reply { Reply::Bool(v) => v, _ => false };
    let smb_on = match b.call("GetFileSharing", &()).unwrap().reply { Reply::Bool(v) => v, _ => false };
    assert!(disc_on && !smb_on);
    assert!(run.table().contains("udp dport 3702 accept"));
    assert!(!run.table().contains("tcp dport 445 accept"));

    // Now turn on File Sharing and roam to a new subnet on the same home UUID -> LAN CIDRs must recompute.
    b.call("SetFileSharing", &(true,)).unwrap();
    assert!(run.table().contains("ip saddr 192.168.10.0/24 tcp dport 445 accept"));
    *run.ip_json.lock().unwrap() = r#"[{"ifname":"wlan0","addr_info":[{"local":"10.42.0.9","prefixlen":24}]}]"#.into();
    b.call("ReconcileInterface", &("wlan0", "uuid-home-1")).unwrap();
    let rules_after = run.table();
    assert!(
        rules_after.contains("ip saddr 10.42.0.0/24 tcp dport 445 accept")
            && !rules_after.contains("192.168.10.0/24"),
        "{rules_after}"
    );

    // Roaming to an unknown public café Wi-Fi UUID defaults to public and strips all private rules.
    b.call("ReconcileInterface", &("wlan0", "uuid-cafe-99")).unwrap();
    assert_eq!(b.json("GetState", &())["categories"]["wlan0"], "public");
    assert!(!run.table().contains("tcp dport 445 accept"));
    assert!(!run.table().contains("udp dport 3702 accept"));

    // Returning to home UUID restores private category and rules; SetAllPublic revokes everything.
    b.call("ReconcileInterface", &("wlan0", "uuid-home-1")).unwrap();
    assert_eq!(b.json("GetState", &())["categories"]["wlan0"], "private");
    assert!(run.table().contains("ip saddr 10.42.0.0/24 tcp dport 445 accept"));
    b.call("SetAllPublic", &()).unwrap();
    assert_eq!(b.json("GetState", &())["categories"]["wlan0"], "public");
    assert!(!run.table().contains("tcp dport 445 accept"));
}

#[test]
fn polkit_promotes_policy_weakening_firewall_ops_to_switch() {
    let (_r, b, _run) = setup(
        "fx2-polkit",
        true,
        r#"[{"ifname":"lan0","addr_info":[{"local":"10.1.2.3","prefixlen":24}]}]"#,
    );
    // 1. SetNetworkCategory private -> SWITCH, public -> CHANGE
    b.call("SetNetworkCategory", &("lan0", "private")).unwrap();
    b.call("SetNetworkCategory", &("lan0", "public")).unwrap();
    // 2. Broad AddRule (in+allow, no port) -> SWITCH; narrow port 80 on private -> CHANGE; narrow port 80 on public -> SWITCH
    let broad = Fields::from([("name", "Wide Open".into()), ("direction", "in".into()), ("action", "allow".into())]);
    b.call("AddRule", &(broad,)).unwrap();
    let narrow_priv = Fields::from([
        ("name", "HTTP Priv".into()),
        ("direction", "in".into()),
        ("action", "allow".into()),
        ("protocol", "tcp".into()),
        ("local_ports", "80".into()),
        ("profiles", vec!["private"].into()),
    ]);
    b.call("AddRule", &(narrow_priv,)).unwrap();
    let narrow_pub = Fields::from([
        ("name", "HTTP Pub".into()),
        ("direction", "in".into()),
        ("action", "allow".into()),
        ("protocol", "tcp".into()),
        ("local_ports", "80".into()),
        ("profiles", vec!["public"].into()),
    ]);
    b.call("AddRule", &(narrow_pub,)).unwrap();
    // 3. Wide `limit` rule on private -> SWITCH; disabled wide allow -> CHANGE, then enabling it -> SWITCH!
    let wide_limit = Fields::from([
        ("name", "Wide Limit".into()),
        ("direction", "in".into()),
        ("action", "limit".into()),
        ("protocol", "tcp".into()),
        ("local_ports", "1:65535".into()),
        ("profiles", vec!["private"].into()),
    ]);
    b.call("AddRule", &(wide_limit,)).unwrap();
    let disabled_wide = Fields::from([
        ("name", "Dormant Wide".into()),
        ("direction", "in".into()),
        ("action", "allow".into()),
        ("enabled", false.into()),
    ]);
    let dormant_id = b.text("AddRule", &(disabled_wide,));
    b.call("SetRulesEnabled", &(vec![dormant_id.as_str()], true)).unwrap();
    // 4. Adding a deny rule -> CHANGE; modifying/disabling/deleting that deny rule -> SWITCH!
    let deny_rule = Fields::from([
        ("name", "Block Bad".into()),
        ("direction", "in".into()),
        ("action", "deny".into()),
        ("protocol", "tcp".into()),
        ("local_ports", "23".into()),
        ("profiles", vec!["private"].into()),
    ]);
    let deny_id = b.text("AddRule", &(deny_rule.clone(),));
    let mut deny_upd = deny_rule;
    deny_upd.insert("local_ports", "24".into());
    b.call("UpdateRule", &(deny_id.as_str(), deny_upd)).unwrap();
    b.call("SetRulesEnabled", &(vec![deny_id.as_str()], false)).unwrap();
    b.call("DeleteRule", &(deny_id.as_str(),)).unwrap();
    // 5. SetLogging off -> SWITCH; low -> CHANGE
    b.call("SetLogging", &("off",)).unwrap();
    b.call("SetLogging", &("low",)).unwrap();
    // 6. Wide UpdateAppProfile (1:65535/tcp) -> SWITCH; narrow (8080/tcp) -> CHANGE
    b.call("UpdateAppProfile", &("Web", "1:65535/tcp")).unwrap();
    b.call("UpdateAppProfile", &("Web", "8080/tcp")).unwrap();
    // 7. ReconcileInterface -> SWITCH (non-root cannot promote public->private in cached CHANGE window)
    b.call("ReconcileInterface", &("lan0", "uuid-1")).unwrap();

    let asked: Vec<String> = b.auth.asked.lock().unwrap().iter().map(|(a, _)| a.clone()).collect();
    assert_eq!(
        asked,
        vec![
            SWITCH, CHANGE,
            SWITCH, CHANGE, SWITCH,
            SWITCH, CHANGE, SWITCH,
            CHANGE, SWITCH, SWITCH, SWITCH,
            SWITCH, CHANGE,
            SWITCH, CHANGE,
            SWITCH,
        ]
    );
}
