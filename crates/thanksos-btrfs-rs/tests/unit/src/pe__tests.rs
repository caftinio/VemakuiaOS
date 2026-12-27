// Tests moved from src/pe.rs (module `tests`). Compiled only in test builds.
use super::*;

/// A minimal PE32 or PE32+ image with a certificate table of `sig` bytes at its end (0 = none).
pub(crate) fn fixture(sig: u32, magic: u16) -> Vec<u8> {
    let mut b = vec![0u8; 1024];
    b[..2].copy_from_slice(b"MZ");
    let pe = 0x80usize;
    b[0x3c..0x40].copy_from_slice(&(pe as u32).to_le_bytes());
    b[pe..pe + 4].copy_from_slice(b"PE\0\0");
    let coff = pe + 4;
    b[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
    let (count_at, dirs_at, opt_size) = if magic == 0x20b { (108, 112, 240u16) } else { (92, 96, 224u16) };
    b[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());
    let opt = coff + 20;
    b[opt..opt + 2].copy_from_slice(&magic.to_le_bytes());
    b[opt + count_at..opt + count_at + 4].copy_from_slice(&16u32.to_le_bytes());
    let sec = opt + dirs_at + SECURITY_DIR * 8;
    let off = b.len() as u32;
    b[sec..sec + 4].copy_from_slice(&if sig > 0 { off } else { 0 }.to_le_bytes());
    b[sec + 4..sec + 8].copy_from_slice(&sig.to_le_bytes());
    if sig > 0 {
        let mut cert = vec![0u8; sig as usize];
        cert[..4].copy_from_slice(&sig.to_le_bytes());
        cert[4..6].copy_from_slice(&WIN_CERT_REVISION_2_0.to_le_bytes());
        cert[6..8].copy_from_slice(&WIN_CERT_TYPE_PKCS_SIGNED_DATA.to_le_bytes());
        b.extend(cert);
    }
    b
}

#[test]
fn signed_and_unsigned_images() {
    assert!(signed(&fixture(0x2a8, 0x20b)));
    assert!(!signed(&fixture(0, 0x20b)));
    assert!(signed(&fixture(16, 0x10b)));
    let (off, size) = security_dir(&fixture(0x2a8, 0x20b)).unwrap();
    assert_eq!((off, size), (1024, 0x2a8));
}

#[test]
fn garbage_is_unsigned() {
    assert!(!signed(b""));
    assert!(!signed(b"MZ"));
    assert!(!signed(&[0u8; 4096]));
    let mut b = fixture(16, 0x20b);
    b[0x80] = b'X';
    assert!(!signed(&b));
    let mut b = fixture(16, 0x20b);
    b[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(!signed(&b));
    let b = fixture(16, 0x30b);
    assert!(!signed(&b));
    let b = fixture(16, 0x20b);
    assert!(!signed(&b[..0x100]), "cut short");
}

/// A certificate table that points past the end of the file (a truncated image), one whose
/// offset plus size overflows, or one without a sane WIN_CERTIFICATE header: unsigned.
#[test]
fn a_truncated_or_malformed_security_directory_is_unsigned() {
    let good = fixture(0x40, 0x20b);
    assert!(signed(&good));
    // Truncated: the table's last bytes are gone.
    assert!(!signed(&good[..good.len() - 1]));
    assert!(!signed(&good[..1024]));
    // Offset + size overflow 32 bits / pass the end.
    let sec = 0x80 + 4 + 20 + 112 + SECURITY_DIR * 8;
    let mut wrap = good.clone();
    wrap[sec..sec + 4].copy_from_slice(&0xffff_fff8u32.to_le_bytes());
    assert!(!signed(&wrap));
    let mut big = good.clone();
    big[sec + 4..sec + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(!signed(&big));
    // Not 8-byte aligned.
    let mut odd = good.clone();
    odd[sec..sec + 4].copy_from_slice(&1020u32.to_le_bytes());
    assert!(!signed(&odd));
    // A header that is not a PKCS#7 WIN_CERTIFICATE, or whose length leaves the table.
    for (at, val) in [(1024 + 4, 0x0300u16), (1024 + 6, 0x0001u16)] {
        let mut bad = good.clone();
        bad[at..at + 2].copy_from_slice(&val.to_le_bytes());
        assert!(!signed(&bad), "{at}");
    }
    let mut long = good.clone();
    long[1024..1028].copy_from_slice(&0x41u32.to_le_bytes());
    assert!(!signed(&long));
    // The declared optional header runs past the bytes read.
    let mut opt = good.clone();
    opt[0x80 + 4 + 16..0x80 + 4 + 18].copy_from_slice(&0xffffu16.to_le_bytes());
    assert!(!signed(&opt));
    // More than 16 data directories declared.
    let mut many = good;
    many[0x80 + 4 + 20 + 108..0x80 + 4 + 20 + 112].copy_from_slice(&17u32.to_le_bytes());
    assert!(!signed(&many));
}

#[test]
fn files_are_checked_with_their_real_length() {
    let dir = std::env::temp_dir().join(format!("thanksos-pe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("vmlinuz");
    let good = fixture(0x40, 0x20b);
    std::fs::write(&f, &good).unwrap();
    assert!(file_signed(&f).unwrap());
    std::fs::write(&f, &good[..good.len() - 8]).unwrap();
    assert!(!file_signed(&f).unwrap(), "truncated on disk");
    std::fs::write(&f, fixture(0, 0x20b)).unwrap();
    assert!(!file_signed(&f).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}
