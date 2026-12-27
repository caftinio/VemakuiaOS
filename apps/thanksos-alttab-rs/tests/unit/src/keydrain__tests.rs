// Tests moved from src/keydrain.rs (module `tests`). Compiled only in test builds.
use super::*;

fn keymap(down: &[u8]) -> [u8; 32] {
    let mut m = [0u8; 32];
    for &c in down {
        m[usize::from(c / 8)] |= 1 << (c % 8);
    }
    m
}

#[test]
fn keymap_bits_match_keycodes() {
    let m = keymap(&[8, 23, 64, 255]);
    for c in [8u8, 23, 64, 255] {
        assert!(key_is_down(&m, c), "{c}");
    }
    for c in [9u8, 22, 24, 63, 65, 254] {
        assert!(!key_is_down(&m, c), "{c}");
    }
}

#[test]
fn a_tab_still_down_when_alt_goes_up_keeps_the_keyboard() {
    let tab = 23u8;
    let mut held = HeldKeys::default();
    // Alt goes to the focused window; the switcher gets the Tab press.
    held.press(tab);
    // Alt released first (xdotool order, or the Tab release still on its way).
    assert!(held.sync(&keymap(&[tab])), "Tab is still down: hold on");
    // Autorepeat presses of the same key change nothing.
    held.press(tab);
    assert!(held.sync(&keymap(&[tab])));
    // Its release comes to us.
    held.release(tab);
    assert!(!held.sync(&keymap(&[])));
    assert!(held.is_empty());
}

#[test]
fn releases_that_went_elsewhere_are_forgotten() {
    let mut held = HeldKeys::default();
    held.press(23);
    held.press(36);
    // The server says Tab is up although we never saw its release (it went to another
    // client while we had no grab): only Enter is still ours.
    assert!(held.sync(&keymap(&[36, 50])), "Enter is down");
    assert!(!held.sync(&keymap(&[50])), "a key we never consumed does not count");
    assert!(held.is_empty());
}

#[test]
fn a_drain_ends_when_the_keys_are_up_or_time_runs_out() {
    let t0 = Instant::now();
    let until = t0 + DRAIN_MAX;
    assert!(!drain_done(true, t0, until));
    assert!(drain_done(false, t0, until));
    assert!(drain_done(true, until, until), "a stuck key never wedges the keyboard");
}
