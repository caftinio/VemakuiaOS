//! `io.github.thanksos.Memory1`: "Free RAM" in Task Manager.
//!
//! One fixed job and no arguments: write back dirty pages, drop the clean page cache and the
//! reclaimable slab objects (`drop_caches = 3`), then ask the kernel to compact free memory. It never
//! touches a process. The kernel refills the caches as files are read again, so this helps right
//! before something needs a large block of memory, not in general; the window says so.
//!
//! One reclaim runs at a time: a request while one is open (password prompt included) gets `Busy`
//! at once. A request within `COOLDOWN` after the last one finished is refused too, so a stuck
//! button cannot hammer the page cache. The game state is read first: while a game runs (the
//! scheduler's public state says `mode=esports` or lists game PIDs) clean caches are still
//! dropped, but there is no `sync` (a full write-back stalls the game's own disk reads) and no
//! compaction (page migration sends TLB shootdowns to the game's cores).

use super::{method, not_supported, Access, Info, Method, Prepared, Reply, Service};
use crate::error::{HelperError, Kind, Result};
use crate::Config;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zbus::message::Body;

const RECLAIM: &str = "io.github.thanksos.memory.reclaim";
const SERVICE_VERSION: &str = "1.0";
/// The shortest time between two reclaims.
pub const COOLDOWN: Duration = Duration::from_secs(10);

const MEMINFO: &str = "/proc/meminfo";
const DROP_CACHES: &str = "/proc/sys/vm/drop_caches";
const COMPACT_MEMORY: &str = "/proc/sys/vm/compact_memory";
/// The scheduler's world-readable state (`key=value` lines).
const SCHED_STATE: &str = "/run/thanksos-sched-pub/state";
/// What the answer says when compaction was left out for a game.
pub const SKIPPED_FOR_GAME: &str =
    "Caches were dropped; write-back and memory compaction were skipped because a game is running.";

const METHODS: &[Method] = &[
    method("GetInfo", &[], &[("info", "s")]),
    method("ReclaimMemory", &[], &[("result", "s")]),
];

pub static INFO: Info = Info {
    key: "memory",
    iface: "io.github.thanksos.Memory1",
    path: "/io/github/thanksos/Memory1",
    state_dir: "thanksos-memory",
    methods: METHODS,
    signals: &[],
    properties: &[],
};

/// `MemAvailable` in kB, the kernel's own estimate of memory that can be used without swapping.
pub fn mem_available_kb(meminfo: &str) -> Option<u64> {
    meminfo.lines().find_map(|l| {
        let rest = l.strip_prefix("MemAvailable:")?;
        let mut w = rest.split_whitespace();
        let n = w.next()?.parse().ok()?;
        matches!(w.next(), Some("kB") | None).then_some(n)
    })
}

/// True when the scheduler's state text says a game is running: `mode=esports`, a non-empty
/// `game_pids=` list, or (older schedulers without `game_pids`) `games=` above zero.
pub fn game_running(state: &str) -> bool {
    let mut esports = false;
    let mut pids = false;
    let mut games = 0u64;
    for line in state.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "mode" => esports = v == "esports",
            "games" => games = v.parse().unwrap_or(0),
            "game_pids" => pids = v.split(',').any(|p| p.trim().parse::<u32>().is_ok_and(|p| p > 0)),
            _ => {}
        }
    }
    esports || pids || games > 0
}

/// What one reclaim did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reclaimed {
    pub before_kb: u64,
    pub after_kb: u64,
    pub freed_kb: u64,
    pub compacted: bool,
    /// Compaction was left out because a game is running.
    pub compact_skipped: bool,
}

impl Reclaimed {
    fn json(&self) -> Value {
        let mut v = json!({
            "before_kb": self.before_kb, "after_kb": self.after_kb,
            "freed_kb": self.freed_kb, "compacted": self.compacted,
            "compact_skipped": self.compact_skipped,
        });
        if self.compact_skipped {
            v["status"] = json!(SKIPPED_FOR_GAME);
        }
        v
    }
}

/// Holds the one reclaim slot; gives it back when dropped, whatever happened.
struct Claim(Arc<Memory>);

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.in_flight.store(false, Ordering::Release);
    }
}

type SyncFn = Box<dyn Fn() + Send + Sync>;

pub struct Memory {
    cfg: Config,
    /// Writes dirty pages back first, so dropping the cache drops as much as it can.
    sync: SyncFn,
    cooldown: Duration,
    /// When the last reclaim finished.
    last: Mutex<Option<Instant>>,
    /// A reclaim is open (from before the password prompt until it finished).
    in_flight: AtomicBool,
    /// The missing or refused `compact_memory` is reported once per process, not on every click.
    compact_noted: AtomicBool,
}

impl Memory {
    pub fn new(cfg: Config) -> Self {
        // SAFETY: `sync` has no preconditions and cannot fail.
        Self::with_hooks(cfg, Box::new(|| unsafe { libc::sync() }), COOLDOWN)
    }

    /// The same service with a stand-in for `sync()` and its own cooldown (tests).
    pub fn with_hooks(cfg: Config, sync: SyncFn, cooldown: Duration) -> Self {
        Self {
            cfg,
            sync,
            cooldown,
            last: Mutex::new(None),
            in_flight: AtomicBool::new(false),
            compact_noted: AtomicBool::new(false),
        }
    }

    fn available(&self) -> Result<u64> {
        let path = self.cfg.path(MEMINFO);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| HelperError::failed(format!("{MEMINFO} cannot be read: {e}")))?;
        mem_available_kb(&text).ok_or_else(|| HelperError::failed(format!("{MEMINFO} has no MemAvailable line")))
    }

    /// Seconds still to wait, or `None` when a reclaim may run now.
    fn wait_left(&self, last: Option<Instant>) -> Option<u64> {
        let since = last?.elapsed();
        (since < self.cooldown).then(|| (self.cooldown - since).as_secs_f64().ceil().max(1.0) as u64)
    }

    /// The one reclaim slot, or `None` while another request holds it. Never waits.
    fn try_claim(self: &Arc<Self>) -> Option<Claim> {
        self.in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Claim(self.clone()))
    }

    /// Task Manager tells this apart from the cooldown `Busy` by the start of the message.
    fn running() -> HelperError {
        HelperError::new(Kind::Busy, "Memory is being freed right now. Nothing else was started.")
    }

    fn game_now(&self) -> bool {
        std::fs::read_to_string(self.cfg.path(SCHED_STATE)).is_ok_and(|s| game_running(&s))
    }

    fn too_soon(secs: u64) -> HelperError {
        HelperError::new(
            Kind::Busy,
            format!("Memory was freed a moment ago; try again in {secs} s. Nothing was changed."),
        )
    }

    /// An existing kernel file, written once: never created, never through a link.
    fn write_knob(path: &Path, value: &[u8]) -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)?;
        f.write_all(value)
    }

    fn last(&self) -> Option<Instant> {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs only while the caller holds the reclaim slot.
    fn reclaim(&self, caller_uid: u32) -> Result<Reclaimed> {
        if let Some(secs) = self.wait_left(self.last()) {
            return Err(Self::too_soon(secs));
        }
        let before_kb = self.available()?;
        // The page cache is touched from here on: a retry must wait, whatever happens next,
        // counted from the moment this one is over.
        let result = self.drop_and_compact(before_kb, caller_uid);
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        result
    }

    fn drop_and_compact(&self, before_kb: u64, caller_uid: u32) -> Result<Reclaimed> {
        // Decided before anything heavy runs: a game must not sit through the write-back.
        let compact_skipped = self.game_now();
        if !compact_skipped {
            (self.sync)();
        }
        Self::write_knob(&self.cfg.path(DROP_CACHES), b"3")
            .map_err(|e| HelperError::failed(format!("{DROP_CACHES} cannot be written: {e}")))?;
        let compacted = if compact_skipped {
            false
        } else {
            self.compact()
        };
        let after_kb = self.available()?;
        let done = Reclaimed {
            before_kb,
            after_kb,
            freed_kb: after_kb.saturating_sub(before_kb),
            compacted,
            compact_skipped,
        };
        eprintln!(
            "thanksos-helperd: memory: caches dropped for uid {caller_uid}: available {} -> {} kB (+{} kB){}",
            done.before_kb,
            done.after_kb,
            done.freed_kb,
            if compacted {
                ", compacted"
            } else if compact_skipped {
                ", no write-back, not compacted (a game is running)"
            } else {
                ""
            }
        );
        Ok(done)
    }

    /// Asks the kernel to compact free memory; `false` when it cannot.
    fn compact(&self) -> bool {
        match Self::write_knob(&self.cfg.path(COMPACT_MEMORY), b"1") {
            Ok(()) => true,
            Err(e) => {
                let tolerated = matches!(e.raw_os_error(), Some(libc::ENOENT | libc::EINVAL));
                if !tolerated {
                    eprintln!("thanksos-helperd: memory: {COMPACT_MEMORY} cannot be written: {e}");
                } else if !self.compact_noted.swap(true, Ordering::Relaxed) {
                    eprintln!("thanksos-helperd: memory: this kernel cannot compact memory on request ({e}); caches are still dropped");
                }
                false
            }
        }
    }
}

impl Service for Memory {
    fn info(&self) -> &'static Info {
        &INFO
    }

    /// Answers `Busy` instead of waiting for the reclaim that is open.
    fn locks_itself(&self) -> bool {
        true
    }

    fn prepare(self: Arc<Self>, method: &str, _body: &Body) -> Result<Prepared> {
        match method {
            "GetInfo" => Ok(Prepared::new(Access::Open, json!({}), move |_| {
                let available = self.available().ok();
                Ok(Reply::Text(
                    json!({
                        "version": SERVICE_VERSION, "available_kb": available,
                        "cooldown_secs": self.cooldown.as_secs(),
                    })
                    .to_string(),
                ))
            })),
            "ReclaimMemory" => {
                // Both refusals come before the password prompt. The slot is held from here until
                // the request ends: refused, failed or done (the claim lives in the job).
                let claim = self.try_claim().ok_or_else(Self::running)?;
                if let Some(secs) = self.wait_left(self.last()) {
                    return Err(Self::too_soon(secs));
                }
                Ok(Prepared::new(Access::Change(RECLAIM), json!({}), move |caller| {
                    let _claim = claim;
                    self.reclaim(caller.uid).map(|r| Reply::Text(r.json().to_string()))
                }))
            }
            _ => Err(not_supported(method)),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/src/services/memory__tests.rs"]
mod tests;
