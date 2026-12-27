//! `thanksos-taskmgr-rs`: 1:1 Native Rust Task Manager matching C++/Qt6 `thanksos-taskmgr`
//! at 200% HiDPI with zero uncomposited X11 flicker, zero dotted-zero monospace,
//! lazy NVML GPU telemetry, and `<= 5 MB` hidden anonymous footprint (plus ~22 MB for the
//! NVIDIA driver library while an NVIDIA primary display GPU keeps its history in the tray).

mod bus;
mod dialogs;
mod memtools;
pub mod proc_tree;
mod trim;
mod nvml;
mod render;
mod telemetry;
mod theme_tm;
mod tray;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use thanksos_common_rs::cli::{KeySpec, KeyTable};
use thanksos_common_rs::clipboard::ClipboardManager;
use thanksos_common_rs::context_menu::{
    save_menu_png_themed, show_context_menu_with_expose, show_menubar_menu_with_tick,
    show_popup_with_tick, MenuItem, MenuMark, MenuOutcome, PopupHostEvent,
};
use thanksos_common_rs::i18n::{self, t, MsgKey};
use thanksos_common_rs::icon_loader::IconLoader;
use thanksos_common_rs::ipc::{self, AskResult, InstanceLock, LineServer};
use thanksos_common_rs::monitor_scale::WindowScale;
use thanksos_common_rs::paths;
use thanksos_common_rs::protected;
use thanksos_common_rs::session;
use thanksos_common_rs::shm_surface::{
    self, detect_scale_strict, PhysicalKeys, ShmSurface, XK_DOWN, XK_ESCAPE, XK_LEFT, XK_RETURN,
    XK_RIGHT, XK_UP,
};
use thanksos_common_rs::text::TextEngine;
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use serde_json::{json, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, CreateGCAux,
    CreateWindowAux, EventMask, Gravity, InputFocus, PropMode, StackMode, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::render::{
    auto_fit_column, hit_search_char_index, render_frame_into, HitRect, HitTarget, MainTab,
    PerfItem, SortCol, UiState,
};
use crate::telemetry::{gpu_metric_label_for, read_process_details, Telemetry};
use crate::theme_tm::{
    normalize_span, ColumnWidths, TableKind, TaskMgrConfig, TmPalette, ALL_GPU_METRIC_IDS,
    COL_MAX_LOGICAL, COL_MIN_LOGICAL,
};
use crate::tray::{TrayEvent, TrayHandle};

const APP: &str = "thanksos-taskmgr";
const WIN_W_LOGICAL: i32 = 1060;
const WIN_H_LOGICAL: i32 = 700;
const FEWER_W_LOGICAL: i32 = 420;
const FEWER_H_LOGICAL: i32 = 480;

const XK_BACKSPACE: u32 = 0xff08;
const XK_DELETE: u32 = 0xffff;
const XK_HOME: u32 = 0xff50;
const XK_END: u32 = 0xff57;
const XK_KP_HOME: u32 = 0xff95;
const XK_KP_LEFT: u32 = 0xff96;
const XK_KP_RIGHT: u32 = 0xff98;
const XK_KP_END: u32 = 0xff9c;
const XK_KP_DELETE: u32 = 0xff9f;
const XK_TAB: u32 = 0xff09;
const XK_ISO_LEFT_TAB: u32 = 0xfe20;
const XK_F5: u32 = 0xffc2;
const XK_PAGE_UP: u32 = 0xff55;
const XK_PAGE_DOWN: u32 = 0xff56;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

/// True once SIGTERM / SIGINT arrived. Nested modal loops (dialogs) check it so
/// a stop request never hangs behind an open dialog.
pub(crate) fn stop_requested() -> bool {
    STOP_REQUESTED.load(Ordering::SeqCst)
}

fn install_signals() {
    unsafe {
        libc::signal(
            libc::SIGTERM,
            on_signal as *const () as usize as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            on_signal as *const () as usize as libc::sighandler_t,
        );
        // Never die from broken IPC / D-Bus / clipboard pipes!
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
}

fn socket_path(standalone: bool) -> PathBuf {
    if standalone {
        return paths::runtime_dir().join(format!(
            "{APP}-standalone-{}-{}.sock",
            std::process::id(),
            ipc::display_id(None)
        ));
    }
    if let Ok(s) = env::var("THANKSOS_TASKMGR_SOCKET") {
        if !s.is_empty() {
            return if s.starts_with('/') {
                PathBuf::from(s)
            } else {
                paths::runtime_dir().join(format!("{s}.sock"))
            };
        }
    }
    ipc::socket_path(APP, true)
}

fn key_table() -> KeyTable {
    let mut t = KeyTable::new();
    t.insert("themeMode", KeySpec::word("follow", &["follow", "dark", "light"], "Theme mode"));
    t.insert("alwaysOnTop", KeySpec::bool(false, "Keep window on top"));
    t.insert("keepRunning", KeySpec::bool(true, "Keep running in background"));
    t.insert("groupByType", KeySpec::bool(true, "Group processes by type"));
    t.insert("cpuPerCore", KeySpec::bool(false, "Show logical processors grid"));
    t.insert("kernelTimes", KeySpec::bool(false, "Show CPU kernel times"));
    t.insert("speed", KeySpec::int(1, 0, 4, "Update speed (4=Ultra High 0.1s, 0=High 0.5s, 1=Normal 1s, 2=Low 2s, 3=Paused)"));
    t.insert("span", KeySpec::int(60, 60, 1800, "Performance graph span"));
    t
}

fn parse_perf_item(s: &str, disk_count: usize, net_count: usize, gpu_count: usize) -> PerfItem {
    let low = s.to_ascii_lowercase();
    if low == "mem" || low == "memory" {
        PerfItem::Memory
    } else if low == "gpu" || low.starts_with("gpu:") || low.starts_with("gpu") {
        if gpu_count == 0 {
            return PerfItem::Cpu;
        }
        let rest = low.trim_start_matches("gpu").trim_start_matches(':');
        let idx = rest.trim().parse::<usize>().unwrap_or(0);
        PerfItem::Gpu(idx.min(gpu_count.saturating_sub(1)))
    } else if low.starts_with("net") || low.starts_with("eth") || low.starts_with("wifi") {
        if net_count == 0 {
            return PerfItem::Cpu;
        }
        let rest = low
            .trim_start_matches("net")
            .trim_start_matches("eth")
            .trim_start_matches("wifi")
            .trim_start_matches(':');
        let idx = rest.trim().parse::<usize>().unwrap_or(0);
        PerfItem::Net(idx.min(net_count.saturating_sub(1)))
    } else if let Some(rest) = low.strip_prefix("disk") {
        if disk_count == 0 {
            return PerfItem::Cpu;
        }
        let idx = rest.trim_start_matches(':').trim().parse::<usize>().unwrap_or(0);
        PerfItem::Disk(idx.min(disk_count.saturating_sub(1)))
    } else {
        PerfItem::Cpu
    }
}

fn perf_item_key(p: &PerfItem) -> String {
    match p {
        PerfItem::Cpu => "cpu".into(),
        PerfItem::Memory => "memory".into(),
        PerfItem::Disk(i) => format!("disk{i}"),
        PerfItem::Net(i) => format!("net{i}"),
        PerfItem::Gpu(0) => "gpu".into(),
        PerfItem::Gpu(i) => format!("gpu:{i}"),
    }
}

fn sort_col_key(c: SortCol) -> &'static str {
    match c {
        SortCol::Name => "name",
        SortCol::Status => "status",
        SortCol::Cpu => "cpu",
        SortCol::Memory => "memory",
        SortCol::Disk => "disk",
        SortCol::Network => "network",
        SortCol::Gpu => "gpu",
        SortCol::Pid => "pid",
        SortCol::User => "user",
    }
}

// ---------------------------------------------------------------------------
// X11 Window & EWMH Helpers (Zero Flicker on Uncomposited 160 Hz X11!)
// ---------------------------------------------------------------------------

struct XAtoms {
    wm_protocols: Atom,
    wm_delete: Atom,
    wm_state: Atom,
    wm_change_state: Atom,
    net_wm_name: Atom,
    utf8_string: Atom,
    net_wm_pid: Atom,
    net_wm_state: Atom,
    net_wm_state_above: Atom,
    net_wm_state_skip_taskbar: Atom,
    net_wm_state_max_vert: Atom,
    net_wm_state_max_horz: Atom,
    net_wm_window_type: Atom,
    net_wm_window_type_normal: Atom,
    net_wm_window_type_dialog: Atom,
    net_client_list: Atom,
    net_frame_extents: Atom,
    net_workarea: Atom,
    net_active_window: Atom,
}

impl XAtoms {
    fn intern(conn: &RustConnection) -> Option<Self> {
        let a = |name: &[u8]| -> Option<Atom> {
            conn.intern_atom(false, name).ok()?.reply().ok().map(|r| r.atom)
        };
        Some(Self {
            wm_protocols: a(b"WM_PROTOCOLS")?,
            wm_delete: a(b"WM_DELETE_WINDOW")?,
            wm_state: a(b"WM_STATE")?,
            wm_change_state: a(b"WM_CHANGE_STATE")?,
            net_wm_name: a(b"_NET_WM_NAME")?,
            utf8_string: a(b"UTF8_STRING")?,
            net_wm_pid: a(b"_NET_WM_PID")?,
            net_wm_state: a(b"_NET_WM_STATE")?,
            net_wm_state_above: a(b"_NET_WM_STATE_ABOVE")?,
            net_wm_state_skip_taskbar: a(b"_NET_WM_STATE_SKIP_TASKBAR")?,
            net_wm_state_max_vert: a(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            net_wm_state_max_horz: a(b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
            net_wm_window_type: a(b"_NET_WM_WINDOW_TYPE")?,
            net_wm_window_type_normal: a(b"_NET_WM_WINDOW_TYPE_NORMAL")?,
            net_wm_window_type_dialog: a(b"_NET_WM_WINDOW_TYPE_DIALOG")?,
            net_client_list: a(b"_NET_CLIENT_LIST")?,
            net_frame_extents: a(b"_NET_FRAME_EXTENTS")?,
            net_workarea: a(b"_NET_WORKAREA")?,
            net_active_window: a(b"_NET_ACTIVE_WINDOW")?,
        })
    }
}

fn query_work_area(conn: &RustConnection, root: Window, screen_num: usize, net_workarea: Atom) -> (i32, i32, i32, i32) {
    let screen = &conn.setup().roots[screen_num];
    let sw = screen.width_in_pixels as i32;
    let sh = screen.height_in_pixels as i32;
    if let Ok(cookie) = conn.get_property(false, root, net_workarea, AtomEnum::CARDINAL, 0, 4) {
        if let Ok(rep) = cookie.reply() {
            if let Some(mut it) = rep.value32() {
                if let (Some(x), Some(y), Some(w), Some(h)) = (it.next(), it.next(), it.next(), it.next()) {
                    if w >= 320 && h >= 240 {
                        return (x as i32, y as i32, w as i32, h as i32);
                    }
                }
            }
        }
    }
    (0, 0, sw, sh)
}

fn clamp_geometry_to_workarea(
    geom: (i32, i32, u32, u32),
    wa: (i32, i32, i32, i32),
    min_w: u32,
    min_h: u32,
) -> (i32, i32, u32, u32) {
    let rect = thanksos_common_rs::x11::Rect {
        x: wa.0,
        y: wa.1,
        width: wa.2,
        height: wa.3,
    };
    thanksos_common_rs::window_geom::clamp_client_rect_to_workarea(
        rect, geom.0, geom.1, geom.2, geom.3, min_w, min_h,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_wm_normal_hints(conn: &RustConnection, win: Window, x: i32, y: i32, w: u32, h: u32, min_w: u32, min_h: u32) {
    // ICCCM WM_SIZE_HINTS (18 u32s): USPosition|PPosition|USSize|PSize|PMinSize|PWinGravity
    let mut hints = [0u32; 18];
    hints[0] = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 9);
    hints[1] = x as u32;
    hints[2] = y as u32;
    hints[3] = w;
    hints[4] = h;
    hints[5] = min_w.min(w);
    hints[6] = min_h.min(h);
    hints[17] = 1; // NorthWestGravity
    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NORMAL_HINTS,
        AtomEnum::WM_SIZE_HINTS,
        &hints,
    );
}

struct XUi {
    conn: RustConnection,
    screen_num: usize,
    depth: u8,
    root: Window,
    win: Window,
    gc: u32,
    atoms: XAtoms,
    pkeys: PhysicalKeys,
    xkb_event: Option<u8>,
    keymap: thanksos_common_rs::xkb::CoreKeymap,
    level3: u16,
    clip: Option<ClipboardManager>,
    surf: ShmSurface,
    text: TextEngine,
    icons: IconLoader,
    cursors: CursorManager,
    scale: f32,
    win_scale: WindowScale,
    width: u32,
    height: u32,
    mapped: bool,
    /// Minimized / unmapped by the window manager (cached from `WM_STATE` / map events, so
    /// the telemetry tick never needs a round trip to know it). While set, the loop only
    /// feeds the tray rings and never repaints.
    iconic: bool,
    hits: Vec<HitRect>,
}

impl XUi {
    fn create(
        fewer: bool,
        always_on_top: bool,
        // The saved geometry for the scale the window opens at (see `saved_normal_geom`).
        saved_geom: impl Fn(f32) -> Option<(i32, i32, u32, u32)>,
        font_family: &str,
    ) -> Option<Self> {
        let (conn, screen_num) = RustConnection::connect(None).ok()?;
        let fallback_scale = detect_scale_strict(Some(&conn), screen_num);
        let place_hint = saved_geom(fallback_scale)
            .map(|(gx, gy, gw, gh)| (gx + gw as i32 / 2, gy + gh as i32 / 2));
        let scale = WindowScale::guess(&conn, screen_num, place_hint);
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let depth = screen.root_depth;
        let atoms = XAtoms::intern(&conn)?;

        let wa = query_work_area(&conn, root, screen_num, atoms.net_workarea);
        let (lw, lh) = if fewer {
            (FEWER_W_LOGICAL, FEWER_H_LOGICAL)
        } else {
            (WIN_W_LOGICAL, WIN_H_LOGICAL)
        };
        let def_w = ((lw as f32) * scale).round() as u32;
        let def_h = ((lh as f32) * scale).round() as u32;
        let def_x = wa.0 + ((wa.2 - def_w as i32) / 2).max(0);
        let def_y = wa.1 + ((wa.3 - def_h as i32) / 2).max(0);
        let min_w = (160.0 * scale).round() as u32;
        let min_h = (110.0 * scale).round() as u32;
        let (wx, wy, w, h) = match saved_geom(scale) {
            Some(g) => clamp_geometry_to_workarea(g, wa, min_w, min_h),
            None => clamp_geometry_to_workarea((def_x, def_y, def_w, def_h), wa, min_w, min_h),
        };

        let win = conn.generate_id().ok()?;
        let gc = conn.generate_id().ok()?;

        // CRITICAL ZERO-FLICKER SETUP for uncomposited X11:
        // background_pixmap = x11rb::NONE (no X11 server erase before MIT-SHM put_image!)
        // bit_gravity = NORTH_WEST (keeps pixels anchored cleanly during live resize!)
        conn.create_window(
            depth,
            win,
            root,
            wx as i16,
            wy as i16,
            w as u16,
            h as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixmap(x11rb::NONE)
                .bit_gravity(Gravity::NORTH_WEST)
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::STRUCTURE_NOTIFY
                        | EventMask::PROPERTY_CHANGE
                        | EventMask::KEY_PRESS
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE
                        | EventMask::POINTER_MOTION
                        | EventMask::LEAVE_WINDOW,
                ),
        )
        .ok()?;
        conn.create_gc(gc, win, &CreateGCAux::new()).ok()?;
        let win_scale = WindowScale::attach(&conn, root, win, scale);

        let title = i18n::tr("Task Manager");
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            atoms.net_wm_name,
            atoms.utf8_string,
            title.as_bytes(),
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"thanksos-taskmgr\0thanksos-taskmgr\0",
        );
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms.wm_protocols,
            AtomEnum::ATOM,
            &[atoms.wm_delete],
        );
        let pid = std::process::id();
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms.net_wm_pid,
            AtomEnum::CARDINAL,
            &[pid],
        );
        thanksos_common_rs::window_icon::set_window_icon(&conn, win, APP);
        write_wm_normal_hints(&conn, win, wx, wy, w, h, min_w, min_h);

        let fam = if font_family.is_empty() { None } else { Some(font_family) };
        let text = TextEngine::new(fam).or_else(|| TextEngine::new(None))?;
        let pkeys = PhysicalKeys::from_connection(&conn);
        let xkb_event = thanksos_common_rs::xkb::enable_xkb_text_input(&conn);
        let keymap = thanksos_common_rs::xkb::CoreKeymap::from_connection(&conn);
        let level3 = thanksos_common_rs::xkb::level3_mask(&conn, &keymap);
        let clip = ClipboardManager::new(&conn).ok();
        let surf = ShmSurface::new(&conn);
        let icons = IconLoader::new();
        let cursors = CursorManager::new(&conn, screen_num, scale);

        let xui = Self {
            conn,
            screen_num,
            depth,
            root,
            win,
            gc,
            atoms,
            pkeys,
            xkb_event,
            keymap,
            level3,
            clip,
            surf,
            text,
            icons,
            cursors,
            scale,
            win_scale,
            width: w,
            height: h,
            mapped: false,
            iconic: false,
            hits: Vec::new(),
        };
        if always_on_top {
            // Set _NET_WM_STATE directly BEFORE map so XFWM4 places it ABOVE from frame 1!
            let _ = xui.conn.change_property32(
                PropMode::REPLACE,
                xui.win,
                xui.atoms.net_wm_state,
                AtomEnum::ATOM,
                &[xui.atoms.net_wm_state_above],
            );
            xui.apply_always_on_top(true);
        }
        Some(xui)
    }

    fn update_title(&self) {
        let title = i18n::tr("Task Manager");
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        );
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.win,
            self.atoms.net_wm_name,
            self.atoms.utf8_string,
            title.as_bytes(),
        );
        let _ = self.conn.flush();
    }

    fn apply_font_family(&mut self, font_family: &str) {
        let fam = if font_family.is_empty() {
            None
        } else {
            Some(font_family)
        };
        if let Some(mut eng) = TextEngine::new(fam).or_else(|| TextEngine::new(None)) {
            let mode = match thanksos_common_rs::theme::font_smoothing() {
                thanksos_common_rs::theme::FontSmoothing::On => thanksos_common_rs::text::TextMode::Smooth,
                thanksos_common_rs::theme::FontSmoothing::Off => thanksos_common_rs::text::TextMode::HardPixel,
            };
            eng.set_mode(mode);
            self.text = eng;
        }
    }

    fn work_area(&self) -> (i32, i32, i32, i32) {
        query_work_area(&self.conn, self.root, self.screen_num, self.atoms.net_workarea)
    }

    /// Return outer window `(x, y, client_w, client_h)` relative to root, subtracting `_NET_FRAME_EXTENTS`
    /// so XFWM4 titlebars & borders NEVER drift downward across close & reopen!
    fn query_outer_geometry(&self) -> (i32, i32, u32, u32) {
        let (cx, cy) = self.translate_to_root(0, 0);
        let mut frame_left = 0i32;
        let mut frame_top = 0i32;
        if let Ok(cookie) = self.conn.get_property(
            false,
            self.win,
            self.atoms.net_frame_extents,
            AtomEnum::CARDINAL,
            0,
            4,
        ) {
            if let Ok(rep) = cookie.reply() {
                if let Some(mut it) = rep.value32() {
                    if let (Some(l), Some(_r), Some(t), Some(_b)) = (it.next(), it.next(), it.next(), it.next()) {
                        frame_left = l as i32;
                        frame_top = t as i32;
                    }
                }
            }
        }
        (cx - frame_left, cy - frame_top, self.width, self.height)
    }

    fn set_geometry_px(&mut self, x: i32, y: i32, w: u32, h: u32) {
        let wa = self.work_area();
        let min_w = (160.0 * self.scale).round() as u32;
        let min_h = (110.0 * self.scale).round() as u32;
        let (cx, cy, cw, ch) = clamp_geometry_to_workarea((x, y, w, h), wa, min_w, min_h);
        self.width = cw;
        self.height = ch;
        write_wm_normal_hints(&self.conn, self.win, cx, cy, cw, ch, min_w, min_h);
        let _ = self.conn.configure_window(
            self.win,
            &ConfigureWindowAux::new().x(cx).y(cy).width(cw).height(ch),
        );
        let _ = self.conn.flush();
    }

    fn move_to_px(&mut self, x: i32, y: i32) {
        let wa = self.work_area();
        let min_w = (160.0 * self.scale).round() as u32;
        let min_h = (110.0 * self.scale).round() as u32;
        let (cx, cy, cw, ch) = clamp_geometry_to_workarea((x, y, self.width, self.height), wa, min_w, min_h);
        write_wm_normal_hints(&self.conn, self.win, cx, cy, cw, ch, min_w, min_h);
        let _ = self.conn.configure_window(self.win, &ConfigureWindowAux::new().x(cx).y(cy));
        let _ = self.conn.flush();
    }

    fn apply_always_on_top(&self, on: bool) {
        if !self.mapped {
            if on {
                let _ = self.conn.change_property32(
                    PropMode::REPLACE,
                    self.win,
                    self.atoms.net_wm_state,
                    AtomEnum::ATOM,
                    &[self.atoms.net_wm_state_above],
                );
            } else {
                let _ = self.conn.delete_property(self.win, self.atoms.net_wm_state);
            }
        }
        let action = if on { 1u32 } else { 0u32 };
        let ev = ClientMessageEvent::new(
            32,
            self.win,
            self.atoms.net_wm_state,
            [action, self.atoms.net_wm_state_above, 0, 2, 0],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        if on {
            let _ = self
                .conn
                .configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        }
        let _ = self.conn.flush();
    }

    /// Aggressively raise & activate Task Manager above any hung or fullscreen window
    /// (pager source_indication = 2 bypasses WM focus-stealing prevention!).
    fn raise_and_activate(&self, always_on_top: bool) {
        if always_on_top {
            self.apply_always_on_top(true);
        }
        let _ = self
            .conn
            .configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        let act_ev = ClientMessageEvent::new(
            32,
            self.win,
            self.atoms.net_active_window,
            [2, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            act_ev,
        );
        let _ = self
            .conn
            .set_input_focus(InputFocus::PARENT, self.win, x11rb::CURRENT_TIME);
        let _ = self.conn.flush();
    }

    fn resize_logical(&mut self, lw: i32, lh: i32) {
        let w = ((lw as f32) * self.scale).round() as u32;
        let h = ((lh as f32) * self.scale).round() as u32;
        self.width = w;
        self.height = h;
        let min_w = (160.0 * self.scale).round() as u32;
        let min_h = (110.0 * self.scale).round() as u32;
        let (ox, oy, _, _) = self.query_outer_geometry();
        write_wm_normal_hints(&self.conn, self.win, ox, oy, w, h, min_w, min_h);
        let _ = self
            .conn
            .configure_window(self.win, &ConfigureWindowAux::new().width(w).height(h));
        let _ = self.conn.flush();
    }

    /// Record the minimized state; true when the window just came back from minimized
    /// (the caller then resumes the full process scan and repaints at once).
    fn set_iconic(&mut self, iconic: bool) -> bool {
        let restored = iconic_restored(self.iconic, iconic);
        self.iconic = iconic;
        restored
    }

    fn is_iconic_state(&self) -> bool {
        if let Ok(cookie) = self.conn.get_property(
            false,
            self.win,
            self.atoms.wm_state,
            self.atoms.wm_state,
            0,
            2,
        ) {
            if let Ok(reply) = cookie.reply() {
                if let Some(state) = reply.value32().and_then(|mut it| it.next()) {
                    return state == 3; // IconicState
                }
            }
        }
        false
    }

    fn minimize_window(&self, target: Window) {
        let ev = ClientMessageEvent::new(
            32,
            target,
            self.atoms.wm_change_state,
            [3, 0, 0, 0, 0], // IconicState = 3
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = self.conn.flush();
    }

    fn minimize_self(&self) {
        self.minimize_window(self.win);
    }

    fn activate_window(&self, target: Window) {
        let ev = ClientMessageEvent::new(
            32,
            target,
            self.atoms.net_active_window,
            [2, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = self.conn.configure_window(
            target,
            &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE),
        );
        let _ = self.conn.flush();
    }

    fn raise_window(&self, target: Window) {
        let _ = self.conn.configure_window(
            target,
            &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE),
        );
        let _ = self.conn.flush();
    }

    fn maximize_window(&self, target: Window) {
        let ev = ClientMessageEvent::new(
            32,
            target,
            self.atoms.net_wm_state,
            [
                1, // _NET_WM_STATE_ADD
                self.atoms.net_wm_state_max_vert,
                self.atoms.net_wm_state_max_horz,
                2,
                0,
            ],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = self.conn.flush();
    }

    fn find_windows_for_pids(&self, pids: &[u32]) -> Vec<Window> {
        windows_for_pids(&self.conn, self.root, &self.atoms, pids).into_iter().map(|(w, _)| w).collect()
    }

    fn query_app_pids(&self) -> HashSet<u32> {
        query_app_pids_raw(&self.conn, self.root, &self.atoms, self.mapped)
    }

    fn map_and_paint(&mut self, tel: &Telemetry, cfg: &TaskMgrConfig, ui: &mut UiState) {
        if !self.mapped {
            // Paint initial frame BEFORE map when possible & ensure ABOVE hints are live!
            if cfg.always_on_top {
                let _ = self.conn.change_property32(
                    PropMode::REPLACE,
                    self.win,
                    self.atoms.net_wm_state,
                    AtomEnum::ATOM,
                    &[self.atoms.net_wm_state_above],
                );
            }
            let _ = self.conn.map_window(self.win);
            self.mapped = true;
        }
        self.iconic = false;
        self.paint(tel, cfg, ui);
        self.raise_and_activate(cfg.always_on_top);
    }

    fn apply_scale_change(&mut self, new_scale: f32, ui: &mut UiState) {
        self.scale = new_scale;
        self.icons.clear();
        self.cursors.release(&self.conn);
        self.cursors = CursorManager::new(&self.conn, self.screen_num, new_scale);
        let min_w = (160.0 * new_scale).round() as u32;
        let min_h = (110.0 * new_scale).round() as u32;
        let mut hints = [0u32; 18];
        hints[0] = 1 << 4; // PMinSize
        hints[5] = min_w;
        hints[6] = min_h;
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            self.win,
            AtomEnum::WM_NORMAL_HINTS,
            AtomEnum::WM_SIZE_HINTS,
            &hints,
        );
        ui.hover_xy = (-1, -1);
        ui.last_hover_target = None;
        ui.hover_col_divider = None;
        ui.hover_perf_divider = false;
        ui.dragging_scroll = false;
        ui.dragging_hscroll = false;
        ui.dragging_perf_scroll = false;
        ui.search_dragging = false;
        ui.active_col_drag = None;
        ui.active_perf_div_drag = false;
        ui.drag_side_insert = None;
        ui.drag_gpu_slot = None;
        ui.drag_gpu_target = None;
        ui.active_top_menu = None;
    }

    fn paint(&mut self, tel: &Telemetry, cfg: &TaskMgrConfig, ui: &mut UiState) {
        let w = self.width.max(160);
        let h = self.height.max(110);
        self.surf.ensure_size(&self.conn, w, h);
        let pal = TmPalette::current(cfg.effective_light());
        self.hits.clear();
        render_frame_into(
            &mut self.surf,
            &mut self.text,
            &mut self.icons,
            tel,
            cfg,
            ui,
            &pal,
            self.scale,
            &mut self.hits,
        );
        let _ = self.surf.present(&self.conn, self.win, self.gc, self.depth);
        let _ = self.conn.flush();
    }

    fn unmap_and_release(&mut self) {
        if self.mapped {
            let _ = self.conn.unmap_window(self.win);
            self.mapped = false;
        }
        self.surf.release(&self.conn);
        let _ = self.conn.flush();
        shm_surface::trim_heap();
    }

    fn window_root_origin(&self) -> (i32, i32) {
        self.translate_to_root(0, 0)
    }

    fn shm_allocated(&self) -> bool {
        self.surf.width() > 0 && self.surf.height() > 0 && self.mapped
    }

    fn translate_to_root(&self, x: i16, y: i16) -> (i32, i32) {
        if let Ok(c) = self.conn.translate_coordinates(self.win, self.root, x, y) {
            if let Ok(r) = c.reply() {
                return (r.dst_x as i32, r.dst_y as i32);
            }
        }
        (x as i32, y as i32)
    }

    fn set_cursor(&mut self, kind: CursorKind) {
        if self.cursors.current() != kind {
            self.cursors.set(&self.conn, self.win, kind);
            let _ = self.conn.flush();
        }
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<HitRect> {
        // Reverse order so top-most / more specific hit rects win (e.g., divider over header, chevron over row)
        self.hits
            .iter()
            .rev()
            .find(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .cloned()
    }

    fn destroy(mut self) {
        self.cursors.release(&self.conn);
        self.unmap_and_release();
        let _ = self.conn.free_gc(self.gc);
        let _ = self.conn.destroy_window(self.win);
        let _ = self.conn.flush();
    }
}

// ---------------------------------------------------------------------------
// Process Actions & Menus
// ---------------------------------------------------------------------------

fn include_self_if_mapped(set: &mut HashSet<u32>, mapped: bool, my_pid: u32) {
    if mapped && my_pid > 1 {
        set.insert(my_pid);
    }
}

fn kill_pid_safe(pid: u32, force: bool) -> bool {
    if pid <= 1 || pid == std::process::id() || protected::is_protected(pid) {
        return false;
    }
    if env::var("THANKSOS_TASKMGR_NO_KILL").is_ok() {
        return false;
    }
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    unsafe { libc::kill(pid as libc::pid_t, sig) == 0 }
}

fn end_task_pid(pid: u32, force: bool) {
    if pid == std::process::id() {
        if env::var("THANKSOS_TASKMGR_NO_KILL").is_err() {
            STOP_REQUESTED.store(true, Ordering::SeqCst);
        }
        return;
    }
    kill_pid_safe(pid, force);
}

fn spawn_detached(cmd: &str) {
    if env::var("THANKSOS_TASKMGR_AUTOMATION").is_ok() {
        return;
    }
    let _ = paths::spawn_reaped(Command::new(cmd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()));
}

pub(crate) fn in_automation_session() -> Option<&'static str> {
    for var in ["THANKSOS_TASKMGR_AUTOMATION", "THANKSOS_TASKMGR_TEST"] {
        if env::var(var).map(|v| !v.is_empty()).unwrap_or(false) {
            return Some(var);
        }
    }
    // Agent-session and tool-family prefixes are hashed (see `agent_gate`).
    use thanksos_common_rs::agent_gate;
    for (k, v) in env::vars_os() {
        let (k, v) = (k.as_encoded_bytes(), v.as_encoded_bytes());
        if (!v.is_empty() && (agent_gate::is_agent_env_key(k) || agent_gate::is_family_env_key(k)))
            || agent_gate::is_agent_env_pair(k, v)
        {
            return Some("automation session");
        }
    }
    None
}

fn send_signal_safe(pid: u32, sig: i32) {
    if pid <= 1 || pid == std::process::id() || protected::is_protected(pid) {
        return;
    }
    if env::var("THANKSOS_TASKMGR_NO_KILL").is_ok() {
        return;
    }
    unsafe {
        libc::kill(pid as i32, sig);
    }
}

fn open_file_location(exe_path: &str) {
    if exe_path.is_empty() || env::var("THANKSOS_TASKMGR_AUTOMATION").is_ok() {
        return;
    }
    let path_obj = std::path::Path::new(exe_path);
    let abs = fs::canonicalize(path_obj).unwrap_or_else(|_| path_obj.to_path_buf());
    let abs_str = abs.to_string_lossy();
    let uri = format!("file://{}", percent_encode_path(&abs_str));
    // Prefer standard org.freedesktop.FileManager1.ShowItems over session D-Bus
    if let Ok(conn) = crate::bus::session() {
        let uris = vec![uri.as_str()];
        if conn
            .call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(uris, ""),
            )
            .is_ok()
        {
            return;
        }
    }
    // Fallback: thanksos-explorer --select <path> (or parent folder)
    if paths::spawn_reaped(Command::new("thanksos-explorer")
        .args(["--select", &abs_str])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()))
        .is_ok()
    {
        return;
    }
    if let Some(par) = abs.parent() {
        let _ = paths::spawn_reaped(Command::new("thanksos-explorer")
            .arg(par)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()));
    }
}

fn percent_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn search_online(query: &str) {
    let q = query.trim();
    if q.is_empty() || env::var("THANKSOS_TASKMGR_AUTOMATION").is_ok() {
        return;
    }
    let url = format!("https://duckduckgo.com/?q={}", percent_encode_query(q));
    let _ = paths::spawn_reaped(Command::new("xdg-open")
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()));
}

/// Detect whether a process is an THANKSOS shell component (Explorer, Taskbar, Desktop, etc.)
/// and return its `thanksos-shell --restart <name>` key.
fn shell_restart_name(proc_name: &str, cmdline: &str) -> Option<&'static str> {
    let hay = format!("{} {}", proc_name.to_ascii_lowercase(), cmdline.to_ascii_lowercase());
    for (needle, short) in [
        ("thanksos-explorer", "explorer"),
        ("thanksos-taskbar", "taskbar"),
        ("thanksos-desktop", "desktop"),
        ("thanksos-startmenu", "startmenu"),
        ("thanksos-osd", "osd"),
        ("thanksos-tray", "tray"),
        ("thanksos-alttab", "alttab"),
        ("thanksos-clipboard", "clipboard"),
        ("thanksos-search", "search"),
    ] {
        if hay.contains(needle) {
            return Some(short);
        }
    }
    None
}

fn restart_shell_app(short: &str) {
    if in_automation_session().is_some() {
        return;
    }
    let _ = paths::spawn_reaped(Command::new("thanksos-shell")
        .args(["--restart", short])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()));
}

fn split_command_words(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;
    for ch in input.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escape = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn execute_run_new_task(xui: &mut XUi, cfg: &TaskMgrConfig, cmd_text: &str, as_admin: bool) {
    let trimmed = cmd_text.trim();
    if trimmed.is_empty() {
        return;
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        thanksos_common_rs::paths::home_dir()
            .join(rest)
            .to_string_lossy()
            .into_owned()
    } else {
        trimmed.to_string()
    };
    let parts = split_command_words(&expanded);
    let Some((prog, rest)) = parts.split_first() else {
        return;
    };
    let is_url = trimmed.contains("://");
    let light = cfg.effective_light();
    let conn = &xui.conn;
    let win = xui.win;
    let gc = xui.gc;
    let depth = xui.depth;
    let scale = xui.scale;
    let screen_num = xui.screen_num;

    if as_admin {
        if let Some(marker) = in_automation_session() {
            let surf = &xui.surf;
            dialogs::show_notice_dialog(
                conn,
                screen_num,
                win,
                &mut xui.text,
                &xui.pkeys,
                scale,
                light,
                i18n::tr("Create new task"),
                i18n::tr("Administrative task blocked"),
                &memtools::tr_with(memtools::Str::AdminBlockedBody, &[("marker", marker)]),
                || {
                    let _ = surf.present(conn, win, gc, depth);
                },
            );
            return;
        }
        let pkexec = env::var("THANKSOS_TASKMGR_PKEXEC")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "pkexec".into());
        let mut cmd = Command::new(&pkexec);
        cmd.arg("env");
        if let Ok(d) = env::var("DISPLAY") {
            cmd.arg(format!("DISPLAY={d}"));
        }
        if let Ok(xa) = env::var("XAUTHORITY") {
            cmd.arg(format!("XAUTHORITY={xa}"));
        }
        cmd.arg(prog)
            .args(rest)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Err(e) = paths::spawn_reaped(&mut cmd) {
            let surf = &xui.surf;
            dialogs::show_notice_dialog(
                conn,
                screen_num,
                win,
                &mut xui.text,
                &xui.pkeys,
                scale,
                light,
                i18n::tr("Create new task"),
                i18n::tr("Could not start task with administrative privileges"),
                &memtools::tr_with(memtools::Str::PkexecFailed, &[("name", trimmed), ("error", &e.to_string())]),
                || {
                    let _ = surf.present(conn, win, gc, depth);
                },
            );
        }
        return;
    }

    if env::var("THANKSOS_TASKMGR_AUTOMATION").is_ok() {
        return;
    }

    let ok = if !is_url && !std::path::Path::new(&expanded).is_dir() {
        paths::spawn_reaped(Command::new(prog)
            .args(rest)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()))
            .is_ok()
    } else {
        false
    };
    if !ok {
        let open_target = if is_url || std::path::Path::new(&expanded).exists() {
            expanded.as_str()
        } else {
            prog.as_str()
        };
        if let Err(e) = paths::spawn_reaped(Command::new("xdg-open")
            .arg(open_target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()))
        {
            let surf = &xui.surf;
            dialogs::show_notice_dialog(
                conn,
                screen_num,
                win,
                &mut xui.text,
                &xui.pkeys,
                scale,
                light,
                i18n::tr("Create new task"),
                i18n::tr("Could not open task"),
                &memtools::tr_with(memtools::Str::CannotOpen, &[("name", trimmed), ("error", &e.to_string())]),
                || {
                    let _ = surf.present(conn, win, gc, depth);
                },
            );
        }
    }
}

fn confirm_and_end_pid(
    xui: &mut XUi,
    tel: &Telemetry,
    cfg: &TaskMgrConfig,
    pid: u32,
    force: bool,
    tree: bool,
) {
    if pid <= 1 || protected::is_protected(pid) {
        return;
    }
    if cfg.confirm_end_task {
        let pname = tel
            .procs
            .iter()
            .find(|p| p.pid == pid)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("PID {pid}"));
        use memtools::Str;
        let (head_key, body_key) = if tree {
            (Str::EndTreeHeading, Str::EndTreeBody)
        } else if force {
            (Str::ForceKillHeading, Str::ForceKillBody)
        } else {
            (Str::EndHeading, Str::EndBody)
        };
        let pid_s = pid.to_string();
        let heading = memtools::tr_with(head_key, &[("name", &pname)]);
        let body = memtools::tr_with(body_key, &[("name", &pname), ("pid", &pid_s)]);
        let btn = if tree {
            i18n::tr("End process tree")
        } else if force {
            i18n::tr("Force kill")
        } else {
            i18n::tr("End process")
        };
        let conn = &xui.conn;
        let win = xui.win;
        let gc = xui.gc;
        let depth = xui.depth;
        let surf = &xui.surf;
        let ok = dialogs::show_confirm_dialog(
            conn,
            xui.screen_num,
            win,
            &mut xui.text,
            &xui.pkeys,
            xui.scale,
            cfg.effective_light(),
            i18n::tr("Task Manager"),
            &heading,
            &body,
            btn,
            force || tree,
            || {
                let _ = surf.present(conn, win, gc, depth);
            },
        );
        if !ok {
            return;
        }
    }
    if tree {
        kill_process_tree_safe(tel, pid);
    } else {
        end_task_pid(pid, force);
    }
}

const TRIM_PROC_ROOT: &str = "/proc";

/// What Trim must leave alone right now: this user's app trees only, never Task Manager, and
/// never a game of Game Mode or of the scheduler.
fn trim_exclusions(procs: &[trim::ProcRec]) -> (u32, HashSet<u32>) {
    let games = trim::game_pids_now(procs, &paths::runtime_dir(), std::path::Path::new(trim::SCHED_STATE));
    // SAFETY: getuid cannot fail.
    (unsafe { libc::getuid() }, games)
}

/// Apps the `Trim Idle Apps` dialog offers: the five app trees of this user using the most
/// memory, never a protected session process, a game (or its launcher), or this app.
fn trim_candidates(xui: &XUi) -> Vec<trim::Candidate> {
    let proc_root = std::path::Path::new(TRIM_PROC_ROOT);
    let procs = trim::scan_procs(proc_root);
    let windows = xui.query_app_pids();
    let (uid, games) = trim_exclusions(&procs);
    let ex = trim::Exclude {
        uid,
        own_pid: std::process::id(),
        game_pids: &games,
        // Without a window list (no EWMH window manager), the tops of the user's trees count.
        window_pids: (!windows.is_empty()).then_some(&windows),
    };
    trim::select_candidates(&procs, &ex, |pid| trim::read_pss_kb(proc_root, pid), 5)
}

/// Ask one app tree to close the way its X button would: `_NET_CLOSE_WINDOW` for each of its
/// windows that takes `WM_DELETE_WINDOW` (so unsaved work can be saved first), or `SIGTERM`
/// through a process descriptor to its top process when it has no window.
///
/// Everything is checked again first: the process table, the protected list, the games, and that
/// every process is still the one listed (same start time). A window without `WM_DELETE_WINDOW`
/// is never asked: the window manager would disconnect its client, losing unsaved work.
fn close_app_tree(conn: &RustConnection, root: Window, atoms: &XAtoms, net_close: Option<Atom>, c: &trim::Candidate) -> dialogs::TrimClose {
    use dialogs::TrimClose;
    if in_automation_session().is_some() || env::var_os("THANKSOS_TASKMGR_NO_KILL").is_some() {
        return TrimClose::NotSent;
    }
    let proc_root = std::path::Path::new(TRIM_PROC_ROOT);
    let procs = trim::scan_procs(proc_root);
    let (uid, games) = trim_exclusions(&procs);
    let ex = trim::Exclude { uid, own_pid: std::process::id(), game_pids: &games, window_pids: None };
    let Some(c) = trim::revalidate(c, &procs, &ex) else {
        return TrimClose::Skipped;
    };
    if c.pids.iter().any(|p| *p <= 1 || *p == std::process::id() || protected::is_protected(*p)) {
        return TrimClose::Skipped;
    }
    let wins = windows_for_pids(conn, root, atoms, &c.pids);
    if wins.is_empty() {
        return match trim::terminate_verified(proc_root, c.root_pid, c.starts[0]) {
            Ok(()) => TrimClose::Sent,
            Err(_) => TrimClose::Skipped,
        };
    }
    let Some(net_close) = net_close else {
        return TrimClose::Skipped;
    };
    if request_window_close(conn, root, atoms, net_close, proc_root, &c, &wins) > 0 && conn.flush().is_ok() {
        TrimClose::Sent
    } else {
        TrimClose::Skipped
    }
}

/// `_NET_CLOSE_WINDOW` for each of `wins` that, right before sending, still names a process of
/// `c` (`_NET_WM_PID`), whose process is still the one listed (start time), and that takes
/// `WM_DELETE_WINDOW`. Returns how many requests were queued (the caller flushes).
fn request_window_close(
    conn: &RustConnection,
    root: Window,
    atoms: &XAtoms,
    net_close: Atom,
    proc_root: &std::path::Path,
    c: &trim::Candidate,
    wins: &[(Window, u32)],
) -> usize {
    let mut sent = 0;
    for &(w, pid) in wins {
        let same = c.start_of(pid).is_some_and(|s| trim::read_start(proc_root, pid) == Some(s));
        if !same || !window_pid_is(conn, w, atoms, pid) || !takes_delete_window(conn, w, atoms) {
            continue;
        }
        let ev = ClientMessageEvent::new(32, w, net_close, [x11rb::CURRENT_TIME, 2, 0, 0, 0]);
        if conn
            .send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev)
            .is_ok()
        {
            sent += 1;
        }
    }
    sent
}

/// `_NET_WM_PID` of `w` is `pid`.
fn window_pid_is(conn: &RustConnection, w: Window, atoms: &XAtoms, pid: u32) -> bool {
    conn.get_property(false, w, atoms.net_wm_pid, AtomEnum::CARDINAL, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32()?.next())
        == Some(pid)
}

/// `WM_PROTOCOLS` of `w` lists `WM_DELETE_WINDOW`.
fn takes_delete_window(conn: &RustConnection, w: Window, atoms: &XAtoms) -> bool {
    conn.get_property(false, w, atoms.wm_protocols, AtomEnum::ATOM, 0, 64)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|mut it| it.any(|a| a == atoms.wm_delete)))
        .unwrap_or(false)
}

/// Performance -> Memory -> `Trim Idle Apps...`.
fn show_trim_apps(xui: &mut XUi, cfg: &TaskMgrConfig, tel: &Telemetry) {
    let cands = trim_candidates(xui);
    let proc_root = std::path::Path::new(TRIM_PROC_ROOT);
    let rows = cands
        .iter()
        .enumerate()
        .map(|(i, c)| dialogs::TrimRow::new(i, trim_app_name(tel, proc_root, c), c.mem_kb))
        .collect();
    let net_close = xui
        .conn
        .intern_atom(false, b"_NET_CLOSE_WINDOW")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom);
    let (conn, root, atoms) = (&xui.conn, xui.root, &xui.atoms);
    let (win, gc, depth, surf) = (xui.win, xui.gc, xui.depth, &xui.surf);
    dialogs::show_trim_dialog(
        conn,
        xui.screen_num,
        win,
        &mut xui.text,
        &xui.pkeys,
        xui.scale,
        cfg.effective_light(),
        rows,
        |i| cands.get(i).map_or(dialogs::TrimClose::NotSent, |c| close_app_tree(conn, root, atoms, net_close, c)),
        |i| cands.get(i).is_some_and(|c| trim_app_alive(proc_root, c)),
        || {
            let _ = surf.present(conn, win, gc, depth);
        },
    );
}

/// The name the Processes tab shows for the app (its `.desktop` Name, or the built-in THANKSOS app
/// name: `Paint` for `thanksos-paint`), in the current language.
fn trim_app_name(tel: &Telemetry, proc_root: &std::path::Path, c: &trim::Candidate) -> String {
    let dir = proc_root.join(c.root_pid.to_string());
    let cmdline = fs::read(dir.join("cmdline"))
        .map(|raw| raw.split(|b| *b == 0).filter(|s| !s.is_empty()).map(String::from_utf8_lossy).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let exe = fs::read_link(dir.join("exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let name = tel.friendly_name(&c.name, &cmdline, &exe);
    i18n::tr_dyn(&name).into_owned()
}

/// Any process of the app is still the one listed (same PID and start time).
fn trim_app_alive(proc_root: &std::path::Path, c: &trim::Candidate) -> bool {
    c.pids.iter().zip(&c.starts).any(|(p, s)| trim::read_start(proc_root, *p) == Some(*s))
}

/// Client-list windows whose `_NET_WM_PID` is one of `pids`, with that PID (property reads pipelined).
fn windows_for_pids(conn: &RustConnection, root: Window, atoms: &XAtoms, pids: &[u32]) -> Vec<(Window, u32)> {
    let wins: Vec<Window> = conn
        .get_property(false, root, atoms.net_client_list, AtomEnum::WINDOW, 0, 256)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default();
    let cookies: Vec<_> = wins
        .iter()
        .map(|&w| (w, conn.get_property(false, w, atoms.net_wm_pid, AtomEnum::CARDINAL, 0, 1).ok()))
        .collect();
    cookies
        .into_iter()
        .filter_map(|(w, c)| {
            let pid = c?.reply().ok()?.value32()?.next()?;
            pids.contains(&pid).then_some((w, pid))
        })
        .collect()
}

fn confirm_and_end_selected(xui: &mut XUi, tel: &Telemetry, cfg: &TaskMgrConfig, ui: &UiState) {
    if !ui.has_visible_selected_task() {
        return;
    }
    if let Some(pid) = ui.visible_selected_pid() {
        confirm_and_end_pid(xui, tel, cfg, pid, false, false);
    } else if let Some(key) = ui.visible_selected_proc_key().map(str::to_string) {
        if let Some(g) = tel.groups.iter().find(|g| g.key == key) {
            if cfg.confirm_end_task {
                let conn = &xui.conn;
                let win = xui.win;
                let gc = xui.gc;
                let depth = xui.depth;
                let surf = &xui.surf;
                let ok = dialogs::show_confirm_dialog(
                    conn,
                    xui.screen_num,
                    win,
                    &mut xui.text,
                    &xui.pkeys,
                    xui.scale,
                    cfg.effective_light(),
                    i18n::tr("Task Manager"),
                    &memtools::tr_with(memtools::Str::EndHeading, &[("name", &g.display_name)]),
                    &memtools::tr_with(
                        memtools::Str::EndGroupBody,
                        &[("count", &g.children.len().to_string()), ("name", &g.display_name)],
                    ),
                    i18n::tr("End task"),
                    false,
                    || {
                        let _ = surf.present(conn, win, gc, depth);
                    },
                );
                if !ok {
                    return;
                }
            }
            for c in &g.children {
                end_task_pid(c.pid, false);
            }
        }
    }
}

fn build_options_menu(cfg: &TaskMgrConfig) -> Vec<MenuItem> {
    let chk = |on: bool| if on { MenuMark::Check } else { MenuMark::None };
    let rad = |on: bool| if on { MenuMark::Radio } else { MenuMark::None };
    vec![
        MenuItem::action("always_on_top", i18n::tr("Always on top")).with_mark(chk(cfg.always_on_top)),
        MenuItem::action("minimize_on_use", i18n::tr("Minimize on use")).with_mark(chk(cfg.minimize_on_use)),
        MenuItem::action("hide_when_minimized", i18n::tr("Hide when minimized")).with_mark(chk(cfg.hide_when_minimized)),
        MenuItem::Separator,
        MenuItem::action("tray_icon", i18n::tr("Show tray icon with CPU graph")).with_mark(chk(cfg.tray_icon)),
        MenuItem::action("keep_running", i18n::tr("Keep running in the background (instant open)")).with_mark(chk(cfg.keep_running)),
        MenuItem::action("record_app_history", i18n::tr("Record app history")).with_mark(chk(cfg.record_app_history)),
        MenuItem::action("confirm_end_task", i18n::tr("Always ask before ending a task")).with_mark(chk(cfg.confirm_end_task)),
        MenuItem::Separator,
        MenuItem::submenu(
            i18n::tr("Theme"),
            vec![
                MenuItem::action("theme_follow", i18n::tr("Follow the shell (default)")).with_mark(rad(cfg.theme_mode == "follow")),
                MenuItem::action("theme_dark", i18n::tr("Dark")).with_mark(rad(cfg.theme_mode == "dark")),
                MenuItem::action("theme_light", i18n::tr("Light")).with_mark(rad(cfg.theme_mode == "light")),
            ],
        ),
        MenuItem::submenu(
            i18n::tr("Style"),
            vec![
                MenuItem::action("style_follow", i18n::tr("Follow the shell (default)")).with_mark(rad(cfg.ui_style_mode == "follow")),
                MenuItem::action("style_classic", i18n::tr("Classic (Sharp corners)")).with_mark(rad(cfg.ui_style_mode == "classic")),
                MenuItem::action("style_modern", i18n::tr("Modern (Rounded)")).with_mark(rad(cfg.ui_style_mode == "modern")),
            ],
        ),
        MenuItem::submenu(
            i18n::tr("Font"),
            vec![
                MenuItem::action("font_shell", i18n::tr("Shell font (Arial)")).with_mark(rad(cfg.font_family.is_empty())),
                MenuItem::action("font_lib", "Liberation Sans").with_mark(rad(cfg.font_family == "Liberation Sans")),
            ],
        ),
        MenuItem::submenu(
            i18n::tr("Text size"),
            vec![
                MenuItem::action("fsize_9", i18n::tr("Small (9 pt)")).with_mark(rad((cfg.font_pt - 9.0).abs() < 0.2)),
                MenuItem::action("fsize_105", i18n::tr("Medium (10.5 pt)")).with_mark(rad((cfg.font_pt - 10.5).abs() < 0.2)),
                MenuItem::action("fsize_12", i18n::tr("Large (12 pt)")).with_mark(rad((cfg.font_pt - 12.0).abs() < 0.2)),
            ],
        ),
        MenuItem::submenu(
            i18n::tr("Network units"),
            vec![
                MenuItem::action("net_0", i18n::tr("Kbps / Mbps (automatic)")).with_mark(rad(cfg.net_unit == 0)),
                MenuItem::action("net_1", i18n::tr("KB/s / MB/s (automatic)")).with_mark(rad(cfg.net_unit == 1)),
                MenuItem::action("net_2", i18n::tr("Kbps")).with_mark(rad(cfg.net_unit == 2)),
                MenuItem::action("net_3", i18n::tr("Mbps")).with_mark(rad(cfg.net_unit == 3)),
                MenuItem::action("net_4", i18n::tr("KB/s")).with_mark(rad(cfg.net_unit == 4)),
                MenuItem::action("net_5", i18n::tr("MB/s")).with_mark(rad(cfg.net_unit == 5)),
            ],
        ),
        MenuItem::Separator,
        MenuItem::submenu(
            i18n::tr("Set default tab"),
            vec![
                MenuItem::action("deftab_", i18n::tr("Last used")).with_mark(rad(cfg.default_tab.is_empty())),
                MenuItem::action("deftab_processes", i18n::tr("Processes")).with_mark(rad(cfg.default_tab == "processes")),
                MenuItem::action("deftab_performance", i18n::tr("Performance")).with_mark(rad(cfg.default_tab == "performance")),
                MenuItem::action("deftab_history", i18n::tr("App history")).with_mark(rad(cfg.default_tab == "history")),
                MenuItem::action("deftab_startup", i18n::tr("Startup")).with_mark(rad(cfg.default_tab == "startup")),
                MenuItem::action("deftab_users", i18n::tr("Users")).with_mark(rad(cfg.default_tab == "users")),
                MenuItem::action("deftab_details", i18n::tr("Details")).with_mark(rad(cfg.default_tab == "details")),
                MenuItem::action("deftab_services", i18n::tr("Services")).with_mark(rad(cfg.default_tab == "services")),
            ],
        ),
    ]
}

fn query_app_pids_raw(
    conn: &RustConnection,
    root: Window,
    atoms: &XAtoms,
    mapped: bool,
) -> HashSet<u32> {
    let mut set = HashSet::new();
    let my_pid = std::process::id();
    // Two round trips per tick regardless of the window count: the client list, then ALL
    // per-window property requests pipelined (a blocking reply per property and window used
    // to wake this thread 1 + 3 * windows times every telemetry tick).
    let wins: Vec<Window> = conn
        .get_property(false, root, atoms.net_client_list, AtomEnum::WINDOW, 0, 256)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default();
    let cookies: Vec<_> = wins
        .iter()
        .map(|&w| {
            (
                conn.get_property(false, w, atoms.net_wm_window_type, AtomEnum::ATOM, 0, 8).ok(),
                conn.get_property(false, w, atoms.net_wm_state, AtomEnum::ATOM, 0, 16).ok(),
                conn.get_property(false, w, atoms.net_wm_pid, AtomEnum::CARDINAL, 0, 1).ok(),
            )
        })
        .collect();
    for (tc, sc, pc) in cookies {
        let first_ty = tc
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut it| it.next()));
        let skip_taskbar = sc
            .and_then(|c| c.reply().ok())
            .map(|r| r.value32().is_some_and(|mut it| it.any(|a| a == atoms.net_wm_state_skip_taskbar)))
            .unwrap_or(false);
        let pid = pc
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut it| it.next()));
        if app_window_counts(
            first_ty,
            skip_taskbar,
            atoms.net_wm_window_type_normal,
            atoms.net_wm_window_type_dialog,
        ) {
            if let Some(pid) = pid.filter(|&p| p > 1) {
                set.insert(pid);
            }
        }
    }
    include_self_if_mapped(&mut set, mapped, my_pid);
    set
}

/// A client-list window counts as an app window when it is untyped or a normal / dialog
/// window, and is not flagged skip-taskbar.
fn app_window_counts(first_type: Option<u32>, skip_taskbar: bool, normal: u32, dialog: u32) -> bool {
    first_type.is_none_or(|t| t == normal || t == dialog) && !skip_taskbar
}

#[allow(clippy::too_many_arguments)]
fn tick_live_host_during_popup(
    conn: &RustConnection,
    root: Window,
    win: Window,
    gc: u32,
    depth: u8,
    scale: f32,
    width: u32,
    height: u32,
    atoms: &XAtoms,
    mapped: bool,
    surf: &mut ShmSurface,
    hits: &mut Vec<HitRect>,
    text: &mut TextEngine,
    icons: &mut IconLoader,
    tel: &mut Telemetry,
    cfg: &TaskMgrConfig,
    ui: &mut UiState,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) {
    if cfg.speed == 3 {
        return;
    }
    let tick_iv = Duration::from_millis(cfg.interval_ms());
    if last_tick.elapsed() < tick_iv {
        return;
    }
    *last_tick = Instant::now();
    let ap = query_app_pids_raw(conn, root, atoms, mapped);
    tel.sample_sys(true, Some(&ap));
    let w = width.max(160);
    let h = height.max(110);
    surf.ensure_size(conn, w, h);
    let pal = TmPalette::current(cfg.effective_light());
    render_frame_into(surf, text, icons, tel, cfg, ui, &pal, scale, hits);
    let _ = surf.present(conn, win, gc, depth);
    let _ = conn.flush();
    if let Some(ref mut tr) = tray_handle {
        let samples = tel.cpu_hist.slice_last(32);
        tr.update(tel.cpu_pct, &samples, &tray_tooltip(tel));
    }
}

#[allow(clippy::too_many_arguments)]
fn show_menu_on_xui(
    xui: &mut XUi,
    items: &[MenuItem],
    root_x: i32,
    root_y: i32,
    tel: &mut Telemetry,
    cfg: &TaskMgrConfig,
    ui: &mut UiState,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) -> Option<String> {
    let light = cfg.effective_light();
    let conn = &xui.conn;
    let screen_num = xui.screen_num;
    let win = xui.win;
    let root = xui.root;
    let gc = xui.gc;
    let depth = xui.depth;
    let scale = xui.scale;
    let width = xui.width;
    let height = xui.height;
    let atoms = &xui.atoms;
    let mapped = xui.mapped;
    let surf = &mut xui.surf;
    let hits = &mut xui.hits;
    let mut on_host_event = |ev: PopupHostEvent, text: &mut TextEngine, icons: &mut IconLoader| {
        match ev {
            PopupHostEvent::Expose => {
                let _ = surf.present(conn, win, gc, depth);
                let _ = conn.flush();
            }
            PopupHostEvent::Tick => {
                tick_live_host_during_popup(
                    conn,
                    root,
                    win,
                    gc,
                    depth,
                    scale,
                    width,
                    height,
                    atoms,
                    mapped,
                    surf,
                    hits,
                    text,
                    icons,
                    tel,
                    cfg,
                    ui,
                    last_tick,
                    tray_handle,
                );
            }
        }
    };
    show_popup_with_tick(
        conn,
        screen_num,
        &mut xui.text,
        &mut xui.icons,
        items,
        root_x,
        root_y,
        scale,
        Some(Duration::from_secs(30)),
        Some(light),
        Some(&mut on_host_event),
    )
}

fn copy_text_to_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    let payload = text.to_string();
    let _ = std::thread::Builder::new()
        .name("thanksos-taskmgr-clip".into())
        .spawn(move || {
            if let Ok(mut child) = Command::new("xclip")
                .args(["-selection", "clipboard"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    use std::io::Write;
                    let _ = stdin.write_all(payload.as_bytes());
                }
                let _ = child.wait();
            }
        });
}

fn kill_process_tree_safe(tel: &Telemetry, root_pid: u32) {
    let my_pid = std::process::id();
    if root_pid <= 1 || root_pid == my_pid || protected::is_protected(root_pid) {
        return;
    }
    let mut stack = vec![root_pid];
    let mut to_kill = Vec::new();
    let mut seen = HashSet::new();
    while let Some(pid) = stack.pop() {
        if !seen.insert(pid) || pid == my_pid || pid <= 1 {
            continue;
        }
        to_kill.push(pid);
        for p in &tel.procs {
            if p.ppid == pid {
                stack.push(p.pid);
            }
        }
    }
    for pid in to_kill.into_iter().rev() {
        kill_pid_safe(pid, false);
    }
}

fn set_priority_safe(pid: u32, nice: i32) {
    if pid <= 1 || pid == std::process::id() || protected::is_protected(pid) {
        return;
    }
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, nice);
    }
}

/// `start` / `stop` / `restart` as the service messages put it in the active language.
fn service_verb(verb: &str) -> &'static str {
    use memtools::Str;
    memtools::tr(match verb {
        "start" => Str::VerbStart,
        "stop" => Str::VerbStop,
        _ => Str::VerbRestart,
    })
}

fn service_control_dbus(unit_short: &str, group: &str, verb: &str) -> Result<(), String> {
    let is_user = group.eq_ignore_ascii_case("user");
    let unit = if unit_short.ends_with(".service") {
        unit_short.to_string()
    } else {
        format!("{unit_short}.service")
    };
    if !is_user {
        if let Some(marker) = in_automation_session() {
            return Err(memtools::tr_with(memtools::Str::ServiceBlocked, &[("marker", marker)]));
        }
    }
    let method = match verb {
        "start" => "StartUnit",
        "stop" => "StopUnit",
        "restart" => "RestartUnit",
        _ => return Err(format!("Unknown service action: {verb}")),
    };
    let verb_ui = service_verb(verb);
    if is_user {
        let conn = crate::bus::session()
            .map_err(|e| memtools::tr_with(memtools::Str::SessionBusFailed, &[("error", &e.to_string())]))?;
        return conn
            .call_method(
                Some("org.freedesktop.systemd1"),
                "/org/freedesktop/systemd1",
                Some("org.freedesktop.systemd1.Manager"),
                method,
                &(unit.as_str(), "replace"),
            )
            .map(|_| ())
            .map_err(|e| memtools::tr_with(memtools::Str::ServiceCallFailed, &[("verb", verb_ui), ("name", &unit), ("error", &e.to_string())]));
    }
    let conn = crate::bus::system()
        .map_err(|e| memtools::tr_with(memtools::Str::SystemBusFailed, &[("error", &e.to_string())]))?;
    let proxy = zbus::blocking::proxy::Builder::<zbus::blocking::Proxy>::new(&conn)
        .destination("org.freedesktop.systemd1")
        .map_err(|e| e.to_string())?
        .path("/org/freedesktop/systemd1")
        .map_err(|e| e.to_string())?
        .interface("org.freedesktop.systemd1.Manager")
        .map_err(|e| e.to_string())?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .map_err(|e| e.to_string())?;
    proxy
        .call_with_flags::<_, _, zbus::zvariant::OwnedObjectPath>(
            method,
            zbus::proxy::MethodFlags::AllowInteractiveAuth.into(),
            &(unit.as_str(), "replace"),
        )
        .map(|_| ())
        .map_err(|e| {
            let s = e.to_string();
            if s.contains("InteractiveAuthenticationRequired") || s.contains("AccessDenied") {
                memtools::tr_with(memtools::Str::ServiceAuthFailed, &[("verb", verb_ui), ("name", &unit)])
            } else {
                memtools::tr_with(memtools::Str::ServiceCallFailed, &[("verb", verb_ui), ("name", &unit), ("error", &s)])
            }
        })
}

#[derive(Debug, Clone)]
enum DeferredCtx {
    Proc { rx: i32, ry: i32, pid: u32, group_key: Option<String> },
    Detail { rx: i32, ry: i32, pid: u32 },
    Service { rx: i32, ry: i32, idx: usize },
    AppHist { rx: i32, ry: i32, key: String, name: String },
    Startup { rx: i32, ry: i32, idx: usize },
    User { rx: i32, ry: i32, uid: u32, group_key: Option<String>, pid: Option<u32> },
    PerfSide { rx: i32, ry: i32 },
    PerfGraph { rx: i32, ry: i32 },
    GpuGraph { rx: i32, ry: i32, slot: usize },
    ColHeader { rx: i32, ry: i32, tab: TableKind, col: Option<usize> },
}

fn sort_col_index(tab: TableKind, sc: SortCol) -> Option<usize> {
    match tab {
        TableKind::Processes => match sc {
            SortCol::Name => Some(0),
            SortCol::Status => Some(1),
            SortCol::Cpu => Some(2),
            SortCol::Memory => Some(3),
            SortCol::Disk => Some(4),
            SortCol::Network => Some(5),
            SortCol::Gpu => Some(6),
            _ => None,
        },
        TableKind::Users => match sc {
            SortCol::Name => Some(0),
            SortCol::Status => Some(1),
            SortCol::Cpu => Some(2),
            SortCol::Memory => Some(3),
            SortCol::Disk => Some(4),
            SortCol::Network => Some(5),
            _ => None,
        },
        TableKind::Details => match sc {
            SortCol::Name => Some(0),
            SortCol::Pid => Some(1),
            SortCol::Status => Some(2),
            SortCol::User => Some(3),
            SortCol::Cpu => Some(4),
            SortCol::Memory => Some(5),
            _ => None,
        },
        _ => None,
    }
}

struct ColDrag {
    tab: TableKind,
    col: usize,
    start_x_px: i32,
    start_w_log: i32,
    tw_log: i32,
    moved: bool,
}

/// Exact C++ `PerformanceTab::summaryListSize()` (`tab_perf.cpp:1885`, `mainwindow.cpp:728`):
/// tight width `250` (or `188` when graphs hidden) and tight height `n_cards * card_h + 12`,
/// clamped cleanly to `(work_area_height_logical - 80)`!
pub fn compute_summary_logical_size(n_cards: usize, show_graphs: bool, work_h_logical: i32) -> (i32, i32) {
    let w = if show_graphs { 250 } else { 188 };
    let card_h = if show_graphs { 62 } else { 44 };
    let want_h = (n_cards.max(1) as i32) * card_h + 12;
    let room = (work_h_logical - 80).max(180);
    (w, want_h.min(room))
}

fn set_summary_mode(
    xui: &mut XUi,
    ui: &mut UiState,
    tel: &Telemetry,
    saved_geom: &mut Option<(i32, i32, u32, u32)>,
    new_mode: u8,
) {
    if ui.summary_mode == new_mode {
        return;
    }
    let old_mode = ui.summary_mode;
    ui.summary_mode = new_mode;
    if new_mode == 1 {
        if old_mode == 0 {
            *saved_geom = Some(xui.query_outer_geometry());
        }
        let n_cards = ui.perf_card_ids.len().max(tel.perf_card_count());
        let (_, _, _, wa_h) = xui.work_area();
        let wa_h_log = ((wa_h as f32) / xui.scale.max(0.5)).round() as i32;
        let (sw, sh) = compute_summary_logical_size(n_cards, ui.show_side_graphs, wa_h_log);
        xui.resize_logical(sw, sh);
    } else if new_mode == 0 && old_mode == 1 {
        if let Some((gx, gy, gw, gh)) = saved_geom.take() {
            xui.set_geometry_px(gx, gy, gw, gh);
        } else {
            xui.resize_logical(WIN_W_LOGICAL, WIN_H_LOGICAL);
        }
    }
}

fn toggle_summary_view(
    xui: &mut XUi,
    ui: &mut UiState,
    tel: &Telemetry,
    saved_geom: &mut Option<(i32, i32, u32, u32)>,
) {
    let want = if ui.summary_mode == 1 { 0 } else { 1 };
    set_summary_mode(xui, ui, tel, saved_geom, want);
}

fn toggle_graph_summary_view(
    xui: &mut XUi,
    ui: &mut UiState,
    tel: &Telemetry,
    saved_geom: &mut Option<(i32, i32, u32, u32)>,
) {
    let want = if ui.summary_mode == 2 { 0 } else { 2 };
    set_summary_mode(xui, ui, tel, saved_geom, want);
}

fn open_affinity_modal(xui: &mut XUi, tel: &Telemetry, cfg: &TaskMgrConfig, pid: u32) {
    let name = tel
        .procs
        .iter()
        .find(|p| p.pid == pid)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| format!("PID {pid}"));
    let conn = &xui.conn;
    let screen_num = xui.screen_num;
    let win = xui.win;
    let gc = xui.gc;
    let depth = xui.depth;
    let scale = xui.scale;
    let surf = &xui.surf;
    let pkeys = &xui.pkeys;
    dialogs::show_affinity_dialog(
        conn,
        screen_num,
        win,
        pkeys,
        &mut xui.text,
        scale,
        cfg.effective_light(),
        pid,
        &name,
        tel.cpu_meta.logical as usize,
        || {
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.flush();
        },
    );
}

fn open_properties_modal(xui: &mut XUi, tel: &Telemetry, cfg: &TaskMgrConfig, pid: u32) {
    let Some(info) = read_process_details(pid, &tel.procs, tel.cpu_meta.logical as usize) else {
        return;
    };
    let conn = &xui.conn;
    let screen_num = xui.screen_num;
    let win = xui.win;
    let gc = xui.gc;
    let depth = xui.depth;
    let scale = xui.scale;
    let surf = &xui.surf;
    let pkeys = &xui.pkeys;
    dialogs::show_properties_dialog(
        conn,
        screen_num,
        win,
        pkeys,
        &mut xui.text,
        scale,
        cfg.effective_light(),
        &info,
        || {
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.flush();
        },
    );
}

fn build_span_items(cur_span: usize, prefix: &str) -> Vec<MenuItem> {
    let rad = |b: bool| if b { MenuMark::Radio } else { MenuMark::None };
    [
        (60usize, "60 seconds"),
        (120, "2 minutes"),
        (300, "5 minutes"),
        (900, "15 minutes"),
        (1800, "30 minutes"),
    ]
    .into_iter()
    .map(|(n, lbl)| MenuItem::action(format!("{prefix}{n}"), i18n::tr(lbl)).with_mark(rad(cur_span == n)))
    .collect()
}

fn build_gpu_slot_items(cfg: &TaskMgrConfig, slot_idx: usize, video_unsplit: bool) -> Vec<MenuItem> {
    let slots = cfg.normalized_gpu_slots();
    let cur = slots.get(slot_idx).map(|s| s.as_str()).unwrap_or("3d");
    ALL_GPU_METRIC_IDS
        .iter()
        .map(|&id| {
            MenuItem::action(
                format!("gmetric_{id}"),
                i18n::tr(gpu_metric_label_for(id, video_unsplit)),
            )
            .with_mark(if cur == id { MenuMark::Radio } else { MenuMark::None })
            .with_enabled(true)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn show_gpu_slot_menu(
    xui: &mut XUi,
    slot_idx: usize,
    anchor_x: i32,
    anchor_y: i32,
    tel: &mut Telemetry,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    video_unsplit: bool,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) {
    let items = build_gpu_slot_items(cfg, slot_idx, video_unsplit);
    let (rx, ry) = xui.translate_to_root(anchor_x as i16, anchor_y as i16);
    if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
        if let Some(mid) = act.strip_prefix("gmetric_") {
            if cfg.set_gpu_slot(slot_idx, mid) {
                cfg.save();
            }
        }
    }
}

fn build_top_menu_items(menu_idx: usize, cfg: &TaskMgrConfig, ui: &UiState) -> Vec<MenuItem> {
    match menu_idx {
        0 => vec![
            MenuItem::action("run_new", i18n::tr("Run new task")),
            MenuItem::Separator,
            MenuItem::action("exit", i18n::tr("Exit")),
        ],
        1 => build_options_menu(cfg),
        _ => vec![
            MenuItem::action("refresh", i18n::tr("Refresh now")).with_shortcut("F5"),
            MenuItem::submenu(
                i18n::tr("Update speed"),
                vec![
                    MenuItem::action("speed_4", i18n::tr("Ultra High (0.1s)")).with_mark(if cfg.speed == 4 { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("speed_0", i18n::tr("High (0.5s)")).with_mark(if cfg.speed == 0 { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("speed_1", i18n::tr("Normal (1s)")).with_mark(if cfg.speed == 1 { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("speed_2", i18n::tr("Low (2s)")).with_mark(if cfg.speed == 2 { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("speed_3", i18n::tr("Paused")).with_mark(if cfg.speed == 3 { MenuMark::Radio } else { MenuMark::None }),
                ],
            ),
            MenuItem::submenu(i18n::tr("Graph time span"), build_span_items(cfg.span, "span_")),
            MenuItem::Separator,
            MenuItem::action("summary_view", i18n::tr("Summary view")).with_mark(if ui.summary_mode == 1 { MenuMark::Check } else { MenuMark::None }),
            MenuItem::action("group_by_type", i18n::tr("Group by type")).with_mark(if cfg.group_by_type { MenuMark::Check } else { MenuMark::None }),
            MenuItem::action("expand_all", i18n::tr("Expand all")),
            MenuItem::action("collapse_all", i18n::tr("Collapse all")),
        ],
    }
}

/// Seamless menubar dropdown loop: flying over `File` / `Options` / `View` immediately switches
/// menus with zero extra clicks via `show_menubar_menu_with_tick` while live graphs keep updating!
#[allow(clippy::too_many_arguments)]
fn show_top_menu(
    xui: &mut XUi,
    initial_idx: usize,
    anchor_x: i32,
    anchor_y: i32,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    tel: &mut Telemetry,
    saved_geom: &mut Option<(i32, i32, u32, u32)>,
    quit_flag: &mut bool,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) -> bool {
    // Collect root-space rects of `HitTarget::Menu(0..3)` (`File`, `Options`, `View`)
    let mut menubar_rects = vec![(0i32, 0i32, 0i32, 0i32); 3];
    for h in &xui.hits {
        if let HitTarget::Menu(idx) = h.target {
            if idx < menubar_rects.len() {
                let (rx, ry) = xui.translate_to_root(h.x as i16, h.y as i16);
                menubar_rects[idx] = (rx, ry, h.w, h.h);
            }
        }
    }

    let mut cur_idx = initial_idx.min(2);
    let mut picked: Option<String> = None;
    loop {
        ui.active_top_menu = Some(cur_idx);
        xui.paint(tel, cfg, ui);
        let items = build_top_menu_items(cur_idx, cfg, ui);
        let (rx, ry) = if let Some(&(mx, my, mw, mh)) = menubar_rects.get(cur_idx) {
            if mw > 0 && mh > 0 {
                (mx, my + mh)
            } else {
                xui.translate_to_root(anchor_x as i16, anchor_y as i16)
            }
        } else {
            xui.translate_to_root(anchor_x as i16, anchor_y as i16)
        };

        let light = cfg.effective_light();
        let outcome = {
            let conn = &xui.conn;
            let screen_num = xui.screen_num;
            let win = xui.win;
            let root = xui.root;
            let gc = xui.gc;
            let depth = xui.depth;
            let scale = xui.scale;
            let width = xui.width;
            let height = xui.height;
            let atoms = &xui.atoms;
            let mapped = xui.mapped;
            let surf = &mut xui.surf;
            let hits = &mut xui.hits;
            let mut on_host_event = |ev: PopupHostEvent, text: &mut TextEngine, icons: &mut IconLoader| {
                match ev {
                    PopupHostEvent::Expose => {
                        let _ = surf.present(conn, win, gc, depth);
                        let _ = conn.flush();
                    }
                    PopupHostEvent::Tick => {
                        tick_live_host_during_popup(
                            conn,
                            root,
                            win,
                            gc,
                            depth,
                            scale,
                            width,
                            height,
                            atoms,
                            mapped,
                            surf,
                            hits,
                            text,
                            icons,
                            tel,
                            cfg,
                            ui,
                            last_tick,
                            tray_handle,
                        );
                    }
                }
            };
            show_menubar_menu_with_tick(
                conn,
                screen_num,
                &mut xui.text,
                &mut xui.icons,
                &items,
                rx,
                ry,
                scale,
                Some(Duration::from_secs(30)),
                Some(light),
                Some(&mut on_host_event),
                &menubar_rects,
                cur_idx,
            )
        };
        match outcome {
            MenuOutcome::SwitchMenu(next_idx) if next_idx < 3 && next_idx != cur_idx => {
                cur_idx = next_idx;
                continue;
            }
            MenuOutcome::Picked(id) => {
                picked = Some(id);
                break;
            }
            _ => break,
        }
    }
    ui.active_top_menu = None;
    let Some(act) = picked else { return true };
    match act.as_str() {
        "run_new" => {
            let conn = &xui.conn;
            let win = xui.win;
            let gc = xui.gc;
            let depth = xui.depth;
            let scale = xui.scale;
            let screen_num = xui.screen_num;
            let light = cfg.effective_light();
            let chosen = {
                let surf = &xui.surf;
                dialogs::show_run_task_dialog(
                    conn,
                    screen_num,
                    win,
                    &mut xui.text,
                    &xui.pkeys,
                    scale,
                    light,
                    || {
                        let _ = surf.present(conn, win, gc, depth);
                    },
                )
            };
            if let Some((cmd_text, as_admin)) = chosen {
                execute_run_new_task(xui, cfg, &cmd_text, as_admin);
            }
        }
        "exit" => *quit_flag = true,
        "always_on_top" => {
            cfg.always_on_top = !cfg.always_on_top;
            xui.apply_always_on_top(cfg.always_on_top);
            cfg.save();
        }
        "minimize_on_use" => { cfg.minimize_on_use = !cfg.minimize_on_use; cfg.save(); }
        "hide_when_minimized" => { cfg.hide_when_minimized = !cfg.hide_when_minimized; cfg.save(); }
        "tray_icon" => { cfg.tray_icon = !cfg.tray_icon; cfg.save(); }
        "keep_running" => { cfg.keep_running = !cfg.keep_running; cfg.save(); }
        "record_app_history" => {
            cfg.record_app_history = !cfg.record_app_history;
            tel.record_app_history = cfg.record_app_history;
            cfg.save();
        }
        "confirm_end_task" => { cfg.confirm_end_task = !cfg.confirm_end_task; cfg.save(); }
        "theme_follow" => { cfg.theme_mode = "follow".into(); cfg.save(); }
        "theme_dark" => { cfg.theme_mode = "dark".into(); cfg.save(); }
        "theme_light" => { cfg.theme_mode = "light".into(); cfg.save(); }
        "style_follow" => {
            cfg.ui_style_mode = "follow".into();
            theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);
            cfg.save();
        }
        "style_classic" => {
            cfg.ui_style_mode = "classic".into();
            theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);
            cfg.save();
        }
        "style_modern" => {
            cfg.ui_style_mode = "modern".into();
            theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);
            cfg.save();
        }
        "font_shell" => {
            cfg.font_family.clear();
            xui.apply_font_family(&cfg.font_family);
            cfg.save();
        }
        "font_lib" => {
            cfg.font_family = "Liberation Sans".into();
            xui.apply_font_family(&cfg.font_family);
            cfg.save();
        }
        "fsize_9" => { cfg.font_pt = 9.0; cfg.save(); }
        "fsize_105" => { cfg.font_pt = 10.5; cfg.save(); }
        "fsize_12" => { cfg.font_pt = 12.0; cfg.save(); }
        "net_0" => { cfg.net_unit = 0; cfg.save(); }
        "net_1" => { cfg.net_unit = 1; cfg.save(); }
        "net_2" => { cfg.net_unit = 2; cfg.save(); }
        "net_3" => { cfg.net_unit = 3; cfg.save(); }
        "net_4" => { cfg.net_unit = 4; cfg.save(); }
        "net_5" => { cfg.net_unit = 5; cfg.save(); }
        s if s.starts_with("deftab_") => {
            cfg.default_tab = s.trim_start_matches("deftab_").to_string();
            cfg.save();
        }
        "refresh" => {
            let ap = xui.query_app_pids();
            tel.sample_sys(true, Some(&ap));
        }
        "speed_4" => { cfg.set_speed(4); cfg.save(); }
        "speed_0" => { cfg.set_speed(0); cfg.save(); }
        "speed_1" => { cfg.set_speed(1); cfg.save(); }
        "speed_2" => { cfg.set_speed(2); cfg.save(); }
        "speed_3" => { cfg.set_speed(3); cfg.save(); }
        s if s.starts_with("span_") => {
            if let Ok(n) = s.trim_start_matches("span_").parse::<usize>() {
                cfg.span = normalize_span(n);
                cfg.save();
            }
        }
        "summary_view" => {
            ui.tab = MainTab::Performance;
            toggle_summary_view(xui, ui, tel, saved_geom);
        }
        "group_by_type" => { cfg.group_by_type = !cfg.group_by_type; cfg.save(); }
        "expand_all" => {
            ui.apps_expanded = true;
            ui.bg_expanded = true;
            ui.sys_expanded = true;
            ui.collapsed_pids.clear();
            for g in &tel.groups {
                if g.children.len() > 1 {
                    ui.expanded_groups.insert(g.key.clone());
                }
            }
        }
        "collapse_all" => {
            ui.collapse_all_groups();
        }
        _ => {}
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn show_span_menu(
    xui: &mut XUi,
    ax: i32,
    ay: i32,
    tel: &mut Telemetry,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) {
    let items = build_span_items(cfg.span, "");
    let (rx, ry) = xui.translate_to_root(ax as i16, (ay - 120).max(0) as i16);
    if let Some(v) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
        if let Ok(n) = v.parse::<usize>() {
            cfg.span = normalize_span(n);
            cfg.save();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_speed_menu(
    xui: &mut XUi,
    ax: i32,
    ay: i32,
    tel: &mut Telemetry,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) {
    let items = vec![
        MenuItem::action("4", i18n::tr("Ultra High (10x / 0.1s)")).with_mark(if cfg.speed == 4 { MenuMark::Radio } else { MenuMark::None }),
        MenuItem::action("0", i18n::tr("High (2x / 0.5s)")).with_mark(if cfg.speed == 0 { MenuMark::Radio } else { MenuMark::None }),
        MenuItem::action("1", i18n::tr("Normal (1x / 1s)")).with_mark(if cfg.speed == 1 { MenuMark::Radio } else { MenuMark::None }),
        MenuItem::action("2", i18n::tr("Low (2s)")).with_mark(if cfg.speed == 2 { MenuMark::Radio } else { MenuMark::None }),
        MenuItem::action("3", i18n::tr("Paused")).with_mark(if cfg.speed == 3 { MenuMark::Radio } else { MenuMark::None }),
    ];
    let (rx, ry) = xui.translate_to_root(ax as i16, (ay - 125).max(0) as i16);
    if let Some(v) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
        if let Ok(n) = v.parse::<usize>() {
            cfg.set_speed(n);
            cfg.save();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_tab_context_menu(
    xui: &mut XUi,
    ctx: DeferredCtx,
    tel: &mut Telemetry,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    saved_geom: &mut Option<(i32, i32, u32, u32)>,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) {
    let light = cfg.effective_light();
    match ctx {
        DeferredCtx::Proc { rx, ry, pid, group_key } => {
            let prot = protected::is_protected(pid);
            let proc_opt = tel.procs.iter().find(|p| p.pid == pid).cloned();
            let cur_prio = proc_opt.as_ref().map(|p| p.priority.as_str()).unwrap_or("Normal");
            let is_stopped = proc_opt.as_ref().is_some_and(|p| p.status.eq_ignore_ascii_case("Suspended"));
            let rad = |b: bool| if b { MenuMark::Radio } else { MenuMark::None };
            let grp_pids: Vec<u32> = group_key
                .as_ref()
                .and_then(|k| tel.groups.iter().find(|g| &g.key == k))
                .map(|g| g.children.iter().map(|c| c.pid).collect())
                .unwrap_or_else(|| vec![pid]);
            let win_ids = xui.find_windows_for_pids(&grp_pids);
            let has_win = !win_ids.is_empty();
            let restart_key = proc_opt
                .as_ref()
                .and_then(|p| shell_restart_name(&p.name, &p.cmdline));
            let can_expand = group_key
                .as_ref()
                .and_then(|k| tel.groups.iter().find(|g| &g.key == k))
                .is_some_and(|g| g.children.len() > 1);
            let mut items = Vec::new();
            if can_expand {
                let is_exp = group_key.as_ref().is_some_and(|k| ui.expanded_groups.contains(k));
                items.push(MenuItem::action("toggle_expand", if is_exp { i18n::tr("Collapse") } else { i18n::tr("Expand") }));
                items.push(MenuItem::Separator);
            }
            if has_win {
                items.push(MenuItem::action("switch_to", i18n::tr("Switch to")));
                items.push(MenuItem::action("bring_front", i18n::tr("Bring to front")));
                items.push(MenuItem::action("win_minimize", i18n::tr("Minimize")));
                items.push(MenuItem::action("win_maximize", i18n::tr("Maximize")));
                items.push(MenuItem::Separator);
            }
            if restart_key.is_some() {
                items.push(MenuItem::action("restart_shell", i18n::tr("Restart")));
            }
            items.push(MenuItem::action("end_task", i18n::tr("End task")).with_enabled(!prot));
            items.push(MenuItem::action("force_kill", i18n::tr("Force kill (SIGKILL)")).with_danger().with_enabled(!prot));
            items.push(MenuItem::action("suspend", if is_stopped { i18n::tr("Resume") } else { i18n::tr("Suspend") }).with_enabled(!prot));
            items.push(MenuItem::Separator);
            items.push(MenuItem::submenu(
                i18n::tr("Set priority"),
                vec![
                    MenuItem::action("prio_-20", i18n::tr("Realtime")).with_mark(rad(cur_prio == "Realtime")).with_enabled(!prot),
                    MenuItem::action("prio_-10", i18n::tr("High")).with_mark(rad(cur_prio == "High")).with_enabled(!prot),
                    MenuItem::action("prio_-5", i18n::tr("Above normal")).with_mark(rad(cur_prio == "Above normal")).with_enabled(!prot),
                    MenuItem::action("prio_0", i18n::tr("Normal")).with_mark(rad(cur_prio == "Normal")).with_enabled(!prot),
                    MenuItem::action("prio_5", i18n::tr("Below normal")).with_mark(rad(cur_prio == "Below normal")).with_enabled(!prot),
                    MenuItem::action("prio_19", i18n::tr("Low")).with_mark(rad(cur_prio == "Low")).with_enabled(!prot),
                ],
            ));
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("go_details", i18n::tr("Go to details")));
            items.push(MenuItem::action("open_loc", i18n::tr("Open file location")));
            items.push(MenuItem::action("search_online", i18n::tr("Search online")));
            items.push(MenuItem::action("copy_cmd", i18n::tr("Copy path/command")));
            items.push(MenuItem::action("properties", t(MsgKey::Properties)));
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "toggle_expand" => {
                        if let Some(k) = group_key {
                            ui.toggle_group_collapse(&k);
                        }
                    }
                    "switch_to" => {
                        if let Some(&w) = win_ids.first() {
                            xui.activate_window(w);
                            if cfg.minimize_on_use {
                                xui.minimize_self();
                            }
                        }
                    }
                    "bring_front" => {
                        for &w in &win_ids {
                            xui.raise_window(w);
                        }
                    }
                    "win_minimize" => {
                        for &w in &win_ids {
                            xui.minimize_window(w);
                        }
                    }
                    "win_maximize" => {
                        for &w in &win_ids {
                            xui.maximize_window(w);
                        }
                    }
                    "restart_shell" => {
                        if let Some(short) = restart_key {
                            restart_shell_app(short);
                        }
                    }
                    "end_task" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, false, false);
                        }
                    }
                    "force_kill" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, true, false);
                        }
                    }
                    "suspend" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, if is_stopped { libc::SIGCONT } else { libc::SIGSTOP });
                        }
                    }
                    s if s.starts_with("prio_") => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            if let Ok(n) = s.trim_start_matches("prio_").parse::<i32>() {
                                set_priority_safe(pid, n);
                            }
                        }
                    }
                    "go_details" => {
                        ui.tab = MainTab::Details;
                        ui.selected_pid = Some(pid);
                        ui.scroll_row = 0;
                    }
                    "open_loc" => {
                        if let Some(p) = proc_opt {
                            open_file_location(&p.exe_path);
                        }
                    }
                    "search_online" => {
                        if let Some(p) = proc_opt {
                            search_online(&p.name);
                        }
                    }
                    "copy_cmd" => {
                        if let Some(p) = proc_opt {
                            let txt = if !p.cmdline.is_empty() { &p.cmdline } else { &p.exe_path };
                            copy_text_to_clipboard(txt);
                        }
                    }
                    "properties" => {
                        open_properties_modal(xui, tel, cfg, pid);
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::Detail { rx, ry, pid } => {
            let prot = protected::is_protected(pid);
            let proc_opt = tel.procs.iter().find(|p| p.pid == pid).cloned();
            let cur_prio = proc_opt.as_ref().map(|p| p.priority.as_str()).unwrap_or("Normal");
            let is_stopped = proc_opt.as_ref().is_some_and(|p| p.status.eq_ignore_ascii_case("Suspended"));
            let svc_unit = proc_opt
                .as_ref()
                .and_then(|p| resolve_service_unit(&p.cgroup_unit));
            let rad = |b: bool| if b { MenuMark::Radio } else { MenuMark::None };
            let chk = |b: bool| if b { MenuMark::Check } else { MenuMark::None };
            let items = vec![
                MenuItem::action("end_task", i18n::tr("End task")).with_enabled(!prot),
                MenuItem::action("end_tree", i18n::tr("End process tree")).with_enabled(!prot),
                MenuItem::action("suspend", if is_stopped { i18n::tr("Resume") } else { i18n::tr("Suspend") }).with_enabled(!prot),
                MenuItem::submenu(
                    i18n::tr("Send signal"),
                    vec![
                        MenuItem::action("sig_INT", i18n::tr("SIGINT (Interrupt)")).with_enabled(!prot),
                        MenuItem::action("sig_HUP", i18n::tr("SIGHUP (Hangup / Reload)")).with_enabled(!prot),
                        MenuItem::action("sig_STOP", i18n::tr("SIGSTOP (Pause)")).with_enabled(!prot),
                        MenuItem::action("sig_CONT", i18n::tr("SIGCONT (Continue)")).with_enabled(!prot),
                    ],
                ),
                MenuItem::Separator,
                MenuItem::submenu(
                    i18n::tr("Set priority"),
                    vec![
                        MenuItem::action("prio_-20", i18n::tr("Realtime")).with_mark(rad(cur_prio == "Realtime")).with_enabled(!prot),
                        MenuItem::action("prio_-10", i18n::tr("High")).with_mark(rad(cur_prio == "High")).with_enabled(!prot),
                        MenuItem::action("prio_-5", i18n::tr("Above normal")).with_mark(rad(cur_prio == "Above normal")).with_enabled(!prot),
                        MenuItem::action("prio_0", i18n::tr("Normal")).with_mark(rad(cur_prio == "Normal")).with_enabled(!prot),
                        MenuItem::action("prio_5", i18n::tr("Below normal")).with_mark(rad(cur_prio == "Below normal")).with_enabled(!prot),
                        MenuItem::action("prio_19", i18n::tr("Low")).with_mark(rad(cur_prio == "Low")).with_enabled(!prot),
                    ],
                ),
                MenuItem::action("set_affinity", i18n::tr("Set affinity")).with_enabled(!prot),
                MenuItem::action("wait_chain", i18n::tr("Analyze wait chain")),
                MenuItem::action("go_service", i18n::tr("Go to service(s)")).with_enabled(svc_unit.is_some()),
                MenuItem::Separator,
                MenuItem::action("open_loc", i18n::tr("Open file location")),
                MenuItem::action("properties", t(MsgKey::Properties)),
                MenuItem::action("search_online", i18n::tr("Search online")),
                MenuItem::action("copy_cmd", i18n::tr("Copy command line")),
                MenuItem::Separator,
                MenuItem::action("toggle_kthreads", i18n::tr("Show kernel threads")).with_mark(chk(ui.show_kernel_threads)),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "end_task" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, false, false);
                        }
                    }
                    "end_tree" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, false, true);
                        }
                    }
                    "suspend" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, if is_stopped { libc::SIGCONT } else { libc::SIGSTOP });
                        }
                    }
                    "sig_TERM" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, false, false);
                        }
                    }
                    "sig_INT" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, libc::SIGINT);
                        }
                    }
                    "sig_HUP" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, libc::SIGHUP);
                        }
                    }
                    "sig_STOP" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, libc::SIGSTOP);
                        }
                    }
                    "sig_CONT" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            send_signal_safe(pid, libc::SIGCONT);
                        }
                    }
                    "sig_KILL" => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            confirm_and_end_pid(xui, tel, cfg, pid, true, false);
                        }
                    }
                    s if s.starts_with("prio_") => {
                        if ui.is_pid_visible_in_rendered_rows(pid) {
                            if let Ok(n) = s.trim_start_matches("prio_").parse::<i32>() {
                                set_priority_safe(pid, n);
                            }
                        }
                    }
                    "set_affinity" => {
                        open_affinity_modal(xui, tel, cfg, pid);
                    }
                    "wait_chain" => {
                        let conn = &xui.conn;
                        let win = xui.win;
                        let gc = xui.gc;
                        let depth = xui.depth;
                        let scale = xui.scale;
                        let screen_num = xui.screen_num;
                        let end_req = {
                            let surf = &xui.surf;
                            dialogs::show_wait_chain_dialog(
                                conn,
                                screen_num,
                                win,
                                &mut xui.text,
                                &xui.pkeys,
                                scale,
                                light,
                                pid,
                                &tel.procs,
                                || {
                                    let _ = surf.present(conn, win, gc, depth);
                                },
                            )
                        };
                        if let Some(target_pid) = end_req {
                            confirm_and_end_pid(xui, tel, cfg, target_pid, false, false);
                        }
                    }
                    "go_service" => {
                        if let Some(unit) = svc_unit {
                            tel.ensure_services_loaded();
                            ui.tab = MainTab::Services;
                            ui.selected_service = tel
                                .services
                                .iter()
                                .position(|s| s.name.eq_ignore_ascii_case(&unit));
                            ui.scroll_row = ui.selected_service.unwrap_or(0);
                        }
                    }
                    "open_loc" => {
                        if let Some(p) = proc_opt {
                            open_file_location(&p.exe_path);
                        }
                    }
                    "properties" => {
                        open_properties_modal(xui, tel, cfg, pid);
                    }
                    "search_online" => {
                        if let Some(p) = proc_opt {
                            search_online(&p.name);
                        }
                    }
                    "copy_cmd" => {
                        if let Some(p) = proc_opt {
                            copy_text_to_clipboard(&p.cmdline);
                        }
                    }
                    "toggle_kthreads" => {
                        ui.show_kernel_threads = !ui.show_kernel_threads;
                        ui.scroll_row = 0;
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::Service { rx, ry, idx } => {
            let Some(svc) = tel.services.get(idx).cloned() else { return };
            let running = svc.status == "Running" || svc.status == "Starting";
            let items = vec![
                MenuItem::action("svc_start", i18n::tr("Start")).with_enabled(!running),
                MenuItem::action("svc_stop", i18n::tr("Stop")).with_enabled(running || svc.status == "Finished"),
                MenuItem::action("svc_restart", i18n::tr("Restart")),
                MenuItem::Separator,
                MenuItem::action("open_services", i18n::tr("Open Services")),
                MenuItem::action("go_details", i18n::tr("Go to details")).with_enabled(svc.pid.is_some_and(|p| p > 0)),
                MenuItem::action("search_online", i18n::tr("Search online")),
                MenuItem::action("copy_name", i18n::tr("Copy name")),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "svc_start" | "svc_stop" | "svc_restart" => {
                        let verb = match act.as_str() {
                            "svc_start" => "start",
                            "svc_stop" => "stop",
                            _ => "restart",
                        };
                        match service_control_dbus(&svc.name, &svc.group, verb) {
                            Ok(()) => {
                                tel.reload_services();
                            }
                            Err(err) => {
                                let conn = &xui.conn;
                                let win = xui.win;
                                let gc = xui.gc;
                                let depth = xui.depth;
                                let surf = &xui.surf;
                                dialogs::show_notice_dialog(
                                    conn,
                                    xui.screen_num,
                                    win,
                                    &mut xui.text,
                                    &xui.pkeys,
                                    xui.scale,
                                    light,
                                    i18n::tr("Services"),
                                    &memtools::tr_with(memtools::Str::ServiceFailed, &[("verb", service_verb(verb)), ("name", &svc.name)]),
                                    &err,
                                    || {
                                        let _ = surf.present(conn, win, gc, depth);
                                    },
                                );
                            }
                        }
                    }
                    "open_services" => spawn_detached("thanksos-services"),
                    "go_details" => {
                        if let Some(pid) = svc.pid {
                            ui.tab = MainTab::Details;
                            ui.selected_pid = Some(pid);
                            ui.scroll_row = 0;
                        }
                    }
                    "search_online" => search_online(&format!("{} service linux", svc.name)),
                    "copy_name" => copy_text_to_clipboard(&svc.name),
                    _ => {}
                }
            }
        }
        DeferredCtx::AppHist { rx, ry, key, name } => {
            let running_pid = tel
                .groups
                .iter()
                .find(|g| g.key == key || g.display_name.eq_ignore_ascii_case(&name))
                .and_then(|g| g.children.first().map(|c| c.pid));
            let prot = running_pid.is_none_or(protected::is_protected);
            let items = vec![
                MenuItem::action("switch_to", i18n::tr("Switch to")).with_enabled(running_pid.is_some()),
                MenuItem::action("end_task", i18n::tr("End task")).with_enabled(running_pid.is_some() && !prot),
                MenuItem::Separator,
                MenuItem::action("delete_hist", i18n::tr("Delete usage history")),
                MenuItem::action("copy_name", i18n::tr("Copy")),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "switch_to" => {
                        if let Some(pid) = running_pid {
                            let wins = xui.find_windows_for_pids(&[pid]);
                            if let Some(&w) = wins.first() {
                                xui.activate_window(w);
                                if cfg.minimize_on_use {
                                    xui.minimize_self();
                                }
                            } else {
                                ui.tab = MainTab::Processes;
                                ui.selected_pid = Some(pid);
                                ui.scroll_row = 0;
                            }
                        }
                    }
                    "end_task" => {
                        if let Some(pid) = running_pid {
                            confirm_and_end_pid(xui, tel, cfg, pid, false, false);
                        }
                    }
                    "delete_hist" => tel.clear_app_history(),
                    "copy_name" => copy_text_to_clipboard(&name),
                    _ => {}
                }
            }
        }
        DeferredCtx::Startup { rx, ry, idx } => {
            let Some(st) = tel.startup.get(idx).cloned() else { return };
            let items = vec![
                MenuItem::action("toggle", if st.enabled { i18n::tr("Disable") } else { i18n::tr("Enable") }),
                MenuItem::Separator,
                MenuItem::action("open_loc", i18n::tr("Open file location")),
                MenuItem::action("search_online", i18n::tr("Search online")),
                MenuItem::action("props", t(MsgKey::Properties)),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "toggle" => { tel.toggle_startup(idx); }
                    "open_loc" => open_file_location(&st.path.to_string_lossy()),
                    "search_online" => search_online(&st.name),
                    "props" => {
                        let conn = &xui.conn;
                        let win = xui.win;
                        let gc = xui.gc;
                        let depth = xui.depth;
                        let surf = &xui.surf;
                        dialogs::show_startup_properties_dialog(
                            conn,
                            xui.screen_num,
                            win,
                            &mut xui.text,
                            &xui.pkeys,
                            xui.scale,
                            light,
                            &st,
                            || {
                                let _ = surf.present(conn, win, gc, depth);
                            },
                        );
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::User { rx, ry, uid, group_key, pid } => {
            let my_uid = unsafe { libc::geteuid() };
            let mut items = Vec::new();
            if let Some(ref gk) = group_key {
                let can_exp = tel
                    .users
                    .iter()
                    .find(|u| u.uid == uid)
                    .and_then(|u| u.groups.iter().find(|g| &g.key == gk))
                    .is_some_and(|g| g.children.len() > 1);
                if can_exp {
                    let is_exp = ui.expanded_user_groups.contains(gk);
                    items.push(MenuItem::action("toggle_grp", if is_exp { i18n::tr("Collapse") } else { i18n::tr("Expand") }));
                }
                let p = pid.unwrap_or(0);
                let prot = protected::is_protected(p);
                items.push(MenuItem::action("end_task", i18n::tr("End task")).with_enabled(p > 0 && !prot));
                items.push(MenuItem::action("go_details", i18n::tr("Go to details")).with_enabled(p > 0));
                items.push(MenuItem::action("open_loc", i18n::tr("Open file location")).with_enabled(p > 0));
                items.push(MenuItem::action("properties", t(MsgKey::Properties)).with_enabled(p > 0));
            } else if let Some(p) = pid {
                let prot = protected::is_protected(p);
                items.push(MenuItem::action("end_task", i18n::tr("End task")).with_enabled(!prot));
                items.push(MenuItem::action("go_details", i18n::tr("Go to details")));
                items.push(MenuItem::action("open_loc", i18n::tr("Open file location")));
                items.push(MenuItem::action("properties", t(MsgKey::Properties)));
            } else {
                let is_exp = ui.expanded_users.contains(&uid);
                items.push(MenuItem::action("toggle_user", if is_exp { i18n::tr("Collapse") } else { i18n::tr("Expand") }));
                items.push(MenuItem::Separator);
                items.push(
                    MenuItem::action("sign_out", i18n::tr("Sign out"))
                        .with_danger()
                        .with_enabled(uid == my_uid),
                );
            }
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "toggle_user" => {
                        ui.toggle_user_collapse(uid);
                    }
                    "sign_out" => {
                        if uid == my_uid {
                            if let Some(marker) = in_automation_session() {
                                let conn = &xui.conn;
                                let win = xui.win;
                                let gc = xui.gc;
                                let depth = xui.depth;
                                let surf = &xui.surf;
                                dialogs::show_notice_dialog(
                                    conn,
                                    xui.screen_num,
                                    win,
                                    &mut xui.text,
                                    &xui.pkeys,
                                    xui.scale,
                                    light,
                                    i18n::tr("Sign out"),
                                    memtools::tr(memtools::Str::SignOutBlocked),
                                    &memtools::tr_with(memtools::Str::SignOutBlockedBody, &[("marker", marker)]),
                                    || {
                                        let _ = surf.present(conn, win, gc, depth);
                                    },
                                );
                            } else {
                                let conn = &xui.conn;
                                let win = xui.win;
                                let gc = xui.gc;
                                let depth = xui.depth;
                                let surf = &xui.surf;
                                let confirmed = dialogs::show_confirm_dialog(
                                    conn,
                                    xui.screen_num,
                                    win,
                                    &mut xui.text,
                                    &xui.pkeys,
                                    xui.scale,
                                    light,
                                    i18n::tr("Sign out"),
                                    i18n::tr("Sign out of this session?"),
                                    i18n::tr("Signing out will close all open programs in your desktop session. Any unsaved work will be lost."),
                                    i18n::tr("Sign out"),
                                    true,
                                    || {
                                        let _ = surf.present(conn, win, gc, depth);
                                    },
                                );
                                if confirmed {
                                    let _ = session::leave_session(session::Leave::Logout);
                                }
                            }
                        }
                    }
                    "toggle_grp" => {
                        if let Some(gk) = group_key {
                            ui.toggle_user_group_collapse(&gk);
                        }
                    }
                    "end_task" => {
                        if let Some(p) = pid {
                            if ui.is_pid_visible_in_rendered_rows(p) {
                                confirm_and_end_pid(xui, tel, cfg, p, false, false);
                            }
                        }
                    }
                    "go_details" => {
                        if let Some(p) = pid {
                            ui.tab = MainTab::Details;
                            ui.selected_pid = Some(p);
                            ui.scroll_row = 0;
                        }
                    }
                    "open_loc" => {
                        if let Some(p) = pid {
                            if let Some(pr) = tel.procs.iter().find(|pr| pr.pid == p) {
                                open_file_location(&pr.exe_path);
                            }
                        }
                    }
                    "properties" => {
                        if let Some(p) = pid {
                            open_properties_modal(xui, tel, cfg, p);
                        }
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::PerfSide { rx, ry } => {
            let items = vec![
                MenuItem::action("summary", i18n::tr("Summary view")).with_mark(if ui.summary_mode == 1 { MenuMark::Check } else { MenuMark::None }),
                MenuItem::action("toggle_graphs", if ui.show_side_graphs { i18n::tr("Hide graphs") } else { i18n::tr("Show graphs") }),
                MenuItem::submenu(i18n::tr("Graph time span"), build_span_items(cfg.span, "span_")),
                MenuItem::Separator,
                MenuItem::action("reset_order", i18n::tr("Reset order")).with_enabled(!cfg.perf_order.is_empty()),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "summary" => toggle_summary_view(xui, ui, tel, saved_geom),
                    "toggle_graphs" => {
                        ui.show_side_graphs = !ui.show_side_graphs;
                        cfg.show_side_graphs = ui.show_side_graphs;
                        cfg.save();
                    }
                    s if s.starts_with("span_") => {
                        if let Ok(n) = s.trim_start_matches("span_").parse::<usize>() {
                            cfg.span = normalize_span(n);
                            cfg.save();
                        }
                    }
                    "reset_order" => {
                        cfg.perf_order.clear();
                        cfg.save_perf_order();
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::PerfGraph { rx, ry } => {
            let rad = |b: bool| if b { MenuMark::Radio } else { MenuMark::None };
            let chk = |b: bool| if b { MenuMark::Check } else { MenuMark::None };
            let mut items = Vec::new();
            if ui.perf_sel == PerfItem::Cpu {
                items.push(MenuItem::submenu(
                    i18n::tr("Change graph to"),
                    vec![
                        MenuItem::action("cpu_overall", i18n::tr("Overall utilization")).with_mark(rad(!cfg.cpu_per_core)),
                        MenuItem::action("cpu_percore", i18n::tr("Logical processors")).with_mark(rad(cfg.cpu_per_core)),
                    ],
                ));
                items.push(MenuItem::action("kernel_times", i18n::tr("Show kernel times")).with_mark(chk(cfg.show_kernel_times)));
                items.push(MenuItem::Separator);
            }
            items.push(MenuItem::action("graph_summary", i18n::tr("Graph summary view")).with_mark(chk(ui.summary_mode == 2)));
            items.push(MenuItem::submenu(i18n::tr("Graph time span"), build_span_items(cfg.span, "span_")));

            let mut view_sub = vec![
                MenuItem::submenu(
                    i18n::tr("Update speed"),
                    vec![
                        MenuItem::action("speed_4", i18n::tr("Ultra High (0.1s)")).with_mark(rad(cfg.speed == 4)),
                        MenuItem::action("speed_0", i18n::tr("High (0.5s)")).with_mark(rad(cfg.speed == 0)),
                        MenuItem::action("speed_1", i18n::tr("Normal (1s)")).with_mark(rad(cfg.speed == 1)),
                        MenuItem::action("speed_2", i18n::tr("Low (2s)")).with_mark(rad(cfg.speed == 2)),
                        MenuItem::action("speed_3", i18n::tr("Paused")).with_mark(rad(cfg.speed == 3)),
                    ],
                ),
                MenuItem::action(
                    "toggle_graphs",
                    if ui.show_side_graphs { i18n::tr("Hide sidebar graphs") } else { i18n::tr("Show sidebar graphs") },
                ),
                MenuItem::Separator,
                MenuItem::action("sel_cpu", i18n::tr("CPU")).with_mark(rad(ui.perf_sel == PerfItem::Cpu)),
                MenuItem::action("sel_mem", i18n::tr("Memory")).with_mark(rad(ui.perf_sel == PerfItem::Memory)),
            ];
            for (gi, _) in tel.gpus.iter().enumerate() {
                view_sub.push(
                    MenuItem::action(format!("sel_gpu:{gi}"), format!("{} {gi}", i18n::tr("GPU")))
                        .with_mark(rad(ui.perf_sel == PerfItem::Gpu(gi))),
                );
            }
            for (di, d) in tel.disks.iter().enumerate() {
                view_sub.push(
                    MenuItem::action(format!("sel_disk:{di}"), d.label.clone())
                        .with_mark(rad(ui.perf_sel == PerfItem::Disk(di))),
                );
            }
            for (ni, n) in tel.nets.iter().enumerate() {
                view_sub.push(
                    MenuItem::action(format!("sel_net:{ni}"), i18n::tr_dyn(&n.label))
                        .with_mark(rad(ui.perf_sel == PerfItem::Net(ni))),
                );
            }
            items.push(MenuItem::submenu(i18n::tr("View"), view_sub));

            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "cpu_overall" => {
                        cfg.cpu_per_core = false;
                        cfg.save();
                    }
                    "cpu_percore" => {
                        cfg.cpu_per_core = true;
                        cfg.save();
                    }
                    "kernel_times" => {
                        cfg.show_kernel_times = !cfg.show_kernel_times;
                        cfg.save();
                    }
                    "graph_summary" => toggle_graph_summary_view(xui, ui, tel, saved_geom),
                    "toggle_graphs" => {
                        ui.show_side_graphs = !ui.show_side_graphs;
                        cfg.show_side_graphs = ui.show_side_graphs;
                        cfg.save();
                    }
                    "speed_4" => { cfg.set_speed(4); cfg.save(); }
                    "speed_0" => { cfg.set_speed(0); cfg.save(); }
                    "speed_1" => { cfg.set_speed(1); cfg.save(); }
                    "speed_2" => { cfg.set_speed(2); cfg.save(); }
                    "speed_3" => { cfg.set_speed(3); cfg.save(); }
                    s if s.starts_with("span_") => {
                        if let Ok(n) = s.trim_start_matches("span_").parse::<usize>() {
                            cfg.span = normalize_span(n);
                            cfg.save();
                        }
                    }
                    "sel_cpu" => ui.perf_sel = PerfItem::Cpu,
                    "sel_mem" => ui.perf_sel = PerfItem::Memory,
                    s if s.starts_with("sel_gpu:") => {
                        if let Ok(i) = s.trim_start_matches("sel_gpu:").parse::<usize>() {
                            if i < tel.gpus.len() {
                                ui.perf_sel = PerfItem::Gpu(i);
                            }
                        }
                    }
                    s if s.starts_with("sel_disk:") => {
                        if let Ok(i) = s.trim_start_matches("sel_disk:").parse::<usize>() {
                            if i < tel.disks.len() {
                                ui.perf_sel = PerfItem::Disk(i);
                            }
                        }
                    }
                    s if s.starts_with("sel_net:") => {
                        if let Ok(i) = s.trim_start_matches("sel_net:").parse::<usize>() {
                            if i < tel.nets.len() {
                                ui.perf_sel = PerfItem::Net(i);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        DeferredCtx::GpuGraph { rx, ry, slot } => {
            let video_unsplit = match ui.perf_sel {
                PerfItem::Gpu(gi) => tel.gpus.get(gi).is_some_and(|g| g.sample.video_unsplit),
                _ => false,
            };
            let items = vec![
                MenuItem::submenu(i18n::tr("Change graph to"), build_gpu_slot_items(cfg, slot, video_unsplit)),
                MenuItem::action("reset_gpu", i18n::tr("Reset GPU graphs")),
                MenuItem::Separator,
                MenuItem::action("graph_summary", i18n::tr("Graph summary view"))
                    .with_mark(if ui.summary_mode == 2 { MenuMark::Check } else { MenuMark::None }),
                MenuItem::submenu(i18n::tr("Graph time span"), build_span_items(cfg.span, "span_")),
            ];
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                if let Some(mid) = act.strip_prefix("gmetric_") {
                    if cfg.set_gpu_slot(slot, mid) {
                        cfg.save();
                    }
                } else {
                    match act.as_str() {
                        "reset_gpu" => {
                            cfg.reset_gpu_slots();
                            cfg.save();
                        }
                        "graph_summary" => toggle_graph_summary_view(xui, ui, tel, saved_geom),
                        s if s.starts_with("span_") => {
                            if let Ok(n) = s.trim_start_matches("span_").parse::<usize>() {
                                cfg.span = normalize_span(n);
                                cfg.save();
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        DeferredCtx::ColHeader { rx, ry, tab, col } => {
            let chk = |b: bool| if b { MenuMark::Check } else { MenuMark::None };
            let mut items = Vec::new();
            if col.is_some() {
                items.push(MenuItem::action("autofit_col", i18n::tr("Auto-fit this column")));
            }
            items.push(MenuItem::action("autofit_all", i18n::tr("Auto-fit all columns")));
            if tab == TableKind::Details {
                items.push(MenuItem::Separator);
                let col_labels = [
                    (1usize, i18n::tr("PID")),
                    (2, i18n::tr("Status")),
                    (3, i18n::tr("User name")),
                    (4, i18n::tr("CPU")),
                    (5, i18n::tr("Memory (private)")),
                    (6, i18n::tr("Threads")),
                    (7, i18n::tr("Priority")),
                    (8, i18n::tr("Command line")),
                ];
                let sub: Vec<MenuItem> = col_labels
                    .iter()
                    .map(|&(ci, lbl)| {
                        MenuItem::action(format!("det_col_{ci}"), lbl)
                            .with_mark(chk(!ui.details_hidden_cols.contains(&ci)))
                    })
                    .collect();
                items.push(MenuItem::submenu(i18n::tr("Select columns"), sub));
                items.push(
                    MenuItem::action("toggle_kthreads", i18n::tr("Show kernel threads"))
                        .with_mark(chk(ui.show_kernel_threads)),
                );
            }
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("reset_cols", i18n::tr("Reset column widths")));
            if let Some(act) = show_menu_on_xui(xui, &items, rx, ry, tel, cfg, ui, last_tick, tray_handle) {
                match act.as_str() {
                    "autofit_col" => {
                        if let Some(c) = col {
                            auto_fit_column(&mut xui.text, tel, cfg, ui, tab, c, xui.scale);
                            ui.hover_col_divider = None;
                            ui.col_widths.save();
                        }
                    }
                    "autofit_all" => {
                        for c in 0..tab.col_count() {
                            auto_fit_column(&mut xui.text, tel, cfg, ui, tab, c, xui.scale);
                        }
                        ui.hover_col_divider = None;
                        ui.col_widths.save();
                    }
                    s if s.starts_with("det_col_") => {
                        if let Ok(ci) = s.trim_start_matches("det_col_").parse::<usize>() {
                            if !ui.details_hidden_cols.remove(&ci) {
                                ui.details_hidden_cols.insert(ci);
                            }
                        }
                    }
                    "toggle_kthreads" => {
                        ui.show_kernel_threads = !ui.show_kernel_threads;
                        ui.scroll_row = 0;
                    }
                    "reset_cols" => {
                        ui.col_widths.reset_tab(tab);
                        if tab == TableKind::Details {
                            ui.details_hidden_cols.clear();
                        }
                        ui.h_scroll = 0;
                        ui.hover_col_divider = None;
                        ui.col_widths.save();
                    }
                    _ => {}
                }
            }
        }
    }
}

fn vscroll_thumb(ui: &UiState) -> (i32, i32) {
    crate::render::scrollbar_thumb(
        ui.scroll_track_y,
        ui.scroll_track_h,
        ui.scroll_row as i64,
        ui.last_total_rows.saturating_sub(ui.last_vis_rows) as i64,
        ui.last_vis_rows as f64,
        ui.last_total_rows as f64,
    )
}

fn hscroll_thumb(ui: &UiState) -> (i32, i32) {
    crate::render::scrollbar_thumb(
        ui.hscroll_track_x,
        ui.hscroll_track_w,
        ui.h_scroll as i64,
        (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0) as i64,
        ui.last_table_view_w_log as f64,
        ui.last_table_total_w_log as f64,
    )
}

/// Press on the vertical scrollbar: grabbing the thumb keeps its offset;
/// pressing the bare track centres the thumb on the pointer, then drags.
fn begin_scroll_drag(ui: &mut UiState, py: i32) -> bool {
    let (ty, th) = ui
        .last_vscroll
        .map(|sb| (sb.thumb_y, sb.thumb_h))
        .unwrap_or_else(|| vscroll_thumb(ui));
    ui.scroll_grab_off = if py >= ty && py < ty + th { py - ty } else { th / 2 };
    update_scroll_from_y(ui, py)
}

fn begin_hscroll_drag(ui: &mut UiState, px: i32) -> bool {
    let (tx, tw) = hscroll_thumb(ui);
    ui.hscroll_grab_off = if px >= tx && px < tx + tw { px - tx } else { tw / 2 };
    update_hscroll_from_x(ui, px)
}

fn update_scroll_from_y(ui: &mut UiState, py: i32) -> bool {
    let old = ui.scroll_row;
    if let Some(sb) = ui.last_vscroll {
        let mut s = sb.drag_scroll(py, ui.scroll_grab_off);
        thanksos_common_rs::scrollbar::VScrollbar::clamp_to_optional(&mut s, Some(&sb));
        ui.scroll_row = s.max(0) as usize;
        return ui.scroll_row != old;
    }
    let max_scroll = ui.last_total_rows.saturating_sub(ui.last_vis_rows);
    let (_, th) = vscroll_thumb(ui);
    ui.scroll_row = crate::render::scroll_offset_for_drag(
        py,
        ui.scroll_grab_off,
        ui.scroll_track_y,
        ui.scroll_track_h,
        th,
        max_scroll as i64,
    ) as usize;
    ui.scroll_row != old
}

fn update_hscroll_from_x(ui: &mut UiState, px: i32) -> bool {
    let old = ui.h_scroll;
    let max_h = (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0);
    let (_, tw) = hscroll_thumb(ui);
    ui.h_scroll = crate::render::scroll_offset_for_drag(
        px,
        ui.hscroll_grab_off,
        ui.hscroll_track_x,
        ui.hscroll_track_w,
        tw,
        max_h as i64,
    ) as i32;
    ui.h_scroll != old
}

fn clear_process_selection(ui: &mut UiState) {
    ui.selected_pid = None;
    ui.selected_proc_key = None;
}

/// Del ends the selected task only where a process list is on screen
/// (Fewer details list, Processes, Details). On Performance, Startup,
/// Services, ... the old Processes selection is invisible and must not be
/// ended by a stray key press.
fn delete_key_ends_task(ui: &UiState) -> bool {
    ui.fewer || matches!(ui.tab, MainTab::Processes | MainTab::Details)
}

fn switch_main_tab(x: &mut XUi, ui: &mut UiState, tel: &mut Telemetry, t: MainTab) {
    if ui.tab == t {
        return;
    }
    ui.tab = t;
    ui.scroll_row = 0;
    ui.h_scroll = 0;
    ui.hover_col_divider = None;
    x.set_cursor(CursorKind::Arrow);
    if !t.has_filter() {
        ui.search_focused = false;
        ui.search_dragging = false;
        ui.search_sel_anchor = None;
    }
    if t == MainTab::Startup {
        tel.ensure_startup_loaded();
    } else if t == MainTab::Services {
        tel.ensure_services_loaded();
    } else if t == MainTab::AppHistory {
        tel.ensure_history_loaded();
    }
}

/// Ctrl+Tab / Ctrl+Shift+Tab: the next / previous main tab, wrapping around.
fn cycle_main_tab(t: MainTab, back: bool) -> MainTab {
    const ORDER: [MainTab; 7] = [
        MainTab::Processes,
        MainTab::Performance,
        MainTab::AppHistory,
        MainTab::Startup,
        MainTab::Users,
        MainTab::Details,
        MainTab::Services,
    ];
    let i = ORDER.iter().position(|&o| o == t).unwrap_or(0);
    let n = ORDER.len();
    ORDER[if back { (i + n - 1) % n } else { (i + 1) % n }]
}

/// What a key press does to the search box text, caret, selection, and clipboard.
#[derive(Debug, PartialEq, Eq)]
enum SearchEdit {
    Clear,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Backspace,
    DeleteForward,
    MoveLeft { extend: bool },
    MoveRight { extend: bool },
    MoveHome { extend: bool },
    MoveEnd { extend: bool },
    Insert(char),
    Ignore,
}

#[derive(Debug, PartialEq, Eq)]
enum SearchClipAction {
    Copy(String),
    Paste,
}

#[cfg(test)]
fn search_edit_for_key(ks: u32, ctrl: bool) -> SearchEdit {
    search_edit_for_event(ks, ks, false, ctrl, keycode_to_char(ks))
}

fn search_edit_for_event(
    ks: u32,
    xkb_ks: u32,
    shift: bool,
    ctrl: bool,
    typed_char: Option<char>,
) -> SearchEdit {
    if ks == XK_BACKSPACE {
        return if ctrl { SearchEdit::Clear } else { SearchEdit::Backspace };
    }
    if ctrl {
        return match ks {
            k if k == b'a' as u32 || k == b'A' as u32 => SearchEdit::SelectAll,
            k if k == b'c' as u32 || k == b'C' as u32 => SearchEdit::Copy,
            k if k == b'x' as u32 || k == b'X' as u32 => SearchEdit::Cut,
            k if k == b'v' as u32 || k == b'V' as u32 => SearchEdit::Paste,
            k if k == b'u' as u32 || k == b'U' as u32 => SearchEdit::Clear,
            _ => SearchEdit::Ignore,
        };
    }
    if let Some(ch) = typed_char.filter(|c| !c.is_control()) {
        return SearchEdit::Insert(ch);
    }
    let nav_ks = if (0xff80..=0xffbd).contains(&xkb_ks) { xkb_ks } else { ks };
    match nav_ks {
        XK_DELETE | XK_KP_DELETE => SearchEdit::DeleteForward,
        XK_LEFT | XK_KP_LEFT => SearchEdit::MoveLeft { extend: shift },
        XK_RIGHT | XK_KP_RIGHT => SearchEdit::MoveRight { extend: shift },
        XK_HOME | XK_KP_HOME => SearchEdit::MoveHome { extend: shift },
        XK_END | XK_KP_END => SearchEdit::MoveEnd { extend: shift },
        _ => SearchEdit::Ignore,
    }
}

fn apply_search_edit(ui: &mut UiState, edit: SearchEdit) -> (bool, Option<SearchClipAction>) {
    match edit {
        SearchEdit::Clear => {
            let changed = !ui.search_text.is_empty();
            ui.search_clear();
            (changed, None)
        }
        SearchEdit::SelectAll => {
            ui.search_select_all();
            (false, None)
        }
        SearchEdit::Copy => (false, ui.search_selected_text().map(SearchClipAction::Copy)),
        SearchEdit::Cut => {
            if let Some(txt) = ui.search_cut() {
                (true, Some(SearchClipAction::Copy(txt)))
            } else {
                (false, None)
            }
        }
        SearchEdit::Paste => (false, Some(SearchClipAction::Paste)),
        SearchEdit::Backspace => (ui.search_backspace(), None),
        SearchEdit::DeleteForward => (ui.search_delete_forward(), None),
        SearchEdit::MoveLeft { extend } => {
            ui.search_move_left(extend);
            (false, None)
        }
        SearchEdit::MoveRight { extend } => {
            ui.search_move_right(extend);
            (false, None)
        }
        SearchEdit::MoveHome { extend } => {
            ui.search_move_home(extend);
            (false, None)
        }
        SearchEdit::MoveEnd { extend } => {
            ui.search_move_end(extend);
            (false, None)
        }
        SearchEdit::Insert(ch) => (ui.search_insert_char(ch), None),
        SearchEdit::Ignore => (false, None),
    }
}

/// Sleep budget of the main loop when nothing is queued: short slices only while a
/// background worker (services / sessions) is due to hand back results, otherwise
/// straight to the next telemetry tick, so an idle window wakes once per tick.
/// True on the minimized -> shown transition (full scan + repaint resume at once).
fn iconic_restored(was_iconic: bool, now_iconic: bool) -> bool {
    was_iconic && !now_iconic
}

/// Telemetry tick of the main loop: the configured refresh speed while the window can be
/// seen, a low-wake 2.5s tick while it is hidden in the tray or minimized.
fn tray_tick_interval_ms(paintable: bool, configured_ms: u64) -> u64 {
    if paintable {
        configured_ms
    } else {
        2500
    }
}

fn main_loop_wait_ms(until_tick: Duration, async_in_flight: bool) -> i32 {
    let ms = until_tick.as_millis().min(i32::MAX as u128) as i32;
    if async_in_flight {
        ms.min(50)
    } else {
        ms
    }
}

fn keycode_to_char(keysym: u32) -> Option<char> {
    if (0x20..=0x7e).contains(&keysym) {
        char::from_u32(keysym)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Daemon Main Loop
// ---------------------------------------------------------------------------

struct LaunchOpts {
    hidden: bool,
    standalone: bool,
    initial_tab: Option<MainTab>,
    initial_perf: Option<String>,
    theme_override: Option<String>,
    shot_path: Option<PathBuf>,
}

fn resolve_service_unit(cgroup_unit: &str) -> Option<String> {
    let trimmed = cgroup_unit.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.trim_end_matches(".service").to_string())
    }
}

fn tray_tooltip(tel: &Telemetry) -> String {
    let mem_pct = if tel.mem_total_kb > 0 {
        (tel.mem_used_kb as f64 * 100.0 / tel.mem_total_kb as f64).round() as i32
    } else {
        0
    };
    let cpu = tel.cpu_pct.round() as i32;
    let l_cpu = i18n::tr("CPU");
    let l_mem = i18n::tr("Memory");
    let has_awake_gpu = tel.gpus.iter().any(|g| g.sample.available && !g.sample.asleep);
    if tel.is_gpu_active() && has_awake_gpu {
        format!(
            "{l_cpu} {cpu}%   {l_mem} {mem_pct}%   {} {}%",
            i18n::tr("GPU"),
            tel.total_gpu_pct()
        )
    } else {
        format!("{l_cpu} {cpu}%   {l_mem} {mem_pct}%")
    }
}

fn sync_tray(tray: &mut Option<TrayHandle>, want: bool, tel: &Telemetry) {
    if want && tray.is_none() {
        let samples = tel.cpu_hist.slice_last(32);
        *tray = TrayHandle::start(&samples, tray_tooltip(tel));
    } else if !want && tray.is_some() {
        *tray = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_tray_context_menu(
    xui: &mut Option<XUi>,
    visible: bool,
    tx: i32,
    ty: i32,
    tel: &mut Telemetry,
    cfg: &mut TaskMgrConfig,
    ui: &mut UiState,
    last_tick: &mut Instant,
    tray_handle: &mut Option<TrayHandle>,
) -> Option<String> {
    let items = vec![
        MenuItem::action(
            "toggle_show",
            if visible { i18n::tr("Hide Task Manager") } else { i18n::tr("Open Task Manager") },
        ),
        MenuItem::action("always_on_top", i18n::tr("Always on top"))
            .with_mark(if cfg.always_on_top { MenuMark::Check } else { MenuMark::None }),
        MenuItem::Separator,
        MenuItem::action("quit", i18n::tr("Quit")),
    ];
    let light = cfg.effective_light();
    if let Some(ref mut x) = xui {
        return show_menu_on_xui(x, &items, tx, ty, tel, cfg, ui, last_tick, tray_handle);
    }
    // Hidden daemon: open a transient X11 connection for the tray context menu, then drop & trim.
    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return None;
    };
    let scale = detect_scale_strict(Some(&conn), screen_num);
    let mut text = TextEngine::new(None)?;
    let mut icons = IconLoader::new();
    let picked = show_context_menu_with_expose(
        &conn,
        screen_num,
        &mut text,
        &mut icons,
        &items,
        tx,
        ty,
        scale,
        None,
        Some(light),
        None,
    );
    shm_surface::trim_heap();
    picked
}

fn save_window_state(
    xui: Option<&XUi>,
    ui: &UiState,
    cfg: &mut TaskMgrConfig,
    saved_summary_geom: Option<(i32, i32, u32, u32)>,
) {
    if let Some(x) = xui {
        if ui.summary_mode == 1 {
            if let Some((gx, gy, gw, gh)) = saved_summary_geom {
                cfg.set_normal_geom(gx, gy, gw, gh, x.scale);
            }
        } else if ui.fewer {
            cfg.fewer_w = Some(x.width);
            cfg.fewer_h = Some(x.height);
        } else {
            let (gx, gy, gw, gh) = x.query_outer_geometry();
            cfg.set_normal_geom(gx, gy, gw, gh, x.scale);
        }
    }
    cfg.last_tab = ui.tab.key().to_string();
    cfg.last_perf_page = perf_item_key(&ui.perf_sel);
    cfg.show_side_graphs = ui.show_side_graphs;
    cfg.perf_side_w_log = ui.perf_side_w_log;
    cfg.save();
}

fn run_daemon(opts: LaunchOpts) -> i32 {
    install_signals();
    let sock = socket_path(opts.standalone);
    let _lock = if opts.standalone {
        None
    } else {
        let lp = ipc::lock_path(APP);
        match InstanceLock::acquire_at(&lp, Duration::from_millis(80)) {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                // Already running — ask it to show (unless --hidden)
                if !opts.hidden {
                    let _ = ipc::ask(&sock, "SHOW", Duration::from_secs(2));
                }
                return 0;
            }
            Err(_) => None,
        }
    };

    let mut server = match LineServer::bind(&sock) {
        Ok(Some(s)) => s,
        Ok(None) => {
            if !opts.hidden && !opts.standalone {
                let _ = ipc::ask(&sock, "SHOW", Duration::from_secs(2));
            }
            return 0;
        }
        Err(e) => {
            eprintln!("thanksos-taskmgr-rs: bind failed ({}): {e}", sock.display());
            return 1;
        }
    };

    i18n::reload_active_locale();

    let mut cfg = TaskMgrConfig::load();
    if let Some(ref ov) = opts.theme_override {
        cfg.theme_mode = ov.clone();
    }
    // Classic or Modern (Titanium Neon): per-app `uiStyleMode` else global `ui_style` / `app_ui_styles.taskmgr`.
    theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);

    let mut ui = UiState {
        col_widths: ColumnWidths::load(),
        show_side_graphs: cfg.show_side_graphs,
        perf_side_w_log: cfg.perf_side_w_log,
        ..UiState::default()
    };
    if let Some(t) = opts.initial_tab {
        ui.tab = t;
    } else if !cfg.default_tab.is_empty() {
        ui.tab = MainTab::from_name(&cfg.default_tab);
    } else if !cfg.last_tab.is_empty() {
        ui.tab = MainTab::from_name(&cfg.last_tab);
    }

    let mut tel = Telemetry::new();
    tel.record_app_history = cfg.record_app_history;
    tel.apply_disk_names(&cfg.disk_names);
    if let Some(ref pf) = opts.initial_perf {
        ui.perf_sel = parse_perf_item(pf, tel.disks.len(), tel.nets.len(), tel.gpus.len());
    } else if !cfg.last_perf_page.is_empty() {
        ui.perf_sel = parse_perf_item(&cfg.last_perf_page, tel.disks.len(), tel.nets.len(), tel.gpus.len());
    }

    let tray_allowed = opts.shot_path.is_none()
        && env::var("THANKSOS_TASKMGR_NO_TRAY").as_deref() != Ok("1");
    let mut tray_handle: Option<TrayHandle> = None;

    let mut xui: Option<XUi> = None;
    let mut visible = !opts.hidden;

    if visible {
        tel.set_gpu_active(true);
        let shot = opts.shot_path.is_some();
        xui = XUi::create(ui.fewer, cfg.always_on_top, |s| if shot { None } else { cfg.saved_normal_geom(s) }, &cfg.font_family);
        if let Some(ref mut x) = xui {
            let mut ap = x.query_app_pids();
            include_self_if_mapped(&mut ap, true, std::process::id());
            // Two quick samples 80 ms apart so CPU % & processes are immediately populated
            tel.sample_sys(true, Some(&ap));
            std::thread::sleep(Duration::from_millis(80));
            tel.sample_sys(true, Some(&ap));
            if ui.tab == MainTab::Startup {
                tel.ensure_startup_loaded();
            } else if ui.tab == MainTab::Services {
                tel.ensure_services_loaded();
            } else if ui.tab == MainTab::AppHistory {
                tel.ensure_history_loaded();
            }
            x.map_and_paint(&tel, &cfg, &mut ui);
            if let Some(ref sp) = opts.shot_path {
                let _ = x.surf.save_png(sp);
                x.unmap_and_release();
                return 0;
            }
        }
    } else {
        // Initial lightweight sample (only the awake primary display GPU is polled, so sleeping
        // dGPUs stay asleep!)
        tel.sample_tray();
    }

    sync_tray(&mut tray_handle, tray_allowed && cfg.tray_icon, &tel);

    let mut last_tick = Instant::now();
    let cfg_watch_path = theme_tm::config_path();
    let theme_watch_path = thanksos_common_rs::theme::theme_file();
    let locale_watch_path = i18n::locale_file();
    let mut last_cfg_mtime = fs::metadata(&cfg_watch_path).and_then(|m| m.modified()).ok();
    let mut last_theme_mtime = fs::metadata(&theme_watch_path).and_then(|m| m.modified()).ok();
    let mut last_locale_mtime = fs::metadata(&locale_watch_path).and_then(|m| m.modified()).ok();
    let mut dirty = false;
    let mut quit = false;
    let mut last_open_ms: f64 = 0.0;
    let mut pending_xevents: std::collections::VecDeque<Event> = std::collections::VecDeque::new();
    let mut drag_side: Option<(usize, i32, PerfItem)> = None;
    let mut drag_gpu: Option<(usize, i32, i32)> = None;
    let mut col_drag: Option<ColDrag> = None;
    let mut perf_div_drag: Option<(i32, i32, bool)> = None; // (start_x_px, start_w_log, moved)
    let mut pressed_action: Option<HitTarget> = None;
    // "Free RAM" waits for the root helper (and its password prompt) on its own thread.
    let mut free_ram_job: Option<memtools::BgCall<Result<memtools::Reclaimed, memtools::ReclaimError>>> = None;
    let mut saved_summary_geom: Option<(i32, i32, u32, u32)> = None;
    let mut last_click_time: Option<Instant> = None;
    let mut last_click_xy: (i32, i32) = (0, 0);
    let mut last_click_count: u8 = 0;

    while !quit && !STOP_REQUESTED.load(Ordering::SeqCst) {
        // Pull any X11 events that `conn.sync()` buffered in userspace memory during `present()`
        // so `libc::poll` NEVER sleeps when events are already queued in `x11rb`!
        if visible {
            if let Some(ref x) = xui {
                while let Ok(Some(ev)) = x.conn.poll_for_event() {
                    pending_xevents.push_back(ev);
                }
            }
        }

        // Poll async background workers (services/loginctl) without blocking UI
        if tel.poll_async_results() && visible {
            dirty = true;
        }

        // 1. Poll IPC commands + X11 fd + tray wake pipe cleanly using libc::poll (zero busy-wait!)
        // Minimized windows tick like the hidden tray (1 Hz) and never repaint.
        let paintable = visible && !xui.as_ref().is_some_and(|x| x.iconic);
        let tick_iv = Duration::from_millis(tray_tick_interval_ms(paintable, cfg.interval_ms()));
        let until_tick = tick_iv.saturating_sub(last_tick.elapsed());
        let wait_ms = if (paintable && dirty) || !pending_xevents.is_empty() {
            0
        } else {
            main_loop_wait_ms(until_tick, tel.async_in_flight())
        };

        let mut fds = Vec::with_capacity(6);
        fds.push(libc::pollfd {
            fd: server.listener_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        for cfd in server.client_fds() {
            fds.push(libc::pollfd {
                fd: cfd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        if let Some(ref x) = xui {
            fds.push(libc::pollfd {
                fd: x.conn.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        if let Some(ref tr) = tray_handle {
            fds.push(libc::pollfd {
                fd: tr.wake_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        if let Some(ref job) = free_ram_job {
            fds.push(libc::pollfd {
                fd: job.fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        unsafe {
            libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait_ms);
        }
        if let Some(result) = free_ram_job.as_ref().and_then(|j| j.take()) {
            free_ram_job = None;
            ui.free_ram.finish(result, memtools::is_uk());
            dirty = true;
        }

        // 2. Handle IPC messages + tray events
        let mut need_show = false;
        let mut need_hide = false;
        let mut need_shot: Option<PathBuf> = None;
        let mut need_opt_menu_shot: Option<PathBuf> = None;
        let mut need_aff_shot: Option<(u32, PathBuf)> = None;
        let mut need_props_shot: Option<(u32, PathBuf)> = None;

        let tray_events: Vec<TrayEvent> = tray_handle
            .as_ref()
            .map(|tr| tr.poll_events())
            .unwrap_or_default();
        for ev in tray_events {
            match ev {
                TrayEvent::Activate => {
                    if visible && cfg.keep_running {
                        need_hide = true;
                    } else {
                        need_show = true;
                    }
                }
                TrayEvent::ContextMenu(tx, ty) => {
                    if let Some(act) = show_tray_context_menu(
                        &mut xui,
                        visible,
                        tx,
                        ty,
                        &mut tel,
                        &mut cfg,
                        &mut ui,
                        &mut last_tick,
                        &mut tray_handle,
                    ) {
                        match act.as_str() {
                            "toggle_show" => {
                                if visible {
                                    need_hide = true;
                                } else {
                                    need_show = true;
                                }
                            }
                            "always_on_top" => {
                                cfg.always_on_top = !cfg.always_on_top;
                                if let Some(ref x) = xui {
                                    x.apply_always_on_top(cfg.always_on_top);
                                }
                                cfg.save();
                                dirty = true;
                            }
                            "quit" => quit = true,
                            _ => {}
                        }
                    }
                }
            }
        }

        server.poll_once(|line, _peer_pid| {
            let trimmed = line.trim();
            if trimmed == "PING" {
                return Some("PONG".into());
            }
            if trimmed == "QUIT" {
                quit = true;
                return Some("OK".into());
            }
            if trimmed == "SHOW" {
                need_show = true;
                return Some("OK".into());
            }
            if trimmed == "HIDE" {
                need_hide = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SET ") {
                if let Some((k, vraw)) = rest.trim().split_once(' ') {
                    let parsed = serde_json::from_str::<Value>(vraw.trim())
                        .unwrap_or_else(|_| Value::String(vraw.trim().to_string()));
                    match apply_live_config_key(&mut cfg, &mut tel, xui.as_mut(), k.trim(), &parsed) {
                        Ok(()) => {
                            cfg.save();
                            sync_tray(&mut tray_handle, tray_allowed && cfg.tray_icon, &tel);
                            dirty = true;
                            return Some("OK".into());
                        }
                        Err(e) => return Some(format!("ERR {e}")),
                    }
                }
                return Some("ERR args".into());
            }
            if let Some(rest) = trimmed.strip_prefix("TAB ") {
                ui.tab = MainTab::from_name(rest.trim());
                ui.scroll_row = 0;
                ui.h_scroll = 0;
                ui.hover_col_divider = None;
                if ui.tab == MainTab::Startup {
                    tel.ensure_startup_loaded();
                } else if ui.tab == MainTab::Services {
                    tel.ensure_services_loaded();
                } else if ui.tab == MainTab::AppHistory {
                    tel.ensure_history_loaded();
                }
                need_show = true;
                dirty = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("PERF ") {
                ui.tab = MainTab::Performance;
                ui.perf_sel = parse_perf_item(rest.trim(), tel.disks.len(), tel.nets.len(), tel.gpus.len());
                need_show = true;
                dirty = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("PERCORE ") {
                cfg.cpu_per_core = matches!(rest.trim(), "1" | "true" | "on");
                cfg.save();
                dirty = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("KERNEL_TIMES ") {
                cfg.show_kernel_times = matches!(rest.trim(), "1" | "true" | "on");
                cfg.save();
                dirty = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("THEME ") {
                cfg.theme_mode = rest.trim().to_ascii_lowercase();
                dirty = true;
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SHOT ") {
                if !is_taskmgr_test_mode() {
                    return Some("ERR SHOT disabled outside test mode".into());
                }
                let p = PathBuf::from(rest.trim());
                if let Err(e) = validate_shot_dest(&p) {
                    return Some(format!("ERR {e}"));
                }
                need_shot = Some(p);
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SHOT_OPTIONS_MENU ") {
                if !is_taskmgr_test_mode() {
                    return Some("ERR SHOT disabled outside test mode".into());
                }
                let p = PathBuf::from(rest.trim());
                if let Err(e) = validate_shot_dest(&p) {
                    return Some(format!("ERR {e}"));
                }
                need_opt_menu_shot = Some(p);
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SHOT_AFFINITY ") {
                if !is_taskmgr_test_mode() {
                    return Some("ERR SHOT disabled outside test mode".into());
                }
                let mut parts = rest.trim().splitn(2, ' ');
                if let (Some(ps), Some(path)) = (parts.next(), parts.next()) {
                    if let Ok(pid) = ps.parse::<u32>() {
                        let p = PathBuf::from(path.trim());
                        if let Err(e) = validate_shot_dest(&p) {
                            return Some(format!("ERR {e}"));
                        }
                        need_aff_shot = Some((pid, p));
                        return Some("OK".into());
                    }
                }
                return Some("ERR args".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SHOT_PROPERTIES ") {
                if !is_taskmgr_test_mode() {
                    return Some("ERR SHOT disabled outside test mode".into());
                }
                let mut parts = rest.trim().splitn(2, ' ');
                if let (Some(ps), Some(path)) = (parts.next(), parts.next()) {
                    if let Ok(pid) = ps.parse::<u32>() {
                        let p = PathBuf::from(path.trim());
                        if let Err(e) = validate_shot_dest(&p) {
                            return Some(format!("ERR {e}"));
                        }
                        need_props_shot = Some((pid, p));
                        return Some("OK".into());
                    }
                }
                return Some("ERR args".into());
            }
            if let Some(rest) = trimmed.strip_prefix("GPU_SLOT ") {
                let mut parts = rest.split_whitespace();
                if let (Some(is), Some(mid)) = (parts.next(), parts.next()) {
                    if let Ok(idx) = is.parse::<usize>() {
                        if cfg.set_gpu_slot(idx, mid) {
                            cfg.save();
                            dirty = true;
                        }
                        return Some("OK".into());
                    }
                }
                return Some("ERR args".into());
            }
            if let Some(rest) = trimmed.strip_prefix("SUMMARY ") {
                let want = if matches!(rest.trim(), "1" | "true" | "on") { 1 } else { 0 };
                if want != ui.summary_mode {
                    ui.tab = MainTab::Performance;
                    if let Some(ref mut x) = xui {
                        set_summary_mode(x, &mut ui, &tel, &mut saved_summary_geom, want);
                    } else {
                        ui.summary_mode = want;
                    }
                    dirty = true;
                }
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("GRAPH_SUMMARY ") {
                let want = if matches!(rest.trim(), "1" | "true" | "on") { 2 } else { 0 };
                if want != ui.summary_mode {
                    ui.tab = MainTab::Performance;
                    if let Some(ref mut x) = xui {
                        set_summary_mode(x, &mut ui, &tel, &mut saved_summary_geom, want);
                    } else {
                        ui.summary_mode = want;
                    }
                    dirty = true;
                }
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("RESIZE ") {
                let mut parts = rest.split_whitespace();
                if let (Some(ws), Some(hs)) = (parts.next(), parts.next()) {
                    if let (Ok(lw), Ok(lh)) = (ws.parse::<i32>(), hs.parse::<i32>()) {
                        if let Some(ref mut x) = xui {
                            x.resize_logical(lw.max(160), lh.max(110));
                            dirty = true;
                        }
                    }
                }
                return Some("OK".into());
            }
            if let Some(rest) = trimmed.strip_prefix("MOVE ") {
                let mut parts = rest.split_whitespace();
                if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
                    if let (Ok(px), Ok(py)) = (xs.parse::<i32>(), ys.parse::<i32>()) {
                        if let Some(ref mut x) = xui {
                            x.move_to_px(px, py);
                            dirty = true;
                        }
                    }
                }
                return Some("OK".into());
            }
            if trimmed == "STATUS" {
                let mut tab_rects = serde_json::Map::new();
                let mut side_rects = serde_json::Map::new();
                let mut menu_rects = serde_json::Map::new();
                let mut col_rects = serde_json::Map::new();
                let mut col_div_rects = serde_json::Map::new();
                let mut gpu_cap_rects = serde_json::Map::new();
                let mut gpu_graph_rects = serde_json::Map::new();
                let mut fewer_rect = Value::Null;
                let mut first_row_rect = Value::Null;
                let mut end_btn_rect = Value::Null;
                let mut perf_graph_rect = Value::Null;
                let mut user_chevron_rect = Value::Null;
                let mut tab_scroll_right_rect = Value::Null;
                if let Some(ref x) = xui {
                    for h in &x.hits {
                        let r = json!([h.x, h.y, h.w, h.h]);
                        match &h.target {
                            HitTarget::Tab(t) => { tab_rects.insert(t.key().into(), r); }
                            HitTarget::PerfSidebar { item, .. } => { side_rects.insert(perf_item_key(item), r); }
                            HitTarget::Menu(i) => { menu_rects.insert(i.to_string(), r); }
                            HitTarget::SortCol(c) => { col_rects.insert(sort_col_key(*c).into(), r); }
                            HitTarget::ColDivider { col, .. } => { col_div_rects.insert(col.to_string(), r); }
                            HitTarget::GpuSlotCaption(i) => { gpu_cap_rects.insert(i.to_string(), r); }
                            HitTarget::GpuSlotGraph(i) => { gpu_graph_rects.insert(i.to_string(), r); }
                            HitTarget::ToggleFewer => { fewer_rect = r; }
                            HitTarget::FooterAction => { end_btn_rect = r; }
                            HitTarget::PerfGraphArea => { if perf_graph_rect.is_null() { perf_graph_rect = r; } }
                            HitTarget::UserChevron(_) => { if user_chevron_rect.is_null() { user_chevron_rect = r; } }
                            HitTarget::TabScrollRight => { tab_scroll_right_rect = r; }
                            HitTarget::ProcRow { .. }
                            | HitTarget::DetailRow { .. }
                            | HitTarget::ServiceRow(_)
                            | HitTarget::StartupRow(_)
                            | HitTarget::AppHistRow { .. }
                            | HitTarget::UserRow(_)
                                if first_row_rect.is_null() =>
                            {
                                first_row_rect = r;
                            }
                            _ => {}
                        }
                    }
                }
                let (win_x, win_y) = xui.as_ref().map(|x| x.window_root_origin()).unwrap_or((0, 0));
                let (outer_x, outer_y, win_w, win_h) = xui
                    .as_ref()
                    .map(|x| x.query_outer_geometry())
                    .unwrap_or((0, 0, 0, 0));
                let shm_alloc = xui.as_ref().is_some_and(|x| x.shm_allocated());
                let cur_name = xui
                    .as_ref()
                    .map(|x| match x.cursors.current() {
                        CursorKind::ResizeEW => "resize_ew",
                        _ => "arrow",
                    })
                    .unwrap_or("arrow");
                let active_col_widths = if !ui.fewer {
                    ui.tab.table_kind().map(|tk| {
                        ui.col_widths
                            .effective(tk, ui.last_table_view_w_log.max(320))
                    })
                } else {
                    None
                };
                let rects_json = json!({
                    "tabs": tab_rects,
                    "sidebar": side_rects,
                    "menus": menu_rects,
                    "cols": col_rects,
                    "col_dividers": col_div_rects,
                    "gpu_captions": gpu_cap_rects,
                    "gpu_graphs": gpu_graph_rects,
                    "fewer": fewer_rect,
                    "first_row": first_row_rect,
                    "end_btn": end_btn_rect,
                    "perf_graph": perf_graph_rect,
                    "user_chevron": user_chevron_rect,
                    "tab_scroll_right": tab_scroll_right_rect,
                });
                let gpu_name = tel
                    .primary_gpu()
                    .map(|g| g.sample.name.as_str())
                    .unwrap_or("");
                let mut obj = serde_json::Map::new();
                obj.insert("running".into(), json!(true));
                obj.insert("pid".into(), json!(std::process::id()));
                obj.insert("visible".into(), json!(visible));
                obj.insert("shm_allocated".into(), json!(shm_alloc));
                obj.insert("cursor".into(), json!(cur_name));
                obj.insert("col_widths".into(), json!(active_col_widths));
                obj.insert("h_scroll".into(), json!(ui.h_scroll));
                obj.insert("history_len".into(), json!(cfg.span));
                obj.insert("win_x".into(), json!(win_x));
                obj.insert("win_y".into(), json!(win_y));
                obj.insert("outer_x".into(), json!(outer_x));
                obj.insert("outer_y".into(), json!(outer_y));
                obj.insert("win_w".into(), json!(win_w));
                obj.insert("win_h".into(), json!(win_h));
                obj.insert("tab".into(), json!(ui.tab.key()));
                obj.insert("tab_scroll".into(), json!(ui.tab_scroll));
                obj.insert("summary_view".into(), json!(ui.summary_mode == 1));
                obj.insert("summary_mode".into(), json!(ui.summary_mode));
                obj.insert("cpu_per_core".into(), json!(cfg.cpu_per_core));
                obj.insert("show_kernel_times".into(), json!(cfg.show_kernel_times));
                obj.insert("always_on_top".into(), json!(cfg.always_on_top));
                obj.insert("tray_active".into(), json!(tray_handle.is_some()));
                obj.insert("perf_item".into(), json!(perf_item_key(&ui.perf_sel)));
                obj.insert("perf_order".into(), json!(ui.perf_card_ids));
                obj.insert("gpu_slots".into(), json!(cfg.normalized_gpu_slots()));
                obj.insert("gpu_count".into(), json!(tel.gpus.len()));
                obj.insert("fewer".into(), json!(ui.fewer));
                obj.insert("sort_col".into(), json!(sort_col_key(ui.sort_col)));
                obj.insert("sort_asc".into(), json!(ui.sort_asc));
                obj.insert("scroll_row".into(), json!(ui.scroll_row));
                obj.insert("selected_pid".into(), json!(ui.selected_pid));
                obj.insert("selected_proc_key".into(), json!(ui.selected_proc_key));
                obj.insert("search_text".into(), json!(ui.search_text));
                obj.insert("proc_count".into(), json!(tel.procs.len()));
                obj.insert("users_count".into(), json!(tel.users.len()));
                obj.insert("users_expanded".into(), json!(ui.expanded_users.len()));
                obj.insert("disk_count".into(), json!(tel.disks.len()));
                obj.insert("net_count".into(), json!(tel.nets.len()));
                obj.insert("mem_paged_kb".into(), json!(tel.mem_sreclaim_kb));
                obj.insert("mem_nonpaged_kb".into(), json!(tel.mem_sunreclaim_kb));
                obj.insert("gpu_available".into(), json!(!tel.gpus.is_empty()));
                obj.insert("gpu_name".into(), json!(gpu_name));
                obj.insert("theme_light".into(), json!(cfg.effective_light()));
                obj.insert("ui_style".into(), json!(theme_tm::ui_style().as_str()));
                obj.insert("open_ms".into(), json!(last_open_ms));
                obj.insert("rects".into(), rects_json);
                return Some(Value::Object(obj).to_string());
            }
            Some("ERR unknown".into())
        });

        if need_show {
            let cur_loc_m = fs::metadata(&locale_watch_path).and_then(|m| m.modified()).ok();
            if cur_loc_m != last_locale_mtime {
                last_locale_mtime = cur_loc_m;
                i18n::reload_active_locale();
                if let Some(ref x) = xui {
                    x.update_title();
                }
            }
            let t0 = Instant::now();
            visible = true;
            tel.set_gpu_active(true);
            if xui.is_none() {
                xui = XUi::create(ui.fewer, cfg.always_on_top, |s| cfg.saved_normal_geom(s), &cfg.font_family);
            }
            if let Some(ref mut x) = xui {
                let mut ap = x.query_app_pids();
                include_self_if_mapped(&mut ap, true, std::process::id());
                tel.sample_sys(true, Some(&ap));
                x.map_and_paint(&tel, &cfg, &mut ui);
            }
            last_open_ms = t0.elapsed().as_secs_f64() * 1000.0;
            dirty = false;
        }
        if need_hide {
            save_window_state(xui.as_ref(), &ui, &mut cfg, saved_summary_geom);
            visible = false;
            if let Some(x) = xui.take() {
                x.destroy();
            }
            tel.save_app_history_to_disk();
    tel.set_gpu_active(false);
            tel.release_hidden_caches();
            shm_surface::trim_heap();
            dirty = false;
        }
        if let Some(sp) = need_shot {
            if let Some(ref mut x) = xui {
                x.paint(&tel, &cfg, &mut ui);
                let _ = save_via_exclusive_temp(&sp, |tmp| x.surf.save_png(tmp));
            }
        }
        if let Some(mp) = need_opt_menu_shot {
            if let Some(ref mut x) = xui {
                let items = build_options_menu(&cfg);
                let _ = save_via_exclusive_temp(&mp, |tmp| {
                    save_menu_png_themed(
                        &x.conn,
                        &mut x.text,
                        &mut x.icons,
                        &items,
                        None,
                        x.scale,
                        Some(cfg.effective_light()),
                        tmp,
                    )
                });
            }
        }
        if let Some((pid, path)) = need_aff_shot {
            if let Some(ref mut x) = xui {
                let name = tel
                    .procs
                    .iter()
                    .find(|p| p.pid == pid)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("PID {pid}"));
                let _ = save_via_exclusive_temp(&path, |tmp| {
                    dialogs::save_affinity_dialog_png(
                        &x.conn,
                        &mut x.text,
                        x.scale,
                        cfg.effective_light(),
                        pid,
                        &name,
                        tel.cpu_meta.logical as usize,
                        tmp,
                    );
                    Ok(())
                });
            }
        }
        if let Some((pid, path)) = need_props_shot {
            if let Some(ref mut x) = xui {
                if let Some(info) = read_process_details(pid, &tel.procs, tel.cpu_meta.logical as usize) {
                    let _ = save_via_exclusive_temp(&path, |tmp| {
                        dialogs::save_properties_dialog_png(
                            &x.conn,
                            &mut x.text,
                            x.scale,
                            cfg.effective_light(),
                            &info,
                            tmp,
                        );
                        Ok(())
                    });
                }
            }
        }

        // 3. Drain & coalesce ALL pending X11 events (zero stutter / zero flicker!)
        if visible {
            let mut close_requested = false;
            let mut hide_requested = false;
            let mut deferred_menu: Option<(usize, i32, i32)> = None;
            let mut deferred_span: Option<(i32, i32)> = None;
            let mut deferred_speed: Option<(i32, i32)> = None;
            let mut deferred_gpu_slot: Option<(usize, i32, i32)> = None;
            let mut deferred_ctx: Option<DeferredCtx> = None;
            let mut restored = false;

            if let Some(ref mut x) = xui {
                while let Ok(Some(ev)) = x.conn.poll_for_event() {
                    pending_xevents.push_back(ev);
                }
                while let Some(ev) = pending_xevents.pop_front() {
                    if let Some(ch) = x.win_scale.on_event(&x.conn, &ev) {
                        x.apply_scale_change(ch.new, &mut ui);
                        drag_side = None;
                        drag_gpu = None;
                        col_drag = None;
                        perf_div_drag = None;
                        pressed_action = None;
                        dirty = true;
                    }
                    match ev {
                        Event::Expose(_) => {
                            dirty = true;
                        }
                        Event::ConfigureNotify(e) => {
                            let nw = e.width as u32;
                            let nh = e.height as u32;
                            if nw != x.width || nh != x.height {
                                x.width = nw;
                                x.height = nh;
                                dirty = true;
                            }
                        }
                        Event::ClientMessage(e) => {
                            if e.type_ == x.atoms.wm_protocols
                                && e.data.as_data32()[0] == x.atoms.wm_delete
                            {
                                close_requested = true;
                            }
                        }
                        Event::PropertyNotify(e) => {
                            if e.atom == x.atoms.wm_state && e.window == x.win {
                                // One round trip per WM_STATE change, never per tick.
                                let now_iconic = x.is_iconic_state();
                                restored |= x.set_iconic(now_iconic);
                                if now_iconic && cfg.hide_when_minimized && tray_handle.is_some() {
                                    hide_requested = true;
                                }
                            }
                        }
                        Event::UnmapNotify(e) if e.window == x.win => {
                            x.set_iconic(true);
                        }
                        Event::MapNotify(e) if e.window == x.win => {
                            restored |= x.set_iconic(false);
                        }
                        Event::SelectionRequest(req) => {
                            if let Some(ref clip) = x.clip {
                                let _ = clip.handle_selection_request(&x.conn, &req);
                            }
                        }
                        Event::SelectionClear(ev) => {
                            if let Some(ref mut clip) = x.clip {
                                clip.handle_selection_clear(&ev);
                            }
                        }
                        Event::MappingNotify(_) => {
                            x.pkeys = PhysicalKeys::from_connection(&x.conn);
                            x.keymap = thanksos_common_rs::xkb::CoreKeymap::from_connection(&x.conn);
                            x.level3 = thanksos_common_rs::xkb::level3_mask(&x.conn, &x.keymap);
                        }
                        ref ev if thanksos_common_rs::xkb::is_keymap_change_event(ev, x.xkb_event) => {
                            x.pkeys = PhysicalKeys::from_connection(&x.conn);
                            x.keymap = thanksos_common_rs::xkb::CoreKeymap::from_connection(&x.conn);
                            x.level3 = thanksos_common_rs::xkb::level3_mask(&x.conn, &x.keymap);
                        }
                        Event::LeaveNotify(_) => {
                            if col_drag.is_none() && perf_div_drag.is_none() && !ui.search_dragging && !ui.dragging_perf_scroll {
                                x.set_cursor(CursorKind::Arrow);
                                let div_changed = ui.hover_col_divider.take().is_some()
                                    || std::mem::take(&mut ui.hover_perf_divider);
                                if ui.last_hover_target.is_some() || div_changed {
                                    ui.hover_xy = (-1, -1);
                                    ui.last_hover_target = None;
                                    dirty = true;
                                } else {
                                    ui.hover_xy = (-1, -1);
                                }
                            }
                        }
                        Event::MotionNotify(e) => {
                            let mx = e.event_x as i32;
                            let my = e.event_y as i32;
                            ui.hover_xy = (mx, my);
                            if let Some((start_x_px, start_w_log, ref mut moved)) = perf_div_drag {
                                let sc = x.scale.max(0.5);
                                let dx_log = ((mx - start_x_px) as f32 / sc).round() as i32;
                                let max_log = (((x.width as f32 / sc) * 0.58).round() as i32).clamp(140, 520);
                                let new_w = (start_w_log + dx_log).clamp(140, max_log);
                                if ui.perf_side_w_log != Some(new_w) {
                                    ui.perf_side_w_log = Some(new_w);
                                    *moved = true;
                                    dirty = true;
                                }
                                x.set_cursor(CursorKind::ResizeEW);
                            } else if ui.dragging_perf_scroll {
                                let max_sc = ui.perf_total_cards.saturating_sub(ui.perf_vis_cards);
                                let next = crate::render::scroll_offset_for_drag(
                                    my,
                                    ui.perf_scroll_grab_off,
                                    ui.perf_scroll_track_y,
                                    ui.perf_scroll_track_h,
                                    ui.perf_scroll_thumb_h,
                                    max_sc as i64,
                                ) as usize;
                                if ui.perf_side_scroll != next {
                                    ui.perf_side_scroll = next;
                                    dirty = true;
                                }
                            } else if let Some(ref mut drag) = col_drag {
                                let dx_log = ((mx - drag.start_x_px) as f32 / x.scale.max(0.5)).round() as i32;
                                let new_w = (drag.start_w_log + dx_log).clamp(COL_MIN_LOGICAL, COL_MAX_LOGICAL);
                                if ui.col_widths.set_col(drag.tab, drag.col, new_w, drag.tw_log) {
                                    drag.moved = true;
                                    dirty = true;
                                }
                                x.set_cursor(CursorKind::ResizeEW);
                            } else if ui.search_dragging {
                                let pos = hit_search_char_index(&ui, &mut x.text, mx, x.scale);
                                if ui.search_cursor != pos {
                                    ui.search_cursor = pos;
                                    dirty = true;
                                }
                                x.set_cursor(CursorKind::Text);
                            } else if ui.dragging_scroll {
                                if update_scroll_from_y(&mut ui, my) {
                                    dirty = true;
                                }
                            } else if ui.dragging_hscroll {
                                if update_hscroll_from_x(&mut ui, mx) {
                                    dirty = true;
                                }
                            } else if let Some((_, start_y, _)) = drag_side {
                                let thresh = (6.0 * x.scale).round() as i32;
                                if (my - start_y).abs() >= thresh || ui.drag_side_insert.is_some() {
                                    let rel = ((my - ui.perf_side_y) as f32 / ui.perf_card_h.max(1) as f32).round() as isize;
                                    let ins = (rel + ui.perf_side_scroll as isize)
                                        .clamp(0, ui.perf_card_ids.len() as isize) as usize;
                                    if ui.drag_side_insert != Some(ins) {
                                        ui.drag_side_insert = Some(ins);
                                        dirty = true;
                                    }
                                }
                            } else if let Some((from_slot, sx, sy)) = drag_gpu {
                                let thresh = (8.0 * x.scale).round() as i32;
                                if (mx - sx).abs() >= thresh || (my - sy).abs() >= thresh || ui.drag_gpu_slot.is_some() {
                                    ui.drag_gpu_slot = Some(from_slot);
                                    let over = x.hit_at(mx, my).and_then(|h| match h.target {
                                        HitTarget::GpuSlotGraph(s) | HitTarget::GpuSlotCaption(s) => Some(s),
                                        _ => None,
                                    });
                                    if ui.drag_gpu_target != over {
                                        ui.drag_gpu_target = over;
                                        dirty = true;
                                    }
                                }
                            } else {
                                // Zero repaints when moving mouse across chart/background or inside same hit target!
                                let new_hov = x.hit_at(mx, my).map(|h| h.target);
                                let new_div = match &new_hov {
                                    Some(HitTarget::ColDivider { tab, col }) => Some((*tab, *col)),
                                    _ => None,
                                };
                                let new_perf_div = matches!(new_hov, Some(HitTarget::PerfSideDivider));
                                x.set_cursor(if new_div.is_some() || new_perf_div {
                                    CursorKind::ResizeEW
                                } else if matches!(new_hov, Some(HitTarget::SearchBox)) {
                                    CursorKind::Text
                                } else {
                                    CursorKind::Arrow
                                });
                                if new_div != ui.hover_col_divider {
                                    ui.hover_col_divider = new_div;
                                    dirty = true;
                                }
                                if new_perf_div != ui.hover_perf_divider {
                                    ui.hover_perf_divider = new_perf_div;
                                    dirty = true;
                                }
                                if new_hov != ui.last_hover_target {
                                    ui.last_hover_target = new_hov;
                                    dirty = true;
                                }
                            }
                        }
                        Event::ButtonRelease(e) => {
                            if ui.search_dragging {
                                ui.search_dragging = false;
                                if ui.search_sel_anchor == Some(ui.search_cursor) {
                                    ui.search_sel_anchor = None;
                                }
                                dirty = true;
                            }
                            if let Some((_, _, moved)) = perf_div_drag.take() {
                                ui.active_perf_div_drag = false;
                                if moved {
                                    cfg.perf_side_w_log = ui.perf_side_w_log;
                                    cfg.save();
                                }
                                dirty = true;
                            }
                            if ui.dragging_perf_scroll {
                                ui.dragging_perf_scroll = false;
                                dirty = true;
                            }
                            if let Some(drag) = col_drag.take() {
                                ui.active_col_drag = None;
                                if drag.moved {
                                    ui.col_widths.save();
                                }
                                dirty = true;
                            }
                            if ui.dragging_scroll {
                                ui.dragging_scroll = false;
                                dirty = true;
                            }
                            if ui.dragging_hscroll {
                                ui.dragging_hscroll = false;
                                dirty = true;
                            }
                            if let Some((from_idx, _, item)) = drag_side.take() {
                                if let Some(ins) = ui.drag_side_insert.take() {
                                    let mut order = ui.perf_card_ids.clone();
                                    if from_idx < order.len() {
                                        let moved = order.remove(from_idx);
                                        let target = if ins > from_idx { ins - 1 } else { ins };
                                        let pos = target.min(order.len());
                                        order.insert(pos, moved);
                                        cfg.perf_order = order;
                                        cfg.save_perf_order();
                                    }
                                    ui.perf_sel = item;
                                } else {
                                    ui.perf_sel = item;
                                }
                                dirty = true;
                            }
                            if let Some((from_slot, _, _)) = drag_gpu.take() {
                                ui.drag_gpu_slot = None;
                                if let Some(to_slot) = ui.drag_gpu_target.take() {
                                    if cfg.swap_gpu_slots(from_slot, to_slot) {
                                        cfg.save();
                                    }
                                    dirty = true;
                                }
                            }
                            if e.detail == 1 {
                                if let Some(armed) = pressed_action.take() {
                                    let mx = e.event_x as i32;
                                    let my = e.event_y as i32;
                                    let now_hit = x.hit_at(mx, my).map(|h| h.target);
                                    if now_hit.as_ref() == Some(&armed) {
                                        match armed {
                                            HitTarget::FooterAction => {
                                                if !ui.fewer && ui.tab == MainTab::Startup {
                                                    if let Some(i) = ui.selected_startup {
                                                        tel.toggle_startup(i);
                                                    }
                                                } else {
                                                    confirm_and_end_selected(x, &tel, &cfg, &ui);
                                                }
                                            }
                                            HitTarget::MemFreeRam => {
                                                if ui.free_ram.start() {
                                                    match memtools::BgCall::spawn("thanksos-tm-freeram", memtools::reclaim_memory) {
                                                        Ok(job) => free_ram_job = Some(job),
                                                        Err(e) => ui.free_ram.finish(
                                                            Err(memtools::ReclaimError::Failed(e.to_string())),
                                                            memtools::is_uk(),
                                                        ),
                                                    }
                                                }
                                            }
                                            HitTarget::MemTrimApps => {
                                                show_trim_apps(x, &cfg, &tel);
                                            }
                                            HitTarget::ClearAppHistory => {
                                                let is_uk = i18n::active_locale() == "uk";
                                                let conn = &x.conn;
                                                let win = x.win;
                                                let gc = x.gc;
                                                let depth = x.depth;
                                                let surf = &x.surf;
                                                let ok = dialogs::show_confirm_dialog(
                                                    conn,
                                                    x.screen_num,
                                                    win,
                                                    &mut x.text,
                                                    &x.pkeys,
                                                    x.scale,
                                                    cfg.effective_light(),
                                                    i18n::tr("Task Manager"),
                                                    if is_uk {
                                                        "Видалити журнал використання?"
                                                    } else {
                                                        "Delete usage history?"
                                                    },
                                                    if is_uk {
                                                        "Усі збережені лічильники ЦП, мережі та ГП для програм буде очищено. Цю дію неможливо скасувати."
                                                    } else {
                                                        "This clears all recorded CPU, network, and GPU usage counters for apps. This cannot be undone."
                                                    },
                                                    i18n::tr("Delete"),
                                                    true,
                                                    || {
                                                        let _ = surf.present(conn, win, gc, depth);
                                                    },
                                                );
                                                if ok {
                                                    tel.clear_app_history();
                                                }
                                            }
                                            HitTarget::SearchClear => {
                                                ui.search_clear();
                                                ui.scroll_row = 0;
                                                ui.search_focused = true;
                                            }
                                            _ => {}
                                        }
                                    }
                                    dirty = true;
                                }
                            }
                        }
                        Event::ButtonPress(e) => {
                            let mx = e.event_x as i32;
                            let my = e.event_y as i32;
                            ui.hover_xy = (mx, my);
                            if e.detail == 6 || e.detail == 7 {
                                let max_h = (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0);
                                if max_h > 0 {
                                    if e.detail == 7 {
                                        ui.h_scroll = (ui.h_scroll + 48).min(max_h);
                                    } else {
                                        ui.h_scroll = (ui.h_scroll - 48).max(0);
                                    }
                                    dirty = true;
                                }
                                continue;
                            }
                            if e.detail == 4 || e.detail == 5 {
                                // Shift+Wheel scrolls horizontally when table overflows; plain wheel scrolls vertically!
                                let shift_held = (u16::from(e.state) & 1) != 0;
                                let down = e.detail == 5;
                                let max_h = (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0);
                                if shift_held && max_h > 0 && ui.tab != MainTab::Performance {
                                    if down {
                                        ui.h_scroll = (ui.h_scroll + 48).min(max_h);
                                    } else {
                                        ui.h_scroll = (ui.h_scroll - 48).max(0);
                                    }
                                    dirty = true;
                                    continue;
                                }
                                let side_w = ui.last_perf_side_w_px.max((140.0 * x.scale).round() as i32);
                                if ui.tab == MainTab::Performance && ui.summary_mode != 2 && mx < side_w {
                                    if down {
                                        ui.perf_side_scroll = ui.perf_side_scroll.saturating_add(1);
                                    } else {
                                        ui.perf_side_scroll = ui.perf_side_scroll.saturating_sub(1);
                                    }
                                } else {
                                    let max_sc = ui.last_total_rows.saturating_sub(ui.last_vis_rows);
                                    if down {
                                        ui.scroll_row = (ui.scroll_row + 3).min(max_sc);
                                    } else {
                                        ui.scroll_row = ui.scroll_row.saturating_sub(3);
                                    }
                                }
                                dirty = true;
                                continue;
                            }
                            if e.detail == 3 {
                                // Right-click context menus across ALL tabs!
                                let rx = e.root_x as i32;
                                let ry = e.root_y as i32;
                                if let Some(hit) = x.hit_at(mx, my) {
                                    match hit.target {
                                        HitTarget::SortCol(sc) => {
                                            if let Some(tab) = ui.tab.table_kind() {
                                                deferred_ctx = Some(DeferredCtx::ColHeader {
                                                    rx,
                                                    ry,
                                                    tab,
                                                    col: sort_col_index(tab, sc),
                                                });
                                            }
                                        }
                                        HitTarget::AppHistSort(col) => {
                                            deferred_ctx = Some(DeferredCtx::ColHeader {
                                                rx,
                                                ry,
                                                tab: TableKind::AppHistory,
                                                col: Some(col),
                                            });
                                        }
                                        HitTarget::ColHeader { tab, col }
                                        | HitTarget::ColDivider { tab, col } => {
                                            deferred_ctx = Some(DeferredCtx::ColHeader {
                                                rx,
                                                ry,
                                                tab,
                                                col: Some(col),
                                            });
                                        }
                                        HitTarget::ProcRow { key, pid } => {
                                            ui.selected_proc_key = Some(key.clone());
                                            ui.selected_pid = Some(pid);
                                            deferred_ctx = Some(DeferredCtx::Proc { rx, ry, pid, group_key: Some(key) });
                                        }
                                        HitTarget::DetailRow { pid } => {
                                            ui.selected_proc_key = None;
                                            ui.selected_pid = Some(pid);
                                            deferred_ctx = Some(DeferredCtx::Detail { rx, ry, pid });
                                        }
                                        HitTarget::ServiceRow(idx) => {
                                            ui.selected_service = Some(idx);
                                            deferred_ctx = Some(DeferredCtx::Service { rx, ry, idx });
                                        }
                                        HitTarget::AppHistRow { key, name } => {
                                            ui.selected_app_hist = Some(key.clone());
                                            deferred_ctx = Some(DeferredCtx::AppHist { rx, ry, key, name });
                                        }
                                        HitTarget::StartupRow(idx) => {
                                            ui.selected_startup = Some(idx);
                                            deferred_ctx = Some(DeferredCtx::Startup { rx, ry, idx });
                                        }
                                        HitTarget::UserRow(uid) => {
                                            ui.selected_user_uid = Some(uid);
                                            ui.selected_user_group = None;
                                            deferred_ctx = Some(DeferredCtx::User { rx, ry, uid, group_key: None, pid: None });
                                        }
                                        HitTarget::UserGroupRow { uid, key, pid } => {
                                            ui.selected_user_uid = Some(uid);
                                            ui.selected_user_group = Some(key.clone());
                                            ui.selected_pid = Some(pid);
                                            deferred_ctx = Some(DeferredCtx::User { rx, ry, uid, group_key: Some(key), pid: Some(pid) });
                                        }
                                        HitTarget::UserProcRow { pid } => {
                                            ui.selected_user_group = None;
                                            ui.selected_pid = Some(pid);
                                            deferred_ctx = Some(DeferredCtx::User { rx, ry, uid: 0, group_key: None, pid: Some(pid) });
                                        }
                                        HitTarget::GpuSlotGraph(slot) | HitTarget::GpuSlotCaption(slot) => {
                                            deferred_ctx = Some(DeferredCtx::GpuGraph { rx, ry, slot });
                                        }
                                        HitTarget::PerfSidebar { .. } | HitTarget::PerfSidebarBg => {
                                            deferred_ctx = Some(DeferredCtx::PerfSide { rx, ry });
                                        }
                                        HitTarget::PerfGraphArea => {
                                            deferred_ctx = Some(DeferredCtx::PerfGraph { rx, ry });
                                        }
                                        _ => {}
                                    }
                                }
                                dirty = true;
                                continue;
                            }
                            if e.detail == 1 {
                                let now_click = Instant::now();
                                let same_spot = last_click_time.is_some_and(|t| {
                                    now_click.duration_since(t) <= Duration::from_millis(400)
                                        && (mx - last_click_xy.0).abs() <= (10.0 * x.scale).round() as i32
                                        && (my - last_click_xy.1).abs() <= (10.0 * x.scale).round() as i32
                                });
                                last_click_count = if same_spot { (last_click_count % 3) + 1 } else { 1 };
                                last_click_time = Some(now_click);
                                last_click_xy = (mx, my);
                                let is_dbl_click = last_click_count == 2;
                                let click_shift = (u16::from(e.state) & 1) != 0;

                                let hit = x.hit_at(mx, my);
                                if !matches!(
                                    hit.as_ref().map(|h| &h.target),
                                    Some(HitTarget::SearchBox | HitTarget::SearchClear)
                                ) {
                                    ui.search_focused = false;
                                    ui.search_dragging = false;
                                    ui.search_sel_anchor = None;
                                }
                                if let Some(hit) = hit {
                                    match hit.target {
                                        HitTarget::Menu(idx) => {
                                            deferred_menu = Some((idx, hit.x, hit.y + hit.h));
                                        }
                                        HitTarget::Tab(t) => {
                                            switch_main_tab(x, &mut ui, &mut tel, t);
                                        }
                                        HitTarget::TabScrollLeft => {
                                            ui.tab_scroll = ui.tab_scroll.saturating_sub(1);
                                        }
                                        HitTarget::TabScrollRight => {
                                            ui.tab_scroll = (ui.tab_scroll + 1).min(6);
                                        }
                                        HitTarget::SearchBox => {
                                            ui.search_focused = true;
                                            let pos = hit_search_char_index(&ui, &mut x.text, mx, x.scale);
                                            if last_click_count == 3 {
                                                ui.search_select_all();
                                                ui.search_dragging = false;
                                            } else if last_click_count == 2 {
                                                ui.search_select_word_at(pos);
                                                ui.search_dragging = false;
                                            } else if click_shift {
                                                let len = ui.search_char_len();
                                                if ui.search_sel_anchor.is_none() {
                                                    ui.search_sel_anchor = Some(ui.search_cursor.min(len));
                                                }
                                                ui.search_cursor = pos;
                                                if ui.search_sel_anchor == Some(ui.search_cursor) {
                                                    ui.search_sel_anchor = None;
                                                }
                                                ui.search_dragging = true;
                                            } else {
                                                ui.search_cursor = pos;
                                                ui.search_sel_anchor = Some(pos);
                                                ui.search_dragging = true;
                                            }
                                        }
                                        HitTarget::SearchClear => {
                                            ui.search_focused = true;
                                            ui.search_dragging = false;
                                            pressed_action = Some(HitTarget::SearchClear);
                                        }
                                        HitTarget::ColDivider { tab, col } => {
                                            if is_dbl_click {
                                                col_drag = None;
                                                ui.active_col_drag = None;
                                                ui.hover_col_divider = None;
                                                auto_fit_column(&mut x.text, &tel, &cfg, &mut ui, tab, col, x.scale);
                                                ui.col_widths.save();
                                            } else {
                                                let tw_log = ui.last_table_view_w_log.max(320);
                                                let start_w_log = ui
                                                    .col_widths
                                                    .effective(tab, tw_log)
                                                    .get(col)
                                                    .copied()
                                                    .unwrap_or(100);
                                                col_drag = Some(ColDrag {
                                                    tab,
                                                    col,
                                                    start_x_px: mx,
                                                    start_w_log,
                                                    tw_log,
                                                    moved: false,
                                                });
                                                ui.active_col_drag = Some((tab, col));
                                                x.set_cursor(CursorKind::ResizeEW);
                                            }
                                        }
                                        HitTarget::ColHeader { .. } => {}
                                        HitTarget::SortCol(c) => {
                                            if ui.sort_col == c {
                                                ui.sort_asc = !ui.sort_asc;
                                            } else {
                                                ui.sort_col = c;
                                                ui.sort_asc = matches!(c, SortCol::Name | SortCol::User | SortCol::Status);
                                            }
                                        }
                                        HitTarget::AppHistSort(col) => {
                                            if ui.app_hist_sort == col {
                                                ui.app_hist_asc = !ui.app_hist_asc;
                                            } else {
                                                ui.app_hist_sort = col;
                                                ui.app_hist_asc = col == 0;
                                            }
                                        }
                                        HitTarget::AppHistRow { key, .. } => {
                                            ui.selected_app_hist = Some(key);
                                        }
                                        HitTarget::SectionToggle(sec) => {
                                            ui.toggle_section_collapse(sec, &tel);
                                        }
                                        HitTarget::GroupChevron(k) => {
                                            ui.toggle_group_collapse(&k);
                                        }
                                        HitTarget::ProcTreeChevron(pid) => {
                                            ui.toggle_proc_tree_collapse(pid);
                                        }
                                        HitTarget::ProcRow { key, pid } => {
                                            ui.selected_proc_key = Some(key);
                                            ui.selected_pid = Some(pid);
                                        }
                                        HitTarget::DetailRow { pid } => {
                                            ui.selected_proc_key = None;
                                            ui.selected_pid = Some(pid);
                                        }
                                        HitTarget::StartupRow(idx) => {
                                            ui.selected_startup = Some(idx);
                                        }
                                        HitTarget::ServiceRow(idx) => {
                                            ui.selected_service = Some(idx);
                                        }
                                        HitTarget::UserChevron(uid) => {
                                            ui.toggle_user_collapse(uid);
                                        }
                                        HitTarget::UserGroupChevron(gk) => {
                                            ui.toggle_user_group_collapse(&gk);
                                        }
                                        HitTarget::UserRow(uid) => {
                                            ui.selected_user_uid = Some(uid);
                                            ui.selected_user_group = None;
                                        }
                                        HitTarget::UserGroupRow { uid, key, pid } => {
                                            ui.selected_user_uid = Some(uid);
                                            ui.selected_user_group = Some(key);
                                            ui.selected_pid = Some(pid);
                                        }
                                        HitTarget::UserProcRow { pid } => {
                                            ui.selected_user_group = None;
                                            ui.selected_pid = Some(pid);
                                        }
                                        HitTarget::FewerRow(pid) => {
                                            ui.selected_pid = Some(pid);
                                            ui.selected_proc_key = None;
                                        }
                                        HitTarget::PerfSidebar { item, id: _, idx } => {
                                            if is_dbl_click {
                                                drag_side = None;
                                                ui.drag_side_insert = None;
                                                toggle_summary_view(x, &mut ui, &tel, &mut saved_summary_geom);
                                            } else {
                                                drag_side = Some((idx, my, item.clone()));
                                                ui.perf_sel = item;
                                            }
                                        }
                                        HitTarget::PerfSidebarBg => {
                                            if is_dbl_click {
                                                drag_side = None;
                                                ui.drag_side_insert = None;
                                                toggle_summary_view(x, &mut ui, &tel, &mut saved_summary_geom);
                                            }
                                        }
                                        HitTarget::PerfSidebarScroll => {
                                            ui.dragging_perf_scroll = true;
                                            let ty = ui.perf_scroll_thumb_y;
                                            let th = ui.perf_scroll_thumb_h;
                                            if my >= ty && my < ty + th {
                                                ui.perf_scroll_grab_off = my - ty;
                                            } else {
                                                ui.perf_scroll_grab_off = th / 2;
                                                let max_sc = ui.perf_total_cards.saturating_sub(ui.perf_vis_cards);
                                                ui.perf_side_scroll = crate::render::scroll_offset_for_drag(
                                                    my,
                                                    ui.perf_scroll_grab_off,
                                                    ui.perf_scroll_track_y,
                                                    ui.perf_scroll_track_h,
                                                    th,
                                                    max_sc as i64,
                                                ) as usize;
                                            }
                                        }
                                        HitTarget::PerfSideDivider => {
                                            if is_dbl_click {
                                                perf_div_drag = None;
                                                ui.active_perf_div_drag = false;
                                                ui.perf_side_w_log = None;
                                                cfg.perf_side_w_log = None;
                                                cfg.save();
                                            } else {
                                                let cur_w_log = ((ui.last_perf_side_w_px as f32) / x.scale.max(0.5))
                                                    .round()
                                                    .clamp(140.0, 520.0) as i32;
                                                perf_div_drag = Some((mx, cur_w_log, false));
                                                ui.active_perf_div_drag = true;
                                                x.set_cursor(CursorKind::ResizeEW);
                                            }
                                        }
                                        HitTarget::PerfGraphArea => {
                                            if is_dbl_click {
                                                toggle_graph_summary_view(x, &mut ui, &tel, &mut saved_summary_geom);
                                            }
                                        }
                                        HitTarget::GpuSlotCaption(slot) => {
                                            deferred_gpu_slot = Some((slot, hit.x, hit.y + hit.h));
                                        }
                                        HitTarget::GpuSlotGraph(slot) => {
                                            if is_dbl_click {
                                                drag_gpu = None;
                                                ui.drag_gpu_slot = None;
                                                ui.drag_gpu_target = None;
                                                toggle_graph_summary_view(x, &mut ui, &tel, &mut saved_summary_geom);
                                            } else {
                                                drag_gpu = Some((slot, mx, my));
                                            }
                                        }
                                        HitTarget::ToggleFewer => {
                                            if !ui.fewer {
                                                let (gx, gy, gw, gh) = x.query_outer_geometry();
                                                cfg.set_normal_geom(gx, gy, gw, gh, x.scale);
                                                ui.fewer = true;
                                                // The compact list shows apps only: a row picked
                                                // on another tab must not stay the hidden target
                                                // of End task / Del.
                                                clear_process_selection(&mut ui);
                                                x.resize_logical(FEWER_W_LOGICAL, FEWER_H_LOGICAL);
                                            } else {
                                                cfg.fewer_w = Some(x.width);
                                                cfg.fewer_h = Some(x.height);
                                                ui.fewer = false;
                                                if let Some((gx, gy, gw, gh)) = cfg.saved_normal_geom(x.scale) {
                                                    x.set_geometry_px(gx, gy, gw, gh);
                                                } else {
                                                    x.resize_logical(WIN_W_LOGICAL, WIN_H_LOGICAL);
                                                }
                                            }
                                            cfg.save();
                                        }
                                        HitTarget::FooterAction => {
                                            pressed_action = Some(HitTarget::FooterAction);
                                        }
                                        HitTarget::FooterServices => spawn_detached("thanksos-services"),
                                        HitTarget::FooterSpanPill => {
                                            deferred_span = Some((hit.x, hit.y));
                                        }
                                        HitTarget::FooterSpeedPill => {
                                            deferred_speed = Some((hit.x, hit.y));
                                        }
                                        HitTarget::ClearAppHistory => {
                                            pressed_action = Some(HitTarget::ClearAppHistory);
                                        }
                                        HitTarget::MemFreeRam => {
                                            pressed_action = Some(HitTarget::MemFreeRam);
                                        }
                                        HitTarget::MemTrimApps => {
                                            pressed_action = Some(HitTarget::MemTrimApps);
                                        }
                                        HitTarget::ScrollbarTrack => {
                                            ui.dragging_scroll = true;
                                            begin_scroll_drag(&mut ui, my);
                                        }
                                        HitTarget::HScrollbarTrack => {
                                            ui.dragging_hscroll = true;
                                            begin_hscroll_drag(&mut ui, mx);
                                        }
                                    }
                                    dirty = true;
                                }
                            }
                        }
                        Event::KeyPress(e) => {
                            let st_bits = u16::from(e.state);
                            let shift = (st_bits & 1) != 0;
                            let ctrl = (st_bits & 4) != 0;
                            let alt = (st_bits & 8) != 0;
                            let ks = x.pkeys.shifted_keysym(e.detail, shift);
                            if ctrl && (ks == b'q' as u32 || ks == b'Q' as u32) {
                                quit = true;
                            } else if ctrl && (ks == b'f' as u32 || ks == b'F' as u32) {
                                if !ui.fewer && ui.tab.has_filter() {
                                    ui.search_focused = true;
                                    ui.search_select_all();
                                    dirty = true;
                                }
                            } else if ks == XK_F5 {
                                let ap = x.query_app_pids();
                                tel.sample_sys(true, Some(&ap));
                                dirty = true;
                            } else if ks == XK_ESCAPE {
                                if let Some((_, _, moved)) = perf_div_drag.take() {
                                ui.active_perf_div_drag = false;
                                if moved {
                                    cfg.perf_side_w_log = ui.perf_side_w_log;
                                    cfg.save();
                                }
                                dirty = true;
                            }
                            if ui.dragging_perf_scroll {
                                ui.dragging_perf_scroll = false;
                                dirty = true;
                            }
                            if let Some(drag) = col_drag.take() {
                                    ui.active_col_drag = None;
                                    ui.col_widths.set_col(drag.tab, drag.col, drag.start_w_log, drag.tw_log);
                                    x.set_cursor(CursorKind::Arrow);
                                    dirty = true;
                                } else if ui.summary_mode != 0 {
                                    set_summary_mode(x, &mut ui, &tel, &mut saved_summary_geom, 0);
                                    dirty = true;
                                } else if !ui.search_text.is_empty() {
                                    ui.search_clear();
                                    ui.search_focused = false;
                                    ui.scroll_row = 0;
                                    dirty = true;
                                } else if ui.search_focused {
                                    ui.search_focused = false;
                                    ui.search_sel_anchor = None;
                                    ui.search_dragging = false;
                                    dirty = true;
                                }
                            } else if ctrl && (ks == XK_TAB || ks == XK_ISO_LEFT_TAB) {
                                if !ui.fewer && ui.summary_mode == 0 {
                                    let t = cycle_main_tab(ui.tab, shift || ks == XK_ISO_LEFT_TAB);
                                    switch_main_tab(x, &mut ui, &mut tel, t);
                                    dirty = true;
                                }
                            } else if ui.search_focused {
                                if ks == XK_RETURN || ks == 0xff8d {
                                    ui.search_focused = false;
                                    ui.search_sel_anchor = None;
                                    ui.search_dragging = false;
                                    dirty = true;
                                } else {
                                    let xkb_ks = x.keymap.lookup_with_level3(e.detail, st_bits, x.level3);
                                    let typed_ch = if !ctrl && !alt {
                                        if xkb_ks != 0 {
                                            thanksos_common_rs::xkb::keysym_to_char(xkb_ks)
                                        } else {
                                            keycode_to_char(ks)
                                        }
                                    } else {
                                        None
                                    };
                                    let edit = search_edit_for_event(ks, xkb_ks, shift, ctrl, typed_ch);
                                    if edit != SearchEdit::Ignore {
                                        let (text_changed, clip_act) = apply_search_edit(&mut ui, edit);
                                        if text_changed {
                                            ui.scroll_row = 0;
                                        }
                                        if let Some(act) = clip_act {
                                            match act {
                                                SearchClipAction::Copy(txt) => {
                                                    if let Some(ref mut clip) = x.clip {
                                                        clip.set_text(&x.conn, x.win, txt);
                                                    }
                                                }
                                                SearchClipAction::Paste => {
                                                    if let Some(ref clip) = x.clip {
                                                        if let Some(pasted) = clip.read_text(
                                                            &x.conn,
                                                            x.win,
                                                            false,
                                                            Duration::from_millis(200),
                                                        ) {
                                                            if ui.search_insert_str(&pasted) {
                                                                ui.scroll_row = 0;
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        dirty = true;
                                    }
                                }
                            } else if ks == XK_DELETE {
                                if delete_key_ends_task(&ui) && ui.has_visible_selected_task() {
                                    confirm_and_end_selected(x, &tel, &cfg, &ui);
                                }
                                dirty = true;
                            } else if ks == XK_UP {
                                if !ui.step_row_selection(-1) {
                                    ui.scroll_row = ui.scroll_row.saturating_sub(1);
                                }
                                dirty = true;
                            } else if ks == XK_DOWN {
                                if !ui.step_row_selection(1) {
                                    let max_sc = ui.last_total_rows.saturating_sub(ui.last_vis_rows);
                                    ui.scroll_row = (ui.scroll_row + 1).min(max_sc);
                                }
                                dirty = true;
                            } else if ks == XK_LEFT {
                                if ui.handle_tree_key(false) {
                                    dirty = true;
                                } else {
                                    let max_h = (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0);
                                    if max_h > 0 {
                                        ui.h_scroll = (ui.h_scroll - 48).max(0);
                                        dirty = true;
                                    }
                                }
                            } else if ks == XK_RIGHT {
                                if ui.handle_tree_key(true) {
                                    dirty = true;
                                } else {
                                    let max_h = (ui.last_table_total_w_log - ui.last_table_view_w_log).max(0);
                                    if max_h > 0 {
                                        ui.h_scroll = (ui.h_scroll + 48).min(max_h);
                                        dirty = true;
                                    }
                                }
                            } else if ks == XK_PAGE_UP {
                                ui.scroll_row = ui.scroll_row.saturating_sub(10);
                                dirty = true;
                            } else if ks == XK_PAGE_DOWN {
                                let max_sc = ui.last_total_rows.saturating_sub(ui.last_vis_rows);
                                ui.scroll_row = (ui.scroll_row + 10).min(max_sc);
                                dirty = true;
                            }
                        }
                        _ => {}
                    }
                }
            }

            if let Some((idx, ax, ay)) = deferred_menu {
                if let Some(ref mut x) = xui {
                    show_top_menu(
                        x,
                        idx,
                        ax,
                        ay,
                        &mut cfg,
                        &mut ui,
                        &mut tel,
                        &mut saved_summary_geom,
                        &mut quit,
                        &mut last_tick,
                        &mut tray_handle,
                    );
                    sync_tray(&mut tray_handle, tray_allowed && cfg.tray_icon, &tel);
                    dirty = true;
                }
            }
            if let Some((ax, ay)) = deferred_span {
                if let Some(ref mut x) = xui {
                    show_span_menu(x, ax, ay, &mut tel, &mut cfg, &mut ui, &mut last_tick, &mut tray_handle);
                    dirty = true;
                }
            }
            if let Some((ax, ay)) = deferred_speed {
                if let Some(ref mut x) = xui {
                    show_speed_menu(x, ax, ay, &mut tel, &mut cfg, &mut ui, &mut last_tick, &mut tray_handle);
                    dirty = true;
                }
            }
            if let Some((slot, ax, ay)) = deferred_gpu_slot {
                if let Some(ref mut x) = xui {
                    let video_unsplit = match ui.perf_sel {
                        PerfItem::Gpu(gi) => tel.gpus.get(gi).is_some_and(|g| g.sample.video_unsplit),
                        _ => false,
                    };
                    show_gpu_slot_menu(
                        x,
                        slot,
                        ax,
                        ay,
                        &mut tel,
                        &mut cfg,
                        &mut ui,
                        video_unsplit,
                        &mut last_tick,
                        &mut tray_handle,
                    );
                    dirty = true;
                }
            }
            if let Some(ctx) = deferred_ctx {
                if let Some(ref mut x) = xui {
                    show_tab_context_menu(
                        x,
                        ctx,
                        &mut tel,
                        &mut cfg,
                        &mut ui,
                        &mut saved_summary_geom,
                        &mut last_tick,
                        &mut tray_handle,
                    );
                    dirty = true;
                }
            }

            if restored && !hide_requested && !close_requested {
                // Back from minimized: resume the full process scan + repaint immediately.
                if let Some(ref x) = xui {
                    let mut ap = x.query_app_pids();
                    include_self_if_mapped(&mut ap, true, std::process::id());
                    tel.sample_sys(true, Some(&ap));
                }
                last_tick = Instant::now();
                dirty = true;
            }

            if hide_requested && !close_requested {
                save_window_state(xui.as_ref(), &ui, &mut cfg, saved_summary_geom);
                visible = false;
                if let Some(x) = xui.take() {
                    x.destroy();
                }
                tel.save_app_history_to_disk();
    tel.set_gpu_active(false);
                tel.release_hidden_caches();
                shm_surface::trim_heap();
                dirty = false;
            }
            if close_requested {
                save_window_state(xui.as_ref(), &ui, &mut cfg, saved_summary_geom);
                if cfg.keep_running && !opts.standalone {
                    visible = false;
                    if let Some(x) = xui.take() {
                        x.destroy();
                    }
                    tel.save_app_history_to_disk();
    tel.set_gpu_active(false);
                    tel.release_hidden_caches();
                    shm_surface::trim_heap();
                    dirty = false;
                } else {
                    quit = true;
                }
            }
        }

        // 4. Periodic 1 Hz (or configured speed) telemetry tick
        if last_tick.elapsed() >= tick_iv {
            last_tick = Instant::now();
            let iconic = xui.as_ref().is_some_and(|x| x.iconic);
            if visible && !iconic {
                if cfg.speed != 3 {
                    let ap = xui.as_ref().map(|x| x.query_app_pids());
                    tel.sample_sys(true, ap.as_ref());
                    dirty = true;
                }
            } else if !visible || cfg.speed != 3 {
                // Hidden / minimized: tray-only 1 Hz ring sample (zero /proc/<pid> scan, zero
                // cpufreq reads, zero repaint; GPU telemetry only from the awake primary display
                // GPU, other dGPUs untouched so they reach D3); full scan resumes on show.
                tel.sample_tray();
            }
            if let Some(ref mut tr) = tray_handle {
                let samples = tel.cpu_hist.slice_last(32);
                tr.update(tel.cpu_pct, &samples, &tray_tooltip(&tel));
            }
            // Live-reload theme/config/locale if changed externally (e.g. from Settings or Personalize)
            let cur_cfg_m = fs::metadata(&cfg_watch_path).and_then(|m| m.modified()).ok();
            let cur_theme_m = fs::metadata(&theme_watch_path).and_then(|m| m.modified()).ok();
            let cur_loc_m = fs::metadata(&locale_watch_path).and_then(|m| m.modified()).ok();
            let mut reloaded_any = false;
            if cur_cfg_m != last_cfg_mtime || cur_theme_m != last_theme_mtime {
                last_cfg_mtime = cur_cfg_m;
                last_theme_mtime = cur_theme_m;
                if opts.theme_override.is_none() {
                    let fresh = TaskMgrConfig::load();
                    cfg.theme_mode = fresh.theme_mode;
                    cfg.ui_style_mode = fresh.ui_style_mode;
                    cfg.always_on_top = fresh.always_on_top;
                    cfg.minimize_on_use = fresh.minimize_on_use;
                    cfg.hide_when_minimized = fresh.hide_when_minimized;
                    cfg.keep_running = fresh.keep_running;
                    cfg.record_app_history = fresh.record_app_history;
                    tel.record_app_history = cfg.record_app_history;
                    cfg.confirm_end_task = fresh.confirm_end_task;
                    cfg.tray_icon = fresh.tray_icon;
                    cfg.set_speed(fresh.speed);
                    cfg.span = fresh.span;
                    cfg.net_unit = fresh.net_unit;
                }
                // Classic <-> Modern switch, accent or palette change: rebuild the look live.
                theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);
                reloaded_any = true;
            }
            if cur_loc_m != last_locale_mtime {
                last_locale_mtime = cur_loc_m;
                i18n::reload_active_locale();
                if let Some(ref x) = xui {
                    x.update_title();
                }
                if let Some(ref mut tr) = tray_handle {
                    let samples = tel.cpu_hist.slice_last(32);
                    tr.update(tel.cpu_pct, &samples, &tray_tooltip(&tel));
                }
                reloaded_any = true;
            }
            if reloaded_any && visible {
                dirty = true;
            }
        }

        // 5. Present single atomic frame if dirty (zero flicker!). A minimized window keeps
        // `dirty` and paints once it is restored.
        let iconic = xui.as_ref().is_some_and(|x| x.iconic);
        if visible && dirty && iconic {
            // nothing to show
        } else if visible && dirty {
            if let Some(ref mut x) = xui {
                x.paint(&tel, &cfg, &mut ui);
                if col_drag.is_none() {
                    let over_div = if ui.hover_xy.0 >= 0 && ui.hover_xy.1 >= 0 {
                        match x.hit_at(ui.hover_xy.0, ui.hover_xy.1).map(|h| h.target) {
                            Some(HitTarget::ColDivider { tab, col }) => Some((tab, col)),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    ui.hover_col_divider = over_div;
                    x.set_cursor(if over_div.is_some() {
                        CursorKind::ResizeEW
                    } else {
                        CursorKind::Arrow
                    });
                }
            }
            dirty = false;
        } else if !visible {
            dirty = false;
        }
    }

    drop(tray_handle);
    if xui.is_some() {
        save_window_state(xui.as_ref(), &ui, &mut cfg, saved_summary_geom);
    }
    if let Some(x) = xui {
        x.destroy();
    }
    tel.save_app_history_to_disk();
    tel.set_gpu_active(false);
    let _ = fs::remove_file(&sock);
    0
}

// ---------------------------------------------------------------------------
// CLI Entrypoint
// ---------------------------------------------------------------------------

fn apply_live_config_key(
    cfg: &mut TaskMgrConfig,
    tel: &mut Telemetry,
    xui: Option<&mut XUi>,
    key: &str,
    val: &Value,
) -> Result<(), String> {
    let as_bool = || {
        val.as_bool().or_else(|| {
            val.as_str().and_then(|s| match s.to_ascii_lowercase().as_str() {
                "1" | "true" | "on" | "yes" => Some(true),
                "0" | "false" | "off" | "no" => Some(false),
                _ => None,
            })
        })
    };
    let as_u64 = || {
        val.as_u64()
            .or_else(|| val.as_str().and_then(|s| s.parse::<u64>().ok()))
    };
    match key {
        "themeMode" => {
            let s = val.as_str().ok_or("themeMode needs string")?.to_ascii_lowercase();
            if !matches!(s.as_str(), "follow" | "dark" | "light") {
                return Err("themeMode must be follow|dark|light".into());
            }
            cfg.theme_mode = s;
        }
        "uiStyleMode" => {
            let s = val.as_str().ok_or("uiStyleMode needs string")?.to_ascii_lowercase();
            if !matches!(s.as_str(), "follow" | "classic" | "modern") {
                return Err("uiStyleMode must be follow|classic|modern".into());
            }
            cfg.ui_style_mode = s;
            theme_tm::refresh_ui_style_for(&cfg.ui_style_mode);
        }
        "alwaysOnTop" => {
            let b = as_bool().ok_or("alwaysOnTop needs bool")?;
            cfg.always_on_top = b;
            if let Some(x) = xui {
                x.apply_always_on_top(b);
            }
        }
        "minimizeOnUse" => {
            cfg.minimize_on_use = as_bool().ok_or("minimizeOnUse needs bool")?;
        }
        "hideWhenMinimized" => {
            cfg.hide_when_minimized = as_bool().ok_or("hideWhenMinimized needs bool")?;
        }
        "trayIcon" => {
            cfg.tray_icon = as_bool().ok_or("trayIcon needs bool")?;
        }
        "keepRunning" => {
            cfg.keep_running = as_bool().ok_or("keepRunning needs bool")?;
        }
        "recordAppHistory" => {
            let b = as_bool().ok_or("recordAppHistory needs bool")?;
            cfg.record_app_history = b;
            tel.record_app_history = b;
        }
        "confirmEndTask" => {
            cfg.confirm_end_task = as_bool().ok_or("confirmEndTask needs bool")?;
        }
        "groupByType" => {
            cfg.group_by_type = as_bool().ok_or("groupByType needs bool")?;
        }
        "cpuPerCore" => {
            cfg.cpu_per_core = as_bool().ok_or("cpuPerCore needs bool")?;
        }
        "kernelTimes" => {
            cfg.show_kernel_times = as_bool().ok_or("kernelTimes needs bool")?;
        }
        "speed" => {
            let n = as_u64().ok_or("speed needs integer 0..=4")? as usize;
            if n > 4 {
                return Err("speed must be 0..=4".into());
            }
            cfg.set_speed(n);
        }
        "span" => {
            let n = as_u64().ok_or("span needs integer")? as usize;
            cfg.span = normalize_span(n);
        }
        "netUnit" => {
            let n = as_u64().ok_or("netUnit needs integer 0..=5")? as usize;
            if n > 5 {
                return Err("netUnit must be 0..=5".into());
            }
            cfg.net_unit = n;
        }
        "fontFamily" => {
            let s = val.as_str().ok_or("fontFamily needs string")?.to_string();
            cfg.font_family = s.clone();
            if let Some(x) = xui {
                x.apply_font_family(&s);
            }
        }
        "fontPt" => {
            let f = val
                .as_f64()
                .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
                .ok_or("fontPt needs number")? as f32;
            cfg.font_pt = f.clamp(8.0, 16.0);
        }
        "defaultTab" => {
            cfg.default_tab = val.as_str().ok_or("defaultTab needs string")?.to_string();
        }
        _ => return Err(format!("unknown key: {key}")),
    }
    Ok(())
}

fn unit_plan_json() -> Value {
    let exe_argv = paths::self_exec_argv("thanksos-taskmgr");
    let mut resident = vec![
        "systemd-run".to_string(),
        "--user".into(),
        "--collect".into(),
        "--unit=thanksos-taskmgr".into(),
        "--description=Task Manager (kept ready)".into(),
        "--".into(),
    ];
    resident.extend(exe_argv.iter().cloned());
    resident.push("--hidden".into());

    let mut restart = vec![
        "systemd-run".to_string(),
        "--user".into(),
        "--collect".into(),
        "--unit=thanksos-taskmgr".into(),
        "--description=Task Manager (kept ready)".into(),
        "--".into(),
    ];
    restart.extend(exe_argv);
    restart.push("--show".into());

    json!({
        "unit": "thanksos-taskmgr.service",
        "stop": ["systemctl", "--user", "stop", "thanksos-taskmgr.service"],
        "reset_failed": ["systemctl", "--user", "reset-failed", "thanksos-taskmgr.service"],
        "resident": resident,
        "restart": restart,
    })
}

fn print_help() {
    println!(
        "thanksos-taskmgr-rs — 1:1 Native Rust Task Manager (ThanksOS)\n\
         \n\
         Usage: thanksos-taskmgr-rs [OPTIONS]\n\
         \n\
         Options:\n\
           --standalone               Open independent window alongside another Task Manager\n\
           --hidden                   Start hidden in background (<= 5 MB RSS, 1 Hz telemetry ring)\n\
           --resident                 Start kept-ready user unit thanksos-taskmgr if not already running\n\
           --show [TAB] / --hide      Show (optionally at TAB) or hide running daemon\n\
           --quit                     Stop running daemon cleanly\n\
           --restart                  Restart daemon\n\
           --unit-plan [--json]       Print systemctl/systemd-run unit plan as JSON (read-only)\n\
           --status                   Print live JSON status from running daemon\n\
           --tab / --page NAME        Open tab (processes|performance|history|startup|users|details|services)\n\
           --perf ITEM                Select Performance item (cpu|memory|disk0|net0|gpu|gpu1)\n\
           --theme MODE               Override theme (dark|light|follow)\n\
           --shot FILE.png            Render 200% HiDPI window, save PNG, and exit\n\
           --gpu-list [MS] [--json]   Print detected GPU info (text or JSON)\n\
           --cpu-list [N] [--json]    Print detected CPU info (text or JSON)\n\
           --disk-list [--json]       Print detected physical disks (text or JSON)\n\
           --get KEY / --set K V      Read or write config key (pushes live to running daemon)\n\
           --keys [--json]            List config keys (text or JSON schema)\n\
           --version / --help         Show version or help"
    );
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let table = key_table();
    let want_json = args.iter().any(|a| a == "--json");

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("thanksos-taskmgr-rs {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--unit-plan") {
        println!(
            "{}",
            serde_json::to_string_pretty(&unit_plan_json()).unwrap_or_else(|_| "{}".into())
        );
        return;
    }
    if args.iter().any(|a| a == "--keys") {
        if want_json {
            let mut obj = serde_json::Map::new();
            for name in table.names() {
                if let Some(spec) = table.get(name) {
                    obj.insert(
                        name.to_string(),
                        json!({
                            "default": spec.default_value(),
                            "takes": spec.takes(),
                        }),
                    );
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&Value::Object(obj)).unwrap_or_else(|_| "{}".into())
            );
        } else {
            for name in table.names() {
                if let Some(spec) = table.get(name) {
                    println!("{} = {} ({})", name, spec.default_value(), spec.takes());
                }
            }
        }
        return;
    }

    // Handle --get / --set via shared config file (+ live IPC push when daemon is running!)
    if let Some(pos) = args.iter().position(|a| a == "--get") {
        if let Some(k) = args.get(pos + 1) {
            let cfg_p = theme_tm::config_path();
            let raw = fs::read_to_string(&cfg_p).unwrap_or_else(|_| "{}".into());
            let map = serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!({}));
            if let Some(v) = map.get(k) {
                println!("{v}");
            } else if let Some(spec) = table.get(k) {
                println!("{}", spec.default_value());
            } else {
                eprintln!("unknown key: {k}");
                std::process::exit(2);
            }
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--set") {
        let kv: Option<(String, String)> = match (args.get(pos + 1), args.get(pos + 2)) {
            (Some(a), _) if a.contains('=') => a
                .split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string())),
            (Some(k), Some(v)) => Some((k.clone(), v.clone())),
            _ => None,
        };
        if let Some((k, v)) = kv {
            let parsed = match table.parse(&k, &Value::String(v)) {
                Ok(val) => val,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(2);
                }
            };
            let cfg_p = theme_tm::config_path();
            let mut patch = serde_json::Map::new();
            patch.insert(k.clone(), parsed.clone());
            let _ = thanksos_common_rs::config::merge_write(&cfg_p, &patch, &[], true);
            // Push live change over IPC if daemon is running!
            let sock = socket_path(false);
            let _ = ipc::ask(
                &sock,
                &format!("SET {k} {parsed}"),
                Duration::from_millis(500),
            );
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--gpu-list") {
        let sample_ms: u64 = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
            .min(5000);
        let mut tel = Telemetry::new();
        tel.set_gpu_active(true);
        tel.sample_sys(false, None);
        if sample_ms > 0 {
            std::thread::sleep(Duration::from_millis(sample_ms));
            tel.sample_sys(false, None);
        }
        if want_json {
            let cards: Vec<Value> = tel
                .gpus
                .iter()
                .enumerate()
                .map(|(idx, g)| {
                    let s = &g.sample;
                    json!({
                        "index": idx,
                        "driver": s.driver,
                        "name": s.name,
                        "is_igpu": s.is_igpu,
                        "util_3d": s.util_3d,
                        "util_copy": s.util_copy,
                        "util_enc": s.util_enc,
                        "util_dec": s.util_dec,
                        "vram_used_kb": s.vram_used_kb,
                        "vram_total_kb": s.vram_total_kb,
                        "shared_used_kb": s.shared_used_kb,
                        "shared_total_kb": s.shared_total_kb,
                        "temp_c": s.temp_c,
                        "power_w": s.power_w,
                        "fan_pct": s.fan_pct,
                        "clock_gfx_mhz": s.clock_gfx_mhz,
                        "clock_mem_mhz": s.clock_mem_mhz,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"cards": cards})).unwrap_or_else(|_| "{}".into())
            );
        } else if tel.gpus.is_empty() {
            println!("No GPUs detected");
        } else {
            for (idx, g) in tel.gpus.iter().enumerate() {
                let s = &g.sample;
                println!(
                    "GPU {idx} ({}) | {} | igpu={} | 3D={:.0}% | VRAM={}/{} MB | Shared={}/{} MB | temp={}C",
                    s.driver,
                    s.name,
                    s.is_igpu,
                    s.util_3d,
                    s.vram_used_kb / 1024,
                    s.vram_total_kb / 1024,
                    s.shared_used_kb / 1024,
                    s.shared_total_kb / 1024,
                    s.temp_c
                );
            }
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--cpu-list") {
        let reads: usize = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 10);
        let mut tel = Telemetry::new();
        for r in 0..reads {
            if r > 0 {
                std::thread::sleep(Duration::from_secs(1));
            }
            tel.sample_sys(false, None);
        }
        if want_json {
            let doc = json!({
                "model": tel.cpu_meta.model,
                "cores": tel.cpu_meta.cores,
                "logical": tel.cpu_meta.logical,
                "base_ghz": tel.cpu_meta.base_ghz,
                "cur_ghz": tel.cpu_ghz,
                "p_ghz": tel.cpu_p_ghz,
                "e_ghz": tel.cpu_e_ghz,
                "hybrid": tel.cpu_meta.is_hybrid,
                "p_cores": tel.cpu_meta.p_cores,
                "e_cores": tel.cpu_meta.e_cores,
                "l1_cache": tel.cpu_meta.l1_cache,
                "l2_cache": tel.cpu_meta.l2_cache,
                "l3_cache": tel.cpu_meta.l3_cache,
                "cpu_pct": tel.cpu_pct,
                "cpu_kernel_pct": tel.cpu_kernel_pct,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".into())
            );
        } else {
            let hybrid_info = if tel.cpu_meta.is_hybrid {
                format!(" [hybrid: {} P-cores, {} E-cores]", tel.cpu_meta.p_cores, tel.cpu_meta.e_cores)
            } else {
                String::new()
            };
            println!(
                "{}{} | {} cores / {} logical | {:.2} GHz | L1={} L2={} L3={}",
                tel.cpu_meta.model,
                hybrid_info,
                tel.cpu_meta.cores,
                tel.cpu_meta.logical,
                tel.cpu_meta.base_ghz,
                tel.cpu_meta.l1_cache,
                tel.cpu_meta.l2_cache,
                tel.cpu_meta.l3_cache
            );
        }
        return;
    }
    if args.iter().any(|a| a == "--disk-list") {
        let tel = Telemetry::new();
        if want_json {
            let disks: Vec<Value> = tel
                .disks
                .iter()
                .map(|d| {
                    json!({
                        "label": d.label,
                        "dev": d.dev,
                        "kind": d.kind,
                        "model": d.model,
                        "capacity_gb": d.capacity_gb,
                        "capacity_bytes": d.capacity_bytes,
                        "mounted_at": d.mounted_at,
                        "is_system": d.is_system,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"disks": disks})).unwrap_or_else(|_| "{}".into())
            );
        } else {
            for d in &tel.disks {
                println!("{} | {} | {} | {:.0} GB | {}", d.label, d.dev, d.kind, d.capacity_gb, d.model);
            }
        }
        return;
    }

    let standalone = args.iter().any(|a| a == "--standalone");
    let hidden = args.iter().any(|a| a == "--hidden");
    let sock = socket_path(standalone);

    if args.iter().any(|a| a == "--resident") {
        if let AskResult::Reply(_) = ipc::ask(&sock, "PING", Duration::from_millis(300)) {
            return;
        }
        if in_automation_session().is_some() {
            return;
        }
        let exe_argv = paths::self_exec_argv("thanksos-taskmgr");
        let mut cmd = Command::new("systemd-run");
        cmd.args([
            "--user",
            "--collect",
            "--unit=thanksos-taskmgr",
            "--description=Task Manager (kept ready)",
            "--",
        ]);
        cmd.args(&exe_argv);
        cmd.arg("--hidden")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = paths::spawn_reaped(&mut cmd);
        return;
    }

    if args.iter().any(|a| a == "--status") {
        match ipc::ask(&sock, "STATUS", Duration::from_secs(2)) {
            AskResult::Reply(r) => {
                println!("{r}");
                return;
            }
            _ => {
                println!("{}", json!({"running": false}));
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--quit") {
        let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(2));
        return;
    }
    if args.iter().any(|a| a == "--hide") {
        let _ = ipc::ask(&sock, "HIDE", Duration::from_secs(2));
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--show") {
        if !standalone {
            let maybe_tab = args.get(pos + 1).filter(|s| !s.starts_with('-'));
            let cmd = if let Some(t) = maybe_tab {
                format!("TAB {t}")
            } else {
                "SHOW".into()
            };
            if let AskResult::Reply(_) = ipc::ask(&sock, &cmd, Duration::from_secs(2)) {
                return;
            }
        }
    }
    if args.iter().any(|a| a == "--restart") && !standalone {
        let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(120));
    }

    let mut initial_tab = None;
    let mut initial_perf = None;
    let mut theme_override = None;
    let mut shot_path = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tab" | "--page" => {
                if let Some(v) = args.get(i + 1) {
                    initial_tab = Some(MainTab::from_name(v));
                    i += 1;
                }
            }
            "--show" => {
                if let Some(v) = args.get(i + 1).filter(|s| !s.starts_with('-')) {
                    initial_tab = Some(MainTab::from_name(v));
                    i += 1;
                }
            }
            "--perf" => {
                if let Some(v) = args.get(i + 1) {
                    initial_perf = Some(v.clone());
                    initial_tab = Some(MainTab::Performance);
                    i += 1;
                }
            }
            "--theme" => {
                if let Some(v) = args.get(i + 1) {
                    theme_override = Some(v.to_ascii_lowercase());
                    i += 1;
                }
            }
            "--shot" => {
                if let Some(v) = args.get(i + 1) {
                    shot_path = Some(PathBuf::from(v));
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    // If non-standalone & daemon already listening, forward tab/perf/show cleanly
    if !standalone && shot_path.is_none() && !hidden {
        if let AskResult::Reply(_) = ipc::ask(&sock, "PING", Duration::from_millis(300)) {
            if let Some(ref ov) = theme_override {
                let _ = ipc::ask(&sock, &format!("THEME {ov}"), Duration::from_secs(1));
            }
            if let Some(ref pf) = initial_perf {
                let _ = ipc::ask(&sock, &format!("PERF {pf}"), Duration::from_secs(1));
            } else if let Some(t) = initial_tab {
                let _ = ipc::ask(&sock, &format!("TAB {}", t.key()), Duration::from_secs(1));
            } else {
                let _ = ipc::ask(&sock, "SHOW", Duration::from_secs(1));
            }
            return;
        }
    }

    let code = run_daemon(LaunchOpts {
        hidden,
        standalone,
        initial_tab,
        initial_perf,
        theme_override,
        shot_path,
    });
    if code != 0 {
        std::process::exit(code);
    }
}

fn is_taskmgr_test_mode() -> bool {
    paths::in_test()
        || ipc::display_id(None)
            .parse::<u32>()
            .is_ok_and(|n| n >= 100)
}

fn validate_shot_dest(path: &std::path::Path) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err("shot path must end with .png".into());
    }
    if fs::symlink_metadata(path).is_ok() {
        return Err("shot path already exists".into());
    }
    Ok(())
}

fn create_exclusive_shot_file(path: &std::path::Path) -> Result<fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt as _;
    validate_shot_dest(path)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| format!("create png: {e}"))
}

fn save_via_exclusive_temp<F>(dest: &std::path::Path, write_fn: F) -> Result<(), String>
where
    F: FnOnce(&std::path::Path) -> Result<(), String>,
{
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    validate_shot_dest(dest)?;
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let tmp = parent.join(format!(
        ".thanksos-tm-shot-{}-{}.png",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _reserved = create_exclusive_shot_file(&tmp)?;
    drop(_reserved);
    let res = write_fn(&tmp).and_then(|()| {
        // POSIX hard_link atomically fails with EEXIST if dest already exists or is a symlink!
        fs::hard_link(&tmp, dest).map_err(|e| format!("link shot: {e}"))
    });
    let _ = fs::remove_file(&tmp);
    res
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/src/lib__trim_x11_tests.rs"]
mod trim_x11_tests;
