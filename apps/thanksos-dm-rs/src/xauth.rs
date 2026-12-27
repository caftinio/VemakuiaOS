//! X11 MIT-MAGIC-COOKIE-1 binary `.Xauthority` generation, encoding, parsing, and atomic `0600` writing.

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{compiler_fence, Ordering};

/// X11 `FamilyLocal` address family (256 = `0x0100`).
pub const FAMILY_LOCAL: u16 = 256;
/// X11 `FamilyWild` address family (65535 = `0xffff`).
pub const FAMILY_WILD: u16 = 65535;
/// Standard MIT-MAGIC-COOKIE-1 protocol name.
pub const MIT_MAGIC_COOKIE_1: &[u8] = b"MIT-MAGIC-COOKIE-1";
/// Cookie length in bytes (128 bits).
pub const COOKIE_LEN: usize = 16;

/// Zeroize a byte slice with volatile writes so secrets don't linger in RAM.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe { ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Zeroize the full allocated capacity (`0..cap`) of a `Vec<u8>` and clear its length.
pub fn zeroize_vec_cap(buf: &mut Vec<u8>) {
    zeroize_bytes(buf.as_mut_slice());
    for slot in buf.spare_capacity_mut() {
        unsafe { ptr::write_volatile(slot.as_mut_ptr(), 0) };
    }
    compiler_fence(Ordering::SeqCst);
    buf.clear();
}

/// Fill `buf` with CSPRNG bytes via `getrandom(2)` with `/dev/urandom` fallback.
pub fn fill_random_bytes(buf: &mut [u8]) -> io::Result<()> {
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = unsafe {
            libc::getrandom(
                buf[filled..].as_mut_ptr().cast::<libc::c_void>(),
                buf.len() - filled,
                0,
            )
        };
        if n > 0 {
            filled += n as usize;
        } else {
            let err = io::Error::last_os_error();
            let raw = err.raw_os_error().unwrap_or(0);
            if raw == libc::EINTR {
                continue;
            }
            if raw == libc::ENOSYS {
                let mut f = File::open("/dev/urandom")?;
                f.read_exact(&mut buf[filled..])?;
                break;
            }
            return Err(err);
        }
    }
    Ok(())
}

/// Generate a CSPRNG lowercase hex token (`bytes * 2` ASCII hex characters).
pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut raw = vec![0u8; bytes];
    fill_random_bytes(&mut raw)?;
    let mut out = String::with_capacity(bytes * 2);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in &raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    zeroize_vec_cap(&mut raw);
    Ok(out)
}

/// Create (if absent) and verify a runtime directory is a real directory (never following symlinks),
/// owned by `root` (`uid == 0`), and not group- or world-writable (`(mode & 0o022) == 0`).
pub fn ensure_secure_run_dir(path: &Path) -> io::Result<()> {
    ensure_secure_run_dir_owned(path, 0)
}

/// Create (if absent) and verify a runtime directory via `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`
/// + `fstat()`, ensuring `st_uid == expected_uid && (st_mode & 0o022) == 0`.
pub fn ensure_secure_run_dir_owned(path: &Path, expected_uid: u32) -> io::Result<()> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL byte in run_dir path"))?;

    // 0711: users and the greeter can reach their own cookie file by exact name, but nobody
    // can list which displays/users have cookies here.
    let mk_rc = unsafe { libc::mkdir(c_path.as_ptr(), 0o711) };
    if mk_rc != 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EEXIST) {
            return Err(err);
        }
    }

    let raw_fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw_fd` is a newly opened, valid file descriptor owned exclusively here.
    let dir_fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };

    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(dir_fd.as_raw_fd(), &mut st) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if (st.st_mode & libc::S_IFMT) != libc::S_IFDIR {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a directory", path.display()),
        ));
    }
    if st.st_uid != expected_uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} owned by uid {}, expected {}",
                path.display(),
                st.st_uid,
                expected_uid
            ),
        ));
    }
    if (st.st_mode & 0o022) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} has unsafe writable mode {:04o}",
                path.display(),
                st.st_mode & 0o7777
            ),
        ));
    }
    // Tighten a pre-existing 0755 directory (left by an older build) to 0711, on the fd.
    if (st.st_mode & 0o777) != 0o711 && unsafe { libc::fchmod(dir_fd.as_raw_fd(), 0o711) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// 128-bit CSPRNG MIT-MAGIC-COOKIE-1 secret wiped on `Drop`.
#[derive(Clone, PartialEq, Eq)]
pub struct MagicCookie([u8; COOKIE_LEN]);

impl MagicCookie {
    /// Generate a fresh 128-bit cookie via `getrandom(2)` with `/dev/urandom` fallback.
    pub fn generate() -> io::Result<Self> {
        let mut bytes = [0u8; COOKIE_LEN];
        fill_random_bytes(&mut bytes)?;
        Ok(Self(bytes))
    }

    pub fn from_bytes(bytes: [u8; COOKIE_LEN]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; COOKIE_LEN] {
        &self.0
    }
}

impl std::fmt::Debug for MagicCookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MagicCookie([REDACTED])")
    }
}

impl Drop for MagicCookie {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

/// A single binary Xauthority record (big-endian `u16` length-prefixed fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XauthEntry {
    pub family: u16,
    pub address: Vec<u8>,
    pub number: Vec<u8>,
    pub name: Vec<u8>,
    pub data: Vec<u8>,
}

impl XauthEntry {
    /// Build a standard `FamilyLocal` MIT-MAGIC-COOKIE-1 entry for `hostname` and `display_num` (e.g. `"0"`).
    pub fn mit_magic_cookie(hostname: &str, display_num: &str, cookie: &MagicCookie) -> Self {
        Self {
            family: FAMILY_LOCAL,
            address: hostname.as_bytes().to_vec(),
            number: display_num.trim_start_matches(':').as_bytes().to_vec(),
            name: MIT_MAGIC_COOKIE_1.to_vec(),
            data: cookie.as_bytes().to_vec(),
        }
    }

    /// Encode this entry into the standard X11 binary Xauthority format.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(
            10 + self.address.len() + self.number.len() + self.name.len() + self.data.len(),
        );
        self.encode_into(&mut out)?;
        Ok(out)
    }

    pub fn encode_into(&self, out: &mut Vec<u8>) -> io::Result<()> {
        fn push_field(out: &mut Vec<u8>, data: &[u8]) -> io::Result<()> {
            let len = u16::try_from(data.len())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Xauth field > 65535"))?;
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(data);
            Ok(())
        }
        out.extend_from_slice(&self.family.to_be_bytes());
        push_field(out, &self.address)?;
        push_field(out, &self.number)?;
        push_field(out, &self.name)?;
        push_field(out, &self.data)?;
        Ok(())
    }
}

/// Both Xauthority records for one display: `FamilyLocal` bound to the current hostname and a
/// `FamilyWild` fallback, so X clients keep working across a transient hostname change.
pub fn cookie_entries(display_num: u32, cookie: &MagicCookie) -> Vec<XauthEntry> {
    let num = display_num.to_string();
    let local = XauthEntry::mit_magic_cookie(&system_hostname(), &num, cookie);
    let wild = XauthEntry {
        family: FAMILY_WILD,
        address: Vec::new(),
        ..local.clone()
    };
    vec![local, wild]
}

/// Parse all Xauthority records from a binary buffer.
pub fn parse_xauthority(mut data: &[u8]) -> io::Result<Vec<XauthEntry>> {
    fn take_u16(buf: &mut &[u8]) -> io::Result<u16> {
        if buf.len() < 2 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated Xauthority u16",
            ));
        }
        let v = u16::from_be_bytes([buf[0], buf[1]]);
        *buf = &buf[2..];
        Ok(v)
    }
    fn take_field(buf: &mut &[u8]) -> io::Result<Vec<u8>> {
        let len = take_u16(buf)? as usize;
        if buf.len() < len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated Xauthority field",
            ));
        }
        let field = buf[..len].to_vec();
        *buf = &buf[len..];
        Ok(field)
    }

    let mut entries = Vec::new();
    while !data.is_empty() {
        let family = take_u16(&mut data)?;
        let address = take_field(&mut data)?;
        let number = take_field(&mut data)?;
        let name = take_field(&mut data)?;
        let cookie_data = take_field(&mut data)?;
        entries.push(XauthEntry {
            family,
            address,
            number,
            name,
            data: cookie_data,
        });
    }
    Ok(entries)
}

/// Current system hostname via `gethostname(2)` (fallback `"localhost"`).
pub fn system_hostname() -> String {
    let mut buf = [0u8; 256];
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast::<libc::c_char>(), buf.len() - 1) };
    if rc != 0 {
        return "localhost".to_string();
    }
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let s = String::from_utf8_lossy(&buf[..nul]).trim().to_string();
    if s.is_empty() {
        "localhost".to_string()
    } else {
        s
    }
}

/// Atomically write Xauthority entries to `path` with mode `0600` and optional `fchown(uid, gid)`.
///
/// Security invariants:
/// - Caller MUST pass a `path` inside a verified root-owned directory (e.g. `/run/thanksos-dm`).
/// - Creates the staging file with `O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC` and a CSPRNG suffix.
/// - Applies `fchmod(fd, 0o600)` and optional `fchown(fd, uid, gid)` strictly on the open FD
///   BEFORE atomic `rename(2)` — ZERO pathname `chmod(2)` calls.
pub fn write_xauthority_atomic(
    path: &Path,
    entries: &[XauthEntry],
    owner: Option<(u32, u32)>,
) -> io::Result<()> {
    let mut raw = Vec::new();
    for entry in entries {
        entry.encode_into(&mut raw)?;
    }

    let base_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("xauth");
    let rand_suffix = random_hex(8)?;
    let tmp_path = path.with_file_name(format!(".{base_name}.tmp.{rand_suffix}"));

    let write_res = (|| -> io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp_path)?;
        let fd = f.as_raw_fd();
        // Enforce 0600 strictly on the open FD regardless of umask (never pathname chmod).
        if unsafe { libc::fchmod(fd, 0o600) } != 0 {
            return Err(io::Error::last_os_error());
        }
        f.write_all(&raw)?;
        f.sync_all()?;
        if let Some((uid, gid)) = owner {
            if unsafe { libc::fchown(fd, uid, gid) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    })();

    zeroize_vec_cap(&mut raw);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/src/xauth__tests.rs"]
mod tests;
