// Tests moved from src/super_keys.rs (module `tests`). Compiled only in test builds.
use super::*;

const DIGITS: [u8; 9] = [10, 11, 12, 13, 14, 15, 16, 17, 18];
const SPACE: u8 = 65;
const SUPER: u16 = 0x0040;
const NUM: u16 = 0x0010;

#[test]
fn super_digit_picks_the_button() {
    let ign = MOD_LOCK | NUM;
    assert_eq!(
        digit_action_for(SUPER, 10, SUPER, &DIGITS, ign),
        Some(SuperDigitAction {
            slot: 0,
            new_instance: false
        })
    );
    assert_eq!(
        digit_action_for(SUPER, 18, SUPER, &DIGITS, ign),
        Some(SuperDigitAction {
            slot: 8,
            new_instance: false
        })
    );
    // NumLock / CapsLock on change nothing.
    assert_eq!(
        digit_action_for(SUPER | NUM | MOD_LOCK, 12, SUPER, &DIGITS, ign),
        Some(SuperDigitAction {
            slot: 2,
            new_instance: false
        })
    );
}

#[test]
fn super_shift_digit_launches_new_instance() {
    let ign = MOD_LOCK | NUM;
    assert_eq!(
        digit_action_for(SUPER | MOD_SHIFT, 10, SUPER, &DIGITS, ign),
        Some(SuperDigitAction {
            slot: 0,
            new_instance: true
        })
    );
    assert_eq!(
        digit_action_for(SUPER | MOD_SHIFT | NUM | MOD_LOCK, 18, SUPER, &DIGITS, ign),
        Some(SuperDigitAction {
            slot: 8,
            new_instance: true
        })
    );
}

#[test]
fn other_digit_combinations_are_not_ours() {
    let ign = MOD_LOCK | NUM;
    assert_eq!(digit_action_for(SUPER | MOD_CTRL, 10, SUPER, &DIGITS, ign), None);
    assert_eq!(digit_action_for(SUPER | MOD_ALT, 10, SUPER, &DIGITS, ign), None);
    assert_eq!(
        digit_action_for(SUPER | MOD_SHIFT | MOD_CTRL, 10, SUPER, &DIGITS, ign),
        None
    );
    assert_eq!(
        digit_action_for(SUPER | MOD_SHIFT | MOD_ALT, 10, SUPER, &DIGITS, ign),
        None
    );
    assert_eq!(digit_action_for(0, 10, SUPER, &DIGITS, ign), None);
    assert_eq!(digit_action_for(MOD_SHIFT, 10, SUPER, &DIGITS, ign), None);
    assert_eq!(digit_action_for(SUPER, 19, SUPER, &DIGITS, ign), None);
    assert_eq!(digit_action_for(SUPER, 10, 0, &DIGITS, ign), None);
}

#[test]
fn super_space_and_shift_space_match_with_locks_and_reject_others() {
    let ign = MOD_LOCK | NUM;
    assert_eq!(
        super_space_dir_for(SUPER, SPACE, SUPER, SPACE, ign),
        Some(SuperSpaceDir::Forward)
    );
    assert_eq!(
        super_space_dir_for(SUPER | NUM | MOD_LOCK, SPACE, SUPER, SPACE, ign),
        Some(SuperSpaceDir::Forward)
    );
    assert_eq!(
        super_space_dir_for(SUPER | MOD_SHIFT, SPACE, SUPER, SPACE, ign),
        Some(SuperSpaceDir::Backward)
    );
    assert_eq!(
        super_space_dir_for(SUPER | MOD_SHIFT | NUM | MOD_LOCK, SPACE, SUPER, SPACE, ign),
        Some(SuperSpaceDir::Backward)
    );
    // Reject extra modifiers, bare Space, wrong keycode, missing masks.
    assert_eq!(super_space_dir_for(SUPER | MOD_CTRL, SPACE, SUPER, SPACE, ign), None);
    assert_eq!(super_space_dir_for(SUPER | MOD_ALT, SPACE, SUPER, SPACE, ign), None);
    assert_eq!(
        super_space_dir_for(SUPER | MOD_SHIFT | MOD_CTRL, SPACE, SUPER, SPACE, ign),
        None
    );
    assert_eq!(super_space_dir_for(0, SPACE, SUPER, SPACE, ign), None);
    assert_eq!(super_space_dir_for(MOD_SHIFT, SPACE, SUPER, SPACE, ign), None);
    assert_eq!(super_space_dir_for(SUPER, 10, SUPER, SPACE, ign), None);
    assert_eq!(super_space_dir_for(SUPER, SPACE, 0, SPACE, ign), None);
    assert_eq!(super_space_dir_for(SUPER, SPACE, SUPER, 0, ign), None);
}

#[test]
fn lock_combos_cover_every_mix() {
    assert_eq!(lock_combos(&[MOD_LOCK, NUM]), [0, MOD_LOCK, NUM, MOD_LOCK | NUM]);
    assert_eq!(lock_combos(&[]), [0]);
}

#[test]
fn group_cycles_after_the_active_window() {
    assert_eq!(next_in_group(&[5, 6, 7], None), 0);
    assert_eq!(next_in_group(&[5, 6, 7], Some(99)), 0);
    assert_eq!(next_in_group(&[5, 6, 7], Some(5)), 1);
    assert_eq!(next_in_group(&[5, 6, 7], Some(7)), 0);
    assert_eq!(next_in_group(&[], Some(7)), 0);
}
