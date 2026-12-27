// Tests moved from src/live_engine/palette.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn live_color_parses_round_trips_and_defaults() {
    for c in LiveColor::ALL {
        assert_eq!(LiveColor::parse(c.key()), c);
    }
    assert_eq!(LiveColor::parse(" Hue-Shift "), LiveColor::HueShift);
    assert_eq!(LiveColor::parse("BOREALIS"), LiveColor::Borealis);
    assert_eq!(LiveColor::parse("rainbow"), LiveColor::Default);
    assert_eq!(LiveColor::parse(""), LiveColor::Default);
    assert_eq!(LiveColor::default().key(), "default");
}

#[test]
fn hue_shift_wraps_seamlessly_and_cycles_the_prism() {
    assert!(hue_shift_deg(0.0).abs() < 1e-3);
    assert!(hue_shift_deg(999.999) > 359.9 || hue_shift_deg(999.999) < 0.1);
    // ≈ 14°/s at speed 1 (phase advances 0.45 per second).
    assert!((HUE_DEG_PER_PHASE * 0.45 - 1.944).abs() < 0.05);
    let dom = |c: Rgb| (0..3).max_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
    let start = prism(0.0).glow;
    assert!(start[2] > 200.0 && start[1] > 150.0 && start[0] < 60.0, "cyan first: {start:?}");
    // Cyan → green → (gold) → red → blue/violet as the clock runs.
    let step = 1.0 / HUE_DEG_PER_PHASE;
    assert_eq!(dom(prism(60.0 * step).glow), 1, "emerald");
    assert_eq!(dom(prism(190.0 * step).glow), 0, "crimson");
    assert_eq!(dom(prism(280.0 * step).glow), 2, "violet");
}
