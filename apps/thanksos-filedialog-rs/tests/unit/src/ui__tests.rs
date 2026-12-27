// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn action_buttons_fire_only_on_release_over_the_pressed_button() {
    assert!(button_click_completes(&HitId::Accept, Some(&HitId::Accept)));
    assert!(button_click_completes(&HitId::Cancel, Some(&HitId::Cancel)));
    assert!(button_click_completes(&HitId::HideFolders, Some(&HitId::HideFolders)));
    // Dragged off before releasing: no action.
    assert!(!button_click_completes(&HitId::Accept, None));
    assert!(!button_click_completes(&HitId::Accept, Some(&HitId::Cancel)));
    assert!(!button_click_completes(&HitId::Cancel, Some(&HitId::FileListBg)));
}

#[test]
fn wheel_moves_one_row_per_event_in_the_right_direction() {
    assert_eq!(wheel_scrolled(5, 10, 4), 4);
    assert_eq!(wheel_scrolled(5, 10, 5), 6);
    assert_eq!(wheel_scrolled(0, 10, 4), 0);
    assert_eq!(wheel_scrolled(10, 10, 5), 10);
    assert_eq!(wheel_scrolled(5, 10, 6), 5);
}

#[test]
fn nothing_is_preselected_on_open_or_after_navigating() {
    let _guard = crate::test_locale_guard("en");
    let root =
        std::env::temp_dir().join(format!("thanksos-fd-nosel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("alpha/inner")).unwrap();
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::write(root.join("note.txt"), b"x").unwrap();
    for mode in [DialogMode::Open, DialogMode::Folder] {
        let mut req = DialogRequest::new(mode);
        req.current_folder = Some(root.clone());
        let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
        assert!(!st.entries.is_empty());
        // "Select Folder" / Enter with nothing picked must mean the folder on screen,
        // not its first subfolder
        assert!(st.selected.is_empty(), "{mode:?}: row selected on open");
        assert!(st.selected_entries().is_empty());
        st.navigate(Location::Dir(root.join("alpha")), true);
        assert!(st.selected.is_empty(), "{mode:?}: row selected after navigate");
        st.go_back();
        assert!(st.selected.is_empty(), "{mode:?}: row selected after Back");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn inline_rename_updates_the_file_name_box_taken_from_the_selection() {
    let _guard = crate::test_locale_guard("en");
    let root =
        std::env::temp_dir().join(format!("thanksos-fd-rename-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("old.txt"), b"x").unwrap();
    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(root.clone());
    let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    let idx = st.entries.iter().position(|e| e.name == "old.txt").unwrap();
    st.selected.insert(idx);
    st.last_clicked = Some(idx);
    st.sync_selection_to_name();
    assert_eq!(st.name_input.text, "old.txt");
    start_inline_rename(&mut st);
    st.rename_input.set_text("new.txt");
    commit_inline_rename(&mut st);
    assert!(root.join("new.txt").is_file());
    assert_eq!(st.name_input.text, "new.txt");

    // A name the user typed is left alone
    st.name_input.set_text("typed.txt");
    st.name_edited = true;
    st.from_selection = false;
    start_inline_rename(&mut st);
    st.rename_input.set_text("newer.txt");
    commit_inline_rename(&mut st);
    assert!(root.join("newer.txt").is_file());
    assert_eq!(st.name_input.text, "typed.txt");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn first_arrow_selects_the_first_item_instead_of_skipping_it() {
    // Fresh folder: nothing selected, no current item
    assert_eq!(list_key_target(XK_DOWN, None, true, 5, 1, 14), Some(0));
    assert_eq!(list_key_target(XK_UP, None, true, 5, 1, 14), Some(0));
    // Then Down walks on
    assert_eq!(list_key_target(XK_DOWN, Some(0), false, 5, 1, 14), Some(1));
    assert_eq!(list_key_target(XK_DOWN, Some(4), false, 5, 1, 14), Some(4));
    // Left / Right are not list moves in Details
    assert_eq!(list_key_target(XK_LEFT, None, true, 5, 1, 14), None);
    assert_eq!(list_key_target(XK_DOWN, None, true, 0, 1, 14), None);
}

#[test]
fn arrows_move_by_whole_rows_in_icon_grids() {
    // 6 items per row, 3 rows visible
    assert_eq!(list_key_target(XK_DOWN, Some(2), false, 60, 6, 18), Some(8));
    assert_eq!(list_key_target(XK_UP, Some(8), false, 60, 6, 18), Some(2));
    assert_eq!(list_key_target(XK_UP, Some(2), false, 60, 6, 18), Some(2));
    assert_eq!(list_key_target(XK_RIGHT, Some(2), false, 60, 6, 18), Some(3));
    assert_eq!(list_key_target(XK_LEFT, Some(0), false, 60, 6, 18), Some(0));
    // No item below in a short last row: stay put
    assert_eq!(list_key_target(XK_DOWN, Some(56), false, 60, 6, 18), Some(56));
    assert_eq!(list_key_target(XK_PAGE_DOWN, Some(1), false, 60, 6, 18), Some(19));
}

#[test]
fn scrolling_keeps_grid_rows_aligned_and_the_target_visible() {
    // Details: 10 visible rows
    assert_eq!(scroll_to_show(3, 0, 1, 10), 0);
    assert_eq!(scroll_to_show(10, 0, 1, 10), 1);
    assert_eq!(scroll_to_show(2, 5, 1, 10), 2);
    // Grid: 6 per row, 3 rows (18 items) visible
    assert_eq!(scroll_to_show(17, 0, 6, 18), 0);
    assert_eq!(scroll_to_show(18, 0, 6, 18), 6);
    assert_eq!(scroll_to_show(40, 0, 6, 18), 24);
    assert_eq!(scroll_to_show(1, 24, 6, 18), 0);
    // An unaligned old offset snaps to its row
    assert_eq!(scroll_to_show(9, 7, 6, 18), 6);
    for n in 0..60 {
        let sc = scroll_to_show(n, 0, 6, 18);
        assert_eq!(sc % 6, 0);
        assert!(sc <= n && n < sc + 18);
    }
}

#[test]
fn palette_keeps_extreme_accents_readable() {
    for (light, accent) in [
        (false, (0, 0, 0)),
        (true, (255, 255, 255)),
        (false, (0, 120, 215)),
        (true, (0, 120, 215)),
    ] {
        let pal = Palette::for_mode(light, accent);
        assert!(theme::contrast_ratio_rgb(pal.accent, pal.fd_bottom) >= 3.5);
        assert_eq!(pal.on_accent, theme::contrast_ink(pal.accent));
        // Either ink is the better one of near-black / white, which never falls below 4.3
        assert!(theme::contrast_ratio_rgb(pal.on_accent, pal.accent) >= 4.3);
    }
}

#[test]
fn typed_text_follows_the_active_layout_altgr_and_caps() {
    let g1: u16 = 1 << 13;
    // keycode 10: a A ф Ф (+ no level 3); keycode 11: u U г Г, AltGr in group 2 = ґ Ґ
    let km = xkb::CoreKeymap::from_parts(
        10,
        8,
        vec![
            0x61, 0x41, 0x6c6, 0x6e6, 0, 0, 0, 0, //
            0x75, 0x55, 0x6c7, 0x6e7, 0, 0, 0x6ad, 0x6bd,
        ],
    );
    let pk = PhysicalKeys::default();
    let ch = |kc: u8, state: u16| xkb::keysym_to_char(text_keysym(&km, xkb::DEFAULT_LEVEL3_MASK, &pk, kc, state, state & 1 != 0));
    assert_eq!(ch(10, 0), Some('a'));
    assert_eq!(ch(10, xkb::STATE_SHIFT), Some('A'));
    assert_eq!(ch(10, xkb::STATE_LOCK), Some('A'), "Caps Lock");
    assert_eq!(ch(10, g1), Some('ф'), "Ukrainian group");
    assert_eq!(ch(10, g1 | xkb::STATE_SHIFT), Some('Ф'));
    assert_eq!(ch(11, g1 | xkb::STATE_MOD5), Some('ґ'), "AltGr");
    assert_eq!(ch(11, g1 | xkb::STATE_MOD5 | xkb::STATE_SHIFT), Some('Ґ'));
    // Latin-1 keysyms are typed too (the old local decoder dropped them)
    assert_eq!(xkb::keysym_to_char(0xe9), Some('é'));
    // No server keymap: falls back to the group-0 table without panicking
    let empty = xkb::CoreKeymap::default();
    assert_eq!(text_keysym(&empty, 0, &pk, 10, g1, false), 0);
    assert_eq!(text_keysym(&km, 0, &pk, 255, 0, false), 0);
}
