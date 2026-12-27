// Tests moved from src/bar.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_place_all_corners() {
    let area = Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2160,
    };
    assert_eq!(place("top-left", (130, 280), area, (112, 120)), (112, 120));
    assert_eq!(
        place("top-right", (130, 280), area, (112, 120)),
        (3840 - 112 - 130, 120)
    );
    assert_eq!(
        place("top-center", (130, 280), area, (112, 120)),
        ((3840 - 130) / 2, 120)
    );
    assert_eq!(
        place("bottom-left", (130, 280), area, (112, 120)),
        (112, 2160 - 120 - 280)
    );
    assert_eq!(
        place("bottom-right", (130, 280), area, (112, 120)),
        (3840 - 112 - 130, 2160 - 120 - 280)
    );
}

#[test]
fn test_fallback_workarea_is_clipped_to_the_primary_monitor() {
    let r = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    // Two 4K monitors side by side, primary on the left, a 80 px bottom panel:
    // _NET_WORKAREA spans both, so top-right must land on the primary's right edge.
    let net = r(0, 0, 7680, 2080);
    let primary = r(0, 0, 3840, 2160);
    let area = monitor_workarea(net, primary);
    assert_eq!(area, r(0, 0, 3840, 2080));
    assert_eq!(
        place("top-right", (130, 280), area, (112, 120)),
        (3840 - 112 - 130, 120)
    );
    assert_eq!(
        place("top-center", (130, 280), area, (112, 120)),
        ((3840 - 130) / 2, 120)
    );
    // Primary on the right of a 1080p monitor: the panel stays on the primary.
    let area = monitor_workarea(r(0, 0, 5760, 2160), r(1920, 0, 3840, 2160));
    assert_eq!(area, r(1920, 0, 3840, 2160));
    assert_eq!(place("top-left", (130, 280), area, (112, 120)), (1920 + 112, 120));
    // Single monitor: unchanged.
    assert_eq!(monitor_workarea(r(0, 0, 3840, 2080), primary), r(0, 0, 3840, 2080));
    // No overlap (bogus hint): the monitor itself.
    assert_eq!(monitor_workarea(r(9000, 0, 10, 10), primary), primary);
}
