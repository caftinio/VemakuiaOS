//! Text fields of the `Map Network Drive` dialog and the `Map as drive...` menu command:
//! - keyboard editing on top of [`LineEditState`] (caret, Shift selection, word jumps,
//!   Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V, Shift+Insert / Shift+Delete),
//! - cleanup of pasted clipboard text (quotes, newlines, `file://` URIs),
//! - drawing a field with horizontal scroll, selection highlight and caret, plus click hit-testing,
//! - the folder text a `Map as drive...` request pre-fills (UNC form for SMB mounts, else the real path).

use std::path::{Component, Path};

use thanksos_common_rs::context_menu::MenuItem;
use thanksos_common_rs::i18n;
use thanksos_common_rs::shm_surface::{ShmSurface, XK_DELETE, XK_END, XK_HOME, XK_LEFT, XK_RIGHT};
use thanksos_common_rs::text::{FontRole, TextEngine};

use crate::dialogs_ui::{sp, XK_BACKSPACE};
use crate::netmap::{self, MapTarget};
use crate::render::LineEditState;
use crate::theme_pal::ExplorerPalette;

const XK_INSERT: u32 = 0xff63;
const XK_KP_INSERT: u32 = 0xff9e;
const XK_KP_DELETE: u32 = 0xff9f;
const XK_KP_HOME: u32 = 0xff95;
const XK_KP_LEFT: u32 = 0xff96;
const XK_KP_RIGHT: u32 = 0xff98;
const XK_KP_END: u32 = 0xff9c;

const FIELD_PX: f32 = 12.0;

/// What kind of text a field holds; decides how pasted text is cleaned up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Folder / share path: first line, trimmed, surrounding quotes removed, `file://` decoded.
    Path,
    /// Plain one-line text (user name, domain): first non-blank line, trimmed.
    Text,
    /// Password: first line verbatim (only the line break is dropped); never copied out.
    Secret,
}

/// Result of one key press inside a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKey {
    /// Not an editing key; the dialog may use it.
    Ignored,
    /// Text changed.
    Edited,
    /// Only the caret / selection moved.
    Moved,
    /// Put this text on the clipboard.
    Copy(String),
    /// Text was removed from the field; put it on the clipboard.
    Cut(String),
    /// Read the clipboard and call [`paste_into`].
    Paste,
}

fn changed(did: bool) -> FieldKey {
    if did {
        FieldKey::Edited
    } else {
        FieldKey::Ignored
    }
}

/// Text Ctrl+C copies: the selection, or the whole field when nothing is selected.
/// Password fields never give their text away.
pub fn copy_text(ed: &LineEditState, kind: FieldKind) -> Option<String> {
    if kind == FieldKind::Secret || ed.text.is_empty() {
        return None;
    }
    let sel = ed.selected_text();
    Some(if sel.is_empty() { ed.text.clone() } else { sel.to_string() })
}

/// Remove the selection and return it (nothing happens without a selection or in a password).
pub fn cut_text(ed: &mut LineEditState, kind: FieldKind) -> Option<String> {
    if kind == FieldKind::Secret || !ed.has_selection() {
        return None;
    }
    let sel = ed.selected_text().to_string();
    ed.delete_selection();
    Some(sel)
}

fn chars_of(ed: &LineEditState) -> Vec<char> {
    ed.text.chars().collect()
}

/// Caret index of the start of the word left of `from`.
fn word_start_before(chars: &[char], from: usize) -> usize {
    let mut p = from.min(chars.len());
    while p > 0 && !chars[p - 1].is_alphanumeric() {
        p -= 1;
    }
    while p > 0 && chars[p - 1].is_alphanumeric() {
        p -= 1;
    }
    p
}

/// Caret index just past the word right of `from`.
fn word_end_after(chars: &[char], from: usize) -> usize {
    let mut p = from.min(chars.len());
    while p < chars.len() && !chars[p].is_alphanumeric() {
        p += 1;
    }
    while p < chars.len() && chars[p].is_alphanumeric() {
        p += 1;
    }
    p
}

fn word_left(ed: &mut LineEditState, extend: bool) {
    let p = word_start_before(&chars_of(ed), ed.cursor);
    ed.cursor = p;
    if !extend {
        ed.sel_anchor = p;
    }
}

fn word_right(ed: &mut LineEditState, extend: bool) {
    let p = word_end_after(&chars_of(ed), ed.cursor);
    ed.cursor = p;
    if !extend {
        ed.sel_anchor = p;
    }
}

fn delete_word_forward(ed: &mut LineEditState) -> bool {
    if ed.delete_selection() {
        return true;
    }
    let end = word_end_after(&chars_of(ed), ed.cursor);
    if end <= ed.cursor {
        return false;
    }
    let b0 = ed.char_to_byte(ed.cursor);
    let b1 = ed.char_to_byte(end);
    ed.text.replace_range(b0..b1, "");
    ed.sel_anchor = ed.cursor;
    true
}

/// Apply one key press to a field. `ks` is the group-0 keysym, `typed` the character of the
/// active keyboard layout (`None` for non-text keys).
pub fn field_key(
    ed: &mut LineEditState,
    kind: FieldKind,
    ks: u32,
    typed: Option<char>,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> FieldKey {
    let letter = if (0x41..=0x5a).contains(&ks) { ks + 0x20 } else { ks };
    if ctrl && !alt {
        if letter == u32::from(b'a') {
            ed.select_all();
            return FieldKey::Moved;
        }
        if letter == u32::from(b'c') || (!shift && (ks == XK_INSERT || ks == XK_KP_INSERT)) {
            return copy_text(ed, kind).map_or(FieldKey::Ignored, FieldKey::Copy);
        }
        if letter == u32::from(b'x') {
            return cut_text(ed, kind).map_or(FieldKey::Ignored, FieldKey::Cut);
        }
        if letter == u32::from(b'v') {
            return FieldKey::Paste;
        }
        if letter == u32::from(b'u') {
            let had = !ed.text.is_empty();
            ed.set_text_end(String::new());
            return changed(had);
        }
    }
    if shift && !ctrl && !alt {
        if ks == XK_INSERT || ks == XK_KP_INSERT {
            return FieldKey::Paste;
        }
        if (ks == XK_DELETE || ks == XK_KP_DELETE) && ed.has_selection() {
            return cut_text(ed, kind).map_or(FieldKey::Ignored, FieldKey::Cut);
        }
    }
    match ks {
        XK_BACKSPACE => return changed(if ctrl { ed.backspace_word() } else { ed.backspace() }),
        XK_DELETE | XK_KP_DELETE => {
            return changed(if ctrl { delete_word_forward(ed) } else { ed.delete_forward() })
        }
        XK_LEFT | XK_KP_LEFT => {
            if ctrl {
                word_left(ed, shift);
            } else {
                ed.move_left(shift);
            }
            return FieldKey::Moved;
        }
        XK_RIGHT | XK_KP_RIGHT => {
            if ctrl {
                word_right(ed, shift);
            } else {
                ed.move_right(shift);
            }
            return FieldKey::Moved;
        }
        XK_HOME | XK_KP_HOME => {
            ed.move_home(shift);
            return FieldKey::Moved;
        }
        XK_END | XK_KP_END => {
            ed.move_end(shift);
            return FieldKey::Moved;
        }
        _ => {}
    }
    if !ctrl && !alt {
        if let Some(ch) = typed.filter(|c| !c.is_control()) {
            return changed(ed.insert_char(ch));
        }
    }
    FieldKey::Ignored
}

fn first_line(raw: &str) -> &str {
    raw.lines().find(|l| !l.trim().is_empty()).unwrap_or("")
}

fn strip_quotes(mut s: &str) -> &str {
    loop {
        let t = s.trim();
        let inner = t
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .or_else(|| t.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')));
        match inner {
            Some(i) if t.len() >= 2 => s = i,
            _ => return t,
        }
    }
}

/// Clean clipboard text for a folder field: first non-blank line, outer whitespace and quotes
/// removed, and `file:///path` turned into `/path`. Share forms (`\\server\share`,
/// `//server/share`, `smb://server/share`) and plain paths are kept as typed.
pub fn clean_pasted_path(raw: &str) -> String {
    let s = strip_quotes(first_line(raw));
    if let Some(rest) = s.strip_prefix("file://") {
        let local = rest.strip_prefix("localhost").unwrap_or(rest);
        if local.starts_with('/') {
            return netmap::percent_decode(local);
        }
    }
    s.to_string()
}

/// Clean clipboard text for `kind`.
pub fn clean_pasted(raw: &str, kind: FieldKind) -> String {
    match kind {
        FieldKind::Path => clean_pasted_path(raw),
        FieldKind::Text => first_line(raw).trim().to_string(),
        FieldKind::Secret => raw.lines().next().unwrap_or("").to_string(),
    }
}

/// Paste clipboard text into the field, replacing the selection. Returns true when text changed.
pub fn paste_into(ed: &mut LineEditState, raw: &str, kind: FieldKind) -> bool {
    let cleaned = clean_pasted(raw, kind);
    if cleaned.is_empty() {
        return false;
    }
    ed.insert_str(&cleaned)
}

/// Right-click menu of a field: Cut / Copy / Paste / Select All.
pub fn field_menu_items(ed: &LineEditState, kind: FieldKind) -> Vec<MenuItem> {
    let can_take = kind != FieldKind::Secret && ed.has_selection();
    vec![
        MenuItem::action("cut", i18n::tr("Cut")).with_shortcut("Ctrl+X").with_enabled(can_take),
        MenuItem::action("copy", i18n::tr("Copy")).with_shortcut("Ctrl+C").with_enabled(can_take),
        MenuItem::action("paste", i18n::tr("Paste")).with_shortcut("Ctrl+V"),
        MenuItem::Separator,
        MenuItem::action("select_all", i18n::tr("Select All"))
            .with_shortcut("Ctrl+A")
            .with_enabled(!ed.text.is_empty()),
    ]
}

/// Run a field menu command picked from [`field_menu_items`].
pub fn field_menu_action(ed: &mut LineEditState, kind: FieldKind, id: &str) -> FieldKey {
    match id {
        "cut" => cut_text(ed, kind).map_or(FieldKey::Ignored, FieldKey::Cut),
        "copy" if kind != FieldKind::Secret && ed.has_selection() => {
            FieldKey::Copy(ed.selected_text().to_string())
        }
        "paste" => FieldKey::Paste,
        "select_all" => {
            ed.select_all();
            FieldKey::Moved
        }
        _ => FieldKey::Ignored,
    }
}

// ---------------------------------------------------------------------------
// Drawing & hit-testing
// ---------------------------------------------------------------------------

fn shown_text(ed: &LineEditState, masked: bool) -> String {
    if masked {
        "\u{2022}".repeat(ed.char_len())
    } else {
        ed.text.clone()
    }
}

fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b)
}

struct FieldView {
    tx: i32,
    inner_w: i32,
    scroll_x: i32,
}

fn field_view(
    text: &mut TextEngine,
    r: (i32, i32, i32, i32),
    shown: &str,
    cursor: usize,
    right_inset: i32,
    scale: f32,
) -> FieldView {
    let pad_x = sp(8, scale);
    let inner_w = (r.2 - pad_x * 2 - right_inset).max(sp(16, scale));
    let cur_px = text.measure_width(&shown[..byte_at(shown, cursor)], FIELD_PX, scale, FontRole::UiRegular);
    let room = inner_w - sp(4, scale);
    FieldView {
        tx: r.0 + pad_x,
        inner_w,
        scroll_x: (cur_px - room).max(0),
    }
}

/// Caret index under window x `mx` for a field drawn by [`draw_edit_field`].
pub fn field_hit_index(
    text: &mut TextEngine,
    r: (i32, i32, i32, i32),
    ed: &LineEditState,
    masked: bool,
    right_inset: i32,
    scale: f32,
    mx: i32,
) -> usize {
    let shown = shown_text(ed, masked);
    let v = field_view(text, r, &shown, ed.cursor, right_inset, scale);
    let local = mx - v.tx + v.scroll_x;
    let mut acc = 0;
    for (ci, ch) in shown.chars().enumerate() {
        let mut buf = [0u8; 4];
        let cw = text.measure_width(ch.encode_utf8(&mut buf), FIELD_PX, scale, FontRole::UiRegular);
        if local < acc + cw / 2 {
            return ci;
        }
        acc += cw;
    }
    shown.chars().count()
}

/// Draw a dialog text field with caret, selection highlight and horizontal scrolling.
#[allow(clippy::too_many_arguments)]
pub fn draw_edit_field(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    r: (i32, i32, i32, i32),
    ed: &LineEditState,
    placeholder: &str,
    focused: bool,
    masked: bool,
    right_inset: i32,
    scale: f32,
) {
    let (x, y, w, h) = r;
    let t1 = sp(1, scale).max(1);
    surf.fill_rect(x, y, w, h, pal.field);
    surf.stroke_rect(x, y, w, h, t1, if focused { pal.field_focus } else { pal.border });

    let shown = shown_text(ed, masked);
    let v = field_view(text, r, &shown, ed.cursor, right_inset, scale);
    let clip_right = v.tx + v.inner_w;
    let baseline = text.optical_baseline_y(y, h, FIELD_PX, scale, FontRole::UiRegular);

    if shown.is_empty() {
        let ph = text.elide_right(placeholder, v.inner_w, FIELD_PX, scale, FontRole::UiRegular);
        surf.draw_text(text, v.tx, baseline, clip_right, &ph, FIELD_PX, scale, FontRole::UiRegular, pal.disabled);
        if focused {
            surf.fill_rect(v.tx, y + sp(5, scale), t1, h - sp(10, scale), pal.text);
        }
        return;
    }

    let (sel_a, sel_b) = if focused { ed.sel_range() } else { (0, 0) };
    if sel_a < sel_b {
        let x0 = v.tx + text.measure_width(&shown[..byte_at(&shown, sel_a)], FIELD_PX, scale, FontRole::UiRegular)
            - v.scroll_x;
        let x1 = v.tx + text.measure_width(&shown[..byte_at(&shown, sel_b)], FIELD_PX, scale, FontRole::UiRegular)
            - v.scroll_x;
        let (cx0, cx1) = (x0.max(v.tx), x1.min(clip_right));
        if cx1 > cx0 {
            surf.fill_rect(cx0, y + sp(4, scale), cx1 - cx0, (h - sp(8, scale)).max(2), pal.accent);
        }
    }

    let mut cur_x = v.tx - v.scroll_x;
    for (ci, ch) in shown.chars().enumerate() {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let cw = text.measure_width(s, FIELD_PX, scale, FontRole::UiRegular);
        if cur_x + cw > v.tx && cur_x < clip_right {
            let col = if ci >= sel_a && ci < sel_b { pal.on_accent } else { pal.text };
            surf.draw_text(text, cur_x, baseline, clip_right, s, FIELD_PX, scale, FontRole::UiRegular, col);
        }
        cur_x += cw;
        if cur_x >= clip_right {
            break;
        }
    }

    if focused {
        let cur_px = text.measure_width(&shown[..byte_at(&shown, ed.cursor)], FIELD_PX, scale, FontRole::UiRegular);
        let caret_x = (v.tx + cur_px - v.scroll_x).clamp(v.tx, clip_right - t1);
        let caret_col = if sel_a < sel_b && ed.cursor > sel_a && ed.cursor <= sel_b {
            pal.on_accent
        } else {
            pal.text
        };
        surf.fill_rect(caret_x, y + sp(5, scale), t1, h - sp(10, scale), caret_col);
    }
}

// ---------------------------------------------------------------------------
// `Map as drive...` pre-fill
// ---------------------------------------------------------------------------

fn smb_from_gvfs(dir: &Path, gvfs_root: &Path) -> Option<MapTarget> {
    let rel = dir.strip_prefix(gvfs_root).ok()?;
    let mut comps = rel.components();
    let Some(Component::Normal(first)) = comps.next() else {
        return None;
    };
    let spec = first.to_str()?.strip_prefix("smb-share:")?;
    let (mut server, mut share) = (String::new(), String::new());
    for kv in spec.split(',') {
        if let Some((k, v)) = kv.split_once('=') {
            match k.trim().to_ascii_lowercase().as_str() {
                "server" => server = netmap::percent_decode(v.trim()),
                "share" => share = netmap::percent_decode(v.trim()),
                _ => {}
            }
        }
    }
    if server.is_empty() || share.is_empty() {
        return None;
    }
    let rest = comps
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    Some(MapTarget::Smb { server, share, rest })
}

/// Undo the octal escapes (`\040` = space) used in `/proc/self/mounts` fields.
fn unescape_mount_field(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            let v = b[i + 1..i + 4].iter().fold(0u32, |acc, c| acc * 8 + u32::from(c - b'0'));
            if let Ok(v) = u8::try_from(v) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn smb_from_mounts(dir: &Path, mounts: &str) -> Option<MapTarget> {
    let mut best: Option<(usize, MapTarget)> = None;
    for line in mounts.lines() {
        let mut f = line.split_whitespace();
        let (Some(src), Some(mp), Some(fstype)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        if !matches!(fstype, "cifs" | "smb3" | "smbfs") {
            continue;
        }
        let mp = unescape_mount_field(mp);
        let Ok(rel) = dir.strip_prefix(&mp) else {
            continue;
        };
        let src = unescape_mount_field(src).replace('\\', "/");
        let Some(src_rest) = src.strip_prefix("//") else {
            continue;
        };
        let mut parts = src_rest.split('/').filter(|s| !s.is_empty()).map(str::to_string);
        let (Some(server), Some(share)) = (parts.next(), parts.next()) else {
            continue;
        };
        let mut rest: Vec<String> = parts.collect();
        rest.extend(rel.components().filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        }));
        let depth = mp.len();
        if best.as_ref().is_none_or(|(d, _)| depth > *d) {
            best = Some((depth, MapTarget::Smb { server, share, rest }));
        }
    }
    best.map(|(_, t)| t)
}

/// Folder text for `Map as drive...` with explicit mount tables (testable core).
pub fn map_prefill_with(path: &Path, gvfs_root: &Path, mounts: &str) -> String {
    let raw = path.to_string_lossy();
    if raw.contains("://") {
        return netmap::parse_target(&raw).map_or_else(|| raw.into_owned(), |t| t.display());
    }
    if let Some(t) = smb_from_gvfs(path, gvfs_root).or_else(|| smb_from_mounts(path, mounts)) {
        return t.display();
    }
    raw.into_owned()
}

/// Folder text for `Map as drive...`: `\\server\share\sub` for anything on an SMB share
/// (share item, desktop SMB mount or kernel SMB mount), otherwise the real folder path.
pub fn map_prefill_for(path: &Path) -> String {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    map_prefill_with(path, &netmap::gvfs_dir(), &mounts)
}

#[cfg(test)]
#[path = "../tests/unit/src/map_input__tests.rs"]
mod tests;
