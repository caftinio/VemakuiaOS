//! Pure taskbar button drag-to-reorder math and session/pinned order helpers.
//!
//! Keeps all geometry calculations, threshold checks, pull-off cancel logic,
//! pinned-order extraction, and session-order reconciliation pure and
//! deterministically unit-testable without X11.

use std::collections::{HashMap, HashSet};

/// Canonical button ID matching `TaskButton::id` (`.desktop` stripped, lowercased).
pub fn canonical_pin_id(pin: &str) -> String {
    pin.strip_suffix(".desktop")
        .unwrap_or(pin)
        .to_lowercase()
}

/// Active or pending left-button drag state for a taskbar app button.
#[derive(Debug, Clone)]
pub struct TaskDragState {
    /// Canonical `TaskButton::id` being pressed or dragged.
    pub id: String,
    /// Original slot index when `ButtonPress` occurred.
    pub origin_idx: usize,
    /// Snapshot of the session button ID order before the drag started (for cancel rollback).
    pub origin_order: Vec<String>,
    /// Current slot index in `TaskbarDaemon::buttons` (updates live as slots swap).
    pub current_idx: usize,
    /// Root pointer coordinates at `ButtonPress`.
    pub start_root: (i32, i32),
    /// Latest root pointer coordinates.
    pub cur_root: (i32, i32),
    /// Bar-local `(dx, dy)` from the button's top-left corner to the initial press point.
    pub grab_offset: (i32, i32),
    /// Clamped bar-local `(x, y)` where the dragged button is painted on top of neighbors.
    pub visual_pos: (i32, i32),
    /// `false` while waiting to exceed drag threshold (plain click candidate); `true` once dragging.
    pub active: bool,
    /// `true` while the pointer is pulled far off the taskbar perpendicularly (cancel preview).
    pub pulled_off: bool,
}

/// Returns `true` once pointer movement from `start_root` to `cur_root` meets or exceeds
/// `threshold_px` along the taskbar's drag axis.
pub fn drag_threshold_exceeded(
    start_root: (i32, i32),
    cur_root: (i32, i32),
    threshold_px: i32,
    vertical: bool,
    multi_row: bool,
) -> bool {
    let dx = (cur_root.0 - start_root.0).abs();
    let dy = (cur_root.1 - start_root.1).abs();
    let thresh = threshold_px.max(1);
    if multi_row {
        dx.max(dy) >= thresh
    } else if vertical {
        dy >= thresh
    } else {
        dx >= thresh
    }
}

/// Returns `true` when the pointer has been pulled perpendicularly further than `cancel_dist_px`
/// outside the taskbar bounds (vertically for horizontal bars, horizontally for vertical bars).
pub fn is_pulled_off_bar(
    bar_local: (i32, i32),
    bar_size: (i32, i32),
    vertical: bool,
    cancel_dist_px: i32,
) -> bool {
    let dist = cancel_dist_px.max(1);
    if vertical {
        bar_local.0 < -dist || bar_local.0 > bar_size.0 + dist
    } else {
        bar_local.1 < -dist || bar_local.1 > bar_size.1 + dist
    }
}

/// Computes `(target_slot_index, clamped_visual_top_left)` for the dragged button given the
/// current bar-local pointer position and the fixed layout slot rectangles.
///
/// The dragged button's visual position tracks `(bar_local - grab_offset)` clamped strictly to
/// the task strip bounds `[min_slot..=max_slot]`, and the target slot is the slot whose center
/// is closest to the dragged button's center (swapping cleanly as midpoints are crossed).
pub fn compute_drag_slot_and_pos(
    task_rects: &[[i32; 4]],
    bar_local: (i32, i32),
    grab_offset: (i32, i32),
    vertical: bool,
    multi_row: bool,
) -> Option<(usize, (i32, i32))> {
    if task_rects.is_empty() {
        return None;
    }
    if task_rects.len() == 1 {
        return Some((0, (task_rects[0][0], task_rects[0][1])));
    }

    let min_x = task_rects.iter().map(|r| r[0]).min().unwrap_or(0);
    let max_x = task_rects.iter().map(|r| r[0]).max().unwrap_or(0);
    let min_y = task_rects.iter().map(|r| r[1]).min().unwrap_or(0);
    let max_y = task_rects.iter().map(|r| r[1]).max().unwrap_or(0);

    let (vx, vy) = if multi_row {
        (
            (bar_local.0 - grab_offset.0).clamp(min_x, max_x),
            (bar_local.1 - grab_offset.1).clamp(min_y, max_y),
        )
    } else if vertical {
        (
            task_rects[0][0],
            (bar_local.1 - grab_offset.1).clamp(min_y, max_y),
        )
    } else {
        (
            (bar_local.0 - grab_offset.0).clamp(min_x, max_x),
            task_rects[0][1],
        )
    };

    let bw = task_rects[0][2];
    let bh = task_rects[0][3];
    let vcx = (vx + bw / 2) as i64;
    let vcy = (vy + bh / 2) as i64;

    let mut best_idx = 0usize;
    let mut best_dist = i64::MAX;
    for (i, r) in task_rects.iter().enumerate() {
        let rcx = (r[0] + r[2] / 2) as i64;
        let rcy = (r[1] + r[3] / 2) as i64;
        let dx = rcx - vcx;
        let dy = rcy - vcy;
        let d2 = dx * dx + dy * dy;
        if d2 < best_dist {
            best_dist = d2;
            best_idx = i;
        }
    }

    Some((best_idx, (vx, vy)))
}

/// Move element at `from` to `to` in-place. Returns `true` if the vec actually changed.
pub fn reorder_vec<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to >= items.len() || from == to {
        return false;
    }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

/// Reorder `items` in-place to match `desired_order` by ID (any items absent from `desired_order`
/// remain at the end in their existing relative order).
pub fn apply_order_by_id<T>(items: &mut Vec<T>, desired_order: &[String], id_of: impl Fn(&T) -> &str) {
    let mut pos_map: HashMap<&str, usize> = HashMap::with_capacity(desired_order.len());
    for (i, id) in desired_order.iter().enumerate() {
        pos_map.entry(id.as_str()).or_insert(i);
    }
    let mut indexed: Vec<(usize, usize, T)> = items
        .drain(..)
        .enumerate()
        .map(|(orig, item)| {
            let key = pos_map.get(id_of(&item)).copied().unwrap_or(usize::MAX);
            (key, orig, item)
        })
        .collect();
    indexed.sort_by_key(|(key, orig, _)| (*key, *orig));
    items.extend(indexed.into_iter().map(|(_, _, item)| item));
}

/// Reconcile the remembered session order with the current set of pinned and running-unpinned
/// canonical button IDs.
///
/// - When `pinned_config_changed == false` (normal `_NET_CLIENT_LIST` window updates or our own
///   drag save), existing items keep their exact session slots (pinned, unpinned, or mixed!) so
///   reordered unpinned running groups NEVER snap back on subsequent refreshes.
/// - When `pinned_config_changed == true` (external config edit changed `tasks.pinned`), the
///   pinned slots are updated to reflect the new config order while preserving unpinned items.
pub fn reconcile_button_order(
    session_order: &mut Vec<String>,
    pinned_canon: &[String],
    unpinned_canon: &[String],
    pinned_config_changed: bool,
) -> Vec<String> {
    let mut pinned_unique: Vec<String> = Vec::with_capacity(pinned_canon.len());
    let mut pinned_set: HashSet<String> = HashSet::with_capacity(pinned_canon.len());
    for id in pinned_canon {
        if pinned_set.insert(id.clone()) {
            pinned_unique.push(id.clone());
        }
    }

    let mut unpinned_unique: Vec<String> = Vec::with_capacity(unpinned_canon.len());
    let mut active_set: HashSet<String> = pinned_set.clone();
    for id in unpinned_canon {
        if active_set.insert(id.clone()) {
            unpinned_unique.push(id.clone());
        }
    }

    if session_order.is_empty() {
        let mut result = Vec::with_capacity(pinned_unique.len() + unpinned_unique.len());
        result.extend(pinned_unique);
        result.extend(unpinned_unique);
        *session_order = result.clone();
        return result;
    }

    // Keep still-active entries in their remembered session order (deduplicated).
    let mut seen: HashSet<String> = HashSet::with_capacity(active_set.len());
    let mut result: Vec<String> = Vec::with_capacity(active_set.len());
    for id in session_order.iter() {
        if active_set.contains(id) && seen.insert(id.clone()) {
            result.push(id.clone());
        }
    }

    if pinned_config_changed {
        // Re-map existing pinned slots in `result` to the new `pinned_unique` order.
        let pin_slots: Vec<usize> = result
            .iter()
            .enumerate()
            .filter_map(|(i, id)| pinned_set.contains(id).then_some(i))
            .collect();
        let mut pin_iter = pinned_unique.iter();
        for &slot in &pin_slots {
            if let Some(pid) = pin_iter.next() {
                result[slot] = pid.clone();
            }
        }
        // Insert any newly added pinned IDs right after the last pinned slot.
        for (insert_at, pid) in (pin_slots.last().map(|&i| i + 1).unwrap_or(0)..).zip(pin_iter) {
            result.insert(insert_at, pid.clone());
        }
        seen = result.iter().cloned().collect();
    } else {
        // Insert any newly added pinned IDs right after the last currently-placed pinned item.
        let mut insert_at = result
            .iter()
            .rposition(|id| pinned_set.contains(id))
            .map(|i| i + 1)
            .unwrap_or(0);
        for pid in &pinned_unique {
            if seen.insert(pid.clone()) {
                result.insert(insert_at, pid.clone());
                insert_at += 1;
            }
        }
    }

    // Append newly discovered unpinned running apps in discovery order.
    for uid in unpinned_unique {
        if seen.insert(uid.clone()) {
            result.push(uid);
        }
    }

    *session_order = result.clone();
    result
}

/// Extract the new `tasks.pinned` config list from the current display order (`ordered_ids`),
/// preserving exact raw strings (case / `.desktop` suffix) from `current_cfg_pinned`.
pub fn extract_pinned_order(ordered_ids: &[String], current_cfg_pinned: &[String]) -> Vec<String> {
    let mut raw_by_canon: HashMap<String, String> = HashMap::with_capacity(current_cfg_pinned.len());
    for raw in current_cfg_pinned {
        raw_by_canon
            .entry(canonical_pin_id(raw))
            .or_insert_with(|| raw.clone());
    }

    let mut out = Vec::with_capacity(current_cfg_pinned.len());
    let mut emitted: HashSet<String> = HashSet::with_capacity(current_cfg_pinned.len());
    for id in ordered_ids {
        let canon = canonical_pin_id(id);
        if let Some(raw) = raw_by_canon.get(&canon) {
            if emitted.insert(canon) {
                out.push(raw.clone());
            }
        }
    }
    // Defensive: never drop any configured pin that wasn't present in `ordered_ids`.
    for raw in current_cfg_pinned {
        let canon = canonical_pin_id(raw);
        if emitted.insert(canon) {
            out.push(raw.clone());
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/task_drag__tests.rs"]
mod tests;
