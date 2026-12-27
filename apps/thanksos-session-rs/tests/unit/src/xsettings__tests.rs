// Tests moved from src/xsettings.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

fn map(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn sources(theme: Value, fonts: Value, scale: Value) -> Sources {
    Sources {
        theme: map(theme),
        fonts: map(fonts),
        scale: map(scale),
        default_smooth: true,
        ui_family: Some("Test Sans".into()),
        mono_family: None,
    }
}

fn get<'a>(d: &'a Desired, name: &str) -> &'a SettingValue {
    &d.settings.iter().find(|(n, _)| n == name).unwrap().1
}

fn res<'a>(d: &'a Desired, name: &str) -> &'a str {
    &d.resources.iter().find(|(n, _)| n == name).unwrap().1
}

#[test]
fn encoding_is_exact_and_round_trips() {
    let list = vec![
        Setting { name: "Xft/DPI".into(), value: SettingValue::Int(98304), last_change: 3 },
        Setting { name: "A/b".into(), value: SettingValue::Str("hello".into()), last_change: 7 },
        Setting { name: "Empty".into(), value: SettingValue::Str(String::new()), last_change: 1 },
        Setting { name: "Neg".into(), value: SettingValue::Int(-5), last_change: 2 },
        Setting { name: "C/ol".into(), value: SettingValue::Color([1, 2, 0xfffe, 0xffff]), last_change: 9 },
    ];
    let raw = encode(9, &list);
    assert_eq!(&raw[..12], &[0, 0, 0, 0, 9, 0, 0, 0, 5, 0, 0, 0]);
    // type int, pad, length 7, name + 1 pad, last change, value 0x00018000
    assert_eq!(
        &raw[12..32],
        &[0, 0, 7, 0, b'X', b'f', b't', b'/', b'D', b'P', b'I', 0, 3, 0, 0, 0, 0, 0x80, 1, 0]
    );
    assert_eq!(raw.len() % 4, 0);
    assert_eq!(decode(&raw), Some((9, list)));
    for cut in 0..raw.len() {
        assert_eq!(decode(&raw[..cut]), None, "cut at {cut}");
    }
}

#[test]
fn decodes_big_endian() {
    let raw = [1, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, b'a', 0, 0, 0, 0, 0, 0, 2, 0, 0, 1, 0];
    let want = Setting { name: "a".into(), value: SettingValue::Int(256), last_change: 2 };
    assert_eq!(decode(&raw), Some((2, vec![want])));
}

#[test]
fn values_follow_the_shell_files() {
    let cfg = SessionConfig::from_map(&map(json!({"cursor_theme": "no-such-theme"})));
    let d = desired(
        &sources(json!({"apps": "dark"}), json!({"smoothing": "off"}), json!({"scale": 2})),
        &cfg,
    );
    assert_eq!(*get(&d, "Xft/DPI"), SettingValue::Int(96 * 1024));
    assert_eq!(*get(&d, "Gdk/WindowScalingFactor"), SettingValue::Int(2));
    assert_eq!(*get(&d, "Xft/Antialias"), SettingValue::Int(0));
    assert_eq!(*get(&d, "Xft/HintStyle"), SettingValue::Str("hintfull".into()));
    assert_eq!(*get(&d, "Net/ThemeName"), SettingValue::Str("Adwaita-dark".into()));
    assert_eq!(*get(&d, "Gtk/CursorThemeSize"), SettingValue::Int(64));
    assert_eq!(*get(&d, "Gtk/FontName"), SettingValue::Str("Test Sans 10".into()));
    // Full scale in the X resource: no window scaling factor exists there.
    assert_eq!(res(&d, "Xft.dpi"), "192");
    assert_eq!(res(&d, "Xcursor.size"), "64");
    assert_eq!(*get(&d, "Gtk/MonospaceFontName"), SettingValue::Str("Monospace 10".into()));
    assert_eq!(*get(&d, "Gtk/EnablePrimaryPaste"), SettingValue::Int(0));
    assert_eq!(d.settings.len(), 14);

    let mut src = sources(json!({}), json!({}), json!({}));
    src.mono_family = Some("Test Mono".into());
    let d = desired(&src, &cfg);
    assert_eq!(*get(&d, "Gtk/MonospaceFontName"), SettingValue::Str("Test Mono 10".into()));
    let own = SessionConfig::from_map(&map(json!({
        "xsettings_extra": {"Gtk/MonospaceFontName": "Own Mono 11"}
    })));
    let d = desired(&src, &own);
    assert_eq!(*get(&d, "Gtk/MonospaceFontName"), SettingValue::Str("Own Mono 11".into()));

    let d = desired(
        &sources(json!({"apps": "light"}), json!({"smoothing": "on"}), json!({"scale": 1.5})),
        &cfg,
    );
    assert_eq!(*get(&d, "Xft/DPI"), SettingValue::Int(144 * 1024));
    assert_eq!(*get(&d, "Gdk/WindowScalingFactor"), SettingValue::Int(1));
    assert_eq!(*get(&d, "Xft/HintStyle"), SettingValue::Str("hintslight".into()));
    assert_eq!(*get(&d, "Net/ThemeName"), SettingValue::Str("Adwaita".into()));
    assert_eq!(res(&d, "Xft.dpi"), "144");
    assert_eq!(res(&d, "Xft.antialias"), "1");
}

#[test]
fn font_roles_map_to_families() {
    let roles = map(json!({"ui": "Test Sans", "mono": {"family": " Test Mono "}, "bad": 3}));
    assert_eq!(role_family(&roles, "ui").as_deref(), Some("Test Sans"));
    assert_eq!(role_family(&roles, "mono").as_deref(), Some("Test Mono"));
    assert_eq!(role_family(&roles, "bad"), None);
    assert_eq!(role_family(&roles, "missing"), None);
    assert_eq!(role_family(&map(json!({"mono": ""})), "mono"), None);
    assert!(Sources::watched_files().contains(&theme::font_roles_file()));
}

#[test]
fn config_overrides_and_extra_settings() {
    let cfg = SessionConfig::from_map(&map(json!({
        "gtk_theme": "Own", "font_name": "Mono 12", "cursor_size": 48, "animations": false,
        "xft_dpi": 120, "xft_hinting": "off",
        "xsettings_extra": {
            "Gtk/MenuImages": true, "Net/DoubleClickTime": 400, "X/Accent": {"color": "#0080ff"},
            "bad name": 1, "Xft/DPI": 5, "Big": 99999999999i64
        }
    })));
    let d = desired(&sources(json!({}), json!({}), json!({"scale": "junk"})), &cfg);
    assert_eq!(*get(&d, "Net/ThemeName"), SettingValue::Str("Own".into()));
    assert_eq!(*get(&d, "Gtk/FontName"), SettingValue::Str("Mono 12".into()));
    assert_eq!(*get(&d, "Gtk/EnableAnimations"), SettingValue::Int(0));
    assert_eq!(*get(&d, "Xft/DPI"), SettingValue::Int(120 * 1024));
    assert_eq!(res(&d, "Xft.dpi"), "120");
    assert_eq!(*get(&d, "Xft/HintStyle"), SettingValue::Str("hintnone".into()));
    assert_eq!(*get(&d, "Gtk/MenuImages"), SettingValue::Int(1));
    assert_eq!(*get(&d, "X/Accent"), SettingValue::Color([0, 0x8080, 0xffff, 0xffff]));
    assert_eq!(*get(&d, "Gtk/EnablePrimaryPaste"), SettingValue::Int(0));
    assert_eq!(d.settings.len(), 17);
}

#[test]
fn last_change_only_moves_for_changed_values() {
    let one = next_settings(&[], &[("a".into(), SettingValue::Int(1)), ("b".into(), SettingValue::Int(2))], 1);
    let two = next_settings(&one, &[("a".into(), SettingValue::Int(1)), ("b".into(), SettingValue::Int(3))], 2);
    assert_eq!((two[0].last_change, two[1].last_change), (1, 2));
}

#[test]
fn resources_keep_foreign_lines() {
    let ours = vec![("Xft.dpi".to_string(), "96".to_string())];
    let merged = merge_resources("*customization:\t-color\nXft.dpi:\t120\nXft.dpix: 1\n", &ours);
    assert_eq!(merged, "*customization:\t-color\nXft.dpix: 1\nXft.dpi:\t96\n");
    assert_eq!(merge_resources(&merged, &ours), merged);
    let bytes: Vec<u8> = (1..=255).collect();
    assert_eq!(to_latin1(&latin1(&bytes)), bytes);
}

#[test]
fn hostile_cursor_files_and_properties() {
    let dir = std::env::temp_dir().join(format!("thanksos-session-xcur-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let f = dir.join("c");
    let mut good = b"Xcur".to_vec();
    for w in [16u32, 0x10000, 2, 0xfffd_0002, 24, 0, 0xfffd_0002, 0, 0] {
        good.extend_from_slice(&w.to_le_bytes());
    }
    fs::write(&f, &good).unwrap();
    assert_eq!(xcursor_sizes(&f), [24], "size 0 is dropped");
    for bad in [&b""[..], b"Xcur", b"Xcur\xff\xff\xff\xff\0\0\0\0\xff\xff\xff\xff", b"nope0000000000000000"] {
        fs::write(&f, bad).unwrap();
        assert!(xcursor_sizes(&f).is_empty());
    }
    assert!(xcursor_sizes(Path::new("/dev/zero")).is_empty(), "bounded read");
    assert!(xcursor_sizes(&dir).is_empty(), "a folder");
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(nearest_cursor_size("../x", 32), 32);
    // Hostile property data never panics.
    for raw in [&[][..], &[2, 0, 0, 0][..], &[0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff][..], &[0; 13][..]] {
        let _ = decode(raw);
    }
    assert_eq!(decode(&[0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]), Some((1, vec![])));
}

#[test]
fn names_and_colors() {
    for good in ["Xft/DPI", "_a", "Gtk/Cursor_1"] {
        assert!(is_valid_name(good), "{good}");
    }
    for bad in ["", "/a", "a/", "a//b", "1a", "a b", "é"] {
        assert!(!is_valid_name(bad), "{bad}");
    }
    assert_eq!(parse_color("#ff000080"), Some([0xffff, 0, 0, 0x8080]));
    assert_eq!(parse_color("ff0000"), None);
    assert_eq!(parse_color("#ff00"), None);
}

#[test]
fn gtk_settings_ini_merges_dark_and_theme_preserving_other_keys() {
    let fresh = merge_gtk_settings_ini("", "Arc-Dark", true);
    assert!(fresh.contains("[Settings]\n"));
    assert!(fresh.contains("gtk-theme-name=Arc-Dark\n"));
    assert!(fresh.contains("gtk-application-prefer-dark-theme=1\n"));

    let existing = "[Settings]\ngtk-font-name=Sans 10\ngtk-theme-name=Adwaita\ngtk-application-prefer-dark-theme=0\n";
    let updated = merge_gtk_settings_ini(existing, "Arc-Dark", true);
    assert!(updated.contains("gtk-font-name=Sans 10\n"));
    assert!(updated.contains("gtk-theme-name=Arc-Dark\n"));
    assert!(updated.contains("gtk-application-prefer-dark-theme=1\n"));
    assert!(!updated.contains("Adwaita"));

    let light = merge_gtk_settings_ini(&updated, "Arc", false);
    assert!(light.contains("gtk-theme-name=Arc\n"));
    assert!(light.contains("gtk-application-prefer-dark-theme=0\n"));
}
