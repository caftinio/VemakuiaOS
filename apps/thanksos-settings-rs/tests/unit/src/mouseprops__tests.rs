// Tests moved from src/mouseprops.rs (module `tests`). Compiled only in test builds.
use super::*;

type SynthFrame = (u32, u32, u32, u32, u32, Vec<u8>);

/// Build a valid synthetic Xcursor (`Xcur`) binary buffer containing the given image frames.
/// Each frame is `(nominal_size, width, height, xhot, yhot, bgra_premul_pixels)`.
fn build_synthetic_xcur(frames: &[SynthFrame]) -> Vec<u8> {
    let header_size = 16u32;
    let ntoc = frames.len() as u32;
    let mut buf = Vec::new();
    buf.extend_from_slice(b"Xcur");
    buf.extend_from_slice(&header_size.to_le_bytes());
    buf.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // version 1.0
    buf.extend_from_slice(&ntoc.to_le_bytes());

    // Compute file offsets of each image chunk
    let mut pos = header_size + 12 * ntoc;
    for &(nom, w, h, _, _, ref pix) in frames {
        assert_eq!(pix.len(), (w * h * 4) as usize);
        buf.extend_from_slice(&XCUR_IMAGE_TYPE.to_le_bytes());
        buf.extend_from_slice(&nom.to_le_bytes());
        buf.extend_from_slice(&pos.to_le_bytes());
        pos += 36 + pix.len() as u32;
    }

    // Write image chunks
    for &(nom, w, h, xhot, yhot, ref pix) in frames {
        buf.extend_from_slice(&36u32.to_le_bytes()); // chunk header size
        buf.extend_from_slice(&XCUR_IMAGE_TYPE.to_le_bytes());
        buf.extend_from_slice(&nom.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes()); // image chunk version
        buf.extend_from_slice(&w.to_le_bytes());
        buf.extend_from_slice(&h.to_le_bytes());
        buf.extend_from_slice(&xhot.to_le_bytes());
        buf.extend_from_slice(&yhot.to_le_bytes());
        buf.extend_from_slice(&50u32.to_le_bytes()); // delay
        buf.extend_from_slice(pix);
    }
    buf
}

fn make_solid_bgra(w: u32, h: u32, bgra: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        out.extend_from_slice(&bgra);
    }
    out
}

fn temp_dir(tag: &str) -> PathBuf {
    let p = env::temp_dir().join(format!("thanksos-mouseprops-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn test_xcursor_binary_parser_sizes_pixels_and_validation() {
    // Two frames: 24px (2x2 opaque blue) and 48px (3x2 semi-transparent red)
    let f24 = make_solid_bgra(2, 2, [0xff, 0x00, 0x00, 0xff]);
    let f48 = make_solid_bgra(3, 2, [0x00, 0x00, 0x80, 0x80]); // premul red (R=128, A=128)
    let raw = build_synthetic_xcur(&[
        (24, 2, 2, 1, 0, f24.clone()),
        (48, 3, 2, 2, 1, f48.clone()),
    ]);

    assert_eq!(parse_xcursor_sizes(&raw), vec![24, 48]);

    // Exact match 24
    let img24 = parse_xcursor_image(&raw, 24).expect("decode 24");
    assert_eq!((img24.nominal_size, img24.width, img24.height), (24, 2, 2));
    assert_eq!((img24.xhot, img24.yhot), (1, 0));
    assert_eq!(img24.bgra_premul, f24);
    assert_eq!(&img24.to_rgba_unpremul()[0..4], &[0x00, 0x00, 0xff, 0xff]);

    // Nearest match: 36 is equidistant between 24 and 48 -> prefers larger (48)
    let img36 = parse_xcursor_image(&raw, 36).expect("decode nearest 48");
    assert_eq!((img36.nominal_size, img36.width, img36.height), (48, 3, 2));
    assert_eq!((img36.xhot, img36.yhot), (2, 1));
    let rgba48 = img36.to_rgba_unpremul();
    assert_eq!(&rgba48[0..4], &[0xff, 0x00, 0x00, 0x80]);

    // Invalid / truncated inputs return None safely
    assert!(parse_xcursor_image(b"NOTXCUR", 24).is_none());
    assert!(parse_xcursor_image(&raw[..10], 24).is_none());
    assert!(parse_xcursor_image(&raw[..raw.len() - 4], 48).is_none());
}

#[test]
fn test_theme_discovery_inheritance_and_role_mapping() {
    let root = temp_dir("themes");
    let icons = root.join("icons");

    // Parent theme "BasePack" with arrow + pointer + text
    let base_c = icons.join("BasePack/cursors");
    fs::create_dir_all(&base_c).unwrap();
    fs::write(
        icons.join("BasePack/index.theme"),
        "[Icon Theme]\nName=Base Pack\n",
    )
    .unwrap();
    let arrow_bin = build_synthetic_xcur(&[(24, 2, 2, 0, 0, make_solid_bgra(2, 2, [0xff, 0xff, 0xff, 0xff]))]);
    let hand_bin = build_synthetic_xcur(&[(24, 2, 2, 1, 0, make_solid_bgra(2, 2, [0x00, 0xff, 0x00, 0xff]))]);
    fs::write(base_c.join("left_ptr"), &arrow_bin).unwrap();
    fs::write(base_c.join("pointer"), &hand_bin).unwrap();

    // Child theme "AlphaDark" overrides arrow (with size 32) and inherits BasePack
    let alpha_c = icons.join("AlphaDark/cursors");
    fs::create_dir_all(&alpha_c).unwrap();
    fs::write(
        icons.join("AlphaDark/index.theme"),
        "[Icon Theme]\nName=Alpha Dark\nInherits=BasePack\n",
    )
    .unwrap();
    let arrow32 = build_synthetic_xcur(&[(32, 4, 4, 0, 0, make_solid_bgra(4, 4, [0x10, 0x20, 0x30, 0xff]))]);
    fs::write(alpha_c.join("default"), &arrow32).unwrap();

    // Ignored entries: "default" alias dir, and theme without arrow
    fs::create_dir_all(icons.join("default/cursors")).unwrap();
    fs::write(icons.join("default/cursors/left_ptr"), &arrow_bin).unwrap();
    fs::create_dir_all(icons.join("IconOnlyTheme/cursors")).unwrap();
    fs::write(icons.join("IconOnlyTheme/cursors/wait"), &hand_bin).unwrap();

    let dirs = vec![icons.clone()];
    let themes = discover_themes_in(&dirs);
    let names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["AlphaDark", "BasePack"]);
    assert_eq!(themes[0].display_name, "Alpha Dark");
    assert_eq!(theme_chain_in(&dirs, "AlphaDark"), vec!["AlphaDark", "BasePack"]);

    // Sizes merge theme arrow sizes (32) + standard sizes
    let sizes = available_sizes_for(&dirs, "AlphaDark", 32);
    assert!(sizes.contains(&24) && sizes.contains(&32) && sizes.contains(&64));

    // Roles: Normal Select comes from AlphaDark (4x4), Link Select inherited from BasePack (2x2)
    let roles = load_role_previews_in(&dirs, "AlphaDark", 32);
    assert_eq!(roles.len(), CURSOR_ROLES.len());
    let normal = roles.iter().find(|r| r.role == "Normal Select").unwrap();
    assert_eq!(normal.image.as_ref().unwrap().width, 4);
    let link = roles.iter().find(|r| r.role == "Link Select").unwrap();
    assert_eq!(link.image.as_ref().unwrap().width, 2);
    let busy = roles.iter().find(|r| r.role == "Busy").unwrap();
    assert!(busy.image.is_none());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_settings_cursor_pick_lists_themes_sizes_and_keeps_size_on_theme_change() {
    let root = temp_dir("pick");
    let icons = root.join("icons");
    let arrow = |size: u32| build_synthetic_xcur(&[(size, 2, 2, 0, 0, make_solid_bgra(2, 2, [0xff, 0xff, 0xff, 0xff]))]);
    for (name, shown, size) in [("PlainLight", "Plain Light", 24u32), ("BigDark", "Big Dark", 96)] {
        fs::create_dir_all(icons.join(name).join("cursors")).unwrap();
        fs::write(icons.join(name).join("index.theme"), format!("[Icon Theme]\nName={shown}\n")).unwrap();
        fs::write(icons.join(name).join("cursors/left_ptr"), arrow(size)).unwrap();
    }
    let dirs = vec![icons.clone()];
    let themes = discover_themes_in(&dirs);
    let pick = CursorPick::from_parts(&dirs, &themes, "PlainLight".into(), 32);
    assert_eq!(pick.themes, [("BigDark".to_string(), "Big Dark".to_string()), ("PlainLight".into(), "Plain Light".into())]);
    assert_eq!(pick.theme_label(), "Plain Light");
    assert!(pick.sizes.contains(&32) && pick.sizes.contains(&24));
    assert!(pick.size_options().contains(&("32".to_string(), "32 px (standard)".to_string())));

    // A theme that is not installed any more is still shown, so the row never goes blank.
    let gone = CursorPick::from_parts(&dirs, &themes, "Removed".into(), 24);
    assert_eq!(gone.themes[0], ("Removed".to_string(), "Removed".to_string()));
    assert_eq!(gone.theme_label(), "Removed");

    let big = pick.with_theme_in(&dirs, "BigDark");
    assert_eq!(big.theme, "BigDark");
    assert!(big.sizes.contains(&96));
    assert!(big.sizes.contains(&big.size), "the size is one the theme offers");
    assert_eq!(big.size, closest_size(&big.sizes, 32));
    assert_eq!(big.themes, pick.themes);

    assert_eq!(closest_size(&[24, 48], 40), 48);
    assert_eq!(closest_size(&[], 4), CURSOR_SIZE_MIN);
    assert_eq!(cursor_size_label(64), "64 px (extra large)");
    assert_eq!(cursor_size_label(40), "40 px");
    assert!(apply_cursor_choice("", 32).is_err());
    assert!(apply_cursor_choice("../evil", 32).is_err());
    assert!(apply_cursor_choice("BigDark", 4).is_err());
    assert!(apply_cursor_choice("BigDark", 512).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_apply_cursor_theme_files_writes_all_targets_cleanly() {
    let root = temp_dir("cursor-files");
    let cp = CursorPaths {
        default_index_theme: root.join(".icons/default/index.theme"),
        gtk3_settings: root.join(".config/gtk-3.0/settings.ini"),
        gtk4_settings: root.join(".config/gtk-4.0/settings.ini"),
        gtk2_rc: root.join(".gtkrc-2.0"),
        xresources: root.join(".Xresources"),
        xsessionrc: root.join(".xsessionrc"),
        session_config: root.join(".config/thanksos/session/config.json"),
    };
    fs::create_dir_all(root.join(".config/gtk-3.0")).unwrap();
    fs::write(
        &cp.gtk3_settings,
        "[Settings]\ngtk-font-name=Sans 10\ngtk-cursor-theme-name=OldTheme\n",
    )
    .unwrap();
    fs::write(&cp.xresources, "Xft.dpi: 192\nXcursor.theme: OldTheme\n").unwrap();
    fs::write(
        &cp.xsessionrc,
        "export XCURSOR_THEME=OldTheme\nexport XCURSOR_SIZE=24\n",
    )
    .unwrap();

    apply_cursor_theme_files(&cp, "AlphaDark", 48).unwrap();

    let idx = fs::read_to_string(&cp.default_index_theme).unwrap();
    assert!(idx.contains("Inherits=AlphaDark"));

    let gtk3 = fs::read_to_string(&cp.gtk3_settings).unwrap();
    assert!(gtk3.contains("gtk-font-name=Sans 10"));
    assert!(gtk3.contains("gtk-cursor-theme-name=AlphaDark"));
    assert!(gtk3.contains("gtk-cursor-theme-size=48"));

    let xr = fs::read_to_string(&cp.xresources).unwrap();
    assert!(xr.contains("Xft.dpi: 192"));
    assert!(xr.contains("Xcursor.theme: AlphaDark"));
    assert!(xr.contains("Xcursor.size: 48"));

    let xs = fs::read_to_string(&cp.xsessionrc).unwrap();
    assert!(xs.contains("XCURSOR_THEME=AlphaDark"));
    assert!(xs.contains("XCURSOR_SIZE=48"));

    let sess = config::read(&cp.session_config);
    assert_eq!(sess.get("cursor_theme"), Some(&json!("AlphaDark")));
    assert_eq!(sess.get("cursor_size"), Some(&json!(48)));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_dirty_tracking_apply_cancel_and_test_folder() {
    let root = temp_dir("model");
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
    let vals = MousePropsValues {
        left_handed: false,
        double_click_ms: 400,
        middle_paste: false,
        cursor_theme: "Demo".into(),
        cursor_size: 24,
        speed_notch: 6,
        adaptive_profile: false,
        find_cursor: false,
        scroll_enabled: true,
        scroll_lines: 3,
        scroll_modifier_once: true,
    };
    let mut model = MousePropsModel::from_parts(vals.clone(), vec![root.clone()], Vec::new());
    assert!(!model.is_dirty());
    assert!(model.diff_keys().is_empty());

    // Edit several fields across tabs
    model.draft.left_handed = true;
    model.draft.double_click_ms = 550;
    model.draft.speed_notch = 9;
    model.draft.adaptive_profile = true;
    model.draft.scroll_lines = 7;
    assert!(model.is_dirty());
    assert_eq!(
        model.diff_keys(),
        vec![
            "left_handed",
            "double_click_ms",
            "speed_notch",
            "adaptive_profile",
            "scroll_lines"
        ]
    );

    // Cancel discards changes cleanly
    model.discard();
    assert!(!model.is_dirty());
    assert_eq!(model.draft, vals);

    // Edit and Apply (sandboxed dry-run updates baseline without touching host)
    model.draft.middle_paste = true;
    model.draft.scroll_lines = 5;
    let msg = model.apply().unwrap();
    assert!(msg.starts_with("Dry-run:"));
    assert!(!model.is_dirty());
    assert!(model.applied.middle_paste);
    assert_eq!(model.applied.scroll_lines, 5);

    // Interactive TestFolder timing: slow gap fails, fast gap toggles open/closed
    let mut folder = TestFolderState::default();
    assert!(!folder.open);
    assert!(!folder.on_press(1000, 300)); // first click
    assert!(!folder.on_press(1500, 300)); // 500ms > 300ms -> resets anchor
    assert!(folder.on_press(1700, 300)); // 200ms <= 300ms -> opens!
    assert!(folder.open);
    assert_eq!(folder.toggles, 1);
    assert!(!folder.on_press(2000, 300)); // new first click
    assert!(folder.on_press(2250, 300)); // 250ms <= 300ms -> closes!
    assert!(!folder.open);
    assert_eq!(folder.toggles, 2);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_mouse_tab_parsing_and_aliases() {
    assert_eq!(MouseTab::parse("buttons"), Some(MouseTab::Buttons));
    assert_eq!(MouseTab::parse("button"), Some(MouseTab::Buttons));
    assert_eq!(MouseTab::parse("pointers"), Some(MouseTab::Pointers));
    assert_eq!(MouseTab::parse("cursor"), Some(MouseTab::Pointers));
    assert_eq!(MouseTab::parse("cursors"), Some(MouseTab::Pointers));
    assert_eq!(MouseTab::parse("options"), Some(MouseTab::Options));
    assert_eq!(MouseTab::parse("pointer-options"), Some(MouseTab::Options));
    assert_eq!(MouseTab::parse("motion"), Some(MouseTab::Options));
    assert_eq!(MouseTab::parse("wheel"), Some(MouseTab::Wheel));
    assert_eq!(MouseTab::parse("scroll"), Some(MouseTab::Wheel));
    assert_eq!(MouseTab::parse("hardware"), Some(MouseTab::Hardware));
    assert_eq!(MouseTab::parse("devices"), Some(MouseTab::Hardware));
    assert_eq!(MouseTab::parse("invalid-tab"), None);
}

#[test]
fn test_offscreen_render_all_five_tabs_dark_and_light() {
    let root = temp_dir("render");
    let icons = root.join("icons");
    fs::create_dir_all(icons.join("Demo/cursors")).unwrap();
    let arrow = build_synthetic_xcur(&[(32, 16, 16, 1, 1, make_solid_bgra(16, 16, [0xff, 0xff, 0xff, 0xff]))]);
    fs::write(icons.join("Demo/cursors/default"), &arrow).unwrap();

    let devs = vec![PointerDeviceInfo {
        id: "11".into(),
        name: "Optical Gaming Mouse".into(),
        dev_type: "Mouse (libinput)".into(),
        status: "Working".into(),
        node: "/dev/input/event4".into(),
        is_mouse: true,
        props_summary: "Speed: +0.00 · Profile: Flat · Left-handed: No".into(),
    }];
    let vals = MousePropsValues {
        cursor_theme: "Demo".into(),
        cursor_size: 32,
        ..MousePropsValues::default()
    };
    let model = MousePropsModel::from_parts(vals, vec![icons], devs);
    let mut st = MpUiState::new(MouseTab::Buttons, model);
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 2.0f32;
    let mut surf = ShmSurface::new_offscreen(
        (MP_WIN_W as f32 * scale) as u32,
        (MP_WIN_H as f32 * scale) as u32,
    );

    for light in [false, true] {
        st.light = light;
        for tab in MouseTab::ALL {
            st.set_tab(tab);
            let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
            assert!(lay.hits.iter().any(|h| h.id == "btn:ok"));
            assert!(lay.hits.iter().any(|h| h.id == "btn:cancel"));
            assert!(lay.hits.iter().any(|h| h.id == "tab:buttons"));
            assert!(lay.hits.iter().any(|h| h.id == "tab:hardware"));
            // Apply is disabled while clean
            assert!(!lay.hits.iter().any(|h| h.id == "btn:apply"));
        }
    }

    // Making a change enables Apply hit target
    st.model.draft.left_handed = true;
    st.set_tab(MouseTab::Buttons);
    let lay_dirty = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    assert!(lay_dirty.hits.iter().any(|h| h.id == "btn:apply"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_pointer_options_live_esports_profile_and_quick_access() {
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
    let root = temp_dir("options");
    let vals = MousePropsValues {
        cursor_theme: "Demo".into(),
        speed_notch: 6,
        adaptive_profile: false,
        scroll_lines: 3,
        ..MousePropsValues::default()
    };
    let model = MousePropsModel::from_parts(vals, vec![root.join("icons")], Vec::new());

    // Live status rows follow the draft values.
    let rows = esports_profile_rows(&model.draft, &model.caps);
    assert_eq!(rows[0].1, "Flat 1:1 (zero acceleration)");
    assert_eq!(rows[1].1, "+0.00 (notch 6/11)");
    assert_eq!(rows[2].1, "3 lines / notch");
    let mut adaptive = model.draft.clone();
    adaptive.adaptive_profile = true;
    adaptive.speed_notch = 11;
    adaptive.scroll_lines = 1;
    let rows = esports_profile_rows(&adaptive, &model.caps);
    assert_eq!(rows[0].1, "Adaptive (libinput acceleration)");
    assert_eq!(rows[1].1, "+1.00 (notch 11/11)");
    assert_eq!(rows[2].1, "1 line / notch");
    assert!(CURSOR_LATENCY_NOTE.contains("0 frames"));

    let mut st = MpUiState::new(MouseTab::Options, model);
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 1.0f32;
    let mut surf = ShmSurface::new_offscreen(MP_WIN_W as u32, MP_WIN_H as u32);
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    let ids: Vec<&str> = lay.hits.iter().map(|h| h.id.as_str()).collect();
    for gone in ["chk:snap_disabled", "chk:trails_disabled", "chk:hide_disabled", "chk:find_cursor"] {
        assert!(!ids.contains(&gone), "dead placeholder {gone} still drawn");
    }
    for live in ["slider:speed", "chk:precision", "btn:open_esports", "btn:open_wheel", "btn:open_pointers"] {
        assert!(ids.contains(&live), "missing {live}");
    }
    // Every hit on this tab stays inside the window.
    for h in &lay.hits {
        assert!(h.y + h.h <= surf.height() as i32, "{} overflows", h.id);
    }

    // "Open Esports Pro Tester..." jumps to the Esports Pro tab (index 5) on release.
    let h = lay.hits.iter().find(|h| h.id == "btn:open_esports").unwrap();
    let (bx, by) = (h.x + h.w / 2, h.y + h.h / 2);
    handle_click(&mut st, &lay, bx, by, 0, scale);
    assert_eq!(handle_release(&mut st, &lay, bx, by), (true, false));
    assert_eq!(st.tab, MouseTab::Esports);
    assert_eq!(st.tab.index(), 5);

    // The CTRL locator toggle only appears when the session actually provides it.
    st.set_tab(MouseTab::Options);
    st.model.caps.find_cursor_ok = true;
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    assert!(lay.hits.iter().any(|h| h.id == "chk:find_cursor"));
    assert!(MousePropsCapabilities::default().find_cursor_note.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_wheel_down_scrolls_lists_down_and_up_scrolls_back() {
    // Regression: the wheel was inverted (wheel down moved the Customize list up).
    let root = temp_dir("wheel");
    let icons = root.join("icons");
    fs::create_dir_all(icons.join("Demo/cursors")).unwrap();
    let arrow = build_synthetic_xcur(&[(32, 16, 16, 1, 1, make_solid_bgra(16, 16, [0xff, 0xff, 0xff, 0xff]))]);
    fs::write(icons.join("Demo/cursors/default"), &arrow).unwrap();
    let vals = MousePropsValues {
        cursor_theme: "Demo".into(),
        cursor_size: 32,
        ..MousePropsValues::default()
    };
    let model = MousePropsModel::from_parts(vals, vec![icons], Vec::new());
    let mut st = MpUiState::new(MouseTab::Pointers, model);
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 2.0f32;
    let mut surf = ShmSurface::new_offscreen(
        (MP_WIN_W as f32 * scale) as u32,
        (MP_WIN_H as f32 * scale) as u32,
    );
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    let (x, y, w, h) = lay.roles_rect.expect("Customize list");
    assert!(lay.roles_sb.is_some_and(|sb| sb.max_scroll > 0), "the role list must overflow");
    let (mx, my) = (x + w / 2, y + h / 2);

    let down = WheelCoalescer::dir_from_button(5).unwrap();
    let up = WheelCoalescer::dir_from_button(4).unwrap();
    assert!(handle_wheel(&mut st, &lay, mx, my, down, scale));
    assert!(st.roles_scroll > 0, "wheel down must scroll the list down");
    assert!(handle_wheel(&mut st, &lay, mx, my, up, scale));
    assert_eq!(st.roles_scroll, 0, "wheel up must scroll back to the top");
    assert!(!handle_wheel(&mut st, &lay, mx, my, up, scale), "already at the top");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_esports_tab_parsing_and_order() {
    for alias in ["esports", "Esports", "esports-pro", "esports-mouse", "polling", "flatness"] {
        assert_eq!(MouseTab::parse(alias), Some(MouseTab::Esports), "{alias}");
    }
    assert_eq!(MouseTab::ALL.len(), 6);
    assert_eq!(MouseTab::Esports.index(), 5);
    assert_eq!(MouseTab::Esports.id(), "esports");
    assert_eq!(MouseTab::Esports.title(), "Esports Pro");
    assert_eq!(MouseTab::Hardware.next(), MouseTab::Esports);
    assert_eq!(MouseTab::Esports.next(), MouseTab::Buttons);
    assert_eq!(MouseTab::Buttons.prev(), MouseTab::Esports);
}

fn esports_state(light: bool) -> MpUiState {
    use mouse_esports::{AccelStatus, EsportsHw, HidrawAccess, UsbMouse};
    let model = MousePropsModel::from_parts(MousePropsValues::default(), Vec::new(), Vec::new());
    let mut st = MpUiState::new(MouseTab::Esports, model);
    st.light = light;
    let mouse = UsbMouse {
        sysname: "3-1".into(),
        manufacturer: "Example".into(),
        product: "Wireless Receiver".into(),
        vid: "abcd".into(),
        pid: "8000".into(),
        speed: "480".into(),
        power_control: Some("on".into()),
        hidraw: vec!["hidraw5".into()],
    };
    let accel = AccelStatus { devices: 1, flat: 1, max_abs_speed: 0.0 };
    st.esp.hw = Some(EsportsHw::from_parts(vec![mouse], accel, HidrawAccess::Ready, &st.model));
    st
}

/// Fill the live trackers: 1000 Hz with a few drops, a flat slow sweep and fast flick.
fn feed_live(st: &MpUiState) {
    let mut g = st.esp.live.lock().unwrap();
    g.pad = Some((0, 0, 100_000, 100_000));
    g.epoch = Instant::now() - Duration::from_secs(2);
    let now = g.now_ns();
    let ms = 1_000_000u64;
    let start = now.saturating_sub(600 * ms);
    let mut t = start;
    for i in 0..560u64 {
        t += if i % 97 == 96 { 3 * ms } else if i % 13 == 12 { 2 * ms } else { ms };
        g.poll.on_packet(t);
    }
    let (mut x, mut y) = (200.0, 200.0);
    let mut tt = start;
    for (speed, n) in [(1.0, 120u64), (20.0, 120u64)] {
        g.flat.break_segment();
        g.flat.on_pointer(tt, x, y);
        for _ in 0..n {
            tt += ms;
            g.flat.on_raw(speed * 0.6, speed * 0.8);
            x += speed * 0.6;
            y += speed * 0.8;
            g.flat.on_pointer(tt, x, y);
        }
    }
    for i in 0..120u64 {
        let a = i as f32 * 0.08;
        g.trail.push_back((260.0 + a.cos() * 150.0, 445.0 + a.sin() * 60.0, now - (120 - i) * 4 * ms));
    }
}

#[test]
fn test_esports_tab_renders_live_data_dark_and_light() {
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 2.0f32;
    for light in [false, true] {
        let mut st = esports_state(light);
        let mut surf = ShmSurface::new_offscreen(
            (MP_WIN_W as f32 * scale) as u32,
            (MP_WIN_H as f32 * scale) as u32,
        );
        // Empty state first (collecting), then with live data.
        let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
        assert!(lay.hits.iter().any(|h| h.id == "btn:esp_reset"));
        assert!(lay.hits.iter().any(|h| h.id == "btn:esp_flat"));
        // All six tabs fit inside the window.
        let last_tab = lay.hits.iter().find(|h| h.id == "tab:esports").expect("esports tab");
        assert!(last_tab.x + last_tab.w <= surf.width() as i32, "tab strip overflows");
        let pad = st.esp.live.lock().unwrap().pad.expect("flick pad rect");
        assert!(pad.2 > 100 && pad.3 > 100);

        feed_live(&st);
        {
            let g = st.esp.live.lock().unwrap();
            assert_eq!(g.poll.tier(), Some(1000));
            assert!(g.flat.ready());
            assert!(matches!(
                g.flat.verdict(true, 0.0),
                mouse_esports::FlatVerdict::Verified { .. }
            ));
        }
        let _ = render_mouseprops(&mut surf, &mut text, &mut st, scale);
        // The green "verified" badge and green sparkline bars are on screen.
        let good = if light { (0x10, 0x7c, 0x10) } else { (0x4c, 0xd9, 0x64) };
        let px = surf.pixels();
        let greens = px
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (p[2], p[1], p[0]) == good)
            .count();
        assert!(greens > 500, "green pixels: {greens}");
        if let Ok(dir) = env::var("THANKSOS_ESPORTS_TEST_SHOT_DIR") {
            let name = if light { "light" } else { "dark" };
            let _ = surf.save_png(&PathBuf::from(dir).join(format!("mouse-esports-live-{name}.png")));
        }
    }
}

#[test]
fn test_buttons_fire_on_mouse_up_with_drag_off_cancel() {
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
    let mut text = TextEngine::new(None).expect("TextEngine");
    let scale = 1.0f32;
    let mut surf = ShmSurface::new_offscreen(MP_WIN_W as u32, MP_WIN_H as u32);
    let mut st = esports_state(false);
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    let center = |id: &str| {
        let h = lay.hits.iter().find(|h| h.id == id).unwrap_or_else(|| panic!("{id}"));
        (h.x + h.w / 2, h.y + h.h / 2)
    };

    // Press on OK does nothing yet; releasing elsewhere cancels.
    let (ox, oy) = center("btn:ok");
    assert_eq!(handle_click(&mut st, &lay, ox, oy, 0, scale), (true, false));
    assert_eq!(st.pressed_btn.as_deref(), Some("btn:ok"));
    assert_eq!(handle_release(&mut st, &lay, 1, 1), (true, false));
    assert!(st.pressed_btn.is_none());
    // Press + release on OK closes.
    handle_click(&mut st, &lay, ox, oy, 0, scale);
    assert_eq!(handle_release(&mut st, &lay, ox, oy), (true, true));
    // Release without a press is ignored.
    assert_eq!(handle_release(&mut st, &lay, ox, oy), (false, false));

    // Cancel closes on release only.
    let (cx, cy) = center("btn:cancel");
    assert_eq!(handle_click(&mut st, &lay, cx, cy, 0, scale), (true, false));
    assert_eq!(handle_release(&mut st, &lay, cx, cy), (false, true));

    // Reset Test clears the live trackers on release.
    feed_live(&st);
    let (rx, ry) = center("btn:esp_reset");
    handle_click(&mut st, &lay, rx, ry, 0, scale);
    assert!(st.esp.live.lock().unwrap().poll.packets() > 0, "not on press");
    handle_release(&mut st, &lay, rx, ry);
    assert_eq!(st.esp.live.lock().unwrap().poll.packets(), 0);

    // Force Pure Flat is a dry-run in tests and leaves the model alone.
    st.model.applied.adaptive_profile = true;
    st.model.draft.adaptive_profile = true;
    let (fx, fy) = center("btn:esp_flat");
    handle_click(&mut st, &lay, fx, fy, 0, scale);
    assert_eq!(handle_release(&mut st, &lay, fx, fy), (true, false));
    assert!(st.message.starts_with("Dry-run"), "{}", st.message);
    assert!(st.model.applied.adaptive_profile);

    // Drag-off from Apply to OK runs neither.
    st.model.draft.left_handed = true;
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
    let h = lay.hits.iter().find(|h| h.id == "btn:apply").unwrap();
    let (ax, ay) = (h.x + 2, h.y + 2);
    let h = lay.hits.iter().find(|h| h.id == "btn:ok").unwrap();
    handle_click(&mut st, &lay, ax, ay, 0, scale);
    assert_eq!(handle_release(&mut st, &lay, h.x + 2, h.y + 2), (true, false));
    assert!(st.model.is_dirty());
}

#[test]
fn test_dropdown_opens_with_the_current_choice_in_view() {
    let row = 48;
    assert_eq!(dd_initial_scroll(0, 12, row), 0);
    assert_eq!(dd_initial_scroll(2, 12, row), 0);
    // 64 px is the 9th of 12 sizes: scrolled so it is visible in the 8-row list.
    let s = dd_initial_scroll(8, 12, row);
    assert!(s > 0 && s <= (12 - DD_MAX_ROWS as i32) * row);
    let first_visible = s / row;
    assert!((first_visible..first_visible + DD_MAX_ROWS as i32).contains(&8));
    // Never past the end, and short lists never scroll.
    assert_eq!(dd_initial_scroll(11, 12, row), (12 - DD_MAX_ROWS as i32) * row);
    assert_eq!(dd_initial_scroll(5, 6, row), 0);
}

#[ignore = "locale pack cut"]
#[test]
fn uk_mouseprops_renders_all_six_tabs_within_bounds_1x_and_2x() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    const { assert!(MP_WIN_W >= 472); }
    for scale in [1.0_f32, 2.0] {
        for light in [false, true] {
            let mut surf = ShmSurface::new_offscreen(
                (MP_WIN_W as f32 * scale) as u32,
                (MP_WIN_H as f32 * scale) as u32,
            );
            let mut st = esports_state(light);
            st.active_locale = "uk".into();
            st.model.draft.left_handed = !st.model.applied.left_handed;
            st.message = "Settings applied.".into();
            for tab in MouseTab::ALL {
                st.tab = tab;
                let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
                for t in MouseTab::ALL {
                    let hit = lay
                        .hits
                        .iter()
                        .find(|h| h.id == format!("tab:{}", t.id()))
                        .unwrap_or_else(|| panic!("tab {}", t.id()));
                    let title = crate::l10n::tr_for("uk", t.title());
                    let inner_w = (hit.w - sc(6, scale)).max(sc(12, scale));
                    let el = text.elide_right(title, inner_w, 11.0, scale, FontRole::UiRegular);
                    assert_eq!(el, title, "Ukrainian tab {title:?} clipped at {scale}x in w={}", hit.w);
                }
                let last_tab = lay
                    .hits
                    .iter()
                    .find(|h| h.id == "tab:esports")
                    .expect("esports tab");
                assert!(
                    last_tab.x + last_tab.w <= surf.width() as i32,
                    "Ukrainian tab strip overflows on {tab:?} @ {scale}x: {last_tab:?}"
                );
                for id in ["btn:ok", "btn:cancel", "btn:apply"] {
                    let btn = lay.hits.iter().find(|h| h.id == id).unwrap_or_else(|| panic!("{id}"));
                    assert!(
                        btn.x >= 0
                            && btn.x + btn.w <= surf.width() as i32
                            && btn.y >= 0
                            && btn.y + btn.h <= surf.height() as i32,
                        "button {id} out of bounds on {tab:?} @ {scale}x: {btn:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn test_esports_spotter_buttons_non_overlapping_and_equal_width() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    for scale in [1.0_f32, 2.0] {
        let mut surf = ShmSurface::new_offscreen(
            (MP_WIN_W as f32 * scale) as u32,
            (MP_WIN_H as f32 * scale) as u32,
        );
        let mut st = esports_state(false);
        st.tab = MouseTab::Esports;
        let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
        let usb_btn = lay
            .hits
            .iter()
            .find(|h| h.id == mouse_esports::USB_PORTS_BTN)
            .expect("USB Ports button");
        let flat_btn = lay
            .hits
            .iter()
            .find(|h| h.id == "btn:esp_flat")
            .expect("Force Pure Flat 1:1 button");
        assert_eq!(
            usb_btn.w, flat_btn.w,
            "USB Ports and Force Pure Flat 1:1 buttons must share width at {scale}x"
        );
        assert!(
            flat_btn.y >= usb_btn.y + usb_btn.h + sc(4, scale),
            "Esports Spotter buttons overlap at {scale}x: usb={usb_btn:?} flat={flat_btn:?}"
        );
    }
}

/// The verdict badge never lands on `[ Reset Test ]`, even in the narrow window.
#[ignore = "locale pack cut"]
#[test]
fn test_esports_verdict_below_button_at_every_window_size() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    for loc in ["en", "uk"] {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            // Smallest window the dialog allows, the default one, and a wide one.
            let min_w = sc(420, scale).max(380);
            let min_h = sc(MP_WIN_H, scale).max(420);
            for (pw, ph) in [
                (min_w, min_h),
                (sc(MP_WIN_W, scale), sc(MP_WIN_H, scale)),
                (sc(900, scale), sc(760, scale)),
            ] {
                let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
                let mut st = esports_state(false);
                st.tab = MouseTab::Esports;
                st.active_locale = loc.into();
                feed_live(&st);
                let lay = render_mouseprops(&mut surf, &mut text, &mut st, scale);
                let tag = format!("{loc} {scale}x {pw}x{ph}");
                let g = lay.esports.clone().unwrap_or_else(|| panic!("{tag}: no esports geometry"));
                let hit = |id: &str| {
                    let h = lay.hits.iter().find(|h| h.id == id).unwrap_or_else(|| panic!("{tag}: {id}"));
                    mouse_esports::EspRect { x: h.x, y: h.y, w: h.w, h: h.h }
                };
                let reset = hit("btn:esp_reset");
                assert_eq!(reset, g.reset, "{tag}: Reset drawn where laid out");
                let gap = sc(6, scale);
                let v = g.verdict;
                assert!(
                    v.y >= g.pad.bottom().max(reset.bottom()) + gap,
                    "{tag}: verdict {v:?} under the button {reset:?}"
                );
                assert!(!v.overlaps(&reset), "{tag}: verdict {v:?} covers the button");
                let vb = g.verifier_box;
                for r in [reset, v, g.pad] {
                    assert!(vb.contains(&r), "{tag}: {r:?} outside the verifier box {vb:?}");
                }
                assert!(vb.bottom() + gap <= g.spotter_box.y, "{tag}: verifier {vb:?} into spotter {:?}", g.spotter_box);
                // Nothing is clipped: the spotter and its buttons end inside the tab pane.
                assert!(
                    g.spotter_box.bottom() <= g.content.bottom(),
                    "{tag}: spotter {:?} past the tab {:?} by {} px",
                    g.spotter_box,
                    g.content,
                    g.spotter_box.bottom() - g.content.bottom()
                );
                for id in [mouse_esports::USB_PORTS_BTN, "btn:esp_flat"] {
                    assert!(g.spotter_box.contains(&hit(id)), "{tag}: {id} outside the spotter box");
                }
                if let Ok(dir) = env::var("THANKSOS_ESPORTS_TEST_SHOT_DIR") {
                    let _ = surf.save_png(&PathBuf::from(dir).join(format!("esports-{loc}-{scale}x-{pw}x{ph}.png")));
                }
            }
        }
    }
}

#[test]
fn test_mouseprops_checkboxes_run_on_release_and_dropdown_keyboard_nav() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut surf = ShmSurface::new_offscreen(MP_WIN_W as u32, MP_WIN_H as u32);
    let mut st = esports_state(false);
    st.tab = MouseTab::Buttons;
    let lay = render_mouseprops(&mut surf, &mut text, &mut st, 1.0);
    let chk = lay
        .hits
        .iter()
        .find(|h| h.id == "chk:left_handed")
        .expect("chk:left_handed")
        .clone();
    let before = st.model.draft.left_handed;

    // Press only arms the checkbox; does NOT flip state yet.
    let (rep, close) = handle_click(&mut st, &lay, chk.x + 4, chk.y + 4, 1, 1.0);
    assert!(rep && !close);
    assert_eq!(st.pressed_btn.as_deref(), Some("chk:left_handed"));
    assert_eq!(st.model.draft.left_handed, before);

    // Release off-target cancels without flipping.
    let (rep_cancel, _) = handle_release(&mut st, &lay, 0, 0);
    assert!(rep_cancel);
    assert_eq!(st.model.draft.left_handed, before);

    // Press + release on target flips state.
    let _ = handle_click(&mut st, &lay, chk.x + 4, chk.y + 4, 2, 1.0);
    let (rep_ok, _) = handle_release(&mut st, &lay, chk.x + 4, chk.y + 4);
    assert!(rep_ok);
    assert_eq!(st.model.draft.left_handed, !before);

    // Dropdown Up/Down/Enter helper updates cursor size cleanly.
    let mut dd = MpOpenDropdown {
        kind: MpDropdownKind::Size,
        x: 10,
        y: 40,
        w: 100,
        scroll: 0,
        options: vec![
            ("24".into(), "24 px".into()),
            ("32".into(), "32 px".into()),
            ("48".into(), "48 px".into()),
        ],
        current: "24".into(),
        selected: 0,
    };
    dd.selected = (dd.selected + 1).min(dd.options.len() - 1);
    mp_dd_ensure_visible(&mut dd, 1.0);
    assert_eq!(dd.selected, 1);
    apply_mp_dropdown_pick(&mut st, &dd, dd.selected);
    assert_eq!(st.model.draft.cursor_size, 32);
}
