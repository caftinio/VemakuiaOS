// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::widgets::TextField;
use std::fs;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn write_mock_fixture() -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-acc-mock-{}",
        std::process::id()
    ));
    let _ = fs::create_dir_all(&dir);
    let p = dir.join("mock.json");
    let fixture = json!({
        "me": "alice",
        "helper": true,
        "stand_in": false,
        "users": [
            {
                "path": "/org/freedesktop/Accounts/User1000",
                "name": "alice",
                "uid": 1000,
                "real_name": "Alice Admin",
                "home": "/home/alice",
                "shell": "/bin/bash",
                "account_type": 1,
                "icon": "",
                "locked": false,
                "password_mode": 0,
                "hint_set": false,
                "autologin": true,
                "system": false,
                "local": true,
                "login_time": 1700000000,
                "groups": ["alice", "sudo", "adm"],
                "signed_in": true,
                "me": true,
                "known": true
            },
            {
                "path": "/org/freedesktop/Accounts/User1001",
                "name": "bob",
                "uid": 1001,
                "real_name": "Bob Standard",
                "home": "/home/bob",
                "shell": "/bin/bash",
                "account_type": 0,
                "icon": "",
                "locked": false,
                "password_mode": 0,
                "hint_set": false,
                "autologin": false,
                "system": false,
                "local": true,
                "login_time": 0,
                "groups": ["bob", "users"],
                "signed_in": false,
                "me": false,
                "known": true
            }
        ],
        "groups": [
            {
                "name": "sudo",
                "gid": 27,
                "members": ["alice"],
                "listed_members": ["alice"],
                "primary_of": [],
                "description": "Administrators"
            },
            {
                "name": "users",
                "gid": 100,
                "members": ["bob"],
                "listed_members": ["bob"],
                "primary_of": [],
                "description": "Users: ordinary accounts"
            },
            {
                "name": "devs",
                "gid": 1050,
                "members": ["bob"],
                "listed_members": ["bob"],
                "primary_of": [],
                "description": "Developers"
            }
        ]
    });
    fs::write(&p, serde_json::to_string_pretty(&fixture).unwrap()).unwrap();
    p
}

#[test]
fn test_cli_plan_hard_blocks_and_yescrypt_setpassword() {
    let _g = ENV_LOCK.lock().unwrap();
    let mock = write_mock_fixture();
    env::set_var("THANKSOS_ACCOUNTS_MOCK_JSON", &mock);
    env::set_var("THANKSOS_ACCOUNTS_READONLY", "1");

    // Own / signed-in account delete, rename, disable, and last-admin demote MUST be refused
    assert_eq!(cmd_plan(&["delete".into(), "alice".into()]), 1);
    assert_eq!(cmd_plan(&["rename".into(), "alice".into(), "alice2".into()]), 1);
    assert_eq!(cmd_plan(&["disable".into(), "alice".into()]), 1);
    assert_eq!(cmd_plan(&["type".into(), "alice".into(), "standard".into()]), 1);

    // Non-signed-in standard account operations plan cleanly
    assert_eq!(cmd_plan(&["delete".into(), "bob".into(), "delete".into()]), 0);
    assert_eq!(cmd_plan(&["rename".into(), "bob".into(), "bobby".into()]), 0);
    assert_eq!(cmd_plan(&["disable".into(), "bob".into()]), 0);
    assert_eq!(cmd_plan(&["type".into(), "bob".into(), "administrator".into()]), 0);
    assert_eq!(cmd_plan(&["create".into(), "Олена".into(), "olena".into()]), 0);

    // Password change plans SetPassword with yescrypt hash (NEVER passwd!)
    let mut ch = Changes::new(A::Bus::new(None), true);
    let r = ch.set_password("alice", Some("s3cret-pass!"), "hint").unwrap();
    assert_eq!(r.calls.len(), 1);
    assert_eq!(r.calls[0].method, "SetPassword");
    assert!(r.calls[0].shown.contains("yescrypt hash"));
    assert!(!r.calls[0].shown.contains("s3cret-pass!"));

    // Real execution under readonly gate MUST be refused
    let mut live = Changes::new(A::Bus::new(None), false);
    assert!(matches!(
        live.set_real_name("bob", "Robert"),
        Err(ChangeError::Refused(_))
    ));

    env::remove_var("THANKSOS_ACCOUNTS_MOCK_JSON");
    env::remove_var("THANKSOS_ACCOUNTS_READONLY");
    let _ = fs::remove_dir_all(mock.parent().unwrap());
}

#[test]
fn test_cli_list_and_hooks_with_mock_fixture() {
    let _g = ENV_LOCK.lock().unwrap();
    let mock = write_mock_fixture();
    env::set_var("THANKSOS_ACCOUNTS_MOCK_JSON", &mock);
    env::set_var("THANKSOS_ACCOUNTS_READONLY", "1");

    assert_eq!(cmd_list(true), 0);
    assert_eq!(cmd_list(false), 0);
    assert_eq!(run_main(&["--help".into()]), 0);
    assert_eq!(run_main(&["--keys".into(), "--json".into()]), 0);
    assert_eq!(run_main(&["--changes".into(), "--json".into()]), 0);
    assert_eq!(run_main(&["--autologin".into(), "status".into()]), 0);

    env::remove_var("THANKSOS_ACCOUNTS_MOCK_JSON");
    env::remove_var("THANKSOS_ACCOUNTS_READONLY");
    let _ = fs::remove_dir_all(mock.parent().unwrap());
}

#[test]
fn test_textfield_editing_and_masking() {
    let mut f = TextField::new("ab", 5);
    assert!(f.insert_char('c'));
    assert_eq!(f.value, "abc");
    f.move_left();
    assert!(f.insert_char('X'));
    assert_eq!(f.value, "abXc");
    assert!(f.backspace());
    assert_eq!(f.value, "abc");
    f.home();
    assert!(f.delete());
    assert_eq!(f.value, "bc");
    assert!(f.insert_str("123456")); // capped at max_len=5
    assert_eq!(f.value.chars().count(), 5);

    let mut pw = TextField::password(32);
    pw.insert_str("secret");
    assert_eq!(pw.display_text(), "••••••");
    pw.clear();
    assert!(pw.value.is_empty());
}

#[test]
fn test_palette_dark_and_light_distinct() {
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};
    let d = palette::Palette::from_tokens_corners(
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000"),
        palette::CornerStyle::Rounded,
    );
    let l = palette::Palette::from_tokens_corners(
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000"),
        palette::CornerStyle::Rounded,
    );
    assert!(!d.light && l.light);
    assert_eq!(d.cp_page, (0x06, 0x07, 0x09));
    assert_eq!(l.cp_page, (0xf5, 0xf6, 0xf9));
    assert_eq!(d.tok.card, (0x12, 0x15, 0x1c));
    assert_eq!(l.tok.card, (0xff, 0xff, 0xff));
    assert_eq!(d.cp_head, (0xff, 0xff, 0xff));
    assert_eq!(l.cp_head, (0x17, 0x19, 0x23));
}
