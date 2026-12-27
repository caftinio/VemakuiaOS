// Tests moved from src/events.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::geom::frame_origin;

#[test]
fn client_message_coordinates_are_bounded() {
    assert_eq!(coord(0), 0);
    assert_eq!(coord(1234), 1234);
    assert_eq!(coord((-50i32) as u32), -50);
    assert_eq!(coord(u32::MAX), -1);
    assert_eq!(coord(0x7fff_ffff), MAX_DIM);
    assert_eq!(coord(0x8000_0000), -MAX_DIM);
    // The frame origin math right after it must stay in range for every gravity.
    let e = Extents { left: 2, right: 2, top: 62, bottom: 2 };
    for g in 0..=10u8 {
        for v in [0u32, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
            let (x, y) = frame_origin(coord(v), coord(v), Gravity::from(g), e);
            assert!(x.abs() <= MAX_DIM + 100 && y.abs() <= MAX_DIM + 100);
        }
    }
}

fn configure(window: Window) -> Event {
    Event::ConfigureNotify(x11rb::protocol::xproto::ConfigureNotifyEvent { window, ..Default::default() })
}

#[test]
fn a_dragged_windows_echoes_do_not_break_a_motion_burst() {
    let root = 1;
    assert!(keeps_motion_burst(&configure(42), root));
    assert!(keeps_motion_burst(&Event::Expose(Default::default()), root));
    assert!(keeps_motion_burst(&Event::EnterNotify(Default::default()), root));
    assert!(keeps_motion_burst(&Event::LeaveNotify(Default::default()), root));
    assert!(keeps_motion_burst(&Event::PropertyNotify(Default::default()), root));
    // The user and the clients see the real pointer first.
    assert!(!keeps_motion_burst(&configure(root), root), "a screen change");
    assert!(!keeps_motion_burst(&Event::ButtonRelease(Default::default()), root));
    assert!(!keeps_motion_burst(&Event::ButtonPress(Default::default()), root));
    assert!(!keeps_motion_burst(&Event::KeyPress(Default::default()), root));
    assert!(!keeps_motion_burst(&Event::UnmapNotify(Default::default()), root));
    assert!(!keeps_motion_burst(&Event::DestroyNotify(Default::default()), root));
    assert!(!keeps_motion_burst(&Event::ConfigureRequest(Default::default()), root));
}

/// The motion part of `drain_events`: how many motions are applied for `events`.
fn applied(events: &[Event], dragging: bool) -> Vec<i16> {
    let (mut held, mut out) = (None, Vec::new());
    for e in events {
        match e {
            Event::MotionNotify(m) => held = Some(m.root_x),
            e if dragging && keeps_motion_burst(e, 1) => {}
            _ => out.extend(held.take()),
        }
    }
    out.extend(held.take()); // queue empty
    out
}

#[test]
fn motion_is_coalesced_across_echoes_while_dragging() {
    let motion = |x| Event::MotionNotify(MotionNotifyEvent { root_x: x, ..Default::default() });
    let echo = [configure(42), Event::Expose(Default::default()), Event::EnterNotify(Default::default())];
    let mut burst = Vec::new();
    for x in 0..32 {
        burst.push(motion(x));
        burst.push(echo[x as usize % 3].clone());
    }
    assert_eq!(applied(&burst, true), [31], "one motion for the whole burst");
    assert_eq!(applied(&burst, false).len(), 32, "outside a drag every event still sees the pointer first");
    // The release lands on the newest pointer position: the motion before it is applied first.
    burst.push(motion(99));
    burst.push(Event::ButtonRelease(Default::default()));
    assert_eq!(applied(&burst, true), [99]);
    // Real drain_events uses exactly this filter.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/events.rs"));
    assert!(src.contains("if !(self.drag.is_some() && keeps_motion_burst(&e, self.x.root)) {"));
}
