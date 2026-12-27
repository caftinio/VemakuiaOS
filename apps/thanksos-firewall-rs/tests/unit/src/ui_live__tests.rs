// Tests moved from src/ui_live.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn snapped_edges_share_boundaries_at_every_scale() {
    let w: Vec<i32> = LIVE_COLUMNS.iter().map(|c| c.3).collect();
    for s in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let e = snapped_edges(&w, s);
        assert_eq!(e[0], 0);
        let total: i32 = w.iter().sum();
        assert_eq!(*e.last().unwrap(), (total as f32 * s).round() as i32, "scale {s}");
        for pair in e.windows(2) {
            assert!(pair[1] > pair[0], "no zero-width column at {s}");
        }
    }
}

const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
const LANGS: [&str; 2] = ["en", "uk"];

fn engine() -> Option<TextEngine> {
    let mut t = TextEngine::new(None)?;
    t.set_mode(thanksos_common_rs::text::TextMode::HardPixel);
    Some(t)
}

/// Every table with the words its cells can hold, per language.
#[allow(clippy::type_complexity)]
fn tables() -> Vec<(&'static str, &'static [Col], fn(&str, f32, &mut Measure<'_>) -> Vec<i32>, Vec<(usize, bool, fn(&str) -> Vec<String>)>, Option<usize>)> {
    use crate::ui_apps_guard as ag;
    use crate::ui_blocked as bl;
    vec![
        (
            "live",
            LIVE_COLUMNS,
            live_cell_needs,
            vec![
                (VERDICT_COL, true, |l| VERDICTS.iter().map(|v| verdict_text_in(l, v).to_string()).collect()),
                (STATE_COL, false, |l| STATE_NAMES.iter().map(|(e, _)| state_text_in(l, e)).collect()),
            ],
            Some(VERDICT_COL),
        ),
        (
            "apps",
            ag::APPS_COLUMNS,
            ag::apps_cell_needs,
            vec![(ag::IDENTITY_COL, true, |l| ["ok", "replaced", "missing", "deleted"].iter().map(|h| ag::health_text_in(l, h).to_string()).collect())],
            Some(ag::SWITCH_COL),
        ),
        (
            "blocked",
            bl::BLOCKED_COLUMNS,
            bl::blocked_cell_needs,
            vec![
                (bl::HOOK_COL, false, |l| ["create", "connect", "send"].iter().map(|h| bl::hook_text_in(l, h).to_string()).collect()),
                (bl::REASON_COL, false, |l| ["app", "rule", "default", "mptcp", "raw"].iter().map(|r| bl::reason_text_in(l, r).to_string()).collect()),
            ],
            None,
        ),
    ]
}

#[test]
fn headers_and_cell_words_fit_in_both_languages_at_every_scale() {
    let Some(mut text) = engine() else {
        return;
    };
    for (name, cols, needs_of, words, switch_col) in tables() {
        for lang in LANGS {
            for scale in SCALES {
                let mut m = |t: &str, pt: f32, role: FontRole| text.measure_width(t, pt, scale, role);
                let needs = needs_of(lang, scale, &mut m);
                let switch = switch_need(lang, scale, &mut m);
                let e = fit_edges(cols, scale, |c| col_title_in(lang, c), |t| m(t, 11.0, FontRole::UiBold), &needs);
                for (i, c) in cols.iter().enumerate() {
                    assert!(e[i + 1] > e[i], "{name} {lang} {scale}: column {} has no width", c.0);
                    // The drawing code leaves 2×8 px padding and 10 px for the sort triangle.
                    let room = e[i + 1] - e[i] - px(8, scale) * 2 - px(10, scale);
                    let title = col_title_in(lang, c);
                    let need = m(title, 11.0, FontRole::UiBold);
                    assert!(need <= room, "{name} {lang} {scale}: header {title} clips: {need} > {room}");
                }
                for (col, square, list) in &words {
                    let cw = e[col + 1] - e[*col];
                    // As drawn: 8 px padding, the verdict square and its gap, 8 px at the end.
                    let sq = if *square { px(8, scale).max(4) + px(6, scale) } else { 0 };
                    let room = cw - px(8, scale) * 2 - sq;
                    for w in list(lang) {
                        let need = m(&w, 11.5, FontRole::UiRegular);
                        assert!(need <= room, "{name} {lang} {scale}: {w} clips in column {col}: {need} > {room}");
                    }
                }
                if let Some(col) = switch_col {
                    let cw = e[col + 1] - e[col];
                    assert!(switch <= cw, "{name} {lang} {scale}: the switch ({switch}) overflows its column ({cw})");
                }
            }
        }
    }
}

#[test]
fn the_switch_need_matches_the_drawn_segments() {
    let Some(mut text) = engine() else {
        return;
    };
    for lang in LANGS {
        for scale in SCALES {
            let bt = px(1, scale).max(1);
            let mut end = px(6, scale);
            for (_, l) in switch_labels_in(lang) {
                end += text.measure_width(l, 10.5, scale, FontRole::UiBold) + px(14, scale) - bt;
            }
            let drawn = end + bt + px(6, scale);
            assert_eq!(switch_need(lang, scale, &mut |t, pt, r| text.measure_width(t, pt, scale, r)), drawn, "{lang} {scale}");
        }
    }
}

#[test]
fn fitted_edges_keep_wide_columns_and_share_boundaries() {
    // A header of 0 px keeps the snapped logical width; a long one widens only its column.
    let e = fit_edges(LIVE_COLUMNS, 1.5, col_title, |_| 0, &[]);
    let w: Vec<i32> = LIVE_COLUMNS.iter().map(|c| c.3).collect();
    assert_eq!(e, snapped_edges(&w, 1.5));
    let e2 = fit_edges(LIVE_COLUMNS, 1.5, col_title, |t| if t == col_title(&LIVE_COLUMNS[4]) { 500 } else { 0 }, &[]);
    assert_eq!(e2[4], e[4]);
    assert_eq!(e2[5] - e2[4], 500 + px(HEADER_ROOM, 1.5));
    assert_eq!(e2[6] - e2[5], e[6] - e[5]);
    // A cell need widens its column the same way, and a smaller one changes nothing.
    let mut needs = vec![0; LIVE_COLUMNS.len()];
    needs[STATE_COL] = 400;
    needs[2] = 1;
    let e3 = fit_edges(LIVE_COLUMNS, 1.5, col_title, |_| 0, &needs);
    assert_eq!(e3[STATE_COL + 1] - e3[STATE_COL], 400);
    assert_eq!(e3[3] - e3[2], e[3] - e[2]);
}

/// Physical x and width of the middle pane of a new Advanced window in `lang`.
fn default_middle(lang: &str, scale: f32) -> (i32, i32) {
    use thanksos_common_rs::scrollbar::clamp_len;
    let (tree, actions) = crate::ui_adv::default_pane_widths(lang);
    let w = px(1220, scale);
    let split = px(2, scale).max(2);
    let left = clamp_len(px(tree, scale), px(150, scale), w / 2);
    let right = clamp_len(px(actions, scale), px(160, scale), w / 3);
    let mid_x = left + split;
    (mid_x, w - mid_x - right - split)
}

fn assert_toolbar_ok(lay: &ToolbarLayout, x: i32, w: i32, what: &str) {
    let mut all: Vec<UiRect> = lay.pills.clone();
    all.extend(lay.search);
    for (i, r) in all.iter().enumerate() {
        assert!(r.x >= x && r.right() <= x + w, "{what}: {r:?} leaves the pane {x}+{w}");
        assert!(r.bottom() <= lay.h, "{what}: {r:?} below the toolbar ({})", lay.h);
        for o in &all[i + 1..] {
            assert!(r.intersect(*o).is_empty(), "{what}: {r:?} overlaps {o:?}");
        }
    }
}

#[test]
fn live_toolbar_keeps_every_pill_and_the_search_box_in_the_pane() {
    let Some(mut text) = engine() else {
        return;
    };
    let mut live = LiveState::default();
    for lang in LANGS {
        for scale in SCALES {
            for paused in [false, true] {
                live.paused = paused;
                let labels: Vec<&str> = live_pills_in(lang, &live).iter().map(|p| p.0).collect();
                let mut m = |t: &str, pt: f32, r: FontRole| text.measure_width(t, pt, scale, r);
                let (x, w) = default_middle(lang, scale);
                let lay = toolbar_layout(&labels, x, 0, w, scale, &mut m);
                assert_toolbar_ok(&lay, x, w, &format!("{lang} {scale} paused={paused}"));
                assert_eq!(lay.pills.len(), labels.len());
                let sr = lay.search.expect("search box");
                assert!(sr.w >= px(120, scale), "{lang} {scale}: search {sr:?}");
                // Each pill is as wide as its label needs.
                for (r, l) in lay.pills.iter().zip(&labels) {
                    assert_eq!(r.w, pill_width(l, scale, &mut m), "{lang} {scale}: {l}");
                }
                // A narrow pane only adds rows.
                let narrow = px(300, scale);
                let lay = toolbar_layout(&labels, x, 0, narrow, scale, &mut m);
                assert_toolbar_ok(&lay, x, narrow, &format!("{lang} {scale} narrow"));
            }
        }
    }
    // English fits on one row at 100 %: the toolbar keeps its 38 px.
    let labels: Vec<&str> = live_pills_in("en", &LiveState::default()).iter().map(|p| p.0).collect();
    let (x, w) = default_middle("en", 1.0);
    let lay = toolbar_layout(&labels, x, 0, w, 1.0, &mut |t, pt, r| text.measure_width(t, pt, 1.0, r));
    assert_eq!(lay.h, 38);
}

#[test]
fn apps_toolbar_fits_the_default_pane_in_both_languages() {
    let Some(mut text) = engine() else {
        return;
    };
    for lang in LANGS {
        for scale in SCALES {
            for can_edit in [true, false] {
                let need = crate::ui_apps_guard::apps_toolbar_need(lang, can_edit, scale, &mut |t, pt, r| text.measure_width(t, pt, scale, r));
                let (_, w) = default_middle(lang, scale);
                assert!(need <= w, "{lang} {scale} edit={can_edit}: {need} > {w}");
            }
        }
    }
}

#[test]
fn action_labels_are_never_cut_in_either_language() {
    use crate::ui_adv::{action_item_layout, action_label_width, default_pane_widths, AdvNode};
    use crate::ui_draw::wrap_lines;
    let Some(mut text) = engine() else {
        return;
    };
    let mut live = LiveState::default();
    let mut v = AdvView::new(true);
    v.guard.selected_live = Some("k1".into());
    v.guard.selected_rule = Some("r1".into());
    v.guard.selected_event = Some("e1".into());
    for lang in LANGS {
        let pane = default_pane_widths(lang).1;
        for scale in SCALES {
            // The actions pane: 8 px padding on both sides of each item.
            let lbl_w = action_label_width(px(pane, scale) - px(8, scale) * 2, scale);
            for node in [AdvNode::Live, AdvNode::AppAccess, AdvNode::Blocked] {
                v.node = node;
                for paused in [false, true] {
                    live.paused = paused;
                    for (_, title, items) in v.guard_action_sections_in(lang, &live, true) {
                        // Section titles (11.5 pt bold) sit after the triangle.
                        let tw = px(pane, scale) - px(8, scale) * 2 - px(28, scale);
                        let need = text.measure_width(&title, 11.5, scale, FontRole::UiBold);
                        assert!(need <= tw, "{lang} {scale}: section {title} {need} > {tw}");
                        for (_, label, _, _) in items {
                            let (one, h) = action_item_layout(&mut text, label, lbl_w, scale);
                            let lines = if one { vec![label.to_string()] } else { wrap_lines(&mut text, label, lbl_w, 12.0, scale, FontRole::UiRegular) };
                            assert_eq!(lines.join(" ").split_whitespace().collect::<Vec<_>>(), label.split_whitespace().collect::<Vec<_>>(), "{lang} {scale}: {label}");
                            for l in &lines {
                                let lw = text.measure_width(l, 12.0, scale, FontRole::UiRegular);
                                assert!(lw <= lbl_w, "{lang} {scale}: '{l}' of {label} is {lw} > {lbl_w}");
                            }
                            assert!(h >= px(28, scale) && lines.len() <= 2, "{lang} {scale}: {label} takes {} lines", lines.len());
                        }
                    }
                }
            }
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn socket_states_and_match_kinds_are_translated() {
    assert_eq!(state_text_in("uk", "Unconnected"), "Не підключено");
    assert_eq!(state_text_in("en", "Unconnected"), "Unconnected");
    assert_eq!(state_text_in("uk", "Established"), "Установлено");
    // Something new from the helper is shown as it came.
    assert_eq!(state_text_in("uk", "Half open"), "Half open");
    for (en, _) in STATE_NAMES {
        assert_ne!(state_text_in("uk", en), *en, "{en}");
    }
    use crate::ui_apps_guard::match_text_in;
    assert_eq!(match_text_in("uk", "exe"), "Файл програми");
    assert_ne!(match_text_in("uk", "exe+children"), match_text_in("en", "exe+children"));
}

#[ignore = "locale pack cut"]
#[test]
fn columns_have_ukrainian_headers() {
    // Russian-only letters are checked for the whole crate in `lib.rs`.
    let tables: [&[Col]; 3] = [LIVE_COLUMNS, crate::ui_apps_guard::APPS_COLUMNS, crate::ui_blocked::BLOCKED_COLUMNS];
    for c in tables.into_iter().flatten() {
        assert!(!c.2.is_empty(), "{}", c.0);
        assert!(c.2 != c.1 || c.1 == "PID", "{} is not translated", c.0);
    }
}
