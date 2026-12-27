//! File operations that keep working on SMB / CIFS shares, other drives and case-insensitive
//! file systems:
//!
//! * [`remove_tree`]: recursive delete that lists a folder completely (and closes the listing)
//!   before it deletes anything in it, retries `ENOTEMPTY` / `EBUSY` while the server still holds
//!   "delete pending" entries, and clears a read-only attribute (CIFS `ATTR_READONLY`, or a
//!   missing owner write bit) on the items it is deleting anyway. Never follows symlinks.
//! * [`rename_no_clobber`]: rename that never overwrites, and does a case-only rename
//!   (`photo.JPG` -> `photo.jpg`) through a temporary name, because on a case-insensitive share
//!   both names resolve to the same inode and the kernel turns `rename(2)` into a silent no-op.
//! * [`trash_bin_for`]: the FreeDesktop trash for a file: the home trash on the home file system,
//!   `$topdir/.Trash/$uid` or `$topdir/.Trash-$uid` on another local drive, and an `Unsupported`
//!   error (never a copy of the whole tree into the home trash) on network shares and on
//!   file systems without a usable trash.

use std::ffi::{CStr, CString, OsStr};
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Fault injection (tests only): simulate CIFS / cross-device errno values on chosen names
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Unlink,
    Rmdir,
    Rename,
}

#[cfg(test)]
#[path = "../tests/unit/src/fs_robust__faults.rs"]
pub(crate) mod faults;

#[cfg(test)]
fn fault(op: Op, name: &[u8]) -> Option<i32> {
    faults::hit(op, name)
}

#[cfg(not(test))]
#[inline(always)]
fn fault(_op: Op, _name: &[u8]) -> Option<i32> {
    None
}

fn last_name(p: &Path) -> &[u8] {
    p.file_name().map(OsStrExt::as_bytes).unwrap_or(b"")
}

// ---------------------------------------------------------------------------
// errno helpers
// ---------------------------------------------------------------------------

fn errno_is(e: &io::Error, codes: &[i32]) -> bool {
    e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// `rename(2)` crossed a mount (or a btrfs subvolume): only a copy can move it.
pub fn is_cross_device(e: &io::Error) -> bool {
    errno_is(e, &[libc::EXDEV])
}

fn is_perm(e: &io::Error) -> bool {
    errno_is(e, &[libc::EACCES, libc::EPERM])
}

/// The server still has the entry open (SMB sharing violation) or still lists a deleted,
/// "delete pending" entry: it clears once the other handle closes.
fn is_transient(e: &io::Error) -> bool {
    errno_is(e, &[libc::EBUSY, libc::ETXTBSY, libc::ENOTEMPTY, libc::EEXIST])
}

fn cvt(rc: libc::c_int) -> io::Result<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn cpath(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path holds a NUL byte"))
}

fn fstatat_nofollow(dfd: RawFd, name: &CStr) -> io::Result<libc::stat> {
    // SAFETY: `st` is written by the kernel on success; `name` is a valid C string.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        cvt(libc::fstatat(dfd, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW))?;
        Ok(st)
    }
}

fn is_dir_mode(mode: libc::mode_t) -> bool {
    mode & libc::S_IFMT == libc::S_IFDIR
}

fn unlinkat(dfd: RawFd, name: &CStr, flags: libc::c_int) -> io::Result<()> {
    let op = if flags & libc::AT_REMOVEDIR != 0 { Op::Rmdir } else { Op::Unlink };
    if let Some(e) = fault(op, name.to_bytes()) {
        return Err(io::Error::from_raw_os_error(e));
    }
    // SAFETY: plain syscall on a valid fd / C string.
    cvt(unsafe { libc::unlinkat(dfd, name.as_ptr(), flags) })
}

fn open_dir_at(dfd: RawFd, name: &CStr) -> io::Result<OwnedFd> {
    // SAFETY: plain syscall; the returned fd is owned below.
    let fd = unsafe {
        libc::openat(dfd, name.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor nobody else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Every name in the folder `dfd` (without `.` / `..`). Uses its own open file description
/// and closes it before returning, so no directory search stays open on the server while
/// the entries are deleted (deleting during an SMB enumeration can skip entries).
fn list_names(dfd: RawFd) -> io::Result<Vec<CString>> {
    let dot = c".";
    // SAFETY: plain syscall.
    let fd = unsafe { libc::openat(dfd, dot.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is ours; on success `fdopendir` takes it over and `closedir` closes it.
    let dir = unsafe { libc::fdopendir(fd) };
    if dir.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: `fdopendir` failed, so `fd` is still ours to close.
        unsafe { libc::close(fd) };
        return Err(e);
    }
    let mut out = Vec::new();
    let res = loop {
        // SAFETY: errno is thread-local; reset it so end-of-folder and errors can be told apart.
        unsafe { *libc::__errno_location() = 0 };
        // SAFETY: `dir` is a valid DIR stream until `closedir` below.
        let ent = unsafe { libc::readdir(dir) };
        if ent.is_null() {
            let e = io::Error::last_os_error();
            break if e.raw_os_error().unwrap_or(0) == 0 { Ok(()) } else { Err(e) };
        }
        // SAFETY: `d_name` is a NUL-terminated name inside the entry readdir returned.
        let name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
        let b = name.to_bytes();
        if b != b"." && b != b".." {
            out.push(name.to_owned());
        }
    };
    // SAFETY: `dir` came from `fdopendir` and is closed exactly once.
    unsafe { libc::closedir(dir) };
    res.map(|()| out)
}

/// Add owner permission `bits` to `name` in `dfd` (only items that are being deleted anyway).
/// On CIFS a mode change that keeps a write bit clears the DOS read-only attribute, so `force`
/// sends the chmod even when the bits already show as set.
fn add_owner_bits_at(dfd: RawFd, name: &CStr, bits: libc::mode_t, force: bool) -> bool {
    let Ok(st) = fstatat_nofollow(dfd, name) else {
        return false;
    };
    if st.st_mode & libc::S_IFMT == libc::S_IFLNK {
        return false;
    }
    let mode = st.st_mode & 0o7777;
    if !force && mode & bits == bits {
        return false;
    }
    // SAFETY: plain syscall; symlinks were excluded above.
    unsafe { libc::fchmodat(dfd, name.as_ptr(), mode | bits, 0) == 0 }
}

// ---------------------------------------------------------------------------
// Recursive delete
// ---------------------------------------------------------------------------

/// Passes over a folder that still is not empty (delete pending / skipped entries), and the
/// pause before each retry.
const RMDIR_BACKOFF_MS: [u64; 7] = [10, 25, 50, 100, 200, 400, 800];
/// Retries of a file the server reports as in use.
const BUSY_BACKOFF_MS: [u64; 4] = [20, 60, 150, 300];

struct RemoveCtx<'a> {
    cancel: Option<&'a AtomicBool>,
    /// Called with the size of every removed non-folder entry.
    on_file: &'a mut dyn FnMut(u64),
}

impl RemoveCtx<'_> {
    fn check(&self, at: &Path) -> Result<(), RmErr> {
        if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            Err(RmErr::new(io::Error::new(io::ErrorKind::Interrupted, "cancelled"), at))
        } else {
            Ok(())
        }
    }
}

/// An error and the entry (relative to the deleted item) where it happened.
struct RmErr {
    e: io::Error,
    at: PathBuf,
}

impl RmErr {
    fn new(e: io::Error, at: &Path) -> Self {
        Self { e, at: at.to_path_buf() }
    }
    fn cancelled(&self) -> bool {
        self.e.kind() == io::ErrorKind::Interrupted
    }
}

/// Delete `path` and everything below it. Symlinks are removed, never followed.
pub fn remove_tree(path: &Path) -> io::Result<()> {
    remove_tree_with(path, None, &mut |_| {})
}

/// [`remove_tree`] with a cancel flag (`Interrupted` once set) and a callback per removed
/// non-folder entry with its size (progress). An error inside the folder names the entry that
/// failed.
pub fn remove_tree_with(path: &Path, cancel: Option<&AtomicBool>, on_file: &mut dyn FnMut(u64)) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "refusing to delete a path without a final name"))?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let pfd = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(parent)?;
    let cname = CString::new(name.as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in name"))?;
    let mut ctx = RemoveCtx { cancel, on_file };
    match remove_at(pfd.as_raw_fd(), &cname, Path::new(name), &mut ctx, true) {
        Ok(()) => Ok(()),
        Err(r) if r.at.as_os_str() == name || r.cancelled() => Err(r.e),
        Err(r) => {
            let kind = r.e.kind();
            Err(io::Error::new(kind, format!("{}: {}", r.at.display(), r.e)))
        }
    }
}

fn remove_at(parent: RawFd, name: &CStr, rel: &Path, ctx: &mut RemoveCtx<'_>, top: bool) -> Result<(), RmErr> {
    ctx.check(rel)?;
    let st = match fstatat_nofollow(parent, name) {
        Ok(s) => s,
        Err(e) if !top && errno_is(&e, &[libc::ENOENT]) => return Ok(()),
        Err(e) => return Err(RmErr::new(e, rel)),
    };
    if !is_dir_mode(st.st_mode) {
        return unlink_file_at(parent, name, rel, ctx, st.st_size.max(0) as u64);
    }
    let mut opened_up = false;
    let mut pass = 0usize;
    loop {
        ctx.check(rel)?;
        // 1. Empty the folder: list it completely (and close the listing) first, then delete.
        match open_dir_at(parent, name).and_then(|d| list_names(d.as_raw_fd()).map(|n| (d, n))) {
            Ok((dfd, names)) => {
                // Delete every other entry even when one entry stays busy, so that only the
                // busy entry is left for a later retry. The first error is reported after the
                // scan.
                let mut kept: Option<RmErr> = None;
                for n in &names {
                    let child_rel = rel.join(OsStr::from_bytes(n.to_bytes()));
                    let res = match remove_at(dfd.as_raw_fd(), n, &child_rel, ctx, false) {
                        Err(r) if is_perm(&r.e) && !opened_up => {
                            // A folder without the owner write bit (or a read-only CIFS folder):
                            // open it up, it is being deleted anyway, and try the entry again.
                            opened_up = true;
                            add_owner_bits_at(parent, name, libc::S_IRWXU, true);
                            remove_at(dfd.as_raw_fd(), n, &child_rel, ctx, false)
                        }
                        other => other,
                    };
                    match res {
                        Ok(()) => {}
                        Err(r) if r.cancelled() => return Err(r),
                        Err(r) => {
                            // The child already did its own retries: keep it (a busy file
                            // explains a folder that stays non-empty better than ENOTEMPTY).
                            if kept.is_none() {
                                kept = Some(r);
                            }
                        }
                    }
                }
                if let Some(r) = kept {
                    return Err(r);
                }
            }
            Err(e) if errno_is(&e, &[libc::ENOENT]) => return Ok(()),
            Err(e) if errno_is(&e, &[libc::ENOTDIR, libc::ELOOP]) => return unlink_file_at(parent, name, rel, ctx, 0),
            Err(e) if is_perm(&e) && !opened_up => {
                opened_up = true;
                add_owner_bits_at(parent, name, libc::S_IRWXU, true);
                continue;
            }
            Err(e) => return Err(RmErr::new(e, rel)),
        }
        // 2. Remove the folder. Every listed entry is gone, so a "not empty" answer means the
        // server still shows deleted (delete pending) or not yet listed entries: list again.
        match unlinkat(parent, name, libc::AT_REMOVEDIR) {
            Ok(()) => return Ok(()),
            Err(e) if errno_is(&e, &[libc::ENOENT]) => return Ok(()),
            Err(e) if is_perm(&e) && !opened_up => {
                // CIFS: a folder with the DOS read-only attribute cannot be deleted.
                opened_up = true;
                add_owner_bits_at(parent, name, libc::S_IRWXU, true);
            }
            Err(e) if is_transient(&e) && pass < RMDIR_BACKOFF_MS.len() => {
                std::thread::sleep(Duration::from_millis(RMDIR_BACKOFF_MS[pass]));
                pass += 1;
            }
            Err(e) => return Err(RmErr::new(e, rel)),
        }
    }
}

fn unlink_file_at(parent: RawFd, name: &CStr, rel: &Path, ctx: &mut RemoveCtx<'_>, size: u64) -> Result<(), RmErr> {
    let mut busy = 0usize;
    let mut opened_up = false;
    loop {
        match unlinkat(parent, name, 0) {
            Ok(()) => {
                (ctx.on_file)(size);
                return Ok(());
            }
            Err(e) if errno_is(&e, &[libc::ENOENT]) => return Ok(()),
            // Became a folder in the meantime.
            Err(e) if errno_is(&e, &[libc::EISDIR]) => return remove_at(parent, name, rel, ctx, false),
            // CIFS read-only attribute on the file itself (the bits show as r-x then).
            Err(e) if is_perm(&e) && !opened_up => {
                opened_up = true;
                if !add_owner_bits_at(parent, name, libc::S_IWUSR, false) {
                    return Err(RmErr::new(e, rel));
                }
            }
            Err(e) if errno_is(&e, &[libc::EBUSY, libc::ETXTBSY]) && busy < BUSY_BACKOFF_MS.len() => {
                ctx.check(rel)?;
                std::thread::sleep(Duration::from_millis(BUSY_BACKOFF_MS[busy]));
                busy += 1;
            }
            Err(e) => return Err(RmErr::new(e, rel)),
        }
    }
}

// ---------------------------------------------------------------------------
// Rename
// ---------------------------------------------------------------------------

/// `rename(2)` (with the test fault hook).
pub fn rename(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(e) = fault(Op::Rename, last_name(src)) {
        return Err(io::Error::from_raw_os_error(e));
    }
    fs::rename(src, dst)
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

fn dir_has_exact_name(dir: &Path, name: &OsStr) -> bool {
    fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| e.file_name() == name))
}

/// `dst` only "exists" because the file system ignores case: same folder, names equal
/// ignoring case, and either the same inode or no entry spelled exactly like `dst`.
pub fn is_case_alias(src: &Path, dst: &Path) -> bool {
    let (Some(sp), Some(dp)) = (src.parent(), dst.parent()) else {
        return false;
    };
    let (Some(sn), Some(dn)) = (src.file_name(), dst.file_name()) else {
        return false;
    };
    if sp != dp || sn == dn {
        return false;
    }
    let (Some(s), Some(d)) = (sn.to_str(), dn.to_str()) else {
        return false;
    };
    if s.to_lowercase() != d.to_lowercase() || fs::symlink_metadata(dst).is_err() {
        return false;
    }
    same_file(src, dst) || !dir_has_exact_name(dp, dn)
}

fn rename_noreplace(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(e) = fault(Op::Rename, last_name(src)) {
        return Err(io::Error::from_raw_os_error(e));
    }
    let (s, d) = (cpath(src)?, cpath(dst)?);
    // SAFETY: plain syscall on valid C strings.
    let rc = unsafe {
        libc::renameat2(libc::AT_FDCWD, s.as_ptr(), libc::AT_FDCWD, d.as_ptr(), libc::RENAME_NOREPLACE)
    };
    if rc == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if errno_is(&e, &[libc::EINVAL, libc::ENOSYS, libc::EOPNOTSUPP]) {
        // File system without RENAME_NOREPLACE (some FUSE / NTFS drivers): checked just before.
        if fs::symlink_metadata(dst).is_ok() {
            return Err(io::Error::from_raw_os_error(libc::EEXIST));
        }
        return fs::rename(src, dst);
    }
    Err(e)
}

fn temp_sibling(p: &Path) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = p.parent().unwrap_or(Path::new("."));
    dir.join(format!(".thanksos-rename-{}-{nanos}", std::process::id()))
}

/// Rename that never replaces an existing item. A case-only rename goes through a temporary
/// name: on a case-insensitive SMB share (or vfat / exfat / ntfs3 / casefolded ext4) both
/// names are the same inode and `rename(2)` would "succeed" without changing anything.
pub fn rename_no_clobber(src: &Path, dst: &Path) -> io::Result<()> {
    if src == dst {
        return Ok(());
    }
    if fs::symlink_metadata(dst).is_ok() {
        if is_case_alias(src, dst) {
            return rename_case_only(src, dst);
        }
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("'{}' already exists", dst.display())));
    }
    rename_noreplace(src, dst)
}

fn rename_case_only(src: &Path, dst: &Path) -> io::Result<()> {
    let tmp = temp_sibling(src);
    rename_noreplace(src, &tmp)?;
    if let Err(e) = rename(&tmp, dst) {
        let _ = fs::rename(&tmp, src);
        return Err(e);
    }
    if fs::symlink_metadata(&tmp).is_ok() {
        // A stale cached alias made the kernel skip the second step: put the item back.
        let _ = fs::rename(&tmp, src);
        return Err(io::Error::other("the file system did not apply the case-only rename"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Mount table and per-volume trash (FreeDesktop Trash spec 1.0)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountEntry {
    pub mount_point: PathBuf,
    pub fstype: String,
}

pub fn unescape_mount_field(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            let v = (b[i + 1] - b'0') as u32 * 64 + (b[i + 2] - b'0') as u32 * 8 + (b[i + 3] - b'0') as u32;
            out.push(v as u8);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mount table, one entry per mount point; a later (over-)mount on the same point wins, as the
/// kernel resolves it (an autofs trigger with the real CIFS mount on top reads as CIFS).
pub fn parse_mounts(text: &str) -> Vec<MountEntry> {
    let mut out: Vec<MountEntry> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(_src), Some(mp), Some(fstype)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let mount_point = PathBuf::from(unescape_mount_field(mp));
        out.retain(|m| m.mount_point != mount_point);
        out.push(MountEntry { mount_point, fstype: fstype.to_string() });
    }
    out
}

pub fn read_mounts() -> Vec<MountEntry> {
    fs::read_to_string("/proc/self/mounts").map(|t| parse_mounts(&t)).unwrap_or_default()
}

/// File systems whose data lives on another computer (or behind a trigger that mounts one).
pub fn is_network_fstype(t: &str) -> bool {
    matches!(
        t,
        "cifs" | "smb3" | "smbfs" | "nfs" | "nfs4" | "9p" | "ceph" | "glusterfs" | "afs" | "autofs"
            | "davfs" | "fuse.sshfs" | "fuse.gvfsd-fuse" | "fuse.rclone" | "fuse.davfs2" | "fuse.smbnetfs"
            | "fuse.curlftpfs" | "fuse.s3fs"
    )
}

/// Local disk file systems that can hold a `$topdir` trash.
pub fn is_local_trash_fstype(t: &str) -> bool {
    matches!(
        t,
        "ext2" | "ext3" | "ext4" | "xfs" | "btrfs" | "f2fs" | "bcachefs" | "jfs" | "reiserfs" | "nilfs2" | "zfs"
            | "vfat" | "msdos" | "exfat" | "ntfs" | "ntfs3" | "fuseblk" | "hfsplus"
    )
}

/// The mount `path` lives on (longest mount point that is a prefix of it).
pub fn mount_of<'a>(path: &Path, mounts: &'a [MountEntry]) -> Option<&'a MountEntry> {
    mounts
        .iter()
        .filter(|m| path.starts_with(&m.mount_point))
        .max_by_key(|m| m.mount_point.as_os_str().len())
}

/// A trash folder (holds `files/` and `info/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashBin {
    pub root: PathBuf,
    /// `Some($topdir)` for a per-volume trash (its `Path=` keys are relative to it).
    pub topdir: Option<PathBuf>,
}

impl TrashBin {
    pub fn files(&self) -> PathBuf {
        self.root.join("files")
    }
    pub fn info(&self) -> PathBuf {
        self.root.join("info")
    }

    /// The `Path=` value for `orig` (an absolute path whose parent is already resolved).
    pub fn info_path_value(&self, orig: &Path) -> PathBuf {
        match &self.topdir {
            Some(t) => orig.strip_prefix(t).map(Path::to_path_buf).unwrap_or_else(|_| orig.to_path_buf()),
            None => orig.to_path_buf(),
        }
    }

    /// The original location for a decoded `Path=` value.
    pub fn resolve_orig(&self, value: &Path) -> PathBuf {
        if value.is_absolute() {
            return value.to_path_buf();
        }
        match &self.topdir {
            Some(t) => t.join(value),
            // Home trash: relative to the folder holding it ($XDG_DATA_HOME).
            None => self.root.parent().unwrap_or(Path::new("/")).join(value),
        }
    }
}

pub fn unsupported(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, msg.to_string())
}

const NO_TRASH: &str = "this drive has no Recycle Bin";
const NET_TRASH: &str = "items on a network share cannot go to the Recycle Bin";

fn uid() -> u32 {
    // SAFETY: getuid never fails.
    unsafe { libc::getuid() }
}

fn mkdir_private(p: &Path) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// A trash folder we may use: a real folder (not a symlink), owned by us.
fn own_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir() && m.uid() == uid())
}

fn access_ok(p: &Path, mode: libc::c_int) -> bool {
    cpath(p).is_ok_and(|c| {
        // SAFETY: plain syscall on a valid C string.
        unsafe { libc::access(c.as_ptr(), mode) == 0 }
    })
}

/// `$topdir/.Trash/$uid` when the admin made `$topdir/.Trash` (sticky, not a symlink),
/// else `$topdir/.Trash-$uid`. `create` makes the folders; without it, `Ok` means "would work".
fn topdir_bin(topdir: &Path, create: bool) -> io::Result<TrashBin> {
    let shared = topdir.join(".Trash");
    if let Ok(m) = fs::symlink_metadata(&shared) {
        if m.file_type().is_dir() && m.mode() & libc::S_ISVTX != 0 {
            let root = shared.join(uid().to_string());
            if own_dir(&root) || (create && mkdir_private(&root).is_ok() && own_dir(&root)) {
                return Ok(TrashBin { root, topdir: Some(topdir.to_path_buf()) });
            }
            if !create && !root.exists() && access_ok(&shared, libc::W_OK | libc::X_OK) {
                return Ok(TrashBin { root, topdir: Some(topdir.to_path_buf()) });
            }
        }
    }
    let root = topdir.join(format!(".Trash-{}", uid()));
    if fs::symlink_metadata(&root).is_ok() {
        return if own_dir(&root) {
            Ok(TrashBin { root, topdir: Some(topdir.to_path_buf()) })
        } else {
            Err(unsupported(NO_TRASH))
        };
    }
    if create {
        mkdir_private(&root).map_err(|_| unsupported(NO_TRASH))?;
        if !own_dir(&root) {
            return Err(unsupported(NO_TRASH));
        }
    } else if !access_ok(topdir, libc::W_OK | libc::X_OK) {
        return Err(unsupported(NO_TRASH));
    }
    Ok(TrashBin { root, topdir: Some(topdir.to_path_buf()) })
}

/// The device of `p`, or of its closest existing parent.
fn dev_of_existing(p: &Path) -> Option<u64> {
    let mut cur = Some(p);
    while let Some(c) = cur {
        if let Ok(m) = fs::metadata(c) {
            return Some(m.dev());
        }
        cur = c.parent();
    }
    None
}

/// The absolute path of `src` with its parent resolved (`src` itself is never followed).
pub fn resolved_location(src: &Path) -> io::Result<PathBuf> {
    let name = src.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let parent = match src.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Ok(fs::canonicalize(parent)?.join(name))
}

/// Which trash `src` goes to. `home_root` is the home trash (`$XDG_DATA_HOME/Trash`).
/// Network shares and drives without a usable trash give `ErrorKind::Unsupported`.
pub fn trash_bin_for(src: &Path, home_root: &Path, mounts: &[MountEntry], create: bool) -> io::Result<TrashBin> {
    let loc = resolved_location(src)?;
    let src_dev = fs::symlink_metadata(src)?.dev();
    if let Some(m) = mount_of(&loc, mounts) {
        if is_network_fstype(&m.fstype) {
            return Err(unsupported(NET_TRASH));
        }
    }
    if loc.to_string_lossy().contains("/gvfs/") {
        return Err(unsupported(NET_TRASH));
    }
    if create {
        fs::create_dir_all(home_root)?;
    }
    if dev_of_existing(home_root) == Some(src_dev) {
        let bin = TrashBin { root: home_root.to_path_buf(), topdir: None };
        if create {
            mkdir_private(&bin.files())?;
            mkdir_private(&bin.info())?;
        }
        return Ok(bin);
    }
    let m = mount_of(&loc, mounts).ok_or_else(|| unsupported(NO_TRASH))?;
    if !is_local_trash_fstype(&m.fstype) || fs::metadata(&m.mount_point).map(|x| x.dev()).ok() != Some(src_dev) {
        // tmpfs, overlay, a btrfs subvolume that is not its own mount, ...
        return Err(unsupported(NO_TRASH));
    }
    if loc == m.mount_point || loc.starts_with(m.mount_point.join(format!(".Trash-{}", uid()))) {
        return Err(unsupported(NO_TRASH));
    }
    let bin = topdir_bin(&m.mount_point, create)?;
    if create {
        mkdir_private(&bin.files()).map_err(|_| unsupported(NO_TRASH))?;
        mkdir_private(&bin.info()).map_err(|_| unsupported(NO_TRASH))?;
    }
    Ok(bin)
}

/// Existing per-volume trash folders on mounted local drives (never wakes an automount: only
/// local disk file systems are looked at).
pub fn topdir_bins(home_root: &Path, mounts: &[MountEntry]) -> Vec<TrashBin> {
    let home_dev = dev_of_existing(home_root);
    let mut out: Vec<TrashBin> = Vec::new();
    for m in mounts.iter().filter(|m| is_local_trash_fstype(&m.fstype)) {
        if fs::metadata(&m.mount_point).map(|x| x.dev()).ok() == home_dev {
            continue;
        }
        let shared = m.mount_point.join(".Trash");
        let cands = [shared.join(uid().to_string()), m.mount_point.join(format!(".Trash-{}", uid()))];
        for root in cands {
            if own_dir(&root) && root.join("files").is_dir() && !out.iter().any(|b| b.root == root) {
                out.push(TrashBin { root, topdir: Some(m.mount_point.clone()) });
            }
        }
    }
    out
}

pub fn percent_encode(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn local_stamp() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as libc::time_t;
    // SAFETY: `tm` is filled by localtime_r.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&now, &mut tm);
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// Move `src` into `bin`: claims a unique `.trashinfo` name atomically (`O_EXCL`), then one
/// `rename(2)`. Never copies: a rename that cannot happen undoes the claim and fails.
pub fn trash_into(src: &Path, bin: &TrashBin) -> io::Result<(PathBuf, PathBuf)> {
    let loc = resolved_location(src)?;
    let base = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
    let value = bin.info_path_value(&loc);
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(value.as_os_str().as_bytes()),
        local_stamp()
    );
    let (files, info) = (bin.files(), bin.info());
    for n in 0u32..10_000 {
        let name = if n == 0 { base.clone() } else { format!("{base}.{n}") };
        let dest = files.join(&name);
        if fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        let info_path = info.join(format!("{name}.trashinfo"));
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&info_path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = io::Write::write_all(&mut f, body.as_bytes()) {
            let _ = fs::remove_file(&info_path);
            return Err(e);
        }
        drop(f);
        return match rename(src, &dest) {
            Ok(()) => Ok((dest, info_path)),
            Err(e) => {
                let _ = fs::remove_file(&info_path);
                if is_cross_device(&e) {
                    Err(unsupported(NO_TRASH))
                } else {
                    Err(e)
                }
            }
        };
    }
    Err(io::Error::other("no free name in the Recycle Bin"))
}

#[cfg(test)]
#[path = "../tests/unit/src/fs_robust__tests.rs"]
mod tests;
