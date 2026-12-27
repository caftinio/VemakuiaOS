// Tests moved from src/keytext.rs (module `tests`). Compiled only in test builds.
use super::*;

// Keycode 42 = the `g` key of a `us,ua` keymap: g G Cyrillic_ghe Cyrillic_GHE.
fn us_ua() -> TextKeymap {
    TextKeymap::from_table(42, 4, vec![0x67, 0x47, 0x06c7, 0x06e7])
}

#[test]
fn second_layout_group_types_ukrainian_letters() {
    let km = us_ua();
    assert_eq!(km.typed_char(42, 0), Some('g'));
    assert_eq!(km.typed_char(42, 1), Some('G'));
    assert_eq!(km.typed_char(42, 1 << 13), Some('г'));
    assert_eq!(km.typed_char(42, (1 << 13) | 1), Some('Г'));
    // Caps Lock flips case in both layouts.
    assert_eq!(km.typed_char(42, (1 << 13) | 2), Some('Г'));
}

#[test]
fn ctrl_and_alt_combos_never_type_text() {
    let km = us_ua();
    assert_eq!(km.typed_char(42, 1 << 2), None);
    assert_eq!(km.typed_char(42, 1 << 3), None);
    assert_eq!(km.typed_char(42, (1 << 13) | (1 << 2)), None);
}

#[test]
fn whole_cyrillic_block_decodes() {
    let word: String = [0x06c7, 0x06d2, 0x06d5, 0x06c4, 0x06c5, 0x06ce, 0x06d8]
        .iter()
        .filter_map(|&s| keysym_to_char(s))
        .collect();
    assert_eq!(word, "грудень");
    assert_eq!(keysym_to_char(0x06e1), Some('А'));
    // Letters outside the Ukrainian alphabet are not decoded (shared THANKSOS decoder).
    for s in [0x06d9, 0x06dc, 0x06df, 0x06a3, 0x06f9, 0x06fc, 0x06ff, 0x06b3] {
        assert_eq!(keysym_to_char(s), None, "{s:#x}");
    }
    for (s, c) in [(0x06a4, 'є'), (0x06a6, 'і'), (0x06a7, 'ї'), (0x06ad, 'ґ'), (0x06bd, 'Ґ')] {
        assert_eq!(keysym_to_char(s), Some(c));
    }
    assert_eq!(keysym_to_char(0xffb7), Some('7'));
    assert_eq!(keysym_to_char(0xff0d), None);
}

#[test]
fn missing_group_falls_back_to_first_layout() {
    // Two-column table (single layout): group 1 has nothing, so use group 0.
    let km = TextKeymap::from_table(10, 2, vec![0x61, 0x41]);
    assert_eq!(km.typed_char(10, 1 << 13), Some('a'));
    assert_eq!(km.typed_char(9, 0), None);
}

#[test]
fn altgr_types_the_third_level_letter() {
    // `ua` layout `г` key: г Г ґ Ґ in group 2 (columns G1L1 G1L2 G2L1 G2L2 G1L3 G1L4 G2L3 G2L4).
    let km = TextKeymap::from_table(42, 8, vec![0x67, 0x47, 0x06c7, 0x06e7, 0, 0, 0x06ad, 0x06bd]);
    let ua = 1 << 13;
    assert_eq!(km.typed_char(42, ua | xkb::STATE_MOD5), Some('ґ'));
    assert_eq!(km.typed_char(42, ua | xkb::STATE_MOD5 | 1), Some('Ґ'));
    assert_eq!(km.typed_char(42, ua), Some('г'));
}

#[test]
fn num_lock_selects_keypad_digits() {
    // KP_7 key: KP_Home / KP_7; KP_Add key: KP_Add only.
    let km = TextKeymap::from_table(79, 2, vec![0xff95, 0xffb7, 0xffab, 0xffab]);
    assert_eq!(km.typed_char(79, 0), None, "Num Lock off: Home, not a digit");
    assert_eq!(km.typed_char(79, STATE_NUM_LOCK), Some('7'));
    assert_eq!(km.typed_char(79, STATE_NUM_LOCK | 1), None, "Shift undoes Num Lock");
    assert_eq!(km.typed_char(80, STATE_NUM_LOCK), Some('+'));
    assert_eq!(km.typed_char(80, 0), Some('+'));
}

#[test]
fn empty_or_short_keymaps_never_panic() {
    let empty = TextKeymap::default();
    assert_eq!(empty.typed_char(38, 0), None);
    let short = TextKeymap::from_table(10, 4, vec![0x61]);
    for kc in [0u8, 9, 10, 11, 255] {
        for st in [0u16, 1, 2, 1 << 13, 3 << 13, 0xffff] {
            let _ = short.typed_char(kc, st);
        }
    }
    assert_eq!(short.typed_char(10, 0), Some('a'));
}
