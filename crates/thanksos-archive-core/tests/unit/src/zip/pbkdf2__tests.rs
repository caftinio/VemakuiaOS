// Tests moved from src/zip/pbkdf2.rs (module `tests`). Compiled only in test builds.
use super::*;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn check(p: &[u8], s: &[u8], c: u32, len: usize, want: &str) {
    let mut out = vec![0u8; len];
    pbkdf2_hmac_sha1(p, s, c, &mut out);
    assert_eq!(out, hex(want), "rounds {c}");
}

#[test]
fn rfc6070_vectors() {
    check(b"password", b"salt", 1, 20, "0c60c80f961f0e71f3a9b524af6012062fe037a6");
    check(b"password", b"salt", 2, 20, "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
    check(b"password", b"salt", 4096, 20, "4b007901b765489abead49d926f721d065a429c1");
    check(
        b"passwordPASSWORDpassword",
        b"saltSALTsaltSALTsaltSALTsaltSALTsalt",
        4096,
        25,
        "3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038",
    );
    check(b"pass\0word", b"sa\0lt", 4096, 16, "56fa6aa75548099dcc37d7f03425e0c3");
}
