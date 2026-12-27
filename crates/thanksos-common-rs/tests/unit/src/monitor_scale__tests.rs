// Tests moved from src/monitor_scale.rs (module `tests`). Compiled only in test builds.
#[test]
fn absurd_shell_scales_are_rejected_not_clamped() {
    use serde_json::json;
    for (v, want) in [
        (json!(99.0), None),
        (json!(4.0), None),
        (json!(3.5), None),
        (json!(0.0), None),
        (json!(-2.0), None),
        (json!(0.25), None),
        (json!("nan"), None),
        (json!("inf"), None),
        (json!(true), None),
        (json!(null), None),
        (json!(2.0), Some(2.0)),
        (json!(3.0), Some(3.0)),
        (json!(1.25), Some(1.25)),
        (json!("1,5"), Some(1.5)),
        (json!(0.75), Some(1.0)),
        (json!(0.5), Some(1.0)),
    ] {
        assert_eq!(shell_scale_value(&v), want, "{v}");
    }
    let mut m = Map::new();
    m.insert("scale".into(), json!(99.0));
    assert_eq!(shell_scale_of(&m).unwrap_or(1.0), 1.0, "scale 99 falls back to 100 %");
}

use super::*;
use serde_json::json;

fn two() -> ScaleMap {
    ScaleMap {
        gen: 42,
        mode: ScaleMode::Native,
        legacy_pct: 200,
        monitors: vec![
            MonitorScale { name: "HDMI-0".into(), rect: MonRect::new(0, 0, 3840, 2160), pct: 200, primary: true },
            MonitorScale { name: "DP-1".into(), rect: MonRect::new(3840, 540, 1920, 1080), pct: 100, primary: false },
        ],
    }
}

#[test]
fn table_text_is_canonical_and_round_trips() {
    let m = two();
    let s = m.encode();
    assert_eq!(s, "v1 gen=42 mode=native legacy=200;HDMI-0=0,0,3840,2160,200,p;DP-1=3840,540,1920,1080,100");
    assert_eq!(ScaleMap::parse(&s), Some(m.clone()));
    let mut u = m;
    u.mode = ScaleMode::Uniform;
    u.monitors[1].pct = 200;
    assert_eq!(ScaleMap::parse(&u.encode()), Some(u));
}

#[test]
fn malformed_tables_are_rejected() {
    let ok = "v1 gen=1 mode=native legacy=100;A=0,0,10,10,100";
    assert!(ScaleMap::parse(ok).is_some());
    for bad in [
        "",
        "v2 gen=1 mode=native legacy=100;A=0,0,10,10,100",
        "gen=1 mode=native legacy=100;A=0,0,10,10,100",
        "v1 gen=x mode=native legacy=100;A=0,0,10,10,100",
        "v1 gen=1 mode=stretched legacy=100;A=0,0,10,10,100",
        "v1 gen=1 mode=native legacy=110;A=0,0,10,10,100",
        "v1 gen=1 mode=native legacy=100 extra;A=0,0,10,10,100",
        "v1 gen=1 mode=native legacy=100",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10,120",
        "v1 gen=1 mode=native legacy=100;A=0,0,-10,10,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,0,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10,100;A=10,0,10,10,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10,100,q",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10,100,p,p",
        "v1 gen=1 mode=native legacy=100;=0,0,10,10,100",
        "v1 gen=1 mode=native legacy=100;A B=0,0,10,10,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,10,10,100;",
    ] {
        assert_eq!(ScaleMap::parse(bad), None, "{bad:?}");
    }
    assert_eq!(ScaleMap::parse(&format!("{ok};{}", "B=0,0,1,1,100;".repeat(400))), None, "too long");
}

#[test]
fn point_lookup_at_the_seam_and_in_gaps() {
    let m = two();
    assert_eq!(m.at_point(3839, 100), 2.0);
    assert_eq!(m.at_point(3840, 600), 1.0);
    // Above DP-1 (y < 540) right of HDMI-0: nearest is DP-1 (distance 1 row) vs HDMI-0 (1 col).
    assert_eq!(m.at_point(3840, 100), 2.0, "equal distance: first (primary) wins");
    assert_eq!(m.at_point(5000, 100), 1.0, "gap above the small monitor");
    assert_eq!(m.at_point(-50, -50), 2.0);
    assert_eq!(m.for_rect(MonRect::new(3500, 600, 800, 600)), (1, 1.0), "centre 3900 is on DP-1");
    assert_eq!(m.for_rect(MonRect::new(3300, 600, 800, 600)), (0, 2.0));
    assert!(m.is_mixed());
    assert_eq!(m.named_factors(), "HDMI-0=2;DP-1=1");
}

#[test]
fn pct_snaps_to_offered_scales() {
    assert_eq!(pct_of(1.0), 100);
    assert_eq!(pct_of(1.3), 125);
    assert_eq!(pct_of(1.75), 175);
    assert_eq!(pct_of(2.6), 250);
    assert_eq!(pct_of(9.0), 300);
    assert_eq!(pct_of(f64::NAN), 100);
}

fn live(name: &str, rect: MonRect, primary: bool, output: Option<&str>, edid: Option<&str>) -> LiveMonitor {
    LiveMonitor {
        name: name.into(),
        rect,
        primary,
        output: output.map(Into::into),
        edid_key: edid.map(Into::into),
    }
}

#[test]
fn resolve_prefers_edid_then_output_then_name_and_drops_phantoms() {
    let file = ScalesFile::from_map(
        json!({
            "version": 1, "mode": "native",
            "monitors": {
                "edid:AOC-b483-000f69b5": {"scale": 2.0, "last_output": "DP-1"},
                "output:HDMI-0": {"scale": 1.5},
                "output:None-1": {"scale": 1.0},
                "name:RIGHT": {"scale": 1.25},
                "name:BAD": {"scale": 1.1},
            }
        })
        .as_object()
        .unwrap(),
    );
    assert!(!file.scales.contains_key("name:BAD"), "not an offered scale");
    let mons = [
        live("HDMI-0", MonRect::new(0, 0, 3840, 2160), true, Some("HDMI-0"), Some("edid:AOC-b483-000f69b5")),
        live("RIGHT", MonRect::new(3840, 0, 2560, 1440), false, None, None),
        live("DP-3", MonRect::new(6400, 0, 1920, 1080), false, Some("DP-3"), None),
    ];
    // HDMI-0 is not the main display here, so its own entries count.
    let mut mons = mons;
    mons[0].primary = false;
    mons[1].primary = true;
    let t = resolve(&file, &mons, 125);
    let pcts: Vec<u16> = t.monitors.iter().map(|m| m.pct).collect();
    assert_eq!(pcts, [200, 125, 125], "EDID beats output; main display = session scale; unknown → session");
    assert_eq!(t.legacy_pct, 125);
    // As the main display it has the session scale whatever the file says.
    mons[0].primary = true;
    mons[1].primary = false;
    let t = resolve(&file, &mons, 175);
    let pcts: Vec<u16> = t.monitors.iter().map(|m| m.pct).collect();
    assert_eq!(pcts, [175, 125, 175]);
    assert!(t.monitors.iter().all(|m| m.name != "None-1"), "saved but not live: never published");
    assert!(ScaleMap::parse(&t.encode()).is_some());
}

#[test]
fn mirrors_share_a_scale_and_uniform_follows_the_primary() {
    let file = ScalesFile::from_map(
        json!({"mode": "native", "monitors": {"name:A": 2.0, "name:B": 1.0, "name:C": 1.25}}).as_object().unwrap(),
    );
    let mons = [
        live("A", MonRect::new(0, 0, 3840, 2160), true, None, None),
        live("B", MonRect::new(0, 0, 1920, 1080), false, None, None), // clone inside A
        live("C", MonRect::new(3840, 0, 2560, 1440), false, None, None),
    ];
    let pcts = |t: &ScaleMap| t.monitors.iter().map(|m| m.pct).collect::<Vec<_>>();
    assert_eq!(pcts(&resolve(&file, &mons, 200)), [200, 200, 125], "the clone shares the main display's");
    let mut uni = file.clone();
    uni.mode = ScaleMode::Uniform;
    let t = resolve(&uni, &mons, 200);
    assert_eq!(pcts(&t), [200, 200, 200]);
    assert!(!t.is_mixed());
    // A mirror listed before the main display still follows it.
    let mut later = vec![mons[1].clone(), mons[0].clone(), mons[2].clone()];
    later[0].primary = false;
    assert_eq!(pcts(&resolve(&file, &later, 150)), [150, 150, 125]);
}

#[test]
fn duplicate_names_still_make_a_valid_table() {
    let mons = [
        live("X", MonRect::new(0, 0, 100, 100), true, None, None),
        live("X", MonRect::new(100, 0, 100, 100), false, None, None),
        live("a;b", MonRect::new(200, 0, 100, 100), false, None, None),
    ];
    let t = resolve(&ScalesFile::default(), &mons, 100);
    assert_eq!(t.monitors[1].name, "X#2");
    assert_eq!(t.monitors[2].name, "a_b");
    assert_eq!(ScaleMap::parse(&t.encode()), Some(t));
}

#[test]
fn rehome_never_oscillates_at_a_seam() {
    let mons = [MonRect::new(0, 0, 3840, 2160), MonRect::new(3840, 0, 1920, 1080)];
    let scale = [2.0f64, 1.0];
    // An aware window keeps its top-left and has its logical size multiplied by the scale.
    let logical = (400.5f64, 300.5f64);
    let at = |x: i32, y: i32, i: usize| {
        MonRect::new(x, y, rescale_len(logical.0, scale[i]), rescale_len(logical.1, scale[i]))
    };
    for x in (3000..4200).step_by(7) {
        for cur in [0usize, 1] {
            let r = at(x, 100, cur);
            let next = rehome(&mons, Some(cur), r, |i| at(x, 100, i)).unwrap();
            // Applying the rule again to the result must keep it there.
            let again = rehome(&mons, Some(next), at(x, 100, next), |i| at(x, 100, i)).unwrap();
            assert_eq!(next, again, "x={x} cur={cur}");
        }
    }
    // Centre still on the current home: no change even when most of it is elsewhere.
    assert_eq!(rehome(&mons, Some(0), MonRect::new(3000, 0, 1600, 100), |_| unreachable!()), Some(0));
    // No current home yet: the centre decides.
    assert_eq!(rehome(&mons, None, MonRect::new(3900, 0, 100, 100), |_| unreachable!()), Some(1));
    // A stale index (monitor gone) is no home.
    assert_eq!(rehome(&mons[..1], Some(1), MonRect::new(10, 10, 10, 10), |_| unreachable!()), Some(0));
}

#[test]
fn window_value_and_awareness_decode() {
    let v = WindowScaleValue { pct: 125, gen: 7, monitor: 1 };
    assert_eq!(WindowScaleValue::decode(&v.encode()), Some(v));
    assert_eq!(WindowScaleValue::decode(&[130, 1, 0]), None);
    assert_eq!(WindowScaleValue::decode(&[]), None);
    assert_eq!(WindowScaleValue::decode(&[200]), None, "generation and monitor are not optional");
    assert_eq!(WindowScaleValue::decode(&[200, 1]), None);
    assert_eq!(WindowScaleValue::decode(&[200, 1, 0, 9]), None, "no trailing values");
    assert_eq!(decode_dpi_aware(&[2, 150]), Some(150));
    assert_eq!(decode_dpi_aware(&[2]), None, "the pct it is drawn at is required");
    assert_eq!(decode_dpi_aware(&[2, 99]), None, "not an offered pct");
    assert_eq!(decode_dpi_aware(&[2, 150, 0]), None);
    assert_eq!(decode_dpi_aware(&[1, 200]), None, "version 1 is not per-monitor");
    assert_eq!(decode_dpi_aware(&[3, 200]), None, "a version this code does not speak");
}

#[test]
fn property_replies_must_have_the_exact_wire_shape() {
    const UTF8: u32 = 300;
    let card = u32::from(AtomEnum::CARDINAL);
    assert_eq!(text_value(UTF8, 8, 0, b"v1", UTF8), Some("v1"));
    assert_eq!(text_value(u32::from(AtomEnum::STRING), 8, 0, b"v1", UTF8), None, "wrong type");
    assert_eq!(text_value(UTF8, 32, 0, b"v1v1", UTF8), None, "wrong format");
    assert_eq!(text_value(UTF8, 8, 4, b"v1", UTF8), None, "a cut-off prefix of a longer value");
    assert_eq!(text_value(UTF8, 8, 0, &[0xff, 0xfe], UTF8), None, "not UTF-8");
    let three: Vec<u8> = [200u32, 4, 1].iter().flat_map(|v| v.to_ne_bytes()).collect();
    assert_eq!(cardinals_value(card, 32, 0, &three, 3), Some(vec![200, 4, 1]));
    assert_eq!(cardinals_value(card, 32, 4, &three, 3), None, "longer than asked for");
    assert_eq!(cardinals_value(card, 32, 0, &three[..8], 3), None, "too short");
    assert_eq!(cardinals_value(card, 8, 0, &three, 3), None, "format 8");
    assert_eq!(cardinals_value(u32::from(AtomEnum::INTEGER), 32, 0, &three, 3), None, "INTEGER");
}

#[test]
fn overflowing_or_out_of_range_rectangles_are_rejected() {
    for bad in [
        "v1 gen=1 mode=native legacy=100;A=2147483647,0,1,1,100",
        "v1 gen=1 mode=native legacy=100;A=0,2147483647,1,1,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,2147483647,1,100",
        "v1 gen=1 mode=native legacy=100;A=-2147483648,0,10,10,100",
        "v1 gen=1 mode=native legacy=100;A=32768,0,10,10,100",
        "v1 gen=1 mode=native legacy=100;A=0,0,65536,10,100",
    ] {
        assert_eq!(ScaleMap::parse(bad), None, "{bad}");
    }
    assert!(ScaleMap::parse("v1 gen=1 mode=native legacy=100;A=-32768,32767,65535,65535,100").is_some());
    // Arithmetic on any rectangle is exact, whatever it holds (no wrap, no overflow panic).
    let huge = MonRect::new(i32::MAX, i32::MAX, i32::MAX, i32::MAX);
    assert_eq!(huge.right(), 2 * i64::from(i32::MAX));
    assert!(!huge.contains(0, 0) && huge.dist2(0, 0) > 0 && huge.dist2(i32::MIN, i32::MIN) == i64::MAX);
    assert_eq!(huge.overlap(huge), i64::from(i32::MAX) * i64::from(i32::MAX));
    assert_eq!(huge.centre(), (i32::MAX, i32::MAX));
    let mons = [MonRect::new(0, 0, 100, 100), huge];
    assert_eq!(index_at(&mons, 0, 0), Some(0));
    assert_eq!(index_at(&mons, -5, 500), Some(0), "nearest, computed without overflow");
    assert_eq!(home_of(&mons, MonRect::new(i32::MAX - 1, 0, 10, 10)), Some(0), "centre clamped, nearest wins");
}

#[test]
fn rescale_never_leaves_the_x11_size_range() {
    assert_eq!(rescale_len(32_000.0, 3.0), MAX_LEN);
    assert_eq!(rescale_len(f64::INFINITY, 1.0), MAX_LEN);
    assert_eq!(rescale_len(f64::NAN, 1.0), 1);
    assert_eq!(rescale_len(-5.0, 2.0), 1);
    assert_eq!(convert_len(30_000, 1.0, 3.0), MAX_LEN);
    assert!(u16::try_from(MAX_LEN).is_ok() && i16::try_from(MAX_LEN).is_ok());
}

#[test]
fn pushes_of_a_new_generation_are_checked_against_its_table() {
    let mut ws = WindowScale::detached(5, 2.0);
    let mut t = two();
    t.gen = 9;
    ws.set_table(Some(t));
    // Index 5 does not exist in generation 9: refused, nothing changes.
    assert_eq!(ws.accept(WindowScaleValue { pct: 100, gen: 9, monitor: 5 }), None);
    assert_eq!((ws.scale(), ws.generation(), ws.monitor()), (2.0, 0, 0));
    // A valid one is taken, generation and monitor with it.
    assert!(ws.accept(WindowScaleValue { pct: 100, gen: 9, monitor: 1 }).is_some());
    assert_eq!((ws.scale(), ws.generation(), ws.monitor()), (1.0, 9, 1));
    // Same pct, other generation and monitor: no relayout, but the identity is current.
    assert_eq!(ws.accept(WindowScaleValue { pct: 100, gen: 10, monitor: 0 }), None);
    assert_eq!((ws.generation(), ws.monitor()), (10, 0));
}

#[test]
fn window_scale_follows_pushes_and_round_trips_without_drift() {
    let mut ws = WindowScale::detached(5, 2.0);
    assert_eq!(ws.apply(WindowScaleValue { pct: 200, gen: 1, monitor: 0 }), None);
    let ch = ws.apply(WindowScaleValue { pct: 100, gen: 2, monitor: 1 }).unwrap();
    assert_eq!((ch.old, ch.new), (2.0, 1.0));
    assert_eq!(ws.monitor(), 1);
    // 801 px at 200 % is 400.5 logical: 401 at 100 %, and back to 801.
    for px in 1..=4000 {
        for (a, b) in [(2.0f32, 1.0f32), (1.25, 2.0), (1.75, 1.5), (1.0, 1.25)] {
            let logical = f64::from(px) / f64::from(a);
            let there = rescale_len(logical, f64::from(b));
            assert_eq!(rescale_len(logical, f64::from(a)), px.max(1), "{px} {a}");
            assert!((f64::from(there) - logical * f64::from(b)).abs() <= 0.5 + 1e-9);
        }
    }
    assert_eq!(convert_len(801, 2.0, 1.0), 401);
    assert_eq!(convert_len(801, 2.0, 1.25), 501);
}

#[test]
fn guess_prefers_the_table_over_env_and_env_over_detection() {
    let t = two();
    let ptr = || Some((4000, 600));
    assert_eq!(WindowScale::guess_with(Some(&t), Some(1.5), None, ptr), Some(1.0), "pointer monitor");
    assert_eq!(WindowScale::guess_with(Some(&t), None, Some((100, 100)), ptr), Some(2.0), "restored place");
    assert_eq!(WindowScale::guess_with(None, Some(1.5), None, ptr), Some(1.5), "rig without a WM");
    assert_eq!(WindowScale::guess_with(None, None, None, ptr), None);
    assert_eq!(popup_scale(None, Some(&t), (3900, 600)), 1.0);
    let owner = WindowScale::detached(1, 1.25);
    assert_eq!(popup_scale(Some(&owner), Some(&t), (10, 10)), 1.25);
}

#[test]
fn shell_popup_multi_monitor_scale_selection() {
    let map = ScaleMap {
        gen: 4,
        mode: ScaleMode::Native,
        legacy_pct: 200,
        monitors: vec![
            MonitorScale { name: "DP-1".into(), rect: MonRect::new(0, 0, 3840, 2160), pct: 200, primary: true },
            MonitorScale { name: "HDMI-1".into(), rect: MonRect::new(3840, 0, 1920, 1080), pct: 100, primary: false },
            MonitorScale { name: "DP-2".into(), rect: MonRect::new(5760, 0, 2560, 1440), pct: 125, primary: false },
        ],
    };
    // Monitor 1 (4K 200%)
    assert_eq!(resolve_surface_scale_with(Some(&map), (120, 2120), 2.0), 2.0);
    // Monitor 2 (1080p 100%): Start Menu / Search / Action Center / OSD / Context Menu opening here
    assert_eq!(resolve_surface_scale_with(Some(&map), (4200, 1040), 2.0), 1.0);
    // Monitor 3 (1440p 125%)
    assert_eq!(resolve_surface_scale_with(Some(&map), (6000, 720), 2.0), 1.25);
    // Without WM table, preserves fallback session scale cleanly
    assert_eq!(resolve_surface_scale_with(None, (4200, 1040), 1.5), 1.5);
}
