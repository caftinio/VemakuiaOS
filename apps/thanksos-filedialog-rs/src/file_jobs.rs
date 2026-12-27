//! Background file operations (paste, Recycle Bin) for the Open / Save dialog.
//!
//! The dialog thread never copies file data itself: it hands the work to a thread and gets woken
//! through a [`JobWaker`] when the folder needs a refresh. Jobs outlive the dialog window, so the
//! process must call [`wait_for_all`] before it exits: a copy must never be cut off half-way.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

use crate::fs_data::copy_recursive;
use crate::wake::Wake;

static RUNNING: AtomicUsize = AtomicUsize::new(0);
/// One job at a time: two pastes must not race for the same free `name (2)`.
static QUEUE: Mutex<()> = Mutex::new(());

struct RunningGuard;

impl Drop for RunningGuard {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Number of unfinished background jobs in this process.
pub fn running() -> usize {
    RUNNING.load(Ordering::SeqCst)
}

/// Block until every background job is finished (call after the window is gone).
pub fn wait_for_all() {
    while running() > 0 {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Per-dialog completion channel.
pub struct JobWaker {
    tx: Sender<()>,
    rx: Receiver<()>,
    wake: Wake,
}

impl JobWaker {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            wake: Wake::new(),
        }
    }

    /// Readable when a job finished; the dialog loop polls it instead of a timer.
    pub fn wake(&self) -> &Wake {
        &self.wake
    }

    /// Run `work` on a background thread, then wake the dialog for a refresh.
    pub fn spawn(&self, work: impl FnOnce() + Send + 'static) {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        let guard = RunningGuard;
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let _guard = guard;
            let _turn = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            work();
            let _ = tx.send(());
            wake.notify();
        });
    }

    /// True when at least one job finished since the last call.
    pub fn take_finished(&self) -> bool {
        self.wake.drain();
        self.rx.try_iter().count() > 0
    }
}

fn free_name(dest_dir: &Path, base: &str) -> PathBuf {
    let mut dst = dest_dir.join(base);
    let mut n = 2usize;
    while dst.symlink_metadata().is_ok() {
        dst = dest_dir.join(format!("{base} ({n})"));
        n += 1;
    }
    dst
}

/// A folder copied into itself would recurse until the disk is full.
fn is_inside_itself(src: &Path, dest_dir: &Path) -> bool {
    match (fs::canonicalize(src), fs::canonicalize(dest_dir)) {
        (Ok(s), Ok(d)) => s.is_dir() && d.starts_with(&s),
        _ => false,
    }
}

/// Copy (or move, when `cut`) `sources` into `dest_dir`, never overwriting anything.
pub fn paste_into(sources: &[PathBuf], dest_dir: &Path, cut: bool) {
    for src in sources {
        let Some(base) = src.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_inside_itself(src, dest_dir) {
            continue;
        }
        let dst = free_name(dest_dir, base);
        if !cut {
            let _ = copy_recursive(src, &dst);
        } else if fs::rename(src, &dst).is_err() && copy_recursive(src, &dst).is_ok() {
            // Use `symlink_metadata` so a symlink pointing at a directory removes ONLY the link,
            // never calling `remove_dir_all` on the symlink target.
            if fs::symlink_metadata(src).is_ok_and(|m| m.file_type().is_dir()) {
                let _ = fs::remove_dir_all(src);
            } else {
                let _ = fs::remove_file(src);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/file_jobs__tests.rs"]
mod tests;
