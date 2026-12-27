//! Per-tick X11 event drain policy for the File Explorer main loop.
//!
//! The main window is created with `BackPixmap::NONE`, so on an uncomposited X server any
//! area uncovered by a moving override-redirect window (the file drag ghost, popups) keeps
//! the stale pixels of that window until Explorer blits its backbuffer again. Two rules keep
//! that blit immediate:
//!
//! 1. `Expose` / `NoExposure` / `GraphicsExposure` never flush the coalesced `MotionNotify`.
//!    Flushing motion runs `handle_motion`, which during a file drag moves the ghost (queueing
//!    a fresh `Expose`) and performs X11 round-trips (buffering yet more events). Doing that on
//!    every `Expose` kept the drain loop alive for the whole drag without ever presenting.
//! 2. An `Expose` on the main window is answered straight from the already rendered
//!    backbuffer (`present_rect`) unless a full re-render is pending anyway.
//!
//! A per-tick event budget bounds the drain so redraw/present always gets a turn even under
//! a sustained high-rate pointer stream.

use x11rb::protocol::xproto::Window;
use x11rb::protocol::Event;

/// Maximum number of X11 events handled before the loop yields to motion handling and redraw.
pub const DRAIN_BUDGET: usize = 256;

/// Coalesces `MotionNotify` across a single drain pass and counts the pass's event budget.
#[derive(Debug)]
pub struct MotionCoalescer<M> {
    pending: Option<M>,
    handled: usize,
    budget: usize,
}

impl<M> MotionCoalescer<M> {
    pub fn new(budget: usize) -> Self {
        Self { pending: None, handled: 0, budget: budget.max(1) }
    }

    /// `true` once this pass has handled its whole budget; the caller should stop draining.
    pub fn budget_exhausted(&self) -> bool {
        self.handled >= self.budget
    }

    /// Account for one event about to be handled.
    pub fn count(&mut self) {
        self.handled += 1;
    }

    /// Replace the pending motion with a newer sample.
    pub fn push_motion(&mut self, m: M) {
        self.pending = Some(m);
    }

    /// Called for every non-motion event: returns the pending motion when `ev` is order
    /// sensitive (buttons, keys, focus, client messages...) and must observe the latest
    /// pointer position first. Exposure events keep the motion coalesced.
    pub fn before_event(&mut self, ev: &Event) -> Option<M> {
        if flushes_pending_motion(ev) {
            self.pending.take()
        } else {
            None
        }
    }

    /// The motion still pending at the end of the pass (handled exactly once per pass).
    pub fn take_final(&mut self) -> Option<M> {
        self.pending.take()
    }
}

/// Whether `ev` must see the coalesced pointer motion applied before it is handled.
pub fn flushes_pending_motion(ev: &Event) -> bool {
    !matches!(
        ev,
        Event::Expose(_) | Event::NoExposure(_) | Event::GraphicsExposure(_) | Event::MotionNotify(_)
    )
}

/// What to do with an `Expose` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExposeAction {
    /// Blit this rectangle of the main window's backbuffer right now.
    PresentRect { x: i32, y: i32, w: i32, h: i32 },
    /// Repaint the drag ghost from its own backbuffer.
    RepaintGhost,
    /// Schedule a full render (backbuffer not ready or a render is already pending).
    Redraw,
    /// Nothing to do (hidden window).
    Ignore,
}

/// Decide how to answer an `Expose` on `window`.
///
/// `frame_ready` means the backbuffer holds a complete, current frame for the window size
/// (the window has been mapped and presented at least once).
pub fn expose_action(
    window: Window,
    rect: (i32, i32, i32, i32),
    main_win: Window,
    ghost_win: Option<Window>,
    visible: bool,
    need_redraw: bool,
    frame_ready: bool,
) -> ExposeAction {
    if ghost_win == Some(window) {
        return ExposeAction::RepaintGhost;
    }
    if !visible {
        return ExposeAction::Ignore;
    }
    if window == main_win && frame_ready && !need_redraw {
        let (x, y, w, h) = rect;
        return ExposeAction::PresentRect { x, y, w, h };
    }
    ExposeAction::Redraw
}

#[cfg(test)]
#[path = "../tests/unit/src/event_drain__tests.rs"]
mod tests;
