// Tests moved from src/scale.rs (module `tests`). Compiled only in test builds.
use super::*;

fn make_edid(w: i32, h: i32, wmm: i32, hmm: i32) -> Vec<u8> {
    let mut d = vec![0u8; 128];
    d[0..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    d[21] = (wmm / 10) as u8;
    d[22] = (hmm / 10) as u8;
    d[54] = 0x01;
    d[55] = 0x1d;
    d[56] = (w & 255) as u8;
    d[58] = ((w >> 8) << 4) as u8;
    d[59] = (h & 255) as u8;
    d[61] = ((h >> 8) << 4) as u8;
    d[66] = (wmm & 255) as u8;
    d[67] = (hmm & 255) as u8;
    d[68] = (((wmm >> 8) << 4) | (hmm >> 8)) as u8;
    d
}

#[test]
fn test_fit_scale_standard_panels() {
    // 15.6" 1366x768 -> 1.0
    assert_eq!(fit_scale(1366, 768, 344, 194), 1.0);
    // 15.6" 1080p -> 1.5
    assert_eq!(fit_scale(1920, 1080, 344, 194), 1.5);
    // 27" 4K -> 1.75
    assert_eq!(fit_scale(3840, 2160, 597, 336), 1.75);
    // 32" 4K -> 1.5
    assert_eq!(fit_scale(3840, 2160, 697, 392), 1.5);
    // No physical size, 2160p -> 2.0; 1080p -> 1.0
    assert_eq!(fit_scale(3840, 2160, 0, 0), 2.0);
    assert_eq!(fit_scale(1920, 1080, 0, 0), 1.0);
}

#[test]
fn test_edid_parsing() {
    let ed = make_edid(3840, 2160, 597, 336);
    assert_eq!(edid_size(&ed), Some((3840, 2160, 597, 336)));
    assert_eq!(edid_size(&[0u8; 64]), None);
}

#[test]
fn test_zone_sizes_hostile_scale_is_bounded() {
    for sc in [f64::NAN, f64::INFINITY, -5.0, 1e300] {
        let z = ZoneSizes::from_scale(sc);
        assert!((1..=MAX_ZONE_PX).contains(&z.frame_px), "{sc}: {z:?}");
        assert!((0..=MAX_ZONE_PX).contains(&z.corner), "{sc}: {z:?}");
        assert!(z.outside_depth() >= 1);
    }
}

#[test]
fn test_edid_truncated_and_garbage() {
    let mut ed = make_edid(3840, 2160, 597, 336);
    ed[0] = 0x12;
    assert_eq!(edid_size(&ed), None);
    assert_eq!(edid_size(&[]), None);
    // Valid header but empty detailed timing descriptor
    let mut ed = make_edid(3840, 2160, 597, 336);
    ed[54] = 0;
    ed[55] = 0;
    assert_eq!(edid_size(&ed), None);
    // Zero physical size in the descriptor falls back to the basic block (cm)
    let mut ed = make_edid(1920, 1080, 0, 0);
    ed[21] = 53;
    ed[22] = 30;
    assert_eq!(edid_size(&ed), Some((1920, 1080, 530, 300)));
}

#[test]
fn test_fit_scale_degenerate_inputs() {
    assert_eq!(fit_scale(0, 0, 0, 0), 1.0);
    assert_eq!(fit_scale(-1, 1080, 10, 10), 1.0);
    // Tiny mm values (absurd DPI) are rejected and never exceed 3.0
    let s = fit_scale(7680, 4320, 1, 1);
    assert!((1.0..=3.0).contains(&s));
}

#[test]
fn test_drm_widest_missing_sysroot() {
    let dir = std::env::temp_dir().join(format!("thanksos-eg-nosys-{}", std::process::id()));
    assert_eq!(drm_widest(Some(&dir)), None);
}

#[test]
fn test_zone_sizes_formula() {
    let z1 = ZoneSizes::from_scale(1.0);
    assert_eq!((z1.frame_px, z1.corner, z1.outline), (8, 12, 4));
    let z15 = ZoneSizes::from_scale(1.5);
    assert_eq!((z15.frame_px, z15.corner, z15.outline), (11, 18, 6));
    let z175 = ZoneSizes::from_scale(1.75);
    assert_eq!((z175.frame_px, z175.corner, z175.outline), (12, 21, 7));
    let z2 = ZoneSizes::from_scale(2.0);
    assert_eq!((z2.frame_px, z2.corner, z2.outline), (13, 24, 8));
    let z25 = ZoneSizes::from_scale(2.5);
    assert_eq!((z25.frame_px, z25.corner, z25.outline), (16, 30, 10));
}
