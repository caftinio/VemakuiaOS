//! Spring-mass window motion: snap, maximize, restore and keyboard tiling glide instead of jumping.
//!
//! Every animated value is a damped harmonic oscillator `a = -k (x - target) - c v`, stepped with its
//! exact closed-form solution, so any frame time (a 4000 Hz tick or a 250 ms stall) gives the same curve
//! and nothing can ever blow up. A window is one [`RectSpring`] (x, y, w, h) plus an optional appear
//! spring (scale and fade of the open pop-in, only drawn for windows the WM already composites).
//!
//! The world is only stepped while something moves: the moment every axis of a window is within half a
//! pixel of its target and slower than 4 px/s it is put exactly on its integer target and leaves the
//! active set. With nothing active [`PhysicsWorld::next_frame`] is `None` and the main loop sleeps in
//! `poll(2)` without a timer, exactly as without physics. With the setting `off` nothing is ever added.
//!
//! Every body is paced by the refresh period of the output it is shown on (a window on a 60 Hz
//! monitor glides at 60 Hz while one on a 1024 Hz monitor glides at 1024 Hz); bodies with the same
//! period share one cadence, so mixed outputs never add wake-ups per window.
//!
//! Stepping allocates nothing: bodies live in one vector that keeps its capacity, settled windows are
//! reported through a caller-owned buffer.

use crate::geom::Rect;
use crate::wm::MOVE_PACE_MIN;
use thanksos_common_rs::display_hz;
use std::time::{Duration, Instant};

/// The `window_physics` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhysicsMode {
    /// Instant placement, no animation at all (the default).
    #[default]
    Off,
    /// Crisp springs: (just under) critically damped, no wobble, a visible ~240 ms glide.
    Springs,
    /// Elastic: underdamped, a lively ~6 % overshoot (~320 ms) and momentum carry with edge bounce.
    Elastic,
}

impl PhysicsMode {
    /// `springs`, `elastic`, a few spoken aliases; anything else (and `off`) is [`Self::Off`].
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "springs" | "spring" | "crisp" | "crisp_springs" | "crisp-springs" => Self::Springs,
            "elastic" | "elastic_physics" | "elastic-physics" | "bouncy" => Self::Elastic,
            _ => Self::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Springs => "springs",
            Self::Elastic => "elastic",
        }
    }

    /// Spring constants of the geometry springs; `None` = no animation.
    pub fn params(self) -> Option<SpringParams> {
        match self {
            Self::Off => None,
            Self::Springs => Some(SpringParams::CRISP),
            Self::Elastic => Some(SpringParams::ELASTIC),
        }
    }
}

/// Natural frequency `omega` (rad/s) and damping ratio `zeta` of a unit-mass spring:
/// `k = omega^2`, `c = 2 zeta omega`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub omega: f64,
    pub zeta: f64,
}

impl SpringParams {
    /// Just under critical damping: a silky glide whose overshoot (~2e-7 of the travel) never
    /// reaches a pixel, so it reads as no wobble at all.
    pub const CRISP: Self = Self { omega: 18.0, zeta: 0.98 };
    /// Underdamped: about 6 % overshoot, one soft bounce, then still.
    pub const ELASTIC: Self = Self { omega: 16.5, zeta: 0.66 };
    /// The open pop-in (scale and fade), ~150 ms.
    pub const APPEAR: Self = Self { omega: 34.0, zeta: 1.0 };

    pub fn stiffness(self) -> f64 {
        self.omega * self.omega
    }

    pub fn damping(self) -> f64 {
        2.0 * self.zeta * self.omega
    }
}

/// Distance to the target below which an axis may come to rest (px).
pub const REST_DISTANCE: f64 = 0.5;
/// Speed below which an axis may come to rest (px/s).
pub const REST_SPEED: f64 = 4.0;
/// No axis ever moves faster than this (px/s): a wild throw or a bad sample cannot fling a window away.
pub const MAX_SPEED: f64 = 12_000.0;
/// Longest time one step covers. The solution is exact for any step; this only keeps a window that
/// was frozen for seconds (a stopped process) from finishing the motion on a stale clock.
pub const MAX_STEP: Duration = Duration::from_millis(250);
/// Frame pace while something moves (160 Hz) until a display period is set.
pub const FRAME: Duration = Duration::from_micros(6_250);
/// Slowest frame pace: displays slower than 60 Hz still step the motion at 60 Hz (keeps the curve
/// smooth on 24/30 Hz TVs).
pub const SLOWEST_FRAME: Duration = Duration::from_nanos(16_666_667);
/// Hard safety ceiling on a single animated motion so a misbehaving target/bound pair can never spin forever.
pub const MAX_GLIDE_DURATION: Duration = Duration::from_secs(4);

fn sanitize_finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// One damped axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    pub x: f64,
    pub v: f64,
    pub target: f64,
}

impl Spring1D {
    pub fn new(x: f64, target: f64) -> Self {
        Self { x, v: 0.0, target }
    }

    /// Advance by `dt` seconds with the exact solution of `y'' + 2 zeta omega y' + omega^2 y = 0`,
    /// `y = x - target`. Unconditionally stable: the displacement can only shrink in energy.
    pub fn step(&mut self, p: SpringParams, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if !self.x.is_finite() || !self.target.is_finite() {
            self.target = sanitize_finite(self.target);
            self.settle();
            return;
        }
        let (w, z) = (p.omega.max(1e-3), p.zeta.max(0.0));
        let y0 = self.x - self.target;
        let v0 = sanitize_finite(self.v).clamp(-MAX_SPEED, MAX_SPEED);
        let (y, v) = if (z - 1.0).abs() < 1e-6 {
            let e = (-w * dt).exp();
            let b = v0 + w * y0;
            ((y0 + b * dt) * e, (v0 - w * b * dt) * e)
        } else if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * dt).exp();
            let (s, c) = (wd * dt).sin_cos();
            let y = e * (y0 * c + (v0 + z * w * y0) / wd * s);
            let v = e * (v0 * c - (z * w * v0 + w * w * y0) / wd * s);
            (y, v)
        } else {
            let r = (z * z - 1.0).sqrt();
            let (r1, r2) = (-w * (z - r), -w * (z + r));
            let c2 = (v0 - r1 * y0) / (r2 - r1);
            let c1 = y0 - c2;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };
        if !y.is_finite() || !v.is_finite() {
            self.settle();
            return;
        }
        self.x = self.target + y;
        self.v = sanitize_finite(v).clamp(-MAX_SPEED, MAX_SPEED);
    }

    /// Close enough and slow enough to stop.
    pub fn at_rest(&self, distance: f64, speed: f64) -> bool {
        (self.x - self.target).abs() < distance && self.v.abs() < speed
    }

    /// Put it exactly on the target, still.
    pub fn settle(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }
}

/// A position: two axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    pub fn new(from: (f64, f64), to: (f64, f64)) -> Self {
        Self { x: Spring1D::new(from.0, to.0), y: Spring1D::new(from.1, to.1) }
    }

    pub fn step(&mut self, p: SpringParams, dt: f64) {
        self.x.step(p, dt);
        self.y.step(p, dt);
    }

    pub fn at_rest(&self) -> bool {
        self.x.at_rest(REST_DISTANCE, REST_SPEED) && self.y.at_rest(REST_DISTANCE, REST_SPEED)
    }
}

/// An outer frame rectangle: position and size springs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectSpring {
    pub pos: Spring2D,
    pub size: Spring2D,
}

impl RectSpring {
    pub fn new(from: Rect, to: Rect) -> Self {
        let f = |r: Rect| ((f64::from(r.x), f64::from(r.y)), (f64::from(r.w), f64::from(r.h)));
        let ((fp, fs), (tp, ts)) = (f(from), f(to));
        Self { pos: Spring2D::new(fp, tp), size: Spring2D::new(fs, ts) }
    }

    pub fn step(&mut self, p: SpringParams, dt: f64) {
        self.pos.step(p, dt);
        self.size.step(p, dt);
    }

    pub fn at_rest(&self) -> bool {
        self.pos.at_rest() && self.size.at_rest()
    }

    pub fn settle(&mut self) {
        for a in self.axes_mut() {
            a.settle();
        }
    }

    pub fn retarget(&mut self, to: Rect) {
        self.pos.x.target = f64::from(to.x);
        self.pos.y.target = f64::from(to.y);
        self.size.x.target = f64::from(to.w);
        self.size.y.target = f64::from(to.h);
    }

    /// Where it is now, on whole pixels (sizes at least 1). The edges are rounded, not the sizes, so a
    /// frame held at a workarea edge never shows one pixel past it.
    pub fn current(&self) -> Rect {
        let r = |v: f64| v.round().clamp(-1e6, 1e6) as i32;
        let (x, y) = (r(self.pos.x.x), r(self.pos.y.x));
        let (right, bottom) = (r(self.pos.x.x + self.size.x.x), r(self.pos.y.x + self.size.y.x));
        Rect::new(x, y, (right - x).max(1), (bottom - y).max(1))
    }

    pub fn target(&self) -> Rect {
        let r = |v: f64| v.round() as i32;
        Rect::new(r(self.pos.x.target), r(self.pos.y.target), r(self.size.x.target), r(self.size.y.target))
    }

    fn axes_mut(&mut self) -> [&mut Spring1D; 4] {
        [&mut self.pos.x, &mut self.pos.y, &mut self.size.x, &mut self.size.y]
    }
}

/// Share of the speed a window keeps when it bounces off a workarea edge.
pub const BOUNCE_RESTITUTION: f64 = 0.35;

/// Keep an axis that was inside its range before the step (`was`) inside its range now (`now`): it
/// bounces back softly instead of passing it. Never bounces against a wall that separates the body
/// from its steady-state target (`target_range`).
fn bounce(a: &mut Spring1D, before: f64, was: (f64, f64), now: (f64, f64), target_range: (f64, f64)) {
    let (lo, hi) = now;
    if !a.target.is_finite() || a.target < target_range.0 || a.target > target_range.1 {
        return; // target is outside bounds: bouncing would trap and spin the window forever
    }
    if lo > hi || was.0 > was.1 || before < was.0 - 0.5 || before > was.1 + 0.5 {
        return; // started outside (or no room): never pulled in with a jump
    }
    if a.x < lo {
        a.x = lo;
        a.v = sanitize_finite(a.v).abs() * BOUNCE_RESTITUTION;
    } else if a.x > hi {
        a.x = hi;
        a.v = -sanitize_finite(a.v).abs() * BOUNCE_RESTITUTION;
    }
}

/// One animated window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub id: u32,
    pub rect: RectSpring,
    /// Open pop-in progress, 0 = invisible and small, 1 = shown at full size.
    pub appear: Option<Spring1D>,
    /// The workarea the frame stays inside once it is in it (soft edge bounce).
    pub bounds: Option<Rect>,
    /// When this motion started, used to enforce [`MAX_GLIDE_DURATION`].
    pub started_at: Instant,
    /// Frame pace of this body (the period of the output it is on); `None` = the world's pace.
    pub frame: Option<Duration>,
    /// Cadence grid: when this body's previous frame was due (late wake-ups never add up).
    pub grid: Instant,
    /// The instant the body's state is exact for (the time of its last step).
    pub sim: Instant,
}

impl Body {
    fn step(&mut self, p: SpringParams, dt: f64) {
        let before = self.rect;
        self.rect.step(p, dt);
        if let Some(b) = self.bounds {
            let (bx, by, bw, bh) = (f64::from(b.x), f64::from(b.y), f64::from(b.w), f64::from(b.h));
            // Sizes first (never larger than the workarea), then the edges: a frame that grows and
            // moves at once is held at the edge it would pass, it grows away from it.
            bounce(&mut self.rect.size.x, before.size.x.x, (1.0, bw), (1.0, bw), (1.0, bw));
            bounce(&mut self.rect.size.y, before.size.y.x, (1.0, bh), (1.0, bh), (1.0, bh));
            let (w0, h0) = (before.size.x.x, before.size.y.x);
            let (w, h) = (self.rect.size.x.x, self.rect.size.y.x);
            let (tw, th) = (self.rect.size.x.target, self.rect.size.y.target);
            bounce(&mut self.rect.pos.x, before.pos.x.x, (bx, bx + bw - w0), (bx, bx + bw - w), (bx, bx + bw - tw));
            bounce(&mut self.rect.pos.y, before.pos.y.x, (by, by + bh - h0), (by, by + bh - h), (by, by + bh - th));
        }
        if let Some(a) = self.appear.as_mut() {
            a.step(SpringParams::APPEAR, dt);
        }
    }

    fn at_rest(&self) -> bool {
        self.rect.at_rest() && self.appear.is_none_or(|a| a.at_rest(APPEAR_REST, APPEAR_REST * 8.0))
    }

    fn settle(&mut self) {
        self.rect.settle();
        if let Some(a) = self.appear.as_mut() {
            a.settle();
        }
    }

    /// Scale and opacity of the pop-in, `(1, 1)` when there is none.
    pub fn appearance(&self) -> Appearance {
        self.appear.map_or(Appearance::SHOWN, |a| Appearance::at(a.x))
    }
}

/// Rest threshold of the appear progress (one 8-bit alpha step).
const APPEAR_REST: f64 = 1.0 / 255.0;

/// How a composited window is drawn during its pop-in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Appearance {
    pub scale: f32,
    pub alpha: f32,
}

impl Appearance {
    pub const SHOWN: Self = Self { scale: 1.0, alpha: 1.0 };
    /// Scale at the very start of the pop-in.
    pub const FROM_SCALE: f32 = 0.94;

    /// At progress `t` (0 = start, 1 = shown); overshoot of the progress is cut off.
    pub fn at(t: f64) -> Self {
        let t = t.clamp(0.0, 1.0) as f32;
        Self { scale: Self::FROM_SCALE + (1.0 - Self::FROM_SCALE) * t, alpha: t }
    }

    pub fn is_shown(self) -> bool {
        self == Self::SHOWN
    }
}

/// A frame period usable for pacing: within the display sanity bounds, at most [`SLOWEST_FRAME`]
/// and never faster than [`MOVE_PACE_MIN`] (one `ConfigureWindow` per 125 us at most).
fn usable_frame(period: Duration) -> Option<Duration> {
    let ns = u64::try_from(period.as_nanos()).unwrap_or(u64::MAX);
    display_hz::sane_period_ns(ns).then(|| period.clamp(MOVE_PACE_MIN, SLOWEST_FRAME))
}

/// All windows in motion.
#[derive(Debug, Clone, Default)]
pub struct PhysicsWorld {
    mode: PhysicsMode,
    bodies: Vec<Body>,
    /// Frame pace of bodies without their own (the fastest output).
    frame: Option<Duration>,
    /// Bodies moved by the last [`Self::step`] and still in motion (reused, never shrinks).
    stepped: Vec<u32>,
}

impl PhysicsWorld {
    pub fn new(mode: PhysicsMode) -> Self {
        Self { mode, ..Self::default() }
    }

    pub fn mode(&self) -> PhysicsMode {
        self.mode
    }

    /// Change the setting. Going `off` ends every motion at once: the returned windows have to be put
    /// on their targets now (they are no longer in the world).
    pub fn set_mode(&mut self, mode: PhysicsMode, ended: &mut Vec<u32>) {
        self.mode = mode;
        if mode == PhysicsMode::Off {
            ended.extend(self.bodies.iter().map(|b| b.id));
            self.bodies.clear();
            self.stepped.clear();
        }
    }

    pub fn enabled(&self) -> bool {
        self.mode != PhysicsMode::Off
    }

    /// Something moves: the main loop needs [`Self::next_frame`].
    pub fn is_active(&self) -> bool {
        !self.bodies.is_empty()
    }

    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    pub fn contains(&self, id: u32) -> bool {
        self.bodies.iter().any(|b| b.id == id)
    }

    pub fn body(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.id == id)
    }

    fn body_mut(&mut self, id: u32) -> Option<&mut Body> {
        self.bodies.iter_mut().find(|b| b.id == id)
    }

    /// Default frame pace (160 Hz unless set).
    pub fn frame(&self) -> Duration {
        self.frame.unwrap_or(FRAME)
    }

    fn frame_of(&self, b: &Body) -> Duration {
        b.frame.unwrap_or_else(|| self.frame())
    }

    /// Pace the frames to a display refresh period. Slower than 60 Hz still steps at 60 Hz, faster than
    /// 8000 Hz at 8000 Hz (corrupt periods outside the display sanity bounds fall back to [`FRAME`]).
    pub fn set_frame_period(&mut self, period: Duration) {
        self.frame = usable_frame(period);
    }

    /// Hz convenience (tests, settings): the exact rounded period of `hz`.
    pub fn set_refresh_hz(&mut self, hz: f64) {
        match display_hz::period_from_hz(hz) {
            Some(p) => self.set_frame_period(p),
            None => self.frame = None,
        }
    }

    /// Pace body `id` by `period` (the output it is shown on). A body joins the cadence of another
    /// with the same pace, so windows on one output share every wake-up.
    pub fn set_body_period(&mut self, id: u32, period: Duration) {
        let want = usable_frame(period);
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else { return };
        if self.bodies[i].frame == want {
            return;
        }
        let effective = want.unwrap_or_else(|| self.frame());
        let peer = self
            .bodies
            .iter()
            .find(|o| o.id != id && self.frame_of(o) == effective)
            .map(|o| o.grid);
        let b = &mut self.bodies[i];
        b.frame = want;
        if let Some(grid) = peer {
            b.grid = grid;
        }
    }

    /// Shortest frame pace among the bodies in motion; `None` while nothing moves.
    pub fn min_frame(&self) -> Option<Duration> {
        self.bodies.iter().map(|b| self.frame_of(b)).min()
    }

    /// When the next frame is due; `None` while nothing moves (no timer at all).
    pub fn next_frame(&self) -> Option<Instant> {
        self.bodies.iter().map(|b| b.grid + self.frame_of(b)).min()
    }

    /// Bodies the last [`Self::step`] moved that are still in motion.
    pub fn stepped(&self) -> &[u32] {
        &self.stepped
    }

    /// Glide window `id` from `from` to `to`. A window already in motion keeps where it is and how fast
    /// it goes (only its target changes), so a new hotkey mid-flight never jumps. `velocity` (px/s)
    /// replaces the position speed (a throw). False with the setting `off` or nothing to do.
    pub fn animate(&mut self, id: u32, from: Rect, to: Rect, velocity: Option<(f64, f64)>, now: Instant) -> bool {
        if !self.enabled() {
            return false;
        }
        let clamp_vel = |(vx, vy): (f64, f64)| {
            (sanitize_finite(vx).clamp(-MAX_SPEED, MAX_SPEED), sanitize_finite(vy).clamp(-MAX_SPEED, MAX_SPEED))
        };
        let velocity = velocity.map(clamp_vel);
        if let Some(b) = self.body_mut(id) {
            b.rect.retarget(to);
            if let Some((vx, vy)) = velocity {
                (b.rect.pos.x.v, b.rect.pos.y.v) = (vx, vy);
            }
            return true;
        }
        let moving = velocity.is_some_and(|(vx, vy)| vx.abs() >= REST_SPEED || vy.abs() >= REST_SPEED);
        if from == to && !moving {
            return false;
        }
        let mut rect = RectSpring::new(from, to);
        if let Some((vx, vy)) = velocity {
            rect.pos.x.v = vx;
            rect.pos.y.v = vy;
        }
        let grid = self.join_grid(now);
        self.bodies.push(Body { id, rect, appear: None, bounds: None, started_at: now, frame: None, grid, sim: now });
        true
    }

    /// Start the open pop-in of `id` (shown at `at`). False with the setting `off`.
    pub fn appear(&mut self, id: u32, at: Rect, now: Instant) -> bool {
        if !self.enabled() {
            return false;
        }
        let spring = Spring1D::new(0.0, 1.0);
        if let Some(b) = self.body_mut(id) {
            b.appear = Some(spring);
            return true;
        }
        let grid = self.join_grid(now);
        self.bodies.push(Body {
            id,
            rect: RectSpring::new(at, at),
            appear: Some(spring),
            bounds: None,
            started_at: now,
            frame: None,
            grid,
            sim: now,
        });
        true
    }

    /// Keep window `id` inside `area` once it is in it.
    pub fn set_bounds(&mut self, id: u32, area: Option<Rect>) {
        if let Some(b) = self.body_mut(id) {
            b.bounds = area;
        }
    }

    /// Drop edge-bounce bounds on all active bodies (for example when monitor layout changes).
    pub fn clear_bounds(&mut self) {
        for b in &mut self.bodies {
            b.bounds = None;
        }
    }

    /// Put a window that only fades in (its frame is still) straight at `at`, still: a client moving
    /// its own window during the pop-in is never animated.
    pub fn place(&mut self, id: u32, at: Rect) {
        if let Some(b) = self.body_mut(id) {
            b.rect = RectSpring::new(at, at);
        }
    }

    /// Whether window `id` is only fading in (no frame motion).
    pub fn only_appearing(&self, id: u32) -> bool {
        self.body(id).is_some_and(|b| b.appear.is_some() && b.rect.at_rest())
    }

    /// A new target for a window in motion; false when it is not moving.
    pub fn retarget(&mut self, id: u32, to: Rect) -> bool {
        self.body_mut(id).map(|b| b.rect.retarget(to)).is_some()
    }

    /// Where window `id` is shown now, if it moves.
    pub fn current(&self, id: u32) -> Option<Rect> {
        self.body(id).map(|b| b.rect.current())
    }

    /// Stop window `id` where it is now (grabbed by the user, closed, made fullscreen).
    pub fn cancel(&mut self, id: u32) -> Option<Rect> {
        let at = self.bodies.iter().position(|b| b.id == id)?;
        Some(self.bodies.swap_remove(at).rect.current())
    }

    /// Cadence grid for a body that starts at `now`: the one of a body already in motion at the
    /// default pace (shared wake-ups), else `now`.
    fn join_grid(&self, now: Instant) -> Instant {
        let frame = self.frame();
        self.bodies.iter().find(|b| self.frame_of(b) == frame).map_or(now, |b| b.grid)
    }

    /// Advance every body whose frame is due to `now` (a body due within an eighth of its frame
    /// rides along, so outputs with close cadences share a wake-up). Windows that came to rest are put
    /// exactly on their target, leave the world and are added to `settled`; the others that moved are
    /// listed in [`Self::stepped`]. Nothing is allocated.
    pub fn step(&mut self, now: Instant, settled: &mut Vec<u32>) {
        self.stepped.clear();
        let Some(p) = self.mode.params() else {
            settled.extend(self.bodies.iter().map(|b| b.id));
            self.bodies.clear();
            return;
        };
        let default = self.frame();
        for b in &mut self.bodies {
            let frame = b.frame.unwrap_or(default);
            let due = b.grid + frame;
            if due > now + frame / 8 {
                continue;
            }
            let dt = now.saturating_duration_since(b.sim).min(MAX_STEP);
            b.sim = b.sim.max(now);
            // Phase-locked: a late wake-up does not shift the cadence, a very late one restarts it.
            b.grid = if due <= now { now.checked_sub(frame).map_or(due, |back| due.max(back)) } else { due };
            b.step(p, dt.as_secs_f64());
            let expired = now.saturating_duration_since(b.started_at) >= MAX_GLIDE_DURATION;
            if expired || b.at_rest() {
                b.settle();
                settled.push(b.id);
            } else {
                self.stepped.push(b.id);
            }
        }
        // Settled bodies sit exactly on their target with zero speed, so they are the ones at rest.
        self.bodies.retain(|b| !b.at_rest());
    }
}

// -------------------------------------------------------------------------------------------------
// Throws
// -------------------------------------------------------------------------------------------------

/// How far back the release speed of a drag is measured.
pub const THROW_WINDOW: Duration = Duration::from_millis(60);
/// A pointer that stood still this long before the release throws nothing.
pub const THROW_STILL: Duration = Duration::from_millis(45);
/// Fastest throw (px/s).
pub const MAX_THROW: f64 = 6_000.0;
/// Slowest throw that glides at all (px/s).
pub const MIN_THROW: f64 = 300.0;
/// Time constant of the friction on a free throw: a throw at `v` glides `v * GLIDE_TAU` px.
pub const GLIDE_TAU: f64 = 0.09;

/// Pointer samples kept: the whole [`THROW_WINDOW`] of an 8000 Hz mouse (480) fits.
const SAMPLES: usize = 512;

/// Pointer speed at the end of a drag, from the samples of the last [`THROW_WINDOW`].
///
/// The ring is boxed (16 KiB) and reused: it is allocated once with the WM, never per drag.
#[derive(Debug, Clone)]
pub struct DragVelocity {
    samples: Box<[(f64, f64, Option<Instant>); SAMPLES]>,
    next: usize,
    x11_anchor: Option<(u32, Instant)>,
    last_at: Option<Instant>,
    release_at: Option<Instant>,
}

impl Default for DragVelocity {
    fn default() -> Self {
        Self {
            samples: Box::new([(0.0, 0.0, None); SAMPLES]),
            next: 0,
            x11_anchor: None,
            last_at: None,
            release_at: None,
        }
    }
}

impl DragVelocity {
    /// Forget every sample (in place: no allocation).
    pub fn clear(&mut self) {
        self.samples.fill((0.0, 0.0, None));
        self.next = 0;
        self.x11_anchor = None;
        self.last_at = None;
        self.release_at = None;
    }

    pub fn used_x11(&self) -> bool {
        self.x11_anchor.is_some()
    }

    pub fn push(&mut self, x: i32, y: i32, at: Instant) {
        self.samples[self.next] = (f64::from(x), f64::from(y), Some(at));
        self.next = (self.next + 1) % SAMPLES;
        self.last_at = Some(match self.last_at {
            Some(prev) => prev.max(at),
            None => at,
        });
    }

    fn resolve_x11(&mut self, time_ms: u32, wall_now: Instant) -> Instant {
        if time_ms == 0 {
            return wall_now;
        }
        if let Some((t0, w0)) = self.x11_anchor {
            let delta = time_ms.wrapping_sub(t0);
            if delta <= 60_000 {
                return w0 + Duration::from_millis(u64::from(delta));
            }
        }
        self.x11_anchor = Some((time_ms, wall_now));
        wall_now
    }

    /// Record a pointer sample using the X11 server event timestamp (preserving burst spacing
    /// even when multiple `MotionNotify` events drain together).
    pub fn push_x11(&mut self, x: i32, y: i32, time_ms: u32, wall_now: Instant) {
        let mut at = self.resolve_x11(time_ms, wall_now);
        if let Some(prev) = self.last_at {
            if at <= prev {
                at = if wall_now > prev { wall_now } else { prev + Duration::from_micros(250) };
            }
        }
        self.push(x, y, at);
    }

    /// Map a `ButtonRelease` X11 server timestamp onto the same timebase for stillness checks.
    pub fn note_release_x11(&mut self, time_ms: u32, wall_now: Instant) {
        let mapped = self.resolve_x11(time_ms, wall_now);
        self.release_at = Some(mapped);
    }

    /// Velocity evaluated at the recorded X11 release timestamp (or `wall_now` if none).
    pub fn release_velocity(&self, wall_now: Instant) -> (f64, f64) {
        let at = match (self.release_at, self.last_at) {
            (Some(r), Some(l)) if r < l && self.x11_anchor.is_some() => l,
            (Some(r), _) => r,
            (None, _) => wall_now,
        };
        self.velocity(at)
    }

    /// Least-squares speed (px/s) over the samples of the last [`THROW_WINDOW`] before `now`, at most
    /// [`MAX_THROW`]. Zero with fewer than two samples or a pointer that stopped before the release.
    pub fn velocity(&self, now: Instant) -> (f64, f64) {
        let newest = self.samples.iter().filter_map(|s| s.2).max();
        let Some(newest) = newest.filter(|t| now.saturating_duration_since(*t) <= THROW_STILL) else {
            return (0.0, 0.0);
        };
        let (mut n, mut st, mut sx, mut sy, mut stt, mut stx, mut sty) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &(x, y, at) in self.samples.iter() {
            let Some(at) = at else { continue };
            let age = newest.saturating_duration_since(at);
            if age > THROW_WINDOW || at > newest {
                continue;
            }
            let t = -age.as_secs_f64();
            n += 1.0;
            st += t;
            sx += x;
            sy += y;
            stt += t * t;
            stx += t * x;
            sty += t * y;
        }
        let den = n * stt - st * st;
        if n < 2.0 || den <= 1e-12 {
            return (0.0, 0.0);
        }
        let (vx, vy) = ((n * stx - st * sx) / den, (n * sty - st * sy) / den);
        let speed = vx.hypot(vy);
        if !speed.is_finite() {
            return (0.0, 0.0);
        }
        let k = if speed > MAX_THROW { MAX_THROW / speed } else { 1.0 };
        (vx * k, vy * k)
    }
}

/// Where a window thrown from `outer` at `velocity` comes to rest: carried `v * GLIDE_TAU` px by
/// friction, then kept fully inside `area` (or with its top left corner in it when it is larger).
pub fn glide_target(outer: Rect, velocity: (f64, f64), area: Rect) -> Rect {
    let carry = |v: f64| {
        let v = if v.is_finite() { v.clamp(-MAX_THROW, MAX_THROW) } else { 0.0 };
        (v * GLIDE_TAU).round() as i32
    };
    let (x, y) = (outer.x + carry(velocity.0), outer.y + carry(velocity.1));
    let fit = |p: i32, size: i32, lo: i32, len: i32| p.min(lo + len - size).max(lo);
    Rect { x: fit(x, outer.w, area.x, area.w), y: fit(y, outer.h, area.y, area.h), ..outer }
}

/// Free drag-release momentum: where a window flicked from `outer` at `velocity` comes to rest and
/// the speed it starts with, or `None` when there is no glide (too slow to count, or a mode with no
/// release momentum).
///
/// Only `elastic` carries a released window: the full [`GLIDE_TAU`] distance at the release speed,
/// bouncing softly off the workarea edges. `springs` and `off` leave a dropped window exactly where
/// the pointer let go of it: no carry and no pull back inside the workarea, so a window can be slid
/// partly off-screen or placed precisely. Snap, tile, maximize and restore still glide on springs.
pub fn flick(mode: PhysicsMode, outer: Rect, velocity: (f64, f64), area: Rect) -> Option<(Rect, (f64, f64))> {
    if !is_throw(velocity) {
        return None;
    }
    match mode {
        PhysicsMode::Off | PhysicsMode::Springs => None,
        PhysicsMode::Elastic => Some((glide_target(outer, velocity, area), velocity)),
    }
}

/// True when a release speed is worth a glide.
pub fn is_throw(velocity: (f64, f64)) -> bool {
    let speed = velocity.0.hypot(velocity.1);
    speed.is_finite() && speed >= MIN_THROW
}

#[cfg(test)]
#[path = "../tests/unit/src/physics__tests.rs"]
mod tests;
