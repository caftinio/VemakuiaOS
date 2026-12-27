//! Mount-table classification so root selection, crawls, inotify registration and path
//! completion never `stat()` into a network or pseudo filesystem by accident.
//!
//! Every decision is made from `/proc/self/mountinfo` text *before* the path is touched. A
//! `stat()` on the mount point of an offline SMB/NFS share blocks in the kernel until the
//! protocol timeout, so the only safe order is: classify first, then probe (on a detached
//! helper thread with a deadline when the user opted in to network locations).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Filesystems whose metadata calls can block on a remote peer (or trigger such a mount).
pub const NETWORK_FS: &[&str] = &[
    "cifs", "smb3", "smbfs", "nfs", "nfs4", "sshfs", "fuse.sshfs", "fuse.rclone", "davfs",
    "fuse.davfs2", "ncpfs", "afs", "9p", "ceph", "fuse.ceph", "glusterfs", "fuse.glusterfs",
    "fuse.gvfsd-fuse", "curlftpfs", "fuse.curlftpfs", "fuse.s3fs", "fuse.gcsfuse",
    "fuse.goofys", "lustre", "gpfs", "beegfs", "orangefs", "autofs",
];

/// Kernel pseudo filesystems: never a search location, never crawled into.
pub const PSEUDO_FS: &[&str] = &[
    "proc", "sysfs", "devtmpfs", "devpts", "cgroup", "cgroup2", "securityfs", "debugfs",
    "tracefs", "pstore", "bpf", "configfs", "fusectl", "mqueue", "hugetlbfs", "binfmt_misc",
    "efivarfs", "selinuxfs", "rpc_pipefs", "nsfs",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountClass {
    Local,
    Network,
    Pseudo,
}

impl MountClass {
    /// The more restrictive of two classes (`Pseudo` > `Network` > `Local`).
    fn worst(self, other: Self) -> Self {
        let rank = |c: Self| match c {
            Self::Local => 0,
            Self::Network => 1,
            Self::Pseudo => 2,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

pub fn class_of_fstype(fstype: &str) -> MountClass {
    if PSEUDO_FS.contains(&fstype) {
        MountClass::Pseudo
    } else if NETWORK_FS.contains(&fstype) || fstype.starts_with("nfs") {
        MountClass::Network
    } else {
        MountClass::Local
    }
}

/// `/proc`, `/sys`, `/dev` and everything below them are kernel trees whatever the mount
/// table says (containers often bind-mount them as plain `tmpfs`).
fn is_pseudo_tree(path: &str) -> bool {
    let p = path.trim_end_matches('/');
    ["/proc", "/sys", "/dev"]
        .iter()
        .any(|pre| p == *pre || p.strip_prefix(pre).is_some_and(|rest| rest.starts_with('/')))
}

/// Never a search root: the kernel trees above, and `/run` itself (its children, such as
/// removable media under `/run/media`, are fine).
pub fn is_pseudo_path(path: &str) -> bool {
    path.trim_end_matches('/') == "/run" || is_pseudo_tree(path)
}

/// Decode the octal escapes mountinfo uses for space, tab, newline and backslash.
fn unescape_mountinfo(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') as u32 * 64 + (b[i + 2] - b'0') as u32 * 8 + (b[i + 3] - b'0') as u32;
            if let Ok(byte) = u8::try_from(v) {
                out.push(byte);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Clone)]
pub struct MountRec {
    pub point: String,
    pub fstype: String,
}

/// Parsed `/proc/self/mountinfo` (in kernel order: a later mount on the same point wins).
#[derive(Debug, Clone, Default)]
pub struct MountTable {
    recs: Vec<MountRec>,
}

impl MountTable {
    pub fn parse(text: &str) -> Self {
        let mut recs = Vec::new();
        for line in text.lines() {
            let Some((left, right)) = line.split_once(" - ") else {
                continue;
            };
            let Some(point) = left.split_whitespace().nth(4) else {
                continue;
            };
            let Some(fstype) = right.split_whitespace().next() else {
                continue;
            };
            recs.push(MountRec {
                point: unescape_mountinfo(point),
                fstype: fstype.to_string(),
            });
        }
        Self { recs }
    }

    /// Read the live mount table (an empty table if `/proc` is unavailable).
    pub fn load() -> Self {
        fs::read_to_string("/proc/self/mountinfo")
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    /// The mount that holds `path` (longest matching mount point; the later one on a tie).
    fn lookup(&self, path: &str) -> Option<&MountRec> {
        let mut best: Option<&MountRec> = None;
        for r in &self.recs {
            let mp = r.point.as_str();
            let hit = if mp == "/" {
                path.starts_with('/')
            } else {
                path == mp || path.strip_prefix(mp).is_some_and(|rest| rest.starts_with('/'))
            };
            if hit && best.is_none_or(|b| mp.len() >= b.point.len()) {
                best = Some(r);
            }
        }
        best
    }

    /// Class and fstype of the filesystem `path` lives on (kernel trees always pseudo),
    /// decided from the text alone. This is what decides whether a path may be touched.
    /// Root selection adds the root-only rules of [`is_pseudo_path`] on top.
    pub fn classify(&self, path: &str) -> (MountClass, String) {
        let fstype = self.lookup(path).map(|r| r.fstype.clone()).unwrap_or_default();
        let class = if is_pseudo_tree(path) {
            MountClass::Pseudo
        } else {
            class_of_fstype(&fstype)
        };
        (class, fstype)
    }

    /// `true` when every byte of `path` resolves on a local, non-pseudo filesystem (lexically).
    pub fn is_local(&self, path: &str) -> bool {
        self.classify(path).0 == MountClass::Local
    }

    /// Mount points whose effective filesystem is network or pseudo: a crawl must never
    /// `lstat()` these, because resolving the name already enters the foreign filesystem.
    pub fn blocked_mountpoints(&self) -> HashSet<PathBuf> {
        let mut effective: HashMap<&str, &str> = HashMap::new();
        for r in &self.recs {
            effective.insert(r.point.as_str(), r.fstype.as_str());
        }
        effective
            .into_iter()
            .filter(|(p, fs)| *p != "/" && class_of_fstype(fs) != MountClass::Local)
            .map(|(p, _)| PathBuf::from(p))
            .collect()
    }

    /// Mount points of network filesystems (for watch registration exclusion).
    pub fn network_mountpoints(&self) -> Vec<String> {
        let mut effective: HashMap<&str, &str> = HashMap::new();
        for r in &self.recs {
            effective.insert(r.point.as_str(), r.fstype.as_str());
        }
        let mut out: Vec<String> = effective
            .into_iter()
            .filter(|(p, fs)| *p != "/" && class_of_fstype(fs) == MountClass::Network)
            .map(|(p, _)| p.to_string())
            .collect();
        out.sort();
        out
    }
}

#[derive(Debug, Clone)]
pub struct Resolved {
    /// Symlink-resolved path (lexical past the first non-local component).
    pub path: PathBuf,
    pub class: MountClass,
    pub fstype: String,
}

enum Part {
    Root,
    Parent,
    Name(OsString),
}

fn parts_of(p: &Path) -> VecDeque<Part> {
    p.components()
        .filter_map(|c| match c {
            Component::RootDir => Some(Part::Root),
            Component::ParentDir => Some(Part::Parent),
            Component::Normal(n) => Some(Part::Name(n.to_os_string())),
            Component::CurDir | Component::Prefix(_) => None,
        })
        .collect()
}

fn finish_lexically(mut out: PathBuf, rest: VecDeque<Part>) -> PathBuf {
    for part in rest {
        match part {
            Part::Root => out = PathBuf::from("/"),
            Part::Parent => {
                out.pop();
            }
            Part::Name(n) => out.push(n),
        }
    }
    out
}

/// Resolve `path` like `realpath(3)` but only ever `lstat()`/`readlink()` components that the
/// mount table says are local. The first component that lies on a network or pseudo
/// filesystem stops resolution; the rest is joined lexically and the class is reported.
pub fn safe_resolve(path: &Path, table: &MountTable) -> Resolved {
    if !path.is_absolute() {
        let s = path.to_string_lossy();
        let (class, fstype) = table.classify(&s);
        return Resolved {
            path: path.to_path_buf(),
            class,
            fstype,
        };
    }
    let mut pending = parts_of(path);
    let mut out = PathBuf::from("/");
    let mut hops = 0usize;
    while let Some(part) = pending.pop_front() {
        match part {
            Part::Root => out = PathBuf::from("/"),
            Part::Parent => {
                out.pop();
            }
            Part::Name(n) => {
                let cand = out.join(&n);
                let (class, fstype) = table.classify(&cand.to_string_lossy());
                if class != MountClass::Local {
                    let full = finish_lexically(cand, pending);
                    let (tail_class, tail_fs) = table.classify(&full.to_string_lossy());
                    let worst = class.worst(tail_class);
                    return Resolved {
                        path: full,
                        class: worst,
                        fstype: if worst == class { fstype } else { tail_fs },
                    };
                }
                match fs::symlink_metadata(&cand) {
                    Ok(m) if m.file_type().is_symlink() => {
                        hops += 1;
                        let target = if hops <= 40 { fs::read_link(&cand).ok() } else { None };
                        match target {
                            Some(t) => {
                                let mut spliced = parts_of(&t);
                                spliced.extend(pending);
                                pending = spliced;
                            }
                            None => out = cand,
                        }
                    }
                    _ => out = cand,
                }
            }
        }
    }
    let (class, fstype) = table.classify(&out.to_string_lossy());
    Resolved {
        path: out,
        class,
        fstype,
    }
}

/// Detached helper threads that are still inside a probe (normally 0; an offline share can
/// keep one stuck in the kernel until its protocol timeout).
static PROBES_IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// Never pile up more stuck probe threads than this; further probes fail fast.
pub const MAX_STUCK_PROBES: usize = 4;

struct ProbeSlot;

impl Drop for ProbeSlot {
    fn drop(&mut self) {
        PROBES_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Run `f` on a detached helper thread and wait at most `timeout` for its answer. The caller
/// never joins the helper, so a syscall stuck on an offline share cannot wedge the caller or
/// daemon shutdown; the helper exits on its own once the kernel gives up.
pub fn run_with_timeout<T, F>(timeout: Duration, f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let prev = PROBES_IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    let slot = ProbeSlot;
    if prev >= MAX_STUCK_PROBES {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("mount-probe".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let _slot = slot;
            let _ = tx.send(f());
        });
    // On spawn failure the closure (and the slot inside it) is dropped, releasing the count.
    spawned.ok()?;
    rx.recv_timeout(timeout).ok()
}

#[cfg(test)]
pub fn probes_in_flight() -> usize {
    PROBES_IN_FLIGHT.load(Ordering::SeqCst)
}

#[cfg(test)]
#[path = "../tests/unit/src/mounts__tests.rs"]
mod tests;
