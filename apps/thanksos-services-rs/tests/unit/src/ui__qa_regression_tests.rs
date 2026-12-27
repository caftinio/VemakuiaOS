// Tests moved from src/ui.rs (module `qa_regression_tests`). Compiled only in test builds.
use super::*;
use crate::icons::IconCache;

fn svc(scope: Scope, name: &str, display: &str, running: bool) -> Service {
    let mut s = Service::new(scope, name.to_string());
    s.display = display.to_string();
    s.load = "loaded".into();
    if running {
        s.active = "active".into();
        s.sub = "running".into();
    }
    s
}

fn names(rows: &[&Service]) -> Vec<String> {
    rows.iter().map(|s| s.display.clone()).collect()
}

#[test]
fn status_sort_descending_keeps_name_tiebreak_ascending() {
    let all = vec![
        svc(Scope::System, "b.service", "Bravo", false),
        svc(Scope::System, "a.service", "Alpha", false),
        svc(Scope::System, "d.service", "Delta", true),
        svc(Scope::System, "c.service", "Charlie", true),
    ];
    let mut ui = UiState::new(ViewMode::Extended, true, false);
    ui.sort_col = 0;
    ui.sort_asc = true;
    assert_eq!(
        names(&visible_services(&all, &ui)),
        ["Charlie", "Delta", "Alpha", "Bravo"]
    );
    ui.sort_asc = false;
    // Stopped first now, but each status group still reads A→Z.
    assert_eq!(
        names(&visible_services(&all, &ui)),
        ["Alpha", "Bravo", "Charlie", "Delta"]
    );
    // The name column itself still reverses.
    ui.sort_col = 1;
    assert_eq!(
        names(&visible_services(&all, &ui)),
        ["Delta", "Charlie", "Bravo", "Alpha"]
    );
}

#[test]
fn selection_hidden_by_filter_or_search_is_not_actionable() {
    let all = vec![
        svc(Scope::User, "notes.service", "Notes", true),
        svc(Scope::System, "cups.service", "CUPS Scheduler", true),
    ];
    let mut ui = UiState::new(ViewMode::Extended, true, false);
    ui.selected_id = Some("user:notes.service".into());
    assert_eq!(
        visible_selection(&all, &ui).map(|s| s.name.as_str()),
        Some("notes.service")
    );
    ui.search_query = "cups".into();
    assert!(visible_selection(&all, &ui).is_none());
    ui.search_query.clear();
    ui.scope_filter = ScopeFilter::System;
    assert!(visible_selection(&all, &ui).is_none());
    ui.scope_filter = ScopeFilter::All;
    assert!(visible_selection(&all, &ui).is_some());
}

#[test]
fn half_scrolled_rows_are_painted_and_header_is_kept() {
    let Some(mut text) = TextEngine::new(None) else {
        return; // no fonts in this environment
    };
    let mut icons = IconCache::new();
    let pal = Palette::for_mode(false, "#000000");
    let all: Vec<Service> = (0..40)
        .map(|i| svc(Scope::System, &format!("u{i:02}.service"), &format!("Unit {i:02}"), i % 2 == 0))
        .collect();
    let mut ui = UiState::new(ViewMode::Extended, false, false);
    let mut surf = ShmSurface::new_offscreen(1200, 700);
    let lay0 = render_main_window(&mut surf, &mut text, &mut icons, &pal, 1.0, &mut ui, &all, None);
    let vp = lay0.table_body_rect;
    assert!(vp.h > 0);
    let header_band = |surf: &ShmSurface| {
        let st = surf.width() as usize * 4;
        let y0 = (vp.y - ROW_H_LOGICAL).max(0) as usize;
        surf.pixels()[y0 * st..vp.y as usize * st].to_vec()
    };
    let head0 = header_band(&surf);

    // Scroll by half a row: row 0 is cut in half at the top edge.
    ui.scroll_y = ROW_H_LOGICAL / 2;
    let lay = render_main_window(&mut surf, &mut text, &mut icons, &pal, 1.0, &mut ui, &all, None);
    assert_eq!(header_band(&surf), head0, "header must not be overdrawn by the cut row");
    let (_, r0) = lay.row_rects.iter().find(|(i, _)| *i == 0).copied().expect("row 0 visible");
    assert!(r0.h > 0 && r0.h < ROW_H_LOGICAL);
    // The visible half of row 0 must carry content (pill / text), not a blank strip.
    let st = surf.width() as usize * 4;
    let mut colors = std::collections::HashSet::new();
    for y in r0.y..r0.y + r0.h {
        for x in r0.x..r0.x + r0.w {
            let o = y as usize * st + x as usize * 4;
            colors.insert((surf.pixels()[o], surf.pixels()[o + 1], surf.pixels()[o + 2]));
        }
    }
    assert!(colors.len() > 4, "cut row painted blank ({} colors)", colors.len());
}

/// Chaos: tiny / huge-ratio window sizes, empty lists, hostile strings, extreme scroll and
/// splitter values must render in Dark and Light at 100 % and 200 % without panicking.
#[test]
fn chaos_render_never_panics_on_tiny_windows_or_hostile_data() {
    let Some(mut text) = TextEngine::new(None) else {
        return; // no fonts in this environment
    };
    let mut icons = IconCache::new();
    let long = "x".repeat(800);
    let mut hostile = svc(Scope::System, "\u{202e}evil\u{0}.service", &long, true);
    hostile.description = "tab\there\nnewline\r\n".repeat(50);
    hostile.protected = Some(format!("{long}/{long}"));
    hostile.blocks.insert("stop".into(), long.clone());
    let mut user = svc(Scope::User, "", "", false);
    user.sub = "\u{fffd}".into();
    let many: Vec<Service> = (0..300)
        .map(|i| svc(Scope::System, &format!("u{i}.service"), &format!("Unit {i}"), i % 3 == 0))
        .collect();
    let data_sets: [Vec<Service>; 3] = [Vec::new(), vec![hostile, user], many];
    let sizes = [(1u32, 1u32), (2, 2), (40, 30), (300, 120), (3840, 60), (90, 2160), (1600, 900)];
    for light in [false, true] {
        let pal = Palette::for_mode(light, "#000000");
        for scale in [1.0f32, 2.0] {
            for data in &data_sets {
                for (w, h) in sizes {
                    let mut ui = UiState::new(ViewMode::Extended, true, false);
                    ui.selected_id = data.first().map(|s| s.id());
                    ui.scroll_y = i32::MAX / 2;
                    ui.inspector_w_logical = i32::MAX / 4;
                    ui.journal.lines = vec![long.clone(); 50];
                    ui.journal.scroll = i32::MAX / 2;
                    let mut surf = ShmSurface::new_offscreen(w, h);
                    let err = Some("Cannot reach the user service manager");
                    let _ = render_main_window(
                        &mut surf, &mut text, &mut icons, &pal, scale, &mut ui, data, err,
                    );
                    assert!(ui.scroll_y >= 0);
                    ui.scroll_y = -50;
                    ui.inspector_w_logical = -10;
                    let _ = render_main_window(
                        &mut surf, &mut text, &mut icons, &pal, scale, &mut ui, data, None,
                    );
                    assert!(ui.scroll_y >= 0);
                }
            }
        }
    }
}

#[test]
fn modern_filter_pills_status_badges_and_rounded_vs_sharp_modes() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconCache::new();
    let mut s_run = svc(Scope::System, "sshd.service", "OpenSSH Server", true);
    s_run.long_desc = "Remote shell daemon".into();
    s_run.main_pid = 4242;
    let mut s_stop = svc(Scope::User, "backup.service", "User Backup", false);
    s_stop.file_state = "disabled".into();
    let mut s_fail = svc(Scope::System, "broken.service", "Broken Unit", false);
    s_fail.active = "failed".into();
    s_fail.sub = "failed".into();
    let all = vec![s_run, s_stop, s_fail];

    for light in [false, true] {
        for sharp in [false, true] {
            let pal = Palette::for_mode_style(light, "#3898ff", sharp);
            let mut ui = UiState::new(ViewMode::Extended, true, false);
            ui.selected_id = Some("system:sshd.service".into());
            let mut surf = ShmSurface::new_offscreen(1400, 820);
            let lay = render_main_window(&mut surf, &mut text, &mut icons, &pal, 1.0, &mut ui, &all, None);

            assert_eq!(lay.count_pills.len(), 3);
            assert_eq!(lay.status_pills.len(), 3);
            assert!(lay.scope_pills.len() >= 2);
            assert!(lay.filter_all_rect.w > 0);
            assert!(lay.search_rect.w > 0);
            assert_eq!(lay.inspector_actions.len(), 4);
            assert_eq!(lay.inspector_startup_segs.len(), 3);
            assert!(lay.inspector_logs_box.h > 40);
            let cx = lay.inspector_actions[0].1.x + 8;
            let cy = lay.inspector_actions[0].1.y + 8;
            assert!(matches!(lay.hit_test(cx, cy), HitTarget::InspectorAction(_)));
        }
    }
}

#[test]
fn ukrainian_render_and_column_widths_fit() {
    struct LocaleReset(String);
    impl Drop for LocaleReset {
        fn drop(&mut self) {
            let _ = i18n::set_active_locale(&self.0);
        }
    }
    let _guard = LocaleReset(i18n::active_locale());
    i18n::set_active_locale("uk").unwrap();

    assert_eq!(i18n::tr("Services"), "Служби");
    assert!(tr_text("Dynamic User (www)").contains("Динамічний користувач"));

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconCache::new();
    let pal = Palette::for_mode(false, "#3898ff");
    let mut s_run = svc(Scope::System, "sshd.service", "OpenSSH Server", true);
    s_run.protected = Some("the display manager runs the login screen and this desktop session".into());
    let s_usr = svc(Scope::User, "notes.service", "Notes", false);
    let all = vec![s_run, s_usr];

    for scale in [1.0f32, 2.0] {
        let mut ui = UiState::new(ViewMode::Extended, true, false);
        ui.selected_id = Some("system:sshd.service".into());
        let mut surf = ShmSurface::new_offscreen((1200.0 * scale) as u32, (680.0 * scale) as u32);
        let lay = render_main_window(&mut surf, &mut text, &mut icons, &pal, scale, &mut ui, &all, None);
        assert_eq!(lay.col_headers.len(), 4);
        // Status column must comfortably fit "Виконується"
        assert!(
            lay.col_headers[0].1.w >= text.measure_width(i18n::tr("Running"), 11.0, scale, FontRole::UiBold) + s(24, scale),
            "Status column too narrow for Ukrainian badge"
        );
        // Empty filtered view renders cleanly
        ui.search_query = "zzz_no_match".into();
        let lay_empty = render_main_window(&mut surf, &mut text, &mut icons, &pal, scale, &mut ui, &all, None);
        assert!(lay_empty.reset_filters_rect.w > 0);
    }
}

#[test]
fn narrow_pane_never_draws_zeroed_scope_or_startup_pills_over_scrollbar_or_inspector() {
    struct LocaleReset(String);
    impl Drop for LocaleReset {
        fn drop(&mut self) {
            let _ = i18n::set_active_locale(&self.0);
        }
    }
    let _guard = LocaleReset(i18n::active_locale());
    i18n::set_active_locale("uk").unwrap();

    let Some(mut text) = TextEngine::new(Some("DejaVu Sans Mono"))
        .or_else(|| TextEngine::new(Some("DejaVu Sans")))
        .or_else(|| TextEngine::new(None))
    else {
        return;
    };
    let mut icons = IconCache::new();
    let pal = Palette::for_mode_style(false, "#3898ff", true);
    let all: Vec<Service> = (0..30)
        .map(|i| {
            let mut sv = svc(Scope::System, &format!("svc{i}.service"), &format!("Service {i}"), true);
            sv.file_state = "enabled".into();
            sv
        })
        .collect();

    // Exercise wide glyph metrics + uk/de locales on narrow table panes where
    // vp_w >= 440 (show_startup was initially true) yet c_startup_w is clamped to 0,
    // and verify no Scope/Startup pill pixels ever bleed over the scrollbar or splitter gap.
    let mut hit_startup_zeroed = false;
    for locale in ["de", "uk"] {
        i18n::set_active_locale(locale).unwrap();
        for win_w in [804u32, 815u32, 692u32, 700u32] {
            let mut ui = UiState::new(ViewMode::Extended, true, false);
            ui.inspector_w_logical = 310;
            ui.selected_id = Some(all[0].id());
            let mut surf = ShmSurface::new_offscreen(win_w, 520);
            let lay = render_main_window(&mut surf, &mut text, &mut icons, &pal, 1.0, &mut ui, &all, None);
            let vp = lay.table_body_rect;
            let sp = lay.splitter_rect;
            assert!(sp.w >= 4, "expected visible splitter gap");
            assert!(lay.vscroll.is_some(), "expected vertical scrollbar");

            if vp.w >= 440 && lay.col_headers.len() < 4 {
                hit_startup_zeroed = true;
            }

            // Every pixel in the splitter gap alongside visible rows must remain pure pal.canvas
            // (zeroed Scope/Startup pills must never bleed across the scrollbar into the gap).
            let st = surf.width() as usize * 4;
            let px_buf = surf.pixels();
            for &(_, rr) in lay.row_rects.iter().take(5) {
                for y in rr.y..(rr.y + rr.h) {
                    for x in (sp.x + 1)..(sp.x + sp.w - 1) {
                        let o = y as usize * st + x as usize * 4;
                        let rgb = (px_buf[o + 2], px_buf[o + 1], px_buf[o]);
                        assert_eq!(
                            rgb, pal.canvas,
                            "pill bled into splitter gap at ({x},{y}) for locale={locale}, win_w={win_w}, vp_w={}, cols={}",
                            vp.w,
                            lay.col_headers.len(),
                        );
                    }
                }
            }
        }
    }
    assert!(hit_startup_zeroed, "test must exercise vp_w >= 440 with Startup column zeroed");
}
