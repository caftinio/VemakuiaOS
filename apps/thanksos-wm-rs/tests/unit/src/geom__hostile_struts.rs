// Tests moved from src/geom.rs (module `hostile_struts`). Compiled only in test builds.
use super::*;

#[test]
fn extreme_strut_values_never_overflow() {
    let screen = Rect::new(0, 0, 3840, 2160);
    for v in [0x7fff_ffffu32, u32::MAX, 0x4000_0000] {
        for len in [4usize, 12] {
            let mut raw = vec![v; len];
            raw[0] = 40;
            if let Some(s) = Strut::from_cardinals(&raw, 3840, 2160) {
                let wa = workarea(screen, &[s], 3840, 2160);
                assert!(wa.w >= screen.w / 4 && wa.h >= screen.h / 4, "{v:#x}/{len}: {wa:?}");
            }
        }
    }
}
