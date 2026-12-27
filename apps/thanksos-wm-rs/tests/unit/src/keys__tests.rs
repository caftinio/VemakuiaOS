// Tests moved from src/keys.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn locks_do_not_matter_but_real_modifiers_do() {
    let keys = Keys {
        bound: vec![(70, ALT, Action::Close), (113, SUPER, Action::Snap(Dir::Left)),
            (113, SUPER | CTRL, Action::Desktop(-1))],
        ..Keys::default()
    };
    assert_eq!(keys.find(70, ALT), Some(Action::Close));
    assert_eq!(keys.find(70, ALT | LOCK | NUM | GROUP), Some(Action::Close));
    assert_eq!(keys.find(70, ALT | CTRL), None);
    assert_eq!(keys.find(113, SUPER | NUM), Some(Action::Snap(Dir::Left)));
    assert_eq!(keys.find(113, SUPER | CTRL), Some(Action::Desktop(-1)));
    assert_eq!(keys.find(71, ALT), None);
}

#[test]
fn super_shift_arrows_move_to_the_neighbour_monitor() {
    let row = |name: &str| TABLE.iter().find(|t| t.2 == name).copied().unwrap();
    assert_eq!(row("Super+Shift+Left"), (XK_LEFT, SUPER | SHIFT, "Super+Shift+Left", Action::MoveMonitor(-1)));
    assert_eq!(row("Super+Shift+Right"), (XK_RIGHT, SUPER | SHIFT, "Super+Shift+Right", Action::MoveMonitor(1)));
    // Every key + modifier pair is bound once, so Super+Shift+arrows never shadow Super+arrows.
    for (i, a) in TABLE.iter().enumerate() {
        assert!(TABLE[i + 1..].iter().all(|b| (a.0, a.1) != (b.0, b.1)), "{} bound twice", a.2);
    }
    let keys = Keys {
        bound: vec![(113, SUPER, Action::Snap(Dir::Left)), (113, SUPER | SHIFT, Action::MoveMonitor(-1)),
            (114, SUPER | SHIFT, Action::MoveMonitor(1))],
        ..Keys::default()
    };
    assert_eq!(keys.find(113, SUPER | SHIFT | NUM), Some(Action::MoveMonitor(-1)));
    assert_eq!(keys.find(114, SUPER | SHIFT | LOCK), Some(Action::MoveMonitor(1)));
    assert_eq!(keys.find(113, SUPER), Some(Action::Snap(Dir::Left)));
    assert_eq!(keys.find(114, SUPER | SHIFT | CTRL), None);
}

#[test]
fn super_everyday_shortcuts_are_bound_cleanly_without_collisions() {
    let row = |name: &str| TABLE.iter().find(|t| t.2 == name).copied().unwrap();
    assert_eq!(row("Super+M"), (XK_M, SUPER, "Super+M", Action::MinimizeAll));
    assert_eq!(row("Super+Shift+M"), (XK_M, SUPER | SHIFT, "Super+Shift+M", Action::RestoreMinimizedAll));
    assert_eq!(row("Super+Home"), (XK_HOME, SUPER, "Super+Home", Action::MinimizeOthersToggle));
    assert_eq!(row("Super+Pause"), (XK_PAUSE, SUPER, "Super+Pause", Action::OpenSystemAbout));
    assert_eq!(row("Super+Print"), (XK_PRINT, SUPER, "Super+Print", Action::QuickFullScreenshot));

    // Super+M and Super+Shift+M share a physical keycode but stay distinct by modifier mask,
    // while Super+Print never matches an unmodified Print press.
    let keys = Keys {
        bound: vec![
            (58, SUPER, Action::MinimizeAll),
            (58, SUPER | SHIFT, Action::RestoreMinimizedAll),
            (110, SUPER, Action::MinimizeOthersToggle),
            (127, SUPER, Action::OpenSystemAbout),
            (107, SUPER, Action::QuickFullScreenshot),
        ],
        ..Keys::default()
    };
    assert_eq!(keys.find(58, SUPER), Some(Action::MinimizeAll));
    assert_eq!(keys.find(58, SUPER | NUM | LOCK), Some(Action::MinimizeAll));
    assert_eq!(keys.find(58, SUPER | SHIFT), Some(Action::RestoreMinimizedAll));
    assert_eq!(keys.find(58, SUPER | SHIFT | GROUP), Some(Action::RestoreMinimizedAll));
    assert_eq!(keys.find(58, SUPER | CTRL), None);
    assert_eq!(keys.find(110, SUPER), Some(Action::MinimizeOthersToggle));
    assert_eq!(keys.find(110, SUPER | NUM), Some(Action::MinimizeOthersToggle));
    assert_eq!(keys.find(110, SUPER | SHIFT), None);
    assert_eq!(keys.find(127, SUPER), Some(Action::OpenSystemAbout));
    assert_eq!(keys.find(127, SUPER | LOCK), Some(Action::OpenSystemAbout));
    assert_eq!(keys.find(107, SUPER), Some(Action::QuickFullScreenshot));
    assert_eq!(keys.find(107, SUPER | NUM), Some(Action::QuickFullScreenshot));
    assert_eq!(keys.find(107, 0), None);
}

#[test]
fn all_lock_combinations_are_grabbed_once() {
    let mut all: Vec<u16> = lock_states().collect();
    assert!(all.contains(&0) && all.contains(&(LOCK | NUM)) && all.contains(&(LOCK | NUM | GROUP)));
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 8);
    assert!(all.iter().all(|m| m & REAL == 0));
}
