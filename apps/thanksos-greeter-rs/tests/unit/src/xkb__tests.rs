// Tests moved from src/xkb.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn vmod_index_follows_the_set_bits_of_the_names_mask() {
    // Bits 0, 1, 4, 7 have names [A, B, NumLock, D]: NumLock is vmod 4.
    assert_eq!(vmod_index_named(0b1001_0011, &[10, 11, 42, 13], 42), Some(4));
    assert_eq!(vmod_index_named(0b1001_0011, &[10, 11, 42, 13], 99), None);
    // Fewer names than bits never indexes past the list.
    assert_eq!(vmod_index_named(0b1111, &[42], 42), Some(0));
    assert_eq!(vmod_index_named(0, &[42], 42), None);
}

fn out(name: &str, w: u32, h: u32, mm_w: u32, mm_h: u32, primary: bool) -> ScreenOutput {
    ScreenOutput {
        name: name.into(),
        x: 0,
        y: 0,
        w,
        h,
        mm_w,
        mm_h,
        primary,
    }
}

#[test]
fn auto_scale_per_output_class() {
    // 24" 1080p (~92 DPI) stays at 100 %.
    assert_eq!(fit_output(&out("HDMI-1", 1920, 1080, 527, 296, true)), 1.0);
    // 27" 1440p (~109 DPI) stays at 100 %.
    assert_eq!(fit_output(&out("DP-1", 2560, 1440, 597, 336, true)), 1.0);
    // 14" 1440p laptop (~210 DPI) is clamped by its own 720-row floor.
    let lap = fit_output(&out("eDP-1", 2560, 1440, 309, 174, true));
    assert!((1440.0 / lap) >= 720.0);
    // 31.5" 4K (139.7 DPI) is integer 200 %, never a fractional 150 %.
    assert_eq!(fit_output(&out("HDMI-0", 3840, 2160, 698, 393, true)), 2.0);
    // 4K with no EDID size is also 200 %.
    assert_eq!(fit_output(&out("HDMI-0", 3840, 2160, 0, 0, true)), 2.0);
}

#[test]
fn mixed_4k_and_1080p_scale_independently() {
    let outs = [
        out("HDMI-0", 3840, 2160, 698, 393, true),
        out("DP-0", 1920, 1080, 527, 296, false),
    ];
    let primary = pick_primary(&outs).unwrap();
    assert_eq!(fit_output(primary), 2.0);
    assert_eq!(fit_output(&outs[1]), 1.0);
}
