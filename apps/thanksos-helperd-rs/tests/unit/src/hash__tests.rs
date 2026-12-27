// Tests moved from src/hash.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn pieces_of_any_size_give_the_same_hash() {
    let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
    for size in [1, 3, 63, 64, 65, 200, 1000] {
        let mut h = Sha256::default();
        data.chunks(size).for_each(|c| h.update(c));
        assert_eq!(h.finish(), sha256_hex(&data), "{size}");
    }
    assert_eq!(sha256_read(&data[..]).unwrap(), sha256_hex(&data));
}

#[test]
fn sha512_known_vectors() {
    assert_eq!(
        sha512_hex(b""),
        "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
    );
    assert_eq!(
        sha512_hex(b"abc"),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
    assert_eq!(
        sha512_hex(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"),
        "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
    );
}

#[test]
fn sha512_pieces_and_one_pass_of_both() {
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 13) as u8).collect();
    for size in [1, 7, 111, 112, 127, 128, 129, 1000] {
        let mut h = Sha512::default();
        data.chunks(size).for_each(|c| h.update(c));
        assert_eq!(h.finish(), sha512_hex(&data), "{size}");
    }
    let (n, a, b) = sizes_and_hashes(&data[..]).unwrap();
    assert_eq!((n, a, b), (5000, sha256_hex(&data), sha512_hex(&data)));
}
