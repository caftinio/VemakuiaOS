// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
fn st(status: &str, note: &str) -> FirewallState {
    FirewallState { status: status.into(), note: note.into(), ..FirewallState::default() }
}

#[ignore = "locale pack cut"]
#[test]
fn a_state_that_could_not_be_read_is_unknown_never_off() {
    assert_eq!(st("active", "").live_status(), LiveStatus::Active);
    assert_eq!(st("inactive", "").live_status(), LiveStatus::Off);
    for s in ["unknown", "unknown: nft: Operation not permitted", "", "garbage"] {
        assert_eq!(st(s, "").live_status(), LiveStatus::Unknown, "{s:?}");
    }
    // The fallback after a refused D-Bus call (an app outside the session).
    let denied = fallback_state("Rejected send message (Denied)");
    assert_eq!(denied.live_status(), LiveStatus::Unknown);
    assert!(denied.read_denied());
    assert!(!fallback_state("the firewall service is not installed (NotInstalled)").read_denied());
    assert!(st("unknown: Permission denied", "").read_denied());
    assert!(!st("inactive", "Permission denied").read_denied(), "a real Off is never 'denied'");
    for lang in ["en", "uk"] {
        let title = status_title_in(lang, LiveStatus::Unknown);
        let detail = unknown_detail_in(lang, &denied);
        assert_ne!(title, status_title_in(lang, LiveStatus::Off), "{lang}");
        assert!(!detail.contains("let in") && !detail.contains("пропуска"), "{lang}: {detail}");
    }
    assert_eq!(status_title_in("uk", LiveStatus::Unknown), "Стан брандмауера невідомий");
    assert_eq!(status_badge_in("uk", LiveStatus::Unknown), "НЕВІДОМО");
    assert!(unknown_detail_in("uk", &denied).contains("невідомо, чи фільтруються"));
    assert!(unknown_detail_in("en", &denied).contains("not permitted"));
    assert!(!unknown_detail_in("en", &st("unknown", "")).contains("not permitted"));
}

#[test]
fn no_ufw_branding_in_shown_text() {
    assert_eq!(group_ui(crate::model::CORE_GROUP), core_networking_label());
    for (name, src) in [
        ("lib.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))),
        ("ui_cpl.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui_cpl.rs"))),
        ("ui_adv.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui_adv.rs"))),
        ("ui_dialogs.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui_dialogs.rs"))),
    ] {
        for call in ["tr(\"", "tr_tpl(\n", "tr_tpl(\""] {
            for (i, _) in src.match_indices(call) {
                let lit = &src[i + call.len()..];
                let lit = lit.trim_start().trim_start_matches('"');
                let end = lit.find('"').unwrap_or(0);
                let lit = &lit[..end];
                assert!(!lit.to_ascii_lowercase().contains("ufw"), "{name}: {lit}");
            }
        }
        assert!(!src.contains(concat!("\"UFW", " Protection\"")), "{name}");
        assert!(!src.contains(concat!("[UFW", " BLOCK]")), "{name}");
    }
}
#[ignore = "locale pack cut"]
#[test]
fn no_russian_letters_anywhere_in_the_sources() {
    // Four letters that exist in Russian but never in Ukrainian (both cases), written as
    // escapes so this file passes its own check.
    let bad = ['\u{44b}', '\u{44d}', '\u{451}', '\u{44a}', '\u{42b}', '\u{42d}', '\u{401}', '\u{42a}'];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        for (n, line) in text.lines().enumerate() {
            assert!(!line.chars().any(|c| bad.contains(&c)), "{}:{}: {line}", e.file_name().to_string_lossy(), n + 1);
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn ukrainian_fallbacks_are_real_translations() {
    // Every `tr_tpl("en", "uk")` pair: the Ukrainian side is set and differs, except for
    // names and protocols that read the same in both languages.
    let same_ok = ["TCP", "UDP", "PID"];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut bad = Vec::new();
    let mut checked = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        let mut rest = text.as_str();
        while let Some(i) = rest.find("tr_tpl") {
            rest = &rest[i + 6..];
            let Some(open) = rest.find('"') else { break };
            // Only direct calls: `tr_tpl(` or `tr_tpl_in(lang, `, also over several lines.
            let head: String = rest[..open].split_whitespace().collect();
            if !(head == "(" || head.starts_with("_in(") && head.ends_with(',') && head.len() < 16) {
                continue;
            }
            let lits: Vec<&str> = rest[open..].splitn(5, '"').collect();
            if lits.len() < 5 || !lits[2].trim_start().starts_with(',') {
                continue;
            }
            let (en, uk) = (lits[1], lits[3]);
            checked += 1;
            if uk.trim().is_empty() || (uk == en && !same_ok.contains(&en)) {
                bad.push(format!("{}: {en}", e.file_name().to_string_lossy()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(checked > 100, "only {checked} pairs found: the scan no longer matches the calls");
}

use super::*;

#[test]
fn test_parse_launch_args_pages_and_standalone() {
    let l = parse_launch_args(&["--page".into(), "advanced".into(), "--standalone".into()]).unwrap();
    assert_eq!(l.page, "advanced");
    assert!(l.standalone);
    assert!(l.allow.is_none());

    let l2 = parse_launch_args(&[
        "--page".into(),
        "apps".into(),
        "--allow-port".into(),
        "any/1714-1764".into(),
        "--name".into(),
        "Phone Link".into(),
    ])
    .unwrap();
    assert_eq!(l2.page, "apps");
    let a = l2.allow.unwrap();
    assert_eq!(a.proto, "any");
    assert_eq!(a.port, "1714:1764");
    assert_eq!(a.name, "Phone Link");

    assert!(parse_launch_args(&["--page".into(), "bogus".into()]).is_err());
    assert!(parse_launch_args(&["--name".into(), "orphan".into()]).is_err());
    assert!(parse_launch_args(&[
        "--page".into(),
        "advanced".into(),
        "--allow-port".into(),
        "tcp/80".into()
    ])
    .is_err());
}

#[test]
fn test_key_table_contract() {
    let kt = key_table();
    assert_eq!(
        kt.setting_names(),
        vec!["theme", "actions_pane", "notify_private", "notify_public"]
    );
    assert_eq!(kt.action_names(), vec!["refresh"]);
    assert_eq!(kt.parse("theme", &json!("light")).unwrap(), json!("light"));
    assert!(kt.parse("theme", &json!("sepia")).is_err());
}

#[test]
fn test_agent_read_only_gate_enforced() {
    // Verify that mutating FwClient calls refuse when gated (never touches real ufw or system bus!)
    if env::var("THANKSOS_FIREWALL_BUS_ADDRESS").is_err() {
        assert!(
            change_gate().is_some()
                || (!in_harness() && !model::in_agent_or_automation_env())
        );
        if change_gate().is_some() {
            let c = FwClient::new();
            let err = c.set_enabled(true, &[]).unwrap_err();
            assert_eq!(err.kind, "AutomationSession");
            let err2 = c.restore_defaults().unwrap_err();
            assert_eq!(err2.kind, "AutomationSession");
        }
    }
}

#[test]
fn test_cpl_view_navigation_and_allowed_apps_edits() {
    let st = model::demo_mock_state(false);
    let mut view = CplView::new(CplPage::Status);
    assert_eq!(view.page, CplPage::Status);
    // Connected public network when firewall is off auto-expands
    assert!(view.is_net_expanded("public", &st, true));
    assert!(!view.is_net_expanded("private", &st, false));
    view.toggle_net_expand("public", true);
    assert!(!view.is_net_expanded("public", &st, true));

    view.show_page(CplPage::Apps, true);
    assert_eq!(view.page, CplPage::Apps);
    assert_eq!(view.history, vec![CplPage::Status]);
    view.edits.insert("app:THANKSOS Phone Link".into(), (true, false));
    let changed = view.changed_apps(&st);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, "app:THANKSOS Phone Link");
    assert!(changed[0].1);

    view.go_back();
    assert_eq!(view.page, CplPage::Status);
    assert!(view.edits.is_empty());
}

#[test]
fn test_adv_view_filters_and_sorting() {
    let st = model::demo_mock_state(true);
    let mut settings = Settings::default();
    let mut adv = AdvView::new(true);
    adv.select_node(AdvNode::Inbound);

    let all_rows = adv.visible_rows_for(&st, &settings);
    assert!(all_rows.len() >= 10);

    // Filter by state = disabled -> only THANKSOS Phone Link
    settings.filters.state = "disabled".into();
    let dis_rows = adv.visible_rows_for(&st, &settings);
    assert_eq!(dis_rows.len(), 1);
    assert_eq!(dis_rows[0].name, "THANKSOS Phone Link");
    assert!(adv.filter_suffix(&settings).contains("Disabled"));

    // Filter by group = Network discovery
    settings.filters = Default::default();
    settings.filters.group = "Network discovery".into();
    let grp_rows = adv.visible_rows_for(&st, &settings);
    assert_eq!(grp_rows.len(), 1);
    assert_eq!(grp_rows[0].name, "UPnP discovery replies");

    // Sort descending by name
    settings.filters = Default::default();
    adv.sort_col = 0;
    adv.sort_asc = false;
    let desc = adv.visible_rows_for(&st, &settings);
    assert!(desc.first().unwrap().name.to_lowercase() >= desc.last().unwrap().name.to_lowercase());
}

#[test]
fn test_turn_on_plan_and_network_info_parsing() {
    let st = model::demo_mock_state(true);
    let mut info = HashMap::new();
    info.insert(
        "enp1s0".into(),
        NetInfo {
            name: "enp1s0".into(),
            networks: vec!["10.1.2.0/24".into()],
            addresses: vec!["10.1.2.50".into()],
            state: "UP".into(),
            gateway: "10.1.2.1".into(),
        },
    );
    let plan = turn_on_plan(&st, &[("Media Server".into(), "10.1.2.20".into())], &info);
    assert!(plan.iter().any(|p| p.key == "torrent"));
    assert!(plan.iter().any(|p| p.key == "upnp"));
    assert!(plan.iter().any(|p| p.key == "host:10.1.2.20"));
    assert!(plan.iter().any(|p| p.key == "gamestore"));
    assert!(plan.iter().any(|p| p.key == "lsd"));
}

fn make_listening_sockets(count: usize) -> Vec<ListeningSocket> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let (proto, port, addr, proc_name) = match i {
            0 => ("tcp", 22, "0.0.0.0", ""),
            1 => ("udp", 1716, "0.0.0.0", "python3"),
            2 => ("tcp", 1716, "0.0.0.0", "python3"),
            3 => ("udp", 3702, "10.1.2.50", "python3"),
            4 => ("udp", 3702, "239.255.255.250", "python3"),
            5 => ("udp", 5353, "224.0.0.251", "chrome"),
            6 => ("udp", 5353, "224.0.0.251", "steamwebhelper"),
            7 => ("udp", 5353, "0.0.0.0", ""),
            8 => ("tcp", 8766, "0.0.0.0", "python3"),
            9 => ("udp", 27036, "*", "steam"),
            10 => ("tcp", 27036, "0.0.0.0", "steam"),
            11 => ("udp", 36281, "0.0.0.0", "python3"),
            12 => ("udp", 40543, "*", "python3"),
            _ => ("tcp", 41000 + i as u16, "0.0.0.0", "service-worker"),
        };
        out.push(ListeningSocket {
            proto: proto.into(),
            address: addr.into(),
            port,
            process: proc_name.into(),
            pid: Some(1000 + i as u32),
            scope: "network".into(),
        });
    }
    out
}

#[test]
fn test_table_geom_exact_invariants_across_scales() {
    use crate::ui_draw::{TableGeom, UiRect};
    for scale in [1.0f32, 2.0f32] {
        let bt = px(1, scale).max(1);
        let hdr_h = px(22, scale);
        let row_h = px(21, scale);
        let table_h = hdr_h + 13 * row_h + 3 * bt;
        let sb_w = px(14, scale);
        let outer = UiRect::new(px(100, scale), px(80, scale), px(640, scale), table_h);
        let g = TableGeom::compute(outer, hdr_h, bt, bt, sb_w, 0);

        assert_eq!(g.header.y, outer.y + bt);
        assert_eq!(g.header.h, hdr_h);
        assert_eq!(g.header_sep_y, g.header.bottom());
        assert_eq!(g.body.y, g.header_sep_y + bt);
        assert_eq!(g.body.h, 13 * row_h);
        assert_eq!(g.body.bottom(), outer.bottom() - bt);
        assert_eq!(g.body.right() + sb_w, outer.right() - bt);
        assert_eq!(g.vscroll.y, g.body.y);
        assert_eq!(g.vscroll.bottom(), g.body.bottom());
        assert_eq!(g.vscroll.right(), outer.right() - bt);
    }
}

#[test]
fn test_listening_table_zero_overflow_below_border_and_scrollbar_at_1x_and_2x() {
    use crate::ui_draw::{MemSurface, PixelTarget};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let st = model::demo_mock_state(false);
    let settings = Settings::default();
    let net_info = HashMap::new();
    let socks = make_listening_sockets(18);

    for (scale, is_light) in [(1.0f32, false), (2.0f32, false), (2.0f32, true)] {
        let pal = Palette::from_mode(is_light, "#000000");
        let mut surf = MemSurface::new(px(980, scale) as u32, px(720, scale) as u32);
        let mut view = CplView::new(CplPage::Troubleshoot);

        // Render at scroll=0, fractional mid-row scroll, and max scroll!
        let row_h = px(21, scale);
        for step in 0..3 {
            view.render(
                &mut surf,
                &mut text,
                &mut icons,
                &st,
                &settings,
                &net_info,
                &socks,
                None,
                None,
                None,
                scale,
                &pal,
            );
            let g = view.apps_table_geom;
            assert!(view.apps_max_scroll_y > 0, "18 rows must require scrolling");
            assert_eq!(g.vscroll.y, g.body.y);
            assert_eq!(g.vscroll.bottom(), g.body.bottom());

            // 1. ZERO pixels below bottom table border may be drawn by table rows!
            let check_y0 = g.outer.bottom();
            let check_y1 = (g.outer.bottom() + row_h * 2).min(surf.height() as i32);
            for py in check_y0..check_y1 {
                for px_x in g.outer.x..g.outer.right() {
                    assert_eq!(
                        surf.pixel_rgb(px_x, py),
                        pal.cp_page,
                        "row overflow pixel detected below table bottom at ({px_x}, {py}), scale={scale}, step={step}, scroll={}",
                        view.apps_scroll_y
                    );
                }
            }

            // 2. Bottom table border must be 100% intact across full width!
            let border_y = g.outer.bottom() - 1;
            for px_x in g.outer.x..g.outer.right() {
                assert_eq!(
                    surf.pixel_rgb(px_x, border_y),
                    pal.border,
                    "table bottom border corrupted at ({px_x}, {border_y}), scale={scale}, step={step}"
                );
            }

            // 3. Scrollbar track must contain ONLY track or thumb colors (zero text bleed!)
            for py in g.vscroll.y..g.vscroll.bottom() {
                for px_x in g.vscroll.x..g.vscroll.right() {
                    let col = surf.pixel_rgb(px_x, py);
                    assert!(
                        col == pal.scroll_track
                            || col == pal.scroll_thumb
                            || col == pal.scroll_thumb_hover,
                        "non-scrollbar pixel {col:?} bled into scrollbar at ({px_x}, {py}), scale={scale}, step={step}"
                    );
                }
            }

            if step == 0 {
                view.apps_scroll_y = (row_h / 2).min(view.apps_max_scroll_y);
            } else if step == 1 {
                view.apps_scroll_y = view.apps_max_scroll_y;
            }
        }
    }
}

#[test]
fn test_allowed_apps_table_clipping_and_hit_bounds() {
    use crate::ui_draw::MemSurface;
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let mut st = model::demo_mock_state(true);
    // Add extra rules so Allowed apps has 18+ rows and scrolls
    if let Some(ref mut rules) = st.rules {
        for i in 0..14 {
            rules.push(FwRule {
                id: format!("extra-{i}"),
                name: format!("Extra Allowed Service {i:02} With Very Long Descriptive Title"),
                group: "Allowed apps".into(),
                description: String::new(),
                direction: "in".into(),
                action: "allow".into(),
                protocol: "tcp".into(),
                local_ports: format!("{}", 9000 + i),
                remote_ports: String::new(),
                local_addresses: Vec::new(),
                remote_addresses: Vec::new(),
                profiles: vec!["private".into()],
                app: String::new(),
                program: String::new(),
                interface: String::new(),
                origin: "rule".into(),
                enabled: true,
                status: "active".into(),
                route: false,
            });
        }
    }
    let settings = Settings::default();
    let net_info = HashMap::new();
    let scale = 2.0f32;
    let pal = Palette::from_mode(false, "#000000");
    let mut surf = MemSurface::new(px(980, scale) as u32, px(720, scale) as u32);
    let mut view = CplView::new(CplPage::Apps);
    view.editing = true;

    let row_h = px(22, scale);
    for scroll in [0, row_h / 2, 10_000] {
        view.apps_scroll_y = scroll;
        view.render(
            &mut surf,
            &mut text,
            &mut icons,
            &st,
            &settings,
            &net_info,
            &[],
            None,
            None,
            None,
            scale,
            &pal,
        );
        let g = view.apps_table_geom;
        assert!(view.apps_max_scroll_y > 0);

        // Every AppRow / AppCheck HitEntry MUST stay strictly inside `[g.body.y, g.body.bottom())`
        let mut row_hits = 0usize;
        for h in &view.hits {
            if matches!(h.hit, CplHit::AppRow(_) | CplHit::AppCheck(_, _)) {
                row_hits += 1;
                assert!(
                    h.rect.y >= g.body.y
                        && h.rect.bottom() <= g.body.bottom()
                        && h.rect.x >= g.body.x
                        && h.rect.right() <= g.body.right(),
                    "App hit rect {:?} escaped table body {:?} at scroll={}",
                    h.rect,
                    g.body,
                    view.apps_scroll_y
                );
            }
        }
        assert!(row_hits > 0);
    }
}

#[test]
fn test_adv_rules_table_strict_clipping_hit_bounds_and_horizontal_scroll() {
    use crate::ui_draw::MemSurface;
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let mut st = model::demo_mock_state(true);
    if let Some(ref mut rules) = st.rules {
        for i in 0..24 {
            rules.push(FwRule {
                id: format!("adv-extra-{i}"),
                name: format!("Inbound Service Rule {i:02} — Extended Description"),
                group: "Custom Services".into(),
                description: String::new(),
                direction: "in".into(),
                action: if i % 3 == 0 { "deny".into() } else { "allow".into() },
                protocol: "tcp".into(),
                local_ports: format!("{}", 10000 + i),
                remote_ports: String::new(),
                local_addresses: Vec::new(),
                remote_addresses: Vec::new(),
                profiles: vec!["private".into(), "public".into()],
                app: String::new(),
                program: "/usr/bin/service".into(),
                interface: String::new(),
                origin: "rule".into(),
                enabled: true,
                status: "active".into(),
                route: false,
            });
        }
    }
    let settings = Settings::default();
    let scale = 2.0f32;
    let pal = Palette::from_mode(false, "#000000");
    let mut surf = MemSurface::new(px(1200, scale) as u32, px(640, scale) as u32);
    let mut adv = AdvView::new(true);
    adv.select_node(AdvNode::Inbound);

    let row_h = px(21, scale);
    for (sy, sx) in [(0, 0), (row_h / 2, 120), (10_000, 300)] {
        adv.scroll_y = sy;
        adv.scroll_x = sx;
        adv.render(
            &mut surf,
            &mut text,
            &mut icons,
            &st,
            &live::LiveState::default(),
            &settings,
            None,
            None,
            scale,
            &pal,
        );
        let g = adv.table_geom;
        assert!(adv.max_scroll_y > 0, "expected vertical scrolling with 30+ rules");
        assert!(adv.max_scroll_x > 0, "expected horizontal scrolling across 12 columns");

        // 1. Every RuleRow hit rect MUST stay strictly inside `[g.body.y, g.body.bottom())`
        let mut row_hits = 0usize;
        for h in &adv.hits {
            if matches!(h.hit, AdvHit::RuleRow(_, _)) {
                row_hits += 1;
                assert!(
                    h.rect.y >= g.body.y
                        && h.rect.bottom() <= g.body.bottom()
                        && h.rect.x >= g.body.x
                        && h.rect.right() <= g.body.right(),
                    "RuleRow hit {:?} escaped table body {:?} at scroll=({},{})",
                    h.rect,
                    g.body,
                    adv.scroll_x,
                    adv.scroll_y
                );
            }
        }
        assert!(row_hits > 0);

        // 2. Horizontal scrollbar track must contain ONLY scrollbar colors (zero bottom-row overflow!)
        for py in g.hscroll.y..g.hscroll.bottom() {
            for px_x in g.hscroll.x..g.hscroll.right() {
                let col = surf.pixel_rgb(px_x, py);
                assert!(
                    col == pal.scroll_track
                        || col == pal.scroll_thumb
                        || col == pal.scroll_thumb_hover,
                    "row pixel {col:?} leaked into horizontal scrollbar at ({px_x}, {py}), scroll=({},{})",
                    adv.scroll_x,
                    adv.scroll_y
                );
            }
        }

        // 3. Vertical scrollbar track must contain ONLY scrollbar colors (zero right-edge text bleed!)
        for py in g.vscroll.y..g.vscroll.bottom() {
            for px_x in g.vscroll.x..g.vscroll.right() {
                let col = surf.pixel_rgb(px_x, py);
                assert!(
                    col == pal.scroll_track
                        || col == pal.scroll_thumb
                        || col == pal.scroll_thumb_hover,
                    "row pixel {col:?} leaked into vertical scrollbar at ({px_x}, {py}), scroll=({},{})",
                    adv.scroll_x,
                    adv.scroll_y
                );
            }
        }

        // 4. Splitter column immediately left of middle pane must stay `pal.line` (zero left bleed!)
        let split_x = adv.middle_rect.x - 1;
        for py in g.body.y..g.body.bottom() {
            assert_eq!(
                surf.pixel_rgb(split_x, py),
                pal.line,
                "horizontally scrolled row bled left across splitter at ({split_x}, {py}), sx={sx}"
            );
        }
    }
}

#[test]
fn test_adv_quick_filters_and_live_search() {
    use crate::ui_adv::AdvQuickFilter;
    let st = model::demo_mock_state(true);
    let settings = Settings::default();
    let mut adv = AdvView::new(true);
    adv.select_node(AdvNode::Inbound);

    let all_n = adv.visible_rows_for(&st, &settings).len();
    assert!(all_n >= 10);

    adv.quick_filter = AdvQuickFilter::Tcp;
    let tcp_rows = adv.visible_rows_for(&st, &settings);
    assert!(!tcp_rows.is_empty());
    assert!(tcp_rows.iter().all(|r| r.protocol.to_ascii_uppercase().contains("TCP")));

    adv.quick_filter = AdvQuickFilter::All;
    adv.search_query = "upnp".into();
    let search_rows = adv.visible_rows_for(&st, &settings);
    assert!(!search_rows.is_empty());
    assert!(search_rows
        .iter()
        .all(|r| r.name.to_ascii_lowercase().contains("upnp")));
}

/// Regression (manual QA 2026-12-04): rule search and the Allowed apps search lower-cased
/// only ASCII, so an upper-case Ukrainian query ("ВЕБ") never found "Веб-сервер".
#[ignore = "locale pack cut"]
#[test]
fn test_adv_search_and_sort_are_case_insensitive_for_ukrainian() {
    let mut st = model::demo_mock_state(true);
    let mut rules = st.rules.clone().unwrap_or_default();
    let base = rules[0].clone();
    for (id, name) in [("u1", "Веб-сервер розробки"), ("u2", "Ґанок"), ("u3", "абонент")] {
        let mut r = base.clone();
        r.id = id.into();
        r.name = name.into();
        r.direction = "in".into();
        rules.push(r);
    }
    st.rules = Some(rules);
    let settings = Settings::default();
    let mut adv = AdvView::new(true);
    adv.select_node(AdvNode::Inbound);

    for q in ["ВЕБ", "веб", "Веб-СЕРВЕР"] {
        adv.search_query = q.into();
        let rows = adv.visible_rows_for(&st, &settings);
        assert_eq!(rows.len(), 1, "query {q:?}");
        assert_eq!(rows[0].name, "Веб-сервер розробки");
    }
    adv.search_query = "ґАНОК".into();
    assert_eq!(adv.visible_rows_for(&st, &settings).len(), 1);

    // Name sort must ignore case for Cyrillic too: "абонент" sorts before "Веб..." and "Ґанок".
    adv.search_query.clear();
    let names: Vec<String> = model::sorted_rule_rows(adv.visible_rows_for(&st, &settings), 0, true)
        .into_iter()
        .map(|r| r.name)
        .filter(|n| !n.is_ascii())
        .collect();
    assert_eq!(names, ["абонент", "Веб-сервер розробки", "Ґанок"]);
}

/// Regression (manual QA 2026-12-04): the Allowed apps filter lower-cased only ASCII.
#[ignore = "locale pack cut"]
#[test]
fn test_allowed_apps_search_matches_ukrainian_any_case() {
    let mut st = model::demo_mock_state(true);
    for p in st.profiles.iter_mut() {
        if p.name == "Torrent Client" {
            p.description = "Вхідні з'єднання торент-клієнта".into();
        }
    }
    let rows = |q: &str| -> Vec<String> {
        let q_low = q.trim().to_lowercase();
        model::allowed_apps(&st)
            .into_iter()
            .filter(|a| ui_cpl::app_matches_query(a, &q_low))
            .map(|a| a.name)
            .collect()
    };
    assert_eq!(rows("ТОРЕНТ"), ["Torrent Client"]);
    assert_eq!(rows("торент"), ["Torrent Client"]);
    assert!(rows("STREAM").iter().any(|n| n == "Game Store Streaming"));
}

#[test]
fn test_c6_overview_renders_cleanly_at_100_150_200_scales() {
    use crate::ui_draw::MemSurface;
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let st_on = model::demo_mock_state(true);
    let st_off = model::demo_mock_state(false);
    let settings = Settings::default();
    let net_info = HashMap::new();

    for &(w, h, scale, is_light) in &[
        (1020, 680, 1.0f32, false),
        (1280, 720, 1.5f32, false),
        (1920, 1080, 2.0f32, true),
    ] {
        let pal = Palette::from_mode(is_light, "#3898ff");
        let mut surf = MemSurface::new(px(w, scale) as u32, px(h, scale) as u32);
        let mut view = CplView::new(CplPage::Status);
        for st in [&st_on, &st_off] {
            view.render(
                &mut surf,
                &mut text,
                &mut icons,
                st,
                &settings,
                &net_info,
                &[],
                None,
                None,
                None,
                scale,
                &pal,
            );
            assert!(view.hits.iter().any(|h| matches!(h.hit, CplHit::ToggleSwitch)));
            assert!(view.hits.iter().any(|h| matches!(h.hit, CplHit::AddRule)));
        }
    }
}

#[test]
fn test_idle_poll_timeout_sleeps_forever_without_pending_reload() {
    let now = Instant::now();
    assert_eq!(idle_poll_timeout_ms(None, now), -1, "idle loop must not tick");
    assert_eq!(idle_poll_timeout_ms(Some(now), now), 0);
    assert_eq!(idle_poll_timeout_ms(Some(now - Duration::from_secs(1)), now), 0, "overdue = now");
    let t = idle_poll_timeout_ms(Some(now + Duration::from_millis(250)), now);
    assert!((249..=250).contains(&t), "debounce wait {t}");
}

#[test]
fn test_wake_pipe_wakes_poll_and_drains() {
    let wp = WakePipe::new().expect("pipe2");
    wake_main_loop();
    wake_main_loop();
    let mut pfd = libc::pollfd { fd: wp.read_fd, events: libc::POLLIN, revents: 0 };
    let n = unsafe { libc::poll(&mut pfd, 1, 1000) };
    assert_eq!(n, 1, "a worker wake must end the poll");
    wp.drain();
    pfd.revents = 0;
    let n = unsafe { libc::poll(&mut pfd, 1, 0) };
    assert_eq!(n, 0, "drained pipe is quiet again");
    drop(wp);
    assert_eq!(WAKE_FD.load(Ordering::SeqCst), -1);
    wake_main_loop(); // no loop: harmless no-op
}

#[test]
fn test_spawn_reaped_leaves_no_zombie_and_missing_tool_is_harmless() {
    spawn_reaped("/nonexistent/thanksos-firewall-helper");
    // `true` exits at once; the reaper thread must collect it.
    let before = zombie_children();
    spawn_reaped("true");
    let deadline = Instant::now() + Duration::from_secs(5);
    while zombie_children() > before && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(100));
    assert!(zombie_children() <= before, "launched helper left a zombie");
}

fn zombie_children() -> usize {
    let me = std::process::id().to_string();
    let Ok(rd) = fs::read_dir("/proc") else { return 0 };
    rd.flatten()
        .filter_map(|e| fs::read_to_string(e.path().join("stat")).ok())
        .filter(|st| {
            let Some(close) = st.rfind(')') else { return false };
            let mut f = st[close + 1..].split_whitespace();
            let state = f.next();
            let ppid = f.next();
            state == Some("Z") && ppid == Some(me.as_str())
        })
        .count()
}

#[test]
fn test_port_badge_truncates_by_characters_not_bytes() {
    use crate::ui_cpl::short_port_badge;
    assert_eq!(short_port_badge("80/tcp|443/tcp"), "80/tcp, 443/tcp");
    // A non-ASCII profile used to panic: byte 21 fell inside a two-byte letter.
    let cyr = "порт|порт|порт|порт|порт|порт";
    let s = short_port_badge(cyr);
    assert_eq!(s.chars().count(), 22);
    assert!(s.ends_with('\u{2026}'));
    let exact: String = "x".repeat(22);
    assert_eq!(short_port_badge(&exact), exact, "22 characters fit without an ellipsis");
    assert_eq!(short_port_badge(""), "");
}

#[test]
fn test_adv_three_pane_layout_survives_tiny_windows() {
    use thanksos_common_rs::scrollbar::clamp_len;
    // These used to be `.clamp(px(150), w / 2)`, which panics once w / 2 < 150 px.
    for w in [0, 1, 50, 120, 299, 300, 640, 3840] {
        for scale in [1.0f32, 2.0] {
            let left = clamp_len(px(220, scale), px(150, scale), w / 2);
            let right = clamp_len(px(260, scale), px(160, scale), w / 3);
            assert!(left >= 1 && right >= 1);
            if w / 2 >= px(150, scale) {
                assert!(left >= px(150, scale) && left <= w / 2);
            }
        }
    }
}

#[test]
fn test_do_action_arg_accepts_only_refresh() {
    let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(do_action_arg(&v(&["--do", "refresh"])), Ok("refresh"));
    assert!(do_action_arg(&v(&["--do"])).is_err());
    assert!(do_action_arg(&v(&["--do", "refresh", "x"])).is_err());
    assert!(do_action_arg(&v(&["--do", "reset\nQUIT"])).is_err(), "no IPC line injection");
}

#[test]
fn test_corner_style_rounded_and_sharp_hero_and_apps() {
    use crate::theme::CornerStyle;
    use crate::ui_draw::MemSurface;
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let st_on = model::demo_mock_state(true);
    let st_off = model::demo_mock_state(false);
    let settings = Settings::default();
    let net_info = HashMap::new();

    for is_light in [false, true] {
        for corners in [CornerStyle::Rounded, CornerStyle::Sharp] {
            let pal = Palette::from_mode_with_corners(is_light, "#3898ff", corners);
            assert_eq!(pal.corner_style, corners);
            if corners == CornerStyle::Sharp {
                assert_eq!(pal.tok.r_card, 0);
                assert_eq!(pal.tok.r_pill, 0);
            } else {
                assert!(pal.tok.r_card > 0);
            }
            let scale = 2.0f32;
            let mut surf = MemSurface::new(px(1020, scale) as u32, px(680, scale) as u32);
            let mut view = CplView::new(CplPage::Status);
            for st in [&st_on, &st_off] {
                view.render(
                    &mut surf,
                    &mut text,
                    &mut icons,
                    st,
                    &settings,
                    &net_info,
                    &[],
                    None,
                    None,
                    None,
                    scale,
                    &pal,
                );
                assert!(view.hits.iter().any(|h| matches!(h.hit, CplHit::ToggleSwitch)));
                assert!(view.hits.iter().any(|h| matches!(h.hit, CplHit::AddRule)));
                // Hero card top-left corner pixel: Sharp paints border, Rounded leaves cp_page
                let nav_w = view.content_rect.x;
                let hero_x = nav_w + px(24, scale);
                let hero_y = px(18, scale) + px(32, scale) + px(14, scale);
                let corner_px = surf.pixel_rgb(hero_x, hero_y);
                if corners == CornerStyle::Sharp {
                    assert_ne!(corner_px, pal.cp_page, "sharp hero card corner must be drawn");
                } else {
                    assert_eq!(corner_px, pal.cp_page, "rounded hero card outer corner must remain canvas");
                }
            }

            let mut apps_view = CplView::new(CplPage::Apps);
            apps_view.editing = true;
            apps_view.render(
                &mut surf,
                &mut text,
                &mut icons,
                &st_on,
                &settings,
                &net_info,
                &[],
                None,
                None,
                None,
                scale,
                &pal,
            );
            assert!(apps_view.hits.iter().any(|h| matches!(h.hit, CplHit::AppsOk)));
            assert!(apps_view.hits.iter().any(|h| matches!(h.hit, CplHit::AppsCancel)));
            assert!(apps_view.hits.iter().any(|h| matches!(h.hit, CplHit::AppRow(_))));
        }
    }
}

#[test]
fn test_adv_card_wrapped_rules_table_badges_and_bottom_actions() {
    use crate::theme::CornerStyle;
    use crate::ui_draw::MemSurface;
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let st = model::demo_mock_state(true);
    let settings = Settings::default();
    let scale = 2.0f32;

    for corners in [CornerStyle::Rounded, CornerStyle::Sharp] {
        let pal = Palette::from_mode_with_corners(false, "#3898ff", corners);
        let mut surf = MemSurface::new(px(1220, scale) as u32, px(680, scale) as u32);
        let mut adv = AdvView::new(true);
        adv.select_node(AdvNode::Inbound);
        adv.render(&mut surf, &mut text, &mut icons, &st, &live::LiveState::default(), &settings, None, None, scale, &pal);

        let first_id = adv
            .visible_row_cache
            .iter()
            .find(|r| !r.readonly)
            .expect("at least one editable rule")
            .id
            .clone();
        adv.selected_ids.insert(first_id);
        adv.render(&mut surf, &mut text, &mut icons, &st, &live::LiveState::default(), &settings, None, None, scale, &pal);

        assert!(adv.hits.iter().any(|h| matches!(&h.hit, AdvHit::Toolbar(k) if k == "new")));
        assert!(adv.hits.iter().any(|h| matches!(&h.hit, AdvHit::Toolbar(k) if k == "delete")));
        assert!(adv.hits.iter().any(|h| matches!(&h.hit, AdvHit::Toolbar(k) if k == "export_list")));
        assert!(adv.hits.iter().any(|h| matches!(&h.hit, AdvHit::Toolbar(k) if k == "properties")));

        adv.select_node(AdvNode::MonitorFw);
        adv.render(&mut surf, &mut text, &mut icons, &st, &live::LiveState::default(), &settings, None, None, scale, &pal);
        assert!(!adv.visible_row_cache.is_empty());
    }
}

#[test]
fn scale_change_renders_crisp_and_preserves_node_state() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = FirewallIcons::new();
    let pal = Palette::resolve("light");
    let settings = Settings::default();
    let st = fallback_state("test");
    let mut adv = AdvView::new(true);
    adv.select_node(AdvNode::Outbound);
    let mut ws = WindowScale::detached(1, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws
            .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
            .expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = px(1220, ch.new) as u32;
        let h = px(680, ch.new) as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        adv.render(
            &mut surf,
            &mut text,
            &mut icons,
            &st,
            &live::LiveState::default(),
            &settings,
            None,
            None,
            ch.new,
            &pal,
        );
        assert!(surf.pixels().iter().any(|&b| b != 0));
        assert_eq!(adv.node, AdvNode::Outbound);
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(conn, win.root, win.window, scale)"));
    assert!(code.contains("win_scale.on_event(&self.conn, &ev)"));
}
