//! "Lock Default Apps": the snapshot `thanksos-sessiond` puts back when an installer overwrites
//! `mimeapps.list`.
//!
//! `~/.config/thanksos/settings/default-apps-lock.json`:
//! `{"enabled": true, "notify": true, "associations": {"text/html": "browser.desktop", …}}`

use std::fs;
use std::path::{Path, PathBuf};

use thanksos_common_rs::config;
use thanksos_common_rs::paths::{self, XdgKind};
use serde_json::{json, Map, Value};

use crate::{backends, sys_backends};

/// Types without a row on the page that belong to "browser" and "email" all the same.
const MORE_TYPES: [&str; 2] = ["x-scheme-handler/mailto", "application/xhtml+xml"];

pub fn lock_file() -> PathBuf {
    backends::app_cfg_path("settings", "default-apps-lock.json")
}

fn mimeapps_file() -> PathBuf {
    paths::xdg_base(XdgKind::Config).join("mimeapps.list")
}

pub fn is_locked() -> bool {
    locked_at(&lock_file())
}

fn locked_at(file: &Path) -> bool {
    config::read(file).get("enabled").and_then(Value::as_bool).unwrap_or(false)
}

/// `[Default Applications]` of a `mimeapps.list`.
fn chosen_defaults(text: &str) -> Map<String, Value> {
    let mut inside = false;
    let mut out = Map::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Default Applications]";
        } else if let Some((mime, app)) = line.split_once('=').filter(|_| inside && !line.starts_with('#')) {
            let app = app.trim().trim_end_matches(';');
            if !app.is_empty() {
                out.insert(mime.trim().to_string(), json!(app));
            }
        }
    }
    out
}

/// Everything chosen in `mimeapps.list`, and what opens the page's types when nothing was chosen: a new
/// program could take those without touching the file.
fn snapshot(mimeapps: &str, effective: &dyn Fn(&str) -> Option<String>) -> Map<String, Value> {
    let mut out = chosen_defaults(mimeapps);
    let rows = sys_backends::DEFAULT_APP_CATEGORIES.iter().flat_map(|c| c.mimes);
    for mime in rows.chain(&MORE_TYPES) {
        if !out.contains_key(*mime) {
            if let Some(app) = effective(mime).filter(|a| !a.is_empty()) {
                out.insert((*mime).to_string(), json!(app));
            }
        }
    }
    out
}

/// Turn the lock on (with a fresh snapshot) or off.
pub fn set_locked(on: bool) -> Result<String, String> {
    if backends::is_sandboxed() {
        return Ok(format!("Dry-run: would set the default apps lock to {on}"));
    }
    let gio = |mime: &str| {
        let (rc, out, _) = sys_backends::run_capture("gio", &["mime", mime])?;
        (rc == 0).then(|| sys_backends::parse_gio_mime_output(&out).0)
    };
    let n = set_locked_at(&lock_file(), &mimeapps_file(), on, &gio)?;
    Ok(if on { format!("Default apps locked ({n} file types).") } else { "Default apps unlocked.".into() })
}

fn set_locked_at(
    lock: &Path,
    mimeapps: &Path,
    on: bool,
    effective: &dyn Fn(&str) -> Option<String>,
) -> Result<usize, String> {
    let mut ch = Map::new();
    ch.insert("enabled".into(), json!(on));
    let mut n = 0;
    if on {
        let text = match fs::read_to_string(mimeapps) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{}: {e}", mimeapps.display())),
        };
        let all = snapshot(&text, effective);
        n = all.len();
        ch.insert("associations".into(), Value::Object(all));
        if !config::read(lock).contains_key("notify") {
            ch.insert("notify".into(), json!(true));
        }
    }
    config::merge_write(lock, &ch, &[], true).map(|_| n)
}

/// Run `change` (which makes `app` the default for `mimes`) with the lock already expecting it. The other
/// order would let `thanksos-sessiond` undo the user's own choice. A failed change leaves the lock as it was.
pub fn with_choice<T>(app: &str, mimes: &[&str], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    with_choice_at(&lock_file(), app, mimes, change)
}

fn with_choice_at<T>(
    lock: &Path,
    app: &str,
    mimes: &[&str],
    change: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if !locked_at(lock) {
        return change();
    }
    let before = config::read(lock).get("associations").and_then(Value::as_object).cloned().unwrap_or_default();
    // Not through dotted keys: type names contain dots.
    let write = |all: Map<String, Value>| {
        let ch = Map::from_iter([("associations".to_string(), Value::Object(all))]);
        config::merge_write(lock, &ch, &[], false).map(|_| ())
    };
    let mut after = before.clone();
    for m in mimes {
        after.insert((*m).to_string(), json!(app));
    }
    write(after)?;
    let done = change();
    if done.is_err() {
        write(before)?;
    }
    done
}

#[cfg(test)]
#[path = "../tests/unit/src/default_lock__tests.rs"]
mod tests;
