// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_format_helpers() {
    assert_eq!(fmt_size(45), "45 bytes");
    assert_eq!(fmt_size(2048), "2.0 KB");
    assert_eq!(fmt_thousands(14820), "14\u{00a0}820");
    assert_eq!(file_type_name("Project Plan.txt"), "Text Document");
    assert_eq!(file_type_name("Quarterly Report.md"), "Markdown Document");
    assert_eq!(file_type_name("photo.png"), "PNG Image");
}

#[test]
fn test_build_rows_home_and_query() {
    let home = HomeResponse {
        apps: vec![SearchItem {
            item_type: "app".into(),
            key: "app:terminal".into(),
            name: "Terminal".into(),
            sub: String::new(),
            icon: "thanksos-terminal".into(),
            path: String::new(),
            dir: String::new(),
            kind: String::new(),
            cat: "apps".into(),
            size: 0,
            mtime: 0,
            match_how: String::new(),
            content: false,
            network: false,
            url: String::new(),
            value: String::new(),
            desktop: String::new(),
            terminal: false,
            install: false,
            argv: vec!["thanksos-terminal".into()],
            actions: Vec::new(),
            ..Default::default()
        }],
        recent: Vec::new(),
        searches: vec!["display".into()],
    };
    let (rows, h) = build_rows("", 0, LayoutMode::Full, FULL_METRICS, 371, Some(&home), None, "");
    assert!(h > 100);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, RowKind::Header);
    assert_eq!(rows[1].kind, RowKind::Tiles);
}

#[test]
fn test_build_rows_never_lists_best_match_twice() {
    let folder = SearchItem::from_json(&serde_json::json!({
        "type": "folder", "key": "file:/h/Documents", "name": "Documents",
        "path": "/h/Documents", "dir": "/h", "cat": "folders"
    }))
    .unwrap();
    let other = SearchItem::from_json(&serde_json::json!({
        "type": "folder", "key": "file:/h/Docs old", "name": "Docs old",
        "path": "/h/Docs old", "dir": "/h", "cat": "folders"
    }))
    .unwrap();
    let web = SearchItem::from_json(&serde_json::json!({
        "type": "web", "key": "web:~/Documents", "name": "~/Documents", "cat": "web"
    }))
    .unwrap();
    let mk = |items: Vec<SearchItem>, more: usize| SearchGroup {
        cat: "folders".into(),
        title: "Folders".into(),
        items,
        more,
    };
    let res = SearchResponse {
        best: Some(folder.clone()),
        groups: vec![
            mk(vec![folder.clone()], 0),
            SearchGroup { cat: "web".into(), title: "Search the web".into(), items: vec![web], more: 0 },
        ],
        ..Default::default()
    };
    let (rows, _) = build_rows("~/Documents", 0, LayoutMode::Full, FULL_METRICS, 371, None, Some(&res), "");
    let keys: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.item.as_ref().map(|i| i.key.as_str()))
        .collect();
    assert_eq!(keys, vec!["file:/h/Documents", "web:~/Documents"]);
    // The emptied "Folders" group drops its header too
    let heads: Vec<&str> = rows
        .iter()
        .filter(|r| r.kind == RowKind::Header)
        .map(|r| r.title.as_str())
        .collect();
    assert_eq!(heads, vec!["Best match", "Search the web"]);

    // Group keeps its other items, and the "(N+)" count excludes the duplicate
    let res = SearchResponse {
        best: Some(folder.clone()),
        groups: vec![mk(vec![folder, other], 3)],
        ..Default::default()
    };
    let (rows, _) = build_rows("doc", 0, LayoutMode::Full, FULL_METRICS, 371, None, Some(&res), "");
    let keys: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.item.as_ref().map(|i| i.key.as_str()))
        .collect();
    assert_eq!(keys, vec!["file:/h/Documents", "file:/h/Docs old"]);
    assert!(rows.iter().any(|r| r.kind == RowKind::Header && r.title == "Folders (4+)"));
}

#[test]
fn test_app_actions_include_shortcut_location_uninstall_and_create_shortcut_in_temp_dir() {
    let base = env::temp_dir().join(format!(
        "thanksos-search-ui-shortcut-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let desktop_dir = base.join("Desktop");
    let src_desktop = base.join("demo-app.desktop");
    fs::create_dir_all(&base).unwrap();
    let src_body =
        "[Desktop Entry]\nType=Application\nName=Demo App\nExec=/usr/bin/demo-app %u\nIcon=demo-app\n";
    fs::write(&src_desktop, src_body).unwrap();

    let item = SearchItem {
        item_type: "app".into(),
        key: "app:demo-app".into(),
        name: "Demo App".into(),
        sub: String::new(),
        icon: "demo-app".into(),
        path: String::new(),
        dir: String::new(),
        kind: String::new(),
        cat: "apps".into(),
        size: 0,
        mtime: 0,
        match_how: String::new(),
        content: false,
        network: false,
        url: String::new(),
        value: String::new(),
        desktop: src_desktop.to_string_lossy().into_owned(),
        terminal: false,
        install: false,
        argv: vec!["/usr/bin/demo-app".into()],
        actions: Vec::new(),
        ..Default::default()
    };

    let acts = build_actions(Some(&item), None);
    assert!(acts
        .iter()
        .any(|a| a.id == "desktop_shortcut" && a.label == "Create Desktop Shortcut"));
    assert!(acts
        .iter()
        .any(|a| a.id == "location" && a.label == "Open File Location"));
    assert!(acts
        .iter()
        .any(|a| a.id == "uninstall" && a.label == "Uninstall"));

    // Dry-run launcher records expected commands without spawning real processes
    let mut launcher = Launcher::new(true);
    assert!(launcher.show_in_folder(&item.desktop));
    assert!(!launcher.uninstall_app(&item));
    assert!(launcher.create_desktop_shortcut(&item));
    assert_eq!(
        launcher.launched[0],
        vec![
            "thanksos-explorer".to_string(),
            "--select".to_string(),
            item.desktop.clone(),
        ]
    );
    assert_eq!(
        launcher.launched[1],
        vec![
            "create-desktop-shortcut".to_string(),
            "Demo App".to_string(),
        ]
    );

    // 1. Copy existing .desktop file into Desktop/<AppName>.desktop with mode 0o755
    let copied = create_desktop_shortcut_in_dir(&desktop_dir, &item).unwrap();
    assert_eq!(copied, desktop_dir.join("Demo App.desktop"));
    assert_eq!(fs::read_to_string(&copied).unwrap(), src_body);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&copied).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    // 2. Generate valid .desktop entry when item.desktop is missing
    let mut gen_item = item.clone();
    gen_item.name = "Generated App".into();
    gen_item.desktop.clear();
    gen_item.argv = vec!["/opt/my app/run".into(), "--flag".into()];
    gen_item.terminal = true;
    let generated = create_desktop_shortcut_in_dir(&desktop_dir, &gen_item).unwrap();
    assert_eq!(generated, desktop_dir.join("Generated App.desktop"));
    let gen_body = fs::read_to_string(&generated).unwrap();
    assert!(gen_body.contains("[Desktop Entry]"));
    assert!(gen_body.contains("Type=Application"));
    assert!(gen_body.contains("Name=Generated App"));
    assert!(gen_body.contains("Exec=\"/opt/my app/run\" --flag"));
    assert!(gen_body.contains("Terminal=true"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&generated).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    let _ = fs::remove_dir_all(&base);
}

#[ignore = "locale pack cut"]
#[test]
fn test_power_palette_actions_unit_color_and_commands() {
    // Unit conversion keeps primary copy result + copy number alt
    let unit_p = crate::power_cmd::evaluate_unit_conversion("64 gb to mib").unwrap();
    let unit_it = SearchItem::from_palette(&unit_p);
    assert_eq!(type_name(&unit_it), "Unit Converter (MiB)");
    let unit_acts: Vec<String> = build_actions(Some(&unit_it), None)
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(unit_acts, vec!["copy", "copy_alt"]);

    // Color swatch provides HEX, RGB, and HSL copy actions
    let col_p = crate::power_cmd::evaluate_color_inspector("rgb(0, 120, 215)").unwrap();
    let col_it = SearchItem::from_palette(&col_p);
    assert_eq!(type_name(&col_it), "Color Swatch");
    let col_acts: Vec<String> = build_actions(Some(&col_it), None)
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(col_acts, vec!["copy", "copy_alt", "copy_third"]);

    // Theme / Lang / Wallpaper commands expose 1-keypress apply + settings
    let cmds = crate::power_cmd::evaluate_os_commands("theme warm cream");
    let th_it = SearchItem::from_palette(&cmds[0]);
    assert_eq!(type_name(&th_it), "Theme Preset");
    let th_acts: Vec<String> = build_actions(Some(&th_it), None)
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(th_acts, vec!["apply", "open_settings"]);

    let mut launcher = Launcher::new(true);
    assert!(launcher.execute_power("theme", "warm-cream"));
    assert!(launcher.execute_power("lang", "uk"));
    assert!(launcher.execute_power("wallpaper", "borealis"));
    assert_eq!(launcher.launched.len(), 3);
    assert_eq!(
        launcher.launched[0],
        vec!["power-cmd".to_string(), "theme".into(), "warm-cream".into()]
    );
}
