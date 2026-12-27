// Tests moved from src/labels.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_wrap_camelcase_and_ellipsis() {
    // Fixed 10px per char width, max 140px (14 chars per line)
    let mut adv = |s: &str| (s.chars().count() as i32) * 10;
    let lines = wrap_label("VeryLongProjectReport_2026_Final.txt", &mut adv, 140, Some(2));
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "VeryLong");
    assert!(lines[1].ends_with(ELLIPSIS));
    assert!(adv(&lines[1]) <= 140);
}

#[test]
fn test_wrap_ukrainian_spaces_and_full_selected() {
    let mut adv = |s: &str| (s.chars().count() as i32) * 10;
    let lines = wrap_label("Нотатки є і ї ґ.txt", &mut adv, 140, Some(2));
    assert_eq!(lines, vec!["Нотатки є і ї", "ґ.txt"]);

    let full = wrap_label("VeryLongProjectReport_2026_Final.txt", &mut adv, 140, None);
    assert!(full.len() >= 3);
    assert!(!full.last().unwrap().ends_with(ELLIPSIS));
}

#[test]
fn test_unselected_and_selected_share_prefix() {
    let mut adv = |s: &str| (s.chars().count() as i32) * 10;
    let u = wrap_label("Alpha Beta Gamma Delta Epsilon", &mut adv, 110, Some(2));
    let s = wrap_label("Alpha Beta Gamma Delta Epsilon", &mut adv, 110, None);
    assert_eq!(u[0], s[0]);
}

#[test]
fn test_no_single_letter_orphan_before_space() {
    // 80px fits 8 chars ("Frametim"), leaving just 1 letter "e" before " Bench".
    // Unselected label must never produce "Frametim" / "e Bench".
    let mut adv = |s: &str| (s.chars().count() as i32) * 10;
    let lines = wrap_label("Frametime Bench", &mut adv, 80, Some(2));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with(ELLIPSIS));
    assert_eq!(lines[1], "Bench");
}
