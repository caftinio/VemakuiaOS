// Tests moved from src/nm_dbus.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_extract_needed_keys_wifi_and_vpn() {
    let mut conn: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();
    let mut wsec = HashMap::new();
    wsec.insert(
        "key-mgmt".into(),
        OwnedValue::try_from(Value::from("wpa-psk")).unwrap(),
    );
    wsec.insert(
        "psk-flags".into(),
        OwnedValue::try_from(Value::from(AGENT_OWNED)).unwrap(),
    );
    conn.insert("802-11-wireless-security".into(), wsec);

    let keys = extract_needed_keys(&conn, "802-11-wireless-security", &[]);
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key, "psk");
    assert_eq!(keys[0].label, "Network security key");

    let mut vconn: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();
    let mut vdata: HashMap<String, String> = HashMap::new();
    vdata.insert("password-flags".into(), "1".into());
    let mut vpn_sec = HashMap::new();
    vpn_sec.insert(
        "data".into(),
        OwnedValue::try_from(Value::from(vdata)).unwrap(),
    );
    vconn.insert("vpn".into(), vpn_sec);
    let vkeys = extract_needed_keys(&vconn, "vpn", &["password".into()]);
    assert_eq!(vkeys.len(), 1);
    assert_eq!(vkeys[0].key, "password");
    assert_eq!(vkeys[0].label, "Password");
}

#[test]
fn test_keyring_worker_runs_in_order_and_survives_panics() {
    let w = KeyringWorker::new();
    let log = Arc::new(Mutex::new(Vec::new()));
    for i in 0..5 {
        let l = Arc::clone(&log);
        w.spawn(move || l.lock().unwrap().push(i));
    }
    let boom = w.run(|| -> u32 { panic!("keyring job panicked") });
    let ok = w.run(|| 42u32);
    let wait = |rx: AsyncReceiver<Option<u32>>| {
        // Poll the oneshot synchronously (the worker sends from its own thread)
        for _ in 0..500 {
            if let Ok(mut g) = rx.inner.lock() {
                if let Some(v) = g.value.take() {
                    return v;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("keyring worker never answered");
    };
    assert_eq!(wait(boom), None);
    assert_eq!(wait(ok), Some(42));
    assert_eq!(*log.lock().unwrap(), vec![0, 1, 2, 3, 4]);
}

#[test]
fn test_malformed_connection_dicts_never_panic() {
    // Empty dict: Wi-Fi falls back to the PSK spec; VPN asks for "password".
    let empty: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();
    let k = extract_needed_keys(&empty, "802-11-wireless-security", &[]);
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].key, "psk");
    let v = extract_needed_keys(&empty, "vpn", &["x-vpn-message:hello".into(), String::new()]);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].key, "password");
    assert!(extract_saveable_secrets(&empty).is_empty());
    assert_eq!(map_ssid(&empty), None);

    // Wrong value types everywhere: string flags, numeric key-mgmt, u32 ssid, garbage vpn data
    let mut conn: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();
    let mut wsec = HashMap::new();
    wsec.insert("key-mgmt".into(), OwnedValue::from(7u32));
    wsec.insert(
        "psk-flags".into(),
        OwnedValue::try_from(Value::from("not-a-number")).unwrap(),
    );
    wsec.insert("psk".into(), OwnedValue::from(5u32));
    conn.insert("802-11-wireless-security".into(), wsec);
    let mut wifi = HashMap::new();
    wifi.insert("ssid".into(), OwnedValue::from(99u32));
    conn.insert("802-11-wireless".into(), wifi);
    let mut vpn = HashMap::new();
    vpn.insert("data".into(), OwnedValue::from(1u32));
    vpn.insert("secrets".into(), OwnedValue::try_from(Value::from("x")).unwrap());
    conn.insert("vpn".into(), vpn);
    // Unreadable flags read as 0 (system-owned) -> nothing for the agent to ask or save
    assert!(extract_needed_keys(&conn, "802-11-wireless-security", &[]).is_empty());
    assert!(extract_saveable_secrets(&conn).is_empty());
    assert_eq!(map_ssid(&conn), None);
    assert_eq!(map_u32(&conn, "802-11-wireless-security", "psk-flags"), 0);
    // Unknown setting names still get a sane default spec
    assert_eq!(extract_needed_keys(&conn, "no-such-setting", &[])[0].key, "psk");
}

#[test]
fn test_ssid_invalid_utf8_bytes_are_lossy_not_fatal() {
    let mut conn: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();
    let mut wifi = HashMap::new();
    wifi.insert(
        "ssid".into(),
        OwnedValue::try_from(Value::from(vec![0x48u8, 0xff, 0xfe, 0x69])).unwrap(),
    );
    conn.insert("802-11-wireless".into(), wifi);
    assert_eq!(map_ssid(&conn).as_deref(), Some("H\u{fffd}\u{fffd}i"));
}

#[test]
fn test_build_secret_reply_map_shapes() {
    let mut vals = HashMap::new();
    vals.insert("psk".to_string(), SecretString::from_string("Pass12345".into()));
    let m = build_secret_reply_map("802-11-wireless-security", vals);
    let inner = &m["802-11-wireless-security"];
    assert_eq!(<&str>::try_from(&inner["psk"]).ok(), Some("Pass12345"));

    let mut vvals = HashMap::new();
    vvals.insert("password".to_string(), SecretString::from_string("vpn".into()));
    let vm = build_secret_reply_map("vpn", vvals);
    assert!(vm["vpn"].contains_key("secrets"));
    assert!(build_secret_reply_map("vpn", HashMap::new())["vpn"].contains_key("secrets"));
}

#[test]
fn test_fenced_mock_actions() {
    let mut st = NetState::mock_fixture();
    assert!(st.wifi_on);
    execute_action(&mut st, NetAction::SetAirplane { on: true }, true);
    assert!(st.airplane);
    assert!(!st.wifi_on);
    execute_action(&mut st, NetAction::SetAirplane { on: false }, true);
    assert!(!st.airplane);
    assert!(st.wifi_on);

    execute_action(
        &mut st,
        NetAction::WifiSetAutoconnect {
            ssid: "Studio-5G".into(),
            enabled: false,
        },
        true,
    );
    assert!(!st.aps.iter().find(|a| a.ssid == "Studio-5G").unwrap().autoconnect);

    execute_action(
        &mut st,
        NetAction::WifiForget {
            ssid: "Studio-5G".into(),
        },
        true,
    );
    assert!(!st.known.contains("Studio-5G"));

    execute_action(
        &mut st,
        NetAction::VpnToggle {
            uuid: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeee1".into(),
            name: "Office WireGuard".into(),
            connect: true,
        },
        true,
    );
    assert!(st.vpns[0].active);
}

#[test]
fn test_extract_saveable_secrets_all_settings_and_flags() {
    let mut conn: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();

    // 802-11-wireless-security: psk AGENT_OWNED (saved), leap-password AGENT_OWNED|NOT_SAVED (skipped)
    let mut wsec = HashMap::new();
    wsec.insert("psk".into(), OwnedValue::try_from(Value::from("wifi-pass")).unwrap());
    wsec.insert("psk-flags".into(), OwnedValue::try_from(Value::from(AGENT_OWNED)).unwrap());
    wsec.insert("leap-password".into(), OwnedValue::try_from(Value::from("temp")).unwrap());
    wsec.insert(
        "leap-password-flags".into(),
        OwnedValue::try_from(Value::from(AGENT_OWNED | NOT_SAVED)).unwrap(),
    );
    conn.insert("802-11-wireless-security".into(), wsec);

    // 802-1x: password AGENT_OWNED (saved), pin system-owned 0 (skipped)
    let mut eap = HashMap::new();
    eap.insert("password".into(), OwnedValue::try_from(Value::from("corp-pass")).unwrap());
    eap.insert("password-flags".into(), OwnedValue::try_from(Value::from(AGENT_OWNED)).unwrap());
    eap.insert("pin".into(), OwnedValue::try_from(Value::from("1234")).unwrap());
    eap.insert("pin-flags".into(), OwnedValue::try_from(Value::from(0u32)).unwrap());
    conn.insert("802-1x".into(), eap);

    // wireguard: private-key AGENT_OWNED (saved)
    let mut wg = HashMap::new();
    wg.insert("private-key".into(), OwnedValue::try_from(Value::from("wg-priv-key")).unwrap());
    wg.insert(
        "private-key-flags".into(),
        OwnedValue::try_from(Value::from(AGENT_OWNED)).unwrap(),
    );
    conn.insert("wireguard".into(), wg);

    // vpn: password AGENT_OWNED (saved), otp AGENT_OWNED|NOT_SAVED (skipped)
    let mut vdata: HashMap<String, String> = HashMap::new();
    vdata.insert("password-flags".into(), "1".into());
    vdata.insert("otp-flags".into(), "3".into());
    let mut vsec: HashMap<String, String> = HashMap::new();
    vsec.insert("password".into(), "vpn-secret".into());
    vsec.insert("otp".into(), "999999".into());
    let mut vpn = HashMap::new();
    vpn.insert("data".into(), OwnedValue::try_from(Value::from(vdata)).unwrap());
    vpn.insert("secrets".into(), OwnedValue::try_from(Value::from(vsec)).unwrap());
    conn.insert("vpn".into(), vpn);

    let saved = extract_saveable_secrets(&conn);
    assert_eq!(
        saved,
        vec![
            ("vpn".into(), "password".into(), "vpn-secret".into()),
            ("802-11-wireless-security".into(), "psk".into(), "wifi-pass".into()),
            ("802-1x".into(), "password".into(), "corp-pass".into()),
            ("wireguard".into(), "private-key".into(), "wg-priv-key".into()),
        ]
    );
}

#[test]
fn test_validate_nm_sender_identity_fails_closed() {
    assert!(validate_nm_sender_identity(Some(":1.42"), Some(":1.42"), Some(0), None).is_ok());
    // Spoofed bus name, non-root UID, or missing owner/sender must be rejected in production.
    assert!(validate_nm_sender_identity(Some(":1.99"), Some(":1.42"), Some(0), None).is_err());
    assert!(validate_nm_sender_identity(Some(":1.42"), Some(":1.42"), Some(1000), None).is_err());
    assert!(validate_nm_sender_identity(Some(":1.42"), Some(":1.42"), None, None).is_err());
    assert!(validate_nm_sender_identity(Some(":1.42"), None, Some(0), None).is_err());
    assert!(validate_nm_sender_identity(None, Some(":1.42"), Some(0), None).is_err());
    assert!(validate_nm_sender_identity(Some(""), Some(""), Some(0), None).is_err());
    // Fenced test bus allows own UID when mock NM is absent, still rejects wrong UID or spoofed sender when NM exists.
    assert!(validate_nm_sender_identity(Some(":1.42"), None, Some(1000), Some(1000)).is_ok());
    assert!(validate_nm_sender_identity(Some(":1.42"), None, Some(1001), Some(1000)).is_err());
    assert!(validate_nm_sender_identity(Some(":1.42"), Some(":1.42"), Some(1000), Some(1000)).is_ok());
    assert!(validate_nm_sender_identity(Some(":1.99"), Some(":1.42"), Some(1000), Some(1000)).is_err());
}

#[test]
fn test_p2_10_sanitize_queue_cap_zeroize_and_timeout() {
    // Control & bidi chars stripped cleanly from SSID / display names.
    assert_eq!(
        sanitize_display_name("Cafe\x1b[31m\u{202e}WiFi\r\n\x00Net"),
        "Cafe[31mWiFiNet"
    );
    // Zeroization wipes memory in place.
    let mut s = String::from("TopSecretWifiKey");
    wipe_string(&mut s);
    assert!(s.is_empty());

    // Queue enforces MAX_PENDING_SECRETS cap.
    let mut q = SecretQueue::default();
    for i in 0..MAX_PENDING_SECRETS {
        let (tx, _rx) = async_oneshot::<SecretReply>();
        let req = SecretReq {
            conn_path: format!("/org/freedesktop/NetworkManager/Settings/{i}"),
            setting_name: "802-11-wireless-security".into(),
            id: format!("net-{i}"),
            display_name: format!("net-{i}"),
            kind: SecretKind::Wifi,
            username: String::new(),
            keys: vec![],
            retry: false,
        };
        assert!(q.enqueue_capped(req, tx));
    }
    let (tx_overflow, _rx_overflow) = async_oneshot::<SecretReply>();
    let extra = SecretReq {
        conn_path: "/org/freedesktop/NetworkManager/Settings/overflow".into(),
        setting_name: "802-11-wireless-security".into(),
        id: "overflow".into(),
        display_name: "overflow".into(),
        kind: SecretKind::Wifi,
        username: String::new(),
        keys: vec![],
        retry: false,
    };
    assert!(!q.enqueue_capped(extra, tx_overflow));

    // Unanswered prompt times out cleanly and removes itself from pending + waiters.
    let q_arc = Arc::new(Mutex::new(SecretQueue::default()));
    let (tx, rx) = async_oneshot::<SecretReply>();
    let req = SecretReq {
        conn_path: "/cp/timeout".into(),
        setting_name: "802-11-wireless-security".into(),
        id: "t".into(),
        display_name: "t".into(),
        kind: SecretKind::Wifi,
        username: String::new(),
        keys: vec![],
        retry: false,
    };
    assert!(q_arc.lock().unwrap().enqueue_capped(req, tx.clone()));
    let _guard = spawn_prompt_timeout(
        Arc::clone(&q_arc),
        "/cp/timeout".into(),
        "802-11-wireless-security".into(),
        tx,
        Duration::from_millis(30),
    );
    std::thread::sleep(Duration::from_millis(80));
    assert!(q_arc.lock().unwrap().pending.is_empty());
    assert!(q_arc.lock().unwrap().waiters.is_empty());
    let val = rx.inner.lock().unwrap().value.take();
    assert!(matches!(val, Some(SecretReply::AgentCanceled)));
}
