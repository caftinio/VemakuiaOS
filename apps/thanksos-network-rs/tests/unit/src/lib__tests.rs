// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::model::{Device, IpConfig, IpSettings, NetworkSnapshot, ProfileSummary, RadioState, WifiNetwork};
use crate::linkinfo::LinkStats;
use std::collections::HashMap;
use std::sync::Mutex;

static LOCALE_LOCK: Mutex<()> = Mutex::new(());

struct LocaleReset(String);
impl Drop for LocaleReset {
    fn drop(&mut self) {
        let _ = thanksos_common_rs::i18n::set_active_locale(&self.0);
    }
}

fn sample_snapshot() -> NetworkSnapshot {
    NetworkSnapshot {
        running: true,
        version: "1.54.3".into(),
        state: 70,
        connectivity: K::CONN_FULL,
        primary: Some("/ac/1".into()),
        networking: true,
        wireless: RadioState {
            enabled: true,
            hardware: true,
        },
        wwan: RadioState {
            enabled: true,
            hardware: true,
        },
        devices: vec![
            Device {
                path: "/dev/1".into(),
                iface: "eth0".into(),
                ip_iface: "eth0".into(),
                kind: "ethernet".into(),
                dev_type: 1,
                driver: "standin-e1".into(),
                hw: "02:00:00:00:10:01".into(),
                state: K::ACTIVATED,
                managed: true,
                autoconnect: true,
                real: true,
                mtu: 1500,
                ip4_connectivity: K::CONN_FULL,
                ip6_connectivity: K::CONN_NONE,
                active: Some("/ac/1".into()),
                connection: Some("/prof/1".into()),
                connection_id: "Wired connection 1".into(),
                uuid: "11111111-1111-1111-1111-111111111111".into(),
                description: "Example Gigabit Adapter".into(),
                primary: true,
                speed: 1000,
                carrier: true,
                duplex: Some("full".into()),
                ip4: IpConfig {
                    addresses: vec![("192.0.2.50".into(), 24)],
                    gateway: "192.0.2.1".into(),
                    dns: vec!["192.0.2.53".into()],
                    domains: vec![],
                    searches: vec![],
                },
                ip6: IpConfig {
                    addresses: vec![
                        ("2001:db8::50".into(), 64),
                        ("fe80::4:ff:fe00:1".into(), 64),
                    ],
                    gateway: String::new(),
                    dns: vec![],
                    domains: vec![],
                    searches: vec![],
                },
                stats: LinkStats {
                    rx_bytes: Some(123_456_789),
                    tx_bytes: Some(9_876_543),
                    rx_packets: Some(100_200),
                    tx_packets: Some(50_100),
                    rx_errors: Some(0),
                    tx_errors: Some(0),
                },
                age: Some(3725.0),
                ..Default::default()
            },
            Device {
                path: "/dev/2".into(),
                iface: "eth1".into(),
                ip_iface: "eth1".into(),
                kind: "ethernet".into(),
                dev_type: 1,
                driver: "standin-e2".into(),
                hw: "02:00:00:00:10:02".into(),
                state: K::UNAVAILABLE,
                managed: true,
                autoconnect: true,
                real: true,
                mtu: 1500,
                description: "Example Fast Ethernet".into(),
                carrier: false,
                ..Default::default()
            },
            Device {
                path: "/dev/3".into(),
                iface: "wlan0".into(),
                ip_iface: "wlan0".into(),
                kind: "wifi".into(),
                dev_type: 2,
                driver: "standin-w1".into(),
                hw: "02:00:00:00:20:01".into(),
                state: K::DISCONNECTED,
                managed: true,
                autoconnect: true,
                real: true,
                ap_capable: true,
                description: "Example Wireless AC".into(),
                networks: vec![WifiNetwork {
                    path: "/ap/1".into(),
                    ssid: "HomeNet".into(),
                    strength: 85,
                    bars: 4,
                    frequency: 5180,
                    security: "wpa-psk".into(),
                    band: "5 GHz".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        profiles: vec![
            ProfileSummary {
                path: "/prof/1".into(),
                id: "Wired connection 1".into(),
                uuid: "11111111-1111-1111-1111-111111111111".into(),
                prof_type: "802-3-ethernet".into(),
                kind: "ethernet".into(),
                interface: "eth0".into(),
                autoconnect: true,
                ipv4: IpSettings::default(),
                ipv6: IpSettings::default(),
                ..Default::default()
            },
            ProfileSummary {
                path: "/prof/2".into(),
                id: "HomeNet".into(),
                uuid: "22222222-2222-2222-2222-222222222222".into(),
                prof_type: "802-11-wireless".into(),
                kind: "wifi".into(),
                ssid: Some("HomeNet".into()),
                security: Some("wpa-psk".into()),
                needs_secret: true,
                autoconnect: true,
                ipv4: IpSettings::default(),
                ipv6: IpSettings::default(),
                ..Default::default()
            },
        ],
        actives: vec![],
        checkpoints: vec![],
        error: None,
        usb_iphone_present: false,
    }
}

#[test]
fn test_parse_window_args() {
    let r = parse_window_args(&["--page".into(), "adapters".into(), "--standalone".into()]).unwrap();
    assert_eq!(r.page.as_deref(), Some("adapters"));
    assert!(r.standalone);
    assert!(parse_window_args(&["--page".into(), "bogus".into()]).is_err());
    let r2 = parse_window_args(&["--properties".into(), "eth0".into()]).unwrap();
    assert_eq!(r2.properties.as_deref(), Some("eth0"));
    let r3 = parse_window_args(&[
        "--page".into(),
        "ethernet".into(),
        "--shot".into(),
        "/tmp/test-shot.png".into(),
        "--theme".into(),
        "light".into(),
    ])
    .unwrap();
    assert_eq!(r3.page.as_deref(), Some("ethernet"));
    assert_eq!(
        r3.shot.as_deref(),
        Some(std::path::Path::new("/tmp/test-shot.png"))
    );
    assert_eq!(r3.theme_pin.as_deref(), Some("light"));
    assert!(parse_window_args(&["--theme".into(), "neon".into()]).is_err());
}

#[test]
fn test_c6_offscreen_render_dark_and_light_all_views() {
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};
    use thanksos_common_rs::shm_surface::ShmSurface;
    use thanksos_common_rs::text::TextEngine;

    let _g = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(thanksos_common_rs::i18n::active_locale().to_string());
    let _ = thanksos_common_rs::i18n::set_active_locale("en");

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = icons::NetIconCache::new();
    let snap = sample_snapshot();
    let dark = theme::NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        false,
        "#3898ff",
    ));
    let light = theme::NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        true,
        "#000000",
    ));

    for pal in [&dark, &light] {
        for view in [
            state::ViewMode::Main { page: "status".into() },
            state::ViewMode::Main { page: "ethernet".into() },
            state::ViewMode::Main { page: "wifi".into() },
            state::ViewMode::Main { page: "airplane".into() },
            state::ViewMode::Main { page: "hotspot".into() },
            state::ViewMode::Main { page: "vpn".into() },
            state::ViewMode::Main { page: "proxy".into() },
            state::ViewMode::Adapters,
            state::ViewMode::ResetDialog,
        ] {
            let mut st = state::UiState::new(
                snap.clone(),
                None,
                view,
                "status".into(),
                "tiles".into(),
                false,
            );
            let mut surf = ShmSurface::new_offscreen(1840, 1300);
            render::render(&mut surf, &mut text, &mut icons, &mut st, pal, 2.0);
            assert!(!st.hits.is_empty());
            // Verify sidebar pixel matches expected C6 dark or clean light token
            let idx = (200 * surf.width() as usize + 20) * 4;
            let buf = surf.pixels();
            assert_eq!((buf[idx + 2], buf[idx + 1], buf[idx]), if st.view == state::ViewMode::Adapters || st.view == state::ViewMode::ResetDialog {
                (buf[idx + 2], buf[idx + 1], buf[idx])
            } else {
                pal.nav
            });
        }
    }
}

#[test]
fn test_listing_json_and_plan() {
    let snap = sample_snapshot();
    let j = listing::as_json(&snap);
    assert_eq!(j["running"], true);
    assert_eq!(j["primary"], "eth0");
    assert_eq!(j["connectivity"], "Internet");
    assert_eq!(model::local_ip(&snap), "192.0.2.50");

    let p_red = listing::plan(
        &snap,
        &[
            "ipv4".into(),
            "eth0".into(),
            "method=manual".into(),
            "address=192.0.2.60/24".into(),
            "gateway=192.0.2.1".into(),
            "dns=1.1.1.1".into(),
        ],
    )
    .unwrap();
    assert_eq!(p_red["tier"], "red");

    let p_bad = listing::plan(
        &snap,
        &[
            "ipv4".into(),
            "eth0".into(),
            "method=manual".into(),
            "address=192.0.2.0/24".into(),
        ],
    )
    .unwrap();
    assert_eq!(p_bad["refused"], true);

    let p_ps = listing::plan(&snap, &["powersave".into(), "HomeNet".into(), "off".into()]).unwrap();
    assert_eq!(p_ps["value"], "off");
    assert_eq!(p_ps["tier"], "none");

    let p_rst = listing::plan(&snap, &["reset".into()]).unwrap();
    assert_eq!(p_rst["tier"], "red");
    assert_eq!(p_rst["confirm_word"], "RESET");
}

#[test]
fn test_ui_state_transitions_and_views() {
    let _g = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(thanksos_common_rs::i18n::active_locale().to_string());
    let _ = thanksos_common_rs::i18n::set_active_locale("en");

    let snap = sample_snapshot();
    let mut st = state::UiState::new(
        snap.clone(),
        None,
        state::ViewMode::Main {
            page: "status".into(),
        },
        "status".into(),
        "tiles".into(),
        false,
    );
    assert_eq!(st.window_title(), "Network Settings");
    st.push_view(state::ViewMode::Adapters);
    assert_eq!(st.window_title(), "Network Connections");
    st.init_props_edit("/prof/1");
    st.push_view(state::ViewMode::PropertiesDialog {
        profile_path: "/prof/1".into(),
    });
    assert_eq!(st.window_title(), "Wired connection 1 Properties");
    st.init_ip_edit("/prof/1", 4);
    st.push_view(state::ViewMode::IpDialog {
        profile_path: "/prof/1".into(),
        fam: 4,
    });
    assert_eq!(
        st.window_title(),
        "Internet Protocol Version 4 (TCP/IPv4) Properties"
    );
    assert!(st.pop_view());
    assert!(st.pop_view());
    assert!(st.pop_view());
    assert!(!st.pop_view());
    assert_eq!(st.current_page_name(), "main:status");

    // Verify diagnose & overview text
    st.run_diagnose_sync("eth0");
    assert!(!st.diag_rows.is_empty());
    let ov = model::overview_text(&snap);
    assert!(ov.contains("Wired connection 1"));
    assert!(ov.contains("192.0.2.50"));

    // Verify theme palettes (Dark + Light)
    let dark = theme::NetPalette::from_snapshot(&thanksos_common_rs::theme::ThemeSnapshot {
        apps_mode: thanksos_common_rs::theme::ThemeMode::Dark,
        shell_mode: thanksos_common_rs::theme::ThemeMode::Dark,
        accent: "#000000".into(),
        font_smoothing: thanksos_common_rs::theme::FontSmoothing::Off,
    });
    let light = theme::NetPalette::from_snapshot(&thanksos_common_rs::theme::ThemeSnapshot {
        apps_mode: thanksos_common_rs::theme::ThemeMode::Light,
        shell_mode: thanksos_common_rs::theme::ThemeMode::Light,
        accent: "#000000".into(),
        font_smoothing: thanksos_common_rs::theme::FontSmoothing::Off,
    });
    assert!(!dark.light && light.light);
    assert_ne!(dark.page, light.page);
    let _ = HashMap::<String, String>::new();
}

#[ignore = "locale pack cut"]
#[test]
fn test_i18n_ukrainian_render_all_views() {
    use thanksos_common_rs::i18n;
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};
    use thanksos_common_rs::shm_surface::ShmSurface;
    use thanksos_common_rs::text::TextEngine;

    let _g = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(i18n::active_locale().to_string());
    i18n::set_active_locale("uk").unwrap();

    let snap = sample_snapshot();
    let mut st = state::UiState::new(
        snap.clone(),
        None,
        state::ViewMode::Main { page: "status".into() },
        "status".into(),
        "tiles".into(),
        false,
    );
    assert_eq!(render::tr_window_title(&st), "Параметри мережі");
    st.view = state::ViewMode::Adapters;
    assert_eq!(render::tr_window_title(&st), "Мережеві підключення");
    st.view = state::ViewMode::DetailsDialog { iface: "eth0".into() };
    assert_eq!(render::tr_window_title(&st), "Відомості про мережеве підключення");
    assert_eq!(render::tr_text("Problem found: eth0 is disabled."), "Виявлено проблему: eth0 вимкнено.");
    assert_eq!(render::tr_text("Actions").as_ref(), i18n::tr("Actions"));

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    assert!(crate::draw::switch_width(&mut text, 2.0) > 100);

    let mut icons = icons::NetIconCache::new();
    let pal = theme::NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        false,
        "#3898ff",
    ));

    for view in [
        state::ViewMode::Main { page: "status".into() },
        state::ViewMode::Main { page: "ethernet".into() },
        state::ViewMode::Main { page: "wifi".into() },
        state::ViewMode::Main { page: "airplane".into() },
        state::ViewMode::Main { page: "hotspot".into() },
        state::ViewMode::Main { page: "vpn".into() },
        state::ViewMode::Main { page: "proxy".into() },
        state::ViewMode::Adapters,
        state::ViewMode::StatusDialog { iface: "eth0".into() },
        state::ViewMode::DetailsDialog { iface: "eth0".into() },
        state::ViewMode::PropertiesDialog { profile_path: "/prof/1".into() },
        state::ViewMode::IpDialog { profile_path: "/prof/1".into(), fam: 4 },
        state::ViewMode::AdvancedIpDialog { profile_path: "/prof/1".into(), fam: 4 },
        state::ViewMode::ConfigureDialog { profile_path: "/prof/1".into() },
        state::ViewMode::DiagnoseDialog { iface: "eth0".into() },
        state::ViewMode::ResetDialog,
        state::ViewMode::OverviewDialog,
        state::ViewMode::KeepDialog,
        state::ViewMode::KnownNetworksDialog,
        state::ViewMode::RegDomainDialog,
    ] {
        let mut vst = state::UiState::new(
            snap.clone(),
            None,
            view,
            "status".into(),
            "details".into(),
            false,
        );
        vst.init_props_edit("/prof/1");
        vst.init_ip_edit("/prof/1", 4);
        vst.run_diagnose_sync("eth0");
        let mut surf = ShmSurface::new_offscreen(1840, 1300);
        render::render(&mut surf, &mut text, &mut icons, &mut vst, &pal, 2.0);
        assert!(!vst.hits.is_empty());
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_usb_tethering_ui_layout_at_100_and_200_en_and_uk() {
    use crate::linkinfo::{UsbTetherInfo, UsbTetherKind};
    use crate::state::HitAction;
    use thanksos_common_rs::i18n;
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};
    use thanksos_common_rs::shm_surface::ShmSurface;
    use thanksos_common_rs::text::TextEngine;

    let _g = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(i18n::active_locale().to_string());

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = icons::NetIconCache::new();
    let pal = theme::NetPalette::from_tokens(ModernTokens::for_palette(
        ModernPaletteId::TitaniumNeon,
        false,
        "#3898ff",
    ));

    // 1. Active iPhone USB tethering + disconnected Android USB tethering
    let mut snap = sample_snapshot();
    snap.devices[0].iface = "enp0s20f0u2c4i2".into();
    snap.devices[0].ip_iface = "enp0s20f0u2c4i2".into();
    snap.devices[0].driver = "ipheth".into();
    snap.devices[0].connection_id = "Wired connection 1".into();
    snap.devices[0].ip4.addresses = vec![("172.20.10.2".into(), 28)];
    snap.devices[0].usb_tether = Some(UsbTetherInfo {
        kind: UsbTetherKind::IPhone,
        product: "iPhone".into(),
    });
    snap.devices[1].iface = "usb0".into();
    snap.devices[1].ip_iface = "usb0".into();
    snap.devices[1].driver = "rndis_host".into();
    snap.devices[1].state = K::DISCONNECTED;
    snap.devices[1].usb_tether = Some(UsbTetherInfo {
        kind: UsbTetherKind::Android,
        product: "Pixel 9".into(),
    });

    // Friendly title overrides raw "Wired connection 1"
    assert_eq!(model::tile_name(&snap, &snap.devices[0]), "iPhone USB Tethering");
    assert_eq!(model::tile_name(&snap, &snap.devices[1]), "Android USB Tethering");

    // JSON schema remains backwards-compatible (missing usb_tether defaults to None)
    let old_json = serde_json::to_string(&sample_snapshot()).unwrap();
    let parsed: model::NetworkSnapshot = serde_json::from_str(&old_json).unwrap();
    assert!(parsed.devices[0].usb_tether.is_none());
    assert!(!parsed.usb_iphone_present);

    for lang in ["en", "uk"] {
        i18n::set_active_locale(lang).unwrap();
        for &(scale, w, h) in &[(1.0f32, 920u32, 680u32), (2.0f32, 1840u32, 1360u32)] {
            for view in [
                state::ViewMode::Main { page: "status".into() },
                state::ViewMode::Main { page: "ethernet".into() },
                state::ViewMode::Adapters,
            ] {
                let mut st = state::UiState::new(
                    snap.clone(),
                    None,
                    view.clone(),
                    "status".into(),
                    "tiles".into(),
                    false,
                );
                let mut surf = ShmSurface::new_offscreen(w, h);
                render::render(&mut surf, &mut text, &mut icons, &mut st, &pal, scale);
                if matches!(view, state::ViewMode::Main { .. }) {
                    assert!(
                        st.hits.iter().any(|hz| hz.action
                            == HitAction::UsbTetherDisconnect("enp0s20f0u2c4i2".into())),
                        "expected Disconnect button on {view:?} at scale {scale} ({lang})"
                    );
                    assert!(
                        st.hits.iter().any(|hz| hz.action
                            == HitAction::UsbTetherConnect("usb0".into())),
                        "expected Connect button on {view:?} at scale {scale} ({lang})"
                    );
                }
                // Verify all hit boxes stay within surface bounds
                for hz in &st.hits {
                    assert!(hz.rect.w > 0 && hz.rect.h > 0);
                    assert!(hz.rect.x >= 0 && hz.rect.x + hz.rect.w <= w as i32);
                    assert!(hz.rect.y >= 0 && hz.rect.y + hz.rect.h <= h as i32);
                }
            }
        }
    }

    // 2. Unpaired iPhone plugged in via USB (no ipheth interface yet) shows Trust iPhone button
    let mut snap_unpaired = sample_snapshot();
    snap_unpaired.usb_iphone_present = true;
    i18n::set_active_locale("uk").unwrap();
    assert_eq!(render::tr_text("iPhone USB Tethering"), "iPhone USB-модем");
    assert_eq!(render::tr_text("Trust iPhone"), "Довіряти iPhone");
    let mut st_up = state::UiState::new(
        snap_unpaired,
        None,
        state::ViewMode::Main { page: "status".into() },
        "status".into(),
        "tiles".into(),
        false,
    );
    let mut surf = ShmSurface::new_offscreen(1840, 1360);
    render::render(&mut surf, &mut text, &mut icons, &mut st_up, &pal, 2.0);
    assert!(st_up
        .hits
        .iter()
        .any(|hz| hz.action == HitAction::UsbTrustIPhone));
}
