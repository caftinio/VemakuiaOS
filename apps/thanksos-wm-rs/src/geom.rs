//! Pure geometry: rectangles, frame extents, struts, workareas, ICCCM gravity and size hints.
//!
//! Nothing here talks to the X server, so every rule is unit-tested directly.

use x11rb::protocol::xproto::Gravity;

/// Rectangle in physical root pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Area shared with `o` in pixels (0 when disjoint).
    pub fn overlap(self, o: Rect) -> i64 {
        let w = self.right().min(o.right()) - self.x.max(o.x);
        let h = self.bottom().min(o.bottom()) - self.y.max(o.y);
        if w <= 0 || h <= 0 {
            0
        } else {
            i64::from(w) * i64::from(h)
        }
    }
}

impl Rect {
    /// Smallest rectangle around both.
    pub fn union(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    /// Common part, `None` when there is none.
    pub fn intersect(self, o: Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let r = Rect::new(x, y, self.right().min(o.right()) - x, self.bottom().min(o.bottom()) - y);
        (r.w > 0 && r.h > 0).then_some(r)
    }
}

/// Frame decoration widths around a client window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Extents {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

impl Extents {
    pub const NONE: Self = Self { left: 0, right: 0, top: 0, bottom: 0 };

    /// Outer frame size for a client of `w` x `h`.
    pub fn outer_size(self, w: i32, h: i32) -> (i32, i32) {
        (w + self.left + self.right, h + self.top + self.bottom)
    }

    /// Client size inside an outer frame of `w` x `h` (never below 1x1).
    pub fn inner_size(self, w: i32, h: i32) -> (i32, i32) {
        ((w - self.left - self.right).max(1), (h - self.top - self.bottom).max(1))
    }
}

/// Outer frame origin for a client that asked to sit at `(x, y)` under `gravity` (ICCCM 4.1.2.3).
pub fn frame_origin(x: i32, y: i32, gravity: Gravity, e: Extents) -> (i32, i32) {
    let (dx, dy) = gravity_offset(gravity, e);
    (x - dx, y - dy)
}

/// Inverse of [`frame_origin`]: where an unframed client goes when the frame at `(x, y)` disappears.
pub fn client_origin_without_frame(x: i32, y: i32, gravity: Gravity, e: Extents) -> (i32, i32) {
    let (dx, dy) = gravity_offset(gravity, e);
    (x + dx, y + dy)
}

fn gravity_offset(gravity: Gravity, e: Extents) -> (i32, i32) {
    let (w, h) = (e.left + e.right, e.top + e.bottom);
    match gravity {
        Gravity::NORTH => (w / 2, 0),
        Gravity::NORTH_EAST => (w, 0),
        Gravity::WEST => (0, h / 2),
        Gravity::CENTER => (w / 2, h / 2),
        Gravity::EAST => (w, h / 2),
        Gravity::SOUTH_WEST => (0, h),
        Gravity::SOUTH => (w / 2, h),
        Gravity::SOUTH_EAST => (w, h),
        Gravity::STATIC => (e.left, e.top),
        _ => (0, 0), // NorthWest and unset
    }
}

/// One `_NET_WM_STRUT_PARTIAL` reservation in the 12-cardinal wire order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Strut(pub [i32; 12]);

impl Strut {
    /// Build from a property value: 12 cardinals (partial) or 4 (legacy, full-length edges).
    pub fn from_cardinals(v: &[u32], screen_w: i32, screen_h: i32) -> Option<Self> {
        // X coordinates fit in 16 bits; anything larger is a broken client and must not overflow below.
        let at = |i: usize| i32::try_from(v[i]).unwrap_or(MAX_DIM).min(MAX_DIM);
        let mut s = [0i32; 12];
        match v.len() {
            12.. => (0..12).for_each(|i| s[i] = at(i)),
            4..=11 => {
                (0..4).for_each(|i| s[i] = at(i));
                s[5] = screen_h - 1;
                s[7] = screen_h - 1;
                s[9] = screen_w - 1;
                s[11] = screen_w - 1;
            }
            _ => return None,
        }
        s[..4].iter().any(|&n| n > 0).then_some(Self(s))
    }

    /// Reserved strips as `(edge, rect)` with edge 0=left 1=right 2=top 3=bottom.
    fn strips(self, sw: i32, sh: i32) -> [(usize, Rect); 4] {
        let s = self.0;
        let span = |a: i32, b: i32| (b - a + 1).max(0);
        [
            (0, Rect::new(0, s[4], s[0], span(s[4], s[5]))),
            (1, Rect::new(sw - s[1], s[6], s[1], span(s[6], s[7]))),
            (2, Rect::new(s[8], 0, span(s[8], s[9]), s[2])),
            (3, Rect::new(s[10], sh - s[3], span(s[10], s[11]), s[3])),
        ]
    }
}

/// Shrink `area` by every strut strip that reaches into it.
///
/// Used per monitor for maximize, and with the whole screen for `_NET_WORKAREA`. A strut that
/// would leave less than a quarter of either dimension is ignored, so one broken dock can never
/// make windows vanish.
pub fn workarea(area: Rect, struts: &[Strut], screen_w: i32, screen_h: i32) -> Rect {
    let mut out = area;
    for s in struts {
        let mut next = out;
        for (edge, strip) in s.strips(screen_w, screen_h) {
            if strip.overlap(area) == 0 {
                continue;
            }
            match edge {
                0 => {
                    let x = next.x.max(strip.right());
                    next.w = next.right() - x;
                    next.x = x;
                }
                1 => next.w = next.right().min(strip.x) - next.x,
                2 => {
                    let y = next.y.max(strip.bottom());
                    next.h = next.bottom() - y;
                    next.y = y;
                }
                _ => next.h = next.bottom().min(strip.y) - next.y,
            }
        }
        if next.w >= area.w / 4 && next.h >= area.h / 4 {
            out = next;
        }
    }
    out
}

/// Index of the monitor that shares most area with `r` (nearest by centre when off-screen).
pub fn monitor_for(monitors: &[Rect], r: Rect) -> usize {
    let best = monitors
        .iter()
        .enumerate()
        .max_by_key(|(i, m)| (m.overlap(r), std::cmp::Reverse(*i)));
    if let Some((i, m)) = best {
        if m.overlap(r) > 0 {
            return i;
        }
    }
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    monitors
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| {
            let dx = i64::from(cx - cx.clamp(m.x, m.right()));
            let dy = i64::from(cy - cy.clamp(m.y, m.bottom()));
            dx * dx + dy * dy
        })
        .map_or(0, |(i, _)| i)
}

/// Move `r` so that it sits inside `area`; the top-left corner wins when it does not fit.
pub fn clamp_into(r: Rect, area: Rect) -> Rect {
    Rect {
        x: r.x.min(area.right() - r.w).max(area.x),
        y: r.y.min(area.bottom() - r.h).max(area.y),
        ..r
    }
}

/// `r` moved (never resized) so that [`monitor_for`] gives `m`: as it is when it already does,
/// else pulled into `area` (`m`'s workarea), else centred on `m`. Keeps a fullscreen, maximized or
/// snapped window on its output when its floating size changes.
pub fn pin_to_monitor(monitors: &[Rect], r: Rect, m: usize, area: Rect) -> Rect {
    let Some(&mon) = monitors.get(m) else { return r };
    if monitor_for(monitors, r) == m {
        return r;
    }
    let pulled = clamp_into(r, area);
    if monitor_for(monitors, pulled) == m {
        return pulled;
    }
    Rect { x: mon.x + (mon.w - r.w) / 2, y: mon.y + (mon.h - r.h) / 2, ..r }
}

/// Most spots [`cascade_slot`] tries before giving up.
pub const CASCADE_TRIES: usize = 64;

/// First free spot for a frame that wants to start at `first`: while another frame's top-left
/// (`taken`) lies within `near` px on both axes, step `step` px down-right. A step that would leave
/// `area` wraps back to its top edge, one column further right each time. `first` itself is returned
/// untouched when it is free, and when every spot tried is taken.
pub fn cascade_slot(first: Rect, area: Rect, step: i32, near: i32, taken: &[(i32, i32)]) -> Rect {
    let free = |r: Rect| !taken.iter().any(|&(x, y)| (x - r.x).abs() <= near && (y - r.y).abs() <= near);
    if free(first) {
        return first;
    }
    let step = step.max(1);
    let mut r = clamp_into(first, area);
    let mut wraps = 0;
    for _ in 0..CASCADE_TRIES {
        if free(r) {
            return r;
        }
        let next = Rect { x: r.x + step, y: r.y + step, ..r };
        r = if next.right() <= area.right() && next.bottom() <= area.bottom() {
            next
        } else {
            wraps += 1;
            clamp_into(Rect { x: area.x + wraps * step, y: area.y, ..r }, area)
        };
    }
    first
}

/// Centre a `w` x `h` box on `over`.
pub fn centred(w: i32, h: i32, over: Rect) -> Rect {
    Rect::new(over.x + (over.w - w) / 2, over.y + (over.h - h) / 2, w, h)
}

/// Super+Shift+Left/Right: the monitor `delta` places away from the one holding the centre of
/// `outer`, counted left to right (then top to bottom) and wrapping around. `(from, to)` as indexes
/// into `monitors`; `None` with fewer than two monitors.
pub fn monitor_step(monitors: &[Rect], outer: Rect, delta: i32) -> Option<(usize, usize)> {
    if monitors.len() < 2 {
        return None;
    }
    let mut order: Vec<usize> = (0..monitors.len()).collect();
    order.sort_by_key(|&i| (monitors[i].x, monitors[i].y));
    let (cx, cy) = (outer.x + outer.w / 2, outer.y + outer.h / 2);
    let from = monitors.iter().position(|m| m.contains(cx, cy)).unwrap_or_else(|| monitor_for(monitors, outer));
    let at = order.iter().position(|&i| i == from).unwrap_or(0) as i32;
    let to = order[(at + delta).rem_euclid(order.len() as i32) as usize];
    Some((from, to))
}

/// `r` moved from workarea `from` to workarea `to`, keeping its offset from the workarea corner and
/// its size; shrunk to fit and clamped inside `to` when the destination is smaller.
pub fn transfer_rect(r: Rect, from: Rect, to: Rect) -> Rect {
    let (w, h) = (r.w.min(to.w).max(1), r.h.min(to.h).max(1));
    clamp_into(Rect::new(r.x - from.x + to.x, r.y - from.y + to.y, w, h), to)
}

/// The subset of `WM_NORMAL_HINTS` the WM acts on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeHints {
    pub min: (i32, i32),
    pub max: (i32, i32),
    pub base: (i32, i32),
    pub inc: (i32, i32),
    /// `(min, max)` width/height ratio.
    pub aspect: Option<(f64, f64)>,
    pub gravity: Gravity,
    /// USPosition or PPosition was given.
    pub positioned: bool,
    /// USPosition / USSize: the user chose it (command line), so the WM must not.
    pub user_position: bool,
    pub user_size: bool,
}

/// Largest window dimension the X protocol can express for us.
pub const MAX_DIM: i32 = 32_000;

impl Default for SizeHints {
    fn default() -> Self {
        Self {
            min: (1, 1),
            max: (MAX_DIM, MAX_DIM),
            base: (0, 0),
            inc: (1, 1),
            aspect: None,
            gravity: Gravity::NORTH_WEST,
            positioned: false,
            user_position: false,
            user_size: false,
        }
    }
}

impl SizeHints {
    pub fn resizable(&self) -> bool {
        self.min.0 < self.max.0 || self.min.1 < self.max.1
    }

    /// Nearest allowed client size. `snap_increments` is off for maximized windows.
    pub fn constrain(&self, w: i32, h: i32, snap_increments: bool) -> (i32, i32) {
        let mut w = w.clamp(self.min.0, self.max.0.max(self.min.0));
        let mut h = h.clamp(self.min.1, self.max.1.max(self.min.1));
        if let Some((lo, hi)) = self.aspect {
            let (aw, ah) = (f64::from((w - self.base.0).max(1)), f64::from((h - self.base.1).max(1)));
            if aw / ah > hi {
                w = (ah * hi).round() as i32 + self.base.0;
            } else if aw / ah < lo {
                h = (aw / lo).round() as i32 + self.base.1;
            }
        }
        if snap_increments {
            let snap = |v: i32, base: i32, inc: i32, min: i32| {
                let s = v - (v - base).rem_euclid(inc);
                if s < min { s + inc } else { s }
            };
            w = snap(w, self.base.0, self.inc.0, self.min.0);
            h = snap(h, self.base.1, self.inc.1, self.min.1);
        }
        (w.clamp(1, MAX_DIM), h.clamp(1, MAX_DIM))
    }
}

/// Which edges an interactive resize drags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResizeEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ResizeEdges {
    pub const fn new(left: bool, right: bool, top: bool, bottom: bool) -> Self {
        Self { left, right, top, bottom }
    }

    /// Decode `_NET_WM_MOVERESIZE` directions 0 (top-left) clockwise to 7 (left).
    pub fn from_net_direction(dir: u32) -> Option<Self> {
        Some(match dir {
            0 => Self::new(true, false, true, false),
            1 => Self::new(false, false, true, false),
            2 => Self::new(false, true, true, false),
            3 => Self::new(false, true, false, false),
            4 => Self::new(false, true, false, true),
            5 => Self::new(false, false, false, true),
            6 => Self::new(true, false, false, true),
            7 => Self::new(true, false, false, false),
            _ => return None,
        })
    }

    /// New client geometry after dragging by `(dx, dy)`, keeping the opposite edges fixed.
    /// `start` holds the frame origin with the client size.
    pub fn apply(self, start: Rect, dx: i32, dy: i32, hints: &SizeHints, min: (i32, i32)) -> Rect {
        let want_w = start.w + if self.right { dx } else if self.left { -dx } else { 0 };
        let want_h = start.h + if self.bottom { dy } else if self.top { -dy } else { 0 };
        let (w, h) = hints.constrain(want_w.max(min.0), want_h.max(min.1), true);
        Rect {
            x: if self.left { start.x + start.w - w } else { start.x },
            y: if self.top { start.y + start.h - h } else { start.y },
            w,
            h,
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/geom__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/src/geom__hostile_struts.rs"]
mod hostile_struts;
