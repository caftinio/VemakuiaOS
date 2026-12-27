// Tests moved from src/battery.rs (module `tests`). Compiled only in test builds.
use super::*;

fn render_state(state: ChargeState, percent: u8, plugged: bool, scale: f32) -> Vec<u8> {
    let mut s = ShmSurface::new_offscreen(64, 40);
    s.clear((0x14, 0x14, 0x14));
    let info = BatteryInfo {
        percent,
        state,
        minutes: None,
        plugged,
        reliable: true,
    };
    draw_battery_glyph(&mut s, 32, 20, scale, &info, (0xff, 0xff, 0xff), true);
    s.pixels().to_vec()
}

#[test]
fn battery_states_have_distinct_pixel_signatures() {
    for scale in [1.0f32, 2.0] {
        let discharging = render_state(ChargeState::Discharging, 80, false, scale);
        let charging = render_state(ChargeState::Charging, 80, true, scale);
        let plugged_idle = render_state(ChargeState::Idle, 80, true, scale);
        let full_plugged = render_state(ChargeState::Full, 100, true, scale);
        let low = render_state(ChargeState::Discharging, 18, false, scale);
        let critical = render_state(ChargeState::Discharging, 7, false, scale);

        let all = [
            ("discharging", &discharging),
            ("charging", &charging),
            ("plugged_idle", &plugged_idle),
            ("full_plugged", &full_plugged),
            ("low", &low),
            ("critical", &critical),
        ];
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(
                    all[i].1, all[j].1,
                    "scale {scale}: {} and {} must render distinctly",
                    all[i].0, all[j].0
                );
            }
        }
    }
    if let Ok(out_path) = env::var("THANKSOS_BATTERY_PREVIEW_PNG") {
        let mut sheet = ShmSurface::new_offscreen(480, 140);
        sheet.fill_rect(0, 0, 480, 70, (0x14, 0x14, 0x14));
        sheet.fill_rect(0, 70, 480, 70, (0xf3, 0xf3, 0xf3));
        let states = [
            (ChargeState::Discharging, 80, false),
            (ChargeState::Charging, 80, true),
            (ChargeState::Idle, 80, true),
            (ChargeState::Full, 100, true),
            (ChargeState::Discharging, 18, false),
            (ChargeState::Discharging, 7, false),
        ];
        for (idx, (st, pct, pl)) in states.iter().enumerate() {
            let cx = 40 + (idx as i32) * 78;
            let info = BatteryInfo { percent: *pct, state: *st, minutes: None, plugged: *pl, reliable: true };
            draw_battery_glyph(&mut sheet, cx, 35, 2.0, &info, (0xff, 0xff, 0xff), true);
            draw_battery_glyph(&mut sheet, cx, 105, 2.0, &info, (0x1a, 0x1a, 0x1a), false);
        }
        sheet.save_png(Path::new(&out_path)).expect("save preview png");
    }
}

/// The charging bolt is one connected, anti-aliased shape kept inside an unbroken frame
/// at 100%, 125%, 150% and 200% (no detached dots, no frame cut-outs).
#[test]
fn charging_bolt_is_connected_smooth_and_keeps_frame_intact() {
    for dark in [true, false] {
        let ink: Rgb = if dark { (0xff, 0xff, 0xff) } else { (0x1a, 0x1a, 0x1a) };
        let bg: Rgb = if dark { (0x14, 0x14, 0x14) } else { (0xf3, 0xf3, 0xf3) };
        let bolt: Rgb = if dark { (0xff, 0xe1, 0x4d) } else { (0xf5, 0x9e, 0x0b) };
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (w, h) = (96i32, 64i32);
            let mut s = ShmSurface::new_offscreen(w as u32, h as u32);
            s.clear(bg);
            let info = BatteryInfo { percent: 80, state: ChargeState::Charging, minutes: None, plugged: true, reliable: true };
            draw_battery_glyph(&mut s, w / 2, h / 2, scale, &info, ink, dark);

            let p = |l: f32| (l * scale).round().max(1.0) as i32;
            let (bw, bh, stroke) = (p(18.0), p(10.0), p(1.0));
            let x0 = w / 2 - (bw + p(2.0)) / 2;
            let y0 = h / 2 - bh / 2;
            let px = s.pixels();
            let rgb = |x: i32, y: i32| {
                let o = ((y * w + x) * 4) as usize;
                (px[o + 2], px[o + 1], px[o])
            };
            // Frame stays a solid, unbroken ink outline.
            for x in x0..x0 + bw {
                for t in 0..stroke {
                    assert_eq!(rgb(x, y0 + t), ink, "dark={dark} scale {scale}: top frame broken at x={x}");
                    assert_eq!(rgb(x, y0 + bh - 1 - t), ink, "dark={dark} scale {scale}: bottom frame broken at x={x}");
                }
            }
            for y in y0..y0 + bh {
                assert_eq!(rgb(x0, y), ink, "dark={dark} scale {scale}: left frame broken");
                assert_eq!(rgb(x0 + bw - 1, y), ink, "dark={dark} scale {scale}: right frame broken");
            }
            // Bolt pixels: (near-)solid bolt colour.
            let near = |c: (u8, u8, u8)| {
                let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
                d(c.0, bolt.0) + d(c.1, bolt.1) + d(c.2, bolt.2) < 48 * 48
            };
            let mut mask = vec![false; (w * h) as usize];
            let (mut count, mut partial) = (0, 0);
            for y in 0..h {
                for x in 0..w {
                    let c = rgb(x, y);
                    if near(c) {
                        assert!(
                            x > x0 && x < x0 + bw - 1 && y > y0 && y < y0 + bh - 1,
                            "dark={dark} scale {scale}: bolt pixel outside the shell at ({x},{y})"
                        );
                        mask[(y * w + x) as usize] = true;
                        count += 1;
                    } else if c != bg && c != ink && x > x0 + stroke && x < x0 + bw - stroke {
                        partial += 1;
                    }
                }
            }
            assert!(count as f32 >= 8.0 * scale * scale, "dark={dark} scale {scale}: bolt too small ({count})");
            assert!(partial > 0, "dark={dark} scale {scale}: anti-aliased edge pixels expected");
            // Exactly one 8-connected component: no detached dots.
            let mut seen = vec![false; mask.len()];
            let mut comps = 0;
            for i in 0..mask.len() {
                if !mask[i] || seen[i] {
                    continue;
                }
                comps += 1;
                let mut stack = vec![i];
                seen[i] = true;
                while let Some(j) = stack.pop() {
                    let (jx, jy) = ((j as i32) % w, (j as i32) / w);
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (nx, ny) = (jx + dx, jy + dy);
                            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                                continue;
                            }
                            let k = (ny * w + nx) as usize;
                            if mask[k] && !seen[k] {
                                seen[k] = true;
                                stack.push(k);
                            }
                        }
                    }
                }
            }
            assert_eq!(comps, 1, "dark={dark} scale {scale}: bolt must be one connected shape");
        }
    }
}

#[test]
fn device_battery_parser_reads_peripherals_and_ignores_system_supplies() {
    let _lg = crate::tests::LocaleTestGuard::acquire("en");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "thanksos-dev-bat-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    // Main laptop battery BAT0 (scope = System) -> MUST be ignored!
    let bat0 = root.join("BAT0");
    fs::create_dir_all(&bat0).unwrap();
    fs::write(bat0.join("type"), "Battery\n").unwrap();
    fs::write(bat0.join("scope"), "System\n").unwrap();
    fs::write(bat0.join("capacity"), "72\n").unwrap();
    fs::write(bat0.join("status"), "Discharging\n").unwrap();

    // AC mains supply -> MUST be ignored!
    let ac = root.join("AC");
    fs::create_dir_all(&ac).unwrap();
    fs::write(ac.join("type"), "Mains\n").unwrap();
    fs::write(ac.join("online"), "1\n").unwrap();

    // DualSense Wireless Controller (scope = Device) -> included!
    let ds = root.join("ps-controller-battery-aa:bb:cc:dd:ee:ff");
    fs::create_dir_all(ds.join("device")).unwrap();
    fs::write(ds.join("type"), "Battery\n").unwrap();
    fs::write(ds.join("scope"), "Device\n").unwrap();
    fs::write(ds.join("capacity"), "85\n").unwrap();
    fs::write(ds.join("status"), "Discharging\n").unwrap();
    fs::write(ds.join("device/name"), "DualSense Wireless Controller\n").unwrap();

    // Wireless mouse via hidpp (scope = Device, model_name present, Charging) -> included!
    let mouse = root.join("hidpp_battery_0");
    fs::create_dir_all(&mouse).unwrap();
    fs::write(mouse.join("type"), "Battery\n").unwrap();
    fs::write(mouse.join("scope"), "Device\n").unwrap();
    fs::write(mouse.join("capacity"), "42\n").unwrap();
    fs::write(mouse.join("status"), "Charging\n").unwrap();
    fs::write(mouse.join("model_name"), "MX Master 3S\n").unwrap();

    // Disconnected / not-present peripheral -> MUST be ignored!
    let absent = root.join("hidpp_battery_1");
    fs::create_dir_all(&absent).unwrap();
    fs::write(absent.join("scope"), "Device\n").unwrap();
    fs::write(absent.join("present"), "0\n").unwrap();
    fs::write(absent.join("capacity"), "10\n").unwrap();

    let devs = read_device_batteries_in(&root);
    assert_eq!(devs.len(), 2);
    assert_eq!(devs[0].name, "DualSense Wireless Controller");
    assert_eq!(devs[0].percent, 85);
    assert_eq!(devs[0].display_line(), "DualSense Wireless Controller: 85%");
    assert_eq!(devs[1].name, "MX Master 3S");
    assert_eq!(devs[1].percent, 42);
    assert_eq!(devs[1].display_line(), "MX Master 3S: 42% (Charging)");

    // Main laptop battery reader still sees only BAT0, ignoring the Device supplies.
    let main_bat = read_battery_in(&root).expect("BAT0 present");
    assert_eq!(main_bat.percent, 72);
    assert!(main_bat.plugged);

    // Single-pass snapshot must match individual readers identically.
    let (snap_bat, snap_devs) = read_power_supply_snapshot_in(&root);
    assert_eq!(snap_bat, Some(main_bat));
    assert_eq!(snap_devs, devs);

    // Merge with BlueZ headset without duplicating existing devices
    let merged = merge_device_batteries(
        devs,
        vec![
            DeviceBattery {
                name: "MX Master 3S".into(),
                percent: 40,
                status: String::new(),
            },
            DeviceBattery {
                name: "WH-1000XM5".into(),
                percent: 90,
                status: String::new(),
            },
        ],
    );
    assert_eq!(merged.len(), 3);
    let tip = format_tooltip_with_devices("Speakers: 65%", &merged);
    assert!(tip.contains("Speakers: 65%"));
    assert!(tip.contains("DualSense Wireless Controller: 85%"));
    assert!(tip.contains("WH-1000XM5: 90%"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn has_bluetooth_adapter_checks_sysfs_entries() {
    let root = std::env::temp_dir().join(format!(
        "thanksos-tb-bt-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    // Missing dir -> false
    assert!(!has_bluetooth_adapter_in(&root));
    // Empty dir -> false
    fs::create_dir_all(&root).unwrap();
    assert!(!has_bluetooth_adapter_in(&root));
    // Present adapter (e.g. hci0) -> true
    fs::create_dir_all(root.join("hci0")).unwrap();
    assert!(has_bluetooth_adapter_in(&root));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mixed_energy_and_charge_batteries_normalize_and_suppress_24h_eta_spikes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "thanksos-mix-bat-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);

    // BAT0 reports uWh (energy_full = 24 Wh, energy_now = 12 Wh = 50%).
    let b0 = root.join("BAT0");
    fs::create_dir_all(&b0).unwrap();
    fs::write(b0.join("type"), "Battery\n").unwrap();
    fs::write(b0.join("energy_full"), "24000000\n").unwrap();
    fs::write(b0.join("energy_now"), "12000000\n").unwrap();
    fs::write(b0.join("power_now"), "6000000\n").unwrap(); // 6 W
    fs::write(b0.join("capacity"), "50\n").unwrap();
    fs::write(b0.join("status"), "Discharging\n").unwrap();

    // BAT1 reports uAh at 12V -> 24 Wh full, 24 Wh now (100%), combined 36/48 Wh = 75%!
    // Total discharging power: 6 W + (0.5 A * 12 V = 6 W) = 12 W -> 36 Wh / 12 W = 3h = 180 min!
    let b1 = root.join("BAT1");
    fs::create_dir_all(&b1).unwrap();
    fs::write(b1.join("type"), "Battery\n").unwrap();
    fs::write(b1.join("charge_full"), "2000000\n").unwrap();
    fs::write(b1.join("charge_now"), "2000000\n").unwrap();
    fs::write(b1.join("current_now"), "500000\n").unwrap();
    fs::write(b1.join("voltage_now"), "12000000\n").unwrap();
    fs::write(b1.join("capacity"), "100\n").unwrap();
    fs::write(b1.join("status"), "Idle\n").unwrap();

    let info = read_battery_in(&root).expect("mixed batteries");
    assert_eq!(info.percent, 75, "must weight 24Wh+24Wh uniformly, not mix uWh+uAh");
    assert_eq!(info.state, ChargeState::Discharging);
    assert_eq!(info.minutes, Some(180));

    // Wild >24h discharging ETA spike (tiny power_now) is suppressed cleanly.
    fs::write(b0.join("power_now"), "100000\n").unwrap(); // 0.1 W
    fs::write(b1.join("current_now"), "10000\n").unwrap(); // 0.12 W
    let spiked = read_battery_in(&root).expect("spiked ETA battery");
    assert_eq!(spiked.minutes, None, ">24h discharging ETA must be suppressed");

    // Mixed units without voltage on BAT1 fall back to capacity average rather than mixing units.
    fs::remove_file(b1.join("voltage_now")).unwrap();
    let fallback = read_battery_in(&root).expect("capacity fallback");
    assert_eq!(fallback.percent, 75);
    assert_eq!(fallback.minutes, None);

    let _ = fs::remove_dir_all(&root);
}
