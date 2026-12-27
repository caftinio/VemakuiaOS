// Tests moved from src/wifi.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_check_key_rules() {
    assert!(check_key("wpa-psk", "1234567").is_some());
    assert!(check_key("wpa-psk", "12345678").is_none());
    assert!(check_key("wpa-psk", &"a".repeat(64)).is_none());
    assert!(check_key("wep", "12345").is_none());
    assert!(check_key("wep", "1234").is_some());
    assert!(check_key("wpa-eap", "secret").is_some());
}

#[test]
fn test_powersave_words() {
    assert_eq!(powersave_of_word("off"), Some(PS_DISABLE));
    assert_eq!(powersave_of_word("enable"), Some(PS_ENABLE));
    assert_eq!(powersave_of_word("default"), Some(PS_DEFAULT));
    assert_eq!(powersave_word(PS_DISABLE), "off");
}

#[test]
fn test_random_password_uses_csprng_and_valid_alphabet() {
    let p1 = random_password(16);
    let p2 = random_password(16);
    assert_eq!(p1.len(), 16);
    assert_eq!(p2.len(), 16);
    assert_ne!(p1, p2);
    assert!(p1.bytes().all(|b| b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&b)));
}
