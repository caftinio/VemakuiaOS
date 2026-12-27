//! Shared input-timing math: polling-rate tiers, interval classes, the live
//! [`PollingTracker`], USB `bInterval` → configured rate, and the sustained-motion
//! [`MissingCounter`] that turns report gaps into an exact missing-report count.
//!
//! Every function here is pure (timestamps in nanoseconds on any monotonic clock), so the
//! Settings tester (XI2 receipt times) and `thanksos-latency-probe` (kernel evdev µs stamps) share
//! one implementation.

use std::collections::VecDeque;

/// Standard USB mouse report rates the tier detector snaps to (125 Hz up to 16 kHz, incl. 10 kHz).
pub const POLL_TIERS: [u32; 9] = [125, 250, 500, 1000, 2000, 4000, 8000, 10000, 16000];
/// Nearest tier of a measured rate on a log scale; `None` below 90 Hz.
pub fn detect_tier(hz: f64) -> Option<u32> {
    if !hz.is_finite() || hz < 90.0 {
        return None;
    }
    POLL_TIERS.iter().copied().min_by(|a, b| {
        let da = (hz / f64::from(*a)).ln().abs();
        let db = (hz / f64::from(*b)).ln().abs();
        da.total_cmp(&db)
    })
}
/// Intervals kept for the average / P99 / sparkline.
pub const INTERVAL_RING: usize = 512;
/// Rolling window used for the live rate.
pub const RATE_WINDOW_NS: u64 = 250_000_000;
/// After this long without a packet the live rate reads 0 Hz.
pub const IDLE_NS: u64 = 400_000_000;
/// The live rate starts fading this long after the last packet.
pub const FADE_START_NS: u64 = 100_000_000;
/// Gaps longer than this are the user pausing, not a dropped report.
pub const PAUSE_NS: u64 = 100_000_000;
/// The peak only counts rate spans with this many packets ...
pub const PEAK_MIN_PACKETS: usize = 16;
/// ... spread over at least this long (a burst delivered at once must not fake 8000 Hz).
pub const PEAK_MIN_SPAN_NS: u64 = 50_000_000;

/// How one interval compares with the detected tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalClass {
    /// Within 1.5x of the target interval.
    Tight,
    /// Early or late, but not a whole missed report.
    Jitter,
    /// Longer than 2.5x the target: at least one report went missing.
    Drop,
}

/// Classify an interval against the target interval of the detected tier.
pub fn classify_interval(interval_ns: u64, target_ns: u64) -> IntervalClass {
    if target_ns == 0 {
        return IntervalClass::Tight;
    }
    let r = interval_ns as f64 / target_ns as f64;
    if r > 2.5 {
        IntervalClass::Drop
    } else if !(0.5..=1.5).contains(&r) {
        IntervalClass::Jitter
    } else {
        IntervalClass::Tight
    }
}

/// Live polling-rate statistics from packet timestamps (nanoseconds on any monotonic clock).
#[derive(Debug, Clone)]
pub struct PollingTracker {
    ring: Vec<u64>,
    head: usize,
    len: usize,
    window: VecDeque<u64>,
    last: Option<u64>,
    peak_hz: f64,
    packets: u64,
}

impl Default for PollingTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PollingTracker {
    pub fn new() -> Self {
        Self {
            ring: vec![0; INTERVAL_RING],
            head: 0,
            len: 0,
            window: VecDeque::with_capacity(2048),
            last: None,
            peak_hz: 0.0,
            packets: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Reports were lost in front of the next packet (a reader overflow, not the device): the
    /// interval across the hole is not recorded and the rate window starts again behind it.
    pub fn discontinuity(&mut self) {
        self.last = None;
        self.window.clear();
    }

    /// Record one packet received at `t_ns`.
    pub fn on_packet(&mut self, t_ns: u64) {
        let t = match self.last {
            Some(prev) if t_ns < prev => prev,
            _ => t_ns,
        };
        if let Some(prev) = self.last {
            let iv = t - prev;
            if iv <= PAUSE_NS {
                self.ring[self.head] = iv;
                self.head = (self.head + 1) % INTERVAL_RING;
                self.len = (self.len + 1).min(INTERVAL_RING);
            }
        }
        self.last = Some(t);
        self.packets += 1;
        self.window.push_back(t);
        let cutoff = t.saturating_sub(RATE_WINDOW_NS);
        while self.window.front().is_some_and(|&f| f < cutoff) {
            self.window.pop_front();
        }
        let n = self.window.len();
        if n >= PEAK_MIN_PACKETS {
            let span = t - self.window.front().copied().unwrap_or(t);
            if span >= PEAK_MIN_SPAN_NS {
                self.peak_hz = self.peak_hz.max(self.window_rate());
            }
        }
    }

    /// Packets after the window's first stamp over the span they cover: a batch delivered under
    /// one receipt stamp at the front of the window starts the span, it is not part of the rate.
    fn window_rate(&self) -> f64 {
        let (Some(&front), Some(&back)) = (self.window.front(), self.window.back()) else {
            return 0.0;
        };
        let span = back.saturating_sub(front);
        if span == 0 {
            return 0.0;
        }
        let at_front = self.window.iter().take_while(|&&t| t == front).count();
        (self.window.len() - at_front) as f64 * 1e9 / span as f64
    }

    /// Rate over the last 250 ms of packets, fading to 0 Hz between 100 ms and 400 ms idle.
    pub fn live_hz(&self, now_ns: u64) -> f64 {
        let Some(last) = self.last else {
            return 0.0;
        };
        let idle = now_ns.saturating_sub(last);
        if idle >= IDLE_NS {
            return 0.0;
        }
        let base = self.window_rate();
        if idle <= FADE_START_NS {
            base
        } else {
            base * (1.0 - (idle - FADE_START_NS) as f64 / (IDLE_NS - FADE_START_NS) as f64)
        }
    }

    pub fn peak_hz(&self) -> f64 {
        self.peak_hz
    }

    pub fn tier(&self) -> Option<u32> {
        detect_tier(self.peak_hz)
    }

    /// Target interval of the detected tier in nanoseconds.
    pub fn target_ns(&self) -> Option<u64> {
        self.tier().map(|t| 1_000_000_000 / t as u64)
    }

    pub fn packets(&self) -> u64 {
        self.packets
    }

    pub fn last_packet_ns(&self) -> Option<u64> {
        self.last
    }

    pub fn interval_count(&self) -> usize {
        self.len
    }

    /// The last `n` recorded intervals, oldest first.
    pub fn recent(&self, n: usize) -> Vec<u64> {
        let take = n.min(self.len);
        let mut out = Vec::with_capacity(take);
        for i in 0..take {
            let idx = (self.head + INTERVAL_RING - take + i) % INTERVAL_RING;
            out.push(self.ring[idx]);
        }
        out
    }

    /// Mean of the recorded intervals in milliseconds.
    pub fn avg_interval_ms(&self) -> Option<f64> {
        if self.len == 0 {
            return None;
        }
        let sum: u64 = self.recent(self.len).iter().sum();
        Some(sum as f64 / self.len as f64 / 1e6)
    }

    /// 99th percentile interval (the worst regular spike) in milliseconds; needs 20 intervals.
    pub fn p99_ms(&self) -> Option<f64> {
        if self.len < 20 {
            return None;
        }
        let mut v = self.recent(self.len);
        v.sort_unstable();
        let idx = ((v.len() as f64 * 0.99).ceil() as usize).clamp(1, v.len()) - 1;
        Some(v[idx] as f64 / 1e6)
    }
}

// ---------------------------------------------------------------------------
// XInput2 valuators
// ---------------------------------------------------------------------------

/// Axis 0 / 1 values of an XInput2 valuator list (`mask` bit i set = axis i present, values packed
/// in axis order).
pub fn raw_xy_from_mask(mask: &[u32], values: &[f64]) -> (f64, f64) {
    let mut out = (0.0, 0.0);
    let mut vi = 0usize;
    for (word_idx, word) in mask.iter().enumerate() {
        for bit in 0..32 {
            if word & (1 << bit) == 0 {
                continue;
            }
            let axis = word_idx * 32 + bit;
            let Some(&v) = values.get(vi) else {
                return out;
            };
            match axis {
                0 => out.0 = v,
                1 => out.1 = v,
                _ => return out,
            }
            vi += 1;
        }
    }
    out
}

/// An XInput2 `FP3232` fixed-point value.
pub fn fp3232(integral: i32, frac: u32) -> f64 {
    f64::from(integral) + f64::from(frac) / 4_294_967_296.0
}

// ---------------------------------------------------------------------------
// USB interrupt endpoint → configured report rate
// ---------------------------------------------------------------------------

/// Parse a sysfs `bInterval` (two hex digits, e.g. `0a`) or a plain decimal.
pub fn parse_b_interval(raw: &str) -> Option<u8> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    u8::from_str_radix(t, 16).ok().or_else(|| t.parse().ok())
}

/// Highest report rate an interrupt endpoint can reach.
///
/// * Low / Full-Speed (≤ 12 Mbps): the period is `bInterval` frames of 1 ms → `1000 / bInterval`.
/// * High-Speed and faster (≥ 480 Mbps): the period is `2^(bInterval-1)` micro-frames of 125 µs
///   → `8000 / 2^(bInterval-1)` (`1` = 8000 Hz, `2` = 4000 Hz, `4` = 1000 Hz).
pub fn poll_hz(speed_mbps: f64, b_interval: u8) -> u32 {
    if speed_mbps >= 480.0 {
        let exp = u32::from(b_interval.clamp(1, 16)) - 1;
        (8000u32 >> exp.min(13)).max(1)
    } else {
        1000 / u32::from(b_interval.max(1))
    }
}

// ---------------------------------------------------------------------------
// Missing reports during sustained motion
// ---------------------------------------------------------------------------

/// Motion window of the missing-report counter.
pub const MOTION_WINDOW_NS: u64 = 50_000_000;
/// Counts per report that make the motion "sustained".
pub const MOTION_MIN_COUNTS: f64 = 2.0;
/// A late report needs this many counts to be a drop mid-swipe; fewer is the hand stopping.
pub const MOVING_COUNTS: u32 = 2;

/// Share of expected reports that never came: `missing / (packets + missing)`.
pub fn missing_share(missing: u64, packets: u64) -> f64 {
    let total = packets.saturating_add(missing);
    if total == 0 {
        0.0
    } else {
        missing as f64 / total as f64
    }
}

/// Lost reports during sustained motion, counted per wakeup.
#[derive(Debug, Clone, Default)]
pub struct MissingCounter {
    window: VecDeque<(u64, u32)>,
    window_counts: u64,
    last: Option<u64>,
    lag: i64,
    refundable: u64,
    pub sustained_reports: u64,
    pub missing: u64,
    pub sustained_ns: u64,
}

impl MissingCounter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn motion_per_report(&self) -> f64 {
        if self.window.is_empty() {
            0.0
        } else {
            self.window_counts as f64 / self.window.len() as f64
        }
    }

    pub fn sustained(&self) -> bool {
        self.window.len() >= 2 && self.motion_per_report() >= MOTION_MIN_COUNTS
    }

    /// One report with its own timestamp: a wakeup of one.
    pub fn on_report(&mut self, t_ns: u64, dx: i32, dy: i32, target_ns: Option<u64>) -> u64 {
        self.on_batch(t_ns, &[(dx, dy)], target_ns)
    }

    /// One wakeup at `t_ns` that delivered `moves` (`(dx, dy)` each, oldest first).
    pub fn on_batch(&mut self, t_ns: u64, moves: &[(i32, i32)], target_ns: Option<u64>) -> u64 {
        if moves.is_empty() {
            return 0;
        }
        let t = self.last.map_or(t_ns, |p| t_ns.max(p));
        let k = moves.len() as u64;
        let moved: u64 = moves
            .iter()
            .map(|&(dx, dy)| u64::from(dx.unsigned_abs()) + u64::from(dy.unsigned_abs()))
            .sum();
        let mut found = 0;
        let mut stopping = false;
        let mut counted = false;
        if let (Some(prev), Some(target)) = (self.last, target_ns.filter(|&v| v > 0)) {
            let iv = t - prev;
            if iv < PAUSE_NS && self.sustained() {
                let tg = target as i64;
                let lag = self.lag + iv as i64 - (k as i64).saturating_mul(tg);
                if lag * 4 >= tg * 3 && moved < u64::from(MOVING_COUNTS) {
                    stopping = true;
                } else {
                    counted = true;
                    let mut lag = lag;
                    if lag < 0 && self.refundable > 0 {
                        let back = (((-lag) + tg / 4) / tg).min(self.refundable as i64);
                        self.missing -= back as u64;
                        lag += back * tg;
                    }
                    self.refundable = 0;
                    if lag * 4 >= tg * 3 {
                        found = ((lag + tg / 4) / tg) as u64;
                        lag -= found as i64 * tg;
                        self.missing += found;
                        self.refundable = found;
                    }
                    self.lag = lag.clamp(-tg, tg) / 2;
                    self.sustained_reports += k;
                    self.sustained_ns += iv;
                }
            }
        }
        if !counted {
            self.lag = 0;
            self.refundable = 0;
        }
        if stopping || self.last.is_some_and(|p| t - p >= PAUSE_NS) {
            self.window.clear();
            self.window_counts = 0;
        }
        for &(dx, dy) in moves {
            let m = dx.unsigned_abs().saturating_add(dy.unsigned_abs());
            self.window.push_back((t, m));
            self.window_counts += u64::from(m);
        }
        let cutoff = t.saturating_sub(MOTION_WINDOW_NS);
        while let Some(&(ft, m)) = self.window.front() {
            if ft >= cutoff {
                break;
            }
            self.window.pop_front();
            self.window_counts -= u64::from(m);
        }
        self.last = Some(t);
        found
    }

    pub fn drop_rate(&self) -> f64 {
        missing_share(self.missing, self.sustained_reports)
    }

    pub fn discontinuity(&mut self) {
        self.last = None;
        self.window.clear();
        self.window_counts = 0;
        self.lag = 0;
        self.refundable = 0;
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/input_timing__tests.rs"]
mod tests;
