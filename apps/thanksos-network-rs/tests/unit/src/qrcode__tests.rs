// Tests moved from src/qrcode.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_wifi_payload_escaping_and_modes() {
    assert_eq!(
        wifi_payload("My;Net:1", "wpa-psk", r#"pa"ss\1,2"#, false),
        r#"WIFI:T:WPA;S:My\;Net\:1;P:pa\"ss\\1\,2;;"#
    );
    assert_eq!(
        wifi_payload("Cafe", "open", "", false),
        "WIFI:T:nopass;S:Cafe;;"
    );
    assert_eq!(
        wifi_payload("Secret", "sae", "hunter22", true),
        "WIFI:T:WPA;S:Secret;P:hunter22;H:true;;"
    );
}

#[test]
fn test_qr_encode_matrix_and_finders() {
    let payload = wifi_payload("Studio-5G", "wpa-psk", "supersecret99", false);
    let mat = encode(&payload).expect("encode QR");
    let n = mat.len();
    assert!(n >= 25 && (n - 17).is_multiple_of(4));
    assert!(mat.iter().all(|row| row.len() == n));
    // Top-left 7x7 finder corners must be dark, inner ring light, 3x3 center dark.
    assert!(mat[0][0] && mat[0][6] && mat[6][0] && mat[6][6]);
    assert!(!mat[1][1] && !mat[1][5] && !mat[5][1] && !mat[5][5]);
    assert!(mat[3][3]);
    // Top-right & bottom-left finder centers must be dark.
    assert!(mat[3][n - 4]);
    assert!(mat[n - 4][3]);
}
