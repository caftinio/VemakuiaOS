//! Process-wide environment isolation guards for HiDPI scale tests.
//!
//! Always compiled (not `#[cfg(test)]`) so downstream workspace crates can import
//! `thanksos_common_rs::ScaleTestGuard` directly in unit and integration tests without
//! duplicating locks or leaking `GPUI_X11_SCALE_FACTOR` / `THANKSOS_SCALE_FACTOR`
//! across parallel test threads.

use std::env;
use std::ffi::{OsStr, OsString};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

/// Scale-related environment variables cleared by [`ScaleTestGuard::new`].
pub const SCALE_ENV_VARS: &[&str] = &[
    "GPUI_X11_SCALE_FACTOR",
    "THANKSOS_SCALE_FACTOR",
    "THANKSOS_SCALE",
    "GDK_SCALE",
    "GDK_DPI_SCALE",
    "QT_SCALE_FACTOR",
    "QT_SCREEN_SCALE_FACTORS",
    "QT_AUTO_SCREEN_SCALE_FACTOR",
    "QT_ENABLE_HIGHDPI_SCALING",
];

/// Scale-related environment variables stripped from subprocess [`Command`]s by [`clear_scale_env`].
pub const SUBPROCESS_SCALE_ENV_VARS: &[&str] = &[
    "GPUI_X11_SCALE_FACTOR",
    "THANKSOS_SCALE_FACTOR",
    "THANKSOS_SCALE",
    "GDK_SCALE",
    "GDK_DPI_SCALE",
    "QT_SCALE_FACTOR",
    "QT_AUTO_SCREEN_SCALE_FACTOR",
    "QT_SCREEN_SCALE_FACTORS",
    "XFT_DPI",
];

/// Strip ambient scale environment variables from a child [`Command`] so host
/// session exports (such as `GPUI_X11_SCALE_FACTOR=2`) cannot override test scales.
pub fn clear_scale_env(cmd: &mut Command) -> &mut Command {
    for &key in SUBPROCESS_SCALE_ENV_VARS {
        cmd.env_remove(key);
    }
    cmd
}

/// Clear ambient scale variables on `cmd` and set `THANKSOS_SCALE_FACTOR=scale`.
pub fn command_with_scale<'a>(cmd: &'a mut Command, scale: &str) -> &'a mut Command {
    clear_scale_env(cmd).env("THANKSOS_SCALE_FACTOR", scale)
}

static SCALE_ENV_LOCK: Mutex<()> = Mutex::new(());

/// RAII guard that serializes HiDPI scale environment mutations across parallel test
/// threads, clears ambient scale variables, applies optional overrides, and restores
/// exact prior values on [`Drop`] (including when a test unwinds on panic).
#[must_use = "ScaleTestGuard restores environment variables immediately when dropped"]
pub struct ScaleTestGuard {
    saved: Vec<(OsString, Option<OsString>)>,
    _lock: MutexGuard<'static, ()>,
}

impl ScaleTestGuard {
    /// Acquire the global scale-env lock, snapshot all [`SCALE_ENV_VARS`], and remove
    /// them from the process environment until this guard is dropped.
    pub fn new() -> Self {
        let lock = SCALE_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut saved = Vec::with_capacity(SCALE_ENV_VARS.len());
        for &key in SCALE_ENV_VARS {
            saved.push((OsString::from(key), env::var_os(key)));
            env::remove_var(key);
        }
        Self { saved, _lock: lock }
    }

    /// Snapshot `key` if not already saved, then set `key = val` for this guard's lifetime.
    pub fn set(&mut self, key: impl AsRef<OsStr>, val: impl AsRef<OsStr>) -> &mut Self {
        let key_ref = key.as_ref();
        self.snapshot_key(key_ref);
        env::set_var(key_ref, val);
        self
    }

    /// Builder-style variant of [`Self::set`] for single-expression test setup.
    pub fn with(mut self, key: impl AsRef<OsStr>, val: impl AsRef<OsStr>) -> Self {
        self.set(key, val);
        self
    }

    /// Snapshot `key` if not already saved, then remove `key` for this guard's lifetime.
    pub fn remove(&mut self, key: impl AsRef<OsStr>) -> &mut Self {
        let key_ref = key.as_ref();
        self.snapshot_key(key_ref);
        env::remove_var(key_ref);
        self
    }

    fn snapshot_key(&mut self, key: &OsStr) {
        if !self.saved.iter().any(|(k, _)| k.as_os_str() == key) {
            self.saved.push((key.to_os_string(), env::var_os(key)));
        }
    }
}

impl Default for ScaleTestGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ScaleTestGuard {
    fn drop(&mut self) {
        for (key, prev) in self.saved.iter().rev() {
            match prev {
                Some(val) => env::set_var(key, val),
                None => env::remove_var(key),
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/test_env__tests.rs"]
mod tests;
