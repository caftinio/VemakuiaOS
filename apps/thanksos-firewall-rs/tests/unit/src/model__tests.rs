// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn bus_calls_are_bounded() {
        // A reply that never comes ends at the deadline.
        let t0 = Instant::now();
        assert_eq!(with_deadline(std::future::pending::<u8>(), Duration::from_millis(60)), None);
        let took = t0.elapsed();
        assert!(took >= Duration::from_millis(60) && took < Duration::from_secs(5), "{took:?}");
        // A quick reply wins and does not wait for the deadline.
        let t0 = Instant::now();
        assert_eq!(with_deadline(std::future::ready(7u8), CHANGE_TIMEOUT), Some(7));
        assert!(t0.elapsed() < Duration::from_secs(1));
        assert!(READ_TIMEOUT < CHANGE_TIMEOUT && READ_TIMEOUT.as_secs() <= 10);
    }

    #[test]
    fn test_port_validation() {
        assert_eq!(check_ports("").unwrap(), "");
        assert_eq!(check_ports("any").unwrap(), "");
        assert_eq!(check_ports("80, 443, 8000-8010").unwrap(), "80,443,8000:8010");
        assert!(check_ports("0").is_err());
        assert!(check_ports("65536").is_err());
        assert!(check_ports("8010-8000").is_err());
        assert!(check_ports("1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16").is_err());
    }

    #[test]
    fn test_address_validation() {
        assert_eq!(check_addresses("any").unwrap(), Vec::<String>::new());
        assert_eq!(
            check_addresses("10.1.2.5/24, 192.0.2.10/32").unwrap(),
            vec!["10.1.2.0/24", "192.0.2.10"]
        );
        assert!(check_addresses("not-an-ip").is_err());
    }

    #[test]
    fn test_allow_port_parsing() {
        let spec = parse_allow_port("any/1714-1764", "Phone Link", "").unwrap();
        assert_eq!(spec.proto, "any");
        assert_eq!(spec.port, "1714:1764");
        assert_eq!(spec.name, "Phone Link");
        assert!(parse_allow_port("icmp/80", "", "").is_err());
        assert!(parse_allow_port("tcp/80", "bad'name", "").is_err());
        assert!(parse_allow_port("tcp/80", "ok", "relative/path").is_err());
    }

    #[test]
    fn test_ss_listener_parser_and_verdicts() {
        let sample = "\
udp   UNCONN 0 0 127.0.0.1:53 0.0.0.0:* users:((\"dns\",pid=100,fd=4))\n\
udp   UNCONN 0 0 0.0.0.0:5353 0.0.0.0:* users:((\"avahi-daemon\",pid=200,fd=5))\n\
tcp   LISTEN 0 128 0.0.0.0:51413 0.0.0.0:* users:((\"torrent-client\",pid=300,fd=6))\n\
tcp   LISTEN 0 128 0.0.0.0:27036 0.0.0.0:* users:((\"game-store\",pid=400,fd=7))\n";
        let socks = parse_ss_listeners(sample);
        assert_eq!(socks.len(), 4);
        assert_eq!(socks[0].scope, "loopback");
        assert_eq!(socks[2].process, "torrent-client");
        assert_eq!(socks[2].pid, Some(300));
        let st = demo_mock_state(true);
        let vs = verdicts(&st, &socks);
        assert_eq!(vs[0].verdict, "not affected");
        assert_eq!(vs[1].verdict, "allowed");
        assert_eq!(vs[2].verdict, "allowed"); // Torrent Client rule
        assert_eq!(vs[3].verdict, "blocked");
    }

    #[test]
    fn test_summary_and_allowed_apps() {
        let st = demo_mock_state(true);
        let apps = allowed_apps(&st);
        assert!(apps.iter().any(|a| a.name == "Torrent Client" && a.private && !a.public));
        assert!(apps.iter().any(|a| a.name == "THANKSOS Phone Link" && !a.private && a.lan_only));
        let j = summary_json(&st, None);
        assert_eq!(j["enabled"], true);
        assert!(j["inbound"].as_array().unwrap().len() >= 10);
        assert!(j["read_error"].is_null());
    }

    #[test]
    fn test_lan_profile_detection_for_phone_link() {
        let st = demo_mock_state(true);
        let hit = lan_profile_for(&st, "any", "1714:1764");
        assert_eq!(hit.map(|p| p.name.as_str()), Some("THANKSOS Phone Link"));
        assert!(lan_profile_for(&st, "tcp", "8080").is_none());
    }

    #[test]
    fn test_export_csv_and_tsv() {
        let txt = export_rows_text(
            &["Name", "Action"],
            &[vec!["Web, \"Main\"".into(), "Allow".into()]],
            true,
        );
        assert_eq!(txt, "Name,Action\n\"Web, \"\"Main\"\"\",Allow\n");
    }

    #[test]
    fn test_summarize_proto_ports_and_update_app_profile_gate() {
        assert_eq!(
            summarize_proto_ports(&[("tcp".into(), 8080), ("tcp".into(), 8443)]),
            ("tcp".into(), "8080, 8443".into())
        );
        assert_eq!(
            summarize_proto_ports(&[("tcp".into(), 51413), ("udp".into(), 51413)]),
            ("any".into(), "51413".into())
        );
        assert_eq!(summarize_proto_ports(&[]), ("any".into(), String::new()));

        // Verify FwClient::update_app_profile respects the read-only gate without ever
        // connecting to the live system D-Bus or triggering polkit AllowInteractiveAuth.
        struct ReadOnlyGuard(bool);
        impl Drop for ReadOnlyGuard {
            fn drop(&mut self) {
                TEST_FORCE_READONLY.with(|c| c.set(self.0));
            }
        }
        let prev = TEST_FORCE_READONLY.with(|c| c.replace(true));
        let _guard = ReadOnlyGuard(prev);
        assert!(change_gate().is_some(), "explicit test read-only gate must be active");
        let client = FwClient { address: None };
        let err = client
            .update_app_profile("TestApp", "8080/tcp")
            .expect_err("gated update_app_profile must refuse before D-Bus connect");
        assert_eq!(err.kind, "AutomationSession");
    }

    #[test]
    fn test_log_line_cannot_forge_columns_or_lines() {
        let line = format_log_line("2026-12-04 10:00:00", "Rule\tX", "ok\r\nFAKE", "a\nb\tc");
        assert_eq!(line, "2026-12-04 10:00:00\tRule X\tok  FAKE\ta b c\n");
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(line.matches('\t').count(), 3);
        assert_eq!(format_log_line("t", "w", "r", ""), "t\tw\tr\n");
    }

    #[test]
    fn test_read_text_capped_refuses_oversized_missing_and_binary_files() {
        let dir = std::env::temp_dir().join(format!("thanksos-firewall-cap-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let ok = dir.join("ok.json");
        fs::write(&ok, "{\"rules\": []}").unwrap();
        assert_eq!(read_text_capped(&ok, 64).unwrap(), "{\"rules\": []}");
        let big = dir.join("big.json");
        fs::write(&big, vec![b' '; 65]).unwrap();
        assert!(read_text_capped(&big, 64).is_err(), "one byte over the cap is refused");
        assert!(read_text_capped(&big, 65).is_ok(), "exactly at the cap is accepted");
        let bin = dir.join("bin.json");
        fs::write(&bin, [0xff, 0xfe, 0x00]).unwrap();
        assert!(read_text_capped(&bin, 64).is_err());
        assert!(read_text_capped(&dir.join("missing.json"), 64).is_err());
        assert!(read_text_capped(&dir, 64).is_err(), "a directory is not a policy file");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_truncated_or_garbage_mock_state_json_is_an_error_not_a_panic() {
        for raw in ["", "{", "[]", "null", "{\"rules\": 5}", "\u{0}garbage"] {
            let _ = serde_json::from_str::<FirewallState>(raw);
        }
        assert!(serde_json::from_str::<FirewallState>("{").is_err());
    }

    #[test]
    fn test_missing_defaults_match_ufw_policy_not_empty_strings() {
        let d = Defaults::default();
        assert_eq!((d.incoming.as_str(), d.outgoing.as_str(), d.routed.as_str()), ("drop", "accept", "drop"));
        let st: FirewallState = serde_json::from_str("{}").expect("an empty object is a valid state");
        assert_eq!(st.defaults.outgoing, "accept", "no defaults object must not read as Block outbound");
        let partial: Defaults = serde_json::from_str("{\"incoming\": \"reject\"}").unwrap();
        assert_eq!((partial.incoming.as_str(), partial.outgoing.as_str()), ("reject", "accept"));
        assert_eq!(demo_mock_state(true).defaults.incoming, "drop");
    }

    #[test]
    fn test_turn_on_plan_upnp_never_opens_all_local_udp_ports() {
        let mut st = demo_mock_state(true);
        st.enabled = false;
        let mut info = HashMap::new();
        info.insert(
            "enp1s0".into(),
            NetInfo {
                name: "enp1s0".into(),
                networks: vec!["10.1.2.0/24".into()],
                addresses: vec!["10.1.2.50".into()],
                state: "UP".into(),
                gateway: "10.1.2.1".into(),
            },
        );
        let plan = turn_on_plan(&st, &[], &info);
        let upnp = plan.iter().find(|p| p.key == "upnp").expect("upnp item");
        assert_eq!(upnp.fields["local_ports"], "1900");
        assert_eq!(upnp.fields["local_addresses"], "239.255.255.250");
        assert!(upnp.fields.get("remote_ports").is_none());
        assert!(
            upnp.commands
                .iter()
                .all(|c| !c.contains("port 1900 to any")),
            "must never open all local UDP ports from sport 1900: {:?}",
            upnp.commands
        );
    }

    #[test]
    fn test_fallback_state_never_fabricates_active_and_reads_state_json() {
        let dir = std::env::temp_dir().join(format!("thanksos-fw-fb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sys/wlan0")).unwrap();
        fs::create_dir_all(dir.join("apps")).unwrap();
        fs::write(dir.join("ufw.conf"), "ENABLED=yes\nLOGLEVEL=low\n").unwrap();
        fs::write(dir.join("default_ufw"), "DEFAULT_INPUT_POLICY=\"DROP\"\n").unwrap();
        fs::write(dir.join("sys/wlan0/operstate"), "up\n").unwrap();
        fs::write(dir.join("state.json"), r#"{"networks":{"wlan0":"private"}}"#).unwrap();
        let st = fallback_state_from(
            "helper unreachable",
            &dir.join("ufw.conf"),
            &dir.join("default_ufw"),
            &dir.join("sys"),
            &dir.join("apps"),
            &dir.join("state.json"),
        );
        assert!(st.enabled);
        assert_eq!(st.status, "unknown", "must never fabricate active from ufw.conf");
        assert!(!st.is_live_active());
        assert_eq!(st.categories.get("wlan0").map(String::as_str), Some("private"));

        // Native /etc/thanksos-firewall/config.json takes precedence over /etc/ufw/ufw.conf,
        // and /etc/thanksos-firewall/applications.d merges ahead of /etc/ufw/applications.d.
        fs::create_dir_all(dir.join("etc/thanksos-firewall/applications.d")).unwrap();
        fs::create_dir_all(dir.join("etc/ufw/applications.d")).unwrap();
        fs::write(
            dir.join("etc/thanksos-firewall/config.json"),
            r#"{"enabled":true,"loglevel":"high","default_input":"reject","default_output":"accept","default_forward":"drop","ipv6":false}"#,
        )
        .unwrap();
        fs::write(dir.join("etc/ufw/ufw.conf"), "ENABLED=no\nLOGLEVEL=low\n").unwrap();
        fs::write(
            dir.join("etc/thanksos-firewall/applications.d/thanksos-fw-web"),
            "[Web]\ntitle=THANKSOS Web\nports=8443/tcp\n",
        )
        .unwrap();
        fs::write(
            dir.join("etc/ufw/applications.d/thanksos-fw-web"),
            "[Web]\ntitle=Old Web\nports=80/tcp\n",
        )
        .unwrap();
        fs::write(
            dir.join("etc/ufw/applications.d/openssh"),
            "[OpenSSH]\ntitle=OpenSSH\nports=22/tcp\n",
        )
        .unwrap();
        let st2 = fallback_state_from_all(
            "helper unreachable",
            &dir.join("etc/thanksos-firewall/config.json"),
            &dir.join("etc/ufw/ufw.conf"),
            &dir.join("default_ufw"),
            &dir.join("sys"),
            &[
                &dir.join("etc/thanksos-firewall/applications.d"),
                &dir.join("etc/ufw/applications.d"),
            ],
            &dir.join("state.json"),
        );
        assert!(st2.enabled);
        assert_eq!(st2.status, "unknown");
        assert_eq!(st2.logging, "high");
        assert_eq!(st2.defaults.incoming, "reject");
        assert!(!st2.ipv6);
        assert_eq!(st2.profiles.len(), 2);
        let web_p = st2.profiles.iter().find(|p| p.name == "Web").expect("Web profile");
        assert_eq!(web_p.ports, "8443/tcp", "thanksos-firewall/applications.d must override ufw/applications.d");
        assert!(st2.profiles.iter().any(|p| p.name == "OpenSSH"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_verdicts_gate_on_live_status_default_policy_and_active_rules() {
        let sock = ListeningSocket {
            proto: "tcp".into(),
            address: "0.0.0.0".into(),
            port: 8080,
            process: "srv".into(),
            pid: Some(42),
            scope: "all".into(),
        };
        let mut st = demo_mock_state(true);
        st.status = "inactive".into();
        assert_eq!(verdicts(&st, std::slice::from_ref(&sock))[0].verdict, "allowed");

        st.status = "unknown".into();
        assert_eq!(verdicts(&st, std::slice::from_ref(&sock))[0].verdict, "unknown");

        st.status = "active".into();
        st.defaults.incoming = "accept".into();
        assert_eq!(verdicts(&st, std::slice::from_ref(&sock))[0].verdict, "allowed");

        st.defaults.incoming = "drop".into();
        st.rules = Some(vec![FwRule {
            id: "r1".into(),
            name: "Waiting rule".into(),
            group: String::new(),
            description: String::new(),
            direction: "in".into(),
            action: "allow".into(),
            protocol: "tcp".into(),
            local_ports: "8080".into(),
            remote_ports: String::new(),
            local_addresses: vec![],
            remote_addresses: vec![],
            profiles: vec!["private".into()],
            app: String::new(),
            program: String::new(),
            interface: String::new(),
            origin: "thanksos-firewall".into(),
            enabled: true,
            status: "waiting".into(),
            route: false,
        }]);
        assert_eq!(verdicts(&st, &[sock])[0].verdict, "blocked", "waiting rules must not count as active");
    }

    #[test]
    fn test_verdicts_respect_block_all_and_explicit_deny_reject_precedence() {
        let tcp_sock = ListeningSocket {
            proto: "tcp".into(),
            address: "0.0.0.0".into(),
            port: 51413,
            process: "torrent".into(),
            pid: Some(10),
            scope: "network".into(),
        };
        let mdns_sock = ListeningSocket {
            proto: "udp".into(),
            address: "0.0.0.0".into(),
            port: 5353,
            process: "avahi".into(),
            pid: Some(11),
            scope: "network".into(),
        };
        let dhcp_sock = ListeningSocket {
            proto: "udp".into(),
            address: "0.0.0.0".into(),
            port: 68,
            process: "dhclient".into(),
            pid: Some(12),
            scope: "network".into(),
        };

        // 1. block_all on private (the only network in demo_mock_state) overrides allow rules,
        //    mDNS, and even default_open, while DHCP client (above block-all) stays allowed.
        let mut st = demo_mock_state(true);
        st.block_all.private = true;
        st.defaults.incoming = "accept".into();
        let vs = verdicts(&st, &[tcp_sock.clone(), mdns_sock.clone(), dhcp_sock.clone()]);
        assert_eq!(vs[0].verdict, "blocked");
        assert_eq!(vs[1].verdict, "blocked");
        assert_eq!(vs[2].verdict, "allowed");

        // 2. Explicit inbound deny/reject overrides both allow rules AND default_open!
        let mut st2 = demo_mock_state(true);
        st2.defaults.incoming = "accept".into();
        st2.rules.as_mut().unwrap().push(FwRule {
            id: "r-deny".into(),
            name: "Block Torrent".into(),
            group: String::new(),
            description: String::new(),
            direction: "in".into(),
            action: "reject".into(),
            protocol: "tcp".into(),
            local_ports: "51413".into(),
            remote_ports: String::new(),
            local_addresses: vec![],
            remote_addresses: vec![],
            profiles: vec!["private".into(), "public".into()],
            app: String::new(),
            program: String::new(),
            interface: String::new(),
            origin: "thanksos-firewall".into(),
            enabled: true,
            status: "active".into(),
            route: false,
        });
        let vs2 = verdicts(&st2, std::slice::from_ref(&tcp_sock));
        assert_eq!(vs2[0].verdict, "blocked");
        assert!(vs2[0].why.contains("Block Torrent"), "{}", vs2[0].why);

        // 3. Partial block-all-public blocks a public-only allow rule even when private network is open.
        let mut st3 = demo_mock_state(true);
        st3.networks.push(NetworkItem {
            name: "wlan0".into(),
            state: "up".into(),
            category: "public".into(),
        });
        st3.block_all.public = true;
        st3.rules = Some(vec![FwRule {
            id: "r-pub".into(),
            name: "Public only 8080".into(),
            group: String::new(),
            description: String::new(),
            direction: "in".into(),
            action: "allow".into(),
            protocol: "tcp".into(),
            local_ports: "8080".into(),
            remote_ports: String::new(),
            local_addresses: vec![],
            remote_addresses: vec![],
            profiles: vec!["public".into()],
            app: String::new(),
            program: String::new(),
            interface: String::new(),
            origin: "thanksos-firewall".into(),
            enabled: true,
            status: "active".into(),
            route: false,
        }]);
        let sock_8080 = ListeningSocket {
            proto: "tcp".into(),
            address: "0.0.0.0".into(),
            port: 8080,
            process: "web".into(),
            pid: Some(13),
            scope: "network".into(),
        };
        assert_eq!(verdicts(&st3, &[sock_8080])[0].verdict, "blocked");
    }

    #[test]
    fn test_turn_on_plan_public_only_never_prechecks_torrent_or_public_profile() {
        let mut st = demo_mock_state(false);
        st.categories.insert("wlan0".into(), "public".into());
        st.networks = vec![NetworkItem {
            name: "wlan0".into(),
            state: "up".into(),
            category: "public".into(),
        }];
        st.profiles.push(AppProfile {
            name: "Torrent Client".into(),
            title: "Torrent Client".into(),
            ports: "51413/tcp|51413/udp".into(),
            ..Default::default()
        });
        let plan = turn_on_plan(&st, &[], &HashMap::new());
        let torrent = plan.iter().find(|p| p.key == "torrent").expect("torrent item");
        assert!(!torrent.on, "Torrent Client must default off when only Public networks exist");
        assert_eq!(torrent.fields["profiles"], json!(["private"]));
    }
