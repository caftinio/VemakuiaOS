// Tests moved from src/detect.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn magic_bytes() {
    assert_eq!(sniff(b"PK\x03\x04rest"), Some(ArchiveFormat::Zip));
    assert_eq!(sniff(b"PK\x05\x06"), Some(ArchiveFormat::Zip), "empty zip");
    assert_eq!(sniff(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, 0]), Some(ArchiveFormat::SevenZ));
    assert_eq!(sniff(b"Rar!\x1a\x07\x01\x00"), Some(ArchiveFormat::Rar));
    assert_eq!(sniff(&[0x1f, 0x8b, 8]), Some(ArchiveFormat::Gz));
    assert_eq!(sniff(&[0x28, 0xb5, 0x2f, 0xfd]), Some(ArchiveFormat::Zst));
    assert_eq!(sniff(&[0xfd, b'7', b'z', b'X', b'Z', 0]), Some(ArchiveFormat::Xz));
    assert_eq!(sniff(b"BZh9"), Some(ArchiveFormat::Bz2));
    assert_eq!(sniff(b"BZhx"), None);
    let mut tar = vec![0u8; 512];
    tar[..5].copy_from_slice(b"a.txt");
    tar[257..262].copy_from_slice(b"ustar");
    assert_eq!(sniff(&tar), Some(ArchiveFormat::Tar));
    assert_eq!(sniff(b"just text"), None);
    assert_eq!(by_extension(Path::new("x.TAR.ZST")), Some(ArchiveFormat::TarZst));
    assert_eq!(by_extension(Path::new("notes.txt.gz")), Some(ArchiveFormat::Gz));
}
