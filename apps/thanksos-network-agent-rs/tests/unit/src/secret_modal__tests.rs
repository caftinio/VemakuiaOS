// Tests moved from src/secret_modal.rs (module `tests`). Compiled only in test builds.
use super::*;

// Legacy X11 Cyrillic keysyms: "п" = 0x6d0, "і" = 0x6a6, Ukrainian "г" (Latin twin `u`) = 0x6c7
const KS_PE: u32 = 0x6d0;
const KS_UKR_I: u32 = 0x6a6;
const KS_GHE: u32 = 0x6c7;

#[test]
fn test_vpn_password_accepts_ukrainian_layout() {
    let mut mv = SecretModalView::new(SecretReq::mock_vpn("Office VPN", "user", false));
    assert_eq!(mv.handle_key_text(KS_PE, b'g' as u32, false), ModalOutcome::Repaint);
    assert_eq!(mv.handle_key_text(KS_UKR_I, b's' as u32, false), ModalOutcome::Repaint);
    assert_eq!(mv.fields[0].secret.as_str(), "пі");
    assert_eq!(mv.fields[0].cursor, 2);
}

#[test]
fn test_wifi_key_always_types_latin_twin() {
    let mut mv = SecretModalView::new(SecretReq::mock_wifi("HomeNet", false));
    assert_eq!(mv.handle_key_text(KS_PE, b'g' as u32, false), ModalOutcome::Repaint);
    assert_eq!(mv.handle_key_text(KS_UKR_I, b's' as u32, false), ModalOutcome::Repaint);
    assert_eq!(mv.fields[0].secret.as_str(), "gs");
}

#[test]
fn test_ctrl_shortcut_works_on_ukrainian_layout() {
    let mut mv = SecretModalView::new(SecretReq::mock_vpn("Office VPN", "user", false));
    mv.handle_key_text(KS_PE, b'g' as u32, false);
    // Ctrl+U on the Ukrainian layout produces "г"; the Latin twin `u` must still clear.
    assert_eq!(mv.handle_key_text(KS_GHE, b'u' as u32, true), ModalOutcome::Repaint);
    assert!(mv.fields[0].secret.is_empty());
}

#[test]
fn test_unknown_and_control_keysyms_are_ignored() {
    let mut mv = SecretModalView::new(SecretReq::mock_vpn("Office VPN", "user", false));
    // Unmapped key (0), function key F1, a stray control code: nothing typed, no panic.
    for ks in [0u32, 0xffbe, 0x0000_001b, 0x1000_0007] {
        assert_eq!(mv.handle_key_text(ks, 0, false), ModalOutcome::None);
    }
    assert!(mv.fields[0].secret.is_empty());
    // Length cap: 128 characters
    for _ in 0..200 {
        mv.handle_key_text(b'a' as u32, b'a' as u32, false);
    }
    assert_eq!(mv.fields[0].secret.char_len(), 128);
}
