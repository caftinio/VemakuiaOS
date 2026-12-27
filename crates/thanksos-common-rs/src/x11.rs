//! X11 helpers (`x11rb`) and compile-time leak-proof RAII keyboard/pointer grab guards.
//!
//! Any X11 keyboard or pointer grab taken via [`KeyboardGrabGuard`] or
//! [`PointerGrabGuard`] is automatically released in `Drop`, even across early
//! returns or panics.

use crate::{config, paths};
use std::env;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as RandrExt;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as XprotoExt, EventMask, GrabMode, GrabStatus,
    Window,
};
use x11rb::CURRENT_TIME;

/// Screen rectangle `(x, y, width, height)` in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Abstract X11 grab backend implemented for `x11rb::connection::Connection` and
/// mockable in unit tests.
pub trait X11GrabBackend {
    type Error: std::fmt::Debug;

    fn grab_keyboard_raw(&self, window: Window, owner_events: bool) -> Result<GrabStatus, Self::Error>;
    fn ungrab_keyboard_raw(&self) -> Result<(), Self::Error>;

    fn grab_pointer_raw(
        &self,
        window: Window,
        owner_events: bool,
        event_mask: EventMask,
    ) -> Result<GrabStatus, Self::Error>;
    fn ungrab_pointer_raw(&self) -> Result<(), Self::Error>;
}

impl<C: Connection> X11GrabBackend for C {
    type Error = x11rb::errors::ConnectionError;

    fn grab_keyboard_raw(&self, window: Window, owner_events: bool) -> Result<GrabStatus, Self::Error> {
        let cookie = self.grab_keyboard(
            owner_events,
            window,
            CURRENT_TIME,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        )?;
        match cookie.reply() {
            Ok(reply) => Ok(reply.status),
            Err(x11rb::errors::ReplyError::ConnectionError(e)) => Err(e),
            Err(x11rb::errors::ReplyError::X11Error(_)) => Ok(GrabStatus::NOT_VIEWABLE),
        }
    }

    fn ungrab_keyboard_raw(&self) -> Result<(), Self::Error> {
        self.ungrab_keyboard(CURRENT_TIME)?;
        self.flush()?;
        Ok(())
    }

    fn grab_pointer_raw(
        &self,
        window: Window,
        owner_events: bool,
        event_mask: EventMask,
    ) -> Result<GrabStatus, Self::Error> {
        let cookie = self.grab_pointer(
            owner_events,
            window,
            event_mask,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            CURRENT_TIME,
        )?;
        match cookie.reply() {
            Ok(reply) => Ok(reply.status),
            Err(x11rb::errors::ReplyError::ConnectionError(e)) => Err(e),
            Err(x11rb::errors::ReplyError::X11Error(_)) => Ok(GrabStatus::NOT_VIEWABLE),
        }
    }

    fn ungrab_pointer_raw(&self) -> Result<(), Self::Error> {
        self.ungrab_pointer(CURRENT_TIME)?;
        self.flush()?;
        Ok(())
    }
}

/// RAII guard for an X11 keyboard grab. Automatically ungrabs in `Drop`.
pub struct KeyboardGrabGuard<'a, B: X11GrabBackend> {
    backend: &'a B,
    active: bool,
}

impl<'a, B: X11GrabBackend> KeyboardGrabGuard<'a, B> {
    /// Attempt to grab the keyboard on `window`.
    /// Returns `Ok(Some(guard))` on `GrabStatus::SUCCESS`, `Ok(None)` if grab was refused.
    pub fn acquire(
        backend: &'a B,
        window: Window,
        owner_events: bool,
    ) -> Result<Option<Self>, B::Error> {
        let status = backend.grab_keyboard_raw(window, owner_events)?;
        if status == GrabStatus::SUCCESS {
            Ok(Some(Self {
                backend,
                active: true,
            }))
        } else {
            Ok(None)
        }
    }

    /// Explicitly release the grab before leaving scope.
    pub fn release(mut self) {
        if self.active {
            let _ = self.backend.ungrab_keyboard_raw();
            self.active = false;
        }
    }
}

impl<B: X11GrabBackend> Drop for KeyboardGrabGuard<'_, B> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.backend.ungrab_keyboard_raw();
            self.active = false;
        }
    }
}

/// RAII guard for an X11 pointer grab. Automatically ungrabs in `Drop`.
pub struct PointerGrabGuard<'a, B: X11GrabBackend> {
    backend: &'a B,
    active: bool,
}

impl<'a, B: X11GrabBackend> PointerGrabGuard<'a, B> {
    /// Attempt to grab the pointer on `window`.
    /// Returns `Ok(Some(guard))` on `GrabStatus::SUCCESS`, `Ok(None)` if grab was refused.
    pub fn acquire(
        backend: &'a B,
        window: Window,
        owner_events: bool,
        event_mask: EventMask,
    ) -> Result<Option<Self>, B::Error> {
        let status = backend.grab_pointer_raw(window, owner_events, event_mask)?;
        if status == GrabStatus::SUCCESS {
            Ok(Some(Self {
                backend,
                active: true,
            }))
        } else {
            Ok(None)
        }
    }

    /// Explicitly release the grab before leaving scope.
    pub fn release(mut self) {
        if self.active {
            let _ = self.backend.ungrab_pointer_raw();
            self.active = false;
        }
    }
}

impl<B: X11GrabBackend> Drop for PointerGrabGuard<'_, B> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.backend.ungrab_pointer_raw();
            self.active = false;
        }
    }
}

/// Check whether an EWMH compositing manager owns `_NET_WM_CM_S<screen_num>`.
pub fn compositor_running<C: Connection>(conn: &C, screen_num: usize) -> bool {
    let atom_name = format!("_NET_WM_CM_S{screen_num}");
    let Ok(atom_cookie) = conn.intern_atom(false, atom_name.as_bytes()) else {
        return false;
    };
    let Ok(atom_reply) = atom_cookie.reply() else {
        return false;
    };
    let Ok(owner_cookie) = conn.get_selection_owner(atom_reply.atom) else {
        return false;
    };
    owner_cookie
        .reply()
        .map(|r| r.owner != x11rb::NONE)
        .unwrap_or(false)
}

/// Property that marks a self-managed (override-redirect) window as part of the shell: while one is
/// mapped, `thanksos-wm` keeps fullscreen windows below the taskbar.
pub const SHELL_POPUP_ATOM: &str = "_THANKSOS_SHELL_POPUP";

/// Set [`SHELL_POPUP_ATOM`]. Call before the window is mapped.
pub fn mark_shell_popup<C: Connection>(conn: &C, win: Window) {
    let atom = conn.intern_atom(false, SHELL_POPUP_ATOM.as_bytes()).ok().and_then(|c| c.reply().ok());
    if let Some(a) = atom {
        let data = 1u32.to_ne_bytes();
        let _ = conn.change_property(
            x11rb::protocol::xproto::PropMode::REPLACE,
            win,
            a.atom,
            AtomEnum::CARDINAL,
            32,
            1,
            &data,
        );
    }
}

/// Query `_NET_WORKAREA` on `root`, falling back to `fallback`.
pub fn workarea<C: Connection>(conn: &C, root: Window, fallback: Rect) -> Rect {
    let Ok(atom_cookie) = conn.intern_atom(false, b"_NET_WORKAREA") else {
        return fallback;
    };
    let Ok(atom_reply) = atom_cookie.reply() else {
        return fallback;
    };
    let Ok(prop_cookie) = conn.get_property(false, root, atom_reply.atom, AtomEnum::CARDINAL, 0, 4)
    else {
        return fallback;
    };
    let Ok(reply) = prop_cookie.reply() else {
        return fallback;
    };
    let Some(mut vals) = reply.value32() else {
        return fallback;
    };
    let (Some(x), Some(y), Some(w), Some(h)) = (vals.next(), vals.next(), vals.next(), vals.next())
    else {
        return fallback;
    };
    if w > 0 && h > 0 {
        Rect {
            x: x as i32,
            y: y as i32,
            width: w as i32,
            height: h as i32,
        }
    } else {
        fallback
    }
}

/// Query the primary monitor's geometry and name via RandR, falling back to full root screen.
pub fn primary_monitor<C: Connection>(
    conn: &C,
    root: Window,
    fallback: Rect,
) -> (Rect, Option<String>) {
    let primary_out = conn
        .randr_get_output_primary(root)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.output)
        .unwrap_or(x11rb::NONE);
    if primary_out != x11rb::NONE {
        if let Ok(Ok(info)) = conn
            .randr_get_output_info(primary_out, CURRENT_TIME)
            .map(|c| c.reply())
        {
            let name = String::from_utf8_lossy(&info.name).into_owned();
            if info.crtc != x11rb::NONE {
                if let Ok(Ok(crtc)) = conn
                    .randr_get_crtc_info(info.crtc, CURRENT_TIME)
                    .map(|c| c.reply())
                {
                    if crtc.width > 0 && crtc.height > 0 {
                        return (
                            Rect {
                                x: i32::from(crtc.x),
                                y: i32::from(crtc.y),
                                width: i32::from(crtc.width),
                                height: i32::from(crtc.height),
                            },
                            Some(name),
                        );
                    }
                }
            }
        }
    }
    (fallback, None)
}

fn parse_first_scale_number(text: &str) -> Option<f64> {
    // Split on `;` and whitespace only — never `,`, because non-English locales (e.g. uk_UA, de_DE)
    // can produce comma decimal separators like `1,5;1,5`.
    for token in text.split([';', ' ', '\t']) {
        if token.is_empty() {
            continue;
        }
        let val_str = token.rsplit_once('=').map(|(_, v)| v).unwrap_or(token);
        let normalized = if val_str.contains(',') && !val_str.contains('.') {
            std::borrow::Cow::Owned(val_str.replace(',', "."))
        } else {
            std::borrow::Cow::Borrowed(val_str)
        };
        if let Ok(v) = normalized.parse::<f64>() {
            if v.is_finite() && v > 0.0 {
                return Some(v);
            }
        }
    }
    None
}

/// Determine the desktop scale factor for `app` (matching `thanksos_common.scale.app_scale`):
/// `$<APP>_SCALE` -> `THANKSOS_SCALE_FACTOR` -> `THANKSOS_SCALE` -> `QT_SCREEN_SCALE_FACTORS` ->
/// `QT_SCALE_FACTOR` -> `GDK_SCALE` * `GDK_DPI_SCALE` (without letting a bare `GDK_SCALE=1`
/// mask `scale.json`) -> `~/.config/thanksos/shell/scale.json` -> `1.0`. Clamped to `1.0..=4.0`.
pub fn app_scale(app: &str) -> f64 {
    let vars = [
        paths::env_name(app, "SCALE"),
        "THANKSOS_SCALE_FACTOR".to_string(),
        "THANKSOS_SCALE".to_string(),
        "QT_SCREEN_SCALE_FACTORS".to_string(),
        "QT_SCALE_FACTOR".to_string(),
    ];
    for var in &vars {
        if let Ok(raw) = env::var(var) {
            if let Some(v) = parse_first_scale_number(&raw) {
                return v.clamp(1.0, 4.0);
            }
        }
    }
    let gdk_scale = env::var("GDK_SCALE")
        .ok()
        .and_then(|raw| parse_first_scale_number(&raw));
    let gdk_dpi = env::var("GDK_DPI_SCALE")
        .ok()
        .and_then(|raw| parse_first_scale_number(&raw));
    if let Some(gs) = gdk_scale {
        let combined = (gs * gdk_dpi.unwrap_or(1.0)).clamp(1.0, 4.0);
        if gdk_dpi.is_some() || (combined - 1.0).abs() > 0.01 {
            return combined;
        }
    } else if let Some(gd) = gdk_dpi {
        if (gd - 1.0).abs() > 0.01 {
            return gd.clamp(1.0, 4.0);
        }
    }
    // Shell scale.json fallback
    crate::monitor_scale::shell_scale_of(&config::read(&paths::shell_file("scale.json"))).unwrap_or(1.0)
}

/// X11 ClientMessage atom sent to root so `thanksos-wm` switches the cursor to the animated
/// Windows-style `AppStarting` (arrow + spinner) cursor until the new window maps or times out.
pub const ATOM_APP_STARTING: &str = "_THANKSOS_APP_STARTING";

/// Recommended `AppStarting` busy-cursor timeout (in milliseconds) for a launched command or app ID.
/// `thanksos-wm` always cancels the cursor earlier the instant a new non-shell window maps.
pub fn app_starting_timeout_ms(cmd_or_id: &str) -> u32 {
    let low = cmd_or_id.to_ascii_lowercase();
    let base = low.rsplit('/').next().unwrap_or(&low);
    if base.contains("steam") {
        25_000
    } else if base.contains("epic")
        || base.contains("resolve")
        || base.contains("lutris")
        || base.contains("heroic")
        || base.contains("bottles")
        || base.contains("blender")
        || base.contains("gimp")
        || base.contains("libreoffice")
        || base.contains("soffice")
        || base.contains("discord")
        || base.contains("obs")
        || base.contains("code")
        || base.contains("firefox")
        || base.contains("chrom")
        || base.contains("brave")
        || base.contains("flatpak")
    {
        15_000
    } else {
        6_000
    }
}

/// Signal `thanksos-wm` on an existing X11 connection to show the animated `AppStarting` cursor.
pub fn notify_app_starting_on<C: Connection>(conn: &C, root: Window, timeout_ms: u32) {
    let Ok(cookie) = conn.intern_atom(false, ATOM_APP_STARTING.as_bytes()) else {
        return;
    };
    let Ok(rep) = cookie.reply() else {
        return;
    };
    if rep.atom == x11rb::NONE {
        return;
    }
    let ms = timeout_ms.clamp(500, 30_000);
    let ev = ClientMessageEvent::new(32, root, rep.atom, [ms, 0, 0, 0, 0]);
    let _ = conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    );
    let _ = conn.flush();
}

/// Signal `thanksos-wm` on the active `DISPLAY` to show the animated `AppStarting` cursor.
/// Fire-and-forget: silently no-ops when headless/offscreen or when no X server is reachable.
pub fn notify_app_starting(timeout_ms: u32) {
    if env::var("QT_QPA_PLATFORM").is_ok_and(|v| v == "offscreen") {
        return;
    }
    if env::var("DISPLAY").map_or(true, |d| d.trim().is_empty()) {
        return;
    }
    if let Ok((conn, screen_num)) = x11rb::rust_connection::RustConnection::connect(None) {
        let root = conn.setup().roots[screen_num].root;
        notify_app_starting_on(&conn, root, timeout_ms);
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/x11__tests.rs"]
mod tests;
