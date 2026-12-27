// Tests moved from src/typing.rs (module `tests`). Compiled only in test builds.
use super::*;

const GROUP2: u16 = 1 << 13;
const KC: u8 = 38;

#[test]
fn test_active_group_types_ukrainian_letters() {
    // Rows laid out like a US + Ukrainian keymap: [g1 lower, g1 upper, g2 lower, g2 upper].
    let a_key = [0x61, 0x41, 0x6c6, 0x6e6]; // a A ф Ф
    let s_key = [0x73, 0x53, 0x6a6, 0x6b6]; // s S і І
    let digit_key = [0x35, 0x25, 0, 0]; // nothing in group 2: keeps its group-1 character
    let g2 = KeyButMask::from(GROUP2);
    assert_eq!(decode_row(KC, &a_key, KeyButMask::default()), Some('a'));
    assert_eq!(decode_row(KC, &a_key, KeyButMask::SHIFT), Some('A'));
    assert_eq!(decode_row(KC, &a_key, g2), Some('ф'));
    assert_eq!(decode_row(KC, &a_key, g2 | KeyButMask::SHIFT), Some('Ф'));
    assert_eq!(decode_row(KC, &s_key, g2), Some('і'));
    assert_eq!(decode_row(KC, &s_key, g2 | KeyButMask::LOCK), Some('І'));
    assert_eq!(
        decode_row(KC, &s_key, g2 | KeyButMask::LOCK | KeyButMask::SHIFT),
        Some('і')
    );
    assert_eq!(decode_row(KC, &digit_key, g2), Some('5'));
    assert_eq!(decode_row(KC, &digit_key, g2 | KeyButMask::LOCK), Some('5'), "Caps ignores digits");
    assert_eq!(decode_row(KC, &[0xff0d, 0, 0, 0], g2), None, "Return types nothing");
    assert_eq!(decode_row(KC, &[], g2), None);
    assert_eq!(decode_row(KC, &[0xffb7, 0, 0, 0], KeyButMask::default()), Some('7'));
}

#[test]
fn test_keysym_to_char_covers_ukrainian_alphabet_only() {
    let typed: String = [
        0x6e1, 0x6c2, 0x6d7, 0x6c7, 0x6ad, 0x6c4, 0x6c5, 0x6a4, 0x6d6, 0x6da, 0x6c9, 0x6a6,
        0x6a7, 0x6ca, 0x6cb, 0x6cc, 0x6cd, 0x6ce, 0x6cf, 0x6d0, 0x6d2, 0x6d3, 0x6d4, 0x6d5,
        0x6c6, 0x6c8, 0x6c3, 0x6de, 0x6db, 0x6dd, 0x6d8, 0x6c0, 0x6d1,
    ]
    .iter()
    .filter_map(|&k| keysym_to_char(k))
    .collect();
    assert_eq!(typed, "Абвгґдеєжзиіїйклмнопрстуфхцчшщьюя");
    assert_eq!(keysym_to_char(0x6bd), Some('Ґ'));
    assert_eq!(keysym_to_char(0x6b0), Some('№'));
    assert_eq!(keysym_to_char(0x0100_2019), Some('\u{2019}'));
    assert_eq!(keysym_to_char(0xe9), Some('é'));
    assert_eq!(keysym_to_char(0xffb7), Some('7'));
    assert_eq!(keysym_to_char(0xffae), Some('.'));
    assert_eq!(keysym_to_char(0xff0d), None);
    assert_eq!(keysym_to_char(0xffe1), None);
    assert_eq!(keysym_to_char(0x0100_0007), None, "Unicode control keysyms type nothing");
}

#[test]
fn test_push_char_counts_characters_not_bytes() {
    let mut buf = String::new();
    for _ in 0..80 {
        assert!(push_char(&mut buf, 'ї', 80));
    }
    assert_eq!(buf.chars().count(), 80, "80 Cyrillic letters fit an 80-character field");
    assert!(!push_char(&mut buf, 'а', 80), "the 81st is refused");
    let mut s = String::from("ab");
    assert!(!push_char(&mut s, '\u{7f}', 10), "control characters are refused");
    assert_eq!(s, "ab");
}
