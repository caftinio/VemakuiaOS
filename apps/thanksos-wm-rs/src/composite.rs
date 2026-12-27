//! Selective per-window compositing.
//!
//! The root is never redirected: games and ordinary windows draw straight to the screen. Only a client
//! whose toolkit paints in several visible steps gets its own off-screen pixmap here. A finished frame is
//! copied to a place the client cannot touch and from there to the screen, in one of three ways
//! ([`Backend`]): the changed part handed to the Present extension for the next vertical blank, the same part
//! copied by the server at once, or the whole picture swapped by the graphics driver ([`crate::glx_present`]).
//! A presented picture that waits for its vertical blank is never written to; the next frame goes into
//! another.
//!
//! When a frame is finished comes from the client's `_NET_WM_SYNC_REQUEST` counter. With the extended
//! counter (two values in the property) it is odd while the client paints; with the basic one, and for
//! drawing outside the toolkit's frames, a short quiet moment after the last drawing operation decides.
//! An embedded full-size child paints on its own schedule and the parent's counter says nothing about it,
//! so there the quiet moment comes after the counter as well.

use crate::ewmh::Ewmh;
use crate::geom::Rect;
use crate::glx_present::{Presenter, Screen, Surface};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{self, Redirect as Update};
use x11rb::protocol::damage::{self, ReportLevel};
use x11rb::protocol::present;
use x11rb::protocol::render::{self, PictOp};
use x11rb::protocol::xfixes;
use x11rb::protocol::xproto::{
    BackPixmap, ChangeWindowAttributesAux, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateGCAux,
    CreateWindowAux, EventMask, Gravity, MapState, Pixmap, Rectangle, StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// A frame the client never finishes is shown after this long anyway (aligned with 40 ms resize sync timeout).
pub const FALLBACK: Duration = Duration::from_millis(40);
/// Without a frame signal: show once drawing pauses this long, at the latest after [`BUSY`].
/// Web views clear an area and fill it up to several milliseconds later; a shorter pause shows the gap.
const QUIET: Duration = Duration::from_millis(12);
const BUSY: Duration = Duration::from_millis(24);
/// The same pause with an embedded child, counted from the parent's finished frame too. Longer than a whole
/// repaint of a web view: its clear and its fill were measured 7.6 ms apart at rest, more under the pointer.
const SETTLE: Duration = Duration::from_millis(14);
/// When [`BUSY`] is over, drawing has to have paused this long, so that no clear is cut off from its fill.
const GAP: Duration = Duration::from_millis(4);
/// Drawing without even such a gap is shown after this long.
const CAP: Duration = Duration::from_millis(50);
/// A presentation the server has not reported back after this long is given up.
const FLIGHT: Duration = Duration::from_millis(100);
/// After this many lost ones in a row the window gets plain copies.
const MAX_LOST: u32 = 8;
/// Finished pictures kept per window: one on the screen, one waiting for the vertical blank, one to fill.
const MAX_PICTURES: usize = 3;
/// Direct children looked at when searching for the embedded full-size window.
const MAX_CHILDREN: usize = 32;

// -------------------------------------------------------------------------------------------------
// Who gets it
// -------------------------------------------------------------------------------------------------

/// What the decision depends on; no application names are involved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    /// Frame and client are mapped.
    pub shown: bool,
    /// `_NET_WM_WINDOW_TYPE_NORMAL`
    pub normal: bool,
    /// Fullscreen state, or an undecorated window that covers its whole monitor.
    pub fullscreen: bool,
    /// `_NET_WM_BYPASS_COMPOSITOR` = 1
    pub bypass: bool,
    /// Listed in `selective_composite_classes`.
    pub listed: bool,
    /// `_NET_WM_SYNC_REQUEST_COUNTER` is set.
    pub sync_counter: bool,
    /// An embedded native child fills the client.
    pub full_child: bool,
}

pub fn wanted(auto: bool, f: Facts) -> bool {
    f.shown
        && f.normal
        && !f.fullscreen
        && !f.bypass
        && (f.listed || (auto && f.sync_counter && f.full_child))
}

/// The child fills the client apart from a sliver (a toolkit border, a size not yet followed).
pub fn fills(child: Rect, parent: (i32, i32)) -> bool {
    let (w, h) = parent;
    let seen = child.overlap(Rect::new(0, 0, w, h));
    w > 1 && h > 1 && seen * 100 >= i64::from(w) * i64::from(h) * 90
}

impl Ewmh {
    /// The mapped, drawable direct children that fill `win`.
    pub fn full_children(&self, win: Window, size: (i32, i32)) -> Vec<Window> {
        let c = &self.conn;
        let Some(tree) = c.query_tree(win).ok().and_then(|c| c.reply().ok()) else { return Vec::new() };
        let asked: Vec<_> = tree
            .children
            .iter()
            .rev()
            .take(MAX_CHILDREN)
            .filter_map(|&w| Some((w, c.get_window_attributes(w).ok()?, c.get_geometry(w).ok()?)))
            .collect();
        let full = asked.into_iter().filter_map(|(w, attrs, geo)| {
            // Both replies are collected, so none is left behind on the connection.
            let (Ok(a), Ok(g)) = (attrs.reply(), geo.reply()) else { return None };
            let place = Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
            let drawn = a.class == WindowClass::INPUT_OUTPUT && a.map_state != MapState::UNMAPPED;
            (drawn && fills(place, size)).then_some(w)
        });
        full.collect()
    }

    /// The server no longer clears `win` and the `children` that fill it before they are painted: every such
    /// clear is a blank picture between two passes of the client. Asked for again whenever the window is
    /// looked at, because children come and go. It stays that way after the redirect, as the protocol cannot
    /// tell what background a window had; a client that fills its window paints all of it anyway.
    pub fn stop_clears(&self, win: Window, children: &[Window]) {
        let aux = ChangeWindowAttributesAux::new().background_pixmap(BackPixmap::NONE);
        for &w in [win].iter().chain(children) {
            // One that is gone by now only causes an error event.
            let _ = self.conn.change_window_attributes(w, &aux);
        }
    }
}

// -------------------------------------------------------------------------------------------------
// When a frame is complete
// -------------------------------------------------------------------------------------------------

/// Decides when collected damage may be shown. Pure, so every rule is tested without a server.
#[derive(Debug, Default)]
pub struct Clock {
    /// The counter is the extended one: odd while the client paints.
    extended: bool,
    /// A child the counter does not cover fills the window.
    embedded: bool,
    value: i64,
    dirty: Option<Rect>,
    first: Option<Instant>,
    last: Option<Instant>,
    /// The server announced more areas of the same drawing operation.
    more: bool,
    /// When the client last said that it starts to paint.
    began: Option<Instant>,
    /// Embedded: when the first frame of the parent finished that is still waiting to be shown.
    finished: Option<Instant>,
    /// Counter value the client was asked to reach after a resize.
    expect: Option<(i64, Instant)>,
    /// Highest `_NET_WM_SYNC_REQUEST` value issued so consecutive requests stay monotonic.
    last_requested: Option<i64>,
}

impl Clock {
    pub fn new(extended: bool, value: i64) -> Self {
        Self { extended, value, ..Self::default() }
    }

    /// `more`: the report goes on, this is not the last area of it.
    pub fn damage(&mut self, r: Rect, more: bool, now: Instant) {
        self.dirty = Some(self.dirty.map_or(r, |d| d.union(r)));
        self.first.get_or_insert(now);
        self.last = Some(now);
        self.more = more;
    }

    /// The counter moved. True when the finished frame has to be shown right away.
    pub fn counter(&mut self, value: i64, now: Instant) -> bool {
        self.value = value;
        if self.expect.is_some_and(|(v, _)| crate::framesync::sync_reached(value, v, self.extended)) {
            self.expect = None;
        }
        if self.painting() {
            self.began = Some(now);
            return false;
        }
        if !self.embedded {
            return self.dirty.is_some();
        }
        // The child may be in the middle of its repaint, or only about to start one when nothing was drawn
        // yet: wait for the pause. A client that goes on without the answer to its last frame leaves none,
        // so it gets a frame shown now and then.
        let since = *self.finished.get_or_insert(now);
        let gap = !self.more && self.last.is_none_or(|t| now >= t + GAP);
        self.last = Some(now);
        self.dirty.is_some() && now >= since + if gap { BUSY } else { CAP }
    }

    /// A finished frame waits for the child to settle.
    fn settling(&self) -> bool {
        self.finished.is_some()
    }

    /// Value to put into the next `_NET_WM_SYNC_REQUEST`; `None` while one is still unanswered.
    /// `refresh` is the period of the output the window is on (sizes the extended counter lead).
    pub fn request(&mut self, now: Instant, refresh: Duration) -> Option<i64> {
        if self.expect.is_some_and(|(_, since)| now < since + FALLBACK) {
            return None;
        }
        let next = crate::framesync::next_sync_value(self.value, self.last_requested, self.extended, refresh);
        self.last_requested = Some(next);
        self.expect = Some((next, now));
        Some(next)
    }

    fn painting(&self) -> bool {
        self.expect.is_some() || (self.extended && self.value & 1 == 1)
    }

    /// When the damage is shown without any further signal.
    pub fn due(&self) -> Option<Instant> {
        // An embedded child's frame can be waited for before anything was drawn.
        let (first, last) = (self.first.or(self.finished)?, self.last?);
        if self.painting() {
            // From the start of this frame (and at least any active resize sync request): an
            // earlier unshown damage must not cut the resize fallback short.
            let anchor = self.expect.map_or(first, |(_, at)| first.max(at));
            let began = self.began.map_or(anchor, |t| t.max(anchor));
            return Some((began + FALLBACK).min(anchor + 2 * FALLBACK));
        }
        let (since, pause) = if self.embedded { (self.finished.unwrap_or(first), SETTLE) } else { (first, QUIET) };
        if self.more {
            return Some(since + CAP);
        }
        Some((last + pause).min((since + BUSY).max(last + GAP)).min(since + CAP))
    }

    /// Take the damaged area for showing it.
    pub fn take(&mut self) -> Option<Rect> {
        (self.first, self.last, self.more, self.finished) = (None, None, false, None);
        self.dirty.take()
    }
}

// -------------------------------------------------------------------------------------------------
// The redirected window
// -------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Finished frames are copied here.
    Manual,
    /// Without damage reports the server copies by itself.
    Automatic,
}

/// The `selective_composite_backend` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// The Present extension where there is one, plain copies elsewhere.
    #[default]
    Auto,
    /// OpenGL where it works, plain copies elsewhere.
    Glx,
    Copy,
    Present,
}

/// How the finished frames of a window get to the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Textured by the graphics driver and swapped at the vertical blank.
    Glx,
    /// The changed part, copied by the server at once.
    Copy,
    /// The changed part at the vertical blank, through the Present extension.
    Present,
}

impl Backend {
    /// What a new window gets, given what works here. `copy_first` (see
    /// [`crate::config::WmConfig::prefers_copy`]) turns `auto` into plain copies for windows that
    /// flicker under Present on this driver.
    fn pick(choice: Choice, glx: bool, present: bool, copy_first: bool) -> Self {
        match choice {
            Choice::Glx if glx => Self::Glx,
            Choice::Auto if copy_first => Self::Copy,
            Choice::Auto | Choice::Present if present => Self::Present,
            _ => Self::Copy,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Glx => "glx",
            Self::Copy => "copy",
            Self::Present => "present",
        }
    }
}

/// The OpenGL side, started by the first window that wants it.
enum Glx {
    Untried,
    Missing,
    Ready(Rc<Presenter>),
}

/// Extensions and picture formats, asked for once.
pub struct Engine {
    composite: bool,
    damage: bool,
    present: bool,
    choice: Choice,
    glx: Glx,
    screen: Screen,
    formats: HashMap<u32, u32>,
    /// Global suspend active while a fullscreen game runs (unredirects selective/glass surfaces).
    fullscreen_suspend: bool,
}

impl Engine {
    /// The server reports drawing (DAMAGE 1.1).
    pub fn has_damage(&self) -> bool {
        self.damage
    }

    pub fn probe(x: &Ewmh, choice: Choice) -> Self {
        let c = &x.conn;
        let root = &c.setup().roots[x.screen];
        let formats = render::query_pict_formats(c)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| {
                let depths = r.screens.iter().flat_map(|s| &s.depths);
                depths.flat_map(|d| &d.visuals).map(|v| (v.visual, v.format)).collect()
            })
            .unwrap_or_default();
        Self {
            // NameWindowPixmap needs 0.2.
            composite: composite::query_version(c, 0, 4)
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some_and(|v| (v.major_version, v.minor_version) >= (0, 2)),
            damage: damage::query_version(c, 1, 1).is_ok_and(|c| c.reply().is_ok()),
            // Present builds on the regions of XFixes 2.
            present: xfixes::query_version(c, 5, 0)
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some_and(|v| v.major_version >= 2)
                && present::query_version(c, 1, 0).is_ok_and(|c| c.reply().is_ok()),
            choice,
            glx: Glx::Untried,
            screen: Screen {
                number: x.screen,
                depth: root.root_depth,
                root_visual: root.root_visual,
                depths: root
                    .allowed_depths
                    .iter()
                    .flat_map(|d| d.visuals.iter().map(|v| (v.visual_id, d.depth)))
                    .collect(),
            },
            formats,
            fullscreen_suspend: false,
        }
    }

    /// For windows redirected from now on.
    pub fn set_choice(&mut self, choice: Choice) {
        self.choice = choice;
    }

    /// Suspend selective/glass redirection globally while a fullscreen client is active.
    /// Returns `true` when the suspended state changed.
    pub fn set_fullscreen_suspend(&mut self, active: bool) -> bool {
        if self.fullscreen_suspend == active {
            return false;
        }
        self.fullscreen_suspend = active;
        true
    }

    /// Whether selective/glass redirection is currently suspended for fullscreen gameplay.
    pub fn is_fullscreen_suspended(&self) -> bool {
        self.fullscreen_suspend
    }

    fn presenter(&mut self) -> Option<Rc<Presenter>> {
        if self.choice != Choice::Glx {
            return None;
        }
        if matches!(self.glx, Glx::Untried) {
            self.glx = Presenter::open(&self.screen).map_or(Glx::Missing, Glx::Ready);
        }
        match &self.glx {
            Glx::Ready(p) if p.alive() => Some(Rc::clone(p)),
            _ => None,
        }
    }

    /// Redirect `win`. `inner` is the client area inside `frame`, `counter` the followed frame counter as
    /// `(extended, value)`. The client counts as not embedding until [`Redirect::set_embedded`].
    /// `copy_first` asks `auto` for plain copies (see [`Backend::pick`]).
    #[allow(clippy::too_many_arguments)]
    pub fn engage(
        &mut self, x: &Ewmh, win: Window, frame: Window, inner: Rect, counter: Option<(bool, i64)>, now: Instant,
        copy_first: bool,
    ) -> Option<Redirect> {
        if !self.composite || self.fullscreen_suspend {
            return None;
        }
        self.manual(x, win, frame, inner, counter, now, copy_first).or_else(|| {
            let how = Update::AUTOMATIC;
            composite::redirect_window(&x.conn, win, how).ok()?.check().ok()?;
            Some(Redirect { win, mode: Mode::Automatic, size: (inner.w, inner.h), manual: None })
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn manual(
        &mut self, x: &Ewmh, win: Window, frame: Window, inner: Rect, counter: Option<(bool, i64)>, now: Instant,
        copy_first: bool,
    ) -> Option<Redirect> {
        if !self.damage {
            return None;
        }
        let c = &x.conn;
        let geo = c.get_geometry(win).ok()?.reply().ok()?;
        let visual = c.get_window_attributes(win).ok()?.reply().ok()?.visual;
        let depth = self.screen.depth;
        let formats = if geo.depth == depth {
            None
        } else {
            Some((*self.formats.get(&visual)?, *self.formats.get(&self.screen.root_visual)?))
        };
        // Starting OpenGL takes a moment: before the window is touched.
        let presenter = self.presenter();
        let backend = Backend::pick(self.choice, presenter.is_some(), self.present, copy_first);
        // Refused when another client already redirects this window itself.
        composite::redirect_window(c, win, Update::MANUAL).ok()?.check().ok()?;
        let ids = (|| Some((c.generate_id().ok()?, c.generate_id().ok()?, c.generate_id().ok()?)))();
        let Some((back, gc, damage)) = ids else {
            let _ = composite::unredirect_window(c, win, Update::MANUAL);
            return None;
        };
        // Created on the way, so a failure further down can give it back.
        let made_colormap = std::cell::Cell::new(None);
        let parts = || -> Result<Manual, Box<dyn std::error::Error>> {
            // No background and kept contents: a resize never blanks what is on the screen.
            // The target sits below the client. A manually redirected window does not clip what is
            // behind it, and the frame's own background never shows through on exposure.
            let mut aux = CreateWindowAux::new()
                .background_pixmap(BackPixmap::NONE)
                .bit_gravity(Gravity::NORTH_WEST)
                .event_mask(EventMask::EXPOSURE);
            let visual = presenter.as_ref().map_or(self.screen.root_visual, |p| p.visual());
            let colormap = if visual == self.screen.root_visual {
                None
            } else {
                // Another visual than the parent's needs both of its own.
                let map = c.generate_id()?;
                c.create_colormap(ColormapAlloc::NONE, map, x.root, visual)?;
                made_colormap.set(Some(map));
                aux = aux.colormap(map).border_pixel(0);
                Some(map)
            };
            c.create_window(
                depth, back, frame, inner.x as i16, inner.y as i16, inner.w as u16, inner.h as u16, 0,
                WindowClass::INPUT_OUTPUT, visual, &aux,
            )?;
            c.configure_window(back, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
            c.create_gc(gc, back, &CreateGCAux::new().graphics_exposures(0))?;
            // Raw reports: a clear and the repaint after it are two events, so the pause is seen. They
            // collect nothing in the server, so there is nothing to subtract either.
            damage::create(c, damage, win, ReportLevel::RAW_RECTANGLES)?.check()?;
            let present = backend == Backend::Present && {
                let mask = present::EventMask::COMPLETE_NOTIFY | present::EventMask::IDLE_NOTIFY;
                present::select_input(c, c.generate_id()?, back, mask)?.check().is_ok()
            };
            let clock = counter.map_or_else(Clock::default, |(extended, value)| Clock::new(extended, value));
            Ok(Manual {
                back, gc, damage, colormap, depth, formats, pixmap: None, front: None, clock,
                followed: counter.is_some(), surface: None, exposed: None, present, serial: 0, flight: None, lost: 0,
            })
        };
        match parts() {
            Ok(mut m) => {
                m.clock.damage(Rect::new(0, 0, inner.w, inner.h), false, now);
                let mut r = Redirect { win, mode: Mode::Manual, size: (inner.w, inner.h), manual: Some(m) };
                // Copy first, then show the target: nothing undefined is ever visible.
                r.collect(c, Rect::new(0, 0, inner.w, inner.h));
                let _ = c.map_window(r.back()?);
                r.repair(c, Rect::new(0, 0, inner.w, inner.h));
                if let Some(p) = presenter {
                    // The other connection may only name what the server already knows.
                    let surface = c.sync().ok().and_then(|()| p.surface(r.back()?, r.size, geo.depth));
                    r.hand_over(c, surface);
                }
                Some(r)
            }
            Err(_) => {
                // Whatever got created goes again (the server reports and drops the names it never saw);
                // otherwise a client that vanished at the wrong moment leaves them until the WM exits.
                let _ = damage::destroy(c, damage);
                let _ = c.free_gc(gc);
                let _ = c.destroy_window(back);
                if let Some(map) = made_colormap.get() {
                    let _ = c.free_colormap(map);
                }
                let _ = composite::unredirect_window(c, win, Update::MANUAL);
                None
            }
        }
    }
}

/// One finished picture, out of the client's reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Picture {
    pixmap: Pixmap,
    /// What the newest picture has and this one does not.
    stale: Option<Rect>,
    /// Serial of the presentation that still reads it.
    busy: Option<u32>,
}

/// Where the next frame is put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Free(usize),
    Add,
    /// The server does not give any back. It keeps the old pixmap alive by itself for as long as it reads
    /// it, so only our name for it goes.
    Renew(usize),
}

/// The finished pictures of one window. `newest` holds the last finished frame.
#[derive(Debug)]
struct Front {
    size: (i32, i32),
    pictures: Vec<Picture>,
    newest: usize,
}

impl Front {
    fn new(size: (i32, i32)) -> Self {
        Self { size, pictures: Vec::new(), newest: 0 }
    }

    fn all(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }

    fn newest(&self) -> Option<Pixmap> {
        self.pictures.get(self.newest).map(|p| p.pixmap)
    }

    /// Never a picture that a presentation still reads. The newest is preferred: it needs no catching up.
    fn slot(&self) -> Slot {
        let free = |i: &usize| self.pictures.get(*i).is_some_and(|p| p.busy.is_none());
        let n = self.pictures.len();
        match std::iter::once(self.newest).chain(0..n).find(free) {
            Some(i) => Slot::Free(i),
            None if n < MAX_PICTURES => Slot::Add,
            None => Slot::Renew((self.newest + 1) % n),
        }
    }

    /// Picture `i` was brought up to date and got the new contents of `r`.
    fn wrote(&mut self, i: usize, r: Rect) {
        for p in &mut self.pictures {
            p.stale = Some(p.stale.map_or(r, |s| s.union(r)));
        }
        self.pictures[i].stale = None;
        self.newest = i;
    }

    /// The server no longer reads `pixmap` for presentation `serial`.
    fn idle(&mut self, pixmap: Pixmap, serial: u32) {
        if let Some(p) = self.pictures.iter_mut().find(|p| p.pixmap == pixmap && p.busy == Some(serial)) {
            p.busy = None;
        }
    }
}

#[derive(Debug)]
struct Manual {
    /// Child of the frame, as large as the client, that shows the finished frames.
    back: Window,
    gc: u32,
    damage: u32,
    /// Only with a visual that is not the root's.
    colormap: Option<u32>,
    /// Depth of the frame, the target and the finished picture.
    depth: u8,
    /// Picture formats `(client, frame)` when the depths differ and a plain copy is impossible.
    formats: Option<(u32, u32)>,
    /// The client's current off-screen pixmap and its real size; a resize replaces it.
    pixmap: Option<(Pixmap, (i32, i32))>,
    front: Option<Front>,
    clock: Clock,
    /// The client has a counter it can be asked to advance.
    followed: bool,
    /// Frames are shown by the graphics driver; `front` stays empty then.
    surface: Option<Surface>,
    /// With a surface: part of it was uncovered and shows something else until the next swap.
    exposed: Option<Instant>,
    /// Copies go through the Present extension.
    present: bool,
    /// Counts every finished frame brought to the screen, presented or copied.
    serial: u32,
    flight: Option<Flight>,
    /// Presentations in a row the server never reported back.
    lost: u32,
}

/// The newest presentation on its way to the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Flight {
    serial: u32,
    /// Everything not reported as shown yet. The server may skip an older presentation in favour of a newer
    /// one for the same vertical blank, so each has to carry the parts of those before it.
    area: Rect,
    /// Last sign of life from the server.
    since: Instant,
}

impl Flight {
    fn next(old: Option<Self>, serial: u32, r: Rect, now: Instant) -> Self {
        Self { serial, area: old.map_or(r, |f| f.area.union(r)), since: old.map_or(now, |f| f.since) }
    }

    /// What is left after the server finished with `serial`.
    fn after(self, serial: u32, now: Instant) -> Option<Self> {
        (self.serial != serial).then_some(Self { since: now, ..self })
    }

    fn expired(&self, now: Instant) -> bool {
        now >= self.since + FLIGHT
    }
}

/// One redirected client. Ends through [`Self::release`].
#[derive(Debug)]
pub struct Redirect {
    win: Window,
    pub mode: Mode,
    size: (i32, i32),
    manual: Option<Manual>,
}

impl Redirect {
    pub fn back(&self) -> Option<Window> {
        self.manual.as_ref().map(|m| m.back)
    }

    /// How frames are shown right now; `None` when the server does it by itself.
    pub fn backend(&self) -> Option<Backend> {
        self.manual.as_ref().map(|m| match m {
            Manual { surface: Some(_), .. } => Backend::Glx,
            Manual { present: true, .. } => Backend::Present,
            _ => Backend::Copy,
        })
    }

    /// Frames are shown at the vertical blank.
    pub fn vblank(&self) -> bool {
        self.manual.as_ref().is_some_and(|m| m.surface.as_ref().map_or(m.present, Surface::vblank))
    }

    /// When [`Self::tick`] has something to do next.
    pub fn due(&self) -> Option<Instant> {
        let m = self.manual.as_ref()?;
        m.flight.map(|f| f.since + FLIGHT).into_iter().chain(m.clock.due()).chain(m.exposed).min()
    }

    /// The serial with which every finished frame so far is on the screen. For a frame that still settles
    /// it is the next one: the client gets its answer only then, so it does not paint into the pause.
    pub fn shown_by(&self) -> Option<u32> {
        let m = self.manual.as_ref()?;
        if m.clock.settling() { Some(m.serial.wrapping_add(1)) } else { m.flight.map(|f| f.serial) }
    }

    /// Show the finished frames at `scale` and `alpha` from now on (the open pop-in). Only frames shown
    /// through OpenGL can; false = this window is not shown that way (it simply appears).
    pub fn set_appearance(&mut self, c: &RustConnection, scale: f32, alpha: f32) -> bool {
        let Some(s) = self.manual.as_mut().and_then(|m| m.surface.as_mut()) else { return false };
        if s.set_look(scale, alpha) && !s.show() {
            self.hand_over(c, None);
            return false;
        }
        true
    }

    /// Whether a child fills the client that paints independently of its counter.
    pub fn set_embedded(&mut self, embedded: bool) {
        if let Some(m) = self.manual.as_mut() {
            m.clock.embedded = embedded;
        }
    }

    /// The client drew in `r`. `more`: further areas of the same report follow.
    pub fn damaged(&mut self, r: Rectangle, more: bool, now: Instant) {
        if let Some(m) = self.manual.as_mut() {
            m.clock.damage(Rect::new(r.x.into(), r.y.into(), r.width.into(), r.height.into()), more, now);
        }
    }

    pub fn counter(&mut self, c: &RustConnection, value: i64, now: Instant) {
        let Some(m) = self.manual.as_mut() else { return };
        let frame = if m.clock.counter(value, now) { m.clock.take() } else { None };
        if let Some(r) = frame {
            self.show(c, r, now);
        }
    }

    /// Bring the client's `area`, part of a finished frame, to the screen. False when there is nothing to
    /// take it from.
    fn show(&mut self, c: &RustConnection, area: Rect, now: Instant) -> bool {
        let size = self.size;
        if self.manual.as_ref().is_some_and(|m| m.surface.is_some()) {
            let Some(r) = area.intersect(Rect::new(0, 0, size.0, size.1)) else { return false };
            let Some((pixmap, real)) = self.pixmap(c) else { return false };
            let Some(m) = self.manual.as_mut() else { return false };
            // A texture of another size would be stretched; copies only take what is there.
            if real == size && m.surface.as_mut().is_some_and(|s| s.take(pixmap, size, r) && s.show()) {
                m.exposed = None;
                m.serial = m.serial.wrapping_add(1);
                return true;
            }
            self.hand_over(c, None);
        }
        let Some(r) = self.collect(c, area) else { return false };
        self.flip(c, r, now);
        true
    }

    /// From here on frames are shown by `surface`, or without one by copies. The other side's pictures go;
    /// the next frame is taken as a whole.
    fn hand_over(&mut self, c: &RustConnection, surface: Option<Surface>) {
        let Some(m) = self.manual.as_mut() else { return };
        (m.surface, m.exposed) = (surface, None);
        if m.surface.is_some() {
            for p in m.front.take().into_iter().flat_map(|f| f.pictures) {
                let _ = c.free_pixmap(p.pixmap);
            }
        }
    }

    /// Part of the target was uncovered.
    pub fn exposed(&mut self, c: &RustConnection, area: Rect, now: Instant) {
        match self.manual.as_mut() {
            // A swap shows everything, so one after the whole batch of events is enough.
            Some(m) if m.surface.is_some() => m.exposed = m.exposed.or(Some(now)),
            _ => self.repair(c, area),
        }
    }

    /// The server no longer reads a presented picture.
    pub fn idle(&mut self, pixmap: Pixmap, serial: u32) {
        if let Some(f) = self.manual.as_mut().and_then(|m| m.front.as_mut()) {
            f.idle(pixmap, serial);
        }
    }

    /// The server is done with a presentation.
    pub fn completed(&mut self, serial: u32, now: Instant) {
        if let Some(m) = self.manual.as_mut() {
            m.flight = m.flight.and_then(|f| f.after(serial, now));
            m.lost = 0;
        }
    }

    /// Show what is due. A finished frame is taken at once even while an earlier one is on its way: the
    /// client may start painting over it at any moment. Returns the serial of a frame that is on the screen
    /// without a presentation to wait for.
    pub fn tick(&mut self, c: &RustConnection, now: Instant) -> Option<u32> {
        let m = self.manual.as_mut()?;
        let lost = m.flight.take_if(|f| f.expired(now)).is_some();
        if lost {
            m.lost += 1;
            m.present = m.lost < MAX_LOST;
        }
        let due = m.clock.due().is_some_and(|t| t <= now);
        let new = if due { m.clock.take() } else { None };
        let shown = new.is_some_and(|r| self.show(c, r, now));
        if lost {
            self.repair(c, Rect::new(0, 0, self.size.0, self.size.1));
        }
        self.uncover(c, now);
        let m = self.manual.as_ref()?;
        if due && !shown {
            // The frame turned out empty: whoever waits for the next one waits for nothing.
            return Some(m.serial.wrapping_add(1));
        }
        (due && m.flight.is_none()).then_some(m.serial)
    }

    /// Show the last finished frame again where the target was uncovered.
    fn uncover(&mut self, c: &RustConnection, now: Instant) {
        let size = self.size;
        let Some(m) = self.manual.as_mut() else { return };
        if m.exposed.take_if(|t| *t <= now).is_none() {
            return;
        }
        // In the middle of a resize the frame of the new size is about to come.
        let failed = m.surface.as_mut().is_some_and(|s| s.size() == Some(size) && !s.show());
        if failed {
            self.hand_over(c, None);
            if let Some(m) = self.manual.as_mut() {
                m.clock.damage(Rect::new(0, 0, size.0, size.1), false, now);
            }
        }
    }

    /// Whether manual redirection currently tracks a frame counter for resize sync.
    pub fn follows_sync(&self) -> bool {
        self.manual.as_ref().is_some_and(|m| m.followed)
    }

    /// `_NET_WM_SYNC_REQUEST` value for a resize that is about to happen, and whether it is meant for
    /// the extended counter.
    pub fn resize_request(&mut self, now: Instant, refresh: Duration) -> Option<(i64, bool)> {
        let m = self.manual.as_mut().filter(|m| m.followed)?;
        let extended = m.clock.extended;
        m.clock.request(now, refresh).map(|v| (v, extended))
    }

    /// The client area moved or changed size inside the frame.
    pub fn placed(&mut self, c: &RustConnection, inner: Rect, now: Instant) {
        let resized = self.size != (inner.w, inner.h);
        self.size = (inner.w, inner.h);
        let Some(m) = self.manual.as_mut() else { return };
        let aux = ConfigureWindowAux::new()
            .x(inner.x)
            .y(inner.y)
            .width(inner.w.max(1) as u32)
            .height(inner.h.max(1) as u32);
        let _ = c.configure_window(m.back, &aux);
        if resized {
            m.clock.damage(Rect::new(0, 0, inner.w, inner.h), false, now);
            self.forget_pixmap(c);
        }
    }

    /// The server says how large the client is now. Usually that is old news from [`Self::placed`].
    pub fn configured(&mut self, c: &RustConnection, size: (i32, i32)) {
        if self.manual.as_ref().is_some_and(|m| m.pixmap.is_some_and(|(_, real)| real != size)) {
            self.forget_pixmap(c);
        }
    }

    /// The client's off-screen pixmap was or will be replaced: let go of it, OpenGL's name first. The next
    /// frame asks for the current one.
    pub fn forget_pixmap(&mut self, c: &RustConnection) {
        let Some(m) = self.manual.as_mut() else { return };
        if let Some(s) = m.surface.as_mut() {
            s.forget_pixmap();
        }
        if let Some((p, _)) = m.pixmap.take() {
            let _ = c.free_pixmap(p);
        }
    }

    /// The client's current off-screen pixmap. `None` = unmapped or gone; it will be told soon.
    fn pixmap(&mut self, c: &RustConnection) -> Option<(Pixmap, (i32, i32))> {
        let (win, m) = (self.win, self.manual.as_mut()?);
        if m.pixmap.is_none() {
            m.pixmap = name_window_pixmap(c, win);
        }
        m.pixmap
    }

    /// Put the client's `area` into a finished picture nobody reads, which becomes the newest. Returns the
    /// part that changed.
    fn collect(&mut self, c: &RustConnection, area: Rect) -> Option<Rect> {
        let size = self.size;
        let mut r = area.intersect(Rect::new(0, 0, size.0, size.1))?;
        let (pixmap, real) = self.pixmap(c)?;
        let m = self.manual.as_mut()?;
        if m.front.as_ref().is_none_or(|f| f.size != size) {
            for p in m.front.replace(Front::new(size)).into_iter().flat_map(|f| f.pictures) {
                let _ = c.free_pixmap(p.pixmap);
            }
        }
        let front = m.front.as_mut()?;
        let all = front.all();
        let before = front.newest();
        let create = || -> Option<Picture> {
            let pixmap = c.generate_id().ok()?;
            c.create_pixmap(m.depth, pixmap, m.back, size.0 as u16, size.1 as u16).ok()?;
            Some(Picture { pixmap, stale: Some(all), busy: None })
        };
        let i = match front.slot() {
            Slot::Free(i) => i,
            Slot::Add => {
                front.pictures.push(create()?);
                front.pictures.len() - 1
            }
            Slot::Renew(i) => {
                let old = std::mem::replace(&mut front.pictures[i], create()?);
                let _ = c.free_pixmap(old.pixmap);
                i
            }
        };
        let Picture { pixmap: to, stale, .. } = front.pictures[i];
        match (before, stale) {
            // Catch up with the frames that went into the other pictures.
            (Some(from), Some(s)) => {
                let (x, y) = (s.x as i16, s.y as i16);
                c.copy_area(from, to, m.gc, x, y, x, y, s.w as u16, s.h as u16).ok()?;
            }
            (None, _) => r = all,
            (_, None) => {}
        }
        let r = clamp_copy_area(r, real)?;
        let partial_pixmap = real.0 < size.0 || real.1 < size.1;
        let (x, y, w, h) = (r.x as i16, r.y as i16, r.w as u16, r.h as u16);
        let Some((from_format, to_format)) = m.formats else {
            c.copy_area(pixmap, to, m.gc, x, y, x, y, w, h).ok()?;
            front.wrote(i, r);
            if partial_pixmap && before.is_none() {
                front.pictures[i].stale = Some(all);
            }
            return Some(r);
        };
        let convert = || -> Result<(), Box<dyn std::error::Error>> {
            let (src, dst) = (c.generate_id()?, c.generate_id()?);
            render::create_picture(c, src, pixmap, from_format, &Default::default())?;
            render::create_picture(c, dst, to, to_format, &Default::default())?;
            render::composite(c, PictOp::SRC, src, x11rb::NONE, dst, x, y, 0, 0, x, y, w, h)?;
            render::free_picture(c, src)?;
            render::free_picture(c, dst)?;
            Ok(())
        };
        convert().ok()?;
        front.wrote(i, r);
        if partial_pixmap && before.is_none() {
            front.pictures[i].stale = Some(all);
        }
        Some(r)
    }

    /// Bring the newest picture to the screen, in which `r` changed.
    fn flip(&mut self, c: &RustConnection, r: Rect, now: Instant) {
        let Some(m) = self.manual.as_mut() else { return };
        let Some(front) = m.front.as_mut() else { return };
        let Some(picture) = front.pictures.get_mut(front.newest) else { return };
        m.serial = m.serial.wrapping_add(1);
        if !m.present {
            return self.repair(c, r);
        }
        let flight = Flight::next(m.flight, m.serial, r, now);
        let r = flight.area;
        let sent = || -> Result<(), Box<dyn std::error::Error>> {
            // Only what changed is touched on the screen; the rest of the window stands still.
            let part = c.generate_id()?;
            let rect = Rectangle { x: r.x as i16, y: r.y as i16, width: r.w as u16, height: r.h as u16 };
            xfixes::create_region(c, part, &[rect])?;
            // COPY: the server never keeps the picture itself on the screen, so it comes back to us.
            // Target 0 without ASYNC: the next vertical blank.
            present::pixmap(
                c, m.back, picture.pixmap, m.serial, x11rb::NONE, part, 0, 0, x11rb::NONE, x11rb::NONE,
                x11rb::NONE, present::Option::COPY.into(), 0, 0, 0, &[],
            )?;
            // The server has made its own copy of the region.
            xfixes::destroy_region(c, part)?;
            Ok(())
        };
        if sent().is_ok() {
            picture.busy = Some(m.serial);
            m.flight = Some(flight);
        } else {
            m.present = false;
            self.repair(c, Rect::new(0, 0, self.size.0, self.size.1));
        }
    }

    /// Copy `area` of the last finished frame at once, never anything half-painted.
    fn repair(&self, c: &RustConnection, area: Rect) {
        let Some((m, f)) = self.manual.as_ref().and_then(|m| Some((m, m.front.as_ref()?))) else { return };
        if let (Some(from), Some(r)) = (f.newest(), area.intersect(f.all())) {
            let (x, y) = (r.x as i16, r.y as i16);
            let _ = c.copy_area(from, m.back, m.gc, x, y, x, y, r.w as u16, r.h as u16);
        }
    }

    /// Back to direct drawing. The server puts the last contents on the screen itself, and only then
    /// the copy target goes, so nothing flashes. The caller flushes.
    pub fn release(self, c: &RustConnection) {
        let how = if self.mode == Mode::Manual { Update::MANUAL } else { Update::AUTOMATIC };
        let _ = composite::unredirect_window(c, self.win, how);
        let Some(m) = self.manual else { return };
        if let Some(s) = m.surface {
            // The client draws to the screen again before the driver is told. With the server gone there
            // is nothing to tell.
            if c.sync().is_ok() { drop(s) } else { std::mem::forget(s) }
        }
        let _ = damage::destroy(c, m.damage);
        let pictures = m.front.into_iter().flat_map(|f| f.pictures).map(|p| p.pixmap);
        for p in m.pixmap.into_iter().map(|(p, _)| p).chain(pictures) {
            let _ = c.free_pixmap(p);
        }
        let _ = c.free_gc(m.gc);
        let _ = c.destroy_window(m.back);
        if let Some(map) = m.colormap {
            let _ = c.free_colormap(map);
        }
    }
}

fn name_window_pixmap(c: &RustConnection, win: Window) -> Option<(Pixmap, (i32, i32))> {
    let p = c.generate_id().ok()?;
    let named = composite::name_window_pixmap(c, win, p).ok()?;
    let size = c.get_geometry(p).ok()?.reply();
    named.check().ok()?;
    let g = size.ok()?;
    Some((p, (g.width.into(), g.height.into())))
}

/// Clamp a copy region `r` to the client pixmap's `real` size so uncopied padding in a freshly
/// allocated `Front` pixmap never paints black strips onto the back target.
fn clamp_copy_area(r: Rect, real: (i32, i32)) -> Option<Rect> {
    r.intersect(Rect::new(0, 0, real.0, real.1))
}

#[cfg(test)]
#[path = "../tests/unit/src/composite__tests.rs"]
mod tests;
