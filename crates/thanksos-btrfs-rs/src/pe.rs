//! Whether a kernel image carries an Authenticode signature (needed to start with Secure Boot on).
//!
//! Only the PE headers and the certificate table header are read: DOS header -> `PE\0\0` -> COFF
//! header -> optional header (all of it, as declared, inside the bytes read) -> data directory 4
//! (`IMAGE_DIRECTORY_ENTRY_SECURITY`): a file offset and a size. The table must lie inside the file
//! (checked arithmetic), start 8-byte aligned, and begin with a sane `WIN_CERTIFICATE` header
//! (length within the table, revision 1.0 or 2.0, type PKCS#7 signed data). Anything that does not
//! parse is "unsigned", never a guess in the other direction.
//!
//! "Signed" here means the image carries a well-formed signature. Whether the firmware trusts the
//! key that made it is not checked (that needs the firmware's key databases): a signed image may
//! still be refused by Secure Boot.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const SECURITY_DIR: usize = 4;
/// The data directory has at most 16 entries.
const MAX_DIRS: usize = 16;
/// Bytes of the head that are read: every kernel's headers fit (the header size is far below this).
const HEAD: usize = 4096;
const WIN_CERT_REVISION_1_0: u16 = 0x0100;
const WIN_CERT_REVISION_2_0: u16 = 0x0200;
const WIN_CERT_TYPE_PKCS_SIGNED_DATA: u16 = 0x0002;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o.checked_add(4)?)?.try_into().ok()?))
}

/// The certificate table entry of the headers: `(file offset, size)`; `None` when the bytes are not a
/// PE image whose whole declared optional header is present.
pub fn security_dir(b: &[u8]) -> Option<(u32, u32)> {
    if b.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(b, 0x3c)? as usize;
    if b.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let coff = pe.checked_add(4)?;
    let opt_size = u16_at(b, coff.checked_add(16)?)? as usize;
    let opt = coff.checked_add(20)?;
    let opt_end = opt.checked_add(opt_size)?;
    // The whole optional header, as declared, must be there.
    if opt_end > b.len() {
        return None;
    }
    let (count_at, dirs_at) = match u16_at(b, opt)? {
        0x10b => (opt + 92, opt + 96),
        0x20b => (opt + 108, opt + 112),
        _ => return None,
    };
    let count = u32_at(b, count_at)? as usize;
    if count <= SECURITY_DIR || count > MAX_DIRS || dirs_at.checked_add(count.checked_mul(8)?)? > opt_end {
        return None;
    }
    let at = dirs_at + SECURITY_DIR * 8;
    Some((u32_at(b, at)?, u32_at(b, at + 4)?))
}

/// Whether the table `(offset, size)` lies in a file of `file_len` bytes and starts with a sane
/// `WIN_CERTIFICATE` header (`cert` = its first 8 bytes).
pub fn certificate_ok(offset: u32, size: u32, file_len: u64, cert: &[u8]) -> bool {
    let (offset, size) = (u64::from(offset), u64::from(size));
    if size < 8 || offset == 0 || offset % 8 != 0 || offset.checked_add(size).is_none_or(|end| end > file_len) {
        return false;
    }
    let (Some(len), Some(rev), Some(kind)) = (u32_at(cert, 0), u16_at(cert, 4), u16_at(cert, 6)) else { return false };
    let len = u64::from(len);
    len > 8 && len <= size && matches!(rev, WIN_CERT_REVISION_1_0 | WIN_CERT_REVISION_2_0) && kind == WIN_CERT_TYPE_PKCS_SIGNED_DATA
}

/// Whether an image in memory (all of it) carries a well-formed signature.
pub fn signed(image: &[u8]) -> bool {
    let Some((off, size)) = security_dir(&image[..image.len().min(HEAD)]) else { return false };
    let cert = image.get(off as usize..).unwrap_or_default();
    certificate_ok(off, size, image.len() as u64, &cert[..cert.len().min(8)])
}

/// Read the head of a kernel file and its certificate table header, and tell.
pub fn file_signed(path: &Path) -> io::Result<bool> {
    let mut f = std::fs::File::open(path)?;
    let file_len = f.metadata()?.len();
    let mut head = Vec::with_capacity(HEAD);
    (&mut f).take(HEAD as u64).read_to_end(&mut head)?;
    let Some((off, size)) = security_dir(&head) else { return Ok(false) };
    if size == 0 || u64::from(off) >= file_len {
        return Ok(false);
    }
    f.seek(SeekFrom::Start(u64::from(off)))?;
    let mut cert = Vec::with_capacity(8);
    f.take(8).read_to_end(&mut cert)?;
    Ok(certificate_ok(off, size, file_len, &cert))
}

#[cfg(test)]
#[path = "../tests/unit/src/pe__tests.rs"]
pub(crate) mod tests;
