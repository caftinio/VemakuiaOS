// Tests moved from src/dpi.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::frame::Metrics;

const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

#[test]
fn rescaled_sizes_stay_within_x11_limits() {
    // 32 000 px at 100 % (the largest a client may ask for) on a 300 % monitor.
    let (w, h) = client_size((32_000.0, 10_000.0), 3.0);
    assert_eq!((w, h), (crate::geom::MAX_DIM, 30_000), "96 000 is clamped, 30 000 fits");
    assert!(u16::try_from(w).is_ok() && i16::try_from(w).is_ok(), "fits ConfigureNotify unnarrowed");
    assert_eq!(thanksos_common_rs::monitor_scale::MAX_LEN, crate::geom::MAX_DIM, "one limit for both");
}

/// Tiny deterministic generator, so the random hops are the same on every run.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

#[test]
fn round_trips_through_every_scale_never_drift() {
    let mut rng = Lcg(7);
    for w in (1..=4000).step_by(3) {
        let h = 4001 - w;
        let start = SCALES[(w as usize) % SCALES.len()];
        let logical = (f64::from(w) / f64::from(start), f64::from(h) / f64::from(start));
        // 25 random hops per size; the WM keeps `logical`, so every hop starts from it, never
        // from the rounded pixels of the previous one.
        for _ in 0..25 {
            let to = SCALES[(rng.next() % 5) as usize];
            let size = client_size(logical, to);
            assert!((f64::from(size.0) - logical.0 * f64::from(to)).abs() <= 0.5 + 1e-9);
            assert!((f64::from(size.1) - logical.1 * f64::from(to)).abs() <= 0.5 + 1e-9);
        }
        assert_eq!(client_size(logical, start), (w, h), "back at the start scale: the exact size");
    }
    // An odd size: 801x601 at 200 % is 401x301 at 100 % and exactly 801x601 again.
    let l = (400.5, 300.5);
    assert_eq!(client_size(l, 1.0), (401, 301));
    assert_eq!(client_size(l, 1.25), (501, 376));
    assert_eq!(client_size(l, 2.0), (801, 601));
}

#[test]
fn drag_keeps_the_grab_point_on_the_title_bar() {
    // 300 px from the frame's left edge at 200 % is 150 px at 100 %.
    assert_eq!(drag_anchor((4300, 400), (4000, 380), 2.0, 1.0, true), (4150, 390));
    for (a, b) in [(2.0f32, 1.0f32), (1.0, 2.0), (1.25, 1.75), (1.5, 1.0)] {
        for gx in [0, 1, 37, 300, 799] {
            for gy in [0, 5, 30, 61] {
                let p = (5000, 900);
                let o = (p.0 - gx, p.1 - gy);
                let n = drag_anchor(p, o, a, b, true);
                let want = (f64::from(gx) / f64::from(a), f64::from(gy) / f64::from(a));
                let got = (f64::from(p.0 - n.0) / f64::from(b), f64::from(p.1 - n.1) / f64::from(b));
                assert!((got.0 - want.0).abs() * f64::from(b) <= 0.5 + 1e-9, "{a}->{b} {gx}");
                assert!((got.1 - want.1).abs() * f64::from(b) <= 0.5 + 1e-9, "{a}->{b} {gy}");
                // A title-bar grab stays inside the title bar at the new scale.
                let ta = Metrics::new(a, 31).title;
                let tb = Metrics::new(b, 31).title;
                if gy < ta {
                    assert!(p.1 - n.1 <= tb, "{a}->{b} gy={gy}");
                }
            }
        }
    }
    assert_eq!(drag_anchor((4300, 400), (4000, 380), 2.0, 1.0, false).0, 4000, "legacy keeps x");
}

#[test]
fn transfer_keeps_the_logical_offset() {
    assert_eq!(transfer_point((400, 300), (0, 0), (3840, 0), 2.0, 1.0), (4040, 150));
    assert_eq!(transfer_point((4040, 150), (3840, 0), (0, 0), 1.0, 2.0), (400, 300));
}

#[test]
fn frames_at_fractional_scales_use_the_single_scale_metrics() {
    // Title 31 lpx: 31 / 39 / 47 / 54 / 62 px, border 1 / 1 / 2 / 2 / 2.
    let t: Vec<i32> = SCALES.iter().map(|&s| Metrics::new(s, 31).title).collect();
    let b: Vec<i32> = SCALES.iter().map(|&s| Metrics::new(s, 31).border).collect();
    assert_eq!(t, [31, 39, 47, 54, 62]);
    assert_eq!(b, [1, 1, 2, 2, 2]);
}

/// The window manager never changes how an output scans out: no transform, no filter, no
/// panning, no mode or CRTC change. The main (gaming) output is only ever read.
#[test]
fn the_wm_never_writes_randr() {
    let sources = [
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ewmh.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/events.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/framesync.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/organize.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dpi.rs")),
    ];
    let banned = [
        "randr_set_crtc_transform",
        "randr_set_crtc_config",
        "randr_set_panning",
        "randr_set_screen_size",
        "randr_change_output_property",
        "randr_set_output_primary",
        "randr_create_mode",
    ];
    for src in sources {
        let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
        for b in banned {
            assert!(!code.contains(b), "{b} in WM code");
        }
    }
}
