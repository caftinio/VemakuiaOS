// Tests moved from src/item_dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;

// `us,ua` keymap rows starting at keycode 38: a/A/Cyrillic_ef, g/G/Cyrillic_ghe,
// slash (keycode 40), BackSpace (keycode 41).
fn field_keymap() -> TextKeymap {
    TextKeymap::from_table(
        38,
        4,
        vec![
            0x61, 0x41, 0x06c6, 0x06e6, //
            0x67, 0x47, 0x06c7, 0x06e7, //
            0x2f, 0x3f, 0x2e, 0x2c, //
            XK_BACKSPACE, XK_BACKSPACE, 0, 0,
        ],
    )
}

#[test]
fn field_ctrl_a_selects_all_instead_of_typing_a() {
    let km = field_keymap();
    let mut buf = String::from("big.bin");
    let mut all = false;
    assert_eq!(edit_field_key(&mut buf, &mut all, &km, 38, 1 << 2, &[]), FieldKey::Edited);
    assert!(all);
    assert_eq!(buf, "big.bin", "Ctrl+A must not insert a letter");
    // The next typed key replaces the whole selection.
    assert_eq!(edit_field_key(&mut buf, &mut all, &km, 39, 0, &[]), FieldKey::Edited);
    assert_eq!(buf, "g");
    assert!(!all);
    // Other Ctrl combos are ignored, never typed.
    assert_eq!(edit_field_key(&mut buf, &mut all, &km, 39, 1 << 2, &[]), FieldKey::Ignored);
    assert_eq!(buf, "g");
    // Ctrl+A then Backspace clears.
    edit_field_key(&mut buf, &mut all, &km, 38, 1 << 2, &[]);
    edit_field_key(&mut buf, &mut all, &km, 41, 0, &[]);
    assert_eq!(buf, "");
}

#[test]
fn field_types_active_layout_and_honours_forbidden_chars() {
    let km = field_keymap();
    let mut buf = String::new();
    let mut all = false;
    for (kc, st) in [(39, 1 << 13), (38, 1 << 13), (39, 0)] {
        edit_field_key(&mut buf, &mut all, &km, kc, st, &['/']);
    }
    assert_eq!(buf, "гфg");
    assert_eq!(edit_field_key(&mut buf, &mut all, &km, 40, 0, &['/']), FieldKey::Ignored);
    assert_eq!(buf, "гфg");
    // Ctrl+A also works while the Ukrainian layout is active.
    assert_eq!(edit_field_key(&mut buf, &mut all, &km, 38, (1 << 13) | (1 << 2), &[]), FieldKey::Edited);
    assert!(all);
    edit_field_key(&mut buf, &mut all, &km, 41, 0, &[]);
    assert_eq!(buf, "");
    // Ctrl+A on an empty field selects nothing.
    edit_field_key(&mut buf, &mut all, &km, 38, 1 << 2, &[]);
    assert!(!all);
}

#[test]
fn test_recycle_bin_policy_roundtrip_preserves_sibling_keys() {
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-rbpol-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("config.json");

    // Seed sibling explorer config keys
    let mut seed = Map::new();
    seed.insert("folder_icons".into(), json!("clean"));
    seed.insert("show_hidden".into(), json!(true));
    config::atomic_write_json(&cfg, &seed).unwrap();

    // Defaults when trash keys absent
    let def = load_recycle_bin_policy(&cfg);
    assert_eq!(
        def,
        RecycleBinPolicy {
            max_mb: DEFAULT_TRASH_MB,
            immediate: false,
            confirm_trash: true,
        }
    );

    // Save updated policy
    let want = RecycleBinPolicy {
        max_mb: 8192,
        immediate: true,
        confirm_trash: false,
    };
    save_recycle_bin_policy(&cfg, &want).unwrap();
    assert_eq!(load_recycle_bin_policy(&cfg), want);

    // Sibling keys must remain intact!
    let after = config::read(&cfg);
    assert_eq!(after.get("folder_icons"), Some(&json!("clean")));
    assert_eq!(after.get("show_hidden"), Some(&json!(true)));

    let _ = fs::remove_dir_all(&dir);
}
