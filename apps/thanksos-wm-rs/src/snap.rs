//! Snapping: zones, the keyboard state machine, the edge magnet and the drag preview outline.
//!
//! Everything but [`Preview`] is pure. A snapped window keeps its floating geometry in
//! `Client::float`; only [`crate::client::Client::snap`] says that it currently fills a zone.

use crate::geom::{Extents, Rect, ResizeEdges, SizeHints};
use crate::organize::TilePlacement;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, Rectangle,
    StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// Pointer distance from a monitor edge that counts as touching it, and reach of the corner zones.
const EDGE_LPX: f32 = 4.0;
const CORNER_LPX: f32 = 48.0;
const OUTLINE_LPX: f32 = 3.0;

/// Half or quarter of a workarea.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What a drag to the screen edge asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Maximize,
    Zone(Zone),
    /// Arbitrary multi-layout slot or Shift-drag power zone (including multi-zone spans).
    Tile(TilePlacement),
    /// Vertical stretch across the workarea height on top/bottom edge resize.
    VerticalStretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Placement of a window as far as the snap keys care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Floating,
    Maximized,
    Zone(Zone),
}

/// Result of a snap key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Minimize,
    /// Back to the floating geometry.
    Restore,
    Maximize,
    /// Fill `zone` on the monitor `shift` places to the right (negative: left).
    Zone { zone: Zone, shift: i32 },
}

impl Zone {
    pub const ALL: [Self; 6] =
        [Self::Left, Self::Right, Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    /// Stable number for `_THANKSOS_WM_RESTORE`.
    pub fn code(self) -> u32 {
        Self::ALL.iter().position(|&z| z == self).map_or(0, |i| i as u32 + 1)
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.get((code as usize).checked_sub(1)?).copied()
    }

    fn on_left(self) -> bool {
        matches!(self, Self::Left | Self::TopLeft | Self::BottomLeft)
    }

    /// `Some(true)` top quarter, `Some(false)` bottom quarter, `None` full height.
    fn top(self) -> Option<bool> {
        match self {
            Self::Left | Self::Right => None,
            Self::TopLeft | Self::TopRight => Some(true),
            Self::BottomLeft | Self::BottomRight => Some(false),
        }
    }

    fn make(left: bool, top: Option<bool>) -> Self {
        match (left, top) {
            (true, None) => Self::Left,
            (false, None) => Self::Right,
            (true, Some(true)) => Self::TopLeft,
            (false, Some(true)) => Self::TopRight,
            (true, Some(false)) => Self::BottomLeft,
            (false, Some(false)) => Self::BottomRight,
        }
    }

    /// The part of `area` this zone fills. Neighbouring zones meet without gap or overlap.
    pub fn rect(self, area: Rect) -> Rect {
        let (lw, th) = (area.w / 2, area.h / 2);
        let (x, w) = if self.on_left() { (area.x, lw) } else { (area.x + lw, area.w - lw) };
        let (y, h) = match self.top() {
            None => (area.y, area.h),
            Some(true) => (area.y, th),
            Some(false) => (area.y + th, area.h - th),
        };
        Rect::new(x, y, w, h)
    }

    /// Like [`Self::rect`], but never smaller than the client allows; the screen edge stays fixed.
    pub fn fit(self, area: Rect, hints: &SizeHints, e: Extents) -> Rect {
        let r = self.rect(area);
        let (min_w, min_h) = e.outer_size(hints.min.0, hints.min.1);
        let (w, h) = (r.w.max(min_w.min(area.w)), r.h.max(min_h.min(area.h)));
        Rect {
            x: if self.on_left() { r.x } else { r.right() - w },
            y: if self.top() == Some(false) { r.bottom() - h } else { r.y },
            w,
            h,
        }
    }
}

/// Snap key state machine.
pub fn step(at: Place, dir: Dir) -> Step {
    let here = |zone| Step::Zone { zone, shift: 0 };
    match (at, dir) {
        (Place::Floating | Place::Maximized, Dir::Left) => here(Zone::Left),
        (Place::Floating | Place::Maximized, Dir::Right) => here(Zone::Right),
        (Place::Floating, Dir::Up) => Step::Maximize,
        (Place::Floating, Dir::Down) => Step::Minimize,
        (Place::Maximized, Dir::Up) => Step::Nothing,
        (Place::Maximized, Dir::Down) => Step::Restore,
        (Place::Zone(z), Dir::Left | Dir::Right) => {
            let toward_left = dir == Dir::Left;
            if z.on_left() != toward_left {
                // Away from its own side: a half goes back to floating, a quarter crosses over.
                match z.top() {
                    None => Step::Restore,
                    quarter => here(Zone::make(toward_left, quarter)),
                }
            } else {
                // Against its own edge: on to the facing side of the neighbouring monitor.
                let shift = if toward_left { -1 } else { 1 };
                Step::Zone { zone: Zone::make(!toward_left, z.top()), shift }
            }
        }
        (Place::Zone(z), Dir::Up) => match z.top() {
            None => here(Zone::make(z.on_left(), Some(true))),
            Some(true) => Step::Maximize,
            Some(false) => here(Zone::make(z.on_left(), None)),
        },
        (Place::Zone(z), Dir::Down) => match z.top() {
            None => here(Zone::make(z.on_left(), Some(false))),
            Some(true) => here(Zone::make(z.on_left(), None)),
            Some(false) => Step::Minimize,
        },
    }
}

/// Zone for a window dragged with the pointer at `(x, y)` on `monitor`.
pub fn zone_at(x: i32, y: i32, monitor: Rect, scale: f32) -> Option<Target> {
    if !monitor.contains(x, y) {
        return None;
    }
    let px = |l: f32| ((l * scale).round() as i32).max(1);
    let (edge, corner) = (px(EDGE_LPX), px(CORNER_LPX));
    let within = |reach: i32| {
        [x - monitor.x < reach, monitor.right() - x <= reach, y - monitor.y < reach, monitor.bottom() - y <= reach]
    };
    let [l, r, t, b] = within(edge);
    let [cl, cr, ct, cb] = within(corner);
    let quarter = |left, top| Some(Target::Zone(Zone::make(left, Some(top))));
    match () {
        () if (l && ct) || (t && cl) => quarter(true, true),
        () if (r && ct) || (t && cr) => quarter(false, true),
        () if (l && cb) || (b && cl) => quarter(true, false),
        () if (r && cb) || (b && cr) => quarter(false, false),
        () if l => Some(Target::Zone(Zone::Left)),
        () if r => Some(Target::Zone(Zone::Right)),
        () if t => Some(Target::Maximize),
        () => None,
    }
}

/// Vertical stretch for a top-only or bottom-only resize pushed to the workarea border.
pub fn stretch_at(edges: ResizeEdges, y: i32, workarea: Rect, scale: f32) -> Option<Target> {
    if edges.left || edges.right || edges.top == edges.bottom {
        return None;
    }
    let edge = ((EDGE_LPX * scale).round() as i32).max(1);
    let hit_top = edges.top && y < workarea.y + edge;
    let hit_bottom = edges.bottom && y >= workarea.bottom() - edge;
    (hit_top || hit_bottom).then_some(Target::VerticalStretch)
}

/// Frame origin that puts a window of outer width `w` under the pointer, centred on it.
pub fn unsnap_origin(pointer_x: i32, top: i32, w: i32) -> (i32, i32) {
    (pointer_x - w / 2, top)
}

/// Soft glue between the sides of a moved window and the left and right workarea borders.
///
/// Within `reach` of a border the window sits flush with it. Pulled further, it catches up with the
/// pointer over another `reach` and then moves freely, so letting go never makes it jump. It only ever
/// looks at where the pointer wants the window: nothing is out of bounds, and a drag that crosses the
/// border between two motion events is not caught at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Magnet {
    /// Window x at the border that holds the window or is letting it go.
    held: Option<i32>,
}

impl Magnet {
    /// The x to use for the outer rectangle `raw` that the pointer asks for; `reach` in physical px.
    pub fn pull(&mut self, raw: Rect, workareas: &[Rect], reach: i32) -> i32 {
        let away = |x: i32| (raw.x - x).abs();
        // Own side to own side only, on monitors the window is level with.
        // Walked twice instead of collected: nothing is allocated on a motion tick.
        let flush = || {
            workareas
                .iter()
                .filter(move |wa| reach > 0 && raw.y < wa.bottom() && raw.bottom() > wa.y)
                .flat_map(|wa| [wa.x, wa.right() - raw.w])
        };
        if let Some(x) = flush().filter(|&x| away(x) <= reach).min_by_key(|&x| away(x)) {
            self.held = Some(x);
            return x;
        }
        self.held = self.held.filter(|&x| flush().any(|f| f == x) && away(x) < 2 * reach);
        self.held.map_or(raw.x, |x| x + (raw.x - x).signum() * 2 * (away(x) - reach))
    }
}

/// Outline of the zone a drag would fill: one click-through window cut to a sharp-cornered ring.
#[derive(Debug, Default)]
pub struct Preview {
    win: Option<Window>,
    shown: Option<Rect>,
}

impl Preview {
    pub fn show(&mut self, conn: &RustConnection, root: Window, r: Rect, scale: f32, colour: u32) {
        if self.shown == Some(r) {
            return;
        }
        if self.win.is_none() {
            let Ok(win) = conn.generate_id() else { return };
            let _ = conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT, win, root, 0, 0, 1, 1, 0,
                WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new().override_redirect(1),
            );
            let _ = shape::rectangles(conn, SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &[]);
            self.win = Some(win);
        }
        let Some(win) = self.win else { return };
        let t = ((OUTLINE_LPX * scale).round() as i32).max(1);
        let bar = |x: i32, y: i32, w: i32, h: i32| Rectangle {
            x: x as i16, y: y as i16, width: w.max(1) as u16, height: h.max(1) as u16,
        };
        let ring =
            [bar(0, 0, r.w, t), bar(0, r.h - t, r.w, t), bar(0, 0, t, r.h), bar(r.w - t, 0, t, r.h)];
        let _ = conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().background_pixel(colour));
        let _ = shape::rectangles(conn, SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, win, 0, 0, &ring);
        let aux = ConfigureWindowAux::new()
            .x(r.x)
            .y(r.y)
            .width(r.w.max(1) as u32)
            .height(r.h.max(1) as u32)
            .stack_mode(StackMode::ABOVE);
        let _ = conn.configure_window(win, &aux);
        let _ = conn.clear_area(false, win, 0, 0, 0, 0);
        let _ = conn.map_window(win);
        self.shown = Some(r);
    }

    pub fn hide(&mut self, conn: &RustConnection) {
        self.shown = None;
        if let Some(win) = self.win.take() {
            let _ = conn.destroy_window(win);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/snap__tests.rs"]
mod tests;
