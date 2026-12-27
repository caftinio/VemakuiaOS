// Tests moved from src/xtext.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn compound_text_from_a_legacy_terminal_title_decodes_exactly() {
    // Exact bytes a UTF-8-locale Xlib wrote for "Блакитне вікно — Нотатки ґ є ї" (QA repro).
    let raw: &[u8] = &[
        0x1b, 0x2d, 0x4c, 0xb1, 0xdb, 0xd0, 0xda, 0xd8, 0xe2, 0xdd, 0xd5, 0x20, 0xd2, 0xf6,
        0xda, 0xdd, 0xde, 0x20, 0x1b, 0x25, 0x47, 0xe2, 0x80, 0x94, 0x1b, 0x25, 0x40, 0x20,
        0xbd, 0xde, 0xe2, 0xd0, 0xe2, 0xda, 0xd8, 0x20, 0x1b, 0x25, 0x47, 0xd2, 0x91, 0x1b,
        0x25, 0x40, 0x20, 0xf4, 0x20, 0xf7,
    ];
    assert_eq!(decode_compound_text(raw), "Блакитне вікно — Нотатки ґ є ї");
}

#[test]
fn compound_text_ascii_with_utf8_segment() {
    let mut raw = b"Green notes ".to_vec();
    raw.extend_from_slice(&[0x1b, b'%', b'G']);
    raw.extend_from_slice("—".as_bytes());
    raw.extend_from_slice(&[0x1b, b'%', b'@']);
    raw.extend_from_slice(b" end");
    assert_eq!(decode_compound_text(&raw), "Green notes — end");
}

#[test]
fn compound_text_default_gr_is_latin1_and_greek_designation_works() {
    assert_eq!(decode_compound_text(b"Caf\xe9"), "Café");
    assert_eq!(decode_compound_text(&[0x1b, b'-', b'F', 0xe1, 0xe2, 0xe3]), "αβγ");
    assert_eq!(decode_compound_text(&[0x1b, b'-', b'B', 0xb3, 0xf3]), "łó");
}

#[test]
fn compound_text_extended_segment_and_unknown_sets_never_leak_escapes() {
    let name = b"utf-8\x02";
    let body = "Київ".as_bytes();
    let len = name.len() + body.len();
    let mut raw = vec![0x1b, b'%', b'/', b'2', 0x80 + (len / 128) as u8, 0x80 + (len % 128) as u8];
    raw.extend_from_slice(name);
    raw.extend_from_slice(body);
    raw.extend_from_slice(b"!");
    assert_eq!(decode_compound_text(&raw), "Київ!");
    // A two-byte Asian set we do not map: replacement characters, no ESC bytes / fragments.
    let out = decode_compound_text(&[0x1b, b'$', b')', b'A', 0xc4, 0xe3, b'x']);
    assert_eq!(out, "\u{fffd}x");
    assert!(!out.contains('\u{1b}'));
    // Truncated escape at the end is dropped quietly.
    assert_eq!(decode_compound_text(&[b'a', 0x1b]), "a");
    assert_eq!(decode_compound_text(&[b'a', 0x1b, b'%', b'G', 0xd0, 0x99]), "aЙ");
}

#[test]
fn text_property_types() {
    assert_eq!(decode_text_property(false, true, b"Caf\xe9"), "Café");
    assert_eq!(decode_text_property(true, false, "Café".as_bytes()), "Café");
    assert_eq!(decode_text_property(false, false, "Café".as_bytes()), "Café");
    assert_eq!(decode_text_property(false, false, &[0x1b, b'-', b'L', 0xb1]), "Б");
}
