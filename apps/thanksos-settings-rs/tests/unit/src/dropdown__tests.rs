// Tests moved from src/dropdown.rs (module `tests`). Compiled only in test builds.
use super::*;

fn dd(n: usize, current: usize) -> OpenDropdown {
    OpenDropdown {
        key: "tz".into(),
        x: 400,
        y: 200,
        w: 340,
        options: (0..n).map(|i| (format!("Zone/City_{i:03}"), format!("City {i:03}"))).collect(),
        current: format!("Zone/City_{current:03}"),
    }
}

#[test]
fn filter_is_case_insensitive_over_label_and_value() {
    let opts = vec![
        ("Europe/Kyiv".to_string(), "Kyiv (UTC+02:00)".to_string()),
        ("America/New_York".to_string(), "New York".to_string()),
        ("Asia/Tokyo".to_string(), "Tokyo".to_string()),
    ];
    assert_eq!(filter(&opts, "KYIV"), vec![0]);
    assert_eq!(filter(&opts, "new_york"), vec![1], "value matches too");
    assert_eq!(filter(&opts, "o"), vec![0, 1, 2]);
    assert_eq!(filter(&opts, "  "), vec![0, 1, 2], "blank query keeps everything");
    assert!(filter(&opts, "zzz").is_empty());
    let langs: Vec<(String, String)> = [("dz", "Berber (Algeria, Latin) (dz)"), ("ng", "English (Nigeria) (ng)"), ("de", "German (de)"), ("at", "German (Austria) (at)"), ("es", "Spanish (es)")]
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect();
    assert_eq!(filter(&langs, "ger"), vec![2, 3, 0, 1], "names starting with the query come first");
    assert_eq!(filter(&langs, "es"), vec![4], "an exact code is the first hit");
    assert_eq!(filter(&langs, "de"), vec![2]);
}

#[test]
fn typing_filters_resets_scroll_and_picks_the_real_value() {
    let d = dd(200, 150);
    let mut ui = DropdownUi::open(&d);
    assert_eq!(ui.scroll, 147);
    assert_eq!(ui.sel, Some(150));
    for c in "CITY 07".chars() {
        assert_eq!(ui.key(&d, 12, DdKey::Char(c)), DdAction::Redraw);
    }
    assert_eq!(ui.query, "CITY 07");
    assert_eq!(ui.scroll, 0, "matches appear at the top");
    assert_eq!(ui.sel, Some(0));
    let f = filter(&d.options, &ui.query);
    assert_eq!(f.len(), 10); // 070..=079
    ui.key(&d, 12, DdKey::Down);
    ui.key(&d, 12, DdKey::Down);
    assert_eq!(ui.key(&d, 12, DdKey::Enter), DdAction::Pick("Zone/City_072".into()), "filtered row 2 maps back to the original option");
}

#[test]
fn empty_match_state_and_editing_keys() {
    let d = dd(40, 0);
    let mut ui = DropdownUi::open(&d);
    ui.key(&d, 12, DdKey::Text("nothing like this".into()));
    assert!(filter(&d.options, &ui.query).is_empty());
    assert_eq!(ui.sel, None);
    assert_eq!(ui.key(&d, 12, DdKey::Enter), DdAction::None, "Enter on no matches keeps the popup");
    assert_eq!(ui.key(&d, 12, DdKey::Down), DdAction::None);
    let g = geometry(&d, 0, ui.scroll, 1200, 900, 1.0);
    assert_eq!(g.rows, 0);
    assert!(g.h > g.list_y - g.y, "the 'No matches' row keeps the popup from collapsing");
    ui.key(&d, 12, DdKey::Backspace);
    assert_eq!(ui.query, "nothing like thi");
    assert_eq!(ui.key(&d, 12, DdKey::Clear), DdAction::Redraw);
    assert!(ui.query.is_empty());
    assert_eq!(ui.sel, Some(0));
}

#[test]
fn keyboard_navigation_keeps_highlight_visible() {
    let d = dd(100, 0);
    let mut ui = DropdownUi::open(&d);
    assert_eq!((ui.scroll, ui.sel), (0, Some(0)));
    for _ in 0..12 {
        ui.key(&d, 12, DdKey::Down);
    }
    assert_eq!(ui.sel, Some(12));
    assert_eq!(ui.scroll, 1, "row 12 scrolled into the 12-row window");
    ui.key(&d, 12, DdKey::PageDown);
    assert_eq!(ui.sel, Some(23));
    assert_eq!(ui.scroll, 12);
    ui.key(&d, 12, DdKey::End);
    assert_eq!((ui.sel, ui.scroll), (Some(99), 88));
    ui.key(&d, 12, DdKey::PageUp);
    assert_eq!((ui.sel, ui.scroll), (Some(88), 88));
    ui.key(&d, 12, DdKey::Home);
    assert_eq!((ui.sel, ui.scroll), (Some(0), 0));
    ui.key(&d, 12, DdKey::Up);
    assert_eq!(ui.sel, Some(0), "Up clamps at the first row");
    assert_eq!(ui.key(&d, 12, DdKey::Enter), DdAction::Pick("Zone/City_000".into()));
}

#[test]
fn escape_clears_search_first_then_closes() {
    let d = dd(30, 5);
    let mut ui = DropdownUi::open(&d);
    ui.key(&d, 12, DdKey::Char('9'));
    assert_eq!(ui.key(&d, 12, DdKey::Escape), DdAction::Redraw);
    assert_eq!(ui, DropdownUi::open(&d), "search cleared, current value back in view");
    assert_eq!(ui.key(&d, 12, DdKey::Escape), DdAction::Close);
}

#[test]
fn short_lists_have_no_search_and_ignore_typing() {
    let d = dd(5, 2);
    let mut ui = DropdownUi::open(&d);
    assert!(!searchable(&d));
    assert_eq!(ui.key(&d, 12, DdKey::Char('x')), DdAction::None);
    assert!(ui.query.is_empty());
    assert!(geometry(&d, 5, 0, 1200, 900, 1.0).search.is_none());
    ui.key(&d, 12, DdKey::Down);
    assert_eq!(ui.key(&d, 12, DdKey::Enter), DdAction::Pick("Zone/City_003".into()));
}

#[test]
fn wheel_moves_three_rows_and_clamps() {
    assert_eq!(wheel_scroll(0, 200, 12, 1), 0);
    assert_eq!(wheel_scroll(0, 200, 12, -1), 3);
    assert_eq!(wheel_scroll(187, 200, 12, -1), 188);
    assert_eq!(wheel_scroll(500, 200, 12, 1), 185, "stale offsets clamp before moving");
    assert_eq!(wheel_scroll(5, 4, 12, -1), 0, "short lists never scroll");
    // A short window caps the rows, so the last options stay reachable.
    assert_eq!(wheel_scroll(0, 10, 6, -1), 3);
    assert_eq!(wheel_scroll(3, 10, 6, -1), 4);
}

#[test]
fn scrollbar_track_and_drag_map_to_rows() {
    let d = dd(200, 0);
    let g = geometry(&d, 200, 0, 1200, 900, 1.0);
    let sb = g.scrollbar.expect("long list has a scrollbar");
    assert_eq!(sb.max_scroll as usize, g.max_first());
    let mx = sb.hit_x + sb.hit_w / 2;
    // Click near the bottom of the track jumps there and keeps dragging.
    let (grab, jumped) = sb.on_press(mx, sb.track_y + sb.track_h - 1).unwrap();
    assert!(jumped.unwrap() > 150);
    assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h + 50, grab) as usize, g.max_first());
    assert_eq!(sb.drag_scroll(sb.track_y - 50, grab), 0);
    // The gutter is outside every row.
    assert!(g.slot_at(mx, g.list_y + 5).is_none());
    assert!(sb.hit_x >= g.x + g.row_w);
    assert!(sb.hit_x + sb.hit_w <= g.x + g.w);
}

#[test]
fn hover_row_follows_scroll() {
    let d = dd(200, 0);
    let g = geometry(&d, 200, 0, 1200, 900, 1.0);
    let my = g.list_y + g.row_h * 2 + 3;
    assert_eq!(g.row_at(g.x + 20, my, 0), Some(2));
    assert_eq!(g.row_at(g.x + 20, my, 9), Some(11), "scroll_top + row_idx");
    assert_eq!(g.row_at(g.x + 20, my, 10_000), Some(g.max_first() + 2));
    assert_eq!(g.row_at(g.x + 20, g.y + 1, 0), None, "search box is not a row");
}

#[test]
fn layout_stays_on_screen_at_100_and_200_percent() {
    for scale in [1.0_f32, 2.0] {
        let s = |v: i32| sc(v, scale);
        let (pw, ph) = (s(1000), s(700));
        for (n, y) in [(200, s(120)), (200, s(640)), (5, s(660)), (40, s(400))] {
            let mut d = dd(n, 0);
            d.y = y;
            d.x = s(800);
            d.w = s(340);
            for filtered in [n, 3, 0] {
                let g = geometry(&d, filtered, 0, pw, ph, scale);
                assert!(g.x >= 0 && g.x + g.w <= pw, "x off-screen {g:?}");
                assert!(g.y >= 0 && g.y + g.h <= ph, "y off-screen {g:?}");
                assert!(g.rows <= g.cap && g.cap <= MAX_ROWS);
                assert!(g.list_y + (g.rows.max(1) as i32) * g.row_h <= g.y + g.h);
                assert_eq!(g.row_h, s(32));
                if let Some((sx, sy, sw, sh)) = g.search {
                    assert!(sx >= g.x && sx + sw <= g.x + g.w && sy >= g.y && sy + sh <= g.list_y);
                }
                if y > s(600) {
                    assert!(g.above, "popup near the bottom flips above its control");
                    assert!(g.y + g.h <= y - s(ANCHOR_H), "flipped popup clears its control");
                }
            }
        }
    }
}
