// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_scrollbar_thumb_never_panics_on_tiny_panes() {
    // 16 px track (tiny split pane) with a 48 px minimum at 200 %: capped, no panic.
    assert_eq!(scrollbar_thumb_h(500, 4, 504, 16, 48), 16);
    assert_eq!(scrollbar_thumb_h(0, 4, 4, 16, 48), 16);
    assert_eq!(scrollbar_thumb_h(10, 20, 30, 300, 48), 200);
    assert_eq!(scrollbar_thumb_h(100_000, 20, 100_020, 300, 48), 48);
    assert!(scrollbar_thumb_h(5, 0, 0, 0, 48) >= 0);
}

#[test]
fn test_only_ascii_glyphs_share_a_text_run() {
    assert!(run_cell_batchable('a'));
    assert!(run_cell_batchable(' '));
    assert!(run_cell_batchable('~'));
    // Box drawing, Cyrillic, symbols and wide glyphs are placed cell by cell so a
    // fallback font with another advance can never push later columns off the grid.
    for ch in ['─', '┌', 'ї', '✓', '日', '😀'] {
        assert!(!run_cell_batchable(ch), "{ch} must be drawn at its own cell");
    }
    assert!(!run_cell_batchable(WIDE_SPACER));
}
