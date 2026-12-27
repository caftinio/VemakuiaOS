// Tests moved from src/actions.rs (module `label_tests`). Compiled only in test builds.
use super::check_label;

#[test]
fn test_check_label_edge_cases() {
    assert_eq!(check_label("data", "vfat").unwrap(), "DATA");
    assert!(check_label("Дані", "vfat").is_err(), "FAT32 labels must be ASCII");
    assert_eq!(check_label("Дані", "ext4").unwrap(), "Дані");
    assert_eq!(check_label("Мої фото", "ntfs").unwrap(), "Мої фото");
    // ext4 allows 16 bytes: 8 Ukrainian letters fit, 9 do not.
    assert!(check_label(&"ї".repeat(8), "ext4").is_ok());
    let err = check_label(&"ї".repeat(9), "ext4").unwrap_err();
    assert!(err.contains("bytes"), "{err}");
    assert!(check_label(&"a".repeat(17), "ext4").unwrap_err().contains("characters"));
    assert!(check_label("bad\u{7}bell", "ext4").is_err());
    assert!(check_label("-rf", "ext4").is_err());
    assert!(check_label("--help", "vfat").is_err());
    assert!(check_label("a/b", "ntfs").is_err());
    assert_eq!(check_label("", "ext4").unwrap(), "");
}
