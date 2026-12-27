// Tests moved from src/ui/keys.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn keysyms_ukrainian_and_numpad() {
    assert_eq!(keysym_to_char(0x61), Some('a'));
    assert_eq!(keysym_to_char(0x06c1), Some('а'));
    assert_eq!(keysym_to_char(0x06a7), Some('ї'));
    assert_eq!(keysym_to_char(0x06bd), Some('Ґ'));
    assert_eq!(keysym_to_char(XK_RETURN), None);
    // no letters outside the Ukrainian alphabet from the legacy block
    for ks in [0x06d9u32, 0x06dc, 0x06df] {
        assert_eq!(keysym_to_char(ks), None);
    }
    let km = Keymap::from_parts(8, 4, vec![0x61, 0x41, 0x06c6, 0x06e6]);
    assert_eq!(km.char_of(8, 0), Some('a'));
    assert_eq!(km.char_of(8, STATE_SHIFT), Some('A'));
    assert_eq!(km.char_of(8, 1 << 13), Some('ф'), "second group");
    assert_eq!(km.char_of(8, (1 << 13) | STATE_SHIFT), Some('Ф'));
    assert_eq!(km.char_of(8, STATE_LOCK), Some('A'));
    assert_eq!(km.latin_keysym(8), 0x61);
    assert_eq!(km.char_of(9, 0), None);

    // NumPad digits + operators under NumLock (STATE_MOD2) and in Ukrainian group
    let kp = Keymap::from_parts(
        80,
        2,
        vec![
            0xff9c, 0xffb1, // 80: KP_End / KP_1
            0xff9f, 0xffae, // 81: KP_Delete / KP_Decimal
            0xffab, 0,      // 82: KP_Add
        ],
    );
    assert_eq!(kp.char_of(80, STATE_MOD2), Some('1'));
    assert_eq!(kp.char_of(80, (1 << 13) | STATE_MOD2), Some('1'));
    assert_eq!(kp.keysym(80, 0), XK_KP_END);
    assert_eq!(kp.char_of(80, 0), None);
    assert_eq!(kp.char_of(81, STATE_MOD2), Some('.'));
    assert_eq!(kp.keysym(81, 0), XK_KP_DELETE);
    assert_eq!(kp.char_of(82, 0), Some('+'));
}
