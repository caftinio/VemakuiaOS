// Tests moved from src/windows.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_is_valid_capture_rejects_black_and_snow() {
    let black = vec![0u8; 32 * 32 * 4];
    assert!(!is_valid_capture(&black, 32, 32));

    let mut solid = vec![0u8; 32 * 32 * 4];
    for px in solid.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[0x5f, 0x3a, 0x1e, 0xff]);
    }
    assert!(is_valid_capture(&solid, 32, 32));

    // Checkerboard extreme RGB snow (>95% sharp jumps)
    let mut snow = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let off = (y * 32 + x) * 4;
            if (x + y) % 2 == 0 {
                snow[off..off + 4].copy_from_slice(&[10, 10, 10, 255]);
            } else {
                snow[off..off + 4].copy_from_slice(&[240, 240, 240, 255]);
            }
        }
    }
    assert!(!is_valid_capture(&snow, 32, 32));
}

#[test]
fn test_default_desktop_name_detection() {
    assert!(is_default_desktop_name("Workspace 1"));
    assert!(is_default_desktop_name("Desktop 12"));
    assert!(!is_default_desktop_name("Gaming"));
    assert!(!is_default_desktop_name("Workspace X"));
}
