// Tests moved from src/keytext.rs (module `tests`). Compiled only in test builds.
use super::*;

const G2: u16 = 1 << 13;
const SHIFT: u16 = 1;
const CAPS: u16 = 2;
const ALTGR: u16 = xkb::STATE_MOD5;

/// us,ua keymap with 8 columns per key (G1L1 G1L2 G2L1 G2L2 G1L3 G1L4 G2L3 G2L4),
/// min keycode 8: Esc, f/а, ]/ї, '/є, s/і, u/г (AltGr ґ), 1/!.
fn us_ua() -> KeyText {
    let rows: [[u32; 8]; 7] = [
        [0xff1b, 0, 0, 0, 0, 0, 0, 0],
        [0x66, 0x46, 0x6c1, 0x6e1, 0, 0, 0, 0],
        [0x5d, 0x7d, 0x6a7, 0x6b7, 0, 0, 0, 0],
        [0x27, 0x22, 0x6a4, 0x6b4, 0, 0, 0, 0],
        [0x73, 0x53, 0x6a6, 0x6b6, 0, 0, 0, 0],
        [0x75, 0x55, 0x6c7, 0x6e7, 0, 0, 0x6ad, 0x6bd],
        [0x31, 0x21, 0, 0, 0, 0, 0, 0],
    ];
    let flat: Vec<u32> = rows.iter().flat_map(|r| r.iter().copied()).collect();
    KeyText::from_keymap(CoreKeymap::from_parts(8, 8, flat), xkb::DEFAULT_LEVEL3_MASK)
}

#[test]
fn latin_group_types_latin() {
    let k = us_ua();
    assert_eq!(k.typed_char(9, 0), Some('f'));
    assert_eq!(k.typed_char(9, SHIFT), Some('F'));
}

#[test]
fn ukrainian_group_types_cyrillic_not_latin() {
    let k = us_ua();
    assert_eq!(k.typed_char(9, G2), Some('а'));
    assert_eq!(k.typed_char(9, G2 | SHIFT), Some('А'));
    assert_eq!(k.typed_char(10, G2), Some('ї'));
    assert_eq!(k.typed_char(11, G2 | SHIFT), Some('Є'));
    assert_eq!(k.typed_char(12, G2), Some('і'));
    // Caps Lock flips letters in the Ukrainian group too; Shift+Caps is lowercase.
    assert_eq!(k.typed_char(9, G2 | CAPS), Some('А'));
    assert_eq!(k.typed_char(9, G2 | CAPS | SHIFT), Some('а'));
}

#[test]
fn altgr_types_ukrainian_ghe_with_upturn() {
    let k = us_ua();
    assert_eq!(k.typed_char(13, G2), Some('г'));
    assert_eq!(k.typed_char(13, G2 | ALTGR), Some('ґ'));
    assert_eq!(k.typed_char(13, G2 | ALTGR | SHIFT), Some('Ґ'));
}

#[test]
fn single_group_key_falls_back_to_group_zero() {
    let k = us_ua();
    assert_eq!(k.typed_char(14, G2), Some('1'));
    assert_eq!(k.typed_char(14, G2 | SHIFT), Some('!'));
}

#[test]
fn non_printable_and_unknown_keycodes_type_nothing() {
    let k = us_ua();
    assert_eq!(k.typed_char(8, 0), None); // Escape
    assert_eq!(k.typed_char(3, 0), None); // below min keycode
    assert_eq!(k.typed_char(200, 0), None); // past the table
    assert_eq!(KeyText::default().typed_char(9, 0), None); // empty keymap
}

#[test]
fn only_ukrainian_cyrillic_keysyms_decode() {
    for (sym, ch) in [(0x6ad, 'ґ'), (0x6bd, 'Ґ'), (0x6a4, 'є'), (0x6a6, 'і'), (0x6a7, 'ї')] {
        assert_eq!(xkb::keysym_to_char(sym), Some(ch));
    }
    // Letters that are not in the Ukrainian alphabet are never produced.
    for sym in [0x6a3, 0x6b3, 0x6d9, 0x6dc, 0x6df, 0x6f9, 0x6fc, 0x6ff] {
        assert_eq!(xkb::keysym_to_char(sym), None, "keysym {sym:#x}");
    }
    assert_eq!(xkb::keysym_to_char(0x0100_0491), Some('ґ'));
    assert_eq!(xkb::keysym_to_char(0xff0d), None);
}
