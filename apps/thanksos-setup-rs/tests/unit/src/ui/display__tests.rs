// Tests moved from src/ui/display.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn recommended_scales() {
    assert_eq!(recommended_scale(3840, 2160, 600, 340), 2.0, "27\" 4K");
    assert_eq!(recommended_scale(3840, 2160, 0, 0), 2.0, "4K, size unknown");
    assert_eq!(recommended_scale(3840, 2160, 1210, 680), 1.5, "55\" 4K TV");
    assert_eq!(recommended_scale(2560, 1440, 597, 336), 1.25, "27\" 1440p");
    assert_eq!(recommended_scale(2560, 1600, 286, 179), 2.0, "13\" 2560x1600");
    assert_eq!(recommended_scale(1920, 1080, 310, 174), 1.5, "14\" 1080p");
    assert_eq!(recommended_scale(1920, 1080, 344, 194), 1.25, "15.6\" 1080p");
    assert_eq!(recommended_scale(1920, 1080, 527, 296), 1.0, "24\" 1080p");
    assert_eq!(recommended_scale(1920, 1080, 16, 9), 1.0, "bogus EDID size");
    assert_eq!(recommended_scale(1366, 768, 344, 194), 1.0);
    assert_eq!(nearest_offered(1.1), 1.0);
    assert_eq!(nearest_offered(1.8), 1.75);
    assert_eq!(nearest_offered(2.6), 2.0);
    assert!(diagonal_inches(16, 9).is_none());
    assert!((diagonal_inches(527, 296).unwrap() - 23.8).abs() < 0.1);
}

#[test]
fn rates() {
    let m = randr::ModeInfo {
        id: 1, width: 1920, height: 1080, dot_clock: 148_500_000, hsync_start: 0, hsync_end: 0,
        htotal: 2200, hskew: 0, vsync_start: 0, vsync_end: 0, vtotal: 1125, name_len: 0,
        mode_flags: randr::ModeFlag::from(0u32),
    };
    assert!((mode_rate(&m) - 60.0).abs() < 0.01);
    let d = MonitorMode { output: "DP-1".into(), w: 2560, h: 1440, rate: 143.97, x: 0, y: 0, primary: true, mm_w: 0, mm_h: 0 };
    assert_eq!(describe(&d), "2560 × 1440 @ 144 Hz");
}
