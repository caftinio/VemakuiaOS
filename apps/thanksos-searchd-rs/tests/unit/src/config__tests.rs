// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_glob_and_classification() {
    assert!(glob_match("*.tmp", "foo.tmp"));
    assert!(!glob_match("*.tmp", "foo.txt"));
    assert!(glob_match(".Trash-*", ".Trash-1000"));
    assert!(glob_match("core.[0-9]*", "core.12345"));
    assert!(!glob_match("core.[0-9]*", "core.abc"));
    assert!(path_glob_match("/a/*/c", "/a/b/c"));
    assert!(!path_glob_match("/a/*/c", "/a/b/d/c"));
    assert_eq!(classify_kind("report.pdf", false), K_DOC);
    assert_eq!(classify_kind("page.html", false), K_DOC);
    assert_eq!(classify_kind("photo.png", false), K_PICTURE);
    assert_eq!(classify_kind("main.rs", false), K_CODE);
    assert_eq!(classify_kind("docs", true), K_FOLDER);
    assert!(is_secret_name("id_ed25519"));
    assert!(is_secret_name("server.pem"));
    assert!(is_secret_name("мої_паролі.txt"));
    assert!(is_secret_name("recovery_codes.txt"));
    assert!(is_secret_name(".envrc"));
    assert!(is_secret_name("prod.env"));
    assert!(is_secret_name(".env.production"));
    assert!(!is_secret_name("notes.txt"));
}

#[test]
fn test_secret_scrubbing_and_lastgood() {
    assert!(scrub_content("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n").is_none());
    let scrubbed = scrub_content(
        "Normal text\npassword = supersecret123\nDB_PASS=dbsecret99\nMYSQL_PWD=mysqlsecret88\nghp_1234567890abcdef1234567890abcdef1234\n",
    )
    .expect("normal doc");
    assert!(scrubbed.contains("Normal text"));
    assert!(!scrubbed.contains("supersecret123"));
    assert!(!scrubbed.contains("dbsecret99"));
    assert!(!scrubbed.contains("mysqlsecret88"));
    assert!(!scrubbed.contains("ghp_1234567890"));

    // Corrupt config.json falls back to .lastgood
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-cfg-lg-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let cfg_file = dir.join("config.json");
    let _ = fs::write(&cfg_file, r#"{"results":{"per_group":9},"exclude_names":["custom_skip"]}"#);
    let c1 = SearchConfig::load(&cfg_file);
    assert_eq!(c1.per_group, 9);
    assert!(c1.exclude_names.iter().any(|n| n == "custom_skip"));
    assert!(c1.exclude_names.iter().any(|n| n == ".git"));
    assert!(c1.last_error.is_none());

    // Now corrupt config.json
    let _ = fs::write(&cfg_file, "{ broken json !!!");
    let c2 = SearchConfig::load(&cfg_file);
    assert!(c2.last_error.is_some());
    assert_eq!(c2.per_group, 9);
    assert!(c2.exclude_names.iter().any(|n| n == "custom_skip"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_backup_dir_and_home_subtree_secret_exclusions() {
    let cfg = SearchConfig::default();
    let spaths = SearchPaths::resolve();
    let ex = Excluder::from_config(&cfg, &spaths);
    assert!(ex.skip_name("THANKSOS Backup", true));
    let home = paths::home_dir().to_string_lossy().into_owned();
    assert!(ex.skip_path(&format!("{home}/.config/thanksos/actioncenter/home-assistant.json"), &home));
    assert!(ex.skip_path(&format!("{home}/.local/share/thanksos/eventviewer/events.db"), &home));
    // Inside an external drive backup snapshot under `/home/...`
    let usb = "/run/media/user/USB";
    assert!(ex.skip_path(
        "/run/media/user/USB/snap-2026/home/.config/thanksos/actioncenter/home-assistant.json",
        usb
    ));
    assert!(ex.skip_path(
        "/run/media/user/USB/snap-2026/home/.config/thanksos/taskbar/calendars.json",
        usb
    ));
    assert!(ex.skip_path(
        "/run/media/user/USB/snap-2026/home/.local/share/thanksos/eventviewer/cache.db",
        usb
    ));
    assert!(!ex.skip_path("/run/media/user/USB/snap-2026/home/Documents/report.txt", usb));
}

#[test]
fn test_root_selection_rejects_pseudo_and_gates_network_roots() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-roots-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for d in ["local", "share", "fakeproc", "media/USB", "media/NAS"] {
        fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::os::unix::fs::symlink(dir.join("share"), dir.join("link_to_share")).unwrap();
    let d = dir.to_string_lossy().into_owned();
    // Synthetic mount table: `share` and `media/NAS` are network, `fakeproc` is procfs.
    let table = MountTable::parse(&format!(
        "1 0 8:1 / / rw - ext4 /dev/root rw\n\
         2 1 0:40 / {d}/share rw - cifs //h/s rw\n\
         3 1 0:41 / {d}/fakeproc rw - proc proc rw\n\
         4 1 0:42 / {d}/media/NAS rw - nfs4 h:/x rw\n"
    ));
    let mut cfg = SearchConfig {
        locations: vec![
            format!("{d}/local"),
            format!("{d}/share"),
            format!("{d}/link_to_share"),
            format!("{d}/fakeproc"),
            "/proc".into(),
            "/sys/kernel".into(),
            "/run".into(),
            format!("{d}/media/*"),
            format!("{d}/missing"),
        ],
        ..SearchConfig::default()
    };
    assert!(!cfg.network_roots_enabled());
    let sel = cfg.resolve_roots_with(&table);
    let roots: Vec<String> = sel.roots.iter().map(|r| r.path.to_string_lossy().into_owned()).collect();
    assert_eq!(roots, vec![format!("{d}/local"), format!("{d}/media/USB")]);
    assert!(sel.roots.iter().all(|r| !r.network));
    let skipped = |p: &str| sel.skipped.iter().find(|(s, _)| s == p).map(|(_, why)| *why);
    assert_eq!(skipped(&format!("{d}/share")), Some("network location (network.index is off)"));
    assert_eq!(skipped(&format!("{d}/link_to_share")), Some("network location (network.index is off)"));
    assert_eq!(skipped(&format!("{d}/media/NAS")), Some("network location (network.index is off)"));
    assert_eq!(skipped(&format!("{d}/fakeproc")), Some("system filesystem"));
    assert_eq!(skipped("/proc"), Some("system filesystem"));
    assert_eq!(skipped("/sys/kernel"), Some("system filesystem"));
    assert_eq!(skipped("/run"), Some("system filesystem"));
    assert_eq!(skipped(&format!("{d}/missing")), None);

    // Opt in: the share becomes a network root (probed on a helper thread); the symlink
    // to it stays out because a root itself must not be a symlink.
    cfg.apply_json(&json!({"network": {"index": true, "probe_timeout_ms": 2000}}));
    assert!(cfg.network_roots_enabled());
    let sel = cfg.resolve_roots_with(&table);
    let share = sel.roots.iter().find(|r| r.path == dir.join("share")).expect("share root");
    assert!(share.network);
    assert_eq!(share.fstype, "cifs");
    assert!(sel.roots.iter().any(|r| r.path == dir.join("media/NAS") && r.network));
    assert!(!sel.roots.iter().any(|r| r.path == dir.join("link_to_share")));
    assert!(!sel.roots.iter().any(|r| r.path == dir.join("fakeproc")));

    // An older config that asked for network content counts as the opt-in.
    let legacy = SearchConfig {
        content_network: true,
        ..SearchConfig::default()
    };
    assert!(legacy.network_roots_enabled());
    let mut explicit_off = legacy.clone();
    explicit_off.apply_json(&json!({"network": {"index": false}}));
    assert!(!explicit_off.network_roots_enabled());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_watch_and_index_budgets_scale_with_ram() {
    assert_eq!(parse_mem_total_kb("MemTotal:        3906250 kB\nMemFree: 1 kB\n"), Some(3_906_250));
    assert_eq!(parse_mem_total_kb("nothing here"), None);

    // 4 GB laptop: ~19.5k watches, far below the old min(300k, 80 % of the kernel limit).
    let small = watch_budget_for(300_000, 524_288, Some(3_906_250));
    assert!((15_000..=20_000).contains(&small), "small={small}");
    // 64 GB desktop: the per-user share (half of the kernel limit) is the cap.
    assert_eq!(watch_budget_for(300_000, 560_121, Some(65_764_128)), 280_060);
    // Low kernel limit always leaves half for other programs.
    assert_eq!(watch_budget_for(300_000, 8192, Some(65_764_128)), 4096);
    // Explicit smaller setting wins; unknown RAM falls back to the other caps.
    assert_eq!(watch_budget_for(1000, 524_288, None), 1000);

    assert_eq!(index_budget_for(true, None, Some(3_906_250)), 3_906_250 * 1024 / 32);
    assert_eq!(index_budget_for(true, None, Some(65_764_128)), 192 * MIB);
    assert_eq!(index_budget_for(true, None, Some(512_000)), 48 * MIB);
    assert_eq!(index_budget_for(false, None, Some(65_764_128)), 1024 * MIB);
    assert_eq!(index_budget_for(false, None, Some(3_906_250)), 3_906_250 * 1024 / 8);
    assert_eq!(index_budget_for(false, None, None), 512 * MIB);
    assert_eq!(index_budget_for(false, Some(64), Some(65_764_128)), 64 * MIB);
    assert_eq!(index_budget_for(true, Some(1), None), 16 * MIB);

    let mut cfg = SearchConfig::default();
    cfg.apply_json(&json!({"memory_budget_mb": 80}));
    assert_eq!(cfg.index_byte_budget(), 80 * MIB);
}

#[test]
fn test_pause_policy_defaults_and_json_parsing() {
    let def = SearchConfig::default();
    assert!(def.pause_fullscreen);
    assert_eq!(def.pause_cpu_percent, 50);

    let mut cfg = SearchConfig::default();
    cfg.apply_json(&serde_json::json!({
        "pause": {
            "fullscreen": false,
            "cpu_percent": 75
        }
    }));
    assert!(!cfg.pause_fullscreen);
    assert_eq!(cfg.pause_cpu_percent, 75);

    // Values above 100 clamp cleanly to 100; 0 disables CPU threshold pause.
    cfg.apply_json(&serde_json::json!({"pause": {"cpu_percent": 250}}));
    assert_eq!(cfg.pause_cpu_percent, 100);
    cfg.apply_json(&serde_json::json!({"pause": {"cpu_percent": 0}}));
    assert_eq!(cfg.pause_cpu_percent, 0);
}
