//! PBKDF2 with HMAC-SHA1 (RFC 8018), as WinZip AES derives its keys.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use zeroize::Zeroize;

type HmacSha1 = Hmac<Sha1>;

/// Fill `out` with PBKDF2-HMAC-SHA1(`password`, `salt`, `rounds`).
pub fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    // HMAC takes a key of any length, so this cannot fail.
    let Ok(keyed) = HmacSha1::new_from_slice(password) else { return };
    for (block, chunk) in out.chunks_mut(20).enumerate() {
        let index = u32::try_from(block + 1).unwrap_or(u32::MAX);
        let mut mac = keyed.clone();
        mac.update(salt);
        mac.update(&index.to_be_bytes());
        let mut u: [u8; 20] = mac.finalize().into_bytes().into();
        let mut t = u;
        for _ in 1..rounds {
            let mut mac = keyed.clone();
            mac.update(&u);
            u = mac.finalize().into_bytes().into();
            for (a, b) in t.iter_mut().zip(u.iter()) {
                *a ^= b;
            }
        }
        chunk.copy_from_slice(&t[..chunk.len()]);
        u.zeroize();
        t.zeroize();
    }
}

#[cfg(test)]
#[path = "../../tests/unit/src/zip/pbkdf2__tests.rs"]
mod tests;
