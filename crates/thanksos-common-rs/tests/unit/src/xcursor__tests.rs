// Tests moved from src/xcursor.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_fallback_cursor_dimensions_and_blank() {
    let (bw, bh, bx, by, bpx) = synthesize_fallback_cursor(CursorKind::Blank, 48);
    assert_eq!((bw, bh, bx, by), (1, 1, 0, 0));
    assert_eq!(bpx, vec![0, 0, 0, 0]);

    let (tw, th, tx, ty, tpx) = synthesize_fallback_cursor(CursorKind::Text, 48);
    assert_eq!((tw, th, tx, ty), (48, 48, 24, 24));
    assert_eq!(tpx.len(), 48 * 48 * 4);
    assert!(tpx.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
}

#[test]
fn test_cursor_kind_names_non_empty() {
    for kind in [
        CursorKind::Arrow,
        CursorKind::Text,
        CursorKind::Pointer,
        CursorKind::Grab,
        CursorKind::Grabbing,
        CursorKind::Crosshair,
        CursorKind::ResizeEW,
        CursorKind::ResizeNS,
        CursorKind::ResizeNWSE,
        CursorKind::ResizeNESW,
        CursorKind::Wait,
    ] {
        assert!(!kind.xcursor_names().is_empty());
    }
    assert!(CursorKind::Blank.xcursor_names().is_empty());
}
