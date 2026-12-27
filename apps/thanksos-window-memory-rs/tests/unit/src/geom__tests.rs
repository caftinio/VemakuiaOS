// Tests moved from src/geom.rs (module `tests`). Compiled only in test builds.
use super::*;

fn chrome_px(lx: i32, ly: i32, lw: i32, lh: i32, k: f64) -> Spot {
    let x = (f64::from(lx) * k).floor() as i32;
    let y = (f64::from(ly) * k).floor() as i32;
    let w = (f64::from(lx + lw) * k).ceil() as i32 - x;
    let h = (f64::from(ly + lh) * k).ceil() as i32 - y;
    Spot { x, y, w, h }
}

#[test]
fn test_browser_rect_fractional_no_creep_6_launches() {
    let spots = [
        Spot { x: 1003, y: 601, w: 1597, h: 899 },
        Spot { x: 998, y: 597, w: 1603, h: 905 },
        Spot { x: 1201, y: 333, w: 1405, h: 777 },
        Spot { x: 999, y: 1001, w: 1001, h: 999 },
    ];
    for k in [1.25, 1.5, 1.75] {
        for want in spots {
            let mut cur = want;
            for _ in 0..6 {
                let (lx, ly, lw, lh) = browser_rect(cur, k);
                cur = chrome_px(lx, ly, lw, lh, k);
                assert!((cur.x - want.x).abs() <= 1);
                assert!((cur.y - want.y).abs() <= 1);
                assert!(((cur.x + cur.w) - (want.x + want.w)).abs() <= 1);
                assert!(((cur.y + cur.h) - (want.y + want.h)).abs() <= 1);
            }
        }
    }
    // Specific 150% test case from edges_test.py
    assert_eq!(
        browser_rect(Spot { x: 1000, y: 600, w: 1600, h: 900 }, 1.5),
        (667, 400, 1066, 600)
    );
    // Whole scale truncation
    assert_eq!(
        browser_rect(Spot { x: 1001, y: 601, w: 1599, h: 899 }, 2.0),
        (500, 300, 799, 449)
    );
}

#[test]
fn test_parse_monitors_text() {
    let text = "Monitors: 2\n 0: +*OUT-1 1920/527x1080/296+0+0  OUT-1\n 1: +OUT-2 1920/527x1080/296+1920+0  OUT-2\n";
    assert_eq!(
        parse_monitors_text(text),
        vec![
            Rect { x: 0, y: 0, w: 1920, h: 1080 },
            Rect { x: 1920, y: 0, w: 1920, h: 1080 },
        ]
    );
    assert_eq!(
        parse_monitors_text("1920x1080+-1920+0 1920x1080+0+0"),
        vec![
            Rect { x: -1920, y: 0, w: 1920, h: 1080 },
            Rect { x: 0, y: 0, w: 1920, h: 1080 },
        ]
    );
}

#[test]
fn test_fit_four_edges_and_dual_monitors() {
    let bar_bottom = BarGeometry {
        workarea: Some(Rect { x: 0, y: 0, w: 3840, h: 2068 }),
        monitor: Some(Rect { x: 0, y: 0, w: 3840, h: 2160 }),
        scale: Some(2.0),
    };
    let frame = Some(Frame { left: 2, top: 60 });
    let g = fit(
        Spot { x: 2200, y: 1090, w: 1636, h: 1000 },
        frame,
        Some(&bar_bottom),
        &[],
    );
    assert_eq!(g.y + g.h + 62, 2068);
    assert_eq!((g.w, g.h), (1636, 1000));

    // Dual monitors: bar on monitor 1, window on monitor 2 stays untouched
    let mon1 = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    let mon2 = Rect { x: 1920, y: 0, w: 1920, h: 1080 };
    let bar_dual = BarGeometry {
        workarea: Some(Rect { x: 40, y: 0, w: 1880, h: 1080 }),
        monitor: Some(mon1),
        scale: Some(1.0),
    };
    let s2 = Spot { x: 2400, y: 200, w: 1000, h: 600 };
    assert_eq!(fit(s2, frame, Some(&bar_dual), &[mon1, mon2]), s2);
    // Unknown monitors: spot off bar's monitor is left alone
    assert_eq!(fit(s2, frame, Some(&bar_dual), &[]), s2);
}

#[test]
fn test_parse_first_number() {
    assert_eq!(parse_first_number("2"), Some(2.0));
    assert_eq!(parse_first_number("2;2"), Some(2.0));
    assert_eq!(parse_first_number("HDMI-0=1.5;DP-1=2"), Some(1.5));
    assert_eq!(parse_first_number(""), None);
    assert_eq!(parse_first_number("0"), None);
}

#[test]
fn test_browser_rect_extremes_never_panic() {
    let extremes = [
        Spot { x: i32::MAX, y: i32::MIN, w: i32::MAX, h: i32::MAX },
        Spot { x: i32::MIN, y: i32::MAX, w: i32::MIN, h: 0 },
        Spot { x: 0, y: 0, w: 0, h: 0 },
        Spot { x: -5, y: -7, w: 100, h: 100 },
    ];
    for k in [1.0, 1.25, 1.5, 2.0, 3.75, 1e-300, 1e300, f64::MIN_POSITIVE, 4.0] {
        for g in extremes {
            let (_, _, lw, lh) = browser_rect(g, k);
            assert!(lw >= 1 || (k - k.trunc()).abs() == 0.0);
            assert!(lh >= 1 || (k - k.trunc()).abs() == 0.0);
        }
    }
}

#[test]
fn test_fit_extreme_inputs_never_panic() {
    let bar = BarGeometry {
        workarea: Some(Rect { x: 0, y: 0, w: 3840, h: 2068 }),
        monitor: Some(Rect { x: 0, y: 0, w: 3840, h: 2160 }),
        scale: Some(2.0),
    };
    let tiny_bar = BarGeometry {
        workarea: Some(Rect { x: 0, y: 0, w: 200, h: 200 }),
        monitor: None,
        scale: None,
    };
    let geos = [
        Spot { x: i32::MAX, y: i32::MAX, w: i32::MAX, h: i32::MAX },
        Spot { x: i32::MIN, y: i32::MIN, w: 100, h: 100 },
        Spot { x: 10, y: 10, w: 100, h: 100 },
    ];
    let frames = [
        None,
        Some(Frame { left: i32::MAX, top: i32::MAX }),
        Some(Frame { left: i32::MIN, top: i32::MIN }),
    ];
    let mons = [Rect { x: 0, y: 0, w: 3840, h: 2160 }, Rect { x: 3840, y: 0, w: 1, h: 1 }];
    for b in [&bar, &tiny_bar] {
        for g in geos {
            for f in frames {
                let out = fit(g, f, Some(b), &mons);
                assert!(out.in_range());
                let _ = fit(g, f, Some(b), &[]);
            }
        }
    }
}

#[test]
fn test_parse_json_rect_and_monitors_are_range_limited() {
    let v: Value = serde_json::from_str("[1e300, -1e300, 99999999999, 5]").unwrap();
    // Out-of-i32 integers fall back to the saturating float path, then get range-limited.
    assert_eq!(
        parse_json_rect(Some(&v)),
        Some(Rect {
            x: state::COORD_LIMIT,
            y: -state::COORD_LIMIT,
            w: state::COORD_LIMIT,
            h: 5
        })
    );
    let v: Value = serde_json::from_str("[1e300, -1e300, 1e12, 5.5]").unwrap();
    let r = parse_json_rect(Some(&v)).unwrap();
    assert!(r.x <= state::COORD_LIMIT && r.y >= -state::COORD_LIMIT);
    assert!(r.w <= state::COORD_LIMIT);
    for bad in ["[]", "[1,2,3]", "[1,2,0,4]", "[\"a\",2,3,4]", "{}", "null", "[1,2,3,4,5]"] {
        let v: Value = serde_json::from_str(bad).unwrap();
        assert_eq!(parse_json_rect(Some(&v)), None, "{bad}");
    }
    assert_eq!(parse_json_rect(None), None);

    let mons = parse_monitors_text("99999999999x99999999999+-99999999999+99999999999");
    assert_eq!(
        mons,
        vec![Rect {
            x: -state::COORD_LIMIT,
            y: state::COORD_LIMIT,
            w: state::COORD_LIMIT,
            h: state::COORD_LIMIT
        }]
    );
    for junk in ["", "x+", "1920x", "1920x1080+", "1920x1080+0+", "1/x2", "/", "+-+-", "1x1+-+-"] {
        let _ = parse_monitors_text(junk);
    }
    assert!(parse_monitors_text("0x1080+0+0").is_empty());
    assert_eq!(parse_first_number("nan;inf;-2;0.0;x=3"), Some(3.0));
}

#[test]
fn test_read_small_rejects_fifo_dir_and_large_files() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-wm-geom-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let fifo = dir.join("geometry.json");
    let c = std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).unwrap();
    // SAFETY: valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert_eq!(read_small(&fifo), None);
    assert_eq!(read_small(&dir), None);
    let big = dir.join("big.json");
    fs::write(&big, vec![b' '; 70 * 1024]).unwrap();
    assert_eq!(read_small(&big), None);
    let ok = dir.join("ok.json");
    fs::write(&ok, "{}").unwrap();
    assert_eq!(read_small(&ok).as_deref(), Some("{}"));
    let _ = fs::remove_dir_all(&dir);
}
