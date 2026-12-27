// Tests moved from src/backends.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;

#[test]
fn launched_children_are_reaped_not_left_as_zombies() {
    let child = Command::new("true").stdin(Stdio::null()).spawn().expect("spawn true");
    let pid = child.id();
    reap_in_background(child);
    let stat = format!("/proc/{pid}/stat");
    let t = std::time::Instant::now();
    while t.elapsed() < std::time::Duration::from_secs(5) {
        // Reaped => the pid is gone; a zombie would keep a `Z` entry until we exit.
        if !Path::new(&stat).exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("child {pid} was not reaped");
}

#[test]
fn test_dotted_json_roundtrip() {
    let tmp = env::temp_dir().join(format!("thanksos-settings-be-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("cfg.json");
    write_dotted(&f, "wallpaper.live", json!("aurora-silk")).unwrap();
    write_dotted(&f, "wallpaper.live_fps", json!(20)).unwrap();
    assert_eq!(read_dotted(&f, "wallpaper.live"), Some(json!("aurora-silk")));
    assert_eq!(read_dotted(&f, "wallpaper.live_fps"), Some(json!(20)));
    let _ = fs::remove_dir_all(&tmp);
}

fn font_tmp(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("thanksos-settings-fonts-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn font_roles_write_read_and_keep_other_keys() {
    let dir = font_tmp("rw");
    let f = dir.join("font-roles.json");
    fs::write(&f, r#"{"title": "Keep Me", "mono": {"family": "Old Mono"}}"#).unwrap();
    assert_eq!(read_font_role_at(&f, FontRoleKey::Mono).as_deref(), Some("Old Mono"));
    assert_eq!(read_font_role_at(&f, FontRoleKey::Ui), None);

    write_font_role_at(&f, FontRoleKey::Ui, Some("  Test Sans ")).unwrap();
    write_font_role_at(&f, FontRoleKey::Mono, Some("Test Mono")).unwrap();
    assert_eq!(read_font_role_at(&f, FontRoleKey::Ui).as_deref(), Some("Test Sans"));
    assert_eq!(read_font_role_at(&f, FontRoleKey::Mono).as_deref(), Some("Test Mono"));

    // The exact schema the shell's readers use: a plain string under "ui" / "mono".
    let raw: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(raw["ui"], json!("Test Sans"));
    assert_eq!(raw["mono"], json!("Test Mono"));
    assert_eq!(raw["title"], json!("Keep Me"));

    assert!(write_font_role_at(&f, FontRoleKey::Ui, Some("bad\nname")).is_err());
    assert_eq!(read_font_role_at(&f, FontRoleKey::Ui).as_deref(), Some("Test Sans"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn font_roles_reset_to_automatic() {
    let dir = font_tmp("reset");
    let f = dir.join("font-roles.json");
    write_font_role_at(&f, FontRoleKey::Ui, Some("Test Sans")).unwrap();
    write_font_role_at(&f, FontRoleKey::Mono, Some("Test Mono")).unwrap();
    // Empty string = the "Automatic (default)" dropdown value.
    write_font_role_at(&f, FontRoleKey::Ui, Some(FONT_AUTO_VALUE)).unwrap();
    assert_eq!(read_font_role_at(&f, FontRoleKey::Ui), None);
    assert_eq!(read_font_role_at(&f, FontRoleKey::Mono).as_deref(), Some("Test Mono"));
    write_font_role_at(&f, FontRoleKey::Mono, None).unwrap();
    let raw = config::read(&f);
    assert!(!raw.contains_key("ui") && !raw.contains_key("mono"));

    // Clearing a missing file does not create it.
    let missing = dir.join("absent.json");
    write_font_role_at(&missing, FontRoleKey::Ui, None).unwrap();
    assert!(!missing.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bump_mtime_moves_existing_file_and_never_creates() {
    let dir = font_tmp("mtime");
    let f = dir.join("fonts.json");
    fs::write(&f, r#"{"smoothing": "off"}"#).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::OpenOptions::new().append(true).open(&f).unwrap().set_modified(old).unwrap();
    bump_mtime_at(&f).unwrap();
    assert!(fs::metadata(&f).unwrap().modified().unwrap() > old);
    assert_eq!(fs::read_to_string(&f).unwrap(), r#"{"smoothing": "off"}"#);
    let missing = dir.join("none.json");
    bump_mtime_at(&missing).unwrap();
    assert!(!missing.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn font_list_parsing_dedups_and_sorts() {
    let out = "Zeta Sans\nalpha mono,Alpha Mono Light\nAlpha Mono\n\n.Hidden UI\nBeta\\-Dash\nZeta Sans\nbeta\\-dash,Other\n";
    assert_eq!(parse_font_families(out), vec!["alpha mono", "Beta-Dash", "Zeta Sans"]);
    assert!(parse_font_families("").is_empty());
}

#[test]
fn font_dropdown_options_and_labels() {
    let installed = vec!["Arimo".to_string(), "Test Sans".to_string()];
    let opts = font_dropdown_options(&installed, None);
    assert_eq!(opts[0], (FONT_AUTO_VALUE.to_string(), FONT_AUTO_LABEL.to_string()));
    assert_eq!(opts.len(), 3);
    let opts = font_dropdown_options(&installed, Some("Gone Font"));
    assert_eq!(opts[1], ("Gone Font".to_string(), "Gone Font (not installed)".to_string()));
    assert_eq!(font_dropdown_options(&installed, Some("test sans")).len(), 3);

    assert_eq!(auto_font_family(&installed, FontRoleKey::Ui), "Arimo");
    assert_eq!(auto_font_family(&[], FontRoleKey::Ui), "Sans");
    assert_eq!(auto_font_family(&[], FontRoleKey::Mono), "Monospace");
    assert_eq!(font_picker_label(&installed, FontRoleKey::Ui, None), "Automatic (default) — Arimo");
    assert_eq!(font_picker_label(&installed, FontRoleKey::Ui, Some("Test Sans")), "Test Sans");
}

#[test]
fn test_own_key_table_validation() {
    let kt = own_key_table();
    assert!(kt.parse("icon_style", &json!("sharp")).is_ok());
    assert!(kt.parse("icon_style", &json!("bogus")).is_err());
    assert!(kt.parse("home_layout", &json!("stacked")).is_ok());
    assert!(kt.parse("home_layout", &json!("side")).is_ok());
    assert!(kt.parse("show_details", &json!(true)).is_ok());
    assert_eq!(kt.parse("ui_style", &json!("classic")).unwrap(), json!("classic"));
    assert_eq!(kt.parse("ui_style", &json!("modern")).unwrap(), json!("modern"));
    assert_eq!(kt.parse("ui_style", &json!("MODERN")).unwrap(), json!("modern"));
    assert!(kt.parse("ui_style", &json!("bogus")).is_err());
    for pid in ModernPaletteId::ALL {
        assert_eq!(
            kt.parse("modern_palette", &json!(pid.as_str())).unwrap(),
            json!(pid.as_str())
        );
    }
    assert_eq!(
        kt.parse("modern_palette", &json!("OLED_OBSIDIAN")).unwrap(),
        json!("oled_obsidian")
    );
    assert!(kt.parse("modern_palette", &json!("bogus")).is_err());
}
