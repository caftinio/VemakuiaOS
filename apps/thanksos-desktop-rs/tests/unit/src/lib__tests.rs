// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn live_speed_key_parses_and_clamps() {
    let kt = key_table();
    for v in [0.25, 0.5, 1.0, 2.0] {
        assert!(kt.parse("wallpaper.live_speed", &json!(v)).is_ok(), "{v}");
    }
    assert!(kt.parse("wallpaper.live_speed", &json!(9.0)).is_err());
    for fps in [5, 20, 30, 60, 144, 160, 165, 240, 360, 500, 540, 1000, 1024, 1500, 2000] {
        assert!(kt.parse("wallpaper.live_fps", &json!(fps)).is_ok(), "{fps}");
    }
    for fps in [0, 4, 2001, 4000, 100_000] {
        assert!(kt.parse("wallpaper.live_fps", &json!(fps)).is_err(), "{fps}");
    }
    assert_eq!(MAX_LIVE_FPS, 2000);
    assert_eq!(clamp_live_fps(160), 160);
    assert_eq!(clamp_live_fps(360), 360);
    assert_eq!(clamp_live_fps(1024), 1024);
    assert_eq!(clamp_live_fps(2000), 2000);
    assert_eq!(clamp_live_fps(2001), 2000);
    assert_eq!(clamp_live_fps(1), MIN_LIVE_FPS);
    assert_eq!(clamp_live_fps(1_000_000), MAX_LIVE_FPS);
    assert_eq!(DEFAULT_LIVE_FPS, 60, "headless fallback default is 60 FPS");
    assert_eq!(sanitize_live_speed(0.5), 0.5);
    assert_eq!(sanitize_live_speed(2.0), 2.0);
    assert_eq!(sanitize_live_speed(0.0), 0.1);
    assert_eq!(sanitize_live_speed(100.0), 4.0);
    assert_eq!(sanitize_live_speed(f64::NAN), 1.0);
    assert_eq!(sanitize_live_speed(f64::INFINITY), 1.0);
}

#[test]
fn partial_live_presents_never_suppress_expose() {
    let rects = vec![DirtyRect { x0: 0, y0: 0, x1: 10, y1: 10 }];
    // SHM partial uploads (strips only) must leave the Expose blit active.
    assert!(!live_pass_covers_expose(live_present_is_full(&LiveDirty::Band { y0: 0, y1: 40 }, true)));
    assert!(!live_pass_covers_expose(live_present_is_full(&LiveDirty::Rects(rects.clone()), true)));
    // Nothing presented at all.
    assert!(!live_pass_covers_expose(live_present_is_full(&LiveDirty::Rects(Vec::new()), true)));
    assert!(!live_pass_covers_expose(live_present_is_full(&LiveDirty::Rects(Vec::new()), false)));
    // Whole-screen uploads cover any Expose area.
    assert!(live_pass_covers_expose(live_present_is_full(&LiveDirty::Full, true)));
    assert!(live_pass_covers_expose(live_present_is_full(&LiveDirty::Full, false)));
    assert!(live_pass_covers_expose(live_present_is_full(&LiveDirty::Band { y0: 0, y1: 40 }, false)));
    assert!(live_pass_covers_expose(live_present_is_full(&LiveDirty::Rects(rects), false)));
}

/// A pacer on a monitor with the given exact period, as `VBlankPacer::init` builds it.
fn test_pacer(period_ns: u64) -> VBlankPacer {
    let mut p = VBlankPacer {
        supported: true,
        monitor_hz: 0,
        period_ns: 0,
        randr_period_ns: Some(period_ns),
        measured: display_hz::MeasuredPeriod::default(),
        last_div: None,
        serial: 0,
        last_msc: 0,
        armed: false,
        armed_at: Instant::now(),
        armed_interval: Duration::ZERO,
        due: false,
        due_at: None,
        phase_offset: Duration::ZERO,
        active_now: false,
        confirmed_events: 0,
        consecutive_timeouts: 0,
    };
    p.apply_period(Some(period_ns));
    p
}

#[test]
fn primary_monitor_period_accepts_any_sane_rate() {
    // Everything from 24 Hz up to the 100 kHz sanity bound paces; slower or corrupt modes do not.
    for p in [41_666_667u64, 16_666_667, 6_944_444, 1_851_852, 976_563, 500_000, 250_000, 10_000] {
        assert_eq!(sane_monitor_period(Some(p)), Some(p), "{p} ns");
    }
    assert_eq!(sane_monitor_period(Some(50_000_000)), None, "20 Hz");
    assert_eq!(sane_monitor_period(Some(9_999)), None, "above 100 kHz");
    assert_eq!(sane_monitor_period(None), None);
    // The mode period honours DoubleScan / Interlace like `xrandr`.
    let mode = |dot: u32, h: u16, v: u16, f: u32| x11rb::protocol::randr::ModeInfo {
        dot_clock: dot,
        htotal: h,
        vtotal: v,
        mode_flags: f.into(),
        ..Default::default()
    };
    let ds = u32::from(x11rb::protocol::randr::ModeFlag::DOUBLE_SCAN);
    let il = u32::from(x11rb::protocol::randr::ModeFlag::INTERLACE);
    assert_eq!(sane_monitor_period(display_hz::mode_period_ns(&mode(2_304_000_000, 2000, 1125, 0))), Some(976_563));
    assert_eq!(sane_monitor_period(display_hz::mode_period_ns(&mode(25_175_000, 800, 525, ds))), Some(33_366_435));
    assert_eq!(sane_monitor_period(display_hz::mode_period_ns(&mode(74_250_000, 2200, 1125, il))), Some(16_666_667));
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(!body.contains("(24..=MAX_LIVE_FPS).contains(&hz)"), "no product ceiling on detection");
}

#[test]
fn vblank_divisor_never_exceeds_cap_and_is_minimal() {
    for hz in [24u64, 60, 144, 160, 240, 500, 540, 1000, 1024, 2000, 4000, 8000, 100_000] {
        for cap in [1u64, 5, 30, 60, 144, 240, 500, 1000, 1024, 2000, 4000, 100_000] {
            let d = vblank_divisor(hz, cap);
            assert!(hz <= cap * d, "{hz} Hz cap {cap}: ÷{d} exceeds the cap");
            assert!(d == 1 || hz > cap * (d - 1), "{hz} Hz cap {cap}: ÷{d} is not minimal");
        }
    }
    assert_eq!(vblank_divisor(1024, 500), 3);
    assert_eq!(vblank_divisor(4000, 240), 17);
    assert_eq!(vblank_divisor(144, 60), 3, "a 60 cap on 144 Hz runs VBlank-locked at 48 FPS");
    assert_eq!(vblank_divisor(144, 144), 1);
    assert_eq!(vblank_divisor(144, 2000), 1, "a cap above the monitor rate locks to every refresh");
    assert_eq!(vblank_divisor(2000, 144), 14);
    assert_eq!(vblank_divisor(0, 60), 1);
}

#[test]
fn vblank_divisor_hysteresis_holds_against_adaptive_jitter() {
    // 341 <-> 342 FPS on 1024 Hz stays on ÷3 (341.33 FPS) instead of flipping to ÷4.
    let mut prev = None;
    let mut seen = Vec::new();
    for fps in [342u64, 341, 342, 341, 340, 342] {
        let d = vblank_divisor_hysteresis(1024, fps, 1024, prev);
        seen.push(d);
        prev = Some(d);
    }
    assert_eq!(seen, [3, 3, 3, 3, 3, 3]);
    // A real drop (> 5 %) moves on.
    assert_eq!(vblank_divisor_hysteresis(1024, 300, 1024, Some(3)), 4);
    // Never above the user's / drag cap: 140 on 144 Hz leaves ÷1 for ÷2 at once.
    assert_eq!(vblank_divisor_hysteresis(144, 140, 140, Some(1)), 2);
    assert_eq!(vblank_divisor_hysteresis(144, 60, 60, None), 3);
    assert_eq!(vblank_divisor_hysteresis(144, 144, 144, Some(3)), 1, "far from the old rate");
}

#[test]
fn vblank_pacer_paces_exact_periods_at_any_rate() {
    // 144 Hz with a 60 cap: ÷3, 48 FPS VBlank-locked, and STATUS reports 48.
    let mut p = test_pacer(6_944_444);
    assert_eq!(p.monitor_hz, 144);
    assert_eq!(p.divisor_for(60, 60), Some(3));
    assert_eq!(p.interval_for(3), Duration::from_nanos(20_833_332));
    assert_eq!(live_paced_fps(60, Some(p.interval_for(3))), 48.0);
    assert_eq!(p.divisor_for(2000, 2000), Some(1), "cap >= monitor rate locks to every refresh");
    assert_eq!(live_paced_fps(144, Some(p.interval_for(1))), 144.0);
    // 1024 Hz: exact 976 563 ns refreshes, cap 500 -> ÷3.
    let mut p = test_pacer(976_563);
    assert_eq!(p.monitor_hz, 1024);
    assert_eq!(p.divisor_for(500, 500), Some(3));
    assert_eq!(p.interval_for(3), Duration::from_nanos(2_929_689));
    // 4000 Hz with the 2000 cap.
    let mut p = test_pacer(250_000);
    assert_eq!(p.monitor_hz, 4000);
    assert_eq!(p.divisor_for(2000, 2000), Some(2));
    assert_eq!(p.interval_for(2), Duration::from_micros(500));
    // Software timer: no divisor, the paced rate is the cap itself.
    p.supported = false;
    assert_eq!(p.divisor_for(60, 60), None);
    assert_eq!(live_paced_fps(60, None), 60.0);
    // Timeout is bounded by the armed interval, never below 12 ms nor above 80 ms.
    assert_eq!(vblank_timeout_limit(Duration::from_micros(250)), Duration::from_micros(12_500));
    assert_eq!(vblank_timeout_limit(Duration::from_millis(50)), Duration::from_millis(80));
}

#[test]
fn vblank_pacer_follows_measured_vblanks_when_randr_is_wrong() {
    // RandR says 1024 Hz but the vblanks arrive every 500 µs (a wrapped 32-bit pixel clock).
    let mut p = test_pacer(976_563);
    p.last_div = Some(2);
    for i in 0..20u64 {
        p.note_vblank(1_000_000 + i * 500, 100 + i);
    }
    assert_eq!(p.period_ns, 500_000);
    assert_eq!(p.monitor_hz, 2000);
    assert_eq!(p.last_div, Some(2), "divisor history survives a period correction");
    // A matching RandR period stays authoritative (µs-quantised timestamps jitter by < 1 %).
    let mut p = test_pacer(976_563);
    for i in 0..40u64 {
        p.note_vblank(5_000_000 + (i * 976_563) / 1000, 7 + i);
    }
    assert_eq!(p.period_ns, 976_563);
    assert_eq!(p.monitor_hz, 1024);
    // Divided frames (÷3) still measure the single-refresh period.
    let mut p = test_pacer(6_944_444);
    for i in 0..20u64 {
        p.note_vblank(9_000_000 + i * 3 * 4_167, 50 + 3 * i); // a 240 Hz panel RandR calls 144
    }
    assert_eq!(p.monitor_hz, 240);
}

#[test]
fn vblank_notify_target_keeps_late_frames_on_the_divisor_grid() {
    // Present's rule for a target that already passed with divisor > 0: the next MSC after
    // `current` with `msc % divisor == remainder`.
    let server = |current: u64, target: u64, div: u64, rem: u64| -> u64 {
        if target > current {
            target
        } else {
            let mut m = current - current % div + rem;
            if m <= current {
                m += div;
            }
            m
        }
    };
    for last in [1u64, 7, 1000, 1 << 40] {
        for div in [1u64, 2, 3, 14, 17] {
            let (target, d, rem) = vblank_notify_target(last, div);
            assert_eq!((target, d), (last + div, div));
            assert_eq!(rem, target % div);
            // On time or up to several refreshes late: always a whole number of frames later.
            for late in 0..(3 * div + 2) {
                let m = server(target + late, target, d, rem);
                assert!(m > last && (m - last) % div == 0, "last {last} ÷{div} late {late}: msc {m}");
            }
        }
    }
    assert_eq!(vblank_notify_target(5, 0), (6, 1, 0), "÷0 is treated as ÷1");
}

#[test]
fn vblank_phase_offset_is_bounded_by_the_period() {
    assert_eq!(default_vblank_phase_offset(60, None), Duration::from_millis(11));
    assert_eq!(default_vblank_phase_offset(75, None), Duration::from_nanos(8_800_000));
    assert_eq!(default_vblank_phase_offset(76, None), Duration::ZERO);
    for hz in [144u64, 1024, 2000, 4000] {
        assert_eq!(default_vblank_phase_offset(hz, None), Duration::ZERO, "{hz} Hz");
    }
    assert_eq!(default_vblank_phase_offset(60, Some("5")), Duration::from_millis(5));
    assert_eq!(default_vblank_phase_offset(60, Some(" 0.25 ")), Duration::from_micros(250));
    for hz in [60u64, 144, 1024, 2000, 4000] {
        let period = fps_interval(hz);
        let off = default_vblank_phase_offset(hz, Some("5"));
        assert!(off < period, "{hz} Hz: {off:?} not inside one {period:?} refresh");
    }
    assert_eq!(default_vblank_phase_offset(60, Some("-1")), Duration::from_millis(11), "negative ignored");
    assert_eq!(default_vblank_phase_offset(60, Some("NaN")), Duration::from_millis(11));
    assert_eq!(default_vblank_phase_offset(60, Some("soon")), Duration::from_millis(11));
}

#[test]
fn phase_clock_does_not_drift_at_4000_hz() {
    let mut c = PhaseClock { acc: 900.0 };
    for _ in 0..4000 {
        c.advance(1.0 / 4000.0, 0.1);
    }
    assert!((c.acc - 900.045).abs() < 1e-9, "phase {}", c.acc);
    // The f32 accumulator it replaces froze here.
    let mut f = 900.0f32;
    for _ in 0..4000 {
        f = (f + (1.0f32 / 4000.0) * 0.45 * 0.1) % 1000.0;
    }
    assert_eq!(f, 900.0, "f32 would freeze at 4000 Hz speed 0.1");
    // Wraps at 1000 like before, never negative.
    let mut c = PhaseClock { acc: 999.9 };
    let ph = c.advance(1.0, 1.0);
    assert!((f64::from(ph) - 0.35).abs() < 1e-4, "{ph}");
    assert!((0.0..1000.0).contains(&c.nudge(-2.0)));
    assert_eq!(PhaseClock::default().get(), 0.0);
    // Every animation path advances the shared f64 clock.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(!body.contains("% 1000.0"), "no f32 phase accumulation left");
    assert!(body.contains("phase: &'a mut PhaseClock"));
}

#[ignore = "locale pack cut"]
#[test]
fn refresh_rate_is_reread_on_every_randr_change() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    let block = &body[body.find("        if need_screen_resize {").expect("resize block")..];
    let refresh = block.find("vblank.refresh_hz()").expect("refresh_hz in the resize block");
    let size = block.find("new_w != scr_w").expect("size check");
    assert!(refresh < size, "the refresh rate must be re-read before (not only on) a size change");
}

#[test]
fn open_context_menu_ticks_live_wallpaper_at_its_frame_rate() {
    let iv = |scene: &LiveScene, fps| menu_live_tick_interval(scene, false, fps, None);
    assert_eq!(iv(&LiveScene::Polyhedra, 60), Some(Duration::from_nanos(16_666_667)));
    assert_eq!(iv(&LiveScene::AuroraSilk, 30), Some(Duration::from_nanos(33_333_333)));
    assert_eq!(iv(&LiveScene::Starfield, 1024), Some(Duration::from_nanos(976_563)), "no 240 FPS ceiling");
    assert_eq!(iv(&LiveScene::Starfield, 2000), Some(Duration::from_nanos(500_000)));
    assert_eq!(iv(&LiveScene::Starfield, 4000), Some(Duration::from_nanos(250_000)));
    assert_eq!(iv(&LiveScene::Starfield, 0), Some(Duration::from_secs(1)));
    for scene in [LiveScene::MidnightRain, LiveScene::SakuraNight, LiveScene::TwilightComets] {
        assert_eq!(iv(&scene, 60), Some(Duration::from_nanos(16_666_667)), "{scene:?} animates behind menus");
    }
    // The hue shift ticks with the frame rate, never faster than its band gap.
    assert_eq!(iv(&LiveScene::HueShift, 60), Some(Duration::from_nanos(16_666_667)));
    assert_eq!(iv(&LiveScene::HueShift, 2000), Some(hue_pace::BAND_GAP));
    // VBlank-locked main loop: the menu ticks at the same divided refresh interval.
    let locked = Duration::from_nanos(20_833_332); // 144 Hz ÷ 3
    assert_eq!(menu_live_tick_interval(&LiveScene::Polyhedra, false, 60, Some(locked)), Some(locked));
    // Nothing to animate: the menu does not tick at all.
    assert_eq!(iv(&LiveScene::Off, 60), None);
    assert_eq!(iv(&LiveScene::Video(PathBuf::from("/tmp/loop.mp4")), 60), None);
    assert_eq!(menu_live_tick_interval(&LiveScene::Polyhedra, true, 60, None), None, "paused stays paused");

    // Both desktop menus (right click and the Menu key) go through the ticking popup.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert_eq!(body.matches("show_desktop_menu!(").count(), 2);
    assert!(!body.contains("context_menu::show_context_menu_with_expose("));
    assert!(body.contains("context_menu::show_popup_with_tick_interval("));
}

#[test]
fn live_mode_key_accepts_every_scene_and_the_legacy_starfield() {
    let kt = key_table();
    for (val, scene) in [
        ("aurora-silk", LiveScene::AuroraSilk),
        ("polyhedra", LiveScene::Polyhedra),
        ("midnight-rain", LiveScene::MidnightRain),
        ("sakura-night", LiveScene::SakuraNight),
        ("twilight-comets", LiveScene::TwilightComets),
        ("starfield", LiveScene::Starfield),
    ] {
        let v = kt.parse("wallpaper.live", &json!(val)).unwrap_or_else(|e| panic!("{val}: {e}"));
        let parsed = LiveScene::parse(v.as_str().unwrap(), "off");
        assert_eq!(parsed, scene, "{val}");
        assert!(parsed.is_procedural() && parsed.label() == val, "{val}");
    }
    assert!(!LiveScene::parse("hue-shift", "off").is_procedural());
    assert!(!LiveScene::parse("video:/tmp/loop.mp4", "off").is_procedural());
    // One handle renders every procedural scene; the theme reaches all of them.
    let mut engines = LiveEngines::new();
    engines.set_color(LiveColor::Accent, [200, 40, 90]);
    let (w, h) = (96u32, 54u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for scene in [LiveScene::MidnightRain, LiveScene::SakuraNight, LiveScene::TwilightComets, LiveScene::AuroraSilk] {
        buf.fill(0);
        assert!(engines.render_bgra(&scene, &mut buf, w, h, 3.0), "{scene:?}");
        assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "{scene:?} paints every pixel");
    }
    assert!(!engines.render_bgra(&LiveScene::Off, &mut buf, w, h, 3.0));
}

#[test]
fn live_color_key_parses_validates_and_defaults() {
    let kt = key_table();
    let spec = kt.get("wallpaper.live_color").expect("key registered");
    assert_eq!(spec.default_value(), json!("default"));
    for c in LiveColor::ALL {
        // Every theme the engines know is accepted, and the parsed value maps back to it.
        let v = kt.parse("wallpaper.live_color", &json!(c.key())).unwrap_or_else(|e| panic!("{}: {e}", c.key()));
        assert_eq!(LiveColor::parse(v.as_str().unwrap()), c);
    }
    for bad in ["rainbow", "hue-shifting", "", "#ff0000"] {
        assert!(kt.parse("wallpaper.live_color", &json!(bad)).is_err(), "{bad}");
    }
    assert_eq!(LiveColor::parse(spec.default_value().as_str().unwrap()), LiveColor::Default);
    // Anything a hand-edited config holds that the key table would refuse renders as Default.
    assert_eq!(LiveColor::parse("rainbow"), LiveColor::Default);
}

#[test]
fn popup_menus_never_pause_the_live_wallpaper_as_covering() {
    // The desktop's own context menu is an override-redirect popup.
    assert!(!may_cover_desktop(true, true));
    assert!(!may_cover_desktop(false, false), "unmapped windows cover nothing");
    assert!(may_cover_desktop(true, false), "managed windows still count");
}

pub(crate) fn make_test_desktop_state(dir: &Path) -> DesktopState {
    let mut cfg = load_config();
    cfg.desktop_dir = dir.to_path_buf();
    let store = LayoutStore::load(&dir.join("positions.json"));
    let layout = store.layout("test-key", 16, 10);
    DesktopState {
        cfg,
        scale: 2.0,
        area: RectF {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1040.0,
        },
        cw: 100.0,
        ch: 100.0,
        icon_top: 8.0,
        items: Vec::new(),
        by_id: HashMap::new(),
        layout,
        store,
        selected: HashSet::new(),
        current: None,
        anchor: None,
        hover: None,
        drop_hot: None,
        kbd_focus: false,
        window_active: true,
        cut_paths: HashSet::new(),
        rename: None,
        lasso: None,
        lasso_base: HashSet::new(),
        drag: None,
        last_click: None,
        pending_slow_rename: None,
        typed: String::new(),
        typed_at: Instant::now(),
        undo_arrange: None,
        undo: DesktopUndoStack::default(),
        menu_custom: menu_order::MenuCustomization::default(),
        arranged_by: None,
        explorer_icons: None,
        folder_style: "classic".into(),
        trash_full: false,
        slideshow: SlideshowState::default(),
        label_cache: HashMap::new(),
        label_scratch: LabelRasterScratch::new(),
        image_thumb_sizes: HashMap::new(),
    }
}

fn top_labels(items: &[MenuItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|it| match it {
            MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => {
                Some(label.clone())
            }
            MenuItem::Separator => None,
        })
        .collect()
}

#[test]
fn test_desktop_bg_menu_has_undo_redo_arrange_and_gpu_driver_settings() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-menu-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let mut st = make_test_desktop_state(&dir);
    let menu = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, false);
    let labels = top_labels(&menu);
    for req in [
        "View",
        "Sort by",
        "Refresh",
        "Paste",
        "Paste shortcut",
        "Undo",
        "Redo",
        "Open in Terminal",
        "Arrange this menu...",
        "Graphics Driver Settings",
        "GPU Tuning",
        "New",
        "Display settings",
        "Personalize",
    ] {
        assert!(
            labels.iter().any(|l| l == req),
            "desktop background menu missing '{req}': {labels:?}"
        );
    }

    // Empty stack -> Undo and Redo MUST be disabled
    for it in &menu {
        if let MenuItem::Action { id, enabled, .. } = it {
            if id == "undo" || id == "redo" {
                assert!(!enabled, "'{id}' should be disabled when stack is empty");
            }
        }
    }

    // With a Delete action on stack -> "Undo Delete" enabled!
    st.undo.push(DesktopUndoAction::Delete { items: Vec::new() });
    let menu2 = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, false, false);
    let labels2 = top_labels(&menu2);
    assert!(labels2.iter().any(|l| l == "Undo Delete"), "expected 'Undo Delete': {labels2:?}");
    assert!(
        !labels2.iter().any(|l| l == "Graphics Driver Settings"),
        "driver settings entry should be omitted when its tool is absent"
    );
    let p_gpu2 = labels2.iter().position(|l| l == "GPU Tuning").unwrap_or_else(|| {
        panic!("GPU Tuning must stay in the menu without a vendor driver tool: {labels2:?}")
    });
    let p_disp2 = labels2.iter().position(|l| l == "Display settings").unwrap();
    assert!(p_gpu2 < p_disp2, "GPU Tuning should sit above Display settings: {labels2:?}");
    for it in &menu2 {
        if let MenuItem::Action { id, enabled, .. } = it {
            if id == "undo" {
                assert!(*enabled, "'undo' should be enabled when undo stack is non-empty");
            }
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_wide_image_thumb_hit_test_uses_the_drawn_thumbnail_box() {
    let dir = std::env::temp_dir().join(format!("thanksos-desktop-thumb-hit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("shot.png"), b"not decoded in this test").unwrap();
    let mut st = make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    // 200% desktop: 76 lpx (152 px) cells, 48 lpx (96 px) icons.
    (st.cw, st.ch, st.icon_top) = (76.0, 101.0, 3.5);
    st.cfg.icon_size = 48;
    st.rescan();
    let id = st.items.iter().find(|it| it.label.starts_with("shot")).expect("shot item").id.clone();
    let c = st.cell_rect(&id, None);
    let cx = c.x + st.cw / 2.0;
    let icon_bottom = c.y + st.icon_top + 48.0;

    // Square icon (no thumbnail drawn yet): the far left of the cell is empty desktop.
    assert!(!st.item_contains(&id, false, c.x + 4.0, icon_bottom - 10.0, None));
    assert!(st.item_contains(&id, false, cx, c.y + st.icon_top + 2.0, None));

    // A drawn 140x79 px (70x39.5 lpx) preview: bottom-aligned, centered, full width hits.
    st.image_thumb_sizes.insert(id.clone(), (70.0, 39.5));
    assert!(st.item_contains(&id, false, cx - 34.0, icon_bottom - 10.0, None), "left edge of the wide thumb");
    assert!(st.item_contains(&id, false, cx + 34.0, icon_bottom - 38.0, None), "top-right of the thumb");
    assert!(
        !st.item_contains(&id, false, cx, c.y + st.icon_top + 2.0, None),
        "empty band above a 16:9 thumb stays desktop"
    );
    assert!(!st.item_contains(&id, false, c.x + 0.5, icon_bottom - 10.0, None), "cell gutter");

    // Portrait 54x96 px (27x48 lpx): full height hits, the sides don't.
    st.image_thumb_sizes.insert(id.clone(), (27.0, 48.0));
    assert!(st.item_contains(&id, false, cx, c.y + st.icon_top + 1.0, None));
    assert!(!st.item_contains(&id, false, cx - 20.0, icon_bottom - 10.0, None));
    let _ = fs::remove_dir_all(&dir);
}

fn action_index(items: &[MenuItem], want: &str) -> Option<usize> {
    items
        .iter()
        .position(|it| matches!(it, MenuItem::Action { id, .. } if id == want))
}

#[test]
fn test_desktop_bg_menu_gpu_tuning_with_and_without_driver_tool() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-gputune-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let st = make_test_desktop_state(&dir);

    // With the vendor driver tool: GPU Tuning sits right after it in one block.
    let with_tool = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, false);
    let p_drv = action_index(&with_tool, "gpu_driver_settings").expect("driver tool entry");
    let p_gpu = action_index(&with_tool, "gpu_tuning").expect("GPU Tuning with driver tool");
    assert_eq!(p_gpu, p_drv + 1, "GPU Tuning must follow Graphics Driver Settings");
    assert!(matches!(with_tool[p_drv - 1], MenuItem::Separator));
    assert!(matches!(with_tool[p_gpu + 1], MenuItem::Separator));

    // Without it (other GPU vendors): GPU Tuning keeps its own separator block.
    let no_tool = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, false, false);
    assert!(action_index(&no_tool, "gpu_driver_settings").is_none());
    let p_gpu = action_index(&no_tool, "gpu_tuning").expect("GPU Tuning without driver tool");
    assert!(matches!(no_tool[p_gpu - 1], MenuItem::Separator));
    assert!(matches!(no_tool[p_gpu + 1], MenuItem::Separator));
    assert!(p_gpu < action_index(&no_tool, "display").unwrap());

    for menu in [&with_tool, &no_tool] {
        let MenuItem::Action { label, icon, enabled, .. } = &menu[action_index(menu, "gpu_tuning").unwrap()]
        else {
            unreachable!()
        };
        assert_eq!(label, "GPU Tuning");
        assert!(*enabled, "GPU Tuning must always be clickable");
        let ic = icon.as_deref().expect("GPU Tuning must have an icon");
        assert!(ic.starts_with("tinted:#"), "GPU Tuning icon must be accent-tinted: {ic}");
        assert!(IconLoader::new().load(ic, 32).is_some(), "GPU Tuning icon must decode");
    }

    // Dispatch: opens the Settings GPU Tuning page.
    assert_eq!(GPU_TUNING_LAUNCH.0, "thanksos-settings");
    assert_eq!(GPU_TUNING_LAUNCH.1, &["--page", "gpu-tuning"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_desktop_menu_arranger_persistence_reorder_and_hide() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-arranger-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cfg_file = dir.join("config.json");

    let mut custom = menu_order::MenuCustomization::default();
    custom.set_surface(
        "desktop",
        vec![
            "Personalize".into(),
            "Display settings".into(),
            "---".into(),
            "Refresh".into(),
            "View".into(),
        ],
        vec!["Paste shortcut".into(), "Arrange this menu...".into()],
    );
    custom.save_to(&cfg_file).unwrap();
    assert!(dir.join("menu_order.json").is_file());

    let mut st = make_test_desktop_state(&dir);
    st.menu_custom = menu_order::MenuCustomization::load_from(&cfg_file);

    let arranged = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, false);
    let labels = top_labels(&arranged);
    let p_pers = labels.iter().position(|l| l == "Personalize").unwrap();
    let p_disp = labels.iter().position(|l| l == "Display settings").unwrap();
    let p_ref = labels.iter().position(|l| l == "Refresh").unwrap();
    let p_view = labels.iter().position(|l| l == "View").unwrap();
    assert!(
        p_pers < p_disp && p_disp < p_ref && p_ref < p_view,
        "desktop custom order not applied: {labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "Paste shortcut"), "hidden item leaked: {labels:?}");
    assert!(
        !labels.iter().any(|l| l == "Arrange this menu..."),
        "hidden arrange tool leaked without Shift: {labels:?}"
    );

    // Shift+right-click (show_tools = true) MUST reveal "Arrange this menu..."
    let shifted = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, true);
    assert!(
        top_labels(&shifted).iter().any(|l| l == "Arrange this menu..."),
        "Shift+right-click failed to show 'Arrange this menu...'"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_desktop_menu_icon_parity_and_no_live_wallpaper_clutter() {
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-icons-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let st = make_test_desktop_state(&dir);
    let menu = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, false);
    let labels = top_labels(&menu);

    // No raw Live Wallpaper top-level clutter (belongs inside Personalize!)
    assert!(
        !labels.iter().any(|l| l == "Live Wallpaper"),
        "top-level Live Wallpaper clutter should be removed: {labels:?}"
    );

    // Exact icon parity checks
    let mut loader = IconLoader::new();
    let mut saw_terminal = false;
    let mut saw_display = false;
    let mut saw_personalize = false;
    for it in &menu {
        if let MenuItem::Action { id, icon, shortcut, .. } = it {
            match id.as_str() {
                "refresh" => {
                    assert!(shortcut.is_none(), "Refresh should not display F5 shortcut");
                }
                "terminal" => {
                    saw_terminal = true;
                    assert!(
                        icon.is_none(),
                        "Open in Terminal must NOT carry a stray icon, got: {icon:?}"
                    );
                }
                "display" => {
                    saw_display = true;
                    let ic = icon.as_deref().expect("Display settings must have an icon");
                    assert!(
                        ic.starts_with("tinted:#"),
                        "Display settings icon must be accent-tinted, got: {ic}"
                    );
                    let pix = loader
                        .load(ic, 32)
                        .expect("Display settings tinted SVG must decode cleanly");
                    let has_colored = pix
                        .rgba
                        .as_chunks::<4>().0.iter()
                        .any(|px| px[3] > 64 && (px[0] > 0 || px[1] > 0 || px[2] > 0));
                    assert!(
                        has_colored,
                        "Display settings icon must have visible accent pixels (not black)"
                    );
                }
                "personalize" => {
                    saw_personalize = true;
                    let ic = icon.as_deref().expect("Personalize must have an icon");
                    assert!(
                        ic.starts_with("tinted:#"),
                        "Personalize icon must be accent-tinted, got: {ic}"
                    );
                    let pix = loader
                        .load(ic, 32)
                        .expect("Personalize tinted SVG must decode cleanly");
                    let has_colored = pix
                        .rgba
                        .as_chunks::<4>().0.iter()
                        .any(|px| px[3] > 64 && (px[0] > 0 || px[1] > 0 || px[2] > 0));
                    assert!(
                        has_colored,
                        "Personalize icon must have visible accent pixels (not black)"
                    );
                }
                _ => {}
            }
        }
    }
    assert!(saw_terminal && saw_display && saw_personalize);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_personalize_flag_and_settings_audit_keys() {
    assert_eq!(
        parse_desktop_cli(&["--personalize".into()]).unwrap(),
        DesktopCliAction::Personalize
    );
    assert_eq!(
        parse_desktop_cli(&["--personalize-shot".into(), "/tmp/p.png".into()]).unwrap(),
        DesktopCliAction::PersonalizeShot(PathBuf::from("/tmp/p.png"))
    );

    let kt = key_table();
    assert!(kt.parse("special.network", &json!(true)).is_ok());
    assert!(kt.parse("wallpaper.pause_on_covered", &json!(false)).is_ok());
    assert!(kt.parse("thumbnails", &json!(false)).is_ok());
    assert!(kt.parse("drop_text", &json!(false)).is_ok());

    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-net-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut cfg = load_config();
    cfg.desktop_dir = dir.clone();
    cfg.special_network = true;
    let items = scan_desktop_items(&cfg);
    assert!(
        items.iter().any(|it| it.id == "::network"),
        "special.network=true must expose ::network desktop item"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_desktop_item_menu_desktop_file_and_monochrome_icons() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-item-menu-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let desk_file = dir.join("Notes App.desktop");
    fs::write(
        &desk_file,
        "[Desktop Entry]\nType=Application\nName=Notes App\nExec=mousepad\nIcon=accessories-text-editor\n",
    )
    .unwrap();

    let mut st = make_test_desktop_state(&dir);
    st.rescan();
    let it = st
        .items
        .iter()
        .find(|i| i.id == "Notes App.desktop")
        .expect(".desktop item must be scanned")
        .clone();
    st.selected.clear();
    st.selected.insert(it.id.clone());

    let menu = build_desktop_item_menu_opts(&st, &it, false, false, false);
    let labels = top_labels(&menu);
    for req in [
        "Open",
        "Open with",
        "Quick Look",
        "Edit Text",
        "Actions",
        "Send to",
        "Rating",
        "Cut",
        "Copy",
        "Copy to",
        "Move to",
        "Duplicate",
        "Create link in...",
        "Create shortcut",
        "Delete",
        "Rename",
        "Edit this menu",
        "Arrange this menu...",
        "Copy as path",
        "Properties",
    ] {
        assert!(
            labels.iter().any(|l| l == req),
            ".desktop item menu missing '{req}': {labels:?}"
        );
    }

    // Verify exact shortcut discipline & crisp monochrome icons (NEVER black-on-dark!)
    let mut loader = IconLoader::new();
    for item in &menu {
        if let MenuItem::Action {
            id,
            shortcut,
            icon,
            danger,
            ..
        } = item
        {
            match id.as_str() {
                "item_open" | "item_cut" | "item_copy" | "item_delete" | "item_rename"
                | "item_props" | "item_copy_path" => {
                    assert!(
                        shortcut.is_none(),
                        "'{id}' must NOT show noisy shortcut clutter, got {shortcut:?}"
                    );
                }
                "item_quick_look" => {
                    assert_eq!(shortcut.as_deref(), Some("Ctrl+Space"));
                }
                "item_duplicate" => {
                    assert_eq!(shortcut.as_deref(), Some("Ctrl+D"));
                }
                _ => {}
            }
            if id == "item_delete" {
                assert!(!danger, "Delete must use normal text color, NOT jarring red danger");
            }
            if matches!(
                id.as_str(),
                "item_quick_look" | "item_cut" | "item_copy" | "item_delete" | "item_rename"
                    | "item_props"
            ) {
                let ic = icon.as_deref().unwrap_or("");
                assert!(
                    ic.starts_with("tinted:#c8c8c8:"),
                    "dark mode monochrome glyph '{id}' must use #c8c8c8 tint, got: {ic}"
                );
                let pix = loader.load(ic, 32).expect("glyph SVG must decode cleanly");
                let has_bright = pix
                    .rgba
                    .as_chunks::<4>().0.iter()
                    .any(|px| px[3] > 64 && px[0] >= 180 && px[1] >= 180 && px[2] >= 180);
                assert!(
                    has_bright,
                    "dark mode monochrome glyph '{id}' must have crisp light-gray pixels"
                );
            }
            if id == "item_edit_notepad" {
                assert_eq!(icon.as_deref(), Some("accessories-text-editor"));
            }
        }
    }

    // Light mode glyphs use #444444
    let menu_light = build_desktop_item_menu_opts(&st, &it, false, true, false);
    let cut_ic = menu_light
        .iter()
        .find_map(|m| match m {
            MenuItem::Action { id, icon, .. } if id == "item_cut" => icon.clone(),
            _ => None,
        })
        .unwrap();
    assert!(cut_ic.starts_with("tinted:#444444:"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_desktop_item_menu_variants_archive_iso_image_folder_and_specials() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-variants-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Projects")).unwrap();
    fs::write(dir.join("pack.tar.gz"), b"fake").unwrap();
    fs::write(dir.join("linux.iso"), b"fake").unwrap();
    fs::write(dir.join("photo.png"), b"fake").unwrap();

    let mut st = make_test_desktop_state(&dir);
    st.cfg.special_pc = true;
    st.cfg.special_trash = true;
    st.cfg.special_home = true;
    st.cfg.special_network = true;
    st.cfg.special_control_panel = true;
    st.rescan();

    // 1. Archive
    let arc = st.items.iter().find(|i| i.id == "pack.tar.gz").unwrap().clone();
    st.selected = [arc.id.clone()].into_iter().collect();
    let arc_labels = top_labels(&build_desktop_item_menu(&st, &arc, false));
    for req in ["Extract All...", "Extract here", "Extract to \"pack/\""] {
        assert!(arc_labels.iter().any(|l| l == req), "archive menu missing '{req}': {arc_labels:?}");
    }

    // 2. ISO
    let iso = st.items.iter().find(|i| i.id == "linux.iso").unwrap().clone();
    st.selected = [iso.id.clone()].into_iter().collect();
    let iso_labels = top_labels(&build_desktop_item_menu(&st, &iso, false));
    for req in ["Mount", "Write to USB...", "Quick Look", "Properties"] {
        assert!(iso_labels.iter().any(|l| l == req), "ISO menu missing '{req}': {iso_labels:?}");
    }

    // 3. Image
    let img = st.items.iter().find(|i| i.id == "photo.png").unwrap().clone();
    st.selected = [img.id.clone()].into_iter().collect();
    let img_labels = top_labels(&build_desktop_item_menu(&st, &img, false));
    assert!(img_labels.iter().any(|l| l == "Set as desktop background"));
    assert!(img_labels.iter().any(|l| l == "Edit Image"));
    assert!(!img_labels.iter().any(|l| l == "Edit Text"));

    // 4. Folder
    let fld = st.items.iter().find(|i| i.id == "Projects").unwrap().clone();
    st.selected = [fld.id.clone()].into_iter().collect();
    let fld_labels = top_labels(&build_desktop_item_menu(&st, &fld, true));
    for req in ["Open", "Quick Look", "Actions", "Paste", "Copy to", "Move to", "Duplicate", "Properties"] {
        assert!(fld_labels.iter().any(|l| l == req), "folder menu missing '{req}': {fld_labels:?}");
    }
    assert!(!fld_labels.iter().any(|l| l == "Open with"));

    // 5. Special icons
    let pc = st.items.iter().find(|i| i.id == "::pc").unwrap().clone();
    let pc_labels = top_labels(&build_desktop_item_menu(&st, &pc, false));
    for req in [
        "Open",
        "Map network drive...",
        "Disconnect network drive...",
        "Pin to Start",
        "Delete",
        "Properties",
    ] {
        assert!(pc_labels.iter().any(|l| l == req), "My PC menu missing '{req}': {pc_labels:?}");
    }

    let trash = st.items.iter().find(|i| i.id == "::trash").unwrap().clone();
    let trash_labels = top_labels(&build_desktop_item_menu(&st, &trash, false));
    assert_eq!(trash_labels, vec!["Open", "Empty Recycle Bin", "Properties"]);

    let home = st.items.iter().find(|i| i.id == "::home").unwrap().clone();
    let home_labels = top_labels(&build_desktop_item_menu(&st, &home, true));
    for req in ["Open", "Open in Terminal", "Paste", "Delete", "Properties"] {
        assert!(home_labels.iter().any(|l| l == req), "Home menu missing '{req}': {home_labels:?}");
    }

    let net = st.items.iter().find(|i| i.id == "::network").unwrap().clone();
    let net_labels = top_labels(&build_desktop_item_menu(&st, &net, false));
    for req in ["Open", "Map network drive...", "Delete", "Properties"] {
        assert!(net_labels.iter().any(|l| l == req), "Network menu missing '{req}': {net_labels:?}");
    }

    let cp = st.items.iter().find(|i| i.id == "::control_panel").unwrap().clone();
    let cp_labels = top_labels(&build_desktop_item_menu(&st, &cp, false));
    assert_eq!(cp_labels, vec!["Open", "Delete"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_duplicate_rating_copy_as_path_shortcut_edit_and_item_menu_arranger() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-ops-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // 1. Duplicate + unique naming + DesktopUndoStack
    let src = dir.join("notes.txt");
    fs::write(&src, b"hello world").unwrap();
    let dup1 = item_ops::duplicate_path(&src).unwrap();
    assert_eq!(dup1.file_name().unwrap().to_str().unwrap(), "notes (copy).txt");
    let dup2 = item_ops::duplicate_path(&src).unwrap();
    assert_eq!(dup2.file_name().unwrap().to_str().unwrap(), "notes (copy 2).txt");

    let mut st = make_test_desktop_state(&dir);
    st.undo.push(DesktopUndoAction::Create { path: dup1.clone() });
    assert_eq!(st.undo.undo_label(), "Undo Create");

    // 2. Rating roundtrip (xattr / sidecar)
    item_ops::set_rating(&src, 4).unwrap();
    assert_eq!(item_ops::get_rating(&src), 4);
    item_ops::set_rating(&src, 0).unwrap();
    assert_eq!(item_ops::get_rating(&src), 0);

    // 3. Copy as path formatting
    let quoted = item_ops::format_copy_as_path(&[src.clone(), dup2.clone()]);
    assert_eq!(quoted, format!("\"{}\"\n\"{}\"", src.display(), dup2.display()));

    // 4. .desktop Shortcut Properties read/write roundtrip
    let dfile = dir.join("App.desktop");
    fs::write(
        &dfile,
        "[Desktop Entry]\nType=Application\nName=Old App\nExec=/usr/bin/old\nIcon=old-icon\nTerminal=false\n",
    )
    .unwrap();
    let mut flds = item_ops::read_desktop_entry_fields(&dfile).unwrap();
    assert_eq!(flds.name, "Old App");
    flds.name = "New App".into();
    flds.exec = "/usr/bin/new --flag".into();
    flds.path = "/tmp".into();
    flds.comment = "Fast tool".into();
    flds.terminal = true;
    item_ops::write_desktop_entry_fields(&dfile, &flds).unwrap();
    let flds2 = item_ops::read_desktop_entry_fields(&dfile).unwrap();
    assert_eq!(flds2, flds);

    // 5. Item menu arranger ordering + hiding + Shift reveal
    st.rescan();
    let it = st.items.iter().find(|i| i.id == "notes.txt").unwrap().clone();
    st.selected = [it.id.clone()].into_iter().collect();
    st.menu_custom.set_surface(
        "items",
        vec!["Properties".into(), "Duplicate".into(), "Open".into()],
        vec!["Create shortcut".into(), "Arrange this menu...".into()],
    );
    let arranged = build_desktop_item_menu_opts(&st, &it, false, false, false);
    let al = top_labels(&arranged);
    assert!(al.iter().position(|l| l == "Properties").unwrap() < al.iter().position(|l| l == "Duplicate").unwrap());
    assert!(al.iter().position(|l| l == "Duplicate").unwrap() < al.iter().position(|l| l == "Open").unwrap());
    assert!(!al.iter().any(|l| l == "Create shortcut"));
    assert!(!al.iter().any(|l| l == "Arrange this menu..."));
    let shifted = build_desktop_item_menu_opts(&st, &it, false, false, true);
    assert!(top_labels(&shifted).iter().any(|l| l == "Arrange this menu..."));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_my_pc_label_view_snapshots_and_overlay_sig_hardening() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-polish-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let mut st = make_test_desktop_state(&dir);
    st.cfg.special_pc = true;
    st.cfg.special_names.remove("pc");
    st.cfg.special_names.remove("::pc");
    st.rescan();
    let pc = st.items.iter().find(|i| i.id == "::pc").unwrap();
    assert_eq!(pc.label, "My PC");

    // View submenu exposes Save icon layout... + Restore icon layout
    let menu = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, false, false);
    let view_items = menu
        .iter()
        .find_map(|it| match it {
            MenuItem::Submenu { label, items, .. } if label == "View" => Some(items),
            _ => None,
        })
        .expect("View submenu present");
    let vlabels = top_labels(view_items);
    assert!(vlabels.iter().any(|l| l == "Save icon layout..."));
    assert!(vlabels.iter().any(|l| l == "Restore icon layout"));

    // SparseOverlayCache::compute_static_sig reacts to label, area.w/h, label_lines, label_size_pt
    let s0 = SparseOverlayCache::compute_static_sig(&st);
    st.area.w += 40.0;
    let s_w = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s0, s_w, "sig must change on area.w change");

    st.area.h -= 48.0;
    let s_h = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_w, s_h, "sig must change on area.h change");

    st.cfg.label_lines = 3;
    let s_lines = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_h, s_lines, "sig must change on label_lines change");

    st.cfg.label_size_pt = 11.0;
    let s_pt = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_lines, s_pt, "sig must change on label_size_pt change");

    st.items[0].label = "Renamed Special".into();
    let s_lbl = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_pt, s_lbl, "sig must change on item label change");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_restart_quit_force_import_wallpaper_preserve_style_and_ipc_exit_code() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();

    assert_eq!(
        parse_desktop_cli(&s(&["--restart"])).unwrap(),
        DesktopCliAction::Restart { force: false }
    );
    assert_eq!(
        parse_desktop_cli(&s(&["--restart", "--force"])).unwrap(),
        DesktopCliAction::Restart { force: true }
    );
    assert_eq!(
        parse_desktop_cli(&s(&["--quit"])).unwrap(),
        DesktopCliAction::Quit { force: false }
    );
    assert_eq!(
        parse_desktop_cli(&s(&["--quit", "--force"])).unwrap(),
        DesktopCliAction::Quit { force: true }
    );
    assert_eq!(
        parse_desktop_cli(&s(&["--import-xfdesktop"])).unwrap(),
        DesktopCliAction::ImportXfdesktop
    );

    // --set-wallpaper without --style must leave style = None (preserve current style) and expand ~
    match parse_desktop_cli(&s(&["--set-wallpaper", "~/wall.png"])).unwrap() {
        DesktopCliAction::SetWallpaper { file, style } => {
            assert!(style.is_none(), "style must be None when --style is omitted");
            assert!(file.starts_with('/'), "tilde must be expanded to absolute path: {file}");
            assert!(file.ends_with("/wall.png"));
        }
        other => panic!("unexpected action: {other:?}"),
    }
    match parse_desktop_cli(&s(&["--set-wallpaper", "/tmp/w.jpg", "--style", "fit"])).unwrap() {
        DesktopCliAction::SetWallpaper { file, style } => {
            assert_eq!(style.as_deref(), Some("fit"));
            assert!(file.ends_with("/w.jpg"));
        }
        other => panic!("unexpected action: {other:?}"),
    }

    // send_ipc_command on missing socket must return exit code 1 (non-zero!)
    let missing = PathBuf::from(format!("/tmp/thanksos-desktop-no-sock-{}.sock", std::process::id()));
    assert_eq!(send_ipc_command(&missing, "reload", Duration::from_millis(50), false), 1);
}

#[test]
fn test_xfdesktop_import_shortcuts_templates_and_snapshot_rename_delete() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-p2-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let desk = dir.join("Desktop");
    let xfce = dir.join("xfce");
    fs::create_dir_all(&desk).unwrap();
    fs::create_dir_all(&xfce).unwrap();

    // 1. xfdesktop icons.screen0.rc parsing & mapping
    let rc = format!(
        "[trash:/]\nrow=0\ncol=0\n\n[{}/report.txt]\nrow=3\ncol=2\n\n[{}]\nrow=1\ncol=0\n",
        desk.display(),
        dir.display()
    );
    fs::write(xfce.join("icons.screen0-1920x1080.rc"), rc).unwrap();
    let imported = layout::import_xfdesktop_from_dir(&xfce, &desk, &dir, Some(1920), Some(1080));
    assert_eq!(imported.get("::trash"), Some(&(0.0, 0.0)));
    assert_eq!(imported.get("::home"), Some(&(0.0, 1.0)));
    assert_eq!(imported.get("report.txt"), Some(&(2.0, 3.0)));

    // 2. New > Shortcut creates clean .desktop launcher for URL & local path
    let url_sc = create_desktop_shortcut(&desk, "https://example.org/docs", Some("Docs")).unwrap();
    assert_eq!(url_sc.file_name().unwrap().to_str().unwrap(), "Docs.desktop");
    let txt = fs::read_to_string(&url_sc).unwrap();
    assert!(txt.contains("Type=Link"));
    assert!(txt.contains("URL=https://example.org/docs"));

    let local_target = desk.join("notes.txt");
    fs::write(&local_target, "hi").unwrap();
    let file_sc = create_desktop_shortcut(&desk, &local_target.to_string_lossy(), None).unwrap();
    assert!(file_sc.to_string_lossy().ends_with(".desktop"));
    let ftxt = fs::read_to_string(&file_sc).unwrap();
    assert!(ftxt.contains("URL=file://"));

    // 3. New > menu includes Shortcut + Restore icon layout > More...
    let st = make_test_desktop_state(&desk);
    let menu = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, false, false);
    let new_items = menu
        .iter()
        .find_map(|it| match it {
            MenuItem::Submenu { label, items, .. } if label == "New" => Some(items),
            _ => None,
        })
        .expect("New submenu");
    assert!(top_labels(new_items).iter().any(|l| l == "Shortcut"));
    let view_items = menu
        .iter()
        .find_map(|it| match it {
            MenuItem::Submenu { label, items, .. } if label == "View" => Some(items),
            _ => None,
        })
        .expect("View submenu");
    let restore_items = view_items
        .iter()
        .find_map(|it| match it {
            MenuItem::Submenu { label, items, .. } if label == "Restore icon layout" => Some(items),
            _ => None,
        })
        .expect("Restore icon layout submenu");
    assert!(top_labels(restore_items).iter().any(|l| l == "More..."));

    // 4. Snapshot rename & delete
    let mut pos = HashMap::new();
    pos.insert("::pc".to_string(), (0.0, 0.0));
    snapshots::take_snapshot(&dir, "16x10@76x101", 16, 10, &pos, "Auto", None).unwrap();
    let mut snaps = snapshots::list_snapshots(&dir);
    assert_eq!(snaps.len(), 1);
    assert!(snapshots::rename_snapshot(&mut snaps[0], "Work Setup"));
    assert!(snaps[0].path.to_string_lossy().ends_with("-named.json"));
    let snaps2 = snapshots::list_snapshots(&dir);
    assert_eq!(snaps2[0].name.as_deref(), Some("Work Setup"));
    assert!(snapshots::delete_snapshot(&snaps2[0]));
    assert!(snapshots::list_snapshots(&dir).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_desktop_copy_job_argv_and_bg_wake_channel() {
    let dest = Path::new("/tmp/thanksos-desktop-target");
    let srcs = vec![
        PathBuf::from("/mnt/share/movie.mkv"),
        PathBuf::from("/mnt/share/notes.txt"),
    ];

    let copy_argv = build_copy_job_argv(false, dest, &srcs);
    assert_eq!(
        copy_argv,
        vec![
            "--copy-job",
            "copy",
            "/tmp/thanksos-desktop-target",
            "/mnt/share/movie.mkv",
            "/mnt/share/notes.txt",
        ]
    );

    let move_argv = build_copy_job_argv(true, dest, &srcs);
    assert_eq!(
        move_argv,
        vec![
            "--copy-job",
            "move",
            "/tmp/thanksos-desktop-target",
            "/mnt/share/movie.mkv",
            "/mnt/share/notes.txt",
        ]
    );

    let wake = BgWakeChannel::new();
    assert!(wake.read_fd() >= 0);
    let handle = wake.handle();
    let t = std::thread::spawn(move || {
        handle.notify(BgJobDone {
            need_rescan: true,
            undo_creates: vec![PathBuf::from("/tmp/thanksos-desktop-target/movie.mkv")],
            ..BgJobDone::default()
        });
    });
    t.join().unwrap();

    let mut pfd = libc::pollfd {
        fd: wake.read_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let ready = unsafe { libc::poll(&mut pfd, 1, 200) };
    assert!(ready > 0 && (pfd.revents & libc::POLLIN) != 0);
    let drained = wake.drain();
    assert_eq!(drained.len(), 1);
    assert!(drained[0].need_rescan);
    assert_eq!(drained[0].undo_creates.len(), 1);
}

#[test]
fn test_background_trash_reports_undo_and_empties_off_thread() {
    let root = env::temp_dir().join(format!("thanksos-desk-bgtrash-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let victim = root.join("victim.txt");
    fs::write(&victim, b"x").unwrap();
    let wake = BgWakeChannel::new();
    let gone = victim.clone();
    spawn_bg_file_job(&wake.handle(), move || {
        fs::remove_file(&gone).unwrap();
        BgJobDone {
            need_rescan: true,
            undo_deletes: vec![(gone, PathBuf::from("t"), PathBuf::from("i"))],
            ..BgJobDone::default()
        }
    });
    wait_bg_file_jobs(Duration::from_secs(5));
    let done = wake.drain();
    assert_eq!(done.len(), 1);
    assert!(done[0].need_rescan && done[0].undo_deletes.len() == 1);
    assert!(!victim.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_menu_icon_tint_is_visible_for_extreme_accents() {
    for (accent, bg) in [
        ("#000000", (43, 43, 43)),
        ("#ffffff", (242, 242, 242)),
        ("not a colour", (43, 43, 43)),
    ] {
        let tint = theme::hex_to_rgb(&visible_menu_tint(accent, bg)).unwrap();
        assert!(theme::contrast_ratio_rgb(tint, bg) >= 3.5, "{accent} on {bg:?}");
    }
}

#[test]
fn test_trash_confirm_prompt_formatting() {
    let _lg = LocaleTestGuard::set("en");
    let single = vec![PathBuf::from("/tmp/Desktop/New Text Document.txt")];
    assert_eq!(
        format_trash_confirm_body(&single),
        "Are you sure you want to move 'New Text Document.txt' to the Recycle Bin?"
    );
    let multi = vec![
        PathBuf::from("/tmp/Desktop/a.txt"),
        PathBuf::from("/tmp/Desktop/b.txt"),
        PathBuf::from("/tmp/Desktop/c.txt"),
    ];
    assert_eq!(
        format_trash_confirm_body(&multi),
        "Are you sure you want to move these 3 items to the Recycle Bin?"
    );
}

#[ignore = "locale pack cut"]
#[test]
fn test_desktop_uk_i18n_menus_special_items_and_menu_order_persistence() {
    let _lg = LocaleTestGuard::set("uk");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-uk-i18n-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cfg_file = dir.join("config.json");

    let mut custom = menu_order::MenuCustomization::default();
    custom.set_surface(
        "desktop",
        vec!["Personalize".into(), "Display settings".into(), "Refresh".into(), "View".into()],
        vec!["Paste shortcut".into()],
    );
    custom.save_to(&cfg_file).unwrap();

    let mut st = make_test_desktop_state(&dir);
    st.cfg.special_pc = true;
    st.cfg.special_trash = true;
    st.cfg.special_network = true;
    st.cfg.special_control_panel = true;
    st.cfg.special_names.clear();
    st.menu_custom = menu_order::MenuCustomization::load_from(&cfg_file);
    st.rescan();

    assert_eq!(st.items.iter().find(|i| i.id == "::pc").unwrap().label, i18n::tr("My PC"));
    assert_eq!(
        st.items.iter().find(|i| i.id == "::trash").unwrap().label,
        i18n::tr("Recycle Bin")
    );
    assert_ne!(i18n::tr("My PC"), "My PC");
    assert_ne!(i18n::tr("Recycle Bin"), "Recycle Bin");

    let menu = build_desktop_empty_menu_opts(&st, false, &LiveScene::Off, true, false);
    let labels = top_labels(&menu);
    for canon in [
        "Display settings",
        "Refresh",
        "View",
        "Sort by",
        "New",
        "Open in Terminal",
        "Paste",
        "Undo",
    ] {
        let uk = i18n::tr(canon);
        assert_ne!(uk, canon, "'{canon}' must translate to Ukrainian");
        assert!(labels.iter().any(|l| l == uk), "missing uk menu item '{uk}': {labels:?}");
    }
    let uk_pers = i18n::t(MsgKey::Personalize);
    assert_ne!(uk_pers, "Personalize");
    assert!(labels.iter().any(|l| l == uk_pers), "missing uk Personalize '{uk_pers}': {labels:?}");
    assert!(!labels.iter().any(|l| l == i18n::tr("Paste shortcut")));

    let p_pers = labels.iter().position(|l| l == uk_pers).unwrap();
    let p_disp = labels.iter().position(|l| l == i18n::tr("Display settings")).unwrap();
    let p_ref = labels.iter().position(|l| l == i18n::tr("Refresh")).unwrap();
    let p_view = labels.iter().position(|l| l == i18n::tr("View")).unwrap();
    assert!(p_pers < p_disp && p_disp < p_ref && p_ref < p_view);

    let view_sub = menu
        .iter()
        .find_map(|m| match m {
            MenuItem::Submenu { label, items, .. } if label == i18n::tr("View") => Some(items),
            _ => None,
        })
        .unwrap();
    let vlabels = top_labels(view_sub);
    for sub_canon in [
        "Large icons",
        "Medium icons",
        "Small icons",
        "Auto arrange icons",
        "Align icons to grid",
        "Show desktop icons",
    ] {
        let uk = i18n::tr(sub_canon);
        assert!(vlabels.iter().any(|l| l == uk), "missing uk View item '{uk}': {vlabels:?}");
    }

    let sort_sub = menu
        .iter()
        .find_map(|m| match m {
            MenuItem::Submenu { label, items, .. } if label == i18n::tr("Sort by") => Some(items),
            _ => None,
        })
        .unwrap();
    let slabels = top_labels(sort_sub);
    for sub_canon in ["Name", "Size", "Item type", "Date modified"] {
        let uk = i18n::tr(sub_canon);
        assert!(slabels.iter().any(|l| l == uk), "missing uk Sort item '{uk}': {slabels:?}");
    }

    let new_sub = menu
        .iter()
        .find_map(|m| match m {
            MenuItem::Submenu { label, items, .. } if label == i18n::tr("New") => Some(items),
            _ => None,
        })
        .unwrap();
    let nlabels = top_labels(new_sub);
    assert!(nlabels.iter().any(|l| l == i18n::tr("Folder")));
    assert!(nlabels.iter().any(|l| l == i18n::tr("Text Document")));

    // Verify persisted menu keys remain canonical English even when arranged under uk!
    let defaults = menu_order::default_menu_keys(&menu);
    assert!(defaults.iter().any(|k| k == "Personalize"));
    assert!(defaults.iter().any(|k| k == "View"));

    let _ = fs::remove_dir_all(&dir);
}

const CELL: RectF = RectF { x: 152.0, y: 101.0, w: 76.0, h: 101.0 };
const AREA: RectF = RectF { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };

fn rename_at(text: &str, cursor: usize, cell: &RectF, area: &RectF) -> RenameLayout {
    compute_rename_layout(text, cursor, cell, cell.y + 53.5, area, 15.0, |s| s.chars().count() as f64 * 6.0)
}

#[test]
fn rename_box_hugs_its_text_inside_the_icon_cell() {
    // Short name: one line, 4 px beside the text, centered under the icon.
    let short = rename_at("a-b.txt", 3, &CELL, &AREA);
    assert_eq!(short.lines, [(0, 7)]);
    assert_eq!(short.rect.w, 7.0 * 6.0 + 2.0 * RENAME_PAD);
    assert_eq!(short.rect.x + short.rect.w / 2.0, CELL.x + CELL.w / 2.0);
    assert_eq!(short.rect.y, CELL.y + 53.5);
    assert_eq!(rename_at("", 0, &CELL, &AREA).rect.w, RENAME_MIN_W);

    // Long name: never wider than the cell, so no neighbour's label is cut; it grows downward.
    let text = "1-BEFORE-Beta1.3-Python.png";
    let long = rename_at(text, 23, &CELL, &AREA);
    assert!(long.rect.w <= CELL.w && long.rect.x >= CELL.x);
    assert!(long.rect.x + long.rect.w <= CELL.x + CELL.w);
    assert!(long.lines.len() >= 3, "{:?}", long.lines);
    assert_eq!(long.rect.h, long.lines.len() as f64 * 15.0 + RENAME_VPAD);

    // Every character keeps its place, so every caret position exists.
    for name in [text, "two words and more.txt", "ЗвітЗаГрудень_2026 фінал.docx", "x", "WWWWWWWWWWWWWWWWWWWWWWWWW"] {
        let l = rename_at(name, 0, &CELL, &AREA);
        let mut at = 0;
        for &(a, b) in &l.lines {
            assert!(a == at && b > a, "{name}: {:?}", l.lines);
            at = b;
        }
        assert_eq!(at, name.chars().count());
    }
    assert_eq!(rename_caret_line(&[(0, 9), (9, 18), (18, 27)], 9), 1);
    assert_eq!(rename_caret_line(&[(0, 9), (9, 18), (18, 27)], 27), 2);
}

#[test]
fn rename_box_stays_on_the_desktop() {
    let low = RectF { y: 960.0, ..CELL };
    let l = rename_at("1-BEFORE-Beta1.3-Python.png", 0, &low, &AREA);
    assert_eq!(l.rect.y + l.rect.h, AREA.h);
    // Taller than the desktop: shows the part with the caret.
    let tiny = RectF { h: 60.0, ..AREA };
    let name = "word ".repeat(30);
    let n = name.chars().count();
    let end = rename_at(&name, n, &CELL, &tiny);
    assert_eq!((end.lines.len(), end.lines.last().unwrap().1), (3, n));
    assert_eq!(rename_at(&name, 0, &CELL, &tiny).lines[0].0, 0);
}

/// While an item is renamed no pass may paint its label: not the still desktop, not the cached
/// overlay of the moving wallpapers.
#[test]
fn file_rename_keeps_spot_selection_and_undo() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-apply-rename-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("readme.txt"), "x").unwrap();
    let mut st = make_test_desktop_state(&dir);
    st.rescan();
    let spot = st.layout.pos.get("readme.txt").copied();
    assert!(spot.is_some());
    assert!(st.apply_file_rename("readme.txt", &dir.join("readme.txt"), &dir.join("notes (2).txt")));
    assert!(dir.join("notes (2).txt").exists() && !dir.join("readme.txt").exists());
    assert_eq!(st.layout.pos.get("notes (2).txt").copied(), spot);
    assert!(st.selected.contains("notes (2).txt"));
    assert_eq!(st.current.as_deref(), Some("notes (2).txt"));
    assert!(st.undo_last());
    assert!(dir.join("readme.txt").exists());
    // A failing rename (source gone) changes nothing.
    assert!(!st.apply_file_rename("ghost", &dir.join("ghost"), &dir.join("x")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn only_the_focused_item_of_a_multi_selection_shows_its_full_label() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-fullids-{}", std::process::id()));
    let mut st = make_test_desktop_state(&dir);
    st.selected = HashSet::from(["a".to_string()]);
    st.current = Some("a".into());
    assert_eq!(st.full_ids(), HashSet::from(["a".to_string()]));
    st.selected = HashSet::from(["a".to_string(), "b".to_string(), "c".to_string()]);
    st.current = Some("b".into());
    assert_eq!(st.full_ids(), HashSet::from(["b".to_string()]));
    st.current = None;
    assert!(st.full_ids().is_empty());
    // Keyboard focus on an unselected item still shows that item's full name.
    st.kbd_focus = true;
    st.current = Some("z".into());
    assert_eq!(st.full_ids(), HashSet::from(["z".to_string()]));
}

#[test]
fn every_item_of_a_multi_selection_keeps_its_highlight() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-multisel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.txt"), "a").unwrap();
    fs::write(dir.join("b.txt"), "b").unwrap();
    let mut st = make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    st.rescan();
    let mut eng = TextEngine::new(None);
    let mut icons = IconLoader::new();
    let probe = |st: &mut DesktopState, eng: &mut Option<TextEngine>, icons: &mut IconLoader| -> [u8; 4] {
        let fr = st.frame_rect("b.txt", false, None, eng.as_mut());
        let (x, y) = (((fr.x + 2.0) * 2.0) as usize, ((fr.y + 2.0) * 2.0) as usize);
        let mut s = ShmSurface::new_offscreen(1920, 1000);
        s.clear((10, 20, 30));
        draw_desktop_base_icons(&mut s, st, eng, icons, TextMode::HardPixel, false, None);
        let i = (y * 1920 + x) * 4;
        s.pixels()[i..i + 4].try_into().unwrap()
    };
    let plain = probe(&mut st, &mut eng, &mut icons);
    st.selected = HashSet::from(["a.txt".to_string(), "b.txt".to_string()]);
    st.current = Some("a.txt".into());
    st.label_cache.clear();
    let selected = probe(&mut st, &mut eng, &mut icons);
    assert_ne!(plain, selected, "b.txt is selected (not focused) and must still be highlighted");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refused_rename_reopens_with_typed_text_and_stem_selected() {
    let _lg = LocaleTestGuard::set("en");
    let ren = InlineRename {
        item_id: "readme.txt".into(),
        text: "big.bin".into(),
        cursor: 7,
        sel_anchor: 7,
        dragging: false,
        click_streak: None,
    }
    .reopened();
    assert_eq!(ren.text, "big.bin");
    assert_eq!((ren.sel_anchor, ren.cursor), (0, 3));
    let body = rename_conflict_body("readme.txt", "big.bin", "big (2).bin");
    assert!(body.contains("'big.bin'") && body.contains("'readme.txt'") && body.contains("'big (2).bin'"));
}

#[test]
fn renamed_item_never_shows_its_label() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-rename-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let name = "1-BEFORE-Beta1.3-Python.txt";
    fs::write(dir.join(name), "x").unwrap();
    let mut st = make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    (st.cw, st.ch, st.icon_top, st.cfg.icon_size) = (76.0, 101.0, 3.5, 48);
    st.rescan();
    let mut eng = TextEngine::new(None);
    if eng.is_none() {
        return;
    }
    let mut icons = IconLoader::new();
    let cell = st.cell_rect(name, None);
    let below = ((cell.y + st.icon_top + 48.0 + 2.0) * 2.0).ceil() as usize;
    let painted_below = |st: &mut DesktopState, eng: &mut Option<TextEngine>, icons: &mut IconLoader, hover| {
        let mut s = ShmSurface::new_offscreen(1920, 1000);
        s.clear((10, 20, 30));
        draw_desktop_base_icons(&mut s, st, eng, icons, TextMode::HardPixel, hover, Some(&HashSet::from([name.to_string()])));
        let from = (below + 2) * 1920 * 4;
        s.pixels()[from..].as_chunks::<4>().0.iter().any(|p| p[..3] != [30, 20, 10])
    };
    let idle = SparseOverlayCache::compute_static_sig(&st);
    for selected in [false, true] {
        if selected {
            st.selected.insert(name.to_string());
        }
        for hover in [true, false] {
            st.rename = None;
            assert!(painted_below(&mut st, &mut eng, &mut icons, hover), "label expected");
            st.rename = Some(InlineRename::start(&st.items[st.by_id[name]]));
            assert!(!painted_below(&mut st, &mut eng, &mut icons, hover), "label under the rename box");
        }
    }
    st.selected.clear();
    assert_ne!(SparseOverlayCache::compute_static_sig(&st), idle, "cached overlay must be rebuilt");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn new_text_document_label_stays_inside_selection_box() {
    let Some(eng_raw) = TextEngine::new(None) else {
        return;
    };
    let dir = env::temp_dir().join(format!("thanksos-desktop-label-fit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let doc_name = "New Text Document.txt";
    let long_tok = "SupercalifragilisticexpialidociousDocument.txt";
    fs::write(dir.join(doc_name), "x").unwrap();
    fs::write(dir.join(long_tok), "x").unwrap();

    let mut eng = Some(eng_raw);
    let mut icons = IconLoader::new();
    for scale in [1.0f32, 2.0f32] {
        let mut st = make_test_desktop_state(&dir);
        st.cfg.show_icons = true;
        st.cfg.label_shadow = true;
        st.scale = scale;
        (st.cw, st.ch, st.icon_top, st.cfg.icon_size) = (76.0, 101.0, 3.5, 48);
        st.rescan();

        for name in [doc_name, long_tok] {
            for full in [false, true] {
                st.label_cache.clear();
                let lines = st.lines_for(name, full, eng.as_mut());
                let fr = st.frame_rect(name, full, None, eng.as_mut());
                let dpr = f64::from(scale);
                let fx = (fr.x * dpr).round() as i32;
                let fw = (fr.w * dpr).round() as i32;
                let border_t = scale.round().max(1.0) as i32;
                let inner_left = fx + border_t;
                let inner_right = fx + fw - border_t;

                let cell = st.cell_rect(name, None);
                let cell_x_px = cell.x * dpr;
                let cell_w_px = st.cw * dpr;
                let lpx = st.cfg.label_logical_px();
                let te = eng.as_mut().unwrap();
                for line in &lines {
                    let tw = te.measure_width(line, lpx, scale, FontRole::UiRegular);
                    let tx = (cell_x_px + (cell_w_px - tw as f64) * 0.5).round() as i32;
                    let left_margin = tx - inner_left;
                    let right_margin = inner_right - (tx + tw + 2);
                    assert!(
                        left_margin > 0 && right_margin > 0,
                        "{name} ({scale}x, full={full}) line {line:?} overflowed selection box: left_margin={left_margin}, right_margin={right_margin}, tw={tw}, fx={fx}, fw={fw}"
                    );
                }

                // Render selected icon without selection box first, then check label pixels stay inside [inner_left, inner_right)
                let w_px = (st.cw * dpr).ceil() as u32 + 32;
                let h_px = (st.ch * dpr).ceil() as u32 + 32;
                let mut surf = ShmSurface::new_offscreen(w_px, h_px);
                surf.clear((10, 20, 30));
                st.selected.clear();
                draw_single_item(&mut surf, &mut st, &mut eng, &mut icons, name, false, false, false, false, None, false, full);
                let label_top_y = ((cell.y + st.icon_top + st.cfg.icon_size as f64 + 1.0) * dpr).floor() as i32;
                for py in label_top_y.max(0)..(h_px as i32) {
                    for px in 0..(w_px as i32) {
                        let off = ((py as u32 * w_px + px as u32) * 4) as usize;
                        let p = &surf.pixels()[off..off + 4];
                        if p[..3] != [30, 20, 10] {
                            assert!(
                                px >= inner_left && px < inner_right,
                                "{name} ({scale}x, full={full}) painted label pixel at x={px} outside selection inner [{inner_left}, {inner_right})"
                            );
                        }
                    }
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn screensaver_config_cli_scene_resolution_and_dismiss_rules() {
    // 1. CLI parses --preview-screensaver cleanly.
    assert_eq!(
        parse_desktop_cli(&["--preview-screensaver".into()]).unwrap(),
        DesktopCliAction::PreviewScreensaver
    );

    // 2. key_table exposes screensaver.minutes and screensaver.scene with clean defaults.
    let kt = key_table();
    let eff = kt.effective(&Map::new());
    assert_eq!(eff.get("screensaver.minutes"), Some(&json!(0)));
    assert_eq!(eff.get("screensaver.scene"), Some(&json!("same")));

    // 3. Scene resolution: "same" follows procedural desktop live scene, falls back to AuroraSilk.
    assert_eq!(resolve_screensaver_scene("same", "solar-system"), LiveScene::SolarSystem);
    assert_eq!(resolve_screensaver_scene("same", "off"), LiveScene::AuroraSilk);
    assert_eq!(resolve_screensaver_scene("same", "hue-shift"), LiveScene::AuroraSilk);
    assert_eq!(resolve_screensaver_scene("synthwave-grid", "off"), LiveScene::SynthwaveGrid);
    assert_eq!(resolve_screensaver_scene("unknown-scene", "cozy-embers"), LiveScene::AuroraSilk);

    // 4. Dismiss logic: immediate on KeyPress; ButtonPress/Motion > 8px; 300ms preview grace.
    let zero = Duration::ZERO;
    let during_grace = Duration::from_millis(120);
    let after_grace = Duration::from_millis(350);

    assert!(screensaver_should_dismiss(ScreensaverInput::KeyPress, false, zero));
    assert!(screensaver_should_dismiss(ScreensaverInput::KeyPress, true, zero));
    assert!(screensaver_should_dismiss(ScreensaverInput::ButtonPress, false, zero));
    assert!(!screensaver_should_dismiss(ScreensaverInput::ButtonPress, true, during_grace));
    assert!(screensaver_should_dismiss(ScreensaverInput::ButtonPress, true, after_grace));
    assert!(!screensaver_should_dismiss(ScreensaverInput::Motion { dx: 6, dy: 5 }, false, zero));
    assert!(screensaver_should_dismiss(ScreensaverInput::Motion { dx: 9, dy: 0 }, false, zero));
    assert!(!screensaver_should_dismiss(ScreensaverInput::Motion { dx: 40, dy: 0 }, true, during_grace));
    assert!(screensaver_should_dismiss(ScreensaverInput::Motion { dx: 9, dy: 0 }, true, after_grace));
}
