// Tests moved from src/xkb.rs (module `tests`). Compiled only in test builds.
use super::*;

const G1: u16 = 1 << 13;

// Two keycodes (min 10), 4 columns: [us lower, us upper, ua lower, ua upper].
fn us_ua() -> CoreKeymap {
    CoreKeymap::from_parts(
        10,
        4,
        vec![
            0x0061, 0x0041, 0x06c6, 0x06e6, // a A ф Ф
            0x0073, 0x0053, 0x06a6, 0x06b6, // s S і І
        ],
    )
}

#[test]
fn test_active_group_and_key_mods_decode() {
    assert_eq!(active_group(0), 0);
    assert_eq!(active_group(G1), 1);
    assert_eq!(active_group(2 << 13), 2);
    assert_eq!(active_group((3 << 13) | 0xff), 3);
    let m = KeyMods::from_state(G1 | STATE_SHIFT | STATE_LOCK | STATE_MOD5, 0);
    assert!(m.shift && m.caps && m.level3 && !m.ctrl && !m.alt);
    assert_eq!(m.group, 1);
    // AltGr bound to Mod3 (0x20) instead of Mod5
    let m3 = KeyMods::from_state(0x20, 0x20);
    assert!(m3.level3);
    assert!(!KeyMods::from_state(STATE_MOD5, 0x20).level3);
}

#[test]
fn test_group_bits_pick_the_active_layout_and_caps_letters_only() {
    let km = us_ua();
    assert_eq!(km.text_char(10, 0), Some('a'));
    assert_eq!(km.text_char(10, STATE_SHIFT), Some('A'));
    assert_eq!(km.text_char(10, G1), Some('ф'));
    assert_eq!(km.text_char(10, G1 | STATE_SHIFT), Some('Ф'));
    assert_eq!(km.text_char(11, G1), Some('і'));
    assert_eq!(km.text_char(11, G1 | STATE_LOCK), Some('І'));
    assert_eq!(km.text_char(11, G1 | STATE_LOCK | STATE_SHIFT), Some('і'));
    // Ctrl does not change the chosen column
    assert_eq!(km.text_char(11, G1 | STATE_CONTROL), Some('і'));
    // Caps Lock leaves digits / punctuation alone
    let digits = CoreKeymap::from_parts(10, 2, vec![0x31, 0x21]);
    assert_eq!(digits.text_char(10, STATE_LOCK), Some('1'));
    assert_eq!(digits.text_char(10, STATE_LOCK | STATE_SHIFT), Some('!'));
    // Out-of-range keycodes are harmless
    assert_eq!(km.lookup(3, 0), 0);
    assert_eq!(km.lookup(200, 0), 0);
    assert!(CoreKeymap::default().text_char(10, 0).is_none());
}

#[test]
fn test_altgr_level3_ukrainian_ghe_with_upturn() {
    let km3 = CoreKeymap::from_parts(10, 7, vec![0x06c7, 0x06e7, 0x06c7, 0x06e7, 0x06ad, 0x06bd, 0x06ad]);
    assert_eq!(km3.text_char(10, STATE_MOD5), Some('ґ'));
    assert_eq!(km3.text_char(10, STATE_MOD5 | STATE_SHIFT), Some('Ґ'));
    assert_eq!(km3.text_char(10, STATE_MOD5 | STATE_LOCK), Some('Ґ'));
    assert_eq!(km3.text_char(10, 0), Some('г'));
    // `us,ua`: group 2's third level packed into columns 4/5.
    let usua = CoreKeymap::from_parts(10, 6, vec![0x75, 0x55, 0x06c7, 0x06e7, 0x06ad, 0x06bd]);
    assert_eq!(usua.text_char(10, G1 | STATE_MOD5), Some('ґ'));
    assert_eq!(usua.text_char(10, G1 | STATE_MOD5 | STATE_SHIFT), Some('Ґ'));
    assert_eq!(usua.text_char(10, G1), Some('г'));
    assert_eq!(usua.text_char(10, 0), Some('u'));
    // Custom AltGr mask
    assert_eq!(usua.lookup_with_level3(10, G1 | 0x20, 0x20), 0x06ad);
}

#[test]
fn test_pick_level_keysym_rules() {
    let g = [0x06c7, 0x06e7, 0x06ad, 0x06bd];
    assert_eq!(keysym_to_char(pick_level_keysym(g, false, false, false)), Some('г'));
    assert_eq!(keysym_to_char(pick_level_keysym(g, true, false, false)), Some('Г'));
    assert_eq!(keysym_to_char(pick_level_keysym(g, false, false, true)), Some('ґ'));
    assert_eq!(keysym_to_char(pick_level_keysym(g, true, false, true)), Some('Ґ'));
    assert_eq!(keysym_to_char(pick_level_keysym(g, true, true, true)), Some('ґ'));
    // Level 3 missing → falls back to level 1/2
    let no3 = [0x61, 0x41, 0, 0];
    assert_eq!(pick_level_keysym(no3, false, false, true), 0x61);
    // Single-column Unicode letter: derive the capital
    let single = [0x0100_0491, 0, 0, 0];
    assert_eq!(keysym_to_char(pick_level_keysym(single, true, false, false)), Some('Ґ'));
    assert_eq!(char_to_keysym('a'), 0x61);
    assert_eq!(char_to_keysym('Ґ'), 0x0100_0490);
}

#[test]
fn test_keysym_to_char_unicode_and_ukrainian_cyrillic() {
    for (ks, ch) in [
        (0x06a4, 'є'), (0x06a7, 'ї'), (0x06ad, 'ґ'), (0x06bd, 'Ґ'), (0x06b6, 'І'),
        (0x06d1, 'я'), (0x06f1, 'Я'), (0x06b0, '№'), (0x00e9, 'é'), (0x20, ' '),
        (0x0100_65e5, '日'), (0x0100_0491, 'ґ'),
    ] {
        assert_eq!(keysym_to_char(ks), Some(ch), "{ks:#x}");
    }
    for ks in [0xff0d, 0xff08, 0xffbe, 0xfe03, 0x0100_0008, 0x0100_007f, 0x06d9, 0x06df, 0x06dc] {
        assert_eq!(keysym_to_char(ks), None, "{ks:#x}");
    }
}

#[test]
fn test_level3_mask_from_modmap_and_xkb_events() {
    // keycode 92 = ISO_Level3_Shift, bound to Mod5 (index 7) with 2 keycodes per modifier
    let km = CoreKeymap::from_parts(90, 1, vec![0x61, 0x62, XK_ISO_LEVEL3_SHIFT]);
    let mut modmap = vec![0u8; 16];
    modmap[14] = 92;
    assert_eq!(level3_mask_from_modmap(&km, 2, &modmap), STATE_MOD5);
    let mut mod3 = vec![0u8; 16];
    mod3[10] = 92; // Mod3 = index 5
    assert_eq!(level3_mask_from_modmap(&km, 2, &mod3), 1 << 5);
    assert_eq!(level3_mask_from_modmap(&us_ua(), 2, &modmap), DEFAULT_LEVEL3_MASK);
    assert_eq!(level3_mask_from_modmap(&km, 0, &[]), DEFAULT_LEVEL3_MASK);

    assert!(is_xkb_keymap_change(&[85, 0, 0, 0], 85));
    assert!(is_xkb_keymap_change(&[85 | 0x80, 1, 0, 0], 85));
    assert!(!is_xkb_keymap_change(&[85, 2, 0, 0], 85));
    assert!(!is_xkb_keymap_change(&[86, 1], 85));
    assert!(!is_xkb_keymap_change(&[85], 85));
}

#[test]
fn test_keymap_change_event_typed_and_raw() {
    use x11rb::protocol::xkb::{MapNotifyEvent, NewKeyboardNotifyEvent, StateNotifyEvent};
    // Typed form (XKEYBOARD cached on the connection), with or without a raw event code.
    assert!(is_keymap_change_event(&Event::XkbMapNotify(MapNotifyEvent::default()), Some(85)));
    assert!(is_keymap_change_event(&Event::XkbMapNotify(MapNotifyEvent::default()), None));
    assert!(is_keymap_change_event(
        &Event::XkbNewKeyboardNotify(NewKeyboardNotifyEvent::default()),
        Some(85)
    ));
    assert!(!is_keymap_change_event(&Event::XkbStateNotify(StateNotifyEvent::default()), Some(85)));
    // Raw form (XKEYBOARD not cached).
    assert!(is_keymap_change_event(&Event::Unknown(vec![85, 1, 0, 0]), Some(85)));
    assert!(is_keymap_change_event(&Event::Unknown(vec![85 | 0x80, 0, 0, 0]), Some(85)));
    assert!(!is_keymap_change_event(&Event::Unknown(vec![85, 2, 0, 0]), Some(85)));
    assert!(!is_keymap_change_event(&Event::Unknown(vec![85, 1, 0, 0]), None));
    assert!(!is_keymap_change_event(&Event::Unknown(vec![86, 1, 0, 0]), Some(85)));
}

#[test]
fn test_numpad_digits_decimal_navigation_and_operators() {
    // Keycodes 80..97: KP_0..KP_9, KP_Decimal, and single-level keypad operators.
    // 2 columns per keycode: [level1 (nav/op), level2 (digit/decimal or 0)].
    let km = CoreKeymap::from_parts(
        80,
        2,
        vec![
            0xff9e, 0xffb0, // 80: KP_Insert / KP_0
            0xff9c, 0xffb1, // 81: KP_End    / KP_1
            0xff99, 0xffb2, // 82: KP_Down   / KP_2
            0xff9b, 0xffb3, // 83: KP_Next   / KP_3
            0xff96, 0xffb4, // 84: KP_Left   / KP_4
            0xff9d, 0xffb5, // 85: KP_Begin  / KP_5
            0xff98, 0xffb6, // 86: KP_Right  / KP_6
            0xff95, 0xffb7, // 87: KP_Home   / KP_7
            0xff97, 0xffb8, // 88: KP_Up     / KP_8
            0xff9a, 0xffb9, // 89: KP_Prior  / KP_9
            0xff9f, 0xffae, // 90: KP_Delete / KP_Decimal
            0xffab, 0,      // 91: KP_Add
            0xffad, 0,      // 92: KP_Subtract
            0xffaa, 0xffaa, // 93: KP_Multiply
            0xffaf, 0,      // 94: KP_Divide
            0xffbd, 0,      // 95: KP_Equal
            0xffac, 0,      // 96: KP_Separator
            0xff80, 0,      // 97: KP_Space
        ],
    );

    let m = KeyMods::from_state(STATE_MOD2, 0);
    assert!(m.numlock && !m.shift);

    // NumLock ON (no Shift): types '0'..'9' and '.'
    for d in 0u8..=9 {
        let expected = (b'0' + d) as char;
        assert_eq!(km.text_char(80 + d, STATE_MOD2), Some(expected));
        // Also works in Ukrainian group (G1) when group 2 column is absent
        assert_eq!(km.text_char(80 + d, G1 | STATE_MOD2), Some(expected));
    }
    assert_eq!(km.text_char(90, STATE_MOD2), Some('.'));

    // NumLock OFF + Shift: also types '0'..'9' and '.'
    for d in 0u8..=9 {
        let expected = (b'0' + d) as char;
        assert_eq!(km.text_char(80 + d, STATE_SHIFT), Some(expected));
    }
    assert_eq!(km.text_char(90, STATE_SHIFT), Some('.'));

    // NumLock ON + Shift: reverts to navigation keysym (e.g. KP_End, KP_Delete)
    assert_eq!(km.lookup(81, STATE_MOD2 | STATE_SHIFT), 0xff9c); // XK_KP_End
    assert_eq!(km.text_char(81, STATE_MOD2 | STATE_SHIFT), None);
    assert_eq!(km.lookup(90, STATE_MOD2 | STATE_SHIFT), 0xff9f); // XK_KP_Delete
    assert_eq!(km.text_char(90, STATE_MOD2 | STATE_SHIFT), None);

    // NumLock OFF (no Shift): navigation keysyms
    assert_eq!(km.lookup(81, 0), 0xff9c);
    assert_eq!(km.text_char(81, 0), None);
    assert_eq!(km.lookup(90, 0), 0xff9f);
    assert_eq!(km.text_char(90, 0), None);

    // Keypad operators type properly regardless of NumLock or Shift
    for (kc, ch) in [
        (91, '+'), (92, '-'), (93, '*'), (94, '/'), (95, '='), (96, ','), (97, ' '),
    ] {
        assert_eq!(km.text_char(kc, 0), Some(ch));
        assert_eq!(km.text_char(kc, STATE_MOD2), Some(ch));
        assert_eq!(km.text_char(kc, STATE_SHIFT), Some(ch));
        assert_eq!(km.text_char(kc, STATE_MOD2 | STATE_SHIFT), Some(ch));
    }

    // Non-printable keypad keys return None from keysym_to_char
    for ks in [0xff8d, 0xff95, 0xff96, 0xff97, 0xff98, 0xff9c, 0xff9e, 0xff9f] {
        assert_eq!(keysym_to_char(ks), None, "{ks:#x}");
    }
}
