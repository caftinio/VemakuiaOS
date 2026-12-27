// Tests moved from src/display_scales.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::display_layout::Rect;

fn mon(output: &str, w: u32, h: u32, scale: f64, x: i32, primary: bool) -> Monitor {
    Monitor {
        output: output.into(), w, h, rate: 60.0, rotation: "normal".into(), primary, scale,
        rect: Rect { x, y: 0, w: w as i32, h: h as i32 },
    }
}

fn out(name: &str, edid: Vec<u8>) -> DisplayOutput {
    DisplayOutput {
        output: name.into(),
        primary: false,
        connection: "connected".into(),
        rotation: "normal".into(),
        x: 0,
        y: 0,
        fb_w: 0,
        fb_h: 0,
        width_mm: 0,
        height_mm: 0,
        name: format!("Panel {name}"),
        vrr_range: None,
        edid_bytes: edid,
        props: Default::default(),
        modes: Vec::new(),
        current: None,
    }
}

/// Minimal valid EDID base block with these ids.
fn edid_block(product: u16, serial: u32) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
    b[8..10].copy_from_slice(&((1u16 << 10) | (15 << 5) | 3).to_be_bytes()); // "AOC"
    b[10..12].copy_from_slice(&product.to_le_bytes());
    b[12..16].copy_from_slice(&serial.to_le_bytes());
    b[127] = 0u8.wrapping_sub(b[..127].iter().fold(0u8, |a, &x| a.wrapping_add(x)));
    b
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-dscales-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("display-scales.json")
}

#[test]
fn keys_prefer_the_edid_identity() {
    let outs = [out("HDMI-0", edid_block(0xb483, 0x000f_69b5)), out("DP-1", Vec::new())];
    assert_eq!(keys_for("HDMI-0", &outs), ["edid:AOC-b483-000f69b5", "output:HDMI-0"]);
    assert_eq!(keys_for("DP-1", &outs), ["output:DP-1"]);
    assert_eq!(keys_for("DP-9", &outs), ["output:DP-9"]);
}

#[test]
fn identical_panels_are_stored_apart() {
    let shown = |name: &str| {
        let mut o = out(name, edid_block(0x0101, 0));
        let m = crate::adv_display::DisplayModeEntry { w: 1920, h: 1080, rate: 60.0, pixel_clock_mhz: 0.0, preferred: true, current: true };
        o.current = Some(m);
        o
    };
    let outs = [shown("DP-1"), shown("DP-2")];
    let k1 = keys_for("DP-1", &outs);
    let k2 = keys_for("DP-2", &outs);
    assert!(k1[0].starts_with("edid:AOC-0101-h") && k1[0].ends_with("@DP-1"), "{k1:?}");
    assert!(k2[0].ends_with("@DP-2"));
    assert_ne!(k1[0], k2[0]);
    // Only one of them on: its key is the plain one, which follows it to another port.
    let mut one = outs.clone();
    one[1].current = None;
    assert!(!keys_for("DP-1", &one)[0].contains('@'));

    // Written apart, read back apart, the same way the WM qualifies them.
    let path = tmp("twins");
    let mons = [mon("DP-1", 1920, 1080, 1.0, 0, true), mon("DP-2", 1920, 1080, 1.5, 1920, false)];
    write(&path, &outs, &mons, ScaleMode::Native).unwrap();
    let f = read(&path).unwrap();
    assert_eq!(f.scales.get(&k2[0]), Some(&150));
    let mut again = mons.clone();
    again.iter_mut().for_each(|m| m.scale = 1.0);
    fill_native_scales(&mut again, &outs, Some(&f), 1.0);
    assert_eq!(again.iter().map(|m| m.scale).collect::<Vec<_>>(), [1.0, 1.5]);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn write_then_wm_resolve_agree() {
    let path = tmp("write");
    let outs = [out("HDMI-0", edid_block(1, 7)), out("DP-1", Vec::new())];
    // An old entry under the output name of the EDID monitor and one of a monitor that is away.
    std::fs::write(&path, r#"{"monitors":{"output:HDMI-0":{"scale":1.5},"output:DP-7":{"scale":1.25}}}"#).unwrap();
    let mons = [mon("HDMI-0", 3840, 2160, 2.0, 0, true), mon("DP-1", 1920, 1080, 1.0, 3840, false)];
    write(&path, &outs, &mons, ScaleMode::Native).unwrap();
    let f = read(&path).unwrap();
    assert_eq!(f.mode, ScaleMode::Native);
    assert_eq!(f.scales.get("edid:AOC-0001-00000007"), Some(&200));
    assert_eq!(f.scales.get("output:DP-1"), Some(&100));
    assert_eq!(f.scales.get("output:DP-7"), Some(&125), "away monitors keep their scale");
    assert!(!f.scales.contains_key("output:HDMI-0"), "the stale less stable key is gone");
    let raw = config::read(&path);
    assert_eq!(raw["monitors"]["output:DP-1"]["last_output"], "DP-1");

    // What the WM would publish for the same monitors.
    let live = [
        ms::LiveMonitor {
            name: "HDMI-0".into(),
            rect: ms::MonRect::new(0, 0, 3840, 2160),
            primary: true,
            output: Some("HDMI-0".into()),
            edid_key: Some("edid:AOC-0001-00000007".into()),
        },
        ms::LiveMonitor {
            name: "DP-1".into(),
            rect: ms::MonRect::new(3840, 0, 1920, 1080),
            primary: false,
            output: Some("DP-1".into()),
            edid_key: None,
        },
    ];
    let t = ms::resolve(&f, &live, 200);
    assert_eq!(t.monitors.iter().map(|m| m.pct).collect::<Vec<_>>(), [200, 100]);

    // Back in Settings, native mode reads the same scales.
    let mut again = mons.clone();
    again.iter_mut().for_each(|m| m.scale = 1.0);
    fill_native_scales(&mut again, &outs, Some(&f), 2.0);
    assert_eq!(again.iter().map(|m| m.scale).collect::<Vec<_>>(), [2.0, 1.0]);

    // A later write of only the main display keeps the other monitor's entry.
    write(&path, &outs, &mons[..1], ScaleMode::Uniform).unwrap();
    let f = read(&path).unwrap();
    assert_eq!(f.mode, ScaleMode::Uniform);
    assert_eq!(f.scales.get("output:DP-1"), Some(&100));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn migration_keeps_how_existing_setups_look() {
    let gpu_scaled = [mon("A", 3840, 2160, 2.0, 0, true), {
        let mut m = mon("B", 1920, 1080, 1.0, 3840, false);
        m.rect.w = 3840;
        m.rect.h = 2160;
        m
    }];
    let missing = tmp("missing");
    assert_eq!(mode_now(&missing, &gpu_scaled), ScaleMode::Uniform);
    let one_to_one = [mon("A", 3840, 2160, 2.0, 0, true), mon("B", 1920, 1080, 1.0, 3840, false)];
    assert_eq!(mode_now(&missing, &one_to_one), ScaleMode::Native);

    let saved = |scale: f64| Saved {
        output: "X".into(), w: 1920, h: 1080, rate: 60.0, layout: Some((scale, "normal".into(), 0, 0)), primary: None,
    };
    assert_eq!(mode_for_restore_from(None, &[saved(2.0), saved(1.0)]), ScaleMode::Uniform);
    assert_eq!(mode_for_restore_from(None, &[saved(2.0), saved(2.0)]), ScaleMode::Native);
    assert_eq!(mode_for_restore_from(None, &[saved(1.0)]), ScaleMode::Native);
    let f = ScalesFile { mode: ScaleMode::Native, ..Default::default() };
    assert_eq!(mode_for_restore_from(Some(f), &[saved(2.0), saved(1.0)]), ScaleMode::Native);
    let _ = std::fs::remove_dir_all(missing.parent().unwrap());
}

#[test]
fn scale_only_changes_switch_no_mode() {
    let now = [mon("A", 3840, 2160, 2.0, 0, true), mon("B", 1920, 1080, 1.0, 3840, false)];
    let mut want = now.clone();
    want[1].scale = 1.25;
    assert!(scale_only(&want, &now));
    want[1].rate = 75.0;
    assert!(!scale_only(&want, &now), "a new rate is a mode switch");
    let mut moved = now.clone();
    moved[1].rect.x = 0;
    moved[1].rect.y = 2160;
    assert!(!scale_only(&moved, &now));
    let mut scaled_now = now.clone();
    scaled_now[1].rect.w = 3840;
    assert!(!scale_only(&scaled_now, &scaled_now), "leaving GPU scaling needs RandR");
    assert!(mixed_possible(&now));
    assert!(!mixed_possible(&now[..1]));
}
