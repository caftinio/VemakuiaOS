// Tests moved from src/ui_live.rs (module `render_tests`). Compiled only in test builds.
use super::*;
use crate::live::{demo_mock_live, demo_rules_json, demo_status_json, parse_rules, parse_status};
use crate::model::{demo_mock_state, Settings};
use crate::ui_adv::AdvNode;
use crate::ui_draw::MemSurface;

fn live() -> LiveState {
    let mut l = LiveState {
        status: parse_status(&demo_status_json()),
        rules: parse_rules(&demo_rules_json()),
        ..LiveState::default()
    };
    l.apply(demo_mock_live());
    l.expanded.insert("/usr/lib/browser/browser".into());
    l
}

fn render(node: AdvNode, l: &LiveState, gate: Option<&str>, scale: f32, light: bool) -> (AdvView, MemSurface) {
    let mut text = TextEngine::new(None).expect("fonts");
    let mut icons = FirewallIcons::new();
    let st = demo_mock_state(true);
    let pal = Palette::from_mode(light, "#000000");
    let mut surf = MemSurface::new(px(1220, scale) as u32, px(680, scale) as u32);
    let mut v = AdvView::new(true);
    v.select_node(node);
    v.render(&mut surf, &mut text, &mut icons, &st, l, &Settings::default(), gate, None, scale, &pal);
    (v, surf)
}

fn guard_hits(v: &AdvView) -> Vec<(UiRect, GuardHit)> {
    v.hits
        .iter()
        .filter_map(|h| if let AdvHit::Guard(g) = &h.hit { Some((h.rect, g.clone())) } else { None })
        .collect()
}

#[test]
fn three_views_render_at_every_scale_without_escaping_their_pane() {
    if TextEngine::new(None).is_none() {
        return;
    }
    let l = live();
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        for node in [AdvNode::Live, AdvNode::AppAccess, AdvNode::Blocked] {
            let (v, surf) = render(node, &l, None, scale, scale < 1.6);
            let hits = guard_hits(&v);
            assert!(!hits.is_empty(), "{node:?} at {scale}");
            let mid = v.middle_rect;
            for (r, g) in &hits {
                assert!(
                    r.x >= mid.x && r.right() <= mid.right() && r.y >= mid.y && r.bottom() <= mid.bottom(),
                    "{node:?} {g:?} {r:?} escaped {mid:?} at {scale}"
                );
            }
            let rows = hits.iter().filter(|(_, g)| matches!(g, GuardHit::Row(..))).count();
            let sorts = hits.iter().filter(|(_, g)| matches!(g, GuardHit::Sort(..))).count();
            assert!(sorts >= 4, "{node:?} {scale}: {sorts} headers");
            match node {
                AdvNode::Live => {
                    // 4 apps, one expanded with its 3 connections.
                    assert_eq!(rows, 7, "{scale}");
                    let switches = hits.iter().filter(|(_, g)| matches!(g, GuardHit::Verdict(..))).count();
                    assert_eq!(switches, 4 * 2, "{scale}");
                }
                AdvNode::AppAccess => {
                    assert_eq!(rows, 4, "{scale}");
                    // Host-rule rows have no one-click switch.
                    let switches = hits.iter().filter(|(_, g)| matches!(g, GuardHit::Verdict(..))).count();
                    assert_eq!(switches, 3 * 2, "{scale}");
                }
                _ => assert_eq!(rows, 3, "{scale}"),
            }
            // Hard pixels: no half-tone alpha in the frame.
            assert!(surf.pixels().as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        }
    }
}

#[test]
fn read_only_sessions_get_no_switches() {
    if TextEngine::new(None).is_none() {
        return;
    }
    let l = live();
    for node in [AdvNode::Live, AdvNode::AppAccess] {
        let (v, _) = render(node, &l, Some("Read-only session"), 1.0, true);
        assert!(!guard_hits(&v).iter().any(|(_, g)| matches!(g, GuardHit::Verdict(..))), "{node:?}");
        assert!(!guard_hits(&v).iter().any(|(_, g)| matches!(g, GuardHit::Toolbar(k) if k == "ag_add")));
    }
}

#[test]
fn not_enforced_shows_a_red_strip() {
    if TextEngine::new(None).is_none() {
        return;
    }
    let mut l = live();
    l.status.error = "lockdown=confidentiality refuses BPF".into();
    let pal = Palette::from_mode(true, "#000000");
    let (v, surf) = render(AdvNode::Live, &l, None, 1.0, true);
    let mid = v.middle_rect;
    // The strip sits under the 32 px title of the middle pane.
    let p = surf.pixel_rgb(mid.x + 3, mid.y + 32 + 3);
    assert_eq!(p, mix_rgb(pal.tok.card, pal.tok.danger, 0.18));
}

#[test]
fn grouped_rows_and_their_switch_target() {
    if TextEngine::new(None).is_none() {
        return;
    }
    let l = live();
    let (v, _) = render(AdvNode::Live, &l, None, 1.5, false);
    let targets: Vec<(String, String)> = guard_hits(&v)
        .into_iter()
        .filter_map(|(_, g)| if let GuardHit::Verdict(p, t) = g { Some((p, t)) } else { None })
        .collect();
    // Browser is allowed by a rule: its Allow segment goes back to Default, Block blocks.
    assert!(targets.contains(&("/usr/lib/browser/browser".into(), "default".into())));
    assert!(targets.contains(&("/usr/lib/browser/browser".into(), "block".into())));
    assert!(targets.contains(&("/usr/bin/ssh".into(), "allow".into())));
}

#[test]
fn guard_table_scrollbars_wire_thumb_drag_and_track_click() {
    if TextEngine::new(None).is_none() {
        return;
    }
    let mut l = live();
    let base = l.conns.values().next().expect("demo conn").clone();
    for i in 0..40 {
        let mut c = base.clone();
        c.key = format!("extra-{i}");
        c.path = format!("/usr/bin/extra-app-{i}");
        c.comm = format!("extra-app-{i}");
        l.conns.insert(c.key.clone(), c);
    }
    let (mut v, _) = render(AdvNode::Live, &l, None, 1.0, false);
    let vsb = v.vscroll.expect("guard table must populate interactive VScrollbar");
    assert!(v.begin_drag(vsb.track_x + vsb.track_w / 2, vsb.thumb_y + 2));
    // Dragging smoothly even far off-track horizontally must update scroll_y and clamp cleanly.
    assert!(v.update_drag(-200, vsb.track_y + vsb.track_h, 1.0));
    assert_eq!(v.scroll_y, v.max_scroll_y);
    assert!(v.scroll_y > 0);
    v.end_drag();
    // Re-render at bottom scroll so thumb moves to bottom, then track-click above thumb jumps up.
    let mut text = TextEngine::new(None).expect("fonts");
    let mut icons = FirewallIcons::new();
    let st = demo_mock_state(true);
    let pal = Palette::from_mode(false, "#000000");
    let mut surf = MemSurface::new(1220, 680);
    v.render(&mut surf, &mut text, &mut icons, &st, &l, &Settings::default(), None, None, 1.0, &pal);
    let vsb2 = v.vscroll.expect("vscroll at bottom");
    assert!(vsb2.thumb_y > vsb2.track_y + 4);
    assert!(v.begin_drag(vsb2.track_x + vsb2.track_w / 2, vsb2.track_y + 2));
    assert!(v.scroll_y < v.max_scroll_y);
    v.end_drag();
}
