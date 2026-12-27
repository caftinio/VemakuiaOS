// Tests moved from src/icon.rs (module `tests`). Compiled only in test builds.
use super::*;

fn at(i: &Icon, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * i.side + x) * 4) as usize;
    i.bgra[o..o + 4].try_into().unwrap()
}

#[test]
fn best_size_wins() {
    assert_eq!(pick(&[(256, 256), (16, 16), (48, 48), (32, 32)], 32), Some(3));
    assert_eq!(pick(&[(16, 16), (24, 24)], 32), Some(1));
    assert_eq!(pick(&[(256, 256), (48, 48)], 32), Some(1));
    assert_eq!(pick(&[], 32), None);
}

#[test]
fn same_size_is_copied_exactly() {
    let src: Vec<u32> = (0..16).map(|i| 0xff00_0000 | (i * 0x0a0b0c)).collect();
    let icon = Icon::from_argb(4, 4, &src, 4).unwrap();
    for (i, p) in src.iter().enumerate() {
        assert_eq!(at(&icon, i as u32 % 4, i as u32 / 4), p.to_le_bytes());
    }
}

#[test]
fn scaling_averages_without_dark_fringes() {
    // Opaque white beside fully transparent black: the mix stays white, only its alpha drops.
    let icon = Icon::from_argb(2, 2, &[0xffff_ffff, 0, 0xffff_ffff, 0], 1).unwrap();
    assert_eq!(at(&icon, 0, 0), [255, 255, 255, 128]);
    // Fractional downscale keeps a flat colour flat.
    let icon = Icon::from_argb(48, 48, &[0xff12_3456; 48 * 48], 32).unwrap();
    assert!(icon.bgra.chunks(4).all(|p| p == [0x56, 0x34, 0x12, 0xff]));
    // Wide pictures are centred, not stretched.
    let icon = Icon::from_argb(4, 2, &[0xffff_0000; 8], 4).unwrap();
    assert_eq!((at(&icon, 0, 0)[3], at(&icon, 0, 1)[3], at(&icon, 0, 3)[3]), (0, 255, 0));
}

#[test]
fn hostile_sizes_are_refused() {
    assert!(Icon::from_argb(0, 4, &[], 16).is_none());
    assert!(Icon::from_argb(70_000, 70_000, &[0; 4], 16).is_none());
    assert!(Icon::from_argb(4, 4, &[0xff00_0000; 15], 16).is_none());
    assert!(Icon::from_argb(2, 2, &[0; 4], 16).is_none(), "nothing visible");
}
