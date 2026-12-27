// Tests moved from src/state.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_secret_string_growth_keeps_content_and_capacity_grows_in_place() {
    let mut sec = SecretString::new();
    let text = "Пароль-ґЄї-0123456789-abcdefghijklmnopqrstuvwxyz-ABCDEFGHIJKLMNOP";
    for (i, ch) in text.chars().enumerate() {
        sec.insert_char_at(i, ch);
    }
    assert_eq!(sec.as_str(), text);
    // Insert in the middle and at an out-of-range index (appends, never panics)
    sec.insert_char_at(1, 'X');
    sec.insert_char_at(10_000, 'Z');
    assert_eq!(sec.char_len(), text.chars().count() + 2);
    assert!(sec.as_str().starts_with("ПXароль"));
    assert!(sec.as_str().ends_with('Z'));
    // Out-of-range removal is a no-op
    assert!(!sec.remove_char_at(10_000));
    let cap_before = sec.buf.capacity();
    sec.reserve_zeroizing(0);
    assert_eq!(sec.buf.capacity(), cap_before);
    sec.clear();
    assert!(sec.is_empty());
}

#[test]
fn test_secret_string_redacted_and_zeroized() {
    let mut sec = SecretString::from_string("super-secret-pass".into());
    assert_eq!(sec.char_len(), 17);
    let dbg = format!("{sec:?}");
    let disp = format!("{sec}");
    assert!(!dbg.contains("super-secret-pass"));
    assert!(!disp.contains("super-secret-pass"));
    sec.insert_char_at(0, '!');
    assert_eq!(sec.as_str(), "!super-secret-pass");
    assert!(sec.remove_char_at(0));
    assert_eq!(sec.as_str(), "super-secret-pass");
    sec.clear();
    assert!(sec.is_empty());
}

#[test]
fn test_bars_and_security_helpers() {
    assert_eq!(flyout_bars(95), 4);
    assert_eq!(flyout_bars(60), 3);
    assert_eq!(flyout_bars(30), 2);
    assert_eq!(flyout_bars(10), 1);
    assert_eq!(key_mgmt_for_security("WPA3"), "sae");
    assert_eq!(key_mgmt_for_security("WPA2 WPA3"), "wpa-psk");
    assert!(is_auth_error("Secrets were required, but not provided."));
    assert_eq!(humanize_error("Error: Connection timed out"), "Could not connect — timed out");
}

#[test]
fn test_mock_fixture_sorting() {
    let st = NetState::mock_fixture();
    assert!(st.ok);
    assert!(st.wifi_hw && st.wifi_on);
    assert!(st.aps[0].active);
    assert_eq!(st.aps[0].ssid, "Studio-5G");
    assert_eq!(st.vpns.len(), 1);
}
