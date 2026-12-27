// Tests moved from src/squashfs.rs (module `tests`). Compiled only in test builds.
use super::*;

/// A minimal valid superblock (xz, 128 KiB blocks) for an image of `bytes_used` bytes.
pub(crate) fn superblock(bytes_used: u64) -> Vec<u8> {
    let mut b = vec![0u8; SUPERBLOCK_LEN];
    b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    b[4..8].copy_from_slice(&1234u32.to_le_bytes());
    b[12..16].copy_from_slice(&(128u32 * 1024).to_le_bytes());
    b[20..22].copy_from_slice(&4u16.to_le_bytes());
    b[22..24].copy_from_slice(&17u16.to_le_bytes());
    b[28..30].copy_from_slice(&4u16.to_le_bytes());
    b[40..48].copy_from_slice(&bytes_used.to_le_bytes());
    b
}

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-setup-sqfs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn superblock_fields_are_checked() {
    let good = superblock(4096);
    assert!(check_superblock(&good, 4096).is_ok());
    assert!(check_superblock(&good[..50], 4096).unwrap_err().contains("too small"));
    let bad = |off: usize, v: &[u8]| {
        let mut b = good.clone();
        b[off..off + v.len()].copy_from_slice(v);
        check_superblock(&b, 4096).unwrap_err()
    };
    assert!(bad(0, b"sqsh").contains("magic"), "big-endian magic is refused");
    assert!(bad(28, &3u16.to_le_bytes()).contains("version 3.0"));
    assert!(bad(12, &3000u32.to_le_bytes()).contains("block size"));
    assert!(bad(12, &(2u32 << 20).to_le_bytes()).contains("block size"));
    assert!(bad(22, &16u16.to_le_bytes()).contains("block size"), "log must match the size");
    assert!(bad(20, &9u16.to_le_bytes()).contains("compression"));
    assert!(bad(4, &0u32.to_le_bytes()).contains("no files"));
    assert!(check_superblock(&good, 4000).unwrap_err().contains("cut short"));
    assert!(bad(40, &10u64.to_le_bytes()).contains("cut short"));
}

#[test]
fn image_files_are_checked() {
    let d = temp("img");
    let good = d.join("filesystem.squashfs");
    let mut body = superblock(8192);
    body.resize(8192, 0);
    std::fs::write(&good, &body).unwrap();
    assert_eq!(check_image(&good), Ok(8192));

    let passwd_like = d.join("passwd");
    std::fs::write(&passwd_like, "root:x:0:0:root:/root:/bin/bash\n".repeat(10)).unwrap();
    let e = check_image(&passwd_like).unwrap_err();
    assert!(e.contains("not a usable system image") && e.contains("magic"), "{e}");

    let e = check_image(&d.join("missing.squashfs")).unwrap_err();
    assert!(e.contains("not found"), "{e}");
    assert!(check_image(&d).unwrap_err().contains("not a regular file"));
    assert!(check_image(Path::new("rel/filesystem.squashfs")).unwrap_err().contains("absolute"));
    assert!(check_image(Path::new("/dev/null")).unwrap_err().contains("not a regular file"));
    let empty = d.join("empty");
    std::fs::write(&empty, b"").unwrap();
    assert!(check_image(&empty).unwrap_err().contains("too small"));

    // The validator accepts a missing image only when the probe itself recorded it.
    let rec = Path::new("/nonexistent/thanksos-setup/filesystem.squashfs");
    assert!(check_plan_image(rec, Some(rec)).is_ok());
    assert!(check_plan_image(rec, None).unwrap_err().contains("not found"));
    assert!(check_plan_image(&passwd_like, Some(&passwd_like)).is_err(), "an existing bad file is never accepted");
    assert!(check_plan_image(Path::new("/etc/passwd"), None).is_err());
    let _ = std::fs::remove_dir_all(&d);
}
