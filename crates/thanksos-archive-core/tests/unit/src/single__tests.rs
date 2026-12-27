// Tests moved from src/single.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::PathBuf;

#[test]
fn member_names() {
    assert_eq!(member_name(&PathBuf::from("/x/notes.txt.zst")), "notes.txt");
    assert_eq!(member_name(&PathBuf::from("a.TXT.GZ")), "a.TXT");
    assert_eq!(member_name(&PathBuf::from(".gz")), ".gz.out");
    assert_eq!(member_name(&PathBuf::from("blob")), "blob.out");
}
