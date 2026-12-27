// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_idle_loop_sleeps_forever_and_retries_back_off() {
    // Idle resident agent: no timer at all (0.00% CPU)
    assert_eq!(loop_timeout_ms(false, None, false), -1);
    // Missing grab: fast for the first second, then 250 ms
    assert_eq!(loop_timeout_ms(false, Some(Duration::from_millis(10)), false), 25);
    assert_eq!(loop_timeout_ms(false, Some(Duration::from_secs(5)), false), 250);
    // Secret request deferred behind the lock screen: 1 s re-check
    assert_eq!(loop_timeout_ms(false, None, true), 1000);
    // The shortest wins
    assert_eq!(loop_timeout_ms(false, Some(Duration::from_secs(5)), true), 250);
    assert_eq!(loop_timeout_ms(true, None, true), 25);
}

#[test]
fn test_decode_key_layout_and_latin_twin() {
    // Keycodes 10 (`g` / `п`) and 11 (`u` / `г`); columns: us lower, us upper, ua lower, ua upper
    let km = CoreKeymap::from_parts(
        10,
        4,
        vec![
            b'g' as u32, b'G' as u32, 0x6d0, 0x6f0, //
            b'u' as u32, b'U' as u32, 0x6c7, 0x6e7,
        ],
    );
    let ua = 1u16 << 13;
    assert_eq!(decode_key(&km, xkb::DEFAULT_LEVEL3_MASK, 10, 0), (b'g' as u32, b'g' as u32));
    assert_eq!(decode_key(&km, xkb::DEFAULT_LEVEL3_MASK, 10, ua), (0x6d0, b'g' as u32));
    // Shift on the Ukrainian layout
    assert_eq!(decode_key(&km, xkb::DEFAULT_LEVEL3_MASK, 11, ua | 1), (0x6e7, b'U' as u32));
    // Keycodes outside the table / empty keymap decode to 0 (ignored), never panic
    assert_eq!(decode_key(&km, xkb::DEFAULT_LEVEL3_MASK, 255, ua), (0, 0));
    assert_eq!(decode_key(&km, xkb::DEFAULT_LEVEL3_MASK, 0, 0), (0, 0));
    assert_eq!(decode_key(&CoreKeymap::default(), 0, 10, ua), (0, 0));
}

#[test]
fn test_parse_standalone_opts_tolerates_missing_and_bad_values() {
    let args: Vec<String> = ["--standalone", "--auto-exit-ms", "soon", "--theme", "--shot"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let o = parse_standalone_opts(&args);
    assert!(o.auto_exit_ms.is_none());
    assert!(o.shot_path.is_none());
    assert!(o.theme_override.is_none());
    let args: Vec<String> = ["--vpn-secret", "Only"].iter().map(|s| s.to_string()).collect();
    assert!(parse_standalone_opts(&args).mock_vpn.is_none());
}

#[test]
fn test_network_agent_key_table() {
    let kt = key_table();
    let eff = kt.effective(&Map::new());
    assert_eq!(
        eff.get("remember_secrets").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(eff.get("timeout_sec").and_then(|v| v.as_i64()), Some(90));
    assert_eq!(
        eff.get("autoconnect_default").and_then(|v| v.as_bool()),
        Some(true)
    );
}

#[test]
fn test_flyout_click_and_keyboard_flow() {
    let mut st = NetState::mock_fixture();
    let mut fv = FlyoutView::new();
    // Expand Neighbour (secured unknown Wi-Fi)
    fv.selected = Some("wifi:Neighbour".into());
    fv.ask_password = Some("Neighbour".into());
    for ch in "MySecretKey123".chars() {
        let (changed, act, close) = fv.handle_key(&mut st, ch as u32, false);
        assert!(changed);
        assert!(act.is_none());
        assert!(!close);
    }
    assert_eq!(fv.password.char_len(), 14);
    // Press Enter -> returns WifiConnectNew and wipes password buffer!
    let (changed, act, close) = fv.handle_key(&mut st, 0xff0d, false);
    assert!(changed);
    assert!(!close);
    assert!(fv.password.is_empty());
    assert!(matches!(act, Some(NetAction::WifiConnectNew { ref ssid, .. }) if ssid == "Neighbour"));
    if let Some(a) = act {
        execute_action(&mut st, a, true);
    }
    assert!(st.known.contains("Neighbour"));
    assert!(st.aps.iter().any(|a| a.ssid == "Neighbour" && a.active));
}

#[test]
fn test_secret_modal_typing_submit_and_zeroize() {
    let mut mv = SecretModalView::new(SecretReq::mock_wifi("HomeNet", true));
    assert!(mv.remember);
    // Empty submit shows inline error
    assert_eq!(mv.handle_key(0xff0d, false), ModalOutcome::Repaint);
    assert!(!mv.error_msg.is_empty());
    for ch in "Pass12345".chars() {
        assert_eq!(mv.handle_key(ch as u32, false), ModalOutcome::Repaint);
    }
    assert_eq!(mv.handle_key(0xff0d, false), ModalOutcome::Submit);
    let reply = mv.take_submit_reply();
    assert!(mv.fields[0].secret.is_empty());
    match reply {
        SecretReply::Values { values, remember } => {
            assert!(remember);
            assert_eq!(values.get("psk").map(|s| s.as_str()), Some("Pass12345"));
        }
        _ => panic!("expected Values"),
    }
}

#[test]
fn test_secret_modal_blocks_typing_without_keyboard_grab() {
    let esc = thanksos_common_rs::shm_surface::XK_ESCAPE;
    // Normal daemon mode without keyboard grab: block secret characters, allow Escape.
    assert!(!should_accept_modal_key(false, false, 'a' as u32));
    assert!(!should_accept_modal_key(false, false, 0xff0d));
    assert!(should_accept_modal_key(false, false, esc));
    // With keyboard grab acquired: allow all typing.
    assert!(should_accept_modal_key(false, true, 'a' as u32));
    // Standalone preview mode: allow typing.
    assert!(should_accept_modal_key(true, false, 'a' as u32));
}

#[test]
fn test_flyout_modern_glass_shadow_pad_and_hit_offset() {
    let mut st = NetState::mock_fixture();
    let mut fv = FlyoutView::new();
    fv.ping = Some(PingBoard::new(true).card(&st));
    let Some(mut te) = TextEngine::new(None) else { return };
    let scale = 2.0f32;
    let (cw, ch) = fv.measure_styled(&st, &mut te, scale, 1800, theme::UiStyle::Modern);
    let pad = glass::shadow_pad_px(scale, true, true);
    assert_eq!(pad, 0, "design lock keeps outer shadow_pad at 0");
    let ww = cw + (pad as u32) * 2;
    let wh = ch + (pad as u32) * 2;
    let mut cap_bgra = vec![0u8; (ww as usize) * (wh as usize) * 4];
    for (i, px) in cap_bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[0] = ((i * 3) % 255) as u8;
        px[1] = 180;
        px[2] = 60;
        px[3] = 255;
    }
    let cap = glass::BackdropCapture {
        width: ww,
        height: wh,
        bgra: cap_bgra,
    };
    let corner_r = glass::popup_corner_radius(true, cw as i32, ch as i32, scale);
    let mut gcache = PopupGlassCache::new();
    assert!(gcache.prepare_card_from_capture(
        &cap,
        pad,
        pad,
        cw,
        ch,
        corner_r,
        scale,
        false,
        glass::GlassConfig {
            glass_enabled: true,
            glass_strength: glass::GlassStrength::Balanced,
            ..glass::GlassConfig::default()
        },
    ));
    assert_eq!(gcache.card_offset(), (pad, pad));

    let mut card_surf = ShmSurface::new_offscreen(cw, ch);
    fv.render_styled(
        &mut card_surf,
        &mut te,
        &st,
        scale,
        Some(false),
        theme::UiStyle::Modern,
        Some(&gcache),
    );
    let mut win_surf = ShmSurface::new_offscreen(ww, wh);
    assert!(gcache.composite_card_into(&card_surf, &mut win_surf));

    // Window-local pointer coordinates must subtract card_offset (pad, pad) before hit-testing.
    let pbtn = fv.ping_btn_rect.expect("ping button rect");
    let win_px = pbtn.x + pbtn.w / 2 + pad;
    let win_py = pbtn.y + pbtn.h / 2 + pad;
    let (gox, goy) = gcache.card_offset();
    if pad > 0 {
        assert!(!fv.ping_button_at(win_px, win_py), "raw padded window coords must not falsely hit");
    }
    assert!(fv.ping_button_at(win_px - gox, win_py - goy), "offset-adjusted coords must hit Re-ping");

    let link = fv.link_rect.expect("settings link rect");
    let l_win_x = link.x + link.w / 2 + pad;
    let l_win_y = link.y + link.h / 2 + pad;
    let (_, act, close) = fv.handle_click(&mut st, l_win_x - gox, l_win_y - goy);
    assert!(close);
    assert!(matches!(act, Some(NetAction::OpenSettings { .. })));
}

#[test]
fn test_blur_refresh_coalesces_and_rate_limits_to_33ms() {
    let min_iv = Duration::from_millis(33);
    let t0 = Instant::now();
    assert_eq!(drain_blur_refresh_due(false, true, Some(t0), t0 + Duration::from_millis(5), min_iv), (false, None));
    assert_eq!(drain_blur_refresh_due(true, true, None, t0, min_iv), (true, None));
    assert_eq!(drain_blur_refresh_due(true, true, Some(t0), t0 + Duration::from_millis(10), min_iv), (false, Some(23)));
    assert_eq!(drain_blur_refresh_due(true, true, Some(t0), t0 + Duration::from_millis(33), min_iv), (true, None));
}
