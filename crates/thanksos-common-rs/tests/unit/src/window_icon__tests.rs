// Tests moved from src/window_icon.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_encode_net_wm_icon_argb32_layout() {
    let ic1 = IconPixmap {
        w: 1,
        h: 1,
        rgba: vec![0x12, 0x34, 0x56, 0xfe],
    };
    let ic2 = IconPixmap {
        w: 2,
        h: 1,
        rgba: vec![0xff, 0x00, 0x00, 0xff, 0x00, 0x80, 0xff, 0x40],
    };
    let encoded = encode_net_wm_icon(&[&ic1, &ic2]);
    assert_eq!(
        encoded,
        vec![
            1,
            1,
            0xfe12_3456,
            2,
            1,
            0xffff_0000,
            0x4000_80ff,
        ]
    );
}

#[test]
fn test_encode_net_wm_icon_skips_empty_or_truncated() {
    let bad = IconPixmap {
        w: 4,
        h: 4,
        rgba: vec![0u8; 8],
    };
    let zero = IconPixmap {
        w: 0,
        h: 0,
        rgba: vec![],
    };
    assert!(encode_net_wm_icon(&[&bad, &zero]).is_empty());
}
