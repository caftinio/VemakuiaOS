// Tests moved from src/event_drain.rs (module `tests`). Compiled only in test builds.
use super::*;
use x11rb::protocol::xproto::{ButtonPressEvent, ExposeEvent, MotionNotifyEvent};

const MAIN: Window = 0x0040_0001;
const GHOST: Window = 0x0040_0099;

fn motion(x: i16) -> Event {
    Event::MotionNotify(MotionNotifyEvent { event: MAIN, event_x: x, event_y: 10, root_x: x, root_y: 10, ..Default::default() })
}

fn expose(window: Window, x: u16, count: u16) -> Event {
    Event::Expose(ExposeEvent { window, x, y: 5, width: 120, height: 36, count, ..Default::default() })
}

/// What one simulated drain pass did, mirroring the real main loop step for step.
#[derive(Default, Debug)]
struct Pass {
    /// `handle_motion` calls (each one moves the drag ghost while a file drag is active).
    ghost_moves: Vec<i16>,
    /// `present_rect` blits answered straight from the backbuffer.
    presents: Vec<(i32, i32, i32, i32)>,
    ghost_repaints: usize,
    redraw: bool,
    consumed: usize,
}

fn run_pass(queue: &mut std::collections::VecDeque<Event>, need_redraw: bool, budget: usize) -> Pass {
    let mut out = Pass { redraw: need_redraw, ..Default::default() };
    let mut mc: MotionCoalescer<i16> = MotionCoalescer::new(budget);
    while !mc.budget_exhausted() {
        let Some(ev) = queue.pop_front() else { break };
        mc.count();
        out.consumed += 1;
        match ev {
            Event::MotionNotify(m) => mc.push_motion(m.event_x),
            other => {
                if let Some(x) = mc.before_event(&other) {
                    out.ghost_moves.push(x);
                }
                if let Event::Expose(e) = other {
                    let rect = (i32::from(e.x), i32::from(e.y), i32::from(e.width), i32::from(e.height));
                    match expose_action(e.window, rect, MAIN, Some(GHOST), true, out.redraw, true) {
                        ExposeAction::PresentRect { x, y, w, h } => out.presents.push((x, y, w, h)),
                        ExposeAction::RepaintGhost => out.ghost_repaints += 1,
                        ExposeAction::Redraw => out.redraw = true,
                        ExposeAction::Ignore => {}
                    }
                }
            }
        }
    }
    if let Some(x) = mc.take_final() {
        out.ghost_moves.push(x);
    }
    out
}

#[test]
fn interleaved_motion_and_expose_move_ghost_once_and_present_every_expose() {
    // A drag across the window: every ghost move uncovers a strip of the main window.
    let mut q: std::collections::VecDeque<Event> = (0..40)
        .flat_map(|i| [motion(i * 10), expose(MAIN, (i * 10) as u16, 0)])
        .collect();
    let pass = run_pass(&mut q, false, DRAIN_BUDGET);
    assert!(q.is_empty());
    // The ghost is moved exactly once, to the newest pointer sample — not once per Expose.
    assert_eq!(pass.ghost_moves, vec![390]);
    // Every uncovered strip is blitted from the backbuffer immediately, no re-render.
    assert_eq!(pass.presents.len(), 40);
    assert_eq!(pass.presents[0], (0, 5, 120, 36));
    assert!(!pass.redraw);
}

#[test]
fn order_sensitive_events_still_see_latest_motion_first() {
    let mut q: std::collections::VecDeque<Event> = [
        motion(5),
        expose(MAIN, 0, 0),
        motion(7),
        Event::ButtonPress(ButtonPressEvent { event: MAIN, ..Default::default() }),
        motion(9),
    ]
    .into_iter()
    .collect();
    let pass = run_pass(&mut q, false, DRAIN_BUDGET);
    // Flushed once before the button (latest sample 7), once at the end (9).
    assert_eq!(pass.ghost_moves, vec![7, 9]);
    assert_eq!(pass.presents.len(), 1);
}

#[test]
fn expose_during_pending_render_defers_to_full_redraw() {
    let mut q: std::collections::VecDeque<Event> = [expose(MAIN, 0, 0)].into_iter().collect();
    let pass = run_pass(&mut q, true, DRAIN_BUDGET);
    assert!(pass.presents.is_empty());
    assert!(pass.redraw);
}

#[test]
fn ghost_expose_repaints_ghost_not_main_window() {
    let mut q: std::collections::VecDeque<Event> = [expose(GHOST, 0, 0)].into_iter().collect();
    let pass = run_pass(&mut q, false, DRAIN_BUDGET);
    assert_eq!(pass.ghost_repaints, 1);
    assert!(pass.presents.is_empty());
    assert!(!pass.redraw);
}

#[test]
fn endless_event_stream_is_bounded_per_pass() {
    // A 1000 Hz+ pointer stream that never lets the queue run dry.
    let mut q: std::collections::VecDeque<Event> = (0..10_000)
        .flat_map(|i| [motion((i % 2000) as i16), expose(MAIN, 0, 0)])
        .collect();
    let pass = run_pass(&mut q, false, DRAIN_BUDGET);
    assert_eq!(pass.consumed, DRAIN_BUDGET);
    assert_eq!(pass.ghost_moves.len(), 1);
    assert!(!q.is_empty(), "the rest waits for the next pass, after redraw/present");
}

#[test]
fn expose_before_first_frame_or_hidden() {
    assert_eq!(
        expose_action(MAIN, (0, 0, 10, 10), MAIN, None, true, false, false),
        ExposeAction::Redraw
    );
    assert_eq!(
        expose_action(MAIN, (0, 0, 10, 10), MAIN, None, false, false, true),
        ExposeAction::Ignore
    );
}

#[test]
fn only_exposure_events_keep_motion_coalesced() {
    assert!(!flushes_pending_motion(&expose(MAIN, 0, 0)));
    assert!(!flushes_pending_motion(&motion(1)));
    assert!(flushes_pending_motion(&Event::ButtonPress(ButtonPressEvent::default())));
}
