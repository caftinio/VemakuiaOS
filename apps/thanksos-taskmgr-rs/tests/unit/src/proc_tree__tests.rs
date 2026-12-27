// Tests moved from src/proc_tree.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mk_proc(pid: u32, ppid: u32, name: &str, cpu: f32, mem_kb: u64, rss_kb: u64) -> ProcEntry {
    ProcEntry {
        pid,
        ppid,
        name: name.to_string(),
        group_key: "app".to_string(),
        icon_key: "app".to_string(),
        cgroup_unit: String::new(),
        cmdline: format!("/usr/bin/{name}"),
        exe_path: format!("/usr/bin/{name}"),
        uid: 1000,
        user: "user".to_string(),
        status: "Running".to_string(),
        is_app: true,
        is_kthread: false,
        cpu_pct: cpu,
        mem_kb,
        rss_kb,
        rss_anon_kb: rss_kb,
        rss_shmem_kb: 0,
        vsize_kb: rss_kb * 2,
        disk_bps: 0.0,
        net_bps: 0.0,
        gpu_pct: 0.0,
        gpu_engine: String::new(),
        power_score: 0.0,
        power_trend_score: 0.0,
        threads: 1,
        nice: 0,
        start_ticks: 100,
        cpu_ticks: 10,
        priority: "Normal".to_string(),
    }
}

#[test]
fn builds_multiprocess_chromium_and_cargo_trees_with_subtree_aggregates() {
    // cargo (100) -> rustc (101) -> ld (103), build-script (102)
    let procs = vec![
        mk_proc(100, 1, "cargo", 1.5, 50_000, 60_000),
        mk_proc(101, 100, "rustc", 22.0, 400_000, 420_000),
        mk_proc(102, 100, "build-script", 2.5, 20_000, 25_000),
        mk_proc(103, 101, "ld", 6.0, 80_000, 90_000),
    ];

    let tree = ProcTree::build(&procs, SortCol::Cpu, false);
    assert_eq!(tree.roots.len(), 1);
    let root = &tree.nodes[tree.roots[0]];
    assert_eq!(root.proc.pid, 100);
    assert_eq!(root.descendant_count, 3);
    assert!((root.agg_cpu_pct - 32.0).abs() < 0.01);
    assert_eq!(root.agg_mem_kb, 550_000);
    assert_eq!(root.agg_rss_kb, 595_000);

    // Expanded flatten: root (depth 0), rustc (depth 1, sorted first by CPU desc), ld (depth 2), build-script (depth 1)
    let collapsed = HashSet::new();
    let rows = tree.flatten(&collapsed, "", false);
    let pids_depths: Vec<(u32, usize)> = rows.iter().map(|r| (r.proc.pid, r.depth)).collect();
    assert_eq!(pids_depths, vec![(100, 0), (101, 1), (103, 2), (102, 1)]);
    // rustc (101) is not last sibling (build-script follows), so ld (103) sees bit 1 set in ancestor_guides_mask!
    assert!(!rows[1].is_last_sibling);
    assert_ne!(rows[2].ancestor_guides_mask & (1u64 << 1), 0);
    assert!(rows[3].is_last_sibling);

    // Collapse rustc (101): ld (103) hidden, rustc displays aggregated CPU (22+6=28%) & RAM (400k+80k=480k)!
    let mut col = HashSet::new();
    col.insert(101);
    let rows_folded = tree.flatten(&col, "", false);
    let pids_folded: Vec<u32> = rows_folded.iter().map(|r| r.proc.pid).collect();
    assert_eq!(pids_folded, vec![100, 101, 102]);
    assert!(!rows_folded[1].expanded);
    assert_eq!(rows_folded[1].descendant_count, 1);
    assert!((rows_folded[1].display_cpu_pct - 28.0).abs() < 0.01);
    assert_eq!(rows_folded[1].display_mem_kb, 480_000);
    assert_eq!(rows_folded[1].display_rss_kb, 510_000);
}

#[test]
fn handles_cycles_self_loops_orphans_and_duplicate_pids_safely() {
    let procs = vec![
        // Self-cycle
        mk_proc(10, 10, "selfloop", 1.0, 1000, 1000),
        // 3-cycle: 20 -> 30 -> 40 -> 20
        mk_proc(20, 40, "cyc-a", 2.0, 2000, 2000),
        mk_proc(30, 20, "cyc-b", 3.0, 3000, 3000),
        mk_proc(40, 30, "cyc-c", 4.0, 4000, 4000),
        // Orphan whose ppid (9999) is missing
        mk_proc(50, 9999, "orphan", 5.0, 5000, 5000),
        // Duplicate PID (must be ignored safely)
        mk_proc(50, 1, "orphan-dup", 99.0, 99999, 99999),
    ];

    let tree = ProcTree::build(&procs, SortCol::Pid, true);
    assert_eq!(tree.nodes.len(), 5, "duplicate PID must be deduplicated");
    let rows = tree.flatten(&HashSet::new(), "", false);
    assert_eq!(rows.len(), 5, "every unique process must appear exactly once");
    // Lowest PID in the 3-cycle (20) becomes root of the broken cycle: 20 -> 30 -> 40
    let pos20 = rows.iter().position(|r| r.proc.pid == 20).unwrap();
    let pos30 = rows.iter().position(|r| r.proc.pid == 30).unwrap();
    let pos40 = rows.iter().position(|r| r.proc.pid == 40).unwrap();
    assert_eq!(rows[pos20].depth, 0);
    assert_eq!(rows[pos30].depth, 1);
    assert_eq!(rows[pos40].depth, 2);
    assert_eq!(rows[pos20].descendant_count, 2);
    // Orphan 50 is root at depth 0
    let pos50 = rows.iter().position(|r| r.proc.pid == 50).unwrap();
    assert_eq!(rows[pos50].depth, 0);
}

#[test]
fn search_filter_auto_expands_collapsed_subtrees_and_prunes_non_matches() {
    let mut renderer = mk_proc(203, 201, "chrome-renderer", 10.0, 100_000, 110_000);
    renderer.cmdline = "/opt/google/chrome/chrome --type=renderer --site=example".into();
    let procs = vec![
        mk_proc(200, 1, "chrome", 2.0, 50_000, 55_000),
        mk_proc(201, 200, "chrome-zygote", 0.5, 20_000, 22_000),
        mk_proc(202, 200, "chrome-gpu", 5.0, 80_000, 85_000),
        renderer,
    ];
    let tree = ProcTree::build(&procs, SortCol::Name, true);
    assert!(group_should_auto_expand(&procs, "renderer"));
    assert!(group_should_auto_expand(&procs, "203"));

    // User collapsed BOTH chrome (200) and zygote (201).
    let mut collapsed = HashSet::new();
    collapsed.insert(200);
    collapsed.insert(201);

    // Without search, only collapsed root 200 is shown.
    let r_normal = tree.flatten(&collapsed, "", false);
    assert_eq!(r_normal.len(), 1);
    assert_eq!(r_normal[0].proc.pid, 200);

    // Searching "renderer" auto-expands 200 -> 201 -> 203 and prunes non-matching gpu (202)!
    let r_search = tree.flatten(&collapsed, "renderer", false);
    let pids: Vec<u32> = r_search.iter().map(|r| r.proc.pid).collect();
    assert_eq!(pids, vec![200, 201, 203]);
    assert!(r_search[0].expanded);
    assert!(r_search[1].expanded);
    assert!(r_search[2].matched_search);
    // Collapsed set was NOT mutated -> clearing search immediately restores folded state!
    assert_eq!(tree.flatten(&collapsed, "", false).len(), 1);
}

#[test]
fn name_and_badge_layout_preserves_symmetric_padding_and_zero_clipping_in_narrow_panes() {
    // Wide pane: badge sits directly after name
    let wide = layout_name_and_badge(44, 300, 80, 24, 5, 6, 40);
    let (bx, bw) = wide.badge_rect.unwrap();
    assert_eq!(bx, 44 + 80 + 6);
    assert_eq!(bw, 24 + 10); // symmetric 5px left & right padding
    assert_eq!(wide.badge_text_x - bx, 5);
    assert_eq!((bx + bw) - (wide.badge_text_x + 24), 5);
    assert!(bx + bw <= 300);

    // Narrow pane: name elides cleanly, badge pinned inside cell with zero overflow
    let narrow = layout_name_and_badge(44, 160, 140, 24, 5, 6, 40);
    let (nbx, nbw) = narrow.badge_rect.unwrap();
    assert_eq!(nbx + nbw, 160, "badge right edge must never exceed max_x");
    assert!(narrow.name_max_x <= nbx - 6, "name must leave gap before badge");
    assert!(narrow.name_max_x >= 44 + 40);

    // Ultra-narrow pane (< min_name_w + gap + badge_w): drops badge gracefully, zero overflow
    let tiny = layout_name_and_badge(44, 90, 140, 24, 5, 6, 40);
    assert!(tiny.badge_rect.is_none());
    assert!(tiny.name_max_x <= 90);
}
