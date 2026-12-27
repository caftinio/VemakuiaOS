// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn kernel_versions() {
    assert!(valid_kver("7.3.8-thanksos2"));
    assert!(valid_kver("7.0.0-48-generic"));
    assert!(!valid_kver(""));
    assert!(!valid_kver("../x"));
    assert!(!valid_kver("-x"));
    assert!(!valid_kver("a b"));
    assert!(!valid_kver("7.3.8-full"), "ambiguous with the full-driver image name");
    assert!(is_generic("7.0.0-48-generic"));
    assert!(is_generic("6.1.0-28-amd64"));
    assert!(!is_generic("linux"));
    assert!(!is_generic("6.12.6-arch1-1"));
    assert!(!is_generic("7.3.8-thanksos2"));
}
