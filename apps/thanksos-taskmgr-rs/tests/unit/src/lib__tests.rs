// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::telemetry::{is_whole_disk, ProcSection};
    use crate::theme_tm::TmPalette;
    use std::sync::{Mutex, MutexGuard};

    static LOCALE_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct LocaleTestGuard {
        _lock: MutexGuard<'static, ()>,
        prev: String,
    }

    impl LocaleTestGuard {
        fn set(loc: &str) -> Self {
            let lock = LOCALE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let prev = i18n::active_locale();
            let _ = i18n::set_active_locale(loc);
            Self { _lock: lock, prev }
        }
    }

    impl Drop for LocaleTestGuard {
        fn drop(&mut self) {
            let _ = i18n::set_active_locale(&self.prev);
        }
    }

    #[test]
    fn test_whole_disk_filter() {
        assert!(is_whole_disk("nvme0n1"));
        assert!(!is_whole_disk("nvme0n1p1"));
        assert!(is_whole_disk("sda"));
        assert!(!is_whole_disk("sda1"));
        assert!(!is_whole_disk("loop0"));
        assert!(!is_whole_disk("zram0"));
        assert!(!is_whole_disk("dm-0"));
    }

    #[test]
    fn test_telemetry_ring_and_protected_guard() {
        let mut tel = Telemetry::new();
        tel.sample_sys(true, None);
        tel.groups.push(mk_group_with_pid(1));
        assert!(tel.mem_total_kb > 0);
        assert!(!tel.procs.is_empty());
        assert!(!kill_pid_safe(1, false));
        assert!(!kill_pid_safe(std::process::id(), false));
    }

    fn px_at(s: &ShmSurface, x: i32, y: i32) -> (u8, u8, u8) {
        let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
        let p = s.pixels();
        (p[i + 2], p[i + 1], p[i])
    }

    #[test]
    fn test_modern_palette_is_titanium_neon_and_classic_untouched() {
        use thanksos_common_rs::theme::UiStyle;
        let classic = TmPalette::for_style(false, UiStyle::Classic, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert!(!classic.modern);
        assert_eq!(classic.bg, (0x20, 0x20, 0x20));
        assert_eq!(classic.panel, (0x2b, 0x2b, 0x2b));
        assert_eq!(classic.border, (0x53, 0x53, 0x53));
        assert_eq!(classic.heat(0.0), (0x2c, 0x2a, 0x21));

        let m = TmPalette::for_style(false, UiStyle::Modern, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert!(m.modern);
        assert_eq!(m.canvas, (0x0b, 0x10, 0x18), "window canvas");
        assert_eq!(m.bg, (0x10, 0x18, 0x26), "table / page surface");
        assert_eq!(m.nav, (0x14, 0x1f, 0x30), "header + tab bar");
        assert_eq!(m.border, (0x24, 0x35, 0x4d), "hairline dividers");
        assert_eq!(m.line, (0x24, 0x35, 0x4d));
        assert_eq!(m.hover, (0x16, 0x23, 0x38), "row hover");
        assert_eq!(m.text, (0xee, 0xf4, 0xff));
        assert_eq!(m.graph_bg, (0x0b, 0x10, 0x18));
        // Heat map starts on the neon surface (no brown-grey cells) and warms up.
        assert_eq!(m.heat(0.0), m.panel);
        assert!(m.heat(0.9).0 > m.heat(0.2).0);
        // Graph series colours stay the semantic Classic ones.
        assert_eq!(m.cpu, classic.cpu);

        let ml = TmPalette::for_style(true, UiStyle::Modern, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert!(ml.light && ml.modern);
        assert_eq!(ml.canvas, (0xf2, 0xf6, 0xfc));
        assert_eq!(ml.bg, (0xff, 0xff, 0xff));
        assert_eq!(ml.border, (0xc5, 0xd4, 0xe8));
        assert_eq!(TmPalette::for_style(true, UiStyle::Classic, thanksos_common_rs::theme::DEFAULT_ACCENT).bg, (0xff, 0xff, 0xff));

        // No flat warm-grey Classic remnants in any Modern surface slot.
        for c in [m.bg, m.canvas, m.nav, m.panel, m.hover, m.hover_soft, m.border, m.btn_bg, m.field_bg, m.graph_bg] {
            assert!(c.2 > c.0, "Modern slot {c:?} is neutral grey");
        }
    }

    #[test]
    fn test_frame_box_classic_is_exact_stroke_rect() {
        let classic = TmPalette::for_mode(false);
        let mut a = ShmSurface::new_offscreen(80, 50);
        let mut b = ShmSurface::new_offscreen(80, 50);
        a.clear((1, 2, 3));
        b.clear((1, 2, 3));
        a.fill_rect(10, 10, 50, 30, (9, 9, 9));
        b.fill_rect(10, 10, 50, 30, (9, 9, 9));
        classic.frame_box(&mut a, 10, 10, 50, 30, 1, classic.cpu, 2.0);
        b.stroke_rect(10, 10, 50, 30, 1, classic.cpu);
        assert_eq!(a.pixels(), b.pixels());

        let m = TmPalette::for_style(false, thanksos_common_rs::theme::UiStyle::Modern, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let mut c = ShmSurface::new_offscreen(80, 50);
        c.clear((1, 2, 3));
        c.fill_rect(10, 10, 50, 30, (9, 9, 9));
        m.frame_box(&mut c, 10, 10, 50, 30, 1, m.cpu, 2.0);
        assert_eq!(px_at(&c, 10, 10), (1, 2, 3), "Modern box corner is rounded off");
        assert_eq!(px_at(&c, 35, 25), (9, 9, 9), "interior untouched");
    }

    #[test]
    fn test_render_frame_modern_vs_classic() {
        let _lg = LocaleTestGuard::set("en");
        use crate::render::render_frame_with;
        use thanksos_common_rs::theme::UiStyle;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let cfg = TaskMgrConfig {
            theme_mode: "dark".into(),
            ..TaskMgrConfig::default()
        };
        let tel = Telemetry::new();
        let scale = 1.0;
        let (w, h) = (900u32, 600u32);
        let paint = |pal: &TmPalette, text: &mut TextEngine, icons: &mut IconLoader, ui: &mut UiState| {
            let mut surf = ShmSurface::new_offscreen(w, h);
            let hits = render_frame_with(&mut surf, text, icons, &tel, &cfg, ui, pal, scale);
            (surf, hits)
        };

        let classic = TmPalette::for_style(false, UiStyle::Classic, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let modern = TmPalette::for_style(false, UiStyle::Modern, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let mut ui = UiState::default();
        let (cs, chits) = paint(&classic, &mut text, &mut icons, &mut ui);
        let mut ui = UiState::default();
        let (ms, mhits) = paint(&modern, &mut text, &mut icons, &mut ui);

        // Same layout: Modern only restyles, every hit target stays put.
        let rects = |hs: &[HitRect]| hs.iter().map(|r| (r.x, r.y, r.w, r.h)).collect::<Vec<_>>();
        assert_eq!(rects(&chits), rects(&mhits));

        // Header strip (menu bar area, right side, no text there).
        assert_eq!(px_at(&cs, w as i32 - 3, 3), classic.bg);
        assert_eq!(px_at(&ms, w as i32 - 300, 3), modern.nav);
        // Footer.
        assert_eq!(px_at(&ms, w as i32 / 2, h as i32 - 2), modern.canvas);
        assert_eq!(px_at(&cs, w as i32 / 2, h as i32 - 2), classic.bg);

        // Search pill: its top-right corner pixel is the header, not a square border.
        let sb = mhits.iter().find(|r| matches!(r.target, HitTarget::SearchBox)).expect("search box");
        assert_eq!(px_at(&ms, sb.x + sb.w - 1, sb.y), modern.nav, "search pill corner");
        assert_ne!(px_at(&cs, sb.x + sb.w - 1, sb.y), classic.bg, "Classic search box stays square");
        assert_eq!(px_at(&ms, sb.x + sb.w / 2, sb.y + sb.h / 2), modern.field_bg);

        // Active tab: rounded accent-soft pill with an accent underline.
        let tab = mhits.iter().find(|r| matches!(r.target, HitTarget::Tab(MainTab::Processes))).expect("tab");
        assert_eq!(px_at(&ms, tab.x + tab.w / 2, tab.y + 3), modern.tab_sel);
        assert_eq!(px_at(&ms, tab.x + 1, tab.y), modern.nav, "tab pill corner");

        // No flat warm-grey Classic remnants anywhere in the Modern frame.
        let warm = [(0x20, 0x20, 0x20), (0x2b, 0x2b, 0x2b), (0x1e, 0x1e, 0x1e), (0x19, 0x19, 0x19), (0x53, 0x53, 0x53)];
        for y in (0..h as i32).step_by(7) {
            for x in (0..w as i32).step_by(7) {
                let p = px_at(&ms, x, y);
                assert!(!warm.contains(&p), "Classic grey {p:?} at ({x},{y}) in Modern");
            }
        }
    }

    fn mk_group_with_pid(pid: u32) -> crate::telemetry::ProcGroup {
        let mut g = mk_group("Dummy", "app:Dummy", 1.0, 1024);
        g.section = ProcSection::Apps;
        g.children.push(crate::telemetry::ProcEntry {
            pid,
            ppid: 1,
            name: "dummy".into(),
            group_key: "Dummy".into(),
            icon_key: String::new(),
            cgroup_unit: String::new(),
            cmdline: "/usr/bin/dummy".into(),
            exe_path: "/usr/bin/dummy".into(),
            uid: 1000,
            user: "user".into(),
            status: "Running".into(),
            is_app: true,
            is_kthread: false,
            cpu_pct: 1.0,
            mem_kb: 1024,
            rss_kb: 1024,
            rss_anon_kb: 1024,
            rss_shmem_kb: 0,
            vsize_kb: 2048,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            gpu_engine: String::new(),
            power_score: 0.0,
            power_trend_score: 0.0,
            threads: 1,
            nice: 0,
            start_ticks: 100,
            cpu_ticks: 10,
            priority: "Normal".into(),
        });
        g
    }

    #[test]
    fn test_modern_end_task_is_accent_pill() {
        let _lg = LocaleTestGuard::set("en");
        use crate::render::render_frame_with;
        use thanksos_common_rs::theme::UiStyle;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let cfg = TaskMgrConfig {
            theme_mode: "dark".into(),
            ..TaskMgrConfig::default()
        };
        let mut tel = Telemetry::new();
        tel.groups.push(mk_group_with_pid(1));
        let modern = TmPalette::for_style(false, UiStyle::Modern, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let mut ui = UiState {
            selected_proc_key: Some("app:Dummy".into()),
            selected_pid: Some(1),
            ..UiState::default()
        };
        let mut surf = ShmSurface::new_offscreen(900, 600);
        let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &modern, 1.0);
        let b = hits.iter().find(|r| matches!(r.target, HitTarget::FooterAction)).expect("End task");
        assert_eq!(px_at(&surf, b.x + 3, b.y + b.h / 2 - 5), modern.tok.accent, "accent fill");
        assert_eq!(px_at(&surf, b.x, b.y), modern.canvas, "pill corner is the footer canvas");
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_cozy_warm_and_pastel_modern_colors_propagation() {
        let _lg = LocaleTestGuard::set("en");
        use thanksos_common_rs::i18n::{t_for, MsgKey};
        use thanksos_common_rs::theme::{contrast_ratio_rgb, UiStyle};
        use thanksos_common_rs::themes_gallery::find_theme;

        for id in ["warm-cream", "latte-linen", "sakura-pastel", "sky-pastel"] {
            let preset = find_theme(id).expect(id);
            let overrides = preset.modern_colors_map();
            let pal = TmPalette::for_style_with_overrides(
                true,
                UiStyle::Modern,
                preset.accent_hex,
                &overrides,
            );
            assert!(pal.modern && pal.light, "{id}: modern light");
            assert_eq!(pal.canvas, preset.surface_bg, "{id}: canvas");
            assert_eq!(pal.bg, preset.card_bg, "{id}: card/bg");
            assert_eq!(pal.text, preset.text_fg, "{id}: text");
            assert_eq!(pal.grey, preset.muted_fg, "{id}: muted");
            assert!(
                contrast_ratio_rgb(pal.text, pal.bg) >= 4.5,
                "{id}: text contrast"
            );
            assert!(
                contrast_ratio_rgb(pal.blue, pal.bg) >= 3.5,
                "{id}: accent contrast"
            );

            // Classic Sharp stays untouched even when modern_colors is present.
            let classic = TmPalette::for_style_with_overrides(
                true,
                UiStyle::Classic,
                preset.accent_hex,
                &overrides,
            );
            assert!(!classic.modern);
            assert_eq!(classic.bg, (0xff, 0xff, 0xff));

            // Pinned Dark mode ignores light Cozy/Pastel surface overrides.
            let pinned_dark = TmPalette::for_style_with_overrides(
                false,
                UiStyle::Modern,
                preset.accent_hex,
                &overrides,
            );
            assert_ne!(pinned_dark.canvas, preset.surface_bg);
            assert!(pinned_dark.bg.0 < 60 && pinned_dark.bg.1 < 60);
        }

        // Dark presets (Amber Dusk / Nordic Slate) also propagate cleanly, and pinned Light
        // rejects dark surface overrides.
        for id in ["amber-dusk", "nordic-slate"] {
            let preset = find_theme(id).expect(id);
            let overrides = preset.modern_colors_map();
            let pal = TmPalette::for_style_with_overrides(
                false,
                UiStyle::Modern,
                preset.accent_hex,
                &overrides,
            );
            assert!(pal.modern && !pal.light);
            assert_eq!(pal.canvas, preset.surface_bg, "{id}: dark canvas");
            assert_eq!(pal.bg, preset.card_bg, "{id}: dark card");
            assert_eq!(pal.text, preset.text_fg, "{id}: dark text");

            let pinned_light = TmPalette::for_style_with_overrides(
                true,
                UiStyle::Modern,
                preset.accent_hex,
                &overrides,
            );
            assert_eq!(pinned_light.bg, (0xff, 0xff, 0xff));
        }

        // Verify i18n common button/label English defaults & Ukrainian translations.
        assert_eq!(t_for("en", MsgKey::Ok), "OK");
        assert_eq!(t_for("en", MsgKey::Cancel), "Cancel");
        assert_eq!(t_for("en", MsgKey::Close), "Close");
        assert_eq!(t_for("en", MsgKey::Refresh), "Refresh");
        assert_eq!(t_for("en", MsgKey::Properties), "Properties");
        assert_ne!(t_for("uk", MsgKey::Properties), "Properties");
    }

    #[test]
    fn test_ui_style_state_switches_live() {
        use crate::theme_tm::{set_ui_style, ui_style};
        use thanksos_common_rs::theme::UiStyle;
        set_ui_style(UiStyle::Modern);
        assert_eq!(ui_style(), UiStyle::Modern);
        assert!(TmPalette::current(false).modern);
        set_ui_style(UiStyle::Classic);
        assert_eq!(ui_style(), UiStyle::Classic);
        let c = TmPalette::current(false);
        assert!(!c.modern);
        assert_eq!(c.bg, (0x20, 0x20, 0x20));
    }

    #[test]
    fn test_theme_heatmap_dark_and_light() {
        let dark = TmPalette::for_mode(false);
        let light = TmPalette::for_mode(true);
        assert_eq!(dark.bg, (0x20, 0x20, 0x20));
        assert_eq!(light.bg, (0xff, 0xff, 0xff));
        assert_eq!(dark.heat(0.0), (0x2c, 0x2a, 0x21));
        assert_eq!(dark.heat(0.9), (0xd8, 0x4a, 0x16));
        assert_eq!(light.heat(0.0), (0xff, 0xf4, 0xc4));
        assert_eq!(light.heat(0.9), (0xfc, 0x6b, 0x21));
    }

    #[test]
    fn test_options_menu_has_all_cpp_entries_and_submenus() {
        let _lg = LocaleTestGuard::set("en");
        let cfg = TaskMgrConfig::default();
        let items = build_options_menu(&cfg);
        assert_eq!(items.len(), 16, "Options menu must have 7 flags + 6 submenus + 3 separators");
        let labels: Vec<&str> = items
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.as_str()),
                MenuItem::Separator => None,
            })
            .collect();
        assert_eq!(
            labels,
            vec![
                "Always on top",
                "Minimize on use",
                "Hide when minimized",
                "Show tray icon with CPU graph",
                "Keep running in the background (instant open)",
                "Record app history",
                "Always ask before ending a task",
                "Theme",
                "Style",
                "Font",
                "Text size",
                "Network units",
                "Set default tab",
            ]
        );
    }

    #[test]
    fn test_three_section_processes_and_network_unit_formatting() {
        let _lg = LocaleTestGuard::set("en");
        let mut tel = Telemetry::new();
        tel.sample_sys(true, None);
        tel.groups.push(mk_group_with_pid(1));
        let has_sys = tel.groups.iter().any(|g| g.section == ProcSection::System);
        let has_bg = tel.groups.iter().any(|g| g.section == ProcSection::Background);
        assert!(has_sys, "expected System processes section");
        assert!(has_bg, "expected Background processes section");
        assert_eq!(crate::telemetry::fmt_net_rate(1024.0 * 1024.0, 5), "1.00 MB/s");
        assert_eq!(crate::telemetry::fmt_total_bytes(192_864_314_725.0), "179.6 GB");
        assert_eq!(crate::telemetry::fmt_hms(311_709.0), "86:35:09");
    }

    #[test]
    fn test_memory_composition_dmi_and_pools() {
        let _lg = LocaleTestGuard::set("en");
        let sample_dmi = "\
Memory Device
\tSize: No Module Installed
\tForm Factor: Unknown
Memory Device
\tSize: 32 GB
\tForm Factor: DIMM
\tSpeed: 3200 MT/s
\tConfigured Memory Speed: 3200 MT/s
Memory Device
\tSize: No Module Installed
Memory Device
\tSize: 32 GB
\tForm Factor: DIMM
\tConfigured Memory Speed: 3200 MT/s
";
        let (spd, slots, ff) = crate::telemetry::parse_dmi_memory(sample_dmi);
        assert_eq!(spd, "3200 MT/s");
        assert_eq!(slots, "2 of 4");
        assert_eq!(ff, "DIMM");

        let mut tel = Telemetry::new();
        tel.sample_sys(false, None);
        assert!(tel.mem_sreclaim_kb > 0, "expected SReclaimable (Paged pool) > 0");
        assert!(tel.mem_sunreclaim_kb > 0, "expected SUnreclaim (Non-paged pool) > 0");
        let (in_use, _mod_kb, _standby, free) = tel.mem_composition_kb();
        assert!(in_use > 0 && free > 0);
    }

    #[test]
    fn test_disk_transfer_rate_rings_and_mount_formatting() {
        let _lg = LocaleTestGuard::set("en");
        assert_eq!(
            crate::telemetry::compact_mounts(&["/".into(), "/boot/efi".into()], true),
            "C: (/, /boot/efi)"
        );
        assert_eq!(crate::telemetry::fmt_bytes(1_500_000_000_000.0, 0), "1.4 TB");
        assert_eq!(crate::telemetry::fmt_rate_bytes(0.0), "0.0 KB/s");
        assert_eq!(crate::telemetry::fmt_rate_bytes(4096.0), "4.0 KB/s");
        assert_eq!(crate::telemetry::fmt_rate_bytes(102400.0), "100 KB/s");
        assert_eq!(crate::telemetry::fmt_rate_bytes(190.7 * 1024.0 * 1024.0), "190.7 MB/s");
        assert!(crate::telemetry::nice_max(21504.0) >= 21504.0);

        let mut tel = Telemetry::new();
        tel.sample_sys(false, None);
        tel.sample_sys(false, None);
        if let Some(d) = tel.disks.first() {
            assert!(d.read_hist.slice_last(60).len() >= 2);
            assert!(d.write_hist.slice_last(60).len() >= 2);
        }
    }

    #[test]
    fn test_gpu_slot_switching_swap_reset_and_enabled_menu() {
        let _lg = LocaleTestGuard::set("en");
        let mut cfg = TaskMgrConfig::default();
        assert_eq!(
            cfg.normalized_gpu_slots(),
            ["3d", "copy", "enc", "dec", "vram", "power"]
        );
        // Switch slot 0 to temp (new metric not in slots)
        assert!(cfg.set_gpu_slot(0, "temp"));
        assert_eq!(cfg.normalized_gpu_slots()[0], "temp");
        // Switch slot 0 to vram (currently in slot 4 -> must swap!)
        assert!(cfg.set_gpu_slot(0, "vram"));
        let slots = cfg.normalized_gpu_slots();
        assert_eq!(slots[0], "vram");
        assert_eq!(slots[4], "temp");
        // All menu items MUST be enabled (never greyed out!)
        let items = build_gpu_slot_items(&cfg, 0, false);
        assert_eq!(items.len(), ALL_GPU_METRIC_IDS.len());
        for it in &items {
            assert!(it.is_selectable(), "GPU metric menu item must be enabled, not greyed out!");
        }
        // Unsplit Intel iGPU labels "Video Decode" -> "Video"
        let items_unsplit = build_gpu_slot_items(&cfg, 0, true);
        let has_video = items_unsplit.iter().any(|it| {
            matches!(it, MenuItem::Action { label, .. } if label == "Video")
        });
        assert!(has_video, "Intel unsplit engine must expose 'Video' label");
        cfg.reset_gpu_slots();
        assert_eq!(cfg.normalized_gpu_slots()[0], "3d");
    }

    #[test]
    fn test_summary_view_compact_size_and_affinity_details() {
        assert_eq!(compute_summary_logical_size(9, true, 1080), (250, 570));
        assert_eq!(compute_summary_logical_size(9, false, 1080), (188, 408));
        assert_eq!(compute_summary_logical_size(20, true, 700), (250, 620));

        // Affinity dialog width & bounds for 1, 16, and 128 cores
        let (w1, _h1) = dialogs::affinity_dialog_logical_size(1);
        let (w16, _h16) = dialogs::affinity_dialog_logical_size(16);
        let (w128, h128) = dialogs::affinity_dialog_logical_size(128);
        assert!(w1 >= 440, "1-core affinity width {w1} < 440");
        assert!(w16 >= 480, "16-core affinity width {w16} must be >= 480 (got {w16})");
        assert_eq!(w16, 496);
        assert_eq!(w128, 496);
        assert!(h128 <= 580);

        let my_pid = std::process::id();
        let aff = crate::telemetry::get_process_affinity(my_pid).expect("sched_getaffinity self");
        assert!(!aff.is_empty());
        assert!(crate::telemetry::set_process_affinity(my_pid, &[]).is_err());

        let mut tel = Telemetry::new();
        tel.sample_sys(true, None);
        tel.groups.push(mk_group_with_pid(1));
        let details = read_process_details(my_pid, &tel.procs, tel.cpu_meta.logical as usize)
            .expect("read_process_details self");
        assert_eq!(details.pid, my_pid);
        assert!(details.threads >= 1);
        assert!(!details.affinity.is_empty());
    }

    fn mk_tmp_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "thanksos-taskmgr-ut-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_hybrid_cpu_detection_intel_amd_and_homogeneous() {
        use crate::telemetry::{detect_cpu_kinds_at, CpuKind};

        // 1. Intel hybrid (cpu_core = 0-7, cpu_atom = 8-15)
        let d_intel = mk_tmp_dir("intel-hyb");
        let _ = fs::create_dir_all(d_intel.join("sys/devices/cpu_core"));
        let _ = fs::create_dir_all(d_intel.join("sys/devices/cpu_atom"));
        let _ = fs::write(d_intel.join("sys/devices/cpu_core/cpus"), "0-7\n");
        let _ = fs::write(d_intel.join("sys/devices/cpu_atom/cpus"), "8-15\n");
        let kinds = detect_cpu_kinds_at(&d_intel, 16);
        assert_eq!(kinds.len(), 16);
        assert_eq!(kinds.iter().filter(|&&k| k == CpuKind::Performance).count(), 8);
        assert_eq!(kinds.iter().filter(|&&k| k == CpuKind::Efficiency).count(), 8);
        assert_eq!(kinds[0], CpuKind::Performance);
        assert_eq!(kinds[7], CpuKind::Performance);
        assert_eq!(kinds[8], CpuKind::Efficiency);
        assert_eq!(kinds[15], CpuKind::Efficiency);
        let _ = fs::remove_dir_all(&d_intel);

        // 2. AMD Zen4c hybrid (cpuinfo_max_freq differs: 0-3 @ 5.1 GHz, 4-11 @ 3.3 GHz)
        let d_amd = mk_tmp_dir("amd-hyb");
        for i in 0..12 {
            let p = d_amd.join(format!("sys/devices/system/cpu/cpu{i}/cpufreq"));
            let _ = fs::create_dir_all(&p);
            let freq = if i < 4 { "5100000\n" } else { "3300000\n" };
            let _ = fs::write(p.join("cpuinfo_max_freq"), freq);
        }
        let kinds_a = detect_cpu_kinds_at(&d_amd, 12);
        assert_eq!(kinds_a.iter().filter(|&&k| k == CpuKind::Performance).count(), 4);
        assert_eq!(kinds_a.iter().filter(|&&k| k == CpuKind::Efficiency).count(), 8);
        assert_eq!(kinds_a[0], CpuKind::Performance);
        assert_eq!(kinds_a[4], CpuKind::Efficiency);
        let _ = fs::remove_dir_all(&d_amd);

        // 3. Homogeneous CPU (all 4.0 GHz -> NOT hybrid!)
        let d_hom = mk_tmp_dir("hom");
        for i in 0..16 {
            let p = d_hom.join(format!("sys/devices/system/cpu/cpu{i}/cpufreq"));
            let _ = fs::create_dir_all(&p);
            let _ = fs::write(p.join("cpuinfo_max_freq"), "4000000\n");
        }
        let kinds_h = detect_cpu_kinds_at(&d_hom, 16);
        assert!(kinds_h.iter().all(|&k| k == CpuKind::Standard));
        let _ = fs::remove_dir_all(&d_hom);
    }

    #[test]
    fn test_multi_gpu_drm_amd_intel_igpu_and_zero_gpu_vm() {
        use crate::nvml::DrmScanner;

        // 0-GPU VM sysroot -> empty Vec, zero panics!
        let d_empty = mk_tmp_dir("drm-empty");
        let mut sc_empty = DrmScanner::with_sysroot(d_empty.clone());
        let gpus_empty = sc_empty.sample_drm_cards(1.0, false, 16 * 1024 * 1024);
        assert!(gpus_empty.is_empty());
        let _ = fs::remove_dir_all(&d_empty);

        // Dual-GPU sysroot: card0 = AMD dGPU (boot_vga=0), card1 = Intel i915 iGPU (boot_vga=1)
        let d_dual = mk_tmp_dir("drm-dual");
        // card0: AMD amdgpu
        let c0 = d_dual.join("sys/class/drm/card0/device");
        let _ = fs::create_dir_all(c0.join("hwmon/hwmon0"));
        let _ = fs::create_dir_all(d_dual.join("sys/bus/pci/drivers/amdgpu"));
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(
            d_dual.join("sys/bus/pci/drivers/amdgpu"),
            c0.join("driver"),
        );
        let _ = fs::write(c0.join("vendor"), "0x1002\n");
        let _ = fs::write(c0.join("device"), "0x744c\n");
        let _ = fs::write(c0.join("boot_vga"), "0\n");
        let _ = fs::write(c0.join("product_name"), "AMD Radeon RX 7900 XTX\n");
        let _ = fs::write(c0.join("gpu_busy_percent"), "42\n");
        let _ = fs::write(c0.join("mem_info_vram_total"), format!("{}\n", 24u64 * 1024 * 1024 * 1024));
        let _ = fs::write(c0.join("mem_info_vram_used"), format!("{}\n", 4u64 * 1024 * 1024 * 1024));
        let _ = fs::write(c0.join("hwmon/hwmon0/temp1_input"), "63000\n");
        let _ = fs::write(c0.join("hwmon/hwmon0/power1_average"), "185000000\n");

        // card1: Intel i915 integrated GPU (boot_vga=1)
        let c1 = d_dual.join("sys/class/drm/card1/device");
        let _ = fs::create_dir_all(c1.join("hwmon/hwmon1"));
        let _ = fs::create_dir_all(d_dual.join("sys/bus/pci/drivers/i915"));
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(
            d_dual.join("sys/bus/pci/drivers/i915"),
            c1.join("driver"),
        );
        let _ = fs::write(c1.join("vendor"), "0x8086\n");
        let _ = fs::write(c1.join("device"), "0x9a49\n");
        let _ = fs::write(c1.join("boot_vga"), "1\n");
        let _ = fs::write(d_dual.join("sys/class/drm/card1/gt_act_freq_mhz"), "950\n");
        let _ = fs::write(d_dual.join("sys/class/drm/card1/gt_max_freq_mhz"), "1300\n");
        let _ = fs::write(c1.join("hwmon/hwmon1/temp1_input"), "48000\n");

        let mut sc_dual = DrmScanner::with_sysroot(d_dual.clone());
        let gpus = sc_dual.sample_drm_cards(1.0, false, 32 * 1024 * 1024); // 32 GB RAM
        assert_eq!(gpus.len(), 2, "must detect both Intel iGPU and AMD dGPU");
        // boot_vga=1 (Intel iGPU) sorted first -> GPU 0!
        assert!(gpus[0].is_igpu, "Intel iGPU must be classified as iGPU");
        assert!(gpus[0].video_unsplit, "Intel i915 must set video_unsplit");
        assert_eq!(gpus[0].shared_total_kb, 16 * 1024 * 1024, "iGPU shared memory = RAM / 2");
        assert_eq!(gpus[0].vram_total_kb, 0, "iGPU must have 0 dedicated VRAM");
        assert_eq!(gpus[0].clock_gfx_mhz, 950);
        // AMD dGPU -> GPU 1!
        assert!(!gpus[1].is_igpu);
        assert_eq!(gpus[1].name, "AMD Radeon RX 7900 XTX");
        assert!((gpus[1].util_3d - 42.0).abs() < 0.1);
        assert_eq!(gpus[1].temp_c, 63);
        assert!((gpus[1].power_w - 185.0).abs() < 0.5);
        let _ = fs::remove_dir_all(&d_dual);
    }

    #[test]
    fn test_kernel_times_rings_span_30m_and_menubar_items() {
        let _lg = LocaleTestGuard::set("en");
        use crate::telemetry::{calc_cpu_pcts, parse_proc_stat, StatCpu, RING_CAP};

        assert_eq!(RING_CAP, 18_000, "RING_CAP must hold 30 real minutes even at Ultra High 10x (0.1s)");
        assert_eq!(normalize_span(30), 60, "legacy 30s must migrate to 60s");
        assert_eq!(normalize_span(1800), 1800, "30m span must be accepted");
        assert_eq!(normalize_span(999), 60, "unknown span falls back to 60s");

        // Span menu must contain "30 minutes" and MUST NOT contain "30 seconds"
        let span_items = build_span_items(1800, "span_");
        let span_labels: Vec<&str> = span_items
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(span_labels, vec!["60 seconds", "2 minutes", "5 minutes", "15 minutes", "30 minutes"]);

        // View menu items check
        let cfg = TaskMgrConfig::default();
        let ui = UiState::default();
        let view_items = build_top_menu_items(2, &cfg, &ui);
        assert!(view_items.iter().any(|it| matches!(it, MenuItem::Submenu { label, .. } if label == "Graph time span")));

        // Kernel time calculation: total delta = 100 (busy=50, kernel=20)
        // -> total busy = 50%, kernel = 20%
        let prev = StatCpu { total: 1000, busy: 500, kernel: 100 };
        let cur = StatCpu { total: 1100, busy: 550, kernel: 120 };
        let (tot, kern) = calc_cpu_pcts(prev, cur);
        assert!((tot - 50.0).abs() < 0.1, "got tot={tot}");
        assert!((kern - 20.0).abs() < 0.1, "got kern={kern}");

        // Parse real /proc/stat line format
        let raw = "cpu  100 10 50 800 20 5 15 0 0 0\ncpu0 50 5 25 400 10 2 8 0 0 0\ncpu1 50 5 25 400 10 3 7 0 0 0\n";
        let (ov, cores) = parse_proc_stat(raw);
        assert_eq!(ov.total, 1000);
        assert_eq!(ov.busy, 180);
        assert_eq!(ov.kernel, 70);
        assert_eq!(cores.len(), 2);
        assert_eq!(cores[0].kernel, 35);
    }

    #[test]
    fn test_usb_flash_classification_hotplug_unplug_and_wifi_net() {
        use crate::telemetry::{discover_disks_at, discover_nets_at};

        assert!(is_whole_disk("mmcblk0"));
        assert!(!is_whole_disk("mmcblk0p1"));
        assert!(is_whole_disk("vda"));
        assert!(!is_whole_disk("vda1"));

        let d = mk_tmp_dir("usb-hotplug");
        let blk = d.join("sys/block");
        // nvme0n1 -> SSD (NVMe)
        let nv = blk.join("nvme0n1");
        let _ = fs::create_dir_all(nv.join("queue"));
        let _ = fs::create_dir_all(nv.join("device"));
        let _ = fs::write(nv.join("size"), "2000000000\n");
        let _ = fs::write(nv.join("queue/rotational"), "0\n");
        let _ = fs::write(nv.join("removable"), "0\n");
        let _ = fs::write(nv.join("device/model"), "Optane SSD\n");

        // sdb -> USB flash stick (removable=1)
        let usb = blk.join("sdb");
        let _ = fs::create_dir_all(usb.join("queue"));
        let _ = fs::create_dir_all(usb.join("device"));
        let _ = fs::write(usb.join("size"), "62500000\n");
        let _ = fs::write(usb.join("queue/rotational"), "0\n");
        let _ = fs::write(usb.join("removable"), "1\n");
        let _ = fs::write(usb.join("device/model"), "SanDisk Ultra USB\n");

        // mmcblk0 -> SD / eMMC
        let mmc = blk.join("mmcblk0");
        let _ = fs::create_dir_all(mmc.join("queue"));
        let _ = fs::write(mmc.join("size"), "125000000\n");
        let _ = fs::write(mmc.join("queue/rotational"), "0\n");

        // loop0 & zram0 -> excluded!
        let _ = fs::create_dir_all(blk.join("loop0"));
        let _ = fs::write(blk.join("loop0/size"), "10000\n");
        let _ = fs::create_dir_all(blk.join("zram0"));
        let _ = fs::write(blk.join("zram0/size"), "10000\n");

        let disks = discover_disks_at(&d);
        assert_eq!(disks.len(), 3, "expected nvme0n1, mmcblk0, sdb only");
        let by_dev = |name: &str| disks.iter().find(|x| x.dev == name).expect("disk present");
        assert_eq!(by_dev("nvme0n1").kind, "SSD (NVMe)");
        assert_eq!(by_dev("sdb").kind, "USB");
        assert_eq!(by_dev("mmcblk0").kind, "SD / eMMC");

        // Verify hot-unplug of sdb safely clamps PerfItem::Disk(2) -> no OOB!
        assert_eq!(parse_perf_item("disk99", 2, 1, 0), PerfItem::Disk(1));
        assert_eq!(parse_perf_item("gpu5", 1, 1, 0), PerfItem::Cpu);
        assert_eq!(parse_perf_item("gpu1", 1, 1, 2), PerfItem::Gpu(1));

        // Network classification: Wi-Fi + Ethernet, filtering docker0 / veth123
        let net = d.join("sys/class/net");
        let _ = fs::create_dir_all(net.join("wlan0/wireless"));
        let _ = fs::write(net.join("wlan0/operstate"), "up\n");
        let _ = fs::create_dir_all(net.join("enp5s0"));
        let _ = fs::write(net.join("enp5s0/operstate"), "up\n");
        let _ = fs::create_dir_all(net.join("docker0"));
        let _ = fs::create_dir_all(net.join("veth0a1b2c"));
        let _ = fs::create_dir_all(net.join("lo"));
        let nets = discover_nets_at(&d);
        assert_eq!(nets.len(), 2);
        assert!(nets.iter().any(|n| n.iface == "wlan0" && n.label == "Wi-Fi" && n.conn_type == "802.11" && n.is_wifi));
        assert!(nets.iter().any(|n| n.iface == "enp5s0" && n.label == "Ethernet" && n.conn_type == "Ethernet"));

        let _ = fs::remove_dir_all(&d);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_corrupt_config_recovery_and_default_always_on_top() {
        let d = mk_tmp_dir("cfg-corrupt");
        let ini_p = d.join("config.ini");
        let json_p = d.join("config.json");
        let _ = fs::write(&json_p, "{ \"alwaysOnTop\": true, \"span\": 9999, TRUNCATED...");
        let cfg = TaskMgrConfig::load_from_paths(&ini_p, &json_p);
        assert!(!cfg.always_on_top, "default always_on_top must be false on fresh installs");
        assert_eq!(cfg.span, 60);

        // Explicit valid true is respected
        let _ = fs::write(&json_p, r#"{"alwaysOnTop": true, "span": 1800, "showKernelTimes": true}"#);
        let cfg2 = TaskMgrConfig::load_from_paths(&ini_p, &json_p);
        assert!(cfg2.always_on_top);
        assert_eq!(cfg2.span, 1800);
        assert!(cfg2.show_kernel_times);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn test_steam_desktop_not_overwritten_by_game_shortcut() {
        use crate::telemetry::DesktopRegistry;

        let d = mk_tmp_dir("steam-desktop");
        let user_apps = d.join("user_apps");
        let sys_apps = d.join("sys_apps");
        let _ = fs::create_dir_all(&user_apps);
        let _ = fs::create_dir_all(&sys_apps);

        // User dir is scanned FIRST — contains a Steam game shortcut with Exec=steam steam://rungameid/...
        let _ = fs::write(
            user_apps.join("Cossacks Back to War.desktop"),
            "[Desktop Entry]\nName=Cossacks: Back to War\nExec=steam steam://rungameid/4850\nIcon=steam_icon_4850\nType=Application\n",
        );
        // System dir has real Steam launcher
        let _ = fs::write(
            sys_apps.join("steam.desktop"),
            "[Desktop Entry]\nName=Steam\nExec=/usr/bin/steam %U\nIcon=steam\nType=Application\n",
        );

        let reg = DesktopRegistry::scan_dirs(&[user_apps, sys_apps]);
        let meta = reg.lookup("steam").expect("steam entry");
        assert_eq!(meta.name, "Steam", "steam MUST NEVER be labeled as a game shortcut!");
        assert_eq!(meta.icon, "steam");

        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn test_tray_meter_pixmap_dimensions_and_colors() {
        let (w, h, px) = tray::render_tray_meter_argb32(24, &[10.0, 45.0, 92.0]);
        assert_eq!((w, h), (24, 24));
        assert_eq!(px.len(), 24 * 24 * 4);
        // Top-left border pixel must be opaque #9aa89a in ARGB32 BE
        assert_eq!(&px[0..4], &[0xff, 0x9a, 0xa8, 0x9a]);
        // Must contain red bar pixel (#e05030) for the 92% sample!
        let has_red = px.as_chunks::<4>().0.contains(&[0xff, 0xe0, 0x50, 0x30]);
        let has_green = px.as_chunks::<4>().0.contains(&[0xff, 0x5f, 0xd6, 0x4a]);
        assert!(has_red, "92% CPU bar must render warm red");
        assert!(has_green, "45% CPU bar must render crisp green");
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_column_widths_defaults_clamping_reset_and_state_json_persistence() {
        let d = mk_tmp_dir("col-widths-state");
        let sp = d.join("state.json");

        // 1. Exact 1:1 default column counts and proportions at 1043 logical px viewport
        for tab in TableKind::ALL {
            let defs = tab.default_widths(1043);
            assert_eq!(defs.len(), tab.col_count(), "col count mismatch for {}", tab.key());
            assert!(defs.iter().all(|&w| (COL_MIN_LOGICAL..=COL_MAX_LOGICAL).contains(&w)));
        }
        assert_eq!(
            TableKind::Processes.default_widths(1043),
            vec![219, 76, 64, 92, 76, 78, 56, 124, 114, 144]
        );
        assert_eq!(
            TableKind::AppHistory.default_widths(1043),
            vec![300, 130, 130, 130, 135]
        );
        assert_eq!(TableKind::Startup.default_widths(1043), vec![240, 260, 110, 433]);
        assert_eq!(
            TableKind::Users.default_widths(1043),
            vec![577, 84, 76, 106, 96, 104]
        );
        assert_eq!(
            TableKind::Details.default_widths(1043),
            vec![164, 68, 76, 98, 52, 106, 58, 86, 335]
        );
        assert_eq!(
            TableKind::Services.default_widths(1043),
            vec![230, 64, 425, 92, 76, 156]
        );

        // 2. Clamping min/max and persisting to state.json
        let mut cw = ColumnWidths::default();
        assert!(cw.set_col(TableKind::Processes, 0, 10, 1043)); // clamped to 40
        assert!(cw.set_col(TableKind::Processes, 2, 9999, 1043)); // clamped to 1200
        assert!(cw.set_col(TableKind::Details, 8, 520, 1043));
        assert!(cw.set_col(TableKind::AppHistory, 0, 220, 1043));
        assert_eq!(cw.effective(TableKind::Processes, 1043)[0], COL_MIN_LOGICAL);
        assert_eq!(cw.effective(TableKind::Processes, 1043)[2], COL_MAX_LOGICAL);
        assert!(!cw.set_col(TableKind::Processes, 99, 200, 1043)); // out of range safely ignored

        // Preserve unrelated keys in state.json
        let _ = fs::write(&sp, r#"{"unrelatedKey": 42}"#);
        cw.save_to_path(&sp);

        let raw = fs::read_to_string(&sp).expect("read state.json");
        let parsed: Value = serde_json::from_str(&raw).expect("valid state.json");
        assert_eq!(parsed["unrelatedKey"], json!(42));
        assert_eq!(parsed["columnWidths"]["processes"][0], json!(COL_MIN_LOGICAL));
        assert_eq!(parsed["columnWidths"]["processes"][2], json!(COL_MAX_LOGICAL));
        assert_eq!(parsed["columnWidths"]["details"][8], json!(520));
        assert_eq!(parsed["columnWidths"]["app_history"][0], json!(220));

        // 3. Reload restores cleanly
        let loaded = ColumnWidths::load_from_path(&sp);
        assert_eq!(loaded.effective(TableKind::Processes, 1043)[0], COL_MIN_LOGICAL);
        assert_eq!(loaded.effective(TableKind::Processes, 1043)[2], COL_MAX_LOGICAL);
        assert_eq!(loaded.effective(TableKind::Details, 1043)[8], 520);
        assert_eq!(loaded.effective(TableKind::AppHistory, 1043)[0], 220);

        // 4. Reset reverts to defaults & persists cleanly
        let mut cw2 = loaded;
        assert!(cw2.reset_tab(TableKind::Processes));
        assert_eq!(
            cw2.effective(TableKind::Processes, 1043),
            TableKind::Processes.default_widths(1043)
        );
        cw2.save_to_path(&sp);
        let reloaded = ColumnWidths::load_from_path(&sp);
        assert_eq!(
            reloaded.effective(TableKind::Processes, 1043),
            TableKind::Processes.default_widths(1043)
        );

        // 5. Corrupt / wrong-length state.json falls back gracefully to defaults
        let _ = fs::write(&sp, "{ broken json");
        let corrupt = ColumnWidths::load_from_path(&sp);
        assert!(corrupt.custom.is_empty());

        let _ = fs::write(
            &sp,
            r#"{"columnWidths":{"processes":[100,200],"details":["bad",1,2,3,4,5,6,7,8],"startup":[5,5000,100,200]}}"#,
        );
        let partial = ColumnWidths::load_from_path(&sp);
        assert!(!partial.custom.contains_key(&TableKind::Processes));
        assert!(!partial.custom.contains_key(&TableKind::Details));
        assert_eq!(
            partial.effective(TableKind::Startup, 1043),
            vec![COL_MIN_LOGICAL, COL_MAX_LOGICAL, 100, 200]
        );

        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn test_column_autofit_measures_header_and_visible_cells() {
        let _lg = LocaleTestGuard::set("en");
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let cfg = TaskMgrConfig::default();
        let mut tel = Telemetry::new();
        tel.sample_sys(true, None);
        tel.groups.push(mk_group_with_pid(1));
        let mut ui = UiState {
            last_vis_rows: 20,
            last_table_view_w_log: 1043,
            ..UiState::default()
        };

        // Shrink Processes Name column to minimum 40 logical px, then auto-fit -> must expand cleanly
        ui.col_widths.set_col(TableKind::Processes, 0, COL_MIN_LOGICAL, 1043);
        assert_eq!(ui.col_widths.effective(TableKind::Processes, 1043)[0], COL_MIN_LOGICAL);
        assert!(auto_fit_column(&mut text, &tel, &cfg, &mut ui, TableKind::Processes, 0, 2.0));
        let fitted = ui.col_widths.effective(TableKind::Processes, 1043)[0];
        assert!(
            fitted > COL_MIN_LOGICAL && fitted <= COL_MAX_LOGICAL,
            "auto-fit width should expand above minimum: got {fitted}"
        );

        // Auto-fit on all 6 table tabs produces valid clamped widths without panicking
        for tab in TableKind::ALL {
            for col in 0..tab.col_count() {
                let _ = auto_fit_column(&mut text, &tel, &cfg, &mut ui, tab, col, 2.0);
                let w = ui.col_widths.effective(tab, 1043)[col];
                assert!(
                    (COL_MIN_LOGICAL..=COL_MAX_LOGICAL).contains(&w),
                    "out-of-bounds width {w} on {} col {col}",
                    tab.key()
                );
            }
        }
    }

    #[test]
    #[ignore = "terminal removed"]
    fn test_derive_friendly_name_standalone_rs_binaries() {
        let reg = crate::telemetry::DesktopRegistry::default();
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-taskmgr-rs",
                "/usr/bin/thanksos-taskmgr-rs --show",
                "/usr/bin/thanksos-taskmgr-rs",
                &reg,
            ),
            ("Task Manager".to_string(), "thanksos-taskmgr".to_string())
        );
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-explorer-r",
                "/usr/bin/thanksos-explorer-rs /tmp",
                "/usr/bin/thanksos-explorer-rs",
                &reg,
            ),
            ("File Explorer".to_string(), "thanksos-explorer".to_string())
        );
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-sound-rs",
                "/usr/bin/thanksos-sound-rs",
                "/usr/bin/thanksos-sound-rs",
                &reg,
            ),
            ("Sound".to_string(), "thanksos-sound".to_string())
        );
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-terminal-r",
                "/usr/bin/thanksos-terminal-rs",
                "/usr/bin/thanksos-terminal-rs",
                &reg,
            ),
            ("Terminal".to_string(), "thanksos-terminal".to_string())
        );
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-usbwriter",
                "/usr/bin/thanksos-usbwriter",
                "/usr/bin/thanksos-usbwriter",
                &reg,
            ),
            ("USB Image Writer".to_string(), "thanksos-diskmgmt".to_string())
        );
    }

    #[test]
    fn test_derive_friendly_name_multicall_shell_bin() {
        let reg = crate::telemetry::DesktopRegistry::default();
        // BusyBox symlink invocation: /usr/bin/thanksos-explorer -> /usr/lib/thanksos-os/thanksos-shell-bin
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-explorer",
                "/usr/bin/thanksos-explorer /home",
                "/usr/lib/thanksos-os/thanksos-shell-bin",
                &reg,
            ),
            ("File Explorer".to_string(), "thanksos-explorer".to_string())
        );
        // Direct multi-call invocation: thanksos-shell-bin thanksos-settings --page display
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-settings",
                "thanksos-shell-bin thanksos-settings --page display",
                "/usr/lib/thanksos-os/thanksos-shell-bin",
                &reg,
            ),
            ("Settings".to_string(), "thanksos-settings".to_string())
        );
        // Direct multi-call with full path + flags + -rs suffix
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-taskmgr",
                "/usr/lib/thanksos-os/thanksos-shell-bin --quiet thanksos-taskmgr-rs --show",
                "/usr/lib/thanksos-os/thanksos-shell-bin",
                &reg,
            ),
            ("Task Manager".to_string(), "thanksos-taskmgr".to_string())
        );
        // Truncated 15-char comm still resolves via argv[0] symlink basename
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-clipb",
                "/usr/bin/thanksos-clipboard",
                "/usr/lib/thanksos-os/thanksos-shell-bin",
                &reg,
            ),
            ("Clipboard".to_string(), "thanksos-clipboard".to_string())
        );
        // DesktopRegistry lookup with canonical name and Exec=thanksos-shell-bin <applet>
        let d = std::env::temp_dir().join(format!(
            "thanksos-rust-lab-taskmgr-desktop-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("thanksos-explorer.desktop"),
            "[Desktop Entry]\nName=Custom Explorer\nExec=/usr/lib/thanksos-os/thanksos-shell-bin thanksos-explorer %U\nIcon=thanksos-explorer\n",
        )
        .unwrap();
        let scanned = crate::telemetry::DesktopRegistry::scan_dirs(std::slice::from_ref(&d));
        assert!(scanned.lookup("thanksos-shell-bin").is_none());
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-explorer",
                "/usr/bin/thanksos-explorer /home",
                "/usr/lib/thanksos-os/thanksos-shell-bin",
                &scanned,
            ),
            ("Custom Explorer".to_string(), "thanksos-explorer".to_string())
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn test_t108_truncated_comm_and_deleted_multicall_thanksos_daemons() {
        let reg = crate::telemetry::DesktopRegistry::default();
        // 1. Bare 15-char truncated comm with empty exe/cmdline -> Firewall + valid icon
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon("thanksos-firewa", "", "", &reg),
            ("Firewall".to_string(), "thanksos-firewall".to_string())
        );
        // 2. Live in-place-upgraded multicall daemon with ` (deleted)` suffix on /proc/<pid>/exe
        assert_eq!(
            crate::telemetry::derive_friendly_name_and_icon(
                "thanksos-powerd",
                "thanksos-powerd --daemon",
                "/home/user/.local/libexec/thanksos/thanksos-shell-bin (deleted)",
                &reg,
            ),
            ("Power Service".to_string(), "thanksos-power".to_string())
        );
        // 3. Other 15-char truncated comm prefixes + daemon binaries
        let cases: &[(&str, &str, &str, &str)] = &[
            ("thanksos-polkit", "", "Authentication Agent", "thanksos-accounts"),
            ("thanksos-scroll", "", "Scroll Watch", "thanksos-settings"),
            ("thanksos-window", "", "Window Memory", "thanksos-settings"),
            ("thanksos-lockscreen", "", "Lock Screen", "thanksos-lockscreen"),
            ("thanksos-lockscreend", "", "Lock Screen Service", "thanksos-lockscreen"),
            ("thanksos-portal", "", "Portal", "applications-system-symbolic"),
            ("thanksos-dm", "", "Display Manager", "thanksos-greeter"),
            ("thanksos-sessiond", "", "Session Manager", "thanksos-settings"),
            ("thanksos-helperd", "", "System Helper Service", "thanksos-services"),
            ("thanksos-bootctl", "", "Boot Manager", "thanksos-settings"),
            ("thanksos-splash", "", "Boot Splash", "thanksos-settings"),
            ("thanksos-wm", "", "Window Manager", "thanksos-settings"),
        ];
        for &(comm, cmd, exp_name, exp_icon) in cases {
            assert_eq!(
                crate::telemetry::derive_friendly_name_and_icon(comm, cmd, "", &reg),
                (exp_name.to_string(), exp_icon.to_string()),
                "failed for comm={comm}"
            );
        }
    }

    #[test]
    fn test_t108_monochrome_icon_contrast_guard_light_and_dark() {
        use thanksos_common_rs::icon_loader::{IconLoader, IconPixmap};

        let avg_visible_luma = |ic: &IconPixmap| -> f32 {
            let mut sum = 0.0f64;
            let mut cnt = 0u64;
            for px in ic.rgba.as_chunks::<4>().0 {
                if px[3] > 40 {
                    sum += 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
                    cnt += 1;
                }
            }
            assert!(cnt > 0, "icon must have visible pixels");
            (sum / cnt as f64) as f32
        };

        let light_bg = (0xFF, 0xFF, 0xFF);
        let dark_bg = (0x20, 0x20, 0x20);

        // 1. Synthetic white symbolic icon (#FCFCFC, like breeze-dark system-lock-screen / portal)
        let mut white_rgba = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let o = (y * 16 + x) * 4;
                white_rgba[o] = 0xFC;
                white_rgba[o + 1] = 0xFC;
                white_rgba[o + 2] = 0xFC;
                white_rgba[o + 3] = if x == 4 { 128 } else { 255 };
            }
        }
        let white_ic = IconPixmap { w: 16, h: 16, rgba: white_rgba };
        let light_tinted = crate::render::contrast_guard_icon(&white_ic, light_bg)
            .expect("white monochrome icon must be re-tinted on Light row");
        assert!(avg_visible_luma(&light_tinted) <= 110.0);
        // Alpha must be preserved identically (including anti-aliased edge pixel)
        assert_eq!(light_tinted.rgba[(4 * 16 + 4) * 4 + 3], 128);
        assert_eq!(light_tinted.rgba[(5 * 16 + 5) * 4 + 3], 255);
        // On Dark row, white symbolic icon already has crisp contrast -> untouched
        assert!(crate::render::contrast_guard_icon(&white_ic, dark_bg).is_none());

        // 2. Synthetic dark symbolic icon (#232629, like breeze light theme)
        let mut dark_rgba = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let o = (y * 16 + x) * 4;
                dark_rgba[o] = 0x23;
                dark_rgba[o + 1] = 0x26;
                dark_rgba[o + 2] = 0x29;
                dark_rgba[o + 3] = 255;
            }
        }
        let dark_ic = IconPixmap { w: 16, h: 16, rgba: dark_rgba };
        let dark_tinted = crate::render::contrast_guard_icon(&dark_ic, dark_bg)
            .expect("dark monochrome icon must be re-tinted on Dark row");
        assert!(avg_visible_luma(&dark_tinted) >= 200.0);
        // On Light row, dark symbolic icon already has crisp contrast -> untouched
        assert!(crate::render::contrast_guard_icon(&dark_ic, light_bg).is_none());

        // 3. Real system icons for Lock Screen & Portal (when installed on host)
        let mut loader = IconLoader::new();
        for key in ["thanksos-lockscreen", "applications-system-symbolic"] {
            if let Some(ic) = loader.load(key, 32) {
                let light_eff = crate::render::contrast_guard_icon(ic, light_bg);
                let light_pix = light_eff.as_ref().unwrap_or(ic);
                assert!(
                    avg_visible_luma(light_pix) <= 110.0,
                    "{key} on Light row must have dark contrast (got {})",
                    avg_visible_luma(light_pix)
                );
                let dark_eff = crate::render::contrast_guard_icon(ic, dark_bg);
                let dark_pix = dark_eff.as_ref().unwrap_or(ic);
                assert!(
                    avg_visible_luma(dark_pix) >= 150.0,
                    "{key} on Dark row must have light contrast (got {})",
                    avg_visible_luma(dark_pix)
                );
            }
        }

        // 4. Full-color icon (synthetic + real `thanksos-power` when present) MUST NOT be altered
        let mut color_rgba = vec![0u8; 16 * 16 * 4];
        for y in 2..14 {
            for x in 2..14 {
                let o = (y * 16 + x) * 4;
                color_rgba[o] = 0xF5;
                color_rgba[o + 1] = 0xB8;
                color_rgba[o + 2] = 0x10;
                color_rgba[o + 3] = 255;
            }
        }
        let color_ic = IconPixmap { w: 16, h: 16, rgba: color_rgba };
        assert!(crate::render::contrast_guard_icon(&color_ic, light_bg).is_none());
        assert!(crate::render::contrast_guard_icon(&color_ic, dark_bg).is_none());
        if let Some(power_ic) = loader.load("thanksos-power", 32) {
            assert!(
                crate::render::contrast_guard_icon(power_ic, light_bg).is_none(),
                "full-color thanksos-power icon must not be modified on Light row"
            );
            assert!(
                crate::render::contrast_guard_icon(power_ic, dark_bg).is_none(),
                "full-color thanksos-power icon must not be modified on Dark row"
            );
        }
    }

    #[test]
    fn test_apps_section_includes_self_when_mapped() {
        let my_pid = std::process::id();
        let mut ap = HashSet::new();
        include_self_if_mapped(&mut ap, false, my_pid);
        assert!(!ap.contains(&my_pid));

        include_self_if_mapped(&mut ap, true, my_pid);
        assert!(ap.contains(&my_pid));

        let mut tel = Telemetry::new();
        tel.sample_sys(true, Some(&ap));
        let self_group = tel
            .groups
            .iter()
            .find(|g| g.children.iter().any(|c| c.pid == my_pid))
            .expect("current process must be present in telemetry groups");
        assert_eq!(
            self_group.section,
            ProcSection::Apps,
            "Task Manager (my_pid) must appear in Apps section when mapped"
        );
    }

    #[test]
    fn test_wait_chain_options_gating_unit_plan_and_helpers() {
        // Wait chain analyzer reads /proc/<self>/task/* read-only without panicking
        let my_pid = std::process::id();
        let mut tel = Telemetry::new();
        tel.record_app_history = false;
        tel.app_history.clear();
        tel.sample_sys(true, None);
        assert!(
            tel.app_history.is_empty(),
            "record_app_history=false must prevent live app history recording"
        );

        let wc = crate::telemetry::analyze_wait_chain(my_pid, &tel.procs);
        assert_eq!(wc.root.pid, my_pid);
        assert!(!wc.root.children.is_empty(), "current process must have >=1 thread");
        assert!(!wc.summary.is_empty());

        // Live IPC config key updates wire all 4 options toggles cleanly
        let mut cfg = TaskMgrConfig::default();
        apply_live_config_key(&mut cfg, &mut tel, None, "confirmEndTask", &json!(false)).unwrap();
        assert!(!cfg.confirm_end_task);
        apply_live_config_key(&mut cfg, &mut tel, None, "minimizeOnUse", &json!(true)).unwrap();
        assert!(cfg.minimize_on_use);
        apply_live_config_key(&mut cfg, &mut tel, None, "hideWhenMinimized", &json!(true)).unwrap();
        assert!(cfg.hide_when_minimized);
        apply_live_config_key(&mut cfg, &mut tel, None, "recordAppHistory", &json!(true)).unwrap();
        assert!(cfg.record_app_history);
        assert!(tel.record_app_history);

        // Unit plan JSON structure
        let up = unit_plan_json();
        assert_eq!(up["unit"], "thanksos-taskmgr.service");
        assert!(up["resident"].as_array().unwrap().iter().any(|v| v == "systemd-run"));
        assert!(up["restart"].as_array().unwrap().iter().any(|v| v == "--show"));

        // Shell restart detection & command splitting
        assert_eq!(shell_restart_name("thanksos-explorer", ""), Some("explorer"));
        assert_eq!(shell_restart_name("thanksos-taskbar", ""), Some("taskbar"));
        assert_eq!(shell_restart_name("firefox", "/usr/bin/firefox"), None);
        assert_eq!(
            split_command_words("xterm -title \"Hello World\" /tmp/a"),
            vec!["xterm", "-title", "Hello World", "/tmp/a"]
        );

        // Kernel thread detection
        let mut kproc = tel.procs[0].clone();
        kproc.pid = 2;
        kproc.ppid = 0;
        kproc.cmdline.clear();
        kproc.exe_path.clear();
        assert!(crate::telemetry::is_kernel_thread(&kproc));
        let mut uproc = kproc.clone();
        uproc.pid = 1234;
        uproc.ppid = 1;
        uproc.is_kthread = false;
        uproc.cmdline = "/usr/bin/app".into();
        assert!(!crate::telemetry::is_kernel_thread(&uproc));
    }

    // ---- 2026-12-03 manual GUI QA regressions -------------------------------

    fn mk_group(name: &str, key: &str, cpu: f32, mem_kb: u64) -> crate::telemetry::ProcGroup {
        crate::telemetry::ProcGroup {
            key: key.into(),
            display_name: name.into(),
            icon_key: String::new(),
            section: ProcSection::Background,
            children: Vec::new(),
            cpu_pct: cpu,
            mem_kb,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            gpu_engine: String::new(),
            power_score: 0.0,
            power_trend_score: 0.0,
        }
    }

    fn sorted_names(groups: &[crate::telemetry::ProcGroup], col: SortCol, asc: bool) -> Vec<String> {
        let mut v: Vec<&crate::telemetry::ProcGroup> = groups.iter().collect();
        v.sort_by(|a, b| {
            let o = crate::render::cmp_group_metric(a, b, col);
            (if asc { o } else { o.reverse() }).then_with(|| crate::render::cmp_group_name(a, b))
        });
        v.iter().map(|g| g.display_name.clone()).collect()
    }

    #[test]
    fn test_sort_ignores_sub_display_jitter_and_breaks_ties_by_name() {
        // Tick 1 and tick 2 differ only below the shown 0.1% / 0.1 MB precision.
        let t1 = vec![mk_group("zeta", "z", 0.04, 1000), mk_group("alpha", "a", 0.01, 1010), mk_group("mid", "m", 2.0, 5000)];
        let t2 = vec![mk_group("zeta", "z", 0.01, 1010), mk_group("alpha", "a", 0.04, 1000), mk_group("mid", "m", 2.0, 5000)];
        for col in [SortCol::Cpu, SortCol::Memory] {
            for asc in [true, false] {
                assert_eq!(sorted_names(&t1, col, asc), sorted_names(&t2, col, asc), "{col:?} asc={asc}");
            }
        }
        assert_eq!(sorted_names(&t1, SortCol::Cpu, true), ["alpha", "zeta", "mid"]);
        // Descending keeps the tie-break A to Z.
        assert_eq!(sorted_names(&t1, SortCol::Cpu, false), ["mid", "alpha", "zeta"]);
        // Values that differ on screen still sort by value.
        assert_eq!(crate::render::cmp_shown(0.3, 0.2, crate::render::CPU_QUANTUM), std::cmp::Ordering::Greater);
    }

    #[test]
    fn test_scrollbar_drag_keeps_grab_offset_and_reaches_last_row() {
        // 100 rows, 20 visible, 400 px track at y=100.
        let (ty, th) = crate::render::scrollbar_thumb(100, 400, 0, 80, 20.0, 100.0);
        assert_eq!((ty, th), (100, 80));
        // Grab the thumb 40 px inside without moving: no jump.
        assert_eq!(crate::render::scroll_offset_for_drag(140, 40, 100, 400, th, 80), 0);
        // Thumb bottom reaching the track end is the last row (old code needed
        // the pointer itself at the very track end and stopped short).
        assert_eq!(crate::render::scroll_offset_for_drag(100 + 400 - th + 40, 40, 100, 400, th, 80), 80);
        assert_eq!(crate::render::scroll_offset_for_drag(10_000, 40, 100, 400, th, 80), 80);
        // Painting and dragging agree: thumb at max offset ends at the track end.
        let (ty2, th2) = crate::render::scrollbar_thumb(100, 400, 80, 80, 20.0, 100.0);
        assert_eq!(ty2 + th2, 500);

        let mut ui = UiState {
            scroll_track_y: 100,
            scroll_track_h: 400,
            last_total_rows: 100,
            last_vis_rows: 20,
            ..UiState::default()
        };
        assert!(!begin_scroll_drag(&mut ui, 140)); // grab inside thumb: stays at 0
        assert_eq!(ui.scroll_grab_off, 40);
        assert!(update_scroll_from_y(&mut ui, 460));
        assert_eq!(ui.scroll_row, 80);
    }

    #[test]
    fn test_ctrl_tab_cycles_all_tabs_both_ways() {
        let mut t = MainTab::Processes;
        for _ in 0..7 {
            t = cycle_main_tab(t, false);
        }
        assert_eq!(t, MainTab::Processes);
        assert_eq!(cycle_main_tab(MainTab::Processes, false), MainTab::Performance);
        assert_eq!(cycle_main_tab(MainTab::Processes, true), MainTab::Services);
        assert_eq!(cycle_main_tab(MainTab::Services, false), MainTab::Processes);
    }

    #[test]
    fn test_search_box_ctrl_keys_are_not_typed() {
        assert_eq!(search_edit_for_key(b'a' as u32, true), SearchEdit::SelectAll);
        assert_eq!(search_edit_for_key(b'c' as u32, true), SearchEdit::Copy);
        assert_eq!(search_edit_for_key(b'x' as u32, true), SearchEdit::Cut);
        assert_eq!(search_edit_for_key(b'v' as u32, true), SearchEdit::Paste);
        assert_eq!(search_edit_for_key(b'U' as u32, true), SearchEdit::Clear);
        assert_eq!(search_edit_for_key(XK_BACKSPACE, true), SearchEdit::Clear);
        assert_eq!(search_edit_for_key(b'z' as u32, true), SearchEdit::Ignore);
        assert_eq!(search_edit_for_key(b'a' as u32, false), SearchEdit::Insert('a'));
        assert_eq!(search_edit_for_key(XK_BACKSPACE, false), SearchEdit::Backspace);
        assert_eq!(search_edit_for_key(XK_DELETE, false), SearchEdit::DeleteForward);
        assert_eq!(search_edit_for_key(0xffc2, false), SearchEdit::Ignore);
        assert_eq!(search_edit_for_event(0, 0, false, false, Some('Ї')), SearchEdit::Insert('Ї'));
        assert_eq!(search_edit_for_event(0, 0, false, true, Some('Ї')), SearchEdit::Ignore);

        let mut ui = UiState { last_total_rows: 5, last_vis_rows: 2, ..UiState::default() };
        ui.rendered_rows = vec![
            None,
            Some(crate::render::SelectableRow::Detail { pid: 10 }),
            Some(crate::render::SelectableRow::Detail { pid: 20 }),
            None,
            Some(crate::render::SelectableRow::Detail { pid: 30 }),
        ];
        assert!(ui.step_row_selection(1));
        assert_eq!(ui.selected_pid, Some(10));
        assert_eq!(ui.scroll_row, 0);
        assert!(ui.step_row_selection(1));
        assert_eq!(ui.selected_pid, Some(20));
        assert_eq!(ui.scroll_row, 1);
        assert!(ui.step_row_selection(1));
        assert_eq!(ui.selected_pid, Some(30));
        assert_eq!(ui.scroll_row, 3);
        assert!(ui.step_row_selection(-1));
        assert_eq!(ui.selected_pid, Some(20));
        assert_eq!(ui.scroll_row, 2);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_search_box_mouse_caret_selection_arrows_and_ukrainian_numpad() {
        use crate::render::nearest_char_boundary;
        use thanksos_common_rs::xkb::{CoreKeymap, STATE_MOD2, STATE_SHIFT};

        // 1. Caret placement via nearest character boundary
        let cum = [0, 10, 22, 34, 46];
        assert_eq!(nearest_char_boundary(-5, &cum), 0);
        assert_eq!(nearest_char_boundary(0, &cum), 0);
        assert_eq!(nearest_char_boundary(4, &cum), 0);
        assert_eq!(nearest_char_boundary(5, &cum), 1);
        assert_eq!(nearest_char_boundary(15, &cum), 1);
        assert_eq!(nearest_char_boundary(16, &cum), 2);
        assert_eq!(nearest_char_boundary(40, &cum), 4);
        assert_eq!(nearest_char_boundary(999, &cum), 4);

        // 2. Typing English, Ukrainian, and NumPad digits at caret + selection replace
        let km = CoreKeymap::from_parts(
            10,
            4,
            vec![
                0x0061, 0x0041, 0x06c6, 0x06e6, // 10: a A ф Ф
                0x0073, 0x0053, 0x06a6, 0x06b6, // 11: s S і І
                0xff9c, 0xffb1, 0, 0,           // 12: KP_End / KP_1
                0xff99, 0xffb2, 0, 0,           // 13: KP_Down / KP_2
                0xff9f, 0xffae, 0, 0,           // 14: KP_Delete / KP_Decimal
            ],
        );
        let g1 = 1u16 << 13;

        let mut ui = UiState { search_focused: true, ..UiState::default() };
        // Type Ukrainian "Фі" + NumPad "12." with NumLock ON
        for (kc, st) in [
            (10, g1 | STATE_SHIFT),
            (11, g1),
            (12, g1 | STATE_MOD2),
            (13, STATE_MOD2),
            (14, STATE_MOD2),
        ] {
            let xkb_ks = km.lookup(kc, st);
            let ch = thanksos_common_rs::xkb::keysym_to_char(xkb_ks);
            let edit = search_edit_for_event(0, xkb_ks, (st & STATE_SHIFT) != 0, false, ch);
            let (changed, _) = apply_search_edit(&mut ui, edit);
            assert!(changed);
        }
        assert_eq!(ui.search_text, "Фі12.");
        assert_eq!(ui.search_cursor, 5);
        assert_eq!(ui.search_sel_range(), None);

        // 3. Shift+Left extends selection, typing replaces active selection
        let (_, _) = apply_search_edit(&mut ui, search_edit_for_event(XK_LEFT, XK_LEFT, true, false, None));
        let (_, _) = apply_search_edit(&mut ui, search_edit_for_event(XK_LEFT, XK_LEFT, true, false, None));
        assert_eq!(ui.search_sel_range(), Some((3, 5)));
        assert_eq!(ui.search_selected_text().as_deref(), Some("2."));
        // Copy returns selected text
        let (changed, clip) = apply_search_edit(&mut ui, search_edit_for_event(b'c' as u32, 0, false, true, None));
        assert!(!changed);
        assert_eq!(clip, Some(SearchClipAction::Copy("2.".into())));
        // Replace selection with '9'
        let (changed, _) = apply_search_edit(&mut ui, SearchEdit::Insert('9'));
        assert!(changed);
        assert_eq!(ui.search_text, "Фі19");
        assert_eq!(ui.search_cursor, 4);
        assert_eq!(ui.search_sel_range(), None);

        // 4. Home / Shift+Right / Cut / Paste / Backspace / Delete
        apply_search_edit(&mut ui, search_edit_for_event(XK_HOME, XK_HOME, false, false, None));
        assert_eq!(ui.search_cursor, 0);
        apply_search_edit(&mut ui, search_edit_for_event(XK_RIGHT, XK_RIGHT, true, false, None));
        apply_search_edit(&mut ui, search_edit_for_event(XK_RIGHT, XK_RIGHT, true, false, None));
        assert_eq!(ui.search_selected_text().as_deref(), Some("Фі"));
        let (changed, clip) = apply_search_edit(&mut ui, search_edit_for_event(b'x' as u32, 0, false, true, None));
        assert!(changed);
        assert_eq!(clip, Some(SearchClipAction::Copy("Фі".into())));
        assert_eq!(ui.search_text, "19");
        assert_eq!(ui.search_cursor, 0);
        // Paste at caret (index 0)
        assert!(ui.search_insert_str("abc "));
        assert_eq!(ui.search_text, "abc 19");
        assert_eq!(ui.search_cursor, 4);
        // DeleteForward removes '1'
        apply_search_edit(&mut ui, search_edit_for_event(XK_DELETE, XK_DELETE, false, false, None));
        assert_eq!(ui.search_text, "abc 9");
        // Backspace removes ' '
        apply_search_edit(&mut ui, search_edit_for_event(XK_BACKSPACE, XK_BACKSPACE, false, false, None));
        assert_eq!(ui.search_text, "abc9");
        assert_eq!(ui.search_cursor, 3);

        // 5. Double-click word select and Ctrl+A select-all + Backspace
        ui.search_text = "alpha beta 42".into();
        ui.search_select_word_at(7); // inside "beta"
        assert_eq!(ui.search_selected_text().as_deref(), Some("beta"));
        assert_eq!(ui.search_sel_range(), Some((6, 10)));
        // Ctrl+A selects all
        apply_search_edit(&mut ui, search_edit_for_event(b'a' as u32, 0, false, true, None));
        assert_eq!(ui.search_sel_range(), Some((0, 13)));
        assert_eq!(ui.search_selected_text().as_deref(), Some("alpha beta 42"));
        // Shift+Home from End collapses selection to empty at 0
        apply_search_edit(&mut ui, search_edit_for_event(XK_HOME, XK_HOME, true, false, None));
        assert_eq!(ui.search_cursor, 0);
        assert_eq!(ui.search_sel_range(), None);
        // Shift+End selects all again, then Backspace clears
        apply_search_edit(&mut ui, search_edit_for_event(XK_END, XK_END, true, false, None));
        assert_eq!(ui.search_sel_range(), Some((0, 13)));
        apply_search_edit(&mut ui, search_edit_for_event(XK_BACKSPACE, XK_BACKSPACE, false, false, None));
        assert_eq!(ui.search_text, "");
        assert_eq!(ui.search_cursor, 0);

        // 6. NumLock OFF + KP_Delete deletes forward; NumLock ON + Shift + KP_End extends to End
        ui.search_text = "task".into();
        ui.search_cursor = 1;
        let del_ks = km.lookup(14, 0); // KP_Delete
        assert_eq!(del_ks, XK_KP_DELETE);
        let edit = search_edit_for_event(0, del_ks, false, false, thanksos_common_rs::xkb::keysym_to_char(del_ks));
        assert_eq!(edit, SearchEdit::DeleteForward);
        apply_search_edit(&mut ui, edit);
        assert_eq!(ui.search_text, "tsk");

        let end_ks = km.lookup(12, STATE_MOD2 | STATE_SHIFT); // KP_End with Shift
        assert_eq!(end_ks, XK_KP_END);
        let edit = search_edit_for_event(0, end_ks, true, false, thanksos_common_rs::xkb::keysym_to_char(end_ks));
        assert_eq!(edit, SearchEdit::MoveEnd { extend: true });
        apply_search_edit(&mut ui, edit);
        assert_eq!(ui.search_sel_range(), Some((1, 3)));
        assert_eq!(ui.search_selected_text().as_deref(), Some("sk"));
    }

    #[test]
    fn test_delete_key_only_ends_visible_selection() {
        let mut ui = UiState {
            selected_pid: Some(4242),
            ..UiState::default()
        };
        for (tab, want) in [
            (MainTab::Processes, true),
            (MainTab::Details, true),
            (MainTab::Performance, false),
            (MainTab::AppHistory, false),
            (MainTab::Startup, false),
            (MainTab::Users, false),
            (MainTab::Services, false),
        ] {
            ui.tab = tab;
            ui.fewer = false;
            assert_eq!(delete_key_ends_task(&ui), want, "{tab:?}");
        }
        ui.fewer = true;
        assert!(delete_key_ends_task(&ui));
        clear_process_selection(&mut ui);
        assert_eq!((ui.selected_pid, ui.selected_proc_key.clone()), (None, None));
    }

    #[test]
    fn test_env_secrets_are_hidden_in_properties() {
        use crate::telemetry::{redact_env_entry, ENV_HIDDEN};
        for secret in ["APP_CSRF_TOKEN=abc", "GITHUB_TOKEN=x", "DB_PASSWORD=p", "MY_API_KEY=k", "SESSION_COOKIE=c", "AWS_SECRET_ACCESS_KEY=s", "SSH_KEY=v"] {
            let out = redact_env_entry(secret);
            assert!(out.ends_with(&format!("={ENV_HIDDEN}")), "{secret} -> {out}");
            assert_eq!(out.split('=').next(), secret.split('=').next());
        }
        for plain in ["HOME=/home/u", "SSH_AUTH_SOCK=/run/x", "XAUTHORITY=/tmp/x", "PATH=/bin", "OLDPWD=/", "EMPTY_TOKEN=", "NOEQUALS"] {
            assert_eq!(redact_env_entry(plain), plain);
        }
    }

    #[test]
    fn test_details_name_restores_truncated_comm() {
        use crate::telemetry::full_process_name;
        assert_eq!(full_process_name("at-spi-bus-laun", "/usr/libexec/at-spi-bus-launcher --launch-immediately"), "at-spi-bus-launcher");
        assert_eq!(full_process_name("example-launche", "/home/u/.local/bin/example-launcher-tool"), "example-launcher-tool");
        // Short names and unrelated argv0 stay as the kernel name.
        assert_eq!(full_process_name("bash", "/bin/bash -c x"), "bash");
        assert_eq!(full_process_name("kworker/u64:2-e", ""), "kworker/u64:2-e");
        assert_eq!(full_process_name("python3.14-wrap", "/usr/bin/python3 x.py"), "python3.14-wrap");
    }

    #[test]
    fn test_compact_mounts_survives_duplicate_mount_points() {
        use crate::telemetry::compact_mounts;
        // Stacked mounts list the same target twice: used to index past the end / underflow.
        assert_eq!(compact_mounts(&["/".into(), "/".into()], true), "C: (/)");
        assert_eq!(compact_mounts(&["/home".into(), "/home".into()], false), "/home");
        assert_eq!(compact_mounts(&["/data".into(), "/data".into(), "/data".into()], true), "C: (/data)");
        assert_eq!(
            compact_mounts(&["/".into(), "/boot/efi".into(), "/".into()], true),
            "C: (/, /boot/efi)"
        );
        assert_eq!(compact_mounts(&[], true), "Not mounted");
    }

    #[test]
    fn test_main_loop_sleeps_until_tick_when_idle() {
        // Idle: one wakeup per tick, not 20 per second.
        assert_eq!(main_loop_wait_ms(Duration::from_millis(1000), false), 1000);
        assert_eq!(main_loop_wait_ms(Duration::from_millis(0), false), 0);
        // A background worker is due: short polling slices.
        assert_eq!(main_loop_wait_ms(Duration::from_millis(1000), true), 50);
        assert_eq!(main_loop_wait_ms(Duration::from_millis(20), true), 20);
        // Absurd durations never overflow the poll() timeout.
        assert_eq!(main_loop_wait_ms(Duration::from_secs(u64::MAX / 2), false), i32::MAX);
    }

    #[test]
    fn test_hidden_and_minimized_tick_at_tray_rate() {
        // Visible: the configured refresh speed (incl. 100 ms "very high" and 500 ms "high").
        assert_eq!(tray_tick_interval_ms(true, 1000), 1000);
        assert_eq!(tray_tick_interval_ms(true, 100), 100);
        assert_eq!(tray_tick_interval_ms(true, 500), 500);
        // Hidden in the tray or minimized: low-wake 2.5s tray meter tick whatever the speed.
        assert_eq!(tray_tick_interval_ms(false, 100), 2500);
        assert_eq!(tray_tick_interval_ms(false, 4000), 2500);
        // Only the minimized -> shown edge resumes the full scan + repaint.
        assert!(iconic_restored(true, false));
        assert!(!iconic_restored(false, false));
        assert!(!iconic_restored(false, true));
        assert!(!iconic_restored(true, true));
    }

    #[test]
    fn test_app_window_filter() {
        let (normal, dialog, dock) = (10, 11, 12);
        assert!(app_window_counts(None, false, normal, dialog));
        assert!(app_window_counts(Some(normal), false, normal, dialog));
        assert!(app_window_counts(Some(dialog), false, normal, dialog));
        assert!(!app_window_counts(Some(dock), false, normal, dialog));
        assert!(!app_window_counts(Some(normal), true, normal, dialog));
        assert!(!app_window_counts(None, true, normal, dialog));
    }

    #[test]
    fn test_user_writes_blocked_only_in_real_home_from_automation() {
        use crate::telemetry::user_write_blocked_for;
        let home = std::path::Path::new("/home/u");
        let real = std::path::Path::new("/home/u/.config/autostart");
        let private = std::path::Path::new("/tmp/test-home/.config/autostart");
        assert!(!user_write_blocked_for(real, false, Some(home)), "the user's own click always works");
        assert!(user_write_blocked_for(real, true, Some(home)), "automation never writes the real home");
        assert!(!user_write_blocked_for(private, true, Some(home)), "private test HOME stays writable");
        assert!(user_write_blocked_for(private, true, None), "unknown home: refuse");
        assert!(user_write_blocked_for(private, true, Some(std::path::Path::new("/"))), "root home: refuse");
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_uk_i18n_menus_tabs_tooltip_and_layout() {
        let _lg = LocaleTestGuard::set("uk");
        use crate::render::{render_frame_with, TAB_NAMES};

        // Top menus keep canonical internal action IDs while translating labels to Ukrainian.
        let cfg = TaskMgrConfig::default();
        let ui_def = UiState::default();
        let file_items = build_top_menu_items(0, &cfg, &ui_def);
        assert!(matches!(
            &file_items[0],
            MenuItem::Action { id, label, .. } if id == "run_new" && label == "Запустити нове завдання"
        ));
        assert!(matches!(
            &file_items[2],
            MenuItem::Action { id, label, .. } if id == "exit" && label != "Exit"
        ));

        let opts_items = build_options_menu(&cfg);
        assert_eq!(opts_items.len(), 16);
        assert!(matches!(
            &opts_items[0],
            MenuItem::Action { id, label, .. } if id == "always_on_top" && label == "Поверх інших вікон"
        ));

        let view_items = build_top_menu_items(2, &cfg, &ui_def);
        assert!(view_items.iter().any(|it| matches!(
            it,
            MenuItem::Submenu { label, .. } if label != "Graph time span"
        )));

        let span_items = build_span_items(60, "span_");
        let span_labels: Vec<&str> = span_items
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            span_labels,
            vec!["60 секунд", "2 хвилини", "5 хвилин", "15 хвилин", "30 хвилин"]
        );

        let gpu_unsplit = build_gpu_slot_items(&cfg, 0, true);
        assert!(gpu_unsplit.iter().any(|it| matches!(
            it,
            MenuItem::Action { id, label, .. } if id == "gmetric_dec" && label == "Відео"
        )));

        // All 7 tabs translate cleanly into Ukrainian.
        let uk_tabs: Vec<&str> = TAB_NAMES.iter().map(|&n| i18n::tr(n)).collect();
        assert_eq!(
            uk_tabs,
            vec![
                "Процеси",
                "Швидкодія",
                "Журнал програм",
                "Автозапуск",
                "Користувачі",
                "Деталі",
                "Служби",
            ]
        );

        let mut tel = Telemetry::new();
        tel.sample_sys(true, None);
        tel.groups.push(mk_group_with_pid(1));
        let tip = tray_tooltip(&tel);
        assert!(tip.contains("Пам'ять") || tip.contains("CPU"), "unexpected tooltip: {tip}");

        // Render every main tab + Performance views + Fewer details at 200% scale in Ukrainian
        // and verify non-overlapping menu, tab, and footer hit targets.
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let pal = TmPalette::for_mode(false);
        let scale = 2.0;
        let mut surf = ShmSurface::new_offscreen(2120, 1400);

        for tab in [
            MainTab::Processes,
            MainTab::Performance,
            MainTab::AppHistory,
            MainTab::Startup,
            MainTab::Users,
            MainTab::Details,
            MainTab::Services,
        ] {
            let mut ui = UiState {
                tab,
                selected_pid: Some(1),
                selected_startup: Some(0),
                ..UiState::default()
            };
            let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);

            let menu_rects: Vec<&HitRect> = hits
                .iter()
                .filter(|r| matches!(r.target, HitTarget::Menu(_)))
                .collect();
            assert_eq!(menu_rects.len(), 3);
            for w in menu_rects.windows(2) {
                assert!(w[0].x + w[0].w <= w[1].x, "menu overlap on {tab:?}");
            }

            let tab_rects: Vec<&HitRect> = hits
                .iter()
                .filter(|r| matches!(r.target, HitTarget::Tab(_)))
                .collect();
            assert_eq!(tab_rects.len(), 7, "all 7 uk tabs should fit at 1060x700@200%");
            for w in tab_rects.windows(2) {
                assert!(w[0].x + w[0].w <= w[1].x, "tab overlap on {tab:?}");
            }

            if let (Some(tog), Some(act)) = (
                hits.iter().find(|r| matches!(r.target, HitTarget::ToggleFewer)),
                hits.iter().find(|r| matches!(r.target, HitTarget::FooterAction)),
            ) {
                assert!(tog.x + tog.w <= act.x, "footer toggle/action overlap on {tab:?}");
            }
        }

        // Verify Performance subpages (Cpu, Memory, Disk, Net, Gpu) render cleanly in Ukrainian.
        for perf_sel in [
            PerfItem::Cpu,
            PerfItem::Memory,
            PerfItem::Disk(0),
            PerfItem::Net(0),
            PerfItem::Gpu(0),
        ] {
            let mut ui = UiState {
                tab: MainTab::Performance,
                perf_sel,
                ..UiState::default()
            };
            let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
            let toggle_fewer = hits.iter().find(|r| matches!(r.target, HitTarget::ToggleFewer)).unwrap();
            let span_pill = hits.iter().find(|r| matches!(r.target, HitTarget::FooterSpanPill)).unwrap();
            let spd_pill = hits.iter().find(|r| matches!(r.target, HitTarget::FooterSpeedPill)).unwrap();
            assert!(toggle_fewer.x + toggle_fewer.w <= span_pill.x);
            assert!(span_pill.x + span_pill.w <= spd_pill.x);
        }

        // Verify Fewer details compact mode renders cleanly in Ukrainian.
        let mut ui_fewer = UiState {
            fewer: true,
            selected_pid: Some(1),
            ..UiState::default()
        };
        let fewer_hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui_fewer, &pal, scale);
        assert!(fewer_hits.iter().any(|r| matches!(r.target, HitTarget::ToggleFewer)));
        assert!(fewer_hits.iter().any(|r| matches!(r.target, HitTarget::FooterAction)));
    }

    /// The Memory page "Free RAM" / "Trim Idle Apps..." buttons fit and stay hard-edged at 100-200 %
    /// in English and Ukrainian, in every button state. At the standard size they sit inline in the
    /// "Memory" header between the title and the total, so the graph starts exactly where the CPU
    /// graph does; in a narrow window they drop onto their own row under the header. Never overlap.
#[ignore = "locale pack cut"]
    #[test]
    fn test_memory_page_free_ram_row_fits_every_scale_and_language() {
        use crate::memtools::{FreeRamState, Reclaimed};
        use crate::render::{render_frame_with, MEM_ACTIONS_H, PT_TO_PX};
        use thanksos_common_rs::text::FontRole;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let tel = Telemetry::new();
        let cfg = TaskMgrConfig::default();
        let pal = TmPalette::for_mode(false);
        let states = [
            FreeRamState::Idle,
            FreeRamState::Running,
            FreeRamState::Done(Reclaimed { before_kb: 1, after_kb: 655_361, freed_kb: 655_360, compact_skipped: false }),
            // The longest result line: freed, but a game kept compaction out.
            FreeRamState::Done(Reclaimed { before_kb: 1, after_kb: 25_165_825, freed_kb: 25_165_824, compact_skipped: true }),
            FreeRamState::Failed("Could not free memory: the memory service is not installed".into()),
        ];
        let tot_gb = tel.mem_total_kb as f64 / (1024.0 * 1024.0);
        for loc in ["en", "uk"] {
            let _lg = LocaleTestGuard::set(loc);
            // "62.7 GB" / "62,7 ГБ" as the page shows it.
            let total = crate::telemetry::loc_units(format!("{tot_gb:.1} GB"));
            let uk = loc == "uk";
            let mut saw_fallback = false;
            for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
                let s = |v: i32| ((v as f32) * scale).round() as i32;
                let px = scale * PT_TO_PX;
                let title_w = text.measure_width(thanksos_common_rs::i18n::tr("Memory"), 18.0, px, FontRole::UiRegular);
                let total_w = text.measure_width(&total, 10.5, px, FontRole::UiRegular);
                // Standard size first, then a window too narrow for the inline buttons.
                for (wl, standard) in [(WIN_W_LOGICAL, true), (640, false)] {
                    let w = (wl as f32 * scale).round() as u32;
                    let h = (WIN_H_LOGICAL as f32 * scale).round() as u32;
                    let mut surf = ShmSurface::new_offscreen(w, h);
                    // Where every other page's graph starts: right under the header and its caption.
                    let mut cpu_ui = UiState { tab: MainTab::Performance, perf_sel: PerfItem::Cpu, ..UiState::default() };
                    let cpu_hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut cpu_ui, &pal, scale);
                    let cpu_top = cpu_hits
                        .iter()
                        .filter(|r| matches!(r.target, HitTarget::PerfGraphArea))
                        .map(|r| r.y)
                        .min()
                        .expect("CPU graph");
                    let head_y = cpu_top - s(16) - s(34);
                    for st in &states {
                        let mut ui = UiState {
                            tab: MainTab::Performance,
                            perf_sel: PerfItem::Memory,
                            free_ram: st.clone(),
                            ..UiState::default()
                        };
                        let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
                        let tag = format!("{loc} {scale} {wl} {st:?}");
                        let graph = hits.iter().find(|r| matches!(r.target, HitTarget::PerfGraphArea)).unwrap();
                        let trim = hits.iter().find(|r| matches!(r.target, HitTarget::MemTrimApps)).expect("Trim Idle Apps button");
                        let need = text.measure_width(crate::memtools::tr_in(crate::memtools::Str::TrimApps, uk), 9.0, px, FontRole::UiRegular);
                        assert!(trim.w >= need + s(16), "trim label does not fit ({tag})");
                        assert!(trim.x + trim.w <= w as i32, "trim button off the window ({tag})");
                        // "Free RAM" sits just left of "Trim Idle Apps..." (it cannot be clicked while it runs).
                        let btn = hits.iter().find(|r| matches!(r.target, HitTarget::MemFreeRam));
                        if st.running() {
                            assert!(btn.is_none(), "a running request cannot be clicked again ({tag})");
                        } else {
                            let btn = btn.unwrap_or_else(|| panic!("no Free RAM button ({tag})"));
                            let label = ui.free_ram.button_label(uk);
                            let need = text.measure_width(label, 9.0, px, FontRole::UiRegular);
                            assert!(btn.w >= need + s(16), "label does not fit ({tag})");
                            assert!(btn.x >= 0 && btn.x + btn.w + s(8) == trim.x, "button placement ({tag})");
                            assert_eq!((trim.y, trim.h), (btn.y, btn.h), "one row ({tag})");
                        }
                        let inline = trim.y + trim.h <= cpu_top - s(16) && trim.y >= head_y;
                        if standard {
                            assert!(inline, "buttons not in the header at the standard size ({tag})");
                        }
                        if inline {
                            // Between the title and the total, centred on the header row, and the
                            // graph reclaims the whole action row: same top as the CPU graph.
                            if let Some(b) = btn {
                                assert_eq!(b.x, graph.x + title_w + s(14), "{tag}");
                            }
                            assert!(trim.x + trim.w + s(12) <= graph.x + graph.w - total_w, "buttons run into the total ({tag})");
                            assert_eq!(trim.y, head_y + (s(34) - trim.h) / 2, "not centred on the header ({tag})");
                            assert_eq!(graph.y, cpu_top, "graph not at the standard top ({tag})");
                            // An English result is read in full at the standard size (a longer
                            // Ukrainian one may end in "..." before the total).
                            if let (Some((msg, false)), false, true) = (ui.free_ram.status(uk), uk, standard) {
                                let room = graph.x + graph.w - total_w - s(12) - (trim.x + trim.w + s(12));
                                let mw = text.measure_width(&msg, 9.0, px, FontRole::UiRegular);
                                assert!(mw <= room, "result line cut ({tag}): {msg} {mw} > {room}");
                            }
                        } else {
                            // Own row under the header, aligned with the page, above the graph.
                            saw_fallback = true;
                            if let Some(b) = btn {
                                assert!(
                                    graph.x + title_w + s(14) + (trim.x + trim.w - b.x) + s(12) > graph.x + graph.w - total_w,
                                    "fell back although the buttons fit inline ({tag})"
                                );
                            }
                            assert!(trim.y >= head_y + s(34), "row overlaps the header ({tag})");
                            assert!(trim.y + trim.h <= graph.y - s(16), "row overlaps the graph caption ({tag})");
                            if let Some(b) = btn {
                                assert_eq!(b.x, graph.x, "button aligned with the page ({tag})");
                            }
                            assert_eq!(graph.y, cpu_top + s(MEM_ACTIONS_H), "{tag}");
                        }
                        // The (red) error line is drawn on the buttons' row and stops at least
                        // 12 px before the total, never touching it.
                        if matches!(st, FreeRamState::Failed(_)) {
                            let limit = if inline { graph.x + graph.w - total_w - s(12) } else { graph.x + graph.w };
                            let mut red_right = None;
                            for yy in trim.y..trim.y + trim.h {
                                for xx in trim.x + trim.w..w as i32 {
                                    let p = &surf.pixels()[((yy * w as i32 + xx) * 4) as usize..][..3];
                                    if (p[2], p[1], p[0]) == (0xd8, 0x3b, 0x3b) {
                                        red_right = Some(red_right.map_or(xx, |r: i32| r.max(xx)));
                                    }
                                }
                            }
                            // (A very narrow window may leave no room for it at all.)
                            assert!(red_right.is_some() || !standard, "no error line ({tag})");
                            if let Some(r) = red_right {
                                assert!(r < limit, "error line runs into the total ({tag}): {r} >= {limit}");
                            }
                        }
                    }
                }
            }
            assert!(saw_fallback, "the narrow window never dropped the buttons to their own row ({loc})");
        }
    }

    /// The "Trim Idle Apps" dialog fits five long-named apps at 100-200 % in English and Ukrainian:
    /// every Close button and "Done" lie inside the window, a closing row has no button, and the
    /// hover note stays above "Done".
    #[test]
    fn trim_rows_leave_when_their_app_ends_and_closing_times_out() {
        use crate::dialogs::{refresh_trim_rows, TrimRow, TRIM_CLOSING_TIMEOUT};
        let t0 = std::time::Instant::now();
        let mut rows: Vec<TrimRow> = (0..3).map(|i| TrimRow::new(i, format!("App {i}"), 100_000)).collect();
        rows[1].closing = true;
        rows[1].closing_at = Some(t0);
        // Nothing ended, nothing timed out.
        assert!(!refresh_trim_rows(&mut rows, t0, |_| true));
        // App 1 closed: its row leaves, the other ids stay with their apps.
        assert!(refresh_trim_rows(&mut rows, t0, |id| id != 1));
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [0, 2]);
        // App 2 asked to close but still running after the timeout: the button comes back.
        rows[1].closing = true;
        rows[1].closing_at = Some(t0);
        assert!(!refresh_trim_rows(&mut rows, t0 + TRIM_CLOSING_TIMEOUT / 2, |_| true));
        assert!(rows[1].closing);
        assert!(refresh_trim_rows(&mut rows, t0 + TRIM_CLOSING_TIMEOUT, |_| true));
        assert!(!rows[1].closing && rows[1].closing_at.is_none());
    }

    #[test]
    #[ignore = "terminal removed"]
    fn trim_rows_show_the_app_name_not_the_process() {
        let tel = Telemetry::new();
        let root = std::env::temp_dir().join(format!("thanksos-tm-trim-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("4242")).unwrap();
        fs::write(root.join("4242/cmdline"), b"thanksos-terminal\0/home/u\0").unwrap();
        let c = trim::Candidate { root_pid: 4242, name: "thanksos-terminal".into(), pids: vec![4242], starts: vec![7], mem_kb: 1 };
        let _lg = LocaleTestGuard::set("en");
        assert_eq!(trim_app_name(&tel, &root, &c), "Terminal");
        // The start time is checked too: the same PID with another start is a different process.
        fs::write(root.join("4242/stat"), "4242 (thanksos-terminal) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 7 20").unwrap();
        assert!(trim_app_alive(&root, &c));
        fs::write(root.join("4242/stat"), "4242 (thanksos-terminal) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 99 20").unwrap();
        assert!(!trim_app_alive(&root, &c));
        fs::remove_dir_all(root.join("4242")).unwrap();
        assert!(!trim_app_alive(&root, &c), "ended");
        let _ = fs::remove_dir_all(&root);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_trim_dialog_fits_every_scale_and_language() {
        use crate::dialogs::{render_trim_frame, trim_dialog_size, TrimHit, TrimRow};
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let pal = TmPalette::for_mode(false);
        let mut rows: Vec<TrimRow> = (0..5)
            .map(|i| {
                TrimRow::new(
                    i as usize,
                    format!("a-very-long-application-process-name-number-{i}-that-must-ellipsize"),
                    3_400_000 - i * 600_000,
                )
            })
            .collect();
        rows[2].closing = true;
        rows[3].skipped = true;
        for loc in ["en", "uk"] {
            let _lg = LocaleTestGuard::set(loc);
            for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
                for (n, list) in [(5usize, &rows[..]), (0, &rows[..0])] {
                    let (w, h) = trim_dialog_size(&mut text, n, scale);
                    let mut surf = ShmSurface::new_offscreen(w, h);
                    // Hover the first Close button to get the longest note.
                    let probe = render_trim_frame(&mut surf, &mut text, &pal, scale, w as i32, h as i32, list, (-1, -1));
                    let hover = probe
                        .iter()
                        .find(|r| r.tag == TrimHit::Close(0))
                        .map_or((-1, -1), |r| (r.x + 2, r.y + 2));
                    let hits = render_trim_frame(&mut surf, &mut text, &pal, scale, w as i32, h as i32, list, hover);
                    let closes: Vec<_> = hits.iter().filter(|r| matches!(r.tag, TrimHit::Close(_))).collect();
                    assert_eq!(closes.len(), if n == 0 { 0 } else { 3 }, "{loc} {scale} {n}");
                    assert!(!hits.iter().any(|r| r.tag == TrimHit::Close(2)), "closing row has no button");
                    assert!(!hits.iter().any(|r| r.tag == TrimHit::Close(3)), "skipped row has no button");
                    let done = hits.iter().find(|r| r.tag == TrimHit::Done).expect("Done");
                    // The heading and the hover notes fit the dialog width / their reserved lines.
                    let px = scale * crate::render::PT_TO_PX;
                    let pad = (16.0 * scale).round() as i32;
                    let heading = crate::memtools::tr(crate::memtools::Str::TrimHeading);
                    let hw = text.measure_width(heading, 10.5, px, thanksos_common_rs::text::FontRole::UiBold);
                    assert!(hw <= w as i32 - pad * 2, "heading cut ({loc} {scale}): {hw}");
                    for key in [crate::memtools::Str::CloseBody, crate::memtools::Str::SkippedBody, crate::memtools::Str::TrimEmpty] {
                        let note = crate::memtools::tr(key).replace("{name}", &rows[0].name);
                        let words_fit = note.split_whitespace().all(|wd| {
                            text.measure_width(wd, 9.0, px, thanksos_common_rs::text::FontRole::UiRegular) <= w as i32 - pad * 2
                        });
                        let lines = crate::dialogs::wrap_lines_for_test(&mut text, &note, w as i32 - pad * 2, 9.0, px);
                        assert!(words_fit && lines <= crate::dialogs::TRIM_NOTE_LINES, "note needs {lines} lines ({loc} {scale}): {note}");
                    }
                    for r in &hits {
                        assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w as i32 && r.y + r.h <= h as i32, "{loc} {scale}");
                    }
                    for c in &closes {
                        assert!(c.y + c.h <= done.y, "rows above Done ({loc} {scale})");
                    }
                }
            }
        }
    }

    /// Names the telemetry builds in English read in Ukrainian; a user-given drive name stays.
#[ignore = "locale pack cut"]
    #[test]
    fn test_uk_disk_service_and_dialog_texts() {
        use crate::memtools::{tr_with, Str};
        let lg = LocaleTestGuard::set("uk");
        assert_eq!(crate::render::disk_title("Disk 1 (Torrent)"), "Диск 1 (Torrent)");
        assert_eq!(crate::render::disk_title("Disk Archive"), "Disk Archive");
        assert_eq!(tr_with(Str::ServiceHost, &[("name", "cups.service")]), "Вузол служби: cups.service");
        assert_eq!(
            tr_with(Str::ServiceFailed, &[("verb", tr_with(Str::VerbRestart, &[]).as_str()), ("name", "cups")]),
            "Не вдалося перезапустити cups"
        );
        drop(lg);
        let _lg = LocaleTestGuard::set("en");
        assert_eq!(crate::render::disk_title("Disk 1 (Torrent)"), "Disk 1 (Torrent)");
        assert_eq!(tr_with(Str::EndTreeHeading, &[("name", "game")]), "End process tree for \"game\"?");
    }

    /// Hovering "Free RAM" shows the honest explanation right away, on top of the graph.
    #[test]
    fn test_memory_page_free_ram_hint_box_on_hover() {
        use crate::render::render_frame_with;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let _lg = LocaleTestGuard::set("en");
        let mut icons = IconLoader::new();
        let tel = Telemetry::new();
        let cfg = TaskMgrConfig::default();
        let pal = TmPalette::for_mode(false);
        let scale = 2.0;
        let mut surf = ShmSurface::new_offscreen(2120, 1400);
        let mut ui = UiState { tab: MainTab::Performance, perf_sel: PerfItem::Memory, ..UiState::default() };
        let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
        let btn = hits.iter().find(|r| matches!(r.target, HitTarget::MemFreeRam)).unwrap().clone();
        let probe = (btn.x + 4, btn.y + btn.h + 20);
        let before = surf.pixels()[((probe.1 * 2120 + probe.0) * 4) as usize..][..3].to_vec();
        ui.hover_xy = (btn.x + btn.w / 2, btn.y + btn.h / 2);
        render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
        let px = &surf.pixels()[((probe.1 * 2120 + probe.0) * 4) as usize..][..3];
        // The box's panel colour now covers the graph below the button.
        assert_eq!((px[2], px[1], px[0]), pal.panel, "no hint box under the button");
        assert_ne!(before.as_slice(), px);
    }

    #[test]
    fn test_taskmgr_shot_validation_enforces_png_nofollow_and_excl() {
        use std::os::unix::fs::symlink;
        let dir = env::temp_dir().join(format!("thanksos-tm-shot-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(validate_shot_dest(&dir.join("bad.txt")).is_err());
        let ok = dir.join("ok.png");
        assert!(validate_shot_dest(&ok).is_ok());
        assert!(create_exclusive_shot_file(&ok).is_ok());
        // Already exists -> refused (O_EXCL)
        assert!(validate_shot_dest(&ok).is_err());
        assert!(create_exclusive_shot_file(&ok).is_err());
        // Symlink -> refused (O_NOFOLLOW)
        let sym = dir.join("sym.png");
        symlink(&ok, &sym).unwrap();
        assert!(validate_shot_dest(&sym).is_err());
        assert!(create_exclusive_shot_file(&sym).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn units_and_span_read_in_ukrainian() {
        use crate::telemetry::{fmt_bytes, fmt_net_col, fmt_rate_bytes, units_uk};
        assert_eq!(units_uk("190.7 MB/s"), "190,7 МБ/с");
        assert_eq!(units_uk("19.0/62.7 GB (30%)"), "19,0/62,7 ГБ (30%)");
        assert_eq!(units_uk("27% 3.91 GHz (76 °C)"), "27% 3,91 ГГц (76 °C)");
        assert_eq!(units_uk("1.0 Mbps"), "1,0 Мбіт/с");
        assert_eq!(units_uk("0 B"), "0 Б");
        assert_eq!(units_uk("NVMe SSD"), "NVMe SSD", "only whole unit words");
        assert_eq!(crate::render::span_pill_label(60, true), "Проміжок: 60 с");
        assert_eq!(crate::render::span_pill_label(300, true), "Проміжок: 5 хв");
        assert_eq!(crate::render::span_pill_label(60, false), "Span: 60s");
        {
            let _lg = LocaleTestGuard::set("uk");
            assert_eq!(fmt_bytes(1_610_612_736.0, 1), "1,5 ГБ");
            assert_eq!(fmt_rate_bytes(190.7 * 1024.0 * 1024.0), "190,7 МБ/с");
            assert_eq!(fmt_net_col(1024.0 * 1024.0, 5), "1,00 МБ/с");
        }
        let _lg = LocaleTestGuard::set("en");
        assert_eq!(fmt_bytes(1_610_612_736.0, 1), "1.5 GB");
    }

    #[test]
    fn test_proc_net_col_dash_when_zero_and_respects_unit_when_active() {
        let _lg = LocaleTestGuard::set("en");
        use crate::telemetry::fmt_net_col;
        for unit in 0..=5 {
            assert_eq!(fmt_net_col(0.0, unit), "—", "unit {unit} must show em-dash when 0");
            assert_eq!(fmt_net_col(-1.0, unit), "—");
        }
        // When populated, respects cfg.net_unit cleanly
        assert_eq!(fmt_net_col(125_000.0, 0), "1.0 Mbps");
        assert_eq!(fmt_net_col(1024.0 * 1024.0, 5), "1.00 MB/s");
    }

    #[test]
    fn test_perf_span_label_wall_clock_and_pause_preserves_window() {
        use crate::render::fmt_span_label;
        // X-axis label comes from cfg.span (wall-clock seconds), never sample count
        assert_eq!(fmt_span_label(60), "60 seconds");
        assert_eq!(fmt_span_label(120), "2 minutes");
        assert_eq!(fmt_span_label(300), "5 minutes");
        assert_eq!(fmt_span_label(1800), "30 minutes");

        // Pause must preserve previous active speed window instead of collapsing to 2 points
        let mut cfg = TaskMgrConfig { span: 60, ..TaskMgrConfig::default() };
        cfg.set_speed(4); // Ultra High 0.1s => 600 samples
        assert_eq!(cfg.chart_span_samples(), 600);
        cfg.set_speed(3); // Paused
        assert_eq!(cfg.interval_ms(), 60_000);
        assert_eq!(cfg.chart_interval_ms(), 100);
        assert_eq!(cfg.chart_span_samples(), 600, "Pause must freeze 600-sample window");

        // Default speed (1 = 1s) paused keeps 60 samples
        let mut cfg2 = TaskMgrConfig { span: 60, ..TaskMgrConfig::default() };
        cfg2.set_speed(3);
        assert_eq!(cfg2.chart_span_samples(), 60);
    }

    #[test]
    fn test_memory_available_cached_shmem_and_commit_limit_consistency() {
        use crate::telemetry::effective_commit_limit_kb;
        let mut tel = Telemetry::new();
        tel.mem_total_kb = 64 * 1024 * 1024;
        tel.mem_free_kb = 10 * 1024 * 1024;
        tel.mem_buffers_kb = 2 * 1024 * 1024;
        tel.mem_cached_raw_kb = 20 * 1024 * 1024;
        tel.mem_sreclaim_kb = 4 * 1024 * 1024;
        tel.mem_shmem_kb = 6 * 1024 * 1024;
        tel.mem_dirty_kb = 512 * 1024;
        tel.mem_writeback_kb = 0;

        let (in_use, modified, standby, free) = tel.mem_composition_kb();
        let avail = standby + free;
        assert_eq!(
            in_use + modified + avail,
            tel.mem_total_kb,
            "In use + Modified + Available must equal MemTotal exactly"
        );
        // Cached excludes Shmem (2 + 20 + 4 - 6 = 20 GB)
        let cached_no_shmem = tel
            .mem_buffers_kb
            .saturating_add(tel.mem_cached_raw_kb)
            .saturating_add(tel.mem_sreclaim_kb)
            .saturating_sub(tel.mem_shmem_kb);
        assert_eq!(cached_no_shmem, 20 * 1024 * 1024);

        // Commit limit: RAM+Swap for overcommit_memory 0 or 1; kernel CommitLimit for strict mode 2
        let ram = 64 * 1024 * 1024;
        let swap = 8 * 1024 * 1024;
        let kern_lim = 40 * 1024 * 1024; // 50% RAM + Swap
        assert_eq!(effective_commit_limit_kb(ram, swap, kern_lim, 0), ram + swap);
        assert_eq!(effective_commit_limit_kb(ram, swap, kern_lim, 1), ram + swap);
        assert_eq!(effective_commit_limit_kb(ram, swap, kern_lim, 2), kern_lim);
    }

    #[test]
    fn test_network_pct_unknown_speed_wifi_and_vpn_skip_and_dead_nic_ordering() {
        use crate::telemetry::{discover_nets_at, parse_iw_link_mbps};

        assert_eq!(
            parse_iw_link_mbps("Connected to aa:bb:cc\n\ttx bitrate: 866.7 MBit/s VHT-MCS 9\n"),
            Some(867)
        );
        assert_eq!(parse_iw_link_mbps("Not connected.\n"), None);

        // Dead `enp3s0` before live `enp42s0` alphabetically must NOT steal "Ethernet"
        let root = mk_tmp_dir("net-order");
        fs::create_dir_all(root.join("sys/class/net/enp3s0")).unwrap();
        fs::write(root.join("sys/class/net/enp3s0/operstate"), "down\n").unwrap();
        fs::write(root.join("sys/class/net/enp3s0/speed"), "-1\n").unwrap();
        fs::create_dir_all(root.join("sys/class/net/enp42s0")).unwrap();
        fs::write(root.join("sys/class/net/enp42s0/operstate"), "up\n").unwrap();
        fs::write(root.join("sys/class/net/enp42s0/speed"), "2500\n").unwrap();

        let nets = discover_nets_at(&root);
        assert_eq!(nets.len(), 1);
        assert_eq!(nets[0].iface, "enp42s0");
        assert_eq!(nets[0].label, "Ethernet");
        assert_eq!(nets[0].link_mbps, 2500);
        let _ = fs::remove_dir_all(&root);

        // Unknown-speed NIC (link_mbps == 0) must fall back to 1000 Mbps, NEVER 1 Mbps (100% lie!)
        let root2 = mk_tmp_dir("net-wifi-vpn");
        fs::create_dir_all(root2.join("sys/class/net/wlan0/wireless")).unwrap();
        fs::write(root2.join("sys/class/net/wlan0/operstate"), "up\n").unwrap();
        fs::write(root2.join("sys/class/net/wlan0/speed"), "-1\n").unwrap();
        fs::create_dir_all(root2.join("sys/class/net/wg0")).unwrap();
        fs::write(root2.join("sys/class/net/wg0/operstate"), "unknown\n").unwrap();

        let mut tel = Telemetry::new();
        tel.nets = discover_nets_at(&root2);
        let _ = fs::remove_dir_all(&root2);
        assert_eq!(tel.nets.len(), 2);
        for n in &mut tel.nets {
            if n.iface == "wlan0" {
                n.rx_bps = 1_250_000.0; // 10 Mbps => 1% of 1000 Mbps fallback (NOT 100%!)
            } else if n.iface == "wg0" {
                n.rx_bps = 50_000_000.0; // virtual tunnel with unknown speed skipped when real NIC exists
            }
        }
        assert_eq!(tel.total_net_pct(), 1);
    }

    #[test]
    fn test_parse_loginctl_sessions_json_short_format() {
        use crate::telemetry::parse_loginctl_sessions_json;
        let sample = br#"[
            {"session":"c1","uid":120,"user":"lightdm","seat":"seat0","tty":null,"state":"active","idle":false,"class":"greeter"},
            {"session":"2","uid":1000,"user":"alice","seat":"seat0","tty":"tty2","state":"active","idle":false,"class":"user"},
            {"session":"5","uid":1001,"user":"bob","seat":null,"tty":"pts/0","state":"active","idle":true,"class":"user"}
        ]"#;
        let users = parse_loginctl_sessions_json(sample);
        assert_eq!(
            users,
            vec![
                (1000, "alice".to_string(), "Active".to_string()),
                (1001, "bob".to_string(), "Idle".to_string()),
            ]
        );
    }

    /// Worst-case GPU details table (`Not used by the Linux driver` is the longest value,
    /// `2610 / 10501 MHz` is the widest clock tile).
    fn gpu_details_fixture() -> (Vec<(&'static str, String)>, [&'static str; 6], [String; 6]) {
        let pairs = vec![
            (i18n::tr("Driver version:"), "620.73.04".to_string()),
            (i18n::tr("Shared GPU memory:"), i18n::tr("Not used by the Linux driver").to_string()),
            (i18n::tr("PCIe link:"), "Gen 4 x16".to_string()),
            (i18n::tr("Power limit:"), "240 W".to_string()),
        ];
        let labels = [
            i18n::tr("Utilization"),
            i18n::tr("GPU Temperature"),
            i18n::tr("Fan speed"),
            i18n::tr("Dedicated GPU memory"),
            i18n::tr("Power draw"),
            i18n::tr("Clock speeds"),
        ];
        let values = [
            "98%".to_string(),
            "58 °C".to_string(),
            "0%".to_string(),
            crate::telemetry::loc_units("1.7/12.0 GB".to_string()),
            "152 W".to_string(),
            crate::telemetry::loc_units("2610 / 10501 MHz".to_string()),
        ];
        (pairs, labels, values)
    }

    fn gpu_pair_line_count(text: &mut TextEngine, scale: f32, max_w: i32, val: &str) -> i32 {
        use crate::render::{GPU_PAIR_PT, PT_TO_PX};
        use thanksos_common_rs::text::FontRole;
        let px = scale * PT_TO_PX;
        let mut lines = 0;
        let mut cur = String::new();
        for word in val.split_whitespace() {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if cur.is_empty() || text.measure_width(&cand, GPU_PAIR_PT, px, FontRole::UiRegular) <= max_w {
                cur = cand;
            } else {
                lines += 1;
                cur = word.to_string();
            }
        }
        if !cur.is_empty() {
            lines += 1;
        }
        lines.max(1)
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_gpu_shared_memory_value_never_ellipsized_100_to_200_en_uk() {
        use crate::render::{gpu_stats_layout, GPU_PAIR_PT, PT_BIG, PT_TO_PX};
        use thanksos_common_rs::text::FontRole;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        for loc in ["en", "uk"] {
            let _lg = LocaleTestGuard::set(loc);
            let (pairs, labels, values_owned) = gpu_details_fixture();
            let values: [&str; 6] = values_owned.each_ref().map(|s| s.as_str());
            for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
                let s = |v: i32| (v as f32 * scale).round() as i32;
                let px = scale * PT_TO_PX;
                let clk_w = text.measure_width(values[5], PT_BIG, px, FontRole::UiRegular);
                // Same pane geometry as `render_performance` with the default 250 px side list.
                for pw_log in (560..=1600).step_by(7) {
                    let rx = s(250) + s(22);
                    let rw = (s(pw_log) - rx - s(14)).max(s(160));
                    let l = gpu_stats_layout(&mut text, scale, rx, rw, labels, values, &pairs);
                    let ctx = format!("{loc} {scale} pw={pw_log} {l:?}");
                    // `2610 / 10501 MHz` always keeps >= 16 lpx breathing gap before col3.
                    assert!(l.col2 + clk_w + s(16) <= l.col3, "{ctx}: clock value collides with col3");
                    // Windows from the user's saved 751 px width up always show the table.
                    if pw_log >= 700 {
                        assert!(l.show_pairs, "{ctx}: details table hidden");
                    }
                    // From 751 px up it stays in column 3 and costs the graphs nothing.
                    if pw_log >= 751 {
                        assert!(!l.stacked, "{ctx}: table below the tiles");
                        assert_eq!(l.block_h, s(148), "{ctx}");
                    }
                    if !l.show_pairs {
                        continue;
                    }
                    let vx = l.pairs_x + l.val_dx;
                    let mut lines = 0;
                    for (i, (k, v)) in pairs.iter().enumerate() {
                        let kw = text.measure_width(k, GPU_PAIR_PT, px, FontRole::UiRegular);
                        let vw = text.measure_width(v, GPU_PAIR_PT, px, FontRole::UiRegular);
                        if l.split & (1 << i) != 0 {
                            assert!(l.pairs_x + kw <= rx + rw, "{ctx}: key {k:?} clipped");
                            for word in v.split_whitespace() {
                                let ww = text.measure_width(word, GPU_PAIR_PT, px, FontRole::UiRegular);
                                assert!(l.pairs_x + ww <= rx + rw, "{ctx}: word {word:?} clipped");
                            }
                            lines += 1 + gpu_pair_line_count(&mut text, scale, rx + rw - l.pairs_x, v);
                        } else if l.right_align_pairs {
                            assert!(l.pairs_x + kw + s(6) + vw <= rx + rw, "{ctx}: right-aligned row {k:?} overlaps/clips");
                            lines += 1;
                        } else {
                            assert!(l.pairs_x + kw <= vx - s(4), "{ctx}: key {k:?} overlaps value");
                            assert!(vx + vw <= rx + rw, "{ctx}: value {v:?} clipped ({} > {})", vx + vw, rx + rw);
                            lines += 1;
                        }
                    }
                    // Only the long shared-memory sentence splits once col3 clears `"Driver version:" + value`
                    // (at ~760 px in EN and ~775 px in UK; below that it gracefully splits inside col3
                    // without ever dropping below the tiles).
                    let single_split_min_pw = if loc == "en" { 760 } else { 775 };
                    if pw_log >= single_split_min_pw {
                        assert_eq!(l.split & !0b10, 0, "{ctx}");
                    }
                    if l.stacked {
                        assert_eq!(l.pairs_x, rx, "{ctx}");
                        assert!(l.pairs_dy >= s(120), "{ctx}: table overlaps the third tile row");
                        assert!(l.block_h >= l.pairs_dy + lines * l.pair_row + s(12), "{ctx}: no bottom clearance");
                    } else {
                        assert_eq!((l.pairs_x, l.pairs_dy), (l.col3, 0), "{ctx}");
                        assert!((lines - 1) * l.pair_row + s(14) <= l.block_h, "{ctx}: taller than block_h");
                    }
                }
                // Default 1060 px window keeps the classic side-by-side layout in English.
                if loc == "en" {
                    let rx = s(272);
                    let l = gpu_stats_layout(&mut text, scale, rx, s(1060) - rx - s(14), labels, values, &pairs);
                    assert!(l.show_pairs && !l.stacked && l.split == 0 && !l.right_align_pairs, "{scale}: {l:?}");
                }
            }
        }
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_gpu_stats_layout_matrix_widths_and_bottom_clearance() {
        use crate::nvml::{GpuSample, GPU_HAS_CLOCK_GFX, GPU_HAS_CLOCK_MEM, GPU_HAS_ENGINES, GPU_HAS_FAN, GPU_HAS_PCIE, GPU_HAS_POWER, GPU_HAS_POWER_LIMIT, GPU_HAS_TEMP, GPU_HAS_VRAM};
        use crate::render::{gpu_stats_layout, render_frame_with, PT_BIG, PT_TO_PX};
        use crate::telemetry::GpuState;
        use thanksos_common_rs::text::FontRole;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let cfg = TaskMgrConfig { theme_mode: "dark".into(), ..TaskMgrConfig::default() };
        let mut tel = Telemetry::new();
        tel.gpus = vec![GpuState::new(GpuSample {
            available: true,
            is_nvml: true,
            name: "NVIDIA GeForce RTX 4070 Ti".into(),
            driver: "620.73.04".into(),
            has: GPU_HAS_VRAM
                | GPU_HAS_PCIE
                | GPU_HAS_POWER_LIMIT
                | GPU_HAS_ENGINES
                | GPU_HAS_TEMP
                | GPU_HAS_POWER
                | GPU_HAS_FAN
                | GPU_HAS_CLOCK_GFX
                | GPU_HAS_CLOCK_MEM,
            util_3d: 98.0,
            temp_c: 58,
            power_w: 152.0,
            power_limit_w: 240.0,
            fan_pct: 0,
            clock_gfx_mhz: 2610,
            clock_mem_mhz: 10501,
            vram_used_kb: 1_782_579,
            vram_total_kb: 12 << 20,
            pcie_gen: 4,
            pcie_width: 16,
            ..Default::default()
        })];
        let pal = TmPalette::for_mode(false);

        for loc in ["en", "uk"] {
            let _lg = LocaleTestGuard::set(loc);
            let (pairs, labels, values_owned) = gpu_details_fixture();
            let values: [&str; 6] = values_owned.each_ref().map(|s| s.as_str());
            for scale in [1.0f32, 1.5, 2.0] {
                let s = |v: i32| (v as f32 * scale).round() as i32;
                let px = scale * PT_TO_PX;
                let clk_w = text.measure_width(values[5], PT_BIG, px, FontRole::UiRegular);
                let rx = s(250) + s(22);

                for pw_log in [680, 760, 785, 800, 900, 1200] {
                    let rw = s(pw_log) - rx - s(14);
                    let l = gpu_stats_layout(&mut text, scale, rx, rw, labels, values, &pairs);
                    let ctx = format!("{loc} {scale} pw={pw_log} {l:?}");
                    assert!(l.col2 + clk_w + s(16) <= l.col3, "{ctx}: 2610 / 10501 MHz collides with col3");
                    if pw_log >= 760 {
                        assert!(!l.stacked, "{ctx}: must not stack at normal width");
                        assert_eq!(l.block_h, s(148), "{ctx}");
                    } else {
                        // At 680 lpx with default 250 lpx sidebar, col3 has < 130 lpx so stacking is expected.
                        assert!(rx + rw - l.col3 < s(130), "{ctx}");
                        assert!(l.stacked, "{ctx}: expected stacked below 130 lpx col3");
                    }
                    let rows: i32 = pairs
                        .iter()
                        .enumerate()
                        .map(|(i, (_, v))| {
                            if l.split & (1 << i) != 0 {
                                1 + gpu_pair_line_count(&mut text, scale, rx + rw - l.pairs_x, v)
                            } else {
                                1
                            }
                        })
                        .sum();
                    let used_h = l.pairs_dy + (rows - 1).max(0) * l.pair_row + s(14);
                    assert!(l.block_h - used_h >= s(12), "{ctx}: insufficient bottom clearance");
                }

                // Full frame render at 680x785 and 785x785: verify graphs stay readable and footer divider stays clear.
                for (pw_log, ph_log) in [(680, 785), (785, 785)] {
                    let (w, h) = (s(pw_log), s(ph_log));
                    let mut ui = UiState { tab: MainTab::Performance, perf_sel: PerfItem::Gpu(0), ..UiState::default() };
                    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                    let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
                    let graphs: Vec<_> = hits.iter().filter(|r| matches!(r.target, HitTarget::GpuSlotGraph(_))).collect();
                    assert_eq!(graphs.len(), 6, "{loc} {scale} {pw_log}");
                    for g in &graphs {
                        assert!(g.h >= s(28), "{loc} {scale} {pw_log}: graph squished ({})", g.h);
                    }
                    let bottom_graph_y = graphs.iter().map(|g| g.y + g.h).max().unwrap_or(0);
                    let footer_y = h - s(38);
                    let l = gpu_stats_layout(&mut text, scale, rx, w - rx - s(14), labels, values, &pairs);
                    let rows: i32 = pairs
                        .iter()
                        .enumerate()
                        .map(|(i, (_, v))| {
                            if l.split & (1 << i) != 0 {
                                1 + gpu_pair_line_count(&mut text, scale, w - s(14) - l.pairs_x, v)
                            } else {
                                1
                            }
                        })
                        .sum();
                    let last_pair_bottom = bottom_graph_y + s(4 + 18) + l.pairs_dy + (rows - 1).max(0) * l.pair_row + s(14);
                    assert!(footer_y - last_pair_bottom >= s(12), "{loc} {scale} {pw_log}: bottom clearance < 12 lpx ({} vs {})", last_pair_bottom, footer_y);
                }
            }
        }
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_gpu_page_renders_details_without_ellipsis_at_saved_narrow_width() {
        use crate::nvml::{GpuSample, GPU_HAS_CLOCK_GFX, GPU_HAS_CLOCK_MEM, GPU_HAS_PCIE, GPU_HAS_POWER_LIMIT, GPU_HAS_VRAM};
        use crate::render::{gpu_stats_layout, render_frame_with};
        use crate::telemetry::GpuState;
        let Some(mut text) = TextEngine::new(None) else {
            return;
        };
        let mut icons = IconLoader::new();
        let cfg = TaskMgrConfig { theme_mode: "dark".into(), ..TaskMgrConfig::default() };
        let mut tel = Telemetry::new();
        tel.gpus = vec![GpuState::new(GpuSample {
            available: true,
            is_nvml: true,
            name: "Test GPU".into(),
            driver: "620.73.04".into(),
            has: GPU_HAS_VRAM | GPU_HAS_PCIE | GPU_HAS_POWER_LIMIT | GPU_HAS_CLOCK_GFX | GPU_HAS_CLOCK_MEM,
            clock_gfx_mhz: 2610,
            clock_mem_mhz: 10501,
            vram_used_kb: 1 << 20,
            vram_total_kb: 12 << 20,
            pcie_gen: 4,
            pcie_width: 16,
            power_limit_w: 240.0,
            ..Default::default()
        })];
        let pal = TmPalette::for_mode(false);
        for loc in ["en", "uk"] {
            let _lg = LocaleTestGuard::set(loc);
            let (pairs, labels, values_owned) = gpu_details_fixture();
            let values: [&str; 6] = values_owned.each_ref().map(|s| s.as_str());
            for scale in [1.0f32, 1.5, 2.0] {
                let s = |v: i32| (v as f32 * scale).round() as i32;
                let (w, h) = (s(751), s(648));
                let mut ui = UiState { tab: MainTab::Performance, perf_sel: PerfItem::Gpu(0), ..UiState::default() };
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
                // The frame used the default side list, so this is the layout it drew.
                assert_eq!(ui.last_perf_side_w_px, s(250), "{loc} {scale}");
                let rx = s(250) + s(22);
                let l = gpu_stats_layout(&mut text, scale, rx, w - rx - s(14), labels, values, &pairs);
                assert!(l.show_pairs && !l.stacked, "{loc} {scale}: {l:?}");
            }
        }
    }

    #[test]
    fn test_tray_tooltip_omits_gpu_when_hidden_and_uses_max_awake_gpu_when_active() {
        let _lg = LocaleTestGuard::set("en");
        use crate::nvml::GpuSample;
        use crate::telemetry::GpuState;

        let mut tel = Telemetry::new();
        tel.cpu_pct = 12.0;
        tel.mem_total_kb = 1000;
        tel.mem_used_kb = 400;
        tel.gpus = vec![
            GpuState::new(GpuSample {
                available: true,
                util_3d: 5.0,
                ..Default::default()
            }),
            GpuState::new(GpuSample {
                available: true,
                util_3d: 10.0,
                util_enc: 68.0,
                ..Default::default()
            }),
            GpuState::new(GpuSample {
                available: true,
                asleep: true,
                util_3d: 99.0, // asleep GPU must be ignored!
                ..Default::default()
            }),
        ];

        assert_eq!(tel.total_gpu_pct(), 68, "total_gpu_pct must take max across all awake GPUs");

        // Hidden (gpu_active == false): must NOT display bogus GPU 0%
        tel.set_gpu_active(false);
        let tip_hidden = tray_tooltip(&tel);
        assert!(!tip_hidden.contains("GPU"), "hidden tray tooltip must omit GPU: {tip_hidden}");

        // Visible (gpu_active == true): displays real max awake GPU util (68%)
        tel.set_gpu_active(true);
        let tip_active = tray_tooltip(&tel);
        assert!(tip_active.contains("GPU 68%"), "active tray tooltip must show GPU 68%: {tip_active}");
    }

    #[test]
    fn test_processes_status_sort_details_status_and_users_sort() {
        use crate::render::{build_details_rows, cmp_group_metric, group_status_label, sort_users};
        use crate::telemetry::{ProcEntry, UserRow};

        let mk_proc = |pid: u32, name: &str, status: &str, rss_anon: u64, kthread: bool| ProcEntry {
            pid,
            ppid: 1,
            name: name.into(),
            group_key: name.into(),
            icon_key: String::new(),
            cgroup_unit: String::new(),
            cmdline: name.into(),
            exe_path: String::new(),
            uid: 1000,
            user: "alice".into(),
            status: status.into(),
            is_app: false,
            is_kthread: kthread,
            cpu_pct: 0.0,
            mem_kb: rss_anon + 4096,
            rss_anon_kb: rss_anon,
            rss_shmem_kb: 4096,
            rss_kb: rss_anon + 4096,
            vsize_kb: 0,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            gpu_engine: String::new(),
            power_score: 0.0,
            power_trend_score: 0.0,
            threads: 1,
            nice: 0,
            start_ticks: 0,
            cpu_ticks: 0,
            priority: "Normal".into(),
        };

        let mut g_run = mk_group("Alpha", "app:alpha", 1.0, 1024);
        g_run.children.push(mk_proc(10, "alpha", "Running", 1000, false));
        let mut g_sus = mk_group("Beta", "app:beta", 1.0, 1024);
        g_sus.children.push(mk_proc(11, "beta", "Suspended", 1000, false));
        assert_eq!(group_status_label(&g_run), "");
        assert_eq!(group_status_label(&g_sus), "Suspended");
        assert_eq!(
            cmp_group_metric(&g_run, &g_sus, SortCol::Status),
            std::cmp::Ordering::Less
        );

        // Details: exact rss_anon_kb sort (quantum 1, no 102.4 KB inversion) + Status sort + show_kernel_threads toggle
        let mut tel = Telemetry::new();
        tel.procs = vec![
            mk_proc(2, "kthreadd", "Running", 0, true),
            mk_proc(100, "a", "Running", 500, false),
            mk_proc(101, "b", "Suspended", 520, false),
            mk_proc(102, "c", "Zombie", 510, false),
        ];

        let mut ui = UiState {
            show_kernel_threads: false,
            sort_col: SortCol::Memory,
            sort_asc: false,
            ..UiState::default()
        };
        let rows = build_details_rows(&tel, &ui);
        let pids: Vec<u32> = rows.iter().map(|p| p.pid).collect();
        assert_eq!(pids, vec![101, 102, 100], "Details Memory must sort exact rss_anon_kb descending and hide kthreads");

        ui.show_kernel_threads = true;
        let rows_with_kt = build_details_rows(&tel, &ui);
        assert_eq!(rows_with_kt.len(), 4, "Show kernel threads ON must include kthreadd");
        assert!(rows_with_kt.iter().any(|p| p.pid == 2));

        ui.show_kernel_threads = false;
        ui.sort_col = SortCol::Status;
        ui.sort_asc = true;
        let rows_st = build_details_rows(&tel, &ui);
        let statuses: Vec<&str> = rows_st.iter().map(|p| p.status.as_str()).collect();
        assert_eq!(statuses, vec!["Running", "Suspended", "Zombie"]);

        // Users tab sorting by CPU descending
        let u1 = UserRow {
            uid: 1000,
            user: "alice".into(),
            status: "Active".into(),
            proc_count: 10,
            cpu_pct: 5.0,
            mem_kb: 1000,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            groups: Vec::new(),
        };
        let u2 = UserRow {
            uid: 1001,
            user: "bob".into(),
            status: "Idle".into(),
            proc_count: 20,
            cpu_pct: 45.0,
            mem_kb: 2000,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            groups: Vec::new(),
        };
        let users = [u1, u2];
        let sorted = sort_users(&users, SortCol::Cpu, false);
        assert_eq!(sorted[0].user, "bob");
        assert_eq!(sorted[1].user, "alice");
    }

    #[test]
    fn test_go_to_service_unit_resolution() {
        assert_eq!(resolve_service_unit(""), None);
        assert_eq!(resolve_service_unit("   "), None);
        assert_eq!(resolve_service_unit("NetworkManager"), Some("NetworkManager".into()));
        assert_eq!(resolve_service_unit("ssh.service"), Some("ssh".into()));
    }

    #[test]
    fn test_services_classification_and_startup_desktop_parsing() {
        use crate::telemetry::{
            classify_service_startup_type, classify_service_status, parse_autostart_desktop,
        };

        assert_eq!(classify_service_startup_type("enabled"), "Automatic");
        assert_eq!(classify_service_startup_type("static"), "Manual");
        assert_eq!(classify_service_startup_type("indirect"), "Manual");
        assert_eq!(classify_service_startup_type("enabled-runtime"), "Manual");
        assert_eq!(classify_service_startup_type("disabled"), "Disabled");
        assert_eq!(classify_service_startup_type("masked"), "Disabled");

        assert_eq!(classify_service_status("active", "running"), "Running");
        assert_eq!(classify_service_status("active", "exited"), "Finished");
        assert_eq!(classify_service_status("failed", "failed"), "Failed");
        assert_eq!(classify_service_status("activating", "start-pre"), "Starting");
        assert_eq!(classify_service_status("deactivating", "stop-sigterm"), "Stopping");
        assert_eq!(classify_service_status("inactive", "dead"), "Stopped");

        // Startup desktop parser: must ignore [Desktop Action ...] sections and respect OnlyShowIn/NotShowIn
        let desktop_xfce = "\
[Desktop Entry]
Type=Application
Name=My Tool
Exec=/usr/bin/mytool
OnlyShowIn=XFCE;THANKSOS;
[Desktop Action Extra]
Name=Wrong Action Name
Hidden=true
";
        let xfce = vec!["xfce".to_string()];
        let gnome = vec!["gnome".to_string()];
        let parsed = parse_autostart_desktop(desktop_xfce, true, &xfce).expect("visible on XFCE");
        assert_eq!(parsed.0, "My Tool");
        assert!(parsed.4, "Hidden=true in [Desktop Action] must NOT disable entry");
        assert!(
            parse_autostart_desktop(desktop_xfce, true, &gnome).is_none(),
            "OnlyShowIn=XFCE must hide on GNOME"
        );

        let desktop_not = "\
[Desktop Entry]
Name=KDE Only Helper
Exec=/usr/bin/kde-helper
NotShowIn=XFCE;
";
        assert!(parse_autostart_desktop(desktop_not, false, &xfce).is_none());
        assert!(parse_autostart_desktop(desktop_not, false, &gnome).is_some());
    }

    #[test]
    fn test_disk_partition_exact_match_and_lvm_luks_slaves_system_disk() {
        use crate::telemetry::{discover_disks_at, is_partition_of};

        // Prefix collision guards
        assert!(is_partition_of("nvme0n1", "nvme0n1"));
        assert!(is_partition_of("nvme0n1p1", "nvme0n1"));
        assert!(!is_partition_of("nvme0n10", "nvme0n1"));
        assert!(!is_partition_of("nvme0n10p1", "nvme0n1"));
        assert!(is_partition_of("sda1", "sda"));
        assert!(!is_partition_of("sdaa", "sda"));
        assert!(!is_partition_of("sdaa1", "sda"));

        // LVM/LUKS `/` mounted on `/dev/dm-0` -> slaves `dm-1` -> slaves `nvme0n1p2` -> marks `nvme0n1` as System disk!
        let root = mk_tmp_dir("disk-luks");
        fs::create_dir_all(root.join("proc")).unwrap();
        fs::write(root.join("proc/mounts"), "/dev/dm-0 / ext4 rw 0 0\n").unwrap();
        fs::create_dir_all(root.join("sys/block/dm-0/slaves")).unwrap();
        fs::create_dir_all(root.join("sys/block/dm-0/slaves/dm-1")).unwrap();
        fs::create_dir_all(root.join("sys/block/dm-1/slaves/nvme0n1p2")).unwrap();
        fs::create_dir_all(root.join("sys/block/nvme0n1/device")).unwrap();
        fs::write(root.join("sys/block/nvme0n1/size"), "1000000000\n").unwrap();
        fs::write(root.join("sys/block/nvme0n1/device/model"), "NVMe Root\n").unwrap();
        fs::create_dir_all(root.join("sys/block/nvme0n10/device")).unwrap();
        fs::write(root.join("sys/block/nvme0n10/size"), "1000000000\n").unwrap();
        fs::write(root.join("sys/block/nvme0n10/device/model"), "NVMe Data\n").unwrap();

        let disks = discover_disks_at(&root);
        assert_eq!(disks.len(), 2);
        assert_eq!(disks[0].dev, "nvme0n1");
        assert!(disks[0].is_system, "backing NVMe of dm-0/dm-1 must be System disk");
        assert_eq!(disks[1].dev, "nvme0n10");
        assert!(!disks[1].is_system, "nvme0n10 must NOT collide with nvme0n1");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_group_gpu_engine_picks_highest_gpu_pct_child_and_p2_cleanups() {
        use crate::telemetry::{pick_group_gpu_engine, read_cpu_meta_at, ProcEntry};

        let mk = |pid: u32, pct: f32, eng: &str| ProcEntry {
            pid,
            ppid: 1,
            name: "p".into(),
            group_key: "p".into(),
            icon_key: String::new(),
            cgroup_unit: String::new(),
            cmdline: String::new(),
            exe_path: String::new(),
            uid: 1000,
            user: "u".into(),
            status: "Running".into(),
            is_app: false,
            is_kthread: false,
            cpu_pct: 0.0,
            mem_kb: 0,
            rss_anon_kb: 0,
            rss_shmem_kb: 0,
            rss_kb: 0,
            vsize_kb: 0,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: pct,
            gpu_engine: eng.into(),
            power_score: 0.0,
            power_trend_score: 0.0,
            threads: 1,
            nice: 0,
            start_ticks: 0,
            cpu_ticks: 0,
            priority: "Normal".into(),
        };
        let eng = pick_group_gpu_engine(&[
            mk(1, 0.0, "GPU 0 - 3D"),
            mk(2, 48.0, "GPU 0 - Video Encode"),
            mk(3, 12.0, "GPU 0 - Video Decode"),
        ]);
        assert_eq!(eng, "GPU 0 - Video Encode");

        // P2 cleanup: virtualization uses word boundary (no false match on `svm_lock`),
        // missing freq/L1 returns 0.0 and "—" instead of fabricated 3.5 GHz / cores*64KB
        let root = mk_tmp_dir("cpu-p2");
        fs::create_dir_all(root.join("proc")).unwrap();
        fs::write(
            root.join("proc/cpuinfo"),
            "processor\t: 0\nmodel name\t: Test CPU\nflags\t\t: fpu svm_lock vmx_fake sse2\n",
        )
        .unwrap();
        let meta = read_cpu_meta_at(&root);
        assert_eq!(meta.virtualization, "Not capable");
        assert_eq!(meta.base_ghz, 0.0);
        assert_eq!(meta.l1_cache, "—");
        let _ = fs::remove_dir_all(&root);
    }
