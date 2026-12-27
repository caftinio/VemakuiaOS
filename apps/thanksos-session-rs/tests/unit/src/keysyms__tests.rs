// Tests moved from src/keysyms.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn table_is_sorted_and_unique() {
    assert!(KEYSYMS
        .windows(2)
        .all(|w| w[0].0.as_bytes() < w[1].0.as_bytes()));
}

#[test]
fn names_characters_and_code_points() {
    assert_eq!(keysym_from_name("Print"), Some(0xff61));
    assert_eq!(keysym_from_name("F12"), Some(0xffc9));
    assert_eq!(keysym_from_name("XF86AudioRaiseVolume"), Some(0x1008_ff13));
    assert_eq!(keysym_from_name("Multi_key"), Some(0xff20));
    assert_eq!(keysym_from_name("s"), Some(0x73));
    assert_eq!(keysym_from_name("`"), Some(0x60));
    assert_eq!(keysym_from_name("delete"), Some(0xffff));
    assert_eq!(keysym_from_name("U+0454"), Some(0x0100_0454));
    assert_eq!(keysym_from_name("0x1008ff11"), Some(0x1008_ff11));
    assert_eq!(keysym_from_name("HomePage"), Some(0x1008_ff18));
    assert_eq!(keysym_from_name("NoSuchKey"), None);
    assert_eq!(keysym_from_name(""), None);
}
