//! Mount-table lookups so the menu never stats a path that lives on a share.
//!
//! A `stat` on an offline SMB/NFS share (or on a systemd automount point whose share is
//! offline) blocks in the kernel until the network timeout. The menu reads recent files and
//! pins on every open, on the UI thread, so every such path is classified against
//! `/proc/self/mountinfo` first and the remote ones are never touched.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Filesystems whose metadata calls can block on the network. `autofs` is included because
/// the first access to an automount point mounts the share behind it (the second PC's
/// shares are systemd automounts), so touching it is as slow as touching the share.
const REMOTE_FS: &[&str] = &[
    "autofs",
    "cifs",
    "smb3",
    "smbfs",
    "nfs",
    "nfs4",
    "sshfs",
    "fuse.sshfs",
    "fuse.rclone",
    "rclone",
    "davfs",
    "fuse.davfs2",
    "ncpfs",
    "afs",
    "9p",
    "ceph",
    "fuse.ceph",
    "glusterfs",
    "fuse.glusterfs",
    "fuse.gvfsd-fuse",
    "curlftpfs",
    "fuse.curlftpfs",
    "fuse.s3fs",
    "lustre",
];

pub fn is_remote_fs(fstype: &str) -> bool {
    REMOTE_FS.contains(&fstype)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MountEntry {
    point: PathBuf,
    fstype: String,
}

#[derive(Debug, Default, Clone)]
pub struct MountTable {
    entries: Vec<MountEntry>,
}

/// Decode the kernel's octal escapes in mountinfo fields (`\040` space, `\011` tab,
/// `\012` newline, `\134` backslash).
fn unescape_octal(field: &str) -> OsString {
    let b = field.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (u32::from(b[i + 1] - b'0') << 6)
                | (u32::from(b[i + 2] - b'0') << 3)
                | u32::from(b[i + 3] - b'0');
            if let Ok(byte) = u8::try_from(v) {
                out.push(byte);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    OsString::from_vec(out)
}

impl MountTable {
    /// Parse `/proc/<pid>/mountinfo` text. Malformed lines are skipped.
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split(' ').collect();
            if fields.len() < 7 {
                continue;
            }
            // Optional fields run from index 6 up to the lone "-" separator.
            let Some(sep) = fields.iter().skip(6).position(|f| *f == "-").map(|p| p + 6) else {
                continue;
            };
            let Some(fstype) = fields.get(sep + 1) else {
                continue;
            };
            let point = PathBuf::from(unescape_octal(fields[4]));
            if !point.is_absolute() {
                continue;
            }
            entries.push(MountEntry {
                point,
                fstype: (*fstype).to_string(),
            });
        }
        Self { entries }
    }

    /// Filesystem type of the mount that holds `path` (longest mount point that is a
    /// component-wise prefix; the later line wins a tie because it is stacked on top).
    pub fn fs_type_for(&self, path: &Path) -> Option<&str> {
        let mut best: Option<&MountEntry> = None;
        for e in &self.entries {
            if path.starts_with(&e.point)
                && best.is_none_or(|b| e.point.as_os_str().len() >= b.point.as_os_str().len())
            {
                best = Some(e);
            }
        }
        best.map(|e| e.fstype.as_str())
    }

    /// True when `path` is on a remote filesystem, or when a remote filesystem is mounted on
    /// `path` itself or anywhere along it.
    pub fn is_remote(&self, path: &Path) -> bool {
        self.fs_type_for(path).is_some_and(is_remote_fs)
    }
}

/// Process-wide parsed mount table, re-read only after the kernel reports a mount change.
struct MountCache {
    /// Kept open: the kernel flags it `POLLPRI | POLLERR` once the mount table changes.
    watch: Option<fs::File>,
    table: Arc<MountTable>,
}

impl MountCache {
    fn load() -> Self {
        // Open the watch before reading so a change in between still flags the fd.
        let watch = fs::File::open("/proc/self/mountinfo").ok();
        Self {
            watch,
            table: Arc::new(read_table()),
        }
    }

    fn changed(&self) -> bool {
        let Some(ref f) = self.watch else {
            return true;
        };
        let mut pfd = libc::pollfd {
            fd: f.as_raw_fd(),
            events: libc::POLLPRI,
            revents: 0,
        };
        // SAFETY: one valid pollfd, zero timeout.
        let rc = unsafe { libc::poll(&mut pfd, 1, 0) };
        rc != 0 && (rc < 0 || pfd.revents & (libc::POLLPRI | libc::POLLERR) != 0)
    }
}

fn read_table() -> MountTable {
    fs::read_to_string("/proc/self/mountinfo")
        .map(|t| MountTable::parse(&t))
        .unwrap_or_default()
}

static CACHE: OnceLock<Mutex<MountCache>> = OnceLock::new();

/// Current mount table. Costs one zero-timeout `poll` unless the mounts changed.
pub fn current() -> Arc<MountTable> {
    let cache = CACHE.get_or_init(|| Mutex::new(MountCache::load()));
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.changed() {
        *c = MountCache::load();
    }
    Arc::clone(&c.table)
}

/// What is known about a path without touching any remote filesystem.
#[derive(Debug)]
pub enum Probe {
    /// On a local filesystem; metadata of the final (symlink-resolved) target.
    Local(fs::Metadata),
    /// Local and absent (or a dangling / looping symlink, or a relative path).
    Missing,
    /// On, or resolves into, a remote filesystem. Not stat'ed.
    Remote,
}

impl Probe {
    pub fn is_dir(&self) -> bool {
        matches!(self, Probe::Local(m) if m.is_dir())
    }
}

/// Resolve `path` one component at a time with `lstat`/`readlink`, checking each prefix
/// against `table` before touching it. Symlinks that lead onto a share are caught too.
pub fn probe_with(table: &MountTable, path: &Path) -> Probe {
    if !path.is_absolute() {
        return Probe::Missing;
    }
    let mut pending: Vec<OsString> = Vec::new();
    push_components(&mut pending, path);
    let mut cur = PathBuf::from("/");
    if table.is_remote(&cur) {
        return Probe::Remote;
    }
    let mut hops = 0u32;
    let mut last = None;
    while let Some(comp) = pending.pop() {
        if comp.as_os_str() == OsStr::new("..") {
            cur.pop();
            last = None;
            continue;
        }
        let cand = cur.join(&comp);
        if table.is_remote(&cand) {
            return Probe::Remote;
        }
        let Ok(meta) = fs::symlink_metadata(&cand) else {
            return Probe::Missing;
        };
        if meta.file_type().is_symlink() {
            hops += 1;
            let Ok(target) = fs::read_link(&cand) else {
                return Probe::Missing;
            };
            if hops > 40 {
                return Probe::Missing;
            }
            if target.is_absolute() {
                cur = PathBuf::from("/");
            }
            push_components(&mut pending, &target);
            last = None;
            continue;
        }
        cur = cand;
        last = Some(meta);
    }
    match last {
        Some(m) => Probe::Local(m),
        // Path was `/` or ended in `..`: one last local stat of the directory we landed on.
        None => fs::metadata(&cur).map_or(Probe::Missing, Probe::Local),
    }
}

/// Push `p`'s normal components onto the stack so that the first one pops first.
fn push_components(stack: &mut Vec<OsString>, p: &Path) {
    let comps: Vec<OsString> = p
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_os_string()),
            Component::ParentDir => Some(OsString::from("..")),
            _ => None,
        })
        .collect();
    stack.extend(comps.into_iter().rev());
}

pub fn probe(path: &Path) -> Probe {
    probe_with(&current(), path)
}

#[cfg(test)]
#[path = "../tests/unit/src/mounts__tests.rs"]
mod tests;
