//! Open dropdown popup: geometry, wheel / scrollbar scrolling, inline search filter and
//! keyboard navigation. Pure logic (no X11, no drawing) so every rule is unit-tested;
//! `render.rs` draws from [`DropdownGeom`] and `lib.rs` routes input through [`DropdownUi`].

use crate::render::OpenDropdown;
use thanksos_common_rs::scrollbar::VScrollbar;

/// Rows a dropdown shows at once; longer lists scroll.
pub const MAX_ROWS: usize = 12;
/// Rows moved per wheel notch.
pub const WHEEL_ROWS: usize = 3;
/// Height of the control the popup hangs from (`OpenDropdown::y` is its bottom edge).
const ANCHOR_H: i32 = 34;

fn sc(v: i32, scale: f32) -> i32 {
    ((v as f32) * scale).round() as i32
}

/// Lists longer than [`MAX_ROWS`] get a "Search..." box pinned at the top of the popup.
pub fn searchable(dd: &OpenDropdown) -> bool {
    dd.options.len() > MAX_ROWS
}

/// Indices into `options` whose label or value contains `query` (case-insensitive). Best matches
/// come first: the exact value, then labels starting with the query, then a word of the label
/// starting with it, then the rest; each group keeps the original order.
/// An empty (or blank) query keeps every option in its original order.
pub fn filter(options: &[(String, String)], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..options.len()).collect();
    }
    let mut hits: Vec<(u8, usize)> = options
        .iter()
        .enumerate()
        .filter_map(|(i, (val, lbl))| {
            let (v, l) = (val.to_lowercase(), lbl.to_lowercase());
            let rank = if v == q {
                0
            } else if l.starts_with(&q) {
                1
            } else if l.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                2
            } else if l.contains(&q) || v.contains(&q) {
                3
            } else {
                return None;
            };
            Some((rank, i))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// Where the popup and its parts sit in window pixels for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DropdownGeom {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub row_h: i32,
    /// Top of the first list row.
    pub list_y: i32,
    /// Width of a row (the scrollbar gutter is excluded).
    pub row_w: i32,
    /// Most rows the popup can show on its side of the anchor.
    pub cap: usize,
    /// Rows drawn this frame (`0` = the "No matches" hint row is shown instead).
    pub rows: usize,
    /// Options left after the search filter.
    pub total: usize,
    /// Filtered index of the first visible row.
    pub first: usize,
    /// Search box rectangle (x, y, w, h) on long lists.
    pub search: Option<(i32, i32, i32, i32)>,
    /// Row-unit scrollbar (`max_scroll` = last valid `first`).
    pub scrollbar: Option<VScrollbar>,
    /// The popup opened above its control (not enough room below).
    pub above: bool,
}

impl DropdownGeom {
    /// Largest valid first visible row.
    pub fn max_first(&self) -> usize {
        self.total.saturating_sub(self.cap)
    }

    /// Visible row slot (0-based from the top of the list) under the pointer.
    pub fn slot_at(&self, mx: i32, my: i32) -> Option<usize> {
        if mx < self.x || mx >= self.x + self.row_w || my < self.list_y {
            return None;
        }
        let slot = ((my - self.list_y) / self.row_h.max(1)) as usize;
        (slot < self.rows).then_some(slot)
    }

    /// Filtered index of the row under the pointer for a given first visible row.
    pub fn row_at(&self, mx: i32, my: i32, scroll: usize) -> Option<usize> {
        let idx = scroll.min(self.max_first()) + self.slot_at(mx, my)?;
        (idx < self.total).then_some(idx)
    }
}

/// Lay out the popup under (or, near the window bottom, above) its control.
///
/// The side is picked from the FULL list so the popup never jumps while the user types; a
/// popup above its control keeps its bottom edge on the control and shrinks upward.
pub fn geometry(dd: &OpenDropdown, filtered: usize, scroll: usize, pw: i32, ph: i32, scale: f32) -> DropdownGeom {
    let s = |v: i32| sc(v, scale);
    let margin = s(8);
    let pad = s(2);
    let row_h = s(32).max(1);
    let search_h = if searchable(dd) { s(36) } else { 0 };
    let chrome = 2 * pad + search_h;
    let fit = |space: i32| ((space - chrome) / row_h).max(0) as usize;
    let below = fit(ph - margin - dd.y);
    let anchor_top = dd.y - s(ANCHOR_H);
    let above_fit = fit(anchor_top - margin);
    let want = dd.options.len().clamp(1, MAX_ROWS);
    let above = below < want && above_fit > below;
    let cap = if above { above_fit } else { below }.clamp(1, MAX_ROWS);
    let rows = filtered.min(cap);
    let h = chrome + (rows.max(1) as i32) * row_h;
    let y = if above {
        (anchor_top - h).max(0)
    } else {
        dd.y.min(ph - margin - h).max(0)
    };
    let w = dd.w.min((pw - 2 * margin).max(s(80)));
    let x = dd.x.min(pw - margin - w).max(0);
    let first = scroll.min(filtered.saturating_sub(cap));
    let scrolls = filtered > cap;
    let gutter = if scrolls { s(16) } else { 0 };
    let list_y = y + pad + search_h;
    let search = (search_h > 0).then(|| (x + s(6), y + pad + s(4), w - s(12), search_h - s(8)));
    let scrollbar = if scrolls {
        let track_y = list_y + s(2);
        let track_h = (rows as i32) * row_h - s(4);
        VScrollbar::from_counts(
            x + w - s(10),
            track_y,
            s(6),
            track_h,
            rows as i32,
            filtered as i32,
            first as i32,
            s(20),
            s(12),
        )
    } else {
        None
    };
    DropdownGeom {
        x,
        y,
        w,
        h,
        row_h,
        list_y,
        row_w: w - gutter,
        cap,
        rows,
        total: filtered,
        first,
        search,
        scrollbar,
        above,
    }
}

/// Next first-visible row after one wheel notch (`dir > 0` = up), clamped to `0..=max`.
pub fn wheel_scroll(cur: usize, total: usize, cap: usize, dir: i32) -> usize {
    let max = total.saturating_sub(cap);
    let cur = cur.min(max);
    if dir > 0 {
        cur.saturating_sub(WHEEL_ROWS)
    } else if dir < 0 {
        (cur + WHEEL_ROWS).min(max)
    } else {
        cur
    }
}

/// First visible row for a freshly opened dropdown: its current value a few rows from the top.
pub fn initial_scroll(dd: &OpenDropdown) -> usize {
    let idx = dd.options.iter().position(|(v, _)| *v == dd.current).unwrap_or(0);
    idx.saturating_sub(3).min(dd.options.len().saturating_sub(MAX_ROWS))
}

/// A key the open dropdown understands.
#[derive(Debug, Clone, PartialEq)]
pub enum DdKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Escape,
    Backspace,
    /// Ctrl+A, Ctrl+Backspace or Delete: empty the search box.
    Clear,
    Char(char),
    /// Pasted text.
    Text(String),
}

/// What the main loop must do after a dropdown key.
#[derive(Debug, Clone, PartialEq)]
pub enum DdAction {
    None,
    Redraw,
    Close,
    /// Apply this ORIGINAL option value (never a filtered index) and close.
    Pick(String),
}

/// Per-popup interaction state: search query, scroll, keyboard highlight, scrollbar drag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DropdownUi {
    pub query: String,
    /// First visible row, as an index into the filtered list.
    pub scroll: usize,
    /// Keyboard highlight, as an index into the filtered list.
    pub sel: Option<usize>,
    /// Scrollbar drag grab offset while the left button is held on the thumb.
    pub drag: Option<i32>,
}

impl DropdownUi {
    /// Fresh state for a dropdown that just opened: current value highlighted and in view.
    pub fn open(dd: &OpenDropdown) -> Self {
        Self {
            query: String::new(),
            scroll: initial_scroll(dd),
            sel: dd.options.iter().position(|(v, _)| *v == dd.current),
            drag: None,
        }
    }

    /// One wheel notch; true if the list moved.
    pub fn wheel(&mut self, total: usize, cap: usize, dir: i32) -> bool {
        let next = wheel_scroll(self.scroll, total, cap, dir);
        let moved = next != self.scroll;
        self.scroll = next;
        moved
    }

    /// Scroll just enough to keep the highlighted row inside the `cap` visible rows.
    pub fn ensure_visible(&mut self, total: usize, cap: usize) {
        let rows = cap.min(total).max(1);
        self.scroll = self.scroll.min(total.saturating_sub(rows));
        if let Some(sel) = self.sel {
            if sel < self.scroll {
                self.scroll = sel;
            } else if sel >= self.scroll + rows {
                self.scroll = sel + 1 - rows;
            }
        }
    }

    /// Replace the search text: matches start at the top, the first one highlighted.
    pub fn set_query(&mut self, dd: &OpenDropdown, query: String) {
        self.query = query;
        self.scroll = 0;
        self.sel = (!filter(&dd.options, &self.query).is_empty()).then_some(0);
    }

    fn move_sel(&mut self, total: usize, cap: usize, delta: isize) -> DdAction {
        if total == 0 {
            return DdAction::None;
        }
        let next = match self.sel {
            None if delta < 0 => total - 1,
            None => 0,
            Some(cur) => (cur.min(total - 1) as isize + delta).clamp(0, total as isize - 1) as usize,
        };
        self.sel = Some(next);
        self.ensure_visible(total, cap);
        DdAction::Redraw
    }

    /// Handle one key; `cap` = most rows the popup shows (from the last frame's geometry).
    pub fn key(&mut self, dd: &OpenDropdown, cap: usize, key: DdKey) -> DdAction {
        let filtered = filter(&dd.options, &self.query);
        let total = filtered.len();
        let page = cap.saturating_sub(1).max(1) as isize;
        let search = searchable(dd);
        match key {
            DdKey::Up => self.move_sel(total, cap, -1),
            DdKey::Down => self.move_sel(total, cap, 1),
            DdKey::PageUp => self.move_sel(total, cap, -page),
            DdKey::PageDown => self.move_sel(total, cap, page),
            DdKey::Home => self.move_sel(total, cap, -(total as isize)),
            DdKey::End => self.move_sel(total, cap, total as isize),
            DdKey::Enter => {
                let pick = self.sel.filter(|i| *i < total).or((!self.query.is_empty() && total > 0).then_some(0));
                match pick {
                    Some(i) => DdAction::Pick(dd.options[filtered[i]].0.clone()),
                    None if total == 0 => DdAction::None,
                    None => DdAction::Close,
                }
            }
            DdKey::Escape => {
                if self.query.is_empty() {
                    DdAction::Close
                } else {
                    *self = Self::open(dd);
                    DdAction::Redraw
                }
            }
            DdKey::Backspace if search && !self.query.is_empty() => {
                let mut q = std::mem::take(&mut self.query);
                q.pop();
                self.set_query(dd, q);
                DdAction::Redraw
            }
            DdKey::Clear if search && !self.query.is_empty() => {
                self.set_query(dd, String::new());
                DdAction::Redraw
            }
            DdKey::Char(c) if search && !c.is_control() => {
                let mut q = std::mem::take(&mut self.query);
                q.push(c);
                self.set_query(dd, q);
                DdAction::Redraw
            }
            DdKey::Text(t) if search => {
                let clean: String = t.chars().filter(|c| !c.is_control()).take(80).collect();
                if clean.is_empty() {
                    return DdAction::None;
                }
                let q = format!("{}{clean}", self.query);
                self.set_query(dd, q);
                DdAction::Redraw
            }
            _ => DdAction::None,
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/dropdown__tests.rs"]
mod tests;
