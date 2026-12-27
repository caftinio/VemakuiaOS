// Tests moved from src/kbd.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_short_labels() {
    assert_eq!(short_label("us"), "EN");
    assert_eq!(short_label("gb"), "EN");
    assert_eq!(short_label("ua"), "UA");
    assert_eq!(short_label("de"), "DE");
    assert_eq!(short_label("cz"), "CZ");
    assert_eq!(short_label(""), "EN");
}
