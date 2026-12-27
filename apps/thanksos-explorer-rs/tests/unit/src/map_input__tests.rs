// Tests moved from src/map_input.rs (module `tests`). Compiled only in test builds.
use super::*;

fn ed(text: &str) -> LineEditState {
    LineEditState::from_end(text.to_string())
}

fn key(e: &mut LineEditState, ks: u32, ctrl: bool, shift: bool) -> FieldKey {
    field_key(e, FieldKind::Path, ks, None, ctrl, shift, false)
}

fn typ(e: &mut LineEditState, ch: char) -> FieldKey {
    field_key(e, FieldKind::Path, ch as u32, Some(ch), false, false, false)
}

#[test]
fn ctrl_a_selects_all_and_ctrl_c_copies_it() {
    let mut e = ed(r"\\nas\media");
    assert_eq!(key(&mut e, u32::from(b'a'), true, false), FieldKey::Moved);
    assert_eq!(e.selected_text(), r"\\nas\media");
    assert_eq!(key(&mut e, u32::from(b'c'), true, false), FieldKey::Copy(r"\\nas\media".into()));
    assert_eq!(e.text, r"\\nas\media", "copy leaves text alone");
}

#[test]
fn ctrl_c_without_selection_copies_whole_field() {
    let mut e = ed("abc");
    assert_eq!(key(&mut e, u32::from(b'c'), true, false), FieldKey::Copy("abc".into()));
    let mut empty = ed("");
    assert_eq!(key(&mut empty, u32::from(b'c'), true, false), FieldKey::Ignored);
}

#[test]
fn ctrl_x_cuts_selection_only() {
    let mut e = ed("server/share");
    assert_eq!(key(&mut e, u32::from(b'x'), true, false), FieldKey::Ignored, "no selection, no cut");
    for _ in 0..5 {
        key(&mut e, XK_LEFT, false, true);
    }
    assert_eq!(key(&mut e, u32::from(b'x'), true, false), FieldKey::Cut("share".into()));
    assert_eq!(e.text, "server/");
    assert_eq!(e.cursor, 7);
    assert!(!e.has_selection());
}

#[test]
fn shift_delete_cuts_and_shift_insert_pastes() {
    let mut e = ed("abcd");
    key(&mut e, XK_LEFT, false, true);
    assert_eq!(key(&mut e, XK_DELETE, false, true), FieldKey::Cut("d".into()));
    assert_eq!(key(&mut e, XK_INSERT, false, true), FieldKey::Paste);
    assert_eq!(key(&mut e, u32::from(b'v'), true, false), FieldKey::Paste);
    assert_eq!(key(&mut e, XK_INSERT, true, false), FieldKey::Copy("abc".into()), "Ctrl+Insert copies");
}

#[test]
fn password_never_copies_or_cuts() {
    let mut e = ed("s3cret");
    e.select_all();
    let k = |e: &mut LineEditState, c: u8| field_key(e, FieldKind::Secret, u32::from(c), None, true, false, false);
    assert_eq!(k(&mut e, b'c'), FieldKey::Ignored);
    assert_eq!(k(&mut e, b'x'), FieldKey::Ignored);
    assert_eq!(e.text, "s3cret");
    assert_eq!(k(&mut e, b'v'), FieldKey::Paste, "paste still works");
}

#[test]
fn shift_arrows_home_end_select() {
    let mut e = ed("hello world");
    key(&mut e, XK_HOME, false, false);
    assert_eq!(e.cursor, 0);
    key(&mut e, XK_RIGHT, false, true);
    key(&mut e, XK_RIGHT, false, true);
    assert_eq!(e.selected_text(), "he");
    key(&mut e, XK_END, false, true);
    assert_eq!(e.selected_text(), "hello world");
    key(&mut e, XK_HOME, false, true);
    assert!(!e.has_selection(), "anchor stays at 0");
    key(&mut e, XK_END, false, false);
    key(&mut e, XK_HOME, false, true);
    assert_eq!(e.selected_text(), "hello world");
    key(&mut e, XK_RIGHT, false, false);
    assert_eq!((e.cursor, e.has_selection()), (11, false), "Right collapses to selection end");
    key(&mut e, XK_KP_LEFT, false, false);
    assert_eq!(e.cursor, 10);
}

#[test]
fn ctrl_arrows_jump_words() {
    let mut e = ed(r"\\nas\my share");
    key(&mut e, XK_LEFT, true, false);
    assert_eq!(e.cursor, 9);
    key(&mut e, XK_LEFT, true, true);
    assert_eq!(e.selected_text(), "my ");
    key(&mut e, XK_HOME, false, false);
    key(&mut e, XK_RIGHT, true, false);
    assert_eq!(e.cursor, 5);
}

#[test]
fn typing_replaces_selection() {
    let mut e = ed("old");
    key(&mut e, u32::from(b'a'), true, false);
    assert_eq!(typ(&mut e, 'n'), FieldKey::Edited);
    assert_eq!(e.text, "n");
    assert_eq!(typ(&mut e, 'ї'), FieldKey::Edited, "layout characters type through");
    assert_eq!(e.text, "nї");
}

#[test]
fn backspace_delete_and_word_variants() {
    let mut e = ed("alpha beta");
    assert_eq!(key(&mut e, XK_BACKSPACE, false, false), FieldKey::Edited);
    assert_eq!(e.text, "alpha bet");
    assert_eq!(key(&mut e, XK_BACKSPACE, true, false), FieldKey::Edited);
    assert_eq!(e.text, "alpha ");
    key(&mut e, XK_HOME, false, false);
    assert_eq!(key(&mut e, XK_DELETE, false, false), FieldKey::Edited);
    assert_eq!(e.text, "lpha ");
    assert_eq!(key(&mut e, XK_DELETE, true, false), FieldKey::Edited);
    assert_eq!(e.text, " ");
    key(&mut e, XK_END, false, false);
    assert_eq!(key(&mut e, XK_DELETE, false, false), FieldKey::Ignored, "nothing right of caret");
    assert_eq!(key(&mut e, u32::from(b'u'), true, false), FieldKey::Edited);
    assert_eq!(e.text, "");
    assert_eq!(key(&mut e, XK_BACKSPACE, false, false), FieldKey::Ignored);
}

#[test]
fn unrelated_keys_are_ignored() {
    let mut e = ed("x");
    assert_eq!(field_key(&mut e, FieldKind::Path, u32::from(b'q'), Some('q'), true, false, false), FieldKey::Ignored);
    assert_eq!(field_key(&mut e, FieldKind::Path, u32::from(b'q'), Some('q'), false, false, true), FieldKey::Ignored);
    assert_eq!(field_key(&mut e, FieldKind::Path, 0xff0d, Some('\r'), false, false, false), FieldKey::Ignored);
    assert_eq!(e.text, "x");
}

#[test]
fn paste_trims_quotes_and_newlines() {
    assert_eq!(clean_pasted_path("  \"\\\\server\\share\"\n"), r"\\server\share");
    assert_eq!(clean_pasted_path("'smb://server/share/sub'\r\n"), "smb://server/share/sub");
    assert_eq!(clean_pasted_path("\n\n  //server/share  \nsecond line"), "//server/share");
    assert_eq!(clean_pasted_path("\"'/mnt/data dir'\""), "/mnt/data dir");
    assert_eq!(clean_pasted_path("file:///home/u/My%20Docs"), "/home/u/My Docs");
    assert_eq!(clean_pasted_path("file://localhost/srv/x"), "/srv/x");
    assert_eq!(clean_pasted_path("\""), "\"", "a lone quote is kept");
    assert_eq!(clean_pasted(" WORKGROUP \n", FieldKind::Text), "WORKGROUP");
    assert_eq!(clean_pasted(" pa ss \nnext", FieldKind::Secret), " pa ss ");
}

#[test]
fn paste_replaces_selection_at_caret() {
    let mut e = ed("smb://old/share");
    e.select_all();
    assert!(paste_into(&mut e, "\"\\\\new\\share\"\n", FieldKind::Path));
    assert_eq!(e.text, r"\\new\share");
    assert_eq!(e.cursor, e.char_len());
    let mut mid = ed("ab");
    mid.move_left(false);
    assert!(paste_into(&mut mid, "XY", FieldKind::Text));
    assert_eq!((mid.text.as_str(), mid.cursor), ("aXYb", 3));
    assert!(!paste_into(&mut mid, "\n \n", FieldKind::Path), "blank clipboard changes nothing");
}

#[test]
fn field_menu_enables_by_selection_and_runs_commands() {
    let enabled = |items: &[MenuItem], id: &str| {
        items.iter().any(|i| matches!(i, MenuItem::Action { id: a, enabled: true, .. } if a == id))
    };
    let mut e = ed("//nas/share");
    let items = field_menu_items(&e, FieldKind::Path);
    assert!(!enabled(&items, "cut") && !enabled(&items, "copy"));
    assert!(enabled(&items, "paste") && enabled(&items, "select_all"));
    assert_eq!(field_menu_action(&mut e, FieldKind::Path, "select_all"), FieldKey::Moved);
    assert!(enabled(&field_menu_items(&e, FieldKind::Path), "copy"));
    assert!(!enabled(&field_menu_items(&e, FieldKind::Secret), "copy"), "passwords stay hidden");
    assert_eq!(field_menu_action(&mut e, FieldKind::Path, "copy"), FieldKey::Copy("//nas/share".into()));
    assert_eq!(field_menu_action(&mut e, FieldKind::Path, "cut"), FieldKey::Cut("//nas/share".into()));
    assert_eq!(e.text, "");
    assert_eq!(field_menu_action(&mut e, FieldKind::Path, "paste"), FieldKey::Paste);
    assert!(!enabled(&field_menu_items(&e, FieldKind::Path), "select_all"));
}

#[test]
fn prefill_from_gvfs_share_paths() {
    let root = Path::new("/run/user/1000/gvfs");
    let p = root.join("smb-share:server=desktop,share=torrent/ffmpeg_portable");
    assert_eq!(map_prefill_with(&p, root, ""), r"\\desktop\torrent\ffmpeg_portable");
    let top = root.join("smb-share:domain=WG,server=nas01,share=my%20media,user=bob");
    assert_eq!(map_prefill_with(&top, root, ""), r"\\nas01\my media");
    let other = root.join("sftp:host=box/home");
    assert_eq!(map_prefill_with(&other, root, ""), other.to_string_lossy());
}

#[test]
fn prefill_from_kernel_smb_mounts() {
    let mounts = "/dev/sda2 / ext4 rw 0 0\n\
                  //nas/media /mnt/media cifs rw 0 0\n\
                  //nas/media/deep /mnt/media/deep cifs rw 0 0\n\
                  //srv/share\\040x /mnt/my\\040share smb3 rw 0 0\n";
    let root = Path::new("/run/user/1000/gvfs");
    assert_eq!(map_prefill_with(Path::new("/mnt/media/films"), root, mounts), r"\\nas\media\films");
    assert_eq!(map_prefill_with(Path::new("/mnt/media/deep/a"), root, mounts), r"\\nas\media\deep\a");
    assert_eq!(map_prefill_with(Path::new("/mnt/my share/b"), root, mounts), r"\\srv\share x\b");
    assert_eq!(map_prefill_with(Path::new("/mnt/mediax"), root, mounts), "/mnt/mediax", "prefix must be a whole component");
    assert_eq!(map_prefill_with(Path::new("/home/u/Projects"), root, mounts), "/home/u/Projects");
}

#[test]
fn prefill_from_share_items_and_unc_text() {
    let root = Path::new("/run/user/1000/gvfs");
    assert_eq!(map_prefill_with(Path::new("smb://desktop/Torrent/"), root, ""), r"\\desktop\Torrent");
    assert_eq!(map_prefill_with(Path::new("smb://nas/a%20b/c"), root, ""), r"\\nas\a b\c");
}
