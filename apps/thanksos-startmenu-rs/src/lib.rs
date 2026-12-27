//! `thanksos-startmenu-rs`: 1:1 Drop-in Rust ThanksOS Start Menu
//! (Classic 2-Pane + Beta 1.3 R36 Modern Grid + 2x2 Pinned Folders + Instant Search).
//!
//! - Exact Classic 2-column layout (Dark + Light + Black left-pane, 1-device-px borders,
//!   4-stop glass split power button, All Programs with category icons & bottom-pinned ThanksOS Links)
//! - Exact Beta 1.3 R36 Modern Grid (rounded search bar, Pinned app grid + 2x2 folder previews,
//!   inline folder popover with rename/ungroup, drag-to-reorder & drag-to-group, Full-grid toggle,
//!   expandable All apps, 5-button Footer + user avatar)
//! - Zero-flicker MIT-SHM rendering (`ShmSurface::release()` + `trim_heap()` on hide -> < 8 MB idle RSS)
//! - `< 10 ms` instant show, HiDPI desktop-themed Xcursors (`"xterm"` over search), `WheelCoalescer`,
//!   `ClipboardManager` (Ctrl+C/V/X), `show_context_menu_with_expose`, RAII grab guards,
//!   US + Ukrainian Cyrillic typing, R17 live inotify reload, and fail-closed `LockWatch`.

mod catalog;
mod category_icons;
mod flyout;
mod gfx;
mod instance;
mod mounts;
mod render_classic;
mod render_modern;
mod settings;
mod x11_input;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use thanksos_common_rs::cli::{self, KeyTable};
use thanksos_common_rs::clipboard::ClipboardManager;
use thanksos_common_rs::config;
use thanksos_common_rs::context_menu::{self, MenuItem};
use thanksos_common_rs::glass::{
    self, PopupGlassCache, WallpaperBlurReader, ATOM_FULLSCREEN_ACTIVE, ATOM_GLASS_BACKDROP_GEN,
    ATOM_WALLPAPER_BLUR_SEQ,
};
use thanksos_common_rs::i18n::{self, MsgKey};
use thanksos_common_rs::inotify::FileWatcher;
use thanksos_common_rs::ipc::{self, AskResult, InstanceLock, LineServer};
use thanksos_common_rs::lockwatch;
use thanksos_common_rs::modern_ui::ModernTokens;
use thanksos_common_rs::monitor_scale;
use thanksos_common_rs::paths::{self, XdgKind};
use thanksos_common_rs::scrollbar::VScrollbar;
use thanksos_common_rs::session;
use thanksos_common_rs::shm_surface::{
    self, create_popup_window, detect_scale_strict, PhysicalKeys, ShmSurface, XK_DELETE, XK_DOWN,
    XK_END, XK_ESCAPE, XK_HOME, XK_LEFT, XK_RETURN, XK_RIGHT, XK_TAB, XK_UP,
};
use thanksos_common_rs::text::{TextEngine, TextMode};
use thanksos_common_rs::theme::{self, FontSmoothing, ThemeMode, UiStyle};
use thanksos_common_rs::wheel::WheelCoalescer;
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use thanksos_common_rs::xdnd::{XdndEvent, XdndTarget};
use serde_json::{json, Map, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, EventMask, InputFocus, StackMode,
    Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::catalog::{
    app_has_sub, load_control_panel, load_pins, load_usage, local_search, make_pin,
    localize_app_hits, merge_searchd_and_local, notify_searchd_opened, ordered_all_categories, ordered_home_apps_from,
    pin_id_for, query_searchd, record_usage, scan_desktop_apps,
    spawn_desktop_exec, spawn_desktop_exec_as_admin, suggest_folder_name, xdg_application_dirs,
    xdg_icon_dirs, ControlPanelEntry, DesktopAction, DesktopApp, IconCache, InotifyDirSet,
    Rgb, SearchHit,
};
use crate::flyout::{
    build_app_jump_list_flyout, build_control_panel_flyout, build_folder_flyout,
    build_power_flyout, flyout_shape_radius_px, flyout_uses_modern,
    layout_flyout_styled, paint_flyout_with_tokens, FlyoutAction,
    FlyoutKind, HoverController, HoverTrigger, OpenFlyout, PendingHoverOp, PowerRun, POWER_DEFS,
};
use crate::gfx::{apply_rounded_shape_mask, search_char_index_at_x, SearchTextMetrics};
use crate::render_classic::{
    paint_classic_with_glass, ClassicDragVisual, HitAction, HitBox, HitCursor, ListRowKind,
    PageMode,
};
use crate::render_modern::{
    modern_footer_top, paint_modern_with_glass, resolve_shell_theme_tokens, ModernDragVisual,
};
use crate::settings::{
    add_to_folder, classic_preset_spec, compute_window_rect, config_path,
    group_into_folder, home_dir, is_dryrun, key_table, move_tile_to_front, pinned_folders_to_json,
    pins_dir, power_refused, read_corner_radius, remove_from_folder, rename_folder, reorder_tile,
    resolve_modern_tiles, sanitize_pinned_folders, socket_path, taskbar_geometry_path,
    ungroup_folder, write_state_file, MenuLayout, MenuSettings, ModernTileEntry, PinnedFolder,
    SizePreset, APP, xdg_user_dir,
};
use crate::x11_input::{ActiveInputGrab, KeyboardLayoutMap, XK_BACKSPACE, XK_KP_ENTER};

const GRAB_RETRY_MS: u64 = 30;
const LAUNCH_GRACE_MS: u64 = 200;

struct AsyncSearchWorker {
    req_tx: mpsc::Sender<(u64, String)>,
    resp_rx: mpsc::Receiver<(u64, Vec<SearchHit>)>,
    wake_rx: UnixStream,
}

impl AsyncSearchWorker {
    fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<(u64, String)>();
        let (resp_tx, resp_rx) = mpsc::channel::<(u64, Vec<SearchHit>)>();
        let (wake_rx, mut wake_tx) = UnixStream::pair().expect("search wake pipe");
        let _ = wake_rx.set_nonblocking(true);
        let _ = wake_tx.set_nonblocking(true);
        std::thread::Builder::new()
            .name("thanksos-sm-search".into())
            .spawn(move || {
                while let Ok(mut latest) = req_rx.recv() {
                    while let Ok(newer) = req_rx.try_recv() {
                        latest = newer;
                    }
                    let (gen_id, q) = latest;
                    if let Some(hits) = query_searchd(&q, 24) {
                        if resp_tx.send((gen_id, hits)).is_ok() {
                            let _ = wake_tx.write_all(&[1u8]);
                        }
                    }
                }
            })
            .ok();
        Self {
            req_tx,
            resp_rx,
            wake_rx,
        }
    }
}

/// Everything a live catalog reload reads from disk.
struct CatalogSnapshot {
    apps: Vec<DesktopApp>,
    pins: HashMap<String, DesktopApp>,
    control_panel_items: Vec<ControlPanelEntry>,
    usage: HashMap<String, u64>,
}

impl CatalogSnapshot {
    fn build() -> Self {
        Self {
            apps: scan_desktop_apps(),
            pins: load_pins(),
            control_panel_items: load_control_panel(),
            usage: load_usage(),
        }
    }
}

/// A catalog rebuild running on its own short-lived thread. The finished snapshot is handed
/// back through a channel and the UI loop is woken through `wake_rx`, which is only in the
/// poll set while a rebuild is in flight, so a hidden menu still has no idle wakeups.
struct CatalogRefresh {
    rx: mpsc::Receiver<CatalogSnapshot>,
    wake_rx: UnixStream,
    /// Another change arrived while this rebuild ran: start a fresh one when it lands.
    rerun: bool,
}

impl CatalogRefresh {
    fn spawn() -> Option<Self> {
        let (tx, rx) = mpsc::channel::<CatalogSnapshot>();
        let (wake_rx, mut wake_tx) = UnixStream::pair().ok()?;
        wake_rx.set_nonblocking(true).ok()?;
        std::thread::Builder::new()
            .name("thanksos-sm-catalog".into())
            .spawn(move || {
                if tx.send(CatalogSnapshot::build()).is_ok() {
                    let _ = wake_tx.write_all(&[1u8]);
                }
            })
            .ok()?;
        Some(Self {
            rx,
            wake_rx,
            rerun: false,
        })
    }

    fn wake_fd(&self) -> RawFd {
        self.wake_rx.as_raw_fd()
    }
}

fn is_shot_allowed_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn is_test_display_mode() -> bool {
    paths::in_test()
        || ipc::display_id(None)
            .parse::<u32>()
            .is_ok_and(|n| n >= 100)
}

fn create_shot_file_exclusive(path: &Path) -> Result<fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt as _;
    if !is_shot_allowed_path(path) {
        return Err("shot path must end with .png".into());
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| format!("create png: {e}"))
}

struct SleepLockWatcher {
    wake_rx: Option<UnixStream>,
    dismiss_flag: Arc<AtomicBool>,
    listener: Option<lockwatch::LockWatchListener>,
}

impl SleepLockWatcher {
    fn new(start_monitors: bool) -> Self {
        let dismiss_flag = Arc::new(AtomicBool::new(false));
        let (wake_rx, mut wake_tx) = match UnixStream::pair() {
            Ok((rx, tx)) => {
                let _ = rx.set_nonblocking(true);
                let _ = tx.set_nonblocking(true);
                (Some(rx), Some(tx))
            }
            Err(_) => (None, None),
        };
        let listener = if start_monitors {
            let flag = Arc::clone(&dismiss_flag);
            Some(lockwatch::LockWatchListener::spawn(
                lockwatch::LockWatchConfig::default(),
                move |_ev| {
                    flag.store(true, Ordering::SeqCst);
                    if let Some(ref mut w) = wake_tx {
                        let _ = w.write_all(&[1u8]);
                    }
                },
            ))
        } else {
            None
        };
        Self {
            wake_rx,
            dismiss_flag,
            listener,
        }
    }

    fn wake_fd(&self) -> RawFd {
        self.wake_rx.as_ref().map_or(-1, |s| s.as_raw_fd())
    }

    fn drain_and_take_dismiss(&mut self) -> bool {
        if self.wake_rx.as_ref().is_some_and(|rx| !drain_wake_socket(rx)) {
            // The monitor thread ended (e.g. the session bus went away with the session) and
            // dropped its end: stop polling a socket that is now readable forever.
            self.wake_rx = None;
        }
        self.dismiss_flag.swap(false, Ordering::SeqCst)
    }

    fn is_locked_hint(&self) -> bool {
        self.listener
            .as_ref()
            .is_some_and(lockwatch::LockWatchListener::is_locked_hint)
    }
}

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

/// Drain a non-blocking wake socket. Returns false once the writer is gone (EOF or a hard
/// error): such a socket polls readable forever, so the caller must drop it or it busy-loops.
fn drain_wake_socket(rx: &UnixStream) -> bool {
    let mut r = rx;
    let mut buf = [0u8; 64];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return true,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

/// Shorter of two `poll` timeouts where a negative value means "no timeout".
fn merge_poll_timeout(a: libc::c_int, b: libc::c_int) -> libc::c_int {
    match (a < 0, b < 0) {
        (true, _) => b,
        (_, true) => a,
        _ => a.min(b),
    }
}

/// `poll` that can't sleep through SIGTERM / SIGINT: both are blocked while `STOP_REQUESTED` is
/// checked and only unblocked atomically inside `ppoll`, so an infinite idle timeout is safe.
/// Returns -1 (like an `EINTR` poll) when a stop was already requested.
fn poll_until_signal(fds: &mut [libc::pollfd], timeout_ms: libc::c_int) -> libc::c_int {
    unsafe {
        let mut block: libc::sigset_t = std::mem::zeroed();
        let mut old: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut block);
        libc::sigaddset(&mut block, libc::SIGTERM);
        libc::sigaddset(&mut block, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &block, &mut old);
        let rc = if STOP_REQUESTED.load(Ordering::SeqCst) {
            -1
        } else {
            let ts = (timeout_ms >= 0).then(|| libc::timespec {
                tv_sec: libc::time_t::from(timeout_ms / 1000),
                tv_nsec: libc::c_long::from((timeout_ms % 1000) * 1_000_000),
            });
            libc::ppoll(
                fds.as_mut_ptr(),
                fds.len() as libc::nfds_t,
                ts.as_ref().map_or(std::ptr::null(), |t| t as *const libc::timespec),
                &old,
            )
        };
        libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut());
        rc
    }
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
    }
}

#[cfg(test)]
fn build_power_menu_items(exclude_key: Option<&str>) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let mut had_first = false;
    for d in POWER_DEFS {
        if Some(d.key) == exclude_key || !d.first_group {
            continue;
        }
        items.push(MenuItem::action(format!("pwr:{}", d.key), d.localized_label()));
        had_first = true;
    }
    let second: Vec<_> = POWER_DEFS
        .iter()
        .filter(|d| Some(d.key) != exclude_key && !d.first_group)
        .collect();
    if had_first && !second.is_empty() {
        items.push(MenuItem::Separator);
    }
    for d in second {
        let it = MenuItem::action(format!("pwr:{}", d.key), d.localized_label());
        items.push(if d.key == "shutdown" { it.with_danger() } else { it });
    }
    items
}

// ---------------------------------------------------------------------------
// Search Box Text Editing & Selection State (US + Ukrainian Layout Independent)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SearchBoxState {
    pub text: String,
    pub cursor: usize,
    pub sel_anchor: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEditEffect {
    Unchanged,
    SelectionOrCursorChanged,
    TextChanged,
}

impl SearchBoxState {
    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn has_selection(&self) -> bool {
        self.sel_anchor.is_some_and(|a| a != self.cursor)
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.sel_anchor?;
        if a == self.cursor {
            None
        } else if a < self.cursor {
            Some((a, self.cursor))
        } else {
            Some((self.cursor, a))
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection_range()?;
        Some(self.text.chars().skip(a).take(b - a).collect())
    }

    pub fn select_all(&mut self) -> bool {
        let n = self.char_len();
        if n == 0 {
            return false;
        }
        let changed = self.sel_anchor != Some(0) || self.cursor != n;
        self.sel_anchor = Some(0);
        self.cursor = n;
        changed
    }

    pub fn clear(&mut self) -> bool {
        if self.text.is_empty() && self.cursor == 0 && self.sel_anchor.is_none() {
            return false;
        }
        self.text.clear();
        self.cursor = 0;
        self.sel_anchor = None;
        true
    }

    pub fn set_text(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.text = s;
        self.sel_anchor = None;
    }

    pub fn collapse_to_end(&mut self) -> bool {
        let n = self.char_len();
        let changed = self.sel_anchor.is_some() || self.cursor != n;
        self.sel_anchor = None;
        self.cursor = n;
        changed
    }

    fn replace_range(&mut self, a: usize, b: usize, ins: &str) {
        let chars: Vec<char> = self.text.chars().collect();
        let a = a.min(chars.len());
        let b = b.min(chars.len()).max(a);
        let mut out = String::with_capacity(self.text.len() + ins.len());
        for &c in &chars[..a] {
            out.push(c);
        }
        out.push_str(ins);
        for &c in &chars[b..] {
            out.push(c);
        }
        self.text = out;
        self.cursor = a + ins.chars().count();
        self.sel_anchor = None;
    }

    pub fn replace_selection_or_insert(&mut self, ins: &str) {
        let (a, b) = self.selection_range().unwrap_or((self.cursor, self.cursor));
        self.replace_range(a, b, ins);
    }

    fn word_jump(&self, mut pos: usize, dir: isize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        if dir < 0 {
            while pos > 0 && !chars[pos - 1].is_alphanumeric() {
                pos -= 1;
            }
            while pos > 0 && chars[pos - 1].is_alphanumeric() {
                pos -= 1;
            }
        } else {
            while pos < n && !chars[pos].is_alphanumeric() {
                pos += 1;
            }
            while pos < n && chars[pos].is_alphanumeric() {
                pos += 1;
            }
        }
        pos
    }

    pub fn backspace(&mut self, ctrl: bool) -> bool {
        if let Some((a, b)) = self.selection_range() {
            self.replace_range(a, b, "");
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = if ctrl {
            self.word_jump(self.cursor, -1)
        } else {
            self.cursor - 1
        };
        self.replace_range(start, self.cursor, "");
        true
    }

    pub fn delete(&mut self, ctrl: bool) -> bool {
        if let Some((a, b)) = self.selection_range() {
            self.replace_range(a, b, "");
            return true;
        }
        let n = self.char_len();
        if self.cursor >= n {
            return false;
        }
        let end = if ctrl {
            self.word_jump(self.cursor, 1)
        } else {
            self.cursor + 1
        };
        self.replace_range(self.cursor, end, "");
        true
    }

    pub fn move_cursor(&mut self, target: usize, extend_sel: bool) -> bool {
        let t = target.min(self.char_len());
        let old_c = self.cursor;
        let old_a = self.sel_anchor;
        if extend_sel {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor);
            }
        } else {
            self.sel_anchor = None;
        }
        self.cursor = t;
        self.cursor != old_c || self.sel_anchor != old_a
    }

    pub fn move_left(&mut self, ctrl: bool, shift: bool) -> bool {
        if !shift {
            if let Some((a, _)) = self.selection_range() {
                return self.move_cursor(a, false);
            }
        }
        let target = if ctrl {
            self.word_jump(self.cursor, -1)
        } else {
            self.cursor.saturating_sub(1)
        };
        self.move_cursor(target, shift)
    }

    pub fn move_right(&mut self, ctrl: bool, shift: bool) -> bool {
        if !shift {
            if let Some((_, b)) = self.selection_range() {
                return self.move_cursor(b, false);
            }
        }
        let target = if ctrl {
            self.word_jump(self.cursor, 1)
        } else {
            self.cursor + 1
        };
        self.move_cursor(target, shift)
    }

    pub fn copy_text(&self) -> Option<String> {
        self.selected_text()
    }

    pub fn cut_text(&mut self) -> Option<String> {
        let (a, b) = self.selection_range()?;
        let txt: String = self.text.chars().skip(a).take(b - a).collect();
        self.replace_range(a, b, "");
        Some(txt)
    }

    /// Return the `(start, end)` character bounds of the word/token under char index `idx`
    /// (for native double-click word selection, supporting Latin & Ukrainian Cyrillic).
    pub fn word_bounds_at(&self, idx: usize) -> (usize, usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        if n == 0 {
            return (0, 0);
        }
        let classify = |c: char| -> u8 {
            if c.is_alphanumeric() || c == '_' {
                0
            } else if c.is_whitespace() {
                1
            } else {
                2
            }
        };
        let mut p = idx.min(n - 1);
        if idx == n || (classify(chars[p]) == 1 && idx > 0 && classify(chars[idx - 1]) == 0) {
            p = idx.saturating_sub(1).min(n - 1);
        }
        let cls = classify(chars[p]);
        let mut a = p;
        while a > 0 && classify(chars[a - 1]) == cls {
            a -= 1;
        }
        let mut b = p + 1;
        while b < n && classify(chars[b]) == cls {
            b += 1;
        }
        (a, b)
    }

    pub fn select_word_at(&mut self, idx: usize) -> bool {
        let (a, b) = self.word_bounds_at(idx);
        if a == b {
            return self.move_cursor(a, false);
        }
        let changed = self.sel_anchor != Some(a) || self.cursor != b;
        self.sel_anchor = Some(a);
        self.cursor = b;
        changed
    }

    pub fn select_word_range(&mut self, base_a: usize, base_b: usize, idx: usize) -> bool {
        let (wa, wb) = self.word_bounds_at(idx);
        let (new_anchor, new_cursor) = if wa < base_a {
            (base_b, wa)
        } else {
            (base_a, wb.max(base_b))
        };
        let changed = self.sel_anchor != Some(new_anchor) || self.cursor != new_cursor;
        self.sel_anchor = Some(new_anchor);
        self.cursor = new_cursor;
        changed
    }
}

/// Sanitize clipboard text for single-line search input paste.
pub fn sanitize_paste_text(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for ch in raw.chars() {
        if out.chars().count() >= 128 {
            break;
        }
        if matches!(ch, '\n' | '\r' | '\t') {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            prev_space = ch == ' ';
        }
    }
    out.trim_end().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchDragMode {
    Char,
    Word { base_a: usize, base_b: usize },
    All,
}

#[derive(Debug, Default)]
struct SearchMouseState {
    dragging: bool,
    drag_mode: Option<SearchDragMode>,
    last_click_time: Option<Instant>,
    last_click_pos: (i32, i32),
    click_count: u8,
}

impl SearchMouseState {
    fn reset(&mut self) {
        self.dragging = false;
        self.drag_mode = None;
        self.last_click_time = None;
        self.click_count = 0;
    }
}

impl SearchBoxState {

    /// Pure physical-keysym editing helper (works identically for US Latin & Ukrainian XKB layouts
    /// because `g0` is always the physical Group-0 keysym!).
    pub fn apply_key(
        &mut self,
        g0: u32,
        decoded_char: Option<char>,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> SearchEditEffect {
        if g0 == XK_BACKSPACE {
            return if self.backspace(ctrl) {
                SearchEditEffect::TextChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if g0 == XK_DELETE {
            return if self.delete(ctrl) {
                SearchEditEffect::TextChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if g0 == XK_HOME {
            return if self.move_cursor(0, shift) {
                SearchEditEffect::SelectionOrCursorChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if g0 == XK_END {
            let n = self.char_len();
            return if self.move_cursor(n, shift) {
                SearchEditEffect::SelectionOrCursorChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if g0 == XK_LEFT {
            return if self.move_left(ctrl, shift) {
                SearchEditEffect::SelectionOrCursorChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if g0 == XK_RIGHT {
            return if self.move_right(ctrl, shift) {
                SearchEditEffect::SelectionOrCursorChanged
            } else {
                SearchEditEffect::Unchanged
            };
        }
        if ctrl && !alt {
            match g0 {
                0x61 | 0x41 => {
                    // Ctrl+A (Select All)
                    return if self.select_all() {
                        SearchEditEffect::SelectionOrCursorChanged
                    } else {
                        SearchEditEffect::Unchanged
                    };
                }
                0x75 | 0x55 => {
                    // Ctrl+U (Clear line)
                    return if self.clear() {
                        SearchEditEffect::TextChanged
                    } else {
                        SearchEditEffect::Unchanged
                    };
                }
                _ => return SearchEditEffect::Unchanged,
            }
        }
        if !ctrl && !alt {
            if let Some(ch) = decoded_char {
                if !ch.is_control() {
                    let mut buf = [0u8; 4];
                    self.replace_selection_or_insert(ch.encode_utf8(&mut buf));
                    return SearchEditEffect::TextChanged;
                }
            }
        }
        SearchEditEffect::Unchanged
    }
}

// ---------------------------------------------------------------------------
// Pointer Mouse-Up Activation & Drag-to-Reorder State Machine
// ---------------------------------------------------------------------------

/// Minimum Manhattan pointer travel (in physical pixels) before a press becomes a drag.
fn drag_threshold_px(scale: f32) -> i32 {
    (6.0 * scale).round().max(5.0) as i32
}

fn same_hit_action(a: &HitAction, b: &HitAction) -> bool {
    match (a, b) {
        (HitAction::LaunchApp(x), HitAction::LaunchApp(y)) => x == y,
        (HitAction::LaunchSearch(x), HitAction::LaunchSearch(y)) => {
            x.kind == y.kind && x.path_or_id == y.path_or_id && x.title == y.title
        }
        (HitAction::ToggleAllPrograms, HitAction::ToggleAllPrograms) => true,
        (HitAction::ToggleCategory(x), HitAction::ToggleCategory(y)) => x == y,
        (HitAction::OpenLink(x), HitAction::OpenLink(y)) => x == y,
        (HitAction::OpenFolder(x), HitAction::OpenFolder(y)) => x == y,
        (HitAction::CloseFolder, HitAction::CloseFolder) => true,
        (HitAction::UngroupFolder(x), HitAction::UngroupFolder(y)) => x == y,
        (HitAction::FocusFolderRename, HitAction::FocusFolderRename) => true,
        (HitAction::RightItem(x), HitAction::RightItem(y)) => x == y,
        (HitAction::ControlPanelMenu, HitAction::ControlPanelMenu) => true,
        (HitAction::PowerMain, HitAction::PowerMain) => true,
        (HitAction::PowerMenu, HitAction::PowerMenu) => true,
        (HitAction::FocusSearch, HitAction::FocusSearch) => true,
        (HitAction::AccountButton, HitAction::AccountButton) => true,
        (HitAction::Scrollbar, HitAction::Scrollbar) => true,
        _ => false,
    }
}

/// Topmost hit box containing the window-local point `(mx, my)`.
fn topmost_hit_at(hit_boxes: &[HitBox], mx: i32, my: i32) -> Option<usize> {
    hit_boxes.iter().rposition(|b| b.contains(mx, my))
}

/// Index of the first hit box whose action matches `action`.
fn find_hit_by_action(hit_boxes: &[HitBox], action: &HitAction) -> Option<usize> {
    hit_boxes
        .iter()
        .position(|b| same_hit_action(&b.action, action))
}

/// Hit boxes are rebuilt on every paint, so an index kept from the previous layout can point
/// at a different row after a page switch, scroll or expand. Returns the corrected hover index
/// when the stored one no longer sits under the pointer (`None` = nothing to change).
fn reconcile_hover_idx(
    hit_boxes: &[HitBox],
    hover_idx: Option<usize>,
    pointer: Option<(i32, i32)>,
    win_wh: (i32, i32),
) -> Option<Option<usize>> {
    let idx = hover_idx?;
    let (mx, my) = pointer?;
    if mx < 0 || my < 0 || mx >= win_wh.0 || my >= win_wh.1 {
        return None;
    }
    if hit_boxes.get(idx).is_some_and(|b| b.contains(mx, my)) {
        return None;
    }
    Some(topmost_hit_at(hit_boxes, mx, my))
}

/// Classic layout: number of leading hit boxes that form the (scrollable) left list.
/// The renderer pushes the list rows first, then the scrollbar and the All Programs / Back row.
fn classic_list_row_count(hit_boxes: &[HitBox]) -> usize {
    hit_boxes
        .iter()
        .position(|b| matches!(b.action, HitAction::Scrollbar | HitAction::ToggleAllPrograms))
        .unwrap_or(hit_boxes.len())
}

/// Classic layout keyboard navigation never lands on boxes that draw no selection
/// (the scrollbar track and the search box itself) and excludes `PowerMain` so pressing
/// `Up` twice + `Enter` can never accidentally shut down the PC.
fn classic_nav_candidates(hit_boxes: &[HitBox]) -> Vec<usize> {
    hit_boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            !matches!(
                b.action,
                HitAction::Scrollbar | HitAction::FocusSearch | HitAction::PowerMain
            )
        })
        .map(|(i, _)| i)
        .collect()
}

/// Modern layout keyboard navigation candidates: skips non-content chrome (`FocusSearch`,
/// `Scrollbar`, header `Back` / `All apps` buttons, folder scrims, and footer bar).
fn modern_nav_candidates(hit_boxes: &[HitBox], page: PageMode, open_folder: bool) -> Vec<usize> {
    hit_boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            if matches!(
                b.action,
                HitAction::Scrollbar
                    | HitAction::FocusSearch
                    | HitAction::ToggleAllPrograms
            ) {
                return false;
            }
            if open_folder
                && matches!(
                    b.action,
                    HitAction::CloseFolder | HitAction::FocusFolderRename | HitAction::UngroupFolder(_)
                )
            {
                return false;
            }
            if !open_folder
                && matches!(
                    page,
                    PageMode::Home | PageMode::AllPrograms | PageMode::Search
                )
                && matches!(
                    b.action,
                    HitAction::AccountButton | HitAction::RightItem(_) | HitAction::PowerMenu
                )
            {
                return false;
            }
            true
        })
        .map(|(i, _)| i)
        .collect()
}

/// Whether right-clicking `action` in the main Start Menu opens a context menu.
fn has_context_menu(action: &HitAction) -> bool {
    match action {
        HitAction::LaunchApp(_)
        | HitAction::LaunchSearch(_)
        | HitAction::OpenFolder(_)
        | HitAction::AccountButton
        | HitAction::FocusSearch => true,
        HitAction::RightItem(lbl) => lbl == "This PC" || lbl == "My PC",
        _ => false,
    }
}

/// Window within which a 2nd click confirms a destructive power action (`shutdown`/`restart`/`logoff`).
const POWER_CONFIRM_TIMEOUT: Duration = Duration::from_secs(4);

fn is_destructive_power_key(key: &str) -> bool {
    matches!(key, "shutdown" | "restart" | "logoff")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerConfirmOutcome {
    /// First click on a destructive power key: armed, awaiting 2nd click to confirm.
    Armed,
    /// Non-destructive key (`lock`/`sleep`/`switch`) OR 2nd click on same key within timeout.
    Confirmed,
}

#[derive(Debug, Default, Clone)]
struct PowerConfirmGuard {
    armed: Option<(String, Instant)>,
}

impl PowerConfirmGuard {
    fn check_and_advance(&mut self, key: &str, now: Instant) -> PowerConfirmOutcome {
        if !is_destructive_power_key(key) {
            self.armed = None;
            return PowerConfirmOutcome::Confirmed;
        }
        if let Some((ref armed_key, at)) = self.armed {
            if armed_key == key && now.saturating_duration_since(at) <= POWER_CONFIRM_TIMEOUT {
                self.armed = None;
                return PowerConfirmOutcome::Confirmed;
            }
        }
        self.armed = Some((key.to_string(), now));
        PowerConfirmOutcome::Armed
    }

    fn armed_key(&self, now: Instant) -> Option<&str> {
        let (ref k, at) = self.armed.as_ref()?;
        if now.saturating_duration_since(*at) <= POWER_CONFIRM_TIMEOUT {
            Some(k.as_str())
        } else {
            None
        }
    }

    fn remaining_ms(&self, now: Instant) -> Option<u64> {
        let (_, at) = self.armed.as_ref()?;
        let elapsed = now.saturating_duration_since(*at);
        if elapsed >= POWER_CONFIRM_TIMEOUT {
            Some(0)
        } else {
            Some((POWER_CONFIRM_TIMEOUT - elapsed).as_millis().max(1) as u64)
        }
    }

    fn expire_if_due(&mut self, now: Instant) -> bool {
        if let Some((_, at)) = self.armed {
            if now.saturating_duration_since(at) > POWER_CONFIRM_TIMEOUT {
                self.armed = None;
                return true;
            }
        }
        false
    }

    fn clear(&mut self) -> bool {
        self.armed.take().is_some()
    }
}

/// Next keyboard target among `candidates` (sorted ascending) from `cur`, clamped at the ends.
fn classic_nav_step(candidates: &[usize], cur: Option<usize>, down: bool) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    match cur {
        None => Some(if down {
            candidates[0]
        } else {
            *candidates.last().unwrap()
        }),
        Some(c) => {
            if down {
                Some(
                    candidates
                        .iter()
                        .copied()
                        .find(|&i| i > c)
                        .unwrap_or(*candidates.last().unwrap()),
                )
            } else {
                Some(
                    candidates
                        .iter()
                        .rev()
                        .copied()
                        .find(|&i| i < c)
                        .unwrap_or(candidates[0]),
                )
            }
        }
    }
}

/// Modern pinned grid drop target: `(group_target, insert_before)` for a drag of tile
/// `src_idx` released at `(mx, my)`. Points in the gutter between two tiles of the same row
/// resolve to an insertion next to the nearest tile instead of being a dead zone.
fn grid_drop_target(
    hit_boxes: &[HitBox],
    src_idx: usize,
    src_is_app: bool,
    scale: f32,
    mx: i32,
    my: i32,
) -> (Option<usize>, Option<usize>) {
    for hb in hit_boxes {
        let Some(tidx) = hb.tile_idx else {
            continue;
        };
        if !hb.contains(mx, my) {
            continue;
        }
        if tidx == src_idx {
            return (None, None);
        }
        let margin = ((hb.w as f32) * 0.20).round().max(8.0) as i32;
        if src_is_app && mx >= hb.x + margin && mx <= hb.x + hb.w - margin {
            return (Some(tidx), None);
        }
        let before = mx < hb.x + hb.w / 2;
        return (None, Some(if before { tidx } else { tidx + 1 }));
    }
    // Gutter: nearest tile in the same row within the gap tolerance.
    let tol = (24.0 * scale).round() as i32;
    let mut best: Option<(i32, &HitBox, usize)> = None;
    for hb in hit_boxes {
        let Some(tidx) = hb.tile_idx else {
            continue;
        };
        if my < hb.y || my >= hb.y + hb.h {
            continue;
        }
        let dist = if mx < hb.x {
            hb.x - mx
        } else if mx >= hb.x + hb.w {
            mx - (hb.x + hb.w - 1)
        } else {
            0
        };
        if dist <= tol && best.map(|(d, _, _)| dist < d).unwrap_or(true) {
            best = Some((dist, hb, tidx));
        }
    }
    match best {
        Some((_, hb, tidx)) => {
            let before = mx < hb.x + hb.w / 2;
            let ins = if before { tidx } else { tidx + 1 };
            if ins == src_idx || ins == src_idx + 1 {
                // Dropping right beside itself is a no-op.
                (None, None)
            } else {
                (None, Some(ins))
            }
        }
        None => (None, None),
    }
}

#[derive(Debug, Clone)]
struct PressedHit {
    hit_idx: usize,
    action: HitAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ListDragTarget {
    HomeApp { app_id: String, is_pinned: bool },
    AllCategory { category: String },
}

#[derive(Debug, Clone)]
struct ListDragState {
    target: ListDragTarget,
    press_hit_idx: usize,
    press_action: HitAction,
    press_x: i32,
    press_y: i32,
    dragging: bool,
    insert_before: Option<usize>,
}

#[derive(Debug, Clone)]
enum PointerReleaseOutcome {
    None,
    Cancelled,
    Activate(HitAction),
    ReorderPinned { app_id: String, insert_before: usize },
    ReorderCategory { category: String, insert_before: usize },
}

#[derive(Debug, Default)]
struct PointerInteraction {
    pressed_hit: Option<PressedHit>,
    list_drag: Option<ListDragState>,
}

impl PointerInteraction {
    fn is_active(&self) -> bool {
        self.pressed_hit.is_some() || self.list_drag.is_some()
    }

    fn is_dragging(&self) -> bool {
        self.list_drag.as_ref().map(|d| d.dragging).unwrap_or(false)
    }

    fn pressed_idx(&self) -> Option<usize> {
        if let Some(ref d) = self.list_drag {
            if !d.dragging {
                return Some(d.press_hit_idx);
            }
            return None;
        }
        self.pressed_hit.as_ref().map(|p| p.hit_idx)
    }

    fn classic_drag_visual(&self) -> ClassicDragVisual {
        let Some(ref d) = self.list_drag else {
            return ClassicDragVisual::default();
        };
        if !d.dragging {
            return ClassicDragVisual::default();
        }
        match &d.target {
            ListDragTarget::HomeApp { app_id, .. } => ClassicDragVisual {
                dragging_app_id: Some(app_id.clone()),
                dragging_category: None,
                pin_insert_before: d.insert_before,
                cat_insert_before: None,
            },
            ListDragTarget::AllCategory { category } => ClassicDragVisual {
                dragging_app_id: None,
                dragging_category: Some(category.clone()),
                pin_insert_before: None,
                cat_insert_before: d.insert_before,
            },
        }
    }

    fn press(
        &mut self,
        layout: MenuLayout,
        page: PageMode,
        hit_boxes: &[HitBox],
        idx: usize,
        mx: i32,
        my: i32,
    ) {
        self.pressed_hit = None;
        self.list_drag = None;
        let Some(hb) = hit_boxes.get(idx) else {
            return;
        };
        if layout == MenuLayout::Classic {
            if page == PageMode::Home {
                if let (Some(row_kind @ ListRowKind::PinnedApp(_)), HitAction::LaunchApp(app_id)) =
                    (hb.list_row, &hb.action)
                {
                    self.list_drag = Some(ListDragState {
                        target: ListDragTarget::HomeApp {
                            app_id: app_id.clone(),
                            is_pinned: matches!(row_kind, ListRowKind::PinnedApp(_)),
                        },
                        press_hit_idx: idx,
                        press_action: hb.action.clone(),
                        press_x: mx,
                        press_y: my,
                        dragging: false,
                        insert_before: None,
                    });
                    return;
                }
            } else if page == PageMode::AllPrograms {
                if let (Some(ListRowKind::AllCategory(_)), HitAction::ToggleCategory(cat)) =
                    (hb.list_row, &hb.action)
                {
                    self.list_drag = Some(ListDragState {
                        target: ListDragTarget::AllCategory {
                            category: cat.clone(),
                        },
                        press_hit_idx: idx,
                        press_action: hb.action.clone(),
                        press_x: mx,
                        press_y: my,
                        dragging: false,
                        insert_before: None,
                    });
                    return;
                }
            }
        }
        self.pressed_hit = Some(PressedHit {
            hit_idx: idx,
            action: hb.action.clone(),
        });
    }

    fn motion(
        &mut self,
        hit_boxes: &[HitBox],
        win_rect: [i32; 4],
        scale: f32,
        mx: i32,
        my: i32,
    ) -> (bool, bool, Option<usize>) {
        let in_main = mx >= 0 && my >= 0 && mx < win_rect[2] && my < win_rect[3];
        let cur_hover = if in_main {
            hit_boxes
                .iter()
                .enumerate()
                .rev()
                .find(|(_, b)| b.contains(mx, my))
                .map(|(i, _)| i)
        } else {
            None
        };

        if let Some(ref mut drag) = self.list_drag {
            let dist = (mx - drag.press_x).abs() + (my - drag.press_y).abs();
            let mut entered = false;
            if !drag.dragging && dist >= drag_threshold_px(scale) {
                drag.dragging = true;
                entered = true;
            }
            if drag.dragging {
                let slot =
                    evaluate_list_drag_slot(&drag.target, hit_boxes, win_rect, scale, mx, my);
                let changed = entered || drag.insert_before != slot;
                drag.insert_before = slot;
                return (changed, entered, None);
            }
            // While the button is held, only the pressed row may light up.
            let press_idx = drag.press_hit_idx;
            return (false, false, cur_hover.filter(|&i| i == press_idx));
        }
        if let Some(ref pressed) = self.pressed_hit {
            return (false, false, cur_hover.filter(|&i| i == pressed.hit_idx));
        }
        (false, false, cur_hover)
    }

    fn release(
        &mut self,
        hit_boxes: &[HitBox],
        win_rect: [i32; 4],
        scale: f32,
        mx: i32,
        my: i32,
    ) -> PointerReleaseOutcome {
        let in_main = mx >= 0 && my >= 0 && mx < win_rect[2] && my < win_rect[3];
        if let Some(drag) = self.list_drag.take() {
            let moved_past_threshold =
                (mx - drag.press_x).abs() + (my - drag.press_y).abs() >= drag_threshold_px(scale);
            if drag.dragging || moved_past_threshold {
                let slot =
                    evaluate_list_drag_slot(&drag.target, hit_boxes, win_rect, scale, mx, my);
                return match (drag.target, slot) {
                    (ListDragTarget::HomeApp { app_id, .. }, Some(insert_before)) => {
                        PointerReleaseOutcome::ReorderPinned {
                            app_id,
                            insert_before,
                        }
                    }
                    (ListDragTarget::AllCategory { category }, Some(insert_before)) => {
                        PointerReleaseOutcome::ReorderCategory {
                            category,
                            insert_before,
                        }
                    }
                    (_, None) => PointerReleaseOutcome::Cancelled,
                };
            }
            if in_main {
                if let Some((idx, hb)) = hit_boxes
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, b)| b.contains(mx, my))
                {
                    if idx == drag.press_hit_idx && same_hit_action(&hb.action, &drag.press_action)
                    {
                        return PointerReleaseOutcome::Activate(hb.action.clone());
                    }
                }
            }
            return PointerReleaseOutcome::Cancelled;
        }
        if let Some(pressed) = self.pressed_hit.take() {
            if in_main {
                if let Some((idx, hb)) = hit_boxes
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, b)| b.contains(mx, my))
                {
                    if idx == pressed.hit_idx && same_hit_action(&hb.action, &pressed.action) {
                        return PointerReleaseOutcome::Activate(hb.action.clone());
                    }
                }
            }
            return PointerReleaseOutcome::Cancelled;
        }
        PointerReleaseOutcome::None
    }

    fn cancel(&mut self) -> bool {
        let had = self.is_active();
        self.pressed_hit = None;
        self.list_drag = None;
        had
    }
}

fn evaluate_list_drag_slot(
    target: &ListDragTarget,
    hit_boxes: &[HitBox],
    win_rect: [i32; 4],
    scale: f32,
    mx: i32,
    my: i32,
) -> Option<usize> {
    let margin_x = (30.0 * scale).round() as i32;
    let margin_y = (16.0 * scale).round() as i32;
    let list_bottom = hit_boxes
        .iter()
        .find(|hb| matches!(hb.action, HitAction::ToggleAllPrograms))
        .map(|hb| hb.y)
        .unwrap_or(win_rect[3]);

    match target {
        ListDragTarget::HomeApp { .. } => {
            let mut pin_rows: Vec<(usize, &HitBox)> = hit_boxes
                .iter()
                .filter_map(|hb| match hb.list_row {
                    Some(ListRowKind::PinnedApp(i)) => Some((i, hb)),
                    _ => None,
                })
                .collect();
            pin_rows.sort_by_key(|(i, _)| *i);

            let pane_hb = pin_rows
                .first()
                .map(|(_, hb)| *hb)
                .or_else(|| {
                    hit_boxes
                        .iter()
                        .find(|hb| matches!(hb.action, HitAction::ToggleAllPrograms))
                })?;

            if mx < pane_hb.x - margin_x || mx > pane_hb.x + pane_hb.w + margin_x {
                return None;
            }

            if pin_rows.is_empty() {
                if my >= pane_hb.y - margin_y && my < list_bottom {
                    return Some(0);
                }
                return None;
            }

            let first = pin_rows.first().unwrap().1;
            let last = pin_rows.last().unwrap().1;
            let row_h = last.h.max(1);

            if my < first.y - margin_y {
                return None;
            }
            let max_y = (last.y + last.h + row_h / 2).min(list_bottom);
            if my > max_y {
                return None;
            }

            let mut slot = 0usize;
            for (_, hb) in &pin_rows {
                if my > hb.y + hb.h / 2 {
                    slot += 1;
                }
            }
            Some(slot)
        }
        ListDragTarget::AllCategory { .. } => {
            let mut cat_rows: Vec<(usize, &HitBox)> = hit_boxes
                .iter()
                .filter_map(|hb| match hb.list_row {
                    Some(ListRowKind::AllCategory(i)) => Some((i, hb)),
                    _ => None,
                })
                .collect();
            cat_rows.sort_by_key(|(i, _)| *i);
            let first = cat_rows.first()?.1;
            let last = cat_rows.last()?.1;

            if mx < first.x - margin_x || mx > first.x + first.w + margin_x {
                return None;
            }
            if my < first.y - margin_y || my > (last.y + last.h + last.h / 2).min(list_bottom) {
                return None;
            }

            let mut slot = cat_rows[0].0;
            for (abs_i, hb) in &cat_rows {
                if my > hb.y + hb.h / 2 {
                    slot = abs_i + 1;
                }
            }
            Some(slot)
        }
    }
}

/// Reorder `current_pinned` by moving (or inserting at the end) `dragged_id`
/// to `insert_before` within `visible_pinned_ids`, preserving any non-visible pins in order.
fn reorder_pinned_list(
    current_pinned: &[String],
    visible_pinned_ids: &[String],
    dragged_id: &str,
    mut insert_before: usize,
) -> Vec<String> {
    let mut visible: Vec<String> = visible_pinned_ids.to_vec();
    if let Some(old) = visible.iter().position(|id| id == dragged_id) {
        visible.remove(old);
        if insert_before > old {
            insert_before -= 1;
        }
    }
    let pos = insert_before.min(visible.len());
    visible.insert(pos, dragged_id.to_string());
    for p in current_pinned {
        if !visible.iter().any(|v| v == p) {
            visible.push(p.clone());
        }
    }
    visible
}

fn move_pinned_by_delta(
    current_pinned: &[String],
    visible_pinned_ids: &[String],
    app_id: &str,
    delta: isize,
) -> Vec<String> {
    let Some(old) = visible_pinned_ids.iter().position(|id| id == app_id) else {
        return current_pinned.to_vec();
    };
    let target = (old as isize + delta).clamp(0, visible_pinned_ids.len().saturating_sub(1) as isize) as usize;
    if target == old {
        return current_pinned.to_vec();
    }
    let insert_before = if delta > 0 { target + 1 } else { target };
    reorder_pinned_list(current_pinned, visible_pinned_ids, app_id, insert_before)
}

fn reorder_all_categories(
    ordered_cats: &[String],
    dragged_cat: &str,
    mut insert_before: usize,
) -> Vec<String> {
    let mut cats: Vec<String> = ordered_cats.to_vec();
    let Some(old) = cats.iter().position(|c| c == dragged_cat) else {
        return cats.into_iter().map(|c| format!("folder:/{c}")).collect();
    };
    cats.remove(old);
    if insert_before > old {
        insert_before -= 1;
    }
    let pos = insert_before.min(cats.len());
    cats.insert(pos, dragged_cat.to_string());
    cats.into_iter().map(|c| format!("folder:/{c}")).collect()
}

// ---------------------------------------------------------------------------
// Drag State for Modern Pinned Grid Reorder / Folder Grouping
// ---------------------------------------------------------------------------

struct GridDragState {
    press_tile: usize,
    press_hit_idx: usize,
    press_x: i32,
    press_y: i32,
    dragging: bool,
    group_target: Option<usize>,
    insert_before: Option<usize>,
}

// ---------------------------------------------------------------------------
// Start Menu Daemon
// ---------------------------------------------------------------------------

const GLASS_LIVE_REFRESH_INTERVAL: Duration = Duration::from_millis(33);

#[derive(Debug, Clone)]
struct LiveGlassCoalescer {
    cfg: glass::GlassConfig,
    backdrop_dirty: bool,
    config_dirty: bool,
    last_refresh: Option<Instant>,
}

impl LiveGlassCoalescer {
    fn new(cfg: glass::GlassConfig) -> Self {
        Self {
            cfg,
            backdrop_dirty: false,
            config_dirty: false,
            last_refresh: None,
        }
    }

    fn sync_config(&mut self, cfg: glass::GlassConfig) {
        self.cfg = cfg;
        self.config_dirty = false;
    }

    fn mark_refreshed_now(&mut self, now: Instant) {
        self.backdrop_dirty = false;
        self.last_refresh = Some(now);
    }

    fn reset_on_hide(&mut self) {
        self.backdrop_dirty = false;
        self.config_dirty = false;
        self.last_refresh = None;
    }

    /// Coalesce `_THANKSOS_GLASS_BACKDROP_GEN` / `_THANKSOS_WALLPAPER_BLUR_SEQ` with 0 I/O and 0 paints.
    fn on_property_notify(&mut self, is_glass_gen: bool, is_blur_seq: bool) {
        if is_glass_gen {
            self.config_dirty = true;
            self.backdrop_dirty = true;
        } else if is_blur_seq {
            self.backdrop_dirty = true;
        }
    }

    fn poll_timeout_ms(&self, visible: bool, active: bool, now: Instant) -> Option<libc::c_int> {
        if !visible || !active || !self.backdrop_dirty {
            return None;
        }
        let rem = match self.last_refresh {
            None => Duration::ZERO,
            Some(last) => GLASS_LIVE_REFRESH_INTERVAL.saturating_sub(now.saturating_duration_since(last)),
        };
        Some(rem.as_millis().clamp(1, 33) as libc::c_int)
    }

    fn take_due_refresh(
        &mut self,
        visible: bool,
        active: bool,
        fullscreen_active: bool,
        now: Instant,
    ) -> bool {
        if !visible || !active || !self.backdrop_dirty {
            return false;
        }
        if self.config_dirty {
            self.cfg = glass::current_config();
            self.config_dirty = false;
        }
        if !glass::should_refresh_glass(self.cfg.glass_enabled, fullscreen_active) {
            self.backdrop_dirty = false;
            return false;
        }
        if let Some(last) = self.last_refresh {
            if now.saturating_duration_since(last) < GLASS_LIVE_REFRESH_INTERVAL {
                return false;
            }
        }
        self.backdrop_dirty = false;
        self.last_refresh = Some(now);
        true
    }
}

struct StartMenuDaemon {
    conn: RustConnection,
    screen_num: usize,
    root_win: Window,
    depth: u8,
    base_scale: f32,
    scale: f32,
    atom_glass_gen: u32,
    atom_blur_seq: u32,
    atom_fs_active: u32,
    fullscreen_active: bool,
    table: KeyTable,
    raw_cfg: Map<String, Value>,
    cfg: MenuSettings,
    theme_mode: ThemeMode,
    ui_style: UiStyle,
    ui_style_override: Option<UiStyle>,
    accent: Rgb,
    theme_tokens: Option<ModernTokens>,
    smoothing: FontSmoothing,
    text_engine: Option<TextEngine>,
    phys_keys: PhysicalKeys,
    kb_map: KeyboardLayoutMap,
    /// XKB first event code once `XkbUseExtension` succeeded (layout group in key states).
    xkb_event: Option<u8>,
    cursors: Option<CursorManager>,
    clipboard: Option<ClipboardManager>,
    xdnd: Option<XdndTarget>,
    xdnd_hovering: bool,
    apps: Vec<DesktopApp>,
    pins: HashMap<String, DesktopApp>,
    control_panel_items: Vec<ControlPanelEntry>,
    usage: HashMap<String, u64>,
    icons: IconCache,
    icon_theme_sig: u64,
    watcher: Option<InotifyDirSet>,
    locale_watcher: Option<FileWatcher>,
    catalog_reloads: u64,
    /// The X server connection failed (EOF, I/O error, POLLHUP/POLLERR): the daemon must exit.
    x_conn_lost: bool,
    visible: bool,
    standalone: bool,
    layout_override: Option<MenuLayout>,
    opened_at: Option<Instant>,
    drag_no_grab: bool,
    page: PageMode,
    search_box: SearchBoxState,
    search_mouse: SearchMouseState,
    search_metrics: SearchTextMetrics,
    search_hits: Vec<SearchHit>,
    expanded_category: Option<String>,
    open_folder_id: Option<String>,
    renaming_folder: bool,
    folder_rename_buf: String,
    scroll_offset: usize,
    scrollbar: Option<VScrollbar>,
    dragging_scrollbar: Option<i32>,
    selected_idx: Option<usize>,
    hover_idx: Option<usize>,
    /// Last known pointer position in window-local coordinates (None = outside / unknown).
    last_pointer: Option<(i32, i32)>,
    /// Keyboard selection to re-find by action after the next re-layout (scrolling).
    selection_anchor: Option<HitAction>,
    /// Keyboard selection that was scrolled out of view (Enter still activates it).
    offscreen_selection: Option<HitAction>,
    hover: HoverController,
    open_flyout: Option<OpenFlyout>,
    flyout_win: Option<Window>,
    flyout_gc: Option<u32>,
    flyout_surface: ShmSurface,
    hit_boxes: Vec<HitBox>,
    modern_tiles: Vec<ModernTileEntry>,
    modern_apps: Vec<DesktopApp>,
    grid_drag: Option<GridDragState>,
    pointer: PointerInteraction,
    win: Option<Window>,
    prev_focus: Option<Window>,
    gc: Option<u32>,
    win_rect: [i32; 4],
    surface: ShmSurface,
    card_surface: Option<ShmSurface>,
    glass_cache: PopupGlassCache,
    blur_reader: WallpaperBlurReader,
    glass_coalescer: LiveGlassCoalescer,
    last_open_ms: f64,
    last_action: String,
    power_confirm: PowerConfirmGuard,
    search_gen: u64,
    search_worker: Option<AsyncSearchWorker>,
    catalog_refresh: Option<CatalogRefresh>,
    sleep_lock: Option<SleepLockWatcher>,
}

impl StartMenuDaemon {
    fn new(table: KeyTable, standalone: bool) -> Result<Self, String> {
        shm_surface::configure_glibc_allocator();
        let (conn, screen_num) = RustConnection::connect(None).map_err(|e| format!("X11: {e}"))?;
        let screen = &conn.setup().roots[screen_num];
        let root_win = screen.root;
        let depth = screen.root_depth;
        let base_scale = detect_scale_strict(Some(&conn), screen_num);
        let scale = base_scale;
        let _ = conn.change_window_attributes(
            root_win,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        );
        let intern_atom = |name: &[u8]| -> u32 {
            conn.intern_atom(false, name)
                .ok()
                .and_then(|c| c.reply().ok())
                .map_or(0, |r| r.atom)
        };
        let atom_glass_gen = intern_atom(ATOM_GLASS_BACKDROP_GEN);
        let atom_blur_seq = intern_atom(ATOM_WALLPAPER_BLUR_SEQ);
        let atom_fs_active = intern_atom(ATOM_FULLSCREEN_ACTIVE);
        let fullscreen_active = glass::is_fullscreen_active(&conn, root_win);

        let raw_cfg = config::read(&config_path());
        let cfg = MenuSettings::from_raw(&raw_cfg, &table);
        i18n::reload_active_locale();
        let snap = theme::current_theme();
        let theme_mode = snap.shell_mode;
        let ui_style = theme::effective_ui_style(settings::ID);
        let accent = theme::hex_to_rgb(&snap.accent).unwrap_or((0x00, 0x00, 0x00));
        let theme_tokens =
            resolve_shell_theme_tokens(theme_mode == ThemeMode::Light, &snap.accent);
        let smoothing = theme::font_smoothing();
        // Lazy TextEngine & CursorManager: keep hidden --daemon idle RSS < 8 MB!
        let text_engine: Option<TextEngine> = None;
        // XKB-aware first: without it the server reports group 0 for every key and Ukrainian
        // search typing came out as Latin letters.
        let xkb_event = thanksos_common_rs::xkb::enable_xkb_text_input(&conn);
        let phys_keys = PhysicalKeys::from_connection(&conn);
        let kb_map = KeyboardLayoutMap::from_connection(&conn);
        let cursors: Option<CursorManager> = None;
        let clipboard = ClipboardManager::new(&conn).ok();
        let xdnd = XdndTarget::new(&conn).ok();
        let apps = scan_desktop_apps();
        let pins = load_pins();
        let control_panel_items = load_control_panel();
        let usage = load_usage();
        let mut surface = ShmSurface::new(&conn);
        surface.enable_double_buffer(&conn);
        let flyout_surface = ShmSurface::new(&conn);
        let locale_watcher = FileWatcher::new(&[
            i18n::locale_file(),
            theme::theme_file(),
            theme::fonts_file(),
        ])
        .ok();

        let mut watcher = InotifyDirSet::new();
        if let Some(ref mut w) = watcher {
            for d in xdg_application_dirs() {
                if !d.exists() && d.starts_with(paths::xdg_base(XdgKind::Data)) {
                    let _ = fs::create_dir_all(&d);
                }
                w.add_dir(&d);
            }
            let pdir = pins_dir();
            let _ = fs::create_dir_all(&pdir);
            w.add_dir(&pdir);
            for d in xdg_icon_dirs() {
                if d.starts_with(paths::xdg_base(XdgKind::Data)) {
                    let _ = fs::create_dir_all(&d);
                    w.add_tree_shallow(&d, 3);
                } else if d.is_dir() {
                    w.add_dir(&d);
                }
            }
            if let Some(p) = config_path().parent() {
                let _ = fs::create_dir_all(p);
                w.add_dir(p);
            }
            let shell_dir = paths::shell_config_dir();
            let _ = fs::create_dir_all(&shell_dir);
            w.add_dir(&shell_dir);
            let frames_dir = paths::xdg_base(XdgKind::Config).join("thanksos/frames");
            if frames_dir.is_dir() {
                w.add_dir(&frames_dir);
            }
            if let Some(gp) = taskbar_geometry_path().parent() {
                let _ = fs::create_dir_all(gp);
                w.add_dir(gp);
            }
        }

        if !standalone {
            write_state_file(false);
        }

        let mut daemon = Self {
            conn,
            screen_num,
            root_win,
            depth,
            base_scale,
            scale,
            atom_glass_gen,
            atom_blur_seq,
            atom_fs_active,
            fullscreen_active,
            table,
            raw_cfg,
            cfg,
            theme_mode,
            ui_style,
            ui_style_override: None,
            accent,
            theme_tokens,
            smoothing,
            text_engine,
            phys_keys,
            kb_map,
            xkb_event,
            cursors,
            clipboard,
            xdnd,
            xdnd_hovering: false,
            apps,
            pins,
            control_panel_items,
            usage,
            icons: IconCache::new(),
            icon_theme_sig: thanksos_common_rs::icon_loader::current_theme_signature(),
            watcher,
            locale_watcher,
            catalog_reloads: 0,
            x_conn_lost: false,
            visible: false,
            standalone,
            layout_override: None,
            opened_at: None,
            drag_no_grab: false,
            page: PageMode::Home,
            search_box: SearchBoxState::default(),
            search_mouse: SearchMouseState::default(),
            search_metrics: SearchTextMetrics::default(),
            search_hits: Vec::new(),
            expanded_category: None,
            open_folder_id: None,
            renaming_folder: false,
            folder_rename_buf: String::new(),
            scroll_offset: 0,
            scrollbar: None,
            dragging_scrollbar: None,
            selected_idx: None,
            hover_idx: None,
            last_pointer: None,
            selection_anchor: None,
            offscreen_selection: None,
            hover: HoverController::new(),
            open_flyout: None,
            flyout_win: None,
            flyout_gc: None,
            flyout_surface,
            hit_boxes: Vec::new(),
            modern_tiles: Vec::new(),
            modern_apps: Vec::new(),
            grid_drag: None,
            pointer: PointerInteraction::default(),
            win: None,
            prev_focus: None,
            gc: None,
            win_rect: [0, 0, 0, 0],
            surface,
            card_surface: None,
            glass_cache: PopupGlassCache::new(),
            blur_reader: WallpaperBlurReader::new(),
            glass_coalescer: LiveGlassCoalescer::new(glass::current_config()),
            last_open_ms: 0.0,
            last_action: String::new(),
            power_confirm: PowerConfirmGuard::default(),
            search_gen: 0,
            search_worker: None,
            catalog_refresh: None,
            sleep_lock: None,
        };
        daemon.rebuild_modern_tiles();
        Ok(daemon)
    }

    fn rebuild_modern_tiles(&mut self) {
        let mut avail: HashSet<&str> = self.apps.iter().map(|a| a.id.as_str()).collect();
        for pid in self.pins.keys() {
            avail.insert(pid.as_str());
        }
        self.modern_tiles =
            resolve_modern_tiles(&self.cfg.pinned, &self.cfg.pinned_folders, &avail);
        let mut seen: HashSet<&str> = self.apps.iter().map(|a| a.id.as_str()).collect();
        let mut combined = self.apps.clone();
        for p in self.pins.values() {
            if seen.insert(p.id.as_str()) {
                combined.push(p.clone());
            }
        }
        self.modern_apps = combined;
    }

    fn persist_pins_and_folders(&mut self) {
        let mut patch = Map::new();
        patch.insert("pinned".into(), json!(self.cfg.pinned));
        patch.insert(
            "pinned_folders".into(),
            pinned_folders_to_json(&self.cfg.pinned_folders),
        );
        self.raw_cfg.insert("pinned".into(), json!(self.cfg.pinned));
        self.raw_cfg.insert(
            "pinned_folders".into(),
            pinned_folders_to_json(&self.cfg.pinned_folders),
        );
        let _ = config::merge_write(&config_path(), &patch, &[], false);
        self.rebuild_modern_tiles();
    }

    fn persist_all_order(&mut self) {
        let mut patch = Map::new();
        patch.insert("all_order".into(), json!(self.cfg.all_order));
        self.raw_cfg
            .insert("all_order".into(), json!(self.cfg.all_order));
        let _ = config::merge_write(&config_path(), &patch, &[], false);
    }

    fn cancel_pointer_interaction(&mut self) -> bool {
        let mut cancelled = self.pointer.cancel();
        if self.grid_drag.take().is_some() {
            cancelled = true;
        }
        if self.dragging_scrollbar.take().is_some() {
            cancelled = true;
        }
        if let Some(ref mut fly) = self.open_flyout {
            if fly.pressed_idx.take().is_some() {
                cancelled = true;
            }
        }
        if cancelled {
            if let (Some(w), Some(ref mut cm)) = (self.win, self.cursors.as_mut()) {
                cm.set(&self.conn, w, CursorKind::Arrow);
            }
        }
        cancelled
    }

    fn reload_all_live(&mut self) {
        self.cancel_pointer_interaction();
        i18n::reload_active_locale();
        self.raw_cfg = config::read(&config_path());
        self.cfg = MenuSettings::from_raw(&self.raw_cfg, &self.table);
        if let Some(ov) = self.layout_override {
            self.cfg.layout = ov;
        }
        let snap = theme::current_theme();
        self.theme_mode = snap.shell_mode;
        self.ui_style = self
            .ui_style_override
            .unwrap_or_else(|| theme::effective_ui_style(settings::ID));
        self.accent = theme::hex_to_rgb(&snap.accent).unwrap_or((0x00, 0x00, 0x00));
        self.theme_tokens =
            resolve_shell_theme_tokens(self.theme_mode == ThemeMode::Light, &snap.accent);
        self.cfg.corner_radius = read_corner_radius();
        let new_smooth = theme::font_smoothing();
        if new_smooth != self.smoothing {
            self.smoothing = new_smooth;
            if let Some(ref mut e) = self.text_engine {
                e.set_mode(match new_smooth {
                    FontSmoothing::Off => TextMode::HardPixel,
                    FontSmoothing::On => TextMode::Smooth,
                });
            }
        }
        // Theme, locale and settings apply now; the app catalog is rebuilt off the UI thread
        // and swapped in by `poll_catalog_refresh` when it is ready.
        self.glass_coalescer.sync_config(glass::current_config());
        self.icons.clear();
        self.rebuild_modern_tiles();
        if !self.search_box.is_empty() {
            self.refresh_search();
        }
        if self.visible {
            self.reposition_and_paint();
        }
        self.request_catalog_refresh();
    }

    fn request_catalog_refresh(&mut self) {
        if let Some(ref mut r) = self.catalog_refresh {
            r.rerun = true;
            return;
        }
        self.catalog_refresh = CatalogRefresh::spawn();
        if self.catalog_refresh.is_none() {
            // No thread available: build here, still bounded by the safe file reader.
            self.apply_catalog_snapshot(CatalogSnapshot::build());
        }
    }

    /// Swap in a finished background rebuild. True when one was applied.
    fn poll_catalog_refresh(&mut self) -> bool {
        let Some(ref r) = self.catalog_refresh else {
            return false;
        };
        let mut wr = &r.wake_rx;
        let mut buf = [0u8; 16];
        while wr.read(&mut buf).unwrap_or(0) > 0 {}
        let got = match r.rx.try_recv() {
            Ok(snap) => Some(snap),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let rerun = self.catalog_refresh.take().is_some_and(|r| r.rerun);
        let applied = got.map(|snap| self.apply_catalog_snapshot(snap)).is_some();
        if rerun {
            self.request_catalog_refresh();
        }
        applied
    }

    fn apply_catalog_snapshot(&mut self, snap: CatalogSnapshot) {
        self.apps = snap.apps;
        self.pins = snap.pins;
        self.control_panel_items = snap.control_panel_items;
        self.usage = snap.usage;
        self.glass_coalescer.sync_config(glass::current_config());
        self.icons.clear();
        self.rebuild_modern_tiles();
        self.catalog_reloads += 1;
        if !self.search_box.is_empty() {
            self.refresh_search();
        }
        if self.visible {
            self.reposition_and_paint();
        }
    }

    fn refresh_search(&mut self) {
        let q = self.search_box.text.trim().to_string();
        self.search_gen = self.search_gen.wrapping_add(1);
        self.scroll_offset = 0;
        self.offscreen_selection = None;
        if q.is_empty() {
            self.search_hits.clear();
            if self.page == PageMode::Search {
                self.page = PageMode::Home;
            }
            self.selected_idx = None;
            return;
        }
        self.open_folder_id = None;
        self.renaming_folder = false;
        self.page = PageMode::Search;
        // Immediately show local apps + Control Panel hits (zero 250 ms grab freeze!), and
        // query `searchd` asynchronously off the UI / X11-grab thread.
        self.search_hits = local_search(&self.apps, &self.control_panel_items, &q, 24);
        let worker = self.search_worker.get_or_insert_with(AsyncSearchWorker::new);
        let _ = worker.req_tx.send((self.search_gen, q));
        self.selected_idx = if self.search_hits.is_empty() {
            None
        } else {
            Some(if self.cfg.layout == MenuLayout::Modern { 2 } else { 0 })
        };
    }

    fn apply_async_search_hits(&mut self, gen_id: u64, sd_hits: Vec<SearchHit>) -> bool {
        let Some(merged) = try_merge_async_search_hits(
            gen_id,
            self.search_gen,
            self.page,
            &self.search_box.text,
            sd_hits,
            &self.apps,
            &self.control_panel_items,
        ) else {
            return false;
        };
        self.search_hits = merged;
        if self.search_hits.is_empty() {
            self.selected_idx = None;
        } else if self.selected_idx.is_none() {
            self.selected_idx = Some(if self.cfg.layout == MenuLayout::Modern { 2 } else { 0 });
        }
        true
    }

    fn poll_async_search(&mut self) -> bool {
        let mut pending = Vec::new();
        let mut worker_gone = false;
        if let Some(ref worker) = self.search_worker {
            worker_gone = !drain_wake_socket(&worker.wake_rx);
            while let Ok(item) = worker.resp_rx.try_recv() {
                pending.push(item);
            }
        }
        if worker_gone {
            // The search thread died: drop it (the next query starts a fresh one) instead of
            // polling its closed wake socket in a tight loop.
            self.search_worker = None;
        }
        let mut changed = false;
        for (gen_id, hits) in pending {
            if self.apply_async_search_hits(gen_id, hits) {
                changed = true;
            }
        }
        changed
    }

    fn ordered_home_apps(&self) -> (Vec<DesktopApp>, Vec<DesktopApp>) {
        ordered_home_apps_from(
            &self.apps,
            &self.pins,
            &self.cfg.pinned,
            &self.cfg.hidden,
            &self.usage,
            self.cfg.home_max,
        )
    }

    fn compute_rect(&self) -> [i32; 4] {
        // The live size: the one from the connection setup is stale after a resolution change.
        let screen = &self.conn.setup().roots[self.screen_num];
        let (w, h) = self
            .conn
            .get_geometry(screen.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .map_or((screen.width_in_pixels, screen.height_in_pixels), |g| (g.width, g.height));
        compute_window_rect(&self.cfg, i32::from(w), i32::from(h), self.scale)
    }

    fn check_session_locked(&mut self) -> bool {
        self.sleep_lock
            .as_ref()
            .is_some_and(SleepLockWatcher::is_locked_hint)
            || lockwatch::is_session_locked()
    }

    fn show(&mut self, initial_page: PageMode, initial_query: Option<String>, no_grab: bool) {
        if self.check_session_locked() {
            return;
        }
        if !no_grab && !cfg!(test) && !paths::in_test() && self.sleep_lock.is_none() {
            self.sleep_lock = Some(SleepLockWatcher::new(true));
        }
        let t0 = Instant::now();
        i18n::reload_active_locale();
        self.raw_cfg = config::read(&config_path());
        self.cfg = MenuSettings::from_raw(&self.raw_cfg, &self.table);
        if let Some(ov) = self.layout_override {
            self.cfg.layout = ov;
        }
        let snap = theme::current_theme();
        self.theme_mode = snap.shell_mode;
        self.ui_style = self
            .ui_style_override
            .unwrap_or_else(|| theme::effective_ui_style(settings::ID));
        self.accent = theme::hex_to_rgb(&snap.accent).unwrap_or((0x00, 0x00, 0x00));
        self.theme_tokens =
            resolve_shell_theme_tokens(self.theme_mode == ThemeMode::Light, &snap.accent);
        self.cfg.corner_radius = read_corner_radius();
        let sm = theme::font_smoothing();
        self.smoothing = sm;
        if self.text_engine.is_none() {
            self.text_engine = TextEngine::new(None);
        }
        if let Some(ref mut e) = self.text_engine {
            e.set_mode(match sm {
                FontSmoothing::Off => TextMode::HardPixel,
                FontSmoothing::On => TextMode::Smooth,
            });
        }
        // Per-monitor DPI: pick native scale of the monitor the Start Menu opens on.
        let anchor = monitor_scale::query_pointer_root(&self.conn, self.screen_num).unwrap_or((0, 0));
        let next_scale = monitor_scale::resolve_surface_scale(
            &self.conn,
            self.screen_num,
            anchor,
            self.base_scale,
        );
        if (next_scale - self.scale).abs() > 0.001 {
            self.scale = next_scale;
            if let Some(ref mut cm) = self.cursors {
                cm.release(&self.conn);
            }
            self.cursors = Some(CursorManager::new(&self.conn, self.screen_num, self.scale));
        }
        if self.cursors.is_none() {
            self.cursors = Some(CursorManager::new(&self.conn, self.screen_num, self.scale));
        }
        self.pins = load_pins();
        self.usage = load_usage();
        self.rebuild_modern_tiles();
        self.drag_no_grab = no_grab;
        self.page = initial_page;
        self.expanded_category = None;
        self.open_folder_id = None;
        self.renaming_folder = false;
        self.scroll_offset = 0;
        self.dragging_scrollbar = None;
        self.selected_idx = None;
        self.hover_idx = None;
        self.last_pointer = None;
        self.selection_anchor = None;
        self.offscreen_selection = None;
        self.hover.reset();
        self.close_flyout();
        self.grid_drag = None;
        self.pointer.cancel();
        self.dragging_scrollbar = None;
        self.search_mouse.reset();
        self.power_confirm.clear();

        if let Some(q) = initial_query {
            self.search_box.set_text(q);
            self.refresh_search();
        } else {
            self.search_box.clear();
            self.search_hits.clear();
        }

        let rect = self.compute_rect();
        self.win_rect = rect;
        let modern_style = self.ui_style.is_modern();
        let glass_cfg = glass::current_config();
        self.glass_coalescer.sync_config(glass_cfg);
        self.glass_coalescer.mark_refreshed_now(Instant::now());
        let glass_corner_r = if modern_style {
            glass::popup_corner_radius(true, rect[2], rect[3], self.scale)
        } else if self.cfg.layout == MenuLayout::Modern {
            (self.cfg.corner_radius as f32 * self.scale).round() as i32
        } else {
            0
        };

        // Tier 1 Pre-Map MIT-SHM root backdrop capture with smooth Modern (Soft) outer shadow pad
        // (strict 90° sharp corners + 0 pad in Classic style; skipped during fullscreen_suspend).
        let padded = self.glass_cache.capture_card_with_pad(
            &self.conn,
            self.screen_num,
            rect[0],
            rect[1],
            rect[2].max(1) as u32,
            rect[3].max(1) as u32,
            modern_style,
            glass_corner_r,
            self.scale,
            self.theme_mode == ThemeMode::Light,
            glass_cfg,
        );
        let (wx, wy, ww, wh) = match padded {
            Some(pr) => (pr.win_x, pr.win_y, pr.win_w, pr.win_h),
            None => (rect[0], rect[1], rect[2].max(1) as u32, rect[3].max(1) as u32),
        };

        let win = match self.win {
            Some(w) => {
                let _ = self.conn.configure_window(
                    w,
                    &ConfigureWindowAux::new()
                        .x(wx)
                        .y(wy)
                        .width(ww)
                        .height(wh)
                        .stack_mode(StackMode::ABOVE),
                );
                w
            }
            None => {
                let mask = EventMask::EXPOSURE
                    | EventMask::KEY_PRESS
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::LEAVE_WINDOW;
                match create_popup_window(
                    &self.conn,
                    self.screen_num,
                    wx as i16,
                    wy as i16,
                    ww as u16,
                    wh as u16,
                    mask,
                ) {
                    Ok((w, gc)) => {
                        if let Some(ref xd) = self.xdnd {
                            let _ = xd.advertise(&self.conn, w);
                        }
                        // Brings the taskbar back over a fullscreen window while the menu is open.
                        thanksos_common_rs::x11::mark_shell_popup(&self.conn, w);
                        self.gc = Some(gc);
                        self.win = Some(w);
                        w
                    }
                    Err(_) => return,
                }
            }
        };

        // When Glass is active, remove the 1-bit X11 SHAPE mask so smooth anti-aliased rounded
        // corners & soft Gaussian outer drop shadow composite cleanly with zero stair-stepping!
        let shape_r = if self.glass_cache.is_active() {
            0
        } else if modern_style {
            glass::popup_corner_radius(true, rect[2], rect[3], self.scale)
        } else {
            match self.cfg.layout {
                MenuLayout::Modern => (self.cfg.corner_radius as f32 * self.scale).round() as i32,
                MenuLayout::Classic => 0,
            }
        };
        apply_rounded_shape_mask(&self.conn, win, ww as i32, wh as i32, shape_r);

        // Paint into MIT-SHM BEFORE map_window -> zero uncomposited flash!
        self.visible = true;
        self.opened_at = Some(Instant::now());
        self.render_frame_only();
        let _ = self.conn.map_window(win);
        let _ = self.conn.configure_window(
            win,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        if let Some(gc) = self.gc {
            let _ = self.surface.present_and_swap(&self.conn, win, gc, self.depth);
        }
        if !no_grab {
            self.prev_focus = self
                .conn
                .get_input_focus()
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| r.focus)
                .filter(|&fw| fw > 1 && Some(fw) != self.win && Some(fw) != self.flyout_win);
            let _ = self
                .conn
                .set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
        }
        let _ = self.conn.flush();
        if !self.standalone {
            write_state_file(true);
        }
        self.last_open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    }

    fn in_launch_grace(&self) -> bool {
        self.opened_at
            .map(|t| t.elapsed() < Duration::from_millis(LAUNCH_GRACE_MS))
            .unwrap_or(false)
    }

    fn hide(&mut self) {
        self.hide_with_restore(false);
    }

    fn hide_with_restore(&mut self, restore_focus: bool) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let prev_focus = self.prev_focus.take();
        self.opened_at = None;
        self.open_folder_id = None;
        self.renaming_folder = false;
        self.grid_drag = None;
        self.pointer.cancel();
        self.dragging_scrollbar = None;
        self.search_mouse.reset();
        self.power_confirm.clear();
        self.hover.reset();
        self.open_flyout = None;
        if let Some(fw) = self.flyout_win {
            let _ = self.conn.unmap_window(fw);
        }
        self.flyout_surface.release(&self.conn);
        if let Some(w) = self.win {
            if let Some(ref mut cm) = self.cursors {
                cm.set(&self.conn, w, CursorKind::Arrow);
            }
            let _ = self.conn.unmap_window(w);
            if restore_focus {
                if let Some(fw) = prev_focus {
                    let _ = self
                        .conn
                        .set_input_focus(InputFocus::POINTER_ROOT, fw, x11rb::CURRENT_TIME);
                }
            }
            let _ = self.conn.flush();
        }
        // Release SHM buffer & idle sleep/search workers immediately to keep hidden RSS low!
        self.sleep_lock = None;
        self.search_worker = None;
        self.glass_coalescer.reset_on_hide();
        self.glass_cache.clear();
        self.card_surface = None;
        self.surface.release(&self.conn);
        self.hit_boxes.clear();
        if !self.standalone {
            write_state_file(false);
        }
        shm_surface::trim_heap();
    }

    /// Record that the X server is gone. The event loop exits on its next check; without this
    /// a dead X fd stays readable (POLLHUP) forever and the loop spins a CPU core.
    fn mark_x_conn_lost(&mut self, why: &str) {
        if !self.x_conn_lost {
            eprintln!("{APP}: X display connection lost ({why}); exiting");
        }
        self.x_conn_lost = true;
    }

    fn cleanup_x11(&mut self) {
        // Also on a lost connection: requests then fail at once (no round trips here), and
        // hide() still clears the shared "open" state file the taskbar reads.
        self.hide();
        if let Some(ref mut cm) = self.cursors {
            cm.release(&self.conn);
        }
        if let Some(fgc) = self.flyout_gc.take() {
            let _ = self.conn.free_gc(fgc);
        }
        if let Some(fw) = self.flyout_win.take() {
            let _ = self.conn.destroy_window(fw);
        }
        if let Some(gc) = self.gc.take() {
            let _ = self.conn.free_gc(gc);
        }
        if let Some(w) = self.win.take() {
            let _ = self.conn.destroy_window(w);
        }
        let _ = self.conn.flush();
    }

    fn reposition_and_paint(&mut self) {
        self.close_flyout();
        self.glass_coalescer.reset_on_hide();
        self.glass_cache.clear();
        let rect = self.compute_rect();
        self.win_rect = rect;
        if let Some(w) = self.win {
            let _ = self.conn.configure_window(
                w,
                &ConfigureWindowAux::new()
                    .x(rect[0])
                    .y(rect[1])
                    .width(rect[2] as u32)
                    .height(rect[3] as u32)
                    .stack_mode(StackMode::ABOVE),
            );
            let shape_r = if self.ui_style.is_modern() {
                glass::popup_corner_radius(true, rect[2], rect[3], self.scale)
            } else {
                match self.cfg.layout {
                    MenuLayout::Modern => (self.cfg.corner_radius as f32 * self.scale).round() as i32,
                    MenuLayout::Classic => 0,
                }
            };
            apply_rounded_shape_mask(&self.conn, w, rect[2], rect[3], shape_r);
        }
        self.paint();
    }

    fn render_frame_only(&mut self) {
        let card_w = self.win_rect[2].max(1) as u32;
        let card_h = self.win_rect[3].max(1) as u32;
        let use_glass_composite = self.glass_cache.is_active()
            && self.glass_cache.card_size() == (card_w, card_h);
        let (win_w, win_h) = if use_glass_composite {
            self.glass_cache.window_size()
        } else {
            (card_w, card_h)
        };
        self.surface.ensure_size(&self.conn, win_w, win_h);
        let _ = self.surface.sync_before_draw(&self.conn);
        self.hit_boxes.clear();

        if use_glass_composite {
            let need_new = self
                .card_surface
                .as_ref()
                .is_none_or(|s| s.width() != card_w || s.height() != card_h);
            if need_new {
                self.card_surface = Some(ShmSurface::new_offscreen(card_w, card_h));
            }
        }

        match self.cfg.layout {
            MenuLayout::Classic => {
                let (pinned, _recent) = self.ordered_home_apps();
                let active_fly = self.open_flyout.as_ref().map(|f| &f.kind);
                let pressed_idx = self.pointer.pressed_idx();
                let drag_vis = self.pointer.classic_drag_visual();
                let power_confirm_armed = self.power_confirm.armed_key(Instant::now())
                    == Some(self.cfg.power_button.as_str());
                self.scrollbar = None;
                let target_surf: &mut ShmSurface = if use_glass_composite {
                    self.card_surface.as_mut().unwrap()
                } else {
                    &mut self.surface
                };
                paint_classic_with_glass(
                    target_surf,
                    &mut self.text_engine,
                    &mut self.icons,
                    &self.cfg,
                    self.theme_mode,
                    self.ui_style,
                    self.accent,
                    self.theme_tokens.as_ref(),
                    self.scale,
                    self.page,
                    &self.search_box.text,
                    self.search_box.cursor,
                    self.search_box.selection_range(),
                    &self.search_hits,
                    &pinned,
                    &self.apps,
                    self.expanded_category.as_deref(),
                    self.scroll_offset,
                    self.selected_idx,
                    self.hover_idx,
                    pressed_idx,
                    &drag_vis,
                    active_fly,
                    self.dragging_scrollbar.is_some(),
                    power_confirm_armed,
                    &mut self.hit_boxes,
                    &mut self.search_metrics,
                    &mut self.scrollbar,
                    use_glass_composite.then_some(&self.glass_cache),
                );
            }
            MenuLayout::Modern => {
                let pressed_idx = self.pointer.pressed_idx().or_else(|| {
                    self.grid_drag
                        .as_ref()
                        .filter(|d| !d.dragging)
                        .map(|d| d.press_hit_idx)
                });
                let drag_vis = ModernDragVisual {
                    dragging_tile: self
                        .grid_drag
                        .as_ref()
                        .filter(|d| d.dragging)
                        .map(|d| d.press_tile),
                    group_target_tile: self
                        .grid_drag
                        .as_ref()
                        .filter(|d| d.dragging)
                        .and_then(|d| d.group_target),
                    insert_before_tile: self
                        .grid_drag
                        .as_ref()
                        .filter(|d| d.dragging)
                        .and_then(|d| d.insert_before),
                };
                let power_open = matches!(
                    self.open_flyout.as_ref().map(|f| &f.kind),
                    Some(FlyoutKind::Power { .. })
                );
                let active_tip = self
                    .hover
                    .active_tooltip
                    .as_ref()
                    .map(|(idx, txt)| (*idx, txt.as_str()));
                self.scrollbar = None;
                let target_surf: &mut ShmSurface = if use_glass_composite {
                    self.card_surface.as_mut().unwrap()
                } else {
                    &mut self.surface
                };
                paint_modern_with_glass(
                    target_surf,
                    &mut self.text_engine,
                    &mut self.icons,
                    &self.cfg,
                    self.theme_mode,
                    self.ui_style,
                    self.accent,
                    self.theme_tokens.as_ref(),
                    self.scale,
                    self.page,
                    &self.search_box.text,
                    self.search_box.cursor,
                    self.search_box.selection_range(),
                    &self.search_hits,
                    &self.modern_tiles,
                    &self.modern_apps,
                    self.expanded_category.as_deref(),
                    self.open_folder_id.as_deref(),
                    self.renaming_folder,
                    &self.folder_rename_buf,
                    self.scroll_offset,
                    self.selected_idx,
                    self.hover_idx,
                    pressed_idx,
                    power_open,
                    active_tip,
                    &drag_vis,
                    self.dragging_scrollbar.is_some(),
                    &mut self.hit_boxes,
                    &mut self.search_metrics,
                    &mut self.scrollbar,
                    use_glass_composite.then_some(&self.glass_cache),
                );
            }
        }

        if use_glass_composite {
            if let Some(ref card_surf) = self.card_surface {
                self.glass_cache.composite_card_into(card_surf, &mut self.surface);
            }
        }
        let mut s_i32 = self.scroll_offset as i32;
        VScrollbar::clamp_to_optional(&mut s_i32, self.scrollbar.as_ref());
        self.scroll_offset = s_i32.max(0) as usize;
    }

    /// Re-anchor hover / keyboard selection after the hit boxes were rebuilt for a new layout.
    /// Returns true when the frame must be rendered again with the corrected indices.
    fn reconcile_after_layout(&mut self) -> bool {
        let mut changed = false;
        if let Some(anchor) = self.selection_anchor.take() {
            let new_sel = find_hit_by_action(&self.hit_boxes, &anchor);
            self.offscreen_selection = if new_sel.is_none() { Some(anchor) } else { None };
            if new_sel != self.selected_idx {
                self.selected_idx = new_sel;
                changed = true;
            }
        }
        let busy = self.pointer.is_active()
            || self.grid_drag.is_some()
            || self.dragging_scrollbar.is_some();
        if !busy {
            if let Some(new_hover) = reconcile_hover_idx(
                &self.hit_boxes,
                self.hover_idx,
                self.last_pointer,
                (self.win_rect[2], self.win_rect[3]),
            ) {
                if new_hover != self.hover_idx {
                    self.hover_idx = new_hover;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Scroll the list to `new_offset`, keeping the keyboard selection on the same item.
    fn scroll_list_to(&mut self, new_offset: usize) -> bool {
        if new_offset == self.scroll_offset {
            return false;
        }
        let visible_sel = self
            .selected_idx
            .and_then(|i| self.hit_boxes.get(i))
            .map(|b| b.action.clone());
        self.selection_anchor = visible_sel.or_else(|| self.offscreen_selection.take());
        self.scroll_offset = new_offset;
        self.paint();
        true
    }

    /// Paint after a drop / cancel, then light up whatever row now sits under the pointer.
    fn repaint_with_hover_at(&mut self, mx: i32, my: i32) {
        self.paint();
        let in_main = mx >= 0 && my >= 0 && mx < self.win_rect[2] && my < self.win_rect[3];
        let new_hover = if in_main {
            topmost_hit_at(&self.hit_boxes, mx, my)
        } else {
            None
        };
        if new_hover != self.hover_idx {
            self.hover_idx = new_hover;
            self.paint();
        }
    }

    fn paint(&mut self) {
        let (Some(win), Some(gc)) = (self.win, self.gc) else {
            return;
        };
        self.render_frame_only();
        if self.reconcile_after_layout() {
            self.render_frame_only();
        }
        let _ = self.surface.present_and_swap(&self.conn, win, gc, self.depth);
        // Keep open flyout stacked cleanly above main Start Menu window
        if let (Some(fw), true) = (self.flyout_win, self.open_flyout.is_some()) {
            let _ = self.conn.configure_window(
                fw,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            );
            if let Some(fgc) = self.flyout_gc {
                let _ = self.flyout_surface.present(&self.conn, fw, fgc, self.depth);
            }
        }
        let _ = self.conn.flush();
    }

    // -----------------------------------------------------------------------
    // Non-Blocking Live Hover Flyouts (Zero Grab Flicker, Root-Space Hit Test)
    // -----------------------------------------------------------------------

    fn close_flyout(&mut self) {
        if self.open_flyout.take().is_none() {
            return;
        }
        if let Some(fw) = self.flyout_win {
            let _ = self.conn.unmap_window(fw);
        }
        self.flyout_surface.release(&self.conn);
        if self.visible {
            if let (Some(win), Some(gc)) = (self.win, self.gc) {
                let _ = self.surface.present_rect(
                    &self.conn,
                    win,
                    gc,
                    self.depth,
                    0,
                    0,
                    self.surface.width() as i32,
                    self.surface.height() as i32,
                );
            }
        }
        let _ = self.conn.flush();
    }

    fn paint_flyout_window(&mut self) {
        let (Some(fw), Some(fgc), Some(fly)) =
            (self.flyout_win, self.flyout_gc, self.open_flyout.as_ref())
        else {
            return;
        };
        let pw = fly.rect[2].max(1) as u32;
        let ph = fly.rect[3].max(1) as u32;
        self.flyout_surface.ensure_size(&self.conn, pw, ph);
        paint_flyout_with_tokens(
            &mut self.flyout_surface,
            fly,
            &mut self.text_engine,
            &mut self.icons,
            &self.cfg,
            self.theme_mode,
            self.ui_style,
            self.accent,
            self.theme_tokens.as_ref(),
            self.scale,
        );
        let _ = self.flyout_surface.present(&self.conn, fw, fgc, self.depth);
        let _ = self.conn.flush();
    }

    fn open_flyout_for(
        &mut self,
        kind: FlyoutKind,
        anchor_root: [i32; 4],
        select_first: bool,
        pinned: bool,
    ) {
        if !self.visible {
            return;
        }
        let items = match &kind {
            FlyoutKind::ControlPanel => build_control_panel_flyout(&self.control_panel_items),
            FlyoutKind::Power { exclude_main } => {
                let excl = if *exclude_main {
                    Some(self.cfg.power_button.as_str())
                } else {
                    None
                };
                build_power_flyout(excl)
            }
            FlyoutKind::AppJumpList(app_id) => {
                let Some(app) = self
                    .apps
                    .iter()
                    .find(|a| &a.id == app_id)
                    .or_else(|| self.pins.get(app_id))
                    .cloned()
                else {
                    return;
                };
                build_app_jump_list_flyout(&app, &self.apps)
            }
            FlyoutKind::AllProgramsFolder(cat) => {
                build_folder_flyout(cat, &self.apps, &self.cfg.folder_order)
            }
        };

        let screen = &self.conn.setup().roots[self.screen_num];
        let scr_w = screen.width_in_pixels as i32;
        let scr_h = screen.height_in_pixels as i32;

        let modern = flyout_uses_modern(self.cfg.layout, self.ui_style);
        // Modern footer Power popup: anchor on the footer cell (footer top .. button bottom)
        // so the popup sits a clean gap ABOVE the footer bar, never over a footer button.
        let anchor_root = if self.cfg.layout == MenuLayout::Modern
            && matches!(kind, FlyoutKind::Power { exclude_main: false })
        {
            modern_power_anchor(anchor_root, self.win_rect, &self.cfg, self.scale)
        } else {
            anchor_root
        };
        // A hover tooltip must never sit under (and peek out of) an open popup.
        self.hover.active_tooltip = None;
        self.hover.tooltip_hover = None;
        let mut fly = layout_flyout_styled(
            kind,
            items,
            anchor_root,
            self.win_rect,
            scr_w,
            scr_h,
            self.scale,
            self.cfg.font_px,
            self.cfg.icon_size,
            &mut self.text_engine,
            modern,
        );
        fly.pinned = pinned;
        if select_first {
            fly.select_first();
        }
        let rect = fly.rect;

        let fw = match self.flyout_win {
            Some(w) => {
                let _ = self.conn.configure_window(
                    w,
                    &ConfigureWindowAux::new()
                        .x(rect[0])
                        .y(rect[1])
                        .width(rect[2].max(1) as u32)
                        .height(rect[3].max(1) as u32)
                        .stack_mode(StackMode::ABOVE),
                );
                w
            }
            None => {
                let mask = EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::LEAVE_WINDOW;
                match create_popup_window(
                    &self.conn,
                    self.screen_num,
                    rect[0] as i16,
                    rect[1] as i16,
                    rect[2].max(1) as u16,
                    rect[3].max(1) as u16,
                    mask,
                ) {
                    Ok((w, gc)) => {
                        self.flyout_gc = Some(gc);
                        self.flyout_win = Some(w);
                        w
                    }
                    Err(_) => return,
                }
            }
        };

        // Crisp X11 SHAPE rounded corners in Modern (reset to a plain rectangle in Classic,
        // so a live Classic <-> Modern switch never leaves a stale mask behind).
        let shape_r = flyout_shape_radius_px(modern, rect[2], rect[3], self.scale);
        apply_rounded_shape_mask(&self.conn, fw, rect[2], rect[3], shape_r);

        // Paint into MIT-SHM BEFORE mapping for zero uncomposited flash!
        self.flyout_surface
            .ensure_size(&self.conn, rect[2].max(1) as u32, rect[3].max(1) as u32);
        paint_flyout_with_tokens(
            &mut self.flyout_surface,
            &fly,
            &mut self.text_engine,
            &mut self.icons,
            &self.cfg,
            self.theme_mode,
            self.ui_style,
            self.accent,
            self.theme_tokens.as_ref(),
            self.scale,
        );
        self.open_flyout = Some(fly);
        let _ = self.conn.map_window(fw);
        let _ = self.conn.configure_window(
            fw,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        if let Some(fgc) = self.flyout_gc {
            let _ = self.flyout_surface.present(&self.conn, fw, fgc, self.depth);
        }
        // Repaint main menu so the owning trigger row stays highlighted!
        self.paint();
    }

    fn execute_flyout_action(&mut self, action: FlyoutAction) {
        match action {
            FlyoutAction::LaunchApp(id) => self.launch_app_by_id(&id),
            FlyoutAction::LaunchDesktopAction { app_id, action_idx } => {
                let app_opt = self.apps.iter().find(|a| a.id == app_id).cloned();
                if let Some(app) = app_opt {
                    if let Some(act) = app.actions.get(action_idx) {
                        self.last_action = format!("action:{app_id}:{}", act.name);
                        self.hide();
                        if !is_dryrun() {
                            spawn_desktop_exec(&act.exec, &app.workdir, app.terminal);
                        }
                        return;
                    }
                }
                self.hide();
            }
            FlyoutAction::RunControlPanel(cp_id) => {
                if let Some(cp) = self.control_panel_items.iter().find(|c| c.id == cp_id).cloned() {
                    self.last_action = format!("control_panel:{}", cp.name);
                    self.hide();
                    if !is_dryrun() {
                        if let Some((cmd, args)) = cp.cmd.split_first() {
                            let _ = paths::spawn_reaped(Command::new(cmd).args(args));
                        }
                    }
                } else {
                    self.hide();
                }
            }
            FlyoutAction::PowerAction(key) => self.execute_power(&key),
            FlyoutAction::OpenLink(url) => {
                self.last_action = format!("open_link:{url}");
                self.hide();
                if !is_dryrun() {
                    let _ = paths::spawn_reaped(Command::new("xdg-open").arg(url));
                }
            }
        }
    }

    fn hover_trigger_for_action(
        layout: MenuLayout,
        page: PageMode,
        search_empty: bool,
        apps: &[DesktopApp],
        action: &HitAction,
    ) -> Option<HoverTrigger> {
        if layout != MenuLayout::Classic {
            return None;
        }
        match action {
            HitAction::ToggleAllPrograms if search_empty && page != PageMode::Search => {
                Some(HoverTrigger::ToggleAllPrograms)
            }
            HitAction::ControlPanelMenu => Some(HoverTrigger::Flyout(FlyoutKind::ControlPanel)),
            HitAction::PowerMenu => {
                Some(HoverTrigger::Flyout(FlyoutKind::Power { exclude_main: true }))
            }
            HitAction::LaunchApp(id) if page == PageMode::Home => {
                let has_sub = apps
                    .iter()
                    .find(|a| &a.id == id)
                    .map(|a| app_has_sub(a, apps))
                    .unwrap_or(false);
                has_sub.then(|| HoverTrigger::Flyout(FlyoutKind::AppJumpList(id.clone())))
            }
            HitAction::ToggleCategory(cat) if page == PageMode::AllPrograms => {
                Some(HoverTrigger::Flyout(FlyoutKind::AllProgramsFolder(cat.clone())))
            }
            _ => None,
        }
    }

    fn process_due_hover_timers(&mut self) {
        if !self.visible {
            return;
        }
        if self.pointer.is_active()
            || self.grid_drag.is_some()
            || self.dragging_scrollbar.is_some()
            || self.search_mouse.dragging
            || self
                .open_flyout
                .as_ref()
                .and_then(|f| f.pressed_idx)
                .is_some()
        {
            return;
        }
        let now = Instant::now();
        if let Some(op) = self.hover.take_due_op(now) {
            match op {
                PendingHoverOp::ToggleAllPrograms => {
                    if self.cfg.layout == MenuLayout::Classic
                        && self.search_box.is_empty()
                        && self.page != PageMode::Search
                    {
                        self.hover.disarm_all_programs();
                        self.close_flyout();
                        self.page = match self.page {
                            PageMode::Home => PageMode::AllPrograms,
                            PageMode::AllPrograms | PageMode::Search => PageMode::Home,
                        };
                        self.scroll_offset = 0;
                        self.selected_idx = None;
                        self.paint();
                    }
                }
                PendingHoverOp::OpenFlyout { kind, anchor_root } => {
                    self.open_flyout_for(kind, anchor_root, false, false);
                }
                PendingHoverOp::CloseFlyout => {
                    self.close_flyout();
                    self.paint();
                }
            }
        }
        if self.cfg.layout == MenuLayout::Modern
            && self.open_flyout.is_none()
            && self.hover.check_tooltip_due(now, &self.hit_boxes)
        {
            self.paint();
        }
    }

    fn anchor_for_action(&self, pred: impl Fn(&HitAction) -> bool) -> [i32; 4] {
        if let Some(hb) = self.hit_boxes.iter().find(|b| pred(&b.action)) {
            [
                self.win_rect[0] + hb.x,
                self.win_rect[1] + hb.y,
                hb.w,
                hb.h,
            ]
        } else {
            [
                self.win_rect[0],
                self.win_rect[1] + (140.0 * self.scale).round() as i32,
                self.win_rect[2],
                (32.0 * self.scale).round() as i32,
            ]
        }
    }

    fn open_flyout_by_spec(&mut self, spec: &str) -> bool {
        let s = spec.trim();
        let kind = match s {
            "control_panel" | "control" => FlyoutKind::ControlPanel,
            "power" => FlyoutKind::Power {
                exclude_main: self.cfg.layout == MenuLayout::Classic,
            },
            _ => {
                if let Some(cat) = s.strip_prefix("folder:") {
                    FlyoutKind::AllProgramsFolder(cat.to_string())
                } else if let Some(aid) = s.strip_prefix("app:") {
                    FlyoutKind::AppJumpList(aid.to_string())
                } else {
                    return false;
                }
            }
        };
        let anchor = self.anchor_for_action(|a| kind.matches_hit_action(a, self.page));
        self.open_flyout_for(kind, anchor, false, true);
        self.open_flyout.is_some()
    }

    fn save_composite_png(&mut self, out_path: &Path) -> Result<(), String> {
        self.render_frame_only();
        let file = create_shot_file_exclusive(out_path)?;
        let Some(ref fly) = self.open_flyout else {
            let w = self.surface.width();
            let h = self.surface.height();
            let src = self.surface.pixels();
            let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
            for (s, d) in src.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 0xff;
            }
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().map_err(|e| format!("png hdr: {e}"))?;
            return writer
                .write_image_data(&rgba)
                .map_err(|e| format!("png write: {e}"));
        };
        let mr = self.win_rect;
        let fr = fly.rect;
        let min_x = mr[0].min(fr[0]);
        let min_y = mr[1].min(fr[1]);
        let max_x = (mr[0] + mr[2]).max(fr[0] + fr[2]);
        let max_y = (mr[1] + mr[3]).max(fr[1] + fr[3]);
        let cw = (max_x - min_x).max(1) as u32;
        let ch = (max_y - min_y).max(1) as u32;
        let mut rgba = vec![0u8; (cw * ch * 4) as usize];
        // Neutral dark backdrop where main + flyout bounding box has empty corner space
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = 0x16;
            px[1] = 0x16;
            px[2] = 0x18;
            px[3] = 0xff;
        }
        let blit = |dst: &mut [u8], surf: &ShmSurface, ox: i32, oy: i32| {
            let sw = surf.width() as usize;
            let sh = surf.height() as usize;
            let src = surf.pixels();
            if src.len() < sw * sh * 4 {
                return;
            }
            for sy in 0..sh {
                let dy = oy + sy as i32;
                if dy < 0 || dy >= ch as i32 {
                    continue;
                }
                for sx in 0..sw {
                    let dx = ox + sx as i32;
                    if dx < 0 || dx >= cw as i32 {
                        continue;
                    }
                    let si = (sy * sw + sx) * 4;
                    let di = (dy as usize * cw as usize + dx as usize) * 4;
                    // ShmSurface is BGRA -> PNG expects RGBA
                    dst[di] = src[si + 2];
                    dst[di + 1] = src[si + 1];
                    dst[di + 2] = src[si];
                    dst[di + 3] = 0xff;
                }
            }
        };
        blit(&mut rgba, &self.surface, mr[0] - min_x, mr[1] - min_y);
        blit(&mut rgba, &self.flyout_surface, fr[0] - min_x, fr[1] - min_y);

        let mut enc = png::Encoder::new(file, cw, ch);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| format!("png hdr: {e}"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("png write: {e}"))
    }

    fn update_cursor_for_pos(&mut self, mx: i32, my: i32) {
        let Some(win) = self.win else {
            return;
        };
        let kind = match self.hit_boxes.iter().rev().find(|b| b.contains(mx, my)) {
            Some(hb) => match hb.cursor {
                HitCursor::Text => CursorKind::Text,
                HitCursor::Pointer => CursorKind::Pointer,
                HitCursor::Arrow => CursorKind::Arrow,
            },
            None => CursorKind::Arrow,
        };
        if let Some(ref mut cm) = self.cursors {
            cm.set(&self.conn, win, kind);
        }
    }

    // -----------------------------------------------------------------------
    // Right-Click Context Menus (via `show_context_menu_with_expose`)
    // -----------------------------------------------------------------------

    fn popup_menu_at(
        &mut self,
        items: &[MenuItem],
        root_x: i32,
        root_y: i32,
        light_override: Option<bool>,
    ) -> Option<String> {
        let (Some(win), Some(gc)) = (self.win, self.gc) else {
            return None;
        };
        let depth = self.depth;
        let conn = &self.conn;
        let surf = &self.surface;
        let fw_opt = if self.open_flyout.is_some() {
            self.flyout_win.zip(self.flyout_gc)
        } else {
            None
        };
        let fsurf = &self.flyout_surface;
        let mut on_expose = || {
            let _ = surf.present_rect(
                conn,
                win,
                gc,
                depth,
                0,
                0,
                surf.width() as i32,
                surf.height() as i32,
            );
            if let Some((fw, fgc)) = fw_opt {
                let _ = fsurf.present_rect(
                    conn,
                    fw,
                    fgc,
                    depth,
                    0,
                    0,
                    fsurf.width() as i32,
                    fsurf.height() as i32,
                );
            }
            let _ = conn.flush();
        };
        let chosen = if let Some(ref mut eng) = self.text_engine {
            context_menu::show_context_menu_with_expose(
                conn,
                self.screen_num,
                eng,
                &mut self.icons.loader,
                items,
                root_x,
                root_y,
                self.scale,
                None,
                light_override,
                Some(&mut on_expose),
            )
        } else {
            None
        };
        // Immediately re-present host surface & open flyout after menu closes (zero uncomposited ghosts)
        let _ = self.surface.present_rect(
            &self.conn,
            win,
            gc,
            self.depth,
            0,
            0,
            self.surface.width() as i32,
            self.surface.height() as i32,
        );
        if let Some((fw, fgc)) = fw_opt {
            let _ = self.flyout_surface.present_rect(
                &self.conn,
                fw,
                fgc,
                self.depth,
                0,
                0,
                self.flyout_surface.width() as i32,
                self.flyout_surface.height() as i32,
            );
        }
        let _ = self.conn.flush();
        chosen
    }

    fn menu_light_flag(&self) -> bool {
        self.theme_mode == ThemeMode::Light
    }

    fn open_app_context_menu(
        &mut self,
        app_id: &str,
        folder_id: Option<&str>,
        root_x: i32,
        root_y: i32,
    ) {
        let is_pinned = self.cfg.pinned.iter().any(|p| p == app_id);
        let is_modern = self.cfg.layout == MenuLayout::Modern;
        let app_actions = self
            .apps
            .iter()
            .find(|a| a.id == app_id)
            .map(|a| a.actions.clone())
            .unwrap_or_default();
        let mut items = build_app_context_menu_items(
            is_pinned,
            is_modern,
            folder_id,
            &app_actions,
            &self.cfg.pinned_folders,
        );
        let vis_pin_ids: Vec<String> = if !is_modern && is_pinned {
            self.ordered_home_apps()
                .0
                .into_iter()
                .map(|a| a.id)
                .collect()
        } else {
            Vec::new()
        };
        if !is_modern && is_pinned && vis_pin_ids.len() > 1 {
            if let Some(pos) = vis_pin_ids.iter().position(|id| id == app_id) {
                if let Some(unpin_idx) = items
                    .iter()
                    .position(|it| matches!(it, MenuItem::Action { id, .. } if id == "unpin_start"))
                {
                    items.insert(
                        unpin_idx,
                        MenuItem::action("move_down", i18n::tr("Move down"))
                            .with_enabled(pos + 1 < vis_pin_ids.len()),
                    );
                    items.insert(
                        unpin_idx,
                        MenuItem::action("move_up", i18n::tr("Move up")).with_enabled(pos > 0),
                    );
                }
            }
        }

        let light = Some(self.menu_light_flag());
        let Some(chosen) = self.popup_menu_at(&items, root_x, root_y, light) else {
            return;
        };

        if chosen == "open" {
            self.launch_app_by_id(app_id);
        } else if chosen == "run_admin" {
            self.last_action = format!("run_admin:{app_id}");
            let app_opt = self
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .or_else(|| self.pins.get(app_id))
                .cloned();
            self.hide();
            if !is_dryrun() {
                if let Some(app) = app_opt {
                    spawn_desktop_exec_as_admin(&app.exec, &app.workdir, app.terminal);
                }
            }
        } else if let Some(idx_s) = chosen.strip_prefix("act:") {
            if let Ok(idx) = idx_s.parse::<usize>() {
                if let Some(act) = app_actions.get(idx) {
                    let app_meta = self.apps.iter().find(|a| a.id == app_id).cloned();
                    self.last_action = format!("action:{app_id}:{}", act.name);
                    self.hide();
                    if !is_dryrun() {
                        let (wd, term) = app_meta
                            .map(|a| (a.workdir, a.terminal))
                            .unwrap_or_default();
                        spawn_desktop_exec(&act.exec, &wd, term);
                    }
                }
            }
        } else if chosen == "pin_start" {
            if !self.cfg.pinned.iter().any(|p| p == app_id) {
                self.cfg.pinned.push(app_id.to_string());
                self.persist_pins_and_folders();
                self.last_action = format!("pin:{app_id}");
                self.paint();
            }
        } else if chosen == "unpin_start" {
            self.cfg.pinned.retain(|p| p != app_id);
            for f in &mut self.cfg.pinned_folders {
                f.apps.retain(|a| a != app_id);
            }
            self.cfg.pinned_folders.retain(|f| !f.apps.is_empty());
            self.persist_pins_and_folders();
            self.last_action = format!("unpin:{app_id}");
            self.paint();
        } else if chosen == "move_up" {
            let np = move_pinned_by_delta(&self.cfg.pinned, &vis_pin_ids, app_id, -1);
            if np != self.cfg.pinned {
                self.cfg.pinned = np;
                self.persist_pins_and_folders();
                self.last_action = format!("reorder_pin:{app_id}");
                self.paint();
            }
        } else if chosen == "move_down" {
            let np = move_pinned_by_delta(&self.cfg.pinned, &vis_pin_ids, app_id, 1);
            if np != self.cfg.pinned {
                self.cfg.pinned = np;
                self.persist_pins_and_folders();
                self.last_action = format!("reorder_pin:{app_id}");
                self.paint();
            }
        } else if chosen == "move_front" {
            self.cfg.pinned =
                move_tile_to_front(&self.cfg.pinned, &self.cfg.pinned_folders, false, app_id);
            self.persist_pins_and_folders();
            self.paint();
        } else if chosen == "new_folder" {
            let suggested = suggest_folder_name(&[app_id.to_string()], &self.apps);
            let (np, nf, fid) = group_into_folder(
                &self.cfg.pinned,
                &self.cfg.pinned_folders,
                app_id,
                None,
                &suggested,
            );
            self.cfg.pinned = np;
            self.cfg.pinned_folders = nf;
            self.persist_pins_and_folders();
            self.open_folder_id = Some(fid);
            self.renaming_folder = true;
            self.folder_rename_buf = suggested;
            self.paint();
        } else if let Some(fid) = chosen.strip_prefix("add_folder:") {
            let (np, nf) =
                add_to_folder(&self.cfg.pinned, &self.cfg.pinned_folders, app_id, fid);
            self.cfg.pinned = np;
            self.cfg.pinned_folders = nf;
            self.persist_pins_and_folders();
            self.paint();
        } else if let Some(fid) = chosen.strip_prefix("rm_folder:") {
            let (np, nf) =
                remove_from_folder(&self.cfg.pinned, &self.cfg.pinned_folders, app_id, fid);
            self.cfg.pinned = np;
            self.cfg.pinned_folders = nf;
            self.persist_pins_and_folders();
            if !self.cfg.pinned_folders.iter().any(|f| f.id == fid) {
                self.open_folder_id = None;
            }
            self.paint();
        } else if chosen == "pin_taskbar" {
            self.last_action = format!("pin_taskbar:{app_id}");
            if let Some(app) = self
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .or_else(|| self.pins.get(app_id))
                .cloned()
            {
                self.hide();
                if !is_dryrun() && !paths::in_automation() {
                    let _ = paths::spawn_reaped(
                        Command::new("thanksos-taskbar")
                            .args(["--pin", &app.path.to_string_lossy()]),
                    );
                }
            }
        } else if chosen == "desktop_shortcut" {
            self.last_action = format!("desktop_shortcut:{app_id}");
            let app_opt = self
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .or_else(|| self.pins.get(app_id))
                .cloned();
            self.hide();
            if !is_dryrun() && !paths::in_automation() {
                if let Some(app) = app_opt {
                    let desktop_dir = home_dir().join("Desktop");
                    let _ = create_desktop_shortcut_in_dir(&desktop_dir, &app);
                }
            }
        } else if chosen == "open_loc" {
            self.last_action = format!("open_loc:{app_id}");
            if let Some(app) = self
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .or_else(|| self.pins.get(app_id))
                .cloned()
            {
                self.hide();
                if !is_dryrun() {
                    let target_file = if app.path.is_file() {
                        Some(app.path.clone())
                    } else {
                        // Fallback: resolve executable from Exec= line via PATH
                        let argv0 = catalog::split_exec_tokens(&app.exec)
                            .into_iter()
                            .next()
                            .unwrap_or_default();
                        let bin = argv0.as_str();
                        let p = PathBuf::from(bin);
                        if p.is_file() {
                            Some(p)
                        } else if !bin.is_empty() {
                            std::env::var_os("PATH").and_then(|pv| {
                                std::env::split_paths(&pv)
                                    .map(|d| d.join(bin))
                                    .find(|cand| cand.is_file())
                            })
                        } else {
                            None
                        }
                    };
                    if let Some(tf) = target_file {
                        let _ = paths::spawn_reaped(
                            Command::new("thanksos-explorer").arg("--select").arg(&tf),
                        );
                    } else if let Some(parent) = app.path.parent().filter(|p| p.is_dir()) {
                        let _ = paths::spawn_reaped(Command::new("thanksos-explorer").arg(parent));
                    }
                }
            }
        } else if chosen == "uninstall" {
            self.last_action = format!("uninstall:{app_id}");
            let app_name = self
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .or_else(|| self.pins.get(app_id))
                .map(|a| a.name.clone())
                .unwrap_or_else(|| app_id.strip_suffix(".desktop").unwrap_or(app_id).to_string());
            let _ = app_name;
            self.hide();
            if !is_dryrun() && !paths::in_automation() {
                let _ = paths::spawn_reaped(Command::new("thanksos-settings").arg("--control"));
            }
        }
    }

    fn open_folder_context_menu(&mut self, folder_id: &str, root_x: i32, root_y: i32) {
        let items = vec![
            MenuItem::action("open", i18n::tr("Open folder")),
            MenuItem::action("rename", i18n::tr("Rename folder")),
            MenuItem::action("move_front", i18n::tr("Move to front")),
            MenuItem::Separator,
            MenuItem::action("ungroup", i18n::tr("Ungroup folder")),
        ];
        let light = Some(self.menu_light_flag());
        let Some(chosen) = self.popup_menu_at(&items, root_x, root_y, light) else {
            return;
        };
        match chosen.as_str() {
            "open" => {
                self.open_folder_id = Some(folder_id.to_string());
                self.renaming_folder = false;
                self.paint();
            }
            "rename" => {
                let cur = self
                    .cfg
                    .pinned_folders
                    .iter()
                    .find(|f| f.id == folder_id)
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                self.open_folder_id = Some(folder_id.to_string());
                self.renaming_folder = true;
                self.folder_rename_buf = cur;
                self.paint();
            }
            "move_front" => {
                self.cfg.pinned =
                    move_tile_to_front(&self.cfg.pinned, &self.cfg.pinned_folders, true, folder_id);
                self.persist_pins_and_folders();
                self.paint();
            }
            "ungroup" => {
                let (np, nf) =
                    ungroup_folder(&self.cfg.pinned, &self.cfg.pinned_folders, folder_id);
                self.cfg.pinned = np;
                self.cfg.pinned_folders = nf;
                self.open_folder_id = None;
                self.persist_pins_and_folders();
                self.paint();
            }
            _ => {}
        }
    }

    fn open_search_context_menu(&mut self, root_x: i32, root_y: i32) {
        let has_sel = self.search_box.has_selection();
        let has_text = !self.search_box.is_empty();
        let can_paste = match (self.win, self.clipboard.as_ref()) {
            (Some(win), Some(clip)) => clip.has_owner(&self.conn, win),
            _ => false,
        };
        let items = vec![
            MenuItem::action("cut", i18n::t(MsgKey::Cut))
                .with_shortcut("Ctrl+X")
                .with_enabled(has_sel),
            MenuItem::action("copy", i18n::t(MsgKey::Copy))
                .with_shortcut("Ctrl+C")
                .with_enabled(has_sel),
            MenuItem::action("paste", i18n::t(MsgKey::Paste))
                .with_shortcut("Ctrl+V")
                .with_enabled(can_paste),
            MenuItem::Separator,
            MenuItem::action("select_all", i18n::t(MsgKey::SelectAll))
                .with_shortcut("Ctrl+A")
                .with_enabled(has_text),
        ];
        let light = Some(self.menu_light_flag());
        let Some(chosen) = self.popup_menu_at(&items, root_x, root_y, light) else {
            return;
        };
        match chosen.as_str() {
            "cut" => {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) = self.search_box.cut_text() {
                        clip.set_text(&self.conn, win, txt);
                        self.refresh_search();
                        self.paint();
                    }
                }
            }
            "copy" => {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) = self.search_box.copy_text() {
                        clip.set_text(&self.conn, win, txt);
                    }
                }
            }
            "paste" => {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) =
                        clip.read_text(&self.conn, win, false, Duration::from_millis(120))
                    {
                        let clean = sanitize_paste_text(&txt);
                        if !clean.is_empty() {
                            self.close_flyout();
                            self.search_box.replace_selection_or_insert(&clean);
                            self.refresh_search();
                            self.paint();
                        }
                    }
                }
            }
            "select_all" if self.search_box.select_all() => {
                self.paint();
            }
            _ => {}
        }
    }

    fn resolve_search_app_id(&self, hit: &SearchHit) -> Option<String> {
        if let Some(a) = self
            .apps
            .iter()
            .find(|a| a.id == hit.path_or_id || a.id.eq_ignore_ascii_case(&hit.path_or_id))
        {
            return Some(a.id.clone());
        }
        if self.pins.contains_key(&hit.path_or_id) {
            return Some(hit.path_or_id.clone());
        }
        if !hit.title.is_empty() {
            if let Some(a) = self
                .apps
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(&hit.title))
            {
                return Some(a.id.clone());
            }
        }
        None
    }

    fn open_file_context_menu(&mut self, path_str: &str, root_x: i32, root_y: i32) {
        let p = PathBuf::from(path_str);
        // Probe without touching a share.
        let is_dir = mounts::probe(&p).is_dir();
        let mut items = vec![MenuItem::action("open", i18n::t(MsgKey::Open))];
        if !is_dir {
            items.push(MenuItem::action("open_loc", i18n::tr("Open file location")));
        }
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("copy_path", i18n::tr("Copy path")));
        let light = Some(self.menu_light_flag());
        match self.popup_menu_at(&items, root_x, root_y, light).as_deref() {
            Some("open") => {
                if is_dir {
                    self.open_dir_external(p);
                } else {
                    self.open_path_external(path_str);
                }
            }
            Some("open_loc") => {
                self.last_action = format!("open_loc:{path_str}");
                self.hide();
                if !is_dryrun() {
                    if !matches!(mounts::probe(&p), mounts::Probe::Missing) {
                        let _ = paths::spawn_reaped(
                            Command::new("thanksos-explorer").arg("--select").arg(&p),
                        );
                    } else if let Some(parent) = p.parent().filter(|d| mounts::probe(d).is_dir()) {
                        let _ = paths::spawn_reaped(Command::new("thanksos-explorer").arg(parent));
                    }
                }
            }
            Some("copy_path") => {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    clip.set_text(&self.conn, win, path_str.to_string());
                }
            }
            _ => {}
        }
    }

    fn open_search_hit_context_menu(&mut self, hit: &SearchHit, root_x: i32, root_y: i32) {
        match hit.kind.as_str() {
            "app" => {
                if let Some(app_id) = self.resolve_search_app_id(hit) {
                    self.open_app_context_menu(&app_id, None, root_x, root_y);
                    return;
                }
                let items = vec![MenuItem::action("open", i18n::t(MsgKey::Open))];
                let light = Some(self.menu_light_flag());
                if self.popup_menu_at(&items, root_x, root_y, light).as_deref() == Some("open") {
                    self.execute_action(HitAction::LaunchSearch(hit.clone()), None);
                }
            }
            "file" | "folder" => {
                self.open_file_context_menu(&hit.path_or_id, root_x, root_y);
            }
            "calc" => {
                let items = vec![MenuItem::action("copy", i18n::tr("Copy result"))];
                let light = Some(self.menu_light_flag());
                if self.popup_menu_at(&items, root_x, root_y, light).as_deref() == Some("copy") {
                    if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                        clip.set_text(&self.conn, win, hit.path_or_id.clone());
                    }
                }
            }
            _ => {
                let mut items = vec![MenuItem::action("open", i18n::t(MsgKey::Open))];
                if !hit.path_or_id.is_empty() {
                    items.push(MenuItem::Separator);
                    items.push(MenuItem::action("copy", i18n::t(MsgKey::Copy)));
                }
                let light = Some(self.menu_light_flag());
                match self.popup_menu_at(&items, root_x, root_y, light).as_deref() {
                    Some("open") => {
                        self.execute_action(HitAction::LaunchSearch(hit.clone()), None);
                    }
                    Some("copy") => {
                        if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut())
                        {
                            clip.set_text(&self.conn, win, hit.path_or_id.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn handle_search_mouse_press(&mut self, mx: i32, my: i32, shift: bool) {
        self.close_flyout();
        self.renaming_folder = false;
        let idx = search_char_index_at_x(
            &self.search_box.text,
            &mut self.text_engine,
            &self.search_metrics,
            self.scale,
            mx,
        );
        let now = Instant::now();
        let max_dist = (6.0 * self.scale).round() as i32;
        let rapid = self
            .search_mouse
            .last_click_time
            .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(400))
            .unwrap_or(false)
            && (mx - self.search_mouse.last_click_pos.0).abs() <= max_dist
            && (my - self.search_mouse.last_click_pos.1).abs() <= max_dist;
        self.search_mouse.click_count = if rapid {
            match self.search_mouse.click_count {
                1 => 2,
                2 => 3,
                _ => 1,
            }
        } else {
            1
        };
        self.search_mouse.last_click_time = Some(now);
        self.search_mouse.last_click_pos = (mx, my);
        self.search_mouse.dragging = true;

        if shift && self.search_mouse.click_count == 1 {
            self.search_box.move_cursor(idx, true);
            self.search_mouse.drag_mode = Some(SearchDragMode::Char);
        } else {
            match self.search_mouse.click_count {
                1 => {
                    self.search_box.cursor = idx;
                    self.search_box.sel_anchor = Some(idx);
                    self.search_mouse.drag_mode = Some(SearchDragMode::Char);
                }
                2 => {
                    let (a, b) = self.search_box.word_bounds_at(idx);
                    self.search_box.select_word_at(idx);
                    self.search_mouse.drag_mode = Some(SearchDragMode::Word {
                        base_a: a,
                        base_b: b,
                    });
                }
                _ => {
                    self.search_box.select_all();
                    self.search_mouse.drag_mode = Some(SearchDragMode::All);
                }
            }
        }
        self.paint();
    }

    fn handle_search_mouse_drag(&mut self, mx: i32) {
        let Some(mode) = self.search_mouse.drag_mode else {
            return;
        };
        let idx = search_char_index_at_x(
            &self.search_box.text,
            &mut self.text_engine,
            &self.search_metrics,
            self.scale,
            mx,
        );
        let changed = match mode {
            SearchDragMode::Char => {
                if self.search_box.sel_anchor.is_none() {
                    self.search_box.sel_anchor = Some(self.search_box.cursor);
                }
                let c = self.search_box.cursor != idx;
                self.search_box.cursor = idx;
                c
            }
            SearchDragMode::Word { base_a, base_b } => {
                self.search_box.select_word_range(base_a, base_b, idx)
            }
            SearchDragMode::All => false,
        };
        if changed {
            self.paint();
        }
    }

    fn handle_search_mouse_release(&mut self) {
        self.search_mouse.dragging = false;
        self.search_mouse.drag_mode = None;
        if self.search_box.sel_anchor == Some(self.search_box.cursor) {
            self.search_box.sel_anchor = None;
        }
        if let Some(sel) = self.search_box.selected_text() {
            if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                clip.set_primary(&self.conn, win, sel);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Execution Helpers
    // -----------------------------------------------------------------------

    fn launch_app_by_id(&mut self, id: &str) {
        self.last_action = format!("launch:{id}");
        let app_opt = self
            .apps
            .iter()
            .find(|a| a.id == id)
            .or_else(|| self.pins.get(id))
            .cloned();
        self.hide();
        if !is_dryrun() {
            record_usage(id);
            if let Some(a) = app_opt {
                thanksos_common_rs::x11::notify_app_starting(thanksos_common_rs::x11::app_starting_timeout_ms(&a.exec));
                spawn_desktop_exec(&a.exec, &a.workdir, a.terminal);
            }
        }
    }

    fn open_path_external(&mut self, path: &str) {
        self.last_action = format!("open_path:{path}");
        self.hide();
        if !is_dryrun() {
            thanksos_common_rs::x11::notify_app_starting(6_000);
            let _ = paths::spawn_reaped(Command::new("xdg-open").arg(path));
        }
    }

    fn open_dir_external(&mut self, dir: PathBuf) {
        self.last_action = format!("open_dir:{}", dir.display());
        self.hide();
        if !is_dryrun() {
            thanksos_common_rs::x11::notify_app_starting(6_000);
            if paths::spawn_reaped(Command::new("thanksos-explorer").arg(&dir)).is_err() {
                let _ = paths::spawn_reaped(Command::new("xdg-open").arg(&dir));
            }
        }
    }

    fn sync_power_flyout_confirm_labels(&mut self) {
        let armed = self
            .power_confirm
            .armed_key(Instant::now())
            .map(str::to_string);
        if let Some(ref mut fly) = self.open_flyout {
            if matches!(fly.kind, FlyoutKind::Power { .. }) {
                for item in &mut fly.items {
                    if let Some(FlyoutAction::PowerAction(ref k)) = item.action {
                        if let Some(def) = POWER_DEFS.iter().find(|d| d.key == k.as_str()) {
                            let base = def.localized_label();
                            if armed.as_deref() == Some(k.as_str()) {
                                item.label = format!("{base}?");
                                item.danger = true;
                            } else {
                                item.label = base.to_string();
                                item.danger = false;
                            }
                        }
                    }
                }
            }
        }
    }

    fn execute_power(&mut self, key: &str) {
        if self.power_confirm.check_and_advance(key, Instant::now()) == PowerConfirmOutcome::Armed {
            self.last_action = format!("power_confirm:{key}");
            self.sync_power_flyout_confirm_labels();
            self.paint();
            if self.open_flyout.is_some() {
                self.paint_flyout_window();
            }
            return;
        }
        self.execute_power_confirmed(key);
    }

    fn execute_power_confirmed(&mut self, key: &str) {
        self.power_confirm.clear();
        self.last_action = format!("power:{key}");
        self.hide();
        if power_refused() {
            return;
        }
        if let Some(def) = POWER_DEFS.iter().find(|d| d.key == key) {
            match def.run {
                PowerRun::Leave(how) => {
                    let _ = session::leave_session(how);
                }
                PowerRun::Command(argv) => {
                    if let Some((cmd, args)) = argv.split_first() {
                        let _ = paths::spawn_reaped(Command::new(cmd).args(args));
                    }
                }
            }
        }
    }

    fn commit_folder_rename(&mut self) {
        if let Some(ref fid) = self.open_folder_id {
            let new_name = self.folder_rename_buf.trim().to_string();
            if !new_name.is_empty() {
                self.cfg.pinned_folders = rename_folder(&self.cfg.pinned_folders, fid, &new_name);
                self.persist_pins_and_folders();
            }
        }
        self.renaming_folder = false;
    }

    fn execute_action(&mut self, action: HitAction, _click_root: Option<(i32, i32)>) {
        if !matches!(action, HitAction::PowerMain)
            && self.power_confirm.clear() {
                self.sync_power_flyout_confirm_labels();
            }
        match action {
            HitAction::ToggleAllPrograms => {
                self.hover.disarm_all_programs();
                self.close_flyout();
                self.page = match self.page {
                    PageMode::Home => PageMode::AllPrograms,
                    PageMode::AllPrograms | PageMode::Search => {
                        self.search_box.clear();
                        self.search_hits.clear();
                        PageMode::Home
                    }
                };
                self.scroll_offset = 0;
                self.selected_idx = None;
                self.offscreen_selection = None;
                self.open_folder_id = None;
                self.paint();
            }
            HitAction::ToggleCategory(cat) => {
                self.close_flyout();
                if self.expanded_category.as_deref() == Some(cat.as_str()) {
                    self.expanded_category = None;
                } else {
                    self.expanded_category = Some(cat);
                }
                self.paint();
            }
            HitAction::OpenFolder(fid) => {
                self.close_flyout();
                let name = self
                    .cfg
                    .pinned_folders
                    .iter()
                    .find(|f| f.id == fid)
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                self.open_folder_id = Some(fid);
                self.renaming_folder = false;
                self.folder_rename_buf = name;
                self.hover_idx = None;
                self.selected_idx = None;
                self.paint();
            }
            HitAction::CloseFolder => {
                self.close_flyout();
                self.commit_folder_rename();
                self.open_folder_id = None;
                self.hover_idx = None;
                self.paint();
            }
            HitAction::UngroupFolder(fid) => {
                self.close_flyout();
                let (np, nf) = ungroup_folder(&self.cfg.pinned, &self.cfg.pinned_folders, &fid);
                self.cfg.pinned = np;
                self.cfg.pinned_folders = nf;
                self.open_folder_id = None;
                self.renaming_folder = false;
                self.persist_pins_and_folders();
                self.last_action = format!("ungroup:{fid}");
                self.paint();
            }
            HitAction::FocusFolderRename => {
                self.renaming_folder = true;
                self.paint();
            }
            HitAction::FocusSearch => {
                self.close_flyout();
                self.renaming_folder = false;
                self.search_box.collapse_to_end();
                self.paint();
            }
            HitAction::LaunchApp(id) => {
                self.launch_app_by_id(&id);
            }
            HitAction::LaunchSearch(hit) => {
                self.last_action = format!("search_launch:{}", hit.title);
                if !is_dryrun() && !hit.searchd_key.is_empty() {
                    let q = self.search_box.text.trim().to_string();
                    notify_searchd_opened(&hit.searchd_key, &hit.title, &q);
                }
                match hit.kind.as_str() {
                    "app" => {
                        let known_app = self.apps.iter().any(|a| a.id == hit.path_or_id)
                            || self.pins.contains_key(&hit.path_or_id);
                        if known_app {
                            self.launch_app_by_id(&hit.path_or_id);
                        } else if !hit.argv.is_empty() {
                            self.hide();
                            if !is_dryrun() {
                                if let Some((cmd, args)) = hit.argv.split_first() {
                                    if hit.terminal {
                                        let _ = paths::spawn_reaped(
                                            &mut catalog::terminal_command(cmd, args),
                                        );
                                    } else {
                                        let _ = paths::spawn_reaped(Command::new(cmd).args(args));
                                    }
                                }
                            }
                        } else {
                            self.launch_app_by_id(&hit.path_or_id);
                        }
                    }
                    "setting" | "command" => {
                        self.hide();
                        if !is_dryrun() {
                            if let Some((cmd, args)) = hit.argv.split_first() {
                                if hit.terminal {
                                    let _ = paths::spawn_reaped(
                                        &mut catalog::terminal_command(cmd, args),
                                    );
                                } else {
                                    let _ = paths::spawn_reaped(Command::new(cmd).args(args));
                                }
                            } else if hit.path_or_id.ends_with(".desktop") {
                                if let Some(a) = self
                                    .apps
                                    .iter()
                                    .find(|a| a.id == hit.path_or_id)
                                    .cloned()
                                {
                                    spawn_desktop_exec(&a.exec, &a.workdir, a.terminal);
                                }
                            }
                        }
                    }
                    "control" => {
                        let cp_cmd = if !hit.argv.is_empty() {
                            Some(hit.argv.clone())
                        } else {
                            self.control_panel_items
                                .iter()
                                .find(|c| c.id == hit.path_or_id)
                                .map(|c| c.cmd.clone())
                        };
                        self.hide();
                        if !is_dryrun() {
                            if let Some(cmd_vec) = cp_cmd {
                                if let Some((cmd, args)) = cmd_vec.split_first() {
                                    let _ = paths::spawn_reaped(Command::new(cmd).args(args));
                                }
                            }
                        }
                    }
                    "folder" => {
                        self.open_dir_external(PathBuf::from(&hit.path_or_id));
                    }
                    "calc" => {
                        if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut())
                        {
                            clip.set_text(&self.conn, win, hit.path_or_id.clone());
                        }
                        self.hide();
                    }
                    _ => {
                        self.open_path_external(&hit.path_or_id);
                    }
                }
            }
            HitAction::OpenLink(url) => {
                self.last_action = format!("open_link:{url}");
                self.hide();
                if !is_dryrun() {
                    let _ = paths::spawn_reaped(Command::new("xdg-open").arg(url));
                }
            }
            HitAction::AccountButton => {
                self.open_dir_external(home_dir());
            }
            HitAction::RightItem(label) => {
                let h = home_dir();
                match label.as_str() {
                    "user" => self.open_dir_external(h),
                    "Documents" => self.open_dir_external(xdg_user_dir("DOCUMENTS", "Documents")),
                    "Pictures" => self.open_dir_external(xdg_user_dir("PICTURES", "Pictures")),
                    "Videos" => self.open_dir_external(xdg_user_dir("VIDEOS", "Videos")),
                    "Downloads" => self.open_dir_external(xdg_user_dir("DOWNLOAD", "Downloads")),
                    "This PC" | "My PC" => {
                        self.last_action = "this_pc".into();
                        self.hide();
                        if !is_dryrun() {
                            let _ =
                                paths::spawn_reaped(Command::new("thanksos-explorer").arg("--computer"));
                        }
                    }
                    "Settings" => {
                        self.last_action = "settings".into();
                        self.hide();
                        if !is_dryrun() {
                            let _ = paths::spawn_reaped(&mut Command::new("thanksos-settings"));
                        }
                    }
                    "Control Panel" => {
                        self.last_action = "control_panel".into();
                        self.hide();
                        if !is_dryrun() {
                            let _ =
                                paths::spawn_reaped(Command::new("thanksos-settings").arg("--control"));
                        }
                    }
                    "Uninstall a program" => {
                        self.last_action = "programs".into();
                        self.hide();
                    }
                    "Run..." => {
                        self.last_action = "run".into();
                        self.hide();
                    }
                    _ => {
                        self.last_action = format!("right:{label}");
                        self.hide();
                    }
                }
            }
            HitAction::ControlPanelMenu => {
                // Clicking Control Panel itself launches Control Panel (matching Python 1:1);
                // hovering opens the live Control Panel flyout!
                self.last_action = "control_panel".into();
                self.hide();
                if !is_dryrun() {
                    let _ = paths::spawn_reaped(Command::new("thanksos-settings").arg("--control"));
                }
            }
            HitAction::PowerMain => {
                let key = self.cfg.power_button.clone();
                self.execute_power(&key);
            }
            HitAction::PowerMenu => {
                self.hover.pending = None;
                let excl = self.cfg.layout == MenuLayout::Classic;
                let kind = FlyoutKind::Power { exclude_main: excl };
                if self.open_flyout.as_ref().map(|f| &f.kind) == Some(&kind)
                    && self.cfg.layout == MenuLayout::Modern
                {
                    self.close_flyout();
                    self.paint();
                } else {
                    let anchor = self.anchor_for_action(|a| matches!(a, HitAction::PowerMenu));
                    self.open_flyout_for(kind, anchor, false, true);
                }
            }
            HitAction::Scrollbar => {}
        }
    }

    // -----------------------------------------------------------------------
    // Keyboard Handling (Physical Keys + US & Ukrainian Cyrillic + Clipboard)
    // -----------------------------------------------------------------------

    fn handle_key_press(&mut self, kc: u8, state: u16) -> bool {
        let shift = (state & 0x01) != 0;
        let ctrl = (state & 0x04) != 0;
        let alt = (state & 0x08) != 0;
        let g0 = self.phys_keys.group0_keysym(kc);

        // 0. Escape cancels any active drag, held mouse press, or armed power confirm first!
        if self.phys_keys.is_keycode(kc, XK_ESCAPE) {
            let mut cancelled = self.cancel_pointer_interaction();
            if self.power_confirm.clear() {
                self.sync_power_flyout_confirm_labels();
                cancelled = true;
            }
            if cancelled {
                self.paint();
                if self.open_flyout.is_some() {
                    self.paint_flyout_window();
                }
                return false;
            }
        }

        // 1. Folder Rename Input Mode
        if self.renaming_folder && self.open_folder_id.is_some() {
            if self.phys_keys.is_keycode(kc, XK_ESCAPE) {
                self.renaming_folder = false;
                self.paint();
                return false;
            }
            if self.phys_keys.is_keycode(kc, XK_RETURN) || self.phys_keys.is_keycode(kc, XK_KP_ENTER) {
                self.commit_folder_rename();
                self.paint();
                return false;
            }
            if self.phys_keys.is_keycode(kc, XK_BACKSPACE) {
                if ctrl {
                    self.folder_rename_buf.clear();
                } else {
                    self.folder_rename_buf.pop();
                }
                self.paint();
                return false;
            }
            if ctrl && !alt {
                if g0 == b'v' as u32 || g0 == b'V' as u32 {
                    if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                        if let Some(txt) = clip.read_text(&self.conn, win, false, Duration::from_millis(120)) {
                            let clean: String = txt.chars().filter(|c| !c.is_control()).take(48).collect();
                            self.folder_rename_buf.push_str(&clean);
                            self.paint();
                        }
                    }
                    return false;
                }
                if g0 == b'u' as u32 || g0 == b'U' as u32 {
                    self.folder_rename_buf.clear();
                    self.paint();
                    return false;
                }
            }
            if !ctrl && !alt {
                if let Some(ch) = self.kb_map.decode_char(kc, state) {
                    if self.folder_rename_buf.chars().count() < 48 {
                        self.folder_rename_buf.push(ch);
                        self.paint();
                    }
                }
            }
            return false;
        }

        // 1b. Open Flyout Keyboard Navigation (Escape / Left / Up / Down / Enter)
        if self.open_flyout.is_some() {
            if self.phys_keys.is_keycode(kc, XK_ESCAPE) || self.phys_keys.is_keycode(kc, XK_LEFT) {
                self.hover.pending = None;
                self.close_flyout();
                self.paint();
                return false;
            }
            if self.phys_keys.is_keycode(kc, XK_DOWN) {
                if let Some(ref mut fly) = self.open_flyout {
                    if fly.step_selection(true) {
                        self.paint_flyout_window();
                    }
                }
                return false;
            }
            if self.phys_keys.is_keycode(kc, XK_UP) {
                if let Some(ref mut fly) = self.open_flyout {
                    if fly.step_selection(false) {
                        self.paint_flyout_window();
                    }
                }
                return false;
            }
            if self.phys_keys.is_keycode(kc, XK_RETURN) || self.phys_keys.is_keycode(kc, XK_KP_ENTER) {
                let act = self
                    .open_flyout
                    .as_ref()
                    .and_then(|f| f.active_idx().and_then(|i| f.items.get(i)))
                    .filter(|it| it.is_selectable())
                    .and_then(|it| it.action.clone());
                if let Some(fa) = act {
                    self.execute_flyout_action(fa);
                    return !self.visible;
                }
            }
        }

        // 2. Escape: closes Folder Overlay first, then clears search, then hides menu
        if self.phys_keys.is_keycode(kc, XK_ESCAPE) {
            if self.open_folder_id.is_some() {
                self.open_folder_id = None;
                self.paint();
                return false;
            }
            if !self.search_box.is_empty() {
                self.search_box.clear();
                self.refresh_search();
                self.paint();
                return false;
            }
            self.hide_with_restore(true);
            return true;
        }

        // 3. Enter: activates selected item (or first search hit)
        if self.phys_keys.is_keycode(kc, XK_RETURN) || self.phys_keys.is_keycode(kc, XK_KP_ENTER) {
            if let Some(idx) = self.selected_idx {
                if let Some(hb) = self.hit_boxes.get(idx).cloned() {
                    self.execute_action(hb.action, None);
                    return !self.visible;
                }
            } else if let Some(act) = self.offscreen_selection.take() {
                self.execute_action(act, None);
                return !self.visible;
            } else if self.page == PageMode::Search && !self.search_hits.is_empty() {
                let hit = self.search_hits[0].clone();
                self.execute_action(HitAction::LaunchSearch(hit), None);
                return !self.visible;
            }
            return false;
        }

        // 4. Arrow / Tab / Home / End Navigation
        if self.cfg.layout == MenuLayout::Classic
            && (self.phys_keys.is_keycode(kc, XK_DOWN)
                || self.phys_keys.is_keycode(kc, XK_TAB)
                || self.phys_keys.is_keycode(kc, XK_UP))
        {
            let down = !self.phys_keys.is_keycode(kc, XK_UP);
            self.classic_keyboard_step(down);
            return false;
        }
        if self.phys_keys.is_keycode(kc, XK_DOWN)
            || self.phys_keys.is_keycode(kc, XK_TAB)
            || self.phys_keys.is_keycode(kc, XK_UP)
        {
            let down = !self.phys_keys.is_keycode(kc, XK_UP);
            let is_tab = self.phys_keys.is_keycode(kc, XK_TAB);
            self.modern_keyboard_step(down, is_tab);
            return false;
        }

        // Search box cursor & selection navigation (Home / End, or Left / Right when search has text)
        if self.phys_keys.is_keycode(kc, XK_HOME) || self.phys_keys.is_keycode(kc, XK_END) {
            if !self.search_box.is_empty() {
                let sym = if self.phys_keys.is_keycode(kc, XK_HOME) {
                    XK_HOME
                } else {
                    XK_END
                };
                if self.search_box.apply_key(sym, None, ctrl, shift, alt)
                    != SearchEditEffect::Unchanged
                {
                    self.paint();
                }
            }
            return false;
        }
        if self.phys_keys.is_keycode(kc, XK_RIGHT) {
            if !self.search_box.is_empty() {
                if self.search_box.apply_key(XK_RIGHT, None, ctrl, shift, alt)
                    != SearchEditEffect::Unchanged
                {
                    self.paint();
                }
                return false;
            }
            if self.cfg.layout == MenuLayout::Classic {
                if let Some(idx) = self.selected_idx.or(self.hover_idx) {
                    if let Some(hb) = self.hit_boxes.get(idx).cloned() {
                        if let Some(HoverTrigger::Flyout(kind)) = Self::hover_trigger_for_action(
                            self.cfg.layout,
                            self.page,
                            self.search_box.is_empty(),
                            &self.apps,
                            &hb.action,
                        ) {
                            let anchor = [
                                self.win_rect[0] + hb.x,
                                self.win_rect[1] + hb.y,
                                hb.w,
                                hb.h,
                            ];
                            self.hover.pending = None;
                            self.open_flyout_for(kind, anchor, true, true);
                            return false;
                        }
                    }
                }
            } else if self.cfg.layout == MenuLayout::Modern && !self.hit_boxes.is_empty() {
                self.modern_keyboard_horiz(true);
            }
            return false;
        }
        if self.phys_keys.is_keycode(kc, XK_LEFT) {
            if !self.search_box.is_empty() {
                if self.search_box.apply_key(XK_LEFT, None, ctrl, shift, alt)
                    != SearchEditEffect::Unchanged
                {
                    self.paint();
                }
                return false;
            }
            if self.cfg.layout == MenuLayout::Modern && !self.hit_boxes.is_empty() {
                self.modern_keyboard_horiz(false);
            }
            return false;
        }

        // 5. Backspace / Delete (including Ctrl+Backspace & Ctrl+Delete — handled BEFORE ctrl catch-all!)
        if self.phys_keys.is_keycode(kc, XK_BACKSPACE) || self.phys_keys.is_keycode(kc, XK_DELETE) {
            let sym = if self.phys_keys.is_keycode(kc, XK_BACKSPACE) {
                XK_BACKSPACE
            } else {
                XK_DELETE
            };
            if self.search_box.apply_key(sym, None, ctrl, shift, alt)
                == SearchEditEffect::TextChanged
            {
                self.close_flyout();
                self.refresh_search();
                self.paint();
            }
            return false;
        }

        // 6. Select-All & Clipboard shortcuts (Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V / Ctrl+U) — physical keycode safe!
        if ctrl && !alt {
            if g0 == b'a' as u32 || g0 == b'A' as u32 {
                if self.search_box.select_all() {
                    self.paint();
                }
                return false;
            }
            if g0 == b'v' as u32 || g0 == b'V' as u32 {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) = clip.read_text(&self.conn, win, false, Duration::from_millis(120)) {
                        let clean = sanitize_paste_text(&txt);
                        if !clean.is_empty() {
                            self.close_flyout();
                            self.search_box.replace_selection_or_insert(&clean);
                            self.refresh_search();
                            self.paint();
                        }
                    }
                }
                return false;
            }
            if g0 == b'c' as u32 || g0 == b'C' as u32 {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) = self.search_box.copy_text() {
                        clip.set_text(&self.conn, win, txt);
                    }
                }
                return false;
            }
            if g0 == b'x' as u32 || g0 == b'X' as u32 {
                if let (Some(win), Some(ref mut clip)) = (self.win, self.clipboard.as_mut()) {
                    if let Some(txt) = self.search_box.cut_text() {
                        clip.set_text(&self.conn, win, txt);
                        self.refresh_search();
                        self.paint();
                    }
                }
                return false;
            }
            if g0 == b'u' as u32 || g0 == b'U' as u32 {
                if self.search_box.clear() {
                    self.refresh_search();
                    self.paint();
                }
                return false;
            }
            return false;
        }

        // 7. Live US + Ukrainian Cyrillic Instant Search Typing (replaces active selection!)
        if !ctrl && !alt {
            if let Some(ch) = self.kb_map.decode_char(kc, state) {
                if self.search_box.apply_key(g0, Some(ch), false, shift, false)
                    == SearchEditEffect::TextChanged
                {
                    self.close_flyout();
                    self.hover.pending = None;
                    self.refresh_search();
                    self.paint();
                }
            }
        }
        false
    }

    // -----------------------------------------------------------------------
    // Drag-to-Reorder & Drag-to-Group Evaluation (Modern Grid)
    // -----------------------------------------------------------------------

    /// Classic Up / Down / Tab: move between visible, selectable rows and scroll the list when
    /// the selection leaves its first / last visible row.
    fn classic_keyboard_step(&mut self, down: bool) {
        self.offscreen_selection = None;
        let rows = classic_list_row_count(&self.hit_boxes);
        let cur = self.selected_idx;
        let can_scroll_down = self
            .scrollbar
            .map(|sb| (self.scroll_offset as i32) < sb.max_scroll)
            .unwrap_or(false);
        let at_last_row = rows > 0 && cur == Some(rows - 1);
        let at_first_row = rows > 0 && cur == Some(0);
        if (down && at_last_row && can_scroll_down) || (!down && at_first_row && self.scroll_offset > 0)
        {
            let cur_action = cur
                .and_then(|i| self.hit_boxes.get(i))
                .map(|b| b.action.clone());
            // Scroll one row at a time until a different item enters the edge slot
            // (group headers in search results occupy rows without hit boxes).
            loop {
                let max = self.scrollbar.map(|sb| sb.max_scroll.max(0) as usize).unwrap_or(0);
                if down {
                    if self.scroll_offset >= max {
                        break;
                    }
                    self.scroll_offset += 1;
                } else {
                    if self.scroll_offset == 0 {
                        break;
                    }
                    self.scroll_offset -= 1;
                }
                self.render_frame_only();
                let rows_now = classic_list_row_count(&self.hit_boxes);
                if rows_now == 0 {
                    break;
                }
                let edge = if down { rows_now - 1 } else { 0 };
                let differs = match (&cur_action, self.hit_boxes.get(edge)) {
                    (Some(a), Some(b)) => !same_hit_action(a, &b.action),
                    _ => true,
                };
                if differs {
                    self.selected_idx = Some(edge);
                    break;
                }
            }
            self.paint();
            return;
        }
        let candidates = classic_nav_candidates(&self.hit_boxes);
        let next = classic_nav_step(&candidates, cur, down);
        if next != self.selected_idx {
            self.selected_idx = next;
            self.paint();
        }
    }

    /// Modern Up / Down / Tab: skip non-content chrome (`FocusSearch`, `Scrollbar`, header `Back`
    /// buttons, folder scrims, footer) and auto-scroll `scroll_offset` to keep the highlighted item
    /// inside the viewport!
    fn modern_keyboard_step(&mut self, down: bool, is_tab: bool) {
        self.offscreen_selection = None;
        let open_folder = self.open_folder_id.is_some();
        let candidates = modern_nav_candidates(&self.hit_boxes, self.page, open_folder);
        if candidates.is_empty() {
            return;
        }
        let cur = self.selected_idx.filter(|i| candidates.contains(i));
        let can_scroll_down = self
            .scrollbar
            .map(|sb| (self.scroll_offset as i32) < sb.max_scroll)
            .unwrap_or(false);

        // Modern Home (no open folder): Pinned Grid
        if self.page == PageMode::Home && !open_folder {
            let cols = self.cfg.modern_spec().cols.max(1);
            let grid_cands: Vec<usize> = candidates
                .iter()
                .copied()
                .filter(|&i| self.hit_boxes.get(i).and_then(|b| b.tile_idx).is_some())
                .collect();

            if is_tab {
                if down && cur == grid_cands.last().copied() && can_scroll_down {
                    self.scroll_offset += 1;
                    self.render_frame_only();
                    let next_grid: Vec<usize> =
                        modern_nav_candidates(&self.hit_boxes, self.page, false)
                            .into_iter()
                            .filter(|&i| self.hit_boxes.get(i).and_then(|b| b.tile_idx).is_some())
                            .collect();
                    if let Some(&last_row_first) = next_grid
                        .get(next_grid.len().saturating_sub(cols))
                        .or_else(|| next_grid.last())
                    {
                        self.selected_idx = Some(last_row_first);
                    }
                    self.paint();
                    return;
                }
                let next = classic_nav_step(&candidates, cur, down);
                if next != self.selected_idx {
                    self.selected_idx = next;
                    self.paint();
                }
                return;
            }

            let Some(c_idx) = cur else {
                self.selected_idx = Some(if down {
                    candidates[0]
                } else {
                    *candidates.last().unwrap()
                });
                self.paint();
                return;
            };

            if let Some(gpos) = grid_cands.iter().position(|&i| i == c_idx) {
                let col = gpos % cols;
                if down {
                    if gpos + cols < grid_cands.len() {
                        self.selected_idx = Some(grid_cands[gpos + cols]);
                        self.paint();
                    } else if can_scroll_down {
                        self.scroll_offset += 1;
                        self.render_frame_only();
                        let next_grid: Vec<usize> =
                            modern_nav_candidates(&self.hit_boxes, self.page, false)
                                .into_iter()
                                .filter(|&i| {
                                    self.hit_boxes.get(i).and_then(|b| b.tile_idx).is_some()
                                })
                                .collect();
                        if !next_grid.is_empty() {
                            let last_row_start = ((next_grid.len() - 1) / cols) * cols;
                            let target = (last_row_start + col).min(next_grid.len() - 1);
                            self.selected_idx = Some(next_grid[target]);
                        }
                        self.paint();
                    } else if gpos + 1 < grid_cands.len() {
                        self.selected_idx = Some(*grid_cands.last().unwrap());
                        self.paint();
                    }
                } else if gpos >= cols {
                    self.selected_idx = Some(grid_cands[gpos - cols]);
                    self.paint();
                } else if self.scroll_offset > 0 {
                    self.scroll_offset -= 1;
                    self.render_frame_only();
                    let next_grid: Vec<usize> =
                        modern_nav_candidates(&self.hit_boxes, self.page, false)
                            .into_iter()
                            .filter(|&i| self.hit_boxes.get(i).and_then(|b| b.tile_idx).is_some())
                            .collect();
                    if !next_grid.is_empty() {
                        self.selected_idx = Some(next_grid[col.min(next_grid.len() - 1)]);
                    }
                    self.paint();
                }
                return;
            }

        }

        // Scrollable vertical lists (`AllPrograms`, `Search`) and Folder Overlay
        let at_last = cur == candidates.last().copied();
        let at_first = cur == candidates.first().copied();
        if !open_folder
            && ((down && at_last && can_scroll_down) || (!down && at_first && self.scroll_offset > 0))
        {
            let cur_action = cur
                .and_then(|i| self.hit_boxes.get(i))
                .map(|b| b.action.clone());
            loop {
                let max = self
                    .scrollbar
                    .map(|sb| sb.max_scroll.max(0) as usize)
                    .unwrap_or(0);
                if down {
                    if self.scroll_offset >= max {
                        break;
                    }
                    self.scroll_offset += 1;
                } else {
                    if self.scroll_offset == 0 {
                        break;
                    }
                    self.scroll_offset -= 1;
                }
                self.render_frame_only();
                let cands_now = modern_nav_candidates(&self.hit_boxes, self.page, false);
                if cands_now.is_empty() {
                    break;
                }
                let edge = if down {
                    *cands_now.last().unwrap()
                } else {
                    cands_now[0]
                };
                let differs = match (&cur_action, self.hit_boxes.get(edge)) {
                    (Some(a), Some(b)) => !same_hit_action(a, &b.action),
                    _ => true,
                };
                if differs {
                    self.selected_idx = Some(edge);
                    break;
                }
            }
            self.paint();
            return;
        }

        let next = classic_nav_step(&candidates, cur, down);
        if next != self.selected_idx {
            self.selected_idx = next;
            self.paint();
        }
    }

    fn modern_keyboard_horiz(&mut self, right: bool) {
        let open_folder = self.open_folder_id.is_some();
        let candidates = modern_nav_candidates(&self.hit_boxes, self.page, open_folder);
        if candidates.is_empty() {
            return;
        }
        let cur = self.selected_idx.filter(|i| candidates.contains(i));
        let next = classic_nav_step(&candidates, cur, right);
        if next != self.selected_idx {
            self.selected_idx = next;
            self.offscreen_selection = None;
            self.paint();
        }
    }

    fn evaluate_grid_drag(&mut self, mx: i32, my: i32) {
        let Some(ref mut drag) = self.grid_drag else {
            return;
        };
        drag.group_target = None;
        drag.insert_before = None;
        let src_idx = drag.press_tile;
        let src_is_app = matches!(self.modern_tiles.get(src_idx), Some(ModernTileEntry::App(_)));
        let (group, insert) =
            grid_drop_target(&self.hit_boxes, src_idx, src_is_app, self.scale, mx, my);
        drag.group_target = group;
        drag.insert_before = insert;
    }

    fn finish_grid_drag(&mut self, mx: i32, my: i32) {
        self.evaluate_grid_drag(mx, my);
        let Some(drag) = self.grid_drag.take() else {
            return;
        };
        if !drag.dragging {
            return;
        }
        if let Some(tgt_idx) = drag.group_target {
            if let (Some(ModernTileEntry::App(src_id)), Some(tgt)) = (
                self.modern_tiles.get(drag.press_tile).cloned(),
                self.modern_tiles.get(tgt_idx).cloned(),
            ) {
                match tgt {
                    ModernTileEntry::Folder { id, .. } => {
                        let (np, nf) =
                            add_to_folder(&self.cfg.pinned, &self.cfg.pinned_folders, &src_id, &id);
                        self.cfg.pinned = np;
                        self.cfg.pinned_folders = nf;
                        self.persist_pins_and_folders();
                    }
                    ModernTileEntry::App(tgt_id) => {
                        let suggested =
                            suggest_folder_name(&[tgt_id.clone(), src_id.clone()], &self.apps);
                        let (np, nf, fid) = group_into_folder(
                            &self.cfg.pinned,
                            &self.cfg.pinned_folders,
                            &src_id,
                            Some(&tgt_id),
                            &suggested,
                        );
                        self.cfg.pinned = np;
                        self.cfg.pinned_folders = nf;
                        self.persist_pins_and_folders();
                        self.open_folder_id = Some(fid);
                        self.renaming_folder = true;
                        self.folder_rename_buf = suggested;
                    }
                }
                self.paint();
                return;
            }
        }
        if let Some(ins_idx) = drag.insert_before {
            let np = reorder_tile(
                &self.cfg.pinned,
                &self.cfg.pinned_folders,
                &self.modern_tiles,
                drag.press_tile,
                ins_idx,
            );
            if np != self.cfg.pinned {
                self.cfg.pinned = np;
                self.persist_pins_and_folders();
                self.last_action = format!("reorder_tile:{}", drag.press_tile);
            }
        }
        self.paint();
    }

    // -----------------------------------------------------------------------
    // Status Map & Daemon Event Loop
    // -----------------------------------------------------------------------

    fn state_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("app".into(), json!(APP));
        m.insert("open".into(), json!(self.visible));
        m.insert("layout".into(), json!(self.cfg.layout.as_str()));
        m.insert("size_preset".into(), json!(self.cfg.size.as_str()));
        m.insert("size".into(), json!(self.cfg.size.as_str()));
        m.insert("corner_radius".into(), json!(self.cfg.corner_radius));
        m.insert("hover_ms".into(), json!(self.cfg.hover_ms));
        m.insert(
            "page".into(),
            json!(match self.page {
                PageMode::Home => "home",
                PageMode::AllPrograms => "all_programs",
                PageMode::Search => "search",
            }),
        );
        m.insert("open_folder".into(), json!(self.open_folder_id));
        m.insert(
            "open_flyout".into(),
            json!(self.open_flyout.as_ref().map(|f| f.kind.key_name())),
        );
        m.insert(
            "flyout_rect".into(),
            json!(self.open_flyout.as_ref().map(|f| f.rect)),
        );
        m.insert(
            "flyout_hovered".into(),
            json!(self.open_flyout.as_ref().and_then(|f| f.hovered_idx)),
        );
        m.insert(
            "flyout_items".into(),
            json!(self.open_flyout.as_ref().map(|f| f.items.len()).unwrap_or(0)),
        );
        m.insert("pinned".into(), json!(self.cfg.pinned));
        m.insert("all_order".into(), json!(self.cfg.all_order));
        m.insert(
            "pinned_folders_count".into(),
            json!(self.cfg.pinned_folders.len()),
        );
        m.insert("rect".into(), json!(self.win_rect));
        m.insert("apps_count".into(), json!(self.apps.len()));
        m.insert("catalog_reloads".into(), json!(self.catalog_reloads));
        m.insert("search_hits".into(), json!(self.search_hits.len()));
        m.insert(
            "search_from_searchd".into(),
            json!(self.search_hits.iter().any(|h| h.from_searchd)),
        );
        m.insert("search_query".into(), json!(self.search_box.text));
        m.insert(
            "last_open_ms".into(),
            json!((self.last_open_ms * 100.0).round() / 100.0),
        );
        m.insert("last_action".into(), json!(self.last_action));
        // No user name or absolute paths in status output; it gets pasted into bug reports.
        m.insert("display".into(), json!(env::var("DISPLAY").unwrap_or_default()));
        m.insert("config_present".into(), json!(config_path().is_file()));
        m.insert("theme".into(), json!(self.theme_mode.as_str()));
        m.insert("ui_style".into(), json!(self.ui_style.as_str()));
        m.insert("smoothing".into(), json!(self.smoothing.as_str()));
        m
    }

    fn apply_config_updates(&mut self, updates: Vec<(String, Value)>) {
        let mut patch = Map::new();
        for (k, v) in updates {
            // Sync canonical & alias keys bidirectionally
            if k == "size_preset" || k == "size" {
                if let Some(s) = v.as_str() {
                    let preset = match s {
                        "compact" => SizePreset::Compact,
                        "large" => SizePreset::Large,
                        _ => SizePreset::Normal,
                    };
                    let cp = classic_preset_spec(preset);
                    patch.insert("size_preset".into(), json!(preset.as_str()));
                    patch.insert("size".into(), json!(preset.as_str()));
                    patch.insert("width".into(), json!(cp.width));
                    patch.insert("right_width".into(), json!(cp.right_width));
                    patch.insert("height".into(), json!(cp.height));
                    patch.insert("row_height".into(), json!(cp.row_height));
                    patch.insert("icon_size".into(), json!(cp.icon_size));
                    patch.insert("font_px".into(), json!(cp.font_px));
                }
            } else {
                patch.insert(k, v);
            }
        }
        for (k, v) in &patch {
            self.raw_cfg.insert(k.clone(), v.clone());
        }
        let _ = config::merge_write(&config_path(), &patch, &[], false);
        self.cfg = MenuSettings::from_raw(&self.raw_cfg, &self.table);
        if let Some(ov) = self.layout_override {
            self.cfg.layout = ov;
        }
        self.rebuild_modern_tiles();
        if self.visible {
            self.reposition_and_paint();
        }
    }

    fn pin_dropped_paths(&mut self, paths: &[PathBuf]) {
        let added = pin_paths_into_list(paths, &mut self.cfg.pinned);
        if !added.is_empty() {
            self.pins = load_pins();
            self.persist_pins_and_folders();
            self.last_action = format!("xdnd_pin:{}", added.join(","));
            self.drag_no_grab = false;
            if self.visible {
                self.paint();
            }
        }
    }

    fn apply_pointer_motion(&mut self, rx: i32, ry: i32) {
        if !self.visible {
            return;
        }
        let mx = rx - self.win_rect[0];
        let my = ry - self.win_rect[1];
        self.last_pointer = if mx >= 0 && my >= 0 && mx < self.win_rect[2] && my < self.win_rect[3]
        {
            Some((mx, my))
        } else {
            None
        };
        if let Some(grab) = self.dragging_scrollbar {
            if let Some(sb) = self.scrollbar {
                let ns = sb.drag_scroll(my, grab).clamp(0, sb.max_scroll) as usize;
                self.scroll_list_to(ns);
            }
            return;
        }
        if self.search_mouse.dragging {
            self.handle_search_mouse_drag(mx);
            return;
        }
        if self
            .open_flyout
            .as_ref()
            .and_then(|f| f.pressed_idx)
            .is_some()
        {
            let mut repaint_fly = false;
            if let Some(ref mut fly) = self.open_flyout {
                let new_hov = if fly.contains_root(rx, ry) {
                    fly.hit_test_root(rx, ry)
                } else {
                    None
                };
                if fly.hovered_idx != new_hov {
                    fly.hovered_idx = new_hov;
                    repaint_fly = true;
                }
            }
            if repaint_fly {
                self.paint_flyout_window();
            }
            return;
        }
        if self.grid_drag.is_some() {
            let mut entered_drag = false;
            let mut is_dragging = false;
            if let Some(ref mut drag) = self.grid_drag {
                let dist = (mx - drag.press_x).abs() + (my - drag.press_y).abs();
                if !drag.dragging && dist >= drag_threshold_px(self.scale) {
                    drag.dragging = true;
                    entered_drag = true;
                }
                is_dragging = drag.dragging;
            }
            if entered_drag {
                self.close_flyout();
                self.hover.pending = None;
                self.hover_idx = None;
                if let (Some(w), Some(ref mut cm)) = (self.win, self.cursors.as_mut()) {
                    cm.set(&self.conn, w, CursorKind::Grabbing);
                }
            }
            if is_dragging {
                self.evaluate_grid_drag(mx, my);
                self.paint();
            } else {
                let in_main = mx >= 0 && my >= 0 && mx < self.win_rect[2] && my < self.win_rect[3];
                let press_idx = self.grid_drag.as_ref().map(|d| d.press_hit_idx);
                // While the button is held, only the pressed tile may light up.
                let new_hov = if in_main {
                    topmost_hit_at(&self.hit_boxes, mx, my).filter(|&i| Some(i) == press_idx)
                } else {
                    None
                };
                if self.hover_idx != new_hov {
                    self.hover_idx = new_hov;
                    self.paint();
                }
            }
            return;
        }
        if self.pointer.is_active() {
            let (repaint_drag, entered_drag, new_hov) =
                self.pointer
                    .motion(&self.hit_boxes, self.win_rect, self.scale, mx, my);
            if entered_drag {
                self.close_flyout();
                self.hover.pending = None;
                self.hover_idx = None;
                if let (Some(w), Some(ref mut cm)) = (self.win, self.cursors.as_mut()) {
                    cm.set(&self.conn, w, CursorKind::Grabbing);
                }
            }
            if self.pointer.is_dragging() {
                if repaint_drag {
                    self.paint();
                }
            } else if self.hover_idx != new_hov {
                self.hover_idx = new_hov;
                self.paint();
            }
            return;
        }

        let in_fly = self
            .open_flyout
            .as_ref()
            .map(|f| f.contains_root(rx, ry))
            .unwrap_or(false);
        if in_fly {
            if let (Some(fw), Some(ref mut cm)) = (self.flyout_win, self.cursors.as_mut()) {
                cm.set(&self.conn, fw, CursorKind::Arrow);
            }
        } else if mx >= 0 && my >= 0 && mx < self.win_rect[2] && my < self.win_rect[3] {
            self.update_cursor_for_pos(mx, my);
        }

        let layout = self.cfg.layout;
        let page = self.page;
        let search_empty = self.search_box.is_empty();
        let hover_ms = self.cfg.hover_ms.max(0) as u64;
        let apps = &self.apps;
        let eff = self.hover.on_pointer_motion(
            rx,
            ry,
            Instant::now(),
            layout,
            hover_ms,
            self.win_rect,
            &self.hit_boxes,
            &mut self.hover_idx,
            &mut self.open_flyout,
            |hb| Self::hover_trigger_for_action(layout, page, search_empty, apps, &hb.action),
        );
        if eff.repaint_main {
            self.paint();
        }
        if eff.repaint_flyout {
            self.paint_flyout_window();
        }
    }

    fn drain_x11_events(
        &mut self,
        active_grab: &mut ActiveInputGrab<'_>,
        last_grab_attempt: &mut Option<Instant>,
    ) {
        // Coalesce rapid MotionNotify events in root coordinates for zero-flicker 160 Hz hover/drag
        // across BOTH the main Start Menu window and any open flyout popup window!
        let mut pending_motion_root: Option<(i32, i32)> = None;
        let mut pending_expose_main = false;
        let mut pending_expose_flyout = false;

        loop {
            let ev = match self.conn.poll_for_event() {
                Ok(Some(ev)) => ev,
                Ok(None) => break,
                Err(e) => {
                    // x11rb reports EOF / I/O errors on every later call too: never retry.
                    self.mark_x_conn_lost(&e.to_string());
                    break;
                }
            };
            match ev {
                Event::MappingNotify(_) => {
                    self.phys_keys = PhysicalKeys::from_connection(&self.conn);
                    self.kb_map.reload(&self.conn);
                }
                // An XKB-aware client gets XKB NewKeyboard/Map notifies instead of MappingNotify.
                ref ev if thanksos_common_rs::xkb::is_keymap_change_event(ev, self.xkb_event) => {
                    self.phys_keys = PhysicalKeys::from_connection(&self.conn);
                    self.kb_map.reload(&self.conn);
                }
                Event::SelectionRequest(req) => {
                    if let Some(ref mut clip) = self.clipboard {
                        clip.handle_selection_request(&self.conn, &req);
                    }
                }
                Event::SelectionClear(sc) => {
                    if let Some(ref mut clip) = self.clipboard {
                        clip.handle_selection_clear(&sc);
                    }
                }
                Event::ClientMessage(cm) => {
                    if let Some(w) = self.win {
                        if cm.window == w {
                            if let Some(ref mut xd) = self.xdnd {
                                match xd.handle_client_message(&self.conn, w, &cm) {
                                    XdndEvent::Hover { .. } => {
                                        if !self.xdnd_hovering {
                                            self.xdnd_hovering = true;
                                            if self.visible {
                                                self.paint();
                                            }
                                        }
                                    }
                                    XdndEvent::Leave => {
                                        if self.xdnd_hovering {
                                            self.xdnd_hovering = false;
                                            if self.visible {
                                                self.paint();
                                            }
                                        }
                                    }
                                    XdndEvent::DropRequested => {
                                        self.xdnd_hovering = false;
                                    }
                                    XdndEvent::None => {}
                                }
                            }
                        }
                    }
                }
                Event::SelectionNotify(sn) => {
                    if let Some(w) = self.win {
                        if sn.requestor == w {
                            let dropped = self
                                .xdnd
                                .as_mut()
                                .and_then(|xd| xd.handle_selection_notify(&self.conn, w, &sn));
                            if let Some(paths) = dropped {
                                self.pin_dropped_paths(&paths);
                            }
                        }
                    }
                }
                Event::Expose(ex) if self.visible => {
                    if Some(ex.window) == self.flyout_win && self.open_flyout.is_some() {
                        pending_expose_flyout = true;
                    } else if ex.count == 0 {
                        pending_expose_main = true;
                    }
                }
                // Never dismiss on FocusOut (especially during the 200 ms launch grace window
                // or grab/submenu transitions): override-redirect Start Menu dismisses on Esc,
                // app launch, or click outside bounds after the grace window.
                Event::PropertyNotify(pn) if pn.window == self.root_win => {
                    if pn.atom == self.atom_fs_active && self.atom_fs_active != 0 {
                        self.fullscreen_active =
                            glass::is_fullscreen_active(&self.conn, self.root_win);
                    } else if (pn.atom == self.atom_glass_gen || pn.atom == self.atom_blur_seq)
                        && self.visible
                        && self.glass_cache.is_active()
                    {
                        self.glass_coalescer.on_property_notify(
                            pn.atom == self.atom_glass_gen,
                            pn.atom == self.atom_blur_seq,
                        );
                    }
                }
                Event::FocusOut(_) => {}
                Event::LeaveNotify(ln) if self.visible => {
                    let rx = ln.root_x as i32;
                    let ry = ln.root_y as i32;
                    let in_fly = self
                        .open_flyout
                        .as_ref()
                        .map(|f| f.contains_root(rx, ry))
                        .unwrap_or(false);
                    let in_main = rx >= self.win_rect[0]
                        && rx < self.win_rect[0] + self.win_rect[2]
                        && ry >= self.win_rect[1]
                        && ry < self.win_rect[1] + self.win_rect[3];
                    if !in_fly && !in_main {
                        self.last_pointer = None;
                        let mut rep_main = false;
                        if self.hover_idx.take().is_some() {
                            rep_main = true;
                        }
                        if self.hover.active_tooltip.take().is_some() {
                            rep_main = true;
                        }
                        self.hover.tooltip_hover = None;
                        self.hover.all_programs_armed = true;
                        if rep_main {
                            self.paint();
                        }
                        if let Some(ref mut fly) = self.open_flyout {
                            if fly.hovered_idx.take().is_some() {
                                self.paint_flyout_window();
                            }
                        }
                    }
                }
                Event::KeyPress(kp) if self.visible => {
                    if let Some((px, py)) = pending_motion_root.take() {
                        self.apply_pointer_motion(px, py);
                    }
                    if self.handle_key_press(kp.detail, u16::from(kp.state)) {
                        active_grab.release_all();
                        *last_grab_attempt = None;
                    }
                }
                Event::MotionNotify(mn) if self.visible => {
                    pending_motion_root = Some((mn.root_x as i32, mn.root_y as i32));
                }
                Event::ButtonRelease(br) if self.visible && br.detail == 1 => {
                    if let Some((px, py)) = pending_motion_root.take() {
                        self.apply_pointer_motion(px, py);
                    }
                    if self.dragging_scrollbar.take().is_some() {
                        self.paint();
                        continue;
                    }
                    let has_flyout_press = self
                        .open_flyout
                        .as_ref()
                        .and_then(|f| f.pressed_idx)
                        .is_some();
                    // Ignore stray launch double-click release when no drag/click began inside menu
                    if self.in_launch_grace()
                        && !self.pointer.is_active()
                        && self.grid_drag.is_none()
                        && !has_flyout_press
                        && !self.search_mouse.dragging
                    {
                        continue;
                    }
                    if self.search_mouse.dragging {
                        self.handle_search_mouse_release();
                        continue;
                    }
                    let rx = br.root_x as i32;
                    let ry = br.root_y as i32;
                    let mx = rx - self.win_rect[0];
                    let my = ry - self.win_rect[1];

                    // 1. Mouse-up activation inside an open Flyout popup window
                    if has_flyout_press {
                        let pidx = self
                            .open_flyout
                            .as_mut()
                            .and_then(|f| f.pressed_idx.take());
                        let act = self.open_flyout.as_ref().and_then(|f| {
                            if f.contains_root(rx, ry) && f.hit_test_root(rx, ry) == pidx {
                                pidx.and_then(|i| f.items.get(i))
                                    .and_then(|it| it.action.clone())
                            } else {
                                None
                            }
                        });
                        if let Some(fa) = act {
                            self.execute_flyout_action(fa);
                            if !self.visible {
                                active_grab.release_all();
                                *last_grab_attempt = None;
                            }
                        } else if self.open_flyout.is_some() {
                            self.paint_flyout_window();
                        }
                        continue;
                    }

                    // 2. Modern Pinned Grid drag-reorder/group or mouse-up tile launch
                    if let Some(ref drag) = self.grid_drag {
                        if drag.dragging {
                            self.finish_grid_drag(mx, my);
                            self.update_cursor_for_pos(mx, my);
                            self.repaint_with_hover_at(mx, my);
                            continue;
                        }
                    }
                    if let Some(drag) = self.grid_drag.take() {
                        self.update_cursor_for_pos(mx, my);
                        let in_main = mx >= 0
                            && my >= 0
                            && mx < self.win_rect[2]
                            && my < self.win_rect[3];
                        if in_main {
                            if let Some(hb) = self
                                .hit_boxes
                                .iter()
                                .find(|b| b.tile_idx == Some(drag.press_tile) && b.contains(mx, my))
                                .cloned()
                            {
                                self.execute_action(hb.action, Some((rx, ry)));
                                if !self.visible {
                                    active_grab.release_all();
                                    *last_grab_attempt = None;
                                }
                                continue;
                            }
                        }
                        self.repaint_with_hover_at(mx, my);
                        continue;
                    }

                    // 3. Classic drag-to-reorder / drag-to-pin OR mouse-up click activation
                    if self.pointer.is_active() {
                        let was_dragging = self.pointer.is_dragging();
                        match self
                            .pointer
                            .release(&self.hit_boxes, self.win_rect, self.scale, mx, my)
                        {
                            PointerReleaseOutcome::Activate(act) => {
                                self.execute_action(act, Some((rx, ry)));
                                if !self.visible {
                                    active_grab.release_all();
                                    *last_grab_attempt = None;
                                }
                            }
                            PointerReleaseOutcome::ReorderPinned {
                                app_id,
                                insert_before,
                            } => {
                                let mut vis_pins: Vec<(usize, String)> = self
                                    .hit_boxes
                                    .iter()
                                    .filter_map(|hb| match (hb.list_row, &hb.action) {
                                        (
                                            Some(ListRowKind::PinnedApp(i)),
                                            HitAction::LaunchApp(id),
                                        ) => Some((i, id.clone())),
                                        _ => None,
                                    })
                                    .collect();
                                vis_pins.sort_by_key(|(i, _)| *i);
                                let vis_ids: Vec<String> =
                                    vis_pins.into_iter().map(|(_, id)| id).collect();
                                let new_pinned = reorder_pinned_list(
                                    &self.cfg.pinned,
                                    &vis_ids,
                                    &app_id,
                                    insert_before,
                                );
                                if new_pinned != self.cfg.pinned {
                                    self.cfg.pinned = new_pinned;
                                    self.persist_pins_and_folders();
                                    self.last_action = format!("reorder_pin:{app_id}");
                                }
                                self.update_cursor_for_pos(mx, my);
                                self.repaint_with_hover_at(mx, my);
                            }
                            PointerReleaseOutcome::ReorderCategory {
                                category,
                                insert_before,
                            } => {
                                let ordered_cats =
                                    ordered_all_categories(&self.apps, &self.cfg.all_order);
                                let new_order = reorder_all_categories(
                                    &ordered_cats,
                                    &category,
                                    insert_before,
                                );
                                if new_order != self.cfg.all_order {
                                    self.cfg.all_order = new_order;
                                    self.persist_all_order();
                                    self.last_action = format!("reorder_cat:{category}");
                                }
                                self.update_cursor_for_pos(mx, my);
                                self.repaint_with_hover_at(mx, my);
                            }
                            PointerReleaseOutcome::Cancelled => {
                                if was_dragging {
                                    self.update_cursor_for_pos(mx, my);
                                }
                                self.repaint_with_hover_at(mx, my);
                            }
                            PointerReleaseOutcome::None => {}
                        }
                    }
                }
                Event::ButtonPress(bp) if self.visible => {
                    if let Some((px, py)) = pending_motion_root.take() {
                        self.apply_pointer_motion(px, py);
                    }
                    let rx = bp.root_x as i32;
                    let ry = bp.root_y as i32;
                    let in_fly = self
                        .open_flyout
                        .as_ref()
                        .map(|f| f.contains_root(rx, ry))
                        .unwrap_or(false);
                    let mx = rx - self.win_rect[0];
                    let my = ry - self.win_rect[1];
                    let in_main =
                        mx >= 0 && my >= 0 && mx < self.win_rect[2] && my < self.win_rect[3];

                    // Natural per-event mouse wheel scrolling
                    if let Some(dir) = WheelCoalescer::dir_from_button(bp.detail) {
                        if in_main && !in_fly {
                            self.close_flyout();
                            if !self.pointer.is_dragging() {
                                self.pointer.cancel();
                            }
                            if let Some(sb) = self.scrollbar {
                                let max_off = sb.max_scroll.max(0) as usize;
                                let next = if dir > 0 {
                                    self.scroll_offset.min(max_off).saturating_sub(1)
                                } else {
                                    (self.scroll_offset + 1).min(max_off)
                                };
                                self.scroll_list_to(next);
                            }
                        }
                        continue;
                    }

                    // 1. Click inside an open Flyout popup window -> arm on press, activate on mouse-up!
                    if in_fly {
                        if bp.detail == 1 {
                            self.cancel_pointer_interaction();
                            let hit = self
                                .open_flyout
                                .as_ref()
                                .and_then(|f| f.hit_test_root(rx, ry));
                            if let Some(idx) = hit {
                                if let Some(ref mut fly) = self.open_flyout {
                                    fly.pressed_idx = Some(idx);
                                    fly.hovered_idx = Some(idx);
                                }
                                self.paint_flyout_window();
                            }
                        } else if bp.detail == 3 {
                            if self.cancel_pointer_interaction() {
                                self.paint();
                                self.paint_flyout_window();
                            }
                            let fly_action = self.open_flyout.as_ref().and_then(|f| {
                                let idx = f.hit_test_root(rx, ry)?;
                                f.items.get(idx).and_then(|it| it.action.clone())
                            });
                            match fly_action {
                                Some(FlyoutAction::LaunchApp(app_id)) => {
                                    self.hover.pending = None;
                                    active_grab.release_all();
                                    *last_grab_attempt = None;
                                    self.open_app_context_menu(&app_id, None, rx, ry);
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }

                    // 2. Click outside BOTH Start Menu and any open Flyout -> dismiss both cleanly!
                    if !in_main {
                        if self.in_launch_grace() {
                            continue;
                        }
                        self.hide_with_restore(true);
                        active_grab.release_all();
                        *last_grab_attempt = None;
                        continue;
                    }

                    if bp.detail == 3 {
                        // Right-click while actively dragging cancels the drag cleanly without launching or opening a menu!
                        let was_dragging = self.pointer.is_dragging()
                            || self.grid_drag.as_ref().map(|d| d.dragging).unwrap_or(false);
                        if self.cancel_pointer_interaction() && was_dragging {
                            self.update_cursor_for_pos(mx, my);
                            self.paint();
                            continue;
                        }
                        // Right-click context menu! Close any hover flyout, and only release grab when opening a menu.
                        self.close_flyout();
                        self.hover.pending = None;
                        if let Some(hb) = self
                            .hit_boxes
                            .iter()
                            .rev()
                            .find(|b| b.contains(mx, my))
                            .cloned()
                        {
                            if has_context_menu(&hb.action) {
                                active_grab.release_all();
                                *last_grab_attempt = None;
                            }
                            match hb.action {
                                HitAction::LaunchApp(app_id) => {
                                    self.open_app_context_menu(
                                        &app_id,
                                        hb.folder_id.as_deref(),
                                        rx,
                                        ry,
                                    );
                                }
                                HitAction::LaunchSearch(hit) => {
                                    self.open_search_hit_context_menu(&hit, rx, ry);
                                }
                                HitAction::OpenFolder(fid) => {
                                    self.open_folder_context_menu(&fid, rx, ry);
                                }
                                HitAction::AccountButton => {
                                    let items = vec![
                                        MenuItem::action("open_home", i18n::tr("Open user folder")),
                                        MenuItem::Separator,
                                        MenuItem::action("pwr:lock", i18n::t(MsgKey::Lock)),
                                        MenuItem::action("pwr:logoff", i18n::t(MsgKey::SignOut)),
                                    ];
                                    let light = Some(self.menu_light_flag());
                                    if let Some(id) = self.popup_menu_at(&items, rx, ry, light) {
                                        if id == "open_home" {
                                            self.open_dir_external(home_dir());
                                        } else if let Some(k) = id.strip_prefix("pwr:") {
                                            if is_destructive_power_key(k) {
                                                let confirm_lbl = format!(
                                                    "{}?",
                                                    POWER_DEFS
                                                        .iter()
                                                        .find(|d| d.key == k)
                                                        .map(|d| d.localized_label())
                                                        .unwrap_or(k)
                                                );
                                                let c_items = vec![
                                                    MenuItem::action("confirm", confirm_lbl),
                                                    MenuItem::action(
                                                        "cancel",
                                                        i18n::t(MsgKey::Cancel),
                                                    ),
                                                ];
                                                if self
                                                    .popup_menu_at(&c_items, rx, ry, light)
                                                    .as_deref()
                                                    == Some("confirm")
                                                {
                                                    self.execute_power_confirmed(k);
                                                }
                                            } else {
                                                self.execute_power(k);
                                            }
                                        }
                                    }
                                }
                                HitAction::RightItem(ref lbl) if lbl == "This PC" || lbl == "My PC" => {
                                    let items =
                                        vec![MenuItem::action("props", i18n::t(MsgKey::Properties))];
                                    let light = Some(self.menu_light_flag());
                                    if let Some(id) = self.popup_menu_at(&items, rx, ry, light) {
                                        if id == "props" {
                                            self.last_action = "system_properties".into();
                                            self.hide();
                                            if !is_dryrun() {
                                                let _ = paths::spawn_reaped(
                                                    Command::new("thanksos-settings").arg("--system"),
                                                );
                                            }
                                        }
                                    }
                                }
                                HitAction::FocusSearch => {
                                    self.open_search_context_menu(rx, ry);
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }

                    if bp.detail == 2 {
                        if let Some(hb) = self
                            .hit_boxes
                            .iter()
                            .rev()
                            .find(|b| b.contains(mx, my))
                            .cloned()
                        {
                            if matches!(hb.action, HitAction::FocusSearch) {
                                let idx = search_char_index_at_x(
                                    &self.search_box.text,
                                    &mut self.text_engine,
                                    &self.search_metrics,
                                    self.scale,
                                    mx,
                                );
                                self.search_box.move_cursor(idx, false);
                                if let (Some(win), Some(ref mut clip)) =
                                    (self.win, self.clipboard.as_mut())
                                {
                                    if let Some(txt) = clip.read_text(
                                        &self.conn,
                                        win,
                                        true,
                                        Duration::from_millis(120),
                                    ) {
                                        let clean = sanitize_paste_text(&txt);
                                        if !clean.is_empty() {
                                            self.close_flyout();
                                            self.search_box.replace_selection_or_insert(&clean);
                                            self.refresh_search();
                                        }
                                    }
                                }
                                self.paint();
                            }
                        }
                        continue;
                    }

                    if bp.detail == 1 {
                        self.cancel_pointer_interaction();
                        self.offscreen_selection = None;
                        if let Some(sb) = self.scrollbar {
                            if let Some((grab, jumped)) = sb.on_press(mx, my) {
                                self.close_flyout();
                                self.dragging_scrollbar = Some(grab);
                                if let Some(ns) = jumped {
                                    let ns = ns.clamp(0, sb.max_scroll) as usize;
                                    if self.scroll_list_to(ns) {
                                        continue;
                                    }
                                }
                                self.paint();
                                continue;
                            }
                        }
                        if let Some((hit_idx, hb)) = self
                            .hit_boxes
                            .iter()
                            .enumerate()
                            .rev()
                            .find(|(_, b)| b.contains(mx, my))
                            .map(|(i, b)| (i, b.clone()))
                        {
                            // Exact click / double-click / triple-click / drag-select inside search box!
                            if matches!(hb.action, HitAction::FocusSearch) {
                                let shift = (u16::from(bp.state) & 0x01) != 0;
                                self.handle_search_mouse_press(mx, my, shift);
                                continue;
                            }

                            // Defer Modern Pinned Grid tile click to release to support drag-reorder/group!
                            if self.cfg.layout == MenuLayout::Modern
                                && self.page == PageMode::Home
                                && self.open_folder_id.is_none()
                            {
                                if let Some(tidx) = hb.tile_idx {
                                    self.close_flyout();
                                    self.hover.pending = None;
                                    self.grid_drag = Some(GridDragState {
                                        press_tile: tidx,
                                        press_hit_idx: hit_idx,
                                        press_x: mx,
                                        press_y: my,
                                        dragging: false,
                                        group_target: None,
                                        insert_before: None,
                                    });
                                    self.hover_idx = Some(hit_idx);
                                    self.paint();
                                    continue;
                                }
                            }

                            // Defer ALL other items to mouse-up (and enable Classic drag-to-reorder / drag-to-pin)!
                            self.hover.pending = None;
                            self.pointer.press(
                                self.cfg.layout,
                                self.page,
                                &self.hit_boxes,
                                hit_idx,
                                mx,
                                my,
                            );
                            self.hover_idx = Some(hit_idx);
                            self.paint();
                        } else if self.open_flyout.is_some() {
                            self.close_flyout();
                            self.paint();
                        }
                    }
                }
                _ => {}
            }
        }

        // Apply coalesced root-space MotionNotify once per drain!
        if let Some((rx, ry)) = pending_motion_root {
            self.apply_pointer_motion(rx, ry);
        }
        // Apply coalesced live-wallpaper glass refresh (rate-capped to <=30 Hz) AFTER all input!
        let mut refreshed_glass = false;
        if self.glass_coalescer.take_due_refresh(
            self.visible,
            self.glass_cache.is_active(),
            self.fullscreen_active,
            Instant::now(),
        ) && self.glass_cache.refresh_from_wallpaper_shm(
            &mut self.blur_reader,
            self.win_rect[0],
            self.win_rect[1],
            self.glass_coalescer.cfg,
        ) {
            self.paint();
            refreshed_glass = true;
        }
        if pending_expose_main && !refreshed_glass && self.visible {
            self.paint();
        }
        if pending_expose_flyout && self.visible && self.open_flyout.is_some() {
            self.paint_flyout_window();
        }
    }

    fn run_loop(&mut self, mut server: Option<&mut LineServer>, exit_on_hide: bool) {
        let xfd = self.conn.stream().as_raw_fd();
        let wfd = self.watcher.as_ref().map(|w| w.raw_fd()).unwrap_or(-1);
        let lwfd = self
            .locale_watcher
            .as_ref()
            .map(|w| w.as_raw_fd())
            .unwrap_or(-1);

        let mut active_grab = ActiveInputGrab::default();
        let mut last_grab_attempt: Option<Instant> = None;
        let conn_ptr: *const RustConnection = &self.conn;

        while !STOP_REQUESTED.load(Ordering::SeqCst) && !self.x_conn_lost {
            if self
                .sleep_lock
                .as_mut()
                .is_some_and(SleepLockWatcher::drain_and_take_dismiss)
                || (self.visible && lockwatch::has_live_lock_marker())
            {
                if self.visible {
                    self.hide();
                }
                active_grab.release_all();
                last_grab_attempt = None;
            }
            if self.poll_async_search() && self.visible {
                self.paint();
            }
            self.poll_catalog_refresh();
            if exit_on_hide && !self.visible {
                break;
            }

            if self.visible && !self.drag_no_grab {
                if !active_grab.is_complete() {
                    let due = last_grab_attempt
                        .map(|t| t.elapsed() >= Duration::from_millis(GRAB_RETRY_MS))
                        .unwrap_or(true);
                    if due {
                        if let Some(w) = self.win {
                            let conn_ref = unsafe { &*conn_ptr };
                            active_grab.ensure(conn_ref, w);
                            last_grab_attempt = Some(Instant::now());
                        }
                    }
                }
            } else if active_grab.has_any() {
                active_grab.release_all();
                last_grab_attempt = None;
            }

            // Drain any X11 events already queued in x11rb's buffer (e.g. during grab replies)
            self.drain_x11_events(&mut active_grab, &mut last_grab_attempt);
            if self.x_conn_lost {
                break;
            }
            self.process_due_hover_timers();

            if exit_on_hide && !self.visible {
                break;
            }

            // Immediately re-attempt grab if a context menu closed while Start Menu stayed open
            if self.visible && !self.drag_no_grab && !active_grab.is_complete() {
                let due = last_grab_attempt
                    .map(|t| t.elapsed() >= Duration::from_millis(GRAB_RETRY_MS))
                    .unwrap_or(true);
                if due {
                    if let Some(w) = self.win {
                        let conn_ref = unsafe { &*conn_ptr };
                        active_grab.ensure(conn_ref, w);
                        last_grab_attempt = Some(Instant::now());
                    }
                }
            }

            let mut fds = Vec::with_capacity(8);
            fds.push(libc::pollfd {
                fd: xfd,
                events: libc::POLLIN,
                revents: 0,
            });
            if let Some(ref srv) = server {
                fds.push(libc::pollfd {
                    fd: srv.listener_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            let wfd_idx = if wfd >= 0 {
                let idx = fds.len();
                fds.push(libc::pollfd {
                    fd: wfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
                Some(idx)
            } else {
                None
            };
            let lwfd_idx = if lwfd >= 0 {
                let idx = fds.len();
                fds.push(libc::pollfd {
                    fd: lwfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
                Some(idx)
            } else {
                None
            };
            let swfd = self
                .search_worker
                .as_ref()
                .map_or(-1, |w| w.wake_rx.as_raw_fd());
            let slfd = self.sleep_lock.as_ref().map_or(-1, SleepLockWatcher::wake_fd);
            if let Some(ref r) = self.catalog_refresh {
                fds.push(libc::pollfd {
                    fd: r.wake_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            if swfd >= 0 {
                fds.push(libc::pollfd {
                    fd: swfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            if slfd >= 0 {
                fds.push(libc::pollfd {
                    fd: slfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            if let Some(ref srv) = server {
                for cfd in srv.client_fds() {
                    fds.push(libc::pollfd {
                        fd: cfd,
                        events: libc::POLLIN,
                        revents: 0,
                    });
                }
            }

            let mut poll_timeout_ms: libc::c_int =
                if self.visible && !self.drag_no_grab && !active_grab.is_complete() {
                    GRAB_RETRY_MS as libc::c_int
                } else if self.visible {
                    1000
                } else {
                    // Hidden daemon: every wake source is an fd (X11, IPC, inotify) or a signal
                    // (unblocked atomically inside ppoll), so block with zero idle wakeups.
                    -1
                };
            if self.visible {
                let now = Instant::now();
                if let Some(ht) = self.hover.poll_timeout_ms(now) {
                    poll_timeout_ms = merge_poll_timeout(poll_timeout_ms, ht as libc::c_int);
                }
                if let Some(pt) = self.power_confirm.remaining_ms(now) {
                    poll_timeout_ms = merge_poll_timeout(poll_timeout_ms, pt as libc::c_int);
                }
                if let Some(gt) = self.glass_coalescer.poll_timeout_ms(
                    self.visible,
                    self.glass_cache.is_active(),
                    now,
                ) {
                    poll_timeout_ms = merge_poll_timeout(poll_timeout_ms, gt);
                }
            }
            let rc = poll_until_signal(&mut fds, poll_timeout_ms);
            if rc < 0 {
                continue;
            }
            // fds[0] is the X connection. Hang-up / error means the server is gone; drain what
            // it sent before closing, then leave (checked below, before any IPC is answered).
            let x_revents = fds[0].revents;
            if (x_revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
                self.drain_x11_events(&mut active_grab, &mut last_grab_attempt);
                self.mark_x_conn_lost("hang-up on the X socket");
                break;
            }

            if self.power_confirm.expire_if_due(Instant::now()) {
                self.sync_power_flyout_confirm_labels();
                if self.visible {
                    self.paint();
                    if self.open_flyout.is_some() {
                        self.paint_flyout_window();
                    }
                }
            }

            if self
                .sleep_lock
                .as_mut()
                .is_some_and(SleepLockWatcher::drain_and_take_dismiss)
                || (self.visible && lockwatch::has_live_lock_marker())
            {
                if self.visible {
                    self.hide();
                }
                active_grab.release_all();
                last_grab_attempt = None;
            }
            if self.poll_async_search() && self.visible {
                self.paint();
            }
            self.poll_catalog_refresh();

            self.drain_x11_events(&mut active_grab, &mut last_grab_attempt);
            if self.x_conn_lost {
                // Don't answer IPC from a dead display: a new session's client must see this
                // instance as gone, not get an "OK" for a menu nobody can see.
                break;
            }
            if self.glass_coalescer.take_due_refresh(
                self.visible,
                self.glass_cache.is_active(),
                self.fullscreen_active,
                Instant::now(),
            ) && self.glass_cache.refresh_from_wallpaper_shm(
                &mut self.blur_reader,
                self.win_rect[0],
                self.win_rect[1],
                self.glass_coalescer.cfg,
            ) {
                self.paint();
            }
            self.process_due_hover_timers();

            if exit_on_hide && !self.visible {
                break;
            }

            let icon_sig = thanksos_common_rs::icon_loader::current_theme_signature();
            if icon_sig != self.icon_theme_sig {
                self.icon_theme_sig = icon_sig;
                self.icons.clear();
                if self.visible {
                    self.paint();
                }
            }

            let mut watched_changed = false;
            if let Some(wi) = wfd_idx {
                if (fds[wi].revents & libc::POLLIN) != 0 {
                    if let Some(ref mut w) = self.watcher {
                        if !w.drain_changed_dirs().is_empty() {
                            watched_changed = true;
                        }
                    }
                }
            }
            if let Some(lwi) = lwfd_idx {
                if (fds[lwi].revents & libc::POLLIN) != 0 {
                    if let Some(ref mut lw) = self.locale_watcher {
                        if !lw.drain_changes().is_empty() {
                            watched_changed = true;
                        }
                    }
                }
            }
            if watched_changed {
                self.reload_all_live();
            }

            let mut quit_now = false;
            let mut apply_updates: Vec<(String, Value)> = Vec::new();

            if let Some(ref mut srv) = server {
                srv.poll_once(|msg, _peer| {
                    let msg = msg.trim();
                    if msg == "PING" {
                        return Some("PONG".into());
                    }
                    if msg == "q" || msg == "QUIT" {
                        quit_now = true;
                        return Some("OK".into());
                    }
                    if msg == "d" {
                        return Some("OK".into());
                    }
                    if msg == "LIST_APPS" {
                        let names: Vec<&str> = self.apps.iter().map(|a| a.id.as_str()).collect();
                        return Some(json!(names).to_string());
                    }
                    if let Some(rest) = msg.strip_prefix("SET pinned_folders ") {
                        if let Ok(val) = serde_json::from_str::<Value>(rest) {
                            let flds = sanitize_pinned_folders(Some(&val));
                            apply_updates
                                .push(("pinned_folders".into(), pinned_folders_to_json(&flds)));
                            return Some(format!("OK {}", pinned_folders_to_json(&flds)));
                        }
                        return Some("ERR invalid pinned_folders JSON".into());
                    }
                    if msg == "t" || msg == "TOGGLE" {
                        if self.visible {
                            self.hide_with_restore(true);
                            active_grab.release_all();
                            last_grab_attempt = None;
                        } else {
                            self.show(PageMode::Home, None, false);
                        }
                        return Some("OK".into());
                    }
                    if msg == "SHOW" {
                        self.show(PageMode::Home, None, false);
                        return Some("OK".into());
                    }
                    if msg == "D" || msg == "DRAG" {
                        self.show(PageMode::Home, None, true);
                        return Some("OK".into());
                    }
                    if msg == "ALL" {
                        self.show(PageMode::AllPrograms, None, false);
                        return Some("OK".into());
                    }
                    if let Some(q) = msg.strip_prefix("SEARCH ") {
                        self.show(PageMode::Search, Some(q.to_string()), false);
                        return Some("OK".into());
                    }
                    if let Some(fid) = msg.strip_prefix("FOLDER_OPEN ") {
                        if !self.visible {
                            self.show(PageMode::Home, None, false);
                        }
                        self.open_folder_id = Some(fid.trim().to_string());
                        self.renaming_folder = false;
                        self.paint();
                        return Some("OK".into());
                    }
                    if let Some(spec) = msg.strip_prefix("FLYOUT ") {
                        if !self.visible {
                            self.show(PageMode::Home, None, false);
                        }
                        if spec.trim() == "close" {
                            self.close_flyout();
                            self.paint();
                            return Some("OK".into());
                        }
                        return Some(if self.open_flyout_by_spec(spec) {
                            "OK".into()
                        } else {
                            "ERR unknown flyout".into()
                        });
                    }
                    if let Some(path) = msg.strip_prefix("SHOT ") {
                        if !is_test_display_mode() {
                            return Some("ERR SHOT disabled outside test mode".into());
                        }
                        if self.visible {
                            match self.save_composite_png(&PathBuf::from(path.trim())) {
                                Ok(()) => return Some("OK".into()),
                                Err(e) => return Some(format!("ERR {e}")),
                            }
                        }
                        return Some("OK".into());
                    }
                    if msg == "h" || msg == "HIDE" {
                        self.hide_with_restore(true);
                        active_grab.release_all();
                        last_grab_attempt = None;
                        return Some("OK".into());
                    }
                    if msg == "RELOAD" {
                        self.reload_all_live();
                        return Some("OK".into());
                    }
                    if let Some(id) = msg.strip_prefix('P') {
                        if !id.is_empty() && !self.cfg.pinned.contains(&id.to_string()) {
                            self.cfg.pinned.push(id.to_string());
                            self.persist_pins_and_folders();
                            if self.visible {
                                self.paint();
                            }
                        }
                        return Some("OK".into());
                    }
                    if let Some(id) = msg.strip_prefix('U') {
                        self.cfg.pinned.retain(|p| p != id);
                        for f in &mut self.cfg.pinned_folders {
                            f.apps.retain(|a| a != id);
                        }
                        self.cfg.pinned_folders.retain(|f| !f.apps.is_empty());
                        self.persist_pins_and_folders();
                        if self.visible {
                            self.paint();
                        }
                        return Some("OK".into());
                    }
                    if let Some(reply) = cli::serve_hook(
                        msg,
                        &self.table,
                        || self.raw_cfg.clone(),
                        |k, v| {
                            apply_updates.push((k.to_string(), v));
                            Ok(())
                        },
                        || self.state_map(),
                    ) {
                        return Some(reply);
                    }
                    Some("ERR unknown command".into())
                });
            }

            if !apply_updates.is_empty() {
                self.apply_config_updates(apply_updates);
            }

            if quit_now {
                break;
            }
        }

        active_grab.release_all();
        drop(active_grab);
        self.cleanup_x11();
    }
}

// ---------------------------------------------------------------------------
// Entrypoint & Front-End CLI Hooks
// ---------------------------------------------------------------------------

/// Root-space anchor for the Modern footer Power popup: the Power button's column, from the
/// footer bar top down to the button's bottom edge (`layout_flyout_styled` places the popup
/// `MODERN_POWER_GAP_LPX` above `anchor[1]`).
pub(crate) fn modern_power_anchor(
    btn_root: [i32; 4],
    win_rect: [i32; 4],
    cfg: &MenuSettings,
    scale: f32,
) -> [i32; 4] {
    let footer_top = win_rect[1] + modern_footer_top(win_rect[3], cfg, scale);
    let top = footer_top.min(btn_root[1]);
    let bottom = btn_root[1] + btn_root[3];
    [btn_root[0], top, btn_root[2], (bottom - top).max(1)]
}

fn build_app_context_menu_items(
    is_pinned: bool,
    is_modern: bool,
    folder_id: Option<&str>,
    app_actions: &[DesktopAction],
    pinned_folders: &[PinnedFolder],
) -> Vec<MenuItem> {
    let mut items = vec![
        MenuItem::action("open", i18n::t(MsgKey::Open)),
        MenuItem::action("run_admin", i18n::tr("Run as administrator")),
    ];
    if !app_actions.is_empty() {
        items.push(MenuItem::Separator);
        for (idx, act) in app_actions.iter().enumerate() {
            let mut mi = MenuItem::action(format!("act:{idx}"), &act.name);
            if !act.icon.is_empty() {
                mi = mi.with_icon(&act.icon);
            }
            items.push(mi);
        }
    }
    items.push(MenuItem::Separator);
    if is_modern && is_pinned && folder_id.is_none() {
        items.push(MenuItem::action("move_front", i18n::tr("Move to front")));
        items.push(MenuItem::action("new_folder", i18n::tr("New folder with this app")));
        if !pinned_folders.is_empty() {
            let subs: Vec<MenuItem> = pinned_folders
                .iter()
                .map(|f| MenuItem::action(format!("add_folder:{}", f.id), &f.name))
                .collect();
            items.push(MenuItem::submenu(i18n::tr("Add to folder"), subs));
        }
        items.push(MenuItem::Separator);
    }
    if let Some(fid) = folder_id {
        items.push(MenuItem::action(
            format!("rm_folder:{fid}"),
            i18n::tr("Remove from folder"),
        ));
        items.push(MenuItem::Separator);
    }
    items.push(MenuItem::action(
        if is_pinned { "unpin_start" } else { "pin_start" },
        if is_pinned {
            i18n::tr("Unpin from Start Menu")
        } else {
            i18n::tr("Pin to Start Menu")
        },
    ));
    items.push(MenuItem::action("pin_taskbar", i18n::tr("Pin to taskbar")));
    items.push(MenuItem::action("desktop_shortcut", i18n::tr("Create Desktop Shortcut")));
    items.push(MenuItem::Separator);
    items.push(MenuItem::action("open_loc", i18n::tr("Open File Location")).with_icon("thanksos-explorer"));
    items.push(MenuItem::action("uninstall", i18n::tr("Uninstall")));
    items
}

fn sanitize_desktop_shortcut_stem(name: &str, fallback_id: &str) -> String {
    let raw = if name.trim().is_empty() {
        fallback_id
    } else {
        name.trim()
    };
    let stem = raw.strip_suffix(".desktop").unwrap_or(raw);
    let cleaned: String = stem
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' | '\r' | '\n' => '-',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Application".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Copy an app's `.desktop` launcher (or generate a valid `[Desktop Entry]` if no source file exists)
/// into `desktop_dir/<AppName>.desktop` with executable mode `0o755`.
pub(crate) fn create_desktop_shortcut_in_dir(
    desktop_dir: &Path,
    app: &DesktopApp,
) -> Result<PathBuf, String> {
    fs::create_dir_all(desktop_dir).map_err(|e| format!("create desktop dir: {e}"))?;
    let stem = sanitize_desktop_shortcut_stem(&app.name, &app.id);
    let target = desktop_dir.join(format!("{stem}.desktop"));
    if app.path.is_file() {
        fs::copy(&app.path, &target).map_err(|e| format!("copy desktop file: {e}"))?;
    } else {
        let exec = app.exec.trim();
        if exec.is_empty() {
            return Err("application has no Exec command".to_string());
        }
        let display_name = if app.name.trim().is_empty() {
            stem.as_str()
        } else {
            app.name.trim()
        };
        let mut body = format!("[Desktop Entry]\nType=Application\nName={display_name}\nExec={exec}\n");
        if !app.icon.trim().is_empty() {
            body.push_str(&format!("Icon={}\n", app.icon.trim()));
        }
        if !app.comment.trim().is_empty() {
            body.push_str(&format!("Comment={}\n", app.comment.trim()));
        }
        if app.terminal {
            body.push_str("Terminal=true\n");
        }
        fs::write(&target, body).map_err(|e| format!("write desktop file: {e}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod 0755: {e}"))?;
    }
    Ok(target)
}

/// Pin a list of dropped filesystem paths (files, folders, or `.desktop` launchers) into `pinned`
/// via [`make_pin`], avoiding duplicates. Returns the list of newly pinned IDs.
pub(crate) fn pin_paths_into_list(paths: &[PathBuf], pinned: &mut Vec<String>) -> Vec<String> {
    let mut added = Vec::new();
    for p in paths {
        let s = p.to_string_lossy();
        if let Some(pid) = make_pin(&s) {
            if !pinned.iter().any(|x| x == &pid) {
                pinned.push(pid.clone());
                added.push(pid);
            }
        }
    }
    added
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StartMenuCliFlag {
    Help,
    Version,
    Restart,
    Other,
}

pub(crate) fn detect_startmenu_cli_flag(args: &[String]) -> StartMenuCliFlag {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        StartMenuCliFlag::Help
    } else if args.iter().any(|a| a == "--version" || a == "-V") {
        StartMenuCliFlag::Version
    } else if args.iter().any(|a| a == "--restart") {
        StartMenuCliFlag::Restart
    } else {
        StartMenuCliFlag::Other
    }
}

fn spawn_detached_startmenu_daemon() -> bool {
    let custom_sock = env::var("THANKSOS_STARTMENU_SOCKET")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if !custom_sock && !paths::in_test() {
        let argv = paths::self_exec_argv("thanksos-startmenu");
        if !argv.is_empty() {
            let status = Command::new("systemd-run")
                .args([
                    "--user",
                    "--collect",
                    "--unit=thanksos-startmenu",
                    "--description=Start menu",
                    "--property=Restart=on-failure",
                    "--property=RestartSec=1",
                    "--",
                ])
                .args(&argv)
                .arg("--daemon")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if status.is_ok_and(|s| s.success()) {
                return true;
            }
        }
    }
    let mut cmd = paths::self_command("thanksos-startmenu");
    cmd.arg("--daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    paths::spawn_reaped(&mut cmd).is_ok()
}

fn cmd_restart(sock: &std::path::Path) -> i32 {
    let custom_sock = env::var("THANKSOS_STARTMENU_SOCKET")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if paths::in_automation() && !custom_sock && !paths::in_test() {
        eprintln!("{APP}: --restart refused inside an automation session without $THANKSOS_STARTMENU_SOCKET");
        return 1;
    }
    let _ = ipc::ask(sock, "q", Duration::from_secs(2));
    if !custom_sock && !paths::in_test() {
        let _ = Command::new("systemctl")
            .args(["--user", "stop", "thanksos-startmenu.service"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
        if matches!(
            ipc::ask(sock, "PING", Duration::from_millis(150)),
            AskResult::NoServer
        ) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if !spawn_detached_startmenu_daemon() {
        eprintln!("{APP}: restart failed");
        return 1;
    }
    let dl2 = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl2 {
        if matches!(
            ipc::ask(sock, "PING", Duration::from_millis(200)),
            AskResult::Reply(_)
        ) {
            println!("{APP}: restarted");
            return 0;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    eprintln!("{APP}: restart timed out");
    1
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    install_signals();
    let args: Vec<String> = env::args().skip(1).collect();
    match detect_startmenu_cli_flag(&args) {
        StartMenuCliFlag::Help => {
            println!(
                "Usage: thanksos-startmenu-rs [--daemon | --restart | --toggle | --show | --hide | --reload | --standalone [--layout classic|modern] [--shot PATH] | --pin X | --unpin X | --is-pinned X | --open-for-drag | --status | --get | --set | --keys | --quit | --version]"
            );
            return;
        }
        StartMenuCliFlag::Version => {
            println!("thanksos-startmenu-rs {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        StartMenuCliFlag::Restart => {
            let sock = socket_path();
            std::process::exit(cmd_restart(&sock));
        }
        StartMenuCliFlag::Other => {}
    }

    if args.iter().any(|a| a == "--dry-run") {
        env::set_var("THANKSOS_STARTMENU_DRYRUN", "1");
    }

    let table = key_table();
    let sock = socket_path();
    let cfg_path = config_path();

    // Standalone mode:
    // - With `--shot PATH`: one-shot render + PNG screenshot + JSON metrics on stdout.
    // - Without `--shot`: full interactive Start Menu (no InstanceLock, no production socket,
    //   no state-file clobbering) exiting cleanly on Esc / outside click / app launch.
    if args.iter().any(|a| a == "--standalone") {
        let mut daemon = match StartMenuDaemon::new(table, true) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{APP}: init failed: {e}");
                std::process::exit(1);
            }
        };
        if let Some(pos) = args.iter().position(|a| a == "--layout") {
            if let Some(val) = args.get(pos + 1) {
                let lay = match val.as_str() {
                    "modern" => MenuLayout::Modern,
                    _ => MenuLayout::Classic,
                };
                daemon.cfg.layout = lay;
                daemon.layout_override = Some(lay);
            }
        }
        if let Some(pos) = args.iter().position(|a| a == "--style") {
            if let Some(val) = args.get(pos + 1) {
                if let Some(st) = UiStyle::from_str_opt(val) {
                    daemon.ui_style = st;
                    daemon.ui_style_override = Some(st);
                }
            }
        }
        let init_page = if args.iter().any(|a| a == "--all-programs") {
            PageMode::AllPrograms
        } else {
            PageMode::Home
        };
        let init_query = args
            .iter()
            .position(|a| a == "--search")
            .and_then(|p| args.get(p + 1).cloned());
        let shot_path = args
            .iter()
            .position(|a| a == "--shot")
            .and_then(|p| args.get(p + 1).cloned());

        if let Some(out_p) = shot_path {
            daemon.show(init_page, init_query, true);
            if args.iter().any(|a| a == "--select-all") {
                daemon.search_box.select_all();
                daemon.paint();
            } else if let Some(pos) = args.iter().position(|a| a == "--select") {
                if let Some(spec) = args.get(pos + 1) {
                    if let Some((a_s, b_s)) = spec.split_once(':') {
                        if let (Ok(a), Ok(b)) = (a_s.parse::<usize>(), b_s.parse::<usize>()) {
                            let n = daemon.search_box.char_len();
                            daemon.search_box.sel_anchor = Some(a.min(n));
                            daemon.search_box.cursor = b.min(n);
                            daemon.paint();
                        }
                    }
                }
            }
            if let Some(pos) = args.iter().position(|a| a == "--open-folder") {
                if let Some(fid) = args.get(pos + 1) {
                    daemon.open_folder_id = Some(fid.clone());
                    daemon.paint();
                }
            }
            if let Some(pos) = args.iter().position(|a| a == "--open-flyout") {
                if let Some(spec) = args.get(pos + 1) {
                    daemon.open_flyout_by_spec(spec);
                    if let Some(ref mut fly) = daemon.open_flyout {
                        fly.select_first();
                    }
                    daemon.paint_flyout_window();
                }
            }
            let _ = daemon.save_composite_png(&PathBuf::from(out_p));
            let hit_summary: Vec<Value> = daemon
                .search_hits
                .iter()
                .map(|h| {
                    json!({
                        "group": h.group,
                        "kind": h.kind,
                        "title": h.title,
                        "subtitle": h.subtitle,
                        "from_searchd": h.from_searchd,
                    })
                })
                .collect();
            println!(
                "{}",
                json!({
                    "ok": true,
                    "layout": daemon.cfg.layout.as_str(),
                    "ui_style": daemon.ui_style.as_str(),
                    "rect": daemon.win_rect,
                    "flyout_rect": daemon.open_flyout.as_ref().map(|f| f.rect),
                    "open_ms": (daemon.last_open_ms * 100.0).round() / 100.0,
                    "search_hits_count": daemon.search_hits.len(),
                    "search_from_searchd": daemon.search_hits.iter().any(|h| h.from_searchd),
                    "search_sel": daemon.search_box.selection_range(),
                    "search_hits": hit_summary,
                })
            );
            daemon.cleanup_x11();
            return;
        }

        daemon.show(init_page, init_query, false);
        if let Some(pos) = args.iter().position(|a| a == "--open-folder") {
            if let Some(fid) = args.get(pos + 1) {
                daemon.open_folder_id = Some(fid.clone());
                daemon.paint();
            }
        }
        if let Some(pos) = args.iter().position(|a| a == "--open-flyout") {
            if let Some(spec) = args.get(pos + 1) {
                daemon.open_flyout_by_spec(spec);
            }
        }
        if daemon.visible {
            daemon.run_loop(None, true);
        } else {
            daemon.cleanup_x11();
        }
        return;
    }

    // Intercept `--set pinned_folders <json>` cleanly before generic cli::run_hooks
    if let Some(pos) = args.iter().position(|a| a == "--set") {
        if args.get(pos + 1).map(String::as_str) == Some("pinned_folders") {
            let raw_val = args.get(pos + 2).cloned().unwrap_or_else(|| "[]".into());
            let parsed: Value = match serde_json::from_str(&raw_val) {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("pinned_folders: invalid JSON");
                    std::process::exit(1);
                }
            };
            let flds = sanitize_pinned_folders(Some(&parsed));
            let fjson = pinned_folders_to_json(&flds);
            if matches!(
                ipc::ask(&sock, &format!("SET pinned_folders {fjson}"), Duration::from_secs(2)),
                AskResult::Reply(_)
            ) {
                println!("{fjson}");
                return;
            }
            let mut m = Map::new();
            m.insert("pinned_folders".into(), fjson.clone());
            let _ = config::merge_write(&cfg_path, &m, &[], false);
            println!("{fjson}");
            return;
        }
    }

    let mut out = io::stdout();
    let mut err = io::stderr();
    if let Some(code) = cli::run_hooks(
        &args,
        APP,
        &table,
        Some(&sock),
        &cfg_path,
        false,
        || {
            let raw = config::read(&cfg_path);
            let eff = MenuSettings::from_raw(&raw, &table);
            let mut m = Map::new();
            m.insert("open".into(), json!(false));
            m.insert("layout".into(), json!(eff.layout.as_str()));
            m.insert("size_preset".into(), json!(eff.size.as_str()));
            m.insert("config_present".into(), json!(cfg_path.is_file()));
            m
        },
        || None,
        &mut out,
        &mut err,
    ) {
        std::process::exit(code);
    }

    let lock_path = PathBuf::from(format!("{}.lock", sock.to_string_lossy()));
    let opens_ui = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--daemon" | "--toggle" | "--show" | "--all-programs" | "--search" | "--open-for-drag"
        )
    }) || !args.iter().any(|a| a.starts_with("--"));
    if opens_ui {
        // A daemon left over from an earlier X server (the session ended abnormally) still
        // holds the lock and socket; retire it before talking to it.
        instance::retire_stale_owner(&sock, &lock_path, instance::Probe::Skipped);
    }
    // How the running daemon failed a UI request, if it did; judged again before taking over.
    let mut failed_probe = instance::Probe::Skipped;

    if args.iter().any(|a| a == "--quit") {
        let _ = ipc::ask(&sock, "q", Duration::from_secs(2));
        return;
    }
    if args.iter().any(|a| a == "--hide") {
        let _ = ipc::ask(&sock, "h", Duration::from_secs(2));
        return;
    }
    if args.iter().any(|a| a == "--reload") {
        let ok = matches!(
            ipc::ask(&sock, "RELOAD", Duration::from_secs(2)),
            AskResult::Reply(_)
        );
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--toggle") && ask_ui(&sock, "t", &mut failed_probe) {
        return;
    }
    if args.iter().any(|a| a == "--show") && ask_ui(&sock, "SHOW", &mut failed_probe) {
        return;
    }
    if args.iter().any(|a| a == "--all-programs") && ask_ui(&sock, "ALL", &mut failed_probe) {
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--search") {
        let q = args.get(pos + 1).cloned().unwrap_or_default();
        if ask_ui(&sock, &format!("SEARCH {q}"), &mut failed_probe) {
            return;
        }
    }
    if args.iter().any(|a| a == "--open-for-drag") {
        let ok = ask_ui(&sock, "D", &mut failed_probe);
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(pos) = args.iter().position(|a| a == "--pin") {
        let Some(target) = args.get(pos + 1) else {
            eprintln!("usage: --pin <launcher id or path>");
            std::process::exit(2);
        };
        let Some(pid) = make_pin(target) else {
            eprintln!("nothing to pin at {target:?}");
            std::process::exit(1);
        };
        if matches!(
            ipc::ask(&sock, &format!("P{pid}"), Duration::from_secs(2)),
            AskResult::Reply(_)
        ) {
            return;
        }
        let raw = config::read(&cfg_path);
        let mut pinned: Vec<String> = raw
            .get("pinned")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        if !pinned.contains(&pid) {
            pinned.push(pid);
            let mut m = Map::new();
            m.insert("pinned".into(), json!(pinned));
            let _ = config::merge_write(&cfg_path, &m, &[], false);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--unpin") {
        let Some(target) = args.get(pos + 1) else {
            eprintln!("usage: --unpin <launcher id or path>");
            std::process::exit(2);
        };
        let pid = pin_id_for(target).unwrap_or_else(|| target.clone());
        if matches!(
            ipc::ask(&sock, &format!("U{pid}"), Duration::from_secs(2)),
            AskResult::Reply(_)
        ) {
            return;
        }
        let raw = config::read(&cfg_path);
        let mut pinned: Vec<String> = raw
            .get("pinned")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        pinned.retain(|p| p != &pid);
        let mut m = Map::new();
        m.insert("pinned".into(), json!(pinned));
        let _ = config::merge_write(&cfg_path, &m, &[], false);
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--is-pinned") {
        let Some(target) = args.get(pos + 1) else {
            std::process::exit(2);
        };
        let pid = pin_id_for(target).unwrap_or_else(|| target.clone());
        let raw = config::read(&cfg_path);
        let eff = MenuSettings::from_raw(&raw, &table);
        let found = eff.pinned.iter().any(|p| p == &pid);
        std::process::exit(if found { 0 } else { 1 });
    }

    let daemon_mode = args.iter().any(|a| a == "--daemon");
    if !daemon_mode && failed_probe == instance::Probe::Skipped && ask_ui(&sock, "t", &mut failed_probe) {
        return;
    }

    let mut lock = InstanceLock::acquire_at(&lock_path, Duration::from_secs(1));
    if matches!(lock, Ok(None)) {
        // Someone holds the lock. If it already failed a UI request (or this is the
        // session's daemon start), find out whether it is alive at all before deferring.
        let probe = if failed_probe == instance::Probe::Skipped {
            instance::Probe::from_ask(
                &ipc::ask(&sock, "PING", Duration::from_secs(1)),
                "PONG",
            )
        } else {
            failed_probe
        };
        if instance::retire_stale_owner(&sock, &lock_path, probe) {
            lock = InstanceLock::acquire_at(&lock_path, Duration::from_secs(2));
        }
    }
    let _lock = match lock {
        Ok(Some(l)) => l,
        Ok(None) => {
            // A live owner (or one still starting up): hand the toggle over, unless it has
            // already failed one.
            if !daemon_mode
                && matches!(
                    failed_probe,
                    instance::Probe::Skipped | instance::Probe::NoListener
                )
            {
                let _ = ipc::ask(&sock, "t", Duration::from_secs(2));
            }
            return;
        }
        Err(e) => {
            eprintln!("{APP}: lock error: {e}");
            std::process::exit(1);
        }
    };

    let mut server = match LineServer::bind(&sock) {
        Ok(Some(s)) => s,
        Ok(None) => {
            eprintln!("{APP}: another instance is listening on {}", sock.display());
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("{APP}: cannot bind {}: {e}", sock.display());
            std::process::exit(1);
        }
    };

    let mut daemon = match StartMenuDaemon::new(table, false) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{APP}: init failed: {e}");
            std::process::exit(1);
        }
    };

    let bound = instance::SocketIdentity::of(&sock);

    if !daemon_mode {
        daemon.show(PageMode::Home, None, false);
    }
    daemon.run_loop(Some(&mut server), false);
    drop(daemon);
    if bound.is_some_and(|b| b.still_owns(&sock)) {
        // Unlinks the socket path on drop.
        drop(server);
    } else {
        // The path now names someone else's socket (or is gone): dropping the server would
        // unlink it unconditionally, so leave it to process exit, which closes the fds.
        std::mem::forget(server);
    }
}

/// Send a UI request to the running daemon. True when it answered `OK`; otherwise records how
/// it failed in `failed` (a real failure wins over "nobody listening").
fn ask_ui(sock: &Path, msg: &str, failed: &mut instance::Probe) -> bool {
    let r = ipc::ask(sock, msg, Duration::from_secs(2));
    let probe = instance::Probe::from_ask(&r, "OK");
    if probe == instance::Probe::Answered {
        return true;
    }
    if probe != instance::Probe::NoListener || *failed == instance::Probe::Skipped {
        *failed = probe;
    }
    false
}

fn try_merge_async_search_hits(
    gen_id: u64,
    current_gen: u64,
    page: PageMode,
    query: &str,
    sd_hits: Vec<SearchHit>,
    apps: &[DesktopApp],
    control_panel_items: &[ControlPanelEntry],
) -> Option<Vec<SearchHit>> {
    let q = query.trim();
    if gen_id != current_gen || page != PageMode::Search || q.is_empty() || sd_hits.is_empty() {
        return None;
    }
    let mut sd_hits = sd_hits;
    localize_app_hits(&mut sd_hits, apps);
    let local_hits = local_search(apps, control_panel_items, q, 24);
    Some(merge_searchd_and_local(sd_hits, local_hits, 24))
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
