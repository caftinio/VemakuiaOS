// Tests moved from src/personalize.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::I18N_TEST_LOCK as ENV_LOCK;

struct SandboxEnv {
    root: PathBuf,
    old_xdg: Option<String>,
    old_desk: Option<String>,
    old_theme: Option<String>,
    old_accent: Option<String>,
    old_shell_theme: Option<String>,
    old_ui_style: Option<String>,
    old_locale_file: Option<String>,
    old_thanksos_lang: Option<String>,
}

impl SandboxEnv {
    fn new(tag: &str) -> Self {
        let root = env::temp_dir().join(format!(
            "thanksos-rust-lab-pers-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let old_xdg = env::var("XDG_CONFIG_HOME").ok();
        let old_desk = env::var("THANKSOS_DESKTOP_CONFIG_DIR").ok();
        let old_theme = env::var("THANKSOS_SHELL_THEME_FILE").ok();
        let old_accent = env::var("THANKSOS_SHELL_ACCENT").ok();
        let old_shell_theme = env::var("THANKSOS_SHELL_THEME").ok();
        let old_ui_style = env::var("THANKSOS_SHELL_UI_STYLE").ok();
        let old_locale_file = env::var("THANKSOS_LOCALE_FILE").ok();
        let old_thanksos_lang = env::var("THANKSOS_LANG").ok();
        env::set_var("XDG_CONFIG_HOME", &root);
        env::remove_var("THANKSOS_DESKTOP_CONFIG_DIR");
        env::set_var("THANKSOS_SHELL_THEME_FILE", root.join("thanksos/shell/theme.json"));
        env::remove_var("THANKSOS_SHELL_ACCENT");
        env::remove_var("THANKSOS_SHELL_THEME");
        env::remove_var("THANKSOS_SHELL_UI_STYLE");
        env::set_var("THANKSOS_LOCALE_FILE", root.join("thanksos/locale.json"));
        env::set_var("THANKSOS_LANG", "en");
        let _ = i18n::reload_active_locale();
        Self {
            root,
            old_xdg,
            old_desk,
            old_theme,
            old_accent,
            old_shell_theme,
            old_ui_style,
            old_locale_file,
            old_thanksos_lang,
        }
    }
}

impl Drop for SandboxEnv {
    fn drop(&mut self) {
        match &self.old_xdg {
            Some(v) => env::set_var("XDG_CONFIG_HOME", v),
            None => env::remove_var("XDG_CONFIG_HOME"),
        }
        match &self.old_desk {
            Some(v) => env::set_var("THANKSOS_DESKTOP_CONFIG_DIR", v),
            None => env::remove_var("THANKSOS_DESKTOP_CONFIG_DIR"),
        }
        match &self.old_theme {
            Some(v) => env::set_var("THANKSOS_SHELL_THEME_FILE", v),
            None => env::remove_var("THANKSOS_SHELL_THEME_FILE"),
        }
        match &self.old_accent {
            Some(v) => env::set_var("THANKSOS_SHELL_ACCENT", v),
            None => env::remove_var("THANKSOS_SHELL_ACCENT"),
        }
        match &self.old_shell_theme {
            Some(v) => env::set_var("THANKSOS_SHELL_THEME", v),
            None => env::remove_var("THANKSOS_SHELL_THEME"),
        }
        match &self.old_ui_style {
            Some(v) => env::set_var("THANKSOS_SHELL_UI_STYLE", v),
            None => env::remove_var("THANKSOS_SHELL_UI_STYLE"),
        }
        match &self.old_locale_file {
            Some(v) => env::set_var("THANKSOS_LOCALE_FILE", v),
            None => env::remove_var("THANKSOS_LOCALE_FILE"),
        }
        match &self.old_thanksos_lang {
            Some(v) => env::set_var("THANKSOS_LANG", v),
            None => env::remove_var("THANKSOS_LANG"),
        }
        let _ = i18n::reload_active_locale();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn test_personalize_frame_renders_tiny_windows_dark_and_light_without_panic() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("tiny");
    let Some(mut text) = TextEngine::new(None) else {
        return; // no fonts on this machine: nothing to render with
    };
    let mut st = PersonalizeState::load();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        st.apps_mode = mode;
        for scale in [1.0f32, 2.0] {
            for (w, h) in [(1u32, 1u32), (24, 16), (120, 90), (588, 200)] {
                let mut surf = ShmSurface::new_offscreen(w, h);
                let mut thumbs = HashMap::new();
                for (scroll, tab) in [0, 10_000].into_iter().flat_map(|s| (0..PERSONALIZE_TABS.len()).map(move |t| (s, t))) {
                    let _ = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, scale, scroll, tab, None, None);
                }
            }
        }
    }
}

#[test]
fn test_live_speed_and_fps_pills_persist_and_reload() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("live-speed");
    let st0 = PersonalizeState::load();
    assert_eq!(st0.live_speed, 1.0, "normal (1x sweet spot) by default");
    assert_eq!(st0.live_fps, 60);
    assert_eq!(LIVE_SPEEDS.map(|(v, _)| v), [0.25, 0.5, 1.0, 2.0]);
    assert_eq!(LIVE_FPS_CAPS.map(|(v, _)| v), [30, 60, 144]);
    let mut st = st0;
    st.set_live_speed(LIVE_SPEEDS[3].0);
    st.set_live_fps(LIVE_FPS_CAPS[2].0);
    let raw = fs::read_to_string(app_cfg_path("desktop")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["wallpaper"]["live_speed"], json!(2.0));
    assert_eq!(v["wallpaper"]["live_fps"], json!(144));
    let back = PersonalizeState::load();
    assert_eq!((back.live_speed, back.live_fps), (2.0, 144));
    // Out-of-range / junk values are clamped or ignored on load.
    let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_speed", json!("fast"));
    assert_eq!(PersonalizeState::load().live_speed, 1.0);
    let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_speed", json!(99));
    assert_eq!(PersonalizeState::load().live_speed, 4.0);
}

#[test]
fn test_custom_live_fps_round_trips_and_clamps() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("live-fps-custom");
    let mut st = PersonalizeState::load();
    assert!(!st.live_fps_custom_active(), "60 FPS preset by default in headless tests");
    for fps in [160, 165, 240, 360, 500, 1000, 1024, 2000, 5] {
        st.set_live_fps(fps);
        let raw = fs::read_to_string(app_cfg_path("desktop")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["wallpaper"]["live_fps"], json!(fps));
        let back = PersonalizeState::load();
        assert_eq!(back.live_fps, fps);
        assert_eq!(back.live_fps_custom_active(), !is_preset_live_fps(fps), "{fps}");
    }
    // Setter and loader clamp to 5..=2000.
    st.set_live_fps(2);
    assert_eq!(st.live_fps, 5);
    st.set_live_fps(9000);
    assert_eq!(st.live_fps, 2000);
    st.set_live_fps(2001);
    assert_eq!(st.live_fps, 2000);
    let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_fps", json!(1));
    assert_eq!(PersonalizeState::load().live_fps, 5);
    let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_fps", json!(720));
    assert_eq!(PersonalizeState::load().live_fps, 720);
    let _ = write_dotted(&app_cfg_path("desktop"), "wallpaper.live_fps", json!(4000));
    assert_eq!(PersonalizeState::load().live_fps, 2000);

    // Sync pill matches unorthodox monitor refresh rates (160/165/180 Hz) in one click.
    st.monitor_hz = 160;
    st.choose_preset_live_fps(st.monitor_hz);
    assert_eq!(st.live_fps, 160);
    assert!(st.live_fps_sync_active());
    assert!(!st.live_fps_custom_active());
    st.monitor_hz = 60;

    // Custom pill -> typed digits -> commit.
    st.choose_preset_live_fps(60);
    assert!(!st.live_fps_custom_active());
    st.open_custom_live_fps();
    assert!(st.live_fps_custom_active());
    assert_eq!(st.fps_edit.as_deref(), Some("60"));
    assert!(st.fps_edit_backspace() && st.fps_edit_backspace());
    for c in ['2', '4', '0'] {
        st.fps_edit_push(c);
    }
    assert!(!st.fps_edit_push('x'));
    assert!(st.commit_fps_edit());
    assert_eq!((st.live_fps, st.fps_edit.is_none()), (240, true));
    assert_eq!(PersonalizeState::load().live_fps, 240);
    // Four digits fit (up to 2000), a fifth does not; 2409 clamps to the 2000 cap.
    st.open_custom_live_fps();
    st.fps_edit = Some(String::new());
    st.fps_sel = TextFieldCursor::default();
    for c in ['2', '4', '0', '9', '7'] {
        st.fps_edit_push(c);
    }
    assert_eq!(st.fps_edit.as_deref(), Some("2409"), "max 4 digits");
    assert!(st.commit_fps_edit());
    assert_eq!(st.live_fps, 2000);
    st.open_custom_live_fps();
    st.fps_edit = Some(String::new());
    st.fps_sel = TextFieldCursor::default();
    assert!(st.fps_edit_paste("1024 FPS"));
    assert_eq!(st.fps_edit.as_deref(), Some("1024"));
    assert!(st.commit_fps_edit());
    assert_eq!(PersonalizeState::load().live_fps, 1024);
    st.set_live_fps(240);
    // Empty input keeps the current cap; out-of-range typing clamps.
    st.open_custom_live_fps();
    st.fps_edit = Some(String::new());
    assert!(!st.commit_fps_edit());
    assert_eq!(st.live_fps, 240);
    st.fps_edit = Some("3".into());
    assert!(st.commit_fps_edit());
    assert_eq!(st.live_fps, 5);
    // Stepping onto a preset keeps the Custom pill selected.
    st.set_live_fps(120);
    st.step_live_fps(1);
    assert_eq!(st.live_fps, 144);
    assert!(st.live_fps_custom_active());
    st.step_live_fps(1);
    assert_eq!(st.live_fps, 160);
    st.step_live_fps(1);
    assert_eq!(st.live_fps, 165);
}

#[test]
fn test_live_fps_stepper_and_parser() {
    assert_eq!(step_live_fps_value(144, 1), 160);
    assert_eq!(step_live_fps_value(160, 1), 165);
    assert_eq!(step_live_fps_value(165, 1), 180);
    assert_eq!(step_live_fps_value(240, 1), 280);
    assert_eq!(step_live_fps_value(360, -1), 300);
    assert_eq!(step_live_fps_value(161, -1), 160, "off-grid values snap to the next stop");
    assert_eq!(step_live_fps_value(500, 1), 540);
    assert_eq!(step_live_fps_value(720, 1), 1000);
    assert_eq!(step_live_fps_value(1000, 1), 1024);
    assert_eq!(step_live_fps_value(1024, 1), 1500);
    assert_eq!(step_live_fps_value(1500, 1), 2000);
    assert_eq!(step_live_fps_value(2000, 1), 2000, "the top stop is the cap");
    assert_eq!(step_live_fps_value(2000, -1), 1500);
    assert_eq!(step_live_fps_value(5, -1), 5);
    assert_eq!(step_live_fps_value(1, 0), 5);
    assert!(LIVE_FPS_STEPS.windows(2).all(|w| w[0] < w[1]));
    assert_eq!((LIVE_FPS_STEPS[0], LIVE_FPS_STEPS[LIVE_FPS_STEPS.len() - 1]), (MIN_LIVE_FPS, MAX_LIVE_FPS));

    assert_eq!(parse_custom_live_fps("160"), Some(160));
    assert_eq!(parse_custom_live_fps(" 240 FPS "), Some(240));
    assert_eq!(parse_custom_live_fps("360fps"), Some(360));
    assert_eq!(parse_custom_live_fps("4"), Some(5));
    assert_eq!(parse_custom_live_fps("501"), Some(501));
    assert_eq!(parse_custom_live_fps("1024"), Some(1024));
    assert_eq!(parse_custom_live_fps("2000 FPS"), Some(2000));
    assert_eq!(parse_custom_live_fps("2001"), Some(2000));
    assert_eq!(parse_custom_live_fps("4000 FPS"), Some(2000));
    assert_eq!(parse_custom_live_fps("99999999999999999999999"), Some(2000));
    assert_eq!(parse_custom_live_fps(""), None);
    assert_eq!(parse_custom_live_fps("-5"), None);
    assert_eq!(parse_custom_live_fps("abc"), None);
}

#[test]
fn test_personalize_swatch_counts_and_exact_colors() {
    assert_eq!(BG_COLORS.len(), 24);
    assert_eq!(BG_COLORS[0], "#ff8c00");
    assert_eq!(BG_COLORS[23], "#000000");
    assert_eq!(PALETTE_SWATCHES.len(), 37);
    assert_eq!(PALETTE_SWATCHES[0], "#0078d7");
    assert_eq!(PALETTE_SWATCHES[36], "#000000");
}

#[test]
fn test_frames_changes_reload_the_window_manager_not_the_old_tool() {
    let cmds = frames_reload_commands(&["--set", "corner_radius", "8"], false);
    assert_eq!(cmds, vec![("thanksos-wm".to_string(), vec!["--reload".to_string()])]);
    let both = frames_reload_commands(&["--set", "button_side", "left"], true);
    assert_eq!(both[0], ("thanksos-wm".to_string(), vec!["--reload".to_string()]));
    assert_eq!(both[1].0, "thanksos-frames", "the old tool only where it is still installed");
    assert_eq!(both[1].1, ["--set", "button_side", "left"]);
    assert_eq!(frames_reload_commands(&[], true).len(), 1);
    assert!(!on_path("thanksos-surely-not-installed-anywhere"));
}

#[test]
fn test_personalize_icon_is_native_thanksos_on_title_bar_and_taskbar() {
    // Only THANKSOS icon names: no theme wallpaper / desktop / folder icon can ever be picked.
    assert!(PERSONALIZE_ICON_KEYS.iter().all(|k| k.starts_with("thanksos-")), "{PERSONALIZE_ICON_KEYS:?}");
    assert!(!PERSONALIZE_ICON_KEYS.contains(&"thanksos-desktop"), "the desktop's own icon is not ours");
    assert_eq!(pick_icon_key(PERSONALIZE_ICON_KEYS, |_| true), Some("thanksos-personalize"));
    assert_eq!(pick_icon_key(PERSONALIZE_ICON_KEYS, |_| false), None);
    assert!(PERSONALIZE_ICON_SIZES.contains(&32) && PERSONALIZE_ICON_SIZES.contains(&64));
    assert!(*PERSONALIZE_ICON_SIZES.iter().max().unwrap() >= 96, "sharp at 200 % and above");

    // Title bar (`_NET_WM_ICON`): every size resolves to the built-in native icon.
    let mut loader = IconLoader::new();
    let key = pick_icon_key(PERSONALIZE_ICON_KEYS, |k| loader.load(k, 64).is_some());
    assert_eq!(key, Some("thanksos-personalize"), "the native icon always resolves");
    let icons: Vec<IconPixmap> =
        PERSONALIZE_ICON_SIZES.iter().filter_map(|&sz| loader.load("thanksos-personalize", sz).cloned()).collect();
    assert_eq!(icons.len(), PERSONALIZE_ICON_SIZES.len());
    let refs: Vec<&IconPixmap> = icons.iter().collect();
    let payload = window_icon::encode_net_wm_icon(&refs);
    let expected: usize = PERSONALIZE_ICON_SIZES.iter().map(|&s| 2 + (s * s) as usize).sum();
    assert_eq!(payload.len(), expected);
    assert_eq!(&payload[..2], &[16, 16]);

    // Taskbar: the window's WM_CLASS instance is the same native icon name.
    assert_eq!(PERSONALIZE_WM_INSTANCE, "thanksos-personalize");
    assert!(PERSONALIZE_ICON_KEYS.contains(&PERSONALIZE_WM_INSTANCE));
    assert!(thanksos_common_rs::native_icons::native_svg(PERSONALIZE_WM_INSTANCE).is_some());
}

#[test]
fn test_personalize_frames_corners_and_buttons_land_in_frames_config() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let env = SandboxEnv::new("frames-wm");
    let mut st = PersonalizeState::load();
    st.set_corner_radius(8);
    st.set_buttons_left(true);
    let path = env.root.join("thanksos/frames/config.json");
    let m = config::read(&path);
    assert_eq!(m.get("button_side").and_then(Value::as_str), Some("left"));
    assert!(m.get("corner_radius").and_then(Value::as_i64).is_some_and(|r| r > 0 && r <= 24));
    assert!(!env.root.join("thanksos/frames/settings.json").exists(), "one file for Welcome, Personalization, Settings");
    st.set_corner_radius(0);
    st.set_buttons_left(false);
    let m = config::read(&path);
    assert_eq!(m.get("corner_radius").and_then(Value::as_i64), Some(0));
    assert_eq!(m.get("button_side").and_then(Value::as_str), Some("right"));
}

#[test]
fn picture_strip_lists_each_file_once() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-pers-dedup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    let copy_of_a = dir.join("a-copy.png");
    fs::write(&a, b"picture a").unwrap();
    fs::write(&b, b"picture b").unwrap();
    fs::write(&copy_of_a, b"picture a").unwrap();
    let via_dotdot = dir.join("sub/../a.png");
    let link = dir.join("link.png");
    std::os::unix::fs::symlink(&b, &link).unwrap();
    let missing = dir.join("gone.png");
    let got = dedup_pictures(
        [a.clone(), via_dotdot, b.clone(), a.clone(), link, copy_of_a, missing],
        10,
    );
    assert_eq!(got, [a.clone(), b.clone()]);
    assert_eq!(dedup_pictures([a.clone(), b], 1), std::slice::from_ref(&a));

    // Picking the same file under another spelling does not add a second thumbnail.
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("dedupstrip");
    let mut st = PersonalizeState::load();
    st.avail_pictures = vec![a.clone()];
    st.wp_history.clear();
    st.set_picture(&dir.join("sub/../a.png").to_string_lossy());
    assert_eq!(st.avail_pictures, std::slice::from_ref(&a));
    st.set_picture(&a.to_string_lossy());
    assert_eq!(st.wp_history.len(), 1, "history holds the file once");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_personalize_writes_desktop_theme_frames_taskbar_configs() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("writes");
    let mut st = PersonalizeState::load();

    // 1. Background solid color -> desktop/config.json
    st.set_bg_color("#000000");
    let dcfg = config::read(&sb.root.join("thanksos/desktop/config.json"));
    assert_eq!(config::get_in(&dcfg, "wallpaper.color"), Some(&json!("#000000")));
    assert_eq!(config::get_in(&dcfg, "wallpaper.mode"), Some(&json!("color")));

    // 2. Dark / Light + Accent -> shell/theme.json
    st.set_color_mode(0); // Light
    st.pick_palette_color(Some("#e81123"));
    let tcfg = config::read(&sb.root.join("thanksos/shell/theme.json"));
    assert_eq!(tcfg.get("apps"), Some(&json!("light")));
    assert_eq!(tcfg.get("shell"), Some(&json!("light")));
    assert_eq!(tcfg.get("accent"), Some(&json!("#e81123")));

    // 3. Window frames target -> frames/config.json
    st.set_palette_target(PaletteTarget::Frames);
    st.pick_palette_color(Some("#107c10"));
    st.set_corner_radius(8);
    st.set_buttons_left(true);
    let fcfg = config::read(&sb.root.join("thanksos/frames/config.json"));
    assert_eq!(fcfg.get("title_active"), Some(&json!("#107c10")));
    assert_eq!(fcfg.get("title_follow_accent"), Some(&json!(false)));
    assert_eq!(fcfg.get("corner_radius"), Some(&json!(8)));
    assert_eq!(fcfg.get("button_side"), Some(&json!("left")));

    // 4. Taskbar target + Classic/Modern & Left/Centered -> taskbar/config.json
    st.set_palette_target(PaletteTarget::Taskbar);
    st.pick_palette_color(Some("follow"));
    st.set_taskbar_style("modern");
    st.set_taskbar_alignment("center");
    let tbcfg = config::read(&sb.root.join("thanksos/taskbar/config.json"));
    assert_eq!(tbcfg.get("accent"), Some(&json!(true)));
    assert_eq!(tbcfg.get("style"), Some(&json!("modern")));
    assert_eq!(tbcfg.get("alignment"), Some(&json!("center")));

    // 5. Start menu style -> startmenu/config.json
    st.set_startmenu_layout("modern");
    let smcfg = config::read(&sb.root.join("thanksos/startmenu/config.json"));
    assert_eq!(smcfg.get("layout"), Some(&json!("modern")));
    st.set_startmenu_layout("tiles");
    assert_eq!(st.startmenu_layout, "modern", "unknown words are ignored");

    // 6. Desktop icon size, flags, and Desktop Icon Settings -> desktop/config.json
    st.set_icon_size(96);
    st.set_show_icons(false);
    st.set_auto_arrange(true);
    st.set_align_to_grid(false);
    st.set_desktop_icon_settings(true, true, true, true, false, true, false);
    let dcfg2 = config::read(&sb.root.join("thanksos/desktop/config.json"));
    assert_eq!(dcfg2.get("icon_size"), Some(&json!(96)));
    assert_eq!(dcfg2.get("show_icons"), Some(&json!(false)));
    assert_eq!(dcfg2.get("auto_arrange"), Some(&json!(true)));
    assert_eq!(dcfg2.get("align_to_grid"), Some(&json!(false)));
    assert_eq!(config::get_in(&dcfg2, "special.network"), Some(&json!(true)));
    assert_eq!(dcfg2.get("shortcut_arrow"), Some(&json!(false)));

    // 7. Folder style -> explorer/config.json + settings/config.json
    st.set_folder_style("esports");
    let ecfg = config::read(&sb.root.join("thanksos/explorer/config.json"));
    let scfg = config::read(&sb.root.join("thanksos/settings/config.json"));
    assert_eq!(ecfg.get("folder_icons"), Some(&json!("esports")));
    assert_eq!(scfg.get("icon_style"), Some(&json!("sharp")));
}

#[test]
fn test_personalize_ui_style_roundtrip_and_modern_tokens() {
    use thanksos_common_rs::theme::ThemeTarget;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("ui_style");
    let mut st = PersonalizeState::load();
    assert_eq!(st.ui_style, UiStyle::Classic);

    // Set dark theme + accent first, then switch Menu & Flyout Style -> Modern
    st.set_color_mode(1); // Dark
    st.pick_palette_color(Some("#3898ff"));
    st.set_ui_style(UiStyle::Modern);
    assert_eq!(st.ui_style, UiStyle::Modern);
    assert_eq!(theme::ui_style(), UiStyle::Modern);

    // Verify theme.json atomically updated ui_style while preserving apps, shell, accent
    let tcfg = config::read(&sb.root.join("thanksos/shell/theme.json"));
    assert_eq!(tcfg.get("ui_style"), Some(&json!("modern")));
    assert_eq!(tcfg.get("apps"), Some(&json!("dark")));
    assert_eq!(tcfg.get("shell"), Some(&json!("dark")));
    assert_eq!(tcfg.get("accent"), Some(&json!("#3898ff")));

    // Verify Carbon Pitch tokens from ModernTokens::current(ThemeTarget::Apps)
    let dark_tok = ModernTokens::current(ThemeTarget::Apps);
    assert_eq!(dark_tok.canvas, (0x0a, 0x0a, 0x0c));
    assert_eq!(dark_tok.card, (0x17, 0x17, 0x1b));
    assert_eq!(dark_tok.r_card, 12);
    assert_eq!(dark_tok.r_input, 10);
    assert_eq!(dark_tok.r_pill, 999);

    // Switch to Light + back to Classic and verify sibling keys remain intact
    st.set_color_mode(0); // Light
    let light_tok = ModernTokens::current(ThemeTarget::Apps);
    assert_eq!(light_tok.canvas, (0xf5, 0xf6, 0xf9));
    assert_eq!(light_tok.card, (0xff, 0xff, 0xff));
    let tcfg_after_light = config::read(&sb.root.join("thanksos/shell/theme.json"));
    assert_eq!(tcfg_after_light.get("ui_style"), Some(&json!("modern")));

    st.set_ui_style(UiStyle::Classic);
    assert_eq!(theme::ui_style(), UiStyle::Classic);
    let tcfg2 = config::read(&sb.root.join("thanksos/shell/theme.json"));
    assert_eq!(tcfg2.get("ui_style"), Some(&json!("classic")));
    assert_eq!(tcfg2.get("apps"), Some(&json!("light")));
    assert_eq!(tcfg2.get("shell"), Some(&json!("light")));
    assert_eq!(tcfg2.get("accent"), Some(&json!("#3898ff")));
}

#[test]
fn test_personalize_button_style_and_corners_land_in_frames_config() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let env = SandboxEnv::new("button-style");
    let path = env.root.join("thanksos/frames/config.json");
    let mut st = PersonalizeState::load();
    assert_eq!(st.frames_button_style, "classic", "unset reads as classic");
    st.set_button_style("dots");
    assert_eq!(config::read(&path).get("button_style"), Some(&json!("dots")));
    st.set_button_style("bubbles");
    assert_eq!(config::read(&path).get("button_style"), Some(&json!("classic")), "unknown words fall back");
    st.set_button_style("modern");
    assert_eq!(PersonalizeState::load().frames_button_style, "modern", "read back from frames/config.json");
    assert_eq!(BUTTON_STYLES.map(|(_, l)| l), ["Classic", "Modern Pills", "Color Dots"]);
    // Corners never touch the button style or side.
    st.set_buttons_left(true);
    for (rad, _) in CORNER_SIZES {
        st.set_corner_radius(rad);
        let m = config::read(&path);
        assert_eq!(m.get("corner_radius"), Some(&json!(rad)));
        assert_eq!(m.get("button_style"), Some(&json!("modern")));
        assert_eq!(m.get("button_side"), Some(&json!("left")));
    }
}

#[test]
fn test_personalize_pure_black_swatch_gets_a_visible_outline_on_dark_pages() {
    // Pure Black and other near-black swatches on a dark page: light slate, at least 2 px.
    for rgb in [(0, 0, 0), (0x10, 0x10, 0x10), (24, 24, 26)] {
        let (c, w) = swatch_outline(rgb, false, false, 2.0).expect("outlined");
        assert_eq!(c, (0x9a, 0xa6, 0xb8));
        assert_eq!(w, 3, "1.5 logical px at 200 %");
        let (hc, _) = swatch_outline(rgb, false, true, 2.0).unwrap();
        assert!(u32::from(hc.0) + u32::from(hc.1) + u32::from(hc.2) > u32::from(c.0) + u32::from(c.1) + u32::from(c.2), "brighter on hover");
    }
    assert_eq!(swatch_outline((0, 0, 0), false, false, 1.0).unwrap().1, 2, "never thinner than 2 px");
    assert!(swatch_outline((0x00, 0x63, 0xb1), false, false, 2.0).is_none(), "coloured swatches stand out alone");
    assert!(swatch_outline((0, 0, 0), true, false, 2.0).is_none(), "black on a light page is plain to see");
    // Near-white on a light page: dark slate.
    let (c, _) = swatch_outline((0xff, 0xff, 0xff), true, false, 2.0).unwrap();
    assert!(u32::from(c.0) + u32::from(c.1) + u32::from(c.2) < 3 * 0x80);
    assert!(swatch_outline((0xff, 0xff, 0xff), false, false, 2.0).is_none());

    // Rendered: the ring of a Pure Black swatch on the dark Titanium Neon page is light and clearly
    // apart from both the page and the swatch.
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    let tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#38bdf8");
    let fs = FrameStyle { tok: &tok, scale: 2.0, view_h: 200, hover: None, pressed: None, open_dd: None };
    let mut surf = ShmSurface::new_offscreen(100, 100);
    surf.clear(tok.canvas);
    draw_color_swatch(&mut surf, Rect::new(20, 20, 68, 68), (0, 0, 0), false, false, &fs, false);
    let px = |x: u32, y: u32| {
        let o = ((y * surf.width() + x) * 4) as usize;
        let p = surf.pixels();
        (p[o + 2], p[o + 1], p[o])
    };
    // Middle of the left edge, 1 px in from the outside: ring colour; deep inside: black.
    assert_eq!(px(21, 54), (0x9a, 0xa6, 0xb8));
    assert_eq!(px(54, 54), (0, 0, 0));
    assert!(theme::contrast_ratio_rgb(px(21, 54), tok.canvas) >= 3.0, "ring stands out from the page");
    assert!(theme::contrast_ratio_rgb(px(21, 54), (0, 0, 0)) >= 3.0, "ring stands out from the swatch");
}
/// Seed every config file the four `Layout & Style` controls touch, with sibling keys that
/// must survive.
fn seed_layout_configs(root: &Path) {
    let w = |rel: &str, v: Value| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    };
    w("thanksos/taskbar/config.json", json!({"style": "modern", "alignment": "left", "accent": false, "tasks": {"pinned": ["a"]}}));
    w("thanksos/frames/config.json", json!({"corner_radius": 12, "button_side": "left", "button_style": "dots"}));
    w("thanksos/shell/theme.json", json!({"apps": "dark", "shell": "dark", "accent": "#3898ff", "ui_style": "modern"}));
    w("thanksos/startmenu/config.json", json!({"layout": "modern", "width": 500}));
}

fn layout_files(root: &Path) -> [Map<String, Value>; 4] {
    [
        config::read(&root.join("thanksos/taskbar/config.json")),
        config::read(&root.join("thanksos/frames/config.json")),
        config::read(&root.join("thanksos/shell/theme.json")),
        config::read(&root.join("thanksos/startmenu/config.json")),
    ]
}

#[test]
fn test_layout_controls_read_live_state_and_write_only_their_own_key() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("layout-orthogonal");
    seed_layout_configs(&sb.root);

    // Each control reads its real value from its own app's config.
    let mut st = PersonalizeState::load();
    assert_eq!(st.taskbar_alignment, "left");
    assert_eq!(st.frames_corner_radius, 12);
    assert_eq!(corner_size_index(st.frames_corner_radius), 3, "Large");
    assert_eq!(st.ui_style, UiStyle::Modern);
    assert_eq!(st.startmenu_layout, "modern");

    // Changing one control changes exactly one key in exactly one file.
    let check = |before: &[Map<String, Value>; 4], file: usize, key: &str, val: Value| {
        let after = layout_files(&sb.root);
        for (i, (b, a)) in before.iter().zip(after.iter()).enumerate() {
            if i == file {
                let mut expect = b.clone();
                expect.insert(key.to_string(), val.clone());
                assert_eq!(a, &expect, "{key}: only that key changes");
            } else {
                assert_eq!(a, b, "{key}: file {i} untouched");
            }
        }
    };

    let before = layout_files(&sb.root);
    st.set_taskbar_alignment("center");
    check(&before, 0, "alignment", json!("center"));

    let before = layout_files(&sb.root);
    st.set_corner_radius(CORNER_SIZES[0].0);
    check(&before, 1, "corner_radius", json!(0));

    let before = layout_files(&sb.root);
    st.set_ui_style(UiStyle::Classic);
    check(&before, 2, "ui_style", json!("classic"));

    let before = layout_files(&sb.root);
    st.set_startmenu_layout("classic");
    check(&before, 3, "layout", json!("classic"));

    // The mix sticks: Centered taskbar + Sharp corners + Classic shell + Classic Start menu,
    // with the taskbar look, button side/style and Start menu siblings untouched.
    let back = PersonalizeState::load();
    assert_eq!(back.taskbar_alignment, "center");
    assert_eq!(back.frames_corner_radius, 0);
    assert_eq!(back.ui_style, UiStyle::Classic);
    assert_eq!(back.startmenu_layout, "classic");
    assert_eq!(back.taskbar_style, "modern");
    assert_eq!(back.frames_button_side, "left");
    assert_eq!(back.frames_button_style, "dots");
    let sm = config::read(&sb.root.join("thanksos/startmenu/config.json"));
    assert_eq!(sm.get("width"), Some(&json!(500)));

    // Every other combination round-trips too.
    for (align, _) in TASKBAR_ALIGNMENTS {
        for (ci, (radius, _)) in CORNER_SIZES.iter().enumerate() {
            for (ui, _) in SHELL_UI_STYLES {
                for (li, _) in START_MENU_LAYOUTS {
                    st.set_taskbar_alignment(align);
                    st.set_corner_radius(*radius);
                    st.set_ui_style(ui);
                    st.set_startmenu_layout(li);
                    let r = PersonalizeState::load();
                    assert_eq!(r.taskbar_alignment, align);
                    assert_eq!(corner_size_index(r.frames_corner_radius), ci);
                    assert_eq!(r.ui_style, ui);
                    assert_eq!(r.startmenu_layout, li);
                }
            }
        }
    }
}

#[test]
fn test_layout_defaults_and_corner_steps() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("layout-defaults");
    let st = PersonalizeState::load();
    assert_eq!(st.taskbar_alignment, "center");
    assert_eq!(st.frames_corner_radius, 0);
    assert_eq!(st.ui_style, UiStyle::Classic);
    assert_eq!(st.startmenu_layout, "classic");
    assert_eq!(st.folder_style, "esports");

    assert_eq!(CORNER_SIZES.map(|(r, _)| r), [0, 4, 8, 12], "same steps as Settings");
    assert_eq!(corner_size_index(-3), 0);
    assert_eq!(corner_size_index(0), 0);
    assert_eq!(corner_size_index(1), 1, "any rounding is never Sharp");
    assert_eq!(corner_size_index(6), 1, "tie goes to the smaller step");
    assert_eq!(corner_size_index(7), 2);
    assert_eq!(corner_size_index(10), 2);
    assert_eq!(corner_size_index(11), 3);
    assert_eq!(corner_size_index(24), 3);
    assert_eq!(normalize_startmenu_layout(" Modern "), "modern");
    assert_eq!(normalize_startmenu_layout("tiles"), "classic");
}

#[test]
fn test_accent_on_bars_toggle_writes_only_accent_flags() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("accent-bars");
    seed_layout_configs(&sb.root);
    let mut st = PersonalizeState::load();
    assert!(!st.accent_on_bars());
    st.set_accent_on_bars(true);
    let [tb, fr, th, sm] = layout_files(&sb.root);
    assert_eq!(tb.get("accent"), Some(&json!(true)));
    assert_eq!(tb.get("alignment"), Some(&json!("left")));
    assert_eq!(fr.get("title_follow_accent"), Some(&json!(true)));
    assert_eq!(fr.get("corner_radius"), Some(&json!(12)));
    assert_eq!(th.get("ui_style"), Some(&json!("modern")));
    assert_eq!(sm.get("layout"), Some(&json!("modern")));
    assert!(PersonalizeState::load().accent_on_bars());
    st.set_accent_on_bars(false);
    assert!(!PersonalizeState::load().accent_on_bars());
}

fn render_tab(text: &mut TextEngine, st: &PersonalizeState, w: i32, h: i32, scale: f32, tab: usize) -> RenderOut {
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let mut thumbs = HashMap::new();
    render_personalize_frame(&mut surf, text, st, &mut thumbs, scale, 0, tab, None, None)
}

fn assert_no_overlap(hits: &[(HitId, Rect)], w: i32, h: i32, ctx: &str) {
    for (id, r) in hits {
        assert!(r.w > 0 && r.h > 0, "{id:?} empty ({ctx})");
        assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h, "{id:?} {r:?} off-window ({ctx})");
    }
    for (i, (ia, a)) in hits.iter().enumerate() {
        for (ib, b) in &hits[i + 1..] {
            let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
            assert!(apart, "{ia:?} {a:?} overlaps {ib:?} {b:?} ({ctx})");
        }
    }
}

/// A control of each tab's left card and one of its right card.
type HitPred = fn(HitId) -> bool;

fn tab_markers(tab: usize) -> (HitPred, HitPred) {
    match tab {
        0 => (
            |id| matches!(id, HitId::ThemeCard(i) if i % 2 == 0),
            |id| matches!(id, HitId::ThemeCard(i) if i % 2 == 1),
        ),
        1 => (|id| matches!(id, HitId::BgMode(_) | HitId::HueShift(_)), |id| matches!(id, HitId::Dropdown(DropdownKind::WpStyle))),
        2 => (|id| matches!(id, HitId::LivePreset(i) if i % 2 == 0), |id| matches!(id, HitId::LivePreset(i) if i % 2 == 1)),
        3 => (|id| matches!(id, HitId::ColorMode(_)), |id| matches!(id, HitId::PaletteSwatch(_))),
        4 => (|id| matches!(id, HitId::TaskbarAlign(_)), |id| matches!(id, HitId::TaskbarStyle(_))),
        _ => (|id| matches!(id, HitId::FolderStyle(_)), |id| matches!(id, HitId::DesktopIconSettings)),
    }
}

#[test]
fn test_studio_tabs_render_side_by_side_without_overlap_at_100_and_200_percent() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("studio-tabs");
    let Some(mut text) = TextEngine::new(None) else {
        return; // no fonts on this machine: nothing to measure with
    };
    let mut st = PersonalizeState::load();
    for wp_mode in ["picture", "color", "slideshow", "live"] {
        st.wp_mode = wp_mode.to_string();
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            st.apps_mode = mode;
            for scale in [1.0f32, 2.0] {
                let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
                for tab in 0..PERSONALIZE_TABS.len() {
                    let out = render_tab(&mut text, &st, w, h, scale, tab);
                    let ctx = format!("tab {tab} {wp_mode} {w}x{h} @ {scale}x {mode:?}");
                    assert_no_overlap(&out.hits, w, h, &ctx);

                    // All five tab pills sit on one header row above every body control.
                    let tabs: Vec<Rect> = out.hits.iter().filter(|(id, _)| matches!(id, HitId::Tab(_))).map(|(_, r)| *r).collect();
                    assert_eq!(tabs.len(), PERSONALIZE_TABS.len(), "{ctx}");
                    assert!(tabs.iter().all(|r| r.y == tabs[0].y), "tabs on one row ({ctx})");
                    let tabs_bottom = tabs.iter().map(|r| r.y + r.h).max().unwrap();
                    for (id, r) in &out.hits {
                        if !matches!(id, HitId::Tab(_) | HitId::CloseBtn) {
                            assert!(r.y >= tabs_bottom, "{id:?} under the header ({ctx})");
                        }
                    }

                    // Two columns: the left card's controls end before the right card's begin.
                    // Tab 1 (`Background`) right card has interactive controls only for picture/slideshow
                    // (solid color / live only show the preview); Tab 2 (`Live Wallpapers`) is a full-width
                    // 4x3 gallery + Screensaver studio page.
                    if tab == 1 && !matches!(wp_mode, "picture" | "slideshow") {
                        continue;
                    }
                    if tab == 0 || tab == 2 {
                        continue;
                    }
                    let (is_left, is_right) = tab_markers(tab);
                    let lx = out.hits.iter().filter(|(id, _)| is_left(*id)).map(|(_, r)| r.x + r.w).max();
                    let rx = out.hits.iter().filter(|(id, _)| is_right(*id)).map(|(_, r)| r.x).min();
                    let (lx, rx) = (lx.unwrap_or_else(|| panic!("left drawn ({ctx})")), rx.unwrap_or_else(|| panic!("right drawn ({ctx})")));
                    assert!(lx < rx, "left card ends at {lx}, right starts at {rx} ({ctx})");
                }
            }
        }
    }
}

#[test]
fn test_studio_default_size_fits_every_tab_without_scrolling() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("studio-fit");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = PersonalizeState::load();
    for scale in [1.0f32, 1.25, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let view_h = h - sp(FOOTER_LPX, scale);
        for wp_mode in ["picture", "color", "slideshow", "live"] {
            st.wp_mode = wp_mode.to_string();
            for tab in 0..PERSONALIZE_TABS.len() {
                let out = render_tab(&mut text, &st, w, h, scale, tab);
                assert_no_overlap(&out.hits, w, h, &format!("tab {tab} {wp_mode} @ {scale}x"));
                if tab == 2 {
                    // Tab 2 (`Live Wallpapers`) displays a full 4x3 16:9 visual gallery plus
                    // Color theme, Speed/FPS/Auto-pause, and Screensaver card below, scrolling cleanly.
                    continue;
                }
                let overflow = out.content_h - view_h;
                assert!(overflow <= 0, "tab {tab} {wp_mode} @ {scale}x overflows by {overflow}px");
                assert!(out.sb_thumb.is_none(), "no scrollbar at the default size");
            }
        }
    }
}

#[test]
fn test_studio_narrow_window_stacks_cards_in_one_column() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("studio-narrow");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = PersonalizeState::load();
    st.wp_mode = "picture".into();
    for scale in [1.0f32, 2.0] {
        let w = sp(580, scale);
        let tall = sp(4000, scale);
        for tab in 0..PERSONALIZE_TABS.len() {
            let ctx = format!("tab {tab} @ {scale}x");
            let out = render_tab(&mut text, &st, w, tall, scale, tab);
            assert_no_overlap(&out.hits, w, tall, &ctx);
            if tab == 0 {
                let cards: Vec<Rect> = (0..all_themes().len())
                    .map(|i| {
                        out.hits
                            .iter()
                            .find(|(id, _)| *id == HitId::ThemeCard(i))
                            .map(|(_, r)| *r)
                            .unwrap_or_else(|| panic!("theme card {i} ({ctx})"))
                    })
                    .collect();
                assert!(cards.windows(2).all(|w| w[0].y + w[0].h <= w[1].y), "theme cards stack vertically ({ctx})");
            } else if tab == 2 {
                let gallery_bot = out.hits.iter().filter(|(id, _)| matches!(id, HitId::BgSwatch(_) | HitId::HueShift(_))).map(|(_, r)| r.y + r.h).max().unwrap_or(0);
                let ss_top = out.hits.iter().filter(|(id, _)| matches!(id, HitId::ScreensaverMinutes(_))).map(|(_, r)| r.y).min().unwrap();
                assert!(gallery_bot <= ss_top, "screensaver stacks below background controls ({ctx})");
            } else {
                let (is_left, is_right) = tab_markers(tab);
                let left_bottom = out.hits.iter().filter(|(id, _)| is_left(*id)).map(|(_, r)| r.y + r.h).max().unwrap();
                let right_top = out.hits.iter().filter(|(id, _)| is_right(*id)).map(|(_, r)| r.y).min().unwrap();
                assert!(left_bottom <= right_top, "right card stacks below the left one ({ctx})");
            }
            assert_eq!(
                out.hits.iter().filter(|(id, _)| matches!(id, HitId::Tab(_))).count(),
                PERSONALIZE_TABS.len(),
                "{ctx}"
            );

            // At a real 680 px height the body scrolls instead of clipping.
            let h = sp(680, scale);
            let out = render_tab(&mut text, &st, w, h, scale, tab);
            assert_no_overlap(&out.hits, w, h, &ctx);
            let view_h = h - sp(FOOTER_LPX, scale);
            if out.content_h > view_h {
                assert!(out.sb_thumb.is_some(), "scrollbar when content overflows ({ctx})");
            }
            let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
            let mut thumbs = HashMap::new();
            let end = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, scale, out.content_h - view_h, tab, None, None);
            assert_no_overlap(&end.hits, w, h, &ctx);
            let check_reach = if tab == 0 {
                end.hits.iter().any(|(id, _)| *id == HitId::ThemeCard(all_themes().len() - 1))
            } else if tab == 2 {
                end.hits.iter().any(|(id, _)| *id == HitId::ScreensaverPreview)
            } else {
                let (_, is_right) = tab_markers(tab);
                end.hits.iter().any(|(id, _)| is_right(*id))
            };
            assert!(check_reach, "bottom control reachable by scrolling ({ctx})");
        }
    }
}

#[test]
fn test_tab_keys_step_and_wrap() {
    assert_eq!(
        PERSONALIZE_TABS,
        ["Themes", "Background", "Live Wallpapers", "Colors", "Layout & Style", "Desktop & Icons"]
    );
    assert_eq!(step_tab(0, 1), 1);
    assert_eq!(step_tab(5, 1), 0);
    assert_eq!(step_tab(0, -1), 5);
    assert_eq!(step_tab(2, -1), 1);
    assert_eq!(step_tab(99, 1), 0, "out-of-range clamps to the last tab first");
    assert_eq!(tab_cards(1), (CardKind::BgSource, CardKind::BgFit, 55));
    assert_eq!(tab_cards(2), (CardKind::LiveGallery, CardKind::Screensaver, 100));
    assert_eq!(tab_cards(3).1, CardKind::ColorsSwatches);
    assert_eq!(tab_cards(4), (CardKind::LayoutStyle, CardKind::ShellStyle, 50));
    assert_eq!(tab_cards(5).1, CardKind::DesktopLinks);
}

#[test]
fn test_palette_grid_is_an_even_block_with_a_full_width_neutral_row() {
    for scale in [1.0f32, 2.0] {
        for inner_w in [sp(200, scale), sp(480, scale)] {
            let (rects, h) = palette_swatch_rects(0, 0, inner_w, scale);
            assert_eq!(rects.len(), PALETTE_SWATCHES.len());
            let hue = &rects[..32];
            let right = hue.iter().map(|r| r.x + r.w).max().unwrap();
            assert!(right <= inner_w);
            for row in hue.chunks(8) {
                assert!(row.iter().all(|r| r.y == row[0].y && r.w == hue[0].w));
                assert_eq!(row[7].x + row[7].w, right, "every hue row is full");
            }
            let neutrals = &rects[32..];
            assert!(neutrals.iter().all(|r| r.y == neutrals[0].y && r.y > hue[31].y));
            assert_eq!(neutrals[0].x, 0);
            assert_eq!(neutrals[4].x + neutrals[4].w, right, "neutral row ends flush, black is no orphan");
            assert_eq!(neutrals[0].y + neutrals[0].h, h);
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[i + 1..] {
                    assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y);
                }
            }
        }
    }
}

/// Every config file under the sandbox, flattened to `file:dotted.key -> value`.
fn config_snapshot(root: &Path) -> HashMap<String, Value> {
    fn walk(prefix: &str, v: &Value, out: &mut HashMap<String, Value>) {
        match v {
            Value::Object(m) => {
                for (k, sub) in m {
                    walk(&format!("{prefix}.{k}"), sub, out);
                }
            }
            _ => {
                out.insert(prefix.to_string(), v.clone());
            }
        }
    }
    let mut out = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(txt) = fs::read_to_string(&p) {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
                let v = serde_json::from_str(&txt).unwrap_or(Value::String(txt));
                walk(&rel, &v, &mut out);
            }
        }
    }
    out
}

/// The config file and key a setting control must write.
fn expected_key(id: HitId) -> Option<(&'static str, &'static str)> {
    Some(match id {
        HitId::ThemeCard(_) => ("theme.json", "active_preset"),
        HitId::BgMode(_) | HitId::BgSwatch(_) | HitId::PictureThumb(_) => ("desktop", "wallpaper.mode"),
        HitId::HueShift(_) => ("desktop", "wallpaper_hue_shift"),
        HitId::SlideShuffle => ("desktop", "wallpaper.slideshow.shuffle"),
        HitId::LivePreset(_) => ("desktop", "wallpaper.live"),
        HitId::LiveSpeed(_) => ("desktop", "wallpaper.live_speed"),
        HitId::LiveColor(_) => ("desktop", "wallpaper.live_color"),
        HitId::LiveFps(_) | HitId::LiveFpsDec | HitId::LiveFpsInc => ("desktop", "wallpaper.live_fps"),
        HitId::PauseCovered => ("desktop", "wallpaper.pause_on_covered"),
        HitId::PauseBattery => ("desktop", "wallpaper.pause_on_battery"),
        HitId::PauseInGames => ("desktop", "wallpaper.pause_in_games"),
        HitId::ScreensaverMinutes(_) => ("desktop", "screensaver.minutes"),
        HitId::ColorMode(_) | HitId::ShellMode(_) | HitId::AppsMode(_) => ("theme.json", ""),
        HitId::PaletteSwatch(_) | HitId::PaletteFollow | HitId::PaletteReset => ("", ""),
        HitId::UiStyle(_) => ("theme.json", "ui_style"),
        HitId::CornerSize(_) => ("frames", "corner_radius"),
        HitId::StartLayout(_) => ("startmenu", "layout"),
        HitId::AccentOnBars => ("taskbar", "accent"),
        HitId::ButtonsLeft => ("frames", "button_side"),
        HitId::ButtonStyle(_) => ("frames", "button_style"),
        HitId::WindowPhysics(_) => ("frames", "window_physics"),
        HitId::TaskbarStyle(_) => ("taskbar", "style"),
        HitId::TaskbarAlign(_) => ("taskbar", "alignment"),
        HitId::ShowIcons => ("desktop", "show_icons"),
        HitId::AutoArrange => ("desktop", "auto_arrange"),
        HitId::AlignGrid => ("desktop", "align_to_grid"),
        HitId::FolderStyle(_) => ("explorer", "folder_icons"),
        _ => return None,
    })
}

#[test]
fn test_every_setting_click_on_every_tab_writes_its_config_key() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("studio-clicks");
    seed_layout_configs(&sb.root);
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let scale = 1.0;
    let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
    let mut clicked: HashSet<std::mem::Discriminant<HitId>> = HashSet::new();
    for (tab, wp_mode, custom_open) in [
        (1, "picture", false),
        (1, "slideshow", false),
        (1, "color", false),
        (2, "color", true),
        (3, "picture", true),
        (4, "picture", false),
        (5, "picture", false),
        (0, "picture", false),
    ] {
        let mut st = PersonalizeState::load();
        st.set_wp_mode(wp_mode);
        st.custom_mode_open = custom_open;
        let h_render = if tab == 2 { sp(1600, scale) } else { h };
        let out = render_tab(&mut text, &st, w, h_render, scale, tab);
        for &(id, _) in &out.hits {
            let Some((file, key)) = expected_key(id) else { continue };
            // Pick the inactive choice so the click really changes something.
            let mut st = PersonalizeState::load();
            st.custom_mode_open = custom_open;
            if matches!(id, HitId::PaletteFollow) {
                st.set_palette_target(PaletteTarget::Frames);
                st.pick_palette_color(Some("#e81123"));
            }
            let before = config_snapshot(&sb.root);
            let res = apply_setting_hit(&mut st, id);
            assert!(res.is_some(), "{id:?} handled (tab {tab})");
            let after = config_snapshot(&sb.root);
            let changed: Vec<&String> = after.keys().filter(|k| before.get(*k) != after.get(*k)).collect();
            let wrote = |k: &str| k.contains(file) && k.ends_with(key);
            // Clicking an already-active choice may leave its key as it was, but then it must not
            // touch any other file either; every other click changes its own key on disk.
            let already = after.keys().any(|k| wrote(k)) && changed.iter().all(|k| k.contains(file));
            assert!(already || changed.iter().any(|k| wrote(k)), "{id:?} on tab {tab} wrote {changed:?}, wanted {file}:{key}");
            clicked.insert(std::mem::discriminant(&id));
        }
    }
    for sample in [
        HitId::ThemeCard(0),
        HitId::BgMode(0),
        HitId::PauseCovered,
        HitId::ScreensaverMinutes(1),
        HitId::ColorMode(0),
        HitId::AppsMode(0),
        HitId::PaletteSwatch(0),
        HitId::PaletteReset,
        HitId::UiStyle(0),
        HitId::CornerSize(0),
        HitId::StartLayout(0),
        HitId::AccentOnBars,
        HitId::ButtonStyle(0),
        HitId::WindowPhysics(0),
        HitId::TaskbarStyle(0),
        HitId::TaskbarAlign(0),
        HitId::ShowIcons,
        HitId::AlignGrid,
        HitId::FolderStyle(0),
        HitId::BgSwatch(0),
        HitId::HueShift(0),
    ] {
        assert!(clicked.contains(&std::mem::discriminant(&sample)), "{sample:?} was on some tab");
    }
}

#[test]
fn test_colors_tab_fitts_law_unified_zone_and_expanded_zero_scroll() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("fitts-colors");
    assert_eq!((STUDIO_W_LPX, STUDIO_H_LPX, TWO_COLUMN_MIN_LPX), (840, 620, 700));
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    for scale in [1.0f32, 1.25, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let view_h = h - sp(FOOTER_LPX, scale);

        // Even with Custom theme split open on Tab 3 and Custom FPS stepper open on Tab 2,
        // every non-gallery tab fits at 840x620 with zero scrollbar and zero overlapping hits.
        for tab in 0..PERSONALIZE_TABS.len() {
            let mut st = PersonalizeState::load();
            st.custom_mode_open = true;
            st.fps_custom_open = true;
            st.wp_mode = "picture".into();
            let ctx = format!("expanded tab {tab} @ {scale}x");
            let out = render_tab(&mut text, &st, w, h, scale, tab);
            assert_no_overlap(&out.hits, w, h, &ctx);
            if tab != 2 {
                assert!(out.content_h <= view_h, "overflows by {}px ({ctx})", out.content_h - view_h);
                assert!(out.sb_thumb.is_none(), "no scrollbar ({ctx})");
            }
        }

        // Tab 3 (`Colors`): all color-picking controls live together in the right card
        // with tight vertical proximity (~24-34 lpx from target pills to swatches).
        for target in [PaletteTarget::Accent, PaletteTarget::Frames, PaletteTarget::Taskbar] {
            let mut st = PersonalizeState::load();
            st.custom_mode_open = true;
            st.palette_target = target;
            let out = render_tab(&mut text, &st, w, h, scale, 3);
            let ctx = format!("colors {target:?} @ {scale}x");
            assert_no_overlap(&out.hits, w, h, &ctx);

            let left_max_x = out
                .hits
                .iter()
                .filter(|(id, _)| {
                    matches!(
                        id,
                        HitId::ColorMode(_) | HitId::ShellMode(_) | HitId::AppsMode(_) | HitId::AccentOnBars
                    )
                })
                .map(|(_, r)| r.x + r.w)
                .max()
                .expect("left card hits");
            let right_hits: Vec<Rect> = out
                .hits
                .iter()
                .filter(|(id, _)| {
                    matches!(
                        id,
                        HitId::PaletteTarget(_)
                            | HitId::PaletteSwatch(_)
                            | HitId::PaletteCustom
                            | HitId::PaletteReset
                    )
                })
                .map(|(_, r)| *r)
                .collect();
            assert!(
                right_hits.iter().all(|r| r.x > left_max_x),
                "target pills, swatches, and buttons all sit in right card ({ctx})"
            );

            let target_bot = out
                .hits
                .iter()
                .filter(|(id, _)| matches!(id, HitId::PaletteTarget(_)))
                .map(|(_, r)| r.y + r.h)
                .max()
                .unwrap();
            let swatch_top = out
                .hits
                .iter()
                .filter(|(id, _)| matches!(id, HitId::PaletteSwatch(_)))
                .map(|(_, r)| r.y)
                .min()
                .unwrap();
            let swatch_bot = out
                .hits
                .iter()
                .filter(|(id, _)| matches!(id, HitId::PaletteSwatch(_)))
                .map(|(_, r)| r.y + r.h)
                .max()
                .unwrap();
            let custom_top = out
                .hits
                .iter()
                .find(|(id, _)| *id == HitId::PaletteCustom)
                .map(|(_, r)| r.y)
                .unwrap();
            assert!(
                swatch_top > target_bot && swatch_top - target_bot <= sp(38, scale),
                "swatches sit immediately below target pills ({}px, {ctx})",
                swatch_top - target_bot
            );
            assert!(
                custom_top > swatch_bot && custom_top - swatch_bot <= sp(18, scale),
                "action buttons sit immediately below swatches ({}px, {ctx})",
                custom_top - swatch_bot
            );
        }
    }
}

#[test]
fn test_studio_700px_two_column_threshold_and_centered_header_tabs() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("threshold-700");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = PersonalizeState::load();
    st.wp_mode = "picture".into();

    for scale in [1.0f32, 2.0] {
        // Exactly 700 lpx: two-column side-by-side without overlap across all tabs.
        let (w700, h) = (sp(700, scale), sp(STUDIO_H_LPX, scale));
        for tab in 0..PERSONALIZE_TABS.len() {
            let ctx = format!("700px tab {tab} @ {scale}x");
            let out = render_tab(&mut text, &st, w700, h, scale, tab);
            assert_no_overlap(&out.hits, w700, h, &ctx);
            if tab == 0 || tab == 2 {
                continue;
            }
            let (is_left, is_right) = tab_markers(tab);
            let lx = out.hits.iter().filter(|(id, _)| is_left(*id)).map(|(_, r)| r.x + r.w).max().unwrap();
            let rx = out.hits.iter().filter(|(id, _)| is_right(*id)).map(|(_, r)| r.x).min().unwrap();
            assert!(lx < rx, "two columns at 700px ({ctx})");
        }

        // 699 lpx: stacks cleanly in one column (Tab 3 = Colors).
        let w699 = sp(699, scale);
        let tall = sp(2400, scale);
        let out699 = render_tab(&mut text, &st, w699, tall, scale, 3);
        assert_no_overlap(&out699.hits, w699, tall, "699px stack");
        let (is_left, is_right) = tab_markers(3);
        let lb = out699.hits.iter().filter(|(id, _)| is_left(*id)).map(|(_, r)| r.y + r.h).max().unwrap();
        let rt = out699.hits.iter().filter(|(id, _)| is_right(*id)).map(|(_, r)| r.y).min().unwrap();
        assert!(lb <= rt, "stacks below left card under 700px");

        // At default 840 lpx, all 6 header tabs sit centered on one row with comfortable margin.
        let (w840, h840) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let out840 = render_tab(&mut text, &st, w840, h840, scale, 2);
        let tabs: Vec<Rect> = out840
            .hits
            .iter()
            .filter(|(id, _)| matches!(id, HitId::Tab(_)))
            .map(|(_, r)| *r)
            .collect();
        let tabs_left = tabs.iter().map(|r| r.x).min().unwrap();
        let tabs_right = tabs.iter().map(|r| r.x + r.w).max().unwrap();
        assert!(
            w840 - tabs_right >= sp(32, scale),
            "tabs not pushed into edge: right margin {}px",
            w840 - tabs_right
        );
        assert!(tabs_left < w840 / 3, "tabs start near the Personalization title ({tabs_left})");
    }
}

#[test]
fn test_themes_tab_all_10_cards_layout_zero_overlap_and_active_badge() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("themes-layout");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    for scale in [1.0f32, 1.25, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let view_h = h - sp(FOOTER_LPX, scale);

        for preset in all_themes() {
            let mut st = PersonalizeState::load();
            st.apply_theme_preset(preset).unwrap();
            let ctx = format!("themes {} @ {scale}x", preset.id);
            let out = render_tab(&mut text, &st, w, h, scale, 0);
            assert!(out.content_h <= view_h, "overflows by {}px ({ctx})", out.content_h - view_h);
            assert!(out.sb_thumb.is_none(), "no scrollbar at 840x620 ({ctx})");
            assert_no_overlap(&out.hits, w, h, &ctx);

            // All 7 filter pills present and on a single row, plus sleek action bar
            let filters: Vec<Rect> = ThemeFilter::ALL
                .iter()
                .map(|f| {
                    out.hits
                        .iter()
                        .find(|(id, _)| *id == HitId::ThemeFilter(*f))
                        .map(|(_, r)| *r)
                        .unwrap_or_else(|| panic!("filter {f:?} missing ({ctx})"))
                })
                .collect();
            assert!(filters.iter().all(|r| r.y == filters[0].y), "filter pills on one row ({ctx})");

            let actions: Vec<Rect> = [
                HitId::ThemesSaveCurrent,
                HitId::ThemesCreateOpen,
                HitId::ThemesImport,
            ]
            .into_iter()
            .map(|hid| {
                out.hits
                    .iter()
                    .find(|(id, _)| *id == hid)
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| panic!("action button {hid:?} missing ({ctx})"))
            })
            .collect();
            assert!(actions.iter().all(|r| r.y == actions[0].y), "action bar fits on one row ({ctx})");
            assert!(actions[0].y >= filters[0].y + filters[0].h, "action bar below filters ({ctx})");

            // All 10 theme cards present in a crisp 2-column x 5-row grid
            let cards: Vec<Rect> = (0..all_themes().len())
                .map(|i| {
                    out.hits
                        .iter()
                        .find(|(id, _)| *id == HitId::ThemeCard(i))
                        .map(|(_, r)| *r)
                        .unwrap_or_else(|| panic!("theme card {i} missing ({ctx})"))
                })
                .collect();
            assert_eq!(cards.len(), 10);
            for row in cards.chunks(2) {
                assert_eq!(row[0].y, row[1].y, "pair sits on same row ({ctx})");
                assert_eq!(row[0].h, row[1].h, "pair shares height ({ctx})");
                assert!(row[0].x + row[0].w < row[1].x, "left col before right col ({ctx})");
            }
            for pair in cards.chunks(2).collect::<Vec<_>>().windows(2) {
                assert!(pair[0][0].y + pair[0][0].h < pair[1][0].y, "row gap preserved ({ctx})");
            }
        }
    }
}

#[test]
fn test_themes_category_filtering_and_one_click_apply_round_trip() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("themes-apply");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    assert_eq!(filtered_themes(ThemeFilter::All).len(), 10);
    assert_eq!(filtered_themes(ThemeFilter::Signature).len(), 3);
    assert_eq!(filtered_themes(ThemeFilter::CozyWarm).len(), 3);
    assert_eq!(filtered_themes(ThemeFilter::SoftPastel).len(), 2);
    assert_eq!(filtered_themes(ThemeFilter::Dark).len(), 6);
    assert_eq!(filtered_themes(ThemeFilter::Classic).len(), 2);

    let mut st = PersonalizeState::load();
    assert!(st.active_theme_id.is_none());

    let (w, h) = (sp(STUDIO_W_LPX, 2.0), sp(STUDIO_H_LPX, 2.0));
    for &filter in &ThemeFilter::ALL {
        assert_eq!(apply_setting_hit(&mut st, HitId::ThemeFilter(filter)), Some(false));
        assert_eq!(st.theme_filter, filter);
        let out = render_tab(&mut text, &st, w, h, 2.0, 0);
        let ctx = format!("filter {filter:?}");
        assert_no_overlap(&out.hits, w, h, &ctx);
        assert!(out.sb_thumb.is_none(), "no scrollbar ({ctx})");
        let card_hits: Vec<HitId> = out
            .hits
            .iter()
            .filter_map(|(id, _)| matches!(id, HitId::ThemeCard(_)).then_some(*id))
            .collect();
        let expected: Vec<HitId> = filtered_themes(filter)
            .into_iter()
            .map(|(i, _)| HitId::ThemeCard(i))
            .collect();
        assert_eq!(card_hits, expected, "{ctx}");
    }

    // Click Warm Cream while Cozy Warm filter is active -> applies full theme, updates tokens, preserves filter
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemeFilter(ThemeFilter::CozyWarm)), Some(false));
    let warm_idx = all_themes().iter().position(|p| p.id == "warm-cream").expect("warm-cream");
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemeCard(warm_idx)), Some(true));
    assert_eq!(st.theme_filter, ThemeFilter::CozyWarm, "category filter preserved on apply");
    assert_eq!(st.active_theme_id.as_deref(), Some("warm-cream"));
    assert_eq!(themes_gallery::active_theme_id().as_deref(), Some("warm-cream"));
    assert_eq!(st.apps_mode, ThemeMode::Light);
    assert_eq!(st.shell_mode, ThemeMode::Light);
    assert_eq!(st.accent, "#c85a32");
    assert_eq!(st.ui_style, UiStyle::Modern);
    assert_eq!(st.frames_corner_radius, 12);
    assert_eq!(st.wp_mode, "color");
    assert_eq!(st.wp_color, "#4a372d");
    let warm_tok = resolve_studio_tokens(&st);
    assert!(warm_tok.is_light);
    assert_eq!(warm_tok.canvas, (0xfa, 0xf5, 0xeb));
    assert_eq!(warm_tok.card, (0xff, 0xfd, 0xf8));

    // Click Amber Dusk -> switches to dark cozy theme with solid background and dark tokens
    let amber_idx = all_themes().iter().position(|p| p.id == "amber-dusk").expect("amber-dusk");
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemeCard(amber_idx)), Some(true));
    assert_eq!(st.active_theme_id.as_deref(), Some("amber-dusk"));
    assert_eq!(st.apps_mode, ThemeMode::Dark);
    assert_eq!(st.accent, "#f59e0b");
    assert_eq!(st.wp_mode, "color");
    assert_eq!(st.wp_color, "#2b1c14");
    let amber_tok = resolve_studio_tokens(&st);
    assert!(!amber_tok.is_light);
    assert_eq!(amber_tok.canvas, (0x1c, 0x17, 0x14));
    assert_eq!(amber_tok.card, (0x26, 0x20, 0x1b));

    // Click Classic Sharp -> sharp 90-degree corners, classic style, static wallpaper
    let classic_idx = all_themes().iter().position(|p| p.id == "classic-sharp").expect("classic-sharp");
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemeCard(classic_idx)), Some(true));
    assert_eq!(st.active_theme_id.as_deref(), Some("classic-sharp"));
    assert_eq!(st.ui_style, UiStyle::Classic);
    assert_eq!(st.frames_corner_radius, 0);
    assert_eq!(st.taskbar_style, "classic");
    assert_eq!(st.wp_mode, "picture");
    let fr = config::read(&sb.root.join("thanksos/frames/config.json"));
    assert_eq!(fr.get("corner_radius"), Some(&json!(0)));
}

#[test]
fn test_personalize_themes_preview_png_render() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("themes-preview");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = PersonalizeState::load();
    let obsidian = themes_gallery::find_theme("thanksos-obsidian").expect("thanksos-obsidian");
    st.apply_theme_preset(obsidian).unwrap();

    let scale = 2.0f32;
    let w = sp(STUDIO_W_LPX, scale) as u32;
    let h = sp(STUDIO_H_LPX, scale) as u32;
    let mut surf = ShmSurface::new_offscreen(w, h);
    let mut thumbs = HashMap::new();
    let out = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, scale, 0, 0, None, None);
    assert!(out.sb_thumb.is_none());
    assert_no_overlap(&out.hits, w as i32, h as i32, "themes preview 200%");
    assert!(surf.pixels().iter().any(|&b| b != 0), "rendered non-empty frame");

    if let Ok(path) = env::var("THANKSOS_PERSONALIZE_THEMES_PREVIEW_PNG") {
        if !path.is_empty() {
            save_offscreen_tab_png(&mut text, &st, scale, 0, Path::new(&path))
                .expect("write personalize themes preview png");
        }
    }
}

#[test]
fn test_personalize_colors_preview_png_render() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("colors-preview");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut st = PersonalizeState::load();
    st.apps_mode = ThemeMode::Dark;
    st.shell_mode = ThemeMode::Dark;
    st.accent = "#000000".into();
    st.wp_mode = "live".into();
    st.live_mode = "aurora-silk".into();
    st.live_color = "default".into();
    st.palette_target = PaletteTarget::Accent;
    st.frames_follow_accent = true;
    st.taskbar_accent_on = true;
    st.frames_corner_radius = 8;
    st.taskbar_alignment = "center".into();

    let scale = 2.0f32;
    let w = sp(STUDIO_W_LPX, scale) as u32;
    let h = sp(STUDIO_H_LPX, scale) as u32;
    let mut surf = ShmSurface::new_offscreen(w, h);
    let mut thumbs = HashMap::new();
    let out = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, scale, 0, 3, None, None);
    assert!(out.sb_thumb.is_none());
    assert_no_overlap(&out.hits, w as i32, h as i32, "colors preview 200%");
    assert!(surf.pixels().iter().any(|&b| b != 0), "rendered non-empty frame");

    if let Ok(path) = env::var("THANKSOS_PERSONALIZE_PREVIEW_PNG") {
        if !path.is_empty() {
            save_offscreen_tab_png(&mut text, &st, scale, 3, Path::new(&path))
                .expect("write personalize colors preview png");
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_personalize_i18n_renders_uk_and_de_cleanly_without_overflow() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("i18n-uk-de");
    let Some(mut text) = TextEngine::new(None) else {
        return; // no fonts on this machine: nothing to render with
    };

    // English baseline verification
    let _ = PersonalizeState::load();
    assert_eq!(i18n::active_locale(), "en");
    assert_eq!(i18n::t(MsgKey::Personalize), "Personalize");
    assert_eq!(
        (0..PERSONALIZE_TABS.len()).map(personalize_tab_label).collect::<Vec<_>>(),
        vec!["Themes", "Background", "Live Wallpapers", "Colors", "Layout & Style", "Desktop & Icons"]
    );
    assert_eq!(
        [wp_mode_label("picture"), wp_mode_label("color"), wp_mode_label("live")],
        ["Static Wallpaper", "Solid Color", "Live Wallpaper"]
    );
    assert_eq!(PaletteTarget::Accent.label(), "Accent color");

    let locale_cfg = sb.root.join("thanksos/locale.json");
    for (lang, expected_title, expected_close, expected_reset) in [
        ("uk", "Персоналізація", "Закрити", "Скинути"),
        ("de", "Personalisieren", "Schließen", "Zurücksetzen"),
    ] {
        // Simulate Settings switching the persisted locale file; PersonalizeState::load()
        // must call reload_active_locale() and reflect the new language immediately.
        i18n::save_locale_to(&locale_cfg, lang).expect("persist locale");
        let mut st = PersonalizeState::load();
        assert_eq!(i18n::active_locale(), lang);
        assert_eq!(i18n::t(MsgKey::Personalize), expected_title);
        assert_eq!(i18n::t(MsgKey::Close), expected_close);
        assert_eq!(i18n::t(MsgKey::Reset), expected_reset);
        assert_eq!(PaletteTarget::Accent.label(), i18n::t(MsgKey::AccentColor));
        assert_eq!(wp_mode_label("picture"), i18n::t(MsgKey::StaticWallpaper));
        assert_eq!(wp_mode_label("color"), i18n::t(MsgKey::SolidColor));
        assert_eq!(wp_mode_label("live"), i18n::t(MsgKey::LiveWallpaper));

        for scale in [1.0f32, 2.0] {
            let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
            let view_h = h - sp(FOOTER_LPX, scale);
            for wp_mode in ["picture", "color", "slideshow", "live"] {
                st.wp_mode = wp_mode.to_string();
                st.custom_mode_open = true;
                st.fps_custom_open = true;
                for mode in [ThemeMode::Dark, ThemeMode::Light] {
                    st.apps_mode = mode;
                    for tab in 0..PERSONALIZE_TAB_KEYS.len() {
                        let ctx = format!("locale={lang} tab={tab} {wp_mode} {mode:?} @ {scale}x");
                        let out = render_tab(&mut text, &st, w, h, scale, tab);
                        assert_no_overlap(&out.hits, w, h, &ctx);
                        if tab != 2 {
                            assert!(
                                out.content_h <= view_h,
                                "overflows by {}px ({ctx}); content_h={} view_h={view_h}",
                                out.content_h - view_h,
                                out.content_h
                            );
                            assert!(out.sb_thumb.is_none(), "no scrollbar at 840x620 ({ctx})");
                        }
                        let tab_count = out
                            .hits
                            .iter()
                            .filter(|(id, _)| matches!(id, HitId::Tab(_)))
                            .count();
                        assert_eq!(tab_count, PERSONALIZE_TAB_KEYS.len(), "all 6 tabs visible ({ctx})");
                    }
                }
            }
        }
    }
}

#[test]
fn test_save_current_as_custom_theme_roundtrip_and_delete() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("save-current-theme");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(1); // Dark
    st.pick_palette_color(Some("#ff2e63"));
    st.set_live_color("gold");
    st.set_corner_radius(12);
    st.set_ui_style(UiStyle::Modern);

    // Save Current snapshots exclusively into sandbox XDG_CONFIG_HOME/thanksos/themes/
    // without altering live desktop/theme config files on disk.
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemesSaveCurrent), Some(false));
    assert_eq!(st.user_themes.len(), 1);
    assert_eq!(st.user_themes[0].name, "My Custom Look");
    assert_eq!(st.user_themes[0].author, "User");
    assert_eq!(st.user_themes[0].id, "my-custom-look");
    assert!(st.active_theme_id.is_none());
    assert!(st.status_msg.contains("My Custom Look"));
    let theme_file = sb.root.join("thanksos/themes/my-custom-look.thanksos-theme.json");
    assert!(theme_file.is_file(), "saved theme file exists in sandboxed XDG_CONFIG_HOME");

    // Second Save Current never clobbers the first one
    st.pick_palette_color(Some("#14f195"));
    let second = st.save_current_as_custom().expect("second save current");
    assert_eq!(second.id, "my-custom-look-2");
    assert_eq!(st.user_themes.len(), 2);

    // Built-in cards have zero delete buttons; custom cards have dedicated delete buttons
    let (w, h) = (sp(STUDIO_W_LPX, 2.0), sp(STUDIO_H_LPX, 2.0));
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let mut thumbs = HashMap::new();
    let out = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, 2.0, 0, 0, None, None);
    assert_no_overlap(&out.hits, w, h, "themes with 2 saved custom cards");
    let del_hits: Vec<HitId> = out
        .hits
        .iter()
        .filter_map(|(id, _)| matches!(id, HitId::CustomThemeDelete(_)).then_some(*id))
        .collect();
    assert_eq!(del_hits.len(), st.user_themes.len(), "only custom cards expose delete buttons");

    // Switch away to built-in obsidian, then apply custom theme card back
    let obsidian = themes_gallery::find_theme("thanksos-obsidian").expect("thanksos-obsidian");
    st.apply_theme_preset(obsidian).unwrap();
    assert_eq!(st.active_theme_id.as_deref(), Some("thanksos-obsidian"));

    let first_idx = st
        .user_themes
        .iter()
        .position(|t| t.id == "my-custom-look")
        .expect("first saved theme");
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeCard(first_idx)), Some(true));
    assert_eq!(st.active_theme_id.as_deref(), Some("my-custom-look"));
    assert_eq!(st.accent, "#ff2e63");
    assert_eq!(st.wp_mode, "color");
    assert_eq!(st.live_color, "gold");

    // Deleting requires 2-click confirmation: first click arms "Delete?" (file stays),
    // second click removes only that custom theme from disk and state.
    let del_idx = st
        .user_themes
        .iter()
        .position(|t| t.id == "my-custom-look")
        .unwrap();
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeDelete(del_idx)), Some(false));
    assert!(st.is_delete_armed("my-custom-look"), "first click arms inline Delete?");
    assert!(theme_file.is_file(), "first click must NOT delete theme file yet");
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeDelete(del_idx)), Some(false));
    assert!(!theme_file.exists());
    assert!(st.active_theme_id.is_none());
    assert!(PersonalizeState::load().active_theme_id.is_none());
    assert_eq!(st.user_themes.len(), 1);
    assert_eq!(st.user_themes[0].id, "my-custom-look-2");
    assert_eq!(themes_gallery::all_themes().len(), 10);
}

#[test]
fn test_theme_creator_wcag_contrast_and_auto_fix_ink_and_export_import() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("theme-creator-wcag");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(1); // Start from dark look
    let mut cr = ThemeCreatorState::from_current(&st);
    cr.set_name("Neon Ocean 4K");
    assert_eq!(cr.theme.id, "neon-ocean-4k");

    // Collision against a built-in theme ID gets `-custom` suffix
    cr.set_name("THANKSOS Obsidian");
    assert_eq!(cr.theme.id, "thanksos-obsidian-custom");
    cr.set_name("Neon Ocean");
    assert_eq!(cr.theme.name, "Neon Ocean");

    // Deliberately pick a bright Canvas/Card against light text -> WCAG AA fails (< 4.5:1)
    assert!(cr.theme.dark_mode);
    cr.theme.text_fg = (0xf4, 0xf6, 0xfb);
    cr.theme.muted_fg = (0xc8, 0xd0, 0xdd);
    assert!(cr.set_slot_hex(CreatorColorSlot::Canvas, "#f4f6f9"));
    assert!(cr.set_slot_hex(CreatorColorSlot::Card, "#ffffff"));
    assert!(cr.min_primary_contrast() < 4.5, "bright surface + light ink fails WCAG AA");
    assert!(!cr.contrast_report().passes_aa);

    // Render failing overlay across 1.0x and 2.0x -> zero overlap
    for scale in [1.0f32, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut thumbs = HashMap::new();
        let out = render_personalize_frame_with_creator(
            &mut surf,
            &mut text,
            &st,
            &mut thumbs,
            scale,
            0,
            0,
            None,
            None,
            Some(&cr),
        );
        assert_no_overlap(&out.hits, w, h, &format!("creator fail @ {scale}x"));
        for required in [
            HitId::CreatorCancel,
            HitId::CreatorSaveApply,
            HitId::CreatorExport,
            HitId::CreatorAutoFixInk,
            HitId::CreatorNameField,
            HitId::CreatorHexField,
        ] {
            assert!(out.hits.iter().any(|(id, _)| *id == required), "{required:?} missing @ {scale}x");
        }
        assert!(
            !out.hits.iter().any(|(id, _)| matches!(id, HitId::ThemeCard(_) | HitId::ThemesSaveCurrent)),
            "modal overlay replaces background hits"
        );
    }

    // Click 1-click Auto-Fix Ink -> contrast rises above 4.5:1 & WCAG AA passes
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr, HitId::CreatorAutoFixInk),
        Some(CreatorAction::Redraw)
    );
    let fixed = cr.contrast_report();
    assert!(fixed.passes_aa, "Auto-Fix Ink restores WCAG AA: {fixed:?}");
    assert!(cr.min_primary_contrast() >= 4.5);

    // Inverse: Light mode with near-black canvas + dark ink -> Auto-Fix Ink picks readable light ink
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr, HitId::CreatorMode(1)),
        Some(CreatorAction::Redraw)
    );
    assert!(!cr.theme.dark_mode);
    cr.theme.text_fg = (0x12, 0x16, 0x1e);
    assert!(cr.set_slot_hex(CreatorColorSlot::Canvas, "#07090d"));
    assert!(cr.set_slot_hex(CreatorColorSlot::Card, "#0e1218"));
    assert!(!cr.contrast_report().passes_aa);
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr, HitId::CreatorAutoFixInk),
        Some(CreatorAction::Redraw)
    );
    assert!(cr.contrast_report().passes_aa);
    assert!(cr.min_primary_contrast() >= 4.5);

    // Configure Dark dark/sharp palette via UI hits + typed Accent Hex + Constellation live scene
    assert_eq!(apply_creator_hit(&mut st, &mut cr, HitId::CreatorMode(0)), Some(CreatorAction::Redraw));
    assert_eq!(apply_creator_hit(&mut st, &mut cr, HitId::CreatorCorners(1)), Some(CreatorAction::Redraw));
    assert!(!cr.theme.rounded_corners);
    assert_eq!(apply_creator_hit(&mut st, &mut cr, HitId::CreatorColorSlot(2)), Some(CreatorAction::Redraw));
    assert_eq!(apply_creator_hit(&mut st, &mut cr, HitId::CreatorHexField), Some(CreatorAction::Redraw));
    for _ in 0..7 {
        cr.backspace_hex();
    }
    for c in ['1', '4', 'f', '1', '9', '5'] {
        assert!(cr.push_hex_char(c));
    }
    assert_eq!(cr.theme.accent_hex, "#14f195");

    // Custom themes use a solid background colour; pick a solid swatch in the creator.
    assert_eq!(cr.theme.wallpaper_mode, "color");
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr, HitId::CreatorWpSolid(1)),
        Some(CreatorAction::Redraw)
    );
    assert_eq!(cr.theme.wallpaper_mode, "color");
    assert_eq!(cr.theme.wallpaper_color.as_deref(), Some("#0b1526"));
    {
        let (w, h) = (sp(STUDIO_W_LPX, 2.0), sp(STUDIO_H_LPX, 2.0));
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut thumbs = HashMap::new();
        let out = render_personalize_frame_with_creator(
            &mut surf,
            &mut text,
            &st,
            &mut thumbs,
            2.0,
            0,
            0,
            None,
            None,
            Some(&cr),
        );
        assert_no_overlap(&out.hits, w, h, "creator solid wallpaper @ 2.0x");
    }
    assert_eq!(apply_creator_hit(&mut st, &mut cr, HitId::CreatorAutoFixInk), Some(CreatorAction::Redraw));
    assert!(cr.contrast_report().passes_aa);

    // Save & Apply
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr, HitId::CreatorSaveApply),
        Some(CreatorAction::SavedAndApplied)
    );
    assert_eq!(st.active_theme_id.as_deref(), Some("neon-ocean"));
    assert_eq!(st.accent, "#14f195");
    assert_eq!(st.wp_mode, "color");
    assert_eq!(st.wp_color, "#0b1526");
    assert_eq!(st.frames_corner_radius, 0);

    // Export to file -> delete saved copy -> Import .thanksos-theme.json -> re-applied and restored
    let export_path = sb.root.join("exported-neon-ocean.thanksos-theme.json");
    cr.export_to_path(&export_path).expect("export theme json");
    assert!(export_path.is_file());

    let idx = st.user_themes.iter().position(|t| t.id == "neon-ocean").unwrap();
    st.delete_custom_theme(idx).unwrap();
    assert!(st.user_themes.is_empty());

    let imported = st.import_and_apply_theme_file(&export_path).expect("import & apply theme");
    assert_eq!(imported.id, "neon-ocean");
    assert_eq!(st.user_themes.len(), 1);
    assert_eq!(st.active_theme_id.as_deref(), Some("neon-ocean"));
    assert_eq!(st.wp_mode, "color");
    assert_eq!(st.wp_color, "#0b1526");
}

#[test]
fn test_themes_gallery_with_custom_cards_zero_overlap_and_custom_filter() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("themes-custom-layout");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(1);
    st.pick_palette_color(Some("#38bdf8"));
    st.save_current_as_custom().unwrap();
    st.pick_palette_color(Some("#f59e0b"));
    st.save_current_as_custom().unwrap();
    assert_eq!(st.user_themes.len(), 2);

    for scale in [1.0f32, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        // Custom filter fits cleanly at 840x620 with zero scroll, zero overlap, and delete buttons only on custom cards
        st.theme_filter = ThemeFilter::Custom;
        let out_custom = render_tab(&mut text, &st, w, h, scale, 0);
        let ctx = format!("custom filter @ {scale}x");
        assert!(out_custom.sb_thumb.is_none(), "custom filter has no scrollbar ({ctx})");
        assert_no_overlap(&out_custom.hits, w, h, &ctx);
        assert!(
            !out_custom.hits.iter().any(|(id, _)| matches!(id, HitId::ThemeCard(_))),
            "no built-in card under Custom filter ({ctx})"
        );
        for ci in 0..2 {
            let card_r = out_custom
                .hits
                .iter()
                .find(|(id, _)| *id == HitId::CustomThemeCard(ci))
                .map(|(_, r)| *r)
                .unwrap();
            let del_r = out_custom
                .hits
                .iter()
                .find(|(id, _)| *id == HitId::CustomThemeDelete(ci))
                .map(|(_, r)| *r)
                .unwrap();
            assert!(card_r.x + card_r.w <= del_r.x, "card and delete rects strictly disjoint ({ctx})");
        }

        // All filter with custom themes present + scroll to bottom: zero overlap everywhere
        st.theme_filter = ThemeFilter::All;
        let out_all = render_tab(&mut text, &st, w, h, scale, 0);
        assert_no_overlap(&out_all.hits, w, h, &format!("all top @ {scale}x"));
        let view_h = h - sp(FOOTER_LPX, scale);
        let scroll = (out_all.content_h - view_h).max(0);
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut thumbs = HashMap::new();
        let out_bot = render_personalize_frame(&mut surf, &mut text, &st, &mut thumbs, scale, scroll, 0, None, None);
        assert_no_overlap(&out_bot.hits, w, h, &format!("all bottom @ {scale}x"));
    }
}

#[test]
fn test_theme_mini_preview_3x3_logo_has_strict_90_degree_corners() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("logo-sharp-90");
    let tok = ModernTokens::for_palette(thanksos_common_rs::modern_ui::ModernPaletteId::TitaniumNeon, false, "#38bdf8");
    let scale = 2.0f32;
    let r = Rect::new(20, 20, 140, 120);

    for rounded in [false, true] {
        let mut ct = CustomTheme::capture_current("Sharp Logo Test", "User");
        ct.rounded_corners = rounded;
        ct.preview_swatches = [(0x06, 0x07, 0x09), (0x12, 0x15, 0x1c), (0x1a, 0x1f, 0x29), (0x38, 0xbd, 0xf8)];
        ct.taskbar_tint_hex = Some("#0c1018".to_string());
        let spec = ThemeCardSpec::from_custom(&ct);

        let mut surf = ShmSurface::new_offscreen(180, 160);
        surf.clear(tok.card);
        draw_theme_mini_preview_spec(&mut surf, &spec, r, false, scale, &tok);

        // Mirror the exact 3x3 logo cell geometry from `draw_theme_mini_preview_spec`
        let tb_h = (r.h * 23 / 100).clamp(sp(11, scale), sp(15, scale)).min(r.h / 2);
        let tb_y = r.y + r.h - tb_h;
        let sq = ((tb_h - sp(4, scale)).max(5) / 4).clamp(1, sp(2, scale).max(2));
        let sq_gap = if sq >= 3 { sp(1, scale).max(1) } else { 1 };
        let logo_sz = sq * 3 + sq_gap * 2;
        let tile_sz = (logo_sz + sp(1, scale)).min((tb_h - sp(3, scale)).max(logo_sz));
        let item_gap = sp(4, scale);
        let group_w = logo_sz + item_gap + 2 * tile_sz + item_gap;
        let gx = r.x + ((r.w - group_w) / 2).max(sp(4, scale));
        let ly = tb_y + (tb_h - logo_sz) / 2;

        let px = |x: i32, y: i32| -> (u8, u8, u8) {
            let o = ((y as u32 * surf.width() + x as u32) * 4) as usize;
            let p = surf.pixels();
            (p[o + 2], p[o + 1], p[o])
        };

        assert!(sq >= 3, "logo tiles large enough to inspect corners");
        for row in 0..3 {
            for col_i in 0..3 {
                let expected = if row == 1 && col_i == 1 {
                    THANKSOS_LOGO_YELLOW
                } else {
                    THANKSOS_LOGO_BLUE
                };
                let sx = gx + col_i * (sq + sq_gap);
                let sy = ly + row * (sq + sq_gap);
                // All 4 exact 90-degree outer corners of every 3x3 square must be solid, un-rounded
                for (cx, cy) in [
                    (sx, sy),
                    (sx + sq - 1, sy),
                    (sx, sy + sq - 1),
                    (sx + sq - 1, sy + sq - 1),
                ] {
                    assert_eq!(px(cx, cy), expected, "rounded={rounded} cell ({row},{col_i}) corner ({cx},{cy})");
                }
            }
        }
    }
}

#[test]
fn test_window_frames_reset_writes_null_and_preview_matches_theme_default() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("frames-reset-null");
    let fpath = sb.root.join("thanksos/frames/config.json");

    let mut st = PersonalizeState::load();
    st.set_ui_style(UiStyle::Classic);
    st.set_color_mode(0); // Light
    st.set_palette_target(PaletteTarget::Frames);

    // 1. Pick custom Red -> frames/config.json stores "#e81123", preview shows Red.
    st.pick_palette_color(Some("#e81123"));
    assert_eq!(st.target_bar_color(PaletteTarget::Frames), (0xe8, 0x11, 0x23));
    assert!(st.can_reset_target());
    let fcfg = config::read(&fpath);
    assert_eq!(fcfg.get("title_active"), Some(&json!("#e81123")));
    assert_eq!(fcfg.get("title_follow_accent"), Some(&json!(false)));

    // 2. Follow accent -> preview follows accent.
    st.accent = thanksos_common_rs::theme::DEFAULT_ACCENT.into();
    st.pick_palette_color(Some("follow"));
    assert_eq!(
        st.target_bar_color(PaletteTarget::Frames),
        thanksos_common_rs::theme::DEFAULT_ACCENT_RGB
    );
    assert!(st.frames_follow_accent);
    assert!(st.can_reset_target());

    // 3. Reset -> writes null (NOT "#000000"), restores Light theme default (#ffffff)!
    st.pick_palette_color(None);
    let fcfg = config::read(&fpath);
    assert_eq!(fcfg.get("title_active"), Some(&Value::Null));
    assert_eq!(fcfg.get("title_follow_accent"), Some(&json!(false)));
    assert!(!st.can_reset_target());
    assert_eq!(st.frames_title_active, "#ffffff");
    assert_eq!(st.target_bar_color(PaletteTarget::Frames), (0xff, 0xff, 0xff));

    // 4. Switch to Dark Classic -> preview tracks Dark default (#000000).
    st.set_color_mode(1);
    assert_eq!(st.frames_title_active, "#000000");
    assert_eq!(st.target_bar_color(PaletteTarget::Frames), (0x00, 0x00, 0x00));

    // 5. Switch to Modern Dark (Carbon Pitch) -> preview tracks Modern default (#111114).
    st.set_ui_style(UiStyle::Modern);
    assert_eq!(st.frames_title_active, "#111114");
    assert_eq!(st.target_bar_color(PaletteTarget::Frames), (0x11, 0x11, 0x14));

    // Reloading from disk with `title_active: null` preserves Modern default cleanly.
    let reloaded = PersonalizeState::load();
    assert_eq!(reloaded.frames_title_custom, None);
    assert_eq!(reloaded.target_bar_color(PaletteTarget::Frames), (0x11, 0x11, 0x14));
}

#[test]
fn test_screensaver_card_wait_time_and_scene_persistence() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("screensaver-persist");
    let dpath = sb.root.join("thanksos/desktop/config.json");

    let mut st = PersonalizeState::load();
    assert_eq!(st.screensaver_minutes, 0);
    assert_eq!(st.screensaver_scene, "same");

    for (idx, &(mins, _)) in SCREENSAVER_MINUTES.iter().enumerate() {
        assert_eq!(apply_setting_hit(&mut st, HitId::ScreensaverMinutes(idx)), Some(true));
        assert_eq!(st.screensaver_minutes, mins);
        let cfg = config::read(&dpath);
        assert_eq!(config::get_in(&cfg, "screensaver.minutes"), Some(&json!(mins)));
        assert_eq!(PersonalizeState::load().screensaver_minutes, mins);
    }

    for &(scene, _) in &SCREENSAVER_SCENES {
        st.set_screensaver_scene(scene);
        assert_eq!(st.screensaver_scene, scene);
        let cfg = config::read(&dpath);
        assert_eq!(config::get_in(&cfg, "screensaver.scene"), Some(&json!(scene)));
        assert_eq!(PersonalizeState::load().screensaver_scene, scene);
    }
    // Preview hit is handled cleanly (no-op in sandboxed test mode).
    assert_eq!(apply_setting_hit(&mut st, HitId::ScreensaverPreview), Some(false));
}

#[test]
fn test_taskbar_and_light_dark_edits_clear_theme_preset_overrides() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("clear-tb-preset-overrides");
    let tb_path = sb.root.join("thanksos/taskbar/config.json");
    let th_path = theme::theme_file();

    let seed_preset = || {
        let _ = write_dotted_batch(
            &tb_path,
            &[
                ("colors.background", json!("#120b1c")),
                ("colors.text", json!("#f6f2ff")),
            ],
        );
        let mut obj = Map::new();
        obj.insert("taskbar_bg".into(), json!("#120b1c"));
        let _ = config::merge_write(&th_path, &obj, &[], true);
    };
    let assert_cleared = |label: &str| {
        let tb = config::read(&tb_path);
        let th = config::read(&th_path);
        assert!(
            config::get_in(&tb, "colors.background").is_none(),
            "{label}: colors.background must be cleared"
        );
        assert!(
            config::get_in(&tb, "colors.text").is_none(),
            "{label}: colors.text must be cleared"
        );
        assert!(
            th.get("taskbar_bg").is_none(),
            "{label}: shell/theme.json taskbar_bg must be cleared"
        );
    };

    let mut st = PersonalizeState::load();
    st.set_palette_target(PaletteTarget::Taskbar);

    seed_preset();
    st.pick_palette_color(Some("#000000"));
    assert_cleared("Taskbar custom color");

    seed_preset();
    st.pick_palette_color(Some("follow"));
    assert_cleared("Taskbar follow accent");

    seed_preset();
    st.pick_palette_color(None);
    assert_cleared("Taskbar reset");

    seed_preset();
    st.set_accent_on_bars(true);
    assert_cleared("Accent on bars toggle");

    seed_preset();
    st.set_color_mode(0); // Light
    assert_cleared("Switch to Light mode");

    seed_preset();
    st.set_color_mode(1); // Dark
    assert_cleared("Switch to Dark mode");

    seed_preset();
    st.set_shell_mode(ThemeMode::Light);
    assert_cleared("Switch shell mode");

    seed_preset();
    st.set_apps_mode(ThemeMode::Dark);
    assert_cleared("Switch apps mode");
}

#[ignore = "locale pack cut"]
#[test]
fn test_ukrainian_custom_theme_slug_deduplication_and_edit_in_place() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("uk-slug-dedup");

    let mut st = PersonalizeState::load();
    st.set_color_mode(1);

    // 1. Create "Нічний Київ"
    let mut cr1 = ThemeCreatorState::from_current(&st);
    cr1.set_name("Нічний Київ");
    assert_eq!(cr1.theme.id, "nichnyi-kyiv");
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr1, HitId::CreatorSaveApply),
        Some(CreatorAction::SavedAndApplied)
    );
    assert_eq!(st.user_themes.len(), 1);
    assert_eq!(st.user_themes[0].id, "nichnyi-kyiv");

    // 2. Create "Теплий Львів" — distinct Ukrainian slug, never overwrites "Нічний Київ"
    let mut cr2 = ThemeCreatorState::from_current(&st);
    cr2.set_name("Теплий Львів");
    assert_eq!(cr2.theme.id, "teplyi-lviv");
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr2, HitId::CreatorSaveApply),
        Some(CreatorAction::SavedAndApplied)
    );
    assert_eq!(st.user_themes.len(), 2);
    assert!(st.user_themes.iter().any(|t| t.id == "nichnyi-kyiv"));
    assert!(st.user_themes.iter().any(|t| t.id == "teplyi-lviv"));

    // 3. Create a SECOND "Нічний Київ" — automatically gets `-2` suffix instead of overwriting
    let mut cr3 = ThemeCreatorState::from_current(&st);
    cr3.set_name("Нічний Київ");
    assert_eq!(cr3.theme.id, "nichnyi-kyiv-2");
    assert_eq!(
        apply_creator_hit(&mut st, &mut cr3, HitId::CreatorSaveApply),
        Some(CreatorAction::SavedAndApplied)
    );
    assert_eq!(st.user_themes.len(), 3);
    assert!(st.user_themes.iter().any(|t| t.id == "nichnyi-kyiv"));
    assert!(st.user_themes.iter().any(|t| t.id == "nichnyi-kyiv-2"));

    // 4. Editing existing "Нічний Київ" in place via ThemeCreatorState::from_custom preserves its id
    let existing = st
        .user_themes
        .iter()
        .find(|t| t.id == "nichnyi-kyiv")
        .unwrap()
        .clone();
    let mut edit_cr = ThemeCreatorState::from_custom(&existing, &st);
    assert_eq!(edit_cr.editing_id.as_deref(), Some("nichnyi-kyiv"));
    assert_eq!(edit_cr.theme.id, "nichnyi-kyiv");
    assert!(edit_cr.set_slot_hex(CreatorColorSlot::Accent, "#14f195"));
    assert_eq!(
        apply_creator_hit(&mut st, &mut edit_cr, HitId::CreatorSaveApply),
        Some(CreatorAction::SavedAndApplied)
    );
    assert_eq!(st.user_themes.len(), 3, "editing in place must not duplicate theme");
    let updated = st
        .user_themes
        .iter()
        .find(|t| t.id == "nichnyi-kyiv")
        .unwrap();
    assert_eq!(updated.accent_hex, "#14f195");
}

#[test]
fn test_classic_sharp_sets_all_studio_radii_to_zero() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("classic-sharp-radii");

    let mut st = PersonalizeState::load();
    // Modern with rounded corners -> non-zero Code C radii
    st.set_ui_style(UiStyle::Modern);
    st.set_corner_radius(12);
    let mod_tok = resolve_studio_tokens(&st);
    assert!(mod_tok.r_card > 0);
    assert!(mod_tok.r_tile > 0);
    assert!(mod_tok.r_input > 0);
    assert!(mod_tok.r_pill > 0);

    // Classic UI style -> strict 0px sharp corners
    st.set_ui_style(UiStyle::Classic);
    let cls_tok = resolve_studio_tokens(&st);
    assert_eq!((cls_tok.r_window, cls_tok.r_card, cls_tok.r_tile, cls_tok.r_input, cls_tok.r_pill), (0, 0, 0, 0, 0));
    assert_eq!(tok_radius(&cls_tok, 8, 120, 40, 2.0), 0);

    // Classic Sharp curated preset (or corner_radius == 0 in Modern) -> strict 0px sharp corners
    let sharp = themes_gallery::find_theme("classic-sharp").expect("classic-sharp");
    st.apply_theme_preset(sharp).unwrap();
    let sharp_tok = resolve_studio_tokens(&st);
    assert_eq!(
        (sharp_tok.r_window, sharp_tok.r_card, sharp_tok.r_tile, sharp_tok.r_input, sharp_tok.r_pill),
        (0, 0, 0, 0, 0)
    );

    st.set_ui_style(UiStyle::Modern);
    st.set_corner_radius(0);
    let zero_corner_tok = resolve_studio_tokens(&st);
    assert_eq!(
        (zero_corner_tok.r_card, zero_corner_tok.r_tile, zero_corner_tok.r_input, zero_corner_tok.r_pill),
        (0, 0, 0, 0)
    );
}

#[test]
fn test_two_click_custom_delete_guard_and_edit_export_layout() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = SandboxEnv::new("two-click-delete-guard");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(1);
    let saved = st.save_current_as_custom().unwrap();
    let file = sb.root.join(format!("thanksos/themes/{}.thanksos-theme.json", saved.id));
    assert!(file.is_file());

    // Click 1 arms Delete? without deleting the file
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeDelete(0)), Some(false));
    assert!(st.is_delete_armed(&saved.id));
    assert!(file.is_file());

    // Render with armed "Delete?" + Edit + Export buttons -> zero overlap
    for scale in [1.0f32, 2.0] {
        let (w, h) = (sp(STUDIO_W_LPX, scale), sp(STUDIO_H_LPX, scale));
        let out = render_tab(&mut text, &st, w, h, scale, 0);
        assert_no_overlap(&out.hits, w, h, &format!("armed delete @ {scale}x"));
        assert!(out.hits.iter().any(|(id, _)| *id == HitId::CustomThemeEdit(0)));
        assert!(out.hits.iter().any(|(id, _)| *id == HitId::CustomThemeExport(0)));
        assert!(out.hits.iter().any(|(id, _)| *id == HitId::CustomThemeDelete(0)));
    }

    // Clicking away (e.g., changing filter) disarms Delete? without deleting
    assert_eq!(apply_setting_hit(&mut st, HitId::ThemeFilter(ThemeFilter::All)), Some(false));
    assert!(!st.is_delete_armed(&saved.id));
    assert!(file.is_file());

    // Re-arm and confirm with second click -> deletes file
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeDelete(0)), Some(false));
    assert!(st.is_delete_armed(&saved.id));
    assert_eq!(apply_setting_hit(&mut st, HitId::CustomThemeDelete(0)), Some(false));
    assert!(!file.exists());
    assert!(st.user_themes.is_empty());
}

#[test]
fn test_session_revert_snapshot_and_clear_stale_active_badge() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("revert-snapshot");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(1);
    st.pick_palette_color(Some("#38bdf8"));
    st.set_ui_style(UiStyle::Modern);
    st.set_corner_radius(12);

    // Capture initial session snapshot (like opening Personalize)
    st.capture_session_snapshot();
    assert!(!st.can_revert());

    // Apply Warm Cream preset -> session becomes dirty, Revert button appears in footer
    let warm = themes_gallery::find_theme("warm-cream").expect("warm-cream");
    st.apply_theme_preset(warm).unwrap();
    assert!(st.can_revert());
    assert_eq!(st.active_theme_id.as_deref(), Some("warm-cream"));
    assert_eq!(st.apps_mode, ThemeMode::Light);

    let (w, h) = (sp(STUDIO_W_LPX, 2.0), sp(STUDIO_H_LPX, 2.0));
    let out_dirty = render_tab(&mut text, &st, w, h, 2.0, 0);
    assert_no_overlap(&out_dirty.hits, w, h, "footer with Revert button");
    assert!(out_dirty.hits.iter().any(|(id, _)| *id == HitId::RevertBtn));

    // Manually modifying a theme-owned setting clears the stale Active badge in state & on disk
    st.pick_palette_color(Some("#e81123"));
    assert!(st.active_theme_id.is_none(), "manual accent edit clears stale active_theme_id");
    assert!(
        themes_gallery::active_theme_id().is_none(),
        "manual accent edit clears active_preset on disk"
    );

    // 1-click Revert restores exact initial appearance and hides Revert button
    assert!(st.revert_session().unwrap());
    assert!(!st.can_revert());
    assert_eq!(st.apps_mode, ThemeMode::Dark);
    assert_eq!(st.accent, "#38bdf8");
    assert_eq!(st.ui_style, UiStyle::Modern);
    assert_eq!(st.frames_corner_radius, 12);
    assert_eq!(st.wp_mode, "color");
    assert!(st.active_theme_id.is_none());

    let reloaded = PersonalizeState::load();
    assert_eq!(reloaded.apps_mode, ThemeMode::Dark);
    assert_eq!(reloaded.accent, "#38bdf8");
}

#[test]
fn test_narrow_creator_scrolls_to_wcag_and_footer_never_overlaps() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = SandboxEnv::new("narrow-creator-scroll");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };

    let mut st = PersonalizeState::load();
    st.set_color_mode(0); // Also verify Light AA contrast tokens
    let light_tok = resolve_studio_tokens(&st);
    assert!(
        theme::contrast_ratio_rgb(light_tok.success, light_tok.card) >= 4.5,
        "tok.success must meet >= 4.5:1 on light card"
    );
    assert!(
        theme::contrast_ratio_rgb(light_tok.danger, light_tok.card) >= 4.5,
        "tok.danger must meet >= 4.5:1 on light card"
    );

    // Verify MoreColorSettings moved to Tab 3 (Colors) and removed from Tab 4 (Layout & Style)
    let (w_def, h_def) = (sp(STUDIO_W_LPX, 1.0), sp(STUDIO_H_LPX, 1.0));
    let tab3 = render_tab(&mut text, &st, w_def, h_def, 1.0, 3);
    let tab4 = render_tab(&mut text, &st, w_def, h_def, 1.0, 4);
    assert!(tab3.hits.iter().any(|(id, _)| *id == HitId::MoreColorSettings));
    assert!(!tab4.hits.iter().any(|(id, _)| *id == HitId::MoreColorSettings));

    // Narrow 560x460 Creator overlay: scrollbar appears, footer buttons never overlap,
    // and scrolling to bottom brings Auto-Fix Ink cleanly into clickable view.
    let mut cr = ThemeCreatorState::from_current(&st);
    let (nw, nh) = (sp(STUDIO_MIN_W_LPX, 1.0), sp(STUDIO_MIN_H_LPX, 1.0));
    let mut surf = ShmSurface::new_offscreen(nw as u32, nh as u32);
    let mut thumbs = HashMap::new();
    let top_out = render_personalize_frame_with_creator(
        &mut surf,
        &mut text,
        &st,
        &mut thumbs,
        1.0,
        0,
        0,
        None,
        None,
        Some(&cr),
    );
    assert_no_overlap(&top_out.hits, nw, nh, "narrow creator top");
    assert!(top_out.sb_thumb.is_some(), "narrow creator exposes scrollbar");
    assert!(top_out.content_h > top_out.scroll_view_h);

    let exp_r = top_out.hits.iter().rev().find(|(id, _)| *id == HitId::CreatorExport).unwrap().1;
    let sav_r = top_out.hits.iter().rev().find(|(id, _)| *id == HitId::CreatorSaveApply).unwrap().1;
    let can_r = top_out
        .hits
        .iter()
        .rev()
        .find(|(id, r)| *id == HitId::CreatorCancel && r.y == sav_r.y)
        .unwrap()
        .1;
    assert!(exp_r.x + exp_r.w < can_r.x, "Export must not overlap Cancel");
    assert!(can_r.x + can_r.w < sav_r.x, "Cancel must not overlap Save & Apply");

    cr.scroll_y = (top_out.content_h - top_out.scroll_view_h).max(0);
    let bot_out = render_personalize_frame_with_creator(
        &mut surf,
        &mut text,
        &st,
        &mut thumbs,
        1.0,
        0,
        0,
        None,
        None,
        Some(&cr),
    );
    assert_no_overlap(&bot_out.hits, nw, nh, "narrow creator bottom");
    assert!(
        bot_out.hits.iter().any(|(id, _)| *id == HitId::CreatorAutoFixInk),
        "scrolling narrow creator exposes Auto-Fix Ink button"
    );
}

#[test]
fn test_personalize_text_field_mouse_drag_multi_click_and_shortcuts() {
    let mut s = String::from("Cobalt Glow Theme");
    let mut cur = TextFieldCursor::at_end(&s);
    let t0 = std::time::Instant::now();

    // Single click places caret & arms drag, then drag selects "Glow"
    cur.click_at(&s, 7, false, t0);
    assert_eq!((cur.sel_anchor, cur.cursor, cur.dragging), (7, 7, true));
    cur.drag_to(&s, 11);
    assert_eq!(cur.selected_text(&s), "Glow");
    cur.dragging = false;

    // Shift+click extends selection to end of "Theme"
    cur.click_at(&s, 17, true, t0 + Duration::from_millis(500));
    assert_eq!(cur.selected_text(&s), "Glow Theme");

    // Double-click selects word "Glow", triple-click selects all
    let t1 = t0 + Duration::from_millis(1000);
    cur.click_at(&s, 8, false, t1);
    cur.click_at(&s, 8, false, t1 + Duration::from_millis(100));
    assert_eq!(cur.selected_text(&s), "Glow");
    assert!(!cur.dragging);
    cur.click_at(&s, 8, false, t1 + Duration::from_millis(200));
    assert_eq!(cur.sel_range(&s), (0, s.len()));
    assert!(!cur.dragging);

    // Ctrl+Left/Right word navigation + Shift+Home/End + Cut + Insert
    cur.move_end(&s, false);
    cur.move_left(&s, true, false); // before "Theme"
    assert_eq!(cur.cursor, 12);
    cur.move_right(&s, true, true); // select "Theme"
    assert_eq!(cur.cut_selected(&mut s, 0).as_deref(), Some("Theme"));
    assert_eq!(s, "Cobalt Glow ");
    assert!(cur.insert_filtered(&mut s, "Studio", 40, Some));
    assert_eq!(s, "Cobalt Glow Studio");

    // Theme Creator Name + Hex selection replacement
    let sb = SandboxEnv::new("personalize-text-edit");
    let _ = &sb;
    let mut st = PersonalizeState::load();
    let mut cr = ThemeCreatorState::from_current(&st);
    cr.focus_name();
    cr.name_sel.select_all(&cr.theme.name);
    assert!(cr.insert_name_str("Midnight Aurora"));
    assert_eq!(cr.theme.name, "Midnight Aurora");
    cr.focus_hex();
    cr.hex_sel.select_all(&cr.hex_buf);
    assert!(cr.insert_hex_str("#1a2b3c"));
    assert_eq!(cr.hex_buf, "#1a2b3c");

    // Custom FPS field selection + paste + replacement
    st.choose_preset_live_fps(60);
    st.open_custom_live_fps();
    let buf_ref = st.fps_edit.clone().unwrap();
    st.fps_sel.select_all(&buf_ref);
    assert!(st.fps_edit_paste("165"));
    assert_eq!(st.fps_edit.as_deref(), Some("165"));
    assert!(st.commit_fps_edit());
    assert_eq!(st.live_fps, 165);
}
