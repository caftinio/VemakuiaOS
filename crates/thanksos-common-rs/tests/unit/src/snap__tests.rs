// Tests moved from src/snap.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn neighbours_never_leave_a_seam() {
    for s in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut x = 0.0;
        let mut last_end = 0;
        for w in [7.0, 13.5, 22.0, 3.25, 8.0] {
            let r = snap_rect(x, 0.0, w, 10.0, s);
            assert_eq!(r[0], last_end, "scale {s}");
            last_end = r[0] + r[2];
            x += w;
        }
        assert_eq!(last_end, snap(x, s));
    }
}

#[test]
fn borders_are_uniform_and_visible() {
    assert_eq!(snap_border(1.0, 1.25), 1);
    assert_eq!(snap_border(1.0, 1.75), 2);
    assert_eq!(snap_border(0.2, 1.0), 1);
    assert_eq!(snap_border(1.0, 2.0), 2);
}
