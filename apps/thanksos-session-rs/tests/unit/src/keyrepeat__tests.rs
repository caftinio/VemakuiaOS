// Tests moved from src/keyrepeat.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn zero_keeps_the_present_value() {
    assert!(!KeyRepeat::default().is_set());
    assert_eq!(KeyRepeat::default().over(660, 40), (660, 40));
    assert_eq!(KeyRepeat { delay: 250, rate: 40 }.over(660, 40), (250, 25));
    assert_eq!(KeyRepeat { delay: 0, rate: 25 }.over(660, 33), (660, 40));
    assert_eq!(KeyRepeat { delay: 250, rate: 0 }.over(660, 33), (250, 33));
}
