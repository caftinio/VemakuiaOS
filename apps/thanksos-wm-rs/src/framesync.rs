//! Frame synchronization with clients (`_NET_WM_SYNC_REQUEST_COUNTER`, `_NET_WM_FRAME_DRAWN`,
//! `_NET_WM_FRAME_TIMINGS`).
//!
//! `_NET_SUPPORTED` is one list for the whole display. Once it names `_NET_WM_FRAME_DRAWN`, a toolkit with
//! an extended counter stops drawing after *every* finished frame until the message arrives, in menus and
//! other unmanaged windows too. So every window with an extended counter is followed and answered here,
//! redirected or not. An answer is also the client's only brake, hence the pacing.

use crate::ewmh::Ewmh;
use crate::geom::Rect;
use thanksos_common_rs::display_hz::{self, CrtcRate};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
#[cfg(test)]
use x11rb::protocol::randr::{self, ModeFlag};
use x11rb::protocol::sync::{self, AlarmNotifyEvent, CreateAlarmAux, Int64, ALARMSTATE, TESTTYPE, VALUETYPE};
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Window};
use x11rb::rust_connection::RustConnection;

/// Pace of windows that draw straight to the screen: what toolkits use without frame messages.
const DIRECT: Duration = Duration::from_micros(16_667);
/// The answer is sent after this long even when the frame was never reported as shown.
const LATEST: Duration = Duration::from_millis(50);
/// Outputs slower than this (20 Hz) are paced like direct drawing: the 60 Hz brake is the better one.
const SLOWEST: Duration = Duration::from_millis(50);

pub fn join(v: Int64) -> i64 {
    (i64::from(v.hi) << 32) | i64::from(v.lo)
}

/// `CLOCK_MONOTONIC` in microseconds, the clock toolkits compare the timestamps with.
pub fn monotonic_us() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is a valid timespec to write to.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}

/// `_NET_WM_FRAME_DRAWN`: counter value and time, low half first.
pub fn drawn_data(value: i64, at_us: u64) -> [u32; 5] {
    [value as u32, (value >> 32) as u32, at_us as u32, (at_us >> 32) as u32, 0]
}

/// `_NET_WM_FRAME_TIMINGS`: counter value, presentation offset (0 = unknown), refresh interval in
/// microseconds (rounded, so 1024 Hz reads 977, not 976), frame delay (0 = none).
pub fn timings_data(value: i64, refresh: Duration) -> [u32; 5] {
    let us = (refresh.as_nanos() + 500) / 1000;
    [value as u32, (value >> 32) as u32, 0, us.min(u128::from(u32::MAX)) as u32, 0]
}

/// Refresh interval of a video mode; `None` for modes without real timings (or slower than 20 Hz).
#[cfg(test)]
fn mode_interval(m: &randr::ModeInfo) -> Option<Duration> {
    display_hz::mode_period_ns(m).map(Duration::from_nanos).filter(|&d| d <= SLOWEST)
}

/// A usable pacing period of an output: exact, any rate up to the sanity bound, at most [`SLOWEST`].
fn usable(period_ns: u64) -> Option<Duration> {
    display_hz::sane_period_ns(period_ns).then(|| Duration::from_nanos(period_ns)).filter(|&d| d <= SLOWEST)
}

/// Interval of the fastest active output; [`DIRECT`] without any usable one.
pub fn fastest_interval(crtcs: &[CrtcRate]) -> Duration {
    crtcs.iter().filter_map(|r| usable(r.period_ns)).min().unwrap_or(DIRECT)
}

/// Interval of the output that shows most of `r`, the fastest one when `r` is on none.
pub fn interval_for_rect(crtcs: &[CrtcRate], r: Rect) -> Duration {
    let (w, h) = (r.w.max(1) as u32, r.h.max(1) as u32);
    display_hz::period_for_rect(crtcs, r.x, r.y, w, h)
        .and_then(usable)
        .unwrap_or_else(|| fastest_interval(crtcs))
}

/// A finished frame whose client waits for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Owed {
    value: i64,
    at: Instant,
    /// Serial of the presentation that shows the frame; its completion brings the answer forward.
    shown_by: Option<u32>,
}

/// Decides when a finished frame is answered. Pure, so every rule is tested without a server.
#[derive(Debug, Default)]
struct Pace {
    owed: Option<Owed>,
    /// When the previous answer was due; counting from there keeps late wake-ups from adding up.
    last: Option<Instant>,
}

impl Pace {
    fn finished(&mut self, value: i64, interval: Duration, shown_by: Option<u32>, now: Instant) {
        let at = match shown_by {
            Some(_) => now + LATEST,
            None => self.last.map_or(now, |t| now.max(t + interval)),
        };
        self.owed = Some(Owed { value, at, shown_by });
    }

    fn shown(&mut self, serial: u32, now: Instant) {
        if let Some(o) = self.owed.as_mut() {
            if o.shown_by.is_some_and(|s| serial.wrapping_sub(s) as i32 >= 0) {
                (o.at, o.shown_by) = (now, None);
            }
        }
    }

    /// Counter value to answer now.
    fn take(&mut self, now: Instant) -> Option<i64> {
        let o = self.owed.take_if(|o| o.at <= now)?;
        self.last = Some(o.at);
        Some(o.value)
    }
}

#[derive(Debug)]
struct Watch {
    counter: u32,
    alarm: u32,
    /// The counter is the extended one: odd while the client paints.
    extended: bool,
    value: i64,
    pace: Pace,
    /// Pending `_NET_WM_SYNC_REQUEST` value awaiting client counter ack and when it was sent.
    pending_sync: Option<(i64, Instant)>,
    /// Highest `_NET_WM_SYNC_REQUEST` value issued so consecutive requests remain monotonic even
    /// after a timeout fallback.
    last_requested: Option<i64>,
    /// Where the window is shown (root coordinates), to pace it by its own output; `None` = unknown
    /// (the fastest output paces it).
    rect: Option<Rect>,
}

/// Whether counter `value` satisfies an in-flight `_NET_WM_SYNC_REQUEST` for `target`.
///
/// Extended counters must also land on an even ("finished painting") value.
pub fn sync_reached(value: i64, target: i64, extended: bool) -> bool {
    value >= target && (!extended || value & 1 == 0)
}

/// Next strictly increasing `_NET_WM_SYNC_REQUEST` value for a watched counter.
///
/// Extended counters also count normal frames (two steps each), so the request steps ahead by more
/// than the client can count on its own within the resize sync timeout at `refresh` (at least 240,
/// even), and stays above any previously requested value so a late ack of a timed-out request never
/// satisfies a newer one.
pub fn next_sync_value(current: i64, last_requested: Option<i64>, extended: bool, refresh: Duration) -> i64 {
    if extended {
        let timeout_ns = u128::from(crate::wm::RESIZE_SYNC_TIMEOUT_MS) * 1_000_000;
        let frames = timeout_ns.div_ceil(refresh.as_nanos().max(1)).min(i64::MAX as u128 / 4) as i64;
        let lead = frames.saturating_mul(2).saturating_add(2).max(240);
        let base = current.saturating_add(lead);
        let floor = last_requested.map_or(base, |prev| prev.saturating_add(2));
        base.max(floor) & !1
    } else {
        let base = current.saturating_add(1);
        let floor = last_requested.map_or(base, |prev| prev.saturating_add(1));
        base.max(floor)
    }
}

/// Every followed window. A watch lives as long as its counter, whoever the window's parent is.
pub struct FrameSync {
    available: bool,
    /// Interval of the fastest active output (the fallback for windows on no known output).
    refresh: Duration,
    /// Active outputs with their exact periods; read on RandR changes only, never per frame.
    crtcs: Vec<CrtcRate>,
    watches: HashMap<Window, Watch>,
}

impl FrameSync {
    pub fn probe(x: &Ewmh) -> Self {
        let mut fs = Self {
            available: sync::initialize(&x.conn, 3, 1).is_ok_and(|c| c.reply().is_ok()),
            refresh: DIRECT,
            crtcs: Vec::new(),
            watches: HashMap::new(),
        };
        fs.reload_outputs(x);
        fs
    }

    /// The active outputs changed (RandR): every pace follows the new periods.
    pub fn set_outputs(&mut self, crtcs: Vec<CrtcRate>) {
        self.refresh = fastest_interval(&crtcs);
        self.crtcs = crtcs;
    }

    /// Read the active outputs again (RandR round trips; call on RandR notifications only).
    pub fn reload_outputs(&mut self, x: &Ewmh) {
        self.set_outputs(display_hz::active_crtcs(&x.conn, x.root));
    }

    #[cfg(test)]
    pub fn set_refresh(&mut self, refresh: Duration) {
        self.refresh = refresh;
    }

    /// Interval of the fastest active output.
    pub fn refresh(&self) -> Duration {
        self.refresh
    }

    /// Interval of the output that shows most of `r` (root coordinates); the fastest output when
    /// `r` is on none. A pure lookup: no request, no allocation.
    pub fn period_for_rect(&self, r: Rect) -> Duration {
        if self.crtcs.len() <= 1 {
            return self.refresh;
        }
        interval_for_rect(&self.crtcs, r)
    }

    /// Interval a followed window is paced at.
    fn period_of(&self, w: &Watch) -> Duration {
        w.rect.map_or(self.refresh, |r| self.period_for_rect(r))
    }

    /// Note where a followed window is shown now (root coordinates). Cheap: one map lookup.
    pub fn place(&mut self, win: Window, r: Rect) {
        if let Some(w) = self.watches.get_mut(&win) {
            w.rect = Some(r);
        }
    }

    /// Whether `win` has a followed counter.
    pub fn watches(&self, win: Window) -> bool {
        self.watches.contains_key(&win)
    }

    /// Shortest interval among the answers that are owed right now; `None` = nothing owed.
    pub fn owed_period(&self) -> Option<Duration> {
        self.watches.values().filter(|w| w.pace.owed.is_some()).map(|w| self.period_of(w)).min()
    }

    /// Follow the frame counter of `win` through an alarm that fires on every increase.
    pub fn watch(&mut self, c: &RustConnection, win: Window, counters: &[u32], now: Instant) {
        let (counter, extended) = match *counters {
            [_, ext, ..] if ext != 0 => (ext, true),
            [basic, ..] if basic != 0 => (basic, false),
            _ => return self.forget(c, win),
        };
        if !self.available || self.watches.get(&win).is_some_and(|w| w.counter == counter) {
            return;
        }
        self.forget(c, win);
        let start = || -> Option<(i64, u32)> {
            let alarm = c.generate_id().ok()?;
            let one = Int64 { hi: 0, lo: 1 };
            let aux = CreateAlarmAux::new()
                .counter(counter)
                .value_type(VALUETYPE::RELATIVE)
                .value(one)
                .test_type(TESTTYPE::POSITIVE_COMPARISON)
                .delta(one)
                .events(1);
            sync::create_alarm(c, alarm, &aux).ok()?.check().ok()?;
            // Read after the alarm exists: no step can fall between the two.
            let now = sync::query_counter(c, counter).ok()?.reply().ok()?.counter_value;
            Some((join(now), alarm))
        };
        let Some((value, alarm)) = start() else { return };
        self.watches.insert(
            win,
            Watch {
                counter,
                alarm,
                extended,
                value,
                pace: Pace::default(),
                pending_sync: None,
                last_requested: None,
                rect: None,
            },
        );
        if value != 0 {
            // A frame finished before anybody listened may be waited for already.
            self.finished(win, value, false, None, now);
        }
    }

    pub fn forget(&mut self, c: &RustConnection, win: Window) {
        if let Some(w) = self.watches.remove(&win) {
            let _ = sync::destroy_alarm(c, w.alarm);
        }
    }

    /// `(extended, value)` of a followed counter.
    pub fn state(&self, win: Window) -> Option<(bool, i64)> {
        self.watches.get(&win).map(|w| (w.extended, w.value))
    }

    /// The window whose counter moved, and the new value.
    pub fn alarm(&mut self, c: &RustConnection, e: &AlarmNotifyEvent) -> Option<(Window, i64)> {
        let (&win, w) = self.watches.iter_mut().find(|(_, w)| w.alarm == e.alarm)?;
        if e.state != ALARMSTATE::ACTIVE {
            self.forget(c, win); // the client destroyed the counter
            return None;
        }
        w.value = join(e.counter_value);
        if w.pending_sync.is_some_and(|(target, _)| sync_reached(w.value, target, w.extended)) {
            w.pending_sync = None;
        }
        Some((win, w.value))
    }

    /// Return the next `_NET_WM_SYNC_REQUEST` `(value, extended)` for `win`, or `None` when `win`
    /// has no watched counter or an earlier request is still awaiting ack within `timeout`.
    pub fn resize_request(&mut self, win: Window, now: Instant, timeout: Duration) -> Option<(i64, bool)> {
        let period = self.watches.get(&win).map(|w| self.period_of(w))?;
        let w = self.watches.get_mut(&win)?;
        if w.pending_sync.is_some_and(|(_, since)| now.saturating_duration_since(since) < timeout) {
            return None;
        }
        let next = next_sync_value(w.value, w.last_requested, w.extended, period);
        w.last_requested = Some(next);
        w.pending_sync = Some((next, now));
        Some((next, w.extended))
    }

    /// Record a `_NET_WM_SYNC_REQUEST` value generated elsewhere (by `Redirect`'s clock) so this
    /// watch stays monotonic if redirection is later dropped.
    pub fn note_sync_request(&mut self, win: Window, value: i64, now: Instant) {
        if let Some(w) = self.watches.get_mut(&win) {
            w.last_requested = Some(w.last_requested.map_or(value, |prev| prev.max(value)));
            w.pending_sync = Some((value, now));
        }
    }

    /// The counter reached `value`. `shown_by` is the presentation that brings the frame to the screen.
    pub fn finished(&mut self, win: Window, value: i64, _redirected: bool, shown_by: Option<u32>, now: Instant) {
        let Some(interval) = self.watches.get(&win).map(|w| self.period_of(w)) else { return };
        if let Some(w) = self.watches.get_mut(&win).filter(|w| w.extended && value & 1 == 0) {
            w.pace.finished(value, interval, shown_by, now);
        }
    }

    pub fn shown(&mut self, win: Window, serial: u32, now: Instant) {
        if let Some(w) = self.watches.get_mut(&win) {
            w.pace.shown(serial, now);
        }
    }

    pub fn due(&self) -> Option<Instant> {
        self.watches.values().filter_map(|w| w.pace.owed).map(|o| o.at).min()
    }

    /// Send every answer that is due. The caller flushes.
    pub fn answer(&mut self, x: &Ewmh, now: Instant) {
        let (refresh, crtcs) = (self.refresh, &self.crtcs);
        for (&win, w) in &mut self.watches {
            if let Some(value) = w.pace.take(now) {
                let period = match w.rect {
                    Some(r) if crtcs.len() > 1 => interval_for_rect(crtcs, r),
                    _ => refresh,
                };
                send(x, win, value, period);
            }
        }
    }

    /// Nobody answers from here on: let every client go, whatever it waits for. Call this after the
    /// promise was withdrawn and the check window is gone, so that clients learn about that first.
    pub fn release_all(&mut self, x: &Ewmh) {
        let refresh = self.refresh;
        for (win, w) in self.watches.drain().filter(|(_, w)| w.extended) {
            send(x, win, w.value, refresh);
        }
    }
}

fn send(x: &Ewmh, win: Window, value: i64, refresh: Duration) {
    for (kind, data) in [
        (x.atoms._NET_WM_FRAME_DRAWN, drawn_data(value, monotonic_us())),
        (x.atoms._NET_WM_FRAME_TIMINGS, timings_data(value, refresh)),
    ] {
        let ev = ClientMessageEvent::new(32, win, kind, data);
        let _ = x.conn.send_event(false, win, EventMask::NO_EVENT, ev);
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/framesync__tests.rs"]
mod tests;
