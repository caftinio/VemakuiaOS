// Tests moved from src/layout.rs (module `tests`). Compiled only in test builds.
use super::*;

const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

#[test]
fn bands_touch_without_seams_at_every_scale() {
    for s in SCALES {
        let (w, h) = window_size(s, DEFAULT_W, DEFAULT_H);
        assert_eq!((w, h), (snap(900.0, s), snap(600.0, s)));
        let l = Layout::new(w, h, s, [80.0, 90.0, 60.0, 50.0]);
        assert_eq!(l.toolbar.1 + l.toolbar.3, l.address.1, "scale {s}");
        assert_eq!(l.address.1 + l.address.3, l.tree.1);
        assert_eq!(l.tree.0 + l.tree.2, l.splitter.0);
        assert_eq!(l.splitter.0 + l.splitter.2, l.list.0);
        assert_eq!(l.list.0 + l.list.2, w);
        assert_eq!(l.list.1 + l.list.3, l.status.1);
        assert_eq!(l.status.1 + l.status.3, h);
        assert_eq!(l.toolbar.2, w);
        // Columns tile the list exactly.
        assert_eq!(l.cols[0].0, l.list.0);
        for i in 1..5 {
            assert_eq!(l.cols[i - 1].0 + l.cols[i - 1].2, l.cols[i].0);
        }
        assert_eq!(l.cols[4].0 + l.cols[4].2, w);
        // Rows tile too, and the last full row stays above the status bar.
        for i in 1..l.list_rows() {
            let (a, b) = (l.list_row(i - 1), l.list_row(i));
            assert_eq!(a.1 + a.3, b.1);
        }
        let last = l.list_row(l.list_rows() - 1);
        assert!(last.1 + last.3 <= l.status.1);
        assert_eq!(l.list_row(0).1, l.header.1 + l.header.3);
        assert_eq!(l.list_row_at(l.list.0 + 3, l.list_row(2).1 + 1), Some(2));
        assert_eq!(l.list_row_at(l.list.0 + 3, l.header.1 + 1), None);
        assert_eq!(l.tree_row_at(3, l.tree_row(1).1), Some(1));
        assert_eq!(l.b, ((s).round() as i32).max(1));
        // Toolbar buttons sit inside the toolbar and left of the search field.
        assert!(l.buttons[3].0 + l.buttons[3].2 < l.search.0);
        assert!(l.search.0 + l.search.2 < w);
    }
}

#[test]
fn minimum_size_still_lays_out() {
    let (w, h) = window_size(1.5, 100.0, 100.0);
    assert_eq!((w, h), (snap(640.0, 1.5), snap(420.0, 1.5)));
    let l = Layout::new(w, h, 1.5, [80.0, 90.0, 60.0, 50.0]);
    assert!(l.cols[0].2 > 0);
    assert!(l.list_rows() >= 10);
}
