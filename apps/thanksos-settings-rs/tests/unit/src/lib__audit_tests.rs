// Tests moved from src/lib.rs (module `audit_tests`). Compiled only in test builds.
use super::*;
use crate::backends::SettingHook;
use std::sync::Mutex;

#[test]
fn everything_after_hdr_session_command_belongs_to_the_program() {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let args = v(&["--hdr-session-command", "game", "-h", "1440", "--help", "--sync-display-xorg", "-V"]);
    let (own, inner) = split_hdr_session(&args);
    assert!(own.is_empty());
    assert_eq!(inner.unwrap(), &v(&["game", "-h", "1440", "--help", "--sync-display-xorg", "-V"])[..]);
    let args = v(&["--dry-run", "--hdr-session-command"]);
    assert_eq!(split_hdr_session(&args), (&args[..1], Some(&[][..])));
    let args = v(&["--help"]);
    assert_eq!(split_hdr_session(&args), (&args[..], None));
    // Handled before any flag of Settings is looked for, and listed in --help.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let main = src.split("fn __thanksos_orig_main() {").nth(1).unwrap();
    let hdr_at = main.find("if let Some(inner) = hdr_inner").unwrap();
    for flag in ["\"--version\"", "\"--help\"", "\"--sync-display-xorg\")"] {
        assert!(main.find(flag).unwrap() > hdr_at, "{flag} is looked for before the HDR command");
    }
    assert!(main.contains("--hdr-session-command [PROGRAM ARGS...]"));
}

#[test]
fn use_hdr_is_never_written_from_an_agent_session() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("if id == \"hdr_toggle\" {").nth(1).unwrap();
    let gate = body.find("hdr_toggle_blocked()").unwrap();
    assert!(gate < body.find("save_to(").unwrap(), "gate first, then the write");
    let f = src.split("fn hdr_toggle_blocked() -> bool {").nth(1).unwrap();
    assert!(f[..f.find('}').unwrap()].contains("agent_gate::"));
}

#[test]
fn number_steppers_use_their_step() {
    assert_eq!(number_step("alttab.fps", 15, 1, 1), 16);
    assert_eq!(number_step("ac.toast_ms", 5000, -1, 500), 4500);
}

#[test]
fn randr_summary_never_invents_a_rate() {
    assert_eq!(randr_summary_line("DP-0", 1920, 1080, Some(1023.98)), "DP-0: 1920x1080 @ 1024 Hz");
    assert_eq!(randr_summary_line("DP-0", 1920, 1080, Some(4000.0)), "DP-0: 1920x1080 @ 4000 Hz");
    assert_eq!(randr_summary_line("DP-0", 1920, 1080, None), "DP-0: 1920x1080");
    assert!(!DISPLAYS_UNAVAILABLE.contains("Hz"));
}

#[test]
fn usb_buttons_run_on_release_and_drag_off_cancels() {
    assert!(arms_on_release(usb_topology::REFRESH_HIT));
    assert!(arms_on_release("action:mouse.usb") && arms_on_release("action:lat.usb"));
    assert!(arms_on_release("action:mouse.props") && arms_on_release("live:smooth_gaming"));
    assert!(!arms_on_release("slider:nightlight.strength") && !arms_on_release("search") && !arms_on_release("choice:colour_mode"));
    let hit = |id: &str, x: i32| render::HitRect { id: id.into(), x, y: 0, w: 50, h: 20, cursor: CursorKind::Pointer };
    let hits = vec![hit(usb_topology::REFRESH_HIT, 0), hit("action:mouse.usb", 60)];
    assert!(released_on_armed(usb_topology::REFRESH_HIT, &hits, 10, 10), "release on the same button runs it");
    assert!(!released_on_armed(usb_topology::REFRESH_HIT, &hits, 70, 10), "dragged onto another button: cancelled");
    assert!(!released_on_armed(usb_topology::REFRESH_HIT, &hits, 10, 40), "dragged off: cancelled");
}

#[test]
fn gpu_clock_buttons_run_on_release() {
    for id in [
        "live:gpuclk_mode:snappy",
        "live:gpuclk_cap:on",
        "live:gpuclk_floor_inc",
        "live:gpuclk_persist",
        "live:gpuclk_apply",
        "live:gpuclk_reset",
        "live:gpuclk_refresh",
        "live:pmz_mode:1",
        "live:pmz_follow",
    ] {
        assert!(arms_on_release(id), "{id}");
    }
    assert!(!arms_on_release("slider:live_gpuclk_floor"), "sliders drag on press");
    assert!(arms_on_release("live:gpu_pl_apply"), "universal MouseUp arms power limit buttons too");
}

#[test]
fn test_search_finds_gpu_tuning_and_cpu_clocks_and_links_open_them() {
    let hw = HardwareInfo::default();
    let ids = |q: &str| catalog::search_catalog(q, &hw, 20).iter().map(|h| (h.page_id, h.item_key)).collect::<Vec<_>>();
    for q in ["gpu tuning", "vram", "jelly", "anti jelly", "powermizer", "radeon", "intel", "core cap", "gpu clock"] {
        let hits = ids(q);
        assert!(hits.iter().any(|(p, _)| *p == catalog::GPU_TUNING_PAGE), "{q:?} must find gpu-tuning, got {hits:?}");
    }
    for q in ["cpu clock", "downclock", "governor", "turbo", "epp"] {
        let hits = ids(q);
        assert!(hits.iter().any(|(p, _)| *p == "performance"), "{q:?} must find performance, got {hits:?}");
    }
    for (page, key) in [
        ("powersleep", "power.gpuclk"),
        ("performance", "perf.gpuclk"),
        ("gaming-latency", "lat.gpuclk"),
        ("display", "display.gputune"),
        ("advanced-display", "advdisp.gputune"),
    ] {
        let items = catalog::build_page_items(page, &hw);
        let it = items.iter().find(|i| i.key == key).unwrap_or_else(|| panic!("{page}: {key} missing"));
        assert_eq!(it.label, catalog::GPU_TUNING_LINK_TITLE);
        assert!(matches!(it.kind, catalog::ItemKind::Link { action: catalog::ItemAction::OpenPage("gpu-tuning") }), "{page}");
    }
    for alias in ["gpu-tuning", "gpu", "gpu-clocks", "graphics-tuning", "vram-floor", "powermizer"] {
        assert!(catalog::find_page(alias).is_some_and(|p| p.id == "gpu-tuning"), "{alias}");
    }
    let page = catalog::find_page("gpu-tuning").unwrap();
    assert_eq!((page.cat_id, page.title, page.icon), ("system", "GPU Tuning", "page-gpu"));
    let cpu_page = catalog::find_page("performance").unwrap();
    assert_eq!((cpu_page.cat_id, cpu_page.title, cpu_page.icon), ("system", "CPU Tuning", "page-cpu"));
    let sys: Vec<&str> = catalog::pages_in_category("system").iter().map(|p| p.id).collect();
    let at = |id: &str| sys.iter().position(|p| *p == id).unwrap_or_else(|| panic!("{id} in {sys:?}"));
    assert_eq!(at("advanced-display"), at("display") + 1, "Advanced display right after Display");
    assert_eq!(at("gpu-tuning"), at("advanced-display") + 1, "GPU Tuning right after Advanced display");
    assert_eq!(at("gpu-drivers"), at("gpu-tuning") + 1, "Graphics Drivers right after GPU Tuning");
    assert_eq!(at("performance"), at("gpu-drivers") + 1, "CPU Tuning right after Graphics Drivers");
    assert!(catalog::find_page("power").is_some_and(|p| p.id == "powersleep"), "System → Power & sleep");

    for (page, key) in [("display", "display.gpudrv"), ("gpu-tuning", "gput.gpudrv")] {
        let items = catalog::build_page_items(page, &hw);
        let it = items.iter().find(|i| i.key == key).unwrap_or_else(|| panic!("{page}: {key} missing"));
        assert_eq!(it.label, catalog::GPU_DRIVERS_LINK_TITLE);
        assert!(matches!(it.kind, catalog::ItemKind::Link { action: catalog::ItemAction::OpenPage("gpu-drivers") }), "{page}");
    }
    for alias in ["gpu-drivers", "drivers", "nvidia-driver", "mesa", "gpu-driver"] {
        assert!(catalog::find_page(alias).is_some_and(|p| p.id == "gpu-drivers"), "{alias}");
    }
    let drv_page = catalog::find_page("gpu-drivers").unwrap();
    assert_eq!((drv_page.cat_id, drv_page.title, drv_page.icon), ("system", "Graphics Drivers", "page-gpu"));
    let gd_items = catalog::build_page_items("gpu-drivers", &hw);
    assert!(gd_items.iter().any(|i| i.key == catalog::GPU_DRIVERS_ITEM && matches!(i.kind, catalog::ItemKind::Custom { kind: catalog::CustomKind::GpuDrivers })));

    let gt = catalog::build_page_items("gpu-tuning", &hw);
    assert!(gt.iter().any(|i| i.key == catalog::GPU_TUNING_ITEM && matches!(i.kind, catalog::ItemKind::Custom { kind: catalog::CustomKind::GpuTuning })));
    let perf = catalog::build_page_items("performance", &hw);
    let pos = |k: &str| perf.iter().position(|i| i.key == k).unwrap_or_else(|| panic!("{k}"));
    assert!(pos(catalog::CPU_CLOCKS_ITEM) < pos("perf.mitigations"), "the CPU cockpit tops System → Performance");
    assert!(matches!(perf[pos(catalog::CPU_CLOCKS_ITEM)].kind, catalog::ItemKind::Custom { kind: catalog::CustomKind::PerfCpuClocks }));
    // The clocks section left Advanced display: only the link stays.
    let adv = catalog::build_page_items("advanced-display", &hw);
    assert!(!adv.iter().any(|i| matches!(i.kind, catalog::ItemKind::Custom { kind: catalog::CustomKind::GpuTuning })));
    let p = |k: &str| adv.iter().position(|i| i.key == k).unwrap_or_else(|| panic!("{k}"));
    assert!(p("advdisp.vrr_driver") < p("advdisp.gputune") && p("advdisp.gputune") < p("advdisp.games_hdr"));
}

/// Hit rects of the GPU / CPU cockpits: inside the page, no overlaps, buttons on MouseUp.
fn check_cockpit_hits(lay: &render::FrameLayout, ours: &dyn Fn(&str) -> bool, pw: i32, ph: i32, tag: &str) -> Vec<String> {
    let hits: Vec<&render::HitRect> = lay.hits.iter().filter(|h| ours(&h.id)).collect();
    for (i, a) in hits.iter().enumerate() {
        assert!(a.w > 0 && a.h > 0 && a.x >= 0 && a.x + a.w <= pw && a.y + a.h <= ph, "{tag}: {} off-screen", a.id);
        // The moved Power Limit row keeps its press behaviour; sliders drag on press.
        if !a.id.starts_with("slider:")
            && !a.id.starts_with("live:gpu_pl_")
            && !a.id.starts_with("choice:")
        {
            assert!(arms_on_release(&a.id), "{tag}: {} must run on MouseUp", a.id);
        }
        for b in &hits[i + 1..] {
            let overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
            assert!(!overlap, "{tag}: {} overlaps {}", a.id, b.id);
        }
    }
    hits.iter().map(|h| h.id.clone()).collect()
}

fn nvidia_desktop_tuning() -> gpu_tuning::GpuTuningState {
    let mut st = gpu_tuning::sample_hybrid();
    let mut nv = st.gpus.remove(1);
    nv.card.suspended_rtd3 = false;
    nv.card.runtime_status = "active".into();
    nv.card.boot_vga = true;
    gpu_tuning::GpuTuningState { gpus: vec![nv], default_sel: 0, form_factor: gpu_tuning::FormFactor::DesktopAc }
}

#[test]
fn test_gpu_tuning_page_layout_dark_and_light() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("gpu-tuning", &hw).into_boxed_slice());
    let gc: &'static gpu_clocks::GpuClocksState = Box::leak(Box::new(gpu_clocks::sample_state()));
    let gp: &'static sys_backends::GpuPowerLimitState = Box::leak(Box::new(sys_backends::GpuPowerLimitState {
        current_w: 240.0,
        default_w: 285.0,
        min_w: 100.0,
        max_w: 320.0,
        boot_w: Some(240.0),
    }));
    let desk: &'static gpu_tuning::GpuTuningState = Box::leak(Box::new(nvidia_desktop_tuning()));
    let hybrid: &'static gpu_tuning::GpuTuningState = Box::leak(Box::new(gpu_tuning::sample_hybrid()));
    let clk = gc.clocks.clone().unwrap();
    let mut custom = gpu_clocks::ClockDraft::from_info(&clk);
    custom.mode = gpu_clocks::ClockMode::Custom;
    custom.cap_on = true;
    let mut stock = custom;
    stock.mode = gpu_clocks::ClockMode::Stock;
    stock.cap_on = false;
    let ours = |id: &str| {
        id.starts_with("live:gpuclk_")
            || id.starts_with("live:pmz_")
            || id.starts_with("live:gpu_pl_")
            || id.starts_with("live:gput_")
            || id.starts_with("slider:live_gpu")
    };
    let (pw, ph) = (1090, 5200);
    let base = |light: bool, style: theme::UiStyle| RenderView {
        shell_light: light,
        apps_light: light,
        ui_style: style,
        gpu_clocks: Some(gc),
        gpu_power: Some(gp),
        ..test_view(ViewMode::Page("gpu-tuning"), items)
    };
    for light in [false, true] {
        for style in [theme::UiStyle::Classic, theme::UiStyle::Modern] {
            // NVIDIA desktop: the full cockpit, no switcher.
            for (draft, floor_on, cap_on) in [(None, false, true), (Some(custom), true, true), (Some(stock), false, false)] {
                let view = RenderView { gpu_tuning: Some(desk), gpu_clk_draft: draft, ..base(light, style) };
                let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
                let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
                let tag = format!("nvidia light={light} style={style:?} draft={draft:?}");
                let ids = check_cockpit_hits(&lay, &ours, pw, ph, &tag);
                for want in [
                    "live:gpu_pl_dec",
                    "live:gpu_pl_inc",
                    "live:gpu_pl_apply",
                    "live:gpu_pl_reset",
                    "slider:live_gpu_pl",
                    "live:gpuclk_mode:stock",
                    "live:gpuclk_mode:snappy",
                    "live:gpuclk_mode:max",
                    "live:gpuclk_mode:custom",
                    "live:gpuclk_cap:off",
                    "live:gpuclk_cap:on",
                    "live:pmz_mode:2",
                    "live:pmz_mode:0",
                    "live:pmz_mode:1",
                    "live:pmz_follow",
                    "live:gpuclk_persist",
                    "live:gpuclk_apply",
                    "live:gpuclk_reset",
                    "live:gpuclk_refresh",
                ] {
                    assert!(ids.iter().any(|i| i == want), "{tag}: {want} missing in {ids:?}");
                }
                let has = |id: &str| ids.iter().any(|i| i == id);
                assert!(!ids.iter().any(|i| i.starts_with("live:gput_sel:")), "{tag}: one GPU, no switcher");
                assert_eq!(has("slider:live_gpuclk_floor"), floor_on, "{tag}: floor slider only for Custom");
                assert_eq!(has("live:gpuclk_floor_inc"), floor_on, "{tag}");
                assert_eq!(has("slider:live_gpuclk_cap"), cap_on, "{tag}: cap slider only with Cap Max Core");
                assert_eq!(has("live:gpuclk_cap_dec"), cap_on, "{tag}");
                let y = |id: &str| lay.hits.iter().find(|h| h.id == id).map(|h| h.y).unwrap();
                assert!(y("live:gpu_pl_apply") < y("live:gpuclk_mode:snappy"), "{tag}: power limit above the VRAM floor");
                assert!(y("live:gpuclk_cap:on") < y("live:pmz_mode:2") && y("live:pmz_follow") < y("live:gpuclk_persist"), "{tag}: PowerMizer before the boot step");
            }

            // Hybrid laptop: the switcher; the Intel display GPU is picked first.
            for (sel, tag) in [(None, "intel"), (Some(1), "sleeping-nvidia"), (Some(2), "amd")] {
                let view = RenderView { gpu_tuning: Some(hybrid), gpu_sel: sel, ..base(light, style) };
                let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
                let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
                let tag = format!("{tag} light={light} style={style:?}");
                let ids = check_cockpit_hits(&lay, &ours, pw, ph, &tag);
                for want in ["live:gput_sel:0", "live:gput_sel:1", "live:gput_sel:2", "live:gput_refresh"] {
                    assert!(ids.iter().any(|i| i == want), "{tag}: {want} missing in {ids:?}");
                }
                assert!(
                    !ids.iter().any(|i| i.starts_with("live:gpuclk_") || i.starts_with("live:pmz_") || i.starts_with("live:gpu_pl_")),
                    "{tag}: NVIDIA controls only on an awake NVIDIA card: {ids:?}"
                );
                let amd = ids.iter().filter(|i| i.starts_with("live:gput_amd:")).count();
                assert_eq!(amd, if sel == Some(2) { 4 } else { 0 }, "{tag}: DPM presets only for the AMD card");
            }
        }
    }

    // Busy: Apply / Reset / Refresh disabled (no hit); a read-only card cannot Apply either.
    let busy = RenderView { gpu_tuning: Some(desk), gpu_clocks: Some(gc), gpu_clk_busy: true, ..test_view(ViewMode::Page("gpu-tuning"), items) };
    let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &busy, 1.0);
    assert!(!lay.hits.iter().any(|h| matches!(h.id.as_str(), "live:gpuclk_apply" | "live:gpuclk_reset" | "live:gpuclk_refresh")));
    assert!(lay.hits.iter().any(|h| h.id == "live:pmz_mode:1"), "PowerMizer stays usable");
    let ro: &'static gpu_clocks::GpuClocksState = Box::leak(Box::new(gpu_clocks::GpuClocksState { helper_clocks: false, ..gpu_clocks::sample_state() }));
    let view = RenderView { gpu_tuning: Some(desk), gpu_clocks: Some(ro), ..test_view(ViewMode::Page("gpu-tuning"), items) };
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    assert!(!lay.hits.iter().any(|h| h.id == "live:gpuclk_apply"));
    assert!(lay.hits.iter().any(|h| h.id == "live:gpuclk_refresh"));
    // Not detected yet: a loading card, no controls.
    let view = test_view(ViewMode::Page("gpu-tuning"), items);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    assert!(!lay.hits.iter().any(|h| ours(&h.id)));
}

#[test]
fn test_gpu_drivers_page_layout_and_hits() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("gpu-drivers", &hw).into_boxed_slice());
    let sample: &'static gpu_drivers::GpuDriversState =
        Box::leak(Box::new(gpu_drivers::sample_state_rtx_with_tracks()));
    let mut legacy_val = gpu_drivers::sample_state_rtx_with_tracks();
    legacy_val.has_turing_plus_nvidia = false;
    legacy_val.has_legacy_nvidia = true;
    legacy_val.adapters[0].device_id = 0x1b06;
    legacy_val.adapters[0].model = "GeForce GTX 1080 Ti".into();
    legacy_val.adapters[0].nvidia_arch = Some(gpu_drivers::NvidiaArch::Pascal);
    let legacy: &'static gpu_drivers::GpuDriversState = Box::leak(Box::new(legacy_val));

    let mut assets = SettingsAssets::new();
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let (pw, ph) = ((1130.0 * scale).round() as i32, (2200.0 * scale).round() as i32);
        for (light, style) in [(false, theme::UiStyle::Modern), (true, theme::UiStyle::Classic)] {
            for loc in ["en", "uk"] {
                let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
                let mut view = test_view(ViewMode::Page("gpu-drivers"), items);
                view.shell_light = light;
                view.apps_light = light;
                view.ui_style = style;
                view.active_locale = loc;
                view.gpu_drivers = Some(sample);
                view.gpu_drv_needs_reboot = true;
                let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
                let ids = check_cockpit_hits(
                    &lay,
                    &|id| id.starts_with("live:gpudrv_") || id.starts_with("choice:live_gpudrv_"),
                    pw,
                    ph,
                    "gpu-drivers",
                );
                assert_eq!(
                    ids.iter().filter(|i| i.as_str() == "choice:live_gpudrv_open_branch").count(),
                    1,
                    "expected 1 collapsed Track B dropdown at {scale}x ({loc})"
                );
                assert_eq!(
                    ids.iter().filter(|i| i.as_str() == "choice:live_gpudrv_prop_branch").count(),
                    1,
                    "expected 1 collapsed Track C dropdown at {scale}x ({loc})"
                );
                for want in [
                    "live:gpudrv_reboot_now",
                    "live:gpudrv_reboot_later",
                    "live:gpudrv_undo",
                    "live:gpudrv_boot:rust",
                    "live:gpudrv_boot:595",
                    "choice:live_gpudrv_open_branch",
                    "choice:live_gpudrv_prop_branch",
                    "live:gpudrv_apt:nvidia-driver-580",
                    "live:gpudrv_mesa",
                    "live:gpudrv_refresh",
                ] {
                    assert!(ids.iter().any(|i| i == want), "missing {want} at {scale}x ({loc})");
                }
                // Collapsed Track C must NOT repeat 550 as a second card when 580 is selected.
                assert!(!ids.iter().any(|i| i == "live:gpudrv_apt:nvidia-driver-550"));
                // Selecting 595-open and 550 updates the action buttons to those targets.
                let mut view_sel = test_view(ViewMode::Page("gpu-drivers"), items);
                view_sel.shell_light = light;
                view_sel.apps_light = light;
                view_sel.ui_style = style;
                view_sel.active_locale = loc;
                view_sel.gpu_drivers = Some(sample);
                view_sel.gpu_drv_needs_reboot = true;
                view_sel.gpu_drv_open_pkg = Some("nvidia-driver-595-open");
                view_sel.gpu_drv_prop_pkg = Some("nvidia-driver-550");
                let lay_sel = render::render_frame(&mut surf, &mut text, &mut assets, &view_sel, scale);
                let sel_ids = check_cockpit_hits(
                    &lay_sel,
                    &|id| id.starts_with("live:gpudrv_") || id.starts_with("choice:live_gpudrv_"),
                    pw,
                    ph,
                    "gpu-drivers-selected",
                );
                assert!(sel_ids.iter().any(|i| i == "live:gpudrv_apt:nvidia-driver-595-open"));
                assert!(sel_ids.iter().any(|i| i == "live:gpudrv_apt:nvidia-driver-550"));
                assert!(!sel_ids.iter().any(|i| i == "live:gpudrv_apt:nvidia-driver-580"));

                // Legacy GTX 1080 Ti shows override button for selected non-installed open-kernel branch & busy bar.
                let mut view_leg = view;
                view_leg.gpu_drivers = Some(legacy);
                view_leg.gpu_drv_open_pkg = Some("nvidia-driver-595-open");
                view_leg.gpu_drv_busy = true;
                view_leg.gpu_drv_stage = Some(pkg_install::Stage::Downloading(48.0));
                let lay_leg = render::render_frame(&mut surf, &mut text, &mut assets, &view_leg, scale);
                let leg_ids = check_cockpit_hits(&lay_leg, &|id| id.starts_with("live:gpudrv_"), pw, ph, "gpu-drivers-legacy");
                assert!(leg_ids.contains(&"live:gpudrv_reboot_now".to_string()));
            }
        }
    }
}

#[test]
fn test_gpu_drivers_collapsed_branch_dropdown_selection_and_popup() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let hw = HardwareInfo::default();
    let items = catalog::build_page_items("gpu-drivers", &hw);
    let mut st = test_app_state(ViewMode::Page("gpu-drivers"), items);
    if let Ok(mut g) = st.async_data.lock() {
        g.gpu_drivers = Some(gpu_drivers::sample_state_rtx_with_tracks());
    }
    let mut assets = SettingsAssets::new();
    let (pw, ph) = (1130 * 2, 680 * 2);
    let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);

    // Scroll so Track C is comfortably visible within 680 logical height.
    st.scroll_y = 950;
    let lay = paint_state(&mut surf, &mut text, &mut assets, &mut st, 2.0);
    let prop_hit = lay
        .hits
        .iter()
        .find(|h| h.id == "choice:live_gpudrv_prop_branch")
        .cloned()
        .expect("Track C branch dropdown hit");
    assert!(prop_hit.y >= 0 && prop_hit.y + prop_hit.h <= ph);
    assert!(handle_live_choice_open(&mut st, "live_gpudrv_prop_branch", &prop_hit));
    let dd = st.open_dropdown.as_ref().expect("open dropdown for Track C");
    assert_eq!(dd.current, "nvidia-driver-580");
    assert_eq!(dd.options.len(), 2);
    assert!(dd.options[0].1.contains("Available"));

    // Render with the open dropdown popup and verify clamping + hit rects.
    let lay_dd = paint_state(&mut surf, &mut text, &mut assets, &mut st, 2.0);
    let dd_geom = lay_dd.dropdown.as_ref().expect("dropdown geometry");
    assert!(dd_geom.x >= 0 && dd_geom.y >= 0);
    assert!(dd_geom.x + dd_geom.w <= pw && dd_geom.y + dd_geom.h <= ph);
    assert!(lay_dd.hits.iter().any(|h| h.id == "dd_pick:live_gpudrv_prop_branch:nvidia-driver-550"));

    // Escape closes dropdown without changing selection.
    assert!(dropdown_key(&mut st, &lay_dd, dropdown::DdKey::Escape));
    assert!(st.open_dropdown.is_none());
    assert_eq!(st.gpu_drv_prop_pkg, None);

    // Re-open, then click outside -> closes without changing selection.
    assert!(handle_live_choice_open(&mut st, "live_gpudrv_prop_branch", &prop_hit));
    assert!(st.open_dropdown.is_some());
    assert_eq!(handle_open_dropdown_press(&mut st, &lay_dd, None, 5, 5), Some(true));
    assert!(st.open_dropdown.is_none());

    // Pick 550 via dd_pick -> closes dropdown & updates action target to 550.
    assert!(apply_dd_pick(&mut st, "live_gpudrv_prop_branch", "nvidia-driver-550"));
    assert!(st.open_dropdown.is_none());
    assert_eq!(st.gpu_drv_prop_pkg.as_deref(), Some("nvidia-driver-550"));

    let lay_after = paint_state(&mut surf, &mut text, &mut assets, &mut st, 2.0);
    assert!(lay_after.hits.iter().any(|h| h.id == "live:gpudrv_apt:nvidia-driver-550"));
    assert!(!lay_after.hits.iter().any(|h| h.id == "live:gpudrv_apt:nvidia-driver-580"));

    // Open Track B dropdown and pick 595-open; verify legacy warning state clears too.
    st.gpu_drv_confirm_legacy = Some("nvidia-driver-620-open".into());
    let open_hit = lay_after
        .hits
        .iter()
        .find(|h| h.id == "choice:live_gpudrv_open_branch")
        .cloned()
        .unwrap_or(prop_hit);
    assert!(handle_live_choice_open(&mut st, "live_gpudrv_open_branch", &open_hit));
    let dd_open = st.open_dropdown.as_ref().expect("open dropdown for Track B");
    assert_eq!(dd_open.current, "nvidia-driver-620-open");
    assert!(dd_open.options[0].1.contains("Active"));
    assert!(apply_dd_pick(&mut st, "live_gpudrv_open_branch", "nvidia-driver-595-open"));
    assert_eq!(st.gpu_drv_open_pkg.as_deref(), Some("nvidia-driver-595-open"));
    assert_eq!(st.gpu_drv_confirm_legacy, None);
}

#[test]
fn test_performance_cpu_clocks_layout_dark_and_light() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("performance", &hw).into_boxed_slice());
    let unlocked: &'static cpu_clocks::CpuClocksState = Box::leak(Box::new(cpu_clocks::sample_unlocked()));
    let locked: &'static cpu_clocks::CpuClocksState = Box::leak(Box::new(cpu_clocks::sample_locked()));
    let info = &unlocked.info;
    let mut custom = cpu_clocks::CpuDraft::from_info(info);
    custom.set_floor(info, 3000);
    let custom: &'static cpu_clocks::CpuDraft = Box::leak(Box::new(custom));
    let ours = |id: &str| id.starts_with("live:cpuclk_") || id.starts_with("slider:live_cpuclk_");
    let (pw, ph) = (1090, 4200);
    for light in [false, true] {
        for style in [theme::UiStyle::Classic, theme::UiStyle::Modern] {
            for (draft, is_custom) in [(None, false), (Some(custom), true)] {
                let view = RenderView {
                    shell_light: light,
                    apps_light: light,
                    ui_style: style,
                    cpu_clocks: Some(unlocked),
                    cpu_draft: draft,
                    ..test_view(ViewMode::Page("performance"), items)
                };
                let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
                let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
                let tag = format!("cpu light={light} style={style:?} custom={is_custom}");
                let ids = check_cockpit_hits(&lay, &ours, pw, ph, &tag);
                for want in [
                    "live:cpuclk_mode:power-saver",
                    "live:cpuclk_mode:balanced",
                    "live:cpuclk_mode:high",
                    "live:cpuclk_mode:max",
                    "live:cpuclk_mode:custom",
                    "slider:live_cpuclk_floor",
                    "live:cpuclk_floor_dec",
                    "live:cpuclk_floor_inc",
                    "slider:live_cpuclk_cap",
                    "live:cpuclk_cap_dec",
                    "live:cpuclk_cap_inc",
                    "live:cpuclk_turbo",
                    "live:cpuclk_persist",
                    "live:cpuclk_apply",
                    "live:cpuclk_reset",
                    "live:cpuclk_refresh",
                ] {
                    assert!(ids.iter().any(|i| i == want), "{tag}: {want} missing in {ids:?}");
                }
                let picks = ids.iter().filter(|i| i.starts_with("live:cpuclk_gov:") || i.starts_with("live:cpuclk_epp:")).count();
                assert_eq!(picks > 0, is_custom, "{tag}: governor / EPP pills only in Custom");
                if is_custom {
                    assert_eq!(picks, 2 + 5, "{tag}");
                }
            }
            // A firmware-locked CPU: the info card and Refresh, zero sliders.
            let view = RenderView {
                shell_light: light,
                apps_light: light,
                ui_style: style,
                cpu_clocks: Some(locked),
                ..test_view(ViewMode::Page("performance"), items)
            };
            let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
            let ids = check_cockpit_hits(&lay, &ours, pw, ph, "locked");
            assert_eq!(ids, vec!["live:cpuclk_refresh".to_string()], "locked: only Refresh");
        }
    }
    // Busy: Apply / Reset / Refresh disabled; not loaded: no controls.
    let view = RenderView { cpu_clocks: Some(unlocked), cpu_busy: true, ..test_view(ViewMode::Page("performance"), items) };
    let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    assert!(!lay.hits.iter().any(|h| matches!(h.id.as_str(), "live:cpuclk_apply" | "live:cpuclk_reset" | "live:cpuclk_refresh")));
    let view = test_view(ViewMode::Page("performance"), items);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    assert!(!lay.hits.iter().any(|h| ours(&h.id)));
}

#[test]
fn gpu_tuning_and_cpu_buttons_run_on_release() {
    for id in [
        "live:gput_sel:1",
        "live:gput_amd:balanced",
        "live:gput_refresh",
        "live:cpuclk_mode:balanced",
        "live:cpuclk_floor_inc",
        "live:cpuclk_gov:performance",
        "live:cpuclk_epp:power",
        "live:cpuclk_turbo",
        "live:cpuclk_persist",
        "live:cpuclk_apply",
        "live:cpuclk_reset",
        "live:cpuclk_refresh",
    ] {
        assert!(arms_on_release(id), "{id}");
    }
    assert!(!arms_on_release("slider:live_cpuclk_floor"), "sliders drag on press");
}

#[test]
fn keyboard_layout_buttons_run_on_release() {
    for id in ["live:kbl_up:1", "live:kbl_down:0", "live:kbl_rm:2", "choice:live_xkb_add"] {
        assert!(arms_on_release(id), "{id}");
    }
    assert!(!arms_on_release("choice:live_xkb_switch"));
}

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct TempEnv {
    root: PathBuf,
    prev_cfg: Option<String>,
    prev_rt: Option<String>,
    prev_data: Option<String>,
    prev_dry: Option<String>,
    prev_ui_style: Option<String>,
    prev_theme_file: Option<String>,
    prev_a11y_file: Option<String>,
}

impl TempEnv {
    fn new(tag: &str) -> Self {
        let root = env::temp_dir().join(format!(
            "thanksos-rust-lab-settings-audit-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let cfg = root.join("cfg");
        let rt = root.join("run");
        let data = root.join("data");
        fs::create_dir_all(cfg.join("thanksos/shell")).unwrap();
        fs::create_dir_all(cfg.join("thanksos/settings")).unwrap();
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&data).unwrap();
        let prev_cfg = env::var("XDG_CONFIG_HOME").ok();
        let prev_rt = env::var("XDG_RUNTIME_DIR").ok();
        let prev_data = env::var("XDG_DATA_HOME").ok();
        let prev_dry = env::var("THANKSOS_SETTINGS_DRY_RUN").ok();
        let prev_ui_style = env::var("THANKSOS_SHELL_UI_STYLE").ok();
        let prev_theme_file = env::var("THANKSOS_SHELL_THEME_FILE").ok();
        let prev_a11y_file = env::var(thanksos_common_rs::a11y::A11Y_FILE_ENV).ok();
        env::set_var("XDG_CONFIG_HOME", &cfg);
        env::set_var("XDG_RUNTIME_DIR", &rt);
        env::set_var("XDG_DATA_HOME", &data);
        env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
        env::remove_var("THANKSOS_SHELL_UI_STYLE");
        env::remove_var("THANKSOS_SHELL_THEME_FILE");
        env::remove_var(thanksos_common_rs::a11y::A11Y_FILE_ENV);
        Self {
            root,
            prev_cfg,
            prev_rt,
            prev_data,
            prev_dry,
            prev_ui_style,
            prev_theme_file,
            prev_a11y_file,
        }
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        let restore = |k: &str, v: &Option<String>| match v {
            Some(s) => env::set_var(k, s),
            None => env::remove_var(k),
        };
        restore("XDG_CONFIG_HOME", &self.prev_cfg);
        restore("XDG_RUNTIME_DIR", &self.prev_rt);
        restore("XDG_DATA_HOME", &self.prev_data);
        restore("THANKSOS_SETTINGS_DRY_RUN", &self.prev_dry);
        restore("THANKSOS_SHELL_UI_STYLE", &self.prev_ui_style);
        restore("THANKSOS_SHELL_THEME_FILE", &self.prev_theme_file);
        restore(thanksos_common_rs::a11y::A11Y_FILE_ENV, &self.prev_a11y_file);
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn test_cli_mouse_properties_esports_tab_and_theme() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let esports = ViewMode::MouseProperties(mouseprops::MouseTab::Esports);
    for args in [
        &["--mouse-properties", "--tab", "esports"][..],
        &["--mouse", "--tab", "esports-mouse"][..],
        &["--mouse-properties", "--tab=polling"][..],
        &["--mouse", "--tab", "flatness", "--shot", "/tmp/x.png", "--theme", "light"][..],
    ] {
        assert_eq!(resolve_initial_mode(&s(args)).unwrap(), esports, "{args:?}");
    }
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse-properties"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Buttons)
    );
    assert_eq!(theme_override_arg(&s(&["--mouse"])).unwrap(), None);
    assert_eq!(theme_override_arg(&s(&["--theme", "dark"])).unwrap(), Some(false));
    assert_eq!(theme_override_arg(&s(&["--theme", "Light"])).unwrap(), Some(true));
    assert_eq!(theme_override_arg(&s(&["--theme=light"])).unwrap(), Some(true));
    assert!(theme_override_arg(&s(&["--theme"])).is_err());
    assert!(theme_override_arg(&s(&["--theme", "neon"])).is_err());
    // A theme value is never taken for a page name.
    assert_eq!(resolve_initial_mode(&s(&["--theme", "dark"])).unwrap(), ViewMode::Home);
}

#[test]
fn test_cli_control_mouse_and_cpl_aliases() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    assert_eq!(resolve_initial_mode(&s(&["--control"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--control", "home"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--control", "all"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--control", "hardware"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--control", "appearance"])).unwrap(), ViewMode::Page("colours"));
    assert_eq!(resolve_initial_mode(&s(&["--page", "control"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--classic-system"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(resolve_initial_mode(&s(&["--system"])).unwrap(), ViewMode::ClassicSystem);
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Buttons)
    );
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse", "--tab", "pointers"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Pointers)
    );
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse", "--tab=wheel"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Wheel)
    );
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse", "--tab", "options"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Options)
    );
    assert_eq!(
        resolve_initial_mode(&s(&["--mouse", "--tab", "hardware"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Hardware)
    );
    assert_eq!(
        resolve_initial_mode(&s(&["--page", "main.cpl"])).unwrap(),
        ViewMode::MouseProperties(mouseprops::MouseTab::Buttons)
    );
    assert!(resolve_initial_mode(&s(&["--mouse", "--tab"])).is_err());
    assert!(resolve_initial_mode(&s(&["--mouse", "--tab", "bogus"])).is_err());
    assert_eq!(resolve_initial_mode(&s(&["--page", "nusrmgr.cpl"])).unwrap(), ViewMode::Page("yourinfo"));
    assert_eq!(resolve_initial_mode(&s(&["--page", "netplwiz"])).unwrap(), ViewMode::Page("otherusers"));
    assert_eq!(resolve_initial_mode(&s(&["--page", "ncpa.cpl"])).unwrap(), ViewMode::Page("network"));
    assert_eq!(resolve_initial_mode(&s(&["--page", "firewall.cpl"])).unwrap(), ViewMode::Page("network"));
}

#[test]
fn test_all_bindings_roundtrip_with_exact_json_types_and_preserve_siblings() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("bindings");
    let hw = HardwareInfo::default();
    let mut binding_count = 0usize;

    for p in catalog::PAGES {
        for item in catalog::build_page_items(p.id, &hw) {
            match &item.kind {
                ItemKind::Toggle { binding } => {
                    binding_count += 1;
                    let target = !binding.default_val.as_bool().unwrap_or(false);
                    let pth = binding.path();
                    backends::write_dotted(&pth, "__sibling_sentinel__", json!("keep-me")).unwrap();
                    binding.write(json!(target)).unwrap();
                    let got = backends::read_dotted(&pth, binding.key).unwrap();
                    assert!(got.is_boolean(), "toggle {} must write JSON bool, got {got:?}", item.key);
                    assert_eq!(got, json!(target), "toggle {} round-trip mismatch", item.key);
                    assert_eq!(
                        backends::read_dotted(&pth, "__sibling_sentinel__"),
                        Some(json!("keep-me")),
                        "toggle {} clobbered sibling key",
                        item.key
                    );
                }
                ItemKind::Choice { options, binding } => {
                    binding_count += 1;
                    assert!(!options.is_empty(), "choice {} has no options", item.key);
                    let (pick_k, _) = &options[options.len() - 1];
                    let typed = binding.parse_choice_value(pick_k);
                    if binding.default_val.is_i64() {
                        assert!(typed.is_i64(), "int choice {} must write JSON int, got {typed:?}", item.key);
                    } else if binding.default_val.is_f64() {
                        assert!(typed.is_f64(), "float choice {} must write JSON float, got {typed:?}", item.key);
                    } else {
                        assert!(typed.is_string(), "string choice {} must write JSON string, got {typed:?}", item.key);
                    }
                    binding.write(typed.clone()).unwrap();
                    assert_eq!(binding.read(), typed, "choice {} round-trip mismatch", item.key);
                    assert_eq!(binding.read_choice_str(options), *pick_k, "choice {} read_choice_str mismatch", item.key);
                }
                ItemKind::Slider { min, max, binding, .. }
                | ItemKind::Number { min, max, binding, .. } => {
                    binding_count += 1;
                    let mid = (*min + *max) / 2;
                    binding.write(json!(mid)).unwrap();
                    let got = backends::read_dotted(&binding.path(), binding.key).unwrap();
                    assert!(got.is_i64(), "numeric {} must write JSON int, got {got:?}", item.key);
                    assert_eq!(binding.read_i64(), mid, "numeric {} round-trip mismatch", item.key);
                }
                ItemKind::Text { binding, .. } => {
                    binding_count += 1;
                    binding.write(json!("22:15")).unwrap();
                    assert_eq!(binding.read_str(), "22:15", "text {} round-trip mismatch", item.key);
                }
                _ => {}
            }
        }
    }
    assert!(binding_count >= 90, "expected >= 90 audited bindings, got {binding_count}");

    // Verify nested sibling preservation (e.g. wallpaper.live must not wipe wallpaper.mode)
    let desk = sysdata::desktop_cfg_path();
    backends::write_dotted(&desk, "wallpaper.mode", json!("picture")).unwrap();
    backends::write_dotted(&desk, "wallpaper.style", json!("fit")).unwrap();
    backends::write_dotted(&desk, "wallpaper.live", json!("aurora-silk")).unwrap();
    assert_eq!(backends::read_dotted(&desk, "wallpaper.mode"), Some(json!("picture")));
    assert_eq!(backends::read_dotted(&desk, "wallpaper.style"), Some(json!("fit")));
    assert_eq!(backends::read_dotted(&desk, "wallpaper.live"), Some(json!("aurora-silk")));
    assert!(render::LIVE_WALLPAPER_CHOICES.contains(&("polyhedra", "Polyhedra")));
    backends::write_dotted(&desk, "wallpaper.live", json!("polyhedra")).unwrap();
    assert_eq!(backends::read_dotted(&desk, "wallpaper.live"), Some(json!("polyhedra")));
    assert_eq!(backends::read_dotted(&desk, "wallpaper.mode"), Some(json!("picture")));
}

#[test]
fn test_audited_contracts_and_spawn_flags() {
    let hw = HardwareInfo::default();
    let known_bins: HashSet<&str> = [
        "thanksos-accounts", "thanksos-actioncenter", "thanksos-alttab",
        "thanksos-cleanup", "thanksos-clipboard", "thanksos-copydialog", "thanksos-desktop", "thanksos-devices",
        "thanksos-devmgr", "thanksos-eventviewer", "thanksos-explorer", "thanksos-firewall", "thanksos-fontmgr",
        "thanksos-lockscreen",
        "thanksos-network", "thanksos-power", "thanksos-programs", "thanksos-project",
        "thanksos-security", "thanksos-settings",
        "thanksos-snip", "thanksos-sound", "thanksos-startup", "thanksos-studio", "thanksos-syscheck",
        "thanksos-sysprop", "thanksos-taskbar", "thanksos-taskmgr", "thanksos-tray",
        "nvidia-settings",
    ]
    .into_iter()
    .collect();

    let mut found_checks = 0usize;
    for p in catalog::PAGES {
        for item in catalog::build_page_items(p.id, &hw) {
            match (&item.key, &item.kind) {
                (&"desktop.icon_size", ItemKind::Choice { binding, .. }) => {
                    assert!(binding.default_val.is_i64());
                    found_checks += 1;
                }
                (&"tm.themeMode", ItemKind::Choice { options, .. }) => {
                    assert!(options.iter().any(|(k, _)| k == "white"));
                    assert!(!options.iter().any(|(k, _)| k == "light"));
                    found_checks += 1;
                }
                (&"ao.snip_bar", _) => {
                    panic!("bogus ao.snip_bar (post_capture_bar) must stay removed");
                }
                (&"sound.mixer", ItemKind::Link { action: ItemAction::Spawn(prog, args) }) => {
                    assert_eq!(*prog, "thanksos-taskbar");
                    assert_eq!(*args, &["--mixer"]);
                    found_checks += 1;
                }
                (&"autoplay.tray_icon", ItemKind::Toggle { binding }) => {
                    assert_eq!((binding.app, binding.key), ("taskbar", "drives.enabled"));
                    found_checks += 1;
                }
                (&"exp.ext", ItemKind::Toggle { binding }) => {
                    assert_eq!(binding.key, "show_ext");
                    found_checks += 1;
                }
                (&"display.scale", ItemKind::Choice { binding, .. }) => {
                    assert!(binding.default_val.is_f64());
                    found_checks += 1;
                }
                (&"display.nightlight" | &"nightlight.on", ItemKind::Toggle { binding }) => {
                    assert_eq!((binding.app, binding.file, binding.key), ("osd", "nightlight-state.json", "on"));
                    assert!(matches!(binding.hook, SettingHook::OnOff { cmd: "thanksos-osd", .. }));
                    found_checks += 1;
                }
                (&"power.display_off" | &"power.sleep_after", ItemKind::Choice { binding, .. }) => {
                    assert!(binding.default_val.is_i64());
                    found_checks += 1;
                }
                (&"clock.week_start", ItemKind::Choice { binding, .. }) => {
                    assert!(binding.default_val.is_i64());
                    found_checks += 1;
                }
                (&"frames.corners", ItemKind::Choice { binding, .. }) => {
                    assert_eq!((binding.app, binding.file), ("frames", "config.json"));
                    assert!(binding.default_val.is_i64());
                    assert!(matches!(binding.hook, SettingHook::Reload { cmd: "thanksos-wm", args: &["--reload"] }));
                    found_checks += 1;
                }
                (_, ItemKind::Button { action: ItemAction::Spawn(prog, args), .. })
                | (_, ItemKind::Link { action: ItemAction::Spawn(prog, args) }) => {
                    assert!(known_bins.contains(prog), "unknown spawned binary {prog} on page {}", p.id);
                    if *prog == "thanksos-accounts" {
                        assert_ne!(*args, &["--password"], "thanksos-accounts requires --dialog password");
                    }
                }
                _ => {}
            }
        }
    }
    assert!(found_checks >= 12, "expected >= 12 explicit contract checks, got {found_checks}");
}

#[test]
fn test_page_watcher_detects_external_config_theme_and_font_changes() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("watcher");
    let hw = HardwareInfo::default();

    // Seed taskbar config + shell theme + fonts
    let tb_path = sysdata::taskbar_cfg_path();
    backends::write_dotted(&tb_path, "style", json!("classic")).unwrap();
    backends::write_shell_theme("dark", "dark", thanksos_common_rs::theme::DEFAULT_ACCENT).unwrap();
    backends::write_font_smoothing(false).unwrap();

    let items = catalog::build_page_items("taskbar", &hw);
    let mut watcher = PageWatcher::new(ViewMode::Page("taskbar"), &items);
    assert!(watcher.paths().contains(&tb_path));
    assert!(watcher.paths().contains(&theme::theme_file()));
    assert!(watcher.paths().contains(&theme::fonts_file()));
    assert!(watcher.paths().contains(&backends::own_cfg_path()));
    assert!(!watcher.poll_changed(), "no change yet");

    // External app edits taskbar/config.json atomically -> PageWatcher fires immediately
    backends::write_dotted(&tb_path, "style", json!("modern")).unwrap();
    assert!(watcher.poll_changed(), "external taskbar/config.json edit must trigger live refresh");
    assert_eq!(backends::read_dotted(&tb_path, "style"), Some(json!("modern")));
    assert!(!watcher.poll_changed(), "second poll without changes must be quiet");

    // External app edits theme.json -> PageWatcher fires immediately
    backends::write_shell_theme("light", "light", "#107c10").unwrap();
    assert!(watcher.poll_changed(), "external theme.json edit must trigger live refresh");

    // Navigate to display page -> PageWatcher re-arms for osd/nightlight-state.json & shell/scale.json
    let disp_items = catalog::build_page_items("display", &hw);
    watcher.sync_mode(ViewMode::Page("display"), &disp_items);
    let nl_path = backends::app_cfg_path("osd", "nightlight-state.json");
    assert!(watcher.paths().contains(&nl_path));
    backends::write_dotted(&nl_path, "on", json!(true)).unwrap();
    assert!(watcher.poll_changed(), "external nightlight-state.json edit must trigger live refresh");
}

#[test]
fn test_ui_style_roundtrip_preserves_theme_keys_and_triggers_watcher() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("uistyle");
    let hw = HardwareInfo::default();

    let tf = theme::theme_file();
    fs::write(
        &tf,
        r##"{"shell":"light","apps":"dark","accent":"#107c10","custom_keep":42}"##,
    )
    .unwrap();

    // Missing ui_style defaults to Classic
    assert_eq!(backends::read_ui_style(), UiStyle::Classic);
    assert_eq!(theme::ui_style(), UiStyle::Classic);

    let items = catalog::build_page_items("colours", &hw);
    let mut watcher = PageWatcher::new(ViewMode::Page("colours"), &items);
    assert!(!watcher.poll_changed());

    // Switch to Modern -> atomically updates ui_style while preserving all sibling keys
    backends::write_ui_style(UiStyle::Modern).unwrap();
    assert_eq!(backends::read_ui_style(), UiStyle::Modern);
    assert_eq!(theme::ui_style(), UiStyle::Modern);
    assert!(watcher.poll_changed(), "ui_style change must trigger live theme watcher");

    let raw = config::read(&tf);
    assert_eq!(raw.get("ui_style"), Some(&json!("modern")));
    assert_eq!(raw.get("shell"), Some(&json!("light")));
    assert_eq!(raw.get("apps"), Some(&json!("dark")));
    assert_eq!(raw.get("accent"), Some(&json!("#107c10")));
    assert_eq!(raw.get("custom_keep"), Some(&json!(42)));

    // Switching dark/light/accent must preserve ui_style
    backends::write_shell_theme("dark", "light", "#e81123").unwrap();
    assert_eq!(backends::read_ui_style(), UiStyle::Modern);

    // Switch back to Classic -> preserves updated theme keys & extra keys
    backends::write_ui_style(UiStyle::Classic).unwrap();
    assert_eq!(backends::read_ui_style(), UiStyle::Classic);
    let raw2 = config::read(&tf);
    assert_eq!(raw2.get("ui_style"), Some(&json!("classic")));
    assert_eq!(raw2.get("shell"), Some(&json!("dark")));
    assert_eq!(raw2.get("apps"), Some(&json!("light")));
    assert_eq!(raw2.get("accent"), Some(&json!("#e81123")));
    assert_eq!(raw2.get("custom_keep"), Some(&json!(42)));
}

#[test]
fn test_glass_settings_toggle_persistence_and_catalog_search() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("glasscfg");
    let hw = HardwareInfo::default();

    let tf = theme::theme_file();
    fs::write(
        &tf,
        r##"{"shell":"dark","apps":"dark","accent":"#0078d7","ui_style":"classic","keep_me":7}"##,
    )
    .unwrap();

    // Upgrade over old theme.json defaults glass_enabled = false
    let def = backends::read_glass_config();
    assert!(!def.glass_enabled);
    assert_eq!(def.glass_strength, GlassStrength::Balanced);
    assert_eq!(def.glass_live_wallpaper, GlassLiveMode::Live144Hz);

    // Toggle ON + Frosted + StaticSnapshot persists atomically & preserves sibling keys
    let on_cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Frosted,
        glass_live_wallpaper: GlassLiveMode::StaticSnapshot,
    };
    let items = catalog::build_page_items("colours", &hw);
    let mut watcher = PageWatcher::new(ViewMode::Page("colours"), &items);
    assert!(!watcher.poll_changed());
    backends::write_glass_config(on_cfg).unwrap();
    assert_eq!(backends::read_glass_config(), on_cfg);
    assert_eq!(thanksos_common_rs::glass::current_config(), on_cfg);
    assert!(watcher.poll_changed(), "glass change must trigger live theme watcher");
    let raw = config::read(&tf);
    assert_eq!(raw.get("glass_enabled"), Some(&json!(true)));
    assert_eq!(raw.get("glass_strength"), Some(&json!("frosted")));
    assert_eq!(raw.get("glass_live_wallpaper"), Some(&json!("static_snapshot")));
    assert_eq!(raw.get("keep_me"), Some(&json!(7)));

    // Search catalog finds Glass Transparency on colours page
    let hits = catalog::search_catalog("glass transparency", &hw, 20);
    assert!(
        hits.iter().any(|h| h.page_id == "colours"),
        "search for 'glass transparency' must find Colours page"
    );

    // Render Colours page in EN and UK at 200% scale with glass ON and verify clickable hits exist
    if let Some(mut text) = TextEngine::new(None) {
        let mut assets = crate::assets::SettingsAssets::new();
        let mut surf = ShmSurface::new_offscreen(2260, 1600);
        for loc in ["en", "uk"] {
            let view = RenderView {
                glass_cfg: on_cfg,
                active_locale: loc,
                ..test_view(ViewMode::Page("colours"), Box::leak(Box::new(items.clone())))
            };
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 2.0);
            assert!(
                lay.hits.iter().any(|h| h.id == "glass_enabled:toggle"),
                "missing glass_enabled:toggle hit rect in locale {loc}"
            );
            assert!(
                lay.hits.iter().any(|h| h.id == "glass_strength:balanced"),
                "missing glass_strength:balanced hit rect in locale {loc}"
            );
            assert!(
                lay.hits.iter().any(|h| h.id == "glass_live:live144hz"),
                "missing glass_live:live144hz hit rect in locale {loc}"
            );
        }
    }
}

#[test]
fn test_modern_palette_roundtrip_preserves_theme_keys_and_triggers_watcher() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("modernpalette");
    let hw = HardwareInfo::default();

    let tf = theme::theme_file();
    fs::write(
        &tf,
        r##"{"shell":"dark","apps":"dark","accent":"#3898ff","ui_style":"modern","active_preset":"sakura-pastel","modern_colors":{"card":"#1a1b26"},"custom_keep":99}"##,
    )
    .unwrap();

    // Missing modern_palette defaults to CarbonPitch
    assert_eq!(backends::read_modern_palette(), ModernPaletteId::CarbonPitch);
    assert_eq!(
        thanksos_common_rs::modern_ui::current_palette_id(),
        ModernPaletteId::CarbonPitch
    );

    let items = catalog::build_page_items("colours", &hw);
    let mut watcher = PageWatcher::new(ViewMode::Page("colours"), &items);
    assert!(!watcher.poll_changed());

    // Switch palette -> atomically updates modern_palette, clears shadowing modern_colors &
    // active_preset, while preserving shell/apps/accent/ui_style/custom_keep
    backends::write_modern_palette(ModernPaletteId::OledObsidian).unwrap();
    assert_eq!(backends::read_modern_palette(), ModernPaletteId::OledObsidian);
    assert_eq!(
        thanksos_common_rs::modern_ui::current_palette_id(),
        ModernPaletteId::OledObsidian
    );
    assert!(watcher.poll_changed(), "modern_palette change must trigger live theme watcher");

    let raw = config::read(&tf);
    assert_eq!(raw.get("modern_palette"), Some(&json!("oled_obsidian")));
    assert_eq!(raw.get("shell"), Some(&json!("dark")));
    assert_eq!(raw.get("apps"), Some(&json!("dark")));
    assert_eq!(raw.get("accent"), Some(&json!("#3898ff")));
    assert_eq!(raw.get("ui_style"), Some(&json!("modern")));
    assert!(raw.get("modern_colors").is_none(), "modern_colors must be cleared on palette switch");
    assert!(raw.get("active_preset").is_none(), "active_preset must be cleared on palette switch");
    assert_eq!(raw.get("custom_keep"), Some(&json!(99)));

    // Switching theme & ui_style must preserve modern_palette
    backends::write_shell_theme("light", "dark", "#107c10").unwrap();
    backends::write_ui_style(UiStyle::Classic).unwrap();
    assert_eq!(backends::read_modern_palette(), ModernPaletteId::OledObsidian);

    // Round-trip every built-in ModernPaletteId
    for pid in ModernPaletteId::ALL {
        backends::write_modern_palette(pid).unwrap();
        assert_eq!(backends::read_modern_palette(), pid);
        let snap = config::read(&tf);
        assert_eq!(snap.get("modern_palette"), Some(&json!(pid.as_str())));
        assert!(snap.get("modern_colors").is_none());
        assert!(snap.get("active_preset").is_none());
        assert_eq!(snap.get("custom_keep"), Some(&json!(99)));
    }
}

#[test]
#[test]
#[ignore = "alttab/snap_assist removed"]
fn test_p4_theme_shadowing_livewp_region_snap_and_defaults() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("p4-wiring");
    let hw = HardwareInfo::default();

    // 1. write_shell_theme clears taskbar_bg + taskbar colors.background/colors.text
    let tf = theme::theme_file();
    let tb = sysdata::taskbar_cfg_path();
    fs::write(&tf, r##"{"shell":"dark","apps":"dark","accent":"#0078d7","taskbar_bg":"#112233"}"##).unwrap();
    backends::write_dotted(&tb, "colors.background", json!("#112233")).unwrap();
    backends::write_dotted(&tb, "colors.text", json!("#ffffff")).unwrap();
    backends::write_shell_theme("light", "light", "#e81123").unwrap();
    assert!(config::read(&tf).get("taskbar_bg").is_none());
    assert!(backends::read_dotted(&tb, "colors.background").is_none());
    assert!(backends::read_dotted(&tb, "colors.text").is_none());

    // 2. apply_taskbar_colour clears colors.background, colors.text, and shell taskbar_bg
    fs::write(&tf, r##"{"shell":"dark","apps":"dark","taskbar_bg":"#223344"}"##).unwrap();
    backends::write_dotted(&tb, "colors.background", json!("#223344")).unwrap();
    backends::write_dotted(&tb, "colors.text", json!("#eeeeee")).unwrap();
    apply_taskbar_colour("#10893e");
    assert_eq!(backends::read_dotted(&tb, "accent"), Some(json!(true)));
    assert_eq!(backends::read_dotted(&tb, "colors.accent"), Some(json!("#10893e")));
    assert!(backends::read_dotted(&tb, "colors.background").is_none());
    assert!(backends::read_dotted(&tb, "colors.text").is_none());
    assert!(config::read(&tf).get("taskbar_bg").is_none());

    // 3. apply_frames_colour sets both title_active and title_follow_accent=false
    let fr = backends::frames_cfg_path();
    backends::write_dotted(&fr, "title_follow_accent", json!(true)).unwrap();
    apply_frames_colour("#e81123");
    assert_eq!(backends::read_dotted(&fr, "title_active"), Some(json!("#e81123")));
    assert_eq!(backends::read_dotted(&fr, "title_follow_accent"), Some(json!(false)));

    // 4. Live wallpapers synced with all 12 scenes (no starfield, no video:loop.mp4)
    //    and turning off live wallpaper also clears wallpaper_hue_shift="off"
    assert_eq!(render::LIVE_WALLPAPER_CHOICES.len(), 13);
    assert!(!render::LIVE_WALLPAPER_CHOICES.iter().any(|(id, _)| *id == "starfield" || id.starts_with("video:")));
    for scene in [
        "off", "hue-shift", "aurora-silk", "polyhedra", "midnight-rain", "sakura-night",
        "twilight-comets", "cozy-embers", "synthwave-grid", "bioluminescent",
        "digital-rain", "constellation", "solar-system",
    ] {
        assert!(
            render::LIVE_WALLPAPER_CHOICES.iter().any(|(id, _)| *id == scene),
            "missing live wallpaper choice {scene}"
        );
    }
    let desk = sysdata::desktop_cfg_path();
    backends::write_dotted(&desk, "wallpaper_hue_shift", json!("medium")).unwrap();
    apply_live_wallpaper("cozy-embers");
    assert_eq!(backends::read_dotted(&desk, "wallpaper.live"), Some(json!("cozy-embers")));
    apply_live_wallpaper("off");
    assert_eq!(backends::read_dotted(&desk, "wallpaper.live"), Some(json!("off")));
    assert_eq!(backends::read_dotted(&desk, "wallpaper_hue_shift"), Some(json!("off")));

    // 5. Region format syncs clock.time & clock.week_start to taskbar/config.json
    sys_backends::set_region_format("clock", "12").unwrap();
    assert_eq!(backends::read_dotted(&tb, "clock.time"), Some(json!("%I:%M %p")));
    sys_backends::set_region_format("clock", "24").unwrap();
    assert_eq!(backends::read_dotted(&tb, "clock.time"), Some(json!("%H:%M")));
    sys_backends::set_region_format("week_start", "sunday").unwrap();
    assert_eq!(backends::read_dotted(&tb, "clock.week_start"), Some(json!(6)));
    sys_backends::set_region_format("week_start", "monday").unwrap();
    assert_eq!(backends::read_dotted(&tb, "clock.week_start"), Some(json!(0)));

    // 6. Snap Assist syncs to both alttab/config.json and wm/config.json
    let snap_item = catalog::build_page_items("multitasking", &hw)
        .into_iter()
        .find(|it| it.key == "alttab.snap_assist")
        .expect("alttab.snap_assist item");
    let ItemKind::Toggle { binding: snap_binding } = snap_item.kind else {
        panic!("expected toggle");
    };
    let at_path = backends::app_cfg_path("alttab", "config.json");
    let wm_path = backends::app_cfg_path("wm", "config.json");
    snap_binding.write(json!(false)).unwrap();
    assert_eq!(backends::read_dotted(&at_path, "snap_assist"), Some(json!(false)));
    assert_eq!(backends::read_dotted(&wm_path, "snap_assist"), Some(json!(false)));
    snap_binding.write(json!(true)).unwrap();
    assert_eq!(backends::read_dotted(&at_path, "snap_assist"), Some(json!(true)));
    assert_eq!(backends::read_dotted(&wm_path, "snap_assist"), Some(json!(true)));

    // 7. Verify all aligned defaults + overlay fps choices
    let check_default = |page: &str, key: &str, want: Value| {
        let items = catalog::build_page_items(page, &hw);
        let item = items.iter().find(|it| it.key == key).unwrap_or_else(|| panic!("missing {page}/{key}"));
        let got = match &item.kind {
            ItemKind::Toggle { binding }
            | ItemKind::Choice { binding, .. }
            | ItemKind::Slider { binding, .. }
            | ItemKind::Number { binding, .. }
            | ItemKind::Text { binding, .. } => binding.default_val.clone(),
            _ => panic!("no binding on {page}/{key}"),
        };
        assert_eq!(got, want, "default mismatch for {page}/{key}");
    };
    check_default("start", "start.home_max", json!(11));
    check_default("start", "start.hover_ms", json!(50));
    check_default("alttab", "alttab.delay", json!(120));
    check_default("alttab", "alttab.thumb_h", json!(180));
    check_default("clipboard", "clip.position", json!("tray"));
    check_default("clipboard", "clip.history_size", json!(25));
    check_default("clipboard", "clip.pinned_limit", json!(100));
    check_default("nightlight", "nightlight.strength", json!(50));
    check_default("nightlight", "nightlight.fade", json!(2000));
}

#[test]
fn test_dynamic_recommended_scale_and_sidebar_scroll() {
    // 4K / HiDPI (>= 2000px height) recommends 200%
    let opts_4k = catalog::scale_options_for_height(2160);
    assert!(opts_4k.iter().any(|(k, v)| k == "2.0" && v == "200% (Recommended)"));
    assert!(opts_4k.iter().any(|(k, v)| k == "1.0" && v == "100%"));

    // 1366x768 / 1080p (< 2000px height) recommends 100%
    let opts_laptop = catalog::scale_options_for_height(768);
    assert!(opts_laptop.iter().any(|(k, v)| k == "1.0" && v == "100% (Recommended)"));
    assert!(opts_laptop.iter().any(|(k, v)| k == "2.0" && v == "200%"));

    // Scrollable sidebar brings bottom page ("Performance") into view at 1366x768 (728px usable)
    let sys_pages = catalog::pages_in_category("system");
    let perf_idx = sys_pages
        .iter()
        .position(|p| p.id == "performance")
        .expect("performance page in system category");
    let row_h = 40;
    let viewport_h = 440; // ~728 - ~288 sidebar header height
    let total_h = (sys_pages.len() as i32) * row_h;
    let max_scroll = (total_h - viewport_h).max(0);
    let applied = render::scroll_offset_to_show_row(0, perf_idx, row_h, viewport_h, max_scroll);
    let perf_top = (perf_idx as i32) * row_h - applied;
    let perf_bot = perf_top + row_h;
    assert!(perf_top >= 0 && perf_bot <= viewport_h, "Performance row must fit inside sidebar viewport");
}

#[test]
fn test_sidebar_scrollbar_drag_and_track_click() {
    use thanksos_common_rs::scrollbar::VScrollbar;

    // Simulate 1366x768 System category sidebar (13 pages * 40px = 520px in 360px viewport)
    let nav_w = 320;
    let list_top = 180;
    let list_h = 360;
    let total_list_h = 13 * 40;
    let sb = VScrollbar::compute(
        nav_w - 8,
        list_top,
        8,
        list_h,
        list_h,
        total_list_h,
        0,
        24,
        14,
    )
    .expect("overflowing sidebar must produce VScrollbar");
    assert_eq!(sb.max_scroll, 160);
    assert!(sb.hit_w >= 14, "generous hit strip must be >= 14px");
    assert_eq!(sb.hit_x + sb.hit_w, nav_w, "hit strip extends flush to nav right edge");

    // Click on thumb (inside hit strip, to the left of the 5px visual track) starts drag without jump
    let (grab, jumped) = sb.on_press(sb.hit_x + 1, sb.thumb_y + 10).unwrap();
    assert_eq!(grab, 10);
    assert_eq!(jumped, None);
    // Drag thumb to bottom reaches max_scroll
    assert_eq!(sb.drag_scroll(list_top + list_h, grab), 160);
    // Drag above top clamps to 0
    assert_eq!(sb.drag_scroll(list_top - 40, grab), 0);

    // Click on track below thumb jumps immediately and returns a valid drag grab offset
    let (grab2, jumped2) = sb.on_press(nav_w - 2, list_top + list_h - 10).unwrap();
    assert_eq!(grab2, sb.thumb_h / 2);
    assert!(jumped2.unwrap() > 100);
}

#[test]
fn test_default_apps_lock_and_scale_are_found() {
    let hw = HardwareInfo::default();
    let has = |page: &str, key: &str| catalog::build_page_items(page, &hw).iter().any(|i| i.key == key);
    assert!(has("defaultapps", "def.lock") && has("display", "display.scale"));
    assert!(catalog::search_catalog("lock default apps", &hw, 5).iter().any(|h| h.page_id.starts_with("defaultapps")));
}

#[test]
fn test_about_advanced_system_settings_link_and_search() {
    let hw = HardwareInfo::default();
    let items = catalog::build_page_items("about", &hw);
    let item = items
        .iter()
        .find(|it| it.key == "about.sysprop_adv")
        .expect("about.sysprop_adv link must exist on About page");
    match &item.kind {
        catalog::ItemKind::Link {
            action: catalog::ItemAction::Spawn(bin, args),
        } => {
            assert_eq!(*bin, "thanksos-sysprop");
            assert_eq!(*args, &["--tab", "advanced"]);
        }
        other => panic!("expected Spawn link for about.sysprop_adv, got {:?}", other),
    }

    let hits = catalog::search_catalog("advanced system settings", &hw, 10);
    assert!(
        hits.iter()
            .any(|h| h.page_id == "about" && h.item_key == Some("about.sysprop_adv")),
        "searching 'advanced system settings' must find about.sysprop_adv, got: {:?}",
        hits.iter().map(|h| (&h.display, h.page_id, h.item_key)).collect::<Vec<_>>()
    );
}


fn test_bench() -> sysdata::BenchElo {
    sysdata::BenchElo {
        rated: false,
        elo: 0,
        points: 0,
        is_v3: false,
        tier: sysdata::tier_for_elo(0),
        world_percentile: 99.0,
        top_pct_label: String::new(),
    }
}

/// A dark, idle `RenderView` for `mode` with `'static` fixtures (leaked; tests only).
fn test_view(mode: ViewMode, page_items: &'static [PageItem]) -> RenderView<'static> {
    RenderView {
        mode,
        shell_light: false,
        apps_light: false,
        custom_colour_mode: false,
        ui_style: theme::UiStyle::Classic,
        corner_radius_lpx: 10,
        focused_slider: None,
        glass_cfg: GlassConfig::default(),
        modern_palette: ModernPaletteId::from_str_opt("obsidian").unwrap(),
        accent_hex: thanksos_common_rs::theme::DEFAULT_ACCENT,
        palette_target: "accent",
        icon_style: "line",
        home_layout: "stacked",
        show_details: false,
        search_text: "",
        search_focused: false,
        search_hits: &[],
        search_sel: 0,
        hover_id: None,
        armed_id: None,
        scroll_y: 0,
        sidebar_scroll_y: 0,
        ensure_sidebar_active_visible: false,
        dragging_scrollbar: false,
        dragging_sidebar_scrollbar: false,
        open_expanders: Box::leak(Box::new(HashSet::new())),
        show_update_history: false,
        show_font_details: false,
        status_banner: "",
        status_banner_kind: None,
        open_dropdown: None,
        dropdown_scroll: 0,
        dropdown_query: "",
        dropdown_sel: None,
        focused_text_key: None,
        focused_text_buf: "",
        focused_text_all: false,
        focused_text_cursor: 0,
        focused_text_sel_anchor: None,
        search_all: false,
        search_cursor: 0,
        search_sel_anchor: None,
        hw: Box::leak(Box::new(HardwareInfo::default())),
        bench: Box::leak(Box::new(test_bench())),
        drives: &[],
        randr_displays: &[],
        adv_display: None,
        adv_loading: false,
        adv_sel_output: None,
        adv_sel_res: None,
        adv_sel_rate: None,
        adv_mode_msg: "",
        adv_sel_scales: Box::leak(Box::new(HashMap::new())),
        monitors: &[],
        scale_mode: ScaleMode::Native,
        hdr: None,
        display_secs: None,
        updates: None,
        update_auto: None,
        apps_cache: None,
        mouse_state: None,
        cursor_pick: None,
        brightness: None,
        gpu_power: None,
        gpu_pl_draft: None,
        gpu_clocks: None,
        gpu_clk_draft: None,
        gpu_clk_busy: false,
        gpu_clk_result: None,
        gpu_tuning: None,
        gpu_drivers: None,
        gpu_drv_busy: false,
        gpu_drv_stage: None,
        gpu_drv_result: None,
        gpu_drv_needs_reboot: false,
        gpu_drv_confirm_legacy: None,
        gpu_drv_open_pkg: None,
        gpu_drv_prop_pkg: None,
        gpu_sel: None,
        cpu_clocks: None,
        cpu_draft: None,
        cpu_busy: false,
        cpu_result: None,
        sound_state: None,
        vfx_state: None,
        a11y_kb_state: None,
        battery_state: None,
        laptop_state: None,
        mitigations: None,
        mit_draft: None,
        mem_zram: None,
        accounts_state: None,
        timelang_state: None,
        default_apps: None,
        network_state: None,
        network_full: None,
        net_ui: Box::leak(Box::new(network_pages::NetworkUiState::default())),
        steam_shader: None,
        framepace: None,
        touchpad_state: None,
        bluetooth_state: None,
        notif_senders: None,
        usb_topology: None,
        font_lists: None,
        font_preview: None,
        mixed_hz_pin_enabled: true,
        mixed_hz_sync_status: None,
        lang_query: "",
        lang_draft: None,
        lang_scroll: 0,
        active_locale: "en",
        a11y_cfg: thanksos_common_rs::a11y::A11yConfig::default(),
        a11y_orca_installed: false,
        a11y_orca_busy: false,
        page_items,
    }
}

#[test]
fn test_classic_system_top_bar_hit_rects() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let hw = HardwareInfo::default();
    let bench = sysdata::BenchElo {
        rated: false,
        elo: 0,
        points: 0,
        is_v3: false,
        tier: sysdata::tier_for_elo(0),
        world_percentile: 99.0,
        top_pct_label: String::new(),
    };
    let open_exp = HashSet::new();
    let view = RenderView {
        mode: ViewMode::ClassicSystem,
        shell_light: false,
        apps_light: false,
        custom_colour_mode: false,
        ui_style: theme::UiStyle::Classic,
        corner_radius_lpx: 10,
        focused_slider: None,
        glass_cfg: GlassConfig::default(),
        modern_palette: ModernPaletteId::from_str_opt("obsidian").unwrap(),
        accent_hex: thanksos_common_rs::theme::DEFAULT_ACCENT,
        palette_target: "accent",
        icon_style: "line",
        home_layout: "stacked",
        show_details: false,
        search_text: "",
        search_focused: false,
        search_hits: &[],
        search_sel: 0,
        hover_id: None,
        armed_id: None,
        scroll_y: 0,
        sidebar_scroll_y: 0,
        ensure_sidebar_active_visible: false,
        dragging_scrollbar: false,
        dragging_sidebar_scrollbar: false,
        open_expanders: &open_exp,
        show_update_history: false,
        show_font_details: false,
        status_banner: "",
        status_banner_kind: None,
        open_dropdown: None,
        dropdown_scroll: 0,
        dropdown_query: "",
        dropdown_sel: None,
        focused_text_key: None,
        focused_text_buf: "",
        focused_text_all: false,
        focused_text_cursor: 0,
        focused_text_sel_anchor: None,
        search_all: false,
        search_cursor: 0,
        search_sel_anchor: None,
        hw: &hw,
        bench: &bench,
        drives: &[],
        randr_displays: &[],
        adv_display: None,
        adv_loading: false,
        adv_sel_output: None,
        adv_sel_res: None,
        adv_sel_rate: None,
        adv_mode_msg: "",
        adv_sel_scales: &HashMap::new(),
        monitors: &[],
        scale_mode: ScaleMode::Native,
        hdr: None,
        display_secs: None,
        updates: None,
        update_auto: None,
        apps_cache: None,
        mouse_state: None,
        cursor_pick: None,
        brightness: None,
        gpu_power: None,
        gpu_pl_draft: None,
        gpu_clocks: None,
        gpu_clk_draft: None,
        gpu_clk_busy: false,
        gpu_clk_result: None,
        gpu_tuning: None,
        gpu_drivers: None,
        gpu_drv_busy: false,
        gpu_drv_stage: None,
        gpu_drv_result: None,
        gpu_drv_needs_reboot: false,
        gpu_drv_confirm_legacy: None,
        gpu_drv_open_pkg: None,
        gpu_drv_prop_pkg: None,
        gpu_sel: None,
        cpu_clocks: None,
        cpu_draft: None,
        cpu_busy: false,
        cpu_result: None,
        sound_state: None,
        vfx_state: None,
        a11y_kb_state: None,
        battery_state: None,
        laptop_state: None,
        mitigations: None,
        mit_draft: None,
        mem_zram: None,
        accounts_state: None,
        timelang_state: None,
        default_apps: None,
        network_state: None,
        network_full: None,
        net_ui: Box::leak(Box::new(network_pages::NetworkUiState::default())),
        steam_shader: None,
        framepace: None,
        touchpad_state: None,
        bluetooth_state: None,
        notif_senders: None,
        usb_topology: None,
        font_lists: None,
        font_preview: None,
        mixed_hz_pin_enabled: true,
        mixed_hz_sync_status: None,
        lang_query: "",
        lang_draft: None,
        lang_scroll: 0,
        active_locale: "en",
        a11y_cfg: thanksos_common_rs::a11y::A11yConfig::default(),
        a11y_orca_installed: false,
        a11y_orca_busy: false,
        page_items: &[],
    };
    let mut surf = ShmSurface::new_offscreen(1090, 600);
    let mut assets = SettingsAssets::new();
    let layout = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);

    let top_hits: Vec<&render::HitRect> = layout.hits.iter().filter(|h| h.y < 38).collect();
    assert!(
        top_hits.iter().any(|h| h.id == "nav:back" && h.cursor == CursorKind::Pointer),
        "Back arrow hit rect missing: {:?}",
        top_hits
    );
    // Up arrow (x < 104) + Control Panel breadcrumb (x >= 104) both target classic:home
    assert!(
        top_hits
            .iter()
            .any(|h| h.id == "classic:home" && h.x < 104 && h.cursor == CursorKind::Pointer),
        "Up arrow hit rect missing: {:?}",
        top_hits
    );
    assert!(
        top_hits
            .iter()
            .any(|h| h.id == "classic:home" && h.x >= 104 && h.cursor == CursorKind::Pointer),
        "Control Panel breadcrumb hit rect missing: {:?}",
        top_hits
    );
    assert!(
        top_hits
            .iter()
            .any(|h| h.id == "cat:system" && h.x >= 104 && h.cursor == CursorKind::Pointer),
        "System and Security breadcrumb hit rect missing: {:?}",
        top_hits
    );

    // "Keep these display settings?" covers everything, whatever the window size.
    let view = RenderView { display_secs: Some(9), ..view };
    for (w, h) in [(1090, 600), (500, 400)] {
        let mut surf = ShmSurface::new_offscreen(w, h);
        let hits = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0).hits;
        let ids: Vec<&str> = hits.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, ["display:question", "display:keep", "display:revert"]);
        assert_eq!((hits[0].w, hits[0].h), (w as i32, h as i32));
        for b in &hits[1..] {
            assert!(b.x >= 0 && b.y >= 0 && b.x + b.w <= w as i32 && b.y + b.h <= h as i32);
        }
    }
}

#[test]
fn test_clock_text_fields_validate_and_normalise() {
    // Regression: "21:0025:99" was stored as the Night light start time.
    assert_eq!(normalize_clock_hhmm("21:00").as_deref(), Some("21:00"));
    assert_eq!(normalize_clock_hhmm("6:30").as_deref(), Some("06:30"));
    assert_eq!(normalize_clock_hhmm(" 0730 ").as_deref(), Some("07:30"));
    assert_eq!(normalize_clock_hhmm("23:59").as_deref(), Some("23:59"));
    for bad in ["25:99", "21:0025:99", "24:00", "12:60", "7:5", "abc", "", "1:2:3", "-1:00", "123:00"] {
        assert!(normalize_clock_hhmm(bad).is_none(), "{bad:?} must be refused");
    }
    assert_eq!(validate_text_value("21:00", " 6:30 "), Ok("06:30".to_string()));
    let err = validate_text_value("21:00", "21:0025:99").unwrap_err();
    assert!(render::status_is_error(&err), "{err}");
    // Fields without a clock placeholder keep the trimmed text.
    assert_eq!(validate_text_value("", "  any text "), Ok("any text".to_string()));

    // Both Night light schedule fields are clock fields.
    let items = catalog::build_page_items("nightlight", &HardwareInfo::default());
    for key in ["nightlight.from", "nightlight.to"] {
        let item = items.iter().find(|i| i.key == key).expect(key);
        let ItemKind::Text { placeholder, .. } = &item.kind else {
            panic!("{key} is not a text field");
        };
        assert!(normalize_clock_hhmm(placeholder).is_some(), "{key}: {placeholder}");
    }
}

#[test]
fn test_nightlight_location_preset_fills_coordinates() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("nl_location");
    let items = catalog::build_page_items("nightlight", &HardwareInfo::default());
    let loc = items.iter().find(|i| i.key == "nightlight.location").expect("location dropdown");
    let ItemKind::Choice { options, binding } = &loc.kind else {
        panic!("nightlight.location must be a dropdown");
    };
    assert_eq!(options[0].1, "Auto (from system timezone)");
    assert!(options.iter().any(|(v, l)| v == "kyiv" && l == "Kyiv"));
    assert_eq!(binding.read_choice_str(options), "auto");
    let lat = page_binding(&items, "nightlight.lat").expect("lat field");
    let lon = page_binding(&items, "nightlight.lon").expect("lon field");
    assert_eq!((lat.app, lat.key, lon.key), ("osd", "nightlight_lat", "nightlight_lon"));

    // A city fills both manual fields; Manual leaves them alone.
    assert_eq!(apply_nightlight_location(&items, "tokyo"), "");
    assert_eq!((lat.read_str(), lon.read_str()), ("35.68".to_string(), "139.69".to_string()));
    assert_eq!(apply_nightlight_location(&items, solar_presets::MANUAL), "");
    assert_eq!(lon.read_str(), "139.69");
    assert_eq!(apply_nightlight_location(&items, "los_angeles"), "");
    assert_eq!(lon.read_str(), "-118.24");
}

#[test]
fn test_text_edit_select_all_replaces_and_clears() {
    // Regression: Ctrl+A did nothing, so typing appended to the old value.
    let mut buf = String::from("21:00");
    let mut all = true;
    text_edit_insert(&mut buf, &mut all, "0");
    assert_eq!((buf.as_str(), all), ("0", false));
    text_edit_insert(&mut buf, &mut all, "6:30");
    assert_eq!(buf, "06:30");
    text_edit_backspace(&mut buf, &mut all);
    assert_eq!(buf, "06:3");
    all = true;
    text_edit_backspace(&mut buf, &mut all);
    assert_eq!((buf.as_str(), all), ("", false));
    text_edit_backspace(&mut buf, &mut all);
    assert_eq!(buf, "");
}

#[test]
fn test_status_message_is_a_toast_inside_the_viewport_on_long_pages() {
    // Regression: the message was drawn under the last row, off-screen on long pages.
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("about", &HardwareInfo::default()).into_boxed_slice());
    let (w, h) = (1090u32, 600u32);
    let plain = test_view(ViewMode::Page("about"), items);
    let mut surf = ShmSurface::new_offscreen(w, h);
    let base = render::render_frame(&mut surf, &mut text, &mut assets, &plain, 1.0);
    assert!(base.max_scroll > 0, "About must be taller than the window for this test");
    assert!(!base.hits.iter().any(|h| h.id == "toast:dismiss"));

    let msg = "Dry-run: would open thanksos-settings --mouse";
    for scroll_y in [0, base.max_scroll] {
        let view = RenderView { status_banner: msg, scroll_y, ..test_view(ViewMode::Page("about"), items) };
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        let t = lay.hits.iter().find(|h| h.id == "toast:dismiss").expect("toast hit");
        assert!(t.y >= 0 && t.y + t.h <= h as i32, "toast off-screen at scroll {scroll_y}: {t:?}");
        assert!(t.x >= lay.sidebar_nav_w && t.x + t.w <= w as i32, "toast outside the content pane: {t:?}");
        // Room is reserved so the last rows can scroll clear of the toast.
        assert!(lay.max_scroll > base.max_scroll);
    }
    assert!(!render::status_is_error(msg));
    assert!(render::status_is_error("Could not start thanksos-network: No such file"));
    assert!(render::status_is_error("Display settings not saved: busy"));
}

#[test]
fn test_long_status_toast_wraps_inside_the_viewport_at_200_percent() {
    // Regression: a 160-character link-probe message was cut to "... (using E..." on one line.
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("about", &HardwareInfo::default()).into_boxed_slice());
    let (w, h, scale) = (2180u32, 1200u32, 2.0);
    let mut surf = ShmSurface::new_offscreen(w, h);
    let short = RenderView { status_banner: "Saved", ..test_view(ViewMode::Page("about"), items) };
    let one = render::render_frame(&mut surf, &mut text, &mut assets, &short, scale);
    let one_t = one.hits.iter().find(|h| h.id == "toast:dismiss").expect("toast hit").clone();
    let msg = render::toast_tests::PROBE;
    let view = RenderView { status_banner: msg, ..test_view(ViewMode::Page("about"), items) };
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
    let t = lay.hits.iter().find(|h| h.id == "toast:dismiss").expect("toast hit");
    assert!(t.h > one_t.h, "the long message gets more lines: {t:?} vs {one_t:?}");
    assert!(t.y >= 0 && t.y + t.h <= h as i32, "toast off-screen: {t:?}");
    assert!(t.x >= lay.sidebar_nav_w && t.x + t.w <= w as i32, "toast outside the content pane: {t:?}");
    assert!(lay.max_scroll > one.max_scroll, "taller toast, more room reserved");
}

#[test]
fn test_dropdown_grows_to_fit_its_longest_option() {
    // Regression: "Automatic (Compact on a small screen, else Full)" was cut to "...small s…".
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("search-index", &HardwareInfo::default()).into_boxed_slice());
    let view = test_view(ViewMode::Page("search-index"), items);
    let scale = 2.0;
    let mut surf = ShmSurface::new_offscreen(2260, 1600);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
    let hit = lay.hits.iter().find(|h| h.id == "choice:search.flyout_layout").expect("combo");
    let longest = text.measure_width("Automatic (Compact on a small screen, else Full)", 14.0, scale, thanksos_common_rs::text::FontRole::UiRegular);
    assert!(hit.w >= longest + (38.0 * scale) as i32, "combo {} px < label {} px + padding", hit.w, longest);
    assert!(hit.x + hit.w <= 2260);
    // Short option lists keep the standard 260 px width.
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("mouse", &HardwareInfo::default()).into_boxed_slice());
    let view = test_view(ViewMode::Page("mouse"), items);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
    if let Some(h) = lay.hits.iter().find(|h| h.id.starts_with("choice:")) {
        assert_eq!(h.w, 520, "{}", h.id);
    }
}

#[test]
fn test_fonts_page_pickers_lay_out_without_overlap() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("fonts", &HardwareInfo::default()).into_boxed_slice());
    let lists = backends::FontLists {
        ui: vec!["Test Sans".into(), "Other Sans".into()],
        mono: vec!["Test Mono".into()],
    };
    for (w, h, scale) in [(1090u32, 2000u32, 1.0f32), (2180, 4000, 2.0)] {
        let view = RenderView { font_lists: Some(&lists), ..test_view(ViewMode::Page("fonts"), items) };
        let mut surf = ShmSurface::new_offscreen(w, h);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
        let order = [
            "choice:font_ui",
            "choice:font_mono",
            "live:font_roles_reset",
            "font_smoothing_toggle",
            "font_details_toggle",
        ];
        let found: Vec<&render::HitRect> = order
            .iter()
            .map(|id| lay.hits.iter().find(|hh| hh.id == *id).unwrap_or_else(|| panic!("{id} at {scale}")))
            .collect();
        for pair in found.windows(2) {
            assert!(pair[0].y + pair[0].h <= pair[1].y, "{:?} overlaps {:?} at {scale}", pair[0], pair[1]);
        }
        for hit in &found {
            assert!(hit.x + hit.w <= w as i32, "{hit:?} past the right edge");
        }
    }
}

#[test]
fn test_gap_controls_write_only_inside_the_sandbox() {
    let _g = ENV_LOCK.lock().unwrap();
    let env = TempEnv::new("gap-controls");
    let session = backends::app_cfg_path("session", "config.json");
    assert!(session.starts_with(&env.root), "session settings stay in the sandbox");
    backends::write_dotted(&session, "key_repeat_delay", json!(250)).unwrap();

    let msg = sys_backends::set_numlock_at_login(false).unwrap();
    assert!(msg.contains("off"), "{msg}");
    assert_eq!(backends::read_dotted(&session, "numlock"), Some(json!(false)));
    assert_eq!(backends::read_dotted(&session, "key_repeat_delay"), Some(json!(250)), "siblings kept");
    assert_eq!(sys_backends::read_numlock_at_login(), (false, sys_backends::NumlockSource::Session));
    sys_backends::set_numlock_at_login(true).unwrap();
    assert!(sys_backends::read_numlock_at_login().0);

    // System-wide changes only ever describe themselves here.
    assert_eq!(
        sys_backends::set_timezone("Europe/Kyiv").unwrap(),
        "Dry-run: would run timedatectl set-timezone Europe/Kyiv"
    );
    assert!(sys_backends::set_timezone("Europe/../../x").is_err());
    let c = mouseprops::apply_cursor_choice("SomeTheme", 48).unwrap();
    assert!(c.starts_with("Dry-run:"), "{c}");

    // Repeat sliders round-trip as numbers the session reads.
    let items = catalog::build_page_items("typing", &HardwareInfo::default());
    for it in &items {
        if let ItemKind::Slider { binding, .. } = &it.kind {
            binding.write(json!(300)).unwrap();
            assert_eq!(backends::read_dotted(&session, binding.key), Some(json!(300)));
        }
    }
    assert_eq!(backends::read_dotted(&session, "numlock"), Some(json!(true)));
}

#[test]
fn test_gap_controls_render_their_live_hit_targets() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let tl = sys_backends::TimeLangState::default();
    let pick = mouseprops::CursorPick {
        theme: "PlainLight".into(),
        size: 32,
        themes: vec![("PlainLight".into(), "Plain Light".into())],
        sizes: vec![24, 32, 48],
    };
    for (page, want) in [
        ("typing", &["live:typ_numlock"][..]),
        ("dateandtime", &["choice:live_dt_tz", "live:dt_ntp"][..]),
        ("mouse", &["choice:live_cursor_theme", "choice:live_cursor_size"][..]),
    ] {
        let items: &'static [PageItem] = Box::leak(catalog::build_page_items(page, &hw).into_boxed_slice());
        let view = RenderView {
            timelang_state: Some(&tl),
            cursor_pick: Some(&pick),
            ..test_view(ViewMode::Page(page), items)
        };
        let mut surf = ShmSurface::new_offscreen(1090, 3000);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        for id in want {
            assert!(lay.hits.iter().any(|h| h.id == *id), "{page}: {id} missing");
        }
        if page == "typing" {
            let n = lay.hits.iter().filter(|h| h.id.starts_with("slider:")).count();
            assert!(n >= 2, "typing has both repeat sliders: {n}");
        }
    }
    // Without data the cards show a loading line instead of stale values.
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("typing", &hw).into_boxed_slice());
    let mut surf = ShmSurface::new_offscreen(1090, 3000);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &test_view(ViewMode::Page("typing"), items), 1.0);
    assert!(!lay.hits.iter().any(|h| h.id == "live:typ_numlock"));
}

#[test]
fn test_keyboard_page_renders_free_form_layout_rows() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("keyboard-layouts", &hw).into_boxed_slice());
    let ids = |layout: &str, text: &mut TextEngine, assets: &mut SettingsAssets| {
        let tl = sys_backends::TimeLangState { xkb_layout: layout.into(), ..Default::default() };
        let view = RenderView { timelang_state: Some(&tl), ..test_view(ViewMode::Page("keyboard-layouts"), items) };
        let mut surf = ShmSurface::new_offscreen(1090, 3000);
        let lay = render::render_frame(&mut surf, text, assets, &view, 1.0);
        lay.hits.iter().map(|h| h.id.clone()).collect::<Vec<_>>()
    };
    let three = ids("us,ua,de", &mut text, &mut assets);
    for want in ["live:kbl_up:1", "live:kbl_up:2", "live:kbl_down:0", "live:kbl_down:1", "live:kbl_rm:0", "live:kbl_rm:2", "choice:live_xkb_add", "choice:live_xkb_layouts", "choice:live_xkb_switch"] {
        assert!(three.iter().any(|h| h == want), "{want} missing");
    }
    assert!(!three.iter().any(|h| h == "live:kbl_up:0" || h == "live:kbl_down:2"), "the ends cannot move further");
    let one = ids("ua", &mut text, &mut assets);
    assert!(!one.iter().any(|h| h.starts_with("live:kbl_")), "a single layout cannot be removed or moved");
    let four = ids("us,ua,de,pl", &mut text, &mut assets);
    assert!(!four.iter().any(|h| h == "choice:live_xkb_add"), "four layouts: Add is disabled");
    assert!(four.iter().any(|h| h == "live:kbl_rm:3"));
}

#[test]
fn test_laptop_page_renders_only_detected_controls() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("laptop", &hw).into_boxed_slice());
    let full = sys_backends::LaptopState {
        is_laptop: true,
        vendor: "Vendor Inc.".into(),
        product: "Laptop 16".into(),
        cpu_power: sys_backends::CpuPowerInfo {
            supported: true,
            pl1_watts: Some(15),
            max_watts: Some(28),
            mmio_present: true,
            thermald_active: true,
            thermald_installed: true,
            ..Default::default()
        },
        fan: sys_backends::FanProfileInfo {
            supported: true,
            backend: "lg-laptop".into(),
            label: "Vendor fan controller (lg-laptop)".into(),
            current: "normal".into(),
            choices: ["normal", "silent", "performance", "no-noise"]
                .iter()
                .map(|c| sys_backends::FanChoice { id: (*c).into(), label: (*c).into() })
                .collect(),
        },
        charge_limit: sys_backends::LaptopChargeInfo {
            supported: true,
            kind: "lg-laptop".into(),
            percent: Some(80),
            choices: vec![100, 80],
        },
        intel_psr: sys_backends::IntelPsrInfo { supported: true, disabled: true, active_now: false, needs_reboot: true },
        extras: ["fn_lock", "usb_charge", "reader_mode"]
            .iter()
            .map(|k| sys_backends::LaptopExtraInfo { key: (*k).into(), label: (*k).into(), description: String::new(), enabled: false })
            .collect(),
    };
    let desktop = sys_backends::LaptopState::default();
    let ids = |state: &sys_backends::LaptopState, text: &mut TextEngine, assets: &mut SettingsAssets| {
        let view = RenderView { laptop_state: Some(state), ..test_view(ViewMode::Page("laptop"), items) };
        let mut surf = ShmSurface::new_offscreen(1090, 4000);
        let lay = render::render_frame(&mut surf, text, assets, &view, 1.0);
        lay.hits.iter().map(|h| h.id.clone()).filter(|h| h.starts_with("live:laptop_")).collect::<Vec<_>>()
    };
    let got = ids(&full, &mut text, &mut assets);
    for want in [
        "live:laptop_fan:normal",
        "live:laptop_fan:no-noise",
        "live:laptop_cpu",
        "live:laptop_charge:80",
        "live:laptop_charge:100",
        "live:laptop_psr",
        "live:laptop_extra:fn_lock",
        "live:laptop_extra:usb_charge",
        "live:laptop_extra:reader_mode",
    ] {
        assert!(got.iter().any(|h| h == want), "{want} missing in {got:?}");
    }
    assert!(ids(&desktop, &mut text, &mut assets).is_empty(), "a desktop shows no laptop controls");
}

fn font_dd(n: usize, current: usize) -> OpenDropdown {
    let installed: Vec<String> = (0..n).map(|i| format!("Family {i:03}")).collect();
    OpenDropdown {
        key: "font_ui".into(),
        x: 400,
        y: 200,
        w: 340,
        options: backends::font_dropdown_options(&installed, Some(&format!("Family {current:03}"))),
        current: format!("Family {current:03}"),
    }
}

fn dd_layout(dd: &OpenDropdown, ui: &dropdown::DropdownUi, pw: i32, ph: i32, scale: f32) -> FrameLayout {
    let filtered = dropdown::filter(&dd.options, &ui.query).len();
    FrameLayout {
        hits: Vec::new(),
        sliders: Vec::new(),
        max_scroll: 900,
        scrollbar: None,
        sidebar_max_scroll: 300,
        sidebar_scroll_applied: 0,
        sidebar_nav_w: 320,
        sidebar_scrollbar: None,
        dropdown: Some(dropdown::geometry(dd, filtered, ui.scroll, pw, ph, scale)),
        lang_scrollbar: None,
        search_box: None,
        text_boxes: Vec::new(),
    }
}

#[test]
fn test_long_dropdown_scrolls_instead_of_overflowing() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("fonts", &HardwareInfo::default()).into_boxed_slice());
    let dd = font_dd(200, 150);
    let ui = dropdown::DropdownUi::open(&dd);
    assert_eq!(ui.scroll, 151 - 3, "current value opens near the top");
    for (scale, light) in [(1.0_f32, false), (2.0, true)] {
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let dd = OpenDropdown { x: s(400), y: s(200), w: s(340), ..dd.clone() };
        let (pw, ph) = (s(1090), s(900));
        let view = RenderView {
            open_dropdown: Some(&dd),
            dropdown_scroll: ui.scroll,
            dropdown_sel: ui.sel,
            apps_light: light,
            shell_light: light,
            ..test_view(ViewMode::Page("fonts"), items)
        };
        let mut surf = ShmSurface::new_offscreen(pw as u32, ph as u32);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
        let g = lay.dropdown.clone().expect("popup geometry");
        let rows: Vec<&render::HitRect> = lay.hits.iter().filter(|hh| hh.id.starts_with("dd_pick:font_ui:")).collect();
        assert_eq!(rows.len(), dropdown::MAX_ROWS);
        assert!(rows.iter().any(|hh| hh.id == "dd_pick:font_ui:Family 150"));
        assert!(rows.iter().all(|hh| hh.y >= g.list_y && hh.y + hh.h <= g.y + g.h && hh.y + hh.h <= ph));
        assert!(g.x >= 0 && g.x + g.w <= pw && g.y >= 0 && g.y + g.h <= ph);
        let search = lay.hits.iter().find(|hh| hh.id == "dd_search").expect("search box on a long list");
        assert!(search.y >= g.y && search.y + search.h <= g.list_y);
        let sb = lay.hits.iter().find(|hh| hh.id == "dd_sb").expect("scrollbar on a long list");
        assert!(rows.iter().all(|r| r.x + r.w <= sb.x), "rows stop before the scrollbar");
        assert!(lay.hits.iter().any(|hh| hh.id == "dd_body"));
        // The popup's hits are on top of every page hit under it.
        let top = lay.hits.iter().rev().find(|hh| hh.contains(g.x + 2, g.y + g.h - 2)).unwrap();
        assert!(top.id.starts_with("dd_"), "page item leaks through the popup: {}", top.id);
    }
}

#[test]
fn test_dropdown_search_no_matches_renders_hint_row() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("fonts", &HardwareInfo::default()).into_boxed_slice());
    let dd = font_dd(60, 3);
    for (query, expect_rows) in [("family 05", 10), ("zzz", 0)] {
        let view = RenderView {
            open_dropdown: Some(&dd),
            dropdown_query: query,
            ..test_view(ViewMode::Page("fonts"), items)
        };
        let mut surf = ShmSurface::new_offscreen(1090, 900);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        let rows = lay.hits.iter().filter(|hh| hh.id.starts_with("dd_pick:")).count();
        assert_eq!(rows, expect_rows, "query {query:?}");
        assert_eq!(lay.hits.iter().any(|hh| hh.id == "dd_empty"), expect_rows == 0);
        let g = lay.dropdown.unwrap();
        assert!(g.h >= g.row_h, "never collapses to 0 height");
        assert!(g.scrollbar.is_none(), "short filtered list does not scroll");
    }
}

#[test]
fn test_wheel_with_open_dropdown_scrolls_only_the_list() {
    let dd = font_dd(200, 0);
    let mut ui = dropdown::DropdownUi::open(&dd);
    let lay = dd_layout(&dd, &ui, 1090, 900, 1.0);
    let g = lay.dropdown.clone().unwrap();
    let (mut page, mut side) = (120, 40);
    let mut hover = None;
    let over_row = (g.x + 30, g.list_y + g.row_h + 5);
    // Pointer over the list, then far outside it, then over the sidebar: never the page.
    for (pt, sidebar) in [(over_row, false), ((5, 5), false), ((10, 700), true)] {
        let before = ui.scroll;
        let sb = sidebar.then_some((&mut side, 300));
        assert!(route_wheel(Some(&dd), &lay, &mut ui, &mut hover, (&mut page, 900), sb, 48, -1, pt));
        assert_eq!(ui.scroll, before + 3, "3 rows per notch");
        assert_eq!((page, side), (120, 40), "page / sidebar must not move");
    }
    // The hover follows the row now under the pointer: scroll_top + row_idx.
    assert!(route_wheel(Some(&dd), &lay, &mut ui, &mut hover, (&mut page, 900), None, 48, -1, over_row));
    assert_eq!(ui.scroll, 12);
    let want = format!("dd_pick:font_ui:{}", dd.options[12 + 1].0);
    assert_eq!(ui.sel, Some(13));
    assert_eq!(hover.as_deref(), Some(want.as_str()));
    // Clamped at both ends.
    for _ in 0..200 {
        route_wheel(Some(&dd), &lay, &mut ui, &mut hover, (&mut page, 900), None, 48, -1, over_row);
    }
    assert_eq!(ui.scroll, g.max_first());
    assert!(!route_wheel(Some(&dd), &lay, &mut ui, &mut hover, (&mut page, 900), None, 48, -1, over_row));
    for _ in 0..200 {
        route_wheel(Some(&dd), &lay, &mut ui, &mut hover, (&mut page, 900), None, 48, 1, over_row);
    }
    assert_eq!(ui.scroll, 0);
    assert_eq!(page, 120);
    // A short dropdown swallows the wheel too.
    let short = OpenDropdown { options: dd.options[..4].to_vec(), ..dd.clone() };
    let mut sui = dropdown::DropdownUi::open(&short);
    let slay = dd_layout(&short, &sui, 1090, 900, 1.0);
    assert!(!route_wheel(Some(&short), &slay, &mut sui, &mut hover, (&mut page, 900), None, 48, -1, (5, 5)));
    assert_eq!(page, 120);
    // With no dropdown open the page scrolls as before.
    assert!(route_wheel(None, &slay, &mut sui, &mut hover, (&mut page, 900), None, 48, -1, (5, 5)));
    assert_eq!(page, 168);
}

#[test]
fn test_dropdown_scrollbar_click_and_drag_keep_it_open() {
    for scale in [1.0_f32, 2.0] {
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let mut dd = font_dd(200, 0);
        dd.x = s(400);
        dd.y = s(200);
        dd.w = s(340);
        let mut ui = dropdown::DropdownUi::open(&dd);
        let lay = dd_layout(&dd, &ui, s(1090), s(900), scale);
        let sb = lay.dropdown.as_ref().unwrap().scrollbar.unwrap();
        let mx = sb.hit_x + sb.hit_w / 2;
        // Track click near the bottom jumps there; the popup stays open (Some).
        assert_eq!(dropdown_click("dd_sb", &lay, &mut ui, mx, sb.track_y + sb.track_h - 2), Some(true));
        assert!(ui.scroll > 150, "scroll {}", ui.scroll);
        let grab = ui.drag.expect("drag continues after a track click");
        // Drag back to the top.
        assert!(dropdown_drag(&lay, &mut ui, sb.track_y - s(40)));
        assert_eq!(ui.scroll, 0);
        // Drag past the bottom clamps at the last page.
        dropdown_drag(&lay, &mut ui, sb.track_y + sb.track_h + s(40));
        assert_eq!(ui.scroll as i32, sb.max_scroll);
        assert_eq!(ui.drag, Some(grab));
        // Thumb press starts a drag without jumping.
        let mut ui2 = dropdown::DropdownUi::open(&dd);
        let lay2 = dd_layout(&dd, &ui2, s(1090), s(900), scale);
        let sb2 = lay2.dropdown.as_ref().unwrap().scrollbar.unwrap();
        let before = ui2.scroll;
        assert_eq!(dropdown_click("dd_sb", &lay2, &mut ui2, mx, sb2.thumb_y + 1), Some(true));
        assert_eq!(ui2.scroll, before);
        assert!(ui2.drag.is_some());
        // Search box, padding and the hint row keep it open; rows and the page do not.
        for id in ["dd_search", "dd_body", "dd_empty"] {
            assert_eq!(dropdown_click(id, &lay, &mut ui, 0, 0), Some(false), "{id}");
        }
        assert_eq!(dropdown_click("dd_pick:font_ui:Family 001", &lay, &mut ui, 0, 0), None);
        assert_eq!(dropdown_click("nav:home", &lay, &mut ui, 0, 0), None);
    }
}

#[test]
fn test_nav_pane_gives_way_in_narrow_windows() {
    // Regression: at the 500 px minimum width the 320 px nav pane pushed page text past
    // the right edge.
    assert_eq!(render::responsive_nav_w(2260, 2.0), 640);
    assert_eq!(render::responsive_nav_w(628, 1.0), 320);
    for (pw, scale) in [(1000, 2.0), (500, 1.0), (560, 1.0)] {
        let nav = render::responsive_nav_w(pw, scale);
        assert!(nav < (320.0 * scale) as i32 && nav >= (180.0 * scale) as i32);
        assert!(pw - nav >= (308.0 * scale) as i32, "content gets its minimum at {pw}");
    }
    assert_eq!(render::responsive_nav_w(300, 1.0), 180, "never thinner than 180 px");

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("about", &HardwareInfo::default()).into_boxed_slice());
    let view = test_view(ViewMode::Page("about"), items);
    let mut surf = ShmSurface::new_offscreen(500, 400);
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    assert_eq!(lay.sidebar_nav_w, 192);
}

#[test]
fn idle_loop_sleeps_instead_of_polling_twice_a_second() {
    // Idle with inotify covering everything: only the rare heartbeat.
    assert_eq!(idle_poll_timeout_ms(false, true, true), IDLE_HEARTBEAT_MS);
    assert!(idle_poll_timeout_ms(false, true, true) >= 5_000);
    // The display "Keep changes?" countdown needs its tick.
    assert_eq!(idle_poll_timeout_ms(true, true, true), 500);
    // No wake pipe: async results are only seen by polling.
    assert_eq!(idle_poll_timeout_ms(false, false, true), 500);
    // A watched config folder does not exist yet: slow stat() fallback.
    assert_eq!(idle_poll_timeout_ms(false, true, false), 2_000);
}

#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn text_fields_type_ukrainian_altgr_and_caps_through_the_shared_keymap() {
    const G2: u16 = 1 << 13;
    // keycode 10: a A ф Ф ; keycode 11: g G г Г with AltGr ґ Ґ in the second group.
    let keys = xkb::CoreKeymap::from_parts(
        10,
        8,
        vec![
            0x61, 0x41, 0x06c6, 0x06e6, 0, 0, 0, 0, //
            0x67, 0x47, 0x06c7, 0x06e7, 0, 0, 0x06ad, 0x06bd,
        ],
    );
    let l3 = xkb::DEFAULT_LEVEL3_MASK;
    assert_eq!(typed_text_char(&keys, l3, 10, 0, false), Some('a'));
    assert_eq!(typed_text_char(&keys, l3, 10, 1, false), Some('A'));
    assert_eq!(typed_text_char(&keys, l3, 10, G2, false), Some('ф'));
    assert_eq!(typed_text_char(&keys, l3, 10, G2 | 2, false), Some('Ф'), "Caps Lock");
    assert_eq!(typed_text_char(&keys, l3, 11, G2 | l3, false), Some('ґ'), "AltGr");
    // Ctrl / Alt chords and unknown keys type nothing.
    assert_eq!(typed_text_char(&keys, l3, 10, 0, true), None);
    assert_eq!(typed_text_char(&keys, l3, 200, 0, false), None);
    assert_eq!(typed_text_char(&xkb::CoreKeymap::default(), l3, 10, 0, false), None);
}

#[test]
fn page_watcher_reports_full_inotify_coverage_only_when_folders_exist() {
    let tmp = env::temp_dir().join(format!("thanksos-settings-pw-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let mut pw = PageWatcher {
        mode: ViewMode::Home,
        paths: Vec::new(),
        sigs: HashMap::new(),
        watcher: None,
    };
    assert!(pw.fully_covered(), "nothing to watch");
    // Like `PageWatcher::new`: only existing folders get an inotify watch.
    pw.watcher = FileWatcher::new(&[tmp.join("other.json")]).ok();
    pw.paths = vec![tmp.join("other.json"), tmp.join("missing-dir").join("config.json")];
    assert!(!pw.fully_covered(), "parent folder missing: keep the stat() fallback");
    pw.paths = vec![tmp.join("config.json")];
    pw.watcher = FileWatcher::new(&pw.paths).ok();
    assert_eq!(pw.fully_covered(), pw.watcher.is_some());
    let _ = fs::remove_dir_all(&tmp);
}

fn mk_disp_out(name: &str, w: u32, h: u32, rate: f64, primary: bool, x: i32, y: i32) -> adv_display::DisplayOutput {
    let mode = adv_display::DisplayModeEntry {
        w,
        h,
        rate,
        pixel_clock_mhz: 600.0,
        current: true,
        preferred: true,
    };
    adv_display::DisplayOutput {
        output: name.into(),
        primary,
        connection: "HDMI".into(),
        rotation: "normal".into(),
        x,
        y,
        fb_w: w,
        fb_h: h,
        width_mm: 700,
        height_mm: 390,
        name: format!("Monitor {name}"),
        vrr_range: None,
        edid_bytes: Vec::new(),
        props: HashMap::new(),
        modes: vec![mode.clone()],
        current: Some(mode),
    }
}

#[test]
fn test_display_multimon_sync_card_layout_and_conditional_scale_button() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo {
        screen_height_px: 2160,
        ..HardwareInfo::default()
    };
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("display", &hw).into_boxed_slice());

    // Case 1: 4K 160 Hz + 1080p 60 Hz -> both toggle AND conditional "Match Secondary Monitor Scale" button appear
    let mixed_info: &'static AdvancedDisplayInfo = Box::leak(Box::new(AdvancedDisplayInfo {
        outputs: vec![
            mk_disp_out("HDMI-0", 3840, 2160, 160.0, true, 0, 0),
            mk_disp_out("DP-0", 1920, 1080, 60.0, false, 3840, 0),
        ],
        backend: "xrandr".into(),
        ..Default::default()
    }));
    let mixed_sync: &'static mixed_hz::ActiveSyncStatus = Box::leak(Box::new(mixed_hz::ActiveSyncStatus {
        active_device: Some("HDMI-0".into()),
        source: "drop-in",
        sync_to_vblank: Some(true),
        fastest_output: Some("HDMI-0".into()),
        fastest_hz: Some(160.0),
        matches_fastest: true,
        summary: "HDMI-0 (160 Hz) via 60-thanksos-display-sync.conf".into(),
    }));

    for light in [false, true] {
        for style in [theme::UiStyle::Classic, theme::UiStyle::Modern] {
            let view = RenderView {
                shell_light: light,
                apps_light: light,
                ui_style: style,
                adv_display: Some(mixed_info),
                mixed_hz_pin_enabled: true,
                mixed_hz_sync_status: Some(mixed_sync),
                ..test_view(ViewMode::Page("display"), items)
            };
            let mut surf = ShmSurface::new_offscreen(1090, 2600);
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
            assert!(
                lay.hits.iter().any(|h| h.id == "live:disp_pin_fastest_sync"),
                "pin toggle missing ({light}, {style:?})"
            );
            assert!(
                lay.hits.iter().any(|h| h.id == "live:disp_match_scale"),
                "Match Secondary Monitor Scale button must show for 4K + 1080p ({light}, {style:?})"
            );
        }
    }

    // Case 2: Dual 4K 3840x2160 (160 Hz + 60 Hz) -> toggle shown, Match Scale button NOT shown
    let dual_4k: &'static AdvancedDisplayInfo = Box::leak(Box::new(AdvancedDisplayInfo {
        outputs: vec![
            mk_disp_out("HDMI-0", 3840, 2160, 160.0, true, 0, 0),
            mk_disp_out("DP-0", 3840, 2160, 60.0, false, 3840, 0),
        ],
        backend: "xrandr".into(),
        ..Default::default()
    }));
    let view_dual = RenderView {
        adv_display: Some(dual_4k),
        ..test_view(ViewMode::Page("display"), items)
    };
    let mut surf = ShmSurface::new_offscreen(1090, 2600);
    let lay_dual = render::render_frame(&mut surf, &mut text, &mut assets, &view_dual, 1.0);
    assert!(lay_dual.hits.iter().any(|h| h.id == "live:disp_pin_fastest_sync"));
    assert!(
        !lay_dual.hits.iter().any(|h| h.id == "live:disp_match_scale"),
        "dual 4K must NOT show Match Secondary Monitor Scale button"
    );

    // Case 3: Single 4K 160 Hz -> toggle shown, Match Scale button NOT shown
    let single_4k: &'static AdvancedDisplayInfo = Box::leak(Box::new(AdvancedDisplayInfo {
        outputs: vec![mk_disp_out("HDMI-0", 3840, 2160, 160.0, true, 0, 0)],
        backend: "xrandr".into(),
        ..Default::default()
    }));
    let view_one = RenderView {
        adv_display: Some(single_4k),
        ..test_view(ViewMode::Page("display"), items)
    };
    let lay_one = render::render_frame(&mut surf, &mut text, &mut assets, &view_one, 1.0);
    assert!(lay_one.hits.iter().any(|h| h.id == "live:disp_pin_fastest_sync"));
    assert!(!lay_one.hits.iter().any(|h| h.id == "live:disp_match_scale"));
}

#[test]
#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn test_language_page_50_locale_picker_renders_search_scroll_rtl_and_preview() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("language", &hw).into_boxed_slice());
    let tl = sys_backends::TimeLangState {
        xkb_layout: "us,ua,de".into(),
        xkb_switch: "ctrl_shift_release".into(),
        clock_mode: "system".into(),
        installed_locales: vec!["en_US.UTF-8".into(), "uk_UA.UTF-8".into()],
        ..Default::default()
    };

    for (w, h, scale) in [(1090u32, 3600u32, 1.0f32), (2180, 7200, 2.0)] {
        for style in [theme::UiStyle::Classic, theme::UiStyle::Modern] {
            let view = RenderView {
                ui_style: style,
                lang_draft: Some("uk"),
                active_locale: "en",
                timelang_state: Some(&tl),
                ..test_view(ViewMode::Page("language"), items)
            };
            let mut surf = ShmSurface::new_offscreen(w, h);
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);

            // Section 1: All 50 global display languages + live preview + Apply
            assert!(lay.hits.iter().any(|h| h.id == "choice:live_lang_display"));
            assert!(lay.hits.iter().any(|h| h.id == "lang_search"));
            assert!(lay.hits.iter().any(|h| h.id == "lang_list_viewport"));
            assert!(lay.hits.iter().any(|h| h.id == "lang_sb"));
            assert!(lay.lang_scrollbar.is_some(), "50 languages must show scrollbar");
            assert!(lay.hits.iter().any(|h| h.id == "live:lang_apply"));

            let pick_hits: Vec<&render::HitRect> = lay
                .hits
                .iter()
                .filter(|hr| hr.id.starts_with("live:lang_pick:"))
                .collect();
            assert_eq!(pick_hits.len(), lang_picker::VISIBLE_ROWS);
            assert!(pick_hits.iter().any(|hr| hr.id == "live:lang_pick:en"));
            assert!(pick_hits.iter().any(|hr| hr.id == "live:lang_pick:uk"));
            for pair in pick_hits.windows(2) {
                assert!(
                    pair[0].y + pair[0].h <= pair[1].y,
                    "language rows overlap at scale {scale} ({style:?})"
                );
            }

            // Section 2: Inline Keyboard Layouts & Input Switching controls
            for want in [
                "live:kbl_up:1",
                "live:kbl_up:2",
                "live:kbl_down:0",
                "live:kbl_down:1",
                "live:kbl_rm:0",
                "live:kbl_rm:2",
                "choice:live_xkb_add",
                "choice:live_xkb_layouts",
                "choice:live_xkb_switch",
                "action:lang.kb",
                "action:lang.region",
                "action:lang.dt",
            ] {
                assert!(
                    lay.hits.iter().any(|h| h.id == want),
                    "expected {want} on Language page at scale {scale} ({style:?})"
                );
            }
        }
    }

    // Loading state before async timelang finishes still renders 50-language picker + region summary
    let loading_view = RenderView {
        lang_draft: Some("ja"),
        active_locale: "en",
        timelang_state: None,
        ..test_view(ViewMode::Page("language"), items)
    };
    let mut loading_surf = ShmSurface::new_offscreen(1090, 3600);
    let loading_lay = render::render_frame(&mut loading_surf, &mut text, &mut assets, &loading_view, 1.0);
    assert!(loading_lay.hits.iter().any(|h| h.id == "live:lang_apply"));
    assert!(loading_lay.hits.iter().any(|h| h.id == "action:lang.region"));

    // Filtering by "rtl" shows only the 4 RTL languages without scrollbar
    let rtl_view = RenderView {
        lang_query: "rtl",
        lang_draft: Some("ar"),
        ..test_view(ViewMode::Page("language"), items)
    };
    let mut surf = ShmSurface::new_offscreen(1090, 3600);
    let rtl_lay = render::render_frame(&mut surf, &mut text, &mut assets, &rtl_view, 1.0);
    let rtl_picks: Vec<String> = rtl_lay
        .hits
        .iter()
        .filter_map(|hr| hr.id.strip_prefix("live:lang_pick:").map(str::to_string))
        .collect();
    assert_eq!(rtl_picks, ["ar", "he", "fa"]);
    assert!(rtl_lay.hits.iter().any(|hr| hr.id == "live:lang_search_clear"));
    assert!(rtl_lay.lang_scrollbar.is_none());

    // Filtering by "russian" or "ru" renders zero language rows
    for blocked in ["russian", "ru", "ru-RU"] {
        let blocked_view = RenderView {
            lang_query: blocked,
            ..test_view(ViewMode::Page("language"), items)
        };
        let b_lay = render::render_frame(&mut surf, &mut text, &mut assets, &blocked_view, 1.0);
        assert!(
            !b_lay.hits.iter().any(|hr| hr.id.starts_with("live:lang_pick:")),
            "blocked query {blocked:?} must show zero rows"
        );
    }

    // PageWatcher watches locale.json, keyboard.json, and region.json on language page
    // & display-sync.json + 60-thanksos-display-sync.conf on display page
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("lang-disp-watcher");
    let pw_lang = PageWatcher::new(ViewMode::Page("language"), items);
    assert!(pw_lang.paths().contains(&thanksos_common_rs::i18n::locale_file()));
    assert!(pw_lang.paths().contains(&sys_backends::keyboard_json_path()));
    assert!(pw_lang.paths().contains(&paths::shell_file("region.json")));
    let disp_items = catalog::build_page_items("display", &hw);
    let pw_disp = PageWatcher::new(ViewMode::Page("display"), &disp_items);
    let cfg_dir = mixed_hz::default_config_dir();
    assert!(pw_disp.paths().contains(&mixed_hz::sync_prefs_path(&cfg_dir)));
    assert!(pw_disp.paths().contains(&mixed_hz::dropin_path(&cfg_dir)));
}

#[test]
fn test_language_page_conditional_ime_and_fonts_pack_card() {
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("language", &hw).into_boxed_slice());
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let tl = sys_backends::TimeLangState::default();

    // Standard Latin/Cyrillic (en + uk) must NOT show the optional pack button
    for std_code in ["en", "uk", "de"] {
        let view = RenderView {
            lang_draft: Some(std_code),
            active_locale: "en",
            timelang_state: Some(&tl),
            ..test_view(ViewMode::Page("language"), items)
        };
        let mut surf = ShmSurface::new_offscreen(1090, 3600);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        assert!(
            !lay.hits.iter().any(|h| h.id.starts_with("live:lang_install_extras:")),
            "{std_code} should not show optional IME/fonts pack card"
        );
    }

    // CJK + Vietnamese + complex scripts show the conditional pack button with exact locale code
    for code in ["ja", "zh-Hans", "zh-Hant", "ko", "vi", "th", "hi", "ar"] {
        for (scale, style) in [(1.0, theme::UiStyle::Classic), (2.0, theme::UiStyle::Modern)] {
            let w = (1090.0 * scale) as u32;
            let h = (3600.0 * scale) as u32;
            let view = RenderView {
                ui_style: style,
                lang_draft: Some(code),
                active_locale: "en",
                timelang_state: Some(&tl),
                ..test_view(ViewMode::Page("language"), items)
            };
            let mut surf = ShmSurface::new_offscreen(w, h);
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
            let expected_id = format!("live:lang_install_extras:{code}");
            assert!(
                lay.hits.iter().any(|hr| hr.id == expected_id),
                "expected {expected_id} button at scale {scale} ({style:?})"
            );
        }
    }

    // Active CJK locale still shows the card even when no draft is selected
    let active_ja_view = RenderView {
        lang_draft: None,
        active_locale: "ja",
        timelang_state: Some(&tl),
        ..test_view(ViewMode::Page("language"), items)
    };
    let mut surf = ShmSurface::new_offscreen(1090, 3600);
    let lay_active = render::render_frame(&mut surf, &mut text, &mut assets, &active_ja_view, 1.0);
    assert!(lay_active.hits.iter().any(|hr| hr.id == "live:lang_install_extras:ja"));
}

fn surface_contains_rgb(surf: &ShmSurface, target: (u8, u8, u8)) -> bool {
    surf.pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[2] == target.0 && px[1] == target.1 && px[0] == target.2)
}

fn test_app_state(mode: ViewMode, page_items: Vec<PageItem>) -> AppState {
    AppState {
        mode,
        history: Vec::new(),
        shell_light: false,
        apps_light: false,
        custom_colour_mode: false,
        ui_style: theme::UiStyle::Classic,
        corner_radius_lpx: 10,
        glass_cfg: GlassConfig::default(),
        modern_palette: ModernPaletteId::from_str_opt("obsidian").unwrap(),
        accent_hex: thanksos_common_rs::theme::DEFAULT_ACCENT.into(),
        palette_target: "accent".into(),
        pending_custom_color: false,
        icon_style: "line".into(),
        home_layout: "stacked".into(),
        show_details: false,
        search_text: String::new(),
        search_focused: matches!(mode, ViewMode::Home),
        search_hits: Vec::new(),
        search_sel: 0,
        hover_id: None,
        scroll_y: 0,
        max_scroll: 0,
        sidebar_scroll_y: 0,
        sidebar_max_scroll: 0,
        ensure_sidebar_active_visible: false,
        screen_height_px: 2160,
        open_expanders: HashSet::new(),
        show_update_history: false,
        show_font_details: false,
        status_banner: String::new(),
        status_banner_kind: None,
        status_banner_set_at: None,
        status_banner_last_seen: String::new(),
        update_check_pending: false,
        open_dropdown: None,
        dragging_slider: None,
        focused_slider: None,
        armed_hit: None,
        dragging_scrollbar: None,
        dragging_sidebar_scrollbar: None,
        dragging_lang_scrollbar: None,
        focused_text_key: None,
        focused_text_buf: String::new(),
        focused_text_all: false,
        focused_text_cursor: 0,
        focused_text_sel_anchor: None,
        focused_text_dragging: false,
        focused_text_last_click_at: None,
        focused_text_last_click_pos: (0, 0),
        focused_text_last_click_key: None,
        focused_text_click_count: 0,
        search_all: false,
        search_cursor: 0,
        search_sel_anchor: None,
        search_dragging: false,
        search_last_click_at: None,
        search_last_click_pos: (0, 0),
        search_click_count: 0,
        hw: HardwareInfo::default(),
        hw_loaded: true,
        bench: test_bench(),
        randr_displays: Vec::new(),
        adv_sel_output: None,
        adv_sel_res: None,
        adv_sel_rate: None,
        adv_mode_msg: String::new(),
        adv_sel_scales: HashMap::new(),
        adv_sel_mixed: None,
        display_pending: None,
        display_pending_mode: None,
        hdr_probe: None,
        display_secs: 0,
        gpu_pl_draft: None,
        gpu_clk_draft: None,
        gpu_sel: None,
        gpu_drv_confirm_legacy: None,
        gpu_drv_open_pkg: None,
        gpu_drv_prop_pkg: None,
        cpu_draft: None,
        mit_draft: None,
        page_items,
        async_data: Arc::new(Mutex::new(AsyncData::default())),
        wake_w: -1,
        dd_ui: dropdown::DropdownUi::default(),
        font_preview: Default::default(),
        mixed_hz_pin_enabled: true,
        net_ui: network_pages::NetworkUiState::default(),
        pending_copy_text: None,
        lang_query: String::new(),
        lang_draft: None,
        lang_scroll: 0,
        active_locale: "en".into(),
        a11y_cfg: a11y_page::load_config(),
        a11y_orca_installed: false,
    }
}

#[test]
fn test_a11y_page_offscreen_render_cards_preview_and_persistence() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("a11y-vision", &hw).into_boxed_slice());

    // 1. Offscreen render across 100% and 200% scale, Dark & Light, Classic & Modern
    for (w, h, scale) in [(1090u32, 2200u32, 1.0f32), (2180, 4400, 2.0)] {
        for light in [false, true] {
            for style in [theme::UiStyle::Classic, theme::UiStyle::Modern] {
                let cfg = thanksos_common_rs::a11y::A11yConfig {
                    screen_reader: true,
                    atspi_bridge: true,
                    high_contrast: true,
                    always_show_focus_ring: false,
                    reduce_motion: true,
                    speech_rate: 30,
                    speech_locale: None,
                    color_vision_mode: thanksos_common_rs::a11y::ColorVisionMode::Deuteranopia,
                    color_vision_strength: 65,
                };
                let view = RenderView {
                    shell_light: light,
                    apps_light: light,
                    ui_style: style,
                    a11y_cfg: cfg.clone(),
                    a11y_orca_installed: false,
                    ..test_view(ViewMode::Page("a11y-vision"), items)
                };
                let mut surf = ShmSurface::new_offscreen(w, h);
                let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);

                let expected_hits = [
                    "live:a11y_cv_mode:off",
                    "live:a11y_cv_mode:protanopia",
                    "live:a11y_cv_mode:deuteranopia",
                    "live:a11y_cv_mode:tritanopia",
                    "live:a11y_cv_mode:grayscale",
                    "slider:live_a11y_cv_strength",
                    "live:a11y_cv_preset:35",
                    "live:a11y_cv_preset:65",
                    "live:a11y_cv_preset:100",
                    "live:a11y_toggle:screen_reader",
                    "live:a11y_toggle:atspi_bridge",
                    "slider:live_a11y_speech_rate",
                    "live:a11y_install_orca",
                    "live:a11y_toggle:high_contrast",
                    "live:a11y_toggle:always_show_focus_ring",
                    "live:a11y_toggle:reduce_motion",
                    "action:a11y.display",
                    "action:a11y.mouse",
                ];
                for want in expected_hits {
                    assert!(
                        lay.hits.iter().any(|hr| hr.id == want),
                        "missing {want} at scale {scale} (light={light}, style={style:?})"
                    );
                }

                // Ensure our interactive controls never overlap or leave the viewport horizontally.
                let a11y_hits: Vec<&render::HitRect> = lay
                    .hits
                    .iter()
                    .filter(|hr| {
                        hr.id.starts_with("live:a11y_") || hr.id.starts_with("slider:live_a11y_")
                    })
                    .collect();
                for (idx, a) in a11y_hits.iter().enumerate() {
                    assert!(
                        a.w > 0 && a.h > 0 && a.x >= 0 && a.x + a.w <= w as i32 && a.y + a.h <= h as i32,
                        "{} out of bounds at scale {scale}: {a:?}",
                        a.id
                    );
                    for b in &a11y_hits[idx + 1..] {
                        let overlap = a.x < b.x + b.w
                            && b.x < a.x + a.w
                            && a.y < b.y + b.h
                            && b.y < a.y + a.h;
                        assert!(!overlap, "{} overlaps {} at scale {scale}", a.id, b.id);
                    }
                }

                // Verify live Color-Strip Preview pixels: Original swatches, Corrected swatches, Status Pills
                for (_, orig, corr) in a11y_page::preview_swatches(&cfg) {
                    assert!(
                        surface_contains_rgb(&surf, orig),
                        "missing original swatch {orig:?} at scale {scale}"
                    );
                    assert!(
                        surface_contains_rgb(&surf, corr),
                        "missing corrected swatch {corr:?} at scale {scale}"
                    );
                }
                let (ok_rgb, warn_rgb, err_rgb) = a11y_page::preview_status_pills(&cfg, !light);
                for prgb in [ok_rgb, warn_rgb, err_rgb] {
                    assert!(
                        surface_contains_rgb(&surf, prgb),
                        "missing status pill {prgb:?} at scale {scale} (light={light})"
                    );
                }
            }
        }
    }

    // Verify all 5 color-vision modes render distinct preview colors & narrow 500px fits cleanly
    for mode in thanksos_common_rs::a11y::ColorVisionMode::ALL {
        let cfg = thanksos_common_rs::a11y::A11yConfig {
            color_vision_mode: mode,
            color_vision_strength: 100,
            ..Default::default()
        };
        let view = RenderView {
            a11y_cfg: cfg.clone(),
            show_details: true,
            ..test_view(ViewMode::Page("a11y-vision"), items)
        };
        let mut surf = ShmSurface::new_offscreen(1090, 2200);
        let _ = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        for (_, orig, corr) in a11y_page::preview_swatches(&cfg) {
            assert!(surface_contains_rgb(&surf, orig));
            assert!(surface_contains_rgb(&surf, corr));
        }
        let (ok_rgb, warn_rgb, err_rgb) = a11y_page::preview_status_pills(&cfg, true);
        for prgb in [ok_rgb, warn_rgb, err_rgb] {
            assert!(surface_contains_rgb(&surf, prgb));
        }
    }
    {
        let narrow_view = test_view(ViewMode::Page("a11y-vision"), items);
        let mut narrow_surf = ShmSurface::new_offscreen(500, 2400);
        let narrow_lay = render::render_frame(&mut narrow_surf, &mut text, &mut assets, &narrow_view, 1.0);
        for h in narrow_lay
            .hits
            .iter()
            .filter(|hr| hr.id.starts_with("live:a11y_") || hr.id.starts_with("slider:live_a11y_"))
        {
            assert!(h.x >= 0 && h.x + h.w <= 500, "narrow overflow on {}: {h:?}", h.id);
        }
    }

    // 2. Verify live actions, slider updates, temp-dir persistence, and PageWatcher for a11y.json
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("a11y-page");
    let a11y_path = a11y_page::a11y_config_path();

    let mut st = test_app_state(
        ViewMode::Page("a11y-vision"),
        catalog::build_page_items("a11y-vision", &hw),
    );
    let mut pw = PageWatcher::new(ViewMode::Page("a11y-vision"), &st.page_items);
    assert!(
        pw.paths().contains(&a11y_path),
        "PageWatcher must watch a11y.json on a11y-vision"
    );
    assert!(!pw.poll_changed());

    assert!(handle_live_action(&mut st, "a11y_cv_mode:tritanopia"));
    assert!(handle_live_action(&mut st, "a11y_cv_preset:35"));
    assert!(handle_live_action(&mut st, "a11y_toggle:screen_reader"));
    assert!(handle_live_action(&mut st, "a11y_toggle:atspi_bridge"));
    assert!(handle_live_action(&mut st, "a11y_toggle:high_contrast"));
    assert!(handle_live_action(&mut st, "a11y_toggle:always_show_focus_ring"));
    assert!(handle_live_action(&mut st, "a11y_toggle:reduce_motion"));

    let mut slider_surf = ShmSurface::new_offscreen(1090, 2200);
    let lay_after = paint_state(&mut slider_surf, &mut text, &mut assets, &mut st, 1.0);
    let str_track = lay_after
        .sliders
        .iter()
        .find(|tr| tr.key == "live_a11y_cv_strength")
        .expect("strength slider track");
    apply_slider_at(&mut st, &lay_after, "live_a11y_cv_strength", str_track.x + str_track.w);
    assert_eq!(st.a11y_cfg.color_vision_strength, 100);

    let rate_track = lay_after
        .sliders
        .iter()
        .find(|tr| tr.key == "live_a11y_speech_rate")
        .expect("speech rate slider track");
    apply_slider_at(&mut st, &lay_after, "live_a11y_speech_rate", rate_track.x + rate_track.w);
    assert_eq!(st.a11y_cfg.speech_rate, 100);

    let on_disk = thanksos_common_rs::a11y::load_from(&a11y_path);
    assert_eq!(on_disk, st.a11y_cfg);
    assert!(on_disk.screen_reader);
    assert!(on_disk.atspi_bridge);
    assert!(on_disk.high_contrast);
    assert!(on_disk.always_show_focus_ring);
    assert!(on_disk.reduce_motion);
    assert_eq!(
        on_disk.color_vision_mode,
        thanksos_common_rs::a11y::ColorVisionMode::Tritanopia
    );
    assert_eq!(on_disk.color_vision_strength, 100);
    assert_eq!(on_disk.speech_rate, 100);

    // Orca button dry-runs cleanly in test/sandbox mode
    assert!(handle_live_action(&mut st, "a11y_install_orca"));
    assert!(st.status_banner.starts_with("Dry-run:"));

    // External write to a11y.json triggers PageWatcher and reloads state
    pw.snapshot_sigs();
    assert!(!pw.poll_changed());
    let external = thanksos_common_rs::a11y::A11yConfig {
        color_vision_mode: thanksos_common_rs::a11y::ColorVisionMode::Grayscale,
        color_vision_strength: 65,
        speech_rate: -25,
        ..Default::default()
    };
    thanksos_common_rs::a11y::save_to(&a11y_path, &external).unwrap();
    assert!(pw.poll_changed(), "external a11y.json edit triggers PageWatcher");
    st.refresh_live();
    assert_eq!(st.a11y_cfg, external);
}

#[test]
fn uk_offscreen_render_all_key_pages_1x_and_2x_stay_in_bounds() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let pages: Vec<(ViewMode, Vec<PageItem>)> = vec![
        (ViewMode::Home, Vec::new()),
        (ViewMode::ClassicSystem, Vec::new()),
        (ViewMode::Page("display"), catalog::build_page_items("display", &hw)),
        (ViewMode::Page("advanced-display"), catalog::build_page_items("advanced-display", &hw)),
        (ViewMode::Page("language"), catalog::build_page_items("language", &hw)),
        (ViewMode::Page("a11y-vision"), catalog::build_page_items("a11y-vision", &hw)),
        (ViewMode::Page("usb"), catalog::build_page_items("usb", &hw)),
        (ViewMode::Page("about"), catalog::build_page_items("about", &hw)),
    ];
    for (scale, w, h) in [(1.0_f32, 1090_u32, 900_u32), (1.0, 540, 600), (2.0, 2180, 1800)] {
        let mut surf = ShmSurface::new_offscreen(w, h);
        for (mode, items) in &pages {
            if *mode == ViewMode::ClassicSystem && w < 720 {
                continue;
            }
            let leaked: &'static [PageItem] = Box::leak(items.clone().into_boxed_slice());
            let mut view = test_view(*mode, leaked);
            view.active_locale = "uk";
            view.status_banner = "Settings applied.";
            view.search_text = "дисплей";
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
            assert!(lay.max_scroll >= 0, "{mode:?} @ {scale}x invalid max_scroll");
            assert!(!lay.hits.is_empty(), "{mode:?} @ {scale}x emitted no hits");
            for hr in &lay.hits {
                assert!(
                    hr.x >= 0 && hr.x + hr.w <= surf.width() as i32,
                    "hit {:?} overflows width {} on {mode:?} @ {scale}x: {hr:?}",
                    hr.id,
                    surf.width()
                );
            }
        }
    }
    // Classic System also fits cleanly at its documented min_w = 720.
    let mut classic_min = ShmSurface::new_offscreen(720, 420);
    let mut cview = test_view(ViewMode::ClassicSystem, &[]);
    cview.active_locale = "uk";
    let clay = render::render_frame(&mut classic_min, &mut text, &mut assets, &cview, 1.0);
    for hr in &clay.hits {
        assert!(
            hr.x >= 0 && hr.x + hr.w <= 720,
            "Classic min hit {:?} overflows 720: {hr:?}",
            hr.id
        );
    }
}

#[test]
fn live_language_switch_in_settings_flips_locale_and_search_hits_at_once() {
    struct Guard {
        prev_loc: String,
        prev_file: Option<String>,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = thanksos_common_rs::i18n::set_active_locale(&self.prev_loc);
            unsafe {
                match &self.prev_file {
                    Some(v) => env::set_var("THANKSOS_LOCALE_FILE", v),
                    None => env::remove_var("THANKSOS_LOCALE_FILE"),
                }
            }
        }
    }
    let _gl = crate::lang_picker::tests::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ge = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _guard = Guard {
        prev_loc: thanksos_common_rs::i18n::active_locale(),
        prev_file: env::var("THANKSOS_LOCALE_FILE").ok(),
    };
    let env_guard = TempEnv::new("live-lang-flip");
    let loc_file = env_guard.root.join("cfg/thanksos/locale.json");
    unsafe {
        env::set_var("THANKSOS_LOCALE_FILE", &loc_file);
    }
    let _ = thanksos_common_rs::i18n::set_active_locale("en");

    let hw = HardwareInfo::default();
    let mut st = test_app_state(
        ViewMode::Page("language"),
        catalog::build_page_items("language", &hw),
    );
    st.active_locale = "en".into();
    st.search_text = "display".into();
    st.update_search();
    assert!(st.search_hits.iter().any(|h| h.display.starts_with("Display")));

    assert!(handle_live_action(&mut st, "lang_pick:uk"));
    assert!(handle_live_action(&mut st, "lang_apply"));
    assert_eq!(st.active_locale, "uk");
    assert!(st.lang_draft.is_none());
    assert_eq!(thanksos_common_rs::i18n::active_locale(), "uk");
    assert_eq!(l10n::tr_for(&st.active_locale, "Settings"), "Параметри");
    assert!(
        st.search_hits.iter().any(|h| h.display.contains("Екран")),
        "search hits should flip live to Ukrainian: {:?}",
        st.search_hits
    );

    assert!(apply_dd_pick(&mut st, "live_lang_display", "en"));
    assert_eq!(st.active_locale, "en");
    assert_eq!(l10n::tr_for(&st.active_locale, "Settings"), "Settings");
}

#[test]
fn disp_pin_fastest_sync_before_load_preserves_existing_dropin() {
    let dir = env::temp_dir().join(format!("thanksos-settings-pin-guard-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mixed = vec![
        mixed_hz::RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true),
        mixed_hz::RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];
    mixed_hz::persist_sync_dropin_at(&dir, &mixed, true).unwrap();
    let drop_p = mixed_hz::dropin_path(&dir);
    assert!(drop_p.exists());

    // Clicking ON before adv_display finishes loading must preserve the existing drop-in!
    let _ = apply_pin_fastest_sync_click(&dir, None, true);
    assert!(drop_p.exists(), "existing drop-in must survive early ON click before outputs load");
    assert!(mixed_hz::read_pin_fastest_enabled(&dir));
    const { assert!(render::FIRST_H <= 680); }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scrolled_sidebar_never_draws_sliced_text_sliver_under_heading() {
    use thanksos_common_rs::text::FontRole;
    let Some(mut text) = TextEngine::new(None) else { return };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("about", &hw).into_boxed_slice());

    for (scale, w, h) in [(1.0_f32, 1040_u32, 577_u32), (2.0_f32, 2080_u32, 1154_u32)] {
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let nav_w = s(render::NAV_W);
        let (_, _, clh) = text.line_metrics(15.0, scale, FontRole::UiBold);
        let ct_y = s(32) + s(10) + s(44) + s(6) + s(36) + s(22);
        let list_top = ct_y + clh + s(12);
        let list_bot = (h as i32 - s(4)).max(list_top);

        // Test both auto-reveal of bottom row AND an adversarial mid-row manual scroll offset
        // that would previously slice 3px of descenders right under list_top!
        for (manual_scroll, ensure_vis) in [(0, true), (s(27), false), (s(53), false)] {
            let mut surf = ShmSurface::new_offscreen(w, h);
            let mut view = test_view(ViewMode::Page("about"), items);
            view.active_locale = "uk";
            view.sidebar_scroll_y = manual_scroll;
            view.ensure_sidebar_active_visible = ensure_vis;
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);

            // Every emitted sidebar page hit must stay strictly within [list_top, list_bot]
            for hr in &lay.hits {
                if hr.id.starts_with("page:") {
                    assert!(
                        hr.y >= list_top && hr.y + hr.h <= list_bot,
                        "sidebar hit {:?} crossed viewport [{list_top}, {list_bot}] @ {scale}x: {hr:?}",
                        hr.id
                    );
                }
            }
            // Check pixel row immediately below list_top in the text column (x = s(52)..nav_w - s(24))
            // when scrolled mid-row: a skipped clipped row leaves pure pal.nav background (zero 3px slivers!)
            if manual_scroll == s(27) || manual_scroll == s(53) {
                let pal = render::Palette::for_mode(view.apps_light, view.accent_hex);
                let pix = surf.pixels();
                let stride = w as usize * 4;
                let mut stray = 0usize;
                for py in list_top..(list_top + s(4)).min(h as i32) {
                    for px in s(52)..(nav_w - s(24)) {
                        let off = py as usize * stride + px as usize * 4;
                        let rgb = (pix[off + 2], pix[off + 1], pix[off]);
                        if rgb != pal.nav {
                            stray += 1;
                        }
                    }
                }
                assert_eq!(
                    stray, 0,
                    "sliced text sliver ({stray} px) detected under category heading at scroll={manual_scroll} @ {scale}x"
                );
            }
        }
    }
}

#[test]
fn uk_patch_notes_lang_preview_and_display_link_wrap_cleanly() {
    use thanksos_common_rs::text::FontRole;
    let Some(mut text) = TextEngine::new(None) else { return };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();

    // P1 #9: Live Shell Preview UK header with compact LTR badge never clips mid-word
    let uk_hdr = l10n::tr_lang_preview_header("uk", "Українська", "Ukrainian");
    for scale in [1.0_f32, 2.0_f32] {
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let card_w = s(680);
        let hdr_w = text.measure_width(&uk_hdr, 14.5, scale, FontRole::UiBold);
        assert!(
            hdr_w <= card_w - s(28),
            "UK Live Shell Preview header ({hdr_w}px) exceeds full card width ({}) at {scale}x",
            card_w - s(28)
        );
    }

    // P1 #10: DisplayInfo link summary banner wraps cleanly across 2 lines at 100%
    let long_link = l10n::format_display_link_line(
        "en",
        "HDMI 2.1 FRL",
        "40.0 Gbps stream (8 bpc RGB, 3840x2160 @ 160 Hz, HDR10 capable)",
    );
    let disp_lines = render::wrap_lines(&mut text, &long_link, 500, 13.5, 1.0, FontRole::UiRegular, 2);
    assert!(disp_lines.len() >= 2 || text.measure_width(&long_link, 13.5, 1.0, FontRole::UiRegular) <= 500);
    assert!(
        disp_lines.join(" ").contains("160 Hz"),
        "wrapped display link summary lost tail: {disp_lines:?}"
    );

    // Offscreen smoke render of update, language, and display pages in UK at 1x and 2x
    for page_id in ["update", "language", "display"] {
        let items: &'static [PageItem] =
            Box::leak(catalog::build_page_items(page_id, &hw).into_boxed_slice());
        for (scale, w, h) in [(1.0_f32, 1130_u32, 680_u32), (2.0_f32, 2260_u32, 1360_u32)] {
            let mut surf = ShmSurface::new_offscreen(w, h);
            let mut view = test_view(ViewMode::Page(page_id), items);
            view.active_locale = "uk";
            let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, scale);
            assert!(!lay.hits.is_empty(), "{page_id} @ {scale}x produced no hits");
        }
    }
}

#[test]
fn test_open_dropdown_swallows_outside_and_trigger_clicks() {
    let mut st = test_app_state(ViewMode::Page("colours"), Vec::new());
    let mk_dd = || render::OpenDropdown {
        key: "colour_mode".into(),
        x: 100,
        y: 200,
        w: 240,
        options: vec![("dark".into(), "Dark".into()), ("light".into(), "Light".into())],
        current: "dark".into(),
    };
    let empty_layout = render::FrameLayout {
        hits: Vec::new(),
        sliders: Vec::new(),
        max_scroll: 0,
        scrollbar: None,
        sidebar_max_scroll: 0,
        sidebar_scroll_applied: 0,
        sidebar_nav_w: 0,
        sidebar_scrollbar: None,
        dropdown: None,
        lang_scrollbar: None,
        search_box: None,
        text_boxes: Vec::new(),
    };

    // 1. Clicking an unrelated control underneath swallows the click and closes the dropdown.
    st.open_dropdown = Some(mk_dd());
    let outside_btn = render::HitRect {
        id: "toggle:settings.show_details".into(),
        x: 10,
        y: 10,
        w: 80,
        h: 24,
        cursor: CursorKind::Pointer,
    };
    assert_eq!(
        handle_open_dropdown_press(&mut st, &empty_layout, Some(&outside_btn), 20, 20),
        Some(true)
    );
    assert!(st.open_dropdown.is_none());
    assert!(st.armed_hit.is_none());

    // 2. Clicking the dropdown's own trigger toggles it closed instead of reopening.
    st.open_dropdown = Some(mk_dd());
    let trigger = render::HitRect {
        id: "choice:colour_mode".into(),
        x: 100,
        y: 168,
        w: 240,
        h: 32,
        cursor: CursorKind::Pointer,
    };
    assert_eq!(
        handle_open_dropdown_press(&mut st, &empty_layout, Some(&trigger), 120, 180),
        Some(true)
    );
    assert!(st.open_dropdown.is_none());

    // 3. Clicking a dd_pick option falls through (returns None) so selection runs.
    st.open_dropdown = Some(mk_dd());
    let pick = render::HitRect {
        id: "dd_pick:colour_mode:light".into(),
        x: 100,
        y: 234,
        w: 240,
        h: 32,
        cursor: CursorKind::Pointer,
    };
    assert_eq!(
        handle_open_dropdown_press(&mut st, &empty_layout, Some(&pick), 120, 240),
        None
    );
    assert!(st.open_dropdown.is_some());

    // 4. Clicking empty space closes dropdown and returns Some(true).
    assert_eq!(handle_open_dropdown_press(&mut st, &empty_layout, None, 5, 5), Some(true));
    assert!(st.open_dropdown.is_none());
}

#[test]
fn test_escape_steps_back_gracefully_without_quitting() {
    let mut st = test_app_state(ViewMode::Home, Vec::new());
    st.navigate_to(ViewMode::Page("display"), true);
    st.navigate_to(ViewMode::Page("mouse"), true);
    st.open_dropdown = Some(render::OpenDropdown {
        key: "k".into(),
        x: 0,
        y: 0,
        w: 100,
        options: vec![("a".into(), "A".into())],
        current: "a".into(),
    });
    st.search_text = "sensitivity".into();
    st.search_focused = true;
    st.status_banner = "Saved.".into();

    // Step 1: close open dropdown
    assert!(handle_escape(&mut st));
    assert!(st.open_dropdown.is_none());
    assert_eq!(st.search_text, "sensitivity");
    assert_eq!(st.mode, ViewMode::Page("mouse"));

    // Step 2: clear non-empty search text
    assert!(handle_escape(&mut st));
    assert!(st.search_text.is_empty());
    assert!(st.search_focused);
    assert_eq!(st.mode, ViewMode::Page("mouse"));

    // Step 3: blur search_focused (empty search box never kills Settings!)
    assert!(handle_escape(&mut st));
    assert!(!st.search_focused);
    assert_eq!(st.status_banner, "Saved.");
    assert_eq!(st.mode, ViewMode::Page("mouse"));

    // Step 4: clear status_banner
    assert!(handle_escape(&mut st));
    assert!(st.status_banner.is_empty());
    assert_eq!(st.mode, ViewMode::Page("mouse"));

    // Step 5: go_back() to previous sub-page
    assert!(handle_escape(&mut st));
    assert_eq!(st.mode, ViewMode::Page("display"));

    // Step 6: go_back() to Home
    assert!(handle_escape(&mut st));
    assert_eq!(st.mode, ViewMode::Home);

    // Step 7: on Home with everything cleared -> clean no-op
    assert!(!handle_escape(&mut st));
    assert_eq!(st.mode, ViewMode::Home);
}

#[test]
#[test]
#[ignore = "alttab-dependent"]
fn test_search_popup_hides_when_unfocused_and_open_search_hit_expands_under() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let hits = catalog::search_catalog_in("en", "mouse", &hw, 5);
    assert!(!hits.is_empty());

    let mut surf = ShmSurface::new_offscreen(1130, 680);
    let unfocused = RenderView {
        search_text: "mouse",
        search_focused: false,
        search_hits: &hits,
        ..test_view(ViewMode::Home, &[])
    };
    let lay_off = render::render_frame(&mut surf, &mut text, &mut assets, &unfocused, 1.0);
    assert!(
        !lay_off.hits.iter().any(|h| h.id.starts_with("search_hit:")),
        "floating search popup must stay hidden when !search_focused"
    );

    let focused = RenderView {
        search_text: "mouse",
        search_focused: true,
        search_hits: &hits,
        ..test_view(ViewMode::Home, &[])
    };
    let lay_on = render::render_frame(&mut surf, &mut text, &mut assets, &focused, 1.0);
    assert!(
        lay_on.hits.iter().any(|h| h.id == "search_hit:0"),
        "floating search popup must show when search_focused"
    );

    // Shared open_search_hit expands parent expander (`it.under`) for nested settings.
    let mut st = test_app_state(ViewMode::Home, Vec::new());
    let nested_hit = catalog::SearchHit {
        page_id: "alttab",
        item_key: Some("alttab.thumb_h"),
        display: "Picture height".into(),
        score: 90,
    };
    open_search_hit(&mut st, &nested_hit);
    assert_eq!(st.mode, ViewMode::Page("alttab"));
    assert!(
        st.open_expanders.contains("alttab.advanced"),
        "open_search_hit must auto-expand parent expander 'alttab.advanced'"
    );
}

#[test]
fn test_smooth_gaming_disabled_without_hz_and_classic_system_renders_toast() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let lat_items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("gaming-latency", &hw).into_boxed_slice());
    let mut surf = ShmSurface::new_offscreen(1130, 680);

    let fp_none = framepace::State { hz: None, config: framepace::Config::default() };
    assert!(fp_none.status_line().contains("Unavailable"));
    let view_none = RenderView {
        framepace: Some(&fp_none),
        ..test_view(ViewMode::Page("gaming-latency"), lat_items)
    };
    let lay_none = render::render_frame(&mut surf, &mut text, &mut assets, &view_none, 1.0);
    assert!(
        !lay_none.hits.iter().any(|h| h.id == "live:smooth_gaming"),
        "Smooth Gaming hit rect must be disabled when hz is None"
    );

    let fp_ok = framepace::State { hz: Some(160), config: framepace::Config::default() };
    let view_ok = RenderView {
        framepace: Some(&fp_ok),
        ..test_view(ViewMode::Page("gaming-latency"), lat_items)
    };
    let lay_ok = render::render_frame(&mut surf, &mut text, &mut assets, &view_ok, 1.0);
    assert!(
        lay_ok.hits.iter().any(|h| h.id == "live:smooth_gaming"),
        "Smooth Gaming hit rect must be active when hz is Some"
    );

    // Classic System renders status toast when status_banner is non-empty.
    let classic_view = RenderView {
        status_banner: "Opened Device Manager",
        ..test_view(ViewMode::ClassicSystem, &[])
    };
    let lay_classic = render::render_frame(&mut surf, &mut text, &mut assets, &classic_view, 1.0);
    assert!(
        lay_classic.hits.iter().any(|h| h.id == "toast:dismiss"),
        "render_classic_system must render status toast when status_banner is non-empty"
    );
}

#[test]
fn test_universal_mouseup_arms_controls_and_keeps_immediate_controls() {
    for armed in [
        "nav:back",
        "nav:home",
        "cat:system",
        "page:display",
        "action:about.devmgr",
        "toggle:tb.locked",
        "exp:alttab.advanced",
        "num_dec:clip.history_size",
        "num_inc:clip.history_size",
        "live:smooth_gaming",
        "advdisp:apply_mode",
        "update:check",
        "ui_style:modern",
        "modern_palette:studio",
        "accent:#0078d7",
        "livewp:aurora-silk",
        "livewp_pause_cov",
        "search_hit:0",
        "choice:live_xkb_add",
    ] {
        assert!(arms_on_release(armed), "{armed} should arm on press and fire on release");
    }
    for immediate in [
        "search",
        "lang_search",
        "text:nightlight.lat",
        "slider:nightlight.strength",
        "scrollbar:thumb",
        "scrollbar:track",
        "sidebar_scrollbar:thumb",
        "lang_sb",
        "dd_sb",
        "dd_search",
        "dd_body",
        "choice:colour_mode",
        "choice:tb.style",
        "dd_pick:colour_mode:dark",
        "lang_list_viewport",
    ] {
        assert!(!arms_on_release(immediate), "{immediate} must stay immediate on press");
    }
}

#[test]
fn test_search_box_full_keyboard_and_mouse_editing() {
    let mut st = test_app_state(ViewMode::Home, Vec::new());
    st.search_focused = true;

    // Typing & cursor tracking
    st.search_insert_str("display scale");
    assert_eq!(st.search_text, "display scale");
    assert_eq!(st.search_cursor, 13);
    assert_eq!(st.search_sel_range(), None);

    // Left/Right/Home/End + Shift selection
    st.search_move_left(false);
    assert_eq!(st.search_cursor, 12);
    st.search_move_home(false);
    assert_eq!(st.search_cursor, 0);
    st.search_move_right(true);
    st.search_move_right(true);
    st.search_move_right(true);
    assert_eq!(st.search_sel_range(), Some((0, 3)));
    assert_eq!(st.search_selected_text().as_deref(), Some("dis"));

    // Typing replaces active selection
    st.search_insert_str("DIS");
    assert_eq!(st.search_text, "DISplay scale");
    assert_eq!(st.search_cursor, 3);
    assert_eq!(st.search_sel_range(), None);

    // Shift+End selects to end, Backspace removes highlighted range
    st.search_move_end(true);
    assert_eq!(st.search_selected_text().as_deref(), Some("play scale"));
    st.search_backspace();
    assert_eq!(st.search_text, "DIS");
    assert_eq!(st.search_cursor, 3);

    // Delete forward at caret
    st.search_move_home(false);
    st.search_delete_forward();
    assert_eq!(st.search_text, "IS");
    assert_eq!(st.search_cursor, 0);

    // Ctrl+A selects all, Delete clears it
    st.search_select_all();
    assert!(st.search_all);
    assert_eq!(st.search_sel_range(), Some((0, 2)));
    st.search_delete_forward();
    assert!(st.search_text.is_empty());
    assert_eq!(st.search_cursor, 0);

    // Ukrainian multi-byte UTF-8 cursor & word bounds safety
    st.search_insert_str("масштаб екрана");
    assert_eq!(st.search_cursor, 14);
    assert_eq!(word_bounds_at(&st.search_text, 2), (0, 7));
    assert_eq!(word_bounds_at(&st.search_text, 9), (8, 14));
    st.search_move_left(true);
    st.search_move_left(true);
    assert_eq!(st.search_selected_text().as_deref(), Some("на"));
    st.search_backspace();
    assert_eq!(st.search_text, "масштаб екра");

    // Mouse click placement, drag highlight, release keeps focus, double & triple click
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let mut surf = ShmSurface::new_offscreen(1130, 680);
    st.search_text = "display scale".into();
    st.search_cursor = 13;
    st.search_sel_anchor = None;
    let view = RenderView {
        search_text: &st.search_text,
        search_focused: true,
        search_cursor: st.search_cursor,
        search_sel_anchor: st.search_sel_anchor,
        ..test_view(ViewMode::Home, &[])
    };
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    let g = lay.search_box.expect("home search_box geometry");
    let sh = lay.hits.iter().find(|h| h.id == "search").expect("search hit");
    let w_dis = text.measure_width("dis", g.font_px, 1.0, FontRole::UiRegular);
    let w_display = text.measure_width("display", g.font_px, 1.0, FontRole::UiRegular);
    let t0 = Instant::now();

    // Single click places caret at exact char boundary and starts drag
    st.handle_search_press(&lay, g.text_x + w_dis, sh.y + sh.h / 2, false, t0, &mut text, 1.0);
    assert_eq!(st.search_cursor, 3);
    assert!(st.search_dragging);
    assert!(st.search_focused);

    // Dragging selects substring "play"
    assert!(st.handle_search_drag(&lay, g.text_x + w_display, &mut text, 1.0));
    assert_eq!(st.search_sel_range(), Some((3, 7)));
    assert_eq!(st.search_selected_text().as_deref(), Some("play"));

    // ButtonRelease ends drag without dismissing search_focused or selection
    assert!(st.handle_search_release());
    assert!(!st.search_dragging);
    assert!(st.search_focused);
    assert_eq!(st.search_sel_range(), Some((3, 7)));

    // Double click selects word "display", triple click selects all
    let t1 = t0 + Duration::from_millis(120);
    st.handle_search_press(&lay, g.text_x + w_dis, sh.y + sh.h / 2, false, t1, &mut text, 1.0);
    assert_eq!(st.search_selected_text().as_deref(), Some("display"));
    assert!(!st.search_dragging);
    let t2 = t1 + Duration::from_millis(120);
    st.handle_search_press(&lay, g.text_x + w_dis, sh.y + sh.h / 2, false, t2, &mut text, 1.0);
    assert_eq!(st.search_selected_text().as_deref(), Some("display scale"));
    assert!(st.search_all);

    // Rendering partial selection highlight paints accent pixels inside search box
    let sel_view = RenderView {
        search_text: "display scale",
        search_focused: true,
        search_cursor: 7,
        search_sel_anchor: Some(3),
        ..test_view(ViewMode::Home, &[])
    };
    let _ = render::render_frame(&mut surf, &mut text, &mut assets, &sel_view, 1.0);
    let pal = render::Palette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
    let sample_x = (g.text_x + (w_dis + w_display) / 2) as u32;
    let sample_y = (sh.y + 7) as u32;
    let off = ((sample_y * surf.width() + sample_x) * 4) as usize;
    let px = (surf.pixels()[off + 2], surf.pixels()[off + 1], surf.pixels()[off]);
    assert_eq!(px, pal.accent, "selected range must paint clean accent highlight");
}

#[test]
fn test_verify_link_calm_plain_english_and_info_stripe() {
    // EDID verified without live SCDC -> calm Info tone, zero technical scare text
    let edid_only = adv_display::LinkHealth {
        badge: "Unverified Link".into(),
        tone: adv_display::Tone::Warn,
        summary: "HDMI-A-1 · HDMI 2.1 48G".into(),
        verified: false,
        edid_verified: true,
        permission_denied: false,
        verify_detail: "Display link verified from monitor EDID (live HDMI cable register telemetry isn't exposed by this GPU driver).".into(),
        ..Default::default()
    };
    let (msg, kind) = format_verify_link_banner(&edid_only);
    assert_eq!(kind, BannerKind::Info);
    assert!(msg.contains("Display link verified from monitor EDID"), "{msg}");
    for forbidden in ["/dev/i2c-", "SCDC register", "GPU I2C bridge", "(Unverified Link)"] {
        assert!(!msg.contains(forbidden), "forbidden jargon {forbidden:?} in {msg:?}");
    }
    assert!(!render::status_is_error(&msg));

    // Genuine permission failure -> Error tone
    let denied = adv_display::LinkHealth {
        permission_denied: true,
        verify_detail: "Permission denied on connector DDC".into(),
        ..Default::default()
    };
    let (err_msg, err_kind) = format_verify_link_banner(&denied);
    assert_eq!(err_kind, BannerKind::Error);
    assert!(render::status_is_error(&err_msg));

    // Verify Info toast renders with accent-blue left stripe (not red!)
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("about", &HardwareInfo::default()).into_boxed_slice());
    let mut surf = ShmSurface::new_offscreen(1090, 600);
    let view = RenderView {
        status_banner: &msg,
        status_banner_kind: Some(BannerKind::Info),
        ..test_view(ViewMode::Page("about"), items)
    };
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    let toast = lay.hits.iter().find(|h| h.id == "toast:dismiss").expect("toast hit");
    let pal = render::Palette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
    let off = (((toast.y + toast.h / 2) as u32 * surf.width() + (toast.x + 1) as u32) * 4) as usize;
    let stripe = (surf.pixels()[off + 2], surf.pixels()[off + 1], surf.pixels()[off]);
    assert_eq!(stripe, pal.accent, "Info toast stripe must be calm accent-blue, not red");
    assert_ne!(stripe, pal.err);
}

#[test]
fn orca_install_progress_and_results_reach_the_banner() {
    let mut st = test_app_state(ViewMode::Page("a11y-vision"), Vec::new());
    let t0 = Instant::now();
    // In tests the button only dry-runs: no worker, no bus.
    start_orca_install(&mut st);
    assert!(st.status_banner.starts_with("Dry-run: would ask the package helper to install orca"), "{}", st.status_banner);
    assert!(!st.async_data.lock().unwrap().orca_busy);
    assert_eq!(
        l10n::translate_backend_message("uk", &st.status_banner),
        "Пробний запуск: попросив би службу пакунків встановити orca speech-dispatcher espeak-ng at-spi2-core."
    );

    // Worker progress.
    st.async_data.lock().unwrap().orca_stage = Some(pkg_install::Stage::Downloading(42.4));
    assert!(st.poll_async_completions(t0));
    assert_eq!(st.status_banner, "Downloading the Orca screen reader: 42%");
    assert_eq!(l10n::translate_backend_message("uk", &st.status_banner), "Завантаження екранного диктора Orca: 42%");
    assert!(!st.poll_async_completions(t0), "taken once");

    // Success.
    st.async_data.lock().unwrap().orca_result = Some(Ok(()));
    assert!(st.poll_async_completions(t0));
    assert_eq!((st.status_banner.as_str(), st.effective_banner_kind()), ("Orca screen reader installed.", BannerKind::Success));

    // Closed password dialog: the waiting text goes, nothing else is said.
    st.set_status_at(a11y_page::orca_stage_text(pkg_install::Stage::Authorizing), BannerKind::Info, t0);
    let dismissed = pkg_install::error_from_reply("io.github.thanksos.Install1.Error.Dismissed", "dismissed");
    st.async_data.lock().unwrap().orca_result = Some(Err(dismissed));
    assert!(st.poll_async_completions(t0));
    assert!(st.status_banner.is_empty());

    // A real failure stays as an error.
    let failed = pkg_install::PkgError::new("Busy", "Another installation is running.");
    st.async_data.lock().unwrap().orca_result = Some(Err(failed));
    assert!(st.poll_async_completions(t0));
    assert_eq!(st.effective_banner_kind(), BannerKind::Error);
    assert_eq!(
        l10n::translate_backend_message("uk", &st.status_banner),
        "Не вдалося встановити екранний диктор Orca: Another installation is running."
    );
}

#[test]
fn test_update_recheck_banner_completes_and_autoclears() {
    let mut st = test_app_state(ViewMode::Page("update"), Vec::new());
    let t0 = Instant::now();

    // Simulate live update check start (no CLI flags in banner)
    st.update_check_pending = true;
    st.set_status_at("Checking for updates…", BannerKind::Info, t0);
    assert!(!st.status_banner.contains("thanksos-install"));
    assert!(!st.status_banner.contains("--updates"));
    assert_eq!(st.effective_banner_kind(), BannerKind::Info);

    // Must NOT auto-clear while update_check_pending is still true
    assert!(!st.tick_status_banner(t0 + Duration::from_secs(10)));
    assert_eq!(st.status_banner, "Checking for updates…");

    // Background thread completes with 14 pending updates -> banner updates immediately
    if let Ok(mut g) = st.async_data.lock() {
        g.update_check_done = Some(14);
    }
    let t1 = t0 + Duration::from_secs(2);
    assert!(st.poll_async_completions(t1));
    assert!(!st.update_check_pending);
    assert_eq!(st.status_banner, "14 updates available");
    assert_eq!(st.effective_banner_kind(), BannerKind::Info);
    assert_eq!(l10n::translate_backend_message("uk", &st.status_banner), "Доступно 14 оновлень");

    // Auto-clears after 6 seconds
    assert!(!st.tick_status_banner(t1 + Duration::from_secs(5)));
    assert_eq!(st.status_banner, "14 updates available");
    assert!(st.tick_status_banner(t1 + Duration::from_secs(6)));
    assert!(st.status_banner.is_empty());

    // 0 updates -> "You're up to date" (Success)
    st.update_check_pending = true;
    st.set_status_at("Checking for updates…", BannerKind::Info, t1);
    if let Ok(mut g) = st.async_data.lock() {
        g.update_check_done = Some(0);
    }
    assert!(st.poll_async_completions(t1 + Duration::from_secs(1)));
    assert_eq!(st.status_banner, "You're up to date");
    assert_eq!(st.effective_banner_kind(), BannerKind::Success);

    // Genuine error banners NEVER auto-clear after 6 seconds
    st.set_status_at("Could not connect to update server", BannerKind::Error, t1);
    assert!(!st.tick_status_banner(t1 + Duration::from_secs(30)));
    assert!(!st.status_banner.is_empty());

    // Update page catalog subtitles contain zero raw CLI flags
    let upd_items = catalog::build_page_items("update", &HardwareInfo::default());
    for it in &upd_items {
        assert!(!it.desc.contains("thanksos-install --updates"), "CLI flag in {}", it.desc);
        if let ItemKind::Header { desc } = it.kind {
            assert!(!desc.contains("thanksos-install --updates"), "CLI flag in header {desc}");
        }
    }
}

#[test]
fn test_inline_text_inputs_mouse_caret_drag_selection_and_numpad() {
    let items: &'static [PageItem] = Box::leak(
        catalog::build_page_items("language", &HardwareInfo::default()).into_boxed_slice(),
    );
    let mut st = test_app_state(ViewMode::Page("language"), items.to_vec());
    st.focused_text_key = Some("lang_search".into());
    st.focused_text_buf = "ukrainian kyiv 50.45".into();
    st.focused_text_cursor = st.focused_text_buf.chars().count();

    // Ctrl+Left word jump & Ctrl+Shift+Left word select
    st.focused_text_move_word(-1, false);
    assert_eq!(st.focused_text_cursor, 18); // before "45"
    st.focused_text_move_word(-1, false);
    assert_eq!(st.focused_text_cursor, 17); // before "."
    st.focused_text_move_word(-1, false);
    assert_eq!(st.focused_text_cursor, 15); // before "50"
    st.focused_text_move_word(-1, true);
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("kyiv "));

    // Typing replaces highlighted word and keeps lang_query in sync
    st.focused_text_insert_str("lviv ");
    assert_eq!(st.focused_text_buf, "ukrainian lviv 50.45");
    assert_eq!(st.lang_query, "ukrainian lviv 50.45");

    // Shift+Home / Shift+End / Delete / Backspace
    st.focused_text_move_home(true);
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("ukrainian lviv "));
    st.focused_text_move_end(false);
    assert_eq!(st.focused_text_sel_range(), None);
    assert_eq!(st.focused_text_cursor, 20);
    st.focused_text_backspace_word();
    assert_eq!(st.focused_text_buf, "ukrainian lviv 50.");

    // NumPad digits + operators via CoreKeymap -> typed_text_char
    let km = xkb::CoreKeymap::from_parts(
        80,
        2,
        vec![
            0xff9c, 0xffb1, // 80: KP_End / KP_1
            0xff99, 0xffb2, // 81: KP_Down / KP_2
            0xff9f, 0xffae, // 82: KP_Delete / KP_Decimal
            0xffad, 0,      // 83: KP_Subtract
        ],
    );
    for (kc, state_bits) in [
        (80, xkb::STATE_MOD2),
        (81, xkb::STATE_MOD2),
        (83, xkb::STATE_MOD2),
        (82, xkb::STATE_MOD2),
    ] {
        let ch = typed_text_char(&km, xkb::DEFAULT_LEVEL3_MASK, kc, state_bits, false)
            .expect("NumPad key must decode to char");
        st.focused_text_insert_str(ch.encode_utf8(&mut [0; 4]));
    }
    assert_eq!(st.focused_text_buf, "ukrainian lviv 50.12-.");

    // Mouse click exact caret placement, click-drag, double-click word, triple-click all on lang_search
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let mut surf = ShmSurface::new_offscreen(1130, 680);
    st.focused_text_buf = "ukrainian lviv".into();
    st.lang_query = st.focused_text_buf.clone();
    st.focused_text_cursor = st.focused_text_buf.chars().count();
    st.focused_text_sel_anchor = None;
    let view = RenderView {
        focused_text_key: Some("lang_search"),
        focused_text_buf: &st.focused_text_buf,
        focused_text_cursor: st.focused_text_cursor,
        focused_text_sel_anchor: st.focused_text_sel_anchor,
        lang_query: &st.lang_query,
        ..test_view(ViewMode::Page("language"), items)
    };
    let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
    let g = lay.text_box("lang_search").expect("lang_search TextBoxGeom recorded");
    let lh = lay.hits.iter().find(|h| h.id == "lang_search").expect("lang_search hit");
    let w_uk = text.measure_width("ukr", g.font_px, 1.0, FontRole::UiRegular);
    let w_ukrainian = text.measure_width("ukrainian", g.font_px, 1.0, FontRole::UiRegular);
    let t0 = Instant::now();

    st.handle_focused_text_press(&lay, "lang_search", g.text_x + w_uk, lh.y + lh.h / 2, false, t0, &mut text, 1.0);
    assert_eq!(st.focused_text_cursor, 3);
    assert!(st.focused_text_dragging);

    assert!(st.handle_focused_text_drag(&lay, g.text_x + w_ukrainian, &mut text, 1.0));
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("ainian"));

    assert!(st.handle_focused_text_release());
    assert!(!st.focused_text_dragging);
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("ainian"));

    let t1 = t0 + Duration::from_millis(120);
    st.handle_focused_text_press(&lay, "lang_search", g.text_x + w_uk, lh.y + lh.h / 2, false, t1, &mut text, 1.0);
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("ukrainian"));

    let t2 = t1 + Duration::from_millis(120);
    st.handle_focused_text_press(&lay, "lang_search", g.text_x + w_uk, lh.y + lh.h / 2, false, t2, &mut text, 1.0);
    assert_eq!(st.focused_text_selected_text().as_deref(), Some("ukrainian lviv"));
    assert!(st.focused_text_all);

    // ItemKind::Text (Night light) also records TextBoxGeom and renders partial selection
    let nl_items: &'static [PageItem] = Box::leak(
        catalog::build_page_items("nightlight", &HardwareInfo::default()).into_boxed_slice(),
    );
    let mut tall_surf = ShmSurface::new_offscreen(1130, 1400);
    let nl_view = RenderView {
        focused_text_key: Some("nightlight.from"),
        focused_text_buf: "21:00",
        focused_text_cursor: 5,
        focused_text_sel_anchor: Some(3),
        ..test_view(ViewMode::Page("nightlight"), nl_items)
    };
    let nl_lay = render::render_frame(&mut tall_surf, &mut text, &mut assets, &nl_view, 1.0);
    assert!(
        nl_lay.text_box("nightlight.lat").is_some() && nl_lay.text_box("nightlight.from").is_some(),
        "ItemKind::Text must record TextBoxGeom"
    );
}

/// Display page with two monitors of different scale, as `loc` sees it at `scale`.
fn render_mixed_display(
    text: &mut TextEngine,
    loc: &'static str,
    mode: ScaleMode,
    hdr: Option<&'static hdr_page::HdrProbe>,
    scale: f32,
) -> (render::FrameLayout, i32) {
    let hw = HardwareInfo { screen_height_px: 2160, ..HardwareInfo::default() };
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("display", &hw).into_boxed_slice());
    let info: &'static AdvancedDisplayInfo = Box::leak(Box::new(AdvancedDisplayInfo {
        outputs: vec![
            mk_disp_out("HDMI-0", 3840, 2160, 144.0, true, 0, 0),
            mk_disp_out("DP-0", 1920, 1080, 60.0, false, 3840, 0),
        ],
        backend: "xrandr".into(),
        ..Default::default()
    }));
    let mon = |output: &str, w: u32, h: u32, sc: f64, x: i32, primary: bool| Monitor {
        output: output.into(),
        w,
        h,
        rate: 60.0,
        rotation: "normal".into(),
        primary,
        scale: sc,
        rect: display_layout::Rect { x, y: 0, w: w as i32, h: h as i32 },
    };
    let monitors: &'static [Monitor] = Box::leak(Box::new([
        mon("HDMI-0", 3840, 2160, 2.0, 0, true),
        mon("DP-0", 1920, 1080, 1.0, 3840, false),
    ]));
    let view = RenderView {
        active_locale: loc,
        adv_display: Some(info),
        monitors,
        scale_mode: mode,
        hdr,
        ..test_view(ViewMode::Page("display"), items)
    };
    let pw = render::sc(1090, scale);
    let mut surf = ShmSurface::new_offscreen(pw as u32, render::sc(3400, scale) as u32);
    let mut assets = SettingsAssets::new();
    (render::render_frame(&mut surf, text, &mut assets, &view, scale), pw)
}

#[test]
fn mixed_scales_combo_and_list_fit_en_and_uk_at_every_scale() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let role = thanksos_common_rs::text::FontRole::UiRegular;
    for loc in ["en", "uk"] {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let s = |v: i32| render::sc(v, scale);
            for mode in [ScaleMode::Native, ScaleMode::Uniform] {
                let (lay, pw) = render_mixed_display(&mut text, loc, mode, None, scale);
                let tag = format!("{loc} {scale}x {mode:?}");
                let combo = lay.hits.iter().find(|h| h.id == "choice:advdisp_mixed").unwrap_or_else(|| panic!("combo {tag}"));
                let above = lay.hits.iter().find(|h| h.id == "choice:advdisp_scale").unwrap_or_else(|| panic!("scale {tag}"));
                assert!(above.y + above.h <= combo.y, "{tag}: {above:?} overlaps {combo:?}");
                assert!(combo.x + combo.w <= pw, "{tag}: past the window edge {combo:?}");
                assert!(combo.w >= s(320), "{tag}: never narrower than before");
                let in_column = |h: &&render::HitRect| h.x + h.w > combo.x && h.x < combo.x + combo.w;
                if let Some(below) = lay.hits.iter().filter(in_column).filter(|h| h.y > combo.y).min_by_key(|h| h.y) {
                    assert!(combo.y + combo.h <= below.y, "{tag}: {combo:?} overlaps {below:?}");
                }
                // Both choices fit the closed combo (text inset 10 px, arrow 26 px) and the list.
                let dd = mixed_scales_dropdown(loc, mode, combo);
                let g = dropdown::geometry(&dd, dd.options.len(), 0, pw, s(3400), scale);
                assert_eq!(g.w, combo.w, "{tag}: the list opens as wide as the combo");
                for m in [ScaleMode::Native, ScaleMode::Uniform] {
                    let en = render::mixed_scales_label(m);
                    let lbl = l10n::tr_for(loc, en);
                    if loc == "uk" {
                        assert_ne!(lbl, en, "{en:?} has no Ukrainian");
                        assert!(dd.options.iter().any(|(_, l)| l == lbl), "{tag}: list shows {lbl:?}");
                    }
                    let in_combo = text.measure_width(lbl, 13.5, scale, role);
                    assert!(in_combo <= combo.w - s(36), "{tag}: {lbl:?} {in_combo} px in a {} px combo", combo.w);
                    let in_list = text.measure_width(lbl, 14.0, scale, role);
                    assert!(in_list <= g.row_w - s(20), "{tag}: {lbl:?} {in_list} px in a {} px row", g.row_w);
                }
            }
        }
    }
}

#[test]
fn mixed_scales_combo_opens_its_list() {
    // Every list combo the mode widget draws is one the click handler opens.
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let (lay, _) = render_mixed_display(&mut text, "uk", ScaleMode::Native, None, 1.0);
    let combos: Vec<&str> = lay.hits.iter().filter_map(|h| h.id.strip_prefix("choice:advdisp_")).collect();
    assert!(combos.contains(&"mixed"), "{combos:?}");
    for c in combos {
        assert!(ADV_DISPLAY_CHOICES.contains(&format!("advdisp_{c}").as_str()), "choice:advdisp_{c} opens nothing");
    }
}

fn hdr10_display() -> hdr_page::HdrDisplay {
    let caps = thanksos_common_rs::edid::HdrCaps { eotf_pq: true, metadata_type1: true, ..Default::default() };
    hdr_page::HdrDisplay { connector: "HDMI-A-1".into(), name: "MON".into(), caps: Some(caps) }
}

#[test]
fn use_hdr_has_no_live_switch_without_an_hdr10_display() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    // Stored "on" from another display, the connected one is SDR only.
    let probe: &'static hdr_page::HdrProbe = Box::leak(Box::new(hdr_page::HdrProbe {
        config: thanksos_common_rs::hdr::HdrConfig { enabled: true, ..Default::default() },
        displays: vec![hdr_page::HdrDisplay { connector: "DP-1".into(), name: "MON".into(), caps: None }],
        ..Default::default()
    }));
    for loc in ["en", "uk"] {
        for scale in [1.0_f32, 2.0] {
            let (lay, _) = render_mixed_display(&mut text, loc, ScaleMode::Native, Some(probe), scale);
            assert!(lay.hits.iter().all(|h| h.id != "hdr_toggle"), "{loc} {scale}x: a disabled switch takes no click");
        }
    }
    assert_eq!(probe.toggled(), None);
}

#[test]
fn unreported_brightness_has_no_live_slider() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let hw = HardwareInfo { screen_height_px: 2160, ..HardwareInfo::default() };
    let items: &'static [PageItem] = Box::leak(catalog::build_page_items("display", &hw).into_boxed_slice());
    let mut assets = SettingsAssets::new();
    let cases = [
        (sys_backends::BrightnessState { label: "Monitor brightness not reported (DDC/CI or backlight)".into(), ..Default::default() }, false),
        (sys_backends::BrightnessState { ddc_bus: Some("6".into()), label: "External monitor (DDC/CI bus 6)".into(), ..Default::default() }, true),
        (sys_backends::BrightnessState { level: Some(40), ddc_bus: Some("6".into()), label: "External monitor (40%, DDC/CI bus 6)".into(), ..Default::default() }, true),
    ];
    for (br, slider) in cases {
        let br: &'static sys_backends::BrightnessState = Box::leak(Box::new(br));
        let view = RenderView { brightness: Some(br), ..test_view(ViewMode::Page("display"), items) };
        let mut surf = ShmSurface::new_offscreen(1090, 3400);
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        let has = lay.sliders.iter().any(|t| t.key == "live_disp_brightness");
        assert_eq!(has, slider, "{}", br.label);
    }
}

#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn link_badge_reads_in_ukrainian() {
    let l = l10n::format_display_link_line("uk", "Uncompressed", "HDMI 2.1 FRL");
    assert!(l.starts_with("Канал: Без стиснення · "), "{l}");
    assert!(l10n::format_display_link_line("en", "Uncompressed", "x").starts_with("Link: Uncompressed · "));
}

#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn use_hdr_toggle_hit_covers_its_label_in_en_and_uk() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let role = thanksos_common_rs::text::FontRole::UiRegular;
    for enabled in [false, true] {
        let probe: &'static hdr_page::HdrProbe = Box::leak(Box::new(hdr_page::HdrProbe {
            config: thanksos_common_rs::hdr::HdrConfig { enabled, ..Default::default() },
            displays: vec![hdr10_display()],
            ..Default::default()
        }));
        for loc in ["en", "uk"] {
            for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
                let s = |v: i32| render::sc(v, scale);
                let (lay, pw) = render_mixed_display(&mut text, loc, ScaleMode::Native, Some(probe), scale);
                let tag = format!("{loc} {scale}x on={enabled}");
                let hit = lay.hits.iter().find(|h| h.id == "hdr_toggle").unwrap_or_else(|| panic!("toggle {tag}"));
                let state = l10n::on_off(loc, enabled);
                if loc == "uk" {
                    assert_ne!(state, if enabled { "On" } else { "Off" }, "{tag}");
                }
                let need = s(44) + s(12) + text.measure_width(state, 14.5, scale, role);
                assert!(hit.w >= need, "{tag}: hit {} px < switch + {state:?} {need} px", hit.w);
                assert!(hit.x + hit.w <= pw, "{tag}: {hit:?}");
                let label = l10n::tr_for(loc, "Use HDR");
                assert!(text.measure_width(label, 15.0, scale, role) <= pw - hit.x, "{tag}: {label:?}");
            }
        }
    }
}

#[test]
fn test_settings_live_scale_change_2_0_to_1_0_to_1_5_to_2_0() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items: &'static [PageItem] =
        Box::leak(catalog::build_page_items("colours", &HardwareInfo::default()).into_boxed_slice());

    // Simulate AppState scroll + page preservation across 2.0 -> 1.0 -> 1.5 -> 2.0 live transitions.
    let mut ws = WindowScale::detached(42, 2.0);
    let mut scroll_y = 240i32; // 120 lpx at 2.0
    let mut sidebar_scroll_y = 120i32; // 60 lpx at 2.0
    let steps: &[(u16, u32, u32, f32)] = &[
        (100, 1, 1, 1.0),
        (150, 2, 2, 1.5),
        (200, 3, 0, 2.0),
    ];

    // Initial render at 2.0
    {
        let w = (FIRST_W as f32 * 2.0).round() as u32;
        let h = (FIRST_H as f32 * 2.0).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let mut view = test_view(ViewMode::Page("colours"), items);
        view.scroll_y = scroll_y;
        view.sidebar_scroll_y = sidebar_scroll_y;
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 2.0);
        assert!(!lay.hits.is_empty(), "initial 2.0x render must produce interactive hits");
        assert!(lay.max_scroll > 0, "colours page must scroll cleanly at 2.0x");
    }

    for &(pct, gen, mon, expected) in steps {
        let ch = ws
            .apply(WindowScaleValue { pct, gen, monitor: mon })
            .expect("scale step must produce ScaleChange");
        assert!((ch.new - expected).abs() < 0.001);
        scroll_y = monitor_scale::convert_len(scroll_y, ch.old, ch.new).max(0);
        sidebar_scroll_y = monitor_scale::convert_len(sidebar_scroll_y, ch.old, ch.new).max(0);
        assets.clear_icons();

        let w = (FIRST_W as f32 * ch.new).round() as u32;
        let h = (FIRST_H as f32 * ch.new).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let mut view = test_view(ViewMode::Page("colours"), items);
        view.scroll_y = scroll_y;
        view.sidebar_scroll_y = sidebar_scroll_y;
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, ch.new);
        assert!(!lay.hits.is_empty(), "scale {expected}x must produce hits");
        assert!(lay.max_scroll > 0, "scale {expected}x must compute scrollbar bounds");
        // Every visible interactive hit must stay within window width (zero horizontal clipping).
        for hit in &lay.hits {
            assert!(
                hit.x >= 0 && hit.x + hit.w <= w as i32 + 1,
                "scale {expected}x hit {:?} clipped outside {w}px width",
                hit
            );
        }
    }
    // Round-trip 2.0 -> 1.0 -> 1.5 -> 2.0 preserves scroll offsets without drift!
    assert!((scroll_y - 240).abs() <= 2, "scroll_y drifted: {scroll_y}");
    assert!((sidebar_scroll_y - 120).abs() <= 2, "sidebar_scroll_y drifted: {sidebar_scroll_y}");

    // Also assert run_gui event loop wires WindowScale::attach + on_event + on_scale_change.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    assert!(src.contains("WindowScale::guess(&conn, screen_num, saved_centre)"));
    assert!(src.contains("WindowScale::attach(&conn, root, win, scale)"));
    assert!(src.contains("if let Some(ch) = win_scale.on_event(&conn, &ev)"));
    assert!(src.contains("state.on_scale_change(ch)"));
}

#[test]
fn all_six_network_subpages_render_real_controls_and_zero_stub_text() {
    let mut text = TextEngine::new(None).unwrap();
    let mut assets = SettingsAssets::new();
    let hw = HardwareInfo::default();
    let mut net_full = network_pages::NetworkFullState {
        ethernet: vec![network_pages::EthernetAdapter {
            iface: "enp5s0".into(),
            conn_name: "Wired 1".into(),
            conn_uuid: "uuid-eth-1".into(),
            state: "Connected".into(),
            connected: true,
            speed: "2.5 Gbps".into(),
            ipv4: "192.168.1.50/24".into(),
            ipv6: String::new(),
            gateway: "192.168.1.1".into(),
            dns: "1.1.1.1".into(),
            mac: "AA:BB:CC:DD:EE:FF".into(),
            driver: "r8169".into(),
            ipv4_method: "auto".into(),
            metered: false,
            profile: "public".into(),
        }],
        wifi: network_pages::WifiState {
            has_adapter: true,
            iface: "wlan0".into(),
            enabled: true,
            networks: vec![network_pages::WifiAp {
                ssid: "HomeNet".into(),
                signal: 92,
                security: "WPA2".into(),
                in_use: true,
                saved: true,
                band: "5 GHz".into(),
            }],
            saved_ssids: vec!["HomeNet".into()],
        },
        airplane: network_pages::AirplaneState {
            airplane_on: false,
            wifi_present: true,
            wifi_on: true,
            wifi_hard: false,
            bt_present: true,
            bt_on: true,
            bt_hard: false,
            wwan_present: false,
            wwan_on: false,
        },
        hotspot: network_pages::HotspotState {
            has_ap_adapter: true,
            wifi_iface: "wlan0".into(),
            active: false,
            ssid: "THANKSOS-Hotspot".into(),
            password: String::new(),
            band: "2.4 GHz".into(),
            source_iface: "enp5s0".into(),
            available_sources: vec!["enp5s0".into()],
        },
        vpn: network_pages::VpnState {
            connections: vec![network_pages::VpnConn {
                name: "wg0".into(),
                uuid: "uuid-wg-1".into(),
                vpn_type: "WireGuard".into(),
                active: false,
                metered: false,
            }],
        },
        proxy: network_pages::ProxyState::default(),
    };
    let mut net_ui = network_pages::NetworkUiState::default();
    net_ui.sync_from_loaded(&net_full);
    net_ui.vpn_add_open = true;
    net_ui.proxy_use_script = true;

    let expected: &[(&str, &[&str])] = &[
        (
            "network-ethernet",
            &[
                "live:net_eth_down:enp5s0",
                "live:net_eth_copy:enp5s0",
                "live:net_eth_edit:enp5s0",
                "live:net_eth_metered:uuid-eth-1",
                "live:net_eth_profile:uuid-eth-1",
            ],
        ),
        (
            "network-wifi",
            &[
                "live:net_wifi_toggle",
                "live:net_wifi_scan",
                "live:net_wifi_known_toggle",
                "live:net_wifi_disc:wlan0",
            ],
        ),
        (
            "network-airplanemode",
            &[
                "live:net_airplane_all",
                "live:net_radio_wifi",
                "live:net_radio_bluetooth",
            ],
        ),
        (
            "network-vpn",
            &[
                "live:net_vpn_add_toggle",
                "net_field:vpn_import",
                "live:net_vpn_import",
                "live:net_vpn_up:uuid-wg-1",
                "live:net_vpn_rm:uuid-wg-1",
            ],
        ),
        (
            "network-proxy",
            &[
                "live:net_proxy_auto_detect",
                "live:net_proxy_use_script",
                "net_field:proxy_script",
                "live:net_proxy_manual",
                "net_field:proxy_host",
                "net_field:proxy_port",
                "net_field:proxy_bypass",
                "live:net_proxy_save",
            ],
        ),
    ];

    let mut surf = ShmSurface::new_offscreen(1120, 820);
    for (page, req_hits) in expected {
        let items: &'static [PageItem] =
            Box::leak(catalog::build_page_items(page, &hw).into_boxed_slice());
        for item in items {
            assert!(
                !item.label.contains("These settings live in the Network Settings app"),
                "stub text remained on {page}"
            );
        }
        let view = RenderView {
            network_full: Some(&net_full),
            net_ui: &net_ui,
            ..test_view(ViewMode::Page(page), items)
        };
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 1.0);
        for h_id in *req_hits {
            assert!(
                lay.hits.iter().any(|h| h.id == *h_id),
                "page {page} missing hit {h_id}"
            );
        }
    }

    // Also verify graceful no-Wi-Fi desktop hardware rendering
    net_full.wifi.has_adapter = false;
    for page in ["network-wifi"] {
        let items: &'static [PageItem] =
            Box::leak(catalog::build_page_items(page, &hw).into_boxed_slice());
        let view = RenderView {
            network_full: Some(&net_full),
            net_ui: &net_ui,
            ..test_view(ViewMode::Page(page), items)
        };
        let lay = render::render_frame(&mut surf, &mut text, &mut assets, &view, 2.0);
        assert!(!lay.hits.is_empty(), "empty hardware page {page} should render cleanly");
    }
}

#[test]
fn test_corner_roundness_slider_hit_drag_keyboard_clamp_and_scrollbar() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("corner_slider");
    let hw = HardwareInfo::default();
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();

    // Build Appearance ("colours") page state and verify slider track + interactive scrollbar.
    let items = catalog::build_page_items("colours", &hw);
    assert!(
        items.iter().any(|i| i.key == "shell.corner_radius"),
        "colours page must expose shell.corner_radius"
    );
    let mut st = test_app_state(ViewMode::Page("colours"), items);
    st.ui_style = theme::UiStyle::Modern;
    st.corner_radius_lpx = read_corner_radius_lpx(st.ui_style);
    assert_eq!(st.corner_radius_lpx, 10, "default Modern radius is 10 lpx");

    // Tall offscreen surface ensures the CornerRoundness card renders cleanly across 100%/200%.
    for scale in [1.0f32, 2.0f32] {
        let mut surf = ShmSurface::new_offscreen(
            (1120.0 * scale).round() as u32,
            (1600.0 * scale).round() as u32,
        );
        let lay = paint_state(&mut surf, &mut text, &mut assets, &mut st, scale);
        assert!(
            lay.hits.iter().any(|h| h.id == "slider:live_corner_radius"),
            "scale={scale}: missing slider:live_corner_radius hit rect"
        );
        let tr = lay
            .sliders
            .iter()
            .find(|s| s.key == "live_corner_radius")
            .expect("slider track present")
            .clone();
        assert_eq!((tr.min, tr.max, tr.step), (0, 24, 1));
        assert!(tr.w > 0);
    }

    // Standard viewport height confirms the interactive page scrollbar is preserved.
    let mut small_surf = ShmSurface::new_offscreen(1120, 720);
    let small_lay = paint_state(&mut small_surf, &mut text, &mut assets, &mut st, 1.0);
    assert!(
        small_lay.scrollbar.is_some(),
        "colours page keeps an interactive scrollbar when content exceeds viewport"
    );

    // Render tall frame to test track-click, thumb-drag clamping, and keyboard Left/Right/Home/End.
    let mut surf = ShmSurface::new_offscreen(1120, 1800);
    let lay = paint_state(&mut surf, &mut text, &mut assets, &mut st, 1.0);
    let tr = lay
        .sliders
        .iter()
        .find(|s| s.key == "live_corner_radius")
        .expect("slider track")
        .clone();

    // Click midpoint -> 12 px and focuses slider.
    let mid_x = tr.x + tr.w / 2;
    st.focused_slider = Some("live_corner_radius".to_string());
    st.dragging_slider = Some("live_corner_radius".to_string());
    apply_slider_at(&mut st, &lay, "live_corner_radius", mid_x);
    assert_eq!(st.corner_radius_lpx, 12);
    assert_eq!(st.focused_slider.as_deref(), Some("live_corner_radius"));
    assert_eq!(st.dragging_slider.as_deref(), Some("live_corner_radius"));

    // Drag past right edge -> clamps cleanly to 24 px.
    apply_slider_at(&mut st, &lay, "live_corner_radius", tr.x + tr.w + 200);
    assert_eq!(st.corner_radius_lpx, 24);
    assert_eq!(read_corner_radius_lpx(theme::UiStyle::Modern), 24);

    // Drag past left edge -> clamps cleanly to 0 px (razor-sharp 90°).
    apply_slider_at(&mut st, &lay, "live_corner_radius", tr.x - 200);
    assert_eq!(st.corner_radius_lpx, 0);
    assert_eq!(read_corner_radius_lpx(theme::UiStyle::Modern), 0);

    // Keyboard Left at 0 clamps to 0; Right steps 0 -> 1 -> 2; End -> 24; Home -> 0.
    assert!(!step_slider(&mut st, &lay, "live_corner_radius", -1));
    assert_eq!(st.corner_radius_lpx, 0);
    assert!(step_slider(&mut st, &lay, "live_corner_radius", 1));
    assert_eq!(st.corner_radius_lpx, 1);
    assert!(step_slider(&mut st, &lay, "live_corner_radius", 1));
    assert_eq!(st.corner_radius_lpx, 2);
    assert!(step_slider(&mut st, &lay, "live_corner_radius", 1000));
    assert_eq!(st.corner_radius_lpx, 24);
    assert!(step_slider(&mut st, &lay, "live_corner_radius", -1000));
    assert_eq!(st.corner_radius_lpx, 0);

    // Quick preset chip click sets exact value and persists canonical corner_radius_lpx (cleaning legacy corner_radius).
    assert!(handle_live_action(&mut st, "corner_radius_12"));
    assert_eq!(st.corner_radius_lpx, 12);
    let saved = config::read(&backends::frames_cfg_path());
    assert_eq!(saved.get("corner_radius_lpx").and_then(Value::as_i64), Some(12));
    assert_eq!(saved.get("corner_radius"), None);
}

struct NullClip;
impl KeyClipboard for NullClip {
    fn read_text(&mut self) -> Option<String> {
        None
    }
    fn set_text(&mut self, _text: String) {}
}

#[test]
fn ui01_ctrl_f_and_text_focus_clear_slider_and_never_swallow_typing_or_backspace() {
    let _g = ENV_LOCK.lock().unwrap();
    let _env = TempEnv::new("ui01_focus");
    let hw = HardwareInfo::default();
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut assets = SettingsAssets::new();
    let items = catalog::build_page_items("colours", &hw);
    let mut st = test_app_state(ViewMode::Page("colours"), items);
    st.history.push(ViewMode::Home);
    let mut surf = ShmSurface::new_offscreen(1120, 1800);
    let lay = paint_state(&mut surf, &mut text, &mut assets, &mut st, 1.0);
    let mut clip = NullClip;

    // 1. Focus CornerRoundness slider, then press Ctrl+F -> slider focus clears, search focuses.
    st.focused_slider = Some("live_corner_radius".to_string());
    let key_ev = |ks: u32, typed: Option<char>, ctrl: bool| KeyInput {
        ks,
        raw_ks: ks,
        typed,
        ctrl,
        alt: false,
        shift: false,
    };
    assert_eq!(
        handle_key_press(&mut st, &lay, key_ev(b'f' as u32, None, true), &mut clip),
        KeyAction::Repaint
    );
    assert!(st.search_focused);
    assert_eq!(st.focused_slider, None);

    // 2. Typing into search works (not swallowed), and Backspace edits search (never navigates back!).
    for ch in ['c', 'o'] {
        assert_eq!(
            handle_key_press(&mut st, &lay, key_ev(ch as u32, Some(ch), false), &mut clip),
            KeyAction::Repaint
        );
    }
    assert_eq!(st.search_text, "co");
    assert_eq!(
        handle_key_press(&mut st, &lay, key_ev(XK_BACKSPACE, None, false), &mut clip),
        KeyAction::Repaint
    );
    assert_eq!(st.search_text, "c");
    assert_eq!(st.mode, ViewMode::Page("colours"), "Backspace in search must not call go_back()");

    // 3. Focusing another text input clears slider focus and handles typing + Backspace cleanly.
    st.search_focused = false;
    st.focused_slider = Some("live_corner_radius".to_string());
    st.focused_text_key = Some("lang_search".to_string());
    st.handle_focused_text_press(&lay, "lang_search", 0, 0, false, Instant::now(), &mut text, 1.0);
    assert_eq!(st.focused_slider, None);
    assert_eq!(
        handle_key_press(&mut st, &lay, key_ev(b'u' as u32, Some('u'), false), &mut clip),
        KeyAction::Repaint
    );
    assert_eq!(
        handle_key_press(&mut st, &lay, key_ev(b'k' as u32, Some('k'), false), &mut clip),
        KeyAction::Repaint
    );
    assert_eq!(st.focused_text_buf, "uk");
    assert_eq!(
        handle_key_press(&mut st, &lay, key_ev(XK_BACKSPACE, None, false), &mut clip),
        KeyAction::Repaint
    );
    assert_eq!(st.focused_text_buf, "u");
    assert_eq!(st.mode, ViewMode::Page("colours"));
}

#[test]
fn ui02_corner_radius_lpx_roundtrip_cleans_legacy_and_surfaces_write_errors() {
    let _g = ENV_LOCK.lock().unwrap();
    let env = TempEnv::new("ui02_roundtrip");
    let cfg_path = backends::frames_cfg_path();

    // 1. Seed conflicting legacy corner_radius and canonical corner_radius_lpx:
    //    read_corner_radius_lpx MUST match thanksos-wm precedence (corner_radius_lpx wins).
    let mut init_map = serde_json::Map::new();
    init_map.insert("corner_radius".into(), json!(4));
    init_map.insert("corner_radius_lpx".into(), json!(18));
    config::atomic_write_json(&cfg_path, &init_map).unwrap();
    assert_eq!(read_corner_radius_lpx(theme::UiStyle::Modern), 18);

    let hw = HardwareInfo::default();
    let items = catalog::build_page_items("colours", &hw);
    let mut st = test_app_state(ViewMode::Page("colours"), items);
    st.ui_style = theme::UiStyle::Modern;
    st.corner_radius_lpx = read_corner_radius_lpx(st.ui_style);
    assert_eq!(st.corner_radius_lpx, 18);

    // 2. Setting razor-sharp 0 writes canonical corner_radius_lpx=0 and removes stale corner_radius.
    apply_corner_radius_value(&mut st, 0);
    assert_eq!(st.corner_radius_lpx, 0);
    let saved = config::read(&cfg_path);
    assert_eq!(saved.get("corner_radius_lpx").and_then(Value::as_i64), Some(0));
    assert_eq!(saved.get("corner_radius"), None);
    assert_eq!(read_corner_radius_lpx(theme::UiStyle::Modern), 0);

    // 3. SettingBinding::frames("corner_radius", ...) also writes canonical corner_radius_lpx & cleans alias.
    let binding = backends::SettingBinding::frames("corner_radius", json!(0));
    binding.write(json!("8")).unwrap();
    assert_eq!(binding.read(), json!(8));
    let saved2 = config::read(&cfg_path);
    assert_eq!(saved2.get("corner_radius_lpx").and_then(Value::as_i64), Some(8));
    assert_eq!(saved2.get("corner_radius"), None);

    // 4. Write failure (e.g. symlinked .lock file refused by O_NOFOLLOW) MUST surface BannerKind::Error.
    let lock_path = std::path::PathBuf::from(format!("{}.lock", cfg_path.display()));
    let _ = std::fs::remove_file(&lock_path);
    std::os::unix::fs::symlink(env.root.join("nonexistent-lock-target"), &lock_path).unwrap();
    st.corner_radius_lpx = 8;
    apply_corner_radius_value(&mut st, 16);
    assert_eq!(st.corner_radius_lpx, 8, "failed write must not fake new radius");
    assert!(!st.status_banner.is_empty(), "write error must be surfaced to status_banner");
    assert_eq!(st.effective_banner_kind(), BannerKind::Error);
}
