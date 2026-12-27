// Tests moved from src/grab.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn only_granted_combinations_are_ours() {
    let mut g = PassiveGrabs::empty();
    g.super_mask = 0x40;
    assert!(!g.claims(MOD_ALT) && !g.claims(0x40), "nothing granted, nothing claimed");
    (g.alt_ok, g.taskview_ok) = (true, true);
    assert!(g.claims(MOD_ALT) && g.claims(MOD_ALT | MOD_SHIFT | MOD_LOCK));
    assert!(!g.claims(MOD_ALT | MOD_CTRL), "the sticky grab is off");
    g.sticky_ok = true;
    assert!(g.claims(MOD_ALT | MOD_CTRL));
    assert!(g.claims(0x40) && !g.claims(0x40 | MOD_CTRL));
    assert!(!g.claims(0) && !g.claims(MOD_LOCK));
}
