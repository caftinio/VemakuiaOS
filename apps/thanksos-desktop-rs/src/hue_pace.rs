//! Pacing of the ambient hue-shift wallpaper on an uncomposited X server.
//!
//! Every hue step changes every pixel of the screen. Sent as one `ShmPutImage`, a 3840 x 2160
//! frame (33 MB) holds the X server for ~17.5 ms; no other client is served meanwhile. With the
//! "fast" mode stepping every 333 ms, a window dragged slowly stood still for ~3 refreshes at
//! 160 Hz about three times a second and then jumped to catch up with the pointer. So:
//!
//! - no hue step starts (and no band of one goes out) while another window is being moved or
//!   resized: the step waits until the drag is over, a 2 degree shift later is not noticeable;
//! - a step goes to the server in horizontal bands of at most [`BAND_BYTES`], one band per
//!   [`BAND_GAP`], so the server is never held longer than a small part of a refresh. Bands of
//!   the same step differ by 2 degrees of hue for a few milliseconds, which is not visible.

use std::time::{Duration, Instant};

/// Most bytes of one band: about 2 ms of server time at the measured ~1.9 GB/s upload rate,
/// well inside one refresh at 160 Hz (6.25 ms).
pub const BAND_BYTES: usize = 4 << 20;

/// Time between two bands of one step, so other clients' requests are served in between.
pub const BAND_GAP: Duration = Duration::from_millis(4);

/// Rows per band for a `width` x `height` frame of 4 byte pixels.
pub fn band_rows(width: u32, height: u32) -> u32 {
    let row_bytes = (width as usize * 4).max(1);
    ((BAND_BYTES / row_bytes) as u32).clamp(1, height.max(1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bands {
    next_row: u32,
    rows: u32,
    height: u32,
    at: Instant,
}

/// When hue steps are painted and how the painted frame goes to the server.
#[derive(Debug, Clone)]
pub struct HuePacer {
    last_step: Instant,
    bands: Option<Bands>,
}

impl HuePacer {
    pub fn new(now: Instant) -> Self {
        Self { last_step: now, bands: None }
    }

    /// Whether a new step may be painted at `now`. `held`: a window is being dragged.
    pub fn step_due(&self, now: Instant, interval: Duration, held: bool) -> bool {
        !held && self.bands.is_none() && now.saturating_duration_since(self.last_step) >= interval
    }

    /// A step was painted into the backbuffer at `now`: upload it band by band from now on.
    pub fn begin(&mut self, now: Instant, width: u32, height: u32) {
        self.last_step = now;
        self.bands = (width > 0 && height > 0).then(|| Bands {
            next_row: 0,
            rows: band_rows(width, height),
            height,
            at: now,
        });
    }

    /// The next band `(y, rows)` to upload at `now`, if one is due and no drag holds it back.
    pub fn next_band(&mut self, now: Instant, held: bool) -> Option<(u32, u32)> {
        let b = self.bands.as_mut().filter(|b| !held && now >= b.at)?;
        let y = b.next_row;
        let rows = b.rows.min(b.height - y);
        b.next_row += rows;
        b.at = now + BAND_GAP;
        if b.next_row >= b.height {
            self.bands = None;
        }
        Some((y, rows))
    }

    /// The whole frame went to the server some other way: the bands still owed are not needed.
    pub fn frame_presented(&mut self) {
        self.bands = None;
    }

    /// Whether a painted step still has bands to upload.
    #[cfg(test)]
    pub fn uploading(&self) -> bool {
        self.bands.is_some()
    }

    /// When the main loop has to wake for the next band or step. `None` while a drag holds the
    /// hue back: the end of the drag wakes the loop.
    pub fn next_wake(&self, interval: Duration, held: bool) -> Option<Instant> {
        if held {
            return None;
        }
        Some(self.bands.map_or(self.last_step + interval, |b| b.at))
    }
}

/// Poll timeout in milliseconds (rounded up, at least 1) until `at`; `-1` without a deadline.
pub fn timeout_ms(at: Option<Instant>, now: Instant) -> i32 {
    at.map_or(-1, |t| {
        t.saturating_duration_since(now).as_micros().div_ceil(1000).clamp(1, 60_000) as i32
    })
}

#[cfg(test)]
#[path = "../tests/unit/src/hue_pace__tests.rs"]
mod tests;
