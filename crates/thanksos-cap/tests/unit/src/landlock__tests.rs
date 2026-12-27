// Tests moved from src/landlock.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn abi_masks_degrade_monotonically() {
    for abi in 1..=11 {
        assert!(fs_mask_for_abi(abi) >= fs_mask_for_abi(abi - 1));
        assert!(net_mask_for_abi(abi) >= net_mask_for_abi(abi - 1));
        assert!(scope_mask_for_abi(abi) >= scope_mask_for_abi(abi - 1));
    }
    assert_eq!(net_mask_for_abi(3), 0);
    assert_ne!(net_mask_for_abi(4), 0);
    assert_eq!(scope_mask_for_abi(5), 0);
    assert_ne!(scope_mask_for_abi(6), 0);
    assert_eq!(attr_size_for_abi(1), 8);
    assert_eq!(attr_size_for_abi(4), 16);
    assert_eq!(attr_size_for_abi(6), 24);
    assert_eq!(attr_size_for_abi(10), 48);
    assert_eq!(attr_size_for_abi(11), 48);
}

#[test]
fn host_probe_returns_valid_abi_or_none() {
    if let Some(abi) = abi_version() {
        assert!(abi >= 1);
    }
}
