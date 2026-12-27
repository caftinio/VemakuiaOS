//! Program identity: the keys the kernel hooks compare, the identity cache, and the health of a
//! rule's program (running, replaced on disk, missing, deleted).

use super::abi::{self, FwIdent};
use crate::hash::Sha256;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

/// `FS_IOC_GETVERSION` (`_IOR('v', 1, long)`): the inode generation.
const FS_IOC_GETVERSION: libc::c_ulong = 0x8008_7601;

/// Identity from `stat` + `FS_IOC_GETVERSION`. Exact on ext4/xfs; the kernel iterator
/// (`KernelGuard::ident_of`) is used whenever the programs are loaded, because `st_dev` differs
/// from the superblock device on btrfs subvolumes and overlayfs.
///
/// The path is only ever looked up with `O_PATH`, which runs no open of the file itself: a FIFO,
/// a device node or a socket at the path is refused without waiting on it or waking its driver.
pub fn ident_stat(path: &Path) -> io::Result<FwIdent> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_CLOEXEC).open(path)?;
    ident_stat_fd(&f)
}

/// Identity of a file that is already open (an `O_PATH` descriptor is enough).
pub fn ident_stat_fd(f: &std::fs::File) -> io::Result<FwIdent> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let m = f.metadata()?;
    if !m.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    // The generation needs a real descriptor. The inode is pinned by `f` and is a regular file,
    // so opening it again through /proc/self/fd cannot block or reach a device.
    let gen = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC)
        .open(format!("/proc/self/fd/{}", f.as_raw_fd()))
        .ok()
        .and_then(|r| {
            if r.metadata().ok()?.ino() != m.ino() {
                return None;
            }
            let mut gen: libc::c_long = 0;
            // SAFETY: valid fd and out-parameter; failure just leaves the generation at 0.
            let rc = unsafe { libc::ioctl(r.as_raw_fd(), FS_IOC_GETVERSION, &mut gen) };
            (rc == 0).then_some(gen as u32)
        })
        .unwrap_or(0);
    let dev = m.dev();
    Ok(FwIdent::new(abi::kdev(libc::major(dev), libc::minor(dev)), m.ino(), gen))
}

/// `readlink /proc/<pid>/exe` → (path, deleted).
pub fn parse_exe_link(text: &str) -> (String, bool) {
    match text.strip_suffix(" (deleted)") {
        Some(p) => (p.to_string(), true),
        None => (text.to_string(), false),
    }
}

/// What a rule's program looks like now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    /// The file on disk is the one the rule holds.
    Ok,
    /// The file was replaced (an update); the rule follows unless it is pinned to one build.
    Replaced,
    /// No such file.
    Missing,
    /// The file was deleted while still running.
    Deleted,
}

/// One cached program: every key it had while something still ran it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub keys: Vec<FwIdent>,
    /// Content hash when the rule is pinned to one exact build.
    pub sha256: String,
    pub pinned: bool,
    /// The newest file differs from the pinned build: it gets the default verdict.
    pub review: bool,
}

/// `/var/lib/thanksos-firewall/appguard/idents.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    pub programs: BTreeMap<String, Entry>,
}

/// Upper bound on executable size hashed by `file_sha256` (2 GiB).
pub const MAX_HASH_BYTES: u64 = 2 << 30;
/// Fixed streaming chunk size for `file_sha256` (`O(1)` daemon memory).
const HASH_CHUNK_BYTES: usize = 64 * 1024;

pub fn file_sha256(path: &Path) -> io::Result<String> {
    file_sha256_bounded(path, MAX_HASH_BYTES)
}

pub(crate) fn file_sha256_bounded(path: &Path, max_bytes: u64) -> io::Result<String> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    // Looked up with O_PATH first: only a regular file is ever opened for reading.
    let p = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_CLOEXEC).open(path)?;
    let pm = p.metadata()?;
    if !pm.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    if pm.len() > max_bytes {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file exceeds hash size limit"));
    }
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC)
        .open(format!("/proc/self/fd/{}", p.as_raw_fd()))?;
    let fm = f.metadata()?;
    if !fm.is_file() || fm.ino() != pm.ino() || fm.dev() != pm.dev() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "file changed during open"));
    }
    let mut hasher = Sha256::default();
    let mut chunk = vec![0u8; HASH_CHUNK_BYTES];
    let mut total: u64 = 0;
    loop {
        let n = f.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "file exceeds hash size limit"));
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher.finish())
}

impl Cache {
    /// Bring one program up to date. `now` is the key of the file on disk (or the error),
    /// `running` the keys still in use by processes. Returns true when something changed.
    ///
    /// A pinned program only takes a new file with the pinned content; with `blocks` (a rule
    /// blocks it) every new file is taken at once, so a replaced build never escapes a block.
    pub fn refresh(
        &mut self,
        path: &str,
        now: io::Result<FwIdent>,
        blocks: bool,
        sha: impl FnOnce() -> Option<String>,
        running: &dyn Fn(&FwIdent) -> bool,
    ) -> bool {
        let e = self.programs.entry(path.to_string()).or_default();
        let before = e.clone();
        let newest = e.keys.last().copied();
        match now {
            Ok(k) if Some(k) != newest && !e.keys.contains(&k) => {
                if e.pinned && !e.sha256.is_empty() && !blocks {
                    match sha() {
                        Some(s) if s == e.sha256 => e.keys.push(k),
                        _ => e.review = true,
                    }
                } else {
                    e.keys.push(k);
                    e.review = false;
                }
            }
            _ => {}
        }
        // Old keys stay only while a process still runs the old file.
        let keep_last = e.keys.last().copied();
        e.keys.retain(|k| Some(*k) == keep_last || running(k));
        *e != before
    }

    pub fn keys(&self, path: &str) -> Vec<FwIdent> {
        self.programs.get(path).map(|e| e.keys.clone()).unwrap_or_default()
    }

    pub fn health(&self, path: &str, now: &io::Result<FwIdent>, running_deleted: bool) -> Health {
        let e = self.programs.get(path);
        match now {
            Err(_) if running_deleted => Health::Deleted,
            Err(_) => Health::Missing,
            Ok(k) => match e {
                Some(e) if e.review => Health::Replaced,
                Some(e) if !e.keys.is_empty() && !e.keys.contains(k) => Health::Replaced,
                _ => Health::Ok,
            },
        }
    }
}

/// Identity of every running executable: from the kernel when the programs are loaded (no file
/// is touched), else `stat /proc/<pid>/exe` (follows deleted files too).
pub fn running_idents_of(guard: &dyn super::Guard, proc_dir: &Path) -> Vec<FwIdent> {
    match guard.exe_idents() {
        Some(m) => {
            let mut v: Vec<FwIdent> = m.into_values().collect();
            v.sort();
            v.dedup();
            v
        }
        None => running_idents(proc_dir),
    }
}

/// Identity of every running executable (`stat /proc/<pid>/exe` follows deleted files too).
pub fn running_idents(proc_dir: &Path) -> Vec<FwIdent> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(proc_dir) else { return out };
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(k) = ident_stat(&e.path().join("exe")) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// A display name for a program path.
pub fn display_name(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    let base = base.strip_suffix(".AppImage").unwrap_or(base);
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => path.to_string(),
    }
}

/// A system unit name for `service` rules (`foo.service`, `foo@bar.service`).
pub fn valid_unit(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".service") else { return false };
    !stem.is_empty()
        && stem.len() <= 200
        && !stem.starts_with('-')
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.@:\\".contains(&b))
}

#[cfg(test)]
#[path = "../../../tests/unit/src/services/appguard/ident__tests.rs"]
mod tests;
