// Tests moved from src/keymap.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_keysym_to_char_latin_and_ukrainian() {
    assert_eq!(keysym_to_char(0x0061), Some('a'));
    assert_eq!(keysym_to_char(0x0041), Some('A'));
    assert_eq!(keysym_to_char(0x06a4), Some('є'));
    assert_eq!(keysym_to_char(0x06b4), Some('Є'));
    assert_eq!(keysym_to_char(0x06a6), Some('і'));
    assert_eq!(keysym_to_char(0x06a7), Some('ї'));
    assert_eq!(keysym_to_char(0x06ad), Some('ґ'));
    assert_eq!(keysym_to_char(0x06cf), Some('о'));
    assert_eq!(keysym_to_char(0x0100_0456), Some('і'));
    assert_eq!(keysym_to_char(0xffb7), Some('7'));
    assert_eq!(keysym_to_char(0xffaa), Some('*'));
    assert_eq!(keysym_to_char(XK_ESCAPE), None);
}

#[test]
fn test_keysym_to_char_has_no_non_ukrainian_legacy_cyrillic() {
    // Legacy keysyms for letters outside the Ukrainian alphabet decode to nothing.
    for ks in [0x06a3u32, 0x06b3, 0x06d9, 0x06dc, 0x06df, 0x06f9, 0x06fc, 0x06ff] {
        assert_eq!(keysym_to_char(ks), None, "keysym {ks:#x}");
    }
    assert_eq!(keysym_to_char(0x06e6), Some('Ф'));
    assert_eq!(keysym_to_char(0), None);
    assert_eq!(keysym_to_char(u32::MAX), None);
}

#[test]
fn test_empty_keymap_never_panics() {
    let km = MultiGroupKeymap::from_parts(8, 0, Vec::new());
    assert_eq!(km.decode_char(0, 0xffff), None);
    assert_eq!(km.shortcut_keysym(255), 0);
    // per_kc larger than the table: out-of-range reads give 0, not a panic
    let km = MultiGroupKeymap::from_parts(8, 4, vec![0x61]);
    assert_eq!(km.decode_char(8, 0), Some('a'));
    assert_eq!(km.decode_char(200, 3 << 13 | 3), None);
}

#[test]
fn test_shortcut_keysym_latin_fallback_when_cyrillic_group_is_first() {
    // keycode 38 = physical "A" key, keycode 9 = Escape; 4 keysyms per keycode (2 groups)
    let mut table = vec![0u32; 4 * 2];
    // ua,us: group 0 = Cyrillic ef, group 1 = Latin a
    table[0..4].copy_from_slice(&[0x06c6, 0x06e6, 0x0061, 0x0041]);
    table[4..8].copy_from_slice(&[0xff1b, 0, 0xff1b, 0]);
    let km = MultiGroupKeymap::from_parts(38, 4, table.clone());
    assert_eq!(km.group0_keysym(38), 0x06c6);
    assert_eq!(km.shortcut_keysym(38), 0x0061, "Ctrl+A must still select all");
    assert_eq!(km.shortcut_keysym(39), 0xff1b, "function keys are unchanged");
    assert_eq!(km.decode_char(38, 0), Some('ф'), "typing still uses the active group");
    // us,ua: Latin first -> unchanged
    table[0..4].copy_from_slice(&[0x0061, 0x0041, 0x06c6, 0x06e6]);
    let km = MultiGroupKeymap::from_parts(38, 4, table);
    assert_eq!(km.shortcut_keysym(38), 0x0061);
    assert_eq!(km.decode_char(38, 1 << 13), Some('ф'));
}

#[test]
fn test_numpad_numlock_and_ukrainian_group() {
    // Keycode 87 = KP_End (0xff9c) / KP_1 (0xffb1); keycode 42 = g / G / п / П + AltGr ґ / Ґ
    let table = vec![
        0xff9c, 0xffb1, 0, 0, 0, 0, // kc 87: KP_End / KP_1
        0x0067, 0x0047, 0x06d0, 0x06f0, 0x06ad, 0x06bd, // kc 88: g G п П ґ Ґ
    ];
    let km = MultiGroupKeymap::from_parts(87, 6, table);
    // NumLock off -> KP_End (non-printable navigation)
    assert_eq!(km.decode_char(87, 0), None);
    // NumLock on (Mod2 = 0x10) -> '1'
    assert_eq!(km.decode_char(87, thanksos_common_rs::xkb::STATE_MOD2), Some('1'));
    // NumLock + Shift -> KP_End (Shift inverts NumLock)
    assert_eq!(
        km.decode_char(
            87,
            thanksos_common_rs::xkb::STATE_MOD2 | thanksos_common_rs::xkb::STATE_SHIFT
        ),
        None
    );
    // Ukrainian group 1 + AltGr -> 'ґ', Shift+AltGr -> 'Ґ'
    let g1 = 1u16 << 13;
    assert_eq!(km.decode_char(88, g1), Some('п'));
    assert_eq!(km.decode_char(88, g1 | thanksos_common_rs::xkb::DEFAULT_LEVEL3_MASK), Some('ґ'));
    assert_eq!(
        km.decode_char(
            88,
            g1 | thanksos_common_rs::xkb::DEFAULT_LEVEL3_MASK | thanksos_common_rs::xkb::STATE_SHIFT
        ),
        Some('Ґ')
    );
}

#[test]
fn test_mapping_notify_kinds_that_reload_keymap() {
    assert!(mapping_reload_needed(Mapping::KEYBOARD));
    assert!(mapping_reload_needed(Mapping::MODIFIER));
    assert!(!mapping_reload_needed(Mapping::POINTER));
}
