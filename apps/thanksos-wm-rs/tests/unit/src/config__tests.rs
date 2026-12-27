// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

fn map(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn defaults_are_the_documented_ones() {
    let c = WmConfig::default();
    assert_eq!(c.focus_mode, FocusMode::Click);
    assert_eq!(c.titlebar_height, 31);
    assert_eq!(c.workspaces, 4);
    assert!(c.selective_composite_classes.is_empty(), "no built-in application names");
    assert_eq!(c.composite_backend, Choice::Auto);
    assert!(c.selective_composite_auto && c.edge_snap && c.window_memory && c.alt_drag);
    assert_eq!(c.edge_magnet_px, 12);
}

#[test]
fn stored_values_win_and_bad_ones_fall_back() {
    let c = WmConfig::from_map(&map(json!({
        "focus_mode": "sloppy", "titlebar_height": 40, "workspaces": 999,
        "selective_composite_classes": ["demo"],
    })));
    assert_eq!(c.focus_mode, FocusMode::Sloppy);
    assert_eq!(c.titlebar_height, 40);
    assert_eq!(c.workspaces, 4);
    assert!(c.wants_composite("DEMO", "x"));
    assert!(c.wants_composite("x", "Demo"));
    assert!(!c.wants_composite("x", "demo2"));
}

#[test]
fn the_composite_backend_is_one_of_four_words() {
    let of = |v: &str| WmConfig::from_map(&map(json!({"selective_composite_backend": v}))).composite_backend;
    let words = ["auto", "glx", "copy", "present", "vulkan"];
    assert_eq!(words.map(of), [Choice::Auto, Choice::Glx, Choice::Copy, Choice::Present, Choice::Auto]);
}

#[test]
fn auto_copies_the_listed_launcher_on_the_vendor_driver_only() {
    let auto = WmConfig::default();
    let class = COPY_ON_VENDOR_DRIVER_CLASSES[0];
    let instance = class.to_lowercase();
    assert!(auto.prefers_copy(&instance, class, true));
    assert!(auto.prefers_copy("x", &class.to_uppercase(), true));
    assert!(!auto.prefers_copy(&instance, class, false), "other drivers keep present");
    assert!(!auto.prefers_copy("other-app", "Other-app", true), "other windows keep present");
    for word in ["glx", "copy", "present"] {
        let c = WmConfig::from_map(&map(json!({"selective_composite_backend": word})));
        assert!(!c.prefers_copy(&instance, class, true), "{word} is the user's choice");
    }
}

#[test]
fn the_vendor_gpu_driver_is_found_under_a_root() {
    let root = std::env::temp_dir().join(format!("thanksos-wm-vendor-gpu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    assert!(!vendor_gpu_driver_loaded(&root));
    let proc_dir = root.join("proc/driver").join(VENDOR_GPU_MODULE);
    std::fs::create_dir_all(&proc_dir).unwrap();
    std::fs::write(proc_dir.join("version"), "driver version: test\n").unwrap();
    assert!(vendor_gpu_driver_loaded(&root));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sys/module").join(VENDOR_GPU_MODULE)).unwrap();
    assert!(vendor_gpu_driver_loaded(&root), "a loaded module alone counts too");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn frame_look_defaults_and_frames_config_wins() {
    assert_eq!(FrameLook::from_maps(&[]), FrameLook::default());
    let d = FrameLook::default();
    assert_eq!((d.corner_radius, d.button_side, d.title_align, d.show_icon), (0, ButtonSide::Right, TitleAlign::Left, true));
    // frames/config.json, frames/settings.json, wm/config.json
    let maps = [
        map(json!({"button_side": "left", "corner_radius": 8})),
        map(json!({"button_side": "right", "corner_radius": 12, "accent_border": true})),
        map(json!({"corner_radius": 4, "show_app_icon": false})),
    ];
    let l = FrameLook::from_maps(&maps);
    assert_eq!(l.corner_radius, 8);
    assert_eq!(l.button_side, ButtonSide::Left);
    assert_eq!(l.title_align, TitleAlign::Center, "left buttons centre the title unless it is set");
    assert!(l.accent_surfaces, "keys missing in the first file come from the next");
    assert!(!l.show_icon);
}

#[test]
fn frame_look_rejects_bad_values_and_clamps_the_radius() {
    let of = |v: Value| FrameLook::from_maps(&[map(v)]);
    assert_eq!(of(json!({"corner_radius": 99})).corner_radius, 24);
    assert_eq!(of(json!({"corner_radius": -3})).corner_radius, 0);
    assert_eq!(of(json!({"corner_radius": "12"})).corner_radius, 12);
    assert_eq!(of(json!({"corner_radius": 7.6})).corner_radius, 8);
    assert_eq!(of(json!({"corner_radius": 23.6})).corner_radius_milli, 23_600);
    assert_eq!(of(json!({"corner_radius": "round"})).corner_radius, 0);
    assert_eq!(of(json!({"button_side": "LEFT"})).button_side, ButtonSide::Left);
    assert_eq!(of(json!({"button_side": "top"})).button_side, ButtonSide::Right);
    assert_eq!(of(json!({"button_side": "left", "title_alignment": "left"})).title_align, TitleAlign::Left);
    assert!(of(json!({"accent_border": "on"})).accent_surfaces);
    // A bad value in the first file falls through to the next one.
    let l = FrameLook::from_maps(&[map(json!({"corner_radius": "x"})), map(json!({"corner_radius": 4}))]);
    assert_eq!(l.corner_radius, 4);
}

#[test]
fn button_style_is_classic_unless_set_and_follows_the_file_order() {
    let of = |maps: &[Map<String, Value>]| FrameLook::from_maps(maps).button_style;
    assert_eq!(of(&[]), ButtonStyle::Classic, "unset stays classic");
    assert_eq!(of(&[map(json!({"button_style": "modern"}))]), ButtonStyle::Modern);
    assert_eq!(of(&[map(json!({"button_style": " DOTS "}))]), ButtonStyle::Dots);
    assert_eq!(of(&[map(json!({"button_style": "bubbles"}))]), ButtonStyle::Classic);
    assert_eq!(of(&[map(json!({"button_style": 3}))]), ButtonStyle::Classic);
    // frames/config.json beats frames/settings.json beats wm/config.json; bad values fall through.
    let maps = [map(json!({"button_style": "x"})), map(json!({"button_style": "dots"})), map(json!({"button_style": "modern"}))];
    assert_eq!(of(&maps), ButtonStyle::Dots);
    assert_eq!(of(&[map(json!({})), map(json!({})), map(json!({"button_style": "modern"}))]), ButtonStyle::Modern);
    for st in [ButtonStyle::Classic, ButtonStyle::Modern, ButtonStyle::Dots] {
        assert_eq!(ButtonStyle::parse(st.as_str()), Some(st));
    }
}

#[test]
fn window_physics_defaults_to_off_and_follows_the_file_order() {
    let of = |maps: &[Map<String, Value>]| FrameLook::from_maps(maps).window_physics;
    assert_eq!(of(&[]), PhysicsMode::Off, "instant (off) by default for lowest latency");
    assert_eq!(of(&[map(json!({"window_physics": "off"}))]), PhysicsMode::Off);
    assert_eq!(of(&[map(json!({"window_physics": "springs"}))]), PhysicsMode::Springs);
    assert_eq!(of(&[map(json!({"window_physics": "ELASTIC"}))]), PhysicsMode::Elastic);
    assert_eq!(of(&[map(json!({"window_physics": true}))]), PhysicsMode::Springs);
    assert_eq!(of(&[map(json!({"window_physics": 3}))]), PhysicsMode::Off);
    // frames/config.json beats frames/settings.json beats wm/config.json; an unknown word is off.
    let three = |a: Value, b: Value, c: Value| of(&[map(a), map(b), map(c)]);
    assert_eq!(three(json!({}), json!({"window_physics": "elastic"}), json!({"window_physics": "springs"})), PhysicsMode::Elastic);
    assert_eq!(three(json!({}), json!({}), json!({"window_physics": "off"})), PhysicsMode::Off);
    assert_eq!(three(json!({"window_physics": "warp"}), json!({}), json!({"window_physics": "springs"})), PhysicsMode::Off);
    // `--set window_physics …` writes wm/config.json; the key table knows the three words.
    let t = key_table();
    let eff = t.effective(&map(json!({"window_physics": "elastic"})));
    assert_eq!(eff.get("window_physics"), Some(&json!("elastic")));
    assert_eq!(t.effective(&map(json!({"window_physics": "bogus"}))).get("window_physics"), Some(&json!("off")));
}

#[test]
fn frame_look_is_read_from_files_in_priority_order() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("frames-config.json"), dir.join("frames-settings.json"), dir.join("wm.json"));
    let files = [a.clone(), b.clone(), c.clone()];
    assert_eq!(FrameLook::read_from(&files), FrameLook::default(), "missing files are fine");
    std::fs::write(&b, r#"{"corner_radius": 12, "button_side": "right"}"#).unwrap();
    std::fs::write(&a, r#"{"button_side": "left", "corner_radius": 8}"#).unwrap();
    let l = FrameLook::read_from(&files);
    assert_eq!((l.corner_radius, l.button_side), (8, ButtonSide::Left));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(frame_look_paths()[0].ends_with("frames/config.json"));
    assert!(frame_look_paths()[1].ends_with("frames/settings.json"));
    assert!(frame_look_paths()[2].ends_with("wm/config.json"));
}

#[test]
fn stamps_notice_new_written_and_removed_files_once() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-stamps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("config.json");
    let mut s = Stamps::new(vec![f.clone()]);
    assert!(!s.changed());
    std::fs::write(&f, "{}").unwrap();
    assert!(s.changed(), "a new file");
    assert!(!s.changed(), "reported once");
    std::fs::write(&f, r#"{"corner_radius": 8}"#).unwrap();
    assert!(s.changed(), "a longer file");
    std::fs::remove_file(&f).unwrap();
    assert!(s.changed(), "a removed file");
    s.rebase();
    assert!(!s.changed());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn key_table_rejects_out_of_range() {
    let t = key_table();
    assert!(t.parse("workspaces", &json!("17")).is_err());
    assert!(t.parse("focus_mode", &json!("hover")).is_err());
    assert_eq!(t.parse("titlebar_height", &json!("36")).unwrap(), json!(36));
    assert_eq!(t.parse("snap_gap_px", &json!("8")).unwrap(), json!(8));
    assert!(t.parse("snap_gap_px", &json!("25")).is_err());
    assert_eq!(t.parse("zone_preset", &json!("priority_center")).unwrap(), json!("priority_center"));
    assert!(t.parse("zone_preset", &json!("invalid")).is_err());
    assert_eq!(t.parse("corner_radius_lpx", &json!("12")).unwrap(), json!(12.0));
    assert!(t.parse("corner_radius_lpx", &json!("25")).is_err());
    assert!(t.parse("corner_radius_lpx", &json!("-1")).is_err());
    assert_eq!(t.names().len(), 21);
}

#[test]
fn wm_config_serde_backward_compat_and_corner_radius_clamping() {
    // Legacy wm/config.json without `corner_radius_lpx` deserializes cleanly to the default.
    let legacy: WmConfig = serde_json::from_str(r#"{"focus_mode": "sloppy", "workspaces": 6}"#).unwrap();
    assert_eq!(legacy.focus_mode, FocusMode::Sloppy);
    assert_eq!(legacy.workspaces, 6);
    assert_eq!(legacy.corner_radius_lpx, DEFAULT_CORNER_RADIUS_LPX);

    let empty: WmConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(empty.corner_radius_lpx, DEFAULT_CORNER_RADIUS_LPX);

    // Explicit values clamp safely into 0.0..=24.0 lpx.
    let sharp: WmConfig = serde_json::from_str(r#"{"corner_radius_lpx": 0}"#).unwrap();
    assert_eq!(sharp.corner_radius_lpx, 0.0);
    let neg: WmConfig = serde_json::from_str(r#"{"corner_radius_lpx": -7.5}"#).unwrap();
    assert_eq!(neg.corner_radius_lpx, 0.0);
    let mid: WmConfig = serde_json::from_str(r#"{"corner_radius_lpx": 12.5}"#).unwrap();
    assert_eq!(mid.corner_radius_lpx, 12.5);
    let over: WmConfig = serde_json::from_str(r#"{"corner_radius_lpx": 99.0}"#).unwrap();
    assert_eq!(over.corner_radius_lpx, 24.0);
    let bogus: WmConfig = serde_json::from_str(r#"{"corner_radius_lpx": "nope"}"#).unwrap();
    assert_eq!(bogus.corner_radius_lpx, DEFAULT_CORNER_RADIUS_LPX);
    assert_eq!(clamp_corner_radius_lpx(f32::NAN), DEFAULT_CORNER_RADIUS_LPX);
    assert_eq!(clamp_corner_radius_lpx(f32::INFINITY), DEFAULT_CORNER_RADIUS_LPX);

    // Explicit 0 in frames/config.json or wm/config.json produces razor-sharp 0.0 even in Modern mode.
    let explicit_zero = FrameLook::from_maps(&[map(json!({"corner_radius": 0}))]);
    assert!(explicit_zero.corner_radius_explicit);
    assert_eq!(explicit_zero.effective_corner_radius_lpx(UiStyle::Modern), 0.0);
    assert_eq!(explicit_zero.effective_corner_radius_lpx(UiStyle::Classic), 0.0);

    // Omitted corner_radius falls back to Modern default (10.0) and Classic 0.0.
    let unset = FrameLook::from_maps(&[map(json!({}))]);
    assert!(!unset.corner_radius_explicit);
    assert_eq!(unset.effective_corner_radius_lpx(UiStyle::Modern), DEFAULT_CORNER_RADIUS_LPX);
    assert_eq!(unset.effective_corner_radius_lpx(UiStyle::Classic), 0.0);

    // corner_radius_lpx in wm/config.json flows through FrameLook priority chain too.
    let from_wm = FrameLook::from_maps(&[map(json!({})), map(json!({})), map(json!({"corner_radius_lpx": 18.0}))]);
    assert!(from_wm.corner_radius_explicit);
    assert_eq!(from_wm.corner_radius, 18);
    assert_eq!(from_wm.corner_radius_milli, 18_000);
    assert_eq!(from_wm.effective_corner_radius_lpx(UiStyle::Modern), 18.0);
}

#[test]
fn the_edge_magnet_takes_zero_and_refuses_nonsense() {
    let of = |v: Value| WmConfig::from_map(&map(json!({"edge_magnet_px": v}))).edge_magnet_px;
    assert_eq!([of(json!(0)), of(json!(20)), of(json!(-1)), of(json!(101)), of(json!("x"))], [0, 20, 12, 12, 12]);
    let t = key_table();
    assert_eq!(t.parse("edge_magnet_px", &json!("0")).unwrap(), json!(0));
    assert!(t.parse("edge_magnet_px", &json!("-1")).is_err());
    assert!(t.parse("edge_magnet_px", &json!("101")).is_err());
}

#[test]
fn frame_look_reads_title_active_and_follow_accent_in_priority_order() {
    let d = FrameLook::default();
    assert_eq!(d.title_active, None);
    assert!(!d.title_follow_accent);

    let of = |v: Value| FrameLook::from_maps(&[map(v)]);
    assert_eq!(of(json!({"title_active": "#E81123"})).title_active, Some((0xe8, 0x11, 0x23)));
    assert_eq!(of(json!({"title_active": " #107c10 "})).title_active, Some((0x10, 0x7c, 0x10)));
    assert_eq!(of(json!({"title_active": null})).title_active, None);
    assert_eq!(of(json!({"title_active": ""})).title_active, None);
    assert_eq!(of(json!({"title_active": "default"})).title_active, None);
    assert_eq!(of(json!({"title_active": "DEFAULT"})).title_active, None);
    assert_eq!(of(json!({"title_active": "not-a-hex"})).title_active, None);
    assert_eq!(of(json!({"title_active": 123})).title_active, None);
    assert!(of(json!({"title_follow_accent": true})).title_follow_accent);
    assert!(of(json!({"title_follow_accent": "on"})).title_follow_accent);
    assert!(!of(json!({"title_follow_accent": false})).title_follow_accent);

    // An explicit null / "" / "default" in frames/config.json clears an older file's colour.
    for clear in [Value::Null, json!(""), json!("default")] {
        let l = FrameLook::from_maps(&[
            map(json!({"title_active": clear, "title_follow_accent": false})),
            map(json!({"title_active": "#e81123", "title_follow_accent": true})),
        ]);
        assert_eq!(l.title_active, None);
        assert!(!l.title_follow_accent);
    }
    // A malformed value falls through to the next file.
    let l = FrameLook::from_maps(&[
        map(json!({"title_active": "bogus"})),
        map(json!({"title_active": "#000000"})),
    ]);
    assert_eq!(l.title_active, Some((0x00, 0x00, 0x00)));
}

#[test]
fn ui02_corner_radius_lpx_precedence_and_legacy_explicit_zero() {
    // Canonical corner_radius_lpx beats legacy corner_radius in the same map.
    let both = FrameLook::from_maps(&[map(json!({
        "corner_radius": 20,
        "corner_radius_lpx": 0
    }))]);
    assert!(both.corner_radius_explicit);
    assert_eq!(both.corner_radius, 0);
    assert_eq!(both.corner_radius_milli, 0);
    assert_eq!(both.effective_corner_radius_lpx(UiStyle::Modern), 0.0);

    // Legacy explicit 0 without corner_radius_lpx still yields razor-sharp 0.0 in Modern mode.
    let legacy_zero = FrameLook::from_maps(&[map(json!({"corner_radius": 0}))]);
    assert!(legacy_zero.corner_radius_explicit);
    assert_eq!(legacy_zero.effective_corner_radius_lpx(UiStyle::Modern), 0.0);

    // Fractional string corner_radius_lpx never leaks lower-priority corner_radius into integer field.
    let frac = FrameLook::from_maps(&[
        map(json!({"corner_radius_lpx": "12.5"})),
        map(json!({"corner_radius": 4})),
    ]);
    assert!(frac.corner_radius_explicit);
    assert_eq!(frac.corner_radius, 13);
    assert_eq!(frac.corner_radius_milli, 12_500);
    assert_eq!(frac.effective_corner_radius_lpx(UiStyle::Modern), 12.5);
}
