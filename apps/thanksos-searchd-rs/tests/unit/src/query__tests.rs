// Tests moved from src/query.rs (module `tests`). Compiled only in test builds.
use super::*;

fn find_limits(results: usize, scanned: usize, bytes: usize) -> FindLimits {
    FindLimits {
        max_results: results,
        max_scanned: scanned,
        max_bytes: bytes,
        deadline: Instant::now() + std::time::Duration::from_secs(30),
    }
}

#[test]
fn test_find_is_bounded_by_results_scan_bytes_and_time() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-find-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("deep/er")).unwrap();
    for i in 0..300 {
        fs::write(dir.join(format!("deep/er/findme_{i:03}.txt")), "x").unwrap();
    }
    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_enabled: false,
        ..SearchConfig::default()
    };
    let excluder = crate::config::Excluder::from_config(&cfg, &crate::config::SearchPaths::resolve());
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);
    let base = dir.to_string_lossy().into_owned();

    let all = execute_find(&idx, "findme", &base, false, false, &find_limits(20_000, 1 << 20, 16 << 20)).unwrap();
    assert_eq!(all.items.len(), 300);
    assert_eq!(all.truncated, None);
    assert_eq!(all.bytes, all.items.iter().map(|i| i.len() + 1).sum::<usize>());
    let first: Value = serde_json::from_str(&all.items[0]).unwrap();
    assert!(first["name"].as_str().unwrap().starts_with("findme_"));

    let few = execute_find(&idx, "findme", &base, false, false, &find_limits(25, 1 << 20, 16 << 20)).unwrap();
    assert_eq!(few.items.len(), 25);
    assert_eq!(few.truncated, Some("limit"));

    let scan = execute_find(&idx, "nothing_matches", &base, false, false, &find_limits(100, 50, 16 << 20)).unwrap();
    assert!(scan.items.is_empty());
    assert_eq!(scan.truncated, Some("scan_limit"));
    assert!(scan.scanned <= 51);

    let one = all.items[0].len() + 1;
    let bytes = execute_find(&idx, "findme", &base, false, false, &find_limits(20_000, 1 << 20, one * 10)).unwrap();
    assert!(bytes.items.len() <= 10 && bytes.items.len() >= 9);
    assert!(bytes.bytes <= one * 10);
    assert_eq!(bytes.truncated, Some("byte_limit"));

    let expired = FindLimits {
        deadline: Instant::now(),
        ..find_limits(20_000, 1 << 20, 16 << 20)
    };
    // The clock is read every 1024 visited entries: a big walk stops at the deadline.
    let mut big = SearchIndex::new();
    for i in 0..1200 {
        fs::write(dir.join(format!("deep/bulk_{i:04}.dat")), "").unwrap();
    }
    big.full_build(&cfg, &excluder);
    let late = execute_find(&big, "no_such_name", &base, false, false, &expired).unwrap();
    assert_eq!(late.truncated, Some("time_limit"));

    assert!(execute_find(&idx, "x", "/definitely/not/indexed", false, false, &expired).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_path_completion_reads_a_bounded_number_of_names() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-complete-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for i in 0..(MAX_COMPLETION_MATCHES + 150) {
        fs::write(dir.join(format!("Match_{i:05}")), "").unwrap();
    }
    for i in 0..20 {
        fs::write(dir.join(format!("other_{i}")), "").unwrap();
    }
    fs::write(dir.join(".hidden_match"), "").unwrap();

    let names = completion_names(&dir, "match_");
    assert_eq!(names.len(), MAX_COMPLETION_MATCHES, "matches are capped before sorting");
    assert!(names.windows(2).all(|w| w[0].to_lowercase() <= w[1].to_lowercase()));
    assert!(names.iter().all(|n| n.starts_with("Match_")));
    assert_eq!(completion_names(&dir, "other_").len(), 20);
    assert_eq!(completion_names(&dir, ".hidden").len(), 1);
    assert!(completion_names(&dir, "").iter().all(|n| !n.starts_with('.')));
    assert!(completion_names(&dir.join("missing"), "").is_empty());

    // A local symlink to a folder is a folder; a link into a network mount is not stat'ed.
    std::os::unix::fs::symlink(&dir, dir.join("self_link")).unwrap();
    let st = fs::symlink_metadata(dir.join("self_link")).unwrap();
    let local = MountTable::parse("1 0 8:1 / / rw - ext4 /dev/root rw\n");
    assert!(is_dir_local_only(&dir.join("self_link"), &st, &local));
    let d = dir.to_string_lossy();
    let remote = MountTable::parse(&format!(
        "1 0 8:1 / / rw - ext4 /dev/root rw\n2 1 0:9 / {d} rw - cifs //h/s rw\n"
    ));
    assert!(!is_dir_local_only(&dir.join("self_link"), &st, &remote));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_url_detection() {
    assert!(looks_like_url("example.com"));
    assert!(looks_like_url("https://thanksos.dev/docs"));
    assert!(!looks_like_url("hello world"));
}

#[test]
fn test_power_palette_integration_in_execute_search() {
    let idx = SearchIndex::new();
    let cat = Catalog::load();
    let tmp_db = std::env::temp_dir().join(format!(
        "thanksos-query-power-test-{}.json",
        std::process::id()
    ));
    let usage = UsageStore::load(tmp_db.clone());
    let cfg = SearchConfig::default();

    // Data rate conversion hits best match with DATA RATE badge
    let r_rate = execute_search(&idx, &cat, &usage, &cfg, "1000 mbps to mb/s", "all", None, None, false, None);
    assert_eq!(r_rate.response["best"]["type"], "calc");
    assert_eq!(r_rate.response["best"]["value"], "125 MB/s");
    assert_eq!(r_rate.response["best"]["badge"], "DATA RATE");

    // Color inspector hits best match with RGB + HSL + WCAG metadata
    let r_col = execute_search(&idx, &cat, &usage, &cfg, "#FAF5EB", "all", None, None, false, None);
    assert_eq!(r_col.response["best"]["type"], "color");
    assert_eq!(r_col.response["best"]["name"], "#FAF5EB");
    assert_eq!(r_col.response["best"]["color_rgb"], json!([250, 245, 235]));

    // 1-line commands rank exact preset as best match, zero Russian results
    let r_th = execute_search(&idx, &cat, &usage, &cfg, "theme warm cream", "all", None, None, false, None);
    assert_eq!(r_th.response["best"]["type"], "command");
    assert_eq!(r_th.response["best"]["cmd_kind"], "theme");
    assert_eq!(r_th.response["best"]["cmd_target"], "warm-cream");

    let r_ru = execute_search(&idx, &cat, &usage, &cfg, "lang russian", "all", None, None, false, None);
    assert_ne!(r_ru.response["best"]["type"], "command");

    let _ = std::fs::remove_file(tmp_db);
}

#[test]
fn test_extract_snippet_with_expanding_unicode_never_panics() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-query-unicode-snip-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("istanbul.txt");
    // U+0130 ('İ') expands to two chars ("i\u{307}") on .to_lowercase(), shifting lower_chars.
    let mut body = "İstanbul ".repeat(40);
    body.push_str("needle target phrase at the tail");
    std::fs::write(&file, &body).unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = crate::config::SearchPaths::resolve();
    let excluder = crate::config::Excluder::from_config(&cfg, &spaths);
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);

    let lines = extract_snippet(&idx, &cfg, &file.to_string_lossy(), "needle");
    assert!(!lines.is_empty());
    assert!(lines.iter().any(|l| l.contains("needle")));

    let _ = std::fs::remove_dir_all(&dir);
}

fn mk_test_catalog_item(
    item_type: &str,
    key: &str,
    name: &str,
    argv: &[&str],
    kws: &[&str],
) -> CatalogItem {
    let nfold = fold(name);
    let words = split_words(name);
    let kfold: Vec<String> = kws.iter().map(|k| fold(k)).collect();
    let mut kwords = Vec::new();
    for k in kws {
        kwords.extend(split_words(k));
    }
    CatalogItem {
        item_type: item_type.into(),
        key: key.into(),
        name: name.into(),
        nfold,
        words,
        generic: String::new(),
        comment: String::new(),
        kfold,
        kwords,
        argv: argv.iter().map(|s| (*s).to_string()).collect(),
        icon: String::new(),
        desktop: format!("/usr/share/applications/{}.desktop", key.split_once(':').map(|(_, r)| r).unwrap_or(key)),
        terminal: false,
        actions: Vec::new(),
    }
}

#[test]
fn test_core_tool_ranking_math_noise_suppression_settings_tab_and_desktop_dedup() {
    let idx = SearchIndex::new();
    let mut cat = Catalog::default();
    let items = vec![
        mk_test_catalog_item(
            "app",
            "app:thanksos-services.desktop",
            "Services",
            &["thanksos-services"],
            &["services", "daemons"],
        ),
        mk_test_catalog_item(
            "app",
            "app:thanksos-taskmgr.desktop",
            "Task Manager",
            &["thanksos-taskmgr"],
            &["task", "taskmgr", "processes"],
        ),
        mk_test_catalog_item(
            "setting",
            "set:page:taskbar",
            "Taskbar",
            &["thanksos-settings", "--page", "taskbar"],
            &["taskbar", "panel"],
        ),
        mk_test_catalog_item(
            "app",
            "app:thanksos-settings.desktop",
            "Settings",
            &["thanksos-settings"],
            &["settings", "preferences", "control panel"],
        ),
        mk_test_catalog_item(
            "app",
            "app:dota2.desktop",
            "Dota 2",
            &["steam", "steam://rungameid/570"],
            &["game", "dota"],
        ),
        mk_test_catalog_item(
            "app",
            "app:cs2.desktop",
            "CS2",
            &["steam", "steam://rungameid/730"],
            &["counter strike"],
        ),
    ];
    for (i, it) in items.iter().enumerate() {
        cat.by_key.insert(it.key.clone(), i);
    }
    cat.items = items;

    let tmp_db = std::env::temp_dir().join(format!(
        "thanksos-query-ranking-test-{}.json",
        std::process::id()
    ));
    let usage = UsageStore::load(tmp_db.clone());
    let cfg = SearchConfig::default();

    // 1. "task" ranks Task Manager #1 ahead of Task Scheduler and Taskbar!
    let r_task = execute_search(&idx, &cat, &usage, &cfg, "task", "all", None, None, false, None);
    assert_eq!(r_task.response["best"]["name"], "Task Manager");
    assert_eq!(r_task.response["best"]["key"], "app:thanksos-taskmgr.desktop");

    // 2. "2+2" returns calc "= 4" and NEVER matches "Dota 2" or "CS2"!
    let r_math = execute_search(&idx, &cat, &usage, &cfg, "2+2", "all", None, None, false, None);
    assert_eq!(r_math.response["best"]["type"], "calc");
    assert_eq!(r_math.response["best"]["value"], "4");
    let groups = r_math.response["groups"].as_array().unwrap();
    for g in groups {
        for it in g["items"].as_array().unwrap() {
            let nm = it["name"].as_str().unwrap_or("");
            assert_ne!(nm, "Dota 2", "2+2 must not match Dota 2");
            assert_ne!(nm, "CS2", "2+2 must not match CS2");
        }
    }

    // 3. Settings tab includes thanksos-settings!
    let r_set = execute_search(&idx, &cat, &usage, &cfg, "settings", "settings", None, None, false, None);
    let set_items = r_set.response["items"].as_array().unwrap();
    assert!(
        set_items.iter().any(|it| it["key"] == "app:thanksos-settings.desktop"),
        "settings tab must include thanksos-settings, got {set_items:?}"
    );

    // 4. Duplicate ~/Desktop/*.desktop file matching catalog app is suppressed; non-matching custom shortcut kept!
    let mut dfiles = HashSet::new();
    dfiles.insert("thanksos-taskmgr.desktop".to_string());
    let mut nfolds = HashSet::new();
    nfolds.insert("task manager".to_string());
    assert!(is_desktop_catalog_duplicate(
        "/home/testuser/Desktop/Task Manager.desktop",
        "Task Manager.desktop",
        "/home/testuser/Desktop/",
        &dfiles,
        &nfolds,
    ));
    assert!(is_desktop_catalog_duplicate(
        "/home/testuser/Desktop/thanksos-taskmgr.desktop",
        "thanksos-taskmgr.desktop",
        "/home/testuser/Desktop/",
        &dfiles,
        &nfolds,
    ));
    assert!(!is_desktop_catalog_duplicate(
        "/home/testuser/Desktop/Custom Script.desktop",
        "Custom Script.desktop",
        "/home/testuser/Desktop/",
        &dfiles,
        &nfolds,
    ));
    assert!(!is_desktop_catalog_duplicate(
        "/home/testuser/Documents/Task Manager.desktop",
        "Task Manager.desktop",
        "/home/testuser/Desktop/",
        &dfiles,
        &nfolds,
    ));

    let _ = std::fs::remove_file(tmp_db);
}
