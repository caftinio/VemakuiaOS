// Tests moved from src/geometry.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;

#[test]
fn test_next_deadline_only_while_work_is_pending() {
    let path = PathBuf::from("/nonexistent/w.json");
    let mut t = GeometryTracker::new(path.clone(), 1.0, true, None, None);
    assert!(t.next_deadline().is_none(), "idle tracker must not wake the loop");
    t.record_queried(QueriedGeom {
        outer_x: 10,
        outer_y: 20,
        width: 300,
        height: 200,
        maximized: false,
        skip_normal: false,
    });
    assert!(t.next_deadline().expect("dirty geometry has a save deadline") > Instant::now());
    let disabled = GeometryTracker::new(path.clone(), 1.0, false, None, None);
    assert!(disabled.next_deadline().is_none());
    let restoring = GeometryTracker::new(path, 1.0, true, None, Some((0, 0, 10, 10)));
    assert!(restoring.next_deadline().is_some());
}

fn tmp_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-geom-unit-{}-{}",
        name,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.join("windows.json")
}

#[test]
fn test_parse_cli_geometry_variants() {
    let g = parse_cli_geometry("1100x700+240+180").unwrap();
    assert_eq!(g.w, Some(1100));
    assert_eq!(g.h, Some(700));
    assert_eq!(g.x, Some(240));
    assert_eq!(g.y, Some(180));
    assert!(!g.x_from_right);
    assert!(!g.y_from_bottom);

    let g2 = parse_cli_geometry("800x600").unwrap();
    assert_eq!(g2.w, Some(800));
    assert_eq!(g2.h, Some(600));
    assert_eq!(g2.x, None);
    assert_eq!(g2.y, None);

    let g3 = parse_cli_geometry("+100-50").unwrap();
    assert_eq!(g3.w, None);
    assert_eq!(g3.x, Some(100));
    assert_eq!(g3.y, Some(50));
    assert!(!g3.x_from_right);
    assert!(g3.y_from_bottom);

    let g4 = parse_cli_geometry("900x500+-10+20").unwrap();
    assert_eq!(g4.x, Some(-10));
    assert_eq!(g4.y, Some(20));

    assert!(parse_cli_geometry("").is_err());
    assert!(parse_cli_geometry("0x500").is_err());
    assert!(parse_cli_geometry("800x600+10").is_err());
}

#[test]
fn test_clamp_to_workarea() {
    let wa = Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2080,
    };
    let inside = clamp_to_workarea(
        WindowGeom {
            x: 240,
            y: 180,
            w: 1100,
            h: 700,
            maximized: false,
        },
        wa,
    );
    assert_eq!(inside.x, 240);
    assert_eq!(inside.y, 180);
    assert_eq!(inside.w, 1100);
    assert_eq!(inside.h, 700);

    let off = clamp_to_workarea(
        WindowGeom {
            x: 5000,
            y: -200,
            w: 4500,
            h: 100,
            maximized: false,
        },
        wa,
    );
    assert_eq!(off.w, 3840);
    assert_eq!(off.h, MIN_WIN_H);
    assert_eq!(off.x, 0);
    assert_eq!(off.y, 0);
}

#[test]
fn test_save_and_load_exact_physical_and_legacy_logical() {
    let p = tmp_path("roundtrip");
    let dir = p.parent().unwrap().to_path_buf();

    // 1. Legacy GTK3 logical pixels (no `px` block) at 200% scale
    fs::write(
        &p,
        r#"{"main":{"x":233,"y":277,"w":920,"h":580,"max":false}}"#,
    )
    .unwrap();
    let loaded_legacy = load_saved_geometry(&p, 2.0).unwrap();
    assert_eq!(
        loaded_legacy,
        WindowGeom {
            x: 466,
            y: 554,
            w: 1840,
            h: 1160,
            maximized: false,
        }
    );

    // 2. Odd physical pixel coordinates round-trip with 0 pixel loss at 200% scale!
    let odd = WindowGeom {
        x: 241,
        y: 183,
        w: 1101,
        h: 703,
        maximized: false,
    };
    save_window_geometry(&p, odd, 2.0);
    assert_eq!(load_saved_geometry(&p, 2.0).unwrap(), odd);

    // 3. Scale change (2.0 -> 1.0) gracefully rescales logical coordinates
    let rescaled = load_saved_geometry(&p, 1.0).unwrap();
    assert_eq!(rescaled.x, 121);
    assert_eq!(rescaled.y, 92);
    assert_eq!(rescaled.w, 551);
    assert_eq!(rescaled.h, 352);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_wm_normal_hints_encoding() {
    let h = build_wm_normal_hints(240, 180, 1100, 700, true);
    assert_eq!(
        h[0],
        US_POSITION | P_POSITION | US_SIZE | P_SIZE | P_MIN_SIZE | P_WIN_GRAVITY
    );
    assert_eq!(h[1], 240);
    assert_eq!(h[2], 180);
    assert_eq!(h[3], 1100);
    assert_eq!(h[4], 700);
    assert_eq!(h[5], MIN_WIN_W as u32);
    assert_eq!(h[6], MIN_WIN_H as u32);
    assert_eq!(h[17], u32::from(Gravity::NORTH_WEST));

    let h_nopos = build_wm_normal_hints(0, 0, 1840, 1160, false);
    assert_eq!(h_nopos[0], P_SIZE | P_MIN_SIZE | P_WIN_GRAVITY);
}
