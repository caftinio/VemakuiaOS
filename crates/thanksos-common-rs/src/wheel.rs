//! Mouse wheel burst coalescer for discrete step controls (zoom, tabs, spinboxes).
//!
//! Desktop scroll multipliers often inject 3 rapid X11 `Button4`/`Button5`/`Button6`/`Button7`
//! events per physical mouse wheel notch. [`WheelCoalescer`] collapses same-direction bursts
//! within [`WHEEL_BURST_MS`] (`45 ms`, checked against both monotonic [`Instant`] and the X11
//! server timestamp) into **exactly one** clean step while accepting direction reversals
//! immediately with zero lag.

use std::time::{Duration, Instant};

/// Default burst coalescing window in milliseconds (one physical wheel notch).
pub const WHEEL_BURST_MS: u64 = 45;

/// Coalesces rapid same-direction X11 wheel bursts into one clean step per physical notch.
#[derive(Debug, Clone)]
pub struct WheelCoalescer {
    window_ms: u64,
    last_applied: Option<Instant>,
    last_x11_time: Option<u32>,
    last_dir: i32,
}

impl Default for WheelCoalescer {
    fn default() -> Self {
        Self::new()
    }
}

impl WheelCoalescer {
    /// Create a coalescer with the default [`WHEEL_BURST_MS`] (`45 ms`) window.
    pub fn new() -> Self {
        Self {
            window_ms: WHEEL_BURST_MS,
            last_applied: None,
            last_x11_time: None,
            last_dir: 0,
        }
    }

    /// Create a coalescer with a custom burst window in milliseconds.
    pub fn with_window_ms(window_ms: u64) -> Self {
        Self {
            window_ms,
            last_applied: None,
            last_x11_time: None,
            last_dir: 0,
        }
    }

    /// Convert an X11 scroll button detail (`4` = up, `5` = down, `6` = left, `7` = right)
    /// into a normalized direction (`+1` or `-1`).
    pub fn dir_from_button(detail: u8) -> Option<i32> {
        match detail {
            4 | 7 => Some(1),
            5 | 6 => Some(-1),
            _ => None,
        }
    }

    /// Decide whether a wheel event in direction `dir` (`> 0` or `< 0`) with X11 timestamp
    /// `x11_time` (pass `0` if unavailable) should trigger a step.
    ///
    /// - Same-direction bursts within `45 ms` (monotonic clock OR X11 server timestamp) are
    ///   dropped so 3x scroll drivers yield exactly 1 step per notch.
    /// - Direction reversals (`dir.signum() != last_dir`) are accepted immediately with zero lag.
    pub fn accept(&mut self, dir: i32, x11_time: u32) -> bool {
        self.accept_at(Instant::now(), dir, x11_time)
    }

    /// Deterministic variant of [`Self::accept`] taking an explicit monotonic `now` timestamp.
    pub fn accept_at(&mut self, now: Instant, dir: i32, x11_time: u32) -> bool {
        let norm_dir = match dir.cmp(&0) {
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => return false,
        };

        if self.last_dir == norm_dir {
            if let Some(prev) = self.last_applied {
                if now.saturating_duration_since(prev) < Duration::from_millis(self.window_ms) {
                    return false;
                }
            }
            if x11_time != 0 {
                if let Some(prev_xt) = self.last_x11_time {
                    if prev_xt != 0 && x11_time.wrapping_sub(prev_xt) < self.window_ms as u32 {
                        return false;
                    }
                }
            }
        }

        self.last_applied = Some(now);
        self.last_x11_time = if x11_time != 0 { Some(x11_time) } else { None };
        self.last_dir = norm_dir;
        true
    }

    /// Clear all coalescing state (next non-zero wheel event will always be accepted).
    pub fn reset(&mut self) {
        self.last_applied = None;
        self.last_x11_time = None;
        self.last_dir = 0;
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/wheel__tests.rs"]
mod tests;
