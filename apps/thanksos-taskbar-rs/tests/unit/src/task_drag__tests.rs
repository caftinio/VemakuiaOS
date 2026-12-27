// Tests moved from src/task_drag.rs (module `tests`). Compiled only in test builds.
use super::*;

fn row_rects(count: usize, start_x: i32, w: i32, gap: i32, h: i32) -> Vec<[i32; 4]> {
    (0..count)
        .map(|i| [start_x + (i as i32) * (w + gap), 0, w, h])
        .collect()
}

#[test]
fn test_drag_threshold_horizontal_vertical_and_multirow() {
    // Horizontal single-row: strictly checks horizontal delta (>= threshold)
    assert!(!drag_threshold_exceeded((100, 2120), (111, 2120), 12, false, false));
    assert!(drag_threshold_exceeded((100, 2120), (112, 2120), 12, false, false));
    assert!(drag_threshold_exceeded((100, 2120), (88, 2120), 12, false, false));
    // Pure vertical movement does not trigger single-row horizontal drag
    assert!(!drag_threshold_exceeded((100, 2120), (105, 2000), 12, false, false));

    // Vertical taskbar: checks vertical delta
    assert!(!drag_threshold_exceeded((40, 200), (40, 211), 12, true, false));
    assert!(drag_threshold_exceeded((40, 200), (40, 212), 12, true, false));
    assert!(!drag_threshold_exceeded((40, 200), (90, 205), 12, true, false));

    // Multi-row horizontal: either axis engages drag
    assert!(drag_threshold_exceeded((100, 2120), (100, 2108), 12, false, true));
    assert!(drag_threshold_exceeded((100, 2120), (112, 2120), 12, false, true));
}

#[test]
fn test_pull_off_cancel_distance() {
    // Horizontal bar height 80, cancel_dist 240
    assert!(!is_pulled_off_bar((500, 40), (3840, 80), false, 240));
    assert!(!is_pulled_off_bar((500, -100), (3840, 80), false, 240));
    assert!(!is_pulled_off_bar((500, -240), (3840, 80), false, 240));
    assert!(is_pulled_off_bar((500, -241), (3840, 80), false, 240));
    assert!(is_pulled_off_bar((500, 321), (3840, 80), false, 240));

    // Vertical bar width 120, cancel_dist 240
    assert!(!is_pulled_off_bar((60, 500), (120, 2160), true, 240));
    assert!(!is_pulled_off_bar((360, 500), (120, 2160), true, 240));
    assert!(is_pulled_off_bar((361, 500), (120, 2160), true, 240));
    assert!(is_pulled_off_bar((-241, 500), (120, 2160), true, 240));
}

#[test]
fn test_compute_drag_slot_single_icon_and_bounds_clamping() {
    // Empty
    assert_eq!(compute_drag_slot_and_pos(&[], (50, 40), (20, 20), false, false), None);

    // Single icon: always stays at slot 0 and exact rect origin
    let one = row_rects(1, 200, 96, 4, 80);
    assert_eq!(
        compute_drag_slot_and_pos(&one, (900, 40), (48, 40), false, false),
        Some((0, (200, 0)))
    );
    assert_eq!(
        compute_drag_slot_and_pos(&one, (-200, 40), (48, 40), false, false),
        Some((0, (200, 0)))
    );

    // 4 icons: slots at x = 200, 300, 400, 500 (w=96, gap=4 -> pitch=100, centers 248, 348, 448, 548)
    let four = row_rects(4, 200, 96, 4, 80);
    // Grabbed center of slot 0 (grab_offset = (48, 40)), drag far left past bound -> clamps to slot 0
    assert_eq!(
        compute_drag_slot_and_pos(&four, (-100, 40), (48, 40), false, false),
        Some((0, (200, 0)))
    );
    // Drag far right past bound -> clamps to slot 3
    assert_eq!(
        compute_drag_slot_and_pos(&four, (3000, 40), (48, 40), false, false),
        Some((3, (500, 0)))
    );
    // Drag across midpoint between slot 0 (248) and slot 1 (348) -> midpoint is 298
    assert_eq!(
        compute_drag_slot_and_pos(&four, (297, 40), (48, 40), false, false).unwrap().0,
        0
    );
    assert_eq!(
        compute_drag_slot_and_pos(&four, (299, 40), (48, 40), false, false).unwrap().0,
        1
    );
    // Drag across midpoint between slot 1 (348) and slot 2 (448) -> midpoint is 398
    assert_eq!(
        compute_drag_slot_and_pos(&four, (399, 40), (48, 40), false, false).unwrap().0,
        2
    );
}

#[test]
fn test_compute_drag_slot_vertical_and_multirow() {
    // Vertical 3 icons at y = 100, 200, 300 (h=96, gap=4)
    let col = vec![[0, 100, 120, 96], [0, 200, 120, 96], [0, 300, 120, 96]];
    assert_eq!(
        compute_drag_slot_and_pos(&col, (60, 248), (60, 48), true, false),
        Some((1, (0, 200)))
    );
    assert_eq!(
        compute_drag_slot_and_pos(&col, (60, 900), (60, 48), true, false),
        Some((2, (0, 300)))
    );

    // Multi-row 2x2 grid
    let grid = vec![
        [100, 0, 96, 80],
        [200, 0, 96, 80],
        [100, 80, 96, 80],
        [200, 80, 96, 80],
    ];
    assert_eq!(
        compute_drag_slot_and_pos(&grid, (248, 120), (48, 40), false, true),
        Some((3, (200, 80)))
    );
}

#[test]
fn test_reconcile_preserves_unpinned_and_mixed_order_across_refreshes() {
    let mut order: Vec<String> = Vec::new();
    let pins = vec!["a".into(), "b".into()];
    let unpinned = vec!["u1".into(), "u2".into()];

    // Initial build: pins followed by unpinned
    let r0 = reconcile_button_order(&mut order, &pins, &unpinned, false);
    assert_eq!(r0, vec!["a", "b", "u1", "u2"]);

    // User drags unpinned u2 ahead of u1 -> [a, b, u2, u1]
    assert!(reorder_vec(&mut order, 3, 2));
    assert_eq!(order, vec!["a", "b", "u2", "u1"]);

    // Subsequent _NET_CLIENT_LIST refresh reports [u1, u2] in original X11 order:
    // must NOT snap back!
    let r1 = reconcile_button_order(&mut order, &pins, &unpinned, false);
    assert_eq!(r1, vec!["a", "b", "u2", "u1"]);

    // User drags unpinned u2 between pinned a and b -> [a, u2, b, u1]
    assert!(reorder_vec(&mut order, 2, 1));
    assert_eq!(order, vec!["a", "u2", "b", "u1"]);

    // New unpinned app u3 opens -> appends at end while mixed order stays intact
    let unpinned2 = vec!["u1".into(), "u2".into(), "u3".into()];
    let r2 = reconcile_button_order(&mut order, &pins, &unpinned2, false);
    assert_eq!(r2, vec!["a", "u2", "b", "u1", "u3"]);

    // u2 closes -> removed cleanly, rest stay in order
    let unpinned3 = vec!["u1".into(), "u3".into()];
    let r3 = reconcile_button_order(&mut order, &pins, &unpinned3, false);
    assert_eq!(r3, vec!["a", "b", "u1", "u3"]);
}

#[test]
fn test_reconcile_external_pinned_config_change_and_extract_preserves_raw_case() {
    let mut order = vec!["alpha".into(), "u1".into(), "beta".into(), "gamma".into()];
    let new_pins = vec!["gamma".into(), "alpha".into(), "beta".into()];
    let unpinned = vec!["u1".into()];
    let r = reconcile_button_order(&mut order, &new_pins, &unpinned, true);
    assert_eq!(r, vec!["gamma", "u1", "alpha", "beta"]);

    // Raw case and .desktop suffix preserved when persisting pinned order
    let raw_cfg = vec![
        "org.Example.Alpha.desktop".into(),
        "BetaApp".into(),
        "gamma".into(),
    ];
    let dragged = vec![
        "u1".into(),
        "gamma".into(),
        "org.example.alpha".into(),
        "betaapp".into(),
    ];
    assert_eq!(
        extract_pinned_order(&dragged, &raw_cfg),
        vec!["gamma", "org.Example.Alpha.desktop", "BetaApp"]
    );
}

#[test]
fn test_apply_order_by_id_restores_snapshot() {
    let mut items = vec![("c", 3), ("a", 1), ("b", 2)];
    let snap = vec!["a".into(), "b".into(), "c".into()];
    apply_order_by_id(&mut items, &snap, |x| x.0);
    assert_eq!(items, vec![("a", 1), ("b", 2), ("c", 3)]);
}
