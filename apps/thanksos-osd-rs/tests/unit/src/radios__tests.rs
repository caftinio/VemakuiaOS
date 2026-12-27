// Tests moved from src/radios.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_decide_modes() {
    assert_eq!(decide("toggle"), "toggle");
    assert_eq!(decide("show"), "show");
}
