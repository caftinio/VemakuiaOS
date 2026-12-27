//! Responsive clamped table column width allocator.
//!
//! Allocates pixel widths across one primary flexible column and zero or more
//! optional trailing columns `(min_w, pref_w)`, dropping trailing columns cleanly
//! to `0` in reverse priority order whenever space is tight so columns and pills
//! never bleed across scrollbars or splitters.

/// Returns `true` when an allocated column width is visible (`w > 0`).
#[inline]
pub fn col_visible(w: i32) -> bool {
    w > 0
}

/// Allocate pixel widths for `[primary, trailing...]` into `out`.
///
/// Guarantees:
/// - `out.len()` elements are initialized (`0` if `avail_w <= 0`).
/// - When `avail_w >= 0`, the sum of allocated widths is `<= avail_w`.
/// - Trailing columns drop cleanly to `0` in reverse priority order (`trailing.len()-1`
///   down to `0`) whenever `avail_w < primary_min_w + sum(kept min_w)`.
/// - On ultra-narrow panes (`avail_w < primary_min_w`), all trailing columns are `0`
///   and the primary column is clamped to `avail_w.max(0)`.
pub fn allocate_table_cols_into(
    avail_w: i32,
    primary_min_w: i32,
    trailing: &[(i32, i32)],
    out: &mut [i32],
) {
    out.fill(0);
    if out.is_empty() || avail_w <= 0 {
        return;
    }

    let avail = i64::from(avail_w);
    let p_min = i64::from(primary_min_w.max(0));
    let n_trail = trailing.len().min(out.len() - 1);

    if avail < p_min {
        out[0] = avail_w;
        return;
    }

    let budget = avail - p_min;
    let mut min_sum: i64 = trailing[..n_trail]
        .iter()
        .map(|&(min_w, _)| i64::from(min_w.max(0)))
        .sum();
    let mut kept = n_trail;
    while kept > 0 && min_sum > budget {
        kept -= 1;
        min_sum -= i64::from(trailing[kept].0.max(0));
    }

    let mut slack = budget - min_sum;
    for i in 0..kept {
        let t_min = i64::from(trailing[i].0.max(0));
        let t_pref = i64::from(trailing[i].1.max(0)).max(t_min);
        let grow = (t_pref - t_min).min(slack);
        out[1 + i] = (t_min + grow) as i32;
        slack -= grow;
    }

    out[0] = (p_min + slack) as i32;
}

/// Allocate pixel widths for `[primary, trailing...]` as a `Vec<i32>` of length `1 + trailing.len()`.
///
/// See [`allocate_table_cols_into`] for exact clamping and drop-order guarantees.
#[must_use]
pub fn allocate_table_cols(
    avail_w: i32,
    primary_min_w: i32,
    trailing: &[(i32, i32)],
) -> Vec<i32> {
    let mut out = vec![0; 1 + trailing.len()];
    allocate_table_cols_into(avail_w, primary_min_w, trailing, &mut out);
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/table_cols__tests.rs"]
mod tests;
