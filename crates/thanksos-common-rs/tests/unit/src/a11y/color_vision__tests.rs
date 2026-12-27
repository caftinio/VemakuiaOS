// Tests moved from src/a11y/color_vision.rs (module `tests`). Compiled only in test builds.
use super::*;

fn rgb_distance(a: Rgb, b: Rgb) -> f64 {
    let dr = f64::from(a.0) - f64::from(b.0);
    let dg = f64::from(a.1) - f64::from(b.1);
    let db = f64::from(a.2) - f64::from(b.2);
    (dr * dr + dg * dg + db * db).sqrt()
}

#[test]
fn test_mode_roundtrip_and_presets() {
    for mode in ColorVisionMode::ALL {
        assert_eq!(ColorVisionMode::from_str_opt(mode.as_str()), Some(mode));
        assert!(!mode.display_name().is_empty());
    }
    assert_eq!(ColorVisionMode::from_str_opt("NONE"), Some(ColorVisionMode::Off));
    assert_eq!(ColorVisionMode::from_str_opt("deutan"), Some(ColorVisionMode::Deuteranopia));
    assert_eq!(ColorVisionMode::from_str_opt("unknown"), None);
    assert_eq!(ColorVisionStrengthPreset::Mild.percent(), 35);
    assert_eq!(ColorVisionStrengthPreset::Moderate.percent(), 65);
    assert_eq!(ColorVisionStrengthPreset::Strong.percent(), 100);
}

#[test]
fn test_off_and_zero_strength_are_exact_identity() {
    let samples = [
        (0, 0, 0),
        (255, 255, 255),
        (220, 40, 40),
        (40, 190, 60),
        (56, 189, 248),
        (137, 89, 211),
    ];
    for rgb in samples {
        for mode in ColorVisionMode::ALL {
            assert_eq!(daltonize_rgb(rgb, ColorVisionMode::Off, 100), rgb);
            assert_eq!(daltonize_rgb(rgb, mode, 0), rgb);
            assert_eq!(simulate_rgb(rgb, ColorVisionMode::Off, 100), rgb);
            assert_eq!(simulate_rgb(rgb, mode, 0), rgb);
        }
    }

    let mut buf = vec![40, 190, 60, 255, 220, 40, 40, 128];
    let orig = buf.clone();
    daltonize_bgra_inplace(&mut buf, ColorVisionMode::Off, 100);
    assert_eq!(buf, orig);
    daltonize_bgra_inplace(&mut buf, ColorVisionMode::Protanopia, 0);
    assert_eq!(buf, orig);
}

#[test]
fn test_protanopia_and_deuteranopia_increase_red_green_separation() {
    let pure_red = (220, 40, 40);
    let pure_green = (40, 190, 60);

    for mode in [ColorVisionMode::Protanopia, ColorVisionMode::Deuteranopia] {
        let sim_red_before = simulate_rgb(pure_red, mode, 100);
        let sim_green_before = simulate_rgb(pure_green, mode, 100);
        let dist_before = rgb_distance(sim_red_before, sim_green_before);

        let dalt_red = daltonize_rgb(pure_red, mode, 100);
        let dalt_green = daltonize_rgb(pure_green, mode, 100);
        let sim_red_after = simulate_rgb(dalt_red, mode, 100);
        let sim_green_after = simulate_rgb(dalt_green, mode, 100);
        let dist_after = rgb_distance(sim_red_after, sim_green_after);

        assert!(
            dist_after > dist_before + 25.0,
            "{mode:?}: expected daltonization to increase simulated red/green separation (before={dist_before:.1}, after={dist_after:.1})"
        );
    }

    // Verify Tritanopia increases separation on classic blue-yellow confusion pairs
    // (same L/M luminance, differing in S-cone blue channel).
    let green_trit = (30, 170, 50);
    let cyan_trit = (30, 170, 220);
    let t_dist_before = rgb_distance(
        simulate_rgb(green_trit, ColorVisionMode::Tritanopia, 100),
        simulate_rgb(cyan_trit, ColorVisionMode::Tritanopia, 100),
    );
    let t_dist_after = rgb_distance(
        simulate_rgb(daltonize_rgb(green_trit, ColorVisionMode::Tritanopia, 100), ColorVisionMode::Tritanopia, 100),
        simulate_rgb(daltonize_rgb(cyan_trit, ColorVisionMode::Tritanopia, 100), ColorVisionMode::Tritanopia, 100),
    );
    assert!(
        t_dist_after > t_dist_before + 25.0,
        "Tritanopia: expected daltonization to separate green/cyan confusion pair (before={t_dist_before:.1}, after={t_dist_after:.1})"
    );
}

#[test]
fn test_grayscale_produces_equal_rgb_channels() {
    let colors = [(220, 40, 40), (40, 190, 60), (56, 189, 248), (255, 215, 0)];
    for rgb in colors {
        let sim = simulate_rgb(rgb, ColorVisionMode::Grayscale, 100);
        assert_eq!(sim.0, sim.1);
        assert_eq!(sim.1, sim.2);

        let dalt = daltonize_rgb(rgb, ColorVisionMode::Grayscale, 100);
        assert_eq!(dalt.0, dalt.1);
        assert_eq!(dalt.1, dalt.2);
    }

    let mut bgra = vec![248, 189, 56, 210, 40, 40, 220, 255];
    daltonize_bgra_inplace(&mut bgra, ColorVisionMode::Grayscale, 100);
    for px in bgra.as_chunks::<4>().0 {
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
    }
    assert_eq!(bgra[3], 210);
    assert_eq!(bgra[7], 255);
}

#[test]
fn test_bgra_inplace_matches_daltonize_rgb_and_preserves_alpha() {
    let mut bgra = vec![60, 190, 40, 177, 40, 40, 220, 99];
    daltonize_bgra_inplace(&mut bgra, ColorVisionMode::Deuteranopia, 65);
    let expected_0 = daltonize_rgb((40, 190, 60), ColorVisionMode::Deuteranopia, 65);
    let expected_1 = daltonize_rgb((220, 40, 40), ColorVisionMode::Deuteranopia, 65);

    assert!((i16::from(bgra[2]) - i16::from(expected_0.0)).abs() <= 1);
    assert!((i16::from(bgra[1]) - i16::from(expected_0.1)).abs() <= 1);
    assert!((i16::from(bgra[0]) - i16::from(expected_0.2)).abs() <= 1);
    assert_eq!(bgra[3], 177);

    assert!((i16::from(bgra[6]) - i16::from(expected_1.0)).abs() <= 1);
    assert!((i16::from(bgra[5]) - i16::from(expected_1.1)).abs() <= 1);
    assert!((i16::from(bgra[4]) - i16::from(expected_1.2)).abs() <= 1);
    assert_eq!(bgra[7], 99);
}

#[test]
fn test_semantic_status_colors_stay_distinct_under_simulation() {
    for dark in [true, false] {
        for mode in [ColorVisionMode::Protanopia, ColorVisionMode::Deuteranopia] {
            let (ok, warn, err) = semantic_status_colors(mode, dark);
            let s_ok = simulate_rgb(ok, mode, 100);
            let s_warn = simulate_rgb(warn, mode, 100);
            let s_err = simulate_rgb(err, mode, 100);
            assert!(rgb_distance(s_ok, s_warn) > 80.0);
            assert!(rgb_distance(s_ok, s_err) > 70.0);
            assert!(rgb_distance(s_warn, s_err) > 80.0);
        }
        let (g_ok, g_warn, g_err) = semantic_status_colors(ColorVisionMode::Grayscale, dark);
        assert_eq!(g_ok.0, g_ok.1);
        assert_eq!(g_warn.0, g_warn.1);
        assert_eq!(g_err.0, g_err.1);
        assert_ne!(g_ok, g_warn);
        assert_ne!(g_warn, g_err);
    }
}
