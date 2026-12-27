// Tests moved from src/hashing.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_yescrypt_roundtrip() {
    let h = make_hash("correct-horse-battery-staple").expect("yescrypt hash");
    assert!(h.starts_with("$y$"));
    assert_eq!(describe(&h), "yescrypt hash");
    assert!(verify("correct-horse-battery-staple", &h));
    assert!(!verify("wrong-password", &h));
    assert!(make_hash("").is_err());
}
