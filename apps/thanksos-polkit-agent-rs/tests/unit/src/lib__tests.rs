// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[ignore = "locale pack cut"]
#[test]
fn test_polkit_i18n_uk_and_en() {
    let (_lk, _restore) = test_locale_guard("uk");
    assert_ne!(i18n::tr("Approve"), "Approve");
    assert_ne!(i18n::tr("Destructive Action — Confirm"), "Destructive Action — Confirm");
    let st = DialogState::new(
        "io.github.thanksos.diskmgmt.format".into(),
        "Authentication is required to apply system configuration changes".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000)],
        true,
    );
    assert_eq!(st.prompt_label, i18n::tr("Password:"));
    assert_eq!(st.app_badge, i18n::tr("Disk Management").to_uppercase());
    assert_eq!(st.primary_msg, i18n::tr("Authentication is required to apply system configuration changes"));
    if let Some(mut eng) = TextEngine::new(None) {
        let mut st = st;
        compute_layout(&mut st, &mut eng, 2.0);
        assert_eq!(st.layout.width_px, 840);
        assert!(st.layout.cancel_btn.x + st.layout.cancel_btn.w < st.layout.approve_btn.x);
    }
}

#[test]
fn test_polkit_key_table() {
    let kt = key_table();
    let eff = kt.effective(&Map::new());
    assert_eq!(eff.get("timeout_sec").and_then(|v| v.as_i64()), Some(120));
    assert_eq!(eff.get("show_details").and_then(|v| v.as_bool()), Some(false));
}

#[ignore = "locale pack cut"]
#[test]
fn test_keysym_to_char_ascii_and_ukrainian() {
    assert_eq!(keysym_to_char(b'A' as u32), Some('A'));
    assert_eq!(keysym_to_char(b'!' as u32), Some('!'));
    assert_eq!(keysym_to_char(0x06a6), Some('і'));
    assert_eq!(keysym_to_char(0x06b7), Some('Ї'));
    assert_eq!(keysym_to_char(0x0100_20ac), Some('€'));
    assert_eq!(keysym_to_char(0xffb0), Some('0'));
    assert_eq!(keysym_to_char(0xffb5), Some('5'));
    assert_eq!(keysym_to_char(0xffb9), Some('9'));
    assert_eq!(keysym_to_char(0xffae), Some('.'));
    assert_eq!(keysym_to_char(0xffab), Some('+'));
    assert_eq!(keysym_to_char(0xffad), Some('-'));
    assert_eq!(keysym_to_char(0xffaa), Some('*'));
    assert_eq!(keysym_to_char(0xffaf), Some('/'));
    assert_eq!(keysym_to_char(XK_ESCAPE), None);
}

#[test]
fn test_stopped_status_contract() {
    let st = stopped_status_json();
    assert_eq!(st.get("running").and_then(Value::as_bool), Some(false));
    assert_eq!(st.get("registered").and_then(Value::as_bool), Some(false));
    assert_eq!(st.get("visible").and_then(Value::as_bool), Some(false));
    assert_eq!(st.get("pending_count").and_then(Value::as_u64), Some(0));
    assert_eq!(st.get("tray_icon").and_then(Value::as_bool), Some(false));
    assert_eq!(
        st.get("object_path").and_then(Value::as_str),
        Some(OBJECT_PATH)
    );
}

const G2: u16 = 1 << 13;

/// Keycodes 10.. with 6 columns (G1L1 G1L2 G2L1 G2L2 G2L3 G2L4, like `us,ua`):
/// 10 = a/A/ф/Ф, 11 = u/U/г/Г + AltGr ґ/Ґ, 12 = keypad End/1, 13 = 1/!.
fn us_ua_table() -> KeymapTable {
    KeymapTable::from_parts(
        10,
        6,
        vec![
            0x61, 0x41, 0x06c6, 0x06e6, 0, 0, //
            0x75, 0x55, 0x06c7, 0x06e7, 0x06ad, 0x06bd, //
            0xff9c, 0xffb1, 0, 0, 0, 0, //
            0x31, 0x21, 0, 0, 0, 0,
        ],
        xkb::STATE_MOD5,
    )
}

#[ignore = "locale pack cut"]
#[test]
fn test_decode_us_ua_caps_altgr_and_keypad() {
    let t = us_ua_table();
    let shift = xkb::STATE_SHIFT;
    let caps = xkb::STATE_LOCK;
    assert_eq!(t.decode_char(10, 0, 0), Some('a'));
    assert_eq!(t.decode_char(10, shift, 0), Some('A'));
    assert_eq!(t.decode_char(10, caps, 0), Some('A'));
    assert_eq!(t.decode_char(10, caps | shift, 0), Some('a'));
    assert_eq!(t.decode_char(10, 0, 1), Some('ф'));
    assert_eq!(t.decode_char(10, caps, 1), Some('Ф'));
    // Stale group bits in the core state are replaced by the live XKB group.
    assert_eq!(t.decode_char(10, G2, 0), Some('a'));
    // AltGr on the Ukrainian group: г → ґ, Shift+AltGr → Ґ.
    assert_eq!(t.decode_char(11, 0, 1), Some('г'));
    assert_eq!(t.decode_char(11, xkb::STATE_MOD5, 1), Some('ґ'));
    assert_eq!(t.decode_char(11, xkb::STATE_MOD5 | shift, 1), Some('Ґ'));
    // Caps Lock never touches digits / punctuation.
    assert_eq!(t.decode_char(13, caps, 0), Some('1'));
    assert_eq!(t.decode_char(13, shift, 0), Some('!'));
    // Keypad: NumLock (Mod2) XOR Shift picks the digit; End is not text.
    assert_eq!(t.decode_char(12, STATE_MOD2, 0), Some('1'));
    assert_eq!(t.decode_char(12, STATE_MOD2, 1), Some('1'));
    assert_eq!(t.decode_char(12, 0, 0), None);
    assert_eq!(t.decode_char(12, STATE_MOD2 | shift, 0), None);
    // Unknown keycodes / empty keymaps / absurd groups never panic.
    assert_eq!(t.decode_char(9, 0, 0), None);
    assert_eq!(t.decode_char(255, 0, 7), None);
    let empty = KeymapTable::from_parts(8, 0, Vec::new(), 0);
    assert_eq!(empty.decode_char(10, shift, 0), None);
    assert_eq!(empty.group0_keysym(10), 0);
    assert_eq!(t.group0_keysym(11), 0x75);
}

#[test]
fn test_alt_combo_is_not_text_unless_alt_is_altgr() {
    let t = us_ua_table();
    assert!(t.is_alt_combo(xkb::STATE_MOD1));
    assert!(!t.is_alt_combo(xkb::STATE_MOD5));
    assert!(!t.is_alt_combo(0));
    let alt_is_altgr = KeymapTable::from_parts(10, 2, vec![0x61, 0x41], xkb::STATE_MOD1);
    assert!(!alt_is_altgr.is_alt_combo(xkb::STATE_MOD1));
}

#[ignore = "locale pack cut"]
#[test]
fn test_no_russian_only_letters_are_decoded() {
    // Legacy Cyrillic keysyms of letters outside the Ukrainian alphabet decode to nothing.
    for ks in [0x06a3, 0x06b3, 0x06d9, 0x06f9, 0x06dc, 0x06fc, 0x06df, 0x06ff] {
        assert_eq!(keysym_to_char(ks), None, "keysym {ks:#x}");
    }
}

#[test]
fn test_dropdown_key_step() {
    use crate::ui::IdentityKey;
    assert_eq!(dropdown_key_step(XK_F4, 0, false), Some(IdentityKey::Toggle));
    assert_eq!(dropdown_key_step(XK_DOWN, xkb::STATE_MOD1, false), Some(IdentityKey::Toggle));
    assert_eq!(dropdown_key_step(XK_DOWN, 0, false), None);
    assert_eq!(dropdown_key_step(XK_DOWN, 0, true), Some(IdentityKey::Next));
    assert_eq!(dropdown_key_step(XK_KP_UP, 0, true), Some(IdentityKey::Prev));
    assert_eq!(dropdown_key_step(XK_LEFT, 0, true), None);
}

#[test]
fn test_reply_never_reaches_another_accounts_prompt() {
    use SubmitRoute::{Reply, Start};
    assert_eq!(submit_route(true, Some("alice"), "alice"), Reply);
    // Account switched while alice's second prompt waits: a fresh start for root.
    assert_eq!(submit_route(true, Some("alice"), "root"), Start);
    assert_eq!(submit_route(true, None, "root"), Start);
    assert_eq!(submit_route(false, Some("alice"), "alice"), Start);
    assert_eq!(submit_route(false, None, "alice"), Start);
}

#[test]
fn test_synthetic_input_events_are_recognised() {
    use x11rb::protocol::xproto::{ButtonPressEvent, KeyPressEvent, KEY_PRESS_EVENT};
    let key = KeyPressEvent {
        response_type: KEY_PRESS_EVENT,
        detail: 38,
        sequence: 0,
        time: 0,
        root: 1,
        event: 2,
        child: 0,
        root_x: 0,
        root_y: 0,
        event_x: 0,
        event_y: 0,
        state: KeyButMask::default(),
        same_screen: true,
    };
    assert!(!is_synthetic_input(&Event::KeyPress(key)));
    let sent = KeyPressEvent {
        response_type: KEY_PRESS_EVENT | 0x80,
        ..key
    };
    assert!(is_synthetic_input(&Event::KeyPress(sent)));
    assert!(is_synthetic_input(&Event::KeyRelease(sent)));
    let click = ButtonPressEvent {
        response_type: x11rb::protocol::xproto::BUTTON_PRESS_EVENT | 0x80,
        detail: 1,
        sequence: 0,
        time: 0,
        root: 1,
        event: 2,
        child: 0,
        root_x: 0,
        root_y: 0,
        event_x: 0,
        event_y: 0,
        state: KeyButMask::default(),
        same_screen: true,
    };
    assert!(is_synthetic_input(&Event::ButtonPress(click)));
    assert!(is_synthetic_input(&Event::ButtonRelease(click)));
    // A window manager's close request is a sent event too and must still work.
    let close =
        x11rb::protocol::xproto::ClientMessageEvent::new(32, 2, 3u32, [4u32, 0, 0, 0, 0]);
    let close = x11rb::protocol::xproto::ClientMessageEvent {
        response_type: close.response_type | 0x80,
        ..close
    };
    assert!(!is_synthetic_input(&Event::ClientMessage(close)));
}

#[test]
fn test_stop_signal_wakes_the_idle_loop() {
    let mut fds = [-1i32; 2];
    // SAFETY: Fresh non-blocking pipe for this test.
    assert_eq!(
        unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) },
        0
    );
    SIG_WAKE_FD.store(fds[1], Ordering::SeqCst);
    on_sig(libc::SIGTERM);
    SIG_WAKE_FD.store(-1, Ordering::SeqCst);
    assert!(SIG_STOP.swap(false, Ordering::SeqCst));
    let mut p = libc::pollfd {
        fd: fds[0],
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: One valid pollfd; the byte must already be there (no waiting).
    assert_eq!(unsafe { libc::poll(&mut p, 1, 0) }, 1);
    // The handler leaves errno as it found it.
    // SAFETY: Reading/writing this thread's errno.
    unsafe {
        *libc::__errno_location() = libc::EINTR;
    }
    on_sig(libc::SIGINT);
    assert_eq!(unsafe { *libc::__errno_location() }, libc::EINTR);
    SIG_STOP.store(false, Ordering::SeqCst);
    // A closed peer reads as a hang-up (used to notice a dead X server).
    // SAFETY: Closing our own pipe ends.
    unsafe {
        libc::close(fds[1]);
    }
    assert!(fd_hung_up(fds[0]));
    assert!(!fd_hung_up(-1));
    // SAFETY: Closing the read end.
    unsafe {
        libc::close(fds[0]);
    }
}

#[test]
fn test_next_wake_ms_bounds() {
    let ms = Duration::from_millis;
    assert_eq!(next_wake_ms(&[]), 1000);
    assert_eq!(next_wake_ms(&[None, None]), 1000);
    assert_eq!(next_wake_ms(&[Some(ms(530)), Some(ms(500)), None]), 500);
    // Already due → 1 ms (never 0 = busy spin, never negative = sleep forever).
    assert_eq!(next_wake_ms(&[Some(Duration::ZERO)]), 1);
    assert_eq!(next_wake_ms(&[Some(Duration::from_micros(1500))]), 2);
    assert_eq!(next_wake_ms(&[Some(Duration::from_secs(3600))]), 1000);
    assert_eq!(next_wake_ms(&[Some(Duration::MAX)]), 1000);
}
