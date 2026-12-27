//! The system image is checked before any disk is touched.
//!
//! A plan can name any file as its `squashfs_path`. Without this check a wrong path (a typo, an
//! unmounted live medium, `/etc/passwd`) was only noticed by `unsquashfs` after the target disk had
//! already been wiped and partitioned. [`check_image`] reads the 96-byte squashfs 4.0 superblock and
//! refuses anything that is not a plausible image, so the plan validator and the runner (once more
//! right before the first destructive command) can stop early.

use std::io::Read;
use std::path::Path;

/// `hsqs` read as a little-endian `u32` at offset 0.
pub const MAGIC: u32 = 0x7371_7368;
/// Size of the squashfs 4.0 superblock.
pub const SUPERBLOCK_LEN: usize = 96;
/// Smallest and largest block size `mksquashfs` accepts.
const MIN_BLOCK: u32 = 4096;
const MAX_BLOCK: u32 = 1 << 20;

fn u16_at(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn u64_at(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}

/// Check the first bytes of a file (`sb`) of `file_len` bytes. Returns why it is not an image.
pub fn check_superblock(sb: &[u8], file_len: u64) -> Result<(), String> {
    if sb.len() < SUPERBLOCK_LEN || file_len < SUPERBLOCK_LEN as u64 {
        return Err("too small to be a squashfs image".into());
    }
    if u32_at(sb, 0) != MAGIC {
        return Err("no squashfs superblock (wrong magic)".into());
    }
    let (inodes, block_size, compression, block_log) = (u32_at(sb, 4), u32_at(sb, 12), u16_at(sb, 20), u16_at(sb, 22));
    let (major, minor, bytes_used) = (u16_at(sb, 28), u16_at(sb, 30), u64_at(sb, 40));
    if major != 4 || minor != 0 {
        return Err(format!("squashfs version {major}.{minor} is not supported (4.0 is)"));
    }
    if !block_size.is_power_of_two() || !(MIN_BLOCK..=MAX_BLOCK).contains(&block_size) || u32::from(block_log) != block_size.trailing_zeros() {
        return Err(format!("damaged superblock (block size {block_size}, log {block_log})"));
    }
    if !(1..=6).contains(&compression) {
        return Err(format!("damaged superblock (unknown compression {compression})"));
    }
    if inodes == 0 {
        return Err("damaged superblock (no files)".into());
    }
    if bytes_used < SUPERBLOCK_LEN as u64 || bytes_used > file_len {
        return Err(format!("the image is cut short ({bytes_used} bytes expected, the file has {file_len})"));
    }
    Ok(())
}

/// The system image at `path` exists, is a readable regular file and carries a sane squashfs 4.0
/// superblock. Returns the file size.
pub fn check_image(path: &Path) -> Result<u64, String> {
    let shown = path.display();
    if !path.is_absolute() {
        return Err(format!("System image {shown} must be an absolute path"));
    }
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("System image {shown} not found")),
        Err(e) => return Err(format!("System image {shown} cannot be read: {e}")),
    };
    if !meta.is_file() {
        return Err(format!("System image {shown} is not a regular file"));
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("System image {shown} cannot be read: {e}"))?;
    let mut sb = [0u8; SUPERBLOCK_LEN];
    let mut got = 0;
    while got < sb.len() {
        match f.read(&mut sb[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("System image {shown} cannot be read: {e}")),
        }
    }
    check_superblock(&sb[..got], meta.len()).map_err(|why| format!("{shown} is not a usable system image: {why}"))?;
    Ok(meta.len())
}

/// The validator's view: an image that exists must pass [`check_image`]. A missing image is only
/// accepted when it is the very one the probe recorded (a saved probe from another machine); a real
/// install checks it again on the machine itself.
pub fn check_plan_image(path: &Path, probe_image: Option<&Path>) -> Result<(), String> {
    let recorded_elsewhere = path.is_absolute()
        && probe_image == Some(path)
        && matches!(std::fs::metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    if recorded_elsewhere {
        return Ok(());
    }
    check_image(path).map(|_| ())
}

#[cfg(test)]
#[path = "../tests/unit/src/squashfs__tests.rs"]
pub(crate) mod tests;
