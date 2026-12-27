// Tests moved from src/mouse_esports.rs (module `tests`). Compiled only in test builds.
use super::*;

const MS: u64 = 1_000_000;

/// Simulate a stroke at `speed` counts/ms with pointer gain `gain(speed)`.
fn stroke(f: &mut FlatnessTracker, t0: u64, speed: f64, ms: u64, gain: f64) -> u64 {
    let mut t = t0;
    let (mut x, mut y) = (100.0, 100.0);
    f.on_pointer(t, x, y);
    for _ in 0..ms {
        t += MS;
        let d = speed; // counts this millisecond, diagonal 3:4
        let (dx, dy) = (d * 0.6, d * 0.8);
        f.on_raw(dx, dy);
        x += dx * gain;
        y += dy * gain;
        f.on_pointer(t, x, y);
    }
    f.break_segment();
    t
}

#[test]
fn flat_pointer_is_verified_and_accel_is_caught() {
    let mut f = FlatnessTracker::default();
    assert!(matches!(f.verdict(true, 0.0), FlatVerdict::Collecting { slow: 0, fast: 0 }));
    assert_eq!(f.verdict(true, 0.0).label(), "Sweep slowly, then flick fast inside the pad...");
    let t = stroke(&mut f, 0, 1.0, 100, 1.0);
    stroke(&mut f, t + 500 * MS, 20.0, 100, 1.0);
    assert!(f.slow.n >= FLAT_MIN_SAMPLES && f.fast.n >= FLAT_MIN_SAMPLES);
    let v = f.verdict(true, 0.0);
    assert!(matches!(v, FlatVerdict::Verified { .. }), "{v:?}");
    assert_eq!(v.label(), "VERIFIED 1:1 FLAT \u{2014} ZERO ACCEL");
    // Same samples but libinput says the speed is scaled.
    assert!(matches!(f.verdict(true, 0.4), FlatVerdict::Scaled { .. }));
    // Profile adaptive is never "verified".
    assert!(matches!(f.verdict(false, 0.0), FlatVerdict::Accel { .. }));

    // Accelerated: fast strokes move the pointer 1.6x further.
    let mut a = FlatnessTracker::default();
    let t = stroke(&mut a, 0, 1.0, 100, 0.9);
    stroke(&mut a, t + 500 * MS, 20.0, 100, 1.6);
    match a.verdict(true, 0.0) {
        FlatVerdict::Accel { ratio } => assert!((ratio - 1.6 / 0.9).abs() < 0.02, "{ratio}"),
        v => panic!("expected accel, got {v:?}"),
    }
    assert!(a.verdict(true, 0.0).label().starts_with("ACCELERATION DETECTED (Fast/Slow = 1.78x)"));

    // Flat but scaled by a constant (speed slider moved): ratio 1, gain 0.5.
    let mut s = FlatnessTracker::default();
    let t = stroke(&mut s, 0, 1.0, 100, 0.5);
    stroke(&mut s, t + 500 * MS, 20.0, 100, 0.5);
    assert_eq!(s.verdict(true, 0.0).label(), "SPEED SCALED (Gain = 0.50x)");

    f.reset();
    assert_eq!(f.slow, GainBucket::default());
}

#[test]
fn flatness_segments_ignore_pauses_and_middle_speeds() {
    let mut f = FlatnessTracker::default();
    f.on_raw(5.0, 5.0); // before any pointer event: ignored
    assert!(f.on_pointer(0, 0.0, 0.0).is_none());
    f.on_raw(1.0, 0.0);
    assert!(f.on_pointer(2 * MS, 1.0, 0.0).is_none(), "segment too short");
    f.on_raw(4.0, 0.0);
    assert_eq!(f.on_pointer(6 * MS, 5.0, 0.0), Some(SpeedBucket::Slow));
    f.on_raw(100.0, 0.0);
    assert!(f.on_pointer(200 * MS, 105.0, 0.0).is_none(), "pause");
    f.on_raw(25.0, 0.0);
    assert_eq!(f.on_pointer(205 * MS, 130.0, 0.0), Some(SpeedBucket::Middle));
    assert_eq!(f.slow.n, 1);
    assert_eq!(f.fast.n, 0);
}

#[test]
fn back_and_forth_flicks_still_count_as_fast() {
    let mut f = FlatnessTracker::default();
    let mut t = 0;
    let mut x = 500.0;
    f.on_pointer(t, x, 100.0);
    for i in 0..120 {
        let d = if (i / 3) % 2 == 0 { 25.0 } else { -25.0 };
        t += MS;
        f.on_raw(d, 0.0);
        x += d;
        f.on_pointer(t, x, 100.0);
    }
    assert!(f.fast.n >= 20, "fast samples {}", f.fast.n);
    assert!((f.fast.gain().unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(f.last_raw, (-25.0, 0.0));
    assert_eq!(f.last_ptr, (-25.0, 0.0));
}

#[test]
fn raw_valuators_follow_the_mask() {
    assert_eq!(raw_xy_from_mask(&[0b11], &[3.0, -4.0]), (3.0, -4.0));
    assert_eq!(raw_xy_from_mask(&[0b10], &[-7.0]), (0.0, -7.0));
    assert_eq!(raw_xy_from_mask(&[0b01], &[2.5]), (2.5, 0.0));
    assert_eq!(raw_xy_from_mask(&[0b1111], &[1.0, 2.0, 9.0, 9.0]), (1.0, 2.0));
    assert_eq!(raw_xy_from_mask(&[0b1100], &[9.0, 9.0]), (0.0, 0.0));
    assert_eq!(raw_xy_from_mask(&[], &[]), (0.0, 0.0));
    let v = xinput::Fp3232 { integral: -2, frac: 1 << 31 };
    assert_eq!(fp3232(&v), -1.5);
    assert_eq!(fp1616(3 << 16 | 0x8000), 3.5);
}

fn tmp(tag: &str) -> PathBuf {
    let p = env::temp_dir().join(format!("thanksos-esports-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

#[test]
fn usb_scan_finds_mice_receivers_and_hidraw() {
    let root = tmp("usb");
    let devs = root.join("sys/bus/usb/devices");
    // 1-2: boot-protocol mouse on a full-speed bus, autosuspend on.
    let d = devs.join("1-2");
    write(&d.join("idVendor"), "1234\n");
    write(&d.join("idProduct"), "0001\n");
    write(&d.join("manufacturer"), "Example\n");
    write(&d.join("product"), "Example Optical Mouse\n");
    write(&d.join("speed"), "12\n");
    write(&d.join("power/control"), "auto\n");
    write(&d.join("1-2:1.0/bInterfaceClass"), "03\n");
    write(&d.join("1-2:1.0/bInterfaceProtocol"), "02\n");
    write(&d.join("1-2:1.0/0003:1234:0001.0001/hidraw/hidraw3/dev"), "241:3\n");
    // 3-1: report-protocol high-rate receiver, found via REL_X/REL_Y.
    let r = devs.join("3-1");
    write(&r.join("idVendor"), "abcd\n");
    write(&r.join("idProduct"), "8000\n");
    write(&r.join("product"), "Wireless Receiver\n");
    write(&r.join("speed"), "480\n");
    write(&r.join("power/control"), "on\n");
    write(&r.join("3-1:1.0/bInterfaceClass"), "03\n");
    write(&r.join("3-1:1.0/bInterfaceProtocol"), "00\n");
    write(&r.join("3-1:1.0/0003:ABCD:8000.0002/input/input9/capabilities/rel"), "1943\n");
    write(&r.join("3-1:1.0/0003:ABCD:8000.0002/hidraw/hidraw5/dev"), "241:5\n");
    write(&r.join("3-1:1.1/bInterfaceClass"), "03\n");
    write(&r.join("3-1:1.1/0003:ABCD:8000.0003/hidraw/hidraw6/dev"), "241:6\n");
    // 2-1: keyboard only (no REL_X/REL_Y), and a hub.
    let k = devs.join("2-1");
    write(&k.join("idVendor"), "5555\n");
    write(&k.join("idProduct"), "0002\n");
    write(&k.join("speed"), "12\n");
    write(&k.join("2-1:1.0/bInterfaceClass"), "03\n");
    write(&k.join("2-1:1.0/bInterfaceProtocol"), "01\n");
    write(&k.join("2-1:1.0/0003:5555:0002.0004/input/input2/capabilities/rel"), "1040\n");
    write(&devs.join("usb1/idVendor"), "1d6b\n");
    write(&devs.join("usb1/1-0:1.0/bInterfaceClass"), "09\n");

    let mice = scan_usb_mice(&root);
    assert_eq!(mice.len(), 2, "{mice:?}");
    assert_eq!(mice[0].sysname, "3-1", "fastest bus first");
    assert_eq!(mice[0].vid_pid(), "abcd:8000");
    assert_eq!(mice[0].display_name(), "Wireless Receiver");
    assert_eq!(mice[0].hidraw, vec!["hidraw5".to_string(), "hidraw6".to_string()]);
    assert_eq!(mice[0].bus().0, BusClass::High);
    assert_eq!(mice[0].bus().1, "480 Mbps (USB 2.0 High-Speed)");
    assert_eq!(mice[0].power_control.as_deref(), Some("on"));
    assert_eq!(mice[1].display_name(), "Example Optical Mouse");
    assert_eq!(mice[1].bus().0, BusClass::Full);
    assert!(mice[1].bus().1.contains("capped at 1000 Hz"));
    assert_eq!(mice[1].power_control.as_deref(), Some("auto"));

    // hidraw access through <root>/dev
    write(&root.join("dev/hidraw5"), "");
    write(&root.join("dev/hidraw6"), "");
    assert_eq!(hidraw_access(&root, &mice[0].hidraw), HidrawAccess::Ready);
    assert_eq!(
        hidraw_access(&root, &["hidraw5".into(), "hidraw99".into()]),
        HidrawAccess::Partial { ok: 1, total: 2 }
    );
    assert_eq!(hidraw_access(&root, &mice[1].hidraw), HidrawAccess::Denied);
    assert_eq!(hidraw_access(&root, &[]), HidrawAccess::NoNodes);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn bus_speed_and_rel_caps() {
    assert_eq!(classify_usb_speed("5000").0, BusClass::Super);
    assert_eq!(classify_usb_speed("480").0, BusClass::High);
    assert_eq!(classify_usb_speed("12").0, BusClass::Full);
    assert_eq!(classify_usb_speed("1.5").0, BusClass::Low);
    assert!(classify_usb_speed("1.5").1.contains("125 Hz"));
    assert_eq!(classify_usb_speed("").0, BusClass::Unknown);
    assert!(rel_caps_have_xy("103"));
    assert!(rel_caps_have_xy("0 1943"));
    assert!(!rel_caps_have_xy("1040"));
    assert!(!rel_caps_have_xy(""));
}

#[test]
fn accel_status_from_libinput_props() {
    assert!(profile_is_flat("0, 1, 0"));
    assert!(profile_is_flat("0, 1"));
    assert!(!profile_is_flat("1, 0, 0"));
    assert!(!profile_is_flat("0, 0, 1"));
    let flat = AccelStatus::from_props(&[
        (Some("0, 1, 0".into()), Some("0.000000".into())),
        (Some("0, 1".into()), Some("-0.000000".into())),
    ]);
    assert!(flat.is_pure_flat());
    let mixed = AccelStatus::from_props(&[
        (Some("0, 1, 0".into()), Some("0.000000".into())),
        (Some("1, 0, 0".into()), Some("0.400000".into())),
    ]);
    assert_eq!(mixed.flat, 1);
    assert!(!mixed.all_flat());
    assert!((mixed.max_abs_speed - 0.4).abs() < 1e-9);
    let scaled = AccelStatus::from_props(&[(Some("0, 1, 0".into()), Some("-0.2".into()))]);
    assert!(scaled.all_flat() && !scaled.is_pure_flat());
    assert!(!AccelStatus::default().is_pure_flat());
}

#[test]
fn force_pure_flat_is_a_dry_run_in_tests() {
    env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
    let msg = force_pure_flat().unwrap();
    assert!(msg.starts_with("Dry-run"), "{msg}");
}

#[test]
fn live_data_only_counts_pointer_inside_the_pad() {
    let mut d = LiveData {
        pad: Some((100, 100, 200, 100)),
        ..LiveData::default()
    };
    d.on_pointer(0, 10.0, 10.0);
    assert!(d.trail.is_empty());
    d.on_pointer(MS, 150.0, 150.0);
    d.on_raw(2 * MS, 3.0, 0.0);
    d.on_pointer(7 * MS, 153.0, 150.0);
    assert_eq!(d.trail.len(), 2);
    assert_eq!(d.flat.slow.n, 1);
    assert_eq!(d.poll.packets(), 1);
    d.reset_tests();
    assert!(d.trail.is_empty());
    assert_eq!(d.poll.packets(), 0);
}

#[ignore = "locale pack cut"]
#[test]
fn spotter_scroll_row_is_green_only_while_the_wheel_helper_works() {
    let hw = |active: bool, status: &str, paste: bool| EsportsHw {
        mice: Vec::new(),
        accel: AccelStatus::default(),
        hidraw: HidrawAccess::NoNodes,
        scroll_ok: active,
        scroll_active: active,
        scroll_status: status.into(),
        middle_paste: paste,
    };
    let running = hw(true, "Helper running \u{00b7} 3 lines/notch \u{00b7} driver patched", false);
    assert_eq!(scroll_paste_row("en", &running), ("Helper running \u{00b7} paste off".to_string(), true));
    let (uk, good) = scroll_paste_row("uk", &running);
    assert!(good && uk.starts_with("Помічник працює"), "{uk}");
    assert!(!scroll_paste_row("en", &hw(true, "Helper running \u{00b7} 3 lines/notch", true)).1, "paste on warns");
    let (txt, good) = scroll_paste_row("en", &hw(false, "Wheel helper (thanksos-scroll-watch) is not installed", false));
    assert!(!good && txt.starts_with("Wheel helper (thanksos-scroll-watch) is not installed"), "{txt}");
    let (uk, _) = scroll_paste_row("uk", &hw(false, "Wheel helper (thanksos-scroll-watch) is not installed", false));
    assert!(uk.contains("не встановлено"), "{uk}");
    assert!(!scroll_paste_row("en", &hw(false, "Wheel scaling is off (1 step per notch)", false)).1);
}

/// Every rule the verifier box keeps, whatever the scale, width and labels.
fn assert_verifier_geom(g: &EspGeom, scale: f32, tag: &str) {
    let gap = sc(6, scale);
    let vb = g.verifier_box;
    let v = g.verdict;
    // The verdict sits strictly under the pad and the Reset button, a gap below the lowest one.
    let stack = g.pad.bottom().max(g.reset.bottom());
    assert!(v.y >= stack + gap, "{tag}: verdict {v:?} not below the stack (bottom {stack})");
    for (name, r) in [("Reset Test", g.reset), ("pad", g.pad)] {
        assert!(!v.overlaps(&r), "{tag}: verdict {v:?} overlaps {name} {r:?}");
    }
    // Readouts end above the button; the button stays right of the pad.
    assert!(g.readouts.bottom() <= g.reset.y, "{tag}: readouts {:?} reach the button {:?}", g.readouts, g.reset);
    assert!(g.reset.x >= g.pad.right(), "{tag}: Reset {:?} on the pad {:?}", g.reset, g.pad);
    // Everything lives inside the group box, under its title.
    for (name, r) in [("pad", g.pad), ("Reset Test", g.reset), ("verdict", v)] {
        assert!(vb.contains(&r), "{tag}: {name} {r:?} outside the verifier box {vb:?}");
    }
    assert!(g.pad.y >= vb.y + sc(18, scale), "{tag}: pad under the group title");
    assert!(v.bottom() < vb.bottom(), "{tag}: verdict {v:?} on the box border {vb:?}");
    // The boxes stack top to bottom with a gap and never overlap.
    assert!(g.poll_box.bottom() + gap <= vb.y, "{tag}: polling box {:?} into verifier {vb:?}", g.poll_box);
    assert!(vb.bottom() + gap <= g.spotter_box.y, "{tag}: verifier {vb:?} into spotter {:?}", g.spotter_box);
    assert!(!vb.overlaps(&g.spotter_box) && !vb.overlaps(&g.poll_box), "{tag}: boxes overlap");
    // The spotter only leaves the content box when the verifier could not be any smaller.
    if g.spotter_box.bottom() > g.content.bottom() {
        assert_eq!(v.bottom() + sc(10, scale), vb.bottom(), "{tag}: verifier grew more than needed");
    }
}

#[ignore = "locale pack cut"]
#[test]
fn verifier_verdict_never_covers_the_reset_button() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    for loc in ["en", "uk"] {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let m = EspMetrics::measure(&mut text, loc, scale);
            // Content widths from narrower than the smallest window up to a wide one, and
            // heights from cramped to tall (logical pixels).
            for lw in [300, 340, 384, 404, 444, 520, 640, 900] {
                for lh in [260, 380, 410, 436, 520, 760] {
                    let (x, y) = (sc(18, scale), sc(42, scale));
                    let g = esports_geom(x, y, sc(lw, scale), sc(lh, scale), scale, m);
                    let tag = format!("{loc} {scale}x {lw}x{lh}");
                    assert_verifier_geom(&g, scale, &tag);
                    // Tall enough: the three boxes fill the content box exactly.
                    let need = g.verdict.bottom() + sc(10, scale) - g.verifier_box.y;
                    if sc(lh, scale) - g.poll_box.h - g.spotter_box.h - 2 * sc(6, scale) >= need {
                        assert_eq!(g.spotter_box.bottom(), g.content.bottom(), "{tag}: boxes fill the tab");
                    }
                }
            }
        }
    }
}
