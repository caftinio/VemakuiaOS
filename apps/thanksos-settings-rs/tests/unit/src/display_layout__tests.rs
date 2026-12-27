// Tests moved from src/display_layout.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::adv_display::DisplayModeEntry;
use std::fs;

#[test]
fn along_never_panics_on_zero_sized_outputs() {
    // `1 - new_i > new_j - 1` used to panic inside `clamp` for a mode-less (0 px) output.
    assert_eq!(along((0, 0), (0, 1080), 0, 0), 0);
    assert_eq!(along((100, 0), (0, 1080), 0, 1), 0);
    assert!((-1079..=-1).contains(&along((500, 1080), (0, 1080), 1080, 0)));
    // Normal sizes still keep at least one shared pixel.
    let v = along((5000, 1080), (0, 1080), 1080, 1080);
    assert!((1 - 1080..=1080 - 1).contains(&v));
}

fn mon(output: &str, (w, h): (u32, u32), scale: f64, (x, y): (i32, i32)) -> Monitor {
    Monitor {
        output: output.into(),
        w,
        h,
        rate: 60.0,
        rotation: "normal".into(),
        primary: x == 0 && y == 0,
        scale,
        rect: Rect { x, y, w: w as i32, h: h as i32 },
    }
}

fn rects(l: &[Monitor]) -> Vec<(i32, i32, i32, i32)> {
    l.iter().map(|m| (m.rect.x, m.rect.y, m.rect.w, m.rect.h)).collect()
}

fn output(m: &Monitor, modes: &[(u32, u32, f64)]) -> DisplayOutput {
    let entry = |&(w, h, rate): &(u32, u32, f64)| DisplayModeEntry {
        w,
        h,
        rate,
        pixel_clock_mhz: 0.0,
        current: false,
        preferred: false,
    };
    DisplayOutput {
        output: m.output.clone(),
        primary: m.primary,
        connection: String::new(),
        rotation: m.rotation.clone(),
        x: m.rect.x,
        y: m.rect.y,
        fb_w: m.rect.w as u32,
        fb_h: m.rect.h as u32,
        width_mm: 0,
        height_mm: 0,
        name: String::new(),
        vrr_range: None,
        edid_bytes: Vec::new(),
        props: Default::default(),
        modes: modes.iter().map(entry).collect(),
        current: Some(entry(&(m.w, m.h, m.rate))),
    }
}

fn off(mut o: DisplayOutput) -> DisplayOutput {
    o.current = None;
    (o.x, o.y, o.fb_w, o.fb_h) = (0, 0, 0, 0);
    o
}

fn info(backend: &str, metamode: &str, outputs: Vec<DisplayOutput>) -> AdvancedDisplayInfo {
    AdvancedDisplayInfo {
        backend: backend.into(),
        has_nvidia_settings: backend == "nvidia",
        outputs,
        rows: vec![adv_display::AdvDisplayRow {
            key: "metamode",
            value: metamode.into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

const UHD: (u32, u32) = (3840, 2160);
const FHD: (u32, u32) = (1920, 1080);

fn fake_root(tag: &str, entries: &[&str]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("thanksos-settings-drv-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for e in entries {
        let p = root.join(e);
        if e.ends_with("version") {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "driver version: test\n").unwrap();
        } else {
            std::fs::create_dir_all(&p).unwrap();
        }
    }
    root
}

#[test]
fn nvidia_output_names_mean_the_nvidia_driver_without_nvidia_drm() {
    // A fresh install: no nvidia-settings (backend "xrandr"), no nvidia_drm module.
    let bare = fake_root("bare", &[]);
    assert_eq!(driver_for_output("xrandr", &["HDMI-0"], &bare), "nvidia");
    assert_eq!(driver_for_output("xrandr", &["DP-0"], &bare), "nvidia");
    assert_eq!(driver_for_output("xrandr", &["DP-2", "DP-0"], &bare), "nvidia");
    assert_eq!(driver_for_output("xrandr", &["DVI-D-0"], &bare), "nvidia");
    // Other drivers' names alone say nothing about the vendor.
    assert_eq!(driver_for_output("xrandr", &["HDMI-1"], &bare), "modesetting");
    assert_eq!(driver_for_output("xrandr", &["HDMI-A-0", "DisplayPort-0"], &bare), "modesetting");
    assert_eq!(driver_for_output("xrandr", &["HDMI-10"], &bare), "modesetting");
    assert_eq!(driver_for_output("nvidia", &[], &bare), "nvidia", "the metamode backend");
    // DP-2 alone is ambiguous: the loaded module or the proc entry decides.
    assert_eq!(driver_for_output("xrandr", &["DP-2"], &bare), "modesetting");
    for (tag, entry) in [
        ("mod", "sys/module/nvidia"),
        ("drm", "sys/module/nvidia_drm"),
        ("proc", "proc/driver/nvidia/version"),
    ] {
        let root = fake_root(tag, &[entry]);
        assert_eq!(driver_for_output("xrandr", &["DP-2"], &root), "nvidia", "{entry}");
        let _ = std::fs::remove_dir_all(&root);
    }
    let amd = fake_root("amd", &["sys/module/amdgpu"]);
    assert_eq!(driver_for_output("xrandr", &["HDMI-A-0"], &amd), "amd");
    let intel = fake_root("intel", &["sys/module/i915"]);
    assert_eq!(driver_for_output("xrandr", &["HDMI-1"], &intel), "intel");
    for r in [bare, amd, intel] {
        let _ = std::fs::remove_dir_all(r);
    }
}

#[test]
fn a_single_monitor_mode_change_asks_for_the_nvidia_xorg_snippet() {
    let bare = fake_root("single", &[]);
    let mut m = mon("HDMI-0", UHD, 2.0, (0, 0));
    m.rate = 144.0;
    m.primary = true;
    m.fit_native();
    let i = info("xrandr", "", vec![output(&m, &[(3840, 2160, 144.0)])]);
    let spec = plan_xorg_sync(std::slice::from_ref(&m), &i, &bare).unwrap().expect("a snippet to write");
    assert_eq!(spec["driver"], "nvidia", "HDMI-0 is the NVIDIA X driver's name");
    let list = spec["monitors"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (&list[0]["output"], &list[0]["width"], &list[0]["height"], &list[0]["rate"], &list[0]["primary"]),
        (&json!("HDMI-0"), &json!(3840), &json!(2160), &json!(144.0), &json!(true))
    );
    // A scaled picture is set up by the session, Xorg cannot start in it.
    let mut scaled = m.clone();
    scaled.rect.w = 1920;
    assert!(plan_xorg_sync(&[scaled], &i, &bare).is_err());
    let _ = std::fs::remove_dir_all(bare);
}

#[test]
fn hybrid_laptop_resolves_per_connector_drm_driver_even_with_nvidia_loaded() {
    use std::os::unix::fs::symlink;
    let root = fake_root("hybrid", &["sys/module/nvidia", "sys/module/nvidia_drm", "sys/module/i915"]);
    let edp = root.join("sys/class/drm/card0-eDP-1/device");
    std::fs::create_dir_all(&edp).unwrap();
    symlink("../../../../bus/pci/drivers/i915", edp.join("driver")).unwrap();
    std::fs::write(root.join("sys/class/drm/card0-eDP-1/status"), "connected\n").unwrap();

    let hdmi_igpu = root.join("sys/class/drm/card0-HDMI-A-1/device");
    std::fs::create_dir_all(&hdmi_igpu).unwrap();
    symlink("../../../../bus/pci/drivers/i915", hdmi_igpu.join("driver")).unwrap();
    std::fs::write(root.join("sys/class/drm/card0-HDMI-A-1/status"), "connected\n").unwrap();

    let dp_dgpu = root.join("sys/class/drm/card1-DP-1/device");
    std::fs::create_dir_all(&dp_dgpu).unwrap();
    symlink("../../../../bus/pci/drivers/nvidia-drm", dp_dgpu.join("driver")).unwrap();
    std::fs::write(root.join("sys/class/drm/card1-DP-1/status"), "connected\n").unwrap();

    // eDP-1 and HDMI-1 are wired to Intel i915, NOT nvidia, despite /sys/module/nvidia being loaded.
    assert_eq!(driver_for_output("xrandr", &["eDP-1"], &root), "intel");
    assert_eq!(driver_for_output("nvidia", &["eDP-1"], &root), "intel");
    assert_eq!(driver_for_output("xrandr", &["HDMI-1"], &root), "intel");
    assert_eq!(driver_for_output("xrandr", &["eDP-1", "HDMI-1"], &root), "intel");
    // DP-1 wired to nvidia-drm resolves to nvidia.
    assert_eq!(driver_for_output("xrandr", &["DP-1"], &root), "nvidia");
    // Mixed iGPU + dGPU outputs fall back to modesetting rather than emitting NVIDIA-only MetaModes.
    assert_eq!(driver_for_output("xrandr", &["eDP-1", "DP-1"], &root), "modesetting");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn keep_changes_saves_without_root_xorg_prompt() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    // Routine resolution / refresh rate / scale changes save to user-space display-mode.json
    // and NEVER nag the user with a root Xorg Polkit prompt during Apply or Keep changes.
    let apply_fn = src.split("fn apply_display_choice(&mut self) {").nth(1).unwrap();
    let apply_fn = &apply_fn[..apply_fn.find("    /// The one scale").unwrap()];
    assert!(
        !apply_fn.contains("sync_xorg_in_background"),
        "apply_display_choice must not trigger root Xorg sync"
    );
    assert!(apply_fn.contains("display_layout::apply("), "all display changes go through Pending Keep/Revert");
    let keep = src.split("fn finish_display(&mut self, keep: bool)").nth(1).unwrap();
    let keep = &keep[..keep.find("    fn ").unwrap()];
    assert!(
        !keep.contains("sync_xorg_in_background"),
        "routine Keep changes must not pop a root Polkit prompt for Hz/resolution changes"
    );
}

#[test]
fn the_background_sync_never_runs_in_tests_and_leaves_no_note() {
    let m = mon("HDMI-0", UHD, 1.0, (0, 0));
    let i = info("xrandr", "", vec![output(&m, &[(3840, 2160, 60.0)])]);
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let w2 = std::sync::Arc::clone(&woke);
    sync_xorg_in_background(&[m], &i, move || w2.store(true, std::sync::atomic::Ordering::SeqCst));
    assert!(!woke.load(std::sync::atomic::Ordering::SeqCst));
    assert!(refusal().is_some());
}

#[test]
fn uhd_at_200_beside_full_hd_at_100() {
    let now = [mon("HDMI-0", UHD, 2.0, (0, 0)), mon("DP-0", FHD, 1.0, (3840, 0))];
    let want = plan(&now).unwrap();
    assert_eq!(global_scale_of(&want), 2.0);
    assert_eq!(rects(&want), [(0, 0, 3840, 2160), (3840, 0, 3840, 2160)]);
    assert_eq!(
        xrandr_args(&want, &now).join(" "),
        "--output HDMI-0 --mode 3840x2160 --rate 60.00 --scale 1x1 --pos 0x0 \
         --output DP-0 --mode 1920x1080 --rate 60.00 --scale 2x2 --filter bilinear --pos 3840x0 \
         --panning 3840x2160+3840+0"
    );
    // The way back switches the panning off again.
    assert!(xrandr_args(&now, &want).join(" ").ends_with("--scale 1x1 --pos 3840x0 --panning 0x0"));
}

#[test]
fn uniform_plan_never_scales_the_main_display() {
    const QHD: (u32, u32) = (2560, 1440);
    // 1440p at 125 % main + 4K at 200 %: the session draws at 125 %, the 4K panel is enlarged.
    let now = [mon("DP-0", QHD, 1.25, (0, 0)), mon("HDMI-0", UHD, 2.0, (2560, 0))];
    let want = plan(&now).unwrap();
    assert_eq!(global_scale_of(&want), 1.25);
    assert_eq!(rects(&want), [(0, 0, 2560, 1440), (2560, 0, 2400, 1350)]);
    assert!(!want[0].scaled());
    let args = xrandr_args(&want, &now).join(" ");
    assert!(args.starts_with("--output DP-0 --mode 2560x1440 --rate 60.00 --scale 1x1 --pos 0x0 --output"), "{args}");
    assert!(args.contains("--filter bilinear"), "1.6x is no whole number: {args}");

    // 1080p at 100 % main + 4K at 200 %: an exact 2x enlargement, drawn with hard pixels.
    let now = [mon("DP-0", FHD, 1.0, (0, 0)), mon("HDMI-0", UHD, 2.0, (1920, 0))];
    let want = plan(&now).unwrap();
    assert_eq!(rects(&want), [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)]);
    let args = xrandr_args(&want, &now).join(" ");
    assert!(args.contains("--output HDMI-0 --mode 3840x2160 --rate 60.00 --scale 0.5x0.5 --filter nearest"), "{args}");
    assert!(integer_upscale(0.5, 0.5) && integer_upscale(1.0 / 3.0, 1.0 / 3.0));
    assert!(!integer_upscale(0.625, 0.625) && !integer_upscale(2.0, 2.0) && !integer_upscale(1.0, 1.0));
}

#[test]
fn the_main_display_is_never_transformed_or_panned() {
    // Even a list that claims the main display is scaled gets 1x1 and no panning for it.
    let mut bad = mon("HDMI-0", UHD, 2.0, (0, 0));
    bad.rect.w = 1920;
    bad.rect.h = 1080;
    assert!(primary_scaled(std::slice::from_ref(&bad)).is_some());
    let args = xrandr_args(std::slice::from_ref(&bad), &[]).join(" ");
    assert_eq!(args, "--output HDMI-0 --mode 3840x2160 --rate 60.00 --scale 1x1 --pos 0x0");
    // Every plan, in both modes and for every pair of scales, leaves it at 1:1.
    for a in SCALES {
        for b in SCALES {
            let now = [mon("A", UHD, a, (0, 0)), mon("B", FHD, b, (3840, 0))];
            for p in [plan(&now), plan_native(&now)] {
                let p = p.unwrap();
                assert!(primary_scaled(&p).is_none(), "{a} {b}");
                let args = xrandr_args(&p, &now);
                let main = args.iter().position(|x| x == "B").unwrap_or(args.len());
                let main_args = args[..main].join(" ");
                assert!(main_args.contains("--scale 1x1") && !main_args.contains("--panning"), "{main_args}");
                assert!(!main_args.contains("--filter"));
            }
        }
    }
}

#[test]
fn native_plan_keeps_every_monitor_one_to_one() {
    let now = [mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.0, (5000, 0))];
    let want = plan_native(&now).unwrap();
    assert_eq!(rects(&want), [(0, 0, 3840, 2160), (3840, 0, 1920, 1080)], "gap closed, nothing scaled");
    assert_eq!(want[1].scale, 1.0, "the scale is kept for THANKSOS drawing");
    assert!(xrandr_args(&want, &now).iter().all(|a| a != "--panning" && a != "--filter"));
    assert_eq!(plan_in(&now, ScaleMode::Native).unwrap(), want);
}

#[test]
fn native_restore_ignores_scales_randr_cannot_show() {
    let a = mon("A", UHD, 2.0, (0, 0));
    let b = mon("B", FHD, 1.0, (3840, 0));
    let saved = |m: &Monitor| Saved {
        output: m.output.clone(), w: m.w, h: m.h, rate: m.rate,
        layout: Some((m.scale, "normal".into(), m.rect.x, m.rect.y)), primary: Some(m.primary),
    };
    let file = [saved(&a), saved(&b)];
    let live = [output(&a, &[(3840, 2160, 60.0)]), output(&b, &[(1920, 1080, 60.0)])];
    // Both shown 1:1, as native mode leaves them: nothing to do at sign-in.
    assert!(already_saved_in(&file, &live, 2.0, ScaleMode::Native).is_some());
    assert!(already_saved_in(&file, &live, 2.0, ScaleMode::Uniform).is_none(), "uniform wants B scaled");
    let r = plan_restore_in(&file, &live, 2.0, ScaleMode::Native).unwrap();
    assert!(r.want.iter().all(|m| !m.scaled()));
}

#[test]
fn the_small_monitor_may_stand_on_any_side() {
    // The big one is the main display wherever it stands.
    let uhd = |x, y| Monitor { primary: true, ..mon("A", UHD, 2.0, (x, y)) };
    let fhd = |x, y| Monitor { primary: false, ..mon("B", FHD, 1.0, (x, y)) };
    let case = |a, b| rects(&plan(&[a, b]).unwrap());
    assert_eq!(case(uhd(1920, 0), fhd(0, 0)), [(3840, 0, 3840, 2160), (0, 0, 3840, 2160)], "left");
    assert_eq!(case(uhd(0, 0), fhd(0, 2160)), [(0, 0, 3840, 2160), (0, 2160, 3840, 2160)], "below");
    assert_eq!(case(uhd(0, 1080), fhd(0, 0)), [(0, 2160, 3840, 2160), (0, 0, 3840, 2160)], "above");
    assert_eq!(case(uhd(0, 0), fhd(3840, 1080)), [(0, 0, 3840, 2160), (3840, 0, 3840, 2160)], "bottoms aligned");
    assert_eq!(case(uhd(0, 0), fhd(5000, 0)), [(0, 0, 3840, 2160), (3840, 0, 3840, 2160)], "gap closed");
}

#[test]
fn one_monitor_and_equal_scales_stay_native() {
    for s in SCALES {
        let one = plan(&[mon("A", (2560, 1440), s, (0, 0))]).unwrap();
        assert_eq!(rects(&one), [(0, 0, 2560, 1440)]);
        assert!(!one[0].scaled());
        let two = plan(&[mon("A", UHD, s, (0, 0)), mon("B", FHD, s, (3840, 0))]).unwrap();
        assert_eq!(rects(&two), [(0, 0, 3840, 2160), (3840, 0, 1920, 1080)]);
        assert!(!xrandr_args(&two, &two).join(" ").contains("panning"));
    }
}

/// Every monitor touches another one along a real edge, none overlap, all start at 0,0.
fn check_closed(l: &[Monitor], what: &str) {
    assert!(!duplicated(l), "overlap: {what} {:?}", rects(l));
    assert_eq!(l.iter().map(|m| m.rect.x).min(), Some(0), "{what}");
    assert_eq!(l.iter().map(|m| m.rect.y).min(), Some(0), "{what}");
    let mut seen = vec![0];
    while let Some(i) = (0..l.len()).find(|&i| {
        !seen.contains(&i)
            && seen.iter().any(|&j| {
                let (x, y) = l[i].rect.shared(l[j].rect);
                (x == 0 && y > 0) || (y == 0 && x > 0)
            })
    }) {
        seen.push(i);
    }
    assert_eq!(seen.len(), l.len(), "unreachable: {what} {:?}", rects(l));
}

#[test]
fn no_gaps_or_overlaps_in_any_combination() {
    // Row, column, L, middle one shifted, 2x2; each with every combination of scales.
    type LayoutSet<'a> = &'a [((u32, u32), (i32, i32))];
    let sets: [LayoutSet<'_>; 6] = [
        &[(UHD, (0, 0)), (FHD, (3840, 300))],
        &[(FHD, (0, 0)), ((2560, 1440), (1920, -200)), ((1366, 768), (4480, 100))],
        &[(FHD, (0, 0)), (FHD, (0, 1080)), (FHD, (0, 2160))],
        &[(FHD, (0, 0)), (FHD, (1920, 0)), ((1280, 1024), (500, 1080))],
        &[((1280, 1024), (0, 0)), (UHD, (1280, 500)), (FHD, (5120, 900))],
        &[(FHD, (0, 0)), (FHD, (1920, 0)), (FHD, (0, 1080)), (FHD, (1920, 1080))],
    ];
    for set in sets {
        let n = SCALES.len().pow(set.len() as u32);
        for combo in (0..n).step_by(if set.len() > 3 { 7 } else { 1 }) {
            let mut c = combo;
            let mut l: Vec<Monitor> = Vec::new();
            for (i, (mode, pos)) in set.iter().enumerate() {
                l.push(mon(&format!("O{i}"), *mode, SCALES[c % SCALES.len()], *pos));
                c /= SCALES.len();
            }
            let what = format!("{:?}", l.iter().map(|m| m.scale).collect::<Vec<_>>());
            let done = plan(&l).unwrap();
            check_closed(&done, &what);
            assert_eq!(plan(&done).unwrap(), done, "planning again moves nothing: {what}");
        }
    }
}

#[test]
fn the_written_factor_gives_exactly_the_planned_size() {
    // What the X server makes of the text: 16.16 fixed point, the size rounded up.
    for panel in [720, 768, 800, 900, 1024, 1050, 1080, 1200, 1280, 1366, 1440, 1600, 1680, 1920, 2160, 2560, 3440, 3840] {
        for g in SCALES {
            for s in SCALES.into_iter().filter(|s| *s <= g) {
                let fb = framebuffer_len(panel, g / s);
                let exact = f64::from(panel) * g / s;
                assert!((f64::from(fb) - exact).abs() < 1.0, "{panel} {g}/{s}: {fb}");
                let text: f64 = factor_text(f64::from(fb) / f64::from(panel)).parse().unwrap();
                assert_eq!(framebuffer_len(panel, text), fb, "{panel} {g}/{s}");
            }
        }
    }
    assert_eq!(framebuffer_len(1920, 2.0 / 1.5), 2560);
    assert_eq!(framebuffer_len(1080, 2.0 / 1.25), 1728);
}

#[test]
fn rotated_monitors_swap_their_sides() {
    let mut b = mon("B", FHD, 1.0, (3840, 0));
    b.rotation = "left".into();
    (b.rect.w, b.rect.h) = (1080, 1920);
    let want = plan(&[mon("A", UHD, 2.0, (0, 0)), b.clone()]).unwrap();
    assert_eq!(rects(&want)[1], (3840, 0, 2160, 3840));
    let args = xrandr_args(&want, &[mon("B", FHD, 1.0, (3840, 0))]).join(" ");
    assert!(args.contains("--mode 1920x1080 --rate 60.00 --rotate left --scale 2x2"), "{args}");
    assert!(!xrandr_args(&want, &[b]).join(" ").contains("--rotate"), "only when it changes");
}

#[test]
fn impossible_requests_are_refused() {
    assert!(plan(&[mon("A", FHD, 1.1, (0, 0))]).is_err());
    assert!(plan(&[mon("A", (0, 0), 1.0, (0, 0))]).is_err());
    let wide = [mon("A", (7680, 4320), 3.0, (0, 0)), mon("B", (7680, 4320), 1.0, (7680, 0)), mon("C", (7680, 4320), 1.0, (15360, 0))];
    assert!(plan(&wide).unwrap_err().contains("larger desktop"));
    assert!(plan(&[]).unwrap().is_empty());
}

#[test]
fn live_scales_are_read_back_from_the_framebuffer() {
    let want = plan(&[mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.25, (3840, 0))]).unwrap();
    let outs: Vec<_> = want.iter().map(|m| output(m, &[(m.w, m.h, 60.0)])).collect();
    assert_eq!(active_monitors(&outs, 2.0), want);
    let text = "Screen 0: minimum 8 x 8, current 7680 x 2160, maximum 32767 x 32767\n\
                DP-0 connected 3840x2160+3840+0 (0x1c0) normal (normal left inverted right x axis y axis) 530mm x 300mm\n\
                \x20 1920x1080 (0x1c0) 148.500MHz +HSync +VSync *current +preferred\n\
                \x20       h: width  1920 start 2008 end 2052 total 2200 skew    0 clock  67.50KHz\n\
                \x20       v: height 1080 start 1084 end 1089 total 1125           clock  60.00Hz\n";
    let live = active_monitors(&adv_display::parse_xrandr(text), 2.0);
    assert_eq!((live[0].scale, live[0].rect), (1.0, Rect { x: 3840, y: 0, w: 3840, h: 2160 }));
}

#[test]
fn nvidia_metamode_scales_with_the_viewport_and_keeps_options() {
    let now = [mon("HDMI-0", UHD, 2.0, (0, 0)), mon("DP-0", FHD, 1.0, (3840, 0))];
    let want = plan(&now).unwrap();
    let live = "id=50, switchable=no, source=nv-control :: DPY-0: 3840x2160_60 @3840x2160 +0+0 \
                {ViewPortIn=3840x2160, ViewPortOut=3840x2160+0+0, AllowGSYNCCompatible=Off}, \
                DPY-3: 1920x1080_60 @1920x1080 +3840+0 {ViewPortIn=1920x1080, ForceCompositionPipeline=On}";
    let i = info("nvidia", live, Vec::new());
    let (prog, args) = command_for(&i, &want, &now);
    assert_eq!((prog.as_str(), args[0].as_str()), ("nvidia-settings", "-a"));
    assert_eq!(
        args[1],
        "CurrentMetaMode=HDMI-0: 3840x2160_60 @3840x2160 +0+0 {ViewPortIn=3840x2160, \
         ViewPortOut=3840x2160+0+0, AllowGSYNCCompatible=Off}, DP-0: 1920x1080_60 @3840x2160 +3840+0 \
         {ViewPortIn=3840x2160, ViewPortOut=1920x1080+0+0, AllowGSYNCCompatible=Off, ForceCompositionPipeline=On}"
    );
    // The way back is the driver's own text, with variable refresh still off everywhere.
    let mut calls = Vec::new();
    let mut run = |p: &str, a: &[String]| {
        calls.push(format!("{p} {}", a.join(" ")));
        Some((0, String::new(), String::new()))
    };
    let p = apply(&i, &want, &now, &mut run, Instant::now()).unwrap().unwrap();
    p.revert(&mut run).unwrap();
    assert!(calls[1].starts_with("nvidia-settings -a CurrentMetaMode=DPY-0: 3840x2160_60"), "{}", calls[1]);
    assert_eq!(calls[1].matches("AllowGSYNCCompatible=Off").count(), 2);
}

/// A main display left GPU-scaled by an older layout (or another tool): "Revert" never brings
/// that back, on NVIDIA nor with RandR.
#[test]
fn revert_never_brings_back_a_scaled_main_display() {
    // A 1080p main display showing a 3840x2160 part of the desktop, B next to it.
    let mut a = mon("A", FHD, 1.0, (0, 0));
    (a.rect.w, a.rect.h) = (3840, 2160);
    let b = mon("B", FHD, 1.0, (3840, 0));
    let now = [a.clone(), b.clone()];
    let want = plan(&now).unwrap();
    assert!(!want[0].scaled());
    // The command "Revert" runs after `want` was applied.
    let revert_of = |i: &AdvancedDisplayInfo| -> String {
        let mut calls = Vec::new();
        let mut run = |p: &str, a: &[String]| {
            calls.push(format!("{p} {}", a.join(" ")));
            Some((0, String::new(), String::new()))
        };
        apply(i, &want, &now, &mut run, Instant::now()).unwrap().unwrap().revert(&mut run).unwrap();
        calls.swap_remove(1)
    };
    let meta = "id=50 :: DPY-0: 1920x1080_60 @3840x2160 +0+0 {ViewPortIn=3840x2160, ViewPortOut=1920x1080+0+0, \
                Dithering=Auto}, DPY-1: 1920x1080_60 @1920x1080 +3840+0 {ViewPortIn=1920x1080, ViewPortOut=1920x1080+0+0}";
    assert_eq!(adv_display::metamode_scaled_at(meta, "A", (0, 0)), Some(true));
    let outs = vec![output(&a, &[(1920, 1080, 60.0)]), output(&b, &[(1920, 1080, 60.0)])];
    let back = revert_of(&info("nvidia", meta, outs.clone()));
    let back = back.strip_prefix("nvidia-settings -a CurrentMetaMode=").unwrap().to_string();
    assert!(back.starts_with("DPY-0: 1920x1080_60 @1920x1080 +0+0 {ViewPortIn=1920x1080, ViewPortOut=1920x1080+0+0, Dithering=Auto"), "{back}");
    assert!(back.contains("DPY-1: 1920x1080_60 @1920x1080 +3840+0 {ViewPortIn=1920x1080"), "the other entry as it was: {back}");
    assert_eq!(adv_display::metamode_scaled_at(&back, "A", (0, 0)), Some(false));

    // A live entry whose size cannot be read: the way back is built from the monitors instead.
    let vague = "DPY-0: nvidia-auto-select @3840x2160 +0+0 {ViewPortIn=3840x2160}, DPY-1: nvidia-auto-select +3840+0";
    let back = revert_of(&info("nvidia", vague, outs));
    assert!(back.contains("A: 1920x1080_60 @1920x1080 +0+0 {ViewPortIn=1920x1080, ViewPortOut=1920x1080+0+0"), "{back}");

    // RandR: 1x1, no filter and no panning for the main display on the way back.
    let back = revert_of(&info("xrandr", "", Vec::new()));
    let main = back.split("--output B").next().unwrap();
    assert_eq!(main.trim(), "xrandr --output A --mode 1920x1080 --rate 60.00 --scale 1x1 --pos 0x0");
}

#[test]
fn a_way_back_that_scales_the_main_display_is_refused() {
    let now = [mon("A", FHD, 1.0, (0, 0)), mon("B", FHD, 1.0, (1920, 0))];
    let nv = |m: &str| ("nvidia-settings".to_string(), vec!["-a".to_string(), format!("CurrentMetaMode={m}")]);
    let scaled = nv("DPY-0: 1920x1080_60 @3840x2160 +0+0 {ViewPortIn=3840x2160, ViewPortOut=1920x1080+0+0}");
    assert!(undo_scales_main(&scaled, &now).is_some());
    let panned = nv("DPY-0: 1920x1080_60 @2560x1440 +0+0 {ViewPortIn=1920x1080, ViewPortOut=1920x1080+0+0}");
    assert!(undo_scales_main(&panned, &now).is_some(), "a panning domain larger than the picture");
    let fine = nv("DPY-0: 1920x1080_60 @1920x1080 +0+0 {ViewPortIn=1920x1080, ViewPortOut=1920x1080+0+0}");
    assert!(undo_scales_main(&fine, &now).is_none());
    // Portrait: ViewPortIn is the upright size, ViewPortOut the panel's.
    let tall = nv("DPY-0: 1920x1080_60 @1080x1920 +0+0 {Rotation=left, ViewPortIn=1080x1920, ViewPortOut=1920x1080+0+0}");
    assert!(undo_scales_main(&tall, &now).is_none());
    let xr = |s: &str| ("xrandr".to_string(), s.split(' ').map(String::from).collect::<Vec<_>>());
    assert!(undo_scales_main(&xr("--output A --mode 1920x1080 --scale 2x2 --output B --mode 1920x1080"), &now).is_some());
    assert!(undo_scales_main(&xr("--output A --mode 1920x1080 --scale 1x1 --filter nearest"), &now).is_some());
    assert!(undo_scales_main(&xr("--output A --mode 1920x1080 --scale 1x1 --panning 0x0 --output B --scale 2x2"), &now).is_none());
}

#[test]
fn sign_in_never_takes_a_scaled_main_display_for_the_saved_one() {
    // Saved: two 1080p monitors at 100 %, both 1:1. Live: the main display carries a 2x2
    // transform; the scale inferred for it is 0.5, which snaps back to 1.0.
    let (a, b) = (mon("A", FHD, 1.0, (0, 0)), mon("B", FHD, 1.0, (3840, 0)));
    let file = [saved(&a), saved(&b)];
    let mut live_a = a.clone();
    (live_a.rect.w, live_a.rect.h) = (3840, 2160);
    let live = [output(&live_a, &[(1920, 1080, 60.0)]), output(&b, &[(1920, 1080, 60.0)])];
    assert_eq!(active_monitors(&live, 1.0)[0].scale, 1.0, "the bookkeeping alone cannot tell");
    for mode in [ScaleMode::Uniform, ScaleMode::Native] {
        assert!(already_saved_in(&file, &live, 1.0, mode).is_none(), "{mode:?}");
        let mut set = |_: f64| -> Result<(), String> { panic!("no fast path") };
        assert!(fast_path(&file, &live, 1.0, mode, false, &mut set).is_none());
    }
    // The restore it falls through to shows the main display 1:1.
    let r = plan_restore_in(&file, &live, 1.0, ScaleMode::Uniform).unwrap();
    assert!(!r.want[0].scaled() && r.want[0].primary);
    assert!(!xrandr_args(&r.want, &r.now).join(" ").contains("--scale 2x2"));
}

#[test]
fn the_main_display_gets_panning_only_to_clear_a_scaled_past() {
    let main = mon("A", FHD, 1.0, (0, 0));
    let other = mon("B", FHD, 1.0, (1920, 0));
    // Never scaled before: no --panning at all.
    let args = xrandr_args(&[main.clone(), other.clone()], &[main.clone(), other.clone()]).join(" ");
    assert!(!args.contains("--panning"), "{args}");
    // Scaled before: exactly `--panning 0x0`, which switches the stale panning off.
    let mut was = main.clone();
    (was.rect.w, was.rect.h) = (3840, 2160);
    let args = xrandr_args(&[main.clone(), other.clone()], &[was, other]);
    let end = args.iter().position(|a| a == "B").unwrap();
    let pans: Vec<&str> = args[..end].windows(2).filter(|w| w[0] == "--panning").map(|w| w[1].as_str()).collect();
    assert_eq!(pans, ["0x0"], "{args:?}");
    assert!(!args[..end].iter().any(|a| a == "--filter"));
}

#[test]
fn countdown_reverts_and_keeping_saves() {
    let dir = std::env::temp_dir().join(format!("thanksos-layout-keep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let file = dir.join("display-mode.json");
    let now = [mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 2.0, (3840, 0))];
    let mut pick = now.to_vec();
    pick[1].scale = 1.0;
    let want = plan(&pick).unwrap();
    let mut calls = Vec::new();
    let mut run = |p: &str, a: &[String]| {
        calls.push(format!("{p} {}", a.join(" ")));
        Some((0, String::new(), String::new()))
    };
    let t = Instant::now();
    let p = apply(&info("xrandr", "", Vec::new()), &want, &now, &mut run, t).unwrap().unwrap();
    assert_eq!(p.seconds_left(t), 15);
    assert_eq!(p.seconds_left(t + Duration::from_millis(14_001)), 1);
    assert_eq!(p.seconds_left(t + REVERT_AFTER), 0);
    assert!(!file.exists(), "nothing is saved before the answer");
    p.revert(&mut run).unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].contains("--output B --mode 1920x1080 --rate 60.00 --scale 1x1 --pos 3840x0 --panning 0x0"));
    assert_eq!(p.keep(&file).unwrap(), 2.0);
    assert_eq!(parse_file(&config::read(&file)).len(), 2);
    // Shown already, refused and missing programs.
    let i = info("xrandr", "", Vec::new());
    let mut never = |_: &str, _: &[String]| -> CmdResult { panic!("nothing to run") };
    assert!(apply(&i, &now, &now, &mut never, t).unwrap().is_none());
    assert!(apply(&i, &want, &now, &mut |_, _| Some((1, String::new(), "xrandr: bad\n".into())), t)
        .is_err_and(|e| e.ends_with("xrandr: bad")));
    assert!(apply(&i, &want, &now, &mut |_, _| None, t).is_err_and(|e| e.contains("not installed")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_real_runner_is_off_in_tests() {
    assert!(refusal().is_some());
    let (rc, _, why) = live_run("xrandr", &["--version".into()]).unwrap();
    assert!(rc != 0 && why.starts_with("Dry-run"));
    assert!(apply_saved(false).starts_with("Refused: Dry-run"));
}

#[test]
fn saved_file_round_trip_old_format_and_absent_monitors() {
    let dir = std::env::temp_dir().join(format!("thanksos-layout-save-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("display-mode.json");
    fs::write(&file, r#"{"backend":"nvidia","output":"HDMI-0","w":3840,"h":2160,"rate":144.0,"metamode":"DPY-0: x","mine":1}"#).unwrap();
    let old = parse_file(&config::read(&file));
    assert_eq!((old.len(), &old[0].layout, old[0].rate), (1, &None, 144.0));

    let want = plan(&[mon("HDMI-0", UHD, 2.0, (0, 0)), mon("DP-0", FHD, 1.0, (3840, 0))]).unwrap();
    save(&file, "nvidia", &want).unwrap();
    let data = config::read(&file);
    assert_eq!((&data["output"], &data["w"], &data["rate"], &data["global_scale"]), (&json!("HDMI-0"), &json!(3840), &json!(60.0), &json!(2.0)));
    assert!(!data.contains_key("metamode"), "it described the old mode");
    assert_eq!(data["mine"], 1);
    assert_eq!(parse_file(&data)[1].layout, Some((1.0, "normal".into(), 3840, 0)));

    // Undocked: the other monitor alone, at the origin. The docked places survive.
    let mut alone = want[1].clone();
    (alone.rect, alone.scale, alone.primary) = (Rect { x: 0, y: 0, w: 1920, h: 1080 }, 1.25, true);
    save(&file, "xrandr", &[alone]).unwrap();
    let data = config::read(&file);
    assert_eq!(data["output"], "DP-0");
    let l = parse_file(&data);
    assert_eq!(l.iter().find(|s| s.output == "DP-0").unwrap().layout, Some((1.25, "normal".into(), 3840, 0)));
    assert_eq!(l.iter().find(|s| s.output == "HDMI-0").unwrap().layout, Some((2.0, "normal".into(), 0, 0)));
    assert!(save(&file, "xrandr", &[]).is_err());

    for bad in [
        r#"{"output":"A","w":0,"h":1,"rate":60}"#,
        r#"{"output":" ","w":1,"h":1,"rate":60}"#,
        r#"{"w":1}"#,
        r#"{"output":"A","w":1920,"h":1080,"rate":1e9}"#,
        r#"{"output":"A","w":1920,"h":1080,"rate":0}"#,
    ] {
        assert!(parse_file(serde_json::from_str::<Value>(bad).unwrap().as_object().unwrap()).is_empty(), "{bad}");
    }
    let fast = parse_file(serde_json::from_str::<Value>(r#"{"output":"A","w":1920,"h":1080,"rate":1024.0}"#).unwrap().as_object().unwrap());
    assert_eq!(fast.first().map(|s| s.rate), Some(1024.0));
    fs::remove_dir_all(&dir).unwrap();
}

fn saved(m: &Monitor) -> Saved {
    Saved {
        output: m.output.clone(),
        w: m.w,
        h: m.h,
        rate: m.rate,
        layout: Some((m.scale, m.rotation.clone(), m.rect.x, m.rect.y)),
        primary: Some(m.primary),
    }
}

#[test]
fn restore_brings_back_the_layout_once() {
    let (a, b) = (mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.0, (3840, 0)));
    let kept = plan(&[a.clone(), b.clone()]).unwrap();
    let file: Vec<Saved> = kept.iter().map(saved).collect();
    // Freshly started X server: 60 Hz, everything 1x1.
    let outs = vec![output(&a, &[(3840, 2160, 60.0)]), output(&b, &[(1920, 1080, 60.0), (1920, 1080, 144.0)])];
    let r = plan_restore(&file, &outs, 2.0).unwrap();
    assert_eq!((&r.want, r.scale), (&kept, Some(2.0)));

    let mut calls = Vec::new();
    let mut scales = Vec::new();
    let mut run = |_: &str, a: &[String]| {
        calls.push(a.join(" "));
        Some((0, String::new(), String::new()))
    };
    let mut set = |s: f64| {
        scales.push(s);
        Ok(())
    };
    let i = info("xrandr", "", outs);
    assert!(restore(&i, &file, 2.0, ScaleMode::Uniform, true, &mut run, &mut set).contains("xrandr --output A"));
    assert!(restore(&i, &file, 2.0, ScaleMode::Uniform, false, &mut run, &mut set).starts_with("Applied 3840x2160"));
    // Now everything matches: not one more call.
    let i = info("xrandr", "", kept.iter().map(|m| output(m, &[(m.w, m.h, 60.0)])).collect());
    assert!(restore(&i, &file, 2.0, ScaleMode::Uniform, false, &mut run, &mut set).starts_with("Already at saved display mode"));
    assert_eq!((calls.len(), scales), (1, vec![2.0, 2.0]));
}

#[test]
fn restore_with_other_monitors_connected() {
    let (a, b) = (mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.0, (3840, 0)));
    let file: Vec<Saved> = plan(&[a.clone(), b.clone()]).unwrap().iter().map(saved).collect();
    let fhd = [(1920, 1080, 60.0)];
    // Only the small one is left: native pixels and its own scale for the session.
    let mut alone = b.clone();
    alone.rect.x = 0;
    let r = plan_restore(&file, &[output(&alone, &fhd)], 2.0).unwrap();
    assert_eq!((rects(&r.want), r.scale), (vec![(0, 0, 1920, 1080)], Some(1.0)));
    // Nobody known is connected.
    let c = mon("C", FHD, 2.0, (0, 0));
    assert!(plan_restore(&file, &[output(&c, &fhd)], 2.0).unwrap_err().contains("A, B is disconnected"));
    // A mode the monitor does not have.
    assert!(plan_restore(&file[..1], &[output(&a, &fhd)], 2.0).unwrap_err().contains("not offered by A"));
    // One monitor saved, a new one on its left: only the refresh rate of the saved one changes.
    let (new, mut a2) = (mon("N", FHD, 2.0, (0, 0)), a.clone());
    a2.rect.x = 1920;
    let mut one = saved(&a);
    one.rate = 144.0;
    let r = plan_restore(&[one.clone()], &[output(&new, &fhd), output(&a2, &[(3840, 2160, 144.0)])], 2.0).unwrap();
    assert_eq!(rects(&r.want), rects(&r.now));
    assert_eq!((r.want[1].rate, r.scale), (144.0, None));
    // The saved monitor is connected but off, and nothing else is there.
    let r = plan_restore(&[one], &[off(output(&a, &[(3840, 2160, 144.0)]))], 2.0).unwrap();
    assert_eq!((rects(&r.want), r.now.len()), (vec![(0, 0, 3840, 2160)], 0));
    // Duplicated displays are left on top of each other.
    let twin = mon("B", FHD, 2.0, (0, 0));
    let first = mon("A", FHD, 2.0, (0, 0));
    let outs = [output(&first, &fhd), output(&twin, &fhd)];
    let r = plan_restore(&[saved(&first), saved(&twin)], &outs, 2.0).unwrap();
    assert!(matches(&r.want, &r.now) && r.scale.is_none());
}

#[test]
fn a_single_monitor_follows_scale_json() {
    let mut s = saved(&mon("A", UHD, 1.5, (0, 0)));
    s.rate = 60.0;
    let r = plan_restore(&[s], &[output(&mon("A", UHD, 2.0, (0, 0)), &[(3840, 2160, 60.0)])], 2.0).unwrap();
    assert_eq!((r.want[0].scale, r.scale), (2.0, None));
    assert!(matches(&r.want, &r.now), "no call at all");
}

#[test]
fn xorg_already_at_144_means_no_xrandr_call_at_all() {
    // Xorg started at 143.99 Hz from 25-thanksos-display.conf; the file says 144.
    let mut a = mon("HDMI-0", UHD, 2.0, (0, 0));
    a.rate = 143.99;
    let mut s = saved(&a);
    s.rate = 144.0;
    let outs = vec![output(&a, &[(3840, 2160, 60.0), (3840, 2160, 143.99)])];
    let mut calls = 0;
    let mut run = |_: &str, _: &[String]| {
        calls += 1;
        Some((0, String::new(), String::new()))
    };
    let mut scales = Vec::new();
    let mut set = |v: f64| {
        scales.push(v);
        Ok(())
    };
    for nv in ["nvidia", "xrandr"] {
        let i = info(nv, "HDMI-0: 3840x2160_144 +0+0", outs.clone());
        let msg = restore(&i, std::slice::from_ref(&s), 2.0, ScaleMode::Uniform, false, &mut run, &mut set);
        assert!(msg.starts_with("Already at saved display mode (3840x2160 at") && msg.contains("zero HDMI re-sync"), "{msg}");
        let dry = restore(&i, std::slice::from_ref(&s), 2.0, ScaleMode::Uniform, true, &mut run, &mut set);
        assert!(dry.starts_with("Dry run: already at saved display mode"), "{dry}");
    }
    assert_eq!((calls, scales.len()), (0, 0), "one monitor alone never touches scale.json either");
    // Within 0.6 Hz only: Xorg at 60 Hz still gets the switch.
    a.rate = 60.0;
    assert!(already_saved(std::slice::from_ref(&s), &[output(&a, &[(3840, 2160, 60.0)])], 2.0).is_none());
    a.rate = 144.55;
    assert!(already_saved(std::slice::from_ref(&s), &[output(&a, &[(3840, 2160, 144.55)])], 2.0).is_some());
}

#[test]
fn the_fast_path_needs_every_detail_to_match() {
    let (a, b) = (mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.0, (3840, 0)));
    let kept = plan(&[a.clone(), b.clone()]).unwrap();
    let file: Vec<Saved> = kept.iter().map(saved).collect();
    let live = |l: &[Monitor]| -> Vec<DisplayOutput> { l.iter().map(|m| output(m, &[(m.w, m.h, m.rate)])).collect() };
    // All as kept: the scale of the file is set (no mode switch), even from another session scale.
    let (now, scale) = already_saved(&file, &live(&kept), 1.0).unwrap();
    assert_eq!((now.len(), scale), (2, Some(2.0)));
    let mut set_to = Vec::new();
    let mut set = |v: f64| {
        set_to.push(v);
        Ok(())
    };
    assert!(fast_path(&file, &live(&kept), 1.0, ScaleMode::Uniform, false, &mut set).is_some());
    assert_eq!(set_to, vec![2.0]);
    // Each difference sends it down the normal path.
    let differ = |f: &dyn Fn(&mut Vec<Monitor>)| {
        let mut l = kept.clone();
        f(&mut l);
        already_saved(&file, &live(&l), 2.0).is_none()
    };
    assert!(differ(&|l| l[1].rect.x += 1));
    assert!(differ(&|l| l[0].rect.y = 10));
    assert!(differ(&|l| l[1].rate = 144.0));
    assert!(differ(&|l| (l[0].w, l[0].h) = (2560, 1440)));
    assert!(differ(&|l| (l[0].primary, l[1].primary) = (false, true)));
    assert!(differ(&|l| l[1].rotation = "left".into()));
    assert!(differ(&|l| l[1].fit_native())); // B no longer scaled
    assert!(differ(&|l| {
        l.pop();
    }));
    assert!(differ(&|l| l.push(mon("C", FHD, 1.0, (0, 2160)))));
    // A saved monitor that is connected but off.
    let mut outs = live(&kept);
    outs[1] = off(outs[1].clone());
    assert!(already_saved(&file, &outs, 2.0).is_none());
    // A single monitor shown scaled is not "as saved".
    let mut one = mon("A", UHD, 2.0, (0, 0));
    let s = saved(&one);
    one.rect.w = 1920;
    one.rect.h = 1080;
    assert!(already_saved(&[s], &live(&[one]), 2.0).is_none());
    // Old files without primary flags or places still match.
    let mut old = saved(&a);
    (old.layout, old.primary) = (None, None);
    assert!(already_saved(&[old], &live(&[a]), 2.0).is_some());
}

#[test]
fn xorg_spec_lists_native_monitors_only() {
    let (a, mut b) = (mon("HDMI-0", UHD, 2.0, (0, 0)), mon("DP-2", FHD, 2.0, (3840, 0)));
    b.rate = 143.996;
    b.rotation = "left".into();
    b.fit_native();
    let v = xorg_spec(&[a.clone(), b.clone()], "nvidia", true).unwrap();
    assert_eq!(v, json!({
        "driver": "nvidia", "allow_gsync_compatible": false,
        "monitors": [
            {"output": "HDMI-0", "width": 3840, "height": 2160, "rate": 60.0, "x": 0, "y": 0, "primary": true, "rotation": "normal"},
            {"output": "DP-2", "width": 1920, "height": 1080, "rate": 144.0, "x": 3840, "y": 0, "primary": false, "rotation": "left"},
        ],
    }));
    // G-SYNC is never forced on, and only NVIDIA hears about it.
    assert!(xorg_spec(std::slice::from_ref(&a), "amd", true).unwrap().get("allow_gsync_compatible").is_none());
    assert!(xorg_spec(std::slice::from_ref(&a), "nvidia", false).unwrap().get("allow_gsync_compatible").is_none());
    // Without a primary the first one is.
    let mut c = b.clone();
    c.primary = false;
    let mut d = a.clone();
    d.primary = false;
    assert_eq!(xorg_spec(&[d, c], "intel", false).unwrap()["monitors"][0]["primary"], json!(true));
    // Scaled or duplicated arrangements stay with the session.
    let kept = plan(&[mon("A", UHD, 2.0, (0, 0)), mon("B", FHD, 1.0, (3840, 0))]).unwrap();
    assert!(xorg_spec(&kept, "nvidia", false).unwrap_err().contains("scaled"));
    assert!(xorg_spec(&[mon("A", FHD, 1.0, (0, 0)), mon("B", FHD, 1.0, (0, 0))], "amd", false).is_err());
    assert!(xorg_spec(&[], "amd", false).is_err());
    // The saved file gives the same list, in both modes.
    let file: Vec<Saved> = [a.clone(), b.clone()].iter().map(saved).collect();
    assert_eq!(monitors_of_saved(&file, ScaleMode::Uniform), vec![a.clone(), b.clone()]);
    assert_eq!(monitors_of_saved(&file, ScaleMode::Native), vec![a.clone(), b.clone()]);
    // Mixed scales: GPU-scaled in uniform mode (the session sets that up), 1:1 in native mode,
    // where Xorg can start in the saved mode by itself.
    let mixed: Vec<Saved> = kept.iter().map(saved).collect();
    assert!(xorg_spec(&monitors_of_saved(&mixed, ScaleMode::Uniform), "nvidia", false).unwrap_err().contains("scaled"));
    let native = monitors_of_saved(&mixed, ScaleMode::Native);
    assert!(native.iter().all(|m| !m.scaled()));
    assert!(xorg_spec(&native, "nvidia", false).is_ok());
    let mut old = saved(&a);
    (old.layout, old.primary) = (None, None);
    assert!(monitors_of_saved(&[old], ScaleMode::Native)[0].primary);
}

#[test]
fn xorg_sync_never_calls_the_helper_in_tests() {
    let v = xorg_spec(&[mon("HDMI-0", UHD, 2.0, (0, 0))], "nvidia", true).unwrap();
    let msg = sync_xorg(&v, false).unwrap();
    assert!(msg.starts_with("Dry-run: would call io.github.thanksos.Gpu1.ApplyDisplayXorg("), "{msg}");
    assert!(msg.contains(r#""output":"HDMI-0""#));
    assert_eq!(gvariant_text(r#"{"a":"it's \ ok"}"#), r#"'{"a":"it\'s \\ ok"}'"#);
}
