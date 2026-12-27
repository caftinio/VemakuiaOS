//! Lightweight pure-`libc` Linux `inotify` directory watcher for `poll(2)` loops.
//!
//! Watches one or more directories for specific file names (handling atomic
//! temp+rename writes via `IN_MOVED_TO | IN_CLOSE_WRITE | IN_CREATE | IN_DELETE`),
//! with zero threads and zero idle wakeups.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::PathBuf;

const WATCH_MASK: u32 = libc::IN_CLOSE_WRITE
    | libc::IN_MOVED_TO
    | libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

/// Watches a set of target file paths via their parent directories using Linux `inotify`.
pub struct FileWatcher {
    fd: OwnedFd,
    /// Watch descriptor -> (directory path, watched file names in that dir).
    watches: HashMap<i32, (PathBuf, Vec<String>)>,
    /// Original target paths for re-arming if a directory is recreated/moved.
    targets: Vec<PathBuf>,
}

impl FileWatcher {
    /// Create a new non-blocking `inotify` watcher for the given target file paths.
    pub fn new(paths: &[PathBuf]) -> io::Result<Self> {
        // SAFETY: `inotify_init1` with valid flags returns a new fd or -1.
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a valid newly created fd.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut watcher = Self {
            fd,
            watches: HashMap::new(),
            targets: paths.to_vec(),
        };
        watcher.arm_all();
        Ok(watcher)
    }

    pub fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// (Re-)register watches for every target's parent directory.
    ///
    /// Directories that are still in place keep their watch descriptor, so calling this again
    /// queues no events and loses none.
    pub fn arm_all(&mut self) {
        let mut by_dir: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for p in &self.targets {
            let Some(parent) = p.parent() else {
                continue;
            };
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            by_dir
                .entry(parent.to_path_buf())
                .or_default()
                .push(name.to_string());
        }

        let old = std::mem::take(&mut self.watches);
        for (dir, names) in by_dir {
            let _ = fs::create_dir_all(&dir);
            let Ok(c_dir) = CString::new(dir.as_os_str().as_bytes()) else {
                continue;
            };
            // SAFETY: `fd` is open and `c_dir` is a valid NUL-terminated path.
            let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c_dir.as_ptr(), WATCH_MASK) };
            if wd >= 0 {
                self.watches.insert(wd, (dir, names));
            }
        }

        // Only now drop the watches nothing uses any more. The kernel answers each removal with
        // `IN_IGNORED`, which `drain_changes` skips because the descriptor is unknown by then.
        for wd in old.into_keys().filter(|wd| !self.watches.contains_key(wd)) {
            // SAFETY: `fd` is open; a descriptor the kernel already dropped only yields `EINVAL`.
            unsafe {
                libc::inotify_rm_watch(self.fd.as_raw_fd(), wd);
            }
        }
    }

    /// Drain all queued `inotify` events and return the list of watched target paths
    /// that changed (or directory-level hits).
    pub fn drain_changes(&mut self) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        let mut need_rearm = false;
        let mut buf = [0u8; 8192];

        loop {
            // SAFETY: `fd` is valid and `buf` is valid writable memory.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            let total = n as usize;
            let mut offset = 0usize;
            let hdr_size = std::mem::size_of::<libc::inotify_event>();
            while offset + hdr_size <= total {
                // SAFETY: Reading aligned/unaligned `inotify_event` header from kernel buffer.
                let ev: libc::inotify_event =
                    unsafe { std::ptr::read_unaligned(buf.as_ptr().add(offset).cast()) };
                let name_len = ev.len as usize;
                let name_start = offset + hdr_size;
                let name_end = (name_start + name_len).min(total);
                offset = name_end;

                // Late events of a watch that was already replaced, above all the `IN_IGNORED` of
                // our own `inotify_rm_watch`: re-arming for those would never end.
                let Some((dir, names)) = self.watches.get(&ev.wd) else {
                    continue;
                };

                if ev.mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0 {
                    need_rearm = true;
                    for full in names.iter().map(|nm| dir.join(nm)) {
                        if !changed.contains(&full) {
                            changed.push(full);
                        }
                    }
                } else {
                    let raw_name = &buf[name_start..name_end];
                    let trimmed = raw_name
                        .split(|&b| b == 0)
                        .next()
                        .unwrap_or(&[]);
                    let ev_name = String::from_utf8_lossy(trimmed);
                    if names.iter().any(|wanted| wanted == ev_name.as_ref()) {
                        let full = dir.join(ev_name.as_ref());
                        if !changed.contains(&full) {
                            changed.push(full);
                        }
                    }
                }
            }
        }

        if need_rearm {
            self.arm_all();
        }
        changed
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/inotify__tests.rs"]
mod tests;
