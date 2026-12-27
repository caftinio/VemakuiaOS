// Tests moved from src/rawkeys.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn every_press_counts_once() {
    let key = |detail, time| KeyPressEvent {
        response_type: KEY_PRESS_EVENT,
        detail,
        sequence: 0,
        time,
        root: 1,
        event: 1,
        child: 0,
        root_x: 0,
        root_y: 0,
        event_x: 0,
        event_y: 0,
        state: 8u16.into(),
        same_screen: true,
    };
    let mut raw = RawKeys { waiting: [key(23, 100), key(23, 180), key(9, 180)].into(), ..RawKeys::default() };
    assert!(raw.ordinary(23, 180), "the ordinary event wins");
    assert_eq!(raw.take().map(|k| (k.detail, k.time)), Some((23, 100)));
    assert!(!raw.ordinary(23, 100), "delivered late: already handled");
    assert!(raw.ordinary(23, 260), "the next press is a new one");
    assert_eq!(raw.take().map(|k| (k.detail, k.time)), Some((9, 180)));
    assert!(raw.take().is_none());
}

#[test]
fn one_selection_serves_hotkeys_and_the_layout_switcher() {
    assert_eq!(RawKeys::mask_for(false, false, false), XIEventMask::default());
    let keys_only = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE;
    assert_eq!(RawKeys::mask_for(true, false, false), keys_only);
    assert_eq!(
        RawKeys::mask_for(false, true, false),
        keys_only,
        "idle layout switcher must not select RAW_BUTTON_PRESS"
    );
    assert_eq!(
        RawKeys::mask_for(true, true, false),
        keys_only,
        "the switcher never drops the hotkeys' presses and keeps buttons disarmed at idle"
    );
    let all = keys_only | XIEventMask::RAW_BUTTON_PRESS;
    assert_eq!(RawKeys::mask_for(false, true, true), all);
    assert_eq!(RawKeys::mask_for(true, true, true), all);
}
