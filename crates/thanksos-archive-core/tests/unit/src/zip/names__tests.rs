// Tests moved from src/zip/names.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn dos_names_pick_the_page() {
    // "Звіт.txt" in CP866 (і is not in CP866, so use "Звет").
    let cyr = [0x87, 0xa2, 0xa5, 0xe2, b'.', b't', b'x', b't'];
    assert_eq!(decode_dos(&cyr), "Звет.txt");
    let ukr = [0xf4, 0xa6, 0xa0, 0xaa];
    assert_eq!(decode_dos(&ukr), "Їжак");
    // "Café.txt" in CP437.
    let lat = [b'C', b'a', b'f', 0x82, b'.', b't', b'x', b't'];
    assert_eq!(decode_dos(&lat), "Café.txt");
}

#[test]
fn unicode_field_wins_when_fresh() {
    let raw = b"old name";
    let mut field = vec![1];
    field.extend_from_slice(&crc32fast::hash(raw).to_le_bytes());
    field.extend_from_slice("їжак".as_bytes());
    assert_eq!(decode(raw, false, Some(&field)), "їжак");
    field[1] ^= 1;
    assert_eq!(decode(raw, false, Some(&field)), "old name");
    assert_eq!(decode("ґанок".as_bytes(), true, None), "ґанок");
}

#[test]
fn names_are_checked() {
    assert!(check("a/b.txt").is_ok());
    assert!(check("dir/").is_ok());
    assert!(check("..a/b..").is_ok());
    for bad in ["", "/etc/passwd", "a/../b", "..", "a\0b", "../x"] {
        assert!(matches!(check(bad), Err(Error::Refused(_))), "{bad:?}");
    }
}
