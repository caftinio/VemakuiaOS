// Tests moved from src/network_pages.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use std::cell::RefCell;

    struct MockNetworkBackend {
        state: RefCell<NetworkFullState>,
    }

    impl MockNetworkBackend {
        fn sample() -> Self {
            Self {
                state: RefCell::new(NetworkFullState {
                    ethernet: vec![EthernetAdapter {
                        iface: "enp5s0".into(),
                        conn_name: "Wired connection 1".into(),
                        conn_uuid: "uuid-eth-1".into(),
                        state: "Connected".into(),
                        connected: true,
                        speed: "2.5 Gbps".into(),
                        ipv4: "192.168.1.50/24".into(),
                        ipv6: String::new(),
                        gateway: "192.168.1.1".into(),
                        dns: "1.1.1.1".into(),
                        mac: "AA:BB:CC:DD:EE:FF".into(),
                        driver: "r8169".into(),
                        ipv4_method: "auto".into(),
                        metered: false,
                        profile: "public".into(),
                    }],
                    wifi: WifiState {
                        has_adapter: true,
                        iface: "wlan0".into(),
                        enabled: true,
                        networks: vec![WifiAp {
                            ssid: "HomeNet".into(),
                            signal: 88,
                            security: "WPA2".into(),
                            in_use: true,
                            saved: true,
                            band: "5 GHz".into(),
                        }],
                        saved_ssids: vec!["HomeNet".into()],
                    },
                    airplane: AirplaneState {
                        airplane_on: false,
                        wifi_present: true,
                        wifi_on: true,
                        wifi_hard: false,
                        bt_present: true,
                        bt_on: true,
                        bt_hard: false,
                        wwan_present: false,
                        wwan_on: false,
                    },
                    hotspot: HotspotState {
                        has_ap_adapter: true,
                        wifi_iface: "wlan0".into(),
                        active: false,
                        ssid: "THANKSOS-Hotspot".into(),
                        password: String::new(),
                        band: "2.4 GHz".into(),
                        source_iface: "enp5s0".into(),
                        available_sources: vec!["enp5s0".into()],
                    },
                    vpn: VpnState {
                        connections: vec![VpnConn {
                            name: "wg0".into(),
                            uuid: "uuid-wg-1".into(),
                            vpn_type: "WireGuard".into(),
                            active: false,
                            metered: false,
                        }],
                    },
                    proxy: ProxyState::default(),
                }),
            }
        }
    }

    impl NetworkBackend for MockNetworkBackend {
        fn load_full(&self) -> NetworkFullState {
            self.state.borrow().clone()
        }
        fn eth_connect(&self, iface: &str, connect: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(a) = s.ethernet.iter_mut().find(|a| a.iface == iface) {
                a.connected = connect;
                a.state = if connect {
                    "Connected".into()
                } else {
                    "Disconnected".into()
                };
            }
            Ok("ok".into())
        }
        fn eth_set_metered(&self, uuid: &str, metered: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(a) = s.ethernet.iter_mut().find(|a| a.conn_uuid == uuid) {
                a.metered = metered;
            }
            Ok("ok".into())
        }
        fn eth_set_profile(&self, uuid: &str, private: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(a) = s.ethernet.iter_mut().find(|a| a.conn_uuid == uuid) {
                a.profile = if private {
                    "private".into()
                } else {
                    "public".into()
                };
            }
            Ok("ok".into())
        }
        fn eth_apply_ip(
            &self,
            uuid: &str,
            manual: bool,
            ip_cidr: &str,
            gw: &str,
            dns: &str,
        ) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(a) = s.ethernet.iter_mut().find(|a| a.conn_uuid == uuid) {
                a.ipv4_method = if manual { "manual".into() } else { "auto".into() };
                if manual {
                    a.ipv4 = ip_cidr.into();
                    a.gateway = gw.into();
                    a.dns = dns.into();
                }
            }
            Ok("ok".into())
        }
        fn wifi_set_enabled(&self, on: bool) -> Result<String, String> {
            self.state.borrow_mut().wifi.enabled = on;
            Ok("ok".into())
        }
        fn wifi_scan(&self) -> Result<String, String> {
            Ok("ok".into())
        }
        fn wifi_connect(&self, ssid: &str, _password: Option<&str>) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            for n in &mut s.wifi.networks {
                n.in_use = n.ssid == ssid;
            }
            Ok("ok".into())
        }
        fn wifi_disconnect(&self, _iface: &str) -> Result<String, String> {
            for n in &mut self.state.borrow_mut().wifi.networks {
                n.in_use = false;
            }
            Ok("ok".into())
        }
        fn wifi_forget(&self, ssid: &str) -> Result<String, String> {
            self.state
                .borrow_mut()
                .wifi
                .saved_ssids
                .retain(|x| x != ssid);
            Ok("ok".into())
        }
        fn airplane_set_all(&self, on: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            s.airplane.airplane_on = on;
            s.airplane.wifi_on = !on;
            s.airplane.bt_on = !on;
            Ok("ok".into())
        }
        fn radio_set(&self, kind: &str, on: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            match kind {
                "wifi" => s.airplane.wifi_on = on,
                "bluetooth" => s.airplane.bt_on = on,
                "wwan" => s.airplane.wwan_on = on,
                _ => {}
            }
            s.airplane.airplane_on = !s.airplane.wifi_on && !s.airplane.bt_on;
            Ok("ok".into())
        }
        fn hotspot_set(
            &self,
            active: bool,
            _iface: &str,
            ssid: &str,
            pass: &str,
            band: &str,
        ) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            s.hotspot.active = active;
            s.hotspot.ssid = ssid.into();
            s.hotspot.password = pass.into();
            s.hotspot.band = band.into();
            Ok("ok".into())
        }
        fn vpn_toggle(&self, uuid: &str, connect: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(v) = s.vpn.connections.iter_mut().find(|c| c.uuid == uuid) {
                v.active = connect;
            }
            Ok("ok".into())
        }
        fn vpn_remove(&self, uuid: &str) -> Result<String, String> {
            self.state
                .borrow_mut()
                .vpn
                .connections
                .retain(|c| c.uuid != uuid);
            Ok("ok".into())
        }
        fn vpn_set_metered(&self, uuid: &str, metered: bool) -> Result<String, String> {
            let mut s = self.state.borrow_mut();
            if let Some(v) = s.vpn.connections.iter_mut().find(|c| c.uuid == uuid) {
                v.metered = metered;
            }
            Ok("ok".into())
        }
        fn vpn_import(&self, path: &str) -> Result<String, String> {
            self.state.borrow_mut().vpn.connections.push(VpnConn {
                name: Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("imported")
                    .into(),
                uuid: "uuid-new".into(),
                vpn_type: "WireGuard".into(),
                active: false,
                metered: false,
            });
            Ok("ok".into())
        }
        fn proxy_apply(&self, st: &ProxyState) -> Result<String, String> {
            self.state.borrow_mut().proxy = st.clone();
            Ok("ok".into())
        }
    }

    #[test]
    fn parsers_handle_ethernet_wifi_rfkill_vpn() {
        let dev_show = "\
GENERAL.DEVICE:enp5s0
GENERAL.TYPE:ethernet
GENERAL.STATE:100 (connected)
GENERAL.HWADDR:AA:BB:CC:DD:EE:FF
GENERAL.CONNECTION:Wired connection 1
GENERAL.DRIVER:r8169
IP4.ADDRESS[1]:192.168.1.50/24
IP4.GATEWAY:192.168.1.1
IP4.DNS[1]:1.1.1.1
";
        let con_show = "\
connection.uuid:1111-2222
connection.type:802-3-ethernet
connection.interface-name:enp5s0
ipv4.method:manual
connection.metered:yes
connection.zone:trusted
";
        let eth = parse_nmcli_ethernet(dev_show, con_show);
        assert_eq!(eth.len(), 1);
        assert!(eth[0].connected);
        assert_eq!(eth[0].ipv4, "192.168.1.50/24");
        assert_eq!(eth[0].ipv4_method, "manual");
        assert!(eth[0].metered);
        assert_eq!(eth[0].profile, "private");

        let wifi = parse_nmcli_wifi(
            "enabled",
            "wlan0:wifi:connected:HomeNet\n",
            "*:HomeNet:90:WPA2:36\n :GuestNet:45:--:6\n",
            "HomeNet:u1:802-11-wireless:activated\n",
        );
        assert!(wifi.has_adapter);
        assert!(wifi.enabled);
        assert_eq!(wifi.networks.len(), 2);
        assert!(wifi.networks[0].in_use);
        assert_eq!(wifi.networks[0].band, "5 GHz");
        assert!(wifi.networks[0].saved);

        let rf = r#"{"rfkilldevices":[{"type":"wlan","soft":"blocked","hard":"unblocked"},{"type":"bluetooth","soft":"blocked","hard":"unblocked"}]}"#;
        let ap = parse_rfkill_and_nmcli(rf, "");
        assert!(ap.airplane_on);
        assert!(ap.wifi_present && !ap.wifi_on);
        assert!(ap.bt_present && !ap.bt_on);

        let vpn = parse_nmcli_vpn("work-wg:u-wg:wireguard:activated\noffice:u-ovpn:vpn:disconnected\n");
        assert_eq!(vpn.connections.len(), 2);
        assert!(vpn.connections[0].active);
        assert_eq!(vpn.connections[0].vpn_type, "WireGuard");
    }

    #[test]
    fn mock_backend_mutations_never_touch_real_system() {
        let b = MockNetworkBackend::sample();
        b.eth_set_metered("uuid-eth-1", true).unwrap();
        b.eth_set_profile("uuid-eth-1", true).unwrap();
        b.airplane_set_all(true).unwrap();
        assert!(b.load_full().airplane.airplane_on);
        b.radio_set("wifi", true).unwrap();
        assert!(!b.load_full().airplane.airplane_on);
        b.hotspot_set(true, "wlan0", "MyHotspot", "secret123", "5 GHz")
            .unwrap();
        assert!(b.load_full().hotspot.active);
        b.vpn_toggle("uuid-wg-1", true).unwrap();
        assert!(b.load_full().vpn.connections[0].active);
        b.vpn_import("/tmp/test.conf").unwrap();
        assert_eq!(b.load_full().vpn.connections.len(), 2);
        assert!(RealNetworkBackend.airplane_set_all(true).is_err());
    }

    #[test]
    fn proxy_json_and_env_roundtrip_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("thanksos_proxy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let jp = dir.join("proxy.json");
        let ep = dir.join("60-thanksos-proxy.conf");
        let st = ProxyState {
            auto_detect: false,
            use_script: false,
            script_url: String::new(),
            manual_enabled: true,
            host: "10.0.0.2".into(),
            port: "3128".into(),
            bypass: "localhost, 10.0.0.0/8".into(),
        };
        save_proxy_to_paths(&st, &jp, &ep).unwrap();
        let loaded = load_proxy_from_paths(&jp, false);
        assert_eq!(loaded, st);
        let env_txt = fs::read_to_string(&ep).unwrap();
        assert!(env_txt.contains("http_proxy=http://10.0.0.2:3128/"));
        let _ = fs::remove_dir_all(&dir);
    }
