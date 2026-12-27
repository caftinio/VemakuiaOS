//! Sticky, Slow, Bounce and Mouse Keys straight through the X server's keyboard controls (XKB).
//!
//! The controls live as long as the X server does.

use x11rb::protocol::xkb::{self, AXOption, BoolCtrl, Control, VMod};
use x11rb::protocol::xproto::ModMask;

use crate::sys_backends::A11yKeyboardState;

type AnyError = Box<dyn std::error::Error>;

const USE_CORE_KEYBOARD: xkb::DeviceSpec = 0x100;

/// The control behind a switch, by the name the settings page uses.
fn control_of(prop: &str) -> Option<BoolCtrl> {
    Some(match prop {
        "/StickyKeys" => BoolCtrl::STICKY_KEYS,
        "/SlowKeys" => BoolCtrl::SLOW_KEYS,
        "/BounceKeys" => BoolCtrl::BOUNCE_KEYS,
        "/MouseKeys" => BoolCtrl::MOUSE_KEYS,
        _ => return None,
    })
}

fn connect(display: Option<&str>) -> Result<x11rb::rust_connection::RustConnection, AnyError> {
    let (conn, _) = x11rb::connect(display)?;
    if !xkb::use_extension(&conn, 1, 0)?.reply()?.supported {
        return Err("the X server has no XKB".into());
    }
    Ok(conn)
}

pub fn read() -> Option<A11yKeyboardState> {
    read_on(None).ok()
}

fn read_on(display: Option<&str>) -> Result<A11yKeyboardState, AnyError> {
    let on = xkb::get_controls(&connect(display)?, USE_CORE_KEYBOARD)?.reply()?.enabled_controls;
    Ok(A11yKeyboardState {
        sticky_keys: on.contains(BoolCtrl::STICKY_KEYS),
        slow_keys: on.contains(BoolCtrl::SLOW_KEYS),
        bounce_keys: on.contains(BoolCtrl::BOUNCE_KEYS),
        mouse_keys: on.contains(BoolCtrl::MOUSE_KEYS),
        until_sign_out: true,
    })
}

pub fn set(prop: &str, on: bool) -> Result<(), String> {
    set_on(None, prop, on).map_err(|e| format!("Keyboard controls: {e}"))
}

fn set_on(display: Option<&str>, prop: &str, on: bool) -> Result<(), AnyError> {
    let mut which = control_of(prop).ok_or("unknown switch")?;
    if on && which == BoolCtrl::MOUSE_KEYS {
        // Crawls at one pixel per step without it. On by default, so it stays when the keys go off.
        which |= BoolCtrl::MOUSE_KEYS_ACCEL;
    }
    let conn = connect(display)?;
    let now = xkb::get_controls(&conn, USE_CORE_KEYBOARD)?.reply()?;
    let (mods, vmods) = (ModMask::default(), VMod::default());
    let (ax, off) = (AXOption::default(), BoolCtrl::default());
    // `which` is the only thing that changes, every other value is masked out.
    xkb::set_controls(
        &conn, USE_CORE_KEYBOARD, mods, mods, mods, mods, vmods, vmods, vmods, vmods,
        now.mouse_keys_dflt_btn, now.groups_wrap, ax, which, if on { which } else { off }, Control::default(),
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, off, off, ax, ax, &now.per_key_repeat,
    )?
    .check()?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/src/accessx__tests.rs"]
mod tests;
