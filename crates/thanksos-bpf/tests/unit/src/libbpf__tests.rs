// Tests moved from src/libbpf.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn library_opens_or_says_why() {
    match Libbpf::get() {
        Ok(_) => {}
        Err(e) => assert!(e.contains("libbpf"), "{e}"),
    }
}

#[test]
fn garbage_is_refused_with_a_message() {
    let Ok(lib) = Libbpf::get() else { return };
    static JUNK: [u8; 64] = [0x7f; 64];
    let err = lib.load(&JUNK).err().expect("junk must not load");
    assert!(err.contains("could not be opened"), "{err}");
}
