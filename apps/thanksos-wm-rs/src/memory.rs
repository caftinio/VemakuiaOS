//! Last normal geometry per window class, kept in `~/.config/thanksos/wm/window-memory.json`.

use crate::geom::{clamp_into, Extents, Rect, MAX_DIM};
use thanksos_common_rs::{config, paths};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Least recently used entries beyond this are dropped.
pub const MAX_ENTRIES: usize = 128;
const MAX_KEY: usize = 128;
/// A burst of moves and closes is written once, this long after its first change.
const SAVE_DELAY: Duration = Duration::from_millis(750);

pub fn path() -> PathBuf {
    paths::config_dir("wm").unwrap_or_else(|_| PathBuf::from("wm")).join("window-memory.json")
}

/// Normalised `WM_CLASS`, or `None` for windows without a usable one.
///
/// Undecorated windows get their own entry, so a borderless start-up screen never decides the size of
/// the main window that shares its class.
/// `role` (`WM_WINDOW_ROLE`) separates the kinds of window one program opens (a browser window
/// and its pop-ups), so they stop sharing one entry. A role that is new for every window (an id,
/// a time stamp) is left out: it would never be recalled.
pub fn key(instance: &str, class: &str, role: &str, decorated: bool) -> Option<String> {
    let norm = |s: &str| s.trim().chars().filter(|c| !c.is_control()).collect::<String>().to_lowercase();
    let (instance, class, role) = (norm(instance), norm(class), norm(role));
    let mut k = match (instance.as_str(), class.as_str()) {
        ("", "") => return None,
        ("", one) | (one, "") => one.to_string(),
        (i, c) if i == c => i.to_string(),
        (i, c) => format!("{i}.{c}"),
    };
    if !role.is_empty() && !volatile_role(&role) {
        k.push('@');
        k.push_str(&role);
    }
    if !decorated {
        k.push_str("#bare");
    }
    (k.len() <= MAX_KEY).then_some(k)
}

/// The keys to look up, best first: with the role, then without it (the program's other windows).
pub fn lookup_keys(instance: &str, class: &str, role: &str, decorated: bool) -> Vec<String> {
    let mut keys: Vec<String> = [role, ""]
        .iter()
        .filter_map(|r| key(instance, class, r, decorated))
        .collect();
    keys.dedup();
    keys
}

/// A role that differs for every window: a run of at least `MIN_DIGITS` digits (time stamps,
/// counters, process ids) or of at least `MIN_HEX` hex digits with a digit in it (UUIDs, ids).
pub fn volatile_role(role: &str) -> bool {
    const MIN_DIGITS: usize = 5;
    const MIN_HEX: usize = 8;
    let (mut digits, mut hex, mut hex_digit) = (0usize, 0usize, false);
    for c in role.chars() {
        digits = if c.is_ascii_digit() { digits + 1 } else { 0 };
        if c.is_ascii_hexdigit() {
            hex += 1;
            hex_digit |= c.is_ascii_digit();
        } else {
            (hex, hex_digit) = (0, false);
        }
        if digits >= MIN_DIGITS || (hex >= MIN_HEX && hex_digit) {
            return true;
        }
    }
    false
}

/// Smallest side (logical px) of a window whose geometry is remembered or recalled.
pub const MIN_LOGICAL_SIDE: i32 = 200;
/// Entries smaller than this (physical px, any scale) are dropped when the file is read.
const MIN_STORED_SIDE: i32 = 100;

/// Whether `r` is a main-window size worth remembering (both sides at least `min_side`).
pub fn big_enough(r: Rect, min_side: i32) -> bool {
    r.w >= min_side && r.h >= min_side
}

/// Stored geometry: frame origin with the client size, like `Client::float`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    rect: Rect,
    used: u64,
}

#[derive(Default)]
struct WriterState {
    pending: Option<(PathBuf, Map<String, Value>)>,
    shutdown: bool,
}

/// Single coalescing background writer so double `fsync(2)` never stalls the WM event loop.
struct BgWriter {
    shared: Arc<(Mutex<WriterState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for BgWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BgWriter")
            .field("running", &self.thread.is_some())
            .finish()
    }
}

impl BgWriter {
    fn spawn() -> Option<Self> {
        let shared = Arc::new((Mutex::new(WriterState::default()), Condvar::new()));
        let bg = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("thanksos-wm-memory".into())
            .spawn(move || {
                let (lock, cvar) = &*bg;
                loop {
                    let task = {
                        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        while guard.pending.is_none() && !guard.shutdown {
                            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
                        }
                        if let Some(item) = guard.pending.take() {
                            item
                        } else {
                            break;
                        }
                    };
                    if let Err(e) = config::atomic_write_json(&task.0, &task.1) {
                        crate::wm::debug(&format!("window memory: {e}"));
                    }
                }
            })
            .ok()?;
        Some(Self {
            shared,
            thread: Some(thread),
        })
    }

    fn submit(&self, path: PathBuf, file: Map<String, Value>) {
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.pending = Some((path, file));
        cvar.notify_one();
    }

    fn join(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutdown = true;
            cvar.notify_one();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for BgWriter {
    fn drop(&mut self) {
        self.join();
    }
}

#[derive(Debug, Default)]
pub struct Memory {
    path: PathBuf,
    entries: HashMap<String, Entry>,
    clock: u64,
    save_at: Option<Instant>,
    writer: Option<BgWriter>,
}

impl Memory {
    /// Read the file; anything malformed in it is skipped.
    pub fn load(path: PathBuf) -> Self {
        let mut m = Self { path, ..Self::default() };
        let raw = config::read(&m.path);
        for (k, v) in raw.get("windows").and_then(Value::as_object).into_iter().flatten() {
            // Splash screens and 1x1 helpers stored by older versions are dropped once.
            if let (Some(e), true) = (parse(v), !k.is_empty() && k.len() <= MAX_KEY) {
                if !big_enough(e.rect, MIN_STORED_SIDE) {
                    m.save_at.get_or_insert_with(Instant::now);
                    continue;
                }
                m.clock = m.clock.max(e.used);
                m.entries.insert(k.clone(), e);
            }
        }
        m.trim();
        m
    }

    pub fn get(&self, key: &str) -> Option<Rect> {
        self.entries.get(key).map(|e| e.rect)
    }

    /// The first of `keys` that is remembered.
    pub fn recall(&self, keys: &[String]) -> Option<Rect> {
        keys.iter().find_map(|k| self.get(k))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn remember(&mut self, key: &str, rect: Rect, now: Instant) {
        if !big_enough(rect, MIN_STORED_SIDE) || self.get(key) == Some(rect) {
            return;
        }
        self.clock = self.clock.saturating_add(1);
        self.entries.insert(key.to_string(), Entry { rect, used: self.clock });
        self.trim();
        self.save_at.get_or_insert(now + SAVE_DELAY);
    }

    fn trim(&mut self) {
        while self.entries.len() > MAX_ENTRIES {
            let oldest = self.entries.iter().min_by_key(|(k, e)| (e.used, (*k).clone())).map(|(k, _)| k.clone());
            let Some(k) = oldest else { return };
            self.entries.remove(&k);
        }
    }

    /// When [`Self::save_if_due`] wants to run.
    pub fn due(&self) -> Option<Instant> {
        self.save_at
    }

    pub fn save_if_due(&mut self, now: Instant) {
        if self.save_at.is_some_and(|t| t <= now) {
            self.flush();
        }
    }

    fn snapshot(&self) -> Map<String, Value> {
        let windows: Map<String, Value> = self
            .entries
            .iter()
            .map(|(k, e)| {
                let r = e.rect;
                (k.clone(), json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h, "used": e.used}))
            })
            .collect();
        Map::from_iter([("windows".to_string(), Value::Object(windows))])
    }

    fn submit_async(&mut self, file: Map<String, Value>) {
        if self.writer.is_none() {
            self.writer = BgWriter::spawn();
        }
        if let Some(ref writer) = self.writer {
            writer.submit(self.path.clone(), file);
        } else if let Err(e) = config::atomic_write_json(&self.path, &file) {
            crate::wm::debug(&format!("window memory: {e}"));
        }
    }

    /// Hand pending changes to the coalescing background writer (non-blocking on the WM loop).
    /// Under `#[cfg(test)]`, writes synchronously so unit tests observe immediate persistence.
    pub fn flush(&mut self) {
        if self.save_at.take().is_none() {
            return;
        }
        let file = self.snapshot();
        #[cfg(test)]
        {
            if let Some(mut w) = self.writer.take() {
                w.submit(self.path.clone(), file);
                w.join();
            } else if let Err(e) = config::atomic_write_json(&self.path, &file) {
                crate::wm::debug(&format!("window memory: {e}"));
            }
        }
        #[cfg(not(test))]
        {
            self.submit_async(file);
        }
    }

    /// Synchronously flush any pending or in-flight write and shut down the background writer.
    pub fn flush_sync(&mut self) {
        let pending = self.save_at.take().is_some();
        if let Some(mut writer) = self.writer.take() {
            if pending {
                writer.submit(self.path.clone(), self.snapshot());
            }
            writer.join();
        } else if pending {
            let file = self.snapshot();
            if let Err(e) = config::atomic_write_json(&self.path, &file) {
                crate::wm::debug(&format!("window memory: {e}"));
            }
        }
    }
}

fn parse(v: &Value) -> Option<Entry> {
    let int = |k: &str| v.get(k)?.as_i64()?.try_into().ok();
    let rect = Rect::new(int("x")?, int("y")?, int("w")?, int("h")?);
    let sane = |n: i32, lo: i32| (lo..=MAX_DIM).contains(&n);
    let ok = sane(rect.x, -MAX_DIM) && sane(rect.y, -MAX_DIM) && sane(rect.w, 1) && sane(rect.h, 1);
    // A hand-edited or corrupt counter must leave room for the clock to keep counting.
    let used = v.get("used").and_then(Value::as_u64).unwrap_or(0).min(u64::from(u32::MAX));
    ok.then_some(Entry { rect, used })
}

/// Make a remembered geometry fit `area`: the whole frame ends up inside, shrunk when it must be.
pub fn fit(saved: Rect, e: Extents, area: Rect) -> Rect {
    let (ow, oh) = e.outer_size(saved.w, saved.h);
    let o = clamp_into(Rect::new(saved.x, saved.y, ow.min(area.w), oh.min(area.h)), area);
    let (w, h) = e.inner_size(o.w, o.h);
    Rect::new(o.x, o.y, w, h)
}

#[cfg(test)]
#[path = "../tests/unit/src/memory__tests.rs"]
mod tests;
