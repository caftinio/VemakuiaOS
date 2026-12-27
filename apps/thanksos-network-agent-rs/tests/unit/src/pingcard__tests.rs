// Tests moved from src/pingcard.rs (module `tests`). Compiled only in test builds.
    use super::*;

    const ROUTE: &str = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
wlp3s0\t00000000\t0102A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
enp42s0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
enp42s0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";

    #[test]
    fn test_default_gateway_lowest_metric_and_byte_order() {
        assert_eq!(
            parse_default_gateway(ROUTE),
            Some(("enp42s0".to_string(), Ipv4Addr::new(192, 168, 1, 1)))
        );
        // Link-local route only, header only, junk: no gateway.
        let only_lan = ROUTE.lines().take(1).chain(ROUTE.lines().skip(3)).collect::<Vec<_>>().join("\n");
        assert_eq!(parse_default_gateway(&only_lan), None);
        assert_eq!(parse_default_gateway(""), None);
        assert_eq!(parse_default_gateway("Iface\nbad line here\n"), None);
        // A default route without the gateway flag (point-to-point) is skipped.
        let p2p = "h\nppp0\t00000000\t00000000\t0001\t0\t0\t0\t00000000\t0\t0\t0\n";
        assert_eq!(parse_default_gateway(p2p), None);
    }

    #[test]
    fn test_link_speed_and_labels() {
        assert_eq!(parse_link_speed("1000\n"), Some(1000));
        assert_eq!(parse_link_speed("-1\n"), None);
        assert_eq!(parse_link_speed("0"), None);
        assert_eq!(parse_link_speed("fast"), None);
        assert_eq!(format_speed(100), "100 Mbps");
        assert_eq!(format_speed(1000), "1000 Mbps");
        assert_eq!(format_speed(2500), "2.5 Gbps");
        assert_eq!(format_speed(10000), "10 Gbps");
        assert_eq!(link_label(Some("enp5s0"), None, Some(1000)), "Ethernet \u{b7} 1000 Mbps");
        assert_eq!(link_label(Some("wlp3s0"), Some(72), None), "Wi-Fi \u{b7} 72%");
        assert_eq!(link_label(Some("enp5s0"), None, None), "Ethernet");
        assert_eq!(link_label(None, None, None), "No default route");
    }

    #[test]
    fn test_parse_ping_iputils_busybox_and_total_loss() {
        let ok = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\
64 bytes from 1.1.1.1: icmp_seq=1 ttl=59 time=9.42 ms\n\n\
--- 1.1.1.1 ping statistics ---\n\
3 packets transmitted, 3 received, 0% packet loss, time 402ms\n\
rtt min/avg/max/mdev = 9.427/9.456/9.505/0.034 ms\n";
        let r = parse_ping_output(ok).unwrap();
        assert_eq!(r.rtt_ms, Some(9.456));
        assert_eq!(r.jitter_ms, Some(0.034));
        assert_eq!(r.loss_pct, 0.0);

        let lossy = "3 packets transmitted, 2 received, 33.3333% packet loss, time 405ms\n\
rtt min/avg/max/mdev = 15.786/16.055/16.255/0.197 ms\n";
        let r = parse_ping_output(lossy).unwrap();
        assert!((r.loss_pct - 33.3333).abs() < 1e-6);
        assert_eq!(rtt_tier(&r, false), Tier::Bad);
        assert_eq!(value_text(&r), "16 ms \u{b7} 33%");

        let busybox = "3 packets transmitted, 3 packets received, 0% packet loss\n\
round-trip min/avg/max = 0.300/0.400/0.500 ms\n";
        let r = parse_ping_output(busybox).unwrap();
        assert_eq!(r.rtt_ms, Some(0.4));
        assert!((r.jitter_ms.unwrap() - 0.1).abs() < 1e-9);

        let dead = "3 packets transmitted, 0 received, 100% packet loss, time 2050ms\n";
        let r = parse_ping_output(dead).unwrap();
        assert!(r.timed_out());
        assert_eq!(value_text(&r), "timeout");
        assert_eq!(rtt_tier(&r, true), Tier::Bad);

        assert_eq!(parse_ping_output("ping: unknown host"), None);
        assert_eq!(parse_ping_output(""), None);
    }

    #[test]
    fn test_tcp_aggregation() {
        let r = aggregate_tcp(&[Some(26.0), Some(28.0), Some(27.0)]);
        assert_eq!(r.rtt_ms, Some(27.0));
        assert!((r.jitter_ms.unwrap() - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(r.loss_pct, 0.0);
        let r = aggregate_tcp(&[Some(40.0), None, Some(50.0)]);
        assert_eq!(r.rtt_ms, Some(45.0));
        assert!((r.loss_pct - 100.0 / 3.0).abs() < 1e-9);
        let r = aggregate_tcp(&[None, None, None]);
        assert!(r.timed_out());
        assert_eq!(r.loss_pct, 100.0);
        assert!(aggregate_tcp(&[]).timed_out());
    }

    #[test]
    fn test_tiers_and_text() {
        let r = |ms: f64| ProbeResult { rtt_ms: Some(ms), jitter_ms: Some(0.5), loss_pct: 0.0 };
        assert_eq!(rtt_tier(&r(29.9), false), Tier::Good);
        assert_eq!(rtt_tier(&r(30.0), false), Tier::Fair);
        assert_eq!(rtt_tier(&r(75.0), false), Tier::Fair);
        assert_eq!(rtt_tier(&r(75.1), false), Tier::Bad);
        assert_eq!(rtt_tier(&r(0.4), true), Tier::Good);
        assert_eq!(rtt_tier(&r(6.0), true), Tier::Fair);
        assert_eq!(rtt_tier(&r(31.0), true), Tier::Bad);
        assert_eq!(format_ms(0.43), "0.4 ms");
        assert_eq!(format_ms(0.034), "<0.1 ms");
        assert_eq!(format_ms(12.4), "12 ms");
        assert_eq!(summary_text(&r(9.0)), "Jitter 0.5 ms \u{b7} 0% loss");
        assert_eq!(jitter_tier(&r(9.0)), Tier::Good);
        let jit = ProbeResult { rtt_ms: Some(9.0), jitter_ms: Some(8.0), loss_pct: 0.0 };
        assert_eq!(jitter_tier(&jit), Tier::Fair);
        let lossy = ProbeResult { rtt_ms: Some(9.0), jitter_ms: Some(0.1), loss_pct: 33.0 };
        assert_eq!(jitter_tier(&lossy), Tier::Bad);
    }

    #[test]
    fn test_targets_and_mock_board_lifecycle() {
        let t = targets(None);
        assert_eq!(t.len(), 6);
        assert!(t[0].router && t[0].host.is_empty());
        assert_eq!(t[PRIMARY].host, "1.1.1.1");
        assert!(t.iter().filter(|x| matches!(x.method, Method::Tcp(443))).count() == 3);

        let notify: Notify = Arc::new(|| {});
        let mut b = PingBoard::new(true);
        let st = NetState::mock_fixture();
        let c = b.card(&st);
        assert_eq!(c.button, BTN_FIRST);
        assert!(c.rows.iter().all(|r| r.tier.is_none()));
        assert!(b.wait_ms(Instant::now()).is_none(), "hidden board never schedules work");

        assert!(b.start_round(&notify));
        assert!(b.take_dirty());
        let c = b.card(&st);
        assert_eq!(c.button, BTN_AGAIN);
        assert_eq!(c.link, "Ethernet \u{b7} 1000 Mbps");
        assert_eq!(c.rows[0].value, "0.4 ms");
        assert_eq!(c.rows[0].tier, Some(Tier::Good));
        assert_eq!(c.rows[3].tier, Some(Tier::Fair));
        assert_eq!(c.rows[5].tier, Some(Tier::Bad));
        assert_eq!(c.summary.as_ref().map(|s| s.0.as_str()), Some("Jitter 0.8 ms \u{b7} 0% loss"));
        let js = b.status_json(&st);
        assert_eq!(js["rows"][1]["method"], "tcp:443");
        assert_eq!(js["rows"][5]["tier"], "bad");

        b.stop();
        assert!(!b.is_active());
        assert!(!b.auto_due(Instant::now() + AUTO_REFRESH * 2));
        assert!(b.wait_ms(Instant::now()).is_none());
    }

    #[test]
    fn test_live_round_thread_result_and_drop_after_stop() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // Closed localhost port: connect is refused at once, no external traffic.
        let mut b = PingBoard::new(false);
        b.targets = vec![
            Target { label: "Router", host: String::new(), method: Method::Icmp, router: true },
            Target { label: "Local", host: "127.0.0.1".into(), method: Method::Tcp(1), router: false },
        ];
        b.lock().slots.truncate(2);
        let hits = Arc::new(AtomicUsize::new(0));
        let h2 = Arc::clone(&hits);
        let notify: Notify = Arc::new(move || {
            h2.fetch_add(1, Ordering::SeqCst);
        });
        b.launch(&notify);
        assert!(b.is_active());
        let c = b.card(&NetState::default());
        assert_eq!(c.rows[0].value, "no route");
        let t0 = Instant::now();
        while b.running() && t0.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!b.running());
        assert!(b.take_dirty());
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let c = b.card(&NetState::default());
        assert_eq!(c.rows[1].value, "timeout");
        assert_eq!(c.rows[1].tier, Some(Tier::Bad));
        assert_eq!(c.button, BTN_AGAIN);
        assert!(b.wait_ms(Instant::now()).is_none(), "launch alone schedules no auto refresh");

        // Closed right after starting: whatever the thread reports later is dropped.
        b.launch(&notify);
        b.stop();
        thread::sleep(Duration::from_millis(200));
        assert!(!b.take_dirty());
        assert!(!b.running());
    }

    /// Manual smoke test against the real network: `cargo test -p thanksos-network-agent-rs
    /// live_probe_smoke -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_probe_smoke() {
        let notify: Notify = Arc::new(|| {});
        let mut b = PingBoard::new(false);
        assert!(b.start_round(&notify));
        let t0 = Instant::now();
        while b.running() && t0.elapsed() < Duration::from_secs(8) {
            thread::sleep(Duration::from_millis(50));
        }
        println!("{:#}", b.status_json(&NetState::default()));
        assert!(!b.running());
    }
