//! `thanksos-explorer-rs`: True 1:1 native Rust File Explorer for ThanksOS.
//!
//! Full parity with `thanksos-explorer` at 200% HiDPI:
//! - Exact Dark & Light `look.py` palettes, hand-hinted Arial (`FontRole::Ui`), crisp pre-rendered icons
//! - Multi-tabs, Back/Forward/Up, clickable breadcrumbs + inline edit, live Search, Navigation Pane
//! - Details / Extra Large / Large / Medium / Small / List views + My PC drive bars + image thumbnails
//! - Non-blocking threaded Copy/Move/Trash/Delete/Archive jobs + Copy Progress Dialog + Ctrl+Z Undo/Redo
//! - R8 DaVinci Resolve Converter + R10 BitLocker/LUKS Encrypted Drive Unlock + AppImage Allow & Run
//! - Zero-flicker MIT-SHM, WindowGeomStore, CursorManager, WheelCoalescer, ClipboardManager, XdndTarget,
//!   and `show_menubar_menu_with_expose` seamless flyover dropdowns.

pub mod archive_dialogs;
mod archive_fs;
pub mod archive_job;
pub mod archive_text;
mod archive_write;
pub mod dialogs_ui;
mod dir_watch;
mod drag_ghost;
mod event_drain;
#[allow(clippy::should_implement_trait)] pub mod fs_ops;
mod fs_robust;
mod icons;
mod map_input;
mod menu_order;
mod netdisc;
mod netmap;
mod openwith;
mod options_ui;
mod panels_ui;
mod quicklook;
mod region;
mod render;
mod status_info;
pub mod theme_pal;
mod thumb_queue;
mod titlebar;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use archive_fs::{ArchiveJob, ArchiveTask, Extracted};
use dialogs_ui::PropertiesTarget;
use dir_watch::DirWatcher;
use drag_ghost::{DragActionHint, FileDragGhost, PendingFileDrag};
use fs_ops::SpawnReaped as _;
use fs_ops::{
    ConflictAction, DirEntryItem, DriveInfo, FileJobHandle, FolderPref, JobKind, SortBy,
    UndoAction, UndoStack, ViewMode,
};
use icons::ExplorerIcons;
use thanksos_common_rs::cli::{self, KeySpec, KeyTable};
use thanksos_common_rs::clipboard::ClipboardManager;
use thanksos_common_rs::config;
use thanksos_common_rs::context_menu::{self, MenuItem, MenuMark, MenuOutcome};
use thanksos_common_rs::dialogs::{self, ConfirmOpts};
use thanksos_common_rs::i18n::{self, MsgKey};
use thanksos_common_rs::inotify::FileWatcher;
use thanksos_common_rs::ipc::{self, InstanceLock, LineServer};
use thanksos_common_rs::monitor_scale::WindowScale;
use thanksos_common_rs::paths::{self, XdgKind};
use thanksos_common_rs::shm_surface::{
    self, detect_scale_strict, PhysicalKeys, ShmSurface, XK_DOWN, XK_END, XK_ESCAPE, XK_HOME,
    XK_LEFT, XK_RETURN, XK_RIGHT, XK_UP,
};
use thanksos_common_rs::text::{TextEngine, TextMode};
use thanksos_common_rs::xkb;
use thanksos_common_rs::theme;
use thanksos_common_rs::wheel::WheelCoalescer;
use thanksos_common_rs::window_geom::{self, SavedGeom, WindowGeomStore};
use thanksos_common_rs::x11::{workarea, Rect};
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use thanksos_common_rs::xdnd::{XdndSource, XdndTarget};
use render::{ExplorerTab, InlineRename, LayoutOutput, LineEditState, Location, RenderState};
use serde_json::{json, Map, Value};
use theme_pal::ExplorerPalette;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, NotifyMode, PropMode, Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

const APP: &str = "thanksos-explorer";
const DEFAULT_W_LOG: i32 = 1010;
const DEFAULT_H_LOG: i32 = 640;

const XK_BACKSPACE: u32 = 0xff08;
const XK_TAB: u32 = 0xff09;
const XK_PRIOR: u32 = 0xff55;
const XK_NEXT: u32 = 0xff56;
const XK_MENU: u32 = 0xff67;
const XK_KP_ENTER: u32 = 0xff8d;
const XK_DELETE: u32 = 0xffff;
const XK_F1: u32 = 0xffbe;
const XK_F2: u32 = 0xffbf;
const XK_F3: u32 = 0xffc0;
const XK_F5: u32 = 0xffc2;
const XK_F6: u32 = 0xffc3;
const XK_F10: u32 = 0xffc7;
const XK_F11: u32 = 0xffc8;
const XK_KP_DELETE: u32 = 0xff9f;
const XK_ISO_LEFT_TAB: u32 = 0xfe20;

/// Normalize a keysym for keyboard shortcuts so Caps Lock, uppercase ASCII group-0 tables,
/// or a Cyrillic primary keyboard group never breaks `Ctrl+C`/`Ctrl+V`/`Ctrl+X`/`Ctrl+A`/etc.
pub fn normalize_shortcut_keysym(ks: u32) -> u32 {
    if ks == XK_ISO_LEFT_TAB {
        return XK_TAB;
    }
    if (b'A' as u32..=b'Z' as u32).contains(&ks) {
        return ks + 32;
    }
    // Physical QWERTY fallback for Ukrainian/Cyrillic keysyms if group 0 is Cyrillic
    match ks {
        0x06c6 | 0x06e6 => b'a' as u32, // ф / Ф
        0x06d3 | 0x06f3 => b'c' as u32, // с / С
        0x06d7 | 0x06f7 => b'd' as u32, // в / В
        0x06d5 | 0x06f5 => b'e' as u32, // у / У
        0x06c1 | 0x06e1 => b'f' as u32, // а / А
        0x06d2 | 0x06f2 => b'h' as u32, // р / Р
        0x06db | 0x06fb => b'i' as u32, // ш / Ш
        0x06c4 | 0x06e4 => b'l' as u32, // д / Д
        0x06d4 | 0x06f4 => b'n' as u32, // т / Т
        0x06da | 0x06fa => b'p' as u32, // з / З
        0x06cb | 0x06eb => b'r' as u32, // к / К
        0x06c5 | 0x06e5 => b't' as u32, // е / Е
        0x06cd | 0x06ed => b'v' as u32, // м / М
        0x06c3 | 0x06e3 => b'w' as u32, // ц / Ц
        0x06de | 0x06fe => b'x' as u32, // ч / Ч
        0x06ce | 0x06ee => b'y' as u32, // н / Н
        0x06d1 | 0x06f1 => b'z' as u32, // я / Я
        other => other,
    }
}

/// Resolve a global file-pane shortcut key press into its action ID (layout- & case-independent).
pub fn shortcut_action_for_key(ks: u32, ctrl: bool, shift: bool, alt: bool) -> Option<&'static str> {
    let k = normalize_shortcut_keysym(ks);
    if ctrl && shift && k == b'c' as u32 {
        Some("copy_path")
    } else if ctrl && !alt && k == b'c' as u32 {
        Some("copy")
    } else if ctrl && !alt && k == b'x' as u32 {
        Some("cut")
    } else if ctrl && !alt && k == b'v' as u32 {
        Some("paste")
    } else if ctrl && !alt && k == b'a' as u32 {
        Some("select_all")
    } else if ctrl && !shift && !alt && k == b'd' as u32 {
        Some("duplicate")
    } else if ctrl && !alt && k == b'z' as u32 {
        Some(if shift { "redo" } else { "undo" })
    } else if ctrl && !alt && k == b'y' as u32 {
        Some("redo")
    } else if k == XK_DELETE || k == XK_KP_DELETE {
        Some(if shift { "perm_delete" } else { "trash" })
    } else if alt && k == XK_RETURN {
        Some("props")
    } else {
        None
    }
}

/// Right-click context menu invocation carrying its captured target paths / drive atomically
/// so no unrelated event queued before the menu opens can ever clear or corrupt the target.
struct PendingCtxMenu {
    items: Vec<MenuItem>,
    rx: i32,
    ry: i32,
    ctx_paths: Option<Vec<PathBuf>>,
    drive_ctx: Option<DriveInfo>,
}

impl PendingCtxMenu {
    fn plain(items: Vec<MenuItem>, rx: i32, ry: i32) -> Self {
        Self { items, rx, ry, ctx_paths: None, drive_ctx: None }
    }
}

/// Select `idx` on right-click (if not already part of the selection) and capture the exact
/// right-clicked path(s), falling back to `tab.entries[idx].path` if `filtered` is momentarily
/// out of sync so Properties/Copy/Delete never accidentally fall back to the parent folder.
pub fn capture_right_click_paths(tab: &mut ExplorerTab, idx: usize) -> Option<Vec<PathBuf>> {
    let direct_path = tab.entries.get(idx)?.path.clone();
    if !tab.selected.contains(&idx) {
        tab.selected.clear();
        tab.selected.insert(idx);
        tab.anchor = Some(idx);
    }
    let ps = tab.selected_paths();
    if ps.is_empty() {
        Some(vec![direct_path])
    } else {
        Some(ps)
    }
}

/// Convert an X11 keysym into a printable character: numpad digits / operators here, everything
/// else (ASCII, Latin-1, Unicode keysyms, the Ukrainian legacy `0x06xx` letters) through
/// `thanksos_common_rs::xkb::keysym_to_char`.
pub fn keysym_to_char(sym: u32) -> Option<char> {
    match sym {
        0xffb0..=0xffb9 => char::from_u32(b'0' as u32 + (sym - 0xffb0)),
        0xffaa => Some('*'),
        0xffab => Some('+'),
        0xffad => Some('-'),
        0xffae => Some('.'),
        0xffaf => Some('/'),
        _ => xkb::keysym_to_char(sym),
    }
}

/// Multi-group text decoder over the shared `thanksos_common_rs::xkb::CoreKeymap`: the active
/// layout group (state bits 13-14, US + Ukrainian), Shift, Caps Lock and AltGr (level 3).
struct XkbTextDecoder {
    map: xkb::CoreKeymap,
    level3: u16,
}

impl XkbTextDecoder {
    fn from_connection(conn: &RustConnection) -> Self {
        let map = xkb::CoreKeymap::from_connection(conn);
        let level3 = xkb::level3_mask(conn, &map);
        Self { map, level3 }
    }

    fn decode_char(&self, detail: u8, state: u16) -> Option<char> {
        if self.map.is_empty() {
            return None;
        }
        keysym_to_char(self.map.lookup_with_level3(detail, state, self.level3))
    }
}

/// Character typed by one `KeyPress` in the active layout (US, Ukrainian, ...), for the dialogs.
pub(crate) fn typed_char(conn: &RustConnection, keycode: u8, state: u16) -> Option<char> {
    if keycode < conn.setup().min_keycode {
        return None;
    }
    let rep = conn.get_keyboard_mapping(keycode, 1).ok()?.reply().ok()?;
    XkbTextDecoder {
        map: xkb::CoreKeymap::from_parts(keycode, usize::from(rep.keysyms_per_keycode), rep.keysyms),
        level3: xkb::DEFAULT_LEVEL3_MASK,
    }
    .decode_char(keycode, state)
}

/// A slow second click must come at least this long after the previous click on the same item
/// (anything quicker is a double-click in progress).
pub const SLOW_CLICK_MIN_MS: u128 = 600;
/// ... and at most this long after it: an item left selected a while ago never pops a rename box
/// when it is clicked again (F2 / context menu Rename still work at any time).
pub const SLOW_CLICK_MAX_MS: u128 = 3000;
/// A click this soon after the window got focus is the focus-activating click: never a rename.
pub const FOCUS_CLICK_GUARD: Duration = Duration::from_millis(400);
/// Rename starts this long after the button release, so the second click of a double-click
/// (which opens the item) cancels it instead of landing inside a freshly opened rename box.
pub const SLOW_RENAME_DELAY: Duration = Duration::from_millis(500);

/// Everything the slow-click-to-rename decision looks at, captured at `ButtonPress`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SlowClick {
    /// The window already had focus before this press (and not just a moment ago).
    pub window_focused: bool,
    /// This item was the one and only selected item before the press.
    pub was_sole_selected: bool,
    /// The press is the second click of a double-click.
    pub is_dbl: bool,
    /// The press landed on the filename label (not the icon / thumbnail / empty tile area).
    pub on_label: bool,
    /// Ctrl, Shift or Alt is held.
    pub modifiers: bool,
    /// Time since the previous click on this same item; `None` when the previous click was
    /// anywhere else (or there was none: keyboard selection, focus change, scroll ...).
    pub same_item_elapsed_ms: Option<u128>,
}

/// Classic desktop rule for slow-click rename: a deliberate second plain click on the filename
/// label of the already sole-selected item of a focused window, within
/// `SLOW_CLICK_MIN_MS..=SLOW_CLICK_MAX_MS` of the previous click on that same item.
pub fn should_trigger_slow_click_rename(c: SlowClick) -> bool {
    c.window_focused
        && c.was_sole_selected
        && !c.is_dbl
        && c.on_label
        && !c.modifiers
        && c
            .same_item_elapsed_ms
            .is_some_and(|ms| (SLOW_CLICK_MIN_MS..=SLOW_CLICK_MAX_MS).contains(&ms))
}

/// Whether a click counts as landing on the window's focused state: the window must be active
/// and must not have gained focus within `FOCUS_CLICK_GUARD` (that press is the click-to-focus).
pub fn window_focused_for_click(active_window: bool, focus_gained_ago: Option<Duration>) -> bool {
    active_window && focus_gained_ago.is_none_or(|d| d >= FOCUS_CLICK_GUARD)
}

/// True when the press point lies on the filename label of item `idx`.
pub fn click_on_label(label_rects: &[(usize, i32, i32, i32, i32)], idx: usize, x: i32, y: i32) -> bool {
    label_rects
        .iter()
        .any(|&(i, lx, ly, lw, lh)| i == idx && rect_contains((lx, ly, lw, lh), x, y))
}

/// True when the press point lies in the file-drag region of item `idx`:
/// - In Details view, the entire `Name` column (`[icon_x .. name_col_right]`, past the expand
///   chevron) is draggable for files; presses in `Date modified` / `Type` / `Size` or the right
///   margin return `false` so a pointer drag starts rubber-band marquee selection instead.
/// - In all non-Details views (List, Icons, Tiles), the entire item cell is draggable.
pub fn on_name_drag_zone(
    view: ViewMode,
    details_drag_rects: &[(usize, i32, i32, i32, i32)],
    idx: usize,
    x: i32,
    y: i32,
) -> bool {
    if view != ViewMode::Details {
        return true;
    }
    details_drag_rects
        .iter()
        .any(|&(i, dx, dy, dw, dh)| i == idx && rect_contains((dx, dy, dw, dh), x, y))
}

/// Compute the active marquee rectangle from press `origin` and pointer `cur` once
/// movement crosses `threshold` (or keep updating an already-active marquee).
pub fn compute_marquee_rect(
    origin: (i32, i32),
    cur: (i32, i32),
    threshold: i32,
    already_active: bool,
) -> Option<(i32, i32, i32, i32)> {
    let x0 = origin.0.min(cur.0);
    let y0 = origin.1.min(cur.1);
    let rw = (cur.0 - origin.0).abs();
    let rh = (cur.1 - origin.1).abs();
    if already_active || rw > threshold || rh > threshold {
        Some((x0, y0, rw, rh))
    } else {
        None
    }
}

/// Replace `selected` with every item in `item_rects` whose bounds intersect `marquee`.
pub fn select_items_in_marquee(
    marquee: (i32, i32, i32, i32),
    item_rects: &[(usize, i32, i32, i32, i32)],
    selected: &mut HashSet<usize>,
) {
    let (x0, y0, rw, rh) = marquee;
    let x1 = x0 + rw.max(1);
    let y1 = y0 + rh.max(1);
    selected.clear();
    for &(idx, ix, iy, iw, ih) in item_rects {
        if ix < x1 && ix + iw > x0 && iy < y1 && iy + ih > y0 {
            selected.insert(idx);
        }
    }
}

/// Ctrl+marquee selection: preserves `base_selected` and toggles every item intersecting `marquee`.
pub fn select_items_in_marquee_additive(
    marquee: (i32, i32, i32, i32),
    item_rects: &[(usize, i32, i32, i32, i32)],
    base_selected: &HashSet<usize>,
    selected: &mut HashSet<usize>,
) {
    let (x0, y0, rw, rh) = marquee;
    let x1 = x0 + rw.max(1);
    let y1 = y0 + rh.max(1);
    selected.clone_from(base_selected);
    for &(idx, ix, iy, iw, ih) in item_rects {
        if ix < x1 && ix + iw > x0 && iy < y1 && iy + ih > y0 && !selected.remove(&idx) {
            selected.insert(idx);
        }
    }
}

/// Decide default drag-and-drop operation from filesystem locality and modifiers:
/// - `Ctrl` always forces `Copy`
/// - `Shift` always forces `Move` (even across filesystems)
/// - Same filesystem (`same_fs == true`) defaults to `Move`
/// - Cross-filesystem (`same_fs == false`) defaults to `Copy`
pub fn drag_drop_job_kind_for_devs(same_fs: bool, ctrl: bool, shift: bool) -> JobKind {
    if ctrl {
        JobKind::Copy
    } else if shift || same_fs {
        JobKind::Move
    } else {
        JobKind::Copy
    }
}

/// Compare source & destination `st_dev` (`MetadataExt::dev()`) to choose `Copy` vs `Move`.
pub fn drag_drop_job_kind(sources: &[PathBuf], dest_dir: &Path, ctrl: bool, shift: bool) -> JobKind {
    if ctrl {
        return JobKind::Copy;
    }
    if shift {
        return JobKind::Move;
    }
    let same_fs = fs::metadata(dest_dir)
        .ok()
        .map(|m| m.dev())
        .is_some_and(|dest_dev| {
            !sources.is_empty()
                && sources
                    .iter()
                    .all(|s| fs::symlink_metadata(s).ok().is_some_and(|m| m.dev() == dest_dev))
        });
    drag_drop_job_kind_for_devs(same_fs, ctrl, shift)
}

/// Advance keyboard cursor/range selection on `tab` while keeping `tab.anchor` fixed during `Shift`
/// and tracking the moving caret in `tab.focus_idx` so `Shift+Arrow` smoothly extends past 2+ items.
pub fn step_keyboard_selection(
    tab: &mut ExplorerTab,
    ks: u32,
    shift: bool,
    cols: usize,
    vis_rows: usize,
) -> Option<usize> {
    let len = tab.filtered.len();
    if len == 0 {
        return None;
    }
    let cur_pos = tab
        .focus_idx
        .or(tab.anchor)
        .and_then(|a| tab.filtered.iter().position(|&x| x == a))
        .or_else(|| {
            tab.selected
                .iter()
                .next()
                .and_then(|s| tab.filtered.iter().position(|x| x == s))
        });
    let page = (vis_rows * cols).max(1);
    let next_pos = match (cur_pos, ks) {
        (None, XK_END) => len - 1,
        (None, _) => 0,
        (Some(p), XK_DOWN) => (p + cols).min(len - 1),
        (Some(p), XK_UP) => p.saturating_sub(cols),
        (Some(p), XK_RIGHT) => (p + 1).min(len - 1),
        (Some(p), XK_LEFT) => p.saturating_sub(1),
        (Some(_), XK_HOME) => 0,
        (Some(_), XK_END) => len - 1,
        (Some(p), XK_NEXT) => (p + page).min(len - 1),
        (Some(p), XK_PRIOR) => p.saturating_sub(page),
        (Some(p), _) => p,
    };
    let idx = tab.filtered[next_pos];
    if shift {
        let anc_pos = tab
            .anchor
            .and_then(|a| tab.filtered.iter().position(|&x| x == a))
            .or(cur_pos)
            .unwrap_or(0);
        let (lo, hi) = if anc_pos <= next_pos {
            (anc_pos, next_pos)
        } else {
            (next_pos, anc_pos)
        };
        tab.selected.clear();
        for &fi in &tab.filtered[lo..=hi] {
            tab.selected.insert(fi);
        }
        if tab.anchor.is_none() {
            tab.anchor = Some(tab.filtered[anc_pos]);
        }
        tab.focus_idx = Some(idx);
    } else {
        tab.selected.clear();
        tab.selected.insert(idx);
        tab.anchor = Some(idx);
        tab.focus_idx = Some(idx);
    }
    Some(next_pos)
}

/// A slow-click rename armed at button release, started only after `due` if nothing else
/// (another click, a key, focus loss, selection or folder change) happened meanwhile.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingSlowRename {
    tab: usize,
    idx: usize,
    path: PathBuf,
    due: Instant,
}

impl PendingSlowRename {
    /// The rename may start now: still the same tab, the same sole-selected entry, focused window.
    fn ready(&self, now: Instant, active_tab: usize, tab: &ExplorerTab, active_window: bool) -> bool {
        now >= self.due
            && active_window
            && self.tab == active_tab
            && tab.selected.len() == 1
            && tab.selected.contains(&self.idx)
            && tab.entries.get(self.idx).is_some_and(|e| e.path == self.path)
    }
}

/// F2 / context menu Rename: start inline rename on the sole selected entry right away
/// (no slow-click timing, focus or label rules apply to the explicit command).
fn rename_for_sole_selection(tab: &ExplorerTab) -> Option<InlineRename> {
    if tab.selected.len() != 1 {
        return None;
    }
    let idx = *tab.selected.iter().next()?;
    tab.entries.get(idx).map(|e| InlineRename::start(idx, &e.name, e.is_dir))
}

fn rect_contains(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    r.2 > 0 && r.3 > 0 && x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// Commit an active inline rename cleanly to disk (recording UndoAction + re-selecting the renamed item).
fn commit_inline_rename(
    inline_rename: &mut Option<InlineRename>,
    tab: &mut ExplorerTab,
    cfg: &ExplorerConfig,
    undo_stack: &mut UndoStack,
    status_notice: &mut Option<(String, Instant)>,
) -> bool {
    let Some(ren) = inline_rename.take() else {
        return false;
    };
    let new_name = ren.text.trim().to_string();
    if new_name.is_empty() || new_name == "." || new_name == ".." || new_name.contains('/') {
        return false;
    }
    let Some(ent) = tab.entries.get(ren.idx).cloned() else {
        return false;
    };
    if new_name == ent.name {
        return false;
    }
    if let (Some(member), Some((archive, _))) = (ent.archive_member.as_ref(), tab.loc.as_archive()) {
        let archive = archive.clone();
        let job = FileJobHandle::new(JobKind::Extract, std::slice::from_ref(&archive), &archive);
        return match archive_write::rename_in_archive(&archive, member, &new_name, &job) {
            Ok(renamed) => {
                tab.reload(cfg.show_hidden, cfg.folders_first);
                tab.select_archive_members(&[renamed]);
                *status_notice = Some((format!("Renamed to '{new_name}' in the archive"), Instant::now()));
                true
            }
            Err(e) => {
                *status_notice = Some((e, Instant::now()));
                false
            }
        };
    }
    if fs_ops::fenced_out(&ent.path) {
        return false;
    }
    let dst = ent.path.parent().unwrap_or(Path::new("/")).join(&new_name);
    if dst == ent.path {
        return false;
    }
    // Never overwrites; a case-only change (photo.JPG -> photo.jpg) also works on
    // case-insensitive SMB shares and FAT / exFAT / NTFS drives.
    if fs::symlink_metadata(&dst).is_ok() && !fs_robust::is_case_alias(&ent.path, &dst) {
        *status_notice = Some((format!("'{new_name}' already exists"), Instant::now()));
        return false;
    }
    match fs_robust::rename_no_clobber(&ent.path, &dst) {
        Ok(()) => {
            undo_stack.push(UndoAction::Rename {
                from: ent.path,
                to: dst.clone(),
            });
            if matches!(tab.loc, Location::Search { .. } | Location::Recent) {
                // Update entry in-place without wiping search results!
                if let Some(updated) = fs_ops::entry_from_path(&dst) {
                    if ren.idx < tab.entries.len() {
                        tab.entries[ren.idx] = updated;
                    }
                }
                tab.sort_preserving_selection(cfg.folders_first);
            } else {
                tab.reload(cfg.show_hidden, cfg.folders_first);
            }
            if let Some(ni) = tab.entries.iter().position(|e| e.path == dst) {
                tab.selected.clear();
                tab.selected.insert(ni);
                tab.anchor = Some(ni);
            }
            true
        }
        Err(e) => {
            *status_notice = Some((format!("Rename failed: {e}"), Instant::now()));
            false
        }
    }
}

/// This PC re-reads the drive list this often while it is on screen.
const DRIVE_REFRESH_EVERY: Duration = Duration::from_secs(15);
/// Longest idle sleep: everything else wakes `poll` through an fd (X11, IPC, inotify) or a
/// signal; this only bounds a SIGTERM that lands between the STOP check and `poll`.
const IDLE_POLL_MAX_MS: i32 = 30_000;

/// What the main loop is waiting on besides its file descriptors.
#[derive(Debug, Clone, Copy, Default)]
struct IdleWork {
    /// Middle-click autoscroll is active and needs smooth ~83 Hz glide ticks.
    autoscroll: bool,
    /// Thumbnails, status facts, search results or an archive index are being built.
    loading: bool,
    /// File / archive jobs, a dir-change debounce or a notice / type-ahead that expires.
    jobs: bool,
    /// The startup SMB reconnect thread has not reported back yet.
    reconnect_pending: bool,
    /// Time until This PC refreshes its drives (only while it is shown).
    drive_refresh_in: Option<Duration>,
}

/// `poll` timeout: short only while something is in flight, otherwise sleep until the next
/// deadline (0 % CPU when idle instead of a fixed 4 Hz tick).
fn idle_poll_timeout_ms(w: IdleWork) -> i32 {
    if w.autoscroll {
        return AUTOSCROLL_POLL_MS;
    }
    if w.loading {
        return 25;
    }
    if w.jobs {
        return 50;
    }
    if w.reconnect_pending {
        return 250;
    }
    match w.drive_refresh_in {
        Some(d) => i32::try_from(d.as_millis()).unwrap_or(IDLE_POLL_MAX_MS).clamp(10, IDLE_POLL_MAX_MS),
        None => IDLE_POLL_MAX_MS,
    }
}

const AUTOSCROLL_DEADZONE_LPX: f64 = 10.0;
const AUTOSCROLL_DRAG_THRESH_LPX: f64 = 12.0;
const AUTOSCROLL_CLICK_TOGGLE_MS: u64 = 250;
const AUTOSCROLL_MAX_SPEED_LPX: f64 = 4200.0;
const AUTOSCROLL_POLL_MS: i32 = 12;

/// Browser-style progressive vertical autoscroll speed (logical pixels / second).
/// Returns `0.0` inside the deadzone (`|dy_lpx| < 10.0`).
fn autoscroll_speed_lpx_per_sec(dy_lpx: f64) -> f64 {
    let abs_dy = dy_lpx.abs();
    if abs_dy < AUTOSCROLL_DEADZONE_LPX {
        return 0.0;
    }
    let eff = abs_dy - AUTOSCROLL_DEADZONE_LPX;
    let mag = (eff * 3.8 + eff * eff * 0.045).min(AUTOSCROLL_MAX_SPEED_LPX);
    mag * dy_lpx.signum()
}

/// Active middle-click autoscroll session anchored in a scrollable content pane.
#[derive(Debug, Clone)]
struct MiddleAutoscroll {
    pane: usize,
    anchor_x: i32,
    anchor_y: i32,
    cur_x: i32,
    cur_y: i32,
    started_at: Instant,
    last_tick: Instant,
    moved_past_deadzone: bool,
    button_held: bool,
    accum: f64,
}

impl MiddleAutoscroll {
    fn start(pane: usize, anchor_x: i32, anchor_y: i32, now: Instant) -> Self {
        Self {
            pane,
            anchor_x,
            anchor_y,
            cur_x: anchor_x,
            cur_y: anchor_y,
            started_at: now,
            last_tick: now,
            moved_past_deadzone: false,
            button_held: true,
            accum: 0.0,
        }
    }

    fn update_pointer(&mut self, mx: i32, my: i32, scale: f32) {
        self.cur_x = mx;
        self.cur_y = my;
        let inv_scale = 1.0 / (scale.max(0.5) as f64);
        let dx_lpx = (mx - self.anchor_x) as f64 * inv_scale;
        let dy_lpx = (my - self.anchor_y) as f64 * inv_scale;
        if dx_lpx.hypot(dy_lpx) > AUTOSCROLL_DRAG_THRESH_LPX {
            self.moved_past_deadzone = true;
        }
    }

    /// Handle middle button release. Returns `true` if autoscroll should exit immediately
    /// (hold-and-drag mode), or `false` if it should remain latched ON (click-toggle mode).
    fn on_middle_release(&mut self, now: Instant) -> bool {
        self.button_held = false;
        if self.moved_past_deadzone {
            return true;
        }
        let _quick = now.saturating_duration_since(self.started_at)
            <= Duration::from_millis(AUTOSCROLL_CLICK_TOGGLE_MS);
        false
    }

    /// Advance smooth velocity-based scrolling for elapsed time `now - last_tick`.
    /// Returns `true` only when `*scroll` actually changed.
    fn tick(
        &mut self,
        now: Instant,
        scale: f32,
        row_h_lpx: f64,
        scroll: &mut i32,
        max_scroll: i32,
    ) -> bool {
        let dt_secs = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f64()
            .min(0.1);
        self.last_tick = now;
        if dt_secs <= 0.0 || max_scroll <= 0 {
            return false;
        }
        let dy_lpx = (self.cur_y - self.anchor_y) as f64 / (scale.max(0.5) as f64);
        let speed = autoscroll_speed_lpx_per_sec(dy_lpx);
        if speed == 0.0 {
            self.accum = 0.0;
            return false;
        }
        if (speed > 0.0 && self.accum < 0.0) || (speed < 0.0 && self.accum > 0.0) {
            self.accum = 0.0;
        }
        self.accum += speed * dt_secs;
        let row_h = row_h_lpx.max(1.0);
        let step_rows = (self.accum / row_h).trunc() as i32;
        if step_rows == 0 {
            return false;
        }
        self.accum -= (step_rows as f64) * row_h;
        let next = (*scroll + step_rows).clamp(0, max_scroll);
        if next != *scroll {
            *scroll = next;
            true
        } else {
            self.accum = 0.0;
            false
        }
    }
}

/// Outcome of a middle mouse press (`detail == 2`) when autoscroll is not yet active.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MiddlePressAction {
    ArmCloseTab(usize),
    OpenFolderNewTab(Location),
    StartAutoscroll { pane: usize },
    None,
}

#[allow(clippy::too_many_arguments)]
fn decide_middle_press(
    hit_id: Option<&str>,
    mx: i32,
    my: i32,
    content_rect: (i32, i32, i32, i32),
    max_scroll: i32,
    pane2_content_rect: Option<(i32, i32, i32, i32)>,
    pane2_max_scroll: i32,
    primary_tab: &ExplorerTab,
    secondary_tab: Option<&ExplorerTab>,
    pins: &[PathBuf],
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) -> MiddlePressAction {
    if let Some(hid) = hit_id {
        if let Some(rest) = hid.strip_prefix("ftab:").or_else(|| hid.strip_prefix("ftab_close:")) {
            if let Ok(ti) = rest.parse::<usize>() {
                return MiddlePressAction::ArmCloseTab(ti);
            }
            return MiddlePressAction::None;
        }
        if let Some(rest) = hid.strip_prefix("row:") {
            if let Ok(idx) = rest.parse::<usize>() {
                if let Some(e) = primary_tab.entries.get(idx) {
                    if e.is_dir {
                        return MiddlePressAction::OpenFolderNewTab(primary_tab.loc.folder_of_entry(e));
                    }
                    if max_scroll > 0 && rect_contains(content_rect, mx, my) {
                        return MiddlePressAction::StartAutoscroll { pane: 0 };
                    }
                }
            }
            return MiddlePressAction::None;
        }
        if let Some(rest) = hid.strip_prefix("pane2:row:") {
            if let Ok(idx) = rest.parse::<usize>() {
                if let Some(t2) = secondary_tab {
                    if let Some(e) = t2.entries.get(idx) {
                        if e.is_dir {
                            return MiddlePressAction::OpenFolderNewTab(t2.loc.folder_of_entry(e));
                        }
                        if pane2_max_scroll > 0
                            && pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my))
                        {
                            return MiddlePressAction::StartAutoscroll { pane: 1 };
                        }
                    }
                }
            }
            return MiddlePressAction::None;
        }
        if let Some(rest) = hid.strip_prefix("navpin:") {
            if let Ok(pi) = rest.parse::<usize>() {
                if let Some(p) = pins.get(pi) {
                    return MiddlePressAction::OpenFolderNewTab(Location::Dir(p.clone()));
                }
            }
            return MiddlePressAction::None;
        }
        if let Some(rest) = hid.strip_prefix("navdrv:") {
            if let Ok(di) = rest.parse::<usize>() {
                if let Some(mp) = local_drives
                    .iter()
                    .chain(net_drives.iter())
                    .nth(di)
                    .and_then(|d| d.mount_point.clone())
                {
                    return MiddlePressAction::OpenFolderNewTab(Location::Dir(mp));
                }
            }
            return MiddlePressAction::None;
        }
        match hid {
            "navitem:qa" => return MiddlePressAction::OpenFolderNewTab(Location::QuickAccess),
            "navitem:recent" => return MiddlePressAction::OpenFolderNewTab(Location::Recent),
            "navitem:pc" => return MiddlePressAction::OpenFolderNewTab(Location::ThisPc),
            "navitem:net" => return MiddlePressAction::OpenFolderNewTab(Location::Network),
            "navitem:trash" => return MiddlePressAction::OpenFolderNewTab(Location::Trash),
            _ => return MiddlePressAction::None,
        }
    }

    if pane2_max_scroll > 0 && pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my)) {
        return MiddlePressAction::StartAutoscroll { pane: 1 };
    }
    if max_scroll > 0 && rect_contains(content_rect, mx, my) {
        return MiddlePressAction::StartAutoscroll { pane: 0 };
    }
    MiddlePressAction::None
}

/// Handle a button press while autoscroll is already active: cancels autoscroll and returns
/// `true` when the press should be swallowed (buttons 1/2/3).
fn cancel_autoscroll_on_press(autoscroll: &mut Option<MiddleAutoscroll>, detail: u8) -> bool {
    if autoscroll.take().is_some() {
        matches!(detail, 1..=3)
    } else {
        false
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sig(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn install_signals() {
    unsafe {
        libc::signal(
            libc::SIGTERM,
            on_sig as *const () as usize as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            on_sig as *const () as usize as libc::sighandler_t,
        );
    }
}

fn socket_path() -> PathBuf {
    if let Ok(s) = env::var("THANKSOS_EXPLORER_SERVER") {
        if !s.is_empty() {
            return if s.starts_with('/') {
                PathBuf::from(s)
            } else {
                paths::runtime_dir().join(format!("{s}.sock"))
            };
        }
    }
    ipc::socket_path(APP, false)
}

fn config_path() -> PathBuf {
    if let Ok(p) = env::var("THANKSOS_EXPLORER_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    paths::xdg_base(XdgKind::Config)
        .join("thanksos")
        .join("explorer")
        .join("config.json")
}

fn default_pins() -> Vec<PathBuf> {
    let home = paths::home_dir();
    ["Desktop", "Downloads", "Documents", "Pictures"]
        .iter()
        .map(|n| home.join(n))
        .filter(|p| p.is_dir())
        .collect()
}

fn key_table() -> KeyTable {
    let mut t = KeyTable::new();
    t.insert("show_hidden", KeySpec::bool(false, "Hidden items are listed"));
    t.insert("show_ext", KeySpec::bool(true, "File name extensions are shown"));
    t.insert("hide_empty_drives", KeySpec::bool(false, "Hide empty drives in My PC"));
    t.insert(
        "view",
        KeySpec::word(
            "details",
            &["xlarge", "large", "medium", "small", "list", "details"],
            "Default view of folders without their own choice",
        ),
    );
    t.insert("folders_first", KeySpec::bool(true, "Folders stay on top"));
    t.insert("folder_previews", KeySpec::bool(true, "Folder icons show a preview of their contents"));
    t.insert("nav_visible", KeySpec::bool(true, "Navigation pane is shown"));
    t.insert("confirm_trash", KeySpec::bool(true, "Ask before moving items to the Recycle Bin"));
    t.insert("index_search", KeySpec::bool(true, "Search uses the shell Search index"));
    t.insert("search_contents", KeySpec::bool(false, "Search inside plain text file contents"));
    t.insert("search_hidden", KeySpec::bool(false, "Include hidden and system files in search"));
    t.insert("autoscroll", KeySpec::bool(true, "Middle click starts autoscroll"));
    t.insert("double_click_up", KeySpec::bool(true, "Double-click empty space to go up one folder"));
    t.insert(
        "open_to",
        KeySpec::word("this_pc", &["this_pc", "quick_access"], "Default startup location"),
    );
    t.insert("open_new_window", KeySpec::bool(false, "Open each folder in its own window"));
    t.insert("restore_session", KeySpec::bool(false, "Restore previous folder tabs at launch"));
    t.insert("details_pane", KeySpec::bool(false, "Show the Details / Preview pane"));
    t.insert("show_col_tags", KeySpec::bool(false, "Show Tags column in Details view"));
    t.insert("show_col_rating", KeySpec::bool(false, "Show Rating column in Details view"));
    t.insert("qat_props", KeySpec::bool(true, "Show Properties in Quick Access Toolbar"));
    t.insert("qat_new_folder", KeySpec::bool(true, "Show New folder in Quick Access Toolbar"));
    t.insert("show_ribbon", KeySpec::bool(true, "Show Ribbon / Menubar tab row"));
    t.insert(
        "folder_icons",
        KeySpec::word("esports", &["classic", "esports"], "Folder icon set: classic or esports"),
    );
    t.insert("menu_tools", KeySpec::bool(true, "Show menu customization tools"));
    t.insert(
        "resolve_convert_menu",
        KeySpec::word(
            "auto",
            &["auto", "always", "off"],
            "Show Convert for DaVinci Resolve menu on video files",
        ),
    );
    t
}

#[derive(Clone)]
struct ExplorerConfig {
    show_hidden: bool,
    show_ext: bool,
    hide_empty_drives: bool,
    default_view: ViewMode,
    folders_first: bool,
    folder_previews: bool,
    nav_visible: bool,
    nav_width: i32,
    confirm_trash: bool,
    index_search: bool,
    search_contents: bool,
    search_hidden: bool,
    autoscroll: bool,
    double_click_up: bool,
    open_to: String,
    open_new_window: bool,
    restore_session: bool,
    details_pane: bool,
    show_col_tags: bool,
    show_col_rating: bool,
    qat_props: bool,
    qat_new_folder: bool,
    show_ribbon: bool,
    folder_icons: String,
    menu_tools: bool,
    resolve_convert_menu: String,
    native_frame: bool,
    pins: Vec<PathBuf>,
    address_history: Vec<String>,
    letters: HashMap<String, String>,
    drive_names: HashMap<String, String>,
    hosts: HashMap<String, String>,
    mapped: Vec<netmap::MappedEntry>,
    map_history: Vec<String>,
    col_widths: [i32; 4],
    collapsed_groups: HashSet<String>,
    menu_custom: menu_order::MenuCustomization,
    trash_limits: HashMap<String, fs_ops::TrashLimit>,
}

impl ExplorerConfig {
    fn load() -> Self {
        Self::load_from(config_path())
    }

    /// Never panics: a missing, empty, truncated or non-object file gives the defaults, and
    /// out-of-range numbers are clamped (before narrowing, so huge values cannot wrap).
    fn load_from(cfg_p: PathBuf) -> Self {
        let map = config::read(&cfg_p);
        let get_b = |k: &str, d: bool| map.get(k).and_then(Value::as_bool).unwrap_or(d);
        let get_s = |k: &str, d: &str| {
            map.get(k)
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| d.to_string())
        };

        let pins = map
            .get("pins")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| *s != "---" && s.starts_with('/'))
                    .map(PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(default_pins);

        let address_history = map
            .get("address_history")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .take(20)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut letters: HashMap<String, String> = HashMap::new();
        letters.insert("/".into(), "C".into());
        if let Some(obj) = map.get("letters").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    letters.insert(k.clone(), s.to_string());
                }
            }
        }

        let mut drive_names: HashMap<String, String> = HashMap::new();
        if let Some(obj) = map.get("drive_names").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    drive_names.insert(k.clone(), s.to_string());
                }
            }
        }
        if let Some(dir) = cfg_p.parent() {
            fs_ops::load_drives_json_overrides(dir, &mut letters, &mut drive_names);
        }

        let mut hosts: HashMap<String, String> = HashMap::new();
        if let Some(obj) = map.get("hosts").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    hosts.insert(k.clone(), s.to_string());
                }
            }
        }

        let mut col_widths = [330, 130, 150, 90];
        if let Some(arr) = map.get("columns").and_then(Value::as_array) {
            for (i, slot) in col_widths.iter_mut().enumerate() {
                if let Some(n) = arr.get(i).and_then(Value::as_i64) {
                    *slot = n.clamp(50, 800) as i32;
                }
            }
        }

        let collapsed_groups = map
            .get("collapsed")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let menu_custom = menu_order::MenuCustomization::load_from(&cfg_p);
        let mapped = netmap::load_mapped_from_map(&map);
        let map_history = netmap::load_history_from_map(&map);
        let mut trash_limits: HashMap<String, fs_ops::TrashLimit> = HashMap::new();
        if let Some(obj) = map.get("trash_limits").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(vo) = v.as_object() {
                    let max_mb = vo.get("max_mb").and_then(Value::as_u64);
                    let immediate = vo.get("immediate").and_then(Value::as_bool).unwrap_or(false);
                    trash_limits.insert(k.clone(), fs_ops::TrashLimit { max_mb, immediate });
                }
            }
        }

        Self {
            show_hidden: get_b("show_hidden", false),
            show_ext: get_b("show_ext", true),
            hide_empty_drives: get_b("hide_empty_drives", false),
            default_view: ViewMode::from_str(&get_s("view", "details")),
            folders_first: get_b("folders_first", true),
            folder_previews: get_b("folder_previews", true),
            nav_visible: get_b("nav_visible", true),
            nav_width: map
                .get("nav_width")
                .and_then(Value::as_i64)
                .map(|n| n.clamp(120, 420) as i32)
                .unwrap_or(200),
            confirm_trash: get_b("confirm_trash", true),
            index_search: get_b("index_search", true),
            search_contents: get_b("search_contents", false),
            search_hidden: get_b("search_hidden", false),
            autoscroll: get_b("autoscroll", true),
            double_click_up: get_b("double_click_up", true),
            open_to: match get_s("open_to", "this_pc").as_str() {
                "quick_access" => "quick_access".to_string(),
                _ => "this_pc".to_string(),
            },
            open_new_window: get_b("open_new_window", false),
            restore_session: get_b("restore_session", false),
            details_pane: get_b("details_pane", false),
            show_col_tags: get_b("show_col_tags", false),
            show_col_rating: get_b("show_col_rating", false),
            qat_props: get_b("qat_props", true),
            qat_new_folder: get_b("qat_new_folder", true),
            show_ribbon: get_b("show_ribbon", true),
            folder_icons: get_s("folder_icons", "esports"),
            menu_tools: get_b("menu_tools", true),
            resolve_convert_menu: get_s("resolve_convert_menu", "auto"),
            native_frame: get_b("native_frame", false),
            pins,
            address_history,
            letters,
            drive_names,
            hosts,
            mapped,
            map_history,
            col_widths,
            collapsed_groups,
            menu_custom,
            trash_limits,
        }
    }

    fn save_key(&self, k: &str, v: Value) {
        let mut ch = Map::new();
        ch.insert(k.into(), v);
        let _ = config::merge_write(&config_path(), &ch, &[], true);
    }

    fn save_pins(&self) {
        let arr: Vec<Value> = self
            .pins
            .iter()
            .map(|p| Value::String(p.to_string_lossy().into_owned()))
            .collect();
        self.save_key("pins", Value::Array(arr));
    }

    fn push_address_history(&mut self, entry: &str) {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            return;
        }
        self.address_history.retain(|s| s != trimmed);
        self.address_history.insert(0, trimmed.to_string());
        self.address_history.truncate(20);
        let arr: Vec<Value> = self
            .address_history
            .iter()
            .map(|s| Value::String(s.clone()))
            .collect();
        self.save_key("address_history", Value::Array(arr));
    }

    fn settings_json(&self, tab: Option<&ExplorerTab>) -> Value {
        let sort_val = tab.map(|t| t.sort.as_str()).unwrap_or("name");
        json!({
            "show_hidden": self.show_hidden,
            "show_ext": self.show_ext,
            "hide_empty_drives": self.hide_empty_drives,
            "view": self.default_view.as_str(),
            "folders_first": self.folders_first,
            "folder_previews": self.folder_previews,
            "nav_visible": self.nav_visible,
            "confirm_trash": self.confirm_trash,
            "index_search": self.index_search,
            "search_contents": self.search_contents,
            "search_hidden": self.search_hidden,
            "autoscroll": self.autoscroll,
            "double_click_up": self.double_click_up,
            "open_to": self.open_to,
            "open_new_window": self.open_new_window,
            "restore_session": self.restore_session,
            "details_pane": self.details_pane,
            "show_col_tags": self.show_col_tags,
            "show_col_rating": self.show_col_rating,
            "qat_props": self.qat_props,
            "qat_new_folder": self.qat_new_folder,
            "show_ribbon": self.show_ribbon,
            "folder_icons": self.folder_icons,
            "menu_tools": self.menu_tools,
            "resolve_convert_menu": self.resolve_convert_menu,
            "pins": self.pins.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "sort": sort_val,
        })
    }

    fn get_key_value(&self, k: &str, tab: Option<&ExplorerTab>) -> Option<Value> {
        match k {
            "show_hidden" => Some(json!(self.show_hidden)),
            "show_ext" => Some(json!(self.show_ext)),
            "hide_empty_drives" => Some(json!(self.hide_empty_drives)),
            "view" => Some(json!(self.default_view.as_str())),
            "folders_first" => Some(json!(self.folders_first)),
            "folder_previews" => Some(json!(self.folder_previews)),
            "nav_visible" => Some(json!(self.nav_visible)),
            "confirm_trash" => Some(json!(self.confirm_trash)),
            "index_search" => Some(json!(self.index_search)),
            "search_contents" => Some(json!(self.search_contents)),
            "search_hidden" => Some(json!(self.search_hidden)),
            "autoscroll" => Some(json!(self.autoscroll)),
            "double_click_up" => Some(json!(self.double_click_up)),
            "open_to" => Some(json!(self.open_to)),
            "open_new_window" => Some(json!(self.open_new_window)),
            "restore_session" => Some(json!(self.restore_session)),
            "details_pane" => Some(json!(self.details_pane)),
            "show_col_tags" => Some(json!(self.show_col_tags)),
            "show_col_rating" => Some(json!(self.show_col_rating)),
            "qat_props" => Some(json!(self.qat_props)),
            "qat_new_folder" => Some(json!(self.qat_new_folder)),
            "show_ribbon" => Some(json!(self.show_ribbon)),
            "folder_icons" => Some(json!(self.folder_icons)),
            "menu_tools" => Some(json!(self.menu_tools)),
            "resolve_convert_menu" => Some(json!(self.resolve_convert_menu)),
            "pins" => Some(json!(self
                .pins
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>())),
            "sort" => Some(json!(tab.map(|t| t.sort.as_str()).unwrap_or("name"))),
            _ => None,
        }
    }

    fn to_folder_options(&self) -> options_ui::FolderOptionsValues {
        options_ui::FolderOptionsValues {
            open_to: self.open_to.clone(),
            open_new_window: self.open_new_window,
            double_click_up: self.double_click_up,
            restore_session: self.restore_session,
            show_hidden: self.show_hidden,
            show_ext: self.show_ext,
            folders_first: self.folders_first,
            folder_previews: self.folder_previews,
            confirm_trash: self.confirm_trash,
            nav_visible: self.nav_visible,
            hide_empty_drives: self.hide_empty_drives,
            index_search: self.index_search,
            search_contents: self.search_contents,
            search_hidden: self.search_hidden,
        }
    }

    fn apply_folder_options(&mut self, v: &options_ui::FolderOptionsValues, persist: bool) -> (bool, bool) {
        let hidden_changed = self.show_hidden != v.show_hidden;
        let drives_changed = self.hide_empty_drives != v.hide_empty_drives;
        self.open_to = v.open_to.clone();
        self.open_new_window = v.open_new_window;
        self.double_click_up = v.double_click_up;
        self.restore_session = v.restore_session;
        self.show_hidden = v.show_hidden;
        self.show_ext = v.show_ext;
        self.folders_first = v.folders_first;
        self.folder_previews = v.folder_previews;
        self.confirm_trash = v.confirm_trash;
        self.nav_visible = v.nav_visible;
        self.hide_empty_drives = v.hide_empty_drives;
        self.index_search = v.index_search;
        self.search_contents = v.search_contents;
        self.search_hidden = v.search_hidden;
        if persist {
            let map = v.to_config_map();
            let _ = config::merge_write(&config_path(), &map, &[], true);
        }
        (hidden_changed, drives_changed)
    }

    fn save_trash_limits(&self) {
        let mut m = Map::new();
        for (k, lim) in &self.trash_limits {
            m.insert(
                k.clone(),
                json!({
                    "max_mb": lim.max_mb,
                    "immediate": lim.immediate,
                }),
            );
        }
        self.save_key("trash_limits", Value::Object(m));
    }

    /// Apply a `SET` key/value mutation to `ExplorerConfig` and active tabs.
    /// Returns `Ok((reply_json_str, reload_tabs, refresh_drives, folder_set_changed))`.
    fn set_key_value(
        &mut self,
        k: &str,
        parsed: &Value,
        tabs: &mut [ExplorerTab],
        active_tab: usize,
        persist: bool,
    ) -> Result<(String, bool, bool, Option<String>), String> {
        match k {
            "show_hidden" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.show_hidden = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), true, false, None))
            }
            "show_ext" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.show_ext = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "hide_empty_drives" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.hide_empty_drives = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, true, None))
            }
            "folders_first" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.folders_first = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                for t in tabs.iter_mut() {
                    t.sort_preserving_selection(b);
                }
                Ok((b.to_string(), false, false, None))
            }
            "folder_previews" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.folder_previews = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "nav_visible" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.nav_visible = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "confirm_trash" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.confirm_trash = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "index_search" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.index_search = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "search_contents" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.search_contents = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "search_hidden" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.search_hidden = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "autoscroll" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.autoscroll = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "double_click_up" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.double_click_up = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "open_to" => {
                let s = parsed.as_str().ok_or_else(|| "expected string".to_string())?;
                let val = if s == "quick_access" { "quick_access" } else { "this_pc" };
                self.open_to = val.to_string();
                if persist {
                    self.save_key(k, json!(val));
                }
                Ok((format!("\"{val}\""), false, false, None))
            }
            "open_new_window" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.open_new_window = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "restore_session" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.restore_session = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "details_pane" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.details_pane = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "show_col_tags" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.show_col_tags = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "show_col_rating" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.show_col_rating = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "qat_props" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.qat_props = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "qat_new_folder" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.qat_new_folder = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "show_ribbon" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.show_ribbon = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "menu_tools" => {
                let b = parsed.as_bool().ok_or_else(|| "expected bool".to_string())?;
                self.menu_tools = b;
                if persist {
                    self.save_key(k, json!(b));
                }
                Ok((b.to_string(), false, false, None))
            }
            "view" => {
                let s = parsed.as_str().ok_or_else(|| "expected string".to_string())?;
                let vm = ViewMode::from_str(s);
                self.default_view = vm;
                if let Some(t) = tabs.get_mut(active_tab) {
                    if t.loc != Location::ThisPc {
                        t.view = vm;
                    }
                }
                if persist {
                    self.save_key(k, json!(vm.as_str()));
                }
                Ok((format!("\"{}\"", vm.as_str()), false, false, None))
            }
            "folder_icons" => {
                let s = parsed.as_str().ok_or_else(|| "expected string".to_string())?;
                self.folder_icons = s.to_string();
                if persist {
                    self.save_key(k, json!(s));
                }
                Ok((format!("\"{s}\""), false, false, Some(s.to_string())))
            }
            "resolve_convert_menu" => {
                let s = parsed.as_str().ok_or_else(|| "expected string".to_string())?;
                self.resolve_convert_menu = s.to_string();
                if persist {
                    self.save_key(k, json!(s));
                }
                Ok((format!("\"{s}\""), false, false, None))
            }
            "pins" => {
                let arr = parsed.as_array().ok_or_else(|| "expected array".to_string())?;
                self.pins = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| s.starts_with('/'))
                    .map(PathBuf::from)
                    .collect();
                if persist {
                    self.save_pins();
                }
                Ok((
                    json!(self.pins.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>())
                        .to_string(),
                    false,
                    false,
                    None,
                ))
            }
            "sort" => {
                let s = parsed.as_str().ok_or_else(|| "expected string".to_string())?;
                let sb = SortBy::from_str(s);
                if let Some(t) = tabs.get_mut(active_tab) {
                    t.sort = sb;
                    t.sort_preserving_selection(self.folders_first);
                }
                if persist {
                    self.save_key(k, json!(sb.as_str()));
                }
                Ok((format!("\"{}\"", sb.as_str()), false, false, None))
            }
            _ => Err(format!("unknown key {k}")),
        }
    }

    fn save_letters(&self, local: &[DriveInfo], net: &[DriveInfo]) {
        let mut m = Map::new();
        for (k, v) in &self.letters {
            m.insert(k.clone(), Value::String(v.clone()));
        }
        let mut nm = Map::new();
        for (k, v) in &self.drive_names {
            nm.insert(k.clone(), Value::String(v.clone()));
        }
        let mut ch = Map::new();
        ch.insert("letters".into(), Value::Object(m));
        ch.insert("drive_names".into(), Value::Object(nm));
        let cfg_p = config_path();
        let _ = config::merge_write(&cfg_p, &ch, &[], true);
        if let Some(dir) = cfg_p.parent() {
            fs_ops::save_drives_json(dir, &self.letters, &self.drive_names, local, net);
        }
    }

    fn save_mapped(&self, local: &[DriveInfo], net: &[DriveInfo]) {
        let cfg_p = config_path();
        let _ = netmap::save_mapped_config(&cfg_p, &self.mapped, &self.letters, &self.map_history);
        if let Some(dir) = cfg_p.parent() {
            fs_ops::save_drives_json(dir, &self.letters, &self.drive_names, local, net);
        }
    }
}

fn refresh_drives(cfg: &mut ExplorerConfig) -> (Vec<DriveInfo>, Vec<DriveInfo>) {
    let (mut l, mut n) = fs_ops::list_drives_with_mapped(
        &mut cfg.letters,
        &cfg.hosts,
        cfg.hide_empty_drives,
        &cfg.mapped,
    );
    fs_ops::apply_drive_names(&mut l, &mut n, &cfg.drive_names);
    (l, n)
}

fn spawn_new_window(target: &str) {
    let mut cmd = if let Some(bin) = fs_ops::find_thanksos_binary(&["thanksos-explorer"]) {
        Command::new(bin)
    } else if let Ok(exe) = env::current_exe() {
        let mut c = Command::new(exe);
        c.arg0("thanksos-explorer");
        c
    } else {
        Command::new("thanksos-explorer")
    };
    cmd.arg("--standalone");
    if !target.is_empty() {
        cmd.arg(target);
    }
    let _ = paths::spawn_reaped(
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );
}

fn parse_target_with_drives(
    arg: &str,
    select: bool,
    local: &[DriveInfo],
    net: &[DriveInfo],
) -> (Location, Option<PathBuf>) {
    let trimmed = arg.trim().trim_matches('"');
    let active_lang = i18n::active_locale();
    let trimmed_low = trimmed.to_lowercase();
    let eq_local = |key: MsgKey| trimmed_low == i18n::t(key).to_lowercase();
    let eq_tr = |en: &'static str| trimmed_low == i18n::tr(en).to_lowercase();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("my pc")
        || trimmed.eq_ignore_ascii_case("this pc")
        || trimmed.eq_ignore_ascii_case("computer")
        || trimmed.eq_ignore_ascii_case("pc")
        || eq_local(MsgKey::ThisComputer)
        || eq_tr("My PC")
        || eq_tr("This PC")
    {
        return (Location::ThisPc, None);
    }
    if trimmed.eq_ignore_ascii_case("fast access")
        || trimmed.eq_ignore_ascii_case("quick access")
        || eq_tr("Fast Access")
        || eq_tr("Quick access")
        || (active_lang != "en" && eq_local(MsgKey::Home))
    {
        return (Location::QuickAccess, None);
    }
    if trimmed.eq_ignore_ascii_case("recent")
        || trimmed.eq_ignore_ascii_case("recent files")
        || trimmed.starts_with("recent:")
        || eq_tr("Recent files")
        || (active_lang != "en" && eq_local(MsgKey::Recent))
    {
        return (Location::Recent, None);
    }
    if trimmed.eq_ignore_ascii_case("network")
        || trimmed.starts_with("network:")
        || eq_tr("Network")
        || (active_lang != "en" && eq_local(MsgKey::Network))
    {
        return (Location::Network, None);
    }
    if trimmed.starts_with("trash:")
        || trimmed.eq_ignore_ascii_case("recycle bin")
        || eq_local(MsgKey::Trash)
        || eq_tr("Recycle Bin")
    {
        return (Location::Trash, None);
    }
    let (want_select, raw) = if let Some(rest) = trimmed.strip_prefix("select:") {
        (true, rest)
    } else {
        (select, trimmed)
    };
    let bytes = raw.as_bytes();
    let path_str = if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let want_letter = (bytes[0] as char).to_ascii_uppercase().to_string();
        if let Some(mp) = local
            .iter()
            .chain(net.iter())
            .find(|d| d.letter.as_deref() == Some(want_letter.as_str()))
            .and_then(|d| d.mount_point.as_ref())
        {
            let rest = raw[2..].replace('\\', "/");
            let rest = rest.trim_start_matches('/');
            if rest.is_empty() {
                mp.display().to_string()
            } else {
                mp.join(rest).display().to_string()
            }
        } else {
            return (Location::ThisPc, None);
        }
    } else if let Some(rest) = raw.strip_prefix("file://") {
        fs_ops::percent_decode_path(rest)
    } else if let Some(rest) = raw.strip_prefix("~/") {
        paths::home_dir()
            .join(rest)
            .to_string_lossy()
            .into_owned()
    } else if raw == "~" {
        paths::home_dir().to_string_lossy().into_owned()
    } else {
        raw.to_string()
    };
    let p = PathBuf::from(&path_str);
    let abs = if p.is_absolute() {
        fs_ops::normalize_path(&p)
    } else {
        fs_ops::normalize_path(&env::current_dir().unwrap_or_else(|_| paths::home_dir()).join(p))
    };
    if abs.is_dir() && !want_select {
        (Location::Dir(abs), None)
    } else if let Some(found) = (!want_select).then(|| archive_target(&abs)).flatten() {
        found
    } else if abs.exists() {
        let par = abs.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        (Location::Dir(par), Some(abs))
    } else if let Some(par) = abs.parent() {
        if par.is_dir() {
            return (Location::Dir(par.to_path_buf()), None);
        }
        (Location::ThisPc, None)
    } else {
        (Location::ThisPc, None)
    }
}

/// `/home/x/bundle.zip/docs` opens the folder inside the archive; a file in there gets selected.
fn archive_target(abs: &Path) -> Option<(Location, Option<PathBuf>)> {
    let (archive_path, inner_dir) = archive_fs::resolve_address(abs)?;
    let is_file = match archive_fs::open_index_for_window(&archive_path) {
        Some(Ok(index)) => index.find(&inner_dir).is_some_and(|m| !m.is_dir),
        _ => false,
    };
    let (inner_dir, select) = if is_file {
        let entry = archive_path.join(&inner_dir);
        (archive_fs::split_member(&inner_dir).0.to_string(), Some(entry))
    } else {
        (inner_dir, None)
    };
    Some((Location::Archive { archive_path, inner_dir }, select))
}

fn mounted_drive_roots(local_drives: &[DriveInfo], net_drives: &[DriveInfo]) -> Vec<PathBuf> {
    local_drives
        .iter()
        .chain(net_drives.iter())
        .filter(|d| d.mounted)
        .filter_map(|d| d.mount_point.clone())
        .collect()
}

/// Pure helper: resolve cross-pane Copy (`Shift+F5`) / Move (`Shift+F6`) destination directory
/// when dual-pane split view is enabled.
pub fn dual_pane_transfer_target(
    active_pane: usize,
    primary: &ExplorerTab,
    secondary: Option<&ExplorerTab>,
) -> Option<PathBuf> {
    let sec = secondary?;
    let other = if active_pane == 0 { sec } else { primary };
    other.loc.as_dir().cloned()
}

fn tab_session_spec(loc: &Location) -> Option<String> {
    match loc {
        Location::ThisPc => Some("My PC".into()),
        Location::QuickAccess => Some("Fast Access".into()),
        Location::Recent => Some("recent:".into()),
        Location::Network | Location::NetworkHost(_) => Some("network:".into()),
        Location::Trash => Some("trash:".into()),
        Location::Dir(p) => Some(p.display().to_string()),
        // A temporary copy of an archive inside another one is gone next time.
        Location::Archive { archive_path, .. } if archive_fs::nested_origin(archive_path).is_some() => {
            tab_session_spec(&render::archive_parent(archive_path))
        }
        Location::Archive { .. } => Some(loc.address_text()),
        Location::Search { scope, .. } => scope
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| Some("My PC".into())),
    }
}

fn apply_tab_search(
    tab: &mut ExplorerTab,
    deep: bool,
    cfg: &ExplorerConfig,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) {
    let q = tab.filter.trim().to_string();
    let eff_hidden = cfg.show_hidden || cfg.search_hidden;
    if q.is_empty() {
        if let Some(prev) = tab.pre_search_loc.take() {
            tab.loc = prev.clone();
            if prev == Location::ThisPc {
                tab.view = ViewMode::ThisPc;
            }
        } else if let Location::Search { scope, .. } = tab.loc.clone() {
            tab.loc = scope.map(Location::Dir).unwrap_or(Location::ThisPc);
            if tab.loc == Location::ThisPc {
                tab.view = ViewMode::ThisPc;
            }
        }
        tab.deep_search_active = false;
        tab.scroll = 0;
        tab.selected.clear();
        tab.anchor = None;
        tab.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
        return;
    }
    match tab.loc.clone() {
        Location::ThisPc => {
            tab.pre_search_loc = Some(Location::ThisPc);
            tab.loc = Location::Search {
                scope: None,
                query: q.clone(),
            };
            if tab.view == ViewMode::ThisPc {
                tab.view = if cfg.default_view == ViewMode::ThisPc {
                    ViewMode::Details
                } else {
                    cfg.default_view
                };
            }
            let roots = mounted_drive_roots(local_drives, net_drives);
            let mut results = fs_ops::run_explorer_search_opts(
                &q,
                None,
                eff_hidden,
                cfg.index_search,
                cfg.search_contents,
                &roots,
            );
            fs_ops::sort_entries(&mut results, tab.sort, tab.sort_desc, cfg.folders_first);
            tab.entries = results;
            tab.filtered = (0..tab.entries.len()).collect();
            tab.deep_search_active = true;
            tab.scroll = 0;
            tab.selected.clear();
            tab.anchor = None;
        }
        Location::Search { scope, .. } => {
            tab.loc = Location::Search {
                scope: scope.clone(),
                query: q.clone(),
            };
            let roots = if scope.is_none() {
                mounted_drive_roots(local_drives, net_drives)
            } else {
                Vec::new()
            };
            let mut results = fs_ops::run_explorer_search_opts(
                &q,
                scope.as_deref(),
                eff_hidden,
                cfg.index_search,
                cfg.search_contents,
                &roots,
            );
            fs_ops::sort_entries(&mut results, tab.sort, tab.sort_desc, cfg.folders_first);
            tab.entries = results;
            tab.filtered = (0..tab.entries.len()).collect();
            tab.deep_search_active = true;
            tab.scroll = 0;
            tab.selected.clear();
            tab.anchor = None;
        }
        Location::Dir(dir) => {
            if deep {
                tab.pre_search_loc = Some(Location::Dir(dir.clone()));
                tab.loc = Location::Search {
                    scope: Some(dir.clone()),
                    query: q.clone(),
                };
                let mut results = fs_ops::run_explorer_search_opts(
                    &q,
                    Some(&dir),
                    eff_hidden,
                    cfg.index_search,
                    cfg.search_contents,
                    &[],
                );
                fs_ops::sort_entries(&mut results, tab.sort, tab.sort_desc, cfg.folders_first);
                tab.entries = results;
                tab.filtered = (0..tab.entries.len()).collect();
                tab.deep_search_active = true;
                tab.scroll = 0;
                tab.selected.clear();
                tab.anchor = None;
            } else {
                tab.apply_filter();
                tab.scroll = 0;
            }
        }
        Location::Archive { .. } => search_archive(tab, deep, cfg),
        _ => {
            tab.apply_filter();
            tab.scroll = 0;
        }
    }
}

/// Filter the open archive folder while typing; Enter looks through everything below it.
fn search_archive(tab: &mut ExplorerTab, deep: bool, cfg: &ExplorerConfig) {
    tab.deep_search_active |= deep;
    if tab.deep_search_active {
        tab.selected.clear();
        tab.anchor = None;
        tab.reload(cfg.show_hidden, cfg.folders_first);
    } else {
        tab.apply_filter();
    }
    tab.scroll = 0;
}

/// Non-blocking async search dispatcher: updates `tab.loc = Location::Search { .. }` immediately
/// and runs the recursive/indexed search on a background thread tagged with monotonic `search_gen`.
#[allow(clippy::too_many_arguments)]
fn dispatch_tab_search_async(
    tab: &mut ExplorerTab,
    tab_idx: usize,
    deep: bool,
    cfg: &ExplorerConfig,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
    search_gen: &mut u64,
    search_tx: &mpsc::Sender<(u64, usize, Location, Vec<DirEntryItem>)>,
    search_loading: &mut bool,
) {
    let q = tab.filter.trim().to_string();
    if q.is_empty() {
        *search_gen = search_gen.wrapping_add(1);
        *search_loading = false;
        if let Some(prev) = tab.pre_search_loc.take() {
            tab.loc = prev.clone();
            if prev == Location::ThisPc {
                tab.view = ViewMode::ThisPc;
            }
        } else if let Location::Search { scope, .. } = tab.loc.clone() {
            tab.loc = scope.map(Location::Dir).unwrap_or(Location::ThisPc);
            if tab.loc == Location::ThisPc {
                tab.view = ViewMode::ThisPc;
            }
        }
        tab.deep_search_active = false;
        tab.scroll = 0;
        tab.selected.clear();
        tab.anchor = None;
        tab.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
        return;
    }

    let spawn_scope: Option<Option<PathBuf>> = match tab.loc.clone() {
        Location::ThisPc => {
            tab.pre_search_loc = Some(Location::ThisPc);
            if tab.view == ViewMode::ThisPc {
                tab.view = if cfg.default_view == ViewMode::ThisPc {
                    ViewMode::Details
                } else {
                    cfg.default_view
                };
            }
            Some(None)
        }
        Location::Search { scope, .. } => Some(scope),
        Location::Dir(dir) if deep => {
            tab.pre_search_loc = Some(Location::Dir(dir.clone()));
            Some(Some(dir))
        }
        _ => None,
    };

    if let Some(scope) = spawn_scope {
        let next_loc = Location::Search {
            scope: scope.clone(),
            query: q.clone(),
        };
        tab.loc = next_loc.clone();
        tab.deep_search_active = true;
        tab.scroll = 0;
        tab.selected.clear();
        tab.anchor = None;
        *search_gen = search_gen.wrapping_add(1);
        let gen_id = *search_gen;
        *search_loading = true;
        let show_hidden = cfg.show_hidden || cfg.search_hidden;
        let use_index = cfg.index_search;
        let search_contents = cfg.search_contents;
        let sort = tab.sort;
        let sort_desc = tab.sort_desc;
        let folders_first = cfg.folders_first;
        let roots = if scope.is_none() {
            mounted_drive_roots(local_drives, net_drives)
        } else {
            Vec::new()
        };
        let tx = search_tx.clone();
        std::thread::spawn(move || {
            let mut results = fs_ops::run_explorer_search_opts(
                &q,
                scope.as_deref(),
                show_hidden,
                use_index,
                search_contents,
                &roots,
            );
            fs_ops::sort_entries(&mut results, sort, sort_desc, folders_first);
            let _ = tx.send((gen_id, tab_idx, next_loc, results));
        });
    } else if matches!(tab.loc, Location::Archive { .. }) {
        *search_loading = false;
        search_archive(tab, deep, cfg);
    } else {
        *search_loading = false;
        tab.apply_filter();
        tab.scroll = 0;
    }
}

/// Complete a partial path typed in the Address Bar via Tab autocomplete.
fn autocomplete_address_path(raw: &str) -> Option<String> {
    let expanded = if let Some(rest) = raw.strip_prefix("~/") {
        paths::home_dir().join(rest).to_string_lossy().into_owned()
    } else if raw == "~" {
        format!("{}/", paths::home_dir().display())
    } else {
        raw.to_string()
    };
    let p = Path::new(&expanded);
    let (dir, prefix) = if expanded.ends_with('/') {
        (p, "")
    } else {
        let par = p.parent().unwrap_or(Path::new("/"));
        let pref = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        (par, pref)
    };
    let rd = fs::read_dir(dir).ok()?;
    let pref_low = prefix.to_ascii_lowercase();
    let mut matches: Vec<(String, bool)> = Vec::new();
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if pref_low.is_empty() && name.starts_with('.') {
            continue;
        }
        if name.to_ascii_lowercase().starts_with(&pref_low) {
            let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
            matches.push((name, is_dir));
        }
    }
    if matches.is_empty() {
        return None;
    }
    matches.sort_by(|a, b| fs_ops::natural_cmp(&a.0, &b.0));
    if matches.len() == 1 {
        let mut full = dir.join(&matches[0].0).to_string_lossy().into_owned();
        if matches[0].1 && !full.ends_with('/') {
            full.push('/');
        }
        return Some(full);
    }
    // Longest common prefix among all matches
    let first: Vec<char> = matches[0].0.chars().collect();
    let mut lcp_len = first.len();
    for (m, _) in matches.iter().skip(1) {
        let cur: Vec<char> = m.chars().collect();
        let mut k = 0usize;
        while k < lcp_len && k < cur.len() && first[k].eq_ignore_ascii_case(&cur[k]) {
            k += 1;
        }
        lcp_len = k;
    }
    let best_name: String = if lcp_len > prefix.chars().count() {
        first[..lcp_len].iter().collect()
    } else {
        matches[0].0.clone()
    };
    let mut full = dir.join(&best_name).to_string_lossy().into_owned();
    if matches.len() == 1 && matches[0].1 && !full.ends_with('/') {
        full.push('/');
    }
    Some(full)
}

/// Keep `pos` (index into `tab.filtered`) visible inside the viewport by adjusting `tab.scroll`.
fn ensure_pos_visible(tab: &mut ExplorerTab, pos: usize, cols: i32, vis_rows: i32, max_scroll: i32) {
    let cols = cols.max(1);
    let vis_rows = vis_rows.max(1);
    let row = if tab.view == ViewMode::List {
        (pos as i32) % vis_rows
    } else {
        (pos as i32) / cols
    };
    if row < tab.scroll {
        tab.scroll = row.max(0);
    } else if row >= tab.scroll + vis_rows {
        tab.scroll = (row - vis_rows + 1).clamp(0, max_scroll.max(0));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickLookKeyAction {
    Consumed { redraw: bool },
    OpenCurrent,
    NotHandled,
}

fn selected_pos_and_entry(tab: &ExplorerTab) -> Option<(usize, &DirEntryItem)> {
    if let Some(anc) = tab.anchor {
        if tab.selected.contains(&anc) {
            if let Some(pos) = tab.filtered.iter().position(|&i| i == anc) {
                if let Some(ent) = tab.entries.get(anc) {
                    return Some((pos, ent));
                }
            }
        }
    }
    for (pos, &idx) in tab.filtered.iter().enumerate() {
        if tab.selected.contains(&idx) {
            if let Some(ent) = tab.entries.get(idx) {
                return Some((pos, ent));
            }
        }
    }
    None
}

pub(crate) fn open_quick_look_for_tab(
    tab: &ExplorerTab,
    icons: &mut ExplorerIcons,
    cache: &mut quicklook::QuickLookCache,
    win_w: i32,
    win_h: i32,
    scale: f32,
    fallback_first: bool,
) -> Option<quicklook::QuickLookState> {
    if tab.loc == Location::ThisPc {
        return None;
    }
    let (pos, ent) = match selected_pos_and_entry(tab) {
        Some(pair) => pair,
        None if fallback_first => {
            let &idx = tab.filtered.first()?;
            (0, tab.entries.get(idx)?)
        }
        None => return None,
    };
    let (max_w, max_h) = quicklook::preview_viewport_for_window(win_w, win_h, scale);
    Some(quicklook::QuickLookState::from_entry(
        ent,
        icons,
        cache,
        pos,
        tab.filtered.len(),
        max_w,
        max_h,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn step_quick_look_selection(
    ql: &mut quicklook::QuickLookState,
    tab: &mut ExplorerTab,
    icons: &mut ExplorerIcons,
    cache: &mut quicklook::QuickLookCache,
    delta: isize,
    cols: i32,
    vis_rows: i32,
    max_scroll: i32,
    win_w: i32,
    win_h: i32,
    scale: f32,
) -> bool {
    let len = tab.filtered.len();
    if len == 0 {
        return false;
    }
    let cur_pos = tab
        .filtered
        .iter()
        .position(|&i| tab.entries.get(i).is_some_and(|e| e.path == ql.path))
        .or_else(|| selected_pos_and_entry(tab).map(|(p, _)| p))
        .unwrap_or(0);
    let next_pos = if delta < 0 {
        cur_pos.saturating_sub(1)
    } else {
        (cur_pos + 1).min(len - 1)
    };
    let idx = tab.filtered[next_pos];
    tab.selected.clear();
    tab.selected.insert(idx);
    tab.anchor = Some(idx);
    ensure_pos_visible(tab, next_pos, cols, vis_rows, max_scroll);
    if let Some(ent) = tab.entries.get(idx) {
        let (max_w, max_h) = quicklook::preview_viewport_for_window(win_w, win_h, scale);
        *ql = quicklook::QuickLookState::from_entry(ent, icons, cache, next_pos, len, max_w, max_h);
        return true;
    }
    false
}

/// Handle `Space`, `Esc`, `Up`/`Down`/`Left`/`Right`, `PageUp`/`PageDown`, `Home`/`End`, and
/// `Enter` for the instant floating Quick-Look overlay.
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_quick_look_key(
    ql: &mut Option<quicklook::QuickLookState>,
    ks: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
    tab: &mut ExplorerTab,
    icons: &mut ExplorerIcons,
    cache: &mut quicklook::QuickLookCache,
    cols: i32,
    vis_rows: i32,
    max_scroll: i32,
    ql_max_scroll: usize,
    ql_page_rows: usize,
    win_w: i32,
    win_h: i32,
    scale: f32,
) -> QuickLookKeyAction {
    if let Some(ref mut cur) = *ql {
        if ks == 0x20 || ks == XK_ESCAPE {
            *ql = None;
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_RETURN || ks == XK_KP_ENTER {
            *ql = None;
            return QuickLookKeyAction::OpenCurrent;
        }
        if ks == XK_UP || ks == XK_LEFT {
            step_quick_look_selection(cur, tab, icons, cache, -1, cols, vis_rows, max_scroll, win_w, win_h, scale);
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_DOWN || ks == XK_RIGHT {
            step_quick_look_selection(cur, tab, icons, cache, 1, cols, vis_rows, max_scroll, win_w, win_h, scale);
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_PRIOR {
            cur.scroll = cur.scroll.saturating_sub(ql_page_rows.max(4));
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_NEXT {
            cur.scroll = (cur.scroll + ql_page_rows.max(4)).min(ql_max_scroll);
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_HOME {
            cur.scroll = 0;
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        if ks == XK_END {
            cur.scroll = ql_max_scroll;
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        return QuickLookKeyAction::Consumed { redraw: false };
    }

    if ks == 0x20 && !ctrl && !alt && !shift {
        if let Some(opened) = open_quick_look_for_tab(tab, icons, cache, win_w, win_h, scale, false) {
            *ql = Some(opened);
            return QuickLookKeyAction::Consumed { redraw: true };
        }
        return QuickLookKeyAction::Consumed { redraw: false };
    }
    QuickLookKeyAction::NotHandled
}

/// Apply saved per-folder View & Sort preference (if any) when navigating into `Location::Dir`.
fn apply_saved_folder_pref(tab: &mut ExplorerTab, folders_first: bool) {
    let Some(dir) = tab.loc.as_dir().cloned() else {
        return;
    };
    let Some(cfg_dir) = config_path().parent().map(Path::to_path_buf) else {
        return;
    };
    if let Some(pref) = fs_ops::load_folder_pref(&cfg_dir, &dir) {
        let sort_changed = tab.sort != pref.sort || tab.sort_desc != pref.sort_desc;
        tab.view = pref.view;
        tab.sort = pref.sort;
        tab.sort_desc = pref.sort_desc;
        if sort_changed {
            tab.sort_preserving_selection(folders_first);
        }
    }
}

/// Persist current tab's View & Sort preference for `Location::Dir` into `folders.json`.
fn persist_tab_folder_pref(tab: &ExplorerTab) {
    let Some(dir) = tab.loc.as_dir() else {
        return;
    };
    let cfg_p = config_path();
    let Some(cfg_dir) = cfg_p.parent() else {
        return;
    };
    fs_ops::save_folder_pref(
        cfg_dir,
        dir,
        FolderPref {
            view: tab.view,
            sort: tab.sort,
            sort_desc: tab.sort_desc,
        },
    );
}

/// Format a local timestamp `YYYYMMDD_HHMMSS` for pasted clipboard files.
fn clipboard_filename_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }
    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

fn clipboard_has_pasteable(
    clip_files: &[PathBuf],
    clipboard: &ClipboardManager,
    conn: &RustConnection,
    win: Window,
) -> bool {
    !clip_files.is_empty() || clipboard.has_pasteable_files_or_media(conn, win)
}

fn read_paste_files(
    clip_files: &[PathBuf],
    clip_is_cut: bool,
    clipboard: &ClipboardManager,
    conn: &RustConnection,
    win: Window,
) -> Option<(Vec<PathBuf>, bool)> {
    if !clip_files.is_empty() && clipboard.owns_clipboard() {
        return Some((clip_files.to_vec(), clip_is_cut));
    }
    if let Some(res) = clipboard.read_file_uris(conn, win, Duration::from_millis(400)) {
        return Some(res);
    }
    if !clip_files.is_empty() {
        return Some((clip_files.to_vec(), clip_is_cut));
    }
    None
}

/// Wait up to 80 ms for fast local file jobs (or 0 ms when SMB / >16 MiB transfer requires
/// immediate feedback), then display the polished Copy Progress Dialog if the job is still running.
#[allow(clippy::too_many_arguments)]
fn wait_and_show_copy_dialog_if_active(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    kind: JobKind,
    job: &Arc<FileJobHandle>,
    sources: &[PathBuf],
    dest: &Path,
    repaint_host: &mut dyn FnMut(),
) {
    let allow_immediate = match kind {
        JobKind::Delete | JobKind::Trash | JobKind::EmptyTrash => false,
        JobKind::Move => {
            fs_ops::is_network_path(dest)
                || sources.iter().any(|s| fs_ops::is_network_path(s))
                || {
                    let dst_dev = fs::symlink_metadata(dest).ok().map(|m| m.dev());
                    sources.iter().any(|s| {
                        fs::symlink_metadata(s)
                            .ok()
                            .is_some_and(|m| Some(m.dev()) != dst_dev)
                    }) && fs_ops::should_show_progress_immediately(sources, dest)
                }
        }
        _ => fs_ops::should_show_progress_immediately(sources, dest),
    };
    if !allow_immediate {
        let t0 = Instant::now();
        while job.active.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_millis(80) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if job.active.load(Ordering::SeqCst) {
        dialogs_ui::show_copy_progress_dialog(
            conn,
            screen_num,
            win,
            text,
            pal,
            scale,
            job,
            repaint_host,
        );
    }
}

/// Unified interactive Copy / Move pipeline used by EVERY Explorer transfer path
/// (Paste, Drag & Drop, Dual-Pane, Copy-to / Move-to, Drive Paste, Sidebar Paste):
/// resolves destination conflicts, starts the threaded job, and shows the polished
/// Copy Progress Dialog immediately for SMB/>16 MiB or after 80 ms grace.
#[allow(clippy::too_many_arguments)]
fn start_copy_move_with_ui(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    active_jobs: &mut Vec<Arc<FileJobHandle>>,
    repaint_host: &mut dyn FnMut(),
) -> bool {
    let Some(conflicts) = resolve_copy_move_conflicts(
        conn,
        screen_num,
        win,
        text,
        pal,
        scale,
        kind,
        &sources,
        &dest,
        repaint_host,
    ) else {
        return false;
    };
    let j = fs_ops::start_file_job_with_conflicts(kind, sources.clone(), dest.clone(), conflicts);
    wait_and_show_copy_dialog_if_active(
        conn,
        screen_num,
        win,
        text,
        pal,
        scale,
        kind,
        &j,
        &sources,
        &dest,
        repaint_host,
    );
    active_jobs.push(j);
    true
}

/// Resolve destination conflicts interactively before launching a Copy/Move job.
/// Returns `None` if the user clicked Cancel.
#[allow(clippy::too_many_arguments)]
fn resolve_copy_move_conflicts(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    _kind: JobKind,
    sources: &[PathBuf],
    dest: &Path,
    repaint_host: &mut dyn FnMut(),
) -> Option<HashMap<PathBuf, ConflictAction>> {
    let mut map: HashMap<PathBuf, ConflictAction> = HashMap::new();
    let norm_dest = fs_ops::normalize_path(dest);
    let mut conflicting: Vec<(PathBuf, PathBuf)> = Vec::new();
    for src in sources {
        let same_dir = src.parent().map(fs_ops::normalize_path).as_deref() == Some(norm_dest.as_path());
        if same_dir {
            // Same-dir Copy duplicates to `(2)`; same-dir Move is a no-op -> never prompt!
            continue;
        }
        let nm = src.file_name().and_then(|s| s.to_str()).unwrap_or("item");
        let dst = dest.join(nm);
        if dst.symlink_metadata().is_ok() {
            conflicting.push((src.clone(), dst));
        }
    }
    let total = conflicting.len();
    let mut global_choice: Option<ConflictAction> = None;
    for (idx, (src, dst)) in conflicting.into_iter().enumerate() {
        if let Some(act) = global_choice {
            map.insert(src, act);
            continue;
        }
        let remaining = total - idx;
        let (act, apply_all) = dialogs_ui::show_conflict_dialog(
            conn,
            screen_num,
            win,
            text,
            pal,
            scale,
            &src,
            &dst,
            remaining,
            repaint_host,
        )?;
        map.insert(src, act);
        if apply_all {
            global_choice = Some(act);
        }
    }
    Some(map)
}

fn set_motif_borderless(conn: &RustConnection, win: Window) {
    if let Ok(cookie) = conn.intern_atom(false, b"_MOTIF_WM_HINTS") {
        if let Ok(reply) = cookie.reply() {
            let hints: [u32; 5] = [2, 0, 0, 0, 0]; // MWM_HINTS_DECORATIONS = 2, decorations = 0
            let _ = conn.change_property32(PropMode::REPLACE, win, reply.atom, reply.atom, &hints);
        }
    }
}

fn send_wm_moveresize(conn: &RustConnection, root: Window, win: Window, rx: i32, ry: i32, direction: u32) {
    if let Ok(cookie) = conn.intern_atom(false, b"_NET_WM_MOVERESIZE") {
        if let Ok(reply) = cookie.reply() {
            let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let ev = ClientMessageEvent::new(
                32,
                win,
                reply.atom,
                [rx as u32, ry as u32, direction, 1, 1],
            );
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ev,
            );
            let _ = conn.flush();
        }
    }
}

/// `_NET_WM_MOVERESIZE` direction for a press at `(mx, my)` in a frameless (client-side decorated)
/// window of `w` x `h` px, or `None` when the point is not on its resize border.
///
/// Left, right and bottom take an outer `grip` px strip; the top only a thinner two-thirds strip
/// so the tabs and caption buttons right below it keep their clicks. Corners reach `2 * grip` along
/// each edge, so they are easy to hit. Directions are EWMH: 0 TL, 1 T, 2 TR, 3 R, 4 BR, 5 B, 6 BL, 7 L.
fn frameless_resize_dir(mx: i32, my: i32, w: i32, h: i32, grip: i32) -> Option<u32> {
    if grip <= 0 || mx < 0 || my < 0 || mx >= w || my >= h {
        return None;
    }
    let top_grip = (grip * 2 / 3).max(1);
    let reach = grip * 2;
    let (mut left, mut right) = (mx < grip, mx >= w - grip);
    let (mut top, mut bottom) = (my < top_grip, my >= h - grip);
    if left || right {
        top |= !bottom && my < reach;
        bottom |= !top && my >= h - reach;
    }
    if top || bottom {
        left |= !right && mx < reach;
        right |= !left && mx >= w - reach;
    }
    match (top, bottom, left, right) {
        (true, _, true, _) => Some(0),
        (true, _, _, true) => Some(2),
        (true, ..) => Some(1),
        (_, true, true, _) => Some(6),
        (_, true, _, true) => Some(4),
        (_, true, ..) => Some(5),
        (_, _, true, _) => Some(7),
        (_, _, _, true) => Some(3),
        _ => None,
    }
}

/// Resize cursor for an EWMH `_NET_WM_MOVERESIZE` edge direction.
fn resize_cursor_for_dir(dir: u32) -> CursorKind {
    match dir {
        0 | 4 => CursorKind::ResizeNWSE,
        2 | 6 => CursorKind::ResizeNESW,
        1 | 5 => CursorKind::ResizeNS,
        _ => CursorKind::ResizeEW,
    }
}

/// The resize border under the pointer of the main window, when it has one: frameless mode only,
/// never while maximized (a maximized window has no free edges).
fn frame_edge_dir(native_frame: bool, maximized: bool, mx: i32, my: i32, w: u32, h: u32, scale: f32) -> Option<u32> {
    if native_frame || maximized {
        return None;
    }
    frameless_resize_dir(mx, my, w as i32, h as i32, render::sp(6, scale))
}

#[derive(Debug, Clone, Copy)]
struct WmStateAtoms {
    net_wm_state: u32,
    max_horz: u32,
    max_vert: u32,
}

impl WmStateAtoms {
    fn intern(conn: &RustConnection) -> Option<Self> {
        let s = conn.intern_atom(false, b"_NET_WM_STATE").ok()?;
        let h = conn.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_HORZ").ok()?;
        let v = conn.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_VERT").ok()?;
        Some(Self {
            net_wm_state: s.reply().ok()?.atom,
            max_horz: h.reply().ok()?.atom,
            max_vert: v.reply().ok()?.atom,
        })
    }

    fn query_maximized(&self, conn: &RustConnection, win: Window) -> bool {
        let Ok(Ok(rep)) = conn
            .get_property(false, win, self.net_wm_state, AtomEnum::ATOM, 0, 32)
            .map(|c| c.reply())
        else {
            return false;
        };
        let Some(vals) = rep.value32() else {
            return false;
        };
        let mut h = false;
        let mut v = false;
        for a in vals {
            if a == self.max_horz {
                h = true;
            } else if a == self.max_vert {
                v = true;
            }
        }
        h && v
    }

    fn toggle_maximize(&self, conn: &RustConnection, root: Window, win: Window) {
        let ev = ClientMessageEvent::new(
            32,
            win,
            self.net_wm_state,
            [2, self.max_horz, self.max_vert, 1, 0],
        );
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = conn.flush();
    }
}

fn toggle_wm_maximize(
    conn: &RustConnection,
    root: Window,
    win: Window,
    wm_atoms: Option<&WmStateAtoms>,
) {
    if let Some(atoms) = wm_atoms {
        atoms.toggle_maximize(conn, root, win);
    } else if let Some(atoms) = WmStateAtoms::intern(conn) {
        atoms.toggle_maximize(conn, root, win);
    }
}

fn iconify_window(conn: &RustConnection, root: Window, win: Window) {
    if let Ok(c) = conn.intern_atom(false, b"WM_CHANGE_STATE") {
        if let Ok(r) = c.reply() {
            let ev = ClientMessageEvent::new(32, win, r.atom, [3, 0, 0, 0, 0]); // IconicState = 3
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ev,
            );
            let _ = conn.flush();
        }
    }
}

fn open_terminal_in(dir: &Path) {
    for bin in ["thanksos-terminal", "xfce4-terminal", "x-terminal-emulator", "kitty", "alacritty"] {
        if Command::new(bin)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn_reaped()
            .is_ok()
        {
            return;
        }
    }
}

fn open_file_default(path: &Path) {
    thanksos_common_rs::x11::notify_app_starting(6_000);
    let safe_p = fs_ops::safe_path_cli_arg(path);
    let _ = paths::spawn_reaped(
        Command::new("xdg-open")
            .arg(&safe_p)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );
}

/// Smart file opener for Explorer:
/// - Intercepts `.AppImage` (even without `+x`) BEFORE `xdg-open`: runs directly if already `+x`
///   inside a trusted folder, or shows a native "Run once" prompt setting `mode | 0o111`.
/// - Intercepts `.exe` / `.msi` BEFORE `xdg-open`: shows the native executable helper dialog
///   offering "Open with..." or "Cancel".
/// - Preserves untrusted `.desktop` launcher confirmation and standard `xdg-open` for other files.
/// - Guards `.AppImage` / `.exe` / `.msi` spawns & dialogs in automation/test sessions.
#[allow(clippy::too_many_arguments)]
fn open_explorer_file(
    path: &Path,
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    icons: &mut ExplorerIcons,
    pal: &ExplorerPalette,
    scale: f32,
    status_notice: &mut Option<(String, Instant)>,
    repaint_host: &mut dyn FnMut(),
) {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    match fs_ops::classify_file_open(path) {
        fs_ops::FileOpenKind::AppImage => {
            if fs_ops::is_automated_session() || paths::in_automation() {
                return;
            }
            match fs_ops::plan_appimage_open(path, fs_ops::is_executable(path)) {
                fs_ops::AppImageOpenPlan::RunDirectly(p) => {
                    fs_ops::record_recent_file(&p);
                    if !fs_ops::launch_executable_direct(&p) {
                        *status_notice = Some((format!("Could not launch {name}"), Instant::now()));
                    }
                }
                fs_ops::AppImageOpenPlan::PromptRunOnce(p) => {
                    let locale = i18n::current_locale();
                    let is_en = locale == "en";
                    let clean_name = render::sanitize_display_filename(&name);
                    let heading = if is_en {
                        format!("Run {clean_name}?")
                    } else {
                        format!("{} {clean_name}?", i18n::tr("Run"))
                    };
                    let already_exec = fs_ops::is_executable(&p);
                    let body = if already_exec {
                        match locale {
                            "uk" => "Цей AppImage знаходиться в недовіреному або знімному місці. Запускайте AppImage лише з надійних джерел.",
                            _ => i18n::tr("This AppImage is in an untrusted or removable location. Only run AppImages from sources you trust."),
                        }
                    } else {
                        i18n::tr("This AppImage is not marked executable yet. Only run AppImages from sources you trust.")
                    };
                    let ok = dialogs::show_confirm_dialog(
                        conn,
                        screen_num,
                        win,
                        text,
                        scale,
                        pal.light,
                        &ConfirmOpts {
                            title: i18n::tr("Run AppImage"),
                            heading: &heading,
                            body,
                            confirm_label: i18n::tr("Run once"),
                            cancel_label: i18n::tr("Cancel"),
                            danger: already_exec,
                        },
                        repaint_host,
                    );
                    if ok && fs_ops::allow_appimage(&p).is_ok() {
                        fs_ops::record_recent_file(&p);
                        let _ = fs_ops::launch_executable_direct(&p);
                    }
                }
            }
        }
        fs_ops::FileOpenKind::ExecutableInstaller => {
            if fs_ops::is_automated_session() || paths::in_automation() {
                return;
            }
            let ext = fs_ops::ext_of(&name);
            match dialogs_ui::show_exe_installer_dialog(
                conn,
                screen_num,
                win,
                text,
                pal,
                scale,
                &name,
                &ext,
                repaint_host,
            ) {
                dialogs_ui::ExeInstallerChoice::OpenWith => {
                    if let Some(chosen) = openwith::show_choose_app_dialog(
                        conn,
                        screen_num,
                        win,
                        text,
                        icons,
                        pal,
                        scale,
                        path,
                        openwith::ChooseAppMode::Open,
                        repaint_host,
                    ) {
                        let res = if let Some(ref custom) = chosen.custom_cmd {
                            if fs_ops::launch_command_with_path(custom, path) {
                                Ok(())
                            } else {
                                Err(format!("Could not start {custom}"))
                            }
                        } else {
                            openwith::launch_desktop_app(&chosen.app, std::slice::from_ref(&path.to_path_buf()))
                        };
                        match res {
                            Ok(()) => {
                                fs_ops::record_recent_file(path);
                                if chosen.set_as_default {
                                    *status_notice = Some((
                                        format!("Opened with {} (set as default)", chosen.app.name),
                                        Instant::now(),
                                    ));
                                }
                            }
                            Err(e) => *status_notice = Some((e, Instant::now())),
                        }
                    }
                }
                dialogs_ui::ExeInstallerChoice::Cancel => {}
            }
        }
        fs_ops::FileOpenKind::Normal => {
            if fs_ops::is_untrusted_desktop_file(path) {
                let locale = i18n::current_locale();
                let is_en = locale == "en";
                let clean_name = render::sanitize_display_filename(&name);
                let heading = if is_en {
                    format!("Launch '{clean_name}'?")
                } else {
                    format!("{} '{clean_name}'?", i18n::tr("Run"))
                };
                let (is_link, target) = fs_ops::extract_desktop_target_preview(path);
                let body = fs_ops::format_untrusted_desktop_body(&target, is_link, locale);
                let ok = dialogs::show_confirm_dialog(
                    conn,
                    screen_num,
                    win,
                    text,
                    scale,
                    pal.light,
                    &ConfirmOpts {
                        title: if is_en { "Untrusted Application Launcher" } else { i18n::tr("Warning") },
                        heading: &heading,
                        body: &body,
                        confirm_label: if is_en { "Launch Anyway" } else { i18n::tr("Run") },
                        cancel_label: i18n::tr("Cancel"),
                        danger: true,
                    },
                    repaint_host,
                );
                if ok {
                    let _ = fs_ops::allow_appimage(path);
                    fs_ops::record_recent_file(path);
                    open_file_default(path);
                }
            } else {
                fs_ops::record_recent_file(path);
                open_file_default(path);
            }
        }
    }
}

fn validate_png_output_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("missing output path".into());
    }
    let has_png = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !has_png {
        return Err("screenshot path must end with .png".into());
    }
    if let Ok(sm) = fs::symlink_metadata(path) {
        if sm.file_type().is_symlink() {
            return Err("refusing to write screenshot to symlink".into());
        }
        if sm.file_type().is_dir() {
            return Err("refusing to write screenshot over directory".into());
        }
    }
    Ok(())
}

/// Gate IPC screenshot commands (`SHOT`, `MENU_SHOT`, `PROPS_SHOT`) to test mode only,
/// require an explicit `.png` path (no `/tmp/...` fallbacks), and refuse symlinks.
fn validate_ipc_shot_path(cmd: &str, raw_path: &str, in_test: bool) -> Result<PathBuf, String> {
    if !in_test {
        return Err(format!("{cmd} disabled outside test mode"));
    }
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(format!("{cmd} requires an explicit .png output path"));
    }
    let p = PathBuf::from(trimmed);
    validate_png_output_path(&p)?;
    Ok(p)
}

fn save_surface_png(surf: &ShmSurface, path: &Path) -> Result<(), String> {
    validate_png_output_path(path)?;
    let w = surf.width();
    let h = surf.height();
    if w == 0 || h == 0 {
        return Err("empty surface".into());
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
            p
        }
        _ => Path::new("."),
    };
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let mut tmp_path = None;
    let mut file_opt = None;
    for _ in 0..32 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = parent.join(format!(".thanksos-shot-{}-{seq}.png.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&cand)
        {
            Ok(f) => {
                tmp_path = Some(cand);
                file_opt = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("create temp png {}: {e}", cand.display())),
        }
    }
    let (Some(tmp_p), Some(file)) = (tmp_path, file_opt) else {
        return Err("could not allocate unique temp screenshot file".into());
    };
    let write_res = (|| -> Result<(), String> {
        let mut bw = BufWriter::new(file);
        let mut enc = png::Encoder::new(&mut bw, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
        let src = surf.pixels();
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        for (s, d) in src.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
        writer.write_image_data(&rgba).map_err(|e| format!("png data: {e}"))?;
        drop(writer);
        bw.flush().map_err(|e| format!("png flush: {e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_p);
        return Err(e);
    }
    if let Err(e) = validate_png_output_path(path) {
        let _ = fs::remove_file(&tmp_p);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_p, path) {
        let _ = fs::remove_file(&tmp_p);
        return Err(format!("rename png {}: {e}", path.display()));
    }
    Ok(())
}

#[inline]
fn repaint_front_buffer(surf: &ShmSurface, conn: &RustConnection, win: Window, gc: u32, depth: u8) {
    let _ = surf.present_rect(conn, win, gc, depth, 0, 0, surf.width() as i32, surf.height() as i32);
    let _ = conn.flush();
}

#[cfg(test)]
pub(crate) static TEST_I18N_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) struct TestLocaleGuard {
    prev_locale: String,
    prev_env: Option<std::ffi::OsString>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl Drop for TestLocaleGuard {
    fn drop(&mut self) {
        match &self.prev_env {
            Some(v) => env::set_var("THANKSOS_LOCALE_FILE", v),
            None => env::remove_var("THANKSOS_LOCALE_FILE"),
        }
        let _ = i18n::set_active_locale(&self.prev_locale);
    }
}

#[cfg(test)]
pub(crate) fn test_locale_guard(code: &str) -> TestLocaleGuard {
    let lock = TEST_I18N_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev_locale = i18n::active_locale();
    let prev_env = env::var_os("THANKSOS_LOCALE_FILE");
    i18n::set_active_locale(code).expect("valid test locale");
    TestLocaleGuard {
        prev_locale,
        prev_env,
        _lock: lock,
    }
}

// ---------------------------------------------------------------------------
// Properties & Up-Navigation Resolvers (100% deterministic & unit-testable)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPropsTarget {
    SystemProps,
    Drive(Box<DriveInfo>),
    Paths(Vec<PathBuf>),
    ArchiveSelected,
    None,
}

/// Resolve whether `Properties` opens Drive Properties, File/Folder Properties,
/// System Properties, or Archive Entry Properties.
///
/// Rules (1:1 with Python `explorer.py`):
/// - Drive Properties ONLY opens for an exact drive mount root (`drive_at`, NEVER `drive_for`)
///   or a selected drive tile on This PC.
/// - Any subfolder or file inside a drive (e.g. `/mnt/DataDrive/Screenshots`) ALWAYS opens
///   Folder/File Properties (`ResolvedPropsTarget::Paths`), NEVER Drive Properties!
pub fn resolve_properties_target(
    loc: &Location,
    selected_paths: &[PathBuf],
    explicit_ctx_paths: Option<&[PathBuf]>,
    selected_drive_key: Option<&str>,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) -> ResolvedPropsTarget {
    if matches!(loc, Location::Archive { .. }) {
        if !selected_paths.is_empty() {
            return ResolvedPropsTarget::ArchiveSelected;
        }
        if let Location::Archive { archive_path, .. } = loc {
            return ResolvedPropsTarget::Paths(vec![archive_path.clone()]);
        }
    }

    // Explicit right-clicked item(s) take absolute priority and NEVER fall back to current dir/drive!
    if let Some(ctx_ps) = explicit_ctx_paths {
        if !ctx_ps.is_empty() {
            if ctx_ps.len() == 1 {
                if let Some(drv) = fs_ops::drive_at(&ctx_ps[0], local_drives, net_drives) {
                    return ResolvedPropsTarget::Drive(Box::new(drv.clone()));
                }
            }
            return ResolvedPropsTarget::Paths(ctx_ps.to_vec());
        }
    }

    if *loc == Location::ThisPc {
        if let Some(dkey) = selected_drive_key {
            if let Some(drv) = local_drives
                .iter()
                .chain(net_drives.iter())
                .find(|d| d.key == dkey)
            {
                return ResolvedPropsTarget::Drive(Box::new(drv.clone()));
            }
        }
        return ResolvedPropsTarget::SystemProps;
    }

    if !selected_paths.is_empty() {
        if selected_paths.len() == 1 {
            if let Some(drv) = fs_ops::drive_at(&selected_paths[0], local_drives, net_drives) {
                return ResolvedPropsTarget::Drive(Box::new(drv.clone()));
            }
        }
        return ResolvedPropsTarget::Paths(selected_paths.to_vec());
    }

    // Empty-space background Properties in a directory: Drive Properties ONLY if literally at a drive root
    if let Location::Dir(d) = loc {
        if let Some(drv) = fs_ops::drive_at(d, local_drives, net_drives) {
            return ResolvedPropsTarget::Drive(Box::new(drv.clone()));
        }
        return ResolvedPropsTarget::Paths(vec![d.clone()]);
    }

    ResolvedPropsTarget::None
}

/// Resolve `Up` / `Alt+Up` navigation across directories and nested archive folders.
/// Returns `(next_location, path_to_select_after_ascending)`.
pub fn resolve_up_for_location(
    loc: &Location,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) -> (Option<Location>, Option<PathBuf>) {
    match loc {
        Location::ThisPc => (None, None),
        Location::Dir(p) => match fs_ops::resolve_up_target(p, local_drives, net_drives) {
            Some(par) => (Some(Location::Dir(par)), Some(p.clone())),
            None => (Some(Location::ThisPc), None),
        },
        Location::Archive { archive_path, inner_dir } => {
            let norm = archive_fs::normalize_inner_dir(inner_dir);
            if norm.is_empty() {
                let entry = match archive_fs::nested_origin(archive_path) {
                    Some((outer, member)) => outer.join(member),
                    None => archive_path.clone(),
                };
                (Some(render::archive_parent(archive_path)), Some(entry))
            } else {
                let parent_inner = match norm.rsplit_once('/') {
                    Some((lhs, _)) => lhs.to_string(),
                    None => String::new(),
                };
                (
                    Some(Location::Archive {
                        archive_path: archive_path.clone(),
                        inner_dir: parent_inner,
                    }),
                    Some(archive_path.join(&norm)),
                )
            }
        }
        Location::Search { scope, .. } => (
            Some(scope.clone().map(Location::Dir).unwrap_or(Location::ThisPc)),
            None,
        ),
        _ => (Some(Location::ThisPc), None),
    }
}

// ---------------------------------------------------------------------------
// Inside an archive
// ---------------------------------------------------------------------------

const ARCHIVE_READ_ONLY: &str = "Not available inside an archive: extract the items first";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveAction {
    /// Works in an archive as it does in a folder.
    AsIs,
    Instead(&'static str),
    /// Would change the archive, or needs a real file.
    ReadOnly,
}

fn archive_action(id: &str) -> ArchiveAction {
    match id {
        "copy" => ArchiveAction::Instead("arc_copy"),
        "copy_to_choose" => ArchiveAction::Instead("arc_extract_sel"),
        "extract_all" | "extract_here" | "extract_folder" | "extract_to" => ArchiveAction::Instead("arc_extract_all"),
        "dual_copy" => ArchiveAction::Instead("arc_dual_copy"),
        "paste" => ArchiveAction::Instead("arc_paste"),
        "paste_into" => ArchiveAction::Instead("arc_paste_into"),
        "trash" | "perm_delete" => ArchiveAction::Instead("arc_delete"),
        "new_folder" => ArchiveAction::Instead("arc_new_folder"),
        "cut" | "paste_shortcut"
        | "new_text" | "duplicate" | "dual_move" | "move_to_choose" | "zip_sel" | "targz_sel" | "7z_sel"
        | "tzst_sel" | "compress_dlg" | "open_with_archive"
        | "create_shortcut" | "shortcut_desktop" | "create_link_in" | "resolve_convert" | "convert_image"
        | "set_wallpaper" | "edit_file" | "open_with_choose" | "open_terminal_sel" | "run_in_terminal"
        | "make_executable" | "allow_run" | "pin_current" | "pin_selected" | "share_folder" | "checksums"
        | "map_current_as_drive" | "map_selected_as_drive"
        | "send_to_start" | "play_media_playlist" | "iso_mount" | "iso_write_usb"
        | "quick_look" => ArchiveAction::ReadOnly,
        _ => ArchiveAction::AsIs,
    }
}

/// Folder a `Map as drive...` on the selection maps: the one selected folder or share
/// (never an archive member, which has no real path).
fn map_as_drive_selected_path(tab: &ExplorerTab) -> Option<PathBuf> {
    let sel = tab.selected_entries();
    match sel.as_slice() {
        [e] if e.is_dir && e.archive_member.is_none() => Some(e.path.clone()),
        _ => None,
    }
}

/// Programs are not started from a preview copy; the user extracts them knowingly.
fn archive_open_refusal(name: &str) -> Option<String> {
    matches!(fs_ops::ext_of(name).as_str(), "desktop" | "appimage")
        .then(|| format!("Extract '{name}' first to run it"))
}

/// Members behind the selected rows.
fn selected_members(tab: &ExplorerTab) -> Vec<String> {
    tab.selected_entries().into_iter().filter_map(|e| e.archive_member.clone()).collect()
}

/// The folder inside an archive that a drop at `hit_id` (or on empty space of a pane) lands in.
fn archive_drop_target(
    hit_id: Option<&str>,
    in_content: bool,
    in_pane2: bool,
    tabs: &[ExplorerTab],
    active_tab: usize,
    secondary: Option<&ExplorerTab>,
) -> Option<(PathBuf, String)> {
    let folder_row = |t: &ExplorerTab, i: &str| -> Option<(PathBuf, String)> {
        let e = t.entries.get(i.parse::<usize>().ok()?)?;
        match t.loc.as_archive() {
            Some((archive, _)) => e.is_dir.then(|| Some((archive.clone(), e.archive_member.clone()?))).flatten(),
            // A ZIP or 7z file in a plain folder takes a drop at its root
            None => is_droppable_archive(e).then(|| (e.path.clone(), String::new())),
        }
    };
    let here = |t: &ExplorerTab| t.loc.as_archive().map(|(a, inner)| (a.clone(), inner.to_string()));
    if let Some(id) = hit_id {
        if let Some(i) = id.strip_prefix("pane2:row:") {
            if let Some(hit) = secondary.and_then(|t| folder_row(t, i)) {
                return Some(hit);
            }
        } else if let Some(i) = id.strip_prefix("row:") {
            if let Some(hit) = folder_row(&tabs[active_tab], i) {
                return Some(hit);
            }
        } else if let Some(i) = id.strip_prefix("ftab:") {
            return tabs.get(i.parse::<usize>().ok()?).and_then(here);
        }
    }
    if in_pane2 {
        return secondary.and_then(here);
    }
    if in_content {
        return here(&tabs[active_tab]);
    }
    None
}

/// A real ZIP or 7z file that items can be dropped onto.
fn is_droppable_archive(e: &DirEntryItem) -> bool {
    !e.is_dir
        && e.archive_member.is_none()
        && matches!(
            archive_fs::archive_kind(&e.path),
            Some(archive_fs::ArchiveKind::Zip | archive_fs::ArchiveKind::SevenZip)
        )
}

/// Add `sources` to the folder `inner_dir` of `archive` (paste, drop, copy to the other pane),
/// asking Replace / Skip / Keep both for names that are taken. `Ok(None)`: cancelled or nothing left.
#[allow(clippy::too_many_arguments)]
fn start_archive_add(
    archive: PathBuf,
    inner_dir: String,
    sources: Vec<PathBuf>,
    cut: bool,
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    active_jobs: &mut Vec<Arc<FileJobHandle>>,
    repaint_host: &mut dyn FnMut(),
) -> Result<Option<ArchiveJob>, String> {
    if let Some(why) = archive_write::write_refusal(&archive) {
        return Err(why);
    }
    let existing: HashMap<String, DirEntryItem> =
        archive_fs::list_for_window(&archive, &inner_dir, None, SortBy::Name, false, true)
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e.name.clone(), e))
            .collect();
    let plan = plan_archive_names(&sources, &existing, |src, name, e, left| {
        let info = format!(
            "Existing: {}  ({})",
            if e.is_dir { "Folder".to_string() } else { fs_ops::fmt_size(e.size) },
            fs_ops::fmt_mtime(e.mtime)
        );
        let shown = archive_fs::display_address(&archive, &inner_dir).join(name);
        dialogs_ui::show_conflict_dialog_ext(conn, screen_num, win, text, pal, scale, src, &shown, Some(info), left, repaint_host)
    })?;
    let Some((sources, names)) = plan.filter(|(s, _)| !s.is_empty()) else {
        return Ok(None);
    };
    Ok(Some(run_archive_job(
        ArchiveTask::Add { inner_dir, sources, names, cut },
        archive,
        Vec::new(),
        conn,
        screen_num,
        win,
        text,
        pal,
        scale,
        active_jobs,
        repaint_host,
    )))
}

type PlannedArchiveNames = (Vec<PathBuf>, Vec<String>);

/// The sources to add and the name each gets, after asking `ask(source, name, existing item,
/// conflicts left)` about every taken name. `Ok(None)`: the user cancelled.
fn plan_archive_names(
    sources: &[PathBuf],
    existing: &HashMap<String, DirEntryItem>,
    mut ask: impl FnMut(&Path, &str, &DirEntryItem, usize) -> Option<(ConflictAction, bool)>,
) -> Result<Option<PlannedArchiveNames>, String> {
    let names: Vec<String> = sources.iter().map(|s| archive_write::plain_name(s)).collect::<Result<_, _>>()?;
    let mut left = names.iter().filter(|n| existing.contains_key(*n)).count();
    let mut taken: HashSet<String> = existing.keys().cloned().collect();
    let mut for_all: Option<ConflictAction> = None;
    let (mut out_src, mut out_names) = (Vec::new(), Vec::new());
    for (src, name) in sources.iter().zip(names) {
        let name = match existing.get(&name) {
            None => name,
            Some(e) => {
                let act = match for_all {
                    Some(a) => a,
                    None => {
                        let Some((a, all)) = ask(src, &name, e, left) else { return Ok(None) };
                        if all {
                            for_all = Some(a);
                        }
                        a
                    }
                };
                left = left.saturating_sub(1);
                match act {
                    ConflictAction::Replace => name,
                    ConflictAction::Skip => continue,
                    ConflictAction::KeepBoth => archive_write::unique_name_among(&name, &|n| taken.contains(n)),
                }
            }
        };
        taken.insert(name.clone());
        out_src.push(src.clone());
        out_names.push(name);
    }
    Ok(Some((out_src, out_names)))
}

/// The pane the address bar edits: the second one while it is the active pane.
fn pane_for_address<'a>(
    dual_pane: bool,
    active_pane: usize,
    primary: &'a ExplorerTab,
    secondary: Option<&'a ExplorerTab>,
) -> &'a ExplorerTab {
    match secondary {
        Some(t2) if dual_pane && active_pane == 1 => t2,
        _ => primary,
    }
}

fn file_name_of(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("the archive").to_string()
}

/// After a change to `archive`, select `members` in every view that shows their folder.
fn select_in_archive_views(
    tabs: &mut [ExplorerTab],
    secondary: Option<&mut ExplorerTab>,
    archive: &Path,
    members: &[String],
) {
    for t in tabs.iter_mut().chain(secondary) {
        if t.loc.as_archive().is_some_and(|(a, _)| a == archive) {
            t.select_archive_members(members);
        }
    }
}

fn count_noun(count: usize, one: &str, many: &'static str) -> String {
    if i18n::current_locale() == "en" {
        format!("{count} {one}{}", if count == 1 { "" } else { "s" })
    } else {
        format!("{count} {}", i18n::tr(many))
    }
}

fn undo_redo_menu_label(key: &'static str, act: Option<&UndoAction>) -> String {
    match act {
        None => i18n::tr(key).into(),
        Some(a) => {
            let verb = if a.label() == "New item" && i18n::current_locale() != "en" {
                i18n::tr("Create").into()
            } else {
                i18n::tr_dyn(a.label())
            };
            format!("{} {verb}", i18n::tr(key))
        }
    }
}

fn archive_job_note(done: &archive_fs::Extracted, what: &str) -> String {
    let mut note = format!("{what} ({})", count_noun(done.files, "file", "Files"));
    if done.skipped > 0 && i18n::current_locale() == "en" {
        note.push_str(&format!(", {} left out", count_noun(done.skipped, "symbolic link", "Files")));
    }
    note
}

/// Start a job; the progress window appears only when it takes a while.
#[allow(clippy::too_many_arguments)]
fn run_archive_job(
    task: ArchiveTask,
    archive: PathBuf,
    members: Vec<String>,
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    active_jobs: &mut Vec<Arc<FileJobHandle>>,
    repaint_host: &mut dyn FnMut(),
) -> ArchiveJob {
    let job = ArchiveJob::start(task, archive, members);
    if !job.wait_briefly(Duration::from_millis(120)) {
        dialogs_ui::show_copy_progress_dialog(conn, screen_num, win, text, pal, scale, &job.handle, repaint_host);
    }
    active_jobs.push(job.handle.clone());
    job
}

// ---------------------------------------------------------------------------
// Menu Builders (1:1 parity with `explorer.py`)
// ---------------------------------------------------------------------------

#[cfg(test)]
fn build_menubar_items(
    tab_name: &str,
    tab: &ExplorerTab,
    cfg: &ExplorerConfig,
    has_clip: bool,
    undo: &UndoStack,
    tabs_len: usize,
) -> Vec<MenuItem> {
    build_menubar_items_ext(tab_name, tab, cfg, has_clip, undo, tabs_len, false)
}

#[allow(clippy::too_many_arguments)]
fn build_menubar_items_ext(
    tab_name: &str,
    tab: &ExplorerTab,
    cfg: &ExplorerConfig,
    has_clip: bool,
    undo: &UndoStack,
    tabs_len: usize,
    dual_pane: bool,
) -> Vec<MenuItem> {
    let in_dir = tab.loc.as_dir().is_some();
    let in_real_items = in_dir || matches!(tab.loc, Location::Search { .. } | Location::Recent);
    let in_archive = tab.loc.as_archive().is_some();
    // A ZIP or 7z on the user's own disk can be changed like a folder
    let arc_writable = tab.loc.as_archive().is_some_and(|(a, _)| archive_write::write_refusal(a).is_none());
    let sel = tab.selected_entries();
    let has_sel = !sel.is_empty();
    let has_archive = sel.iter().any(|e| e.is_archive);
    match tab_name {
        "File" => vec![
            MenuItem::action("new_tab", i18n::tr("Open new tab")).with_shortcut("Ctrl+T"),
            MenuItem::action("new_window", i18n::tr("Open new window")).with_shortcut("Ctrl+N"),
            MenuItem::action("close_tab", i18n::tr("Close tab"))
                .with_shortcut("Ctrl+W")
                .with_enabled(tabs_len > 1),
            MenuItem::action("open_terminal", i18n::tr("Open terminal here"))
                .with_icon("utilities-terminal")
                .with_enabled(in_dir),
            MenuItem::Separator,
            MenuItem::action("toggle_hidden", i18n::tr("Hidden items"))
                .with_mark(if cfg.show_hidden { MenuMark::Check } else { MenuMark::None })
                .with_shortcut("Ctrl+H"),
            MenuItem::action("toggle_ext", i18n::tr("File name extensions"))
                .with_mark(if cfg.show_ext { MenuMark::Check } else { MenuMark::None }),
            MenuItem::Separator,
            MenuItem::action("quit_win", i18n::t(MsgKey::Close)).with_shortcut("Alt+F4"),
        ],
        "Computer" => vec![
            MenuItem::action("props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
            MenuItem::Separator,
            MenuItem::action("map_network_drive", i18n::tr("Map network drive...")),
            MenuItem::action("disconnect_network_drive", i18n::tr("Disconnect network drive..."))
                .with_enabled(!cfg.mapped.is_empty()),
            MenuItem::Separator,
            MenuItem::action("open_settings", i18n::tr("Open Settings")),
            MenuItem::action("system_props", i18n::tr("System properties")),
            MenuItem::Separator,
            MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
        ],
        "Home" => {
            let undo_lbl = undo_redo_menu_label("Undo", undo.done.last());
            let redo_lbl = undo_redo_menu_label("Redo", undo.undone.last());
            vec![
                MenuItem::action("pin_current", i18n::tr("Pin to Fast Access")).with_enabled(in_dir),
                MenuItem::Separator,
                MenuItem::action("undo", undo_lbl)
                    .with_shortcut("Ctrl+Z")
                    .with_enabled(!undo.done.is_empty()),
                MenuItem::action("redo", redo_lbl)
                    .with_shortcut("Ctrl+Y")
                    .with_enabled(!undo.undone.is_empty()),
                MenuItem::Separator,
                MenuItem::action("copy", i18n::t(MsgKey::Copy)).with_shortcut("Ctrl+C").with_enabled(has_sel),
                MenuItem::action("paste", i18n::t(MsgKey::Paste))
                    .with_shortcut("Ctrl+V")
                    .with_enabled((in_dir || arc_writable) && has_clip),
                MenuItem::action("cut", i18n::t(MsgKey::Cut))
                    .with_shortcut("Ctrl+X")
                    .with_enabled(has_sel && in_real_items),
                MenuItem::action("copy_path", i18n::tr("Copy path")).with_shortcut("Ctrl+Shift+C"),
                MenuItem::Separator,
                MenuItem::action("trash", i18n::t(MsgKey::Delete))
                    .with_shortcut("Del")
                    .with_enabled(has_sel && (!in_archive || arc_writable)),
                MenuItem::action("perm_delete", i18n::tr("Permanently delete"))
                    .with_shortcut("Shift+Del")
                    .with_danger()
                    .with_enabled(has_sel && (!in_archive || arc_writable)),
                MenuItem::action(
                    "toggle_confirm_trash",
                    i18n::tr("Display delete confirmation dialog"),
                )
                .with_mark(if cfg.confirm_trash { MenuMark::Check } else { MenuMark::None }),
                MenuItem::action(
                    "rename",
                    if sel.len() > 1 {
                        i18n::tr("Batch rename...")
                    } else {
                        i18n::t(MsgKey::Rename)
                    },
                )
                .with_shortcut("F2")
                .with_enabled(has_sel && (in_real_items || (arc_writable && sel.len() == 1))),
                MenuItem::Separator,
                MenuItem::action("new_folder", i18n::t(MsgKey::NewFolder))
                    .with_shortcut("Ctrl+Shift+N")
                    .with_enabled(in_dir || arc_writable),
                MenuItem::action("new_text", i18n::tr("New text document")).with_enabled(in_dir),
                MenuItem::Separator,
                MenuItem::action("props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
                MenuItem::action("select_all", i18n::t(MsgKey::SelectAll)).with_shortcut("Ctrl+A"),
                MenuItem::action("select_none", i18n::tr("Select none")),
                MenuItem::action("invert_sel", i18n::tr("Invert selection")),
            ]
        }
        "Share" => vec![
            MenuItem::action("zip_sel", i18n::tr("Compress to ZIP")).with_enabled(has_sel && in_real_items),
            MenuItem::action("targz_sel", i18n::tr("Compress to tar.gz")).with_enabled(has_sel && in_real_items),
            MenuItem::action("7z_sel", i18n::tr("Compress to 7z")).with_enabled(has_sel && in_real_items),
            MenuItem::action("tzst_sel", archive_text::tr("Compress to tar.zst")).with_enabled(has_sel && in_real_items),
            MenuItem::action("compress_dlg", archive_text::tr("Compress...")).with_enabled(has_sel && in_real_items),
            MenuItem::Separator,
            MenuItem::action("extract_here", i18n::tr("Extract here")).with_enabled(has_archive && in_real_items),
            MenuItem::action("extract_folder", i18n::tr("Extract to folder")).with_enabled(has_archive && in_real_items),
            MenuItem::Separator,
            MenuItem::action("copy_path", i18n::tr("Copy path")),
        ],
        "View" => {
            let v_mark = |m: ViewMode| {
                if tab.view == m {
                    MenuMark::Radio
                } else {
                    MenuMark::None
                }
            };
            let s_mark = |s: SortBy| {
                if tab.sort == s {
                    MenuMark::Radio
                } else {
                    MenuMark::None
                }
            };
            let in_pc = tab.loc == Location::ThisPc;
            vec![
                MenuItem::action("toggle_nav", i18n::tr("Navigation pane"))
                    .with_mark(if cfg.nav_visible { MenuMark::Check } else { MenuMark::None }),
                MenuItem::action("toggle_details_pane", i18n::tr("Details pane"))
                    .with_mark(if cfg.details_pane { MenuMark::Check } else { MenuMark::None })
                    .with_shortcut("Alt+P"),
                MenuItem::action("toggle_dual_pane", i18n::tr("Dual pane"))
                    .with_mark(if dual_pane { MenuMark::Check } else { MenuMark::None })
                    .with_shortcut("F3"),
                MenuItem::Separator,
                MenuItem::action("view:xlarge", i18n::tr("Extra large icons"))
                    .with_mark(v_mark(ViewMode::ExtraLargeIcons))
                    .with_shortcut("Ctrl+Shift+1")
                    .with_enabled(!in_pc),
                MenuItem::action("view:large", i18n::tr("Large icons"))
                    .with_mark(v_mark(ViewMode::LargeIcons))
                    .with_shortcut("Ctrl+Shift+2")
                    .with_enabled(!in_pc),
                MenuItem::action("view:medium", i18n::tr("Medium icons"))
                    .with_mark(v_mark(ViewMode::MediumIcons))
                    .with_shortcut("Ctrl+Shift+3")
                    .with_enabled(!in_pc),
                MenuItem::action("view:small", i18n::tr("Small icons"))
                    .with_mark(v_mark(ViewMode::SmallIcons))
                    .with_shortcut("Ctrl+Shift+4")
                    .with_enabled(!in_pc),
                MenuItem::action("view:list", i18n::tr("List"))
                    .with_mark(v_mark(ViewMode::List))
                    .with_shortcut("Ctrl+Shift+5")
                    .with_enabled(!in_pc),
                MenuItem::action("view:details", i18n::tr("Details"))
                    .with_mark(v_mark(ViewMode::Details))
                    .with_shortcut("Ctrl+Shift+6")
                    .with_enabled(!in_pc),
                MenuItem::action("view:tiles", i18n::tr("Tiles"))
                    .with_mark(v_mark(ViewMode::Tiles))
                    .with_enabled(!in_pc),
                MenuItem::Separator,
                MenuItem::submenu(
                    i18n::t(MsgKey::SortBy),
                    vec![
                        MenuItem::action("sort:name", i18n::t(MsgKey::Name)).with_mark(s_mark(SortBy::Name)),
                        MenuItem::action("sort:date", i18n::t(MsgKey::DateModified)).with_mark(s_mark(SortBy::Date)),
                        MenuItem::action("sort:type", i18n::tr("Type")).with_mark(s_mark(SortBy::Type)),
                        MenuItem::action("sort:size", i18n::tr("Size")).with_mark(s_mark(SortBy::Size)),
                        MenuItem::Separator,
                        MenuItem::action("sort:asc", i18n::tr("Ascending"))
                            .with_mark(if !tab.sort_desc { MenuMark::Radio } else { MenuMark::None }),
                        MenuItem::action("sort:desc", i18n::tr("Descending"))
                            .with_mark(if tab.sort_desc { MenuMark::Radio } else { MenuMark::None }),
                        MenuItem::Separator,
                        MenuItem::action("toggle_folders_first", i18n::tr("Folders first"))
                            .with_mark(if cfg.folders_first { MenuMark::Check } else { MenuMark::None }),
                    ],
                ),
                MenuItem::Separator,
                MenuItem::action("toggle_ext", i18n::tr("File name extensions"))
                    .with_mark(if cfg.show_ext { MenuMark::Check } else { MenuMark::None }),
                MenuItem::action("toggle_hidden", i18n::tr("Hidden items"))
                    .with_mark(if cfg.show_hidden { MenuMark::Check } else { MenuMark::None })
                    .with_shortcut("Ctrl+H"),
                MenuItem::action("toggle_folder_previews", i18n::tr("Folder previews"))
                    .with_mark(if cfg.folder_previews { MenuMark::Check } else { MenuMark::None }),
                MenuItem::Separator,
                MenuItem::action("open_options", i18n::tr("Options...")),
                MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
            ]
        }
        _ => Vec::new(),
    }
}

fn build_this_pc_bg_menu(cfg: &ExplorerConfig) -> Vec<MenuItem> {
    vec![
        MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
        MenuItem::Separator,
        MenuItem::action("map_network_drive", i18n::tr("Map network drive...")),
        MenuItem::action("disconnect_network_drive", i18n::tr("Disconnect network drive..."))
            .with_enabled(!cfg.mapped.is_empty()),
        MenuItem::Separator,
        MenuItem::action("open_settings", i18n::tr("Open Settings")),
        MenuItem::action("system_props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
    ]
}

fn build_file_context_menu(
    tab: &ExplorerTab,
    cfg: &ExplorerConfig,
    has_clip: bool,
    undo: &UndoStack,
) -> Vec<MenuItem> {
    build_file_context_menu_with_drives(tab, cfg, has_clip, undo, &[], false)
}

/// Keep a menu of `w` x `h` opened at `(x, y)` inside the work area, so it never covers the
/// taskbar. A menu larger than the work area starts at its top left corner.
fn place_menu(wa: Rect, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    (
        x.min(wa.x + wa.width - w).max(wa.x),
        y.min(wa.y + wa.height - h).max(wa.y),
    )
}

fn build_file_context_menu_raw(
    tab: &ExplorerTab,
    cfg: &ExplorerConfig,
    has_clip: bool,
    undo: &UndoStack,
    local_drives: &[DriveInfo],
) -> (Option<&'static str>, Vec<MenuItem>) {
    if tab.loc == Location::ThisPc {
        return (None, build_this_pc_bg_menu(cfg));
    }
    let sel = tab.selected_entries();

    // Inside an archive (`Location::Archive`): works as a folder; ZIP and 7z can also be changed
    if let Some((archive, _)) = tab.loc.as_archive() {
        let writable = archive_write::write_refusal(archive).is_none();
        if sel.is_empty() {
            return (
                None,
                vec![
                    MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
                    MenuItem::Separator,
                    MenuItem::action("arc_paste", i18n::t(MsgKey::Paste))
                        .with_shortcut("Ctrl+V")
                        .with_icon("edit-paste")
                        .with_enabled(writable && has_clip),
                    MenuItem::action("arc_new_folder", i18n::t(MsgKey::NewFolder)).with_icon("folder-new").with_enabled(writable),
                    MenuItem::Separator,
                    MenuItem::action("arc_extract_all", i18n::tr("Extract all here...")),
                    MenuItem::Separator,
                    MenuItem::action("props", i18n::t(MsgKey::Properties)).with_icon("document-properties"),
                ],
            );
        }
        let mut items = Vec::new();
        if sel.len() == 1 {
            items.push(MenuItem::action("open", i18n::t(MsgKey::Open)).with_shortcut("Enter"));
        }
        items.push(MenuItem::action("arc_extract_sel", i18n::tr("Extract selected...")));
        items.push(MenuItem::action("arc_extract_all", i18n::tr("Extract all here...")));
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("arc_copy", i18n::t(MsgKey::Copy)).with_shortcut("Ctrl+C").with_icon("edit-copy"));
        if sel.len() == 1 && sel[0].is_dir {
            items.push(
                MenuItem::action("arc_paste_into", i18n::tr("Paste into folder"))
                    .with_icon("edit-paste")
                    .with_enabled(writable && has_clip),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            MenuItem::action("arc_delete", i18n::t(MsgKey::Delete))
                .with_shortcut("Del")
                .with_icon("edit-delete")
                .with_danger()
                .with_enabled(writable),
        );
        items.push(MenuItem::action("rename", i18n::t(MsgKey::Rename)).with_shortcut("F2").with_enabled(writable && sel.len() == 1));
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter").with_icon("document-properties"));
        return (None, items);
    }

    if tab.loc == Location::Trash {
        let empty_trash_lbl = if i18n::active_locale() == "en" {
            "Empty Recycle Bin"
        } else {
            i18n::t(MsgKey::EmptyTrash)
        };
        if sel.is_empty() {
            return (
                None,
                vec![
                    MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
                    MenuItem::Separator,
                    MenuItem::action("trash_restore_all", i18n::tr("Restore all items"))
                        .with_enabled(!tab.entries.is_empty()),
                    MenuItem::action("trash_empty", empty_trash_lbl)
                        .with_danger()
                        .with_enabled(!tab.entries.is_empty()),
                    MenuItem::Separator,
                    MenuItem::action("trash_props", i18n::t(MsgKey::Properties)).with_icon("document-properties"),
                ],
            );
        }
        return (
            None,
            vec![
                MenuItem::action("trash_restore", i18n::t(MsgKey::Restore)),
                MenuItem::action("perm_delete", i18n::tr("Delete permanently"))
                    .with_shortcut("Del")
                    .with_danger(),
                MenuItem::Separator,
                MenuItem::action("props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
            ],
        );
    }

    if sel.is_empty() {
        let cur_dir = tab.loc.as_dir();
        let is_pinned = cur_dir.is_some_and(|d| cfg.pins.contains(d));
        let undo_lbl = undo_redo_menu_label("Undo", undo.done.last());
        let redo_lbl = undo_redo_menu_label("Redo", undo.undone.last());

        let mut bg = vec![
            MenuItem::submenu(
                i18n::t(MsgKey::View),
                vec![
                    MenuItem::action("view:xlarge", i18n::tr("Extra large icons"))
                        .with_mark(if tab.view == ViewMode::ExtraLargeIcons { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:large", i18n::tr("Large icons"))
                        .with_mark(if tab.view == ViewMode::LargeIcons { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:medium", i18n::tr("Medium icons"))
                        .with_mark(if tab.view == ViewMode::MediumIcons { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:small", i18n::tr("Small icons"))
                        .with_mark(if tab.view == ViewMode::SmallIcons { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:list", i18n::tr("List"))
                        .with_mark(if tab.view == ViewMode::List { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:details", i18n::tr("Details"))
                        .with_mark(if tab.view == ViewMode::Details { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("view:tiles", i18n::tr("Tiles"))
                        .with_mark(if tab.view == ViewMode::Tiles { MenuMark::Radio } else { MenuMark::None }),
                ],
            ),
            MenuItem::submenu(
                i18n::t(MsgKey::SortBy),
                vec![
                    MenuItem::action("sort:name", i18n::t(MsgKey::Name))
                        .with_mark(if tab.sort == SortBy::Name { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("sort:date", i18n::t(MsgKey::DateModified))
                        .with_mark(if tab.sort == SortBy::Date { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("sort:type", i18n::tr("Type"))
                        .with_mark(if tab.sort == SortBy::Type { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("sort:size", i18n::tr("Size"))
                        .with_mark(if tab.sort == SortBy::Size { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::Separator,
                    MenuItem::action("sort:asc", i18n::tr("Ascending"))
                        .with_mark(if !tab.sort_desc { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::action("sort:desc", i18n::tr("Descending"))
                        .with_mark(if tab.sort_desc { MenuMark::Radio } else { MenuMark::None }),
                    MenuItem::Separator,
                    MenuItem::action("toggle_folders_first", i18n::tr("Folders first"))
                        .with_mark(if cfg.folders_first { MenuMark::Check } else { MenuMark::None }),
                ],
            ),
            MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"),
            MenuItem::Separator,
            MenuItem::action("undo", undo_lbl)
                .with_shortcut("Ctrl+Z")
                .with_enabled(!undo.done.is_empty()),
            MenuItem::action("redo", redo_lbl)
                .with_shortcut("Ctrl+Y")
                .with_enabled(!undo.undone.is_empty()),
        ];
        if cur_dir.is_some() {
            bg.push(MenuItem::Separator);
            if is_pinned {
                bg.push(MenuItem::action("unpin_current", i18n::tr("Unpin from Fast Access")));
            } else {
                bg.push(MenuItem::action("pin_current", i18n::tr("Pin to Fast Access")));
            }
            bg.push(MenuItem::action("map_current_as_drive", i18n::tr("Map as drive...")));
            bg.push(MenuItem::Separator);
            bg.push(MenuItem::action("paste", i18n::t(MsgKey::Paste)).with_shortcut("Ctrl+V").with_enabled(has_clip));
            bg.push(MenuItem::action("paste_shortcut", i18n::tr("Paste shortcut")).with_enabled(has_clip));
            bg.push(MenuItem::action("open_terminal", i18n::tr("Open Terminal here")).with_icon("utilities-terminal"));
            bg.push(MenuItem::Separator);
            let new_folder_sub_lbl = if i18n::active_locale() == "en" {
                "Folder"
            } else {
                i18n::t(MsgKey::NewFolder)
            };
            bg.push(MenuItem::submenu(
                i18n::tr("New"),
                vec![
                    MenuItem::action("new_folder", new_folder_sub_lbl).with_shortcut("Ctrl+Shift+N"),
                    MenuItem::Separator,
                    MenuItem::action("new_text", i18n::tr("Text Document")),
                ],
            ));
            bg.push(MenuItem::Separator);
            bg.push(MenuItem::action("edit_menu:background", i18n::tr(menu_order::TOOL_EDIT)));
            bg.push(MenuItem::action("arrange_menu:background", i18n::tr(menu_order::TOOL_ARRANGE)));
            bg.push(MenuItem::Separator);
            bg.push(MenuItem::action("props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter").with_icon("document-properties"));
        } else if tab.loc == Location::Recent {
            bg.push(MenuItem::Separator);
            bg.push(
                MenuItem::action("clear_recent", i18n::tr("Clear recent files"))
                    .with_enabled(!tab.entries.is_empty()),
            );
        }
        return (Some("background"), bg);
    }

    let first = sel[0];
    let single = sel.len() == 1;
    let mut items = vec![MenuItem::action("open", i18n::t(MsgKey::Open)).with_shortcut("Enter")];
    if matches!(tab.loc, Location::Search { .. } | Location::Recent) {
        items.push(MenuItem::action("open_file_location", i18n::tr("Open file location")));
    }
    if first.is_dir {
        items.push(MenuItem::action("open_new_tab", i18n::tr("Open in new tab")));
        items.push(MenuItem::action("open_new_window", i18n::tr("Open in new window")));
        let all_pinned = sel.iter().filter(|e| e.is_dir).all(|e| cfg.pins.contains(&e.path));
        if all_pinned {
            items.push(MenuItem::action("unpin_selected", i18n::tr("Unpin from Fast Access")));
        } else {
            items.push(MenuItem::action("pin_selected", i18n::tr("Pin to Fast Access")));
        }
        if single {
            items.push(MenuItem::action("map_selected_as_drive", i18n::tr("Map as drive...")));
        }
        if single {
            items.push(MenuItem::action("open_terminal_sel", i18n::tr("Open Terminal here")).with_icon("utilities-terminal"));
        }
    } else if single {
        if first.is_image {
            items.push(MenuItem::action("edit_file", i18n::t(MsgKey::Edit)));
            items.push(MenuItem::action("convert_image", i18n::tr("Convert / Resize image...")));
            items.push(MenuItem::action("set_wallpaper", i18n::tr("Set as desktop background")));
        } else if fs_ops::is_text_like(&first.path) {
            items.push(MenuItem::action("edit_file", i18n::t(MsgKey::Edit)));
        }
        let ow_apps = fs_ops::discover_open_with_apps(&first.path);
        let mut ow_items: Vec<MenuItem> = ow_apps
            .into_iter()
            .map(|(lbl, cmd)| MenuItem::action(format!("open_with:{cmd}"), lbl))
            .collect();
        ow_items.push(MenuItem::Separator);
        ow_items.push(MenuItem::action("open_with_choose", i18n::tr("Choose another app...")));
        items.push(MenuItem::submenu(i18n::t(MsgKey::OpenWith), ow_items));
        items.push(
            MenuItem::action("quick_look", i18n::tr("Quick Look"))
                .with_shortcut("Space")
                .with_icon("view-preview"),
        );
    }

    if single && first.is_appimage {
        items.push(MenuItem::action("allow_run", i18n::tr("Allow & Run AppImage")).with_icon("system-run"));
    }
    if fs_ops::resolve_menu_enabled(&cfg.resolve_convert_menu) && sel.iter().all(|e| e.is_video) {
        items.push(MenuItem::action("resolve_convert", i18n::tr("Convert for DaVinci Resolve...")));
    }

    // Play media playlist (for audio/video files or a single local folder containing media)
    let has_media_sel = sel.iter().any(|e| !e.is_dir && fs_ops::is_media_file(&e.path))
        || (single && first.is_dir && fs_ops::folder_has_media(&first.path));
    if has_media_sel {
        items.push(MenuItem::action("play_media_playlist", i18n::tr("Play media playlist")).with_icon("media-playback-start"));
    }

    // Archive extraction actions (matching Python explorer.py 1:1)
    if sel.iter().any(|e| e.is_archive) {
        items.push(MenuItem::action("extract_all", i18n::tr("Extract All...")));
        items.push(MenuItem::action("extract_here", i18n::tr("Extract here")));
        let stem = if single {
            let ext_verb = if i18n::current_locale() == "en" {
                "Extract to"
            } else {
                i18n::tr("Extract")
            };
            format!("{ext_verb} \"{}/\"", fs_ops::archive_stem(&first.name))
        } else {
            i18n::tr("Extract each to its own folder").to_string()
        };
        items.push(MenuItem::action("extract_folder", stem));
        items.push(MenuItem::action("extract_to", archive_text::tr("Extract to...")));
        if single {
            items.push(MenuItem::action("open_with_archive", archive_text::tr("Open with THANKSOS Archive")));
        }
    }

    // Disk image (.iso / .img): Mount / Unmount & Write to USB...
    if single && !first.is_dir && fs_ops::is_disk_image_name(&first.name) {
        if fs_ops::image_loop_devices(&first.path).is_empty() {
            items.push(MenuItem::action("iso_mount", i18n::tr("Mount")).with_icon("media-optical"));
        } else {
            items.push(MenuItem::action("iso_unmount", i18n::tr("Unmount")).with_icon("media-optical"));
        }
        items.push(MenuItem::action("iso_write_usb", i18n::tr("Write to USB...")).with_icon("drive-removable-media"));
    }

    // Actions ▸ submenu (Open Terminal here, Checksums, Compress, Run executable)
    let mut act_sub = vec![
        MenuItem::action(
            if single && first.is_dir { "open_terminal_sel" } else { "open_terminal" },
            i18n::tr("Open Terminal here"),
        )
        .with_icon("utilities-terminal"),
    ];
    if single && !first.is_dir {
        act_sub.push(MenuItem::action("checksums", i18n::tr("Checksums (SHA-256 / MD5)...")));
    }
    act_sub.push(MenuItem::Separator);
    // tar.gz and 7z moved into Compress... (their ids stay valid for saved menu layouts).
    act_sub.push(MenuItem::action("zip_sel", i18n::tr("Compress to ZIP")));
    act_sub.push(MenuItem::action("tzst_sel", archive_text::tr("Compress to tar.zst")));
    act_sub.push(MenuItem::action("compress_dlg", archive_text::tr("Compress...")));
    if single && !first.is_dir && fs_ops::is_shell_or_exec(&first.path) {
        act_sub.push(MenuItem::Separator);
        act_sub.push(MenuItem::action("run_in_terminal", i18n::tr("Run in Terminal")));
        if !fs_ops::is_executable(&first.path) {
            act_sub.push(MenuItem::action("make_executable", i18n::tr("Make executable")));
        }
    }
    items.push(MenuItem::submenu(i18n::tr("Actions"), act_sub));

    items.push(MenuItem::Separator);

    // Send to ▸ submenu (Desktop shortcut, Documents, Downloads, Compressed ZIP, mounted USB drives)
    let home = paths::home_dir();
    let mut send_sub = vec![
        MenuItem::action("shortcut_desktop", i18n::tr("Desktop (create shortcut)")),
        MenuItem::action("send_to_start", i18n::tr("Start menu (pin)")),
        MenuItem::action(
            format!("copy_to_dir:{}", home.join("Documents").display()),
            i18n::t(MsgKey::Documents),
        ),
        MenuItem::action(
            format!("copy_to_dir:{}", home.join("Downloads").display()),
            i18n::t(MsgKey::Downloads),
        ),
        MenuItem::action("zip_sel", i18n::tr("Compressed (zipped) folder")),
    ];
    let removables = fs_ops::list_removable_send_targets(local_drives);
    if !removables.is_empty() {
        send_sub.push(MenuItem::Separator);
        for (lbl, mp) in removables {
            send_sub.push(
                MenuItem::action(format!("copy_to_dir:{}", mp.display()), lbl)
                    .with_icon("drive-removable-media"),
            );
        }
    }
    items.push(MenuItem::submenu(i18n::tr("Send to"), send_sub));

    // Rating ▸ submenu (Clear rating, ★ .. ★★★★★ persisted via user.thanksos.rating xattr / sidecar)
    let cur_rating = if single { fs_ops::get_rating(&first.path) } else { 0 };
    let mut rate_sub = vec![MenuItem::action("rate:0", i18n::tr("Clear rating")).with_mark(if single && cur_rating == 0 {
        MenuMark::Radio
    } else {
        MenuMark::None
    })];
    for stars in 1u8..=5 {
        let lbl = "★".repeat(stars as usize);
        rate_sub.push(
            MenuItem::action(format!("rate:{stars}"), lbl).with_mark(if single && cur_rating == stars {
                MenuMark::Radio
            } else {
                MenuMark::None
            }),
        );
    }
    items.push(MenuItem::submenu(i18n::tr("Rating"), rate_sub));

    items.push(MenuItem::Separator);

    // Clipboard + Copy to / Move to
    items.push(MenuItem::action("cut", i18n::t(MsgKey::Cut)).with_shortcut("Ctrl+X").with_icon("edit-cut"));
    items.push(MenuItem::action("copy", i18n::t(MsgKey::Copy)).with_shortcut("Ctrl+C").with_icon("edit-copy"));
    if single && first.is_dir {
        items.push(MenuItem::action("paste_into", i18n::t(MsgKey::Paste)).with_shortcut("Ctrl+V").with_enabled(has_clip));
    }
    let cm_targets = fs_ops::list_copy_move_targets();
    let mut copy_to_sub: Vec<MenuItem> = cm_targets
        .iter()
        .map(|(_, p)| MenuItem::action(format!("copy_to_dir:{}", p.display()), render::sidebar_pin_label(p)))
        .collect();
    copy_to_sub.push(MenuItem::Separator);
    copy_to_sub.push(MenuItem::action("copy_to_choose", i18n::tr("Choose folder...")));
    items.push(MenuItem::submenu(i18n::tr("Copy to"), copy_to_sub));

    let mut move_to_sub: Vec<MenuItem> = cm_targets
        .iter()
        .map(|(_, p)| MenuItem::action(format!("move_to_dir:{}", p.display()), render::sidebar_pin_label(p)))
        .collect();
    move_to_sub.push(MenuItem::Separator);
    move_to_sub.push(MenuItem::action("move_to_choose", i18n::tr("Choose folder...")));
    items.push(MenuItem::submenu(i18n::tr("Move to"), move_to_sub));

    items.push(MenuItem::Separator);

    // Duplicate, Link, Shortcut, Delete, Rename, Edit/Arrange menu
    items.push(MenuItem::action("duplicate", i18n::tr("Duplicate")).with_shortcut("Ctrl+D"));
    items.push(MenuItem::action("create_link_in", i18n::tr("Create link in...")));
    items.push(MenuItem::action("create_shortcut", i18n::tr("Create shortcut")));
    items.push(
        MenuItem::action("trash", i18n::t(MsgKey::Delete))
            .with_shortcut("Del")
            .with_icon("edit-delete")
            .with_danger(),
    );
    items.push(
        MenuItem::action("rename", if single { i18n::t(MsgKey::Rename) } else { i18n::tr("Batch rename...") })
            .with_shortcut("F2")
            .with_icon("edit-rename"),
    );
    items.push(MenuItem::action("edit_menu:items", i18n::tr(menu_order::TOOL_EDIT)));
    items.push(MenuItem::action("arrange_menu:items", i18n::tr(menu_order::TOOL_ARRANGE)));

    items.push(MenuItem::Separator);
    items.push(MenuItem::action("copy_path", i18n::tr("Copy as path")).with_shortcut("Ctrl+Shift+C"));
    items.push(
        MenuItem::action("props", i18n::t(MsgKey::Properties))
            .with_shortcut("Alt+Enter")
            .with_icon("document-properties"),
    );
    (Some("items"), items)
}

fn build_file_context_menu_with_drives(
    tab: &ExplorerTab,
    cfg: &ExplorerConfig,
    has_clip: bool,
    undo: &UndoStack,
    local_drives: &[DriveInfo],
    show_tools: bool,
) -> Vec<MenuItem> {
    let (surface, raw) = build_file_context_menu_raw(tab, cfg, has_clip, undo, local_drives);
    if let Some(kind) = surface {
        menu_order::apply_menu_order(
            raw,
            cfg.menu_custom.order_for(kind),
            cfg.menu_custom.hidden_for(kind),
            show_tools,
        )
    } else {
        raw
    }
}

fn build_drive_context_menu_raw(d: &DriveInfo, cfg: &ExplorerConfig, has_clip: bool) -> Vec<MenuItem> {
    if d.locked {
        return vec![
            MenuItem::action("unlock_drive", i18n::tr("Unlock Drive...")).with_shortcut("Enter"),
            MenuItem::Separator,
            MenuItem::action("drive_props", i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
        ];
    }
    let mut items = vec![
        MenuItem::action("open_drive", i18n::t(MsgKey::Open)).with_shortcut("Enter"),
        MenuItem::action("open_drive_tab", i18n::tr("Open in new tab")),
        MenuItem::action("open_drive_window", i18n::tr("Open in new window")),
    ];
    if let Some(ref mp) = d.mount_point {
        if cfg.pins.contains(mp) {
            items.push(MenuItem::action("unpin_drive", i18n::tr("Unpin from Fast Access")));
        } else {
            items.push(MenuItem::action("pin_drive", i18n::tr("Pin to Fast Access")));
        }
        items.push(
            MenuItem::action("open_drive_term", i18n::tr("Open Terminal here"))
                .with_icon("utilities-terminal")
                .with_enabled(d.mounted),
        );
    }
    items.push(MenuItem::Separator);
    if d.mapped_target.is_some() {
        items.push(MenuItem::action("disconnect_drive", i18n::tr("Disconnect")));
    } else if !d.network && d.kind != "os" {
        if d.mounted || d.kind == "optical" {
            items.push(MenuItem::action("eject_drive", i18n::tr("Eject")));
        } else {
            items.push(MenuItem::action("open_drive", i18n::tr("Mount")));
        }
    }
    if d.key != "/" && d.kind != "os" {
        items.push(MenuItem::action("change_drive_letter", i18n::tr("Change drive letter...")));
    }
    if d.mapped_target.is_none()
        && !d.network
        && matches!(d.kind.as_str(), "os" | "fixed" | "usb")
        && !d.dev.is_empty()
    {
        items.push(MenuItem::action("open_diskmgmt", i18n::tr("Open in Disk Management")));
    }
    if d.mount_point.is_some() {
        items.push(MenuItem::action("paste_drive", i18n::t(MsgKey::Paste)).with_enabled(has_clip && d.mounted));
        items.push(MenuItem::action("copy_drive_path", i18n::tr("Copy as path")));
    }
    items.push(MenuItem::Separator);
    if d.mapped_target.is_none() && d.mounted && d.mount_point.is_some() && !d.network {
    }
    if d.mapped_target.is_none() && !d.network && d.kind != "os" && !d.dev.is_empty() {
        items.push(MenuItem::action("format_drive", i18n::tr("Format...")));
        if d.kind == "usb" {
            items.push(MenuItem::action("wipe_drive", i18n::tr("Clean and Format...")).with_danger());
        }
    }
    items.push(MenuItem::Separator);
    items.push(MenuItem::action("arrange_menu:drive", i18n::tr(menu_order::TOOL_ARRANGE)));
    items.push(MenuItem::Separator);
    items.push(
        MenuItem::action("drive_props", i18n::t(MsgKey::Properties))
            .with_shortcut("Alt+Enter")
            .with_icon("document-properties"),
    );
    items
}

fn build_drive_context_menu(d: &DriveInfo, cfg: &ExplorerConfig, has_clip: bool) -> Vec<MenuItem> {
    build_drive_context_menu_opts(d, cfg, has_clip, false)
}

/// Decide which mount/unlock/reconnect action (if any) must run before opening `drv`.
/// Disconnected network shares NEVER route to `mount_local_drive`.
fn drive_open_action(drv: &DriveInfo) -> Option<&'static str> {
    if drv.locked {
        Some("unlock_drive")
    } else if drv.mapped_target.is_some() && !drv.mounted {
        Some("reconnect_drive")
    } else if !drv.mounted && (drv.network || fs_ops::is_network_share_source(&drv.dev)) {
        Some("mount_network_share")
    } else if !drv.mounted && !drv.dev.is_empty() {
        Some("mount_local_drive")
    } else {
        None
    }
}

fn build_drive_context_menu_opts(
    d: &DriveInfo,
    cfg: &ExplorerConfig,
    has_clip: bool,
    show_tools: bool,
) -> Vec<MenuItem> {
    let raw = build_drive_context_menu_raw(d, cfg, has_clip);
    menu_order::apply_menu_order(
        raw,
        cfg.menu_custom.order_for("drive"),
        cfg.menu_custom.hidden_for("drive"),
        show_tools,
    )
}

fn build_sidebar_pin_menu(idx: usize, pin: &Path, pins_len: usize, has_clip: bool) -> Vec<MenuItem> {
    let p = pin.display().to_string();
    vec![
        MenuItem::action(format!("goto_pin:{idx}"), i18n::t(MsgKey::Open)).with_shortcut("Enter"),
        MenuItem::action(format!("nav_new_tab:{p}"), i18n::tr("Open in new tab")),
        MenuItem::action(format!("nav_new_win:{p}"), i18n::tr("Open in new window")),
        MenuItem::Separator,
        MenuItem::action(format!("unpin_idx:{idx}"), i18n::tr("Unpin from Fast Access")),
        MenuItem::action(format!("move_pin_up:{idx}"), i18n::tr("Move up")).with_enabled(idx > 0),
        MenuItem::action(format!("move_pin_down:{idx}"), i18n::tr("Move down")).with_enabled(idx + 1 < pins_len),
        MenuItem::action(format!("nav_term:{p}"), i18n::tr("Open Terminal here")).with_icon("utilities-terminal"),
        MenuItem::Separator,
        MenuItem::action(format!("nav_paste:{p}"), i18n::t(MsgKey::Paste)).with_enabled(has_clip),
        MenuItem::action(format!("nav_copy_path:{p}"), i18n::tr("Copy as path")),
        MenuItem::Separator,
        MenuItem::action(format!("nav_props:{p}"), i18n::t(MsgKey::Properties)).with_shortcut("Alt+Enter"),
    ]
}

fn build_sidebar_special_menu(kind: &str, cfg: &ExplorerConfig, cur_dir: Option<&PathBuf>) -> Vec<MenuItem> {
    let mut items = vec![
        MenuItem::action(format!("nav_open_special:{kind}"), i18n::t(MsgKey::Open)),
        MenuItem::action(format!("nav_tab_special:{kind}"), i18n::tr("Open in new tab")),
        MenuItem::action(format!("nav_win_special:{kind}"), i18n::tr("Open in new window")),
    ];
    match kind {
        "qa" => {
            if let Some(cur) = cur_dir {
                items.push(MenuItem::Separator);
                if cfg.pins.contains(cur) {
                    items.push(MenuItem::action("unpin_current", i18n::tr("Unpin current folder")));
                } else {
                    items.push(MenuItem::action("pin_current", i18n::tr("Pin current folder")));
                }
            }
        }
        "pc" => {
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("refresh", i18n::t(MsgKey::Refresh)).with_shortcut("F5"));
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("map_network_drive", i18n::tr("Map network drive...")));
            items.push(
                MenuItem::action("disconnect_network_drive", i18n::tr("Disconnect network drive..."))
                    .with_enabled(!cfg.mapped.is_empty()),
            );
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("open_diskmgmt_any", i18n::tr("Open in Disk Management")));
            items.push(MenuItem::action("open_settings", i18n::tr("Open Settings")));
            items.push(MenuItem::action("system_props", i18n::t(MsgKey::Properties)));
        }
        "trash" => {
            let empty_trash_lbl = if i18n::active_locale() == "en" {
                "Empty Recycle Bin"
            } else {
                i18n::t(MsgKey::EmptyTrash)
            };
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("trash_empty", empty_trash_lbl).with_danger());
            items.push(MenuItem::Separator);
            items.push(MenuItem::action("trash_props", i18n::t(MsgKey::Properties)).with_icon("document-properties"));
        }
        _ => {}
    }
    items
}

fn build_addr_edit_menu(has_sel: bool, has_text: bool, has_clip_text: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::action("addr_cut", i18n::tr("Cut"))
            .with_icon("edit-cut")
            .with_shortcut("Ctrl+X")
            .with_enabled(has_sel),
        MenuItem::action("addr_copy", i18n::tr("Copy"))
            .with_icon("edit-copy")
            .with_shortcut("Ctrl+C")
            .with_enabled(has_text),
        MenuItem::action("addr_paste", i18n::tr("Paste"))
            .with_icon("edit-paste")
            .with_shortcut("Ctrl+V")
            .with_enabled(has_clip_text),
        MenuItem::action("addr_delete", i18n::t(MsgKey::Delete))
            .with_icon("edit-delete")
            .with_enabled(has_sel),
        MenuItem::Separator,
        MenuItem::action("addr_select_all", i18n::tr("Select all"))
            .with_shortcut("Ctrl+A")
            .with_enabled(has_text),
        MenuItem::Separator,
        MenuItem::action("addr_copy_text", i18n::tr("Copy address as text"))
            .with_icon("edit-copy")
            .with_enabled(has_text),
    ]
}

fn build_addr_bar_menu(has_addr: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::action("addr_copy_text", i18n::tr("Copy address as text"))
            .with_icon("edit-copy")
            .with_enabled(has_addr),
        MenuItem::action("addr_start_edit", i18n::tr("Edit address")),
    ]
}

fn build_column_header_menu(cfg: &ExplorerConfig) -> Vec<MenuItem> {
    vec![
        MenuItem::action("col_noop_name", i18n::t(MsgKey::Name)).with_mark(MenuMark::Check).with_enabled(false),
        MenuItem::action("col_noop_date", i18n::t(MsgKey::DateModified)).with_mark(MenuMark::Check).with_enabled(false),
        MenuItem::action("col_noop_type", i18n::tr("Type")).with_mark(MenuMark::Check).with_enabled(false),
        MenuItem::action("col_noop_size", i18n::tr("Size")).with_mark(MenuMark::Check).with_enabled(false),
        MenuItem::Separator,
        MenuItem::action("toggle_col_tags", i18n::tr("Tags"))
            .with_mark(if cfg.show_col_tags { MenuMark::Check } else { MenuMark::None }),
        MenuItem::action("toggle_col_rating", i18n::tr("Rating"))
            .with_mark(if cfg.show_col_rating { MenuMark::Check } else { MenuMark::None }),
    ]
}

// ---------------------------------------------------------------------------
// Main Application & Event Loop
// ---------------------------------------------------------------------------

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    // Archive jobs run in a sandboxed copy of this program when no separate worker is installed.
    if std::env::args().nth(1).as_deref() == Some(thanksos_archive_core::client::WORKER_FLAG) {
        return thanksos_arcworker_rs::__thanksos_applet_main();
    }
    __thanksos_orig_main();
    std::process::Termination::report(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyJobCli {
    pub kind: JobKind,
    pub dest: PathBuf,
    pub sources: Vec<PathBuf>,
}

/// Parse `thanksos-explorer --copy-job <copy|move> <DEST_DIR> <SRC1> [SRC2...]`.
pub fn parse_copy_job_args(args: &[String]) -> Result<Option<CopyJobCli>, String> {
    if args.first().map(String::as_str) != Some("--copy-job") {
        return Ok(None);
    }
    let usage = "usage: thanksos-explorer --copy-job <copy|move> <DEST_DIR> <SRC1> [SRC2...]";
    if args.len() < 4 {
        return Err(usage.to_string());
    }
    let kind = match args[1].trim().to_ascii_lowercase().as_str() {
        "copy" => JobKind::Copy,
        "move" => JobKind::Move,
        _ => return Err(usage.to_string()),
    };
    let dest = PathBuf::from(&args[2]);
    let sources: Vec<PathBuf> = args[3..]
        .iter()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if sources.is_empty() {
        return Err(usage.to_string());
    }
    Ok(Some(CopyJobCli { kind, dest, sources }))
}

fn has_cross_folder_conflicts(sources: &[PathBuf], dest: &Path) -> bool {
    let norm_dest = fs_ops::normalize_path(dest);
    for src in sources {
        if src.parent().map(fs_ops::normalize_path).as_deref() == Some(norm_dest.as_path()) {
            continue;
        }
        let nm = src.file_name().and_then(|s| s.to_str()).unwrap_or("item");
        if dest.join(nm).symlink_metadata().is_ok() {
            return true;
        }
    }
    false
}

fn open_copy_job_ui() -> Option<(RustConnection, usize, TextEngine, ExplorerPalette, f32)> {
    let _ = i18n::reload_active_locale();
    let (conn, screen_num) = RustConnection::connect(None).ok()?;
    let scale = WindowScale::guess(&conn, screen_num, None);
    let mut text = TextEngine::new(None)?;
    text.set_mode(TextMode::from(theme::font_smoothing()));
    let pal = ExplorerPalette::live();
    Some((conn, screen_num, text, pal, scale))
}

/// Execute a standalone `--copy-job` cleanly in its own lightweight process.
/// Honors `fs_ops::fenced_out` and automation/test gates; shows the non-modal
/// Copy Progress Dialog immediately for SMB/network paths or >16 MiB files, or
/// after 80 ms for other transfers.
pub fn run_copy_job_cli(cli: &CopyJobCli, interactive: bool) -> Result<(), Vec<String>> {
    if fs_ops::fenced_out(&cli.dest) {
        return Err(vec!["Destination outside test fence".into()]);
    }
    for src in &cli.sources {
        if fs_ops::fenced_out(src) {
            return Err(vec![format!("Outside test fence: {}", src.display())]);
        }
    }
    if cli.dest.symlink_metadata().is_err() {
        if let Err(e) = fs::create_dir_all(&cli.dest) {
            return Err(vec![format!("Cannot create {}: {e}", cli.dest.display())]);
        }
    } else if !cli.dest.is_dir() {
        return Err(vec![format!("Destination is not a folder: {}", cli.dest.display())]);
    }

    let show_ui = interactive
        && !fs_ops::is_automated_session()
        && env::var("DISPLAY").map(|v| !v.is_empty()).unwrap_or(false);

    // Lazily open X11 only if we actually need conflict prompts, progress UI, or error dialog.
    let mut ui_ctx: Option<(RustConnection, usize, TextEngine, ExplorerPalette, f32)> = None;

    let conflicts = if show_ui && has_cross_folder_conflicts(&cli.sources, &cli.dest) {
        if ui_ctx.is_none() {
            ui_ctx = open_copy_job_ui();
        }
        if let Some((conn, screen_num, text, pal, scale)) = ui_ctx.as_mut() {
            let mut noop = || {};
            match resolve_copy_move_conflicts(
                conn,
                *screen_num,
                0,
                text,
                pal,
                *scale,
                cli.kind,
                &cli.sources,
                &cli.dest,
                &mut noop,
            ) {
                Some(map) => map,
                None => return Ok(()),
            }
        } else {
            HashMap::new()
        }
    } else {
        HashMap::new()
    };

    let immediate_ui = show_ui && fs_ops::should_show_progress_immediately(&cli.sources, &cli.dest);
    let job = fs_ops::start_file_job_with_conflicts(
        cli.kind,
        cli.sources.clone(),
        cli.dest.clone(),
        conflicts,
    );

    if show_ui {
        if !immediate_ui {
            let wait_start = Instant::now();
            while job.active.load(Ordering::SeqCst) && wait_start.elapsed() < Duration::from_millis(80) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if job.active.load(Ordering::SeqCst) {
            if let Some((conn, screen_num, text, pal, scale)) = ui_ctx.as_mut() {
                dialogs_ui::show_standalone_copy_progress_dialog_on(
                    conn,
                    *screen_num,
                    text,
                    pal,
                    *scale,
                    &job,
                );
            } else {
                dialogs_ui::show_standalone_copy_progress_dialog(&job);
            }
        }
    }

    while job.active.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(10));
    }

    let cancelled = job.cancelled.load(Ordering::Relaxed);
    let errs: Vec<String> = job
        .errors
        .lock()
        .map(|e| e.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !(cancelled && e.ends_with("Cancelled")))
        .collect();

    if !errs.is_empty() {
        if show_ui {
            if ui_ctx.is_none() {
                ui_ctx = open_copy_job_ui();
            }
            if let Some((conn, screen_num, text, pal, scale)) = ui_ctx.as_mut() {
                let mut noop = || {};
                dialogs_ui::show_error_dialog(
                    conn,
                    *screen_num,
                    0,
                    text,
                    pal,
                    *scale,
                    i18n::tr("File Operation Error"),
                    i18n::tr("One or more items could not be processed:"),
                    &errs,
                    &mut noop,
                );
            }
        }
        return Err(errs);
    }
    Ok(())
}

/// Dialog to open right after start: `--map-drive` / `--disconnect-drive` (used by the Desktop's
/// This PC menu), as the id of the matching menu action.
fn startup_action_for(args: &[String]) -> Option<&'static str> {
    args.iter().find_map(|a| match a.as_str() {
        "--map-drive" => Some("map_network_drive"),
        "--disconnect-drive" => Some("disconnect_network_drive"),
        _ => None,
    })
}

fn resolve_cli_target(
    flag_args: &[String],
    post_dash_args: &[String],
    cli_options_tab: Option<&str>,
) -> String {
    let cli_computer = flag_args
        .iter()
        .any(|a| a == "--computer" || a == "--my-pc" || a == "--this-pc");
    if cli_computer || startup_action_for(flag_args).is_some() {
        "My PC".to_string()
    } else if flag_args.iter().any(|a| a == "--recent") {
        "recent".to_string()
    } else if flag_args.iter().any(|a| a == "--network") {
        "network".to_string()
    } else if cli_options_tab.is_some() {
        String::new()
    } else if let Some(p) = post_dash_args.first() {
        p.clone()
    } else {
        flag_args
            .iter()
            .find(|a| !a.starts_with("--"))
            .cloned()
            .unwrap_or_default()
    }
}

fn build_cli_ipc_msg(
    cli_startup_action: Option<&str>,
    cli_select: bool,
    target_arg: &str,
) -> String {
    if let Some(action) = cli_startup_action {
        format!("DIALOG\t{action}")
    } else if cli_select && !target_arg.is_empty() {
        format!("LAUNCH\tselect:{target_arg}")
    } else {
        format!("LAUNCH\t{target_arg}")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LaunchIpcAction {
    SpawnNewWindow,
    WakeHidden {
        loc: Location,
        sel: Option<PathBuf>,
    },
}

fn decide_ipc_launch(
    visible: bool,
    rest: &str,
    open_to: &str,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) -> LaunchIpcAction {
    if visible {
        return LaunchIpcAction::SpawnNewWindow;
    }
    let (loc, sel) = if rest.trim().is_empty() {
        if open_to == "quick_access" {
            (Location::QuickAccess, None)
        } else {
            (Location::ThisPc, None)
        }
    } else {
        parse_target_with_drives(rest, false, local_drives, net_drives)
    };
    LaunchIpcAction::WakeHidden { loc, sel }
}

fn __thanksos_orig_main() {
    install_signals();
    let _ = i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    let sock = socket_path();
    let keys = key_table();

    // 0. Standalone --copy-job subcommand (runs in its own lightweight process before single-instance IPC)
    match parse_copy_job_args(&args) {
        Ok(Some(cli)) => {
            if let Err(errs) = run_copy_job_cli(&cli, true) {
                for e in &errs {
                    eprintln!("thanksos-explorer: {e}");
                }
                std::process::exit(1);
            }
            return;
        }
        Err(msg) => {
            eprintln!("thanksos-explorer: {msg}");
            std::process::exit(2);
        }
        Ok(None) => {}
    }

    // Respect `--` CLI option terminator: flags are only parsed before `--`,
    // and anything after `--` is strictly a positional path argument.
    let (flag_args, post_dash_args): (&[String], &[String]) =
        match args.iter().position(|a| a == "--") {
            Some(pos) => (&args[..pos], &args[pos + 1..]),
            None => (&args[..], &[]),
        };

    // 1. CLI hook commands (--status, --get, --set, --keys)
    if let Some(first) = flag_args.first() {
        if matches!(first.as_str(), "--status" | "--get" | "--set" | "--keys") {
            let mut stdout = std::io::stdout();
            let mut stderr = std::io::stderr();
            if let Some(code) = cli::run_hooks(
                &args,
                APP,
                &keys,
                Some(&sock),
                &config_path(),
                true,
                || {
                    let mut st = Map::new();
                    st.insert("windows".into(), json!([]));
                    st.insert("jobs".into(), json!([]));
                    st.insert("config".into(), json!(config_path().display().to_string()));
                    st.insert("socket".into(), json!(sock.display().to_string()));
                    st.insert("theme".into(), json!(theme::current_theme().apps_mode.as_str()));
                    st
                },
                || ipc::lock_pid_at(&sock.with_extension("lock")),
                &mut stdout,
                &mut stderr,
            ) {
                std::process::exit(code);
            }
        }
        if first == "--letters" {
            let mut cfg = ExplorerConfig::load();
            let (local, net) = refresh_drives(&mut cfg);
            println!("{}", fs_ops::drive_letter_table_json(&local, &net));
            return;
        }
        if first == "--set-letter" {
            if args.len() < 3 || args.len() > 4 {
                eprintln!("usage: thanksos-explorer --set-letter TARGET LETTER|none [--swap]");
                std::process::exit(2);
            }
            let target = &args[1];
            let raw_letter = &args[2];
            let swap = args.get(3).is_some_and(|a| a == "--swap");
            let mut cfg = ExplorerConfig::load();
            let (local, net) = refresh_drives(&mut cfg);
            let all: Vec<DriveInfo> = local.iter().chain(net.iter()).cloned().collect();
            let letter_opt = if raw_letter.trim().eq_ignore_ascii_case("none") || raw_letter.trim() == "-" {
                None
            } else {
                Some(raw_letter.as_str())
            };
            match fs_ops::set_drive_letter(&mut cfg.letters, &all, target, letter_opt, swap) {
                Ok(assigned) => {
                    let (l2, n2) = refresh_drives(&mut cfg);
                    cfg.save_letters(&l2, &n2);
                    println!("{}", json!({ "target": target, "letter": assigned }));
                    return;
                }
                Err(e) => {
                    eprintln!("thanksos-explorer: {e}");
                    std::process::exit(1);
                }
            }
        }
        if first == "--options" {
            let tab_arg = args.get(1).map(String::as_str).unwrap_or("general");
            let msg = format!("PROPS:OPTIONS\t{tab_arg}");
            if let ipc::AskResult::Reply(r) = ipc::ask(&sock, &msg, Duration::from_secs(2)) {
                if r.starts_with("OK") {
                    return;
                }
            }
        }
        if matches!(first.as_str(), "--copy" | "--cut" | "--paste" | "--extract" | "--compress") {
            let cmd_name = first[2..].to_ascii_uppercase();
            let joined = args[1..].join("\x1f");
            let msg = format!("PROPS:{cmd_name}\t{joined}");
            match ipc::ask(&sock, &msg, Duration::from_secs(3)) {
                ipc::AskResult::Reply(r) if r.starts_with("OK ") => return,
                ipc::AskResult::Reply(r) => {
                    eprintln!("thanksos-explorer: {r}");
                    std::process::exit(1);
                }
                _ => {
                    eprintln!("thanksos-explorer: the Explorer is not running");
                    std::process::exit(1);
                }
            }
        }
    }

    let is_quit = flag_args.iter().any(|a| a == "--quit");
    let is_force = flag_args.iter().any(|a| a == "--force");
    let is_daemon = flag_args.iter().any(|a| a == "--daemon" || a == "--background");
    let is_standalone = flag_args.iter().any(|a| a == "--standalone");
    let cli_native_frame = flag_args.iter().any(|a| a == "--native-frame");
    let cli_select = flag_args.iter().any(|a| a == "--select");
    let cli_options_tab: Option<String> = flag_args
        .iter()
        .position(|a| a == "--options")
        .map(|i| {
            flag_args
                .get(i + 1)
                .filter(|s| !s.starts_with("--"))
                .cloned()
                .unwrap_or_else(|| "general".into())
        });
    let cli_startup_action = startup_action_for(flag_args);
    let target_arg = resolve_cli_target(flag_args, post_dash_args, cli_options_tab.as_deref());

    if is_quit {
        let msg = if is_force { "QUIT\tforce" } else { "QUIT" };
        let _ = ipc::ask(&sock, msg, Duration::from_secs(2));
        return;
    }

    // Hand over to a hidden --daemon instance unless --standalone or --daemon.
    // If an existing window is already visible (e.g. Downloads), it replies NEW_WINDOW
    // so launching My PC / Computer / another folder always opens a fresh Explorer window.
    let mut open_as_new_window = false;
    if !is_daemon && !is_standalone {
        let msg = build_cli_ipc_msg(cli_startup_action, cli_select, &target_arg);
        if let ipc::AskResult::Reply(r) = ipc::ask(&sock, &msg, Duration::from_secs(2)) {
            if r.starts_with("OK") {
                return;
            }
            if r == "NEW_WINDOW" {
                open_as_new_window = true;
            }
        }
    }

    let mut cfg = ExplorerConfig::load();
    if cli_native_frame {
        cfg.native_frame = true;
    }

    // Connect X11
    let (conn, screen_num) = match RustConnection::connect(None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{APP}: cannot connect to the X display: {e}");
            std::process::exit(1);
        }
    };
    let geom_store = WindowGeomStore::for_app(APP).ok();
    let fallback_scale = detect_scale_strict(Some(&conn), screen_num);
    let place_hint = geom_store
        .as_ref()
        .and_then(|s| s.load("main", fallback_scale))
        .map(|g| (g.x + g.w as i32 / 2, g.y + g.h as i32 / 2));
    let mut scale = WindowScale::guess(&conn, screen_num, place_hint);
    let mut pkeys = PhysicalKeys::from_connection(&conn);
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    let mut text = TextEngine::new(None).expect("TextEngine");
    let apply_fonts = |te: &mut TextEngine| {
        te.set_mode(TextMode::from(theme::font_smoothing()));
    };
    apply_fonts(&mut text);

    let _ = i18n::reload_active_locale();
    let mut pal = ExplorerPalette::live();
    let mut frames = theme_pal::read_frames_settings();
    let mut icons = ExplorerIcons::new(&cfg.folder_icons);

    // Instance lock + Unix IPC server (when not standalone and not a secondary window)
    let _inst_lock: Option<InstanceLock> = if !is_standalone && !open_as_new_window {
        let lp = sock.with_extension("lock");
        InstanceLock::acquire_at(&lp, Duration::from_millis(50)).ok().flatten()
    } else {
        None
    };
    let mut server: Option<LineServer> =
        if !is_standalone && !open_as_new_window && _inst_lock.is_some() {
            LineServer::bind(&sock).ok().flatten()
        } else {
            None
        };

    // Window Geometry Store (drift-free outer coords)
    let default_w = render::sp(DEFAULT_W_LOG, scale) as u32;
    let default_h = render::sp(DEFAULT_H_LOG, scale) as u32;
    let min_w = render::sp(520, scale) as u32;
    let min_h = render::sp(360, scale) as u32;
    let saved = geom_store
        .as_ref()
        .and_then(|s| s.load("main", scale))
        .unwrap_or_else(|| SavedGeom::new(120, 80, default_w, default_h, false, scale));
    let (wx, wy, ww, wh) = window_geom::clamp_client_to_workarea(
        &conn,
        screen_num,
        saved.x,
        saved.y,
        saved.w.max(min_w),
        saved.h.max(min_h),
        min_w,
        min_h,
    );

    let zfw = window_geom::create_zero_flicker_window(
        &conn,
        screen_num,
        wx,
        wy,
        ww,
        wh,
        min_w,
        min_h,
        None,
        EventMask::EXPOSURE
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::PROPERTY_CHANGE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::ENTER_WINDOW
            | EventMask::LEAVE_WINDOW
            | EventMask::FOCUS_CHANGE,
    )
    .expect("create zero-flicker explorer window");
    let win = zfw.window;
    let gc = zfw.gc;
    let depth = zfw.depth;
    let wm_delete = zfw.wm_delete_window;

    if !cfg.native_frame {
        set_motif_borderless(&conn, win);
    }
    window_geom::set_wm_class(&conn, win, "thanksos-explorer", "ThanksOSExplorer");
    let mut win_scale = WindowScale::attach(&conn, root, win, scale);

    let mut cursors = CursorManager::new(&conn, screen_num, scale);
    let mut wheel = WheelCoalescer::new();
    let mut clipboard = ClipboardManager::new(&conn).expect("ClipboardManager");
    let mut xdnd = XdndTarget::new(&conn).expect("XdndTarget");
    // Where an external drag was last over the window (window coordinates), for drops on folder rows
    let mut xdnd_over: Option<(i32, i32)> = None;
    let _ = xdnd.advertise(&conn, win);
    let mut xdnd_source = XdndSource::new(&conn).expect("XdndSource");

    // Watch shell theme.json, fonts.json, and locale.json for live reload + active folder inotify watcher
    let mut watcher = FileWatcher::new(&[
        paths::shell_file("theme.json"),
        paths::shell_file("fonts.json"),
        i18n::locale_file(),
        thanksos_common_rs::icon_loader::active_theme_pointer(),
        thanksos_common_rs::assets::icons_file(),
    ])
    .ok();
    let mut dir_watcher = DirWatcher::new().ok();

    // Background async deep-search channel (monotonic generation counter, zero UI blocking)
    let (search_tx, search_rx) = mpsc::channel::<(u64, usize, Location, Vec<DirEntryItem>)>();
    let mut search_gen: u64 = 0;
    let mut search_loading = false;

    // Discover drives & kick off background reconnect for SMB mappings with reconnect=true
    let (mut local_drives, mut net_drives) = refresh_drives(&mut cfg);
    let reconnect_done = netmap::spawn_startup_reconnect(&cfg.mapped);
    let mut reconnect_reaped = false;

    // Initial tab(s): honor `cfg.restore_session` when no explicit CLI target was given,
    // otherwise honor `cfg.open_to` ("this_pc" vs "quick_access").
    let mut tabs: Vec<ExplorerTab> = Vec::new();
    let mut active_tab: usize = 0;

    if target_arg.is_empty() && !is_daemon && !open_as_new_window && cfg.restore_session {
        if let Some(cfg_dir) = config_path().parent() {
            if let Some((saved_specs, saved_active)) = fs_ops::load_session_tabs(cfg_dir) {
                for spec in saved_specs {
                    let (loc, _) = parse_target_with_drives(&spec, false, &local_drives, &net_drives);
                    let mut t = ExplorerTab::new(
                        loc,
                        cfg.show_hidden,
                        cfg.default_view,
                        SortBy::Name,
                        false,
                        cfg.folders_first,
                    );
                    t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                    apply_saved_folder_pref(&mut t, cfg.folders_first);
                    tabs.push(t);
                }
                if !tabs.is_empty() {
                    active_tab = saved_active.min(tabs.len() - 1);
                }
            }
        }
    }

    if tabs.is_empty() {
        let (init_loc, init_sel) = if target_arg.is_empty() && !is_daemon {
            if cfg.open_to == "quick_access" {
                (Location::QuickAccess, None)
            } else {
                (Location::ThisPc, None)
            }
        } else if target_arg.is_empty() {
            (Location::Dir(paths::home_dir()), None)
        } else {
            parse_target_with_drives(&target_arg, cli_select, &local_drives, &net_drives)
        };
        let mut first_tab = ExplorerTab::new(
            init_loc,
            cfg.show_hidden,
            cfg.default_view,
            SortBy::Name,
            false,
            cfg.folders_first,
        );
        apply_saved_folder_pref(&mut first_tab, cfg.folders_first);
        if let Some(sel_p) = init_sel {
            if let Some(idx) = first_tab.entries.iter().position(|e| e.path == sel_p) {
                first_tab.selected.insert(idx);
            }
        }
        tabs.push(first_tab);
    }

    if let Some(ref mut dw) = dir_watcher {
        dw.watch(tabs[active_tab].loc.as_dir().map(|p| p.as_path()));
    }
    window_geom::set_window_title(
        &conn,
        win,
        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
    );

    let mut closed_tabs: Vec<Location> = Vec::new();
    let mut details_pane_state = panels_ui::DetailsPaneState::new(cfg.details_pane);
    let mut dual_pane = false;
    let mut secondary_tab: Option<ExplorerTab> = None;
    let mut active_pane: usize = 0;
    let mut ntfs_cache: HashMap<PathBuf, Option<panels_ui::NtfsBannerInfo>> = HashMap::new();
    let mut ntfs_probing: HashSet<PathBuf> = HashSet::new();
    let mut ntfs_dismissed: HashSet<PathBuf> = HashSet::new();
    let mut ntfs_rxs: Vec<mpsc::Receiver<(PathBuf, Option<panels_ui::NtfsBannerInfo>)>> = Vec::new();
    let mut pending_startup_options = cli_options_tab;
    let mut pending_startup_action = cli_startup_action;

    // UI interactive state
    let mut cur_w = ww;
    let mut cur_h = wh;
    // Cached `_NET_WM_STATE` maximize state updated on `PropertyNotify` (zero per-frame round-trips).
    let radius_atom = thanksos_ui::shape::wm_radius_atom(&conn, root);
    let mut window_radius = 0;
    let wm_atoms = WmStateAtoms::intern(&conn);
    let mut win_maximized = wm_atoms
        .as_ref()
        .is_some_and(|a| a.query_maximized(&conn, win));
    let mut visible = !is_daemon;
    let mut active_window = true;
    let mut hover_id: Option<String> = None;
    let mut open_menu_tab: Option<String> = None;
    let mut selected_drive_key: Option<String> = None;
    let mut cut_paths: HashSet<PathBuf> = HashSet::new();
    let mut clip_files: Vec<PathBuf> = Vec::new();
    let mut clip_is_cut = false;
    let mut qa_expanded = true;
    let mut pc_expanded = true;
    let mut addr_editing = false;
    let mut addr_edit = LineEditState::default();
    let mut dragging_addr_sel = false;
    let mut search_focused = false;
    let mut search_edit = LineEditState::default();
    let mut dragging_search_sel = false;
    let mut inline_rename: Option<InlineRename> = None;
    let mut dragging_rename_sel = false;
    let mut rename_click_streak: Option<(Instant, usize, u8)> = None;
    let mut type_ahead_buf = String::new();
    let mut type_ahead_ts: Option<Instant> = None;
    let mut undo_stack = UndoStack::default();
    let mut active_jobs: Vec<Arc<FileJobHandle>> = Vec::new();
    let mut pending_extract_open: Vec<(Arc<FileJobHandle>, PathBuf)> = Vec::new();
    let mut archive_jobs: Vec<ArchiveJob> = Vec::new();
    let mut status_notice: Option<(String, Instant)> = None;
    // XKB-aware connection: the active layout group reaches key states (bits 13-14), so typing
    // follows the US / Ukrainian switch; keymap changes then arrive as XKB events, not MappingNotify.
    let xkb_event = xkb::enable_xkb_text_input(&conn);
    let mut xkb_text = XkbTextDecoder::from_connection(&conn);

    // Drag & scroll states (splitter resize, column resize, zoom slider, scrollbars, rubber-band, slow-click rename)
    let mut nav_scroll: i32 = 0;
    let mut dragging_splitter = false;
    let mut dragging_col: Option<(usize, i32, i32)> = None;
    let mut dragging_zoom = false;
    let mut dragging_nav_scroll = false;
    let mut dragging_content_scroll = false;
    let mut nav_sb_grab: Option<i32> = None;
    let mut content_sb_grab: Option<i32> = None;
    let mut pane2_sb_grab: Option<i32> = None;
    let mut rubber_origin: Option<(i32, i32)> = None;
    let mut rubber_band: Option<(i32, i32, i32, i32)> = None;
    let mut rubber_base_sel: Option<HashSet<usize>> = None;
    let mut armed_btn: Option<(u8, String)> = None;
    let mut search_debounce: Option<(Instant, usize, bool)> = None;
    let mut file_drag: Option<PendingFileDrag> = None;
    let mut archive_stage: Option<ArchiveDragStage> = None;
    let (stage_wake_rx, stage_wake_tx) = UnixStream::pair().expect("archive drag wake pipe");
    let _ = stage_wake_rx.set_nonblocking(true);
    let _ = stage_wake_tx.set_nonblocking(true);
    let mut drag_ghost = FileDragGhost::new();
    let mut last_click: Option<(String, Instant)> = None;
    // Frameless caption: drag-to-move armed on press, double-click toggles maximize.
    let mut caption = titlebar::CaptionState::default();
    let mut focus_gained_at: Option<Instant> = None;
    let mut pending_slow_rename: Option<PendingSlowRename> = None;
    let mut quick_look: Option<quicklook::QuickLookState> = None;
    let mut quick_look_cache = quicklook::QuickLookCache::default();
    let mut ql_sb_grab: Option<i32> = None;
    let mut autoscroll: Option<MiddleAutoscroll> = None;

    let mut surf = ShmSurface::new(&conn);
    surf.enable_double_buffer(&conn);
    let mut layout = LayoutOutput::default();

    let mut need_redraw = visible;
    let mut mapped = false;

    // Paint initial frame BEFORE map_window (zero flash!)
    if visible {
        surf.ensure_size(&conn, cur_w, cur_h);
        let _ = surf.sync_before_draw(&conn);
        let st = RenderState {
            tabs: &tabs,
            active_tab,
            pins: &cfg.pins,
            local_drives: &local_drives,
            net_drives: &net_drives,
            collapsed_groups: &cfg.collapsed_groups,
            nav_visible: cfg.nav_visible,
            nav_width_log: cfg.nav_width,
            nav_scroll,
            col_widths_log: cfg.col_widths,
            native_frame: cfg.native_frame,
            maximized: win_maximized,
            active_window,
            frames: &frames,
            hover_id: hover_id.as_deref(),
            open_menu_tab: open_menu_tab.as_deref(),
            selected_drive_key: selected_drive_key.as_deref(),
            cut_paths: &cut_paths,
            show_ext: cfg.show_ext,
            folder_previews: cfg.folder_previews,
            qa_expanded,
            pc_expanded,
            addr_editing,
            addr_edit: &addr_edit,
            search_focused,
            search_edit: &search_edit,
            search_loading,
            quick_filter_open: tabs[active_tab].quick_filter_open,
            quick_filter: &tabs[active_tab].quick_filter,
            type_ahead_badge: None,
            inline_rename: inline_rename.as_ref(),
            dragging_zoom,
            dragging_nav_scroll,
            dragging_content_scroll,
            rubber_band,
            status_notice: None,
            show_col_tags: cfg.show_col_tags,
            show_col_rating: cfg.show_col_rating,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
            details_pane: Some(&details_pane_state),
            secondary_tab: secondary_tab.as_ref(),
            active_pane,
            ntfs_banner: None,
            quick_look: quick_look.as_ref(),
            autoscroll_anchor: None,
        };
        layout = render::render_window(&mut surf, &mut text, &mut icons, &pal, scale, &st, window_radius);
        let _ = surf.present_async(&conn, win, gc, depth);
        let _ = conn.map_window(win);
        let _ = surf.present_and_swap(&conn, win, gc, depth);
        let _ = conn.flush();
        mapped = true;
        need_redraw = false;
    }

    let mut last_drive_refresh = Instant::now();

    // Helper closure to execute menu / hotkey action IDs
    let mut pending_actions: Vec<String> = Vec::new();
    let mut pending_menu_open: Option<(usize, i32, i32)> = None;
    let mut pending_ctx_menu: Option<PendingCtxMenu> = None;
    let mut pending_drive_ctx: Option<DriveInfo> = None;
    // Folder text the next `Map Network Drive` dialog starts with (`Map as drive...`)
    let mut map_prefill: Option<String> = None;
    let mut pending_ctx_paths: Option<Vec<PathBuf>> = None;
    let mut pending_ctx_default_keys: Vec<String> = Vec::new();
    let mut pending_ipc_props: Option<Vec<PathBuf>> = None;

    // Event taken off the X11 queue right before sleeping; handled first on the next pass.
    let mut carry_ev: Option<Event> = None;

    // Main Event Loop (poll on X11 fd + IPC fd + inotify fds)
    while !STOP.load(Ordering::SeqCst) {
        // Start an armed slow-click rename once the double-click window has passed untouched
        if let Some(p) = pending_slow_rename.as_ref() {
            let now = Instant::now();
            if now >= p.due {
                let p = pending_slow_rename.take().expect("checked above");
                let tab = &tabs[active_tab];
                if inline_rename.is_none()
                    && file_drag.is_none()
                    && p.ready(now, active_tab, tab, active_window)
                {
                    if let Some(ent) = tab.entries.get(p.idx) {
                        inline_rename = Some(InlineRename::start(p.idx, &ent.name, ent.is_dir));
                        last_click = None;
                        need_redraw = true;
                    }
                }
            }
        }

        // Fire debounced recursive search once the 200 ms typing pause elapses
        if let Some((due, ti, deep)) = search_debounce {
            if Instant::now() >= due {
                search_debounce = None;
                if ti < tabs.len() {
                    dispatch_tab_search_async(
                        &mut tabs[ti],
                        ti,
                        deep,
                        &cfg,
                        &local_drives,
                        &net_drives,
                        &mut search_gen,
                        &search_tx,
                        &mut search_loading,
                    );
                    if ti == active_tab {
                        window_geom::set_window_title(
                            &conn,
                            win,
                            &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                        );
                    }
                    need_redraw = true;
                }
            }
        }

        // Poll async see-through folder & media thumbnail workers (non-blocking)
        if icons.poll_folder_thumbs() {
            need_redraw = true;
        }

        // Expire any deferred XDND drop waiting on XdndStatus after 250 ms.
        xdnd_source.poll_pending_drop(&conn);

        // Drain async archive drag-out wake pipe & complete activation off the pointer-grab thread
        let mut wake_buf = [0u8; 64];
        while (&stage_wake_rx).read(&mut wake_buf).unwrap_or(0) > 0 {}
        if let Some(res) = archive_stage.as_ref().and_then(|st| st.rx.try_recv().ok()) {
            let st = archive_stage.take().expect("checked above");
            match res {
                Ok(done) if !done.top.is_empty() => {
                    if let Some(ref mut drag) = file_drag {
                        if drag.staging {
                            drag.paths = done.top;
                            drag.staged = true;
                            drag.staging = false;
                            let drag_ctx = FileDragCtx {
                                screen_num,
                                root,
                                depth,
                                cur_w,
                                cur_h,
                                text: &mut text,
                                icons: &mut icons,
                                pal: &pal,
                                file_drag: &mut file_drag,
                                archive_stage: &mut archive_stage,
                                stage_wake_tx: &stage_wake_tx,
                                drag_ghost: &mut drag_ghost,
                                xdnd_source: &mut xdnd_source,
                            };
                            if let Some(ref mut drag_mut) = *drag_ctx.file_drag {
                                begin_active_file_drag(
                                    &conn,
                                    drag_ctx.root,
                                    win,
                                    &mut cursors,
                                    scale,
                                    drag_mut,
                                    drag_ctx.screen_num,
                                    drag_ctx.depth,
                                    drag_ctx.text,
                                    drag_ctx.icons,
                                    drag_ctx.pal,
                                    drag_ctx.drag_ghost,
                                    drag_ctx.xdnd_source,
                                    st.last_rx,
                                    st.last_ry,
                                    st.last_mtime,
                                );
                            }
                            need_redraw = true;
                        }
                    }
                }
                res => {
                    let why = res
                        .err()
                        .unwrap_or_else(|| "Nothing could be taken out of the archive".into());
                    status_notice = Some((why, Instant::now()));
                    file_drag = None;
                    cursors.set(&conn, win, CursorKind::Arrow);
                    need_redraw = true;
                }
            }
        }

        // Poll background deep-search results (non-blocking, monotonic search_gen)
        while let Ok((gen_id, t_idx, expected_loc, results)) = search_rx.try_recv() {
            if gen_id == search_gen {
                search_loading = false;
                if let Some(t) = tabs.get_mut(t_idx) {
                    if t.loc == expected_loc {
                        t.entries = results;
                        t.apply_filter();
                        t.deep_search_active = true;
                        need_redraw = true;
                    }
                }
            }
        }

        // Keep active-directory inotify watcher synchronized & handle 150ms debounced reloads
        if let Some(ref mut dw) = dir_watcher {
            dw.watch(tabs[active_tab].loc.as_dir().map(|p| p.as_path()));
            dw.poll_events();
            if dw.take_debounced(Duration::from_millis(150)) {
                let prev_scroll = tabs[active_tab].scroll;
                tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                tabs[active_tab].scroll = prev_scroll;
                need_redraw = true;
            }
        }

        // LAN discovery results (hosts / shares) arrived on the background thread
        if netdisc::take_wake() {
            for t in tabs.iter_mut().chain(secondary_tab.as_mut()) {
                if matches!(t.loc, Location::Network | Location::NetworkHost(_)) {
                    let prev_scroll = t.scroll;
                    t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                    t.scroll = prev_scroll;
                    need_redraw = true;
                }
            }
        }

        // Archives that were still being read when they were opened
        for t in tabs.iter_mut().chain(secondary_tab.as_mut()) {
            need_redraw |= t.poll_archive(cfg.show_hidden, cfg.folders_first);
        }
        if let Some(ref mut ql) = quick_look {
            if ql.poll_pending_archive() {
                need_redraw = true;
            }
        }

        // Finished extractions from inside archives
        let mut still_running = Vec::new();
        for job in archive_jobs.drain(..) {
            let Some(result) = job.take_result() else {
                still_running.push(job);
                continue;
            };
            need_redraw = true;
            if job.task.writes() {
                // Every view of the changed archive shows its new content
                archive_fs::forget_index(&job.archive);
                for t in tabs.iter_mut().chain(secondary_tab.as_mut()) {
                    if t.loc.as_archive().is_some_and(|(a, _)| *a == job.archive) {
                        t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                    }
                }
            }
            let note = match result {
                None => Some("Cancelled".to_string()),
                Some(Err(e)) => Some(e),
                Some(Ok(done)) => match &job.task {
                    ArchiveTask::Add { sources, cut, .. } => {
                        let added: Vec<String> = done.top.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        select_in_archive_views(&mut tabs, secondary_tab.as_mut(), &job.archive, &added);
                        if *cut {
                            // A move into the archive: the originals go to the Recycle Bin
                            let originals: Vec<PathBuf> =
                                sources.iter().filter(|p| !fs_ops::fenced_out(p)).cloned().collect();
                            // Their data is in the archive now: originals without a Recycle Bin
                            // (network shares, ...) are deleted, the rest go to the Recycle Bin.
                            let (gone, binned): (Vec<PathBuf>, Vec<PathBuf>) = originals
                                .into_iter()
                                .partition(|p| fs_ops::should_immediate_delete(p, &cfg.trash_limits));
                            if !binned.is_empty() {
                                active_jobs.push(fs_ops::start_file_job(JobKind::Trash, binned, fs_ops::trash_root()));
                            }
                            if !gone.is_empty() {
                                active_jobs.push(fs_ops::start_file_job(JobKind::Delete, gone, PathBuf::new()));
                            }
                            clip_files.clear();
                            clip_is_cut = false;
                            cut_paths.clear();
                        }
                        Some(format!("Added {} item(s) to {}", done.files, file_name_of(&job.archive)))
                    }
                    ArchiveTask::Delete => Some(format!("Deleted {} item(s) from {}", done.files, file_name_of(&job.archive))),
                    ArchiveTask::NewFolder(_) => {
                        let made: Vec<String> = done.top.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        select_in_archive_views(&mut tabs, secondary_tab.as_mut(), &job.archive, &made);
                        // Name it right away, as in any folder
                        let tab = &tabs[active_tab];
                        if tab.loc.as_archive().is_some_and(|(a, _)| *a == job.archive) && tab.selected.len() == 1 {
                            if let Some(idx) = tab.selected.iter().next().copied() {
                                if let Some(e) = tab.entries.get(idx) {
                                    inline_rename = Some(InlineRename::start(idx, &e.name, e.is_dir));
                                    last_click = None;
                                }
                            }
                        }
                        None
                    }
                    ArchiveTask::ExtractTo(dest) => {
                        undo_stack.push(UndoAction::Copy { created: done.top.clone() });
                        Some(archive_job_note(&done, &format!("Extracted to {}", dest.display())))
                    }
                    ArchiveTask::Copy => {
                        if active_jobs.is_empty() {
                            clip_files.first().into_iter().for_each(|old| archive_fs::discard_clipboard_stage(old));
                        }
                        clipboard.set_file_uris(&conn, win, fs_ops::paths_to_uri_list(&done.top), false);
                        let note = archive_job_note(&done, &format!("Copied {} item(s)", done.top.len()));
                        clip_files = done.top;
                        clip_is_cut = false;
                        cut_paths.clear();
                        Some(note)
                    }
                    ArchiveTask::Open => {
                        let (file, member) = (&done.top[0], &job.members[0]);
                        if !archive_fs::is_browsable_archive(file) {
                            let mut repaint_arc = || {
                                repaint_front_buffer(&surf, &conn, win, gc, depth);
                            };
                            open_explorer_file(
                                file,
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &mut icons,
                                &pal,
                                scale,
                                &mut status_notice,
                                &mut repaint_arc,
                            );
                        } else if let Some(t) = tabs
                            .get_mut(active_tab)
                            .into_iter()
                            .chain(secondary_tab.as_mut())
                            .find(|t| t.loc.as_archive().is_some_and(|(a, _)| *a == job.archive))
                        {
                            // An archive inside the archive: go on browsing
                            archive_fs::register_nested(file, &job.archive, member);
                            t.navigate_with_mapped(
                                Location::Archive { archive_path: file.clone(), inner_dir: String::new() },
                                cfg.show_hidden,
                                cfg.default_view,
                                cfg.folders_first,
                                true,
                                &cfg.mapped,
                            );
                            window_geom::set_window_title(
                                &conn,
                                win,
                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                            );
                        }
                        None
                    }
                },
            };
            if let Some(note) = note {
                status_notice = Some((note, Instant::now()));
            }
        }
        archive_jobs = still_running;

        // Expire transient type-ahead prefix badge
        if let Some(ts) = type_ahead_ts {
            if ts.elapsed() >= Duration::from_millis(950) {
                type_ahead_buf.clear();
                type_ahead_ts = None;
                need_redraw = true;
            }
        }

        // Expire transient status bar notice
        if let Some((_, ts)) = status_notice {
            if ts.elapsed() >= Duration::from_secs(4) {
                status_notice = None;
                need_redraw = true;
            }
        }

        // Queue CLI `--options` modal on first tick after window maps
        if mapped {
            if let Some(tab_w) = pending_startup_options.take() {
                pending_actions.push(format!("open_options:{tab_w}"));
            }
            if let Some(action) = pending_startup_action.take() {
                pending_actions.push(action.to_string());
            }
        }

        // Poll Details / Preview Pane async folder stats & media metadata
        if details_pane_state.visible && details_pane_state.poll_async() {
            need_redraw = true;
        }

        // Poll non-blocking NTFS Fast Startup probe results
        ntfs_rxs.retain(|rx| match rx.try_recv() {
            Ok((mp, info)) => {
                ntfs_probing.remove(&mp);
                ntfs_cache.insert(mp, info);
                need_redraw = true;
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => false,
        });
        if let Some(cur_dir) = tabs[active_tab].loc.as_dir() {
            if let Some(mp) = fs_ops::is_ntfs_mount(cur_dir) {
                if !ntfs_cache.contains_key(&mp) && ntfs_probing.insert(mp.clone()) {
                    ntfs_rxs.push(panels_ui::probe_ntfs_state_async(mp));
                }
            }
        }

        // An archive job waiting on its zip-bomb question while no progress window is open.
        for j in &active_jobs {
            if j.pending_question().is_some() {
                let mut repaint_host = || {
                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                };
                dialogs_ui::answer_archive_question(&conn, screen_num, win, &mut text, &pal, scale, j, &mut repaint_host);
                need_redraw = true;
            }
        }

        // Reap finished background jobs + report errors visibly (with Busy Unlocker retry on EBUSY)!
        let mut jobs_finished = false;
        let mut collected_job_errors: Vec<String> = Vec::new();
        let mut duplicated: Vec<PathBuf> = Vec::new();
        let mut busy_retry_jobs: Vec<(JobKind, Vec<PathBuf>, PathBuf, String)> = Vec::new();
        active_jobs.retain(|j| {
            if j.active.load(Ordering::SeqCst) {
                true
            } else {
                jobs_finished = true;
                if let Ok(errs) = j.errors.lock() {
                    if !errs.is_empty() {
                        if matches!(j.kind, JobKind::Delete | JobKind::Trash | JobKind::Move)
                            && errs.iter().any(|e| panels_ui::is_busy_error(e))
                        {
                            busy_retry_jobs.push((
                                j.kind,
                                j.sources.clone(),
                                j.dest.clone(),
                                errs[0].clone(),
                            ));
                        } else {
                            collected_job_errors.extend(errs.iter().cloned());
                        }
                    }
                }
                match j.kind {
                    JobKind::Move => {
                        if let Ok(pairs) = j.moved_pairs.lock() {
                            if !pairs.is_empty() {
                                undo_stack.push(UndoAction::Move { pairs: pairs.clone() });
                            }
                        }
                        if clip_is_cut {
                            cut_paths.clear();
                            clip_files.clear();
                            clip_is_cut = false;
                        }
                    }
                    JobKind::Copy => {
                        if let Ok(created) = j.created.lock() {
                            if !created.is_empty() {
                                undo_stack.push(UndoAction::Copy { created: created.clone() });
                            }
                        }
                    }
                    JobKind::Duplicate => {
                        if let Ok(created) = j.created.lock() {
                            if !created.is_empty() {
                                undo_stack.push(UndoAction::Copy { created: created.clone() });
                                duplicated.extend(created.iter().cloned());
                            }
                        }
                    }
                    // Extraction never replaces anything here (name clashes keep both), so
                    // undoing it removes exactly what it made.
                    JobKind::Extract => {
                        if let Ok(created) = j.created.lock() {
                            if !created.is_empty() {
                                undo_stack.push(UndoAction::Copy { created: created.clone() });
                            }
                        }
                    }
                    JobKind::Trash => {
                        if let Ok(items) = j.trashed_items.lock() {
                            if !items.is_empty() {
                                undo_stack.push(UndoAction::Trash { items: items.clone() });
                            }
                        }
                    }
                    _ => {}
                }
                false
            }
        });
        for (kind, srcs, dest, err) in busy_retry_jobs {
            if let Some(first_src) = srcs.first() {
                let mut repaint_host = || {
                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                };
                if panels_ui::show_busy_unlocker_dialog(
                    &conn,
                    screen_num,
                    win,
                    &mut text,
                    &pal,
                    scale,
                    first_src,
                    &err,
                    &mut repaint_host,
                ) {
                    let j = fs_ops::start_file_job(kind, srcs.clone(), dest.clone());
                    wait_and_show_copy_dialog_if_active(
                        &conn,
                        screen_num,
                        win,
                        &mut text,
                        &pal,
                        scale,
                        kind,
                        &j,
                        &srcs,
                        &dest,
                        &mut repaint_host,
                    );
                    active_jobs.push(j);
                } else {
                    status_notice = Some((err, Instant::now()));
                }
                need_redraw = true;
            }
        }
        // Check if any Extract All job with "Show extracted files when complete" finished
        pending_extract_open.retain(|(jh, dest_dir)| {
            if jh.active.load(Ordering::SeqCst) {
                true
            } else {
                if dest_dir.is_dir() && jh.errors.lock().map(|e| e.is_empty()).unwrap_or(true) {
                    icons.cancel_pending_folder_thumbs();
                    tabs[active_tab].navigate_with_mapped(
                        Location::Dir(dest_dir.clone()),
                        cfg.show_hidden,
                        cfg.default_view,
                        cfg.folders_first,
                        true,
                        &cfg.mapped,
                    );
                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                    window_geom::set_window_title(
                        &conn,
                        win,
                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                    );
                    need_redraw = true;
                }
                false
            }
        });
        if jobs_finished {
            for t in &mut tabs {
                t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
            }
            if let Some(first_new) = duplicated.first() {
                // Search results are a fixed list: add the new files; then select the first one
                let tab = &mut tabs[active_tab];
                if tab.loc.is_search() {
                    for np in &duplicated {
                        if !tab.entries.iter().any(|e| &e.path == np) {
                            if let Some(ent) = fs_ops::entry_from_path(np) {
                                tab.entries.push(ent);
                            }
                        }
                    }
                    tab.sort_preserving_selection(cfg.folders_first);
                }
                if let Some(idx) = tab.entries.iter().position(|e| &e.path == first_new) {
                    tab.selected.clear();
                    tab.selected.insert(idx);
                    tab.anchor = Some(idx);
                }
                status_notice = Some((format!("Duplicated {} item(s)", duplicated.len()), Instant::now()));
            }
            if !collected_job_errors.is_empty() {
                status_notice = Some((
                    format!("Operation error: {}", collected_job_errors[0]),
                    Instant::now(),
                ));
                if visible && !fs_ops::is_automated_session() {
                    let mut repaint_host = || {
                        repaint_front_buffer(&surf, &conn, win, gc, depth);
                    };
                    dialogs_ui::show_error_dialog(
                        &conn,
                        screen_num,
                        win,
                        &mut text,
                        &pal,
                        scale,
                        i18n::tr("File Operation Error"),
                        i18n::tr("One or more items could not be processed:"),
                        &collected_job_errors,
                        &mut repaint_host,
                    );
                }
            }
            need_redraw = true;
        }

        // Open deferred IPC `PROPS\t<paths>` modal (e.g. D-Bus ShowItemProperties)
        if let Some(ipc_ps) = pending_ipc_props.take() {
            if !ipc_ps.is_empty() {
                let mut repaint_host = || {
                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                };
                let out = dialogs_ui::show_properties_dialog(
                    &conn,
                    screen_num,
                    win,
                    &mut text,
                    &mut icons,
                    &pal,
                    scale,
                    PropertiesTarget::Paths(&ipc_ps),
                    &local_drives,
                    &net_drives,
                    &mut repaint_host,
                );
                if out.renamed.is_some() || out.perms_changed {
                    tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                }
                need_redraw = true;
            }
        }

        // Reap startup SMB auto-reconnect completion once (non-blocking)
        if !reconnect_reaped {
            if let Some(ref flag) = reconnect_done {
                if flag.load(Ordering::Acquire) {
                    reconnect_reaped = true;
                    let (l, n) = refresh_drives(&mut cfg);
                    local_drives = l;
                    net_drives = n;
                    need_redraw = true;
                }
            }
        }

        // Periodic drive refresh (every 15s when visible & on This PC)
        if visible && last_drive_refresh.elapsed() >= DRIVE_REFRESH_EVERY {
            last_drive_refresh = Instant::now();
            if tabs[active_tab].loc == Location::ThisPc {
                let (l, n) = refresh_drives(&mut cfg);
                local_drives = l;
                net_drives = n;
                need_redraw = true;
            }
        }

        // Check inotify theme/fonts/locale changes
        if let Some(ref mut fw) = watcher {
            let evs = fw.drain_changes();
            if !evs.is_empty() {
                let _ = i18n::reload_active_locale();
                pal = ExplorerPalette::live();
                frames = theme_pal::read_frames_settings();
                apply_fonts(&mut text);
                window_geom::set_window_title(
                    &conn,
                    win,
                    &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                );
                need_redraw = true;
            }
        }

        // Handle IPC commands
        if let Some(ref mut srv) = server {
            srv.poll_once(|line, _pid| {
                let trimmed = line.trim();
                if trimmed == "PING" {
                    return Some("PONG".to_string());
                }
                if trimmed == "QUIT" || trimmed == "QUIT\tforce" {
                    if trimmed == "QUIT" && !active_jobs.is_empty() {
                        return Some(format!("ERR {} active file job(s) running", active_jobs.len()));
                    }
                    STOP.store(true, Ordering::SeqCst);
                    return Some("OK".to_string());
                }
                if trimmed == "HIDE" {
                    visible = false;
                    quick_look = None;
                    quick_look_cache.clear();
                    ql_sb_grab = None;
                    let _ = conn.unmap_window(win);
                    surf.release(&conn);
                    icons.clear_caches();
                    let _ = conn.flush();
                    shm_surface::trim_heap();
                    mapped = false;
                    return Some("OK".to_string());
                }
                if trimmed == "STATUS" {
                    let t = &tabs[active_tab];
                    let sel = t.selected_paths();
                    let cur_path = t.loc.as_dir().map(|p| p.display().to_string());
                    let st = json!({
                        "running": true,
                        "pid": std::process::id(),
                        "visible": visible,
                        "path": cur_path,
                        "address": t.loc.address_text(),
                        "location": t.loc.kind_str(),
                        "view": t.view.as_str(),
                        "tabs": tabs.len(),
                        "entries": t.entries.len(),
                        "filtered": t.filtered.len(),
                        "selection_count": sel.len(),
                        "quick_look_open": quick_look.is_some(),
                        "last_load_ms": t.last_load_ms,
                        "shm_bytes": if visible { (surf.width() as u64) * (surf.height() as u64) * 4 * if surf.is_double_buffered() { 2 } else { 1 } } else { 0 },
                        "theme": if pal.light { "light" } else { "dark" },
                        "windows": [{
                            "id": win,
                            "title": t.loc.title_with_drives(&local_drives, &net_drives),
                            "location": t.loc.kind_str(),
                            "path": cur_path,
                            "view": t.view.as_str(),
                            "tabs": tabs.len(),
                            "visible": visible,
                            "active": active_window,
                            "selection_count": sel.len(),
                        }],
                        "jobs": active_jobs.iter().map(|j| json!({
                            "mode": j.kind.mode_str(),
                            "dest": j.dest.display().to_string(),
                            "sources": j.sources.len(),
                            "running": j.active.load(Ordering::Relaxed),
                        })).collect::<Vec<_>>(),
                        "settings": cfg.settings_json(Some(t)),
                    });
                    return Some(st.to_string());
                }
                if let Some(rest) = trimmed.strip_prefix("GET ") {
                    let k = rest.trim();
                    let v = cfg.get_key_value(k, tabs.get(active_tab));
                    return Some(match v {
                        Some(val) => format!("OK {val}"),
                        None => format!("ERR unknown key {k}"),
                    });
                }
                if let Some(rest) = trimmed.strip_prefix("SETMANY ") {
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(rest.trim()) {
                        let mut applied = Map::new();
                        let mut any_reload = false;
                        let mut any_drives = false;
                        for (k, val) in map {
                            match cfg.set_key_value(&k, &val, &mut tabs, active_tab, true) {
                                Ok((_, rel, drv, fset)) => {
                                    any_reload |= rel;
                                    any_drives |= drv;
                                    if let Some(s) = fset {
                                        icons.set_folder_set(&s);
                                    }
                                    if let Some(cur_v) = cfg.get_key_value(&k, tabs.get(active_tab)) {
                                        applied.insert(k, cur_v);
                                    }
                                }
                                Err(e) => return Some(format!("ERR {k}: {e}")),
                            }
                        }
                        if any_drives {
                            let (l, n) = refresh_drives(&mut cfg);
                            local_drives = l;
                            net_drives = n;
                        }
                        if any_reload {
                            for t in &mut tabs {
                                t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                            }
                        }
                        need_redraw = true;
                        return Some(format!("OK {}", Value::Object(applied)));
                    }
                    return Some("ERR bad SETMANY".to_string());
                }
                if let Some(rest) = trimmed.strip_prefix("SET ") {
                    if let Some((k, raw_v)) = rest.split_once(' ') {
                        if let Ok(parsed) = serde_json::from_str::<Value>(raw_v.trim()) {
                            return Some(match cfg.set_key_value(k, &parsed, &mut tabs, active_tab, true) {
                                Ok((reply, rel, drv, fset)) => {
                                    if let Some(s) = fset {
                                        icons.set_folder_set(&s);
                                    }
                                    if drv {
                                        let (l, n) = refresh_drives(&mut cfg);
                                        local_drives = l;
                                        net_drives = n;
                                    }
                                    if rel {
                                        for t in &mut tabs {
                                            t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                        }
                                    }
                                    need_redraw = true;
                                    format!("OK {reply}")
                                }
                                Err(e) => format!("ERR {e}"),
                            });
                        }
                    }
                    return Some("ERR bad SET".to_string());
                }
                if trimmed == "NAV_UP" {
                    pending_actions.push("nav_up".into());
                    return Some("OK".to_string());
                }
                if let Some(rest) = trimmed
                    .strip_prefix("LAUNCH\t")
                    .or_else(|| trimmed.strip_prefix("LAUNCH "))
                    .or_else(|| (trimmed == "LAUNCH").then_some(""))
                {
                    match decide_ipc_launch(visible, rest, &cfg.open_to, &local_drives, &net_drives) {
                        LaunchIpcAction::SpawnNewWindow => {
                            return Some("NEW_WINDOW".to_string());
                        }
                        LaunchIpcAction::WakeHidden { loc, sel } => {
                            pending_ctx_paths = None;
                            pending_drive_ctx = None;
                            quick_look = None;
                            ql_sb_grab = None;
                            icons.cancel_pending_folder_thumbs();
                            tabs[active_tab].navigate_with_mapped(
                                loc,
                                cfg.show_hidden,
                                cfg.default_view,
                                cfg.folders_first,
                                true,
                                &cfg.mapped,
                            );
                            apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                            if let Some(sp) = sel {
                                if let Some(i) = tabs[active_tab].entries.iter().position(|e| e.path == sp) {
                                    tabs[active_tab].selected.clear();
                                    tabs[active_tab].selected.insert(i);
                                }
                            }
                            window_geom::set_window_title(
                                &conn,
                                win,
                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                            );
                            visible = true;
                            need_redraw = true;
                            window_geom::raise_and_activate(&conn, root, win);
                            return Some(format!("OK {}", tabs[active_tab].entries.len()));
                        }
                    }
                }
                if let Some(rest) = trimmed.strip_prefix("OPEN\t").or_else(|| trimmed.strip_prefix("OPEN ")) {
                    pending_ctx_paths = None;
                    pending_drive_ctx = None;
                    quick_look = None;
                    ql_sb_grab = None;
                    if rest.trim().is_empty() && visible {
                        // Already visible and asked to open with no specific path: stay on current folder and focus!
                        window_geom::raise_and_activate(&conn, root, win);
                        return Some(format!("OK {}", tabs[active_tab].entries.len()));
                    }
                    let (loc, sel) = parse_target_with_drives(rest, false, &local_drives, &net_drives);
                    icons.cancel_pending_folder_thumbs();
                    tabs[active_tab].navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                    if let Some(sp) = sel {
                        if let Some(i) = tabs[active_tab].entries.iter().position(|e| e.path == sp) {
                            tabs[active_tab].selected.clear();
                            tabs[active_tab].selected.insert(i);
                        }
                    }
                    window_geom::set_window_title(
                        &conn,
                        win,
                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                    );
                    visible = true;
                    need_redraw = true;
                    window_geom::raise_and_activate(&conn, root, win);
                    return Some(format!("OK {}", tabs[active_tab].entries.len()));
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS\t") {
                    let ps: Vec<PathBuf> = rest
                        .split(['\x1f', '\t'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            if let Some(after) = s.strip_prefix("file://") {
                                PathBuf::from(fs_ops::percent_decode_path(after))
                            } else {
                                PathBuf::from(s)
                            }
                        })
                        .collect();
                    if ps.is_empty() {
                        return Some("ERR needs PATH...".into());
                    }
                    let n = ps.len();
                    pending_ipc_props = Some(ps);
                    visible = true;
                    need_redraw = true;
                    window_geom::raise_and_activate(&conn, root, win);
                    return Some(format!("OK PROPS {n}"));
                }
                if let Some(action) = trimmed.strip_prefix("DIALOG\t") {
                    if !matches!(action, "map_network_drive" | "disconnect_network_drive") {
                        return Some("ERR unknown dialog".into());
                    }
                    // Opened once the window is mapped (it may be hidden right now)
                    pending_startup_action = Some(if action == "map_network_drive" {
                        "map_network_drive"
                    } else {
                        "disconnect_network_drive"
                    });
                    visible = true;
                    need_redraw = true;
                    window_geom::raise_and_activate(&conn, root, win);
                    return Some("OK DIALOG".into());
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:OPTIONS\t").or_else(|| (trimmed == "PROPS:OPTIONS").then_some("")) {
                    let tab_w = rest.trim();
                    if tab_w.is_empty() {
                        pending_actions.push("open_options".into());
                    } else {
                        pending_actions.push(format!("open_options:{tab_w}"));
                    }
                    visible = true;
                    need_redraw = true;
                    window_geom::raise_and_activate(&conn, root, win);
                    return Some("OK OPTIONS".into());
                }
                if trimmed == "PROPS:CFG" || trimmed.starts_with("PROPS:CFG\t") {
                    return Some(format!("OK {}", cfg.settings_json(tabs.get(active_tab))));
                }
                if let Some(rest) = trimmed.strip_prefix("FILTER") {
                    let q = rest.strip_prefix(' ').unwrap_or(rest);
                    tabs[active_tab].filter = q.to_string();
                    apply_tab_search(&mut tabs[active_tab], false, &cfg, &local_drives, &net_drives);
                    need_redraw = true;
                    return Some("OK".to_string());
                }
                if let Some(rest) = trimmed.strip_prefix("VIEW ") {
                    let vm = ViewMode::from_str(rest);
                    tabs[active_tab].view = vm;
                    need_redraw = true;
                    return Some("OK".to_string());
                }
                if let Some(rest) = trimmed.strip_prefix("SHOT ") {
                    let out_p = match validate_ipc_shot_path("SHOT", rest, paths::in_test()) {
                        Ok(p) => p,
                        Err(e) => return Some(format!("ERR {e}")),
                    };
                    // Pre-warm see-through folder previews synchronously so screenshots show crisp folder thumbs
                    let tcur = &tabs[active_tab];
                    let icon_log = tcur.view.icon_logical_px();
                    if cfg.folder_previews && icon_log >= 48 && tcur.loc.as_dir().is_some() {
                        let icon_px = render::sp(icon_log, scale) as u32;
                        for &idx in tcur.filtered.iter().take(24) {
                            if let Some(e) = tcur.entries.get(idx) {
                                if e.is_dir && e.icon_name == "folder" {
                                    let _ = icons.load_folder_preview_sync(&e.path, e.mtime, icon_px);
                                }
                            }
                        }
                    }
                    surf.ensure_size(&conn, cur_w, cur_h);
                    let _ = surf.sync_before_draw(&conn);
                    let st = RenderState {
                        tabs: &tabs,
                        active_tab,
                        pins: &cfg.pins,
                        local_drives: &local_drives,
                        net_drives: &net_drives,
                        collapsed_groups: &cfg.collapsed_groups,
                        nav_visible: cfg.nav_visible,
                        nav_width_log: cfg.nav_width,
                        nav_scroll,
                        col_widths_log: cfg.col_widths,
                        native_frame: cfg.native_frame,
                        maximized: false,
                        active_window,
                        frames: &frames,
                        hover_id: hover_id.as_deref(),
                        open_menu_tab: open_menu_tab.as_deref(),
                        selected_drive_key: selected_drive_key.as_deref(),
                        cut_paths: &cut_paths,
                        show_ext: cfg.show_ext,
                        folder_previews: cfg.folder_previews,
                        qa_expanded,
                        pc_expanded,
                        addr_editing,
                        addr_edit: &addr_edit,
                        search_focused,
                        search_edit: &search_edit,
                        search_loading,
                        quick_filter_open: tabs[active_tab].quick_filter_open,
                        quick_filter: &tabs[active_tab].quick_filter,
                        type_ahead_badge: (!type_ahead_buf.is_empty()).then_some(type_ahead_buf.as_str()),
                        inline_rename: inline_rename.as_ref(),
                        dragging_zoom,
                        dragging_nav_scroll,
                        dragging_content_scroll,
                        rubber_band,
                        status_notice: None,
                        show_col_tags: cfg.show_col_tags,
                        show_col_rating: cfg.show_col_rating,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
                        details_pane: Some(&details_pane_state),
                        secondary_tab: secondary_tab.as_ref(),
                        active_pane,
                        ntfs_banner: None,
                        quick_look: quick_look.as_ref(),
                        autoscroll_anchor: None,
                    };
                    layout = render::render_window(&mut surf, &mut text, &mut icons, &pal, scale, &st, window_radius);
                    let shot_res = save_surface_png(&surf, &out_p);
                    if visible && mapped {
                        let _ = surf.present_and_swap(&conn, win, gc, depth);
                    }
                    return Some(match shot_res {
                        Ok(()) => "OK".to_string(),
                        Err(e) => format!("ERR {e}"),
                    });
                }
                if let Some(rest) = trimmed.strip_prefix("MENU_SHOT ") {
                    let mut parts = rest.splitn(2, ' ');
                    let kind = parts.next().unwrap_or("file");
                    let out_p = match validate_ipc_shot_path(
                        "MENU_SHOT",
                        parts.next().unwrap_or(""),
                        paths::in_test(),
                    ) {
                        Ok(p) => p,
                        Err(e) => return Some(format!("ERR {e}")),
                    };
                    let items = match kind {
                        "drive" => {
                            let drv = local_drives
                                .iter()
                                .find(|d| d.key != "/" && d.kind != "os")
                                .or_else(|| local_drives.first())
                                .cloned();
                            match drv {
                                Some(d) => build_drive_context_menu(&d, &cfg, !clip_files.is_empty()),
                                None => build_this_pc_bg_menu(&cfg),
                            }
                        }
                        "bg" => {
                            let mut bg_tab = tabs[active_tab].clone();
                            bg_tab.selected.clear();
                            build_file_context_menu(&bg_tab, &cfg, !clip_files.is_empty(), &undo_stack)
                        }
                        "sidebar" => {
                            if let Some(pin) = cfg.pins.first() {
                                build_sidebar_pin_menu(0, pin, cfg.pins.len(), !clip_files.is_empty())
                            } else {
                                build_sidebar_special_menu("pc", &cfg, tabs[active_tab].loc.as_dir())
                            }
                        }
                        _ => build_file_context_menu(&tabs[active_tab], &cfg, !clip_files.is_empty(), &undo_stack),
                    };
                    return Some(match context_menu::save_menu_png_themed(
                        &conn,
                        &mut text,
                        &mut icons.loader,
                        &items,
                        Some(0),
                        scale,
                        Some(pal.light),
                        &out_p,
                    ) {
                        Ok(()) => "OK".to_string(),
                        Err(e) => format!("ERR {e}"),
                    });
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS_SHOT ") {
                    let mut parts = rest.splitn(2, ' ');
                    let _kind = parts.next().unwrap_or("drive");
                    let out_p = match validate_ipc_shot_path(
                        "PROPS_SHOT",
                        parts.next().unwrap_or(""),
                        paths::in_test(),
                    ) {
                        Ok(p) => p,
                        Err(e) => return Some(format!("ERR {e}")),
                    };
                    let drv = local_drives
                        .iter()
                        .find(|d| d.key != "/" && d.kind != "os" && d.total_bytes.is_some())
                        .or_else(|| local_drives.first())
                        .cloned();
                    let Some(drv) = drv else {
                        return Some("ERR no drive available".into());
                    };
                    return Some(match dialogs_ui::save_drive_properties_png(
                        &conn,
                        &mut text,
                        &mut icons,
                        &pal,
                        scale,
                        &drv,
                        &local_drives,
                        &out_p,
                    ) {
                        Ok(()) => "OK".to_string(),
                        Err(e) => format!("ERR {e}"),
                    });
                }
                if let Some(rest) = trimmed
                    .strip_prefix("PROPS:SET_LETTER\t")
                    .or_else(|| trimmed.strip_prefix("PROPS:LETTER\t"))
                {
                    let parts: Vec<&str> = rest.split('\x1f').collect();
                    if parts.len() < 2 {
                        return Some("ERR needs TARGET LETTER [swap]".into());
                    }
                    let target = parts[0];
                    let raw_l = parts[1];
                    let swap = parts.get(2).is_some_and(|s| *s == "swap" || *s == "1" || *s == "true");
                    let all: Vec<DriveInfo> = local_drives.iter().chain(net_drives.iter()).cloned().collect();
                    let letter_opt = if raw_l.trim().eq_ignore_ascii_case("none") || raw_l.trim() == "-" {
                        None
                    } else {
                        Some(raw_l)
                    };
                    return Some(match fs_ops::set_drive_letter(&mut cfg.letters, &all, target, letter_opt, swap) {
                        Ok(assigned) => {
                            let (l2, n2) = refresh_drives(&mut cfg);
                            local_drives = l2;
                            net_drives = n2;
                            cfg.save_letters(&local_drives, &net_drives);
                            window_geom::set_window_title(
                                &conn,
                                win,
                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                            );
                            need_redraw = true;
                            format!("OK {}", assigned.unwrap_or_else(|| "-".into()))
                        }
                        Err(e) => format!("ERR {e}"),
                    });
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:COPY\t") {
                    let ps: Vec<PathBuf> = rest.split('\x1f').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                    if ps.iter().any(|p| fs_ops::fenced_out(p)) {
                        return Some("ERR outside the test fence".into());
                    }
                    clip_files = ps.clone();
                    clip_is_cut = false;
                    cut_paths.clear();
                    clipboard.set_file_uris(&conn, win, fs_ops::paths_to_uri_list(&ps), false);
                    return Some(format!("OK COPY {}", ps.len()));
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:CUT\t") {
                    let ps: Vec<PathBuf> = rest.split('\x1f').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                    if ps.iter().any(|p| fs_ops::fenced_out(p)) {
                        return Some("ERR outside the test fence".into());
                    }
                    clip_files = ps.clone();
                    clip_is_cut = true;
                    cut_paths = ps.iter().cloned().collect();
                    clipboard.set_file_uris(&conn, win, fs_ops::paths_to_uri_list(&ps), true);
                    need_redraw = true;
                    return Some(format!("OK CUT {}", ps.len()));
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:PASTE\t") {
                    let dest = PathBuf::from(rest.trim());
                    if !dest.is_dir() || fs_ops::fenced_out(&dest) {
                        return Some("ERR invalid destination".into());
                    }
                    let Some((srcs, is_cut)) = read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win) else {
                        return Some("ERR clipboard holds no files".into());
                    };
                    let kind = if is_cut { JobKind::Move } else { JobKind::Copy };
                    let n = srcs.len();
                    let j = fs_ops::start_file_job(kind, srcs, dest);
                    active_jobs.push(j);
                    return Some(format!("OK PASTE {n}"));
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:COMPRESS\t") {
                    let parts: Vec<&str> = rest.split('\x1f').filter(|s| !s.is_empty()).collect();
                    if parts.len() < 2 {
                        return Some("ERR needs OUT.zip PATH...".into());
                    }
                    let out = PathBuf::from(parts[0]);
                    let srcs: Vec<PathBuf> = parts[1..].iter().map(PathBuf::from).collect();
                    if fs_ops::fenced_out(&out) || srcs.iter().any(|p| fs_ops::fenced_out(p)) {
                        return Some("ERR outside the test fence".into());
                    }
                    let j = fs_ops::start_file_job(JobKind::CompressZip, srcs.clone(), out);
                    active_jobs.push(j);
                    return Some(format!("OK COMPRESS {}", srcs.len()));
                }
                if let Some(rest) = trimmed.strip_prefix("PROPS:EXTRACT\t") {
                    let parts: Vec<&str> = rest.split('\x1f').filter(|s| !s.is_empty()).collect();
                    if parts.is_empty() {
                        return Some("ERR needs ARCHIVE [DEST]".into());
                    }
                    let arc = PathBuf::from(parts[0]);
                    let dest = parts
                        .get(1)
                        .map(PathBuf::from)
                        .unwrap_or_else(|| {
                            arc.parent()
                                .unwrap_or(Path::new("."))
                                .join(fs_ops::archive_stem(
                                    arc.file_name().and_then(|s| s.to_str()).unwrap_or("archive"),
                                ))
                        });
                    if fs_ops::fenced_out(&arc) || fs_ops::fenced_out(&dest) {
                        return Some("ERR outside the test fence".into());
                    }
                    let j = fs_ops::start_file_job(JobKind::Extract, vec![arc], dest);
                    active_jobs.push(j);
                    return Some("OK EXTRACT 1".into());
                }
                if trimmed == "PROPS:LETTERS" {
                    return Some(format!("OK LETTERS {}", fs_ops::drive_letter_table_json(&local_drives, &net_drives)));
                }
                Some("ERR unknown command".to_string())
            });
        }

        // Poll X11 events. MotionNotify is coalesced across the whole pass (exposure events do
        // not break the coalescing) and the pass is bounded so redraw/present always gets a turn.
        let mut motion: event_drain::MotionCoalescer<(i32, i32, i32, i32, u16, u32)> =
            event_drain::MotionCoalescer::new(event_drain::DRAIN_BUDGET);
        while !motion.budget_exhausted() {
            let ev = match carry_ev.take() {
                Some(ev) => ev,
                None => match conn.poll_for_event() {
                    Ok(Some(ev)) => ev,
                    _ => break,
                },
            };
            motion.count();
            if let Some(ch) = win_scale.on_event(&conn, &ev) {
                let old_scale = scale.max(0.5);
                scale = ch.new;
                let ratio = scale / old_scale;
                nav_scroll = ((nav_scroll as f32) * ratio).round().max(0.0) as i32;
                for t in &mut tabs {
                    t.scroll = ((t.scroll as f32) * ratio).round().max(0.0) as i32;
                }
                if let Some(ref mut st2) = secondary_tab {
                    st2.scroll = ((st2.scroll as f32) * ratio).round().max(0.0) as i32;
                }
                icons.clear_caches();
                quick_look_cache.clear();
                cursors.release(&conn);
                cursors = CursorManager::new(&conn, screen_num, scale);
                let mut hints = [0u32; 18];
                hints[0] = 1 << 4; // PMinSize
                hints[5] = render::sp(520, scale) as u32;
                hints[6] = render::sp(360, scale) as u32;
                let _ = conn.change_property32(
                    PropMode::REPLACE,
                    win,
                    AtomEnum::WM_NORMAL_HINTS,
                    AtomEnum::WM_SIZE_HINTS,
                    &hints,
                );
                hover_id = None;
                open_menu_tab = None;
                dragging_splitter = false;
                dragging_col = None;
                dragging_zoom = false;
                dragging_nav_scroll = false;
                dragging_content_scroll = false;
                nav_sb_grab = None;
                content_sb_grab = None;
                pane2_sb_grab = None;
                ql_sb_grab = None;
                rubber_origin = None;
                rubber_band = None;
                rubber_base_sel = None;
                armed_btn = None;
                dragging_addr_sel = false;
                dragging_search_sel = false;
                dragging_rename_sel = false;
                caption.release();
                autoscroll = None;
                need_redraw = true;
            }
            match ev {
                Event::MotionNotify(m) => {
                    // A held caption press becomes a window move only once the pointer really moves.
                    if caption.is_pending() {
                        if u16::from(m.state) & u16::from(x11rb::protocol::xproto::KeyButMask::BUTTON1) == 0 {
                            caption.release();
                        } else if let Some(anchor) = caption.motion(
                            m.root_x as i32,
                            m.root_y as i32,
                            render::sp(titlebar::CAPTION_DRAG_THRESHOLD_LOGICAL, scale),
                        ) {
                            send_wm_moveresize(&conn, root, win, anchor.rx, anchor.ry, 8);
                        }
                        continue;
                    }
                    motion.push_motion((
                        m.event_x as i32,
                        m.event_y as i32,
                        m.root_x as i32,
                        m.root_y as i32,
                        u16::from(m.state),
                        m.time,
                    ));
                }
                other => {
                    if let Some((mx, my, rx, ry, mstate, mtime)) = motion.before_event(&other) {
                        if dragging_search_sel {
                            if (mstate & 256) == 0 {
                                dragging_search_sel = false;
                            } else {
                                let ci = render::line_edit_cursor_from_x(
                                    &mut text,
                                    &search_edit.text,
                                    layout.search_text_x,
                                    layout.search_scroll_x,
                                    mx,
                                    scale,
                                );
                                if search_edit.cursor != ci {
                                    search_edit.cursor = ci;
                                    need_redraw = true;
                                }
                            }
                        } else if dragging_addr_sel {
                            if (mstate & 256) == 0 {
                                dragging_addr_sel = false;
                            } else {
                                let ci = render::line_edit_cursor_from_x(
                                    &mut text,
                                    &addr_edit.text,
                                    layout.addr_text_x,
                                    layout.addr_scroll_x,
                                    mx,
                                    scale,
                                );
                                if addr_edit.cursor != ci {
                                    addr_edit.cursor = ci;
                                    need_redraw = true;
                                }
                            }
                        } else {
                        let mut drag_ctx = FileDragCtx {
                            screen_num,
                            root,
                            depth,
                            cur_w,
                            cur_h,
                            text: &mut text,
                            icons: &mut icons,
                            pal: &pal,
                            file_drag: &mut file_drag,
                            archive_stage: &mut archive_stage,
                            stage_wake_tx: &stage_wake_tx,
                            drag_ghost: &mut drag_ghost,
                            xdnd_source: &mut xdnd_source,
                        };
                        handle_motion(
                            &conn,
                            win,
                            &mut cursors,
                            &layout,
                            mx,
                            my,
                            rx,
                            ry,
                            mstate,
                            mtime,
                            scale,
                            &mut cfg,
                            &mut hover_id,
                            &mut dragging_splitter,
                            &mut dragging_col,
                            &mut dragging_zoom,
                            &mut dragging_nav_scroll,
                            &mut dragging_content_scroll,
                            &mut nav_sb_grab,
                            &mut content_sb_grab,
                            &mut pane2_sb_grab,
                            &mut ql_sb_grab,
                            &mut quick_look,
                            &mut autoscroll,
                            &mut nav_scroll,
                            &mut rubber_origin,
                            &mut rubber_band,
                            &mut rubber_base_sel,
                            &mut drag_ctx,
                            &mut tabs[active_tab],
                            &mut secondary_tab,
                            &local_drives,
                            &net_drives,
                            dual_pane,
                            active_pane,
                            addr_editing,
                            &mut need_redraw,
                            win_maximized,
                        );
                        }
                    }
                    match other {
                        Event::Expose(e) => {
                            let frame_ready = mapped
                                && surf.width() == cur_w
                                && surf.height() == cur_h;
                            match event_drain::expose_action(
                                e.window,
                                (i32::from(e.x), i32::from(e.y), i32::from(e.width), i32::from(e.height)),
                                win,
                                drag_ghost.window(),
                                visible,
                                need_redraw,
                                frame_ready,
                            ) {
                                event_drain::ExposeAction::PresentRect { x, y, w, h } => {
                                    // The frame is already rendered: blit just the uncovered strip.
                                    let _ = surf.present_rect(&conn, win, gc, depth, x, y, w, h);
                                    if e.count == 0 {
                                        let _ = conn.flush();
                                    }
                                }
                                event_drain::ExposeAction::RepaintGhost => drag_ghost.repaint(&conn),
                                event_drain::ExposeAction::Redraw => need_redraw = true,
                                event_drain::ExposeAction::Ignore => {}
                            }
                        }
                        Event::ConfigureNotify(cn) if cn.window == win => {
                            let nw = (cn.width as u32).max(render::sp(400, scale) as u32);
                            let nh = (cn.height as u32).max(render::sp(300, scale) as u32);
                            if nw != cur_w || nh != cur_h {
                                cur_w = nw;
                                cur_h = nh;
                                need_redraw = true;
                            }
                        }
                        Event::PropertyNotify(pn) if pn.window == win => {
                            if Some(pn.atom) == radius_atom {
                                if let Some(v) = thanksos_common_rs::monitor_scale::read_cardinals(&conn, win, pn.atom, 1) {
                                    window_radius = v[0].min(cur_w.min(cur_h) / 2) as i32;
                                    need_redraw = true;
                                }
                            }
                            if xdnd.is_incr_active() {
                                if let Some(dropped) = xdnd.handle_property_notify(&conn, win, &pn) {
                                    apply_explorer_xdnd_drop(
                                        &conn,
                                        screen_num,
                                        win,
                                        gc,
                                        depth,
                                        &surf,
                                        &mut text,
                                        &pal,
                                        scale,
                                        dropped,
                                        xdnd_over.take(),
                                        &layout,
                                        &tabs,
                                        active_tab,
                                        secondary_tab.as_ref(),
                                        dual_pane,
                                        active_pane,
                                        &mut active_jobs,
                                        &mut archive_jobs,
                                        &mut status_notice,
                                    );
                                    need_redraw = true;
                                }
                            }
                            if wm_atoms.as_ref().is_some_and(|a| a.net_wm_state == pn.atom) {
                                if let Some(ref a) = wm_atoms {
                                    let next = a.query_maximized(&conn, win);
                                    if next != win_maximized {
                                        win_maximized = next;
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                        Event::FocusIn(_) => {
                            if !active_window {
                                // The click that brings the window back must never count as a
                                // second click on whatever was left selected.
                                focus_gained_at = Some(Instant::now());
                                last_click = None;
                            }
                            active_window = true;
                            need_redraw = true;
                        }
                        Event::FocusOut(_) => {
                            active_window = false;
                            caption.reset();
                            armed_btn = None;
                            dragging_search_sel = false;
                            dragging_addr_sel = false;
                            dragging_rename_sel = false;
                            rename_click_streak = None;
                            last_click = None;
                            pending_slow_rename = None;
                            if autoscroll.take().is_some() {
                                cursors.set(&conn, win, CursorKind::Arrow);
                            }
                            need_redraw = true;
                        }
                        Event::LeaveNotify(ln) => {
                            let mut dirty = hover_id.take().is_some();
                            if ln.mode == NotifyMode::GRAB {
                                armed_btn = None;
                                if autoscroll.take().is_some() {
                                    cursors.set(&conn, win, CursorKind::Arrow);
                                    dirty = true;
                                }
                                dirty |= cancel_active_drags(
                                    &conn,
                                    win,
                                    &mut cursors,
                                    &mut caption,
                                    &mut file_drag,
                                    &mut archive_stage,
                                    &mut drag_ghost,
                                    &mut xdnd_source,
                                    &mut dragging_splitter,
                                    &mut dragging_col,
                                    &mut dragging_zoom,
                                    &mut dragging_nav_scroll,
                                    &mut dragging_content_scroll,
                                    &mut nav_sb_grab,
                                    &mut content_sb_grab,
                                    &mut pane2_sb_grab,
                                    &mut ql_sb_grab,
                                    &mut rubber_origin,
                                    &mut rubber_band,
                                    &mut rubber_base_sel,
                                );
                            }
                            if dirty {
                                need_redraw = true;
                            }
                        }
                        Event::SelectionRequest(req) => {
                            if !xdnd_source.handle_selection_request(&conn, &req) {
                                clipboard.handle_selection_request(&conn, &req);
                            }
                        }
                        Event::SelectionClear(ev) => {
                            clipboard.handle_selection_clear(&ev);
                            if !clipboard.owns_clipboard() {
                                clip_files.clear();
                                if clip_is_cut || !cut_paths.is_empty() {
                                    cut_paths.clear();
                                    clip_is_cut = false;
                                    need_redraw = true;
                                }
                            }
                        }
                        Event::MappingNotify(_) => {
                            pkeys = PhysicalKeys::from_connection(&conn);
                            xkb_text = XkbTextDecoder::from_connection(&conn);
                        }
                        ref ev if thanksos_common_rs::xkb::is_keymap_change_event(ev, xkb_event) => {
                            pkeys = PhysicalKeys::from_connection(&conn);
                            xkb_text = XkbTextDecoder::from_connection(&conn);
                        }
                        Event::SelectionNotify(ev) => {
                            if let Some(dropped) = xdnd.handle_selection_notify(&conn, win, &ev) {
                                apply_explorer_xdnd_drop(
                                    &conn,
                                    screen_num,
                                    win,
                                    gc,
                                    depth,
                                    &surf,
                                    &mut text,
                                    &pal,
                                    scale,
                                    dropped,
                                    xdnd_over.take(),
                                    &layout,
                                    &tabs,
                                    active_tab,
                                    secondary_tab.as_ref(),
                                    dual_pane,
                                    active_pane,
                                    &mut active_jobs,
                                    &mut archive_jobs,
                                    &mut status_notice,
                                );
                                need_redraw = true;
                            }
                        }
                        Event::ClientMessage(cm) => {
                            if cm.window == win && cm.data.as_data32()[0] == wm_delete {
                                file_drag = None;
                                cancel_archive_drag_stage(&mut archive_stage);
                                quick_look = None;
                                quick_look_cache.clear();
                                ql_sb_grab = None;
                                drag_ghost.hide(&conn);
                                xdnd_source.cancel(&conn, win);
                                if is_daemon {
                                    visible = false;
                                    let _ = conn.unmap_window(win);
                                    surf.release(&conn);
                                    let _ = conn.flush();
                                    mapped = false;
                                } else {
                                    STOP.store(true, Ordering::SeqCst);
                                }
                            } else if xdnd_source.handle_client_message_with_conn(&conn, win, &cm) {
                                // XdndStatus (flushes coalesced pending_pos & finalizes pending_drop) / XdndFinished handled
                            } else {
                                if cm.type_ == xdnd.xdnd_position {
                                    let packed = cm.data.as_data32()[2];
                                    let (rx, ry) = ((packed >> 16) as u16 as i16, (packed & 0xffff) as u16 as i16);
                                    xdnd_over = conn
                                        .translate_coordinates(root, win, rx, ry)
                                        .ok()
                                        .and_then(|c| c.reply().ok())
                                        .map(|r| (r.dst_x as i32, r.dst_y as i32));
                                }
                                // SelectionNotify will deliver the dropped paths on DropRequested.
                                let _ = xdnd.handle_client_message(&conn, win, &cm);
                            }
                        }
                        Event::ButtonPress(bp) => {
                            // Only a caption press keeps the caption click sequence going.
                            let caption_seq = std::mem::take(&mut caption);
                            let mx = bp.event_x as i32;
                            let my = bp.event_y as i32;
                            let rx = bp.root_x as i32;
                            let ry = bp.root_y as i32;
                            let mods = u16::from(bp.state);
                            let ctrl = (mods & 4) != 0;
                            let shift = (mods & 1) != 0;
                            let alt = (mods & 8) != 0;
                            // Any press (wheel, right, middle, a double-click's 2nd click) cancels
                            // an armed slow-click rename; focus is judged before this press.
                            pending_slow_rename = None;
                            let focused_before_press = window_focused_for_click(
                                active_window,
                                focus_gained_at.map(|t| t.elapsed()),
                            );

                            // Floating Quick-Look overlay captures wheel & pointer clicks cleanly
                            if let Some(ref mut ql) = quick_look {
                                if let Some(dir) = WheelCoalescer::dir_from_button(bp.detail) {
                                    last_click = None;
                                    if bp.detail <= 5 {
                                        let next = if dir > 0 {
                                            ql.scroll.saturating_sub(1)
                                        } else {
                                            (ql.scroll + 1).min(layout.quicklook_max_scroll)
                                        };
                                        if next != ql.scroll {
                                            ql.scroll = next;
                                            need_redraw = true;
                                        }
                                    }
                                    continue;
                                }
                                if bp.detail == 1 {
                                    let hit = layout.hits.iter().rev().find(|r| r.contains(mx, my));
                                    match hit.map(|h| h.id.as_str()) {
                                        Some("quicklook:close") => {
                                            quick_look = None;
                                            ql_sb_grab = None;
                                            need_redraw = true;
                                        }
                                        Some("quicklook:open") | Some("quicklook:open_body") => {
                                            quick_look = None;
                                            ql_sb_grab = None;
                                            pending_actions.push("open".into());
                                            need_redraw = true;
                                        }
                                        Some("quicklook:scroll") => {
                                            if let Some(sb) = layout.quicklook_sb {
                                                if let Some((grab, jumped)) = sb.on_press(mx, my) {
                                                    ql_sb_grab = Some(grab);
                                                    if let Some(ns) = jumped {
                                                        ql.scroll = (ns.max(0) as usize)
                                                            .min(layout.quicklook_max_scroll);
                                                    }
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                        Some("quicklook:card") => {}
                                        _ => {
                                            quick_look = None;
                                            ql_sb_grab = None;
                                            need_redraw = true;
                                        }
                                    }
                                }
                                continue;
                            }

                            // Any mouse button press cancels active middle-click autoscroll; buttons 1/2/3
                            // are swallowed so dismissing latched autoscroll never opens or selects a file.
                            if autoscroll.is_some() {
                                let swallow = cancel_autoscroll_on_press(&mut autoscroll, bp.detail);
                                cursors.set(&conn, win, CursorKind::Arrow);
                                need_redraw = true;
                                if swallow {
                                    continue;
                                }
                            }

                            // Mouse wheel (buttons 4/5) routed strictly by pointer rect! Scrolling takes every
                            // event with a small step; only the discrete Ctrl+Wheel zoom is coalesced.
                            if let Some(dir) = WheelCoalescer::dir_from_button(bp.detail) {
                                // Scrolling moves the items: the next click starts a fresh sequence
                                last_click = None;
                                if bp.detail > 5 {
                                    continue;
                                }
                                if cfg.nav_visible && rect_contains(layout.nav_rect, mx, my) {
                                    // Pointer over left navigation sidebar -> scroll ONLY sidebar
                                    let step = render::sp(18, scale);
                                    let next = if dir > 0 {
                                        (nav_scroll - step).max(0)
                                    } else {
                                        (nav_scroll + step).min(layout.nav_max_scroll)
                                    };
                                    if next != nav_scroll {
                                        nav_scroll = next;
                                        need_redraw = true;
                                    }
                                } else if layout
                                    .pane2_content_rect
                                    .is_some_and(|r| rect_contains(r, mx, my))
                                {
                                    // Pointer over secondary dual-pane -> Ctrl+Wheel zooms, else scrolls secondary pane
                                    if let Some(ref mut tab2) = secondary_tab {
                                        if ctrl {
                                            if tab2.loc != Location::ThisPc && wheel.accept(dir, bp.time) {
                                                let next_view = fs_ops::zoom_step_delta(tab2.view, dir);
                                                if next_view != tab2.view {
                                                    tab2.view = next_view;
                                                    persist_tab_folder_pref(tab2);
                                                    need_redraw = true;
                                                }
                                            }
                                        } else {
                                            let next = if dir > 0 {
                                                (tab2.scroll - 1).max(0)
                                            } else {
                                                (tab2.scroll + 1).min(layout.pane2_max_scroll)
                                            };
                                            if next != tab2.scroll {
                                                tab2.scroll = next;
                                                need_redraw = true;
                                            }
                                        }
                                    }
                                } else if rect_contains(layout.content_rect, mx, my) {
                                    // Pointer over right content pane -> Ctrl+Wheel zooms, else scrolls ONLY content
                                    let tab = &mut tabs[active_tab];
                                    if ctrl {
                                        if tab.loc != Location::ThisPc && wheel.accept(dir, bp.time) {
                                            let next_view = fs_ops::zoom_step_delta(tab.view, dir);
                                            if next_view != tab.view {
                                                tab.view = next_view;
                                                persist_tab_folder_pref(tab);
                                                need_redraw = true;
                                            }
                                        }
                                    } else {
                                        let next = if dir > 0 {
                                            (tab.scroll - 1).max(0)
                                        } else {
                                            (tab.scroll + 1).min(layout.max_scroll)
                                        };
                                        if next != tab.scroll {
                                            tab.scroll = next;
                                            need_redraw = true;
                                        }
                                    }
                                }
                                continue;
                            }

                            // Mouse side buttons (8=Back, 9=Forward)
                            if bp.detail == 8 {
                                pending_actions.push("nav_back".into());
                                continue;
                            }
                            if bp.detail == 9 {
                                pending_actions.push("nav_fwd".into());
                                continue;
                            }

                            // Splitter drag start
                            let (sx, sy, sw, sh) = layout.splitter_rect;
                            if bp.detail == 1 && sw > 0 && mx >= sx - 3 && mx <= sx + sw + 3 && my >= sy && my < sy + sh {
                                dragging_splitter = true;
                                continue;
                            }

                            // Commit/cancel inline edits when clicking elsewhere (or position caret if clicking inside rename box!)
                            if addr_editing {
                                let (ax, ay, aw, ah) = layout.addr_rect;
                                if !(mx >= ax && mx < ax + aw && my >= ay && my < ay + ah) {
                                    addr_editing = false;
                                    dragging_addr_sel = false;
                                    need_redraw = true;
                                }
                            }
                            if search_focused {
                                let (qx, qy, qw, qh) = layout.search_rect;
                                if !(mx >= qx && mx < qx + qw && my >= qy && my < qy + qh) {
                                    search_focused = false;
                                    dragging_search_sel = false;
                                    need_redraw = true;
                                }
                            }
                            if inline_rename.is_some() {
                                if bp.detail == 1
                                    && layout.rename_rect.is_some_and(|r| rect_contains(r, mx, my))
                                {
                                    let r = layout.rename_rect.unwrap();
                                    let now = Instant::now();
                                    if let Some(ref mut ren) = inline_rename {
                                        let ci = render::rename_cursor_from_click(&mut text, ren, r, mx, scale);
                                        let click_count = match rename_click_streak {
                                            Some((ts, prev_ci, prev_cnt))
                                                if !shift
                                                    && now.duration_since(ts) < Duration::from_millis(420)
                                                    && prev_ci.abs_diff(ci) <= 1 =>
                                            {
                                                if prev_cnt >= 3 { 1 } else { prev_cnt + 1 }
                                            }
                                            _ => 1,
                                        };
                                        rename_click_streak = Some((now, ci, click_count));
                                        dragging_rename_sel = ren.apply_mouse_click(ci, shift, click_count);
                                    }
                                    last_click = Some(("inline_rename".into(), now));
                                    need_redraw = true;
                                    continue;
                                } else {
                                    dragging_rename_sel = false;
                                    rename_click_streak = None;
                                    let ren_tab = if dual_pane && active_pane == 1 {
                                        secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                    } else {
                                        &mut tabs[active_tab]
                                    };
                                    commit_inline_rename(
                                        &mut inline_rename,
                                        ren_tab,
                                        &cfg,
                                        &mut undo_stack,
                                        &mut status_notice,
                                    );
                                    need_redraw = true;
                                }
                            }

                            // Frameless mode: a left press on the window's own resize border hands the
                            // resize to the window manager (`_NET_WM_MOVERESIZE`), edges and corners.
                            if bp.detail == 1 {
                                if let Some(dir) =
                                    frame_edge_dir(cfg.native_frame, win_maximized, mx, my, cur_w, cur_h, scale)
                                {
                                    last_click = None;
                                    send_wm_moveresize(&conn, root, win, rx, ry, dir);
                                    continue;
                                }
                            }

                            let hit = layout
                                .hits
                                .iter()
                                .rev()
                                .find(|r| r.contains(mx, my))
                                .cloned();

                            // Right click context menus (ALL surfaces: rows, This PC drives, sidebar, empty space)
                            if bp.detail == 3 {
                                if details_pane_state.tags_editing {
                                    details_pane_state.commit_tags();
                                }
                                if file_drag.as_ref().is_some_and(|d| d.active || d.staging) {
                                    file_drag = None;
                                    cancel_archive_drag_stage(&mut archive_stage);
                                    drag_ghost.hide(&conn);
                                    xdnd_source.cancel(&conn, win);
                                    cursors.set(&conn, win, CursorKind::Arrow);
                                    need_redraw = true;
                                    continue;
                                }
                                let (ax, ay, aw, ah) = layout.addr_rect;
                                if mx >= ax && mx < ax + aw && my >= ay && my < ay + ah {
                                    pending_ctx_paths = None;
                                    pending_drive_ctx = None;
                                    let items = if addr_editing {
                                        let has_sel = !addr_edit.selected_text().is_empty();
                                        let has_text = !addr_edit.text.is_empty();
                                        let has_clip_text = clipboard
                                            .read_text(&conn, win, false, Duration::from_millis(80))
                                            .is_some_and(|s| !s.is_empty());
                                        build_addr_edit_menu(has_sel, has_text, has_clip_text)
                                    } else {
                                        let addr = pane_for_address(
                                            dual_pane,
                                            active_pane,
                                            &tabs[active_tab],
                                            secondary_tab.as_ref(),
                                        )
                                        .loc
                                        .address_text();
                                        build_addr_bar_menu(!addr.is_empty())
                                    };
                                    pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                    continue;
                                }
                                let has_clip = clipboard_has_pasteable(&clip_files, &clipboard, &conn, win);
                                if let Some(ref h) = hit {
                                    if h.id == "col_header_bg"
                                        || h.id.starts_with("col:")
                                        || h.id == "pane2:col_header_bg"
                                        || h.id.starts_with("pane2:col:")
                                    {
                                        pending_ctx_paths = None;
                                        pending_drive_ctx = None;
                                        let items = build_column_header_menu(&cfg);
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                    } else if let Some(rest) = h
                                        .id
                                        .strip_prefix("pane2:row:")
                                        .or_else(|| h.id.strip_prefix("pane2:exp:"))
                                    {
                                        if let Ok(idx) = rest.parse::<usize>() {
                                            active_pane = 1;
                                            if let Some(ref mut tab2) = secondary_tab {
                                                let captured = capture_right_click_paths(tab2, idx);
                                                need_redraw = true;
                                                pending_drive_ctx = None;
                                                pending_ctx_paths = captured.clone();
                                                let (_, raw) = build_file_context_menu_raw(
                                                    tab2,
                                                    &cfg,
                                                    has_clip,
                                                    &undo_stack,
                                                    &local_drives,
                                                );
                                                pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                                let items = build_file_context_menu_with_drives(
                                                    tab2,
                                                    &cfg,
                                                    has_clip,
                                                    &undo_stack,
                                                    &local_drives,
                                                    shift && cfg.menu_tools,
                                                );
                                                pending_ctx_menu = Some(PendingCtxMenu {
                                                    items,
                                                    rx,
                                                    ry,
                                                    ctx_paths: captured,
                                                    drive_ctx: None,
                                                });
                                            }
                                        }
                                    } else if let Some(rest) = h
                                        .id
                                        .strip_prefix("row:")
                                        .or_else(|| h.id.strip_prefix("exp:"))
                                    {
                                        active_pane = 0;
                                        if let Ok(idx) = rest.parse::<usize>() {
                                            let captured = capture_right_click_paths(&mut tabs[active_tab], idx);
                                            need_redraw = true;
                                            pending_drive_ctx = None;
                                            pending_ctx_paths = captured.clone();
                                            let (_, raw) = build_file_context_menu_raw(
                                                &tabs[active_tab],
                                                &cfg,
                                                has_clip,
                                                &undo_stack,
                                                &local_drives,
                                            );
                                            pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                            let items = build_file_context_menu_with_drives(
                                                &tabs[active_tab],
                                                &cfg,
                                                has_clip,
                                                &undo_stack,
                                                &local_drives,
                                                shift && cfg.menu_tools,
                                            );
                                            pending_ctx_menu = Some(PendingCtxMenu {
                                                items,
                                                rx,
                                                ry,
                                                ctx_paths: captured,
                                                drive_ctx: None,
                                            });
                                        }
                                    } else if let Some(dkey) = h.id.strip_prefix("pctile:") {
                                        selected_drive_key = Some(dkey.to_string());
                                        pending_ctx_paths = None;
                                        if let Some(drv) = local_drives
                                            .iter()
                                            .chain(net_drives.iter())
                                            .find(|d| d.key == dkey)
                                            .cloned()
                                        {
                                            let raw = build_drive_context_menu_raw(&drv, &cfg, has_clip);
                                            pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                            let items = build_drive_context_menu_opts(&drv, &cfg, has_clip, shift && cfg.menu_tools);
                                            pending_drive_ctx = Some(drv.clone());
                                            pending_ctx_menu = Some(PendingCtxMenu {
                                                items,
                                                rx,
                                                ry,
                                                ctx_paths: None,
                                                drive_ctx: Some(drv),
                                            });
                                        }
                                    } else if let Some(pi_s) = h.id.strip_prefix("navpin:") {
                                        pending_ctx_paths = None;
                                        pending_drive_ctx = None;
                                        if let Ok(pi) = pi_s.parse::<usize>() {
                                            if let Some(pin) = cfg.pins.get(pi) {
                                                let items = build_sidebar_pin_menu(pi, pin, cfg.pins.len(), has_clip);
                                                pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                            }
                                        }
                                    } else if let Some(di_s) = h.id.strip_prefix("navdrv:") {
                                        pending_ctx_paths = None;
                                        if let Ok(di) = di_s.parse::<usize>() {
                                            if let Some(drv) = local_drives.iter().chain(net_drives.iter()).nth(di).cloned() {
                                                let raw = build_drive_context_menu_raw(&drv, &cfg, has_clip);
                                                pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                                let items = build_drive_context_menu_opts(&drv, &cfg, has_clip, shift && cfg.menu_tools);
                                                pending_drive_ctx = Some(drv.clone());
                                                pending_ctx_menu = Some(PendingCtxMenu {
                                                    items,
                                                    rx,
                                                    ry,
                                                    ctx_paths: None,
                                                    drive_ctx: Some(drv),
                                                });
                                            }
                                        }
                                    } else if let Some(kind) = h.id.strip_prefix("navitem:") {
                                        pending_ctx_paths = None;
                                        pending_drive_ctx = None;
                                        let items = build_sidebar_special_menu(kind, &cfg, tabs[active_tab].loc.as_dir());
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                    }
                                } else if layout.pane2_content_rect.is_some_and(|(x, y, w, h)| mx >= x && mx < x + w && my >= y && my < y + h) {
                                    active_pane = 1;
                                    if let Some(ref mut tab2) = secondary_tab {
                                        tab2.selected.clear();
                                        pending_ctx_paths = None;
                                        pending_drive_ctx = None;
                                        let (_, raw) = build_file_context_menu_raw(
                                            tab2,
                                            &cfg,
                                            has_clip,
                                            &undo_stack,
                                            &local_drives,
                                        );
                                        pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                        let items = build_file_context_menu_with_drives(
                                            tab2,
                                            &cfg,
                                            has_clip,
                                            &undo_stack,
                                            &local_drives,
                                            shift && cfg.menu_tools,
                                        );
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                        need_redraw = true;
                                    }
                                } else {
                                    let (cx, cy, cw, ch) = layout.content_rect;
                                    if mx >= cx && mx < cx + cw && my >= cy && my < cy + ch {
                                        active_pane = 0;
                                        tabs[active_tab].selected.clear();
                                        pending_ctx_paths = None;
                                        pending_drive_ctx = None;
                                        let (_, raw) = build_file_context_menu_raw(
                                            &tabs[active_tab],
                                            &cfg,
                                            has_clip,
                                            &undo_stack,
                                            &local_drives,
                                        );
                                        pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                        let items = build_file_context_menu_with_drives(
                                            &tabs[active_tab],
                                            &cfg,
                                            has_clip,
                                            &undo_stack,
                                            &local_drives,
                                            shift && cfg.menu_tools,
                                        );
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx, ry));
                                        need_redraw = true;
                                    }
                                }
                                continue;
                            }

                            // Middle click: tab close, open folder/sidebar in new tab, or start autoscroll
                            if bp.detail == 2 {
                                armed_btn = None;
                                match decide_middle_press(
                                    hit.as_ref().map(|h| h.id.as_str()),
                                    mx,
                                    my,
                                    layout.content_rect,
                                    layout.max_scroll,
                                    layout.pane2_content_rect,
                                    layout.pane2_max_scroll,
                                    &tabs[active_tab],
                                    secondary_tab.as_ref(),
                                    &cfg.pins,
                                    &local_drives,
                                    &net_drives,
                                ) {
                                    MiddlePressAction::ArmCloseTab(ti) => {
                                        armed_btn = Some((2, format!("mid_close:{ti}")));
                                    }
                                    MiddlePressAction::OpenFolderNewTab(loc) => {
                                        let nt = ExplorerTab::new(
                                            loc,
                                            cfg.show_hidden,
                                            cfg.default_view,
                                            SortBy::Name,
                                            false,
                                            cfg.folders_first,
                                        );
                                        tabs.push(nt);
                                        need_redraw = true;
                                    }
                                    MiddlePressAction::StartAutoscroll { pane } => {
                                        autoscroll = Some(MiddleAutoscroll::start(
                                            pane,
                                            mx,
                                            my,
                                            Instant::now(),
                                        ));
                                        cursors.set(&conn, win, CursorKind::ResizeNS);
                                        need_redraw = true;
                                    }
                                    MiddlePressAction::None => {}
                                }
                                continue;
                            }

                            // Left click — ALWAYS clear any stale context-menu targets immediately!
                            if bp.detail == 1 {
                                armed_btn = None;
                                pending_ctx_paths = None;
                                pending_drive_ctx = None;
                                let now = Instant::now();
                                let same_hit_elapsed_ms: Option<u128> = hit.as_ref().and_then(|h| {
                                    last_click
                                        .as_ref()
                                        .filter(|(pid, _)| pid == &h.id)
                                        .map(|(_, ts)| now.duration_since(*ts).as_millis())
                                });
                                let is_dbl = same_hit_elapsed_ms.is_some_and(|ms| ms < 420);
                                last_click = hit.as_ref().map(|h| (h.id.clone(), now));

                                if let Some(h) = hit {
                                    if let Some(btn) = titlebar::CaptionButton::from_hit_id(&h.id) {
                                        // Arm on mousedown; close/minimize/maximize only fires on mouseup inside the same button.
                                        caption.press_button(btn);
                                        need_redraw = true;
                                    } else if h.id == "qat:props" {
                                        pending_actions.push("props".into());
                                    } else if h.id == "qat:newfolder" {
                                        pending_actions.push("new_folder".into());
                                    } else if h.id == "qat:customize" {
                                        let items = build_qat_customize_menu(&cfg);
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(
                                            items,
                                            rx - mx + h.x,
                                            ry - my + h.y + h.h,
                                        ));
                                    } else if h.id == "tab:?" {
                                        pending_actions.push("about".into());
                                    } else if let Some(tname) = h.id.strip_prefix("tab:") {
                                        if let Some(m_idx) = layout.menubar_rects.iter().position(|r| r.0 == tname) {
                                            let (_, bx, by, _, bh) = layout.menubar_rects[m_idx];
                                            let root_ax = rx - mx + bx;
                                            let root_ay = ry - my + by + bh;
                                            pending_menu_open = Some((m_idx, root_ax, root_ay));
                                        }
                                    } else if matches!(h.id.as_str(), "nav:back" | "nav:fwd" | "nav:up" | "addr:refresh") {
                                        // Arm on mousedown; fire strictly on matching mouseup.
                                        armed_btn = Some((1, h.id.clone()));
                                        need_redraw = true;
                                    } else if h.id == "nav:recent" {
                                        let nav_t = pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref());
                                        let mut rec_items: Vec<MenuItem> = nav_t
                                            .back
                                            .iter()
                                            .rev()
                                            .take(12)
                                            .enumerate()
                                            .map(|(i, l)| MenuItem::action(format!("hist:{i}"), l.title()))
                                            .collect();
                                        if rec_items.is_empty() {
                                            rec_items.push(MenuItem::action("noop", "(No recent locations)").with_enabled(false));
                                        }
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(rec_items, rx, ry + render::sp(18, scale)));
                                    } else if h.id == "addr:edit" {
                                        if addr_editing {
                                            let ci = render::line_edit_cursor_from_x(
                                                &mut text,
                                                &addr_edit.text,
                                                layout.addr_text_x,
                                                layout.addr_scroll_x,
                                                mx,
                                                scale,
                                            );
                                            if is_dbl {
                                                let (wa, wb) = render::line_edit_word_bounds(&addr_edit.text, ci);
                                                addr_edit.sel_anchor = wa;
                                                addr_edit.cursor = wb;
                                                dragging_addr_sel = false;
                                            } else if shift {
                                                addr_edit.cursor = ci;
                                                dragging_addr_sel = true;
                                            } else {
                                                addr_edit.cursor = ci;
                                                addr_edit.sel_anchor = ci;
                                                dragging_addr_sel = true;
                                            }
                                        } else {
                                            addr_editing = true;
                                            addr_edit = LineEditState::from_selected(
                                                pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref())
                                                    .loc
                                                    .address_text(),
                                            );
                                            dragging_addr_sel = false;
                                        }
                                        need_redraw = true;
                                    } else if h.id == "addr:drop" {
                                        let mut items: Vec<MenuItem> = Vec::new();
                                        for (i, hist_s) in cfg.address_history.iter().take(10).enumerate() {
                                            items.push(MenuItem::action(
                                                format!("goto_addr_hist:{i}"),
                                                hist_s.clone(),
                                            ));
                                        }
                                        if !items.is_empty() && !cfg.pins.is_empty() {
                                            items.push(MenuItem::Separator);
                                        }
                                        for (i, p) in cfg.pins.iter().enumerate() {
                                            items.push(MenuItem::action(
                                                format!("goto_pin:{i}"),
                                                p.display().to_string(),
                                            ));
                                        }
                                        if items.is_empty() {
                                            items.push(MenuItem::action("noop", "(empty)").with_enabled(false));
                                        }
                                        let (ax, ay, _, ah) = layout.addr_rect;
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(items, rx - mx + ax, ry - my + ay + ah));
                                    } else if h.id == "qfilter:close" {
                                        tabs[active_tab].quick_filter.clear();
                                        tabs[active_tab].quick_filter_open = false;
                                        tabs[active_tab].apply_filter();
                                        need_redraw = true;
                                    } else if let Some(ci_s) = h.id.strip_prefix("col_div:") {
                                        if let Ok(ci) = ci_s.parse::<usize>() {
                                            if ci < 4 {
                                                dragging_col = Some((ci, mx, cfg.col_widths[ci]));
                                            }
                                        }
                                    } else if h.id == "crumb_root" {
                                        let mut root_items = vec![
                                            MenuItem::action("goto_thispc", i18n::tr("This PC")),
                                        ];
                                        if !cfg.pins.is_empty() {
                                            root_items.push(MenuItem::Separator);
                                            for (i, p) in cfg.pins.iter().enumerate() {
                                                let lbl = p
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().into_owned())
                                                    .unwrap_or_else(|| p.display().to_string());
                                                root_items.push(MenuItem::action(
                                                    format!("goto_pin:{i}"),
                                                    lbl,
                                                ));
                                            }
                                        }
                                        if !local_drives.is_empty() || !net_drives.is_empty() {
                                            root_items.push(MenuItem::Separator);
                                            for (di, d) in local_drives.iter().chain(net_drives.iter()).enumerate() {
                                                root_items.push(MenuItem::action(
                                                    format!("goto_drv:{di}"),
                                                    d.name.clone(),
                                                ));
                                            }
                                        }
                                        pending_ctx_menu = Some(PendingCtxMenu::plain(
                                            root_items,
                                            rx - mx + h.x,
                                            ry - my + h.y + h.h,
                                        ));
                                    } else if h.id == "crumb_overflow" {
                                        let addr_t = pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref());
                                        let crumbs = render::build_breadcrumbs(&addr_t.loc, &local_drives, &net_drives);
                                        let mut ov_items = Vec::new();
                                        for (label, cloc) in crumbs.iter().take(crumbs.len().saturating_sub(1)) {
                                            match cloc {
                                                Location::ThisPc => {
                                                    ov_items.push(MenuItem::action("goto_thispc", label.clone()));
                                                }
                                                Location::Dir(dp) => {
                                                    ov_items.push(MenuItem::action(
                                                        format!("goto_dir:{}", dp.display()),
                                                        label.clone(),
                                                    ));
                                                }
                                                Location::Archive { archive_path, inner_dir } => {
                                                    ov_items.push(MenuItem::action(
                                                        format!("goto_arc:{}\0{inner_dir}", archive_path.display()),
                                                        label.clone(),
                                                    ));
                                                }
                                                _ => {}
                                            }
                                        }
                                        if !ov_items.is_empty() {
                                            pending_ctx_menu = Some(PendingCtxMenu::plain(ov_items, rx, ry + render::sp(14, scale)));
                                        }
                                    } else if let Some(ci_s) = h.id.strip_prefix("crumb:") {
                                        if let Ok(ci) = ci_s.parse::<usize>() {
                                            let target_tab = if dual_pane && active_pane == 1 {
                                                secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                            } else {
                                                &mut tabs[active_tab]
                                            };
                                            let crumbs = render::build_breadcrumbs(&target_tab.loc, &local_drives, &net_drives);
                                            if let Some((_, cloc)) = crumbs.get(ci) {
                                                target_tab.navigate_with_mapped(cloc.clone(), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                apply_saved_folder_pref(target_tab, cfg.folders_first);
                                                window_geom::set_window_title(&conn, win, &target_tab.loc.title_with_drives(&local_drives, &net_drives));
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(ci_s) = h.id.strip_prefix("crumb_chev:") {
                                        if let Ok(ci) = ci_s.parse::<usize>() {
                                            let addr_t = pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref());
                                            let crumbs = render::build_breadcrumbs(&addr_t.loc, &local_drives, &net_drives);
                                            if let Some((_, cloc)) = crumbs.get(ci) {
                                                let mut sub_items = Vec::new();
                                                if *cloc == Location::ThisPc {
                                                    for (di, d) in local_drives.iter().chain(net_drives.iter()).enumerate() {
                                                        sub_items.push(MenuItem::action(format!("goto_drv:{di}"), d.name.clone()));
                                                    }
                                                } else if let Location::Dir(ref dp) = cloc {
                                                    let (ents, _) = fs_ops::list_directory(dp, cfg.show_hidden, SortBy::Name, false, true);
                                                    for e in ents.into_iter().filter(|e| e.is_dir).take(30) {
                                                        sub_items.push(MenuItem::action(
                                                            format!("goto_dir:{}", e.path.display()),
                                                            e.name,
                                                        ));
                                                    }
                                                } else if let Location::Archive { archive_path, inner_dir } = cloc {
                                                    let ents = archive_fs::list_for_window(archive_path, inner_dir, None, SortBy::Name, false, true);
                                                    let ents = ents.and_then(Result::ok).unwrap_or_default();
                                                    for e in ents.into_iter().filter(|e| e.is_dir).take(30) {
                                                        let member = e.archive_member.unwrap_or_default();
                                                        sub_items.push(MenuItem::action(
                                                            format!("goto_arc:{}\0{member}", archive_path.display()),
                                                            e.name,
                                                        ));
                                                    }
                                                }
                                                if sub_items.is_empty() {
                                                    sub_items.push(MenuItem::action("noop", "(empty)").with_enabled(false));
                                                }
                                                pending_ctx_menu = Some(PendingCtxMenu::plain(sub_items, rx, ry + render::sp(14, scale)));
                                            }
                                        }
                                    } else if h.id == "search:clear" {
                                        search_debounce = None;
                                        tabs[active_tab].filter.clear();
                                        search_edit = LineEditState::default();
                                        dragging_search_sel = false;
                                        dispatch_tab_search_async(
                                            &mut tabs[active_tab],
                                            active_tab,
                                            false,
                                            &cfg,
                                            &local_drives,
                                            &net_drives,
                                            &mut search_gen,
                                            &search_tx,
                                            &mut search_loading,
                                        );
                                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        need_redraw = true;
                                    } else if h.id == "search:go" {
                                        search_debounce = None;
                                        dragging_search_sel = false;
                                        if !tabs[active_tab].filter.trim().is_empty() {
                                            dispatch_tab_search_async(
                                                &mut tabs[active_tab],
                                                active_tab,
                                                true,
                                                &cfg,
                                                &local_drives,
                                                &net_drives,
                                                &mut search_gen,
                                                &search_tx,
                                                &mut search_loading,
                                            );
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        }
                                        search_focused = false;
                                        need_redraw = true;
                                    } else if h.id == "search:box" {
                                        if search_edit.text != tabs[active_tab].filter {
                                            search_edit = LineEditState::from_end(tabs[active_tab].filter.clone());
                                        }
                                        let ci = render::line_edit_cursor_from_x(
                                            &mut text,
                                            &search_edit.text,
                                            layout.search_text_x,
                                            layout.search_scroll_x,
                                            mx,
                                            scale,
                                        );
                                        if is_dbl && !search_edit.text.is_empty() {
                                            let (wa, wb) = render::line_edit_word_bounds(&search_edit.text, ci);
                                            search_edit.sel_anchor = wa;
                                            search_edit.cursor = wb;
                                            dragging_search_sel = false;
                                        } else if shift && search_focused {
                                            search_edit.cursor = ci;
                                            dragging_search_sel = true;
                                        } else {
                                            search_edit.cursor = ci;
                                            search_edit.sel_anchor = ci;
                                            dragging_search_sel = true;
                                        }
                                        search_focused = true;
                                        need_redraw = true;
                                    } else if h.id == "navitem:qa" {
                                        if is_dbl {
                                            qa_expanded = !qa_expanded;
                                        } else {
                                            tabs[active_tab].navigate_with_mapped(Location::QuickAccess, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title());
                                        }
                                        need_redraw = true;
                                    } else if h.id == "navitem:pc" {
                                        if is_dbl {
                                            pc_expanded = !pc_expanded;
                                        } else {
                                            tabs[active_tab].navigate_with_mapped(Location::ThisPc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title());
                                        }
                                        need_redraw = true;
                                    } else if h.id == "navitem:recent" {
                                        tabs[active_tab].navigate_with_mapped(Location::Recent, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title());
                                        need_redraw = true;
                                    } else if h.id == "navitem:net" {
                                        tabs[active_tab].navigate_with_mapped(Location::Network, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title());
                                        need_redraw = true;
                                    } else if h.id == "navitem:trash" {
                                        tabs[active_tab].navigate_with_mapped(Location::Trash, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title());
                                        need_redraw = true;
                                    } else if h.id.starts_with("unpin:navpin:") {
                                        // Arm Quick Access unpin on press; fire only on matching release.
                                        armed_btn = Some((1, h.id.clone()));
                                        need_redraw = true;
                                    } else if let Some(rest) = h.id.strip_prefix("navpin:") {
                                        if let Ok(pi) = rest.parse::<usize>() {
                                            if let Some(p) = cfg.pins.get(pi).cloned() {
                                                tabs[active_tab].navigate_with_mapped(Location::Dir(p), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(rest) = h.id.strip_prefix("qatile:") {
                                        if let Ok(pi) = rest.parse::<usize>() {
                                            if let Some(p) = cfg.pins.get(pi).cloned() {
                                                tabs[active_tab].navigate_with_mapped(Location::Dir(p), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(rest) = h.id.strip_prefix("navdrv:") {
                                        if let Ok(di) = rest.parse::<usize>() {
                                            if let Some(drv) = local_drives.iter().chain(net_drives.iter()).nth(di).cloned() {
                                                if let Some(act) = drive_open_action(&drv) {
                                                    pending_drive_ctx = Some(drv);
                                                    pending_actions.push(act.into());
                                                } else if let Some(mp) = drv.mount_point {
                                                    tabs[active_tab].navigate_with_mapped(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                    } else if let Some(gname) = h.id.strip_prefix("pcgroup:") {
                                        if !cfg.collapsed_groups.remove(gname) {
                                            cfg.collapsed_groups.insert(gname.to_string());
                                        }
                                        need_redraw = true;
                                    } else if let Some(dkey) = h.id.strip_prefix("pctile:") {
                                        selected_drive_key = Some(dkey.to_string());
                                        need_redraw = true;
                                        if is_dbl {
                                            if let Some(drv) = local_drives.iter().chain(net_drives.iter()).find(|d| d.key == dkey).cloned() {
                                                if let Some(act) = drive_open_action(&drv) {
                                                    pending_drive_ctx = Some(drv);
                                                    pending_actions.push(act.into());
                                                } else if let Some(mp) = drv.mount_point {
                                                    tabs[active_tab].navigate_with_mapped(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                    } else if h.id == "ftab:new" || h.id.starts_with("ftab_close:") {
                                        // Arm tab '+' / '×' on press; fire only on matching release.
                                        armed_btn = Some((1, h.id.clone()));
                                        need_redraw = true;
                                    } else if let Some(ti_s) = h.id.strip_prefix("ftab:") {
                                        if let Ok(ti) = ti_s.parse::<usize>() {
                                            if ti < tabs.len() {
                                                active_tab = ti;
                                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(ci_s) = h.id.strip_prefix("col:") {
                                        active_pane = 0;
                                        if let Ok(ci) = ci_s.parse::<usize>() {
                                            if ci < 4 || ci == 5 || ci == 6 {
                                                let sb = SortBy::from_col(ci);
                                                let tab = &mut tabs[active_tab];
                                                if tab.sort == sb {
                                                    tab.sort_desc = !tab.sort_desc;
                                                } else {
                                                    tab.sort = sb;
                                                    tab.sort_desc = false;
                                                }
                                                tab.sort_preserving_selection(cfg.folders_first);
                                                persist_tab_folder_pref(tab);
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(ei_s) = h.id.strip_prefix("exp:") {
                                        active_pane = 0;
                                        if let Ok(idx) = ei_s.parse::<usize>() {
                                            if tabs[active_tab].toggle_expand_dir(idx, cfg.show_hidden, cfg.folders_first) {
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(star_s) = h.id.strip_prefix("dpane:star:") {
                                        if let Ok(star) = star_s.parse::<u8>() {
                                            if details_pane_state.apply_star_click(star) {
                                                status_notice = Some((
                                                    if details_pane_state.rating == 0 {
                                                        "Cleared rating".into()
                                                    } else {
                                                        format!("Rated {}", "\u{2605}".repeat(details_pane_state.rating as usize))
                                                    },
                                                    Instant::now(),
                                                ));
                                                need_redraw = true;
                                            }
                                        }
                                    } else if h.id == "dpane:tags" {
                                        details_pane_state.tags_editing = true;
                                        details_pane_state.tags_edit = LineEditState::from_end(details_pane_state.tags.join(", "));
                                        addr_editing = false;
                                        search_focused = false;
                                        need_redraw = true;
                                    } else if h.id == "ntfs:diskmgmt" {
                                        let _ = fs_ops::launch_disk_management(None);
                                    } else if h.id == "ntfs:dismiss" {
                                        if let Some(d) = tabs[active_tab].loc.as_dir() {
                                            if let Some(mp) = fs_ops::is_ntfs_mount(d) {
                                                ntfs_dismissed.insert(mp);
                                                need_redraw = true;
                                            }
                                        }
                                    } else if h.id == "pane2:header" {
                                        active_pane = 1;
                                        need_redraw = true;
                                    } else if let Some(ei_s) = h.id.strip_prefix("pane2:exp:") {
                                        active_pane = 1;
                                        if let Ok(idx) = ei_s.parse::<usize>() {
                                            if let Some(ref mut tab2) = secondary_tab {
                                                if tab2.toggle_expand_dir(idx, cfg.show_hidden, cfg.folders_first) {
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                    } else if let Some(ci_s) = h.id.strip_prefix("pane2:col:") {
                                        active_pane = 1;
                                        if let Ok(ci) = ci_s.parse::<usize>() {
                                            if ci < 4 || ci == 5 || ci == 6 {
                                                if let Some(ref mut tab2) = secondary_tab {
                                                    let sb = SortBy::from_col(ci);
                                                    if tab2.sort == sb {
                                                        tab2.sort_desc = !tab2.sort_desc;
                                                    } else {
                                                        tab2.sort = sb;
                                                        tab2.sort_desc = false;
                                                    }
                                                    tab2.sort_preserving_selection(cfg.folders_first);
                                                    need_redraw = true;
                                                }
                                            }
                                        }
                                    } else if let Some(ri_s) = h.id.strip_prefix("pane2:row:") {
                                        active_pane = 1;
                                        if details_pane_state.tags_editing {
                                            details_pane_state.commit_tags();
                                        }
                                        if let Ok(idx) = ri_s.parse::<usize>() {
                                            if let Some(ref mut tab2) = secondary_tab {
                                                if is_dbl {
                                                    tab2.selected.clear();
                                                    tab2.selected.insert(idx);
                                                    tab2.anchor = Some(idx);
                                                    tab2.focus_idx = Some(idx);
                                                    pending_actions.push("open".into());
                                                } else if ctrl {
                                                    if !tab2.selected.remove(&idx) {
                                                        tab2.selected.insert(idx);
                                                    }
                                                    tab2.anchor = Some(idx);
                                                    tab2.focus_idx = Some(idx);
                                                } else if shift {
                                                    if let Some(anc) = tab2.anchor {
                                                        let p0 = tab2.filtered.iter().position(|&x| x == anc);
                                                        let p1 = tab2.filtered.iter().position(|&x| x == idx);
                                                        if let (Some(a), Some(b)) = (p0, p1) {
                                                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                                            tab2.selected.clear();
                                                            for &fi in &tab2.filtered[lo..=hi] {
                                                                tab2.selected.insert(fi);
                                                            }
                                                            tab2.focus_idx = Some(idx);
                                                        }
                                                    } else {
                                                        tab2.selected.clear();
                                                        tab2.selected.insert(idx);
                                                        tab2.anchor = Some(idx);
                                                        tab2.focus_idx = Some(idx);
                                                    }
                                                } else {
                                                    tab2.selected.clear();
                                                    tab2.selected.insert(idx);
                                                    tab2.anchor = Some(idx);
                                                    tab2.focus_idx = Some(idx);
                                                }
                                                need_redraw = true;
                                            }
                                        }
                                    } else if h.id == "status:details" {
                                        tabs[active_tab].view = ViewMode::Details;
                                        persist_tab_folder_pref(&tabs[active_tab]);
                                        need_redraw = true;
                                    } else if h.id == "status:large" {
                                        tabs[active_tab].view = ViewMode::LargeIcons;
                                        persist_tab_folder_pref(&tabs[active_tab]);
                                        need_redraw = true;
                                    } else if h.id == "status:slider" {
                                        let (sx, _, sw, _) = layout.slider_rect;
                                        dragging_zoom = true;
                                        if tabs[active_tab].loc != Location::ThisPc {
                                            tabs[active_tab].view = fs_ops::zoom_step_from_x(mx, sx, sw);
                                            persist_tab_folder_pref(&tabs[active_tab]);
                                        }
                                        need_redraw = true;
                                    } else if h.id == "nav:scroll" {
                                        if let Some(sb) = layout.nav_sb {
                                            if let Some((grab, jumped)) = sb.on_press(mx, my) {
                                                nav_sb_grab = Some(grab);
                                                dragging_nav_scroll = true;
                                                if let Some(ns) = jumped {
                                                    nav_scroll = ns;
                                                }
                                                need_redraw = true;
                                            }
                                        }
                                    } else if h.id == "scroll:thumb" {
                                        if let Some(sb) = layout.content_sb {
                                            if let Some((grab, jumped)) = sb.on_press(mx, my) {
                                                content_sb_grab = Some(grab);
                                                dragging_content_scroll = true;
                                                if let Some(ns) = jumped {
                                                    tabs[active_tab].scroll = ns;
                                                }
                                                need_redraw = true;
                                            }
                                        }
                                    } else if h.id == "pane2:scroll:thumb" {
                                        if let Some(sb) = layout.pane2_sb {
                                            if let Some((grab, jumped)) = sb.on_press(mx, my) {
                                                active_pane = 1;
                                                pane2_sb_grab = Some(grab);
                                                dragging_content_scroll = true;
                                                if let Some(ns) = jumped {
                                                    if let Some(ref mut tab2) = secondary_tab {
                                                        tab2.scroll = ns;
                                                    }
                                                }
                                                need_redraw = true;
                                            }
                                        }
                                    } else if let Some(ri_s) = h.id.strip_prefix("row:") {
                                        active_pane = 0;
                                        if details_pane_state.tags_editing {
                                            details_pane_state.commit_tags();
                                        }
                                        if let Ok(idx) = ri_s.parse::<usize>() {
                                            let tab = &mut tabs[active_tab];
                                            let in_drag_zone = on_name_drag_zone(
                                                tab.view,
                                                &layout.details_drag_rects,
                                                idx,
                                                mx,
                                                my,
                                            );
                                            let was_selected = tab.selected.contains(&idx);
                                            let was_sole_selected =
                                                tab.selected.len() == 1 && was_selected;
                                            let was_multi_selected =
                                                tab.selected.len() > 1 && was_selected;
                                            let mut collapse_on_release = false;
                                            let mut rename_on_release = false;

                                            if is_dbl {
                                                file_drag = None;
                                                cancel_archive_drag_stage(&mut archive_stage);
                                                rubber_origin = None;
                                                rubber_band = None;
                                                rubber_base_sel = None;
                                                tab.selected.clear();
                                                tab.selected.insert(idx);
                                                tab.anchor = Some(idx);
                                                tab.focus_idx = Some(idx);
                                                pending_actions.push("open".into());
                                            } else if ctrl {
                                                if !tab.selected.remove(&idx) {
                                                    tab.selected.insert(idx);
                                                }
                                                tab.anchor = Some(idx);
                                                tab.focus_idx = Some(idx);
                                            } else if shift {
                                                if let Some(anc) = tab.anchor {
                                                    let p0 = tab.filtered.iter().position(|&x| x == anc);
                                                    let p1 = tab.filtered.iter().position(|&x| x == idx);
                                                    if let (Some(a), Some(b)) = (p0, p1) {
                                                        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                                        tab.selected.clear();
                                                        for &fi in &tab.filtered[lo..=hi] {
                                                            tab.selected.insert(fi);
                                                        }
                                                        tab.focus_idx = Some(idx);
                                                    }
                                                } else {
                                                    tab.selected.clear();
                                                    tab.selected.insert(idx);
                                                    tab.anchor = Some(idx);
                                                    tab.focus_idx = Some(idx);
                                                }
                                            } else if in_drag_zone && was_multi_selected {
                                                // Keep multi-selection intact for dragging; collapse on release if not dragged
                                                collapse_on_release = true;
                                            } else if in_drag_zone
                                                && (tab.loc.as_dir().is_some()
                                                    || matches!(tab.loc, Location::Search { .. } | Location::Recent))
                                                && should_trigger_slow_click_rename(SlowClick {
                                                    window_focused: focused_before_press,
                                                    was_sole_selected,
                                                    is_dbl,
                                                    on_label: click_on_label(&layout.label_rects, idx, mx, my),
                                                    modifiers: ctrl || shift || alt,
                                                    same_item_elapsed_ms: same_hit_elapsed_ms,
                                                })
                                            {
                                                // Defer slow-click rename to release so dragging a selected item still works
                                                rename_on_release = true;
                                            } else {
                                                tab.selected.clear();
                                                tab.selected.insert(idx);
                                                tab.anchor = Some(idx);
                                                tab.focus_idx = Some(idx);
                                            }

                                            // Arm XDND + internal file drag ONLY inside the drag zone (icon + filename
                                            // in Details view, or whole item cell in icon/tiles views). Outside the
                                            // Name drag zone in Details view, plain left-drag starts marquee selection.
                                            let archive_src = tab.loc.as_archive().map(|(a, inner)| {
                                                (a.clone(), inner.to_string(), selected_members(tab))
                                            });
                                            if in_drag_zone
                                                && !is_dbl
                                                && (tab.loc.as_dir().is_some()
                                                    || archive_src.is_some()
                                                    || matches!(tab.loc, Location::Search { .. } | Location::Recent))
                                                && tab.selected.contains(&idx)
                                            {
                                                rubber_origin = None;
                                                rubber_band = None;
                                                let real_paths: Vec<PathBuf> = tab
                                                    .selected_entries()
                                                    .into_iter()
                                                    .filter(|e| {
                                                        if archive_src.is_some() {
                                                            e.archive_member.is_some()
                                                        } else {
                                                            e.archive_member.is_none() && e.path.symlink_metadata().is_ok()
                                                        }
                                                    })
                                                    .map(|e| e.path.clone())
                                                    .collect();
                                                if !real_paths.is_empty() {
                                                    if let Some(ent) = tab.entries.get(idx) {
                                                        file_drag = Some(PendingFileDrag {
                                                            pressed_idx: idx,
                                                            collapse_on_release,
                                                            rename_on_release,
                                                            start_mx: mx,
                                                            start_my: my,
                                                            paths: real_paths,
                                                            primary_name: ent.name.clone(),
                                                            primary_icon: ent.icon_name.clone(),
                                                            primary_is_image: ent.is_image,
                                                            primary_path: ent.path.clone(),
                                                            active: false,
                                                            archive_src,
                                                            staging: false,
                                                            staged: false,
                                                        });
                                                    }
                                                }
                                            } else if !in_drag_zone && !is_dbl && !shift {
                                                file_drag = None;
                                                cancel_archive_drag_stage(&mut archive_stage);
                                                rubber_base_sel = if ctrl {
                                                    Some(tab.selected.clone())
                                                } else {
                                                    None
                                                };
                                                rubber_origin = Some((mx, my));
                                            }
                                            need_redraw = true;
                                        }
                                    }
                                } else if !cfg.native_frame && my < layout.caption_h_px {
                                    // Empty caption space (title bar + empty menu tab row) of the frameless
                                    // window: double-click toggles maximize <-> restore; a press that then
                                    // drags hands the move to the window manager (see `titlebar`).
                                    let slop = render::sp(titlebar::CAPTION_DBL_SLOP_LOGICAL, scale);
                                    caption = caption_seq;
                                    if caption.press(now, rx, ry, slop) == titlebar::CaptionPress::ToggleMaximize {
                                        toggle_wm_maximize(&conn, root, win, wm_atoms.as_ref());
                                    }
                                } else {
                                    // Click empty space inside secondary pane (if Dual Pane active)
                                    if let Some((px2, py2, pw2, ph2)) = layout.pane2_content_rect {
                                        if mx >= px2 && mx < px2 + pw2 && my >= py2 && my < py2 + ph2 {
                                            active_pane = 1;
                                            if let Some(ref mut tab2) = secondary_tab {
                                                let is_empty_dbl = last_click
                                                    .as_ref()
                                                    .map(|(pid, ts)| pid == "empty:pane2" && now.duration_since(*ts) < Duration::from_millis(420))
                                                    .unwrap_or(false);
                                                last_click = Some(("empty:pane2".into(), now));
                                                if is_empty_dbl && cfg.double_click_up {
                                                    if let (Some(up_loc), _) = resolve_up_for_location(&tab2.loc, &local_drives, &net_drives) {
                                                        tab2.navigate_with_mapped(up_loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                                    }
                                                } else if !ctrl {
                                                    tab2.selected.clear();
                                                }
                                            }
                                            need_redraw = true;
                                            continue;
                                        }
                                    }
                                    // Click empty space inside content pane -> clear selection / start rubber-band / dbl-click up
                                    let (cx, cy, cw, ch) = layout.content_rect;
                                    if mx >= cx && mx < cx + cw && my >= cy && my < cy + ch {
                                        active_pane = 0;
                                        if details_pane_state.tags_editing {
                                            details_pane_state.commit_tags();
                                        }
                                        let is_empty_dbl = last_click
                                            .as_ref()
                                            .map(|(pid, ts)| pid == "empty:content" && now.duration_since(*ts) < Duration::from_millis(420))
                                            .unwrap_or(false);
                                        last_click = Some(("empty:content".into(), now));
                                        if is_empty_dbl && cfg.double_click_up && tabs[active_tab].loc != Location::ThisPc {
                                            pending_actions.push("nav_up".into());
                                        } else {
                                            if ctrl {
                                                rubber_base_sel = Some(tabs[active_tab].selected.clone());
                                            } else {
                                                tabs[active_tab].selected.clear();
                                                selected_drive_key = None;
                                                rubber_base_sel = None;
                                            }
                                            rubber_origin = Some((mx, my));
                                            need_redraw = true;
                                        }
                                    }
                                }
                            }
                        }
                        Event::ButtonRelease(br) if br.detail == 2 => {
                            if let Some(ref mut auto) = autoscroll {
                                auto.update_pointer(br.event_x as i32, br.event_y as i32, scale);
                                if auto.on_middle_release(Instant::now()) {
                                    autoscroll = None;
                                    cursors.set(&conn, win, CursorKind::Arrow);
                                    need_redraw = true;
                                }
                                continue;
                            }
                            if let Some((2, armed_id)) = armed_btn.take() {
                                let rel_mx = br.event_x as i32;
                                let rel_my = br.event_y as i32;
                                let rel_hit = layout
                                    .hits
                                    .iter()
                                    .rev()
                                    .find(|r| r.contains(rel_mx, rel_my))
                                    .map(|r| r.id.as_str());
                                if let Some(ti_s) = armed_id.strip_prefix("mid_close:") {
                                    let matches_same_tab = rel_hit.is_some_and(|hid| {
                                        hid.strip_prefix("ftab:")
                                            .or_else(|| hid.strip_prefix("ftab_close:"))
                                            == Some(ti_s)
                                    });
                                    if matches_same_tab {
                                        pending_actions.push(format!("close_tab_idx:{ti_s}"));
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                        Event::ButtonRelease(br) if br.detail == 1 => {
                            caption.release();
                            let rel_mx = br.event_x as i32;
                            let rel_my = br.event_y as i32;
                            let rel_hit = layout
                                .hits
                                .iter()
                                .rev()
                                .find(|r| r.contains(rel_mx, rel_my))
                                .map(|r| r.id.as_str());
                            if let Some((1, armed_id)) = armed_btn.take() {
                                if rel_hit == Some(armed_id.as_str()) {
                                    if armed_id == "nav:back" {
                                        pending_actions.push("nav_back".into());
                                    } else if armed_id == "nav:fwd" {
                                        pending_actions.push("nav_fwd".into());
                                    } else if armed_id == "nav:up" {
                                        pending_actions.push("nav_up".into());
                                    } else if armed_id == "addr:refresh" {
                                        pending_actions.push("refresh".into());
                                    } else if armed_id == "ftab:new" {
                                        pending_actions.push("new_tab".into());
                                    } else if let Some(ti_s) = armed_id.strip_prefix("ftab_close:") {
                                        if let Ok(ti) = ti_s.parse::<usize>() {
                                            pending_actions.push(format!("close_tab_idx:{ti}"));
                                        }
                                    } else if let Some(rest) = armed_id.strip_prefix("unpin:navpin:") {
                                        if let Ok(pi) = rest.parse::<usize>() {
                                            if pi < cfg.pins.len() {
                                                cfg.pins.remove(pi);
                                                cfg.save_pins();
                                            }
                                        }
                                    }
                                }
                                need_redraw = true;
                            }
                            if let Some(cbtn) = caption.release_button(rel_hit) {
                                match cbtn {
                                    titlebar::CaptionButton::Close => {
                                        file_drag = None;
                                        cancel_archive_drag_stage(&mut archive_stage);
                                        quick_look = None;
                                        quick_look_cache.clear();
                                        ql_sb_grab = None;
                                        drag_ghost.hide(&conn);
                                        xdnd_source.cancel(&conn, win);
                                        if is_daemon {
                                            visible = false;
                                            let _ = conn.unmap_window(win);
                                            surf.release(&conn);
                                            let _ = conn.flush();
                                            mapped = false;
                                        } else {
                                            STOP.store(true, Ordering::SeqCst);
                                        }
                                    }
                                    titlebar::CaptionButton::Min => {
                                        iconify_window(&conn, root, win);
                                    }
                                    titlebar::CaptionButton::Max => {
                                        toggle_wm_maximize(&conn, root, win, wm_atoms.as_ref());
                                    }
                                }
                                need_redraw = true;
                                continue;
                            }
                            dragging_search_sel = false;
                            dragging_addr_sel = false;
                            dragging_rename_sel = false;
                            drag_ghost.hide(&conn);
                            if let Some(drag) = file_drag.take() {
                                cancel_archive_drag_stage(&mut archive_stage);
                                if drag.active {
                                    cursors.set(&conn, win, CursorKind::Arrow);
                                    let mx = br.event_x as i32;
                                    let my = br.event_y as i32;
                                    let rx = br.root_x as i32;
                                    let ry = br.root_y as i32;
                                    let ctrl = (u16::from(br.state) & 4) != 0;
                                    let shift = (u16::from(br.state) & 1) != 0;
                                    let inside_win = mx >= 0
                                        && my >= 0
                                        && mx < cur_w as i32
                                        && my < cur_h as i32;
                                    let on_self = inside_win
                                        && drag_ghost::topmost_is_self(&conn, root, win, None, rx, ry);

                                    if !on_self && xdnd_source.is_active() && xdnd_source.current_target().is_none() {
                                        let act = explorer_xdnd_action(&xdnd_source, ctrl, shift);
                                        xdnd_source.update_motion_with_action(&conn, root, win, rx, ry, br.time, act);
                                    }
                                    if !on_self && xdnd_source.current_target().is_some() {
                                        // External XDND drop (keeps uri_payload alive for async SelectionRequests!)
                                        let _ = xdnd_source.finish_drop(&conn, win, br.time);
                                    } else {
                                        xdnd_source.cancel(&conn, win);
                                        let hit_id = layout.hits.iter().rev().find(|r| r.contains(mx, my)).map(|r| r.id.as_str());
                                        let arc_target = on_self
                                            .then(|| {
                                                archive_drop_target(
                                                    hit_id,
                                                    rect_contains(layout.content_rect, mx, my),
                                                    layout.pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my)),
                                                    &tabs,
                                                    active_tab,
                                                    secondary_tab.as_ref(),
                                                )
                                            })
                                            .flatten();
                                        if let Some((archive, inner_dir)) = arc_target {
                                            // Into an archive: the items are added (copied) on the fly
                                            let same_place = drag
                                                .archive_src
                                                .as_ref()
                                                .is_some_and(|(a, inner, _)| *a == archive && *inner == inner_dir);
                                            if same_place {
                                                // Dropped back where it came from
                                            } else if let Some(why) = archive_write::write_refusal(&archive) {
                                                status_notice = Some((why, Instant::now()));
                                            } else {
                                                let mut repaint_host = || {
                                                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                                                };
                                                match start_archive_add(
                                                    archive, inner_dir, drag.paths.clone(), false, &conn, screen_num, win, &mut text, &pal, scale, &mut active_jobs,
                                                    &mut repaint_host,
                                                ) {
                                                    Ok(job) => archive_jobs.extend(job),
                                                    Err(why) => status_notice = Some((why, Instant::now())),
                                                }
                                            }
                                        } else if on_self {
                                            let mut repaint_host = || {
                                                repaint_front_buffer(&surf, &conn, win, gc, depth);
                                            };
                                            execute_internal_drop(
                                                &conn,
                                                screen_num,
                                                win,
                                                &mut text,
                                                &pal,
                                                scale,
                                                mx,
                                                my,
                                                ctrl,
                                                shift,
                                                drag.staged,
                                                &drag.paths,
                                                &layout,
                                                &tabs,
                                                active_tab,
                                                secondary_tab.as_ref(),
                                                dual_pane,
                                                active_pane,
                                                &mut cfg,
                                                &local_drives,
                                                &net_drives,
                                                &mut active_jobs,
                                                &mut status_notice,
                                                &mut repaint_host,
                                            );
                                        }
                                    }
                                    need_redraw = true;
                                } else if drag.staging {
                                    xdnd_source.cancel(&conn, win);
                                    cursors.set(&conn, win, CursorKind::Arrow);
                                    need_redraw = true;
                                } else {
                                    xdnd_source.cancel(&conn, win);
                                    if drag.collapse_on_release {
                                        let tab = &mut tabs[active_tab];
                                        if drag.pressed_idx < tab.entries.len() {
                                            tab.selected.clear();
                                            tab.selected.insert(drag.pressed_idx);
                                            tab.anchor = Some(drag.pressed_idx);
                                            tab.focus_idx = Some(drag.pressed_idx);
                                            need_redraw = true;
                                        }
                                    } else if drag.rename_on_release {
                                        let tab = &mut tabs[active_tab];
                                        if tab.loc.as_dir().is_some()
                                            || matches!(tab.loc, Location::Search { .. } | Location::Recent)
                                        {
                                            if let Some(ent) = tab.entries.get(drag.pressed_idx) {
                                                // Armed, not started: a double-click's second press
                                                // (or any other input) cancels it first.
                                                pending_slow_rename = Some(PendingSlowRename {
                                                    tab: active_tab,
                                                    idx: drag.pressed_idx,
                                                    path: ent.path.clone(),
                                                    due: Instant::now() + SLOW_RENAME_DELAY,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            if dragging_splitter {
                                dragging_splitter = false;
                                cfg.save_key("nav_width", json!(cfg.nav_width));
                            }
                            if dragging_col.take().is_some() {
                                cfg.save_key("columns", json!(cfg.col_widths));
                                cursors.set(&conn, win, CursorKind::Arrow);
                            }
                            if dragging_zoom {
                                dragging_zoom = false;
                                need_redraw = true;
                            }
                            if dragging_nav_scroll || nav_sb_grab.is_some() {
                                dragging_nav_scroll = false;
                                nav_sb_grab = None;
                                need_redraw = true;
                            }
                            if dragging_content_scroll
                                || content_sb_grab.is_some()
                                || pane2_sb_grab.is_some()
                            {
                                dragging_content_scroll = false;
                                content_sb_grab = None;
                                pane2_sb_grab = None;
                                need_redraw = true;
                            }
                            if rubber_origin.is_some() || rubber_band.is_some() || rubber_base_sel.is_some() {
                                rubber_origin = None;
                                rubber_band = None;
                                rubber_base_sel = None;
                                need_redraw = true;
                            }
                            if ql_sb_grab.take().is_some() {
                                need_redraw = true;
                            }
                        }
                        Event::KeyPress(kp) => {
                            let ks = normalize_shortcut_keysym(pkeys.group0_keysym(kp.detail));
                            let mods = u16::from(kp.state);
                            let ctrl = (mods & 4) != 0;
                            let shift = (mods & 1) != 0;
                            let alt = (mods & 8) != 0;
                            pending_slow_rename = None;
                            if inline_rename.is_none() {
                                last_click = None;
                            }

                            // Keyboard input clears any stale right-click context targets immediately
                            // (unless a context menu from this batch is about to open).
                            if pending_ctx_menu.is_none() {
                                pending_ctx_paths = None;
                                pending_drive_ctx = None;
                            }

                            // Cancel active middle-click autoscroll, file drag or marquee selection on Escape
                            if ks == XK_ESCAPE && autoscroll.take().is_some() {
                                cursors.set(&conn, win, CursorKind::Arrow);
                                need_redraw = true;
                                continue;
                            }
                            if ks == XK_ESCAPE
                                && (file_drag.as_ref().is_some_and(|d| d.active || d.staging)
                                    || xdnd_source.is_active()
                                    || xdnd_source.has_pending_drop())
                            {
                                file_drag = None;
                                cancel_archive_drag_stage(&mut archive_stage);
                                drag_ghost.hide(&conn);
                                xdnd_source.cancel(&conn, win);
                                cursors.set(&conn, win, CursorKind::Arrow);
                                need_redraw = true;
                                continue;
                            }
                            if ks == XK_ESCAPE && (rubber_origin.is_some() || rubber_band.is_some()) {
                                rubber_origin = None;
                                rubber_band = None;
                                rubber_base_sel = None;
                                need_redraw = true;
                                continue;
                            }

                            // Inline F2 / Slow-Click Rename mode (full cursor, selection, UTF-8/Cyrillic, clipboard)
                            if inline_rename.is_some() {
                                if ks == XK_ESCAPE {
                                    inline_rename = None;
                                    dragging_rename_sel = false;
                                    rename_click_streak = None;
                                    need_redraw = true;
                                } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                                    dragging_rename_sel = false;
                                    rename_click_streak = None;
                                    let ren_tab = if dual_pane && active_pane == 1 {
                                        secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                    } else {
                                        &mut tabs[active_tab]
                                    };
                                    commit_inline_rename(
                                        &mut inline_rename,
                                        ren_tab,
                                        &cfg,
                                        &mut undo_stack,
                                        &mut status_notice,
                                    );
                                    need_redraw = true;
                                } else if let Some(ref mut ren) = inline_rename {
                                    if ctrl && ks == b'a' as u32 {
                                        ren.select_all();
                                        need_redraw = true;
                                    } else if ctrl && ks == b'c' as u32 {
                                        let sel = ren.selected_text();
                                        let txt = if sel.is_empty() { ren.text.clone() } else { sel.to_string() };
                                        clipboard.set_text(&conn, win, txt);
                                    } else if ctrl && ks == b'x' as u32 {
                                        let sel = ren.selected_text();
                                        if !sel.is_empty() {
                                            clipboard.set_text(&conn, win, sel.to_string());
                                            ren.delete_selection();
                                            need_redraw = true;
                                        }
                                    } else if ctrl && ks == b'v' as u32 {
                                        if let Some(pasted) = clipboard.read_text(&conn, win, false, Duration::from_millis(250)) {
                                            if ren.insert_str(&pasted) {
                                                need_redraw = true;
                                            }
                                        }
                                    } else if ks == XK_BACKSPACE {
                                        let changed = if ctrl { ren.backspace_word() } else { ren.backspace() };
                                        if changed {
                                            need_redraw = true;
                                        }
                                    } else if ks == XK_DELETE || ks == XK_KP_DELETE {
                                        let changed = if ctrl { ren.delete_word_forward() } else { ren.delete_forward() };
                                        if changed {
                                            need_redraw = true;
                                        }
                                    } else if ks == XK_LEFT {
                                        if ctrl {
                                            ren.move_word_left(shift);
                                        } else {
                                            ren.move_left(shift);
                                        }
                                        need_redraw = true;
                                    } else if ks == XK_RIGHT {
                                        if ctrl {
                                            ren.move_word_right(shift);
                                        } else {
                                            ren.move_right(shift);
                                        }
                                        need_redraw = true;
                                    } else if ks == XK_HOME {
                                        ren.move_home(shift);
                                        need_redraw = true;
                                    } else if ks == XK_END {
                                        ren.move_end(shift);
                                        need_redraw = true;
                                    } else if !ctrl && !alt {
                                        let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                            let sym = pkeys.shifted_keysym(kp.detail, shift);
                                            keysym_to_char(sym)
                                        });
                                        if let Some(c) = ch {
                                            if ren.insert_char(c) {
                                                need_redraw = true;
                                            }
                                        }
                                    }
                                }
                                continue;
                            }

                            // Inline Address Bar edit mode (full cursor, selection, Ctrl+A/C/X/V, Tab autocomplete, smb/sftp mount)
                            if addr_editing {
                                if ks == XK_ESCAPE {
                                    addr_editing = false;
                                    need_redraw = true;
                                } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                                    let typed = addr_edit.text.trim().to_string();
                                    addr_editing = false;
                                    if !typed.is_empty() {
                                        cfg.push_address_history(&typed);
                                        if typed.starts_with("smb://") || typed.starts_with("sftp://") || typed.starts_with("\\\\") {
                                            pending_actions.push(format!("mount_and_open_uri:{typed}"));
                                        } else {
                                            let (loc, sel) = parse_target_with_drives(&typed, false, &local_drives, &net_drives);
                                            icons.cancel_pending_folder_thumbs();
                                            // The address bar works on the active pane
                                            let target = match secondary_tab.as_mut() {
                                                Some(t2) if dual_pane && active_pane == 1 => t2,
                                                _ => &mut tabs[active_tab],
                                            };
                                            target.navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                            apply_saved_folder_pref(target, cfg.folders_first);
                                            if let Some(sp) = sel {
                                                if let Some(i) = target.entries.iter().position(|e| e.path == sp) {
                                                    target.selected.insert(i);
                                                }
                                            }
                                            window_geom::set_window_title(
                                                &conn,
                                                win,
                                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                            );
                                        }
                                    }
                                    need_redraw = true;
                                } else if ks == XK_TAB {
                                    if let Some(comp) = autocomplete_address_path(&addr_edit.text) {
                                        addr_edit.set_text_end(comp);
                                        need_redraw = true;
                                    }
                                } else if ctrl && ks == b'a' as u32 {
                                    addr_edit.select_all();
                                    need_redraw = true;
                                } else if ctrl && ks == b'c' as u32 {
                                    let sel = addr_edit.selected_text();
                                    let txt = if sel.is_empty() { addr_edit.text.clone() } else { sel.to_string() };
                                    clipboard.set_text(&conn, win, txt);
                                } else if ctrl && ks == b'x' as u32 {
                                    let sel = addr_edit.selected_text();
                                    if !sel.is_empty() {
                                        clipboard.set_text(&conn, win, sel.to_string());
                                        addr_edit.delete_selection();
                                        need_redraw = true;
                                    }
                                } else if ctrl && ks == b'v' as u32 {
                                    if let Some(pasted) = clipboard.read_text(&conn, win, false, Duration::from_millis(250)) {
                                        if addr_edit.insert_str(&pasted) {
                                            need_redraw = true;
                                        }
                                    }
                                } else if ks == XK_BACKSPACE {
                                    let changed = if ctrl { addr_edit.backspace_word() } else { addr_edit.backspace() };
                                    if changed {
                                        need_redraw = true;
                                    }
                                } else if ks == XK_DELETE || ks == XK_KP_DELETE {
                                    if addr_edit.delete_forward() {
                                        need_redraw = true;
                                    }
                                } else if ks == XK_LEFT {
                                    addr_edit.move_left(shift);
                                    need_redraw = true;
                                } else if ks == XK_RIGHT {
                                    addr_edit.move_right(shift);
                                    need_redraw = true;
                                } else if ks == XK_HOME {
                                    addr_edit.move_home(shift);
                                    need_redraw = true;
                                } else if ks == XK_END {
                                    addr_edit.move_end(shift);
                                    need_redraw = true;
                                } else if !ctrl && !alt {
                                    let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                        let sym = pkeys.shifted_keysym(kp.detail, shift);
                                        keysym_to_char(sym)
                                    });
                                    if let Some(c) = ch {
                                        if addr_edit.insert_char(c) {
                                            need_redraw = true;
                                        }
                                    }
                                }
                                continue;
                            }

                            // Search box typing mode (full LineEditState caret/selection editing; Down enters file list!)
                            if search_focused {
                                let is_global_passthrough = (ctrl && matches!(ks, k if k == b't' as u32 || k == b'w' as u32 || k == b'n' as u32))
                                    || (alt && matches!(ks, XK_LEFT | XK_RIGHT | XK_UP))
                                    || ks == XK_F5;
                                if !is_global_passthrough {
                                    if search_edit.text != tabs[active_tab].filter {
                                        search_edit = LineEditState::from_end(tabs[active_tab].filter.clone());
                                    }
                                    let mut text_changed = false;
                                    if ks == XK_DOWN {
                                        search_focused = false;
                                        dragging_search_sel = false;
                                        let tab = &mut tabs[active_tab];
                                        if let Some(&first_idx) = tab.filtered.first() {
                                            tab.selected.clear();
                                            tab.selected.insert(first_idx);
                                            tab.anchor = Some(first_idx);
                                            tab.scroll = 0;
                                        }
                                        need_redraw = true;
                                    } else if ctrl && ks == b'a' as u32 {
                                        if !search_edit.text.is_empty() {
                                            search_edit.select_all();
                                            need_redraw = true;
                                        }
                                    } else if ctrl && ks == b'c' as u32 {
                                        let sel = search_edit.selected_text();
                                        let txt = if sel.is_empty() { search_edit.text.clone() } else { sel.to_string() };
                                        if !txt.is_empty() {
                                            clipboard.set_text(&conn, win, txt);
                                        }
                                    } else if ctrl && ks == b'x' as u32 {
                                        let sel = search_edit.selected_text();
                                        if !sel.is_empty() {
                                            clipboard.set_text(&conn, win, sel.to_string());
                                            search_edit.delete_selection();
                                            text_changed = true;
                                        } else if !search_edit.text.is_empty() {
                                            clipboard.set_text(&conn, win, search_edit.text.clone());
                                            search_edit = LineEditState::default();
                                            text_changed = true;
                                        }
                                    } else if ctrl && ks == b'v' as u32 {
                                        if let Some(pasted) = clipboard.read_text(&conn, win, false, Duration::from_millis(200)) {
                                            if search_edit.insert_str(&pasted) {
                                                text_changed = true;
                                            }
                                        }
                                    } else if ks == XK_LEFT {
                                        search_edit.move_left(shift);
                                        need_redraw = true;
                                    } else if ks == XK_RIGHT {
                                        search_edit.move_right(shift);
                                        need_redraw = true;
                                    } else if ks == XK_HOME {
                                        search_edit.move_home(shift);
                                        need_redraw = true;
                                    } else if ks == XK_END {
                                        search_edit.move_end(shift);
                                        need_redraw = true;
                                    } else if ks == XK_BACKSPACE {
                                        let changed = if ctrl {
                                            search_edit.backspace_word()
                                        } else {
                                            search_edit.backspace()
                                        };
                                        if changed {
                                            text_changed = true;
                                        }
                                    } else if ks == XK_DELETE || ks == XK_KP_DELETE {
                                        if search_edit.delete_forward() {
                                            text_changed = true;
                                        }
                                    } else if ks == XK_ESCAPE {
                                        search_edit = LineEditState::default();
                                        search_focused = false;
                                        dragging_search_sel = false;
                                        text_changed = true;
                                    } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                                        search_debounce = None;
                                        dragging_search_sel = false;
                                        if !tabs[active_tab].filter.trim().is_empty() {
                                            dispatch_tab_search_async(
                                                &mut tabs[active_tab],
                                                active_tab,
                                                true,
                                                &cfg,
                                                &local_drives,
                                                &net_drives,
                                                &mut search_gen,
                                                &search_tx,
                                                &mut search_loading,
                                            );
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        }
                                        search_focused = false;
                                        need_redraw = true;
                                    } else if !ctrl && !alt {
                                        let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                            let sym = pkeys.shifted_keysym(kp.detail, shift);
                                            keysym_to_char(sym)
                                        });
                                        if let Some(c) = ch {
                                            if search_edit.insert_char(c) {
                                                text_changed = true;
                                            }
                                        }
                                    }
                                    if text_changed {
                                        tabs[active_tab].filter = search_edit.text.clone();
                                        let is_empty = tabs[active_tab].filter.trim().is_empty();
                                        let will_recurse = !is_empty
                                            && matches!(tabs[active_tab].loc, Location::ThisPc | Location::Search { .. });
                                        if will_recurse {
                                            // Debounce recursive background search by 200 ms while typing.
                                            search_debounce = Some((
                                                Instant::now() + Duration::from_millis(200),
                                                active_tab,
                                                false,
                                            ));
                                        } else {
                                            search_debounce = None;
                                            dispatch_tab_search_async(
                                                &mut tabs[active_tab],
                                                active_tab,
                                                false,
                                                &cfg,
                                                &local_drives,
                                                &net_drives,
                                                &mut search_gen,
                                                &search_tx,
                                                &mut search_loading,
                                            );
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        }
                                        need_redraw = true;
                                    }
                                    continue;
                                }
                            }

                            // Local Quick-Filter Bar typing mode (`Ctrl+I` — filters current folder without deep search!)
                            if tabs[active_tab].quick_filter_open {
                                if ks == XK_ESCAPE {
                                    tabs[active_tab].quick_filter.clear();
                                    tabs[active_tab].quick_filter_open = false;
                                    tabs[active_tab].apply_filter();
                                    need_redraw = true;
                                    continue;
                                } else if ks == XK_RETURN || ks == XK_KP_ENTER || ks == XK_DOWN {
                                    tabs[active_tab].quick_filter_open = false;
                                    if let Some(&first_idx) = tabs[active_tab].filtered.first() {
                                        tabs[active_tab].selected.clear();
                                        tabs[active_tab].selected.insert(first_idx);
                                        tabs[active_tab].anchor = Some(first_idx);
                                    }
                                    need_redraw = true;
                                    continue;
                                } else if ks == XK_BACKSPACE {
                                    tabs[active_tab].quick_filter.pop();
                                    tabs[active_tab].apply_filter();
                                    tabs[active_tab].scroll = 0;
                                    need_redraw = true;
                                    continue;
                                } else if !ctrl && !alt {
                                    let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                        let sym = pkeys.shifted_keysym(kp.detail, shift);
                                        keysym_to_char(sym)
                                    });
                                    if let Some(c) = ch {
                                        tabs[active_tab].quick_filter.push(c);
                                        tabs[active_tab].apply_filter();
                                        tabs[active_tab].scroll = 0;
                                        need_redraw = true;
                                        continue;
                                    }
                                }
                            }

                            // Details Pane inline Tags editor input
                            if details_pane_state.tags_editing {
                                if ks == XK_ESCAPE {
                                    details_pane_state.tags_editing = false;
                                    details_pane_state.tags_edit =
                                        LineEditState::from_end(details_pane_state.tags.join(", "));
                                    need_redraw = true;
                                    continue;
                                } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                                    if details_pane_state.commit_tags() {
                                        status_notice = Some(("Saved tags".into(), Instant::now()));
                                    }
                                    need_redraw = true;
                                    continue;
                                } else if ks == XK_BACKSPACE {
                                    details_pane_state.tags_edit.backspace();
                                    need_redraw = true;
                                    continue;
                                } else if !ctrl && !alt {
                                    let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                        let sym = pkeys.shifted_keysym(kp.detail, shift);
                                        keysym_to_char(sym)
                                    });
                                    if let Some(c) = ch {
                                        if !c.is_control() {
                                            details_pane_state.tags_edit.insert_char(c);
                                            need_redraw = true;
                                            continue;
                                        }
                                    }
                                }
                                continue;
                            }

                            if !tabs[active_tab].quick_filter_open {
                                let is_pane2 = dual_pane && active_pane == 1 && secondary_tab.is_some();
                                let (vcols, vrows, mmax) = if is_pane2 {
                                    (layout.pane2_visible_cols, layout.pane2_visible_rows, layout.pane2_max_scroll)
                                } else {
                                    (layout.visible_cols, layout.visible_rows, layout.max_scroll)
                                };
                                let ql_tab = if is_pane2 {
                                    secondary_tab.as_mut().unwrap()
                                } else {
                                    &mut tabs[active_tab]
                                };
                                match handle_quick_look_key(
                                    &mut quick_look,
                                    ks,
                                    ctrl,
                                    shift,
                                    alt,
                                    ql_tab,
                                    &mut icons,
                                    &mut quick_look_cache,
                                    vcols,
                                    vrows,
                                    mmax,
                                    layout.quicklook_max_scroll,
                                    layout.quicklook_page_rows,
                                    cur_w as i32,
                                    cur_h as i32,
                                    scale,
                                ) {
                                    QuickLookKeyAction::Consumed { redraw } => {
                                        if redraw {
                                            type_ahead_buf.clear();
                                            type_ahead_ts = None;
                                            need_redraw = true;
                                        }
                                        continue;
                                    }
                                    QuickLookKeyAction::OpenCurrent => {
                                        pending_actions.push("open".into());
                                        need_redraw = true;
                                        continue;
                                    }
                                    QuickLookKeyAction::NotHandled => {}
                                }
                            }

                            // Global Explorer keyboard shortcuts (layout-independent group0 keysym)
                            if ks == XK_F1 {
                                pending_actions.push("about".into());
                            } else if ks == XK_F2 {
                                pending_actions.push("rename".into());
                            } else if ks == XK_F3 {
                                pending_actions.push("toggle_dual_pane".into());
                            } else if shift && ks == XK_F5 {
                                pending_actions.push("dual_copy".into());
                            } else if shift && ks == XK_F6 {
                                pending_actions.push("dual_move".into());
                            } else if ks == XK_F5 || (ctrl && ks == b'r' as u32) {
                                pending_actions.push("refresh".into());
                            } else if alt && ks == b'p' as u32 {
                                pending_actions.push("toggle_details_pane".into());
                            } else if !ctrl && !alt && !shift && ks == XK_TAB && dual_pane && secondary_tab.is_some() {
                                active_pane = 1 - active_pane;
                                need_redraw = true;
                            } else if ks == XK_F11 {
                                toggle_wm_maximize(&conn, root, win, wm_atoms.as_ref());
                            } else if ks == XK_MENU || (shift && ks == XK_F10) {
                                // Open context menu at selected item (or content pane center)
                                let (win_x, win_y) = window_geom::query_outer_geometry(&conn, root, win)
                                    .map(|(ox, oy, _, _)| (ox, oy))
                                    .unwrap_or((0, 0));
                                let tab = &tabs[active_tab];
                                let (px, py) = if let Some(sel_idx) = tab.anchor.or_else(|| tab.selected.iter().next().copied()) {
                                    layout
                                        .item_rects
                                        .iter()
                                        .find(|r| r.0 == sel_idx)
                                        .map(|r| (win_x + r.1 + render::sp(40, scale), win_y + r.2 + r.4))
                                        .unwrap_or((win_x + layout.content_rect.0 + 40, win_y + layout.content_rect.1 + 40))
                                } else {
                                    (win_x + layout.content_rect.0 + 40, win_y + layout.content_rect.1 + 40)
                                };
                                let has_clip = clipboard_has_pasteable(&clip_files, &clipboard, &conn, win);
                                let (_, raw) = build_file_context_menu_raw(tab, &cfg, has_clip, &undo_stack, &local_drives);
                                pending_ctx_default_keys = menu_order::default_menu_keys(&raw);
                                let items = build_file_context_menu_with_drives(tab, &cfg, has_clip, &undo_stack, &local_drives, false);
                                let captured = (!tab.selected.is_empty()).then(|| tab.selected_paths());
                                pending_ctx_paths = captured.clone();
                                pending_ctx_menu = Some(PendingCtxMenu {
                                    items,
                                    rx: px,
                                    ry: py,
                                    ctx_paths: captured,
                                    drive_ctx: None,
                                });
                            } else if alt && ks == XK_LEFT {
                                pending_actions.push("nav_back".into());
                            } else if alt && ks == XK_RIGHT {
                                pending_actions.push("nav_fwd".into());
                            } else if alt && ks == XK_UP {
                                pending_actions.push("nav_up".into());
                            } else if alt && ks == XK_RETURN {
                                pending_actions.push("props".into());
                            } else if alt && (b'1' as u32..=b'9' as u32).contains(&ks) {
                                let ti = (ks - b'1' as u32) as usize;
                                if ti < tabs.len() {
                                    active_tab = ti;
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            } else if ctrl && (ks == XK_PRIOR || ks == XK_NEXT) {
                                if tabs.len() > 1 {
                                    active_tab = if ks == XK_PRIOR {
                                        (active_tab + tabs.len() - 1) % tabs.len()
                                    } else {
                                        (active_tab + 1) % tabs.len()
                                    };
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            } else if (ctrl && ks == b'l' as u32) || (alt && ks == b'd' as u32) {
                                addr_editing = true;
                                addr_edit = LineEditState::from_selected(
                                    pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref())
                                        .loc
                                        .address_text(),
                                );
                                need_redraw = true;
                            } else if ctrl && ks == b'i' as u32 {
                                tabs[active_tab].quick_filter_open = !tabs[active_tab].quick_filter_open;
                                if !tabs[active_tab].quick_filter_open {
                                    tabs[active_tab].quick_filter.clear();
                                    tabs[active_tab].apply_filter();
                                }
                                need_redraw = true;
                            } else if ctrl && (ks == b'f' as u32 || ks == b'e' as u32) {
                                search_focused = true;
                                search_edit = LineEditState::from_selected(tabs[active_tab].filter.clone());
                                dragging_search_sel = false;
                                need_redraw = true;
                            } else if ctrl && shift && ks == b't' as u32 {
                                // Reopen last closed tab!
                                if let Some(reopen_loc) = closed_tabs.pop() {
                                    let mut nt = ExplorerTab::new(
                                        reopen_loc,
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        SortBy::Name,
                                        false,
                                        cfg.folders_first,
                                    );
                                    nt.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    apply_saved_folder_pref(&mut nt, cfg.folders_first);
                                    tabs.push(nt);
                                    active_tab = tabs.len() - 1;
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            } else if ctrl && ks == b't' as u32 {
                                pending_actions.push("new_tab".into());
                            } else if ctrl && !shift && ks == b'n' as u32 {
                                pending_actions.push("new_window".into());
                            } else if ctrl && ks == b'w' as u32 {
                                pending_actions.push("close_tab".into());
                            } else if ctrl && ks == XK_TAB {
                                if tabs.len() > 1 {
                                    active_tab = if shift {
                                        (active_tab + tabs.len() - 1) % tabs.len()
                                    } else {
                                        (active_tab + 1) % tabs.len()
                                    };
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            } else if ctrl && shift && ks == b'n' as u32 {
                                pending_actions.push("new_folder".into());
                            } else if ctrl && ks == b'h' as u32 {
                                pending_actions.push("toggle_hidden".into());
                            } else if let Some(act_id) = shortcut_action_for_key(ks, ctrl, shift, alt) {
                                pending_actions.push(act_id.into());
                            } else if ctrl && ks == 0x20 {
                                pending_actions.push("quick_look".into());
                            } else if ks == XK_BACKSPACE {
                                pending_actions.push("nav_back".into());
                            } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                                if tabs[active_tab].loc == Location::ThisPc {
                                    if let Some(ref dkey) = selected_drive_key {
                                        if let Some(drv) = local_drives.iter().chain(net_drives.iter()).find(|d| &d.key == dkey).cloned() {
                                            pending_drive_ctx = Some(drv);
                                            pending_actions.push("open_drive".into());
                                        }
                                    }
                                } else {
                                    pending_actions.push("open".into());
                                }
                            } else if ks == XK_ESCAPE {
                                if !type_ahead_buf.is_empty() {
                                    type_ahead_buf.clear();
                                    type_ahead_ts = None;
                                    need_redraw = true;
                                } else if !tabs[active_tab].quick_filter.is_empty() || tabs[active_tab].quick_filter_open {
                                    tabs[active_tab].quick_filter.clear();
                                    tabs[active_tab].quick_filter_open = false;
                                    tabs[active_tab].apply_filter();
                                    need_redraw = true;
                                } else if !tabs[active_tab].filter.is_empty()
                                    || matches!(tabs[active_tab].loc, Location::Search { .. })
                                {
                                    search_debounce = None;
                                    tabs[active_tab].filter.clear();
                                    search_edit = LineEditState::default();
                                    dragging_search_sel = false;
                                    dispatch_tab_search_async(
                                        &mut tabs[active_tab],
                                        active_tab,
                                        false,
                                        &cfg,
                                        &local_drives,
                                        &net_drives,
                                        &mut search_gen,
                                        &search_tx,
                                        &mut search_loading,
                                    );
                                    window_geom::set_window_title(
                                        &conn,
                                        win,
                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                    );
                                    need_redraw = true;
                                } else if !cut_paths.is_empty() {
                                    cut_paths.clear();
                                    clip_is_cut = false;
                                    need_redraw = true;
                                }
                            } else if matches!(ks, XK_DOWN | XK_UP | XK_LEFT | XK_RIGHT | XK_HOME | XK_END | XK_PRIOR | XK_NEXT) {
                                let cols = layout.visible_cols.max(1) as usize;
                                let vis_rows = layout.visible_rows.max(1) as usize;
                                if tabs[active_tab].loc == Location::ThisPc {
                                    // Grid-aware keyboard navigation over This PC drive tiles!
                                    let all_keys: Vec<String> = local_drives
                                        .iter()
                                        .chain(net_drives.iter())
                                        .map(|d| d.key.clone())
                                        .collect();
                                    if !all_keys.is_empty() {
                                        let cur = selected_drive_key
                                            .as_ref()
                                            .and_then(|k| all_keys.iter().position(|x| x == k));
                                        let next = match (cur, ks) {
                                            (None, _) => 0,
                                            (Some(p), XK_RIGHT) => (p + 1).min(all_keys.len() - 1),
                                            (Some(p), XK_LEFT) => p.saturating_sub(1),
                                            (Some(p), XK_DOWN) => (p + cols).min(all_keys.len() - 1),
                                            (Some(p), XK_UP) => p.saturating_sub(cols),
                                            (Some(_), XK_HOME) => 0,
                                            (Some(_), XK_END) => all_keys.len() - 1,
                                            (Some(p), _) => p,
                                        };
                                        selected_drive_key = Some(all_keys[next].clone());
                                        need_redraw = true;
                                    }
                                } else {
                                    let is_p2 = dual_pane && active_pane == 1 && secondary_tab.is_some();
                                    let tab = if is_p2 {
                                        secondary_tab.as_mut().unwrap()
                                    } else {
                                        &mut tabs[active_tab]
                                    };
                                    // Expandable folders in Details view: Right expands folder / enters children,
                                    // Left collapses expanded folder / jumps to parent folder.
                                    if tab.view == ViewMode::Details
                                        && tab.loc.has_tree()
                                        && !shift
                                        && (ks == XK_RIGHT || ks == XK_LEFT)
                                    {
                                        if let Some(cur_idx) = tab.anchor.or_else(|| tab.selected.iter().next().copied()) {
                                            if let Some(ent) = tab.entries.get(cur_idx) {
                                                if ks == XK_RIGHT && ent.is_dir {
                                                    if !tab.is_expanded(&ent.path) {
                                                        if tab.expand_dir(cur_idx, cfg.show_hidden, cfg.folders_first) {
                                                            need_redraw = true;
                                                            continue;
                                                        }
                                                    } else if let Some(pos) = tab.filtered.iter().position(|&x| x == cur_idx) {
                                                        if let Some(&next_idx) = tab.filtered.get(pos + 1) {
                                                            if tab.entry_depth(next_idx) > tab.entry_depth(cur_idx) {
                                                                tab.selected.clear();
                                                                tab.selected.insert(next_idx);
                                                                tab.anchor = Some(next_idx);
                                                                need_redraw = true;
                                                                continue;
                                                            }
                                                        }
                                                    }
                                                } else if ks == XK_LEFT {
                                                    if ent.is_dir && tab.is_expanded(&ent.path) {
                                                        if tab.collapse_dir(cur_idx) {
                                                            need_redraw = true;
                                                            continue;
                                                        }
                                                    } else if let Some(parent_idx) = tab.parent_idx_of(cur_idx) {
                                                        tab.selected.clear();
                                                        tab.selected.insert(parent_idx);
                                                        tab.anchor = Some(parent_idx);
                                                        need_redraw = true;
                                                        continue;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    let (vcols, vrows, mmax) = if is_p2 {
                                        (layout.pane2_visible_cols, layout.pane2_visible_rows, layout.pane2_max_scroll)
                                    } else {
                                        (layout.visible_cols, layout.visible_rows, layout.max_scroll)
                                    };
                                    if let Some(next_pos) = step_keyboard_selection(tab, ks, shift, cols, vis_rows) {
                                        ensure_pos_visible(tab, next_pos, vcols, vrows, mmax);
                                        need_redraw = true;
                                    }
                                }
                            } else if ctrl && shift && (b'1' as u32..=b'6' as u32).contains(&ks) {
                                let modes = [
                                    "view:xlarge",
                                    "view:large",
                                    "view:medium",
                                    "view:small",
                                    "view:list",
                                    "view:details",
                                ];
                                pending_actions.push(modes[(ks - b'1' as u32) as usize].into());
                            } else if !ctrl && !alt && tabs[active_tab].loc != Location::ThisPc {
                                // Type-ahead quick jump: typing printable chars selects the matching item!
                                let ch = xkb_text.decode_char(kp.detail, mods).or_else(|| {
                                    let sym = pkeys.shifted_keysym(kp.detail, shift);
                                    keysym_to_char(sym)
                                });
                                if let Some(c) = ch {
                                    if !c.is_control() {
                                        if type_ahead_ts.is_none_or(|t| t.elapsed() >= Duration::from_millis(900)) {
                                            type_ahead_buf.clear();
                                        }
                                        type_ahead_buf.push(c);
                                        type_ahead_ts = Some(Instant::now());
                                        let q = type_ahead_buf.to_lowercase();
                                        let tab = &mut tabs[active_tab];
                                        let hit_pos = tab
                                            .filtered
                                            .iter()
                                            .position(|&i| tab.entries.get(i).is_some_and(|e| e.name_lower.starts_with(&q)))
                                            .or_else(|| {
                                                tab.filtered
                                                    .iter()
                                                    .position(|&i| tab.entries.get(i).is_some_and(|e| e.name_lower.contains(&q)))
                                            });
                                        if let Some(pos) = hit_pos {
                                            let idx = tab.filtered[pos];
                                            tab.selected.clear();
                                            tab.selected.insert(idx);
                                            tab.anchor = Some(idx);
                                            ensure_pos_visible(tab, pos, layout.visible_cols, layout.visible_rows, layout.max_scroll);
                                        }
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        // Apply final coalesced motion event (once per pass)
        if let Some((mx, my, rx, ry, mstate, mtime)) = motion.take_final() {
            if dragging_rename_sel {
                if (mstate & 256) == 0 {
                    dragging_rename_sel = false;
                } else if let (Some(ref mut ren), Some(r)) = (&mut inline_rename, layout.rename_rect) {
                    let ci = render::rename_cursor_from_click(&mut text, ren, r, mx, scale);
                    if ren.cursor != ci {
                        ren.cursor = ci;
                        need_redraw = true;
                    }
                }
            } else if dragging_search_sel {
                if (mstate & 256) == 0 {
                    dragging_search_sel = false;
                } else {
                    let ci = render::line_edit_cursor_from_x(
                        &mut text,
                        &search_edit.text,
                        layout.search_text_x,
                        layout.search_scroll_x,
                        mx,
                        scale,
                    );
                    if search_edit.cursor != ci {
                        search_edit.cursor = ci;
                        need_redraw = true;
                    }
                }
            } else if dragging_addr_sel {
                if (mstate & 256) == 0 {
                    dragging_addr_sel = false;
                } else {
                    let ci = render::line_edit_cursor_from_x(
                        &mut text,
                        &addr_edit.text,
                        layout.addr_text_x,
                        layout.addr_scroll_x,
                        mx,
                        scale,
                    );
                    if addr_edit.cursor != ci {
                        addr_edit.cursor = ci;
                        need_redraw = true;
                    }
                }
            } else {
            let mut drag_ctx = FileDragCtx {
                screen_num,
                root,
                depth,
                cur_w,
                cur_h,
                text: &mut text,
                icons: &mut icons,
                pal: &pal,
                file_drag: &mut file_drag,
                archive_stage: &mut archive_stage,
                stage_wake_tx: &stage_wake_tx,
                drag_ghost: &mut drag_ghost,
                xdnd_source: &mut xdnd_source,
            };
            handle_motion(
                &conn,
                win,
                &mut cursors,
                &layout,
                mx,
                my,
                rx,
                ry,
                mstate,
                mtime,
                scale,
                &mut cfg,
                &mut hover_id,
                &mut dragging_splitter,
                &mut dragging_col,
                &mut dragging_zoom,
                &mut dragging_nav_scroll,
                &mut dragging_content_scroll,
                &mut nav_sb_grab,
                &mut content_sb_grab,
                &mut pane2_sb_grab,
                &mut ql_sb_grab,
                &mut quick_look,
                &mut autoscroll,
                &mut nav_scroll,
                &mut rubber_origin,
                &mut rubber_band,
                &mut rubber_base_sel,
                &mut drag_ctx,
                &mut tabs[active_tab],
                &mut secondary_tab,
                &local_drives,
                &net_drives,
                dual_pane,
                active_pane,
                addr_editing,
                &mut need_redraw,
                win_maximized,
            );
            }
        }

        // Open menubar flyover dropdown via `show_menubar_menu_with_expose`!
        if let Some((mut m_idx, mut root_ax, mut root_ay)) = pending_menu_open.take() {
            if autoscroll.take().is_some() {
                cursors.set(&conn, win, CursorKind::Arrow);
            }
            let win_origin_x = root_ax - layout.menubar_rects[m_idx].1;
            let win_origin_y = root_ay - (layout.menubar_rects[m_idx].2 + layout.menubar_rects[m_idx].4);
            let root_rects: Vec<(i32, i32, i32, i32)> = layout
                .menubar_rects
                .iter()
                .map(|(_, x, y, w, h)| (win_origin_x + *x, win_origin_y + *y, *w, *h))
                .collect();

            loop {
                let tname = layout.menubar_rects[m_idx].0.clone();
                open_menu_tab = Some(tname.clone());
                let items = build_menubar_items_ext(
                    &tname,
                    &tabs[active_tab],
                    &cfg,
                    clipboard_has_pasteable(&clip_files, &clipboard, &conn, win),
                    &undo_stack,
                    tabs.len(),
                    dual_pane,
                );
                // Re-render host with active tab highlight BEFORE opening menu
                {
                    let st = RenderState {
                        tabs: &tabs,
                        active_tab,
                        pins: &cfg.pins,
                        local_drives: &local_drives,
                        net_drives: &net_drives,
                        collapsed_groups: &cfg.collapsed_groups,
                        nav_visible: cfg.nav_visible,
                        nav_width_log: cfg.nav_width,
                        nav_scroll,
                        col_widths_log: cfg.col_widths,
                        native_frame: cfg.native_frame,
                        maximized: false,
                        active_window,
                        frames: &frames,
                        hover_id: None,
                        open_menu_tab: open_menu_tab.as_deref(),
                        selected_drive_key: selected_drive_key.as_deref(),
                        cut_paths: &cut_paths,
                        show_ext: cfg.show_ext,
                        folder_previews: cfg.folder_previews,
                        qa_expanded,
                        pc_expanded,
                        addr_editing,
                        addr_edit: &addr_edit,
                        search_focused,
                        search_edit: &search_edit,
                        search_loading,
                        quick_filter_open: tabs[active_tab].quick_filter_open,
                        quick_filter: &tabs[active_tab].quick_filter,
                        type_ahead_badge: (!type_ahead_buf.is_empty()).then_some(type_ahead_buf.as_str()),
                        inline_rename: inline_rename.as_ref(),
                        dragging_zoom,
                        dragging_nav_scroll,
                        dragging_content_scroll,
                        rubber_band,
                        status_notice: status_notice.as_ref().map(|x| x.0.as_str()),
                        show_col_tags: cfg.show_col_tags,
                        show_col_rating: cfg.show_col_rating,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
                        details_pane: Some(&details_pane_state),
                        secondary_tab: secondary_tab.as_ref(),
                        active_pane,
                        ntfs_banner: None,
                        quick_look: quick_look.as_ref(),
                        autoscroll_anchor: None,
                    };
                    surf.ensure_size(&conn, cur_w, cur_h);
                    let _ = surf.sync_before_draw(&conn);
                    layout = render::render_window(&mut surf, &mut text, &mut icons, &pal, scale, &st, window_radius);
                    let _ = surf.present_and_swap(&conn, win, gc, depth);
                    let _ = conn.flush();
                }

                let mut repaint_host = || {
                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                };
                match context_menu::show_menubar_menu_with_expose(
                    &conn,
                    screen_num,
                    &mut text,
                    &mut icons.loader,
                    &items,
                    root_ax,
                    root_ay,
                    scale,
                    None,
                    Some(pal.light),
                    Some(&mut repaint_host),
                    &root_rects,
                    m_idx,
                ) {
                    MenuOutcome::Picked(id) => {
                        pending_actions.push(id);
                        break;
                    }
                    MenuOutcome::SwitchMenu(next_idx) => {
                        if next_idx < layout.menubar_rects.len() {
                            m_idx = next_idx;
                            root_ax = root_rects[m_idx].0;
                            root_ay = root_rects[m_idx].1 + root_rects[m_idx].3;
                            continue;
                        }
                        break;
                    }
                    MenuOutcome::Closed => break,
                }
            }
            open_menu_tab = None;
            need_redraw = true;
        }

        // Open right-click / dropdown context menu via `show_context_menu_with_expose`
        if let Some(menu) = pending_ctx_menu.take() {
            if autoscroll.take().is_some() {
                cursors.set(&conn, win, CursorKind::Arrow);
            }
            let PendingCtxMenu { items, rx, ry, ctx_paths, drive_ctx } = menu;
            // Paint updated selection highlight cleanly before popping up the menu!
            if visible && need_redraw {
                let st = RenderState {
                    tabs: &tabs,
                    active_tab,
                    pins: &cfg.pins,
                    local_drives: &local_drives,
                    net_drives: &net_drives,
                    collapsed_groups: &cfg.collapsed_groups,
                    nav_visible: cfg.nav_visible,
                    nav_width_log: cfg.nav_width,
                    nav_scroll,
                    col_widths_log: cfg.col_widths,
                    native_frame: cfg.native_frame,
                    maximized: false,
                    active_window,
                    frames: &frames,
                    hover_id: None,
                    open_menu_tab: None,
                    selected_drive_key: selected_drive_key.as_deref(),
                    cut_paths: &cut_paths,
                    show_ext: cfg.show_ext,
                    folder_previews: cfg.folder_previews,
                    qa_expanded,
                    pc_expanded,
                    addr_editing,
                    addr_edit: &addr_edit,
                    search_focused,
                    search_edit: &search_edit,
                    search_loading,
                    quick_filter_open: tabs[active_tab].quick_filter_open,
                    quick_filter: &tabs[active_tab].quick_filter,
                    type_ahead_badge: (!type_ahead_buf.is_empty()).then_some(type_ahead_buf.as_str()),
                    inline_rename: inline_rename.as_ref(),
                    dragging_zoom,
                    dragging_nav_scroll,
                    dragging_content_scroll,
                    rubber_band,
                    status_notice: status_notice.as_ref().map(|x| x.0.as_str()),
                    show_col_tags: cfg.show_col_tags,
                    show_col_rating: cfg.show_col_rating,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
                    details_pane: Some(&details_pane_state),
                    secondary_tab: secondary_tab.as_ref(),
                    active_pane,
                    ntfs_banner: None,
                    quick_look: quick_look.as_ref(),
                    autoscroll_anchor: None,
                };
                surf.ensure_size(&conn, cur_w, cur_h);
                let _ = surf.sync_before_draw(&conn);
                layout = render::render_window(&mut surf, &mut text, &mut icons, &pal, scale, &st, window_radius);
                let _ = surf.present_and_swap(&conn, win, gc, depth);
                let _ = conn.flush();
            }
            let mut repaint_host = || {
                repaint_front_buffer(&surf, &conn, win, gc, depth);
            };
            let menu_geom = context_menu::measure_menu(&items, &mut text, scale);
            let screen = &conn.setup().roots[screen_num];
            let wa = workarea(
                &conn,
                screen.root,
                Rect {
                    x: 0,
                    y: 0,
                    width: i32::from(screen.width_in_pixels),
                    height: i32::from(screen.height_in_pixels),
                },
            );
            let (rx, ry) =
                place_menu(wa, rx, ry, menu_geom.width as i32, menu_geom.height as i32);
            if let Some(id) = context_menu::show_context_menu_with_expose(
                &conn,
                screen_num,
                &mut text,
                &mut icons.loader,
                &items,
                rx,
                ry,
                scale,
                None,
                Some(pal.light),
                Some(&mut repaint_host),
            ) {
                pending_ctx_paths = ctx_paths;
                pending_drive_ctx = drive_ctx;
                pending_actions.push(id);
            } else {
                pending_ctx_paths = None;
                pending_drive_ctx = None;
            }
            need_redraw = true;
        }

        // Execute queued actions
        while !pending_actions.is_empty() {
            let batch = std::mem::take(&mut pending_actions);
            for act in batch {
                let mut repaint_host = || {
                    repaint_front_buffer(&surf, &conn, win, gc, depth);
                };
                // The archive view this action is about, if it is about one
                let pane2 = secondary_tab.as_ref().filter(|_| dual_pane && active_pane == 1);
                let on_pane2 = matches!(act.as_str(), "open" | "trash" | "dual_copy" | "dual_move");
                let arc_tab = pane2
                    .filter(|t| t.loc.as_archive().is_some())
                    .or_else(|| (pane2.is_none() || !on_pane2).then(|| &tabs[active_tab]))
                    .filter(|t| t.loc.as_archive().is_some());
                let act = match arc_tab.map_or(ArchiveAction::AsIs, |_| archive_action(&act)) {
                    ArchiveAction::AsIs => act,
                    ArchiveAction::Instead(other) => other.to_string(),
                    ArchiveAction::ReadOnly => {
                        status_notice = Some((ARCHIVE_READ_ONLY.into(), Instant::now()));
                        need_redraw = true;
                        continue;
                    }
                };
                // (archive, selected members) for the `arc_*` actions
                let arc_sel: Option<(PathBuf, Vec<String>)> = arc_tab
                    .filter(|_| act.starts_with("arc_"))
                    .and_then(|t| Some((t.loc.as_archive()?.0.clone(), selected_members(t))));
                // The folder inside the archive a paste or new folder goes to
                let arc_dest: Option<(PathBuf, String)> = arc_tab.filter(|_| act.starts_with("arc_")).and_then(|t| {
                    let (archive, inner) = t.loc.as_archive()?;
                    if act == "arc_paste_into" {
                        let sel = t.selected_entries();
                        let dir = sel.first().filter(|e| sel.len() == 1 && e.is_dir)?.archive_member.clone()?;
                        Some((archive.clone(), dir))
                    } else {
                        Some((archive.clone(), inner.to_string()))
                    }
                });
                match act.as_str() {
                    "about" => {
                        dialogs_ui::show_about(&conn, screen_num, win, &mut text, scale, pal.light, &mut repaint_host);
                        need_redraw = true;
                    }
                    "quit_win" => {
                        quick_look = None;
                        quick_look_cache.clear();
                        ql_sb_grab = None;
                        if is_daemon {
                            visible = false;
                            let _ = conn.unmap_window(win);
                            surf.release(&conn);
                            let _ = conn.flush();
                            mapped = false;
                        } else {
                            STOP.store(true, Ordering::SeqCst);
                        }
                    }
                    "refresh" => {
                        let (l, n) = refresh_drives(&mut cfg);
                        local_drives = l;
                        net_drives = n;
                        icons.cancel_pending_folder_thumbs();
                        if tabs[active_tab].loc.is_search() {
                            dispatch_tab_search_async(
                                &mut tabs[active_tab],
                                active_tab,
                                true,
                                &cfg,
                                &local_drives,
                                &net_drives,
                                &mut search_gen,
                                &search_tx,
                                &mut search_loading,
                            );
                        } else {
                            if let Some((archive, _)) = tabs[active_tab].loc.as_archive() {
                                archive_fs::forget_index(archive);
                            }
                            if matches!(tabs[active_tab].loc, Location::Network | Location::NetworkHost(_)) {
                                netdisc::invalidate();
                            }
                            tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                        }
                        need_redraw = true;
                    }
                    "nav_back" => {
                        quick_look = None;
                        ql_sb_grab = None;
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        if let Some(prev) = tab.back.pop() {
                            tab.fwd.push(tab.loc.clone());
                            icons.cancel_pending_folder_thumbs();
                            tab.navigate_with_mapped(prev, cfg.show_hidden, cfg.default_view, cfg.folders_first, false, &cfg.mapped);
                            apply_saved_folder_pref(tab, cfg.folders_first);
                            window_geom::set_window_title(&conn, win, &tab.loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        }
                    }
                    "nav_fwd" => {
                        quick_look = None;
                        ql_sb_grab = None;
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        if let Some(next) = tab.fwd.pop() {
                            tab.back.push(tab.loc.clone());
                            icons.cancel_pending_folder_thumbs();
                            tab.navigate_with_mapped(next, cfg.show_hidden, cfg.default_view, cfg.folders_first, false, &cfg.mapped);
                            apply_saved_folder_pref(tab, cfg.folders_first);
                            window_geom::set_window_title(&conn, win, &tab.loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        }
                    }
                    "nav_up" => {
                        quick_look = None;
                        ql_sb_grab = None;
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        let (next, select_child) = resolve_up_for_location(
                            &tab.loc,
                            &local_drives,
                            &net_drives,
                        );
                        if let Some(nl) = next {
                            icons.cancel_pending_folder_thumbs();
                            tab.navigate_with_mapped(nl, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                            apply_saved_folder_pref(tab, cfg.folders_first);
                            if let Some(child_p) = select_child {
                                if let Some(ci) = tab.entries.iter().position(|e| e.path == child_p) {
                                    tab.selected.clear();
                                    tab.selected.insert(ci);
                                    tab.anchor = Some(ci);
                                    tab.focus_idx = Some(ci);
                                }
                            }
                            window_geom::set_window_title(
                                &conn,
                                win,
                                &tab.loc.title_with_drives(&local_drives, &net_drives),
                            );
                            need_redraw = true;
                        }
                    }
                    "new_window" => {
                        let loc = &tabs[active_tab].loc;
                        let tgt = if loc.as_dir().is_some() || loc.as_archive().is_some() {
                            tab_session_spec(loc).unwrap_or_default()
                        } else {
                            "My PC".into()
                        };
                        spawn_new_window(&tgt);
                    }
                    "new_tab" => {
                        quick_look = None;
                        ql_sb_grab = None;
                        let loc = tabs[active_tab].loc.clone();
                        let mut nt = ExplorerTab::new(
                            loc,
                            cfg.show_hidden,
                            cfg.default_view,
                            SortBy::Name,
                            false,
                            cfg.folders_first,
                        );
                        nt.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                        apply_saved_folder_pref(&mut nt, cfg.folders_first);
                        tabs.push(nt);
                        active_tab = tabs.len() - 1;
                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                        need_redraw = true;
                    }
                    "close_tab" => {
                        quick_look = None;
                        ql_sb_grab = None;
                        if tabs.len() > 1 {
                            let closed = tabs.remove(active_tab);
                            closed_tabs.push(closed.loc);
                            if closed_tabs.len() > 32 {
                                closed_tabs.remove(0);
                            }
                            active_tab = active_tab.min(tabs.len() - 1);
                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        } else if !is_daemon {
                            STOP.store(true, Ordering::SeqCst);
                        }
                    }
                    "clear_recent" => {
                        let _ = fs_ops::clear_recent_files();
                        tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                        status_notice = Some(("Cleared recent files".into(), Instant::now()));
                        need_redraw = true;
                    }
                    "open_file_location" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            if let Some(par) = first.path.parent().map(Path::to_path_buf) {
                                icons.cancel_pending_folder_thumbs();
                                tabs[active_tab].navigate_with_mapped(
                                    Location::Dir(par),
                                    cfg.show_hidden,
                                    cfg.default_view,
                                    cfg.folders_first,
                                    true,
                                    &cfg.mapped,
                                );
                                apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                if let Some(pos) = tabs[active_tab]
                                    .filtered
                                    .iter()
                                    .position(|&i| tabs[active_tab].entries.get(i).is_some_and(|e| e.path == first.path))
                                {
                                    let idx = tabs[active_tab].filtered[pos];
                                    tabs[active_tab].selected.clear();
                                    tabs[active_tab].selected.insert(idx);
                                    tabs[active_tab].anchor = Some(idx);
                                    ensure_pos_visible(
                                        &mut tabs[active_tab],
                                        pos,
                                        layout.visible_cols,
                                        layout.visible_rows,
                                        layout.max_scroll,
                                    );
                                }
                                window_geom::set_window_title(
                                    &conn,
                                    win,
                                    &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                );
                                need_redraw = true;
                            }
                        }
                    }
                    "mount_network_share" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            match fs_ops::mount_network_share(&drv.dev, drv.mount_point.as_deref()) {
                                Ok(mp) => {
                                    let (l, n) = refresh_drives(&mut cfg);
                                    local_drives = l;
                                    net_drives = n;
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(
                                        Location::Dir(mp),
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        cfg.folders_first,
                                        true,
                                        &cfg.mapped,
                                    );
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(
                                        &conn,
                                        win,
                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                    );
                                }
                                Err(e) if netmap::wants_credentials(&e) => {
                                    if let Some(t) = netmap::parse_target(&drv.dev) {
                                        let mut shown_err = String::new();
                                        let mounted_res = loop {
                                            let Some(new_creds) = dialogs_ui::show_credentials_dialog(
                                                &conn,
                                                screen_num,
                                                win,
                                                &mut text,
                                                &pal,
                                                scale,
                                                &t.display(),
                                                &shown_err,
                                                &mut repaint_host,
                                            ) else {
                                                break Err(String::new());
                                            };
                                            match netmap::mount_target(&t, Some(&new_creds)) {
                                                Ok(mp) => break Ok(mp),
                                                Err(netmap::MapError::NeedsCredentials(msg)) => {
                                                    shown_err = msg;
                                                }
                                                Err(netmap::MapError::Failed(msg)) => break Err(msg),
                                            }
                                        };
                                        match mounted_res {
                                            Ok(mp) => {
                                                let (l, n) = refresh_drives(&mut cfg);
                                                local_drives = l;
                                                net_drives = n;
                                                if mp.is_dir() {
                                                    icons.cancel_pending_folder_thumbs();
                                                    tabs[active_tab].navigate_with_mapped(
                                                        Location::Dir(mp),
                                                        cfg.show_hidden,
                                                        cfg.default_view,
                                                        cfg.folders_first,
                                                        true,
                                                        &cfg.mapped,
                                                    );
                                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                                    window_geom::set_window_title(
                                                        &conn,
                                                        win,
                                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                                    );
                                                }
                                            }
                                            Err(err) if !err.is_empty() => {
                                                status_notice = Some((
                                                    format!("Could not connect {}: {err}", t.display()),
                                                    Instant::now(),
                                                ));
                                            }
                                            Err(_) => {}
                                        }
                                    } else {
                                        status_notice = Some((e, Instant::now()));
                                    }
                                }
                                Err(e) => {
                                    status_notice = Some((e, Instant::now()));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "mount_local_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            let mount_res = if drv.network || fs_ops::is_network_share_source(&drv.dev) {
                                fs_ops::mount_network_share(&drv.dev, drv.mount_point.as_deref())
                            } else {
                                fs_ops::mount_local_drive(&drv.dev)
                            };
                            match mount_res {
                                Ok(mp) => {
                                    let (l, n) = refresh_drives(&mut cfg);
                                    local_drives = l;
                                    net_drives = n;
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(
                                        Location::Dir(mp),
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        cfg.folders_first,
                                        true,
                                        &cfg.mapped,
                                    );
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(
                                        &conn,
                                        win,
                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                    );
                                }
                                Err(e) => {
                                    status_notice = Some((e, Instant::now()));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "toggle_hidden" => {
                        cfg.show_hidden = !cfg.show_hidden;
                        cfg.save_key("show_hidden", json!(cfg.show_hidden));
                        for t in &mut tabs {
                            t.reload(cfg.show_hidden, cfg.folders_first);
                        }
                        need_redraw = true;
                    }
                    "toggle_ext" => {
                        cfg.show_ext = !cfg.show_ext;
                        cfg.save_key("show_ext", json!(cfg.show_ext));
                        need_redraw = true;
                    }
                    "toggle_nav" => {
                        cfg.nav_visible = !cfg.nav_visible;
                        cfg.save_key("nav_visible", json!(cfg.nav_visible));
                        need_redraw = true;
                    }
                    "toggle_confirm_trash" => {
                        cfg.confirm_trash = !cfg.confirm_trash;
                        cfg.save_key("confirm_trash", json!(cfg.confirm_trash));
                    }
                    "toggle_folders_first" => {
                        cfg.folders_first = !cfg.folders_first;
                        cfg.save_key("folders_first", json!(cfg.folders_first));
                        for t in &mut tabs {
                            t.sort_preserving_selection(cfg.folders_first);
                        }
                        need_redraw = true;
                    }
                    "toggle_folder_previews" => {
                        cfg.folder_previews = !cfg.folder_previews;
                        cfg.save_key("folder_previews", json!(cfg.folder_previews));
                        need_redraw = true;
                    }
                    "select_all" => {
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        tab.selected = tab.filtered.iter().copied().collect();
                        need_redraw = true;
                    }
                    "select_none" => {
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        tab.selected.clear();
                        need_redraw = true;
                    }
                    "invert_sel" => {
                        let tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        let mut next = HashSet::new();
                        for &i in &tab.filtered {
                            if !tab.selected.contains(&i) {
                                next.insert(i);
                            }
                        }
                        tab.selected = next;
                        need_redraw = true;
                    }
                    "open" => {
                        if dual_pane && active_pane == 1 {
                            if let Some(ref mut tab2) = secondary_tab {
                                let sel2: Vec<_> = tab2.selected_entries().into_iter().cloned().collect();
                                for first in sel2 {
                                    let in_archive = tab2.loc.as_archive().map(|(a, _)| a.clone());
                                    let enter = if first.is_dir {
                                        Some(tab2.loc.folder_of_entry(&first)).filter(|l| l.as_archive().is_some())
                                    } else {
                                        (in_archive.is_none() && archive_fs::is_browsable_archive(&first.path)).then(|| {
                                            Location::Archive { archive_path: first.path.clone(), inner_dir: String::new() }
                                        })
                                    };
                                    if let Some(next) = enter {
                                        tab2.navigate_with_mapped(next, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        break;
                                    } else if let Some(archive) = in_archive {
                                        if let Some(why) = archive_open_refusal(&first.name) {
                                            status_notice = Some((why, Instant::now()));
                                            continue;
                                        }
                                        let members = first.archive_member.clone().into_iter().collect();
                                        archive_jobs.push(run_archive_job(
                                            ArchiveTask::Open, archive, members, &conn, screen_num, win, &mut text, &pal, scale,
                                            &mut active_jobs, &mut repaint_host,
                                        ));
                                    } else if first.is_dir {
                                        if cfg.open_new_window {
                                            spawn_new_window(&first.path.display().to_string());
                                        } else {
                                            tab2.navigate_with_mapped(
                                                Location::Dir(first.path.clone()),
                                                cfg.show_hidden,
                                                cfg.default_view,
                                                cfg.folders_first,
                                                true,
                                                &cfg.mapped,
                                            );
                                        }
                                        break;
                                    } else {
                                        open_explorer_file(
                                            &first.path,
                                            &conn,
                                            screen_num,
                                            win,
                                            &mut text,
                                            &mut icons,
                                            &pal,
                                            scale,
                                            &mut status_notice,
                                            &mut repaint_host,
                                        );
                                    }
                                }
                                need_redraw = true;
                                continue;
                            }
                        }
                        let sel: Vec<_> = tabs[active_tab].selected_entries().into_iter().cloned().collect();
                        if sel.len() > 15 {
                            let is_en = i18n::current_locale() == "en";
                            let heading = if is_en {
                                format!("Open {} items?", sel.len())
                            } else {
                                format!("{} ({})?", i18n::tr("Open"), sel.len())
                            };
                            let body = if is_en {
                                "Opening many items at once may slow down your desktop.".to_string()
                            } else {
                                i18n::format_items_count(i18n::current_locale(), sel.len())
                            };
                            let ok = dialogs::show_confirm_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                scale,
                                pal.light,
                                &ConfirmOpts {
                                    title: if is_en { "Open Multiple Items" } else { i18n::tr("Open") },
                                    heading: &heading,
                                    body: &body,
                                    confirm_label: i18n::tr("Open"),
                                    cancel_label: i18n::tr("Cancel"),
                                    danger: false,
                                },
                                &mut repaint_host,
                            );
                            if !ok {
                                need_redraw = true;
                                continue;
                            }
                        }
                        let multi = sel.len() > 1;
                        for (idx_i, first) in sel.iter().enumerate() {
                            if let Some((arc_p, _inner)) = tabs[active_tab].loc.as_archive() {
                                let arc_path = arc_p.clone();
                                let member = first
                                    .archive_member
                                    .clone()
                                    .unwrap_or_else(|| first.name.clone());
                                if first.is_dir {
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(
                                        Location::Archive {
                                            archive_path: arc_path,
                                            inner_dir: member,
                                        },
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        cfg.folders_first,
                                        true,
                                        &cfg.mapped,
                                    );
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                    break;
                                } else {
                                    need_redraw = true;
                                    if let Some(why) = archive_open_refusal(&first.name) {
                                        status_notice = Some((why, Instant::now()));
                                        continue;
                                    }
                                    archive_jobs.push(run_archive_job(
                                        ArchiveTask::Open, arc_path, vec![member], &conn, screen_num, win, &mut text, &pal, scale,
                                        &mut active_jobs, &mut repaint_host,
                                    ));
                                }
                            } else if matches!(tabs[active_tab].loc, Location::Network | Location::NetworkHost(_))
                                && (first.path.to_string_lossy().starts_with("smb://")
                                    || first.path.to_string_lossy().starts_with("sftp://"))
                            {
                                pending_actions.push(format!("mount_and_open_uri:{}", first.path.display()));
                                break;
                            } else if first.is_dir {
                                if cfg.open_new_window && !multi {
                                    spawn_new_window(&first.path.display().to_string());
                                } else if multi && idx_i > 0 {
                                    let mut nt = ExplorerTab::new(
                                        Location::Dir(first.path.clone()),
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        SortBy::Name,
                                        false,
                                        cfg.folders_first,
                                    );
                                    apply_saved_folder_pref(&mut nt, cfg.folders_first);
                                    tabs.push(nt);
                                } else {
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(
                                        Location::Dir(first.path.clone()),
                                        cfg.show_hidden,
                                        cfg.default_view,
                                        cfg.folders_first,
                                        true,
                                        &cfg.mapped,
                                    );
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                }
                                need_redraw = true;
                                if !multi {
                                    break;
                                }
                            } else if !multi && archive_fs::is_browsable_archive(&first.path) {
                                icons.cancel_pending_folder_thumbs();
                                tabs[active_tab].navigate_with_mapped(
                                    Location::Archive {
                                        archive_path: first.path.clone(),
                                        inner_dir: String::new(),
                                    },
                                    cfg.show_hidden,
                                    cfg.default_view,
                                    cfg.folders_first,
                                    true,
                                    &cfg.mapped,
                                );
                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                need_redraw = true;
                                break;
                            } else {
                                open_explorer_file(
                                    &first.path,
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &mut icons,
                                    &pal,
                                    scale,
                                    &mut status_notice,
                                    &mut repaint_host,
                                );
                                need_redraw = true;
                            }
                        }
                    }
                    "allow_run" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            if fs_ops::allow_appimage(&first.path).is_ok() {
                                let _ = fs_ops::launch_executable_direct(&first.path);
                                status_notice = Some((format!("Allowed & ran {}", first.name), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "open_new_tab" => {
                        let cur = &tabs[active_tab];
                        let dirs: Vec<Location> = cur
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_dir)
                            .map(|e| cur.loc.folder_of_entry(e))
                            .collect();
                        for d in dirs {
                            tabs.push(ExplorerTab::new(
                                d,
                                cfg.show_hidden,
                                cfg.default_view,
                                SortBy::Name,
                                false,
                                cfg.folders_first,
                            ));
                        }
                        need_redraw = true;
                    }
                    "open_terminal" => {
                        let dir = tabs[active_tab]
                            .loc
                            .as_dir()
                            .cloned()
                            .unwrap_or_else(paths::home_dir);
                        open_terminal_in(&dir);
                    }
                    "open_terminal_sel" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            if first.is_dir {
                                open_terminal_in(&first.path);
                            }
                        }
                    }
                    "pin_current" => {
                        if let Some(dir) = tabs[active_tab].loc.as_dir().cloned() {
                            if !cfg.pins.contains(&dir) {
                                cfg.pins.push(dir);
                                cfg.save_pins();
                                need_redraw = true;
                            }
                        }
                    }
                    "map_current_as_drive" | "map_selected_as_drive" => {
                        let tab = &tabs[active_tab];
                        let dir = if act == "map_selected_as_drive" {
                            map_as_drive_selected_path(tab)
                        } else {
                            tab.loc.as_dir().cloned()
                        };
                        if let Some(dir) = dir {
                            map_prefill = Some(map_input::map_prefill_for(&dir));
                            pending_actions.push("map_network_drive".into());
                        }
                    }
                    "pin_selected" => {
                        let dirs: Vec<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_dir)
                            .map(|e| e.path.clone())
                            .collect();
                        for d in dirs {
                            if !cfg.pins.contains(&d) {
                                cfg.pins.push(d);
                            }
                        }
                        cfg.save_pins();
                        need_redraw = true;
                    }
                    "copy" | "cut" => {
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let ps = pending_ctx_paths
                            .take()
                            .filter(|v| !v.is_empty())
                            .unwrap_or_else(|| active_t.selected_paths());
                        if !ps.is_empty() {
                            let is_cut = act == "cut";
                            clip_files = ps.clone();
                            clip_is_cut = is_cut;
                            cut_paths = if is_cut { ps.iter().cloned().collect() } else { HashSet::new() };
                            clipboard.set_file_uris(&conn, win, fs_ops::paths_to_uri_list(&ps), is_cut);
                            status_notice = Some((
                                if i18n::current_locale() == "en" {
                                    format!("{} {} item(s)", if is_cut { "Cut" } else { "Copied" }, ps.len())
                                } else {
                                    format!(
                                        "{}: {}",
                                        i18n::tr(if is_cut { "Cut" } else { "Copied" }),
                                        i18n::format_items_count(i18n::current_locale(), ps.len())
                                    )
                                },
                                Instant::now(),
                            ));
                            need_redraw = true;
                        }
                    }
                    "addr_cut" => {
                        if addr_editing {
                            let sel = addr_edit.selected_text();
                            if !sel.is_empty() {
                                clipboard.set_text(&conn, win, sel.to_string());
                                addr_edit.delete_selection();
                                need_redraw = true;
                            }
                        }
                    }
                    "addr_copy" => {
                        let txt = if addr_editing {
                            let sel = addr_edit.selected_text();
                            if sel.is_empty() {
                                addr_edit.text.clone()
                            } else {
                                sel.to_string()
                            }
                        } else {
                            pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref())
                                .loc
                                .address_text()
                        };
                        if !txt.is_empty() {
                            clipboard.set_text(&conn, win, txt);
                            status_notice = Some((i18n::tr("Copied").into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "addr_paste" => {
                        if addr_editing {
                            if let Some(pasted) = clipboard.read_text(&conn, win, false, Duration::from_millis(250)) {
                                if addr_edit.insert_str(&pasted) {
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    "addr_delete" => {
                        if addr_editing && addr_edit.delete_selection() {
                            need_redraw = true;
                        }
                    }
                    "addr_select_all" => {
                        if addr_editing {
                            addr_edit.select_all();
                            need_redraw = true;
                        }
                    }
                    "addr_copy_text" => {
                        let txt = if addr_editing && !addr_edit.text.is_empty() {
                            addr_edit.text.clone()
                        } else {
                            pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref())
                                .loc
                                .address_text()
                        };
                        if !txt.is_empty() {
                            clipboard.set_text(&conn, win, txt);
                            status_notice = Some((i18n::tr("Copied").into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "addr_start_edit" => {
                        addr_editing = true;
                        addr_edit = LineEditState::from_selected(
                            pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab.as_ref())
                                .loc
                                .address_text(),
                        );
                        need_redraw = true;
                    }
                    "copy_path" => {
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let mut ps = pending_ctx_paths
                            .take()
                            .filter(|v| !v.is_empty())
                            .unwrap_or_else(|| active_t.selected_paths());
                        if ps.is_empty() {
                            if let Some(d) = active_t.loc.as_dir() {
                                ps.push(d.clone());
                            }
                        }
                        if !ps.is_empty() {
                            let txt = ps
                                .iter()
                                .map(|p| format!("\"{}\"", p.display()))
                                .collect::<Vec<_>>()
                                .join("\n");
                            clipboard.set_text(&conn, win, txt);
                            status_notice = Some((i18n::tr("Copy as path").into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "paste" | "paste_into" => {
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let dest = if act == "paste_into" {
                            active_t
                                .selected_entries()
                                .first()
                                .filter(|e| e.is_dir)
                                .map(|e| e.path.clone())
                        } else {
                            active_t.loc.as_dir().cloned()
                        };
                        if let Some(d) = dest {
                            if let Some((srcs, is_cut)) = read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win) {
                                let kind = if is_cut { JobKind::Move } else { JobKind::Copy };
                                if start_copy_move_with_ui(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    kind,
                                    srcs,
                                    d,
                                    &mut active_jobs,
                                    &mut repaint_host,
                                ) {
                                    need_redraw = true;
                                }
                            } else if !fs_ops::fenced_out(&d) {
                                // Paste clipboard image (PNG) or UTF-8 text as a new file!
                                if let Some(png_bytes) = clipboard.read_png(&conn, win, Duration::from_millis(150)) {
                                    let fname = format!("Clipboard_{}.png", clipboard_filename_stamp());
                                    let out_p = fs_ops::unique_path(&d, &fname);
                                    if fs::write(&out_p, &png_bytes).is_ok() {
                                        undo_stack.push(UndoAction::Create { path: out_p.clone(), is_dir: false });
                                        let pt = if dual_pane && active_pane == 1 {
                                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                        } else {
                                            &mut tabs[active_tab]
                                        };
                                        pt.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                        if let Some(idx) = pt.entries.iter().position(|e| e.path == out_p) {
                                            pt.selected.clear();
                                            pt.selected.insert(idx);
                                            pt.anchor = Some(idx);
                                            pt.focus_idx = Some(idx);
                                        }
                                        status_notice = Some((
                                            format!("Pasted image {}", out_p.file_name().and_then(|s| s.to_str()).unwrap_or("")),
                                            Instant::now(),
                                        ));
                                        need_redraw = true;
                                    }
                                } else if let Some(txt) = clipboard.read_text(&conn, win, false, Duration::from_millis(150)) {
                                    if !txt.is_empty() {
                                        let fname = format!("Clipboard_{}.txt", clipboard_filename_stamp());
                                        let out_p = fs_ops::unique_path(&d, &fname);
                                        if fs::write(&out_p, txt.as_bytes()).is_ok() {
                                            undo_stack.push(UndoAction::Create { path: out_p.clone(), is_dir: false });
                                            let pt = if dual_pane && active_pane == 1 {
                                                secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                            } else {
                                                &mut tabs[active_tab]
                                            };
                                            pt.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                            if let Some(idx) = pt.entries.iter().position(|e| e.path == out_p) {
                                                pt.selected.clear();
                                                pt.selected.insert(idx);
                                                pt.anchor = Some(idx);
                                                pt.focus_idx = Some(idx);
                                            }
                                            status_notice = Some((
                                                format!("Pasted text {}", out_p.file_name().and_then(|s| s.to_str()).unwrap_or("")),
                                                Instant::now(),
                                            ));
                                            need_redraw = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    "new_folder" | "new_text" => {
                        if let Some(dir) = tabs[active_tab].loc.as_dir().cloned() {
                            if !fs_ops::fenced_out(&dir) {
                                let is_dir = act == "new_folder";
                                let base = if is_dir { "New folder" } else { "New Text Document.txt" };
                                let p = fs_ops::unique_path(&dir, base);
                                let ok = if is_dir {
                                    fs::create_dir(&p).is_ok()
                                } else {
                                    fs::write(&p, b"").is_ok()
                                };
                                if ok {
                                    undo_stack.push(UndoAction::Create { path: p.clone(), is_dir });
                                    tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                                    if let Some(idx) = tabs[active_tab].entries.iter().position(|e| e.path == p) {
                                        tabs[active_tab].selected.clear();
                                        tabs[active_tab].selected.insert(idx);
                                        let ent = &tabs[active_tab].entries[idx];
                                        inline_rename = Some(InlineRename::start(idx, &ent.name, ent.is_dir));
                                        last_click = None;
                                    }
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    "rename" => {
                        let ren_tab = if dual_pane && active_pane == 1 {
                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                        } else {
                            &mut tabs[active_tab]
                        };
                        let sel: Vec<usize> = ren_tab.selected.iter().copied().collect();
                        let arc_refusal = ren_tab.loc.as_archive().map(|(a, _)| archive_write::write_refusal(a));
                        let in_real = ren_tab.loc.as_dir().is_some()
                            || matches!(ren_tab.loc, Location::Search { .. } | Location::Recent);
                        if let Some(refusal) = arc_refusal {
                            if let Some(why) = refusal {
                                status_notice = Some((why, Instant::now()));
                            } else if sel.len() == 1 {
                                if let Some(e) = ren_tab.entries.get(sel[0]) {
                                    inline_rename = Some(InlineRename::start(sel[0], &e.name, e.is_dir));
                                    last_click = None;
                                }
                            } else if sel.len() > 1 {
                                status_notice = Some(("Rename items inside an archive one at a time".into(), Instant::now()));
                            }
                            need_redraw = true;
                        } else if sel.len() == 1 && in_real {
                            if let Some(ren) = rename_for_sole_selection(ren_tab) {
                                inline_rename = Some(ren);
                                pending_slow_rename = None;
                                last_click = None;
                                need_redraw = true;
                            }
                        } else if sel.len() >= 2 && in_real {
                            let ps = ren_tab.selected_paths();
                            if let Some(pairs) = panels_ui::show_batch_rename_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &ps,
                                &mut repaint_host,
                            ) {
                                if !pairs.is_empty() {
                                    let count = pairs.len();
                                    undo_stack.push(UndoAction::BatchRename { pairs });
                                    ren_tab.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    status_notice = Some((format!("Renamed {count} item(s)"), Instant::now()));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "trash" => {
                        let ps = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().map(|t| t.selected_paths()).unwrap_or_default()
                        } else {
                            tabs[active_tab].selected_paths()
                        };
                        if !ps.is_empty() {
                            let (imm_ps, trash_ps): (Vec<PathBuf>, Vec<PathBuf>) = ps
                                .into_iter()
                                .partition(|p| fs_ops::should_immediate_delete(p, &cfg.trash_limits));
                            let total_n = imm_ps.len() + trash_ps.len();
                            let proceed = if cfg.confirm_trash || !imm_ps.is_empty() {
                                let is_en = i18n::current_locale() == "en";
                                let perm_only = !imm_ps.is_empty() && trash_ps.is_empty();
                                let first_name = trash_ps
                                    .first()
                                    .or_else(|| imm_ps.first())
                                    .and_then(|p| p.file_name())
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("item");
                                let body = if !is_en {
                                    if total_n == 1 {
                                        format!("'{first_name}'")
                                    } else {
                                        i18n::format_items_count(i18n::current_locale(), total_n)
                                    }
                                } else if perm_only {
                                    if imm_ps.iter().all(|p| fs_ops::is_network_path_strict(p)) {
                                        if imm_ps.len() == 1 {
                                            format!("Are you sure you want to permanently delete '{first_name}' from the network share?\nNetwork items bypass the Recycle Bin.")
                                        } else {
                                            format!("Are you sure you want to permanently delete these {} items from the network share?\nNetwork items bypass the Recycle Bin.", imm_ps.len())
                                        }
                                    } else if imm_ps.iter().any(|p| !fs_ops::trash_supported(p)) {
                                        if imm_ps.len() == 1 {
                                            format!("'{first_name}' can't be moved to the Recycle Bin on this drive.\nDo you want to permanently delete it?")
                                        } else {
                                            format!("These {} items can't be moved to the Recycle Bin on this drive.\nDo you want to permanently delete them?", imm_ps.len())
                                        }
                                    } else {
                                        format!("Permanently delete {} item(s) (Recycle Bin immediate-delete policy)?", imm_ps.len())
                                    }
                                } else if total_n == 1 {
                                    format!("Move '{first_name}' to the Recycle Bin?")
                                } else {
                                    format!("Move these {total_n} items to the Recycle Bin?")
                                };
                                dialogs::show_confirm_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    scale,
                                    pal.light,
                                    &ConfirmOpts {
                                        title: i18n::tr("Delete File"),
                                        heading: if perm_only {
                                            i18n::tr("Permanently delete?")
                                        } else {
                                            i18n::tr("Move to Recycle Bin?")
                                        },
                                        body: &body,
                                        confirm_label: i18n::tr("Yes"),
                                        cancel_label: i18n::tr("No"),
                                        danger: perm_only,
                                    },
                                    &mut repaint_host,
                                )
                            } else {
                                true
                            };
                            if proceed {
                                if !trash_ps.is_empty() {
                                    let dest = fs_ops::trash_root();
                                    let j = fs_ops::start_file_job(JobKind::Trash, trash_ps.clone(), dest.clone());
                                    wait_and_show_copy_dialog_if_active(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        JobKind::Trash,
                                        &j,
                                        &trash_ps,
                                        &dest,
                                        &mut repaint_host,
                                    );
                                    active_jobs.push(j);
                                }
                                if !imm_ps.is_empty() {
                                    let j = fs_ops::start_file_job(JobKind::Delete, imm_ps.clone(), PathBuf::new());
                                    wait_and_show_copy_dialog_if_active(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        JobKind::Delete,
                                        &j,
                                        &imm_ps,
                                        Path::new(""),
                                        &mut repaint_host,
                                    );
                                    active_jobs.push(j);
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "perm_delete" => {
                        let ps = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().map(|t| t.selected_paths()).unwrap_or_default()
                        } else {
                            tabs[active_tab].selected_paths()
                        };
                        if !ps.is_empty() {
                            let is_en = i18n::current_locale() == "en";
                            let body = if !is_en {
                                if ps.len() == 1 {
                                    format!(
                                        "'{}'",
                                        ps[0].file_name().and_then(|s| s.to_str()).unwrap_or("item")
                                    )
                                } else {
                                    i18n::format_items_count(i18n::current_locale(), ps.len())
                                }
                            } else if ps.len() == 1 {
                                format!(
                                    "Are you sure you want to permanently delete '{}'?\nThis cannot be undone.",
                                    ps[0].file_name().and_then(|s| s.to_str()).unwrap_or("item")
                                )
                            } else {
                                format!(
                                    "Are you sure you want to permanently delete these {} items?\nThis cannot be undone.",
                                    ps.len()
                                )
                            };
                            let ok = dialogs::show_confirm_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                scale,
                                pal.light,
                                &ConfirmOpts {
                                    title: i18n::tr("Delete Permanently"),
                                    heading: i18n::tr("Permanently delete?"),
                                    body: &body,
                                    confirm_label: i18n::tr("Delete"),
                                    cancel_label: i18n::tr("Cancel"),
                                    danger: true,
                                },
                                &mut repaint_host,
                            );
                            if ok {
                                let j = fs_ops::start_file_job(JobKind::Delete, ps.clone(), PathBuf::new());
                                wait_and_show_copy_dialog_if_active(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    JobKind::Delete,
                                    &j,
                                    &ps,
                                    Path::new(""),
                                    &mut repaint_host,
                                );
                                active_jobs.push(j);
                            }
                            need_redraw = true;
                        }
                    }
                    "trash_restore" | "trash_restore_all" => {
                        let ents: Vec<_> = if act == "trash_restore_all" {
                            tabs[active_tab].entries.clone()
                        } else {
                            tabs[active_tab].selected_entries().into_iter().cloned().collect()
                        };
                        for e in ents {
                            let _ = fs_ops::restore_from_trash(&e);
                        }
                        tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                        need_redraw = true;
                    }
                    "trash_empty" => {
                        let ok = dialogs::show_confirm_dialog(
                            &conn,
                            screen_num,
                            win,
                            &mut text,
                            scale,
                            pal.light,
                            &ConfirmOpts {
                                title: i18n::tr("Empty Recycle Bin"),
                                heading: i18n::tr("Empty the Recycle Bin?"),
                                body: i18n::tr("All items in the Recycle Bin will be permanently deleted."),
                                confirm_label: i18n::tr("Empty"),
                                cancel_label: i18n::tr("Cancel"),
                                danger: true,
                            },
                            &mut repaint_host,
                        );
                        if ok {
                            active_jobs.push(fs_ops::start_file_job(
                                JobKind::EmptyTrash,
                                Vec::new(),
                                PathBuf::new(),
                            ));
                            status_notice = Some((i18n::tr("Emptying the Recycle Bin...").into(), Instant::now()));
                        }
                        need_redraw = true;
                    }
                    "undo" => {
                        match undo_stack.undo() {
                            Ok(msg) => {
                                status_notice = Some((msg, Instant::now()));
                                tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                            }
                            Err(e) => status_notice = Some((e, Instant::now())),
                        }
                        need_redraw = true;
                    }
                    "redo" => {
                        match undo_stack.redo() {
                            Ok(msg) => {
                                status_notice = Some((msg, Instant::now()));
                                tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                            }
                            Err(e) => status_notice = Some((e, Instant::now())),
                        }
                        need_redraw = true;
                    }
                    "zip_sel" | "targz_sel" | "7z_sel" | "tzst_sel" => {
                        let ps = tabs[active_tab].selected_paths();
                        let target_dir = tabs[active_tab]
                            .loc
                            .as_dir()
                            .cloned()
                            .or_else(|| ps.first().and_then(|p| p.parent().map(Path::to_path_buf)));
                        if let Some(dir) = target_dir {
                            if !ps.is_empty() {
                                let (kind, ext) = match act.as_str() {
                                    "targz_sel" => (JobKind::CompressTarGz, "tar.gz"),
                                    "7z_sel" => (JobKind::Compress7z, "7z"),
                                    "tzst_sel" => (JobKind::CompressTarZst, "tar.zst"),
                                    _ => (JobKind::CompressZip, "zip"),
                                };
                                let stem = ps[0]
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Archive");
                                let out_arc = fs_ops::unique_path(&dir, &format!("{stem}.{ext}"));
                                let j = fs_ops::start_file_job(kind, ps.clone(), out_arc.clone());
                                wait_and_show_copy_dialog_if_active(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    kind,
                                    &j,
                                    &ps,
                                    &out_arc,
                                    &mut repaint_host,
                                );
                                active_jobs.push(j);
                                need_redraw = true;
                            }
                        }
                    }
                    "compress_dlg" => {
                        let ps = tabs[active_tab].selected_paths();
                        let target_dir = tabs[active_tab]
                            .loc
                            .as_dir()
                            .cloned()
                            .or_else(|| ps.first().and_then(|p| p.parent().map(Path::to_path_buf)));
                        if let (Some(dir), false) = (target_dir, ps.is_empty()) {
                            let stem = if ps.len() == 1 {
                                ps[0].file_stem().and_then(|s| s.to_str()).unwrap_or("Archive").to_string()
                            } else {
                                dir.file_name().and_then(|s| s.to_str()).unwrap_or("Archive").to_string()
                            };
                            let sched = thanksos_archive_core::place::read_state(Path::new(thanksos_archive_core::place::STATE_PATH));
                            let topo = thanksos_archive_core::place::topology(Path::new("/sys"));
                            let place = thanksos_archive_core::place::decide(sched.as_ref(), &topo);
                            if let Some(choice) = archive_dialogs::show_compress_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &stem,
                                place.threads,
                                place.game_running,
                                &mut repaint_host,
                            ) {
                                let out_arc = dir.join(&choice.name);
                                let opts = archive_job::ArchiveOpts {
                                    format: choice.format,
                                    level: choice.level,
                                    threads: choice.threads,
                                    password: choice.password,
                                    encrypt_names: choice.encrypt_names,
                                    store_symlinks: choice.store_symlinks,
                                    one_file_system: choice.one_file_system,
                                };
                                let j = fs_ops::start_archive_job(JobKind::CompressCustom, ps.clone(), out_arc.clone(), Some(opts));
                                wait_and_show_copy_dialog_if_active(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    JobKind::CompressCustom,
                                    &j,
                                    &ps,
                                    &out_arc,
                                    &mut repaint_host,
                                );
                                active_jobs.push(j);
                            }
                        }
                        need_redraw = true;
                    }
                    "open_with_archive" => {
                        if let Some(e) = tabs[active_tab].selected_entries().into_iter().find(|e| e.is_archive) {
                            let bin = fs_ops::find_thanksos_binary(&["thanksos-archive"]).unwrap_or_else(|| PathBuf::from("thanksos-archive"));
                            let mut cmd = Command::new(bin);
                            cmd.arg(&e.path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                            if let Err(err) = paths::spawn_reaped(&mut cmd) {
                                status_notice = Some((format!("THANKSOS Archive: {}", archive_text::localize(&err.to_string())), Instant::now()));
                            }
                        }
                    }
                    "extract_here" | "extract_folder" | "extract_to" => {
                        let arcs: Vec<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_archive)
                            .map(|e| e.path.clone())
                            .collect();
                        for arc in arcs {
                            let Some(dir) = tabs[active_tab]
                                .loc
                                .as_dir()
                                .cloned()
                                .or_else(|| arc.parent().map(Path::to_path_buf))
                            else {
                                continue;
                            };
                            let dest = if act == "extract_to" {
                                let initial = dir.join(fs_ops::archive_stem(arc.file_name().and_then(|s| s.to_str()).unwrap_or("archive")));
                                match dialogs_ui::show_path_prompt_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    archive_text::tr("Extract to..."),
                                    archive_text::tr("Folder:"),
                                    &initial.display().to_string(),
                                    i18n::tr("Extract"),
                                    &mut repaint_host,
                                ) {
                                    Some(p) if p.trim().starts_with('/') => PathBuf::from(p.trim()),
                                    _ => continue,
                                }
                            } else if act == "extract_folder" {
                                let stem = fs_ops::archive_stem(
                                    arc.file_name().and_then(|s| s.to_str()).unwrap_or("archive"),
                                );
                                dir.join(stem)
                            } else {
                                fs_ops::smart_extract_here_dest(&arc, &dir)
                            };
                            let j = fs_ops::start_archive_job(JobKind::Extract, vec![arc.clone()], dest.clone(), None);
                            wait_and_show_copy_dialog_if_active(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                JobKind::Extract,
                                &j,
                                &[arc],
                                &dest,
                                &mut repaint_host,
                            );
                            active_jobs.push(j);
                        }
                        need_redraw = true;
                    }
                    "resolve_convert" => {
                        let vids: Vec<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_video)
                            .map(|e| e.path.clone())
                            .collect();
                        if !vids.is_empty() {
                            if dialogs_ui::show_resolve_convert_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &vids,
                                &mut repaint_host,
                            ) {
                                tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                                status_notice = Some((
                                    if i18n::current_locale() == "en" {
                                        "Resolve conversion complete".into()
                                    } else {
                                        format!("{}: {}", i18n::tr("Convert for DaVinci Resolve"), i18n::tr("Done"))
                                    },
                                    Instant::now(),
                                ));
                            }
                            need_redraw = true;
                        }
                    }
                    "unlock_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = dialogs_ui::show_unlock_drive_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &drv,
                                &mut repaint_host,
                            ) {
                                let (l, n) = refresh_drives(&mut cfg);
                                local_drives = l;
                                net_drives = n;
                                let mpath = PathBuf::from(&mp);
                                if mpath.is_dir() {
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(Location::Dir(mpath), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "open_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(act) = drive_open_action(&drv) {
                                pending_drive_ctx = Some(drv);
                                pending_actions.push(act.into());
                            } else if let Some(mp) = drv.mount_point {
                                icons.cancel_pending_folder_thumbs();
                                tabs[active_tab].navigate_with_mapped(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                need_redraw = true;
                            }
                        }
                    }
                    "map_network_drive" => {
                        let free = netmap::available_letters(&local_drives, &net_drives);
                        if let Some(req) = dialogs_ui::show_map_network_drive_dialog(
                            &conn,
                            screen_num,
                            win,
                            &mut text,
                            &pal,
                            scale,
                            &free,
                            &cfg.map_history,
                            map_prefill.take().as_deref(),
                            &mut clipboard,
                            &mut icons.loader,
                            &mut repaint_host,
                        ) {
                            if let Some(t) = netmap::parse_target(&req.target) {
                                let mut creds = req.use_creds.then_some(req.creds);
                                let mut err_hint = String::new();
                                let mounted_res = loop {
                                    match netmap::mount_target(&t, creds.as_ref()) {
                                        Ok(mp) => break Ok(mp),
                                        Err(netmap::MapError::NeedsCredentials(msg)) => {
                                            let shown_err = if creds.is_some() { msg.as_str() } else { err_hint.as_str() };
                                            let Some(new_creds) = dialogs_ui::show_credentials_dialog(
                                                &conn,
                                                screen_num,
                                                win,
                                                &mut text,
                                                &pal,
                                                scale,
                                                &t.display(),
                                                shown_err,
                                                &mut repaint_host,
                                            ) else {
                                                break Err(String::new());
                                            };
                                            err_hint = msg;
                                            creds = Some(new_creds);
                                        }
                                        Err(netmap::MapError::Failed(e)) => break Err(e),
                                    }
                                };
                                match mounted_res {
                                    Ok(mp) => {
                                        match netmap::add_mapping(
                                            &mut cfg.mapped,
                                            &mut cfg.letters,
                                            Some(req.letter.as_str()),
                                            &req.target,
                                            req.reconnect,
                                        ) {
                                            Ok((_key, assigned)) => {
                                                netmap::push_history(&mut cfg.map_history, &t.display());
                                                let (l, n) = refresh_drives(&mut cfg);
                                                local_drives = l;
                                                net_drives = n;
                                                cfg.save_mapped(&local_drives, &net_drives);
                                                if mp.is_dir() {
                                                    icons.cancel_pending_folder_thumbs();
                                                    tabs[active_tab].navigate(
                                                        Location::Dir(mp),
                                                        cfg.show_hidden,
                                                        cfg.default_view,
                                                        cfg.folders_first,
                                                        true,
                                                    );
                                                    window_geom::set_window_title(
                                                        &conn,
                                                        win,
                                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                                    );
                                                }
                                                status_notice = Some((
                                                    format!("Mapped {}: to {}", assigned, t.display()),
                                                    Instant::now(),
                                                ));
                                            }
                                            Err(e) => {
                                                status_notice = Some((e, Instant::now()));
                                            }
                                        }
                                    }
                                    Err(e) if !e.is_empty() => {
                                        status_notice = Some((
                                            format!("Could not connect {}: {e}", t.display()),
                                            Instant::now(),
                                        ));
                                    }
                                    Err(_) => {}
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "reconnect_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(ref raw_tgt) = drv.mapped_target {
                                if let Some(t) = netmap::target_of(raw_tgt) {
                                    let mut creds: Option<netmap::Credentials> = None;
                                    let mounted_res = loop {
                                        match netmap::mount_target(&t, creds.as_ref()) {
                                            Ok(mp) => break Ok(mp),
                                            Err(netmap::MapError::NeedsCredentials(msg)) => {
                                                let shown_err = if creds.is_some() { msg.as_str() } else { "" };
                                                let Some(new_creds) = dialogs_ui::show_credentials_dialog(
                                                    &conn,
                                                    screen_num,
                                                    win,
                                                    &mut text,
                                                    &pal,
                                                    scale,
                                                    &t.display(),
                                                    shown_err,
                                                    &mut repaint_host,
                                                ) else {
                                                    break Err(String::new());
                                                };
                                                creds = Some(new_creds);
                                            }
                                            Err(netmap::MapError::Failed(e)) => break Err(e),
                                        }
                                    };
                                    match mounted_res {
                                        Ok(mp) => {
                                            let (l, n) = refresh_drives(&mut cfg);
                                            local_drives = l;
                                            net_drives = n;
                                            if mp.is_dir() {
                                                icons.cancel_pending_folder_thumbs();
                                                tabs[active_tab].navigate(
                                                    Location::Dir(mp),
                                                    cfg.show_hidden,
                                                    cfg.default_view,
                                                    cfg.folders_first,
                                                    true,
                                                );
                                                window_geom::set_window_title(
                                                    &conn,
                                                    win,
                                                    &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                                );
                                            }
                                        }
                                        Err(e) if !e.is_empty() => {
                                            status_notice = Some((
                                                format!("Could not connect {}: {e}", t.display()),
                                                Instant::now(),
                                            ));
                                        }
                                        Err(_) => {}
                                    }
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    "disconnect_network_drive" | "disconnect_drive" => {
                        let keys_to_disconnect: Vec<String> = if act == "disconnect_drive" {
                            pending_drive_ctx
                                .take()
                                .map(|d| vec![d.key])
                                .unwrap_or_default()
                        } else {
                            let items = netmap::disconnect_dialog_items(&cfg.mapped, &cfg.letters);
                            if items.is_empty() {
                                status_notice = Some((
                                    "There are no network drives to disconnect.".into(),
                                    Instant::now(),
                                ));
                                need_redraw = true;
                            }
                            dialogs_ui::show_disconnect_drives_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &items,
                                &mut repaint_host,
                            )
                            .unwrap_or_default()
                        };
                        if !keys_to_disconnect.is_empty() {
                            let mut removed_targets = Vec::new();
                            for k in &keys_to_disconnect {
                                if let Some(t) = netmap::remove_mapping(&mut cfg.mapped, &mut cfg.letters, k) {
                                    removed_targets.push(t);
                                }
                            }
                            let kept_uris: HashSet<String> = cfg
                                .mapped
                                .iter()
                                .filter_map(|m| netmap::target_of(&m.target))
                                .filter_map(|t| t.uri())
                                .map(|u| u.to_ascii_lowercase())
                                .collect();
                            let mut gone_mounts: Vec<PathBuf> = Vec::new();
                            let mut unmount_errs: Vec<String> = Vec::new();
                            for t in &removed_targets {
                                if let Some(u) = t.uri() {
                                    if !kept_uris.contains(&u.to_ascii_lowercase()) {
                                        if let Some(fp) = netmap::fuse_path(t) {
                                            gone_mounts.push(fp);
                                        }
                                        if let Err(e) = netmap::unmount_target(t) {
                                            unmount_errs.push(e);
                                        }
                                    }
                                }
                            }
                            let (l, n) = refresh_drives(&mut cfg);
                            local_drives = l;
                            net_drives = n;
                            cfg.save_mapped(&local_drives, &net_drives);
                            if !gone_mounts.is_empty() {
                                for tb in &mut tabs {
                                    if let Location::Dir(ref cur) = tb.loc {
                                        if gone_mounts.iter().any(|m| cur == m || cur.starts_with(m)) {
                                            tb.navigate(
                                                Location::ThisPc,
                                                cfg.show_hidden,
                                                cfg.default_view,
                                                cfg.folders_first,
                                                true,
                                            );
                                        }
                                    }
                                }
                            }
                            window_geom::set_window_title(
                                &conn,
                                win,
                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                            );
                            if !unmount_errs.is_empty() {
                                status_notice = Some((
                                    format!("Disconnected with warning: {}", unmount_errs[0]),
                                    Instant::now(),
                                ));
                            } else {
                                let count = removed_targets.len();
                                let msg = if count == 1 {
                                    format!("Disconnected {}", removed_targets[0].display())
                                } else {
                                    format!("Disconnected {count} network drives")
                                };
                                status_notice = Some((msg, Instant::now()));
                            }
                            need_redraw = true;
                        }
                    }
                    "open_drive_tab" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                tabs.push(ExplorerTab::new(
                                    Location::Dir(mp),
                                    cfg.show_hidden,
                                    cfg.default_view,
                                    SortBy::Name,
                                    false,
                                    cfg.folders_first,
                                ));
                                active_tab = tabs.len() - 1;
                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                need_redraw = true;
                            }
                        }
                    }
                    "open_drive_window" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                spawn_new_window(&mp.display().to_string());
                            }
                        }
                    }
                    "pin_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                if !cfg.pins.contains(&mp) {
                                    cfg.pins.push(mp);
                                    cfg.save_pins();
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    "unpin_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                cfg.pins.retain(|p| p != &mp);
                                cfg.save_pins();
                                need_redraw = true;
                            }
                        }
                    }
                    "open_drive_term" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                open_terminal_in(&mp);
                            }
                        }
                    }
                    "copy_drive_path" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                clipboard.set_text(&conn, win, format!("\"{}\"", mp.display()));
                                status_notice = Some((i18n::tr("Copy as path").into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "paste_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if let Some(mp) = drv.mount_point {
                                if !fs_ops::fenced_out(&mp) {
                                    if let Some((srcs, is_cut)) = read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win) {
                                        let kind = if is_cut { JobKind::Move } else { JobKind::Copy };
                                        if start_copy_move_with_ui(
                                            &conn,
                                            screen_num,
                                            win,
                                            &mut text,
                                            &pal,
                                            scale,
                                            kind,
                                            srcs,
                                            mp,
                                            &mut active_jobs,
                                            &mut repaint_host,
                                        ) {
                                            need_redraw = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    "eject_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            loop {
                                match fs_ops::eject_drive(&drv.dev, drv.mount_point.as_deref()) {
                                    Ok(msg) => {
                                        if !drv.network
                                            && !drv.key.is_empty()
                                            && drv.key != "/"
                                            && !drv.key.starts_with('/')
                                        {
                                            fs_ops::forget_automount_uuid(&drv.key);
                                        }
                                        let (l, n) = refresh_drives(&mut cfg);
                                        local_drives = l;
                                        net_drives = n;
                                        status_notice = Some((msg, Instant::now()));
                                        break;
                                    }
                                    Err(e) => {
                                        if panels_ui::is_busy_error(&e) {
                                            let target = drv
                                                .mount_point
                                                .clone()
                                                .unwrap_or_else(|| PathBuf::from(&drv.dev));
                                            let retry = panels_ui::show_busy_unlocker_dialog(
                                                &conn,
                                                screen_num,
                                                win,
                                                &mut text,
                                                &pal,
                                                scale,
                                                &target,
                                                &e,
                                                &mut repaint_host,
                                            );
                                            if retry {
                                                continue;
                                            }
                                        }
                                        status_notice = Some((e, Instant::now()));
                                        break;
                                    }
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "open_diskmgmt" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if !fs_ops::launch_disk_management(Some(&drv.dev)) {
                                status_notice = Some(("thanksos-diskmgmt not found".into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "open_diskmgmt_any" => {
                        if !fs_ops::launch_disk_management(None) {
                            status_notice = Some(("thanksos-diskmgmt not found".into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "open_settings" => {
                        if !fs_ops::launch_settings() {
                            status_notice = Some(("thanksos-settings not found".into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "system_props" => {
                        if !fs_ops::launch_settings_system() {
                            status_notice = Some(("thanksos-settings not found".into(), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "change_drive_letter" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            let all: Vec<DriveInfo> = local_drives.iter().chain(net_drives.iter()).cloned().collect();
                            if let Some(ch) = dialogs_ui::show_change_drive_letter_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &drv,
                                &all,
                                &mut repaint_host,
                            ) {
                                match fs_ops::set_drive_letter(&mut cfg.letters, &all, &drv.key, ch.letter.as_deref(), ch.swap) {
                                    Ok(assigned) => {
                                        let (l, n) = refresh_drives(&mut cfg);
                                        local_drives = l;
                                        net_drives = n;
                                        cfg.save_letters(&local_drives, &net_drives);
                                        window_geom::set_window_title(
                                            &conn,
                                            win,
                                            &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                        );
                                        let msg = match assigned {
                                            Some(lt) => format!("Assigned {lt}: to {}", drv.label),
                                            None => format!("Removed drive letter for {}", drv.label),
                                        };
                                        status_notice = Some((msg, Instant::now()));
                                    }
                                    Err(e) => status_notice = Some((e, Instant::now())),
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "open_new_window" => {
                        let dirs: Vec<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_dir)
                            .map(|e| e.path.clone())
                            .take(5)
                            .collect();
                        for d in dirs {
                            spawn_new_window(&d.display().to_string());
                        }
                    }
                    "unpin_current" => {
                        if let Some(dir) = tabs[active_tab].loc.as_dir().cloned() {
                            cfg.pins.retain(|p| p != &dir);
                            cfg.save_pins();
                            need_redraw = true;
                        }
                    }
                    "unpin_selected" => {
                        let dirs: HashSet<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_dir)
                            .map(|e| e.path.clone())
                            .collect();
                        cfg.pins.retain(|p| !dirs.contains(p));
                        cfg.save_pins();
                        need_redraw = true;
                    }
                    "edit_file" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            fs_ops::launch_editor_for(&first.path);
                        }
                    }
                    "set_wallpaper" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            if fs_ops::launch_wallpaper_setter(&first.path) {
                                status_notice = Some(("Desktop background updated".into(), Instant::now()));
                            } else {
                                status_notice = Some(("thanksos-desktop not found".into(), Instant::now()));
                            }
                            need_redraw = true;
                        }
                    }
                    "extract_all" => {
                        let arcs: Vec<PathBuf> = tabs[active_tab]
                            .selected_entries()
                            .into_iter()
                            .filter(|e| e.is_archive)
                            .map(|e| e.path.clone())
                            .collect();
                        if let Some(arc) = arcs.into_iter().next() {
                            {
                                let arc_name = arc
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("archive")
                                    .to_string();
                                let stem = fs_ops::archive_stem(&arc_name);
                                let default_dest = tabs[active_tab]
                                    .loc
                                    .as_dir()
                                    .cloned()
                                    .or_else(|| arc.parent().map(Path::to_path_buf))
                                    .unwrap_or_else(paths::home_dir)
                                    .join(stem);
                                if let Some((dest, open_when_done)) = dialogs_ui::show_extract_all_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    &arc_name,
                                    &default_dest,
                                    &mut repaint_host,
                                ) {
                                    if !fs_ops::fenced_out(&dest) {
                                        let j = fs_ops::start_archive_job(JobKind::Extract, vec![arc.clone()], dest.clone(), None);
                                        wait_and_show_copy_dialog_if_active(
                                            &conn,
                                            screen_num,
                                            win,
                                            &mut text,
                                            &pal,
                                            scale,
                                            JobKind::Extract,
                                            &j,
                                            &[arc],
                                            &dest,
                                            &mut repaint_host,
                                        );
                                        if open_when_done {
                                            pending_extract_open.push((Arc::clone(&j), dest));
                                        }
                                        active_jobs.push(j);
                                    }
                                }
                                need_redraw = true;
                            }
                        }
                    }
                    "create_shortcut" => {
                        let ps = tabs[active_tab].selected_paths();
                        let mut created = 0usize;
                        for p in ps {
                            let target_dir = tabs[active_tab]
                                .loc
                                .as_dir()
                                .cloned()
                                .or_else(|| p.parent().map(Path::to_path_buf));
                            if let Some(dir) = target_dir {
                                if fs_ops::create_shortcut_in(&p, &dir).is_ok() {
                                    created += 1;
                                }
                            }
                        }
                        if created > 0 {
                            tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                            status_notice = Some((format!("Created {created} shortcut(s)"), Instant::now()));
                            need_redraw = true;
                        }
                    }
                    "shortcut_desktop" => {
                        let ps = tabs[active_tab].selected_paths();
                        let desk = paths::home_dir().join("Desktop");
                        if desk.is_dir() && !fs_ops::fenced_out(&desk) {
                            let mut created = 0usize;
                            for p in ps {
                                if fs_ops::create_shortcut_in(&p, &desk).is_ok() {
                                    created += 1;
                                }
                            }
                            if created > 0 {
                                status_notice = Some((format!("Created {created} Desktop shortcut(s)"), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "paste_shortcut" => {
                        if let Some(dir) = tabs[active_tab].loc.as_dir().cloned() {
                            if let Some((srcs, _)) = read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win) {
                                let mut created = 0usize;
                                for p in &srcs {
                                    if fs_ops::create_shortcut_in(p, &dir).is_ok() {
                                        created += 1;
                                    }
                                }
                                if created > 0 {
                                    tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    status_notice = Some((format!("Pasted {created} shortcut(s)"), Instant::now()));
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    "drive_props" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            let out = dialogs_ui::show_properties_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &mut icons,
                                &pal,
                                scale,
                                PropertiesTarget::Drive(&drv),
                                &local_drives,
                                &net_drives,
                                &mut repaint_host,
                            );
                            if let Some((k, lbl)) = out.label_changed {
                                cfg.drive_names.insert(k, lbl);
                                let (l, n) = refresh_drives(&mut cfg);
                                local_drives = l;
                                net_drives = n;
                                cfg.save_letters(&local_drives, &net_drives);
                            }
                            if let Some((k, letter, swap)) = out.letter_changed {
                                let all: Vec<DriveInfo> = local_drives.iter().chain(net_drives.iter()).cloned().collect();
                                if fs_ops::set_drive_letter(&mut cfg.letters, &all, &k, letter.as_deref(), swap).is_ok() {
                                    let (l, n) = refresh_drives(&mut cfg);
                                    local_drives = l;
                                    net_drives = n;
                                    cfg.save_letters(&local_drives, &net_drives);
                                    window_geom::set_window_title(
                                        &conn,
                                        win,
                                        &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                    );
                                }
                            }
                            if out.unlock_requested {
                                pending_drive_ctx = Some(drv);
                                pending_actions.push("unlock_drive".into());
                            }
                            need_redraw = true;
                        }
                    }
                    "props" => {
                        let ctx_ps = pending_ctx_paths.take();
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let sel_ps = active_t.selected_paths();
                        match resolve_properties_target(
                            &active_t.loc,
                            &sel_ps,
                            ctx_ps.as_deref(),
                            selected_drive_key.as_deref(),
                            &local_drives,
                            &net_drives,
                        ) {
                            ResolvedPropsTarget::SystemProps => {
                                pending_actions.push("system_props".into());
                            }
                            ResolvedPropsTarget::Drive(drv) => {
                                pending_drive_ctx = Some(*drv);
                                pending_actions.push("drive_props".into());
                            }
                            ResolvedPropsTarget::ArchiveSelected => {
                                if let Some((arc_p, inner)) = active_t.loc.as_archive() {
                                    let ents: Vec<_> = active_t.selected_entries().into_iter().cloned().collect();
                                    dialogs_ui::show_archive_entry_properties_dialog(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        arc_p,
                                        inner,
                                        &ents,
                                        &mut repaint_host,
                                    );
                                    need_redraw = true;
                                }
                            }
                            ResolvedPropsTarget::Paths(ps) if !ps.is_empty() => {
                                let out = dialogs_ui::show_properties_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &mut icons,
                                    &pal,
                                    scale,
                                    PropertiesTarget::Paths(&ps),
                                    &local_drives,
                                    &net_drives,
                                    &mut repaint_host,
                                );
                                if out.renamed.is_some() || out.perms_changed {
                                    tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                                }
                                need_redraw = true;
                            }
                            _ => {}
                        }
                    }
                    "quick_look" => {
                        if quick_look.is_some() {
                            quick_look = None;
                            ql_sb_grab = None;
                            need_redraw = true;
                        } else {
                            let ql_tab = if dual_pane && active_pane == 1 {
                                secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                            } else {
                                &tabs[active_tab]
                            };
                            if let Some(opened) = open_quick_look_for_tab(
                                ql_tab,
                                &mut icons,
                                &mut quick_look_cache,
                                cur_w as i32,
                                cur_h as i32,
                                scale,
                                true,
                            ) {
                                quick_look = Some(opened);
                                ql_sb_grab = None;
                                need_redraw = true;
                            }
                        }
                    }
                    "duplicate" => {
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let ps = active_t.selected_paths();
                        let can_dup = active_t.loc.as_dir().is_some()
                            || matches!(active_t.loc, Location::Search { .. } | Location::Recent);
                        if can_dup && !ps.is_empty() {
                            let dest_hint = ps
                                .first()
                                .and_then(|p| p.parent())
                                .map(Path::to_path_buf)
                                .unwrap_or_default();
                            status_notice = Some((format!("Duplicating {} item(s)...", ps.len()), Instant::now()));
                            let j = fs_ops::start_file_job(JobKind::Duplicate, ps.clone(), PathBuf::new());
                            wait_and_show_copy_dialog_if_active(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                JobKind::Duplicate,
                                &j,
                                &ps,
                                &dest_hint,
                                &mut repaint_host,
                            );
                            active_jobs.push(j);
                            need_redraw = true;
                        }
                    }
                    "create_link_in" => {
                        let ps = tabs[active_tab].selected_paths();
                        if !ps.is_empty() {
                            let init = tabs[active_tab]
                                .loc
                                .as_dir()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| paths::home_dir().display().to_string());
                            if let Some(dest_s) = dialogs_ui::show_path_prompt_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                i18n::tr("Create link in..."),
                                i18n::tr("Destination folder:"),
                                &init,
                                i18n::tr("Create"),
                                &mut repaint_host,
                            ) {
                                let dest = PathBuf::from(dest_s);
                                if dest.is_dir() {
                                    let mut created = 0usize;
                                    for p in ps {
                                        if fs_ops::create_symlink_in(&p, &dest).is_ok() {
                                            created += 1;
                                        }
                                    }
                                    tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                                    status_notice = Some((format!("Created {created} link(s)"), Instant::now()));
                                } else {
                                    status_notice = Some(("Destination folder does not exist".into(), Instant::now()));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "open_with_choose" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            if let Some(chosen) = openwith::show_choose_app_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &mut icons,
                                &pal,
                                scale,
                                &first.path,
                                openwith::ChooseAppMode::Open,
                                &mut repaint_host,
                            ) {
                                let res = if let Some(ref custom) = chosen.custom_cmd {
                                    if fs_ops::launch_command_with_path(custom, &first.path) {
                                        Ok(())
                                    } else {
                                        Err(format!("Could not start {custom}"))
                                    }
                                } else {
                                    openwith::launch_desktop_app(&chosen.app, std::slice::from_ref(&first.path))
                                };
                                match res {
                                    Ok(()) => {
                                        fs_ops::record_recent_file(&first.path);
                                        if chosen.set_as_default {
                                            status_notice = Some((
                                                format!("Opened with {} (set as default)", chosen.app.name),
                                                Instant::now(),
                                            ));
                                        }
                                    }
                                    Err(e) => status_notice = Some((e, Instant::now())),
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "toggle_details_pane" => {
                        cfg.details_pane = !cfg.details_pane;
                        details_pane_state.visible = cfg.details_pane;
                        if !details_pane_state.visible {
                            details_pane_state.cancel_workers();
                            details_pane_state.tags_editing = false;
                        } else {
                            details_pane_state.target_paths.clear();
                        }
                        cfg.save_key("details_pane", json!(cfg.details_pane));
                        need_redraw = true;
                    }
                    "toggle_dual_pane" => {
                        dual_pane = !dual_pane;
                        if dual_pane {
                            if secondary_tab.is_none() {
                                let start_loc = tabs[active_tab]
                                    .loc
                                    .as_dir()
                                    .cloned()
                                    .map(Location::Dir)
                                    .unwrap_or_else(|| Location::Dir(paths::home_dir()));
                                let mut t2 = ExplorerTab::new(
                                    start_loc,
                                    cfg.show_hidden,
                                    ViewMode::Details,
                                    SortBy::Name,
                                    false,
                                    cfg.folders_first,
                                );
                                t2.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                secondary_tab = Some(t2);
                            }
                            status_notice = Some(("Dual pane enabled (Tab switches pane, Shift+F5 copy, Shift+F6 move)".into(), Instant::now()));
                        } else {
                            active_pane = 0;
                            secondary_tab = None;
                        }
                        need_redraw = true;
                    }
                    "dual_copy" | "dual_move" => {
                        let other_arc = secondary_tab.as_ref().and_then(|sec| {
                            let other = if active_pane == 0 { sec } else { &tabs[active_tab] };
                            other.loc.as_archive().map(|(a, inner)| (a.clone(), inner.to_string()))
                        });
                        if let Some((archive, inner_dir)) = other_arc.filter(|_| dual_pane) {
                            // The opposite pane is inside an archive: add the items to it
                            let srcs = if active_pane == 0 {
                                tabs[active_tab].selected_paths()
                            } else {
                                secondary_tab.as_ref().map(|t| t.selected_paths()).unwrap_or_default()
                            };
                            if let Some(why) = archive_write::write_refusal(&archive) {
                                status_notice = Some((why, Instant::now()));
                            } else if !srcs.is_empty() {
                                match start_archive_add(
                                    archive, inner_dir, srcs, act == "dual_move", &conn, screen_num, win, &mut text, &pal, scale, &mut active_jobs,
                                    &mut repaint_host,
                                ) {
                                    Ok(job) => archive_jobs.extend(job),
                                    Err(why) => status_notice = Some((why, Instant::now())),
                                }
                            }
                            need_redraw = true;
                        } else if dual_pane {
                            let is_move = act == "dual_move";
                            if let Some(dest) = dual_pane_transfer_target(active_pane, &tabs[active_tab], secondary_tab.as_ref()) {
                                let srcs = if active_pane == 0 {
                                    tabs[active_tab].selected_paths()
                                } else {
                                    secondary_tab.as_ref().map(|t| t.selected_paths()).unwrap_or_default()
                                };
                                if !srcs.is_empty() && dest.is_dir() && !fs_ops::fenced_out(&dest) {
                                    let kind = if is_move { JobKind::Move } else { JobKind::Copy };
                                    if start_copy_move_with_ui(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        kind,
                                        srcs,
                                        dest,
                                        &mut active_jobs,
                                        &mut repaint_host,
                                    ) {
                                        status_notice = Some((
                                            format!("{} to opposite pane", if is_move { "Moving" } else { "Copying" }),
                                            Instant::now(),
                                        ));
                                    }
                                    need_redraw = true;
                                }
                            } else {
                                status_notice = Some(("Opposite pane must show a folder".into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "toggle_col_tags" => {
                        cfg.show_col_tags = !cfg.show_col_tags;
                        cfg.save_key("show_col_tags", json!(cfg.show_col_tags));
                        need_redraw = true;
                    }
                    "toggle_col_rating" => {
                        cfg.show_col_rating = !cfg.show_col_rating;
                        cfg.save_key("show_col_rating", json!(cfg.show_col_rating));
                        need_redraw = true;
                    }
                    "convert_image" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            if first.is_image {
                                if let Some(out_p) = panels_ui::show_image_convert_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    &first.path,
                                    &mut repaint_host,
                                ) {
                                    tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    status_notice = Some((
                                        format!(
                                            "Saved {}",
                                            out_p.file_name().and_then(|s| s.to_str()).unwrap_or("image")
                                        ),
                                        Instant::now(),
                                    ));
                                }
                                need_redraw = true;
                            }
                        }
                    }
                    "trash_props" => {
                        let mut on_empty = || {
                            let j = fs_ops::start_file_job(JobKind::EmptyTrash, Vec::new(), PathBuf::new());
                            active_jobs.push(Arc::clone(&j));
                            j
                        };
                        if let Some(res) = panels_ui::show_recycle_bin_properties_dialog(
                            &conn,
                            screen_num,
                            win,
                            &mut text,
                            &pal,
                            scale,
                            &local_drives,
                            &cfg.trash_limits,
                            cfg.confirm_trash,
                            &mut on_empty,
                            &mut repaint_host,
                        ) {
                            cfg.trash_limits = res.limits;
                            cfg.confirm_trash = res.confirm_trash;
                            cfg.save_trash_limits();
                            cfg.save_key("confirm_trash", json!(cfg.confirm_trash));
                            if res.emptied && tabs[active_tab].loc == Location::Trash {
                                tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                            }
                            status_notice = Some(("Saved Recycle Bin properties".into(), Instant::now()));
                        }
                        need_redraw = true;
                    }
                    "send_to_start" => {
                        let ps = tabs[active_tab].selected_paths();
                        match fs_ops::send_to_start_menu(&ps) {
                            Ok(n) if n > 0 => {
                                status_notice = Some((format!("Pinned {n} item(s) to Start menu"), Instant::now()));
                            }
                            Ok(_) => {}
                            Err(e) => status_notice = Some((e, Instant::now())),
                        }
                        need_redraw = true;
                    }
                    "play_media_playlist" => {
                        let ps = tabs[active_tab].selected_paths();
                        match fs_ops::play_media_playlist(&ps) {
                            Ok(n) => {
                                status_notice = Some((format!("Playing {n} media file(s)"), Instant::now()));
                            }
                            Err(e) => status_notice = Some((e, Instant::now())),
                        }
                        need_redraw = true;
                    }
                    "open_options" => {
                        pending_actions.push("open_options:general".into());
                    }
                    "checksums" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            if !first.is_dir {
                                if let Some(sha) = dialogs_ui::show_checksums_dialog(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    &first.path,
                                    &mut repaint_host,
                                ) {
                                    clipboard.set_text(&conn, win, sha);
                                    status_notice = Some((i18n::tr("Copy SHA-256").into(), Instant::now()));
                                }
                                need_redraw = true;
                            }
                        }
                    }
                    "run_in_terminal" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            let dir = first.path.parent().unwrap_or(Path::new("/"));
                            for bin in ["thanksos-terminal", "xfce4-terminal", "x-terminal-emulator"] {
                                if Command::new(bin)
                                    .arg("-e")
                                    .arg(&first.path)
                                    .current_dir(dir)
                                    .stdin(Stdio::null())
                                    .stdout(Stdio::null())
                                    .stderr(Stdio::null())
                                    .spawn_reaped()
                                    .is_ok()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    "make_executable" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            if fs_ops::allow_appimage(&first.path).is_ok() {
                                status_notice = Some((format!("Marked {} executable", first.name), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "iso_mount" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            match fs_ops::mount_disk_image(&first.path) {
                                Ok(mp) => {
                                    let (l, n) = refresh_drives(&mut cfg);
                                    local_drives = l;
                                    net_drives = n;
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    status_notice = Some((format!("Mounted {}", first.name), Instant::now()));
                                }
                                Err(e) => status_notice = Some((format!("Mount failed: {e}"), Instant::now())),
                            }
                            need_redraw = true;
                        }
                    }
                    "iso_unmount" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first().cloned().cloned() {
                            match fs_ops::unmount_disk_image(&first.path) {
                                Ok(()) => {
                                    let (l, n) = refresh_drives(&mut cfg);
                                    local_drives = l;
                                    net_drives = n;
                                    status_notice = Some((format!("Unmounted {}", first.name), Instant::now()));
                                }
                                Err(e) => status_notice = Some((format!("Unmount failed: {e}"), Instant::now())),
                            }
                            need_redraw = true;
                        }
                    }
                    "iso_write_usb" => {
                        if let Some(first) = tabs[active_tab].selected_entries().first() {
                            if !fs_ops::launch_write_to_usb(&first.path) {
                                status_notice = Some(("thanksos-usbwriter / thanksos-diskmgmt not found".into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "format_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if !fs_ops::launch_disk_format(&drv.dev) {
                                status_notice = Some(("thanksos-diskmgmt not found".into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "wipe_drive" => {
                        if let Some(drv) = pending_drive_ctx.take() {
                            if !fs_ops::launch_disk_wipe(&drv.dev) {
                                status_notice = Some(("thanksos-diskmgmt not found".into(), Instant::now()));
                                need_redraw = true;
                            }
                        }
                    }
                    "arc_extract_sel" => {
                        if let Some((archive, members)) = arc_sel.filter(|(_, m)| !m.is_empty()) {
                            let outer = archive_fs::outermost(&archive);
                            let def_dest = outer.parent().unwrap_or(Path::new("/")).display().to_string();
                            if let Some(dest_s) = dialogs_ui::show_path_prompt_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                i18n::tr("Extract selected..."),
                                i18n::tr("Destination folder:"),
                                &def_dest,
                                i18n::tr("Extract"),
                                &mut repaint_host,
                            ) {
                                let dest = PathBuf::from(dest_s);
                                if !dest.is_absolute() {
                                    status_notice = Some(("Type the full path of the folder".into(), Instant::now()));
                                } else if !fs_ops::fenced_out(&dest) {
                                    archive_jobs.push(run_archive_job(
                                        ArchiveTask::ExtractTo(dest), archive, members, &conn, screen_num, win, &mut text, &pal,
                                        scale, &mut active_jobs, &mut repaint_host,
                                    ));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    "arc_dual_copy" => {
                        if let Some((archive, members)) = arc_sel.filter(|(_, m)| !m.is_empty()) {
                            match dual_pane_transfer_target(active_pane, &tabs[active_tab], secondary_tab.as_ref()) {
                                Some(dest) if !fs_ops::fenced_out(&dest) => archive_jobs.push(run_archive_job(
                                    ArchiveTask::ExtractTo(dest), archive, members, &conn, screen_num, win, &mut text, &pal, scale,
                                    &mut active_jobs, &mut repaint_host,
                                )),
                                _ => status_notice = Some(("Opposite pane must show a folder".into(), Instant::now())),
                            }
                            need_redraw = true;
                        }
                    }
                    "arc_paste" | "arc_paste_into" => {
                        need_redraw = true;
                        let Some((archive, inner_dir)) = arc_dest else { continue };
                        if let Some(why) = archive_write::write_refusal(&archive) {
                            status_notice = Some((why, Instant::now()));
                        } else if let Some((sources, cut)) =
                            read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win)
                        {
                            match start_archive_add(
                                archive, inner_dir, sources, cut, &conn, screen_num, win, &mut text, &pal, scale, &mut active_jobs,
                                &mut repaint_host,
                            ) {
                                Ok(job) => archive_jobs.extend(job),
                                Err(why) => status_notice = Some((why, Instant::now())),
                            }
                        } else {
                            status_notice = Some(("There are no files on the clipboard to add".into(), Instant::now()));
                        }
                    }
                    "arc_new_folder" => {
                        need_redraw = true;
                        let Some((archive, inner_dir)) = arc_dest else { continue };
                        if let Some(why) = archive_write::write_refusal(&archive) {
                            status_notice = Some((why, Instant::now()));
                        } else {
                            archive_jobs.push(run_archive_job(
                                ArchiveTask::NewFolder(inner_dir),
                                archive,
                                Vec::new(),
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &mut active_jobs,
                                &mut repaint_host,
                            ));
                        }
                    }
                    "arc_delete" => {
                        need_redraw = true;
                        let Some((archive, members)) = arc_sel.filter(|(_, m)| !m.is_empty()) else { continue };
                        if let Some(why) = archive_write::write_refusal(&archive) {
                            status_notice = Some((why, Instant::now()));
                            continue;
                        }
                        let is_en = i18n::current_locale() == "en";
                        let body = match members.as_slice() {
                            [one] if is_en => format!(
                                "Delete '{}' from the archive?\nThis cannot be undone.",
                                archive_fs::split_member(one).1
                            ),
                            [one] => format!("'{}'", archive_fs::split_member(one).1),
                            many if is_en => {
                                format!("Delete these {} items from the archive?\nThis cannot be undone.", many.len())
                            }
                            many => i18n::format_items_count(i18n::current_locale(), many.len()),
                        };
                        let yes = dialogs::show_confirm_dialog(
                            &conn,
                            screen_num,
                            win,
                            &mut text,
                            scale,
                            pal.light,
                            &ConfirmOpts {
                                title: i18n::tr("Delete File"),
                                heading: if is_en { "Delete from the archive?" } else { i18n::tr("Permanently delete?") },
                                body: &body,
                                confirm_label: i18n::tr("Yes"),
                                cancel_label: i18n::tr("No"),
                                danger: true,
                            },
                            &mut repaint_host,
                        );
                        if yes {
                            archive_jobs.push(run_archive_job(
                                ArchiveTask::Delete, archive, members, &conn, screen_num, win, &mut text, &pal, scale,
                                &mut active_jobs, &mut repaint_host,
                            ));
                        }
                    }
                    "arc_copy" => {
                        if let Some((archive, members)) = arc_sel.filter(|(_, m)| !m.is_empty()) {
                            archive_jobs.push(run_archive_job(
                                ArchiveTask::Copy, archive, members, &conn, screen_num, win, &mut text, &pal, scale,
                                &mut active_jobs, &mut repaint_host,
                            ));
                            need_redraw = true;
                        }
                    }
                    "arc_extract_all" => {
                        if let Some((archive, _)) = arc_sel {
                            need_redraw = true;
                            let outer = archive_fs::outermost(&archive);
                            let here = outer.parent().unwrap_or(Path::new("/"));
                            let arc_name = archive.file_name().and_then(|s| s.to_str()).unwrap_or("archive").to_string();
                            if let Some((dest, open_when_done)) = dialogs_ui::show_extract_all_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &arc_name,
                                &fs_ops::smart_extract_here_dest(&archive, here),
                                &mut repaint_host,
                            ) {
                                if !fs_ops::fenced_out(&dest) {
                                    let j = fs_ops::start_archive_job(JobKind::Extract, vec![archive.clone()], dest.clone(), None);
                                    wait_and_show_copy_dialog_if_active(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        JobKind::Extract,
                                        &j,
                                        &[archive],
                                        &dest,
                                        &mut repaint_host,
                                    );
                                    if open_when_done {
                                        pending_extract_open.push((Arc::clone(&j), dest));
                                    }
                                    active_jobs.push(j);
                                }
                            }
                        }
                    }
                    "copy_to_choose" | "move_to_choose" => {
                        let is_move = act == "move_to_choose";
                        let active_t = if dual_pane && active_pane == 1 {
                            secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                        } else {
                            &tabs[active_tab]
                        };
                        let ps = pending_ctx_paths
                            .take()
                            .filter(|v| !v.is_empty())
                            .unwrap_or_else(|| active_t.selected_paths());
                        if !ps.is_empty() {
                            let init = paths::home_dir().display().to_string();
                            if let Some(dest_s) = dialogs_ui::show_path_prompt_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                if is_move { i18n::tr("Move to...") } else { i18n::tr("Copy to...") },
                                i18n::tr("Destination folder:"),
                                &init,
                                if is_move { i18n::tr("Move") } else { i18n::tr("Copy") },
                                &mut repaint_host,
                            ) {
                                let dest = PathBuf::from(dest_s);
                                if dest.is_dir() && !fs_ops::fenced_out(&dest) {
                                    let kind = if is_move { JobKind::Move } else { JobKind::Copy };
                                    start_copy_move_with_ui(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        kind,
                                        ps,
                                        dest,
                                        &mut active_jobs,
                                        &mut repaint_host,
                                    );
                                } else {
                                    status_notice = Some(("Destination folder does not exist".into(), Instant::now()));
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    other => {
                        if let Some(tab_word) = other.strip_prefix("open_options:") {
                            let init_tab = options_ui::OptionsTab::from_str(tab_word);
                            let init_vals = cfg.to_folder_options();
                            let can_apply_folders = tabs[active_tab].loc.as_dir().is_some();
                            let cur_view = tabs[active_tab].view;
                            let cur_sort = tabs[active_tab].sort;
                            let cur_desc = tabs[active_tab].sort_desc;

                            let mut applied_any = false;
                            let mut reload_tabs = false;
                            let mut reload_drives = false;
                            let mut clear_hist = false;
                            let mut apply_to_all = false;
                            let mut reset_all = false;

                            let mut on_apply = |vals: &options_ui::FolderOptionsValues| {
                                let (h_chg, d_chg) = cfg.apply_folder_options(vals, true);
                                applied_any = true;
                                if h_chg {
                                    reload_tabs = true;
                                }
                                if d_chg {
                                    reload_drives = true;
                                }
                            };
                            let mut on_clear = || {
                                clear_hist = true;
                            };
                            let mut on_apply_folders = || {
                                apply_to_all = true;
                            };
                            let mut on_reset_folders = || {
                                reset_all = true;
                            };

                            let _res = options_ui::show_folder_options_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                init_vals,
                                init_tab,
                                can_apply_folders,
                                &mut on_apply,
                                &mut on_clear,
                                &mut on_apply_folders,
                                &mut on_reset_folders,
                                &mut repaint_host,
                            );

                            if clear_hist {
                                let _ = fs_ops::clear_recent_files();
                                cfg.address_history.clear();
                                cfg.save_key("address_history", json!([]));
                                if tabs[active_tab].loc == Location::Recent {
                                    tabs[active_tab].reload(cfg.show_hidden, cfg.folders_first);
                                }
                            }
                            if apply_to_all && cur_view != ViewMode::ThisPc {
                                cfg.default_view = cur_view;
                                cfg.save_key("view", json!(cur_view.as_str()));
                                cfg.save_key("sort", json!(cur_sort.as_str()));
                                if let Some(cfg_dir) = config_path().parent() {
                                    fs_ops::reset_folder_prefs(cfg_dir);
                                }
                                for t in &mut tabs {
                                    if t.loc != Location::ThisPc {
                                        t.view = cur_view;
                                        t.sort = cur_sort;
                                        t.sort_desc = cur_desc;
                                        t.sort_preserving_selection(cfg.folders_first);
                                    }
                                }
                            }
                            if reset_all {
                                if let Some(cfg_dir) = config_path().parent() {
                                    fs_ops::reset_folder_prefs(cfg_dir);
                                }
                                for t in &mut tabs {
                                    if t.loc != Location::ThisPc {
                                        t.view = cfg.default_view;
                                        t.sort = SortBy::Name;
                                        t.sort_desc = false;
                                        t.sort_preserving_selection(cfg.folders_first);
                                    }
                                }
                            }
                            if reload_drives {
                                let (l, n) = refresh_drives(&mut cfg);
                                local_drives = l;
                                net_drives = n;
                            }
                            if reload_tabs || applied_any {
                                for t in &mut tabs {
                                    if reload_tabs {
                                        t.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    } else {
                                        t.sort_preserving_selection(cfg.folders_first);
                                    }
                                }
                                if let Some(ref mut t2) = secondary_tab {
                                    if reload_tabs {
                                        t2.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                    } else {
                                        t2.sort_preserving_selection(cfg.folders_first);
                                    }
                                }
                            }
                            need_redraw = true;
                        } else if let Some(stars_s) = other.strip_prefix("rate:") {
                            if let Ok(stars) = stars_s.parse::<u8>() {
                                let ps = tabs[active_tab].selected_paths();
                                let mut ok_n = 0usize;
                                for p in ps {
                                    if fs_ops::set_rating(&p, stars).is_ok() {
                                        ok_n += 1;
                                    }
                                }
                                let msg = if stars == 0 {
                                    format!("Cleared rating on {ok_n} item(s)")
                                } else {
                                    format!("Rated {} ({ok_n} item(s))", "★".repeat(stars as usize))
                                };
                                status_notice = Some((msg, Instant::now()));
                                need_redraw = true;
                            }
                        } else if let Some(dp) = other.strip_prefix("copy_to_dir:") {
                            let active_t = if dual_pane && active_pane == 1 {
                                secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                            } else {
                                &tabs[active_tab]
                            };
                            let ps = pending_ctx_paths
                                .take()
                                .filter(|v| !v.is_empty())
                                .unwrap_or_else(|| active_t.selected_paths());
                            let dest = PathBuf::from(dp);
                            if !ps.is_empty()
                                && dest.is_dir()
                                && !fs_ops::fenced_out(&dest)
                                && start_copy_move_with_ui(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    JobKind::Copy,
                                    ps,
                                    dest,
                                    &mut active_jobs,
                                    &mut repaint_host,
                                )
                            {
                                need_redraw = true;
                            }
                        } else if let Some(dp) = other.strip_prefix("move_to_dir:") {
                            let active_t = if dual_pane && active_pane == 1 {
                                secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                            } else {
                                &tabs[active_tab]
                            };
                            let ps = pending_ctx_paths
                                .take()
                                .filter(|v| !v.is_empty())
                                .unwrap_or_else(|| active_t.selected_paths());
                            let dest = PathBuf::from(dp);
                            if !ps.is_empty()
                                && dest.is_dir()
                                && !fs_ops::fenced_out(&dest)
                                && start_copy_move_with_ui(
                                    &conn,
                                    screen_num,
                                    win,
                                    &mut text,
                                    &pal,
                                    scale,
                                    JobKind::Move,
                                    ps,
                                    dest,
                                    &mut active_jobs,
                                    &mut repaint_host,
                                )
                            {
                                need_redraw = true;
                            }
                        } else if let Some(surface) = other
                            .strip_prefix("arrange_menu:")
                            .or_else(|| other.strip_prefix("edit_menu:"))
                        {
                            let title: String = if i18n::current_locale() == "en" {
                                match surface {
                                    "background" => "Empty space".into(),
                                    "drive" => "Drives".into(),
                                    _ => "Files and folders".into(),
                                }
                            } else {
                                match surface {
                                    "background" => i18n::tr("Folder").into(),
                                    "drive" => i18n::tr("Devices and drives").into(),
                                    _ => i18n::tr("Files").into(),
                                }
                            };
                            let defaults = if pending_ctx_default_keys.is_empty() {
                                let (_, raw) = build_file_context_menu_raw(
                                    &tabs[active_tab],
                                    &cfg,
                                    !clip_files.is_empty(),
                                    &undo_stack,
                                    &local_drives,
                                );
                                menu_order::default_menu_keys(&raw)
                            } else {
                                pending_ctx_default_keys.clone()
                            };
                            let start = menu_order::merge_order_keys(
                                cfg.menu_custom.order_for(surface),
                                &defaults,
                            );
                            if let Some(out) = dialogs_ui::show_menu_arranger_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &pal,
                                scale,
                                &title,
                                &start,
                                &defaults,
                                cfg.menu_custom.hidden_for(surface),
                                &mut repaint_host,
                            ) {
                                if out.reset_default {
                                    cfg.menu_custom.set_surface(surface, Vec::new(), Vec::new());
                                    status_notice = Some((i18n::tr("Reset default").into(), Instant::now()));
                                } else {
                                    cfg.menu_custom.set_surface(surface, out.order, out.hidden);
                                    status_notice = Some((i18n::tr("Arrange right-click menu").into(), Instant::now()));
                                }
                                let _ = cfg.menu_custom.save_to(&config_path());
                                need_redraw = true;
                            }
                        } else if let Some(vm_s) = other.strip_prefix("view:") {
                            tabs[active_tab].view = ViewMode::from_str(vm_s);
                            persist_tab_folder_pref(&tabs[active_tab]);
                            need_redraw = true;
                        } else if let Some(cmd) = other.strip_prefix("open_with:") {
                            if let Some(first) = tabs[active_tab].selected_entries().first() {
                                fs_ops::record_recent_file(&first.path);
                                fs_ops::launch_command_with_path(cmd, &first.path);
                            }
                        } else if let Some(so_s) = other.strip_prefix("sort:") {
                            let tab = &mut tabs[active_tab];
                            match so_s {
                                "name" => tab.sort = SortBy::Name,
                                "date" => tab.sort = SortBy::Date,
                                "type" => tab.sort = SortBy::Type,
                                "size" => tab.sort = SortBy::Size,
                                "asc" => tab.sort_desc = false,
                                "desc" => tab.sort_desc = true,
                                _ => {}
                            }
                            tab.sort_preserving_selection(cfg.folders_first);
                            persist_tab_folder_pref(tab);
                            need_redraw = true;
                        } else if let Some(ti_s) = other.strip_prefix("close_tab_idx:") {
                            if let Ok(ti) = ti_s.parse::<usize>() {
                                if tabs.len() > 1 && ti < tabs.len() {
                                    let closed = tabs.remove(ti);
                                    closed_tabs.push(closed.loc);
                                    if closed_tabs.len() > 32 {
                                        closed_tabs.remove(0);
                                    }
                                    active_tab = active_tab.min(tabs.len() - 1);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            }
                        } else if let Some(qat_k) = other.strip_prefix("qat_toggle:") {
                            if apply_qat_toggle(&mut cfg, qat_k, true) {
                                need_redraw = true;
                            }
                        } else if let Some(hi_s) = other.strip_prefix("goto_addr_hist:") {
                            if let Ok(hi) = hi_s.parse::<usize>() {
                                if let Some(typed) = cfg.address_history.get(hi).cloned() {
                                    if typed.starts_with("smb://") || typed.starts_with("sftp://") || typed.starts_with("\\\\") {
                                        pending_actions.push(format!("mount_and_open_uri:{typed}"));
                                    } else {
                                        let (loc, sel) = parse_target_with_drives(&typed, false, &local_drives, &net_drives);
                                        icons.cancel_pending_folder_thumbs();
                                        tabs[active_tab].navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                        if let Some(sp) = sel {
                                            if let Some(i) = tabs[active_tab].entries.iter().position(|e| e.path == sp) {
                                                tabs[active_tab].selected.insert(i);
                                            }
                                        }
                                        window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        need_redraw = true;
                                    }
                                }
                            }
                        } else if let Some(uri) = other.strip_prefix("mount_and_open_uri:") {
                            if let Some(host) = netdisc::host_only_target(uri) {
                                // A whole computer: show its shared folders (listed in the background)
                                icons.cancel_pending_folder_thumbs();
                                tabs[active_tab].navigate_with_mapped(Location::NetworkHost(host), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                need_redraw = true;
                            } else if let Some(t) = netmap::parse_target(uri) {
                                let mut creds: Option<netmap::Credentials> = None;
                                let mounted_res = loop {
                                    match netmap::mount_target(&t, creds.as_ref()) {
                                        Ok(mp) => break Ok(mp),
                                        Err(netmap::MapError::NeedsCredentials(msg)) => {
                                            let shown_err = if creds.is_some() { msg.as_str() } else { "" };
                                            let Some(new_creds) = dialogs_ui::show_credentials_dialog(
                                                &conn,
                                                screen_num,
                                                win,
                                                &mut text,
                                                &pal,
                                                scale,
                                                &t.display(),
                                                shown_err,
                                                &mut repaint_host,
                                            ) else {
                                                break Err(String::new());
                                            };
                                            creds = Some(new_creds);
                                        }
                                        Err(netmap::MapError::Failed(e)) => break Err(e),
                                    }
                                };
                                match mounted_res {
                                    Ok(mp) => {
                                        let (l, n) = refresh_drives(&mut cfg);
                                        local_drives = l;
                                        net_drives = n;
                                        if mp.is_dir() {
                                            icons.cancel_pending_folder_thumbs();
                                            tabs[active_tab].navigate_with_mapped(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                            apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                        }
                                    }
                                    Err(e) if !e.is_empty() => {
                                        status_notice = Some((format!("Could not connect {uri}: {e}"), Instant::now()));
                                    }
                                    Err(_) => {}
                                }
                                need_redraw = true;
                            } else {
                                // Direct GVFS mount fallback for arbitrary remote URIs (e.g. sftp://...)
                                match fs_ops::mount_network_share(uri, None) {
                                    Ok(mp) => {
                                        let (l, n) = refresh_drives(&mut cfg);
                                        local_drives = l;
                                        net_drives = n;
                                        if mp.is_dir() {
                                            icons.cancel_pending_folder_thumbs();
                                            tabs[active_tab].navigate_with_mapped(
                                                Location::Dir(mp),
                                                cfg.show_hidden,
                                                cfg.default_view,
                                                cfg.folders_first,
                                                true,
                                                &cfg.mapped,
                                            );
                                            apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                            window_geom::set_window_title(
                                                &conn,
                                                win,
                                                &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives),
                                            );
                                        } else {
                                            tabs[active_tab].reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                                            status_notice = Some((format!("Mounted {uri}"), Instant::now()));
                                        }
                                    }
                                    Err(err) => {
                                        status_notice = Some((err, Instant::now()));
                                    }
                                }
                                need_redraw = true;
                            }
                        } else if let Some(pi_s) = other.strip_prefix("goto_pin:") {
                            if let Ok(pi) = pi_s.parse::<usize>() {
                                if let Some(p) = cfg.pins.get(pi).cloned() {
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(Location::Dir(p), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            }
                        } else if let Some(pi_s) = other.strip_prefix("unpin_idx:") {
                            if let Ok(pi) = pi_s.parse::<usize>() {
                                if pi < cfg.pins.len() {
                                    cfg.pins.remove(pi);
                                    cfg.save_pins();
                                    need_redraw = true;
                                }
                            }
                        } else if let Some(pi_s) = other.strip_prefix("move_pin_up:") {
                            if let Ok(pi) = pi_s.parse::<usize>() {
                                if pi > 0 && pi < cfg.pins.len() {
                                    cfg.pins.swap(pi - 1, pi);
                                    cfg.save_pins();
                                    need_redraw = true;
                                }
                            }
                        } else if let Some(pi_s) = other.strip_prefix("move_pin_down:") {
                            if let Ok(pi) = pi_s.parse::<usize>() {
                                if pi + 1 < cfg.pins.len() {
                                    cfg.pins.swap(pi, pi + 1);
                                    cfg.save_pins();
                                    need_redraw = true;
                                }
                            }
                        } else if let Some(p_s) = other.strip_prefix("nav_new_tab:") {
                            tabs.push(ExplorerTab::new(
                                Location::Dir(PathBuf::from(p_s)),
                                cfg.show_hidden,
                                cfg.default_view,
                                SortBy::Name,
                                false,
                                cfg.folders_first,
                            ));
                            need_redraw = true;
                        } else if let Some(p_s) = other.strip_prefix("nav_new_win:") {
                            spawn_new_window(p_s);
                        } else if let Some(p_s) = other.strip_prefix("nav_term:") {
                            open_terminal_in(Path::new(p_s));
                        } else if let Some(p_s) = other.strip_prefix("nav_copy_path:") {
                            clipboard.set_text(&conn, win, format!("\"{p_s}\""));
                            status_notice = Some((i18n::tr("Copy as path").into(), Instant::now()));
                            need_redraw = true;
                        } else if let Some(p_s) = other.strip_prefix("nav_paste:") {
                            let dest = PathBuf::from(p_s);
                            if dest.is_dir() && !fs_ops::fenced_out(&dest) {
                                if let Some((srcs, is_cut)) = read_paste_files(&clip_files, clip_is_cut, &clipboard, &conn, win) {
                                    let kind = if is_cut { JobKind::Move } else { JobKind::Copy };
                                    if start_copy_move_with_ui(
                                        &conn,
                                        screen_num,
                                        win,
                                        &mut text,
                                        &pal,
                                        scale,
                                        kind,
                                        srcs,
                                        dest,
                                        &mut active_jobs,
                                        &mut repaint_host,
                                    ) {
                                        need_redraw = true;
                                    }
                                }
                            }
                        } else if let Some(p_s) = other.strip_prefix("nav_props:") {
                            let ps = vec![PathBuf::from(p_s)];
                            let _ = dialogs_ui::show_properties_dialog(
                                &conn,
                                screen_num,
                                win,
                                &mut text,
                                &mut icons,
                                &pal,
                                scale,
                                PropertiesTarget::Paths(&ps),
                                &local_drives,
                                &net_drives,
                                &mut repaint_host,
                            );
                            need_redraw = true;
                        } else if let Some(kind) = other.strip_prefix("nav_open_special:") {
                            let loc = match kind {
                                "qa" => Location::QuickAccess,
                                "pc" => Location::ThisPc,
                                "recent" => Location::Recent,
                                "net" => Location::Network,
                                "trash" => Location::Trash,
                                _ => Location::ThisPc,
                            };
                            icons.cancel_pending_folder_thumbs();
                            tabs[active_tab].navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                            apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                            window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        } else if let Some(kind) = other.strip_prefix("nav_tab_special:") {
                            let loc = match kind {
                                "qa" => Location::QuickAccess,
                                "pc" => Location::ThisPc,
                                "recent" => Location::Recent,
                                "net" => Location::Network,
                                "trash" => Location::Trash,
                                _ => Location::ThisPc,
                            };
                            let mut nt = ExplorerTab::new(
                                loc,
                                cfg.show_hidden,
                                cfg.default_view,
                                SortBy::Name,
                                false,
                                cfg.folders_first,
                            );
                            if nt.loc == Location::Network {
                                nt.reload_with_mapped(cfg.show_hidden, cfg.folders_first, &cfg.mapped);
                            }
                            tabs.push(nt);
                            need_redraw = true;
                        } else if let Some(kind) = other.strip_prefix("nav_win_special:") {
                            let arg = match kind {
                                "trash" => "trash:",
                                "qa" => "Fast Access",
                                "recent" => "--recent",
                                "net" => "--network",
                                _ => "My PC",
                            };
                            spawn_new_window(arg);
                        } else if other == "goto_thispc" {
                            icons.cancel_pending_folder_thumbs();
                            let target_tab = if dual_pane && active_pane == 1 {
                                secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                            } else {
                                &mut tabs[active_tab]
                            };
                            target_tab.navigate_with_mapped(Location::ThisPc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                            window_geom::set_window_title(&conn, win, &target_tab.loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        } else if let Some(di_s) = other.strip_prefix("goto_drv:") {
                            if let Ok(di) = di_s.parse::<usize>() {
                                if let Some(drv) = local_drives.iter().chain(net_drives.iter()).nth(di).cloned() {
                                    if let Some(mp) = drv.mount_point {
                                        icons.cancel_pending_folder_thumbs();
                                        let target_tab = if dual_pane && active_pane == 1 {
                                            secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                                        } else {
                                            &mut tabs[active_tab]
                                        };
                                        target_tab.navigate_with_mapped(Location::Dir(mp), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                        apply_saved_folder_pref(target_tab, cfg.folders_first);
                                        window_geom::set_window_title(&conn, win, &target_tab.loc.title_with_drives(&local_drives, &net_drives));
                                        need_redraw = true;
                                    }
                                }
                            }
                        } else if let Some(dp) = other.strip_prefix("goto_dir:") {
                            icons.cancel_pending_folder_thumbs();
                            let target_tab = if dual_pane && active_pane == 1 {
                                secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                            } else {
                                &mut tabs[active_tab]
                            };
                            target_tab.navigate_with_mapped(Location::Dir(PathBuf::from(dp)), cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                            apply_saved_folder_pref(target_tab, cfg.folders_first);
                            window_geom::set_window_title(&conn, win, &target_tab.loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        } else if let Some((arc, inner)) = other.strip_prefix("goto_arc:").and_then(|r| r.split_once('\0')) {
                            icons.cancel_pending_folder_thumbs();
                            let target_tab = if dual_pane && active_pane == 1 {
                                secondary_tab.as_mut().unwrap_or(&mut tabs[active_tab])
                            } else {
                                &mut tabs[active_tab]
                            };
                            let loc = Location::Archive { archive_path: PathBuf::from(arc), inner_dir: inner.to_string() };
                            target_tab.navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                            window_geom::set_window_title(&conn, win, &target_tab.loc.title_with_drives(&local_drives, &net_drives));
                            need_redraw = true;
                        } else if let Some(hi_s) = other.strip_prefix("hist:") {
                            if let Ok(hi) = hi_s.parse::<usize>() {
                                let len = tabs[active_tab].back.len();
                                if hi < len {
                                    let loc = tabs[active_tab].back[len - 1 - hi].clone();
                                    icons.cancel_pending_folder_thumbs();
                                    tabs[active_tab].navigate_with_mapped(loc, cfg.show_hidden, cfg.default_view, cfg.folders_first, true, &cfg.mapped);
                                    apply_saved_folder_pref(&mut tabs[active_tab], cfg.folders_first);
                                    window_geom::set_window_title(&conn, win, &tabs[active_tab].loc.title_with_drives(&local_drives, &net_drives));
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Never leave stale right-click context targets alive after action dispatch finishes!
        pending_ctx_paths = None;
        pending_drive_ctx = None;

        // Advance middle-click autoscroll smoothly; only repaint when scroll actually changes.
        if let Some(ref mut auto) = autoscroll {
            if !visible || quick_look.is_some() {
                autoscroll = None;
                cursors.set(&conn, win, CursorKind::Arrow);
                need_redraw = true;
            } else {
                let target = if auto.pane == 1 {
                    if dual_pane {
                        secondary_tab.as_mut().map(|t| (t, layout.pane2_max_scroll))
                    } else {
                        None
                    }
                } else {
                    Some((&mut tabs[active_tab], layout.max_scroll))
                };
                match target {
                    Some((target_tab, max_scroll)) if max_scroll > 0 => {
                        let row_h_lpx = target_tab.view.cell_logical_size().1.max(1) as f64;
                        if auto.tick(Instant::now(), scale, row_h_lpx, &mut target_tab.scroll, max_scroll) {
                            need_redraw = true;
                        }
                    }
                    _ => {
                        autoscroll = None;
                        cursors.set(&conn, win, CursorKind::Arrow);
                        need_redraw = true;
                    }
                }
            }
        }

        // Sync Details / Preview Pane & active NTFS banner right before redraw
        if visible && need_redraw {
            need_redraw = false;
            if details_pane_state.visible {
                let inspected_tab = if dual_pane && active_pane == 1 {
                    secondary_tab.as_ref().unwrap_or(&tabs[active_tab])
                } else {
                    &tabs[active_tab]
                };
                let sel_entries = inspected_tab.selected_entries();
                let title = inspected_tab.loc.title_with_drives(&local_drives, &net_drives);
                details_pane_state.sync_selection(
                    &sel_entries,
                    &title,
                    inspected_tab.loc.as_dir().map(|p| p.as_path()),
                    scale,
                );
            }
            let active_ntfs_banner: Option<panels_ui::NtfsBannerInfo> = tabs[active_tab]
                .loc
                .as_dir()
                .and_then(|d| fs_ops::is_ntfs_mount(d))
                .filter(|mp| !ntfs_dismissed.contains(mp))
                .and_then(|mp| ntfs_cache.get(&mp).and_then(|v| v.clone()));
            surf.ensure_size(&conn, cur_w, cur_h);
            let _ = surf.sync_before_draw(&conn);
            let st = RenderState {
                tabs: &tabs,
                active_tab,
                pins: &cfg.pins,
                local_drives: &local_drives,
                net_drives: &net_drives,
                collapsed_groups: &cfg.collapsed_groups,
                nav_visible: cfg.nav_visible,
                nav_width_log: cfg.nav_width,
                nav_scroll,
                col_widths_log: cfg.col_widths,
                native_frame: cfg.native_frame,
                maximized: win_maximized,
                active_window,
                frames: &frames,
                hover_id: hover_id.as_deref(),
                open_menu_tab: open_menu_tab.as_deref(),
                selected_drive_key: selected_drive_key.as_deref(),
                cut_paths: &cut_paths,
                show_ext: cfg.show_ext,
                folder_previews: cfg.folder_previews,
                qa_expanded,
                pc_expanded,
                addr_editing,
                addr_edit: &addr_edit,
                search_focused,
                search_edit: &search_edit,
                search_loading,
                quick_filter_open: tabs[active_tab].quick_filter_open,
                quick_filter: &tabs[active_tab].quick_filter,
                type_ahead_badge: (!type_ahead_buf.is_empty()).then_some(type_ahead_buf.as_str()),
                inline_rename: inline_rename.as_ref(),
                dragging_zoom,
                dragging_nav_scroll,
                dragging_content_scroll,
                rubber_band,
                status_notice: status_notice.as_ref().map(|x| x.0.as_str()),
                show_col_tags: cfg.show_col_tags,
                show_col_rating: cfg.show_col_rating,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
                details_pane: Some(&details_pane_state),
                secondary_tab: secondary_tab.as_ref(),
                active_pane,
                ntfs_banner: active_ntfs_banner.as_ref(),
                quick_look: quick_look.as_ref(),
                autoscroll_anchor: autoscroll.as_ref().map(|a| (a.anchor_x, a.anchor_y)),
            };
            layout = render::render_window(&mut surf, &mut text, &mut icons, &pal, scale, &st, window_radius);
            thanksos_common_rs::scrollbar::VScrollbar::clamp_to_optional(&mut nav_scroll, layout.nav_sb.as_ref());
            nav_scroll = nav_scroll.clamp(0, layout.nav_max_scroll);
            thanksos_common_rs::scrollbar::VScrollbar::clamp_to_optional(
                &mut tabs[active_tab].scroll,
                layout.content_sb.as_ref(),
            );
            if let Some(ref mut tab2) = secondary_tab {
                thanksos_common_rs::scrollbar::VScrollbar::clamp_to_optional(
                    &mut tab2.scroll,
                    layout.pane2_sb.as_ref(),
                );
            }
            if !mapped {
                let _ = surf.present_async(&conn, win, gc, depth);
                let _ = conn.map_window(win);
                let _ = surf.present_and_swap(&conn, win, gc, depth);
                mapped = true;
            } else {
                let _ = surf.present_and_swap(&conn, win, gc, depth);
            }
            let _ = conn.flush();
            continue;
        }

        // Round-trips above (motion handling, menus) may have buffered X11 events in user space,
        // and a budget-capped drain may have left some: never sleep on the socket with work queued.
        if let Ok(Some(ev)) = conn.poll_for_event() {
            carry_ev = Some(ev);
            continue;
        }

        if STOP.load(Ordering::SeqCst) {
            break;
        }

        // Efficient poll() on X11 + IPC (listener + active client_fds) + config/dir inotify fds (0% idle CPU!)
        let mut pfds = vec![
            libc::pollfd {
                fd: conn.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: server.as_ref().map(|s| s.listener_fd()).unwrap_or(-1),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: watcher.as_ref().map(|w| w.as_raw_fd()).unwrap_or(-1),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: dir_watcher.as_ref().map(|w| w.as_raw_fd()).unwrap_or(-1),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: netdisc::wake_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: stage_wake_rx.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        if let Some(ref srv) = server {
            for cfd in srv.client_fds() {
                pfds.push(libc::pollfd {
                    fd: cfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
        }
        let dir_debounce_pending = dir_watcher
            .as_ref()
            .is_some_and(DirWatcher::has_pending_debounce);
        let archive_loading = tabs.iter().chain(secondary_tab.as_ref()).any(|t| t.archive_loading)
            || quick_look.as_ref().is_some_and(quicklook::QuickLookState::is_loading);
        let timeout_ms = idle_poll_timeout_ms(IdleWork {
            autoscroll: autoscroll.is_some(),
            loading: icons.has_pending_folder_thumbs()
                || search_loading
                || archive_loading
                || archive_stage.is_some(),
            jobs: dir_debounce_pending
                || search_debounce.is_some()
                || !active_jobs.is_empty()
                || !archive_jobs.is_empty()
                || !pending_extract_open.is_empty()
                || status_notice.is_some()
                || type_ahead_ts.is_some()
                || pending_slow_rename.is_some()
                || xdnd_source.has_pending_drop(),
            reconnect_pending: !reconnect_reaped && reconnect_done.is_some(),
            drive_refresh_in: (visible && tabs[active_tab].loc == Location::ThisPc)
                .then(|| DRIVE_REFRESH_EVERY.saturating_sub(last_drive_refresh.elapsed())),
        });
        unsafe {
            libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout_ms);
        }
    }

    // Query outer geometry while still mapped, then immediately unmap & flush BEFORE disk I/O
    // so the window vanishes instantaneously on close without waiting on session JSON writes.
    let saved_outer_geom = if visible {
        window_geom::query_outer_geometry(&conn, root, win)
    } else {
        None
    };
    if mapped {
        let _ = conn.unmap_window(win);
        let _ = conn.flush();
    }

    // Save open session tabs on clean shutdown
    if !fs_ops::is_automated_session() {
        if let Some(cfg_dir) = config_path().parent() {
            let specs: Vec<String> = tabs
                .iter()
                .filter_map(|t| tab_session_spec(&t.loc))
                .collect();
            if !specs.is_empty() {
                fs_ops::save_session_tabs(cfg_dir, &specs, active_tab);
            }
        }
    }

    // Save exact outer geometry on clean shutdown
    if let (Some(ref store), Some((ox, oy, ow, oh))) = (&geom_store, saved_outer_geom) {
        let _ = store.save("main", SavedGeom::new(ox, oy, ow, oh, win_maximized, scale));
    }

    cancel_archive_drag_stage(&mut archive_stage);
    drag_ghost.hide(&conn);
    xdnd_source.cancel(&conn, win);
    cursors.release(&conn);
    surf.release(&conn);
    let _ = conn.free_gc(gc);
    let _ = conn.destroy_window(win);
    let _ = conn.flush();
}

struct ArchiveDragStage {
    job: Arc<FileJobHandle>,
    rx: mpsc::Receiver<Result<Extracted, String>>,
    last_rx: i32,
    last_ry: i32,
    last_mtime: u32,
}

fn cancel_archive_drag_stage(stage: &mut Option<ArchiveDragStage>) {
    if let Some(st) = stage.take() {
        st.job.cancelled.store(true, Ordering::SeqCst);
    }
}

fn spawn_archive_drag_stage(
    archive: PathBuf,
    members: Vec<String>,
    wake_tx: &UnixStream,
    rx_pos: i32,
    ry_pos: i32,
    mtime: u32,
) -> ArchiveDragStage {
    let job = Arc::new(FileJobHandle::new(
        JobKind::Extract,
        std::slice::from_ref(&archive),
        &archive,
    ));
    let job_worker = Arc::clone(&job);
    let (tx, rx) = mpsc::channel();
    let mut wake = wake_tx.try_clone().ok();
    std::thread::Builder::new()
        .name("thanksos-arc-drag".into())
        .spawn(move || {
            let res = archive_fs::extract_for_clipboard(&archive, &members, &job_worker);
            let _ = tx.send(res);
            if let Some(ref mut w) = wake {
                let _ = w.write_all(&[1u8]);
            }
        })
        .ok();
    ArchiveDragStage {
        job,
        rx,
        last_rx: rx_pos,
        last_ry: ry_pos,
        last_mtime: mtime,
    }
}

/// Collect Explorer's client window, its WM reparenting frame ancestor chain up to `root`,
/// and any mapped drag ghost popup so `XdndSource` hit-testing never self-occludes near the
/// window border or titlebar.
fn explorer_ignore_windows(
    conn: &RustConnection,
    root: Window,
    win: Window,
    ghost_win: Option<Window>,
) -> Vec<Window> {
    let mut ignore = vec![win];
    let mut cur = win;
    for _ in 0..8 {
        let Ok(Ok(tree)) = conn.query_tree(cur).map(|c| c.reply()) else {
            break;
        };
        if tree.parent == root || tree.parent == 0 {
            break;
        }
        cur = tree.parent;
        if !ignore.contains(&cur) {
            ignore.push(cur);
        }
    }
    if let Some(gw) = ghost_win {
        if gw != 0 && !ignore.contains(&gw) {
            ignore.push(gw);
        }
    }
    ignore
}

/// Map held Ctrl/Shift modifiers during an external Explorer drag to an XDND v5 action override:
/// Ctrl+Shift -> Link, Shift -> Move, Ctrl -> Copy, neither -> None (default Copy).
fn explorer_xdnd_action(
    src: &XdndSource,
    ctrl: bool,
    shift: bool,
) -> Option<x11rb::protocol::xproto::Atom> {
    if ctrl && shift {
        Some(src.xdnd_action_link)
    } else if shift {
        Some(src.xdnd_action_move)
    } else if ctrl {
        Some(src.xdnd_action_copy)
    } else {
        None
    }
}

/// Apply completed incoming XDND file paths (from either single-shot `SelectionNotify` or
/// multi-chunk ICCCM `INCR` `PropertyNotify`) into the hovered folder, archive, or active pane.
#[allow(clippy::too_many_arguments)]
fn apply_explorer_xdnd_drop(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    gc: u32,
    depth: u8,
    surf: &ShmSurface,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    dropped: Vec<PathBuf>,
    over_pos: Option<(i32, i32)>,
    layout: &LayoutOutput,
    tabs: &[ExplorerTab],
    active_tab: usize,
    secondary_tab: Option<&ExplorerTab>,
    dual_pane: bool,
    active_pane: usize,
    active_jobs: &mut Vec<Arc<FileJobHandle>>,
    archive_jobs: &mut Vec<ArchiveJob>,
    status_notice: &mut Option<(String, Instant)>,
) {
    let target_tab = if dual_pane && active_pane == 1 {
        secondary_tab.unwrap_or(&tabs[active_tab])
    } else {
        &tabs[active_tab]
    };
    let (over_hit, in_content, in_pane2) = match over_pos {
        Some((mx, my)) => (
            layout.hits.iter().rev().find(|r| r.contains(mx, my)).map(|r| r.id.clone()),
            rect_contains(layout.content_rect, mx, my),
            layout.pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my)),
        ),
        None => (None, false, false),
    };
    let row_dir = over_hit.as_deref().and_then(|id| {
        let (t, i) = match id.strip_prefix("pane2:row:") {
            Some(i) => (secondary_tab?, i),
            None => (&tabs[active_tab], id.strip_prefix("row:")?),
        };
        let e = t.entries.get(i.parse::<usize>().ok()?)?;
        (e.is_dir && e.archive_member.is_none() && !dropped.contains(&e.path)).then(|| e.path.clone())
    });
    let arc_target = archive_drop_target(
        over_hit.as_deref(),
        in_content,
        in_pane2,
        tabs,
        active_tab,
        secondary_tab,
    )
    .filter(|(a, _)| !dropped.contains(a))
    .or_else(|| {
        let (a, inner) = target_tab.loc.as_archive()?;
        (row_dir.is_none()).then(|| (a.clone(), inner.to_string()))
    });
    if let Some((archive, inner_dir)) = arc_target {
        if let Some(why) = archive_write::write_refusal(&archive) {
            *status_notice = Some((why, Instant::now()));
        } else {
            let mut repaint_host = || {
                repaint_front_buffer(surf, conn, win, gc, depth);
            };
            match start_archive_add(
                archive, inner_dir, dropped, false, conn, screen_num, win, text, pal, scale, active_jobs,
                &mut repaint_host,
            ) {
                Ok(job) => archive_jobs.extend(job),
                Err(why) => *status_notice = Some((why, Instant::now())),
            }
        }
        return;
    }
    let target_dir = if let Some(row) = row_dir {
        Some(row)
    } else if dual_pane && active_pane == 1 {
        secondary_tab
            .and_then(|t| t.loc.as_dir().cloned())
            .or_else(|| tabs[active_tab].loc.as_dir().cloned())
    } else {
        tabs[active_tab].loc.as_dir().cloned()
    };
    if let Some(dest) = target_dir {
        let mut repaint_host = || {
            repaint_front_buffer(surf, conn, win, gc, depth);
        };
        if start_copy_move_with_ui(
            conn,
            screen_num,
            win,
            text,
            pal,
            scale,
            JobKind::Copy,
            dropped,
            dest,
            active_jobs,
            &mut repaint_host,
        ) {
            *status_notice = Some(("Dropped items copied".into(), Instant::now()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn begin_active_file_drag(
    conn: &RustConnection,
    root: Window,
    win: Window,
    cursors: &mut CursorManager,
    scale: f32,
    drag: &mut PendingFileDrag,
    screen_num: usize,
    depth: u8,
    text: &mut TextEngine,
    icons: &mut ExplorerIcons,
    pal: &ExplorerPalette,
    drag_ghost: &mut FileDragGhost,
    xdnd_source: &mut XdndSource,
    rx: i32,
    ry: i32,
    mtime: u32,
) {
    drag.active = true;
    let ghost_win = drag_ghost.show(conn, screen_num, depth, text, icons, pal, drag, rx, ry, scale);
    let ignore = explorer_ignore_windows(conn, root, win, ghost_win);
    xdnd_source.begin(conn, win, &drag.paths, ignore, mtime);
    if let Some(gw) = ghost_win {
        xdnd_source.add_ignore_window(gw);
    }
    cursors.set(conn, win, CursorKind::Grabbing);
}

#[allow(clippy::too_many_arguments)]
fn clear_non_xdnd_drag_flags(
    dragging_splitter: &mut bool,
    dragging_col: &mut Option<(usize, i32, i32)>,
    dragging_zoom: &mut bool,
    dragging_nav_scroll: &mut bool,
    dragging_content_scroll: &mut bool,
    nav_sb_grab: &mut Option<i32>,
    content_sb_grab: &mut Option<i32>,
    pane2_sb_grab: &mut Option<i32>,
    ql_sb_grab: &mut Option<i32>,
    rubber_origin: &mut Option<(i32, i32)>,
    rubber_band: &mut Option<(i32, i32, i32, i32)>,
    rubber_base_sel: &mut Option<HashSet<usize>>,
) -> bool {
    let mut changed = false;
    if *dragging_splitter {
        *dragging_splitter = false;
        changed = true;
    }
    if dragging_col.take().is_some() {
        changed = true;
    }
    if *dragging_zoom {
        *dragging_zoom = false;
        changed = true;
    }
    if *dragging_nav_scroll {
        *dragging_nav_scroll = false;
        changed = true;
    }
    if *dragging_content_scroll {
        *dragging_content_scroll = false;
        changed = true;
    }
    let g0 = nav_sb_grab.take().is_some();
    let g1 = content_sb_grab.take().is_some();
    let g2 = pane2_sb_grab.take().is_some();
    let g3 = ql_sb_grab.take().is_some();
    if g0 || g1 || g2 || g3 {
        changed = true;
    }
    let r0 = rubber_origin.take().is_some();
    let r1 = rubber_band.take().is_some();
    let r2 = rubber_base_sel.take().is_some();
    if r0 || r1 || r2 {
        changed = true;
    }
    changed
}

#[allow(clippy::too_many_arguments)]
fn cancel_active_drags(
    conn: &RustConnection,
    win: Window,
    cursors: &mut CursorManager,
    caption: &mut titlebar::CaptionState,
    file_drag: &mut Option<PendingFileDrag>,
    archive_stage: &mut Option<ArchiveDragStage>,
    drag_ghost: &mut FileDragGhost,
    xdnd_source: &mut XdndSource,
    dragging_splitter: &mut bool,
    dragging_col: &mut Option<(usize, i32, i32)>,
    dragging_zoom: &mut bool,
    dragging_nav_scroll: &mut bool,
    dragging_content_scroll: &mut bool,
    nav_sb_grab: &mut Option<i32>,
    content_sb_grab: &mut Option<i32>,
    pane2_sb_grab: &mut Option<i32>,
    ql_sb_grab: &mut Option<i32>,
    rubber_origin: &mut Option<(i32, i32)>,
    rubber_band: &mut Option<(i32, i32, i32, i32)>,
    rubber_base_sel: &mut Option<HashSet<usize>>,
) -> bool {
    caption.release();
    let had_file = file_drag.take().is_some();
    let had_stage = archive_stage.is_some();
    cancel_archive_drag_stage(archive_stage);
    let had_ghost = drag_ghost.window().is_some();
    if had_file || had_ghost {
        drag_ghost.hide(conn);
        xdnd_source.cancel(conn, win);
    }
    let had_other = clear_non_xdnd_drag_flags(
        dragging_splitter,
        dragging_col,
        dragging_zoom,
        dragging_nav_scroll,
        dragging_content_scroll,
        nav_sb_grab,
        content_sb_grab,
        pane2_sb_grab,
        ql_sb_grab,
        rubber_origin,
        rubber_band,
        rubber_base_sel,
    );
    if had_file || had_stage || had_ghost || had_other {
        cursors.set(conn, win, CursorKind::Arrow);
        true
    } else {
        false
    }
}

struct FileDragCtx<'a> {
    screen_num: usize,
    root: Window,
    depth: u8,
    cur_w: u32,
    cur_h: u32,
    text: &'a mut TextEngine,
    icons: &'a mut ExplorerIcons,
    pal: &'a ExplorerPalette,
    file_drag: &'a mut Option<PendingFileDrag>,
    archive_stage: &'a mut Option<ArchiveDragStage>,
    stage_wake_tx: &'a UnixStream,
    drag_ghost: &'a mut FileDragGhost,
    xdnd_source: &'a mut XdndSource,
}

#[allow(clippy::too_many_arguments)]
fn resolve_internal_drop_dest(
    mx: i32,
    my: i32,
    hit_id: Option<&str>,
    layout: &LayoutOutput,
    tabs: &[ExplorerTab],
    active_tab: usize,
    secondary_tab: Option<&ExplorerTab>,
    dual_pane: bool,
    active_pane: usize,
    cfg: &ExplorerConfig,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
) -> Option<PathBuf> {
    if let Some(hid) = hit_id {
        if let Some(ri_s) = hid.strip_prefix("row:") {
            return ri_s
                .parse::<usize>()
                .ok()
                .and_then(|idx| tabs[active_tab].entries.get(idx))
                .filter(|e| e.is_dir && e.archive_member.is_none())
                .map(|e| e.path.clone());
        } else if let Some(ri_s) = hid.strip_prefix("pane2:row:") {
            return ri_s
                .parse::<usize>()
                .ok()
                .and_then(|idx| secondary_tab.and_then(|t| t.entries.get(idx)))
                .filter(|e| e.is_dir && e.archive_member.is_none())
                .map(|e| e.path.clone());
        } else if hid == "pane2:header" {
            return secondary_tab.and_then(|t| t.loc.as_dir().cloned());
        } else if let Some(pi_s) = hid.strip_prefix("navpin:") {
            return pi_s
                .parse::<usize>()
                .ok()
                .and_then(|pi| cfg.pins.get(pi))
                .filter(|p| p.is_dir())
                .cloned();
        } else if let Some(pi_s) = hid.strip_prefix("qatile:") {
            return pi_s
                .parse::<usize>()
                .ok()
                .and_then(|pi| cfg.pins.get(pi))
                .filter(|p| p.is_dir())
                .cloned();
        } else if let Some(di_s) = hid.strip_prefix("navdrv:") {
            return di_s
                .parse::<usize>()
                .ok()
                .and_then(|di| local_drives.iter().chain(net_drives.iter()).nth(di))
                .filter(|d| !d.locked)
                .and_then(|d| d.mount_point.clone());
        } else if let Some(ci_s) = hid.strip_prefix("crumb:") {
            return ci_s.parse::<usize>().ok().and_then(|ci| {
                let addr_t = pane_for_address(dual_pane, active_pane, &tabs[active_tab], secondary_tab);
                let crumbs = render::build_breadcrumbs(&addr_t.loc, local_drives, net_drives);
                crumbs.get(ci).and_then(|(_, loc)| loc.as_dir().cloned())
            });
        } else if let Some(ti_s) = hid.strip_prefix("ftab:") {
            return ti_s
                .parse::<usize>()
                .ok()
                .and_then(|ti| tabs.get(ti))
                .and_then(|t| t.loc.as_dir().cloned());
        }
    }
    if layout.pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my)) {
        return secondary_tab.and_then(|t| t.loc.as_dir().cloned());
    }
    if dual_pane && rect_contains(layout.content_rect, mx, my) {
        return tabs[active_tab].loc.as_dir().cloned();
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn execute_internal_drop(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    scale: f32,
    mx: i32,
    my: i32,
    ctrl: bool,
    shift: bool,
    from_stage: bool,
    paths: &[PathBuf],
    layout: &LayoutOutput,
    tabs: &[ExplorerTab],
    active_tab: usize,
    secondary_tab: Option<&ExplorerTab>,
    dual_pane: bool,
    active_pane: usize,
    cfg: &mut ExplorerConfig,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
    active_jobs: &mut Vec<Arc<FileJobHandle>>,
    status_notice: &mut Option<(String, Instant)>,
    repaint_host: &mut dyn FnMut(),
) {
    if paths.is_empty() {
        return;
    }
    let hit_id = layout
        .hits
        .iter()
        .rev()
        .find(|r| r.contains(mx, my))
        .map(|r| r.id.as_str());

    if hit_id == Some("navitem:qa") {
        let mut pinned = 0usize;
        for p in paths {
            if p.is_dir() && !cfg.pins.contains(p) {
                cfg.pins.push(p.clone());
                pinned += 1;
            }
        }
        if pinned > 0 {
            cfg.save_pins();
            *status_notice = Some((
                if pinned == 1 {
                    "Pinned folder to Fast Access".into()
                } else {
                    format!("Pinned {pinned} folders to Fast Access")
                },
                Instant::now(),
            ));
        }
        return;
    }

    if hit_id == Some("navitem:trash") {
        let valid: Vec<PathBuf> = paths
            .iter()
            .filter(|p| !fs_ops::fenced_out(p))
            .cloned()
            .collect();
        if !valid.is_empty() {
            let (imm_ps, trash_ps): (Vec<PathBuf>, Vec<PathBuf>) = valid
                .into_iter()
                .partition(|p| fs_ops::should_immediate_delete(p, &cfg.trash_limits));
            let total_n = imm_ps.len() + trash_ps.len();
            let proceed = if cfg.confirm_trash || !imm_ps.is_empty() {
                let is_en = i18n::current_locale() == "en";
                let perm_only = !imm_ps.is_empty() && trash_ps.is_empty();
                let first_name = trash_ps
                    .first()
                    .or_else(|| imm_ps.first())
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("item");
                let body = if !is_en {
                    if total_n == 1 {
                        format!("'{first_name}'")
                    } else {
                        i18n::format_items_count(i18n::current_locale(), total_n)
                    }
                } else if perm_only {
                    if imm_ps.iter().all(|p| fs_ops::is_network_path_strict(p)) {
                        format!(
                            "Permanently delete {} item(s) from the network share?\nNetwork items bypass the Recycle Bin.",
                            imm_ps.len()
                        )
                    } else if imm_ps.iter().any(|p| !fs_ops::trash_supported(p)) {
                        format!(
                            "{} item(s) can't be moved to the Recycle Bin on this drive.\nDo you want to permanently delete them?",
                            imm_ps.len()
                        )
                    } else {
                        format!(
                            "Permanently delete {} item(s) (Recycle Bin immediate-delete policy)?",
                            imm_ps.len()
                        )
                    }
                } else if total_n == 1 {
                    format!("Move '{first_name}' to the Recycle Bin?")
                } else {
                    format!("Move these {total_n} items to the Recycle Bin?")
                };
                dialogs::show_confirm_dialog(
                    conn,
                    screen_num,
                    win,
                    text,
                    scale,
                    pal.light,
                    &ConfirmOpts {
                        title: i18n::tr("Delete File"),
                        heading: if perm_only {
                            i18n::tr("Permanently delete?")
                        } else {
                            i18n::tr("Move to Recycle Bin?")
                        },
                        body: &body,
                        confirm_label: i18n::tr("Yes"),
                        cancel_label: i18n::tr("No"),
                        danger: perm_only,
                    },
                    repaint_host,
                )
            } else {
                true
            };
            if proceed {
                if !trash_ps.is_empty() {
                    let count = trash_ps.len();
                    let dest = fs_ops::trash_root();
                    let j = fs_ops::start_file_job(JobKind::Trash, trash_ps.clone(), dest.clone());
                    wait_and_show_copy_dialog_if_active(
                        conn,
                        screen_num,
                        win,
                        text,
                        pal,
                        scale,
                        JobKind::Trash,
                        &j,
                        &trash_ps,
                        &dest,
                        repaint_host,
                    );
                    active_jobs.push(j);
                    *status_notice = Some((
                        if count == 1 {
                            "Moved 1 item to Recycle Bin".into()
                        } else {
                            format!("Moved {count} items to Recycle Bin")
                        },
                        Instant::now(),
                    ));
                }
                if !imm_ps.is_empty() {
                    let j = fs_ops::start_file_job(JobKind::Delete, imm_ps.clone(), PathBuf::new());
                    wait_and_show_copy_dialog_if_active(
                        conn,
                        screen_num,
                        win,
                        text,
                        pal,
                        scale,
                        JobKind::Delete,
                        &j,
                        &imm_ps,
                        Path::new(""),
                        repaint_host,
                    );
                    active_jobs.push(j);
                }
            }
        }
        return;
    }

    let dest = resolve_internal_drop_dest(
        mx,
        my,
        hit_id,
        layout,
        tabs,
        active_tab,
        secondary_tab,
        dual_pane,
        active_pane,
        cfg,
        local_drives,
        net_drives,
    );

    let Some(dest_dir) = dest else {
        return;
    };
    if !dest_dir.is_dir() || fs_ops::fenced_out(&dest_dir) {
        return;
    }

    let kind = if from_stage {
        JobKind::Move
    } else {
        drag_drop_job_kind(paths, &dest_dir, ctrl, shift)
    };
    let valid: Vec<PathBuf> = paths
        .iter()
        .filter(|src| {
            if fs_ops::fenced_out(src) {
                return false;
            }
            if dest_dir == **src || dest_dir.starts_with(src) {
                return false;
            }
            if kind == JobKind::Move && src.parent() == Some(dest_dir.as_path()) {
                return false;
            }
            true
        })
        .cloned()
        .collect();

    if valid.is_empty() {
        return;
    }
    let count = valid.len();
    let dest_name = dest_dir
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| dest_dir.display().to_string());
    // Staged copies out of an archive are moved (nothing is left in the temporary folder), but
    // for the user the archive keeps its items: it is a copy.
    let verb = if kind == JobKind::Copy || from_stage { "Copied" } else { "Moved" };
    if start_copy_move_with_ui(
        conn,
        screen_num,
        win,
        text,
        pal,
        scale,
        kind,
        valid,
        dest_dir,
        active_jobs,
        repaint_host,
    ) {
        *status_notice = Some((
            if count == 1 {
                format!("{verb} 1 item to {dest_name}")
            } else {
                format!("{verb} {count} items to {dest_name}")
            },
            Instant::now(),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_motion(
    conn: &RustConnection,
    win: Window,
    cursors: &mut CursorManager,
    layout: &LayoutOutput,
    mx: i32,
    my: i32,
    rx: i32,
    ry: i32,
    mstate: u16,
    mtime: u32,
    scale: f32,
    cfg: &mut ExplorerConfig,
    hover_id: &mut Option<String>,
    dragging_splitter: &mut bool,
    dragging_col: &mut Option<(usize, i32, i32)>,
    dragging_zoom: &mut bool,
    dragging_nav_scroll: &mut bool,
    dragging_content_scroll: &mut bool,
    nav_sb_grab: &mut Option<i32>,
    content_sb_grab: &mut Option<i32>,
    pane2_sb_grab: &mut Option<i32>,
    ql_sb_grab: &mut Option<i32>,
    quick_look: &mut Option<quicklook::QuickLookState>,
    autoscroll: &mut Option<MiddleAutoscroll>,
    nav_scroll: &mut i32,
    rubber_origin: &mut Option<(i32, i32)>,
    rubber_band: &mut Option<(i32, i32, i32, i32)>,
    rubber_base_sel: &mut Option<HashSet<usize>>,
    drag_ctx: &mut FileDragCtx<'_>,
    tab: &mut ExplorerTab,
    secondary_tab: &mut Option<ExplorerTab>,
    local_drives: &[DriveInfo],
    net_drives: &[DriveInfo],
    dual_pane: bool,
    active_pane: usize,
    addr_editing: bool,
    need_redraw: &mut bool,
    win_maximized: bool,
) {
    let btn1_down = (mstate & 256) != 0;

    if let Some(ref mut auto) = *autoscroll {
        let btn2_down = (mstate & u16::from(x11rb::protocol::xproto::KeyButMask::BUTTON2)) != 0;
        auto.update_pointer(mx, my, scale);
        if auto.button_held && !btn2_down && auto.on_middle_release(Instant::now()) {
            *autoscroll = None;
            cursors.set(conn, win, CursorKind::Arrow);
            *need_redraw = true;
            return;
        }
        cursors.set(conn, win, CursorKind::ResizeNS);
        return;
    }

    if let Some((ci, start_mx, start_w)) = *dragging_col {
        if !btn1_down {
            *dragging_col = None;
            cursors.set(conn, win, CursorKind::Arrow);
            return;
        }
        let delta_log = ((mx - start_mx) as f32 / scale).round() as i32;
        let next_w = (start_w + delta_log).clamp(60, 800);
        if ci < 4 && cfg.col_widths[ci] != next_w {
            cfg.col_widths[ci] = next_w;
            *need_redraw = true;
        }
        cursors.set(conn, win, CursorKind::ResizeEW);
        return;
    }

    if *dragging_splitter {
        if !btn1_down {
            *dragging_splitter = false;
            return;
        }
        let new_log = ((mx as f32) / scale).round() as i32;
        let clamped = new_log.clamp(120, 420);
        if clamped != cfg.nav_width {
            cfg.nav_width = clamped;
            *need_redraw = true;
        }
        cursors.set(conn, win, CursorKind::ResizeEW);
        return;
    }

    if *dragging_zoom {
        if !btn1_down {
            *dragging_zoom = false;
            *need_redraw = true;
            return;
        }
        if tab.loc != Location::ThisPc {
            let (sx, _, sw, _) = layout.slider_rect;
            let next_view = fs_ops::zoom_step_from_x(mx, sx, sw);
            if next_view != tab.view {
                tab.view = next_view;
                *need_redraw = true;
            }
        }
        return;
    }

    if let Some(grab) = *nav_sb_grab {
        if !btn1_down {
            *nav_sb_grab = None;
            *dragging_nav_scroll = false;
            *need_redraw = true;
            return;
        }
        if let Some(sb) = layout.nav_sb {
            let next = sb.drag_scroll(my, grab);
            if next != *nav_scroll {
                *nav_scroll = next;
                *need_redraw = true;
            }
        }
        return;
    }

    if let Some(grab) = *content_sb_grab {
        if !btn1_down {
            *content_sb_grab = None;
            *dragging_content_scroll = false;
            *need_redraw = true;
            return;
        }
        if let Some(sb) = layout.content_sb {
            let next = sb.drag_scroll(my, grab);
            if next != tab.scroll {
                tab.scroll = next;
                *need_redraw = true;
            }
        }
        return;
    }

    if let Some(grab) = *pane2_sb_grab {
        if !btn1_down {
            *pane2_sb_grab = None;
            *dragging_content_scroll = false;
            *need_redraw = true;
            return;
        }
        if let (Some(sb), Some(ref mut tab2)) = (layout.pane2_sb, secondary_tab.as_mut()) {
            let next = sb.drag_scroll(my, grab);
            if next != tab2.scroll {
                tab2.scroll = next;
                *need_redraw = true;
            }
        }
        return;
    }

    if let Some(grab) = *ql_sb_grab {
        if !btn1_down {
            *ql_sb_grab = None;
            *need_redraw = true;
            return;
        }
        if let (Some(sb), Some(ref mut ql)) = (layout.quicklook_sb, quick_look.as_mut()) {
            let next = (sb.drag_scroll(my, grab).max(0) as usize).min(layout.quicklook_max_scroll);
            if next != ql.scroll {
                ql.scroll = next;
                *need_redraw = true;
            }
        }
        return;
    }

    if drag_ctx.file_drag.is_some() && !btn1_down {
        *drag_ctx.file_drag = None;
        cancel_archive_drag_stage(drag_ctx.archive_stage);
        drag_ctx.drag_ghost.hide(conn);
        drag_ctx.xdnd_source.cancel(conn, win);
        cursors.set(conn, win, CursorKind::Arrow);
        *need_redraw = true;
        return;
    }
    if let Some(ref mut drag) = *drag_ctx.file_drag {
        if drag.staging {
            if let Some(ref mut st) = *drag_ctx.archive_stage {
                st.last_rx = rx;
                st.last_ry = ry;
                st.last_mtime = mtime;
            }
            cursors.set(conn, win, CursorKind::Wait);
            return;
        }
        let thresh = render::sp(6, scale).max(6);
        if !drag.active
            && ((mx - drag.start_mx).abs() >= thresh || (my - drag.start_my).abs() >= thresh)
        {
            if let Some((archive, _, members)) = drag.archive_src.as_ref().filter(|_| !drag.staged) {
                // Extract archive members asynchronously off the pointer-grab thread so Explorer
                // and the global X11 pointer never freeze during extraction.
                drag.staging = true;
                *drag_ctx.archive_stage = Some(spawn_archive_drag_stage(
                    archive.clone(),
                    members.clone(),
                    drag_ctx.stage_wake_tx,
                    rx,
                    ry,
                    mtime,
                ));
                cursors.set(conn, win, CursorKind::Wait);
                let _ = conn.flush();
                return;
            }
            begin_active_file_drag(
                conn,
                drag_ctx.root,
                win,
                cursors,
                scale,
                drag,
                drag_ctx.screen_num,
                drag_ctx.depth,
                drag_ctx.text,
                drag_ctx.icons,
                drag_ctx.pal,
                drag_ctx.drag_ghost,
                drag_ctx.xdnd_source,
                rx,
                ry,
                mtime,
            );
        }
        if drag.active {
            drag_ctx.drag_ghost.move_to(conn, drag_ctx.screen_num, rx, ry);
            let inside_win = mx >= 0
                && my >= 0
                && mx < drag_ctx.cur_w as i32
                && my < drag_ctx.cur_h as i32;
            let on_self = inside_win
                && drag_ghost::topmost_is_self(
                    conn,
                    drag_ctx.root,
                    win,
                    drag_ctx.drag_ghost.window(),
                    rx,
                    ry,
                );
            if !on_self {
                let ctrl_held = (mstate & 4) != 0;
                let shift_held = (mstate & 1) != 0;
                if let Some(gw) = drag_ctx.drag_ghost.window() {
                    drag_ctx.xdnd_source.add_ignore_window(gw);
                }
                let act = explorer_xdnd_action(drag_ctx.xdnd_source, ctrl_held, shift_held);
                drag_ctx
                    .xdnd_source
                    .update_motion_with_action(conn, drag_ctx.root, win, rx, ry, mtime, act);
                let ext_hint = if ctrl_held {
                    DragActionHint::Copy
                } else if shift_held {
                    DragActionHint::Move
                } else {
                    DragActionHint::None
                };
                drag_ctx.drag_ghost.update_hint(
                    conn,
                    drag_ctx.screen_num,
                    drag_ctx.depth,
                    drag_ctx.text,
                    drag_ctx.icons,
                    drag_ctx.pal,
                    drag,
                    ext_hint,
                    rx,
                    ry,
                    scale,
                );
                if hover_id.take().is_some() {
                    *need_redraw = true;
                }
            } else {
                if drag_ctx.xdnd_source.current_target().is_some() {
                    // Pointer returned to Explorer -> send XdndLeave without cancelling drag
                    drag_ctx.xdnd_source.update_motion(
                        conn,
                        drag_ctx.root,
                        win,
                        -32000,
                        -32000,
                        mtime,
                    );
                }
                let ctrl_held = (mstate & 4) != 0;
                let shift_held = (mstate & 1) != 0;
                let raw_hit = layout
                    .hits
                    .iter()
                    .rev()
                    .find(|r| r.contains(mx, my))
                    .map(|r| r.id.as_str());
                let nh = raw_hit.and_then(|rid| {
                    let ok = rid == "navitem:trash"
                        || (rid == "navitem:qa" && drag.paths.iter().any(|p| p.is_dir()))
                        || rid == "pane2:header"
                        || rid.starts_with("navpin:")
                        || rid.starts_with("navdrv:")
                        || rid.starts_with("qatile:")
                        || rid.starts_with("crumb:")
                        || rid.starts_with("ftab:")
                        || rid
                            .strip_prefix("row:")
                            .and_then(|s| s.parse::<usize>().ok())
                            .and_then(|idx| tab.entries.get(idx))
                            .is_some_and(|e| {
                                (e.is_dir || is_droppable_archive(e))
                                    && !drag.paths.contains(&e.path)
                            })
                        || rid
                            .strip_prefix("pane2:row:")
                            .and_then(|s| s.parse::<usize>().ok())
                            .and_then(|idx| secondary_tab.as_ref().and_then(|t| t.entries.get(idx)))
                            .is_some_and(|e| {
                                (e.is_dir || is_droppable_archive(e))
                                    && !drag.paths.contains(&e.path)
                            });
                    if ok { Some(rid.to_string()) } else { None }
                });
                let hint = if raw_hit == Some("navitem:trash") {
                    DragActionHint::Trash
                } else if raw_hit == Some("navitem:qa") && drag.paths.iter().any(|p| p.is_dir()) {
                    DragActionHint::Pin
                } else {
                    let dest_hint: Option<PathBuf> = if let Some(ri_s) = raw_hit.and_then(|s| s.strip_prefix("row:")) {
                        ri_s.parse::<usize>()
                            .ok()
                            .and_then(|idx| tab.entries.get(idx))
                            .filter(|e| e.is_dir && !drag.paths.contains(&e.path))
                            .map(|e| e.path.clone())
                    } else if let Some(ri_s) = raw_hit.and_then(|s| s.strip_prefix("pane2:row:")) {
                        ri_s.parse::<usize>()
                            .ok()
                            .and_then(|idx| secondary_tab.as_ref().and_then(|t| t.entries.get(idx)))
                            .filter(|e| e.is_dir && !drag.paths.contains(&e.path))
                            .map(|e| e.path.clone())
                    } else if raw_hit == Some("pane2:header")
                        || layout.pane2_content_rect.is_some_and(|r| rect_contains(r, mx, my))
                    {
                        secondary_tab.as_ref().and_then(|t| t.loc.as_dir().cloned())
                    } else if let Some(pi_s) = raw_hit.and_then(|s| s.strip_prefix("navpin:").or_else(|| s.strip_prefix("qatile:"))) {
                        pi_s.parse::<usize>().ok().and_then(|pi| cfg.pins.get(pi)).cloned()
                    } else if let Some(di_s) = raw_hit.and_then(|s| s.strip_prefix("navdrv:")) {
                        di_s.parse::<usize>()
                            .ok()
                            .and_then(|di| local_drives.iter().chain(net_drives.iter()).nth(di))
                            .filter(|d| !d.locked)
                            .and_then(|d| d.mount_point.clone())
                    } else if let Some(ci_s) = raw_hit.and_then(|s| s.strip_prefix("crumb:")) {
                        ci_s.parse::<usize>().ok().and_then(|ci| {
                            let addr_t = pane_for_address(dual_pane, active_pane, tab, secondary_tab.as_ref());
                            let crumbs = render::build_breadcrumbs(&addr_t.loc, local_drives, net_drives);
                            crumbs.get(ci).and_then(|(_, loc)| loc.as_dir().cloned())
                        })
                    } else {
                        None
                    };
                    if let Some(ref dest_dir) = dest_hint {
                        if drag.staged || drag_drop_job_kind(&drag.paths, dest_dir, ctrl_held, shift_held) == JobKind::Copy {
                            DragActionHint::Copy
                        } else {
                            DragActionHint::Move
                        }
                    } else if ctrl_held {
                        DragActionHint::Copy
                    } else if shift_held {
                        DragActionHint::Move
                    } else {
                        DragActionHint::None
                    }
                };
                drag_ctx.drag_ghost.update_hint(
                    conn,
                    drag_ctx.screen_num,
                    drag_ctx.depth,
                    drag_ctx.text,
                    drag_ctx.icons,
                    drag_ctx.pal,
                    drag,
                    hint,
                    rx,
                    ry,
                    scale,
                );
                if nh != *hover_id {
                    *hover_id = nh;
                    *need_redraw = true;
                }
            }
            cursors.set(conn, win, CursorKind::Grabbing);
            return;
        }
    }

    if let Some(origin) = *rubber_origin {
        if btn1_down {
            if let Some(rect) = compute_marquee_rect(origin, (mx, my), 4, rubber_band.is_some()) {
                *rubber_band = Some(rect);
                if let Some(ref base) = *rubber_base_sel {
                    select_items_in_marquee_additive(rect, &layout.item_rects, base, &mut tab.selected);
                } else {
                    select_items_in_marquee(rect, &layout.item_rects, &mut tab.selected);
                }
                *need_redraw = true;
                return;
            }
        } else {
            *rubber_origin = None;
            *rubber_band = None;
            *rubber_base_sel = None;
            *need_redraw = true;
        }
    }

    // Frameless mode: the window's own resize border (edges and corners) comes before any hover.
    let held = mstate & (256 | 512 | 1024) != 0;
    let edge = frame_edge_dir(cfg.native_frame, win_maximized, mx, my, drag_ctx.cur_w, drag_ctx.cur_h, scale);
    if let Some(dir) = edge.filter(|_| !held) {
        cursors.set(conn, win, resize_cursor_for_dir(dir));
        if hover_id.take().is_some() {
            *need_redraw = true;
        }
        return;
    }

    let nh = layout
        .hits
        .iter()
        .rev()
        .find(|r| r.contains(mx, my))
        .map(|r| r.id.clone());
    let on_col_div = nh.as_deref().is_some_and(|s| s.starts_with("col_div:"));

    // Update desktop-themed HiDPI Xcursor based on hover target
    let (sx, sy, sw, sh) = layout.splitter_rect;
    let on_splitter = sw > 0 && mx >= sx - 3 && mx <= sx + sw + 3 && my >= sy && my < sy + sh;
    let (qx, qy, qw, qh) = layout.search_rect;
    let on_search = mx >= qx && mx < qx + qw && my >= qy && my < qy + qh;
    let on_rename = layout.rename_rect.is_some_and(|r| rect_contains(r, mx, my));
    let on_addr_edit = addr_editing && nh.as_deref() == Some("addr:edit");
    if on_splitter || on_col_div {
        cursors.set(conn, win, CursorKind::ResizeEW);
    } else if on_search || on_rename || on_addr_edit {
        cursors.set(conn, win, CursorKind::Text);
    } else {
        cursors.set(conn, win, CursorKind::Arrow);
    }

    if nh != *hover_id {
        *hover_id = nh;
        *need_redraw = true;
    }
}

fn build_qat_customize_menu(cfg: &ExplorerConfig) -> Vec<MenuItem> {
    vec![
        MenuItem::action("qat_toggle:props", i18n::t(MsgKey::Properties))
            .with_mark(if cfg.qat_props { MenuMark::Check } else { MenuMark::None }),
        MenuItem::action("qat_toggle:new_folder", i18n::tr("New folder"))
            .with_mark(if cfg.qat_new_folder { MenuMark::Check } else { MenuMark::None }),
        MenuItem::Separator,
        MenuItem::action("qat_toggle:ribbon", "Show Ribbon")
            .with_mark(if cfg.show_ribbon { MenuMark::Check } else { MenuMark::None }),
    ]
}

fn apply_qat_toggle(cfg: &mut ExplorerConfig, kind: &str, persist: bool) -> bool {
    match kind {
        "props" => {
            cfg.qat_props = !cfg.qat_props;
            if persist {
                cfg.save_key("qat_props", json!(cfg.qat_props));
            }
            true
        }
        "new_folder" => {
            cfg.qat_new_folder = !cfg.qat_new_folder;
            if persist {
                cfg.save_key("qat_new_folder", json!(cfg.qat_new_folder));
            }
            true
        }
        "ribbon" => {
            cfg.show_ribbon = !cfg.show_ribbon;
            if persist {
                cfg.save_key("show_ribbon", json!(cfg.show_ribbon));
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
