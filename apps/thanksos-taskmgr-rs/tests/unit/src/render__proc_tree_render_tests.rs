// Tests moved from src/render.rs (module `proc_tree_render_tests`). Compiled only in test builds.
use super::*;

fn mk_entry(pid: u32, ppid: u32, name: &str, cpu: f32, mem_kb: u64) -> ProcEntry {
    ProcEntry {
        pid,
        ppid,
        name: name.to_string(),
        group_key: "Chrome".to_string(),
        icon_key: "chrome".to_string(),
        cgroup_unit: String::new(),
        cmdline: format!("/opt/chrome/{name}"),
        exe_path: format!("/opt/chrome/{name}"),
        uid: 1000,
        user: "user".to_string(),
        status: "Running".to_string(),
        is_app: true,
        is_kthread: false,
        cpu_pct: cpu,
        mem_kb,
        rss_kb: mem_kb,
        rss_anon_kb: mem_kb,
        rss_shmem_kb: 0,
        vsize_kb: mem_kb * 2,
        disk_bps: 0.0,
        net_bps: 0.0,
        gpu_pct: 0.0,
        gpu_engine: String::new(),
        power_score: 0.0,
        power_trend_score: 0.0,
        threads: 2,
        nice: 0,
        start_ticks: 100,
        cpu_ticks: 50,
        priority: "Normal".to_string(),
    }
}

fn mk_telemetry_with_chrome_tree() -> Telemetry {
    let mut tel = Telemetry::new();
    tel.mem_total_kb = 16 * 1024 * 1024;
    let kids = vec![
        mk_entry(1000, 1, "chrome", 4.0, 200_000),
        mk_entry(1001, 1000, "chrome-zygote", 1.0, 50_000),
        mk_entry(1002, 1001, "chrome-renderer", 15.0, 300_000),
        mk_entry(1003, 1000, "chrome-gpu", 5.0, 100_000),
    ];
    tel.groups.push(ProcGroup {
        key: "app:Chrome".to_string(),
        display_name: "Chrome".to_string(),
        icon_key: "chrome".to_string(),
        section: ProcSection::Apps,
        cpu_pct: 25.0,
        mem_kb: 650_000,
        disk_bps: 0.0,
        net_bps: 0.0,
        gpu_pct: 0.0,
        gpu_engine: String::new(),
        power_score: 0.0,
        power_trend_score: 0.0,
        children: kids,
    });
    tel
}

#[test]
fn disclosure_triangles_render_distinct_collapsed_and_expanded_shapes() {
    let mut surf = ShmSurface::new_offscreen(80, 40);
    surf.fill_rect(0, 0, 80, 40, (255, 255, 255));
    draw_disclosure_triangle(&mut surf, 20.0, 20.0, 12.0, false, (20, 20, 20));
    draw_disclosure_triangle(&mut surf, 60.0, 20.0, 12.0, true, (20, 20, 20));

    let px = surf.pixels();
    let count_ink = |x0: usize, x1: usize| -> usize {
        let mut n = 0;
        for y in 8..32 {
            for x in x0..x1 {
                if px[(y * 80 + x) * 4 + 2] < 200 {
                    n += 1;
                }
            }
        }
        n
    };
    assert!(count_ink(10, 30) > 25, "collapsed ▸ triangle must render crisp pixels");
    assert!(count_ink(50, 70) > 25, "expanded ▾ triangle must render crisp pixels");
}

#[test]
fn expand_collapse_hit_testing_keyboard_navigation_and_search_auto_expand() {
    let tel = mk_telemetry_with_chrome_tree();
    let cfg = TaskMgrConfig::default();
    let pal = TmPalette::for_mode(false);
    let mut ui = UiState::default();
    let mut text = TextEngine::new(None).unwrap();
    let mut icons = IconLoader::new();
    let mut surf = ShmSurface::new_offscreen(1200, 700);

    // 1. Collapsed by default: GroupChevron present, no child rows yet
    let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    let g_chev = hits
        .iter()
        .find(|h| matches!(&h.target, HitTarget::GroupChevron(k) if k == "app:Chrome"))
        .expect("collapsed multi-process group must expose GroupChevron hit rect");
    assert!(g_chev.w > 0 && g_chev.h > 0);
    assert!(
        !hits.iter().any(|h| matches!(h.target, HitTarget::ProcTreeChevron(_))),
        "collapsed group must not expose child chevrons"
    );

    // 2. Select group row and press Right -> expands group!
    ui.selected_proc_key = Some("app:Chrome".to_string());
    ui.selected_pid = Some(1000);
    assert!(ui.handle_tree_key(true), "Right on collapsed group must expand");
    assert!(ui.expanded_groups.contains("app:Chrome"));

    let hits_exp = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    // Sub-parents 1000 (chrome) and 1001 (chrome-zygote) expose ProcTreeChevron hit rects
    let chev_1001 = hits_exp
        .iter()
        .rev()
        .find(|h| h.target == HitTarget::ProcTreeChevron(1001))
        .expect("expanded sub-parent zygote (1001) must expose ProcTreeChevron");
    // Verify reverse hit-test priority: clicking the center of chev_1001 hits ProcTreeChevron, NOT DetailRow!
    let cx = chev_1001.x + chev_1001.w / 2;
    let cy = chev_1001.y + chev_1001.h / 2;
    let top_hit = hits_exp
        .iter()
        .rev()
        .find(|r| cx >= r.x && cx < r.x + r.w && cy >= r.y && cy < r.y + r.h)
        .unwrap();
    assert_eq!(top_hit.target, HitTarget::ProcTreeChevron(1001));

    // 3. Select zygote (1001) and press Left -> folds 1001 (hides renderer 1002); press Left again -> jumps to parent 1000!
    ui.selected_proc_key = None;
    ui.selected_pid = Some(1001);
    assert!(ui.handle_tree_key(false), "Left on expanded sub-parent must collapse it");
    assert!(ui.collapsed_pids.contains(&1001));
    let hits_sub_folded = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(
        !hits_sub_folded.iter().any(|h| h.target == HitTarget::DetailRow { pid: 1002 }),
        "folded sub-parent must hide grandchild 1002"
    );
    assert!(ui.handle_tree_key(false), "Left on already-collapsed child must jump to parent");
    assert_eq!(ui.selected_pid, Some(1000));

    // 4. Collapse whole group, then search for "renderer" -> auto-expands group AND zygote (1001) to show 1002!
    ui.expanded_groups.clear();
    ui.search_text = "renderer".to_string();
    let hits_search = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(
        hits_search.iter().any(|h| h.target == HitTarget::DetailRow { pid: 1002 }),
        "search query matching grandchild must auto-expand collapsed group and sub-parent"
    );
    // Clearing search restores collapsed state cleanly
    ui.search_clear();
    let hits_cleared = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!hits_cleared.iter().any(|h| h.target == HitTarget::DetailRow { pid: 1002 }));
}

#[test]
fn narrow_pane_zero_clipping_and_vscrollbar_min_thumb_and_clamp() {
    let mut tel = mk_telemetry_with_chrome_tree();
    // Add 40 extra groups to force vertical overflow and verify VScrollbar min_thumb_px >= 24 & clamp_to_optional.
    for i in 0..40u32 {
        let pid = 2000 + i;
        let p = mk_entry(pid, 1, &format!("very-long-background-worker-name-{i}"), 0.2, 10_000);
        tel.groups.push(ProcGroup {
            key: format!("app:Worker{i}"),
            display_name: format!("Very Long Application Display Name Number {i}"),
            icon_key: "app".to_string(),
            section: ProcSection::Background,
            cpu_pct: 0.2,
            mem_kb: 10_000,
            disk_bps: 0.0,
            net_bps: 0.0,
            gpu_pct: 0.0,
            gpu_engine: String::new(),
            power_score: 0.0,
            power_trend_score: 0.0,
            children: vec![p],
        });
    }
    let cfg = TaskMgrConfig::default();
    let pal = TmPalette::for_mode(true);
    let mut text = TextEngine::new(None).unwrap();
    let mut icons = IconLoader::new();

    for scale in [1.0f32, 1.5, 2.0] {
        let w = (420.0 * scale).round() as u32;
        let h = (320.0 * scale).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let mut ui = UiState::default();
        ui.expanded_groups.insert("app:Chrome".to_string());
        ui.scroll_row = 9999; // Oversized scroll offset must be clamped cleanly via VScrollbar::clamp_to_optional!

        let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, scale);
        let sb = ui.last_vscroll.expect("overflowing process list must produce active VScrollbar");
        assert!(
            sb.thumb_h >= VScrollbar::MIN_THUMB_PX.min(sb.track_h),
            "scale={scale}: thumb_h={} must respect min_thumb_px >= 24",
            sb.thumb_h
        );
        assert!(ui.scroll_row <= sb.max_scroll as usize);
        // Every chevron hit rect must lie strictly within surface bounds (zero overflow clipping).
        for hr in &hits {
            if matches!(hr.target, HitTarget::GroupChevron(_) | HitTarget::ProcTreeChevron(_)) {
                assert!(hr.x >= 0 && hr.x + hr.w <= w as i32, "chevron overflow at scale={scale}: {hr:?}");
                assert!(hr.y >= 0 && hr.y + hr.h <= h as i32, "chevron y overflow at scale={scale}: {hr:?}");
            }
        }
    }
}

#[test]
fn tm01_collapse_moves_child_selection_to_parent_and_blocks_hidden_pid_kill() {
    let tel = mk_telemetry_with_chrome_tree();
    let cfg = TaskMgrConfig::default();
    let pal = TmPalette::for_mode(false);
    let mut ui = UiState::default();
    ui.expanded_groups.insert("app:Chrome".to_string());
    let mut text = TextEngine::new(None).unwrap();
    let mut icons = IconLoader::new();
    let mut surf = ShmSurface::new_offscreen(1200, 700);

    // 1. Render expanded tree and select grandchild 1002 (child of 1001, child of 1000).
    let _ = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    ui.selected_proc_key = None;
    ui.selected_pid = Some(1002);
    let hits = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(ui.has_visible_selected_task());
    assert_eq!(ui.visible_selected_pid(), Some(1002));
    assert!(ui.is_pid_visible_in_rendered_rows(1002));
    assert!(hits.iter().any(|h| h.target == HitTarget::FooterAction));

    // 2. Collapse parent 1001 -> selection immediately moves to collapsed parent 1001.
    ui.toggle_proc_tree_collapse(1001);
    assert!(ui.collapsed_pids.contains(&1001));
    assert_eq!(ui.selected_pid, Some(1001));
    assert_eq!(ui.selected_proc_key, None);

    let hits_folded = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!ui.is_pid_visible_in_rendered_rows(1002), "hidden child 1002 must not be in rendered_rows");
    assert_eq!(ui.visible_selected_pid(), Some(1001));
    assert!(hits_folded.iter().any(|h| h.target == HitTarget::FooterAction));

    // 3. Even if selected_pid were forcefully left at hidden 1002, visible validation MUST reject it.
    ui.selected_pid = Some(1002);
    ui.selected_proc_key = None;
    assert!(!ui.has_visible_selected_task());
    assert_eq!(ui.visible_selected_pid(), None);
    assert!(!ui.is_pid_visible_in_rendered_rows(1002));

    // Next render reconciles stale hidden child back to visible parent 1001.
    let _ = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert_eq!(ui.selected_pid, Some(1001));

    // 4. Collapsing the whole group moves child selection to the ProcGroup row.
    ui.toggle_group_collapse("app:Chrome");
    assert_eq!(ui.selected_proc_key.as_deref(), Some("app:Chrome"));
    assert_eq!(ui.selected_pid, Some(1000));
    let _ = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!ui.is_pid_visible_in_rendered_rows(1001));
    assert!(!ui.is_pid_visible_in_rendered_rows(1002));
    assert_eq!(ui.visible_selected_pid(), Some(1000));

    // 5. Collapsing the Apps section clears selection and disables End task button.
    ui.toggle_section_collapse(ProcSection::Apps, &tel);
    assert_eq!(ui.selected_pid, None);
    assert_eq!(ui.selected_proc_key, None);
    let hits_sec_folded = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!ui.has_visible_selected_task());
    assert!(!hits_sec_folded.iter().any(|h| h.target == HitTarget::FooterAction));
}

#[test]
fn search_autoexpand_reveals_matches_inside_collapsed_sections() {
    let tel = mk_telemetry_with_chrome_tree();
    let cfg = TaskMgrConfig::default();
    let pal = TmPalette::for_mode(false);
    let mut ui = UiState {
        apps_expanded: false,
        bg_expanded: false,
        sys_expanded: false,
        ..UiState::default()
    };
    let mut text = TextEngine::new(None).unwrap();
    let mut icons = IconLoader::new();
    let mut surf = ShmSurface::new_offscreen(1200, 700);

    let hits_collapsed = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!hits_collapsed.iter().any(|h| matches!(h.target, HitTarget::ProcRow { .. } | HitTarget::DetailRow { .. })));

    ui.search_text = "renderer".to_string();
    let hits_search = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(
        hits_search.iter().any(|h| h.target == HitTarget::DetailRow { pid: 1002 }),
        "search must reveal matching process inside collapsed section"
    );
    assert!(!ui.apps_expanded, "auto-expand must not mutate user's section collapse state");

    ui.search_clear();
    let hits_cleared = render_frame_with(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, 1.0);
    assert!(!hits_cleared.iter().any(|h| h.target == HitTarget::DetailRow { pid: 1002 }));
}
