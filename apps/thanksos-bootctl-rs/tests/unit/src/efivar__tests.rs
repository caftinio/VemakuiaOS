// Tests moved from src/efivar.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn string_round_trip() {
    let v = encode_string(ATTR_NV_BS_RT, "thanksos-7.3.8-thanksos2-full.efi");
    assert_eq!(&v[..4], &[7, 0, 0, 0]);
    assert_eq!(&v[v.len() - 2..], &[0, 0]);
    assert_eq!(v.len(), 4 + 2 * 33 + 2);
    assert_eq!(v[4], b't');
    assert_eq!(v[5], 0);
    assert_eq!(decode_string(&v[4..]).as_deref(), Some("thanksos-7.3.8-thanksos2-full.efi"));
    assert_eq!(decode_string(&[b'a', 0, 0, 0, b'b', 0]).as_deref(), Some("a"));
}
