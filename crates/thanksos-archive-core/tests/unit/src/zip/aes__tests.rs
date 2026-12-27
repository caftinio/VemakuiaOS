// Tests moved from src/zip/aes.rs (module `tests`). Compiled only in test builds.
/// The expanded key schedules, the counter state and the MAC state wipe themselves.
#[test]
fn cipher_and_mac_state_is_wiped_on_drop() {
    fn wiped<T: zeroize::ZeroizeOnDrop>() {}
    wiped::<aes::Aes256>();
    wiped::<ctr::Ctr128LE<aes::Aes256>>();
    // HMAC-SHA1 keeps its inner and outer state in two of these.
    wiped::<sha1::block_api::Sha1Core>();
}

use super::*;

#[test]
fn seal_then_open_every_strength() {
    for strength in 1..=3u8 {
        let salt = vec![7u8; salt_len(strength).unwrap()];
        let plain: Vec<u8> = (0..1000u32).map(|i| (i * 31 % 251) as u8).collect();
        let framed = seal(&mut plain.clone(), b"secret", &salt, strength).unwrap();
        let keys = Keys::derive(b"secret", &salt, strength);
        let at = salt.len();
        assert_eq!(framed[at..at + 2], keys.verifier());
        let body = &framed[at + 2..framed.len() - TAG_LEN];
        let mut tag = [0u8; TAG_LEN];
        tag.copy_from_slice(&framed[framed.len() - TAG_LEN..]);
        let state = Arc::new(AtomicU8::new(PENDING));
        let mut r = AesReader::new(body, keys.stream().unwrap(), tag, state.clone());
        let mut out = Vec::new();
        r.read_to_end(&mut out).unwrap();
        assert_eq!(out, plain);
        assert_eq!(state.load(Ordering::SeqCst), GOOD);
    }
}

#[test]
fn counter_starts_at_one_little_endian() {
    // Two blocks of zeros encrypt to E(k, 1) and E(k, 2) with the counter in the low bytes.
    use aes::cipher::{BlockCipherEncrypt, KeyInit as _};
    let key = [3u8; 32];
    let keys = Keys { material: [key.to_vec(), vec![0; 34]].concat(), key_len: 32 };
    let mut s = keys.stream().unwrap();
    let mut buf = [0u8; 32];
    s.encrypt(&mut buf);
    let aes = aes::Aes256::new_from_slice(&key).unwrap();
    for (k, chunk) in buf.chunks(16).enumerate() {
        let mut block = [0u8; 16];
        block[0] = k as u8 + 1;
        let mut b = block.into();
        aes.encrypt_block(&mut b);
        assert_eq!(chunk, &b[..]);
    }
}
