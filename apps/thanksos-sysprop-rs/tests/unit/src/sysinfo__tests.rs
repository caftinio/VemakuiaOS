// Tests moved from src/sysinfo.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;

#[test]
fn thanksos_remote_unit_generation_and_quoting_rules() {
    assert_eq!(systemd_exec_arg("/usr/bin/thanksos-remote").unwrap(), "/usr/bin/thanksos-remote");
    assert_eq!(
        systemd_exec_arg("/opt/my host/thanksos-remote").unwrap(),
        "\"/opt/my host/thanksos-remote\""
    );
    assert_eq!(
        systemd_exec_arg("/a\"b\\c").unwrap(),
        "\"/a\\\"b\\\\c\""
    );
    for bad in ["/usr/bin/x\nExecStart=/tmp/evil", "x\r", "", "   ", "a\0b"] {
        assert!(systemd_exec_arg(bad).is_err(), "{bad:?}");
        assert!(thanksos_remote_unit_content(bad).is_err(), "{bad:?}");
    }

    let dir = env::temp_dir().join(format!("thanksos-sysprop-unit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let unit_file = dir.join("systemd/user/thanksos-remote-host.service");
    let created = ensure_thanksos_remote_unit_at(&unit_file, "/usr/bin/thanksos-remote").unwrap();
    assert!(created);
    let text = fs::read_to_string(&unit_file).unwrap();
    assert!(text.contains("ExecStart=/usr/bin/thanksos-remote --host"));
    assert!(text.contains("WantedBy=default.target"));
    // Calling again leaves the existing unit untouched and reports false.
    fs::write(&unit_file, "# custom\n").unwrap();
    let created_again = ensure_thanksos_remote_unit_at(&unit_file, "/usr/bin/other").unwrap();
    assert!(!created_again);
    assert_eq!(fs::read_to_string(&unit_file).unwrap(), "# custom\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn thanksos_remote_socket_live_detects_bound_listener_and_ignores_stale_file() {
    let dir = env::temp_dir().join(format!("thanksos-sysprop-sock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("thanksos-remote")).unwrap();

    assert!(!thanksos_remote_socket_live_in(&dir));

    let sock1 = dir.join("thanksos-remote-host.sock");
    let listener1 = std::os::unix::net::UnixListener::bind(&sock1).unwrap();
    assert!(thanksos_remote_socket_live_in(&dir));
    drop(listener1);
    // Stale socket file left on disk must not count as running.
    assert!(sock1.exists());
    assert!(!thanksos_remote_socket_live_in(&dir));

    let sock2 = dir.join("thanksos-remote").join("host.sock");
    let listener2 = std::os::unix::net::UnixListener::bind(&sock2).unwrap();
    assert!(thanksos_remote_socket_live_in(&dir));
    drop(listener2);
    assert!(!thanksos_remote_socket_live_in(&dir));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn find_thanksos_remote_in_detects_executable_only() {
    let dir = env::temp_dir().join(format!("thanksos-sysprop-tools-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    assert!(find_thanksos_remote_in(std::slice::from_ref(&dir)).is_none());
    let bin = dir.join("thanksos-remote");
    fs::write(&bin, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(find_thanksos_remote_in(std::slice::from_ref(&dir)).is_none());
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(find_thanksos_remote_in(std::slice::from_ref(&dir)), Some(bin));

    let _ = fs::remove_dir_all(&dir);
}

/// Sandboxed `XDG_CONFIG_HOME` with every config override cleared; restored on drop.
struct EffectsSandbox {
    dir: PathBuf,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

static EFFECTS_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

const SANDBOX_VARS: &[&str] = &[
    "XDG_CONFIG_HOME",
    "THANKSOS_SHELL_FONT_SMOOTHING",
    "THANKSOS_SHELL_FONTS_FILE",
    "THANKSOS_SHELL_THEME_FILE",
    "THANKSOS_SHELL_UI_STYLE",
    "THANKSOS_DESKTOP_CONFIG_DIR",
    "THANKSOS_TASKBAR_CONFIG_DIR",
    "THANKSOS_EXPLORER_CONFIG",
];

impl EffectsSandbox {
    fn new(tag: &str) -> Self {
        let lock = EFFECTS_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = env::temp_dir().join(format!("thanksos-sysprop-effects-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let saved = SANDBOX_VARS.iter().map(|&k| (k, env::var_os(k))).collect();
        for k in SANDBOX_VARS {
            env::remove_var(k);
        }
        env::set_var("XDG_CONFIG_HOME", &dir);
        Self { dir, saved, _lock: lock }
    }

    fn file(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn seed(&self, rel: &str, v: Value) {
        let p = self.file(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, v.to_string()).unwrap();
    }

    fn read(&self, rel: &str) -> Map<String, Value> {
        config::read(&self.file(rel))
    }
}

impl Drop for EffectsSandbox {
    fn drop(&mut self) {
        for (k, v) in &self.saved {
            match v {
                Some(v) => env::set_var(k, v),
                None => env::remove_var(k),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn effect_map(pairs: &[(&str, bool)]) -> BTreeMap<String, bool> {
    pairs.iter().map(|&(k, v)| (k.to_string(), v)).collect()
}

fn current() -> BTreeMap<String, bool> {
    effects().into_iter().map(|(k, v)| (k, v.expect("every effect is a real switch"))).collect()
}

#[test]
fn every_visual_effect_is_live_on_a_clean_system() {
    let _sb = EffectsSandbox::new("clean");
    let e = effects();
    assert_eq!(e.len(), 15);
    for &(k, _) in EFFECTS {
        assert!(matches!(e.get(k), Some(Some(_))), "{k} is greyed out");
    }
    // A clean system inherits `theme::DEFAULT_FONT_SMOOTHING`.
    let expect = effect_map(&[
        ("font_smoothing", thanksos_common_rs::theme::DEFAULT_FONT_SMOOTHING.is_smooth()),
        ("rounded_corners", false),
        ("window_physics", false),
        ("edge_snap", true),
        ("snap_assist", true),
        ("snap_bar", false),
        ("snap_layouts_hover", false),
        ("shift_zones", true),
        ("snap_resize_adjacent", true),
        ("window_memory", true),
        ("taskbar_previews", true),
        ("thumbnails", true),
        ("folder_previews", true),
        ("icon_shadows", true),
        ("modern_ui", false),
    ]);
    assert_eq!(current(), expect);
    // Labels are unique and EFFECTS lists every key exactly once.
    let keys: HashSet<&str> = EFFECTS.iter().map(|e| e.0).collect();
    assert_eq!(keys.len(), EFFECTS.len());
}

#[test]
fn set_effects_round_trips_and_keeps_sibling_keys() {
    let sb = EffectsSandbox::new("roundtrip");
    sb.seed("thanksos/wm/config.json", json!({"focus_mode": "sloppy", "workspaces": 6}));
    sb.seed("thanksos/frames/config.json", json!({"button_side": "left"}));
    sb.seed("thanksos/taskbar/config.json", json!({"tasks": {"labels": "never"}, "style": "modern"}));
    sb.seed("thanksos/desktop/config.json", json!({"label": {"color": "#ffffff"}, "icon_size": 48}));
    sb.seed("thanksos/explorer/config.json", json!({"view": "details"}));
    sb.seed("thanksos/shell/theme.json", json!({"accent": "#00ffcc", "shell": "dark"}));
    sb.seed("thanksos/shell/fonts.json", json!({"ui_size": 10, "smoothing": "off"}));

    let flipped: BTreeMap<String, bool> = current().into_iter().map(|(k, v)| (k, !v)).collect();
    let res = set_effects_with(&flipped, false);
    assert!(res.iter().all(|(_, e)| e.is_none()), "{res:?}");
    assert_eq!(current(), flipped);

    let wm = sb.read("thanksos/wm/config.json");
    assert_eq!(wm["window_physics"], json!("springs"));
    assert_eq!(wm["snap_bar"], json!(true));
    assert_eq!(wm["snap_layouts_hover"], json!(true));
    assert_eq!(wm["edge_snap"], json!(false));
    assert_eq!(wm["focus_mode"], json!("sloppy"));
    assert_eq!(wm["workspaces"], json!(6));
    let fr = sb.read("thanksos/frames/config.json");
    assert_eq!(fr["corner_radius"], json!(8));
    assert_eq!(fr["window_physics"], json!("springs"));
    assert_eq!(fr["button_side"], json!("left"));
    let tb = sb.read("thanksos/taskbar/config.json");
    assert_eq!(tb["tasks"]["previews"], json!(false));
    assert_eq!(tb["tasks"]["labels"], json!("never"));
    assert_eq!(tb["style"], json!("modern"));
    let dk = sb.read("thanksos/desktop/config.json");
    assert_eq!(dk["thumbnails"], json!(false));
    assert_eq!(dk["label"]["shadow"], json!(false));
    assert_eq!(dk["label"]["color"], json!("#ffffff"));
    assert_eq!(dk["icon_size"], json!(48));
    let ex = sb.read("thanksos/explorer/config.json");
    assert_eq!(ex["folder_previews"], json!(false));
    assert_eq!(ex["view"], json!("details"));
    let th = sb.read("thanksos/shell/theme.json");
    assert_eq!(th["ui_style"], json!("modern"));
    assert_eq!(th["accent"], json!("#00ffcc"));
    let fo = sb.read("thanksos/shell/fonts.json");
    assert_eq!(fo["smoothing"], json!("on"));
    assert_eq!(fo["ui_size"], json!(10));
    let fc = fs::read_to_string(sb.file("fontconfig/fonts.conf")).unwrap();
    assert!(fc.contains(r#"name="antialias"><bool>true</bool>"#));

    // And back again.
    let back: BTreeMap<String, bool> = flipped.iter().map(|(k, &v)| (k.clone(), !v)).collect();
    assert!(set_effects_with(&back, false).iter().all(|(_, e)| e.is_none()));
    assert_eq!(current(), back);
    assert_eq!(sb.read("thanksos/frames/config.json")["corner_radius"], json!(0));
    assert_eq!(sb.read("thanksos/frames/config.json")["window_physics"], json!("off"));
    assert_eq!(sb.read("thanksos/wm/config.json")["window_physics"], json!("off"));
    assert_eq!(sb.read("thanksos/shell/theme.json")["ui_style"], json!("classic"));
    assert_eq!(sb.read("thanksos/shell/fonts.json")["smoothing"], json!("off"));
    assert!(fs::read_to_string(sb.file("fontconfig/fonts.conf")).unwrap().contains(r#"name="antialias"><bool>false</bool>"#));
    assert_eq!(sb.read("thanksos/taskbar/config.json")["tasks"]["previews"], json!(true));
    assert_eq!(sb.read("thanksos/explorer/config.json")["folder_previews"], json!(true));
}

#[test]
fn corners_and_motion_keep_user_choices_and_frames_precedence() {
    let sb = EffectsSandbox::new("frames");
    // A radius the user picked and elastic motion both count as on and are left alone.
    sb.seed("thanksos/frames/config.json", json!({"corner_radius": 12}));
    sb.seed("thanksos/wm/config.json", json!({"window_physics": "elastic"}));
    assert_eq!(effects()["rounded_corners"], Some(true));
    assert_eq!(effects()["window_physics"], Some(true));
    set_effects_with(&effect_map(&[("rounded_corners", true), ("window_physics", true)]), false);
    assert_eq!(sb.read("thanksos/frames/config.json")["corner_radius"], json!(12));
    assert_eq!(sb.read("thanksos/wm/config.json")["window_physics"], json!("elastic"));

    // frames/config.json wins over wm/config.json: an "off" there is what the WM uses ...
    sb.seed("thanksos/frames/config.json", json!({"window_physics": "off", "corner_radius": "0"}));
    assert_eq!(effects()["window_physics"], Some(false));
    assert_eq!(effects()["rounded_corners"], Some(false));
    // ... so turning motion on switches it there too and it is never shadowed.
    set_effects_with(&effect_map(&[("window_physics", true), ("rounded_corners", true)]), false);
    assert_eq!(sb.read("thanksos/frames/config.json")["window_physics"], json!("springs"));
    assert_eq!(sb.read("thanksos/wm/config.json")["window_physics"], json!("springs"));
    assert_eq!(sb.read("thanksos/frames/config.json")["corner_radius"], json!(8));
    assert_eq!(effects()["window_physics"], Some(true));
    set_effects_with(&effect_map(&[("window_physics", false)]), false);
    assert_eq!(sb.read("thanksos/frames/config.json")["window_physics"], json!("off"));
    assert_eq!(effects()["window_physics"], Some(false));

    assert!(set_effects_with(&effect_map(&[("drag_contents", true)]), false)[0].1.is_some());
}

#[test]
fn visual_effect_presets_match_their_maps() {
    let auto = effect_map(&[
        ("window_physics", false),
        ("edge_snap", true),
        ("snap_assist", true),
        ("shift_zones", true),
        ("snap_resize_adjacent", true),
        ("window_memory", true),
        ("taskbar_previews", true),
        ("thumbnails", true),
        ("folder_previews", true),
        ("icon_shadows", true),
        ("font_smoothing", false),
        ("rounded_corners", false),
        ("snap_bar", false),
        ("snap_layouts_hover", false),
        ("modern_ui", false),
    ]);
    assert_eq!(effects_preset(0).unwrap(), auto);
    let all = |v: bool| -> BTreeMap<String, bool> { EFFECTS.iter().map(|&(k, _)| (k.to_string(), v)).collect() };
    assert_eq!(effects_preset(1).unwrap(), all(true));
    assert_eq!(effects_preset(2).unwrap(), all(false));
    assert_eq!(effects_preset(3), None);
    for i in 0..3 {
        assert_eq!(matching_preset(&effects_preset(i).unwrap()), i);
    }
    let mut custom = auto.clone();
    custom.insert("snap_bar".into(), true);
    assert_eq!(matching_preset(&custom), 3);
    assert_eq!(matching_preset(&BTreeMap::new()), 3);
}

#[test]
fn effect_changes_reload_only_the_programs_that_show_them() {
    assert_eq!(effects_reload_targets(&effect_map(&[("snap_bar", true)])), vec!["thanksos-wm"]);
    assert_eq!(effects_reload_targets(&effect_map(&[("taskbar_previews", false)])), vec!["thanksos-taskbar"]);
    assert_eq!(
        effects_reload_targets(&effect_map(&[("icon_shadows", true), ("thumbnails", false)])),
        vec!["thanksos-desktop"]
    );
    assert_eq!(
        effects_reload_targets(&effect_map(&[("modern_ui", true)])),
        vec!["thanksos-wm", "thanksos-taskbar", "thanksos-desktop"]
    );
    assert!(effects_reload_targets(&effect_map(&[("folder_previews", true), ("font_smoothing", true)])).is_empty());
}
