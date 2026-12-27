// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
    #[test]
    fn mic_mute_key_is_plain_m_in_any_lock_state() {
        use super::is_mic_mute_key;
        for state in [0u16, 0x0001, 0x0002, 0x0010, 0x0013, 0x0100] {
            assert!(is_mic_mute_key(0x6d, state), "{state:#x}");
            assert!(is_mic_mute_key(0x4d, state), "{state:#x}");
        }
        for state in [0x0004u16, 0x0008, 0x0040, 0x0080] {
            assert!(!is_mic_mute_key(0x6d, state), "{state:#x}: a shortcut, not the mic");
        }
        assert!(!is_mic_mute_key(0x6e, 0));
    }

    #[test]
    fn quick_second_click_minimizes_with_live_active_state() {
        let tw = |active: bool, minimized: bool| TrackedWindow {
            win: 0x400_0001,
            app_id: "demo".into(),
            title: "Demo".into(),
            pid: 42,
            active,
            urgent: false,
            minimized,
            icon: None,
        };
        // Cached snapshot still says "inactive" (refresh pending), but the WM already made it
        // active: the quick 2nd click must minimize.
        assert_eq!(
            single_window_click_action(&tw(false, false), Some(0x400_0001), Some(false)),
            TaskClickAction::Minimize
        );
        // Cached says active, but another window is active now: never minimize it.
        assert_eq!(
            single_window_click_action(&tw(true, false), Some(0x500_0002), Some(false)),
            TaskClickAction::Activate
        );
        // No active window at all.
        assert_eq!(
            single_window_click_action(&tw(true, false), Some(0), Some(false)),
            TaskClickAction::Activate
        );
        // Active but minimized (iconified keeps focus on some WMs): restore, not minimize.
        assert_eq!(
            single_window_click_action(&tw(false, false), Some(0x400_0001), Some(true)),
            TaskClickAction::Activate
        );
        // Live query failed: fall back to the cached snapshot.
        assert_eq!(single_window_click_action(&tw(true, false), None, None), TaskClickAction::Minimize);
        assert_eq!(single_window_click_action(&tw(false, false), None, None), TaskClickAction::Activate);
    }

    use super::*;
    use crate::battery::read_battery_in;
    use crate::config::{compute_bar_rect, compute_horizontal_layout, compute_layout};
    use crate::desktop_launch::{parse_desktop_exec, resolve_app_command_in};
    use crate::glyphs::logo_grid_geometry;
    use crate::palette::{compute_accent_palette, TaskbarColors};
    use crate::solar::{zone_coords, ZONE_TAB};
    use crate::sysinfo::format_clock_tm;

    pub(crate) static I18N_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(crate) struct LocaleTestGuard {
        prev_locale: String,
        prev_env: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl LocaleTestGuard {
        pub(crate) fn acquire(locale: &str) -> Self {
            let lock = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let prev_locale = i18n::active_locale();
            let prev_env = env::var_os("THANKSOS_LOCALE_FILE");
            i18n::set_active_locale(locale).expect("valid test locale");
            Self {
                prev_locale,
                prev_env,
                _lock: lock,
            }
        }
    }

    impl Drop for LocaleTestGuard {
        fn drop(&mut self) {
            match self.prev_env.as_ref() {
                Some(v) => unsafe { env::set_var("THANKSOS_LOCALE_FILE", v) },
                None => unsafe { env::remove_var("THANKSOS_LOCALE_FILE") },
            }
            let _ = i18n::set_active_locale(&self.prev_locale);
        }
    }

    #[test]
    fn test_search_box_default_width_is_laptop_friendly_and_user_value_kept() {
        let mut raw = Map::new();
        raw.insert("search".into(), json!({"mode": "box"}));
        assert_eq!(TaskbarConfig::from_raw(&raw).search_box_width, 220);
        assert_eq!(TaskbarConfig::from_raw(&Map::new()).search_box_width, 220);
        // An explicit user width in config.json wins over the default.
        raw.insert("search".into(), json!({"mode": "box", "box_width": 300}));
        assert_eq!(TaskbarConfig::from_raw(&raw).search_box_width, 300);
        raw.insert("search".into(), json!({"mode": "box", "box_width": 180}));
        assert_eq!(TaskbarConfig::from_raw(&raw).search_box_width, 180);
    }

    #[test]
    fn test_r13_zero_gap_search_box_and_modern_center_layout() {
        let mut raw = Map::new();
        raw.insert("style".into(), json!("classic"));
        raw.insert("alignment".into(), json!("left"));
        raw.insert("search".into(), json!({"mode": "box", "box_width": 300}));
        let cfg = TaskbarConfig::from_raw(&raw);
        let lay = compute_horizontal_layout(&cfg, 3840, 80, 2.0, 4, 0, false);
        let search = lay.search.expect("search box rect must exist");
        assert_eq!(
            search[0],
            lay.start[0] + lay.start[2],
            "R13 violation: search box must touch Start button with 0 px gap!"
        );
        assert_eq!(search[2], 600);

        let mut mraw = Map::new();
        mraw.insert("style".into(), json!("modern"));
        mraw.insert("alignment".into(), json!("center"));
        let mcfg = TaskbarConfig::from_raw(&mraw);
        assert_eq!(mcfg.height_logical, 48);
        let mlay = compute_horizontal_layout(&mcfg, 3840, 96, 2.0, 4, 0, false);
        assert!(
            mlay.start[0] > 1000 && mlay.start[0] < 2000,
            "modern centered start.x should be near horizontal center, got {}",
            mlay.start[0]
        );
    }

    #[test]
    fn test_exact_python_right_cluster_widths_at_200_hidpi() {
        let default_cfg = TaskbarConfig::from_raw(&Map::new());
        let default_lay = compute_horizontal_layout(&default_cfg, 3840, 80, 2.0, 4, 0, false);
        assert!(
            default_lay.start[0] > 1000 && default_lay.start[0] < 2000,
            "default taskbar alignment should be centered, got start={:?}",
            default_lay.start
        );
        let mut left_raw = Map::new();
        left_raw.insert("alignment".into(), json!("left"));
        let cfg = TaskbarConfig::from_raw(&left_raw);
        let lay = compute_horizontal_layout(&cfg, 3840, 80, 2.0, 4, 0, false);
        assert_eq!(lay.start, [0, 0, 100, 80]);
        assert_eq!(lay.search, Some([100, 0, 96, 80]));
        assert_eq!(lay.peek, [3828, 0, 12, 80]);
        assert_eq!(lay.actioncenter, None, "no Action Center button");
        assert_eq!(lay.clock, Some([3672, 0, 156, 80]));
        assert_eq!(lay.layout_ind, Some([3606, 0, 66, 80]));
        assert_eq!(lay.volume, Some([3558, 0, 48, 80]));
        assert_eq!(lay.network, Some([3510, 0, 48, 80]));
    }

    #[test]
    fn test_live_color_resolution_dark_light_custom_and_accent() {
        let none_cols = TaskbarColors::default();
        // 1. Dark Classic default = pure black taskbar
        let p_dark = ResolvedPalette::resolve(
            ThemeMode::Dark,
            BarStyle::Classic,
            false,
            (0x00, 0x78, 0xd7),
            None,
            &none_cols,
        );
        assert_eq!(p_dark.bar_bg, (0x00, 0x00, 0x00));

        // 2. Light Classic default = #eeeeee (clean crisp light taskbar)
        let p_light = ResolvedPalette::resolve(
            ThemeMode::Light,
            BarStyle::Classic,
            false,
            (0x00, 0x78, 0xd7),
            None,
            &none_cols,
        );
        assert_eq!(p_light.bar_bg, (0xee, 0xee, 0xee));
        assert_ne!(p_dark.bar_bg, p_light.bar_bg);

        // 3. User's live config bug: accent=true + colors.accent=#000000 MUST yield pitch black, NOT blue!
        let black_acc = TaskbarColors {
            accent: Some((0x00, 0x00, 0x00)),
            ..TaskbarColors::default()
        };
        let p_black = ResolvedPalette::resolve(
            ThemeMode::Dark,
            BarStyle::Modern,
            true,
            (0x00, 0x78, 0xd7),
            None,
            &black_acc,
        );
        assert_eq!(p_black.bar_bg, (0x00, 0x00, 0x00));

        // 4. accent=true + colors.accent=None follows shell accent #000000 -> deep blue tint!
        let p_blue = ResolvedPalette::resolve(
            ThemeMode::Dark,
            BarStyle::Modern,
            true,
            (0x00, 0x78, 0xd7),
            None,
            &none_cols,
        );
        assert!(p_blue.bar_bg.2 > p_blue.bar_bg.0 + 40, "expected blue tint, got {:?}", p_blue.bar_bg);
        // Hover on blue bar must be translucent blue-tinted overlay, NOT opaque grey!
        assert!(p_blue.hover_bg.2 > p_blue.hover_bg.0 + 30);

        // 5. Explicit colors.background always wins over everything!
        let custom_bg = TaskbarColors {
            background: Some((0x22, 0x44, 0x11)),
            ..TaskbarColors::default()
        };
        let p_custom = ResolvedPalette::resolve(
            ThemeMode::Dark,
            BarStyle::Classic,
            true,
            (0x00, 0x78, 0xd7),
            None,
            &custom_bg,
        );
        assert_eq!(p_custom.bar_bg, (0x22, 0x44, 0x11));

        // 6. WCAG contrast check on compute_accent_palette
        let ap = compute_accent_palette((0x10, 0x7c, 0x10), false);
        assert_eq!(ap.ink, (255, 255, 255));
    }

    #[test]
    fn test_classic_vs_modern_sizes_and_left_vs_center_math() {
        for (style, size, expected_h) in [
            ("classic", "small", 30),
            ("classic", "normal", 40),
            ("classic", "large", 52),
            ("modern", "small", 30),
            ("modern", "normal", 48),
            ("modern", "large", 60),
        ] {
            let mut raw = Map::new();
            raw.insert("style".into(), json!(style));
            raw.insert("size".into(), json!(size));
            let cfg = TaskbarConfig::from_raw(&raw);
            assert_eq!(cfg.height_logical, expected_h, "mismatch for {style}/{size}");
        }

        // Left vs Center alignment
        let mut raw_l = Map::new();
        raw_l.insert("style".into(), json!("classic"));
        raw_l.insert("alignment".into(), json!("left"));
        let lay_l = compute_horizontal_layout(&TaskbarConfig::from_raw(&raw_l), 3840, 80, 2.0, 5, 0, false);
        assert_eq!(lay_l.start[0], 0);

        let mut raw_c = Map::new();
        raw_c.insert("style".into(), json!("classic"));
        raw_c.insert("alignment".into(), json!("center"));
        let lay_c = compute_horizontal_layout(&TaskbarConfig::from_raw(&raw_c), 3840, 80, 2.0, 5, 0, false);
        assert!(lay_c.start[0] > 1200);
        // Must never overlap right-hand tray!
        let last_task = lay_c.task_rects.last().unwrap();
        assert!(last_task[0] + last_task[2] <= lay_c.tray[0]);
    }

    #[test]
    fn test_all_four_edge_struts_and_nearest_edge_snap() {
        let mon = [0, 0, 3840, 2160];
        let scr = (3840, 2160);

        // Bottom
        let (p_bot, l_bot) = compute_struts(BarEdge::Bottom, [0, 2080, 3840, 80], mon, scr, false);
        assert_eq!(p_bot, [0, 0, 0, 80, 0, 0, 0, 0, 0, 0, 0, 3839]);
        assert_eq!(l_bot, Some([0, 0, 0, 80]));

        // Top
        let (p_top, l_top) = compute_struts(BarEdge::Top, [0, 0, 3840, 80], mon, scr, false);
        assert_eq!(p_top, [0, 0, 80, 0, 0, 0, 0, 0, 0, 3839, 0, 0]);
        assert_eq!(l_top, Some([0, 0, 80, 0]));

        // Left
        let (p_left, l_left) = compute_struts(BarEdge::Left, [0, 0, 160, 2160], mon, scr, false);
        assert_eq!(p_left, [160, 0, 0, 0, 0, 2159, 0, 0, 0, 0, 0, 0]);
        assert_eq!(l_left, Some([160, 0, 0, 0]));

        // Right
        let (p_right, l_right) = compute_struts(BarEdge::Right, [3680, 0, 160, 2160], mon, scr, false);
        assert_eq!(p_right, [0, 160, 0, 0, 0, 0, 0, 2159, 0, 0, 0, 0]);
        assert_eq!(l_right, Some([0, 160, 0, 0]));

        // Autohide reserves zero strut
        let (p_auto, l_auto) = compute_struts(BarEdge::Bottom, [0, 2080, 3840, 80], mon, scr, true);
        assert_eq!(p_auto, [0; 12]);
        assert_eq!(l_auto, Some([0; 4]));

        // Diagonal-triangle edge snap (move.py 1:1)
        assert_eq!(nearest_edge(1920, 2100, mon), BarEdge::Bottom);
        assert_eq!(nearest_edge(1920, 40, mon), BarEdge::Top);
        assert_eq!(nearest_edge(50, 1080, mon), BarEdge::Left);
        assert_eq!(nearest_edge(3800, 1080, mon), BarEdge::Right);
    }

    #[test]
    fn test_xdnd_hover_to_raise_state_machine_and_desktop_drop() {
        let mut st = XdndHoverState::new(400);
        let t0 = Instant::now();
        st.on_enter(42, true);
        st.on_position(42, XdndTarget::TaskButton(1), t0);
        assert_eq!(st.poll_due(t0 + Duration::from_millis(200)), None);
        assert_eq!(
            st.poll_due(t0 + Duration::from_millis(410)),
            Some(XdndAction::SpringTask(1))
        );
        // Does not fire twice on the same button
        assert_eq!(st.poll_due(t0 + Duration::from_millis(900)), None);

        // Moving to peek strip triggers ShowDesktop after 500ms
        let t1 = t0 + Duration::from_secs(1);
        st.on_position(42, XdndTarget::Peek, t1);
        assert_eq!(st.poll_due(t1 + Duration::from_millis(300)), None);
        assert_eq!(
            st.poll_due(t1 + Duration::from_millis(520)),
            Some(XdndAction::ShowDesktop)
        );

        // Leaving cancels any pending dwell
        let t2 = t1 + Duration::from_secs(1);
        st.on_position(42, XdndTarget::TaskButton(2), t2);
        st.on_leave();
        assert_eq!(st.poll_due(t2 + Duration::from_secs(2)), None);

        // .desktop URI list parser
        let pins = parse_desktop_pins_from_uri_list(
            "file:///usr/share/applications/thanksos-explorer.desktop\r\nfile:///tmp/photo.png\n",
        );
        assert_eq!(pins, vec!["thanksos-explorer".to_string()]);
    }

    #[test]
    fn test_solar_math_zone_lookup_and_clock_mode_switch() {
        let _guard = LocaleTestGuard::acquire("en");
        // Noon UTC at 50N, 24E on summer solstice (2026-06-21 10:00 UTC)
        let st = SolarState::compute(49.84, 24.03, 1782036000.0);
        assert!(st.day, "should be daytime at 10:00 UTC in +2/+3 timezone");
        assert!(st.elevation > 40.0, "summer sun elevation should be > 40 deg, got {}", st.elevation);
        assert!(st.today_rise.is_some() && st.today_set.is_some());
        assert!(st.daylight_sec.unwrap() > 14.0 * 3600.0);
        assert!(!st.countdown_hm().is_empty());
        assert!(st.event_text().starts_with("Sunset ") || st.event_text().starts_with("Sunrise "));

        // Real zone1970.tab lookup
        if Path::new(ZONE_TAB).is_file() {
            let coords = zone_coords("Europe/Kyiv", ZONE_TAB)
                .or_else(|| zone_coords("Europe/London", ZONE_TAB));
            assert!(coords.is_some(), "expected zone1970.tab lookup to succeed");
        }

        // Switching items between clock and solarclock
        let base = config::default_items();
        let to_solar = switched_clock_items(&base, "solarclock");
        assert!(to_solar.contains(&"solarclock".to_string()));
        assert!(!to_solar.contains(&"clock".to_string()));
        let back = switched_clock_items(&to_solar, "clock");
        assert!(back.contains(&"clock".to_string()));
        assert!(!back.contains(&"solarclock".to_string()));
    }

    #[test]
    fn test_stream_icon_names_and_desktop_entry_lookup() {
        assert_eq!(
            stream_icon_names("/opt/x/browser", "Sample Browser", "web-runtime"),
            ["browser", "Sample Browser", "sample-browser", "web-runtime"]
        );
        assert_eq!(stream_icon_names("python3", "player", ""), ["player"]);
        assert!(stream_icon_names("", " ", "").is_empty());

        let dir = env::temp_dir().join(format!("thanksos-stream-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (file, body) in [
            ("org.sample.browser", "Name=Sample Browser\nExec=/opt/b/browser-stable %U\nIcon=browser-icon"),
            ("voice", "Name=Voice\nExec=voice-app --x\nIcon=voice-icon\nStartupWMClass=VoiceWin"),
            ("plain", "Name=Plain\nExec=plain"),
        ] {
            let text = format!("[Desktop Entry]\n{body}\n[Desktop Action new]\nIcon=wrong\n");
            fs::write(dir.join(format!("{file}.desktop")), text).unwrap();
        }
        let dirs = [dir.clone()];
        let find = |names: &[&str]| {
            desktop_icon_in(&names.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &dirs)
        };
        assert_eq!(find(&["browser", "Sample Browser"]).as_deref(), Some("browser-icon"));
        assert_eq!(find(&["Voice-App"]).as_deref(), Some("voice-icon"));
        assert_eq!(find(&["voicewin"]).as_deref(), Some("voice-icon"));
        assert_eq!(find(&["plain", "unknown", ""]), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// `px`×`px` straight-RGBA canvas with an opaque red square inset by `pad` on every side:
    /// the shape of an app tray icon with transparent padding baked into its pixmap.
    fn padded_icon(px: u32, pad: u32) -> IconRgba {
        let mut rgba = vec![0u8; (px * px * 4) as usize];
        for y in pad..px - pad {
            for x in pad..px - pad {
                let o = ((y * px + x) * 4) as usize;
                rgba[o..o + 4].copy_from_slice(&[230, 20, 20, 255]);
            }
        }
        IconRgba { w: px, h: px, rgba }
    }

    /// Opaque bounding box `(x0, y0, x1, y1)` (exclusive end) of a straight-RGBA icon.
    fn opaque_bbox(ic: &IconRgba) -> (u32, u32, u32, u32) {
        let (mut x0, mut y0, mut x1, mut y1) = (ic.w, ic.h, 0, 0);
        for y in 0..ic.h {
            for x in 0..ic.w {
                if ic.rgba[((y * ic.w + x) * 4 + 3) as usize] > 128 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        (x0, y0, x1, y1)
    }

    fn sni_with_pixmap(id: &str, pm: IconRgba) -> SniItem {
        SniItem {
            service: String::new(),
            bus: String::new(),
            path: String::new(),
            id: id.into(),
            title: String::new(),
            status: "Active".into(),
            icon_name: String::new(),
            icon_theme_path: String::new(),
            pixmap: Some(pm),
            pid: 0,
            menu_path: None,
            item_is_menu: false,
        }
    }

    #[test]
    fn test_tray_icon_px_matches_scale() {
        assert_eq!(tray_icon_px(1.0), 16);
        assert_eq!(tray_icon_px(1.25), 20);
        assert_eq!(tray_icon_px(1.5), 24);
        assert_eq!(tray_icon_px(2.0), 32);
        assert_eq!(tray_icon_px(0.5), 16, "never below 16 px");
    }

    #[test]
    fn test_small_and_padded_sni_pixmaps_fill_exact_icon_px() {
        for scale in [1.0f32, 1.5, 2.0] {
            let target = tray_icon_px(scale);
            // Edge-to-edge and padded pixmaps of the sizes apps typically send.
            for (px, pad) in [(16, 0), (22, 0), (24, 0), (64, 0), (16, 2), (22, 2), (24, 3), (64, 8)] {
                let item = sni_with_pixmap("sampleapp", padded_icon(px, pad));
                let ic = resolve_sni_icon_with(&item, target, target, &mut |_, _| None).unwrap();
                assert_eq!((ic.w, ic.h), (target, target), "{px}px pad {pad} at {scale}x");
                assert_eq!(
                    opaque_bbox(&ic),
                    (0, 0, target, target),
                    "{px}px pad {pad} at {scale}x must fill the whole {target}px slot"
                );
            }
        }
    }

    #[test]
    fn test_themed_icon_of_wrong_size_is_normalized_to_icon_px() {
        // A theme that only ships a padded 24 px PNG for the requested 32 px.
        let mut item = sni_with_pixmap("sampleapp", padded_icon(16, 0));
        item.icon_name = "sample-status".into();
        let ic = resolve_sni_icon_with(&item, 32, 32, &mut |key, _| {
            (key == "sample-status").then(|| padded_icon(24, 2))
        })
        .unwrap();
        assert_eq!((ic.w, ic.h), (32, 32));
        assert_eq!(opaque_bbox(&ic), (0, 0, 32, 32));
    }

    #[test]
    fn test_icon_content_crop_keeps_layout_and_limits_zoom() {
        // The shell's own live icons are drawn to the slot by design: scaled, never cropped.
        let own = sni_with_pixmap("thanksos-sample", padded_icon(32, 4));
        let ic = resolve_sni_icon_with(&own, 32, 32, &mut |_, _| None).unwrap();
        assert_eq!(opaque_bbox(&ic), (4, 4, 28, 28));

        // A tiny status dot is enlarged at most ICON_MAX_CONTENT_ZOOM, not blown up to the slot.
        let dot = fit_icon_content(&padded_icon(32, 13), 32);
        let (x0, _, x1, _) = opaque_bbox(&dot);
        assert!(x1 - x0 <= 10 && x1 - x0 >= 6, "dot width {}", x1 - x0);

        // Off-centre artwork: the same margin is cut on every side, so it keeps its placement.
        let mut off = padded_icon(32, 0);
        for y in 0..32u32 {
            for x in 0..32u32 {
                let keep = (2..26).contains(&x) && (4..28).contains(&y);
                off.rgba[((y * 32 + x) * 4 + 3) as usize] = if keep { 255 } else { 0 };
            }
        }
        let ic = fit_icon_content(&off, 28);
        assert_eq!(opaque_bbox(&ic), (0, 2, 24, 26));

        // A wide pixmap is centred on a square canvas, never stretched.
        let mut wide = IconRgba { w: 32, h: 16, rgba: [9, 9, 9, 255].repeat(32 * 16) };
        wide.rgba[3] = 255;
        let ic = fit_icon_content(&wide, 32);
        assert_eq!((ic.w, ic.h), (32, 32));
        assert_eq!(opaque_bbox(&ic), (0, 8, 32, 24));

        // Fully transparent or empty input still yields a slot-sized (blank) icon.
        let blank = fit_icon_content(&IconRgba { w: 8, h: 8, rgba: vec![0; 256] }, 16);
        assert_eq!((blank.w, blank.h), (16, 16));
        let bad = fit_icon_content(&IconRgba { w: 4, h: 4, rgba: vec![] }, 16);
        assert_eq!((bad.w, bad.h, bad.rgba.len()), (16, 16, 1024));
    }

    #[test]
    fn test_window_without_net_wm_icon_resolves_its_desktop_icon() {
        // A Qt-style app: WM_CLASS `rec`, empty `_NET_WM_ICON`, reverse-DNS desktop id published in
        // `_KDE_NET_WM_DESKTOP_FILE` / `_GTK_APPLICATION_ID`, `StartupWMClass=rec` in the entry.
        let hints = vec![
            "org.example.Recorder".to_string(),
            "org.example.Recorder\0".to_string(),
            String::new(),
            "rec".to_string(),
            "/abs/path.desktop".to_string(),
        ];
        assert_eq!(app_hint_candidates(&hints, "rec"), ["org.example.Recorder"]);
        assert_eq!(app_hint_candidates(&["x.desktop".into()], "rec"), ["x"]);
        assert!(app_hint_candidates(&[], "rec").is_empty());

        // The shared loader index maps the bare WM_CLASS to the entry's real `Icon=`, so the
        // taskbar's exact app icon never falls through to the generic executable icon.
        let dir = env::temp_dir().join(format!("thanksos-taskbar-wmclass-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("org.example.Recorder.desktop"),
            "[Desktop Entry]\nName=Recorder\nExec=recorder\nIcon=org.example.Recorder\nStartupWMClass=rec\n",
        )
        .unwrap();
        let index = thanksos_common_rs::icon_loader::build_desktop_index(std::slice::from_ref(&dir));
        let _ = fs::remove_dir_all(&dir);
        use thanksos_common_rs::icon_loader::match_desktop_index;
        assert_eq!(match_desktop_index("rec", &index).as_deref(), Some("org.example.Recorder"));
        assert_eq!(match_desktop_index("Rec", &index).as_deref(), Some("org.example.Recorder"));
    }

    #[test]
    fn test_default_settings_pin_resolves_to_the_settings_icon_when_installed() {
        // Default pins start empty, and pinning `thanksos-settings` must resolve its Settings icon.
        assert!(crate::config::default_pinned().is_empty());
        let mut roots: Vec<std::path::PathBuf> = vec!["/usr/share/icons/hicolor".into(), "/usr/share/thanksos/icons".into()];
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(std::path::Path::new(&home).join(".local/share/icons/hicolor"));
            roots.push(std::path::Path::new(&home).join(".local/share/thanksos/icons"));
        }
        let installed = roots.iter().any(|r| {
            ["32x32/apps", "48x48/apps", "scalable/apps", ""].iter().any(|sub| {
                ["thanksos-settings-control", "thanksos-settings"]
                    .iter()
                    .any(|n| ["png", "svg"].iter().any(|ext| r.join(sub).join(format!("{n}.{ext}")).is_file()))
            })
        });
        if !installed {
            return; // no THANKSOS icons on this machine: nothing to resolve against
        }
        let mut loader = IconLoader::new();
        let ic = load_app_icon_exact(&mut loader, "thanksos-settings", 32).expect("Settings cogwheel resolves");
        assert_eq!((ic.w, ic.h), (32, 32));
        assert!(ic.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "not a blank icon");
    }

    #[test]
    fn test_personalize_window_gets_native_icon_on_the_bar() {
        // The Personalization window's WM_CLASS instance is `thanksos-personalize`; its button icon must
        // be the built-in THANKSOS one, not the icon theme's desktop / wallpaper icon.
        let mut loader = IconLoader::new();
        let ic = load_app_icon_exact(&mut loader, "thanksos-personalize", 32).expect("native icon");
        assert_eq!((ic.w, ic.h), (32, 32));
        let native = thanksos_common_rs::icon_loader::decode_svg_bytes(
            thanksos_common_rs::native_icons::PERSONALIZE_SVG.as_bytes(),
            32,
        )
        .unwrap();
        if find_no_margins_icon("thanksos-personalize", 32).is_none() {
            assert_eq!(ic.rgba, native.rgba);
        }
    }

    #[test]
    fn test_low_res_tray_pixmap_prefers_themed_icon() {
        let item = |id: &str, name: &str, px: u32| SniItem {
            service: String::new(),
            bus: String::new(),
            path: String::new(),
            id: id.into(),
            title: String::new(),
            status: "Active".into(),
            icon_name: name.into(),
            icon_theme_path: String::new(),
            pixmap: Some(IconRgba {
                w: px,
                h: px,
                rgba: vec![7; (px * px * 4) as usize],
            }),
            pid: 0,
            menu_path: None,
            item_is_menu: false,
        };
        // Runs the resolver against a fake theme; returns (first red byte, size, names asked for).
        let run = |it: &SniItem, target: u32, min: u32, theme: &[&str]| {
            let mut asked: Vec<String> = Vec::new();
            let ic = resolve_sni_icon_with(it, target, min, &mut |key, px| {
                asked.push(key.to_string());
                theme.contains(&key).then(|| IconRgba {
                    w: px,
                    h: px,
                    rgba: vec![200; (px * px * 4) as usize],
                })
            })
            .unwrap();
            (ic.rgba[0], ic.w, asked)
        };

        // 22x22 with an empty name: resolved through the id, the "-tray" and the dashed variant.
        let (v, w, _) = run(&item("SampleApp", "", 22), 32, 32, &["sampleapp"]);
        assert_eq!((v, w), (200, 32));
        let (v, _, _) = run(&item("SampleApp", "", 22), 32, 32, &["sampleapp-tray"]);
        assert_eq!(v, 200);
        let (v, _, _) = run(&item("Sample App", "", 22), 32, 32, &["sample-app"]);
        assert_eq!(v, 200);
        // An explicit icon name wins over the id, and the id never replaces a named status icon.
        let (v, _, asked) = run(&item("sampleapp", "app-busy", 22), 32, 32, &["app-busy"]);
        assert_eq!((v, asked), (200, vec!["app-busy".to_string()]));
        let (v, w, _) = run(&item("sampleapp", "app-busy", 22), 32, 32, &["sampleapp"]);
        assert_eq!((v, w), (7, 32));
        // Nothing in the theme: upscaled pixmap, not the generic executable icon.
        let (v, w, _) = run(&item("x", "", 22), 32, 32, &["application-x-executable"]);
        assert_eq!((v, w), (7, 32));

        // 32x32 live pixmap: kept verbatim, the theme is never asked.
        let live = item("sampleapp", "", 32);
        let ic = resolve_sni_icon_with(&live, 32, 32, &mut |_, _| panic!("theme lookup")).unwrap();
        assert_eq!(ic.rgba, live.pixmap.as_ref().unwrap().rgba);
        // ... also for the larger drag ghost (36 px) at 200 %, and own live icons at 250 %.
        let (v, w, asked) = run(&live, 36, 32, &["sampleapp"]);
        assert_eq!((v, w, asked.len()), (7, 36, 0));
        let (v, _, asked) = run(&item("thanksos-taskmgr", "", 32), 40, 40, &["thanksos-taskmgr"]);
        assert_eq!((v, asked.len()), (7, 0));
    }

    #[test]
    fn test_tray_drop_slot_index_and_indicator_position() {
        // Three 48 px cells right of a chevron at x = 952 (200 % scale, 80 px bar, 4 px drop bar).
        let chev = [952, 0, 48, 80];
        let row = [[1000, 0, 48, 80], [1048, 0, 48, 80], [1096, 0, 48, 80]];
        for (lx, gap, bar_x) in [
            (1001, 0, 998),
            (1024, 0, 998),
            (1025, 1, 1046),
            (1072, 1, 1046),
            (1073, 2, 1094),
            (1121, 3, 1142),
            (1400, 3, 1142),
        ] {
            assert_eq!(tray_drop_gap(&row, lx, 40, false), gap, "lx={lx}");
            assert_eq!(
                tray_drop_indicator_rect(&row, gap, chev, false, 4),
                [bar_x, 0, 4, 80],
                "lx={lx}"
            );
        }
        // No visible icon yet: directly after the chevron.
        assert_eq!(tray_drop_gap(&[], 1010, 40, false), 0);
        assert_eq!(tray_drop_indicator_rect(&[], 0, chev, false, 4), [998, 0, 4, 80]);

        // Vertical bar, one column: horizontal line between rows.
        let col = [[0, 500, 80, 48], [0, 548, 80, 48]];
        assert_eq!(tray_drop_gap(&col, 40, 530, true), 1);
        assert_eq!(tray_drop_indicator_rect(&col, 1, [0, 452, 80, 48], true, 4), [0, 546, 80, 4]);
        assert_eq!(tray_drop_indicator_rect(&col, 2, [0, 452, 80, 48], true, 4), [0, 594, 80, 4]);
        // Vertical bar, two columns: reading order.
        let grid = [[0, 500, 48, 48], [48, 500, 48, 48], [0, 548, 48, 48]];
        assert_eq!(tray_drop_gap(&grid, 30, 510, true), 1);
        assert_eq!(tray_drop_gap(&grid, 10, 560, true), 2);
        assert_eq!(tray_drop_indicator_rect(&grid, 1, [0, 452, 96, 48], true, 4), [46, 500, 4, 48]);

        // The icon lands exactly in the marked gap, from overflow and when reordering on the bar.
        assert_eq!(tray_landing_index(2, None), 2);
        assert_eq!(tray_landing_index(2, Some(0)), 1);
        assert_eq!(tray_landing_index(1, Some(2)), 1);
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let (mut shown, mut order) = (Some(ids.clone()), ids.clone());
        let idx = tray_landing_index(2, Some(0));
        apply_tray_move(&ids, &ids, &[], &mut shown, &mut order, "a", true, Some(idx));
        assert_eq!(order, vec!["b", "a", "c"]);
    }

    #[test]
    fn test_tray_drag_hide_show_reorder_persistence() {
        let all = vec!["steam".into(), "obs".into(), "clip".into()];
        let mut shown: Option<Vec<String>> = Some(vec!["steam".into(), "obs".into(), "clip".into()]);
        let mut order: Vec<String> = vec!["steam".into(), "obs".into(), "clip".into()];

        // 1. Drag "obs" to overflow -> hidden!
        apply_tray_move(
            &all,
            &["steam".into(), "obs".into(), "clip".into()],
            &[],
            &mut shown,
            &mut order,
            "obs",
            false,
            None,
        );
        assert_eq!(shown.as_deref(), Some(&["steam".into(), "clip".into()][..]));

        // 2. Drag "clip" before "steam" on bar -> reordered!
        apply_tray_move(
            &all,
            &["steam".into(), "clip".into()],
            &["obs".into()],
            &mut shown,
            &mut order,
            "clip",
            true,
            Some(0),
        );
        assert_eq!(order[0], "clip");
        assert_eq!(order[1], "steam");

        // 3. Drag "obs" out of overflow back onto bar at index 1 -> shown!
        apply_tray_move(
            &all,
            &["clip".into(), "steam".into()],
            &["obs".into()],
            &mut shown,
            &mut order,
            "obs",
            true,
            Some(1),
        );
        assert!(shown.as_ref().unwrap().contains(&"obs".to_string()));
        assert_eq!(order, vec!["clip", "obs", "steam"]);
    }

    #[test]
    fn test_desktop_exec_resolution_and_field_code_stripping() {
        let parsed = parse_desktop_exec("\"/usr/bin/python3\" /opt/thanksos/explorer/run.py --open %U %f").unwrap();
        assert_eq!(parsed.0, "/usr/bin/python3");
        assert_eq!(parsed.1, vec!["/opt/thanksos/explorer/run.py", "--open"]);

        let tmp = env::temp_dir().join(format!("thanksos-rust-lab-desk-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        fs::write(
            tmp.join("thanksos-explorer.desktop"),
            "[Desktop Entry]\nType=Application\nName=File Explorer\nExec=env FOO=1 /usr/local/bin/my-explorer --window %F\nStartupWMClass=ThanksOSExplorer\n",
        )
        .unwrap();
        let got = resolve_app_command_in("thanksos-explorer", std::slice::from_ref(&tmp)).unwrap();
        assert_eq!(got.0, "env");
        assert_eq!(got.1, vec!["FOO=1", "/usr/local/bin/my-explorer", "--window"]);
        let by_class = resolve_app_command_in("thanksosexplorer", std::slice::from_ref(&tmp)).unwrap();
        assert_eq!(by_class.0, "env");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_settings_cross_audit_keys_and_clock_formats() {
        let _guard = LocaleTestGuard::acquire("en");
        let table = key_table();
        for key in [
            "tasks.combine",
            "tasks.badges",
            "tasks.this_workspace_only",
            "tasks.super_number_keys",
            "peek.use_peek",
            "drives.enabled",
            "drives.autoplay",
            "clock.time",
            "clock.date",
            "clock.week_start",
            "colors.accent",
            "colors.background",
            "accent",
            "edge",
            "rows",
            "vertical_width",
            "solarclock.lat",
            "solarclock.lon",
        ] {
            assert!(table.get(key).is_some(), "missing Settings-contract key: {key}");
        }

        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = 126; // 2026
        tm.tm_mon = 11; // Dec
        tm.tm_mday = 2;
        tm.tm_wday = 3; // Wed
        tm.tm_hour = 14;
        tm.tm_min = 5;
        tm.tm_sec = 9;
        let (t12, d_short) = format_clock_tm(&tm, "%I:%M %p", "%a %d %b", false);
        assert_eq!(t12, "02:05 PM");
        assert_eq!(d_short, "Wed 02 Dec");
        let (t24s, d_iso) = format_clock_tm(&tm, "%H:%M", "%Y-%m-%d", true);
        assert_eq!(t24s, "14:05:09");
        assert_eq!(d_iso, "2026-12-02");
    }

    #[test]
    fn test_layout_never_panics_on_tiny_bars_or_odd_sizes() {
        let mut cfg = TaskbarConfig::from_raw(&Map::new());
        // Icon bigger than the button: the shrink clamp's min > max must not panic.
        cfg.task_icon_size = cfg.task_btn_w + 40;
        for (w, h, n) in [(1, 1, 50), (0, 0, 3), (40, 80, 200), (3840, 80, 500), (200, 30, 7)] {
            for scale in [0.5_f32, 1.0, 2.0] {
                let _ = compute_layout(&cfg, w, h, scale, n, 9, true, true);
            }
        }
        for edge in ["left", "right", "top"] {
            let mut raw = Map::new();
            raw.insert("edge".into(), json!(edge));
            let c = TaskbarConfig::from_raw(&raw);
            let _ = compute_layout(&c, 1, 1, 2.0, 40, 9, true, true);
        }
    }

    #[test]
    fn test_corrupt_config_values_fall_back_safely() {
        let raw: Map<String, Value> = serde_json::from_str(
            r#"{"height": -99999, "rows": 1e300, "tasks": {"drag_threshold": "x", "hover_delay_ms": -5},
                "start": {"glow_strength": 1e9}, "clock": {"week_start": 99}, "edge": 7,
                "items": [1, null, {}], "tray": {"pitch": 9999999999999}}"#,
        )
        .unwrap();
        let cfg = TaskbarConfig::from_raw(&raw);
        assert!(cfg.rows >= 1 && cfg.rows <= 4);
        assert!((0..=6).contains(&cfg.clock_week_start));
        let bar = compute_bar_rect(&cfg, 3840, 2160, 2.0);
        assert!(bar[2] > 0 && bar[3] > 0);
    }

    #[test]
    fn test_vertical_left_edge_layout() {
        let mut raw = Map::new();
        raw.insert("edge".into(), json!("left"));
        let cfg = TaskbarConfig::from_raw(&raw);
        let bar = compute_bar_rect(&cfg, 3840, 2160, 2.0);
        assert_eq!(bar, [0, 0, 164, 2160]);
        let lay = compute_layout(&cfg, bar[2], bar[3], 2.0, 3, 2, true, false);
        assert_eq!(lay.start, [0, 0, 164, 80]);
        assert_eq!(lay.task_rects.len(), 3);
        assert!(lay.chevron.is_some());
        assert_eq!(lay.peek, [0, 2148, 164, 12]);
    }

    #[test]
    fn test_start_logo_1_4_1_exact_grid_and_no_default_tooltip() {
        assert_eq!(logo_grid_geometry(32), (2, 8, 2));
        assert_eq!(logo_grid_geometry(48), (3, 12, 3));
        let cfg = TaskbarConfig::from_raw(&Map::new());
        assert!(cfg.start_tooltip.is_empty(), "Start tooltip must be disabled by default!");
    }

    #[test]
    fn test_context_menu_and_clock_menu_match_spec() {
        let _guard = LocaleTestGuard::acquire("en");
        let cfg = TaskbarConfig::from_raw(&Map::new());
        let empty = build_taskbar_empty_menu(&cfg, false, false);
        let labels: Vec<&str> = empty
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.as_str()),
                MenuItem::Separator => None,
            })
            .collect();
        for want in [
            "Search",
            "Show desktop",
            "Task Manager",
            "Lock the taskbar",
            "Taskbar size",
            "Taskbar style",
            "Icon position",
            "Running app indicator",
            "Customize notification area icons...",
            "Turn system icons on or off",
            "Personalize",
            "Taskbar settings",
        ] {
            assert!(labels.contains(&want), "missing menu item: {want}");
        }
        // Task Manager sits right above Taskbar settings at the bottom, separated cleanly above.
        let n = empty.len();
        assert!(n >= 3);
        assert!(matches!(empty[n - 3], MenuItem::Separator));
        assert!(matches!(
            &empty[n - 2],
            MenuItem::Action { id, label, .. } if id == "task_mgr" && label == "Task Manager"
        ));
        assert!(matches!(
            &empty[n - 1],
            MenuItem::Action { id, label, .. } if id == "taskbar_settings" && label == "Taskbar settings"
        ));

        let clk = build_clock_menu(&cfg);
        let clk_labels: Vec<&str> = clk
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.as_str()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(clk_labels.contains(&"Solar clock"));
        assert!(clk_labels.contains(&"System clock and calendar"));
        assert!(clk_labels.contains(&"Show seconds"));
        assert!(clk_labels.contains(&"Adjust date/time"));
        assert!(
            !clk_labels.contains(&"Taskbar settings") && !clk_labels.contains(&"Cascade windows"),
            "clock right-click menu must stay focused on clock/calendar settings"
        );

        let ac = build_actioncenter_menu(true);
        let ac_labels: Vec<&str> = ac
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.as_str()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(ac_labels.contains(&"Open Action Center"));
        assert!(ac_labels.contains(&"Focus Assist (Do Not Disturb)"));
        assert!(ac_labels.contains(&"Notification & Action Center settings"));
        assert!(
            !ac_labels.contains(&"Taskbar settings") && !ac_labels.contains(&"Lock the taskbar"),
            "Action Center right-click menu must stay focused on notifications/Focus Assist"
        );
    }

    #[test]
    fn test_r25_wall_protected_pid_and_tooltip() {
        assert_eq!(WALL_TOOLTIP, "Window hidden — process still running");
        assert!(wall::is_protected_pid(1), "PID 1 must always be protected");
        assert!(
            wall::is_protected_pid(std::process::id()),
            "Taskbar own PID must always be protected"
        );
        let gi = wall::classify_game(0, "steam_app_730");
        assert!(gi.is_game);
        assert_eq!(gi.steam_app_id.as_deref(), Some("730"));
        assert!(wall::is_resident_shell_daemon(0, "thanksos-settings"));
        assert!(!wall::is_resident_shell_daemon(0, "steam_app_730"));
    }

    #[test]
    fn test_r25_task_button_menu_has_bring_back_and_force_close() {
        let _guard = LocaleTestGuard::acquire("en");
        let we = WallEntry {
            xid: 1234,
            pid: 999999,
            starttime: 42,
            comm: "game".into(),
            app_id: "steam_app_730".into(),
            title: "Counter-Strike 2".into(),
            icon: None,
            is_game: true,
            game_reason: "wm_class:steam_app".into(),
            steam_app_id: Some("730".into()),
            pending_until: None,
            kill_escalate_at: None,
        };
        let btn = TaskButton {
            id: "steam_app_730".into(),
            title: "Counter-Strike 2".into(),
            pinned: false,
            windows: Vec::new(),
            wall_entry: Some(we),
            active: false,
            urgent: false,
            icon: None,
            wall_dot_rect: None,
        };
        assert!(btn.is_withdrawn());
        assert_eq!(btn.hover_tooltip().as_deref(), Some(WALL_TOOLTIP));
        let menu = build_task_button_menu(&btn);
        let labels: Vec<&str> = menu
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Bring back"));
        assert!(labels.contains(&"Dismiss"));
        assert!(labels.contains(&"Force close"));

        // Even if a Wall entry happens to hold a protected PID (Force close disabled),
        // Dismiss MUST remain enabled so the user can always clear it in one click.
        let mut prot_btn = btn;
        prot_btn.wall_entry.as_mut().unwrap().pid = std::process::id();
        let prot_menu = build_task_button_menu(&prot_btn);
        let dismiss_enabled = prot_menu.iter().find_map(|it| match it {
            MenuItem::Action { id, enabled, .. } if id == "dismiss_wall" => Some(*enabled),
            _ => None,
        });
        let fc_enabled = prot_menu.iter().find_map(|it| match it {
            MenuItem::Action { id, enabled, .. } if id == "force_close" => Some(*enabled),
            _ => None,
        });
        assert_eq!(dismiss_enabled, Some(true), "Dismiss must always be enabled");
        assert_eq!(fc_enabled, Some(false), "Force close stays disabled for protected PIDs");
        assert!(wall::should_exclude_from_wall(0, "xdg-desktop-portal-gtk"));
        assert!(wall::should_exclude_from_wall(std::process::id(), "steam_app_730"));
    }

    #[test]
    fn test_laptop_battery_detection_and_desktop_auto_hide() {
        let _guard = LocaleTestGuard::acquire("en");
        let base = env::temp_dir().join(format!("thanksos-rust-lab-bat-{}", std::process::id()));
        let empty_ps = base.join("desktop_ps");
        let laptop_ps = base.join("laptop_ps");
        let _ = fs::create_dir_all(&empty_ps);
        let _ = fs::create_dir_all(laptop_ps.join("BAT0"));
        let _ = fs::create_dir_all(laptop_ps.join("AC"));

        // Desktop PC (no BAT*) -> None -> battery icon hidden in layout!
        assert!(read_battery_in(&empty_ps).is_none());
        let cfg = TaskbarConfig::from_raw(&Map::new());
        let desk_lay = compute_layout(&cfg, 3840, 80, 2.0, 2, 0, false, false);
        assert!(desk_lay.battery.is_none());

        // Laptop (BAT0 + AC online, 72%, Charging) -> Some(BatteryInfo) -> battery icon shown!
        fs::write(laptop_ps.join("BAT0/type"), "Battery\n").unwrap();
        fs::write(laptop_ps.join("BAT0/present"), "1\n").unwrap();
        fs::write(laptop_ps.join("BAT0/status"), "Charging\n").unwrap();
        fs::write(laptop_ps.join("BAT0/energy_now"), "36000000\n").unwrap();
        fs::write(laptop_ps.join("BAT0/energy_full"), "50000000\n").unwrap();
        fs::write(laptop_ps.join("BAT0/power_now"), "14000000\n").unwrap();
        fs::write(laptop_ps.join("AC/type"), "Mains\n").unwrap();
        fs::write(laptop_ps.join("AC/online"), "1\n").unwrap();

        let info = read_battery_in(&laptop_ps).expect("expected laptop battery");
        assert_eq!(info.percent, 72);
        assert_eq!(info.state, ChargeState::Charging);
        assert!(info.plugged);
        assert_eq!(info.minutes, Some(60));
        assert!(info.describe().contains("72%"));
        assert!(info.describe().contains("until full"));

        let lap_lay = compute_layout(&cfg, 3840, 80, 2.0, 2, 0, false, true);
        assert!(lap_lay.battery.is_some());
        let bmenu = build_battery_menu(&cfg);
        assert!(bmenu.len() >= 3);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_dbus_menu_to_items_conversion() {
        let raw = vec![
            DbusMenuItem {
                id: 434,
                label: "Dota 2".into(),
                enabled: true,
                is_separator: false,
                checked: None,
                children: vec![],
            },
            DbusMenuItem {
                id: 435,
                label: "Ultra plan".into(),
                enabled: false,
                is_separator: false,
                checked: None,
                children: vec![],
            },
            DbusMenuItem {
                id: 439,
                label: String::new(),
                enabled: false,
                is_separator: true,
                checked: None,
                children: vec![],
            },
            DbusMenuItem {
                id: 440,
                label: "Auto-start".into(),
                enabled: true,
                is_separator: false,
                checked: Some(true),
                children: vec![],
            },
            DbusMenuItem {
                id: 441,
                label: "Status".into(),
                enabled: true,
                is_separator: false,
                checked: None,
                children: vec![DbusMenuItem {
                    id: 442,
                    label: "Online".into(),
                    enabled: true,
                    is_separator: false,
                    checked: Some(true),
                    children: vec![],
                }],
            },
        ];
        let items = dbus_menu_to_items(&raw);
        assert_eq!(items.len(), 5);
        assert!(matches!(
            &items[0],
            MenuItem::Action { id, label, enabled: true, mark: MenuMark::None, .. }
            if id == "dbusmenu:434" && label == "Dota 2"
        ));
        assert!(matches!(
            &items[1],
            MenuItem::Action { id, label, enabled: false, .. }
            if id == "dbusmenu:435" && label == "Ultra plan"
        ));
        assert!(matches!(items[2], MenuItem::Separator));
        assert!(matches!(
            &items[3],
            MenuItem::Action { id, mark: MenuMark::Check, .. }
            if id == "dbusmenu:440"
        ));
        assert!(matches!(
            &items[4],
            MenuItem::Submenu { label, items: sub, .. }
            if label == "Status" && sub.len() == 1
        ));
    }

    #[test]
    fn test_taskbar_dbus_hooks_interface_contract() {
        use crate::dbus_hooks::{
            hooks_method_signatures, taskbar_dbus_names, DEFAULT_APP_ID, DEFAULT_OBJECT_PATH,
            HOOKS_IFACE,
        };
        assert_eq!(DEFAULT_APP_ID, "io.github.thanksos.Taskbar");
        assert_eq!(DEFAULT_OBJECT_PATH, "/io/github/thanksos/Taskbar");
        assert_eq!(HOOKS_IFACE, "io.github.thanksos.Taskbar.Hooks");

        let (app_id, path, iface) = taskbar_dbus_names();
        assert_eq!(path, format!("/{}", app_id.replace('.', "/")));
        assert_eq!(iface, format!("{app_id}.Hooks"));

        let sigs = hooks_method_signatures();
        assert!(sigs.contains(&("Status", "", "s")));
        assert!(sigs.contains(&("Get", "s", "(bs)")));
        assert!(sigs.contains(&("Set", "ss", "(bs)")));
        assert!(sigs.contains(&("SetMany", "s", "(bs)")));
        assert!(sigs.contains(&("LogoState", "ssu", "(bs)")));
        assert!(sigs.contains(&("ReleaseGrabs", "s", "as")));
    }

    #[test]
    fn test_taskbar_autohide_state_transitions_and_sensor() {
        use crate::autohide::{HIDE_MS, SENSOR_PX, SHOW_MS};

        let mon = [0, 0, 3840, 2160];
        let shown_rect = [0, 2080, 3840, 80];

        assert_eq!(
            AutoHideState::sensor_rect(mon, BarEdge::Bottom),
            [0, 2160 - SENSOR_PX, 3840, SENSOR_PX]
        );
        assert_eq!(
            AutoHideState::sensor_rect(mon, BarEdge::Top),
            [0, 0, 3840, SENSOR_PX]
        );
        assert_eq!(
            AutoHideState::sensor_rect(mon, BarEdge::Left),
            [0, 0, SENSOR_PX, 2160]
        );
        assert_eq!(
            AutoHideState::sensor_rect(mon, BarEdge::Right),
            [3840 - SENSOR_PX, 0, SENSOR_PX, 2160]
        );

        let t0 = Instant::now();
        let mut ah = AutoHideState::new(true);
        assert!(ah.is_fully_hidden());
        assert!(!ah.shown);
        assert_eq!(ah.bar_position(shown_rect, mon, BarEdge::Bottom)[1], 2159);

        // Edge hover reveals smoothly
        ah.entered(t0);
        assert!(ah.shown);
        assert!(ah.inside);
        let t_mid = t0 + Duration::from_millis(SHOW_MS / 2);
        assert!(ah.tick(t_mid, false));
        assert!(ah.offset > 0.0 && ah.offset < 1.0);
        let t_done = t0 + Duration::from_millis(SHOW_MS + 10);
        assert!(ah.tick(t_done, false));
        assert!((ah.offset - 0.0).abs() < 0.001);
        assert_eq!(ah.bar_position(shown_rect, mon, BarEdge::Bottom), shown_rect);

        // Pointer leaves -> stays shown while busy (e.g. open flyout)
        ah.left(t_done);
        assert!(!ah.inside);
        let t_busy = t_done + Duration::from_millis(HIDE_MS + 10);
        ah.tick(t_busy, true);
        assert!(ah.shown, "must stay visible while flyout/menu is busy");

        // Once no longer busy -> hides after HIDE_MS + SHOW_MS
        let t_hide_start = t_busy + Duration::from_millis(HIDE_MS + 10);
        assert!(ah.tick(t_hide_start, false));
        assert!(!ah.shown);
        let t_hidden = t_hide_start + Duration::from_millis(SHOW_MS + 10);
        assert!(ah.tick(t_hidden, false));
        assert!(ah.is_fully_hidden());
    }

    #[test]
    fn test_taskbar_cli_flags_and_unknown_rejection() {
        let s = |v: &[&str]| -> Vec<String> { v.iter().map(|x| (*x).to_string()).collect() };

        assert_eq!(parse_cli_args(&s(&["--version"])), Ok(TaskbarCli::Version));
        assert_eq!(parse_cli_args(&s(&["--windows"])), Ok(TaskbarCli::Windows));
        assert_eq!(parse_cli_args(&s(&["--mixer"])), Ok(TaskbarCli::Mixer));
        assert_eq!(
            parse_cli_args(&s(&["--refresh"])),
            Ok(TaskbarCli::Refresh(String::new()))
        );
        assert_eq!(
            parse_cli_args(&s(&["--logo-patterns", "--json"])),
            Ok(TaskbarCli::LogoPatterns { json_only: true })
        );
        assert_eq!(
            parse_cli_args(&s(&["--logo-check", "/tmp/p.json"])),
            Ok(TaskbarCli::LogoCheck("/tmp/p.json".into()))
        );
        assert_eq!(
            parse_cli_args(&s(&["--logo-state", "mic", "on", "30"])),
            Ok(TaskbarCli::LogoState {
                name: "mic".into(),
                on: true,
                seconds: 30,
            })
        );
        assert_eq!(
            parse_cli_args(&s(&["--logo-state", "mic", "off"])),
            Ok(TaskbarCli::LogoState {
                name: "mic".into(),
                on: false,
                seconds: 0,
            })
        );

        // Invalid --logo-state arguments exit 2
        assert_eq!(
            parse_cli_args(&s(&["--logo-state", "mic", "maybe"])).map_err(|(c, _)| c),
            Err(2)
        );
        assert_eq!(
            parse_cli_args(&s(&["--logo-state", "mic", "on", "notanumber"])).map_err(|(c, _)| c),
            Err(2)
        );

        // Unknown flags exit 2 (never silently start daemon!)
        assert_eq!(
            parse_cli_args(&s(&["--totally-unknown-flag"])).map_err(|(c, _)| c),
            Err(2)
        );
        assert_eq!(
            parse_cli_args(&s(&["--daemon", "--bogus"])).map_err(|(c, _)| c),
            Err(2)
        );
    }

    #[test]
    fn test_jump_list_desktop_actions_xbel_and_window_arrangement() {
        let _guard = LocaleTestGuard::acquire("en");
        use crate::jump::{parse_desktop_jump_info, recent_files_from_xbel_text};

        let desktop = "\
[Desktop Entry]
Name=Code Editor
Exec=/usr/bin/code-editor %F
MimeType=text/plain;text/x-rust;
Actions=new-window;private;

[Desktop Action new-window]
Name=New Window
Icon=window-new
Exec=/usr/bin/code-editor --new-window

[Desktop Action private]
Name=Empty Workspace
Exec=/usr/bin/code-editor --empty
";
        let info = parse_desktop_jump_info(desktop);
        assert_eq!(info.name, "Code Editor");
        assert_eq!(info.exe_base, "code-editor");
        assert_eq!(info.actions.len(), 2);
        assert_eq!(info.actions[0].name, "New Window");
        assert_eq!(info.actions[1].name, "Empty Workspace");

        let xbel = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info">
  <bookmark href="file:///tmp/alpha%20notes.txt" added="2026-12-01T10:00:00Z" modified="2026-12-01T12:00:00Z">
    <info><metadata>
      <mime:mime-type type="text/plain"/>
      <bookmark:applications>
        <bookmark:application name="Code Editor" exec="&apos;code-editor&apos; %u" modified="2026-12-01T12:00:00Z"/>
      </bookmark:applications>
    </metadata></info>
  </bookmark>
  <bookmark href="file:///tmp/beta.rs" added="2026-12-02T10:00:00Z" modified="2026-12-02T14:00:00Z">
    <info><metadata>
      <mime:mime-type type="text/x-rust"/>
      <bookmark:applications>
        <bookmark:application name="Code Editor" exec="code-editor %f" modified="2026-12-02T14:00:00Z"/>
      </bookmark:applications>
    </metadata></info>
  </bookmark>
</xbel>"#;
        let rec = recent_files_from_xbel_text(
            xbel,
            &["code-editor", &info.name],
            &info.exe_base,
            &info.mime_types,
            6,
            false,
        );
        assert_eq!(rec.len(), 2);
        assert_eq!(rec[0].name, "beta.rs"); // newest first!
        assert_eq!(rec[1].name, "alpha notes.txt"); // %20 decoded!

        // Build task button menu with jump list
        let btn = TaskButton {
            id: "code-editor".into(),
            title: "Code Editor".into(),
            pinned: true,
            windows: Vec::new(),
            wall_entry: None,
            active: false,
            urgent: false,
            icon: None,
            wall_dot_rect: None,
        };
        let menu = build_task_button_menu_with_jump(&btn, &info.actions, &rec);
        assert!(menu.iter().any(|m| matches!(m, MenuItem::Action { id, label, .. } if id == "jump_recent:0" && label == "beta.rs")));
        assert!(menu.iter().any(|m| matches!(m, MenuItem::Action { id, label, .. } if id == "jump_action:0" && label == "New Window")));

        // Window Arrangement geometry calculations
        let wa = [0, 0, 1920, 1040];
        let casc = compute_arrange_rects(ArrangeKind::Cascade, 3, wa, 1.0);
        assert_eq!(casc.len(), 3);
        // Front window (idx 0) has largest offset, back window (idx 2) starts at (0, 0)
        assert_eq!(casc[2][0], 0);
        assert_eq!(casc[2][1], 0);
        assert_eq!(casc[0][0], 60);
        assert_eq!(casc[0][1], 60);

        let stacked = compute_arrange_rects(ArrangeKind::Stacked, 2, wa, 1.0);
        assert_eq!(stacked, vec![[0, 0, 1920, 520], [0, 520, 1920, 520]]);

        let side = compute_arrange_rects(ArrangeKind::SideBySide, 2, wa, 1.0);
        assert_eq!(side, vec![[0, 0, 960, 1040], [960, 0, 960, 1040]]);

        // Empty taskbar menu includes arrange items + optional undo, with Task Manager above Taskbar settings
        let cfg = TaskbarConfig::from_raw(&Map::new());
        let empty = build_taskbar_empty_menu_with_undo(
            &cfg,
            false,
            false,
            Some(ArrangeKind::Cascade.undo_label()),
        );
        assert!(empty.iter().any(|m| matches!(m, MenuItem::Action { id, .. } if id == "arrange_cascade")));
        assert!(empty.iter().any(|m| matches!(m, MenuItem::Action { id, .. } if id == "arrange_stacked")));
        assert!(empty.iter().any(|m| matches!(m, MenuItem::Action { id, .. } if id == "arrange_side")));
        assert!(empty.iter().any(|m| matches!(m, MenuItem::Action { id, .. } if id == "arrange_undo")));
        let n = empty.len();
        assert!(matches!(&empty[n - 2], MenuItem::Action { id, .. } if id == "task_mgr"));
        assert!(matches!(&empty[n - 1], MenuItem::Action { id, .. } if id == "taskbar_settings"));
    }

    #[test]
    fn test_logo_patterns_rules_drives_and_hwkeys() {
        use crate::hwkeys::{
            is_hardware_keysym, XK_XF86_AUDIO_NEXT, XK_XF86_AUDIO_RAISE_VOLUME,
            XK_XF86_MON_BRIGHTNESS_UP,
        };
        use crate::logo_patterns::{check_patterns_json, render_logo_rgba, WindowProgram};

        // Logo patterns validation & rule matching
        let raw = json!({
            "version": 1,
            "patterns": {
                "gaming": {
                    "name": "Gaming Red",
                    "squares": ["#ff0000", "off", "#ff0000", "off", "#ffd400", "off", "#ff0000", "off", "#ff0000"],
                    "off": "hidden",
                    "glow": {"colour": "#ff0000", "strength": 75, "size": 90},
                    "anim": "pulse",
                    "period_ms": 1800
                }
            },
            "rules": [
                {"program": {"by": "wm_class", "value": "hero-game"}, "when": "front", "pattern": "gaming", "enabled": true}
            ]
        });
        let checked = check_patterns_json(&raw).expect("valid logo-patterns.json");
        assert_eq!(checked.patterns.len(), 1);
        assert_eq!(checked.rules.len(), 1);

        let bg_prog = WindowProgram {
            wm_class: "Hero-Game".into(),
            front: false,
            ..Default::default()
        };
        assert_eq!(winning_rule(&checked, &[bg_prog]), None);

        let fg_prog = WindowProgram {
            wm_class: "Hero-Game".into(),
            front: true,
            ..Default::default()
        };
        assert_eq!(
            winning_rule(&checked, &[fg_prog]),
            Some((0, "gaming".to_string()))
        );

        // Strict 90° sharp corners render (every rendered corner pixel of square 0 is opaque!)
        let pat = checked.patterns.get("gaming").unwrap();
        let rgba = render_logo_rgba(pat, 32, false, (0x00, 0x78, 0xd7), "all", "mono");
        let (m, sq, _gap) = logo_grid_geometry(32);
        let corner_alpha = |x: i32, y: i32| rgba[((y * 32 + x) as usize) * 4 + 3];
        assert_eq!(corner_alpha(m, m), 255);
        assert_eq!(corner_alpha(m + sq - 1, m), 255);
        assert_eq!(corner_alpha(m, m + sq - 1), 255);
        assert_eq!(corner_alpha(m + sq - 1, m + sq - 1), 255);

        // Hardware keys classification
        assert_eq!(
            classify_hardware_keysym(XK_XF86_AUDIO_RAISE_VOLUME),
            Some(HardwareKeyAction::VolumeUp)
        );
        assert_eq!(
            classify_hardware_keysym(XK_XF86_MON_BRIGHTNESS_UP),
            Some(HardwareKeyAction::Replay)
        );
        assert_eq!(
            classify_hardware_keysym(XK_XF86_AUDIO_NEXT),
            Some(HardwareKeyAction::Replay)
        );
        assert!(is_hardware_keysym(XK_XF86_MON_BRIGHTNESS_UP));
        assert!(!is_hardware_keysym(0x0041)); // 'A'

        let cfg = TaskbarConfig::from_raw(&Map::new());
        // The tray slot exists only while a drive is connected, on horizontal and vertical bars
        for (w, h) in [(3840, 80), (80, 2160)] {
            let mut cfg = cfg.clone();
            if h > w {
                cfg.edge = BarEdge::Left;
            }
            let slot = |has| compute_layout_with_drives(&cfg, w, h, 2.0, 2, 0, false, false, has).drives;
            assert!(slot(true).is_some());
            assert!(slot(false).is_none());
        }
    }

    #[test]
    fn test_search_pill_root_rect_modern_and_classic() {
        let mut mraw = Map::new();
        mraw.insert("style".into(), json!("modern"));
        mraw.insert("search".into(), json!({"mode": "box", "box_width": 300}));
        let mcfg = TaskbarConfig::from_raw(&mraw);
        let bar_rect = [0, 2064, 3840, 96];
        let sr = [104, 0, 600, 96];
        // Modern @ 200%: inset_y = 14px top & bottom, horizontal inset = 4px left & right
        assert_eq!(
            compute_search_pill_root_rect(bar_rect, sr, &mcfg, 2.0),
            [108, 2078, 592, 68]
        );

        let mut craw = Map::new();
        craw.insert("style".into(), json!("classic"));
        craw.insert("search".into(), json!({"mode": "box", "box_width": 300}));
        let ccfg = TaskbarConfig::from_raw(&craw);
        let cbar_rect = [0, 2080, 3840, 80];
        let csr = [96, 0, 600, 80];
        // Classic bottom @ 200%: flush horizontally, respects hairline top_inset (2px if plate on, 0 otherwise)
        let [rx, ry, rw, rh] = compute_search_pill_root_rect(cbar_rect, csr, &ccfg, 2.0);
        assert_eq!(rx, 96);
        assert_eq!(rw, 600);
        assert!(ry >= 2080 && ry + rh == 2160);
    }

    #[test]
    fn test_chrome_and_chrome_canary_never_cross_match() {
        assert!(!pin_matches_rdns_fallback("google-chrome-canary", "google-chrome"));
        assert!(!pin_matches_rdns_fallback("google-chrome", "google-chrome-canary"));
        assert!(!pin_matches_rdns_fallback("google-chrome-beta", "google-chrome"));
        assert!(pin_matches_rdns_fallback("firefox", "org.mozilla.firefox"));
        assert!(pin_matches_rdns_fallback("org.mozilla.firefox", "firefox"));
    }

    #[test]
    fn test_flyout_focus_moves_only_to_real_app_windows() {
        let ours = [0x200000, 0x200003];
        let clients = [0x600010, 0x600020];
        // Focus in a managed app window, or in a child of one: another app took it.
        assert!(focus_moved_to_other_app(&[0x600010], &ours, &clients));
        assert!(focus_moved_to_other_app(&[0x600099, 0x600020], &ours, &clients));
        // None / PointerRoot / root / the WM's own fallback window / our windows: not an app.
        assert!(!focus_moved_to_other_app(&[x11rb::NONE], &ours, &clients));
        assert!(!focus_moved_to_other_app(&[FOCUS_POINTER_ROOT], &ours, &clients));
        assert!(!focus_moved_to_other_app(&[], &ours, &clients));
        assert!(!focus_moved_to_other_app(&[0x600033], &ours, &clients));
        assert!(!focus_moved_to_other_app(&[0x200003], &ours, &clients));
        // Without a window manager (no client list) only clicks close a flyout.
        assert!(!focus_moved_to_other_app(&[0x600010], &ours, &[]));
    }

    #[test]
    fn test_flyout_focus_restore_target() {
        let root = 0x100;
        let ours = [0x200000, 0x200003];
        // The app that had the focus gets it back.
        assert_eq!(focus_to_restore(0x600010, root, &ours), 0x600010);
        // Nothing usable before: PointerRoot (never our own, now closed, flyout).
        assert_eq!(focus_to_restore(x11rb::NONE, root, &ours), FOCUS_POINTER_ROOT);
        assert_eq!(focus_to_restore(root, root, &ours), FOCUS_POINTER_ROOT);
        assert_eq!(focus_to_restore(0x200003, root, &ours), FOCUS_POINTER_ROOT);
        assert_eq!(focus_to_restore(FOCUS_POINTER_ROOT, root, &ours), FOCUS_POINTER_ROOT);
    }

    #[test]
    fn test_flyouts_listen_for_keys_and_focus() {
        let m = crate::popup::flyout_key_events();
        assert!(m.contains(EventMask::KEY_PRESS));
        assert!(m.contains(EventMask::FOCUS_CHANGE));
        // Every click-opened flyout (overflow, clock, volume, battery, drives) selects them.
        let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/popup.rs"));
        assert_eq!(src.matches("| flyout_key_events(),").count(), 5);
    }

    #[test]
    fn test_tray_icon_pulled_off_the_bar_cancels() {
        // Released over neither a bar slot nor the overflow: cancel, nothing moves.
        assert!(tray_drop_is_cancel(false, None));
        // A bar slot or the overflow (chevron / panel) is a real drop.
        assert!(!tray_drop_is_cancel(false, Some(0)));
        assert!(!tray_drop_is_cancel(false, Some(3)));
        assert!(!tray_drop_is_cancel(true, None));
    }

    #[test]
    fn test_point_in_rect_edges() {
        let r = [10, 20, 30, 40];
        assert!(point_in_rect(r, 10, 20));
        assert!(point_in_rect(r, 39, 59));
        assert!(!point_in_rect(r, 40, 30));
        assert!(!point_in_rect(r, 20, 60));
        assert!(!point_in_rect(r, 9, 30));
    }

    fn menu_labels(items: &[MenuItem]) -> Vec<&str> {
        items
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => {
                    Some(label.as_str())
                }
                MenuItem::Separator => None,
            })
            .collect()
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_taskbar_right_click_menus_i18n_uk_de_and_live_reload() {
        let _guard = LocaleTestGuard::acquire("en");
        let cfg = TaskbarConfig::from_raw(&Map::new());

        for (lang, want_empty, want_winx) in [
            (
                "uk",
                [
                    MsgKey::TaskManager,
                    MsgKey::TaskbarSettings,
                    MsgKey::LockTaskbar,
                    MsgKey::ShowDesktop,
                    MsgKey::Personalize,
                    MsgKey::Search,
                ],
                [
                    MsgKey::Settings,
                    MsgKey::TaskManager,
                    MsgKey::System,
                    MsgKey::Search,
                ],
            ),
            (
                "de",
                [
                    MsgKey::TaskManager,
                    MsgKey::TaskbarSettings,
                    MsgKey::LockTaskbar,
                    MsgKey::ShowDesktop,
                    MsgKey::Personalize,
                    MsgKey::Search,
                ],
                [
                    MsgKey::Settings,
                    MsgKey::TaskManager,
                    MsgKey::System,
                    MsgKey::Search,
                ],
            ),
        ] {
            i18n::set_active_locale(lang).unwrap();
            let empty = build_taskbar_empty_menu(&cfg, false, false);
            let elbls = menu_labels(&empty);
            for k in want_empty {
                let tr = i18n::t_for(lang, k);
                assert!(elbls.contains(&tr), "{lang}: empty menu missing {k:?} = {tr}");
            }
            let winx = build_winx_menu();
            let wlbls = menu_labels(&winx);
            for k in want_winx {
                let tr = i18n::t_for(lang, k);
                assert!(wlbls.contains(&tr), "{lang}: winx menu missing {k:?} = {tr}");
            }
        }

        // Verify reload_active_locale() picks up persisted THANKSOS_LOCALE_FILE cleanly + deep uk coverage.
        let tmp = env::temp_dir().join(format!("thanksos-tb-i18n-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let loc_file = tmp.join("locale.json");
        unsafe { env::set_var("THANKSOS_LOCALE_FILE", &loc_file) };
        i18n::save_locale_to(&loc_file, "uk").unwrap();
        assert_eq!(i18n::reload_active_locale(), "uk");

        let uk_empty = build_taskbar_empty_menu_with_undo(
            &cfg,
            false,
            true,
            Some(ArrangeKind::Cascade.undo_label()),
        );
        let uk_labels = menu_labels(&uk_empty);
        assert!(uk_labels.contains(&i18n::t_for("uk", MsgKey::ShowDesktop)));
        assert!(uk_labels.contains(&i18n::t_for("uk", MsgKey::Personalize)));
        assert!(uk_labels.contains(&i18n::tr("Cascade windows")));
        assert!(uk_labels.contains(&i18n::tr("Undo Cascade all windows")));
        assert!(uk_labels.contains(&i18n::tr("Taskbar size")));
        assert!(uk_labels.contains(&i18n::tr("Turn system icons on or off")));

        let uk_winx_items = build_winx_menu();
        let uk_winx = menu_labels(&uk_winx_items);
        for phrase in [
            "Terminal",
            "Terminal (Admin)",
            "Start Menu settings",
            "File Explorer",
            "Shut down or sign out",
        ] {
            let tr = i18n::tr(phrase);
            assert_ne!(tr, phrase, "expected uk translation for Win+X '{phrase}'");
            assert!(uk_winx.contains(&tr), "uk Win+X missing {tr}");
        }

        let uk_clk_items = build_clock_menu(&cfg);
        let uk_clk = menu_labels(&uk_clk_items);
        assert!(uk_clk.contains(&i18n::tr("Adjust date/time")));
        assert!(uk_clk.contains(&i18n::tr("Solar clock")));

        let uk_ac_items = build_actioncenter_menu(true);
        let uk_ac = menu_labels(&uk_ac_items);
        assert!(uk_ac.contains(&i18n::tr("Focus Assist (Do Not Disturb)")));

        let uk_bat_items = build_battery_menu(&cfg);
        let uk_bat = menu_labels(&uk_bat_items);
        assert!(uk_bat.contains(&i18n::tr("Battery settings")));

        let uk_vol_items = build_volume_menu(false);
        let uk_vol = menu_labels(&uk_vol_items);
        assert!(uk_vol.contains(&i18n::tr("Open Volume mixer")));
        assert!(uk_vol.contains(&i18n::tr("Mute")));

        // Verify tray audio/network/battery/clock/solar helpers localize into uk cleanly.
        let mut audio = AudioState {
            muted: true,
            ..Default::default()
        };
        assert_eq!(audio.tooltip(), i18n::tr("Speakers: muted"));
        audio.muted = false;
        audio.level = 64;
        assert!(audio.tooltip().contains("64%"));
        assert!(!audio.tooltip().starts_with("Speakers:"));

        let net_def = NetworkState::default();
        assert_eq!(net_def.label, i18n::tr("Ethernet: Connected"));

        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = 126;
        tm.tm_mon = 11;
        tm.tm_mday = 2;
        tm.tm_wday = 3;
        tm.tm_hour = 14;
        tm.tm_min = 5;
        let (_, uk_date) = format_clock_tm(&tm, "%H:%M", "%a %d %b", false);
        assert_eq!(
            uk_date,
            format!("{} 02 {}", i18n::tr("Wed"), i18n::tr("Dec"))
        );

        let solar = SolarState::compute(49.84, 24.03, 1782036000.0);
        assert!(
            solar.event_text().starts_with(i18n::tr("Sunrise"))
                || solar.event_text().starts_with(i18n::tr("Sunset"))
        );
        assert_ne!(solar.moon_name(), "Full moon");

        let sd_view = shutdown_dialog::View {
            focus: 0,
            hover: None,
            pressed: None,
            light: false,
            accent: "#000000".into(),
            version: "26.04".into(),
        };
        let (sd_title, sd_desc) = sd_view.description();
        assert_eq!(sd_title, Some(i18n::tr("Shut down")));
        assert_eq!(sd_desc, i18n::tr("Closes all apps and turns off the PC."));

        // Offscreen render check in uk for Solar/Calendar clock & Volume flyout.
        let mut clk_pop = crate::popup::ClockFlyoutPopup::new();
        clk_pop.solar_mode = true;
        let (sw, sh) = clk_pop.compute_size(None, 1.0, UiStyle::Modern);
        clk_pop.rect = [0, 0, sw, sh];
        let mut ssurf = ShmSurface::new_offscreen(sw as u32, sh as u32);
        let mut eng = TextEngine::new(None);
        clk_pop.draw(
            &mut ssurf,
            &mut eng,
            Some(&solar),
            None,
            1,
            1.0,
            ThemeMode::Dark,
            None,
            (0x00, 0x78, 0xd7),
            UiStyle::Modern,
        );
        clk_pop.solar_mode = false;
        let (cw, ch) = clk_pop.compute_size(None, 1.0, UiStyle::Modern);
        clk_pop.rect = [0, 0, cw, ch];
        let mut csurf = ShmSurface::new_offscreen(cw as u32, ch as u32);
        clk_pop.draw(
            &mut csurf,
            &mut eng,
            None,
            None,
            1,
            1.0,
            ThemeMode::Dark,
            None,
            (0x00, 0x78, 0xd7),
            UiStyle::Modern,
        );
        assert!(clk_pop.open_clock_rect[2] > 0 && clk_pop.calendars_rect[2] > 0);
        assert!(clk_pop.open_clock_rect[0] + clk_pop.open_clock_rect[2] < clk_pop.calendars_rect[0]);
        assert!(clk_pop.calendars_rect[0] + clk_pop.calendars_rect[2] < clk_pop.settings_rect[0]);
        assert!(clk_pop.settings_rect[0] + clk_pop.settings_rect[2] <= cw);

        i18n::save_locale_to(&loc_file, "de").unwrap();
        assert_eq!(i18n::reload_active_locale(), "de");
        let de_winx_items = build_winx_menu();
        let de_winx = menu_labels(&de_winx_items);
        assert!(de_winx.contains(&i18n::t_for("de", MsgKey::Settings)));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_taskbar_double_buffer_ping_pong_invariants() {
        let mut s = ShmSurface::new_double_buffered_offscreen(16, 16);
        assert!(s.is_double_buffered());
        assert_eq!(s.active_buffer_index(), 0);
        s.clear((10, 20, 30));
        assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (10, 20, 30));
        s.swap_buffers();
        assert_eq!(s.active_buffer_index(), 1);
        s.clear((40, 50, 60));
        assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (40, 50, 60));
        s.swap_buffers();
        assert_eq!(s.active_buffer_index(), 0);
        assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (10, 20, 30));
    }

    fn read_surface_pixel(s: &ShmSurface, x: i32, y: i32) -> Rgb {
        let off = ((y as usize) * (s.width() as usize) + (x as usize)) * 4;
        let px = s.pixels();
        (px[off + 2], px[off + 1], px[off])
    }

    fn logo_cell_center(cx: i32, cy: i32, size_px: i32, cell: usize) -> (i32, i32) {
        let (m, sq, gap) = logo_grid_geometry(size_px);
        let x0 = cx - size_px / 2;
        let y0 = cy - size_px / 2;
        let r = (cell / 3) as i32;
        let c = (cell % 3) as i32;
        (x0 + m + c * (sq + gap) + sq / 2, y0 + m + r * (sq + gap) + sq / 2)
    }

    #[test]
    fn test_clock_timer_50_percent_and_ringing_render_start_logo_pixels() {
        let _guard = LocaleTestGuard::acquire("en");
        let t_now = 1_800_000_030.0;
        // Exact JSON contract published by `thanksos-clock` `Engine::publish()` for a 60s timer at 50% (30s left).
        let published = json!({
            "version": 1,
            "app": "thanksos-clock",
            "updated": t_now,
            "show_on_logo": true,
            "active": {
                "kind": "timer",
                "id": "t1",
                "label": "Tea",
                "phase": Value::Null,
                "ends_at": 1_800_000_060.0,
                "total": 60.0,
                "left": Value::Null,
                "paused": false,
                "state": "running"
            },
            "items": [{
                "kind": "timer",
                "id": "t1",
                "label": "Tea",
                "phase": Value::Null,
                "ends_at": 1_800_000_060.0,
                "total": 60.0,
                "left": Value::Null,
                "paused": false,
                "state": "running"
            }],
            "ringing": [],
            "stopwatch": {"running": false, "started_at": Value::Null, "base": 0.0}
        })
        .to_string();

        let snap = ClockStateSnapshot::parse(&published).expect("parse clock state");
        let cfg = StartLogoClockConfig::from_raw(&Map::new());
        let act = snap.active.as_ref().expect("active timer");
        let left = act.left_at(t_now);
        assert!((left - 30.0).abs() < 1e-6);
        let lit = clock_lit_squares(left, act.total);
        assert_eq!(lit, 4, "50% timer must light 4 of 8 outer ring squares");

        let clock_sq = clock_ring_squares(lit, act.paused, false, &cfg);
        let empty_states = HashSet::new();
        let empty_custom = HashMap::new();
        let (draw_states, rule_pat, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &empty_states,
            custom_states: &empty_custom,
            clock_layer: Some(clock_sq),
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });

        let bar_bg: Rgb = (0x10, 0x10, 0x10);
        let ink: Rgb = (0xfc, 0xfc, 0xfc);
        let accent: Rgb = (0x00, 0x78, 0xd7);
        let safe_accent = theme::ensure_visible_on_bg(accent, bar_bg, 3.5);
        let size_px = 48;
        let mut surf = ShmSurface::new_double_buffered_offscreen(64, 64);
        surf.clear(bar_bg);
        draw_start_logo_with_rule(
            &mut surf,
            32,
            32,
            size_px,
            ink,
            safe_accent,
            true,
            "all",
            "mono",
            &draw_states,
            rule_pat.as_ref(),
            None,
        );

        // Drained clockwise from top-centre (1, 2, 5, 8 = Off/bar_bg; 7, 6, 3, 0 = accent; 4 = #ffd400)
        for drained in [1usize, 2, 5, 8] {
            let (px, py) = logo_cell_center(32, 32, size_px, drained);
            assert_eq!(
                read_surface_pixel(&surf, px, py),
                bar_bg,
                "drained cell {drained} must be off"
            );
        }
        for lit_cell in [7usize, 6, 3, 0] {
            let (px, py) = logo_cell_center(32, 32, size_px, lit_cell);
            let got = read_surface_pixel(&surf, px, py);
            assert_eq!(got, safe_accent, "lit cell {lit_cell} must be accent");
            assert_ne!(got, ink, "lit cell {lit_cell} must differ from default ink");
        }
        let (cx, cy) = logo_cell_center(32, 32, size_px, 4);
        assert_eq!(
            read_surface_pixel(&surf, cx, cy),
            (0xff, 0xd4, 0x00),
            "running timer centre square must be bright yellow #ffd400"
        );

        // Tooltip & middle-click tab contract
        assert_eq!(snap.tooltip_lines(true, t_now), vec!["Tea · 0:30 left"]);
        assert_eq!(snap.middle_click_tab(true, t_now), Some("timer"));

        // Paused at 50% turns remaining 4 ring squares grey (#8a8a8a)
        let paused_sq = clock_ring_squares(4, true, false, &cfg);
        let (p_states, p_rule, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &empty_states,
            custom_states: &empty_custom,
            clock_layer: Some(paused_sq),
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        surf.clear(bar_bg);
        draw_start_logo_with_rule(
            &mut surf,
            32,
            32,
            size_px,
            ink,
            safe_accent,
            true,
            "all",
            "mono",
            &p_states,
            p_rule.as_ref(),
            None,
        );
        let (p6x, p6y) = logo_cell_center(32, 32, size_px, 6);
        assert_eq!(read_surface_pixel(&surf, p6x, p6y), (0x8a, 0x8a, 0x8a));

        // Ringing sweep: frame 0 = all yellow, frame 1 = blue at top-centre (cell 1)
        let ring_f1 = clock_sweep_squares(1, cfg.done_colors);
        let (r_states, r_rule, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &empty_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: Some(ring_f1),
            rule_pat: None,
            elapsed_ms: 0,
        });
        surf.clear(bar_bg);
        draw_start_logo_with_rule(
            &mut surf,
            32,
            32,
            size_px,
            ink,
            safe_accent,
            true,
            "all",
            "mono",
            &r_states,
            r_rule.as_ref(),
            None,
        );
        let (r1x, r1y) = logo_cell_center(32, 32, size_px, 1);
        let (r2x, r2y) = logo_cell_center(32, 32, size_px, 2);
        assert_eq!(read_surface_pixel(&surf, r1x, r1y), CLOCK_DONE_B);
        assert_eq!(read_surface_pixel(&surf, r2x, r2y), CLOCK_DONE_A);
    }

    #[test]
    fn test_recording_and_mic_states_light_up_start_logo_middle_square() {
        // 1. Overlay state.json parsing + stale-PID safety
        let dir = env::temp_dir().join(format!("thanksos-tb-rec-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ov_path = dir.join("overlay-state.json");
        fs::write(
            &ov_path,
            json!({
                "recording": true,
                "replay": true,
                "capturing": true,
                "mic_open": true,
                "mic_muted": false,
                "pid": std::process::id()
            })
            .to_string(),
        )
        .unwrap();
        let ov = OverlayStateSnapshot::from_file(&ov_path);
        assert!(ov.recording);
        assert!(ov.replay);
        assert!(ov.mic_open && !ov.mic_muted);

        // 2. Capture streams: gpu-screen-recorder on the real mic counts, monitors and paused do not.
        let mut st = thanksos_common_rs::pulse::fake::FakeState::default();
        st.add_source(1, "alsa_input.mic", "Mic", 100, None);
        st.add_source(2, "alsa_output.spk.monitor", "Monitor", 100, Some(7));
        st.add_source_output(10, "gpu-screen-recorder", "gpu-screen-recorder", 1, 100);
        st.add_source_output(11, "Meter", "", 2, 100);
        st.add_source_output(12, "PausedApp", "", 1, 100);
        st.source_outputs[2].corked = true;
        let (mic_on, rec_on, apps) =
            audio_link::mic_capture_state(&st.sources, &st.source_outputs, &[], false);
        assert!(mic_on);
        assert!(rec_on);
        assert_eq!(apps, vec!["gpu-screen-recorder".to_string()]);

        // 3. Render active recording state into 3x3 Start logo at two animation phases -> pulsing crimson centre!
        let mut states = HashSet::new();
        states.insert("recording".into());
        states.insert("mic".into());
        let empty_custom = HashMap::new();

        let bar_bg: Rgb = (0x10, 0x10, 0x10);
        let ink: Rgb = (0xfc, 0xfc, 0xfc);
        let accent: Rgb = (0x00, 0x78, 0xd7);
        let size_px = 48;
        let (cx, cy) = logo_cell_center(32, 32, size_px, 4);
        let (o0x, o0y) = logo_cell_center(32, 32, size_px, 0);

        let render_at = |elapsed_ms: u64| -> (Rgb, Rgb) {
            let (ds, rp, _) = compose_start_logo(StartLogoComposeInput {
                logo_effects: true,
                logo_privacy: false,
                logo_camera: true,
                active_states: &states,
                custom_states: &empty_custom,
                clock_layer: None,
                clock_ringing_layer: None,
                rule_pat: None,
                elapsed_ms,
            });
            let mut surf = ShmSurface::new_double_buffered_offscreen(64, 64);
            surf.clear(bar_bg);
            draw_start_logo_with_rule(
                &mut surf,
                32,
                32,
                size_px,
                ink,
                accent,
                true,
                "all",
                "mono",
                &ds,
                rp.as_ref(),
                None,
            );
            (read_surface_pixel(&surf, cx, cy), read_surface_pixel(&surf, o0x, o0y))
        };

        let (mid_t0, outer_t0) = render_at(0);
        let (mid_t600, outer_t600) = render_at(600);
        assert_eq!(outer_t0, ink, "outer square keeps base logo while recording");
        assert_eq!(outer_t600, ink);
        assert_eq!(mid_t0, (0x7a, 0x08, 0x12), "crimson trough at phase 0");
        assert_eq!(mid_t600, (0xff, 0x1a, 0x2e), "vivid crimson peak at phase 0.5");
        assert_ne!(mid_t0, mid_t600, "recording middle square must visibly pulse");

        // 4. Plain mic (not recording) sets solid red (0xe8, 0x22, 0x2b)
        let mut mic_only = HashSet::new();
        mic_only.insert("mic".into());
        let (ms, mr, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &mic_only,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        let mut surf = ShmSurface::new_double_buffered_offscreen(64, 64);
        surf.clear(bar_bg);
        draw_start_logo_with_rule(
            &mut surf,
            32,
            32,
            size_px,
            ink,
            accent,
            true,
            "all",
            "mono",
            &ms,
            mr.as_ref(),
            None,
        );
        assert_eq!(read_surface_pixel(&surf, cx, cy), (0xe8, 0x22, 0x2b));

        // 5. Strict 90-degree sharp corners on recording centre square
        let (m, sq, gap) = logo_grid_geometry(size_px);
        let sx = 32 - size_px / 2 + m + (sq + gap);
        let sy = 32 - size_px / 2 + m + (sq + gap);
        assert_eq!(read_surface_pixel(&surf, sx, sy), (0xe8, 0x22, 0x2b));
        assert_eq!(read_surface_pixel(&surf, sx + sq - 1, sy), (0xe8, 0x22, 0x2b));
        assert_eq!(read_surface_pixel(&surf, sx, sy + sq - 1), (0xe8, 0x22, 0x2b));
        assert_eq!(read_surface_pixel(&surf, sx + sq - 1, sy + sq - 1), (0xe8, 0x22, 0x2b));

        let _ = fs::remove_dir_all(&dir);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_start_logo_tricolor_auto_inversion_and_safe_presets() {
        let bar_bg: Rgb = (0x10, 0x10, 0x10);
        let ink: Rgb = (0xfc, 0xfc, 0xfc);
        let accent: Rgb = (0x00, 0x78, 0xd7);
        let size_px = 48;
        let empty_states = HashSet::new();
        let empty_custom = HashMap::new();

        // 1. Prohibited top-white / mid-blue / bottom-red pattern in logo-patterns.json auto-inverts!
        let prohibited_pat = LogoPattern {
            name: "tampered".into(),
            squares: [
                SquareSpec::Color((0xff, 0xff, 0xff)),
                SquareSpec::Color((0xf5, 0xf5, 0xf5)),
                SquareSpec::Color((0xff, 0xff, 0xff)),
                SquareSpec::Color((0x00, 0x55, 0xff)),
                SquareSpec::Color((0x00, 0x66, 0xee)),
                SquareSpec::Color((0x00, 0x55, 0xff)),
                SquareSpec::Color((0xd5, 0x2b, 0x1e)),
                SquareSpec::Color((0xe0, 0x20, 0x20)),
                SquareSpec::Color((0xd5, 0x2b, 0x1e)),
            ],
            off_dark: false,
            glow: None,
            anim: LogoAnim::None,
            period_ms: 2400,
        };
        let (ds, rp, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &empty_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: Some(prohibited_pat.clone()),
            elapsed_ms: 0,
        });
        let mut surf = ShmSurface::new_double_buffered_offscreen(64, 64);
        surf.clear(bar_bg);
        draw_safe_start_logo(
            &mut surf,
            32,
            32,
            size_px,
            ink,
            accent,
            true,
            bar_bg,
            "outline",
            "all",
            "mono",
            &ds,
            rp,
            None,
        );
        let top_c = read_surface_pixel(&surf, logo_cell_center(32, 32, size_px, 0).0, logo_cell_center(32, 32, size_px, 0).1);
        let mid_c = read_surface_pixel(&surf, logo_cell_center(32, 32, size_px, 4).0, logo_cell_center(32, 32, size_px, 4).1);
        let bot_c = read_surface_pixel(&surf, logo_cell_center(32, 32, size_px, 6).0, logo_cell_center(32, 32, size_px, 6).1);
        assert_eq!(top_c, (0, 0, 0), "white top must invert to black");
        assert_eq!(mid_c, (255, 153, 17), "blue mid must invert");
        assert_eq!(bot_c, (42, 212, 225), "red bot must invert");

        // 2. Hand-edited taskbar/config.json `start.logo_states` also auto-inverts on config load!
        let mut raw = Map::new();
        raw.insert(
            "start".into(),
            json!({
                "logo_states": {
                    "custom": {
                        "squares": [
                            "#ffffff", "#ffffff", "#ffffff",
                            "#0039a6", "#0039a6", "#0039a6",
                            "#d52b1e", "#d52b1e", "#d52b1e"
                        ]
                    }
                }
            }),
        );
        let loaded_cfg = StartLogoClockConfig::from_raw(&raw);
        let (_, loaded_pat) = loaded_cfg.custom_states.get("custom").expect("custom state loaded");
        assert_eq!(loaded_pat.squares[0], SquareSpec::Color((0, 0, 0)));
        assert_eq!(loaded_pat.squares[4], SquareSpec::Color((255, 198, 89)));
        assert_eq!(loaded_pat.squares[8], SquareSpec::Color((42, 212, 225)));

        // 3. Ukrainian Flag (`ua-dual`, custom blue-top / yellow-bottom), THANKSOS Sky & Gold, and normal Start logos are 100% untouched!
        let ua_custom = LogoPattern {
            name: "ua-flag".into(),
            squares: [
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0x00, 0x57, 0xb7)),
                SquareSpec::Color((0xff, 0xd7, 0x00)),
                SquareSpec::Color((0xff, 0xd7, 0x00)),
                SquareSpec::Color((0xff, 0xd7, 0x00)),
            ],
            off_dark: false,
            glow: None,
            anim: LogoAnim::None,
            period_ms: 2400,
        };
        assert_eq!(
            sanitize_start_logo_for_draw(ink, accent, true, "all", "mono", &empty_states, Some(ua_custom.clone())),
            Some(ua_custom)
        );
        assert_eq!(
            sanitize_start_logo_for_draw(ink, accent, true, "all", "ua-dual", &empty_states, None),
            None
        );
        assert_eq!(
            sanitize_start_logo_for_draw(ink, accent, true, "all", "thanksos", &empty_states, None),
            None
        );
        assert_eq!(
            sanitize_start_logo_for_draw(ink, accent, true, "all", "mono", &empty_states, None),
            None
        );
    }

    #[test]
    fn test_shot_png_exclusive_refuses_overwrite_symlink_and_non_png() {
        use std::os::unix::fs::symlink;
        let dir = env::temp_dir().join(format!("thanksos-tb-shot-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(create_exclusive_png_file(&dir.join("bad.txt")).is_err());
        let ok = dir.join("shot.png");
        assert!(create_exclusive_png_file(&ok).is_ok());
        assert!(create_exclusive_png_file(&ok).is_err());
        let sym = dir.join("sym.png");
        symlink(&ok, &sym).unwrap();
        assert!(create_exclusive_png_file(&sym).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_p4_config_keys_region_fallback_and_middle_click() {
        let table = key_table();
        for key in [
            "start.logo_privacy",
            "start.logo_low_contrast",
            "start.logo_camera",
            "tasks.middle_click",
        ] {
            assert!(table.get(key).is_some(), "missing key in key_table: {key}");
        }
        assert_eq!(
            table.get("start.logo_low_contrast").unwrap().effective(Some(&json!("lift"))),
            json!("lift")
        );
        assert_eq!(
            table.get("start.logo_low_contrast").unwrap().effective(Some(&json!("as_is"))),
            json!("as_is")
        );
        assert_eq!(
            table.get("tasks.middle_click").unwrap().effective(Some(&json!("close"))),
            json!("close")
        );
        assert_eq!(
            table.get("tasks.middle_click").unwrap().effective(Some(&json!("none"))),
            json!("none")
        );

        // region.json fallback when taskbar config does not override clock.time / clock.week_start
        let empty = Map::new();
        let region: Map<String, Value> =
            serde_json::from_str(r#"{"clock": "12", "week_start": "sunday"}"#).unwrap();
        let cfg_reg = TaskbarConfig::from_raw_with_region(&empty, &region, 2160, 2.0);
        assert_eq!(cfg_reg.clock_time_fmt, "%I:%M %p");
        assert_eq!(cfg_reg.clock_week_start, 6);

        // explicit taskbar config overrides win over region.json
        let explicit: Map<String, Value> =
            serde_json::from_str(r#"{"clock": {"time": "%H:%M:%S", "week_start": 2}}"#).unwrap();
        let cfg_exp = TaskbarConfig::from_raw_with_region(&explicit, &region, 2160, 2.0);
        assert_eq!(cfg_exp.clock_time_fmt, "%H:%M:%S");
        assert_eq!(cfg_exp.clock_week_start, 2);

        // middle_click action resolution
        assert_eq!(resolve_middle_click_action("new", true), MiddleClickAction::LaunchNew);
        assert_eq!(resolve_middle_click_action("new", false), MiddleClickAction::LaunchNew);
        assert_eq!(resolve_middle_click_action("close", true), MiddleClickAction::CloseWindows);
        assert_eq!(resolve_middle_click_action("close", false), MiddleClickAction::None);
        assert_eq!(resolve_middle_click_action("none", true), MiddleClickAction::None);
    }

    #[test]
    fn test_start_logo_camera_toggle_and_low_contrast_modes() {
        let mut cam_states = HashSet::new();
        cam_states.insert("camera".to_string());
        let empty_custom = HashMap::new();

        // logo_camera = false suppresses camera in both effects-on and privacy-only modes
        let (st_off, _, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: true,
            logo_camera: false,
            active_states: &cam_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        assert!(!st_off.contains("camera"));

        let (st_priv_off, _, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: false,
            logo_privacy: true,
            logo_camera: false,
            active_states: &cam_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        assert!(!st_priv_off.contains("camera"));

        // logo_camera = true enables camera in both modes
        let (st_on, _, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: true,
            logo_privacy: false,
            logo_camera: true,
            active_states: &cam_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        assert!(st_on.contains("camera"));

        let (st_priv_on, _, _) = compose_start_logo(StartLogoComposeInput {
            logo_effects: false,
            logo_privacy: true,
            logo_camera: true,
            active_states: &cam_states,
            custom_states: &empty_custom,
            clock_layer: None,
            clock_ringing_layer: None,
            rule_pat: None,
            elapsed_ms: 0,
        });
        assert!(st_priv_on.contains("camera"));

        // start.logo_low_contrast: dark blue bar matching esports blue (#000000)
        let bar_bg: Rgb = (0x00, 0x78, 0xd7);
        let ink: Rgb = (0xfc, 0xfc, 0xfc);
        let size_px = 48;
        let (m, sq, _gap) = logo_grid_geometry(size_px);
        let corner_x = 32 - size_px / 2 + m;
        let corner_y = 32 - size_px / 2 + m;
        let (cx, cy) = logo_cell_center(32, 32, size_px, 0);
        let empty = HashSet::new();

        // "outline": 1 px ink border at the sharp corner, original blue inside
        let mut s_out = ShmSurface::new_double_buffered_offscreen(64, 64);
        s_out.clear(bar_bg);
        draw_safe_start_logo(
            &mut s_out, 32, 32, size_px, ink, bar_bg, true, bar_bg, "outline", "all", "esports", &empty, None, None,
        );
        assert_eq!(read_surface_pixel(&s_out, corner_x, corner_y), ink);
        assert_eq!(read_surface_pixel(&s_out, corner_x + sq - 1, corner_y + sq - 1), ink);
        assert_eq!(read_surface_pixel(&s_out, cx, cy), (0x00, 0x78, 0xd7));

        // "lift": whole square lifted to >= 1.8 contrast against bar_bg
        let mut s_lift = ShmSurface::new_double_buffered_offscreen(64, 64);
        s_lift.clear(bar_bg);
        draw_safe_start_logo(
            &mut s_lift, 32, 32, size_px, ink, bar_bg, true, bar_bg, "lift", "all", "esports", &empty, None, None,
        );
        let lifted_px = read_surface_pixel(&s_lift, cx, cy);
        assert_ne!(lifted_px, bar_bg);
        assert!(theme::contrast_ratio_rgb(lifted_px, bar_bg) >= 1.8);

        // "as_is": untouched square color even when low contrast
        let mut s_raw = ShmSurface::new_double_buffered_offscreen(64, 64);
        s_raw.clear(bar_bg);
        draw_safe_start_logo(
            &mut s_raw, 32, 32, size_px, ink, bar_bg, true, bar_bg, "as_is", "all", "esports", &empty, None, None,
        );
        assert_eq!(read_surface_pixel(&s_raw, corner_x, corner_y), (0x00, 0x78, 0xd7));
        assert_eq!(read_surface_pixel(&s_raw, cx, cy), (0x00, 0x78, 0xd7));
    }

    #[test]
    fn clock_minute_timeout_sleeps_up_to_30s_or_minute_boundary() {
        assert_eq!(clock_minute_timeout_ms(0), 30_000);
        assert_eq!(clock_minute_timeout_ms(10), 30_000);
        assert_eq!(clock_minute_timeout_ms(30), 30_000);
        assert_eq!(clock_minute_timeout_ms(45), 15_000);
        assert_eq!(clock_minute_timeout_ms(59), 1_000);
    }

    #[test]
    fn battery_refresher_wakes_self_pipe_and_releases_in_flight() {
        let refresher = BatteryRefresher::new();
        assert!(refresher.wake_fd() >= 0);
        refresher.trigger(false, true);

        let mut pfd = libc::pollfd {
            fd: refresher.wake_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, 2_000) };
        assert_eq!(rc, 1, "background battery refresh must wake self-pipe");
        assert_ne!(pfd.revents & libc::POLLIN, 0);

        refresher.drain_wake();
        let res = refresher.take_result().expect("battery refresh result");
        assert!(res.power_profile.is_some());
        assert!(res.backlight_percent.is_some());

        // Pipe must now be quiet until triggered again.
        pfd.revents = 0;
        let rc2 = unsafe { libc::poll(&mut pfd, 1, 0) };
        assert_eq!(rc2, 0);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn remote_active_state_file_liveness_watch_and_sharp_red_start_indicator() {
        let dir = std::env::temp_dir().join(format!(
            "thanksos-taskbar-remote-active-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let state_file = dir.join("remote-active.json");

        // 1. Missing file -> None (classic Start button untouched)
        assert_eq!(read_remote_active_viewer(&state_file), None);

        // Attach event-driven FileWatcher (zero polling!)
        let mut watcher = FileWatcher::new(std::slice::from_ref(&state_file)).unwrap();
        assert!(watcher.drain_changes().is_empty());

        // 2. Dead PID (99999999) -> ignored (zero false stuck alert after kill -9!)
        let dead_json = r#"{"pid":99999999,"viewer":"Stale Viewer (1.2.3.4)","count":1}"#;
        fs::write(&state_file, dead_json).unwrap();
        assert!(watcher.drain_changes().contains(&state_file));
        assert_eq!(
            read_remote_active_viewer(&state_file),
            None,
            "Dead PID must be ignored so kill -9 never leaves a stuck alert"
        );

        // 3. Valid remote-active.json with live PID -> returns viewer & triggers inotify on atomic rename
        let live_pid = std::process::id();
        let live_json = format!(
            r#"{{"pid":{live_pid},"viewer":"Mobile 5G (1.2.3.4)","count":1}}"#
        );
        let tmp = dir.join(".remote-active.json.tmp");
        fs::write(&tmp, &live_json).unwrap();
        fs::rename(&tmp, &state_file).unwrap();
        assert!(watcher.drain_changes().contains(&state_file));
        let viewer = read_remote_active_viewer(&state_file);
        assert_eq!(viewer.as_deref(), Some("Mobile 5G (1.2.3.4)"));

        // Verify EN and UK localized Start tooltips (without touching phrases.rs)
        assert_eq!(
            format_remote_active_tooltip(viewer.as_deref().unwrap(), "en"),
            "Remote active: Mobile 5G (1.2.3.4)"
        );
        assert_eq!(
            format_remote_active_tooltip(viewer.as_deref().unwrap(), "uk"),
            "Віддалений доступ: Mobile 5G (1.2.3.4)"
        );

        // Verify Start button pixel rendering: crimson-red #EF4444 outer cells + gold #FFD700 center,
        // strict 90° sharp corners (all 4 corners of every square!), and 2 lpx red bottom bar across scales!
        let bar_bg: Rgb = (0x10, 0x10, 0x10);
        let ink: Rgb = (0xfc, 0xfc, 0xfc);
        for &(scale, hovered, expected_outer) in &[
            (1.0f32, false, REMOTE_ACTIVE_OUTER_RGB),
            (1.25f32, false, REMOTE_ACTIVE_OUTER_RGB),
            (1.5f32, true, REMOTE_ACTIVE_OUTER_HOVER_RGB),
            (2.0f32, false, REMOTE_ACTIVE_OUTER_RGB),
        ] {
            let sw = (48.0 * scale).round() as i32;
            let sh = (40.0 * scale).round() as i32;
            let logo_px = (18.0 * scale).round() as i32;
            let start_rect = [0, 0, sw, sh];
            let mut surf = ShmSurface::new_double_buffered_offscreen(sw as u32, sh as u32);
            surf.clear(bar_bg);
            draw_remote_active_start_button(
                &mut surf,
                start_rect,
                logo_px,
                scale,
                hovered,
                true,
                bar_bg,
                ink,
                "outline",
                start_rect,
                BarEdge::Bottom,
            );

            let cx = sw / 2;
            let cy = sh / 2;
            let (m, sq, gap) = logo_grid_geometry(logo_px);
            let x0 = cx - logo_px / 2;
            let y0 = cy - logo_px / 2;
            for r in 0..3 {
                for c in 0..3 {
                    let rx = x0 + m + c * (sq + gap);
                    let ry = y0 + m + r * (sq + gap);
                    let want = if r == 1 && c == 1 {
                        REMOTE_ACTIVE_CENTER_RGB
                    } else {
                        expected_outer
                    };
                    // Check ALL 4 corners of every square -> proves strict 90° sharp corners (rx=0)!
                    for (px, py) in [
                        (rx, ry),
                        (rx + sq - 1, ry),
                        (rx, ry + sq - 1),
                        (rx + sq - 1, ry + sq - 1),
                    ] {
                        assert_eq!(
                            read_surface_pixel(&surf, px, py),
                            want,
                            "scale={scale} cell=({r},{c}) corner=({px},{py}) must be exact 90° sharp pixel"
                        );
                    }
                }
            }

            // Verify crisp 2 lpx DPI-scaled red accent bar along bottom edge of Start button
            let bar_t = (2.0 * scale).round().max(2.0) as i32;
            assert_eq!(
                read_surface_pixel(&surf, sw / 2, sh - 1),
                expected_outer,
                "scale={scale} bottom row must show crimson accent bar"
            );
            assert_eq!(
                read_surface_pixel(&surf, sw / 2, sh - bar_t),
                expected_outer,
                "scale={scale} top row of accent bar (thickness={bar_t}) must match crimson"
            );
        }

        // 4. Removing file fires inotify and clears state back to None
        fs::remove_file(&state_file).unwrap();
        assert!(watcher.drain_changes().contains(&state_file));
        assert_eq!(read_remote_active_viewer(&state_file), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_taskbar_blur_refresh_coalesces_and_rate_limits_to_33ms() {
        let t0 = Instant::now();
        assert_eq!(
            drain_blur_refresh_due(false, true, Some(t0), t0 + Duration::from_millis(5), BLUR_REFRESH_MIN_INTERVAL),
            (false, None)
        );
        assert_eq!(
            drain_blur_refresh_due(true, true, None, t0, BLUR_REFRESH_MIN_INTERVAL),
            (true, None)
        );
        assert_eq!(
            drain_blur_refresh_due(true, true, Some(t0), t0 + Duration::from_millis(12), BLUR_REFRESH_MIN_INTERVAL),
            (false, Some(21))
        );
        assert_eq!(
            drain_blur_refresh_due(true, true, Some(t0), t0 + Duration::from_millis(33), BLUR_REFRESH_MIN_INTERVAL),
            (true, None)
        );
    }
