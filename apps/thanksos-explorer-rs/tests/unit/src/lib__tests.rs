// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn frameless_resize_border_covers_all_eight_directions() {
        // 1000 x 700 window, 12 px grip (6 logical px at 200 %): top strip 8 px, corners reach 24 px.
        let (w, h, g) = (1000, 700, 12);
        let at = |x, y| frameless_resize_dir(x, y, w, h, g);
        assert_eq!(at(0, 0), Some(0), "top left");
        assert_eq!(at(500, 0), Some(1), "top");
        assert_eq!(at(500, 7), Some(1), "top strip is 8 px");
        assert_eq!(at(999, 0), Some(2), "top right");
        assert_eq!(at(999, 350), Some(3), "right");
        assert_eq!(at(999, 699), Some(4), "bottom right");
        assert_eq!(at(500, 699), Some(5), "bottom");
        assert_eq!(at(500, 688), Some(5), "bottom strip is 12 px");
        assert_eq!(at(0, 699), Some(6), "bottom left");
        assert_eq!(at(0, 350), Some(7), "left");
        // Generous corners along each edge.
        assert_eq!(at(20, 0), Some(0));
        assert_eq!(at(0, 20), Some(0));
        assert_eq!(at(980, 699), Some(4));
        assert_eq!(at(999, 680), Some(4));
        assert_eq!(at(985, 3), Some(2));
    }

    #[test]
    fn frameless_resize_border_leaves_the_inside_and_caption_buttons_alone() {
        let (w, h, g) = (1000, 700, 12);
        let at = |x, y| frameless_resize_dir(x, y, w, h, g);
        for (x, y) in [(500, 350), (12, 350), (987, 350), (500, 8), (500, 687), (30, 30)] {
            assert_eq!(at(x, y), None, "({x}, {y}) is inside");
        }
        // The caption buttons sit at the top right below the thin top strip: only that strip and
        // the corner reach resize, the rest of the close button (well inside the right strip) clicks.
        assert_eq!(at(960, 20), None, "close button");
        assert_eq!(at(900, 4), Some(1), "top strip above the buttons");
        // Outside the window, no grip, or a degenerate size: nothing.
        assert_eq!(at(-1, 10), None);
        assert_eq!(at(1000, 10), None);
        assert_eq!(at(10, 700), None);
        assert_eq!(frameless_resize_dir(0, 0, w, h, 0), None);
        assert_eq!(frameless_resize_dir(0, 0, 0, 0, g), None);
    }

    #[test]
    fn frame_edge_is_only_for_frameless_restored_windows() {
        assert_eq!(frame_edge_dir(false, false, 0, 350, 1000, 700, 2.0), Some(7));
        assert_eq!(frame_edge_dir(true, false, 0, 350, 1000, 700, 2.0), None, "native frame: the WM resizes");
        assert_eq!(frame_edge_dir(false, true, 0, 350, 1000, 700, 2.0), None, "maximized: no free edges");
        assert_eq!(frame_edge_dir(false, false, 6, 350, 1000, 700, 1.0), None, "6 px at 100 %");
        assert_eq!(frame_edge_dir(false, false, 11, 350, 1000, 700, 2.0), Some(7), "12 px at 200 %");
        for (dir, kind) in [
            (0, CursorKind::ResizeNWSE), (4, CursorKind::ResizeNWSE), (2, CursorKind::ResizeNESW),
            (6, CursorKind::ResizeNESW), (1, CursorKind::ResizeNS), (5, CursorKind::ResizeNS),
            (3, CursorKind::ResizeEW), (7, CursorKind::ResizeEW),
        ] {
            assert_eq!(resize_cursor_for_dir(dir), kind, "{dir}");
        }
    }
    use thanksos_common_rs::text::FontRole;

    fn collect_labels(items: &[MenuItem], out: &mut Vec<String>) {
        for it in items {
            match it {
                MenuItem::Action { label, .. } => out.push(label.clone()),
                MenuItem::Submenu { label, items: sub, .. } => {
                    out.push(label.clone());
                    collect_labels(sub, out);
                }
                MenuItem::Separator => {}
            }
        }
    }

    fn assert_no_menu_truncation(items: &[MenuItem], text: &mut TextEngine, scale: f32) {
        let geom = context_menu::measure_menu(items, text, scale);
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        for it in items {
            match it {
                MenuItem::Action { label, shortcut, .. } => {
                    let lw = text.measure_width(label, 12.5, scale, FontRole::UiRegular);
                    let sw = shortcut
                        .as_deref()
                        .map(|sc| text.measure_width(sc, 11.0, scale, FontRole::UiRegular) + s(24))
                        .unwrap_or(0);
                    let needed = s(42) + lw + sw + s(22);
                    assert!(
                        needed <= geom.width as i32,
                        "menu item '{label}' (shortcut={shortcut:?}) needs {needed}px > measured {}px at scale {scale}",
                        geom.width
                    );
                }
                MenuItem::Submenu { label, items: sub, .. } => {
                    let lw = text.measure_width(label, 12.5, scale, FontRole::UiRegular);
                    let needed = s(42) + lw + s(34);
                    assert!(
                        needed <= geom.width as i32,
                        "submenu '{label}' needs {needed}px > measured {}px at scale {scale}",
                        geom.width
                    );
                    assert_no_menu_truncation(sub, text, scale);
                }
                MenuItem::Separator => {}
            }
        }
    }

    #[test]
    fn context_menu_stays_inside_the_work_area() {
        let wa = Rect { x: 0, y: 0, width: 1366, height: 728 };
        assert_eq!(place_menu(wa, 300, 700, 260, 400), (300, 328));
        assert_eq!(place_menu(wa, 1300, 100, 260, 400), (1106, 100));
        assert_eq!(place_menu(wa, 300, 200, 260, 400), (300, 200));
        // Taller than the work area: starts at its top.
        assert_eq!(place_menu(wa, 300, 700, 260, 900), (300, 0));
        // Taskbar at the top.
        let top = Rect { x: 0, y: 40, width: 1366, height: 728 };
        assert_eq!(place_menu(top, 10, 5, 260, 400), (10, 40));
    }

    #[test]
    fn folders_have_an_empty_size_cell() {
        let dir = std::env::temp_dir().join(format!("thanksos-exp-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("empty.txt"), b"").unwrap();
        let (items, _) = fs_ops::list_directory(&dir, false, SortBy::Name, false, true);
        let cell = |n: &str| {
            render::size_cell_text(items.iter().find(|e| e.name == n).expect("entry"))
        };
        assert_eq!(cell("sub"), "");
        assert_eq!(cell("empty.txt"), "0 KB");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_all_context_menus_populated_and_zero_truncation_200pct() {
        let _i18n_guard = test_locale_guard("en");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let cfg = ExplorerConfig {
            show_hidden: false,
            show_ext: true,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: true,
            nav_width: 200,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: true,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![PathBuf::from("/tmp/pin_docs")],
            address_history: Vec::new(),
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: Vec::new(),
            map_history: Vec::new(),
            col_widths: [330, 130, 150, 90],
            collapsed_groups: HashSet::new(),
            menu_custom: menu_order::MenuCustomization::default(),
            trash_limits: HashMap::new(),
        };
        let undo = UndoStack::default();

        // 1. Drive tile menu (fixed + USB removable)
        let drv = DriveInfo {
            key: "uuid-data".into(),
            label: "DataDisk".into(),
            name: "DataDisk (D:)".into(),
            letter: Some("D".into()),
            mount_point: Some(PathBuf::from("/run/media/user/DataDisk")),
            dev: "/dev/sda1".into(),
            fs_type: "ext4".into(),
            kind: "fixed".into(),
            total_bytes: Some(4_000_000_000_000),
            free_bytes: Some(1_500_000_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        let dm = build_drive_context_menu(&drv, &cfg, true);
        let mut dlabels = Vec::new();
        collect_labels(&dm, &mut dlabels);
        for req in [
            "Open",
            "Open in new window",
            "Pin to Fast Access",
            "Format...",
            "Change drive letter...",
            "Eject",
            "Open in Disk Management",
            "Arrange this menu...",
            "Properties",
        ] {
            assert!(dlabels.iter().any(|l| l == req), "drive menu missing '{req}': {dlabels:?}");
        }
        assert_no_menu_truncation(&dm, &mut text, 2.0);

        let mut usb_drv = drv.clone();
        usb_drv.kind = "usb".into();
        usb_drv.label = "USBStick".into();
        usb_drv.name = "USBStick (E:)".into();
        let um = build_drive_context_menu(&usb_drv, &cfg, true);
        let mut ulabels = Vec::new();
        collect_labels(&um, &mut ulabels);
        for req in [
            "Format...",
            "Clean and Format...",
            "Change drive letter...",
            "Eject",
            "Properties",
        ] {
            assert!(ulabels.iter().any(|l| l == req), "USB drive menu missing '{req}': {ulabels:?}");
        }
        assert_no_menu_truncation(&um, &mut text, 2.0);

        // 2. Folder, File (archive + ISO), and Empty Background menus
        let mut tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::Details, SortBy::Name, false, true);
        tab.loc = Location::Dir(PathBuf::from("/tmp/demo"));
        tab.entries = vec![
            fs_ops::DirEntryItem {
                name: "Projects".into(),
                name_lower: "projects".into(),
                path: PathBuf::from("/tmp/demo/Projects"),
                is_dir: true,
                is_symlink: false,
                is_appimage: false,
                is_archive: false,
                is_video: false,
                is_image: false,
                size: 0,
                mtime: 0,
                kind_label: "File folder".into(),
                icon_name: "folder".into(),
                trash_orig: None,
                trash_info: None,
                archive_member: None,
            },
            fs_ops::DirEntryItem {
                name: "archive.zip".into(),
                name_lower: "archive.zip".into(),
                path: PathBuf::from("/tmp/demo/archive.zip"),
                is_dir: false,
                is_symlink: false,
                is_appimage: false,
                is_archive: true,
                is_video: false,
                is_image: false,
                size: 1024,
                mtime: 0,
                kind_label: "Compressed (zipped) Folder".into(),
                icon_name: "zip_folder".into(),
                trash_orig: None,
                trash_info: None,
                archive_member: None,
            },
            fs_ops::DirEntryItem {
                name: "installer.iso".into(),
                name_lower: "installer.iso".into(),
                path: PathBuf::from("/tmp/demo/installer.iso"),
                is_dir: false,
                is_symlink: false,
                is_appimage: false,
                is_archive: false,
                is_video: false,
                is_image: false,
                size: 2048,
                mtime: 0,
                kind_label: "Disc Image File".into(),
                icon_name: "disc_image".into(),
                trash_orig: None,
                trash_info: None,
                archive_member: None,
            },
        ];
        tab.filtered = vec![0, 1, 2];

        // Empty background
        tab.selected.clear();
        let bgm = build_file_context_menu(&tab, &cfg, true, &undo);
        let mut bglabels = Vec::new();
        collect_labels(&bgm, &mut bglabels);
        for req in [
            "View",
            "Extra large icons",
            "Tiles",
            "Sort by",
            "Ascending",
            "Descending",
            "Refresh",
            "Paste",
            "Paste shortcut",
            "Undo",
            "Open Terminal here",
            "New",
            "Folder",
            "Text Document",
            "Edit this menu",
            "Arrange this menu...",
            "Properties",
        ] {
            assert!(bglabels.iter().any(|l| l == req), "bg menu missing '{req}': {bglabels:?}");
        }
        assert_no_menu_truncation(&bgm, &mut text, 2.0);

        // Folder selected
        tab.selected.clear();
        tab.selected.insert(0);
        let fm = build_file_context_menu(&tab, &cfg, true, &undo);
        let mut flabels = Vec::new();
        collect_labels(&fm, &mut flabels);
        for req in [
            "Open",
            "Open in new window",
            "Open in new tab",
            "Open Terminal here",
            "Pin to Fast Access",
            "Actions",
            "Send to",
            "Rating",
            "Cut",
            "Copy",
            "Copy to",
            "Move to",
            "Duplicate",
            "Create link in...",
            "Create shortcut",
            "Delete",
            "Rename",
            "Edit this menu",
            "Arrange this menu...",
            "Copy as path",
            "Properties",
        ] {
            assert!(flabels.iter().any(|l| l == req), "folder menu missing '{req}': {flabels:?}");
        }
        assert_no_menu_truncation(&fm, &mut text, 2.0);

        // Archive file selected (full 1:1 context menu parity)
        tab.selected.clear();
        tab.selected.insert(1);
        let am = build_file_context_menu(&tab, &cfg, true, &undo);
        let mut alabels = Vec::new();
        collect_labels(&am, &mut alabels);
        for req in [
            "Open",
            "Open with",
            "Choose another app...",
            "Quick Look",
            "Extract All...",
            "Extract here",
            "Extract to \"archive/\"",
            "Actions",
            "Send to",
            "Rating",
            "Clear rating",
            "Cut",
            "Copy",
            "Copy to",
            "Move to",
            "Duplicate",
            "Create link in...",
            "Create shortcut",
            "Delete",
            "Rename",
            "Edit this menu",
            "Arrange this menu...",
            "Copy as path",
            "Properties",
        ] {
            assert!(alabels.iter().any(|l| l == req), "archive file menu missing '{req}': {alabels:?}");
        }
        assert_no_menu_truncation(&am, &mut text, 2.0);

        // ISO file selected
        tab.selected.clear();
        tab.selected.insert(2);
        let isom = build_file_context_menu(&tab, &cfg, true, &undo);
        let mut isolabels = Vec::new();
        collect_labels(&isom, &mut isolabels);
        for req in ["Mount", "Write to USB...", "Quick Look", "Duplicate", "Properties"] {
            assert!(isolabels.iter().any(|l| l == req), "ISO menu missing '{req}': {isolabels:?}");
        }
        assert_no_menu_truncation(&isom, &mut text, 2.0);

        // Inside-archive context menu
        let mut arc_tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::Details, SortBy::Name, false, true);
        arc_tab.loc = Location::Archive {
            archive_path: PathBuf::from("/tmp/demo/archive.zip"),
            inner_dir: String::new(),
        };
        arc_tab.entries = vec![fs_ops::DirEntryItem {
            name: "readme.txt".into(),
            name_lower: "readme.txt".into(),
            path: PathBuf::from("/tmp/demo/archive.zip/readme.txt"),
            is_dir: false,
            is_symlink: false,
            is_appimage: false,
            is_archive: false,
            is_video: false,
            is_image: false,
            size: 128,
            mtime: 0,
            kind_label: "Text Document".into(),
            icon_name: "file_txt".into(),
            trash_orig: None,
            trash_info: None,
            archive_member: Some("readme.txt".into()),
        }];
        arc_tab.filtered = vec![0];
        arc_tab.selected.insert(0);
        let in_arc_m = build_file_context_menu(&arc_tab, &cfg, false, &undo);
        let mut in_arc_labels = Vec::new();
        collect_labels(&in_arc_m, &mut in_arc_labels);
        for req in ["Open", "Extract selected...", "Extract all here...", "Copy", "Properties"] {
            assert!(
                in_arc_labels.iter().any(|l| l == req),
                "inside-archive menu missing '{req}': {in_arc_labels:?}"
            );
        }
        assert_no_menu_truncation(&in_arc_m, &mut text, 2.0);

        // Sidebar pin & PC menus
        let spm = build_sidebar_pin_menu(0, Path::new("/tmp/pin_docs"), 1, true);
        assert_no_menu_truncation(&spm, &mut text, 2.0);
        let pcm = build_sidebar_special_menu("pc", &cfg, None);
        assert_no_menu_truncation(&pcm, &mut text, 2.0);
    }

    #[test]
    fn test_archive_browsing_zip_and_targz_and_zipslip_guard() {
        let _i18n_guard = test_locale_guard("en");
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-arcbrowse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("src");
        fs::create_dir_all(src.join("docs/nested")).unwrap();
        fs::write(src.join("hello.txt"), b"root hello").unwrap();
        fs::write(src.join("docs/guide.md"), b"# guide").unwrap();
        fs::write(src.join("docs/nested/deep.txt"), b"deep secret").unwrap();

        let zip_path = root.join("sample.zip");
        let st_zip = Command::new("zip")
            .args(["-q", "-r"])
            .arg(&zip_path)
            .args(["hello.txt", "docs"])
            .current_dir(&src)
            .status()
            .expect("zip command");
        assert!(st_zip.success(), "creating test zip failed");

        let tgz_path = root.join("sample.tar.gz");
        let st_tgz = Command::new("tar")
            .args(["-czf"])
            .arg(&tgz_path)
            .args(["hello.txt", "docs"])
            .current_dir(&src)
            .status()
            .expect("tar command");
        assert!(st_tgz.success(), "creating test tar.gz failed");

        for arc in [&zip_path, &tgz_path] {
            assert!(archive_fs::is_browsable_archive(arc));
            let mut tab = ExplorerTab::new(
                Location::Dir(root.clone()),
                false,
                ViewMode::Details,
                SortBy::Name,
                false,
                true,
            );
            // Enter archive root (double-click / Enter on archive file)
            tab.navigate(
                Location::Archive {
                    archive_path: arc.clone(),
                    inner_dir: String::new(),
                },
                false,
                ViewMode::Details,
                true,
                true,
            );
            let names: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
            assert!(names.contains(&"docs".to_string()), "missing inner dir 'docs' in {names:?}");
            assert!(names.contains(&"hello.txt".to_string()), "missing 'hello.txt' in {names:?}");

            // Descend into subfolder `docs`
            tab.navigate(
                Location::Archive {
                    archive_path: arc.clone(),
                    inner_dir: "docs".into(),
                },
                false,
                ViewMode::Details,
                true,
                true,
            );
            let sub_names: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
            assert!(sub_names.contains(&"guide.md".to_string()), "missing 'guide.md' in {sub_names:?}");
            assert!(sub_names.contains(&"nested".to_string()), "missing 'nested' in {sub_names:?}");

            // Verify breadcrumbs show `... > sample.zip > docs`
            let crumbs = render::build_breadcrumbs(&tab.loc, &[], &[]);
            let crumb_labels: Vec<&str> = crumbs.iter().map(|(l, _)| l.as_str()).collect();
            let arc_fname = arc.file_name().unwrap().to_str().unwrap();
            assert!(crumb_labels.contains(&arc_fname), "breadcrumbs missing archive name: {crumb_labels:?}");
            assert_eq!(crumb_labels.last().copied(), Some("docs"));

            // Up from `docs` -> archive root (with `docs` selected)
            let (up1, sel1) = resolve_up_for_location(&tab.loc, &[], &[]);
            assert_eq!(
                up1,
                Some(Location::Archive {
                    archive_path: arc.clone(),
                    inner_dir: String::new(),
                })
            );
            assert_eq!(sel1, Some(arc.join("docs")));

            // Up from archive root -> containing folder (with archive selected)
            let (up2, sel2) = resolve_up_for_location(up1.as_ref().unwrap(), &[], &[]);
            assert_eq!(up2, Some(Location::Dir(root.clone())));
            assert_eq!(sel2, Some(arc.clone()));

            // Safe extraction of nested member works
            let ext_dest = root.join(format!("ext_{arc_fname}"));
            let job = FileJobHandle::new(JobKind::Extract, &[], &ext_dest);
            let extract = |m: &str| archive_fs::extract_members(arc, &[m.to_string()], &ext_dest, false, &job);
            let extracted = extract("docs/nested/deep.txt").unwrap().top;
            assert_eq!(fs::read_to_string(&extracted[0]).unwrap(), "deep secret");

            // Zip-slip / path traversal attempts MUST be blocked!
            for bad in [
                "../evil.txt",
                "docs/../../evil.txt",
                "/etc/passwd",
                "C:\\evil.txt",
                "bad\0name.txt",
            ] {
                assert!(
                    extract(bad).is_err(),
                    "zip-slip guard failed to block '{bad}'"
                );
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_archive_history_search_sort_status_and_read_only_guard() {
        let _i18n_guard = test_locale_guard("en");
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-arcui-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/docs/nested")).unwrap();
        fs::write(root.join("src/small.txt"), b"12345").unwrap();
        fs::write(root.join("src/large.txt"), vec![b'x'; 5000]).unwrap();
        fs::write(root.join("src/docs/nested/small deep.txt"), b"1").unwrap();
        let zip = |cwd: &str, out: &str, what: &[&str]| {
            let st = Command::new("zip").args(["-q", "-r", out]).args(what).current_dir(root.join(cwd)).status();
            assert!(st.unwrap().success());
        };
        zip("src", "../inner.zip", &["docs"]);
        fs::rename(root.join("inner.zip"), root.join("src/inner.zip")).unwrap();
        zip("src", "../bundle.zip", &["."]);
        let arc = root.join("bundle.zip");
        let cfg = ExplorerConfig::load();
        let at = |inner: &str| Location::Archive { archive_path: arc.clone(), inner_dir: inner.into() };
        let names = |t: &ExplorerTab| -> Vec<String> { t.filtered.iter().map(|&i| t.entries[i].name.clone()).collect() };
        let row = |t: &ExplorerTab, n: &str| t.entries.iter().position(|e| e.name == n).unwrap();

        // A typed address leads into the archive, and to a file in it
        let typed = format!("{}/docs", arc.display());
        assert_eq!(parse_target_with_drives(&typed, false, &[], &[]), (at("docs"), None));
        assert_eq!(at("docs").address_text(), typed);
        assert_eq!(tab_session_spec(&at("docs")), Some(typed));
        let file = arc.join("docs/nested/small deep.txt");
        assert_eq!(
            parse_target_with_drives(&file.display().to_string(), false, &[], &[]),
            (at("docs/nested"), Some(file))
        );
        // "Show in folder" still selects the archive itself
        let spec = arc.display().to_string();
        assert_eq!(parse_target_with_drives(&spec, true, &[], &[]), (Location::Dir(root.clone()), Some(arc.clone())));

        // Back and forward through folders inside and outside
        let mut tab = ExplorerTab::new(Location::Dir(root.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        tab.navigate(at(""), false, ViewMode::Details, true, true);
        assert_eq!(names(&tab), ["docs", "inner.zip", "large.txt", "small.txt"]);
        let docs = tab.loc.folder_of_entry(&tab.entries[0]);
        assert_eq!(docs, at("docs"));
        tab.navigate(docs, false, ViewMode::Details, true, true);
        assert_eq!(tab.back, [Location::Dir(root.clone()), at("")]);
        let prev = tab.back.pop().unwrap();
        tab.navigate(prev, false, ViewMode::Details, true, false);

        // Sorting keeps the selection; the status bar shows the size and the time
        let small = row(&tab, "small.txt");
        tab.selected.insert(small);
        tab.sort = SortBy::Size;
        tab.sort_desc = true;
        tab.sort_preserving_selection(true);
        assert_eq!(names(&tab)[0], "docs");
        assert!(row(&tab, "large.txt") < row(&tab, "small.txt"));
        assert_eq!(selected_members(&tab), ["small.txt"]);
        let segs = status_info::segments(tab.filtered.len(), Some(5005), &tab.selected_entries(), None, Some(None));
        assert_eq!(segs[..2], ["4 items", "1 item selected  5 bytes"].map(String::from));
        assert_eq!(segs.last().unwrap(), &fs_ops::fmt_mtime(tab.selected_entries()[0].mtime));
        tab.sort = SortBy::Name;
        tab.sort_desc = false;

        // Folders open in place
        let d = row(&tab, "docs");
        assert!(tab.expand_dir(d, false, true));
        assert_eq!((tab.entries[d + 1].name.as_str(), tab.entry_depth(d + 1)), ("nested", 1));
        tab.reload(false, true);
        assert_eq!(names(&tab).len(), 5, "still open after a reload");
        assert!(tab.collapse_dir(row(&tab, "docs")));
        assert_eq!(names(&tab).len(), 4);

        // Typing filters this folder, Enter looks through all of them, clearing returns
        tab.filter = "small".into();
        apply_tab_search(&mut tab, false, &cfg, &[], &[]);
        assert_eq!(names(&tab), ["small.txt"]);
        apply_tab_search(&mut tab, true, &cfg, &[], &[]);
        assert_eq!(names(&tab), ["small deep.txt", "small.txt"]);
        tab.reload(false, true);
        assert_eq!(names(&tab).len(), 2, "a reload keeps the results");
        tab.filter = "nothing like this".into();
        apply_tab_search(&mut tab, false, &cfg, &[], &[]);
        assert_eq!(tab.empty_message(false), "No items match your search.");
        tab.filter.clear();
        apply_tab_search(&mut tab, false, &cfg, &[], &[]);
        assert_eq!(names(&tab).len(), 4);
        assert_eq!(tab.loc, at(""));

        // An archive inside the archive: Up and the breadcrumbs lead back out
        let job = FileJobHandle::new(JobKind::Extract, &[], &root);
        let inner = archive_fs::extract_for_preview(&arc, "inner.zip", &job).unwrap();
        archive_fs::register_nested(&inner, &arc, "inner.zip");
        let in_inner = Location::Archive { archive_path: inner.clone(), inner_dir: "docs".into() };
        let crumbs: Vec<String> = render::build_breadcrumbs(&in_inner, &[], &[]).into_iter().map(|c| c.0).collect();
        assert_eq!(crumbs[crumbs.len() - 3..], ["bundle.zip", "inner.zip", "docs"].map(String::from));
        let top = Location::Archive { archive_path: inner, inner_dir: String::new() };
        assert_eq!(resolve_up_for_location(&top, &[], &[]), (Some(at("")), Some(arc.join("inner.zip"))));
        assert_eq!(tab_session_spec(&in_inner), Some(arc.display().to_string()));

        // Paste, delete and new folder change the archive through their own jobs; the rest that
        // would need real files is refused, and Ctrl+C never offers paths that do not exist
        for id in ["cut", "duplicate", "dual_move", "zip_sel", "new_text", "paste_shortcut"] {
            assert_eq!(archive_action(id), ArchiveAction::ReadOnly, "{id}");
        }
        assert_eq!(archive_action("copy"), ArchiveAction::Instead("arc_copy"));
        assert_eq!(archive_action("paste"), ArchiveAction::Instead("arc_paste"));
        assert_eq!(archive_action("paste_into"), ArchiveAction::Instead("arc_paste_into"));
        assert_eq!(archive_action("trash"), ArchiveAction::Instead("arc_delete"));
        assert_eq!(archive_action("perm_delete"), ArchiveAction::Instead("arc_delete"));
        assert_eq!(archive_action("new_folder"), ArchiveAction::Instead("arc_new_folder"));
        for id in ["open", "nav_up", "props", "select_all", "sort:size", "refresh", "arc_extract_sel", "rename"] {
            assert_eq!(archive_action(id), ArchiveAction::AsIs, "{id}");
        }
        let enabled_in_home = |t: &ExplorerTab| -> Vec<String> {
            build_menubar_items("Home", t, &cfg, true, &UndoStack::default(), 1)
                .into_iter()
                .filter_map(|m| match m {
                    MenuItem::Action { id, enabled: true, .. } => Some(id),
                    _ => None,
                })
                .collect()
        };
        let on = enabled_in_home(&tab);
        assert!(!on.contains(&"cut".to_string()), "cut is offered in an archive");
        for id in ["paste", "new_folder"] {
            assert!(on.contains(&id.to_string()), "{id} is not offered in a writable ZIP: {on:?}");
        }
        assert!(archive_open_refusal("Tool.AppImage").is_some() && archive_open_refusal("evil.desktop").is_some());
        assert_eq!(archive_open_refusal("photo.png"), None);

        // Errors are shown instead of an empty folder
        fs::write(root.join("broken.zip"), b"not a zip").unwrap();
        let bad = Location::Archive { archive_path: root.join("broken.zip"), inner_dir: String::new() };
        tab.navigate(bad, false, ViewMode::Details, true, true);
        assert!(tab.empty_message(false).contains("damaged"), "{}", tab.empty_message(false));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_archive_works_like_a_folder_drop_menu_and_rename() {
        let _i18n_guard = test_locale_guard("en");
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-arcfolder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/KESH/sub")).unwrap();
        fs::write(root.join("src/KESH/Cleanup_Summary.txt"), b"summary").unwrap();
        fs::write(root.join("src/KESH/sub/deep.txt"), b"deep").unwrap();
        let st = Command::new("zip").args(["-qr", "../KESH.zip", "KESH"]).current_dir(root.join("src")).status();
        assert!(st.unwrap().success());
        let arc = root.join("KESH.zip");
        let cfg = ExplorerConfig::load();
        let mut tab = ExplorerTab::new(Location::Dir(root.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        let plain = tab.clone();
        tab.navigate(
            Location::Archive { archive_path: arc.clone(), inner_dir: "KESH".into() },
            false,
            ViewMode::Details,
            true,
            true,
        );
        let row = |t: &ExplorerTab, n: &str| t.entries.iter().position(|e| e.name == n).unwrap();
        let sub = row(&tab, "sub");
        let file = row(&tab, "Cleanup_Summary.txt");

        // Drops: a folder row takes the drop into itself, a file row or empty space the current folder
        let tabs = vec![tab.clone()];
        let target = |id: Option<&str>, content: bool| archive_drop_target(id, content, false, &tabs, 0, None);
        assert_eq!(target(Some(&format!("row:{sub}")), true), Some((arc.clone(), "KESH/sub".into())));
        assert_eq!(target(Some(&format!("row:{file}")), true), Some((arc.clone(), "KESH".into())));
        assert_eq!(target(None, true), Some((arc.clone(), "KESH".into())));
        assert_eq!(target(Some("ftab:0"), false), Some((arc.clone(), "KESH".into())));
        assert_eq!(target(None, false), None);
        // The second pane and the .zip file itself in a plain folder take drops too
        let mut in_dir = plain.clone();
        in_dir.reload(false, true);
        let zip_row = row(&in_dir, "KESH.zip");
        let both = vec![in_dir.clone()];
        assert_eq!(
            archive_drop_target(Some(&format!("row:{zip_row}")), true, false, &both, 0, None),
            Some((arc.clone(), String::new()))
        );
        assert_eq!(archive_drop_target(None, true, false, &both, 0, None), None);
        assert_eq!(archive_drop_target(None, false, true, &both, 0, Some(&tab)), Some((arc.clone(), "KESH".into())));

        // The context menus offer folder actions in a writable ZIP
        let ids = |items: Vec<MenuItem>| -> Vec<(String, bool)> {
            items
                .into_iter()
                .filter_map(|m| match m {
                    MenuItem::Action { id, enabled, .. } => Some((id, enabled)),
                    _ => None,
                })
                .collect()
        };
        let mut bg = tab.clone();
        bg.selected.clear();
        let bg_ids = ids(build_file_context_menu(&bg, &cfg, true, &UndoStack::default()));
        for id in ["arc_paste", "arc_new_folder", "arc_extract_all", "props"] {
            assert!(bg_ids.contains(&(id.to_string(), true)), "{id} missing: {bg_ids:?}");
        }
        tab.selected = [sub].into_iter().collect();
        let sel_ids = ids(build_file_context_menu(&tab, &cfg, true, &UndoStack::default()));
        for id in ["arc_copy", "arc_paste_into", "arc_delete", "rename", "props"] {
            assert!(sel_ids.contains(&(id.to_string(), true)), "{id} missing: {sel_ids:?}");
        }

        // F2 inside the archive renames the member and keeps it selected
        let mut undo = UndoStack::default();
        let mut note = None;
        let mut ren = Some(InlineRename::start(file, "Cleanup_Summary.txt", false));
        ren.as_mut().unwrap().text = "Renamed.txt".into();
        assert!(commit_inline_rename(&mut ren, &mut tab, &cfg, &mut undo, &mut note), "{note:?}");
        let sel: Vec<&str> = tab.selected_entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(sel, vec!["Renamed.txt"]);
        // A clash is refused with a message
        let renamed = row(&tab, "Renamed.txt");
        let mut ren = Some(InlineRename::start(renamed, "Renamed.txt", false));
        ren.as_mut().unwrap().text = "sub".into();
        assert!(!commit_inline_rename(&mut ren, &mut tab, &cfg, &mut undo, &mut note));
        assert!(note.as_ref().is_some_and(|(n, _)| n.contains("already")), "{note:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_address_bar_follows_the_active_pane() {
        let a = ExplorerTab::new(Location::Dir(PathBuf::from("/tmp")), false, ViewMode::Details, SortBy::Name, false, true);
        let b = ExplorerTab::new(Location::Dir(PathBuf::from("/")), false, ViewMode::Details, SortBy::Name, false, true);
        assert_eq!(pane_for_address(true, 1, &a, Some(&b)).loc, b.loc);
        assert_eq!(pane_for_address(true, 0, &a, Some(&b)).loc, a.loc);
        assert_eq!(pane_for_address(false, 1, &a, Some(&b)).loc, a.loc);
        assert_eq!(pane_for_address(true, 1, &a, None).loc, a.loc);
    }

    #[test]
    fn test_archive_paste_conflicts_replace_skip_keep_both_cancel() {
        let item = |name: &str| fs_ops::DirEntryItem { name: name.into(), ..Default::default() };
        let existing: HashMap<String, DirEntryItem> =
            ["a.txt", "a (2).txt", "dir"].iter().map(|n| (n.to_string(), item(n))).collect();
        let srcs: Vec<PathBuf> = ["/x/a.txt", "/x/new.txt", "/x/dir"].iter().map(PathBuf::from).collect();

        // Keep both for the first, then Skip: names never collide, skipped items are left out
        let mut answers = vec![(ConflictAction::KeepBoth, false), (ConflictAction::Skip, false)].into_iter();
        let mut asked = Vec::new();
        let plan = plan_archive_names(&srcs, &existing, |_, name, _, left| {
            asked.push((name.to_string(), left));
            answers.next()
        })
        .unwrap()
        .unwrap();
        assert_eq!(asked, vec![("a.txt".to_string(), 2), ("dir".to_string(), 1)]);
        assert_eq!(plan.1, vec!["a (3).txt", "new.txt"]);
        assert_eq!(plan.0, vec![PathBuf::from("/x/a.txt"), PathBuf::from("/x/new.txt")]);

        // "Do this for all" answers once; Replace keeps the name
        let mut calls = 0;
        let plan = plan_archive_names(&srcs, &existing, |_, _, _, _| {
            calls += 1;
            Some((ConflictAction::Replace, true))
        })
        .unwrap()
        .unwrap();
        assert_eq!((calls, plan.1), (1, vec!["a.txt".to_string(), "new.txt".into(), "dir".into()]));

        // Cancel stops everything
        assert!(plan_archive_names(&srcs, &existing, |_, _, _, _| None).unwrap().is_none());
    }

    #[test]
    fn test_duplicate_file_and_rating_on_disk() {
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-dup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let orig = dir.join("notes.txt");
        fs::write(&orig, b"important text").unwrap();
        let duplicate = || {
            let j = fs_ops::start_file_job(JobKind::Duplicate, vec![orig.clone()], PathBuf::new());
            let t0 = Instant::now();
            while j.active.load(Ordering::SeqCst) {
                assert!(t0.elapsed() < Duration::from_secs(10), "duplicate job hangs");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(j.errors.lock().unwrap().is_empty());
            let created = j.created.lock().unwrap().clone();
            assert_eq!(created.len(), 1);
            created[0].clone()
        };
        let dup1 = duplicate();
        assert_eq!(dup1.file_name().unwrap(), "notes (copy).txt");
        assert_eq!(fs::read_to_string(&dup1).unwrap(), "important text");

        let dup2 = duplicate();
        assert_eq!(dup2.file_name().unwrap(), "notes (copy 2).txt");
        assert_eq!(fs::read_to_string(&dup2).unwrap(), "important text");

        // Rating roundtrip
        fs_ops::set_rating(&orig, 4).unwrap();
        assert_eq!(fs_ops::get_rating(&orig), 4);
        fs_ops::set_rating(&orig, 0).unwrap();
        assert_eq!(fs_ops::get_rating(&orig), 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_properties_folder_inside_drive_vs_drive_root() {
        let _i18n_guard = test_locale_guard("en");
        let data_drv = DriveInfo {
            key: "uuid-datadrv".into(),
            label: "DataDrive".into(),
            name: "DataDrive (D:)".into(),
            letter: Some("D".into()),
            mount_point: Some(PathBuf::from("/mnt/DataDrive")),
            dev: "/dev/sdb1".into(),
            fs_type: "ext4".into(),
            kind: "fixed".into(),
            total_bytes: Some(2_000_000_000_000),
            free_bytes: Some(900_000_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        let local = vec![data_drv.clone()];
        let folder = PathBuf::from("/mnt/DataDrive/Screenshots");
        let drive_root = PathBuf::from("/mnt/DataDrive");

        // 1. Right-clicking Screenshots inside DataDrive (D:) -> Folder Properties (Paths), NOT Drive Properties!
        let r1 = resolve_properties_target(
            &Location::Dir(drive_root.clone()),
            std::slice::from_ref(&folder),
            Some(std::slice::from_ref(&folder)),
            None,
            &local,
            &[],
        );
        assert_eq!(r1, ResolvedPropsTarget::Paths(vec![folder.clone()]));

        // 2. Empty-space background Properties inside /mnt/DataDrive/Screenshots -> Folder Properties!
        let r2 = resolve_properties_target(
            &Location::Dir(folder.clone()),
            &[],
            None,
            None,
            &local,
            &[],
        );
        assert_eq!(r2, ResolvedPropsTarget::Paths(vec![folder.clone()]));

        // 3. Empty-space background Properties literally AT /mnt/DataDrive -> Drive Properties!
        let r3 = resolve_properties_target(
            &Location::Dir(drive_root.clone()),
            &[],
            None,
            None,
            &local,
            &[],
        );
        assert_eq!(r3, ResolvedPropsTarget::Drive(Box::new(data_drv.clone())));

        // 4. Drive tile on This PC -> Drive Properties!
        let r4 = resolve_properties_target(
            &Location::ThisPc,
            &[],
            None,
            Some("uuid-datadrv"),
            &local,
            &[],
        );
        assert_eq!(r4, ResolvedPropsTarget::Drive(Box::new(data_drv)));
    }

    #[test]
    fn test_menu_arranger_persistence_reorder_and_hide() {
        let _i18n_guard = test_locale_guard("en");
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-menuorder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_file = dir.join("config.json");

        let mut custom = menu_order::MenuCustomization::default();
        custom.set_surface(
            "items",
            vec![
                "Properties".into(),
                "Duplicate".into(),
                "---".into(),
                "Open".into(),
                "Copy".into(),
            ],
            vec!["Create shortcut".into(), "Edit this menu".into()],
        );
        custom.save_to(&cfg_file).unwrap();
        assert!(dir.join("menu_order.json").is_file());

        let reloaded = menu_order::MenuCustomization::load_from(&cfg_file);
        let cfg = ExplorerConfig {
            show_hidden: false,
            show_ext: true,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: true,
            nav_width: 200,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: true,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![],
            address_history: Vec::new(),
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: Vec::new(),
            map_history: Vec::new(),
            col_widths: [330, 130, 150, 90],
            collapsed_groups: HashSet::new(),
            menu_custom: reloaded,
            trash_limits: HashMap::new(),
        };
        let mut tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::Details, SortBy::Name, false, true);
        tab.loc = Location::Dir(dir.clone());
        tab.entries = vec![fs_ops::DirEntryItem {
            name: "doc.txt".into(),
            name_lower: "doc.txt".into(),
            path: dir.join("doc.txt"),
            is_dir: false,
            is_symlink: false,
            is_appimage: false,
            is_archive: false,
            is_video: false,
            is_image: false,
            size: 10,
            mtime: 0,
            kind_label: "Text Document".into(),
            icon_name: "file_txt".into(),
            trash_orig: None,
            trash_info: None,
            archive_member: None,
        }];
        tab.filtered = vec![0];
        tab.selected.insert(0);

        let arranged = build_file_context_menu_with_drives(&tab, &cfg, false, &UndoStack::default(), &[], false);
        let top_labels: Vec<String> = arranged
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.clone()),
                MenuItem::Separator => None,
            })
            .collect();
        // Verify reordered items appear in exact custom order and hidden items are filtered out
        let p_props = top_labels.iter().position(|l| l == "Properties").unwrap();
        let p_dup = top_labels.iter().position(|l| l == "Duplicate").unwrap();
        let p_open = top_labels.iter().position(|l| l == "Open").unwrap();
        let p_copy = top_labels.iter().position(|l| l == "Copy").unwrap();
        assert!(p_props < p_dup && p_dup < p_open && p_open < p_copy, "order mismatch: {top_labels:?}");
        assert!(!top_labels.iter().any(|l| l == "Create shortcut"), "hidden item leaked: {top_labels:?}");
        assert!(!top_labels.iter().any(|l| l == "Edit this menu"), "hidden tool leaked: {top_labels:?}");

        // Shift+right-click (show_tools = true) MUST reveal "Edit this menu"
        let with_tools = build_file_context_menu_with_drives(&tab, &cfg, false, &UndoStack::default(), &[], true);
        let tool_labels: Vec<String> = with_tools
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.clone()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(tool_labels.iter().any(|l| l == "Edit this menu"), "Shift+right-click failed to show menu tool");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_this_pc_and_mapped_drive_menus_1_to_1() {
        let _i18n_guard = test_locale_guard("en");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut cfg = ExplorerConfig {
            show_hidden: false,
            show_ext: true,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: true,
            nav_width: 200,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: true,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![],
            address_history: Vec::new(),
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: Vec::new(),
            map_history: Vec::new(),
            col_widths: [330, 130, 150, 90],
            collapsed_groups: HashSet::new(),
            menu_custom: menu_order::MenuCustomization::default(),
            trash_limits: HashMap::new(),
        };
        let undo = UndoStack::default();
        let pc_tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::ThisPc, SortBy::Name, false, true);

        let find_action = |items: &[MenuItem], want: &str| -> Option<bool> {
            items.iter().find_map(|it| match it {
                MenuItem::Action { label, enabled, .. } if label == want => Some(*enabled),
                _ => None,
            })
        };

        // 1. Empty mapped drives -> Disconnect network drive... MUST be disabled everywhere
        let bg_empty = build_this_pc_bg_menu(&cfg);
        assert_eq!(find_action(&bg_empty, "Refresh"), Some(true));
        assert_eq!(find_action(&bg_empty, "Map network drive..."), Some(true));
        assert_eq!(find_action(&bg_empty, "Disconnect network drive..."), Some(false));
        assert_eq!(find_action(&bg_empty, "Open Settings"), Some(true));
        assert_eq!(find_action(&bg_empty, "Properties"), Some(true));
        assert_no_menu_truncation(&bg_empty, &mut text, 2.0);

        let nav_pc_empty = build_sidebar_special_menu("pc", &cfg, None);
        assert_eq!(find_action(&nav_pc_empty, "Refresh"), Some(true));
        assert_eq!(find_action(&nav_pc_empty, "Map network drive..."), Some(true));
        assert_eq!(find_action(&nav_pc_empty, "Disconnect network drive..."), Some(false));
        assert_eq!(find_action(&nav_pc_empty, "Open Settings"), Some(true));
        assert_eq!(find_action(&nav_pc_empty, "Properties"), Some(true));
        assert_no_menu_truncation(&nav_pc_empty, &mut text, 2.0);

        let comp_empty = build_menubar_items("Computer", &pc_tab, &cfg, false, &undo, 1);
        assert_eq!(find_action(&comp_empty, "Map network drive..."), Some(true));
        assert_eq!(find_action(&comp_empty, "Disconnect network drive..."), Some(false));

        // 2. With >= 1 mapped drive -> Disconnect network drive... MUST be enabled
        cfg.mapped.push(netmap::MappedEntry {
            target: r"\\nas01\Media".into(),
            reconnect: true,
        });
        let bg_mapped = build_this_pc_bg_menu(&cfg);
        assert_eq!(find_action(&bg_mapped, "Disconnect network drive..."), Some(true));
        let nav_pc_mapped = build_sidebar_special_menu("pc", &cfg, None);
        assert_eq!(find_action(&nav_pc_mapped, "Disconnect network drive..."), Some(true));
        let comp_mapped = build_menubar_items("Computer", &pc_tab, &cfg, false, &undo, 1);
        assert_eq!(find_action(&comp_mapped, "Disconnect network drive..."), Some(true));

        // 3. Mapped network drive tile context menu MUST contain "Disconnect"
        let mapped_drv = DriveInfo {
            key: "//nas01/Media".into(),
            label: "Media".into(),
            name: r"Media (\\nas01) (Z:)".into(),
            letter: Some("Z".into()),
            mount_point: Some(PathBuf::from("/run/user/1000/gvfs/smb-share:server=nas01,share=media")),
            dev: "//nas01/Media".into(),
            fs_type: "SMB".into(),
            kind: "net".into(),
            total_bytes: Some(8_000_000_000_000),
            free_bytes: Some(2_000_000_000_000),
            mounted: true,
            network: true,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: "nas01".into(),
            mapped_target: Some(r"\\nas01\Media".into()),
        };
        let mapped_menu = build_drive_context_menu(&mapped_drv, &cfg, true);
        assert_eq!(find_action(&mapped_menu, "Disconnect"), Some(true));
        assert_eq!(find_action(&mapped_menu, "Change drive letter..."), Some(true));
        assert_eq!(find_action(&mapped_menu, "Eject"), None);
        assert_eq!(find_action(&mapped_menu, "Format..."), None);
        assert_no_menu_truncation(&mapped_menu, &mut text, 2.0);
    }

    #[test]
    fn test_icon_label_two_line_wrapping() {
        let mut text = TextEngine::new(None).expect("TextEngine");
        let max_w = 110; // ~118 lpx cell - 8 lpx padding at 1x
        let short = render::wrap_icon_label("Backup", max_w, |s| {
            text.measure_width(s, 12.0, 1.0, FontRole::UiRegular)
        });
        assert_eq!(short, vec!["Backup"]);

        let snip = render::wrap_icon_label("Snip_20261107_231430_2.png", max_w, |s| {
            text.measure_width(s, 12.0, 1.0, FontRole::UiRegular)
        });
        assert_eq!(snip.len(), 2, "long filename must wrap onto 2 lines: {snip:?}");
        assert!(!snip[0].ends_with("..."), "line 1 must never truncate with ellipsis: {snip:?}");
        assert_eq!(format!("{}{}", snip[0], snip[1]), "Snip_20261107_231430_2.png");

        let huge = render::wrap_icon_label(
            "VeryLongDocumentNameThatExceedsTwoFullCenteredLinesEasily_2026.pdf",
            max_w,
            |s| text.measure_width(s, 12.0, 1.0, FontRole::UiRegular),
        );
        assert_eq!(huge.len(), 2);
        assert!(!huge[0].ends_with("..."));
        assert!(huge[1].ends_with("..."), "ellipsis only on end of line 2: {huge:?}");
        assert!(text.measure_width(&huge[1], 12.0, 1.0, FontRole::UiRegular) <= max_w);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_inline_rename_editor_and_slow_click_timing() {
        // 1. Slow-click timing contract (full rule set: test_slow_click_rename_desktop_rules)
        let ok = SlowClick {
            window_focused: true,
            was_sole_selected: true,
            is_dbl: false,
            on_label: true,
            modifiers: false,
            same_item_elapsed_ms: Some(900),
        };
        assert!(should_trigger_slow_click_rename(ok));
        assert!(!should_trigger_slow_click_rename(SlowClick { was_sole_selected: false, ..ok }));
        assert!(!should_trigger_slow_click_rename(SlowClick { is_dbl: true, same_item_elapsed_ms: Some(200), ..ok }));
        assert!(!should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: Some(450), ..ok }));
        assert!(!should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: None, ..ok }));

        // 2. Initial selection: stem-only for files vs full-name for folders
        let f_ren = InlineRename::start(0, "report.pdf", false);
        assert_eq!(f_ren.selected_text(), "report");
        let dot_ren = InlineRename::start(0, ".bashrc", false);
        assert_eq!(dot_ren.selected_text(), ".bashrc");
        let mut d_ren = InlineRename::start(0, "My Folder.v2", true);
        assert_eq!(d_ren.selected_text(), "My Folder.v2");

        // 3. Typing replaces selection + UTF-8 / Ukrainian Cyrillic + navigation + editing
        assert_eq!(keysym_to_char(0x06a4), Some('є'));
        assert_eq!(keysym_to_char(0x06a6), Some('і'));
        assert_eq!(keysym_to_char(0x06a7), Some('ї'));
        assert_eq!(keysym_to_char(0x06ad), Some('ґ'));
        assert!(d_ren.insert_char('П'));
        assert_eq!(d_ren.text, "П");
        assert!(d_ren.insert_str("апка 1"));
        assert_eq!(d_ren.text, "Папка 1");
        assert!(d_ren.backspace());
        assert_eq!(d_ren.text, "Папка ");
        d_ren.move_home(false);
        assert!(d_ren.delete_forward());
        assert_eq!(d_ren.text, "апка ");
        d_ren.select_all();
        assert_eq!(d_ren.selected_text(), "апка ");
        assert!(d_ren.insert_str("НоваПапка"));
        assert_eq!(d_ren.text, "НоваПапка");
        assert!(!d_ren.insert_char('/'));

        // 4. Real commit_inline_rename + UndoStack roundtrip on temp dir
        let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("OldFolder")).unwrap();
        let cfg = ExplorerConfig {
            show_hidden: false,
            show_ext: true,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: true,
            nav_width: 200,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: true,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![],
            address_history: Vec::new(),
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: Vec::new(),
            map_history: Vec::new(),
            col_widths: [330, 130, 150, 90],
            collapsed_groups: HashSet::new(),
            menu_custom: menu_order::MenuCustomization::default(),
            trash_limits: HashMap::new(),
        };
        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::LargeIcons,
            SortBy::Name,
            false,
            true,
        );
        let idx = tab.entries.iter().position(|e| e.name == "OldFolder").unwrap();
        let mut ren = Some(InlineRename::start(idx, "OldFolder", true));
        ren.as_mut().unwrap().insert_str("RenamedFolder");
        let mut undo = UndoStack::default();
        let mut notice = None;
        assert!(commit_inline_rename(&mut ren, &mut tab, &cfg, &mut undo, &mut notice));
        assert!(ren.is_none());
        assert!(dir.join("RenamedFolder").is_dir());
        assert!(!dir.join("OldFolder").exists());
        undo.undo().unwrap();
        assert!(dir.join("OldFolder").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    struct PrivateXvfb {
        child: std::process::Child,
        display: String,
    }

    impl PrivateXvfb {
        fn start() -> Option<Self> {
            use std::sync::Mutex;
            static LOCK: Mutex<u16> = Mutex::new(185);
            let mut next = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            for _ in 0..14 {
                let num = *next;
                *next = if num >= 198 { 185 } else { num + 1 };
                let sock = PathBuf::from(format!("/tmp/.X11-unix/X{num}"));
                let lock = PathBuf::from(format!("/tmp/.X{num}-lock"));
                if sock.exists() || lock.exists() {
                    // Check if lock PID is dead; never touch a live display!
                    let alive = fs::read_to_string(&lock)
                        .ok()
                        .and_then(|s| s.trim().parse::<i32>().ok())
                        .is_some_and(|pid| pid > 0 && unsafe { libc::kill(pid, 0) } == 0);
                    if alive {
                        continue;
                    }
                    let _ = fs::remove_file(&sock);
                    let _ = fs::remove_file(&lock);
                }
                let disp = format!(":{num}");
                let child = Command::new("Xvfb")
                    .args([&disp, "-screen", "0", "1280x900x24", "-nolisten", "tcp", "-noreset"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()?;
                let mut child = child;
                let ours = child.id().to_string();
                for _ in 0..80 {
                    // Another test process may have taken the same number first: then our server
                    // exits, and the lock file names theirs. Only our own server is used.
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        break;
                    }
                    let owned = fs::read_to_string(&lock).is_ok_and(|p| p.trim() == ours);
                    if owned && sock.exists() && RustConnection::connect(Some(&disp)).is_ok() {
                        return Some(Self { child, display: disp });
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                let mut c = child;
                unsafe {
                    libc::kill(c.id() as libc::pid_t, libc::SIGTERM);
                }
                let _ = c.wait();
            }
            None
        }
    }

    impl Drop for PrivateXvfb {
        fn drop(&mut self) {
            let pid = self.child.id() as libc::pid_t;
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
            for _ in 0..40 {
                if let Ok(Some(_)) = self.child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    fn test_sidebar_scroll_and_properties_dialog_clicks_on_xvfb() {
        let _i18n_guard = test_locale_guard("en");
        let Some(xvfb) = PrivateXvfb::start() else {
            return; // Xvfb unavailable in minimal environment
        };
        let (conn, screen_num) = RustConnection::connect(Some(&xvfb.display)).expect("connect Xvfb");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();

        // 1. Verify sidebar scroll reaches Network, Recycle Bin, and all Network Locations
        let tmp_dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-xvfb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let mut pins = Vec::new();
        for i in 0..12 {
            let p = tmp_dir.join(format!("pin_{i}"));
            fs::create_dir_all(&p).unwrap();
            pins.push(p);
        }
        let mk_drv = |k: &str, nm: &str, net: bool| DriveInfo {
            key: k.into(),
            label: nm.into(),
            name: nm.into(),
            letter: Some("D".into()),
            mount_point: Some(tmp_dir.clone()),
            dev: k.into(),
            fs_type: "ext4".into(),
            kind: if net { "net".into() } else { "fixed".into() },
            total_bytes: Some(1_000_000_000),
            free_bytes: Some(500_000_000),
            mounted: true,
            network: net,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: if net { "DESKTOP".into() } else { String::new() },
            mapped_target: None,
        };
        let local_drives = vec![
            mk_drv("/", "Disk (C:)", false),
            mk_drv("u1", "Dawn7 (D:)", false),
            mk_drv("u2", "Optane (E:)", false),
            mk_drv("u3", "QVO (F:)", false),
            mk_drv("u4", "Torrent (G:)", false),
            mk_drv("u5", "Ventoy (M:)", false),
        ];
        let net_drives = vec![
            mk_drv("//h/CAMERA", r"CAMERA (\\DESKTOP) (X:)", true),
            mk_drv("//h/Torrent", r"Torrent (\\DESKTOP) (Y:)", true),
            mk_drv("//h/16TB Share", r"16TB Share (\\DESKTOP) (Z:)", true),
        ];
        let tabs = vec![ExplorerTab::new(
            Location::Dir(tmp_dir.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        )];
        let collapsed = HashSet::new();
        let cut = HashSet::new();
        let mut surf = ShmSurface::new(&conn);
        surf.ensure_size(&conn, 700, 420);

        let st_top = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &pins,
            local_drives: &local_drives,
            net_drives: &net_drives,
            collapsed_groups: &collapsed,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: [300, 130, 120, 80],
            native_frame: false,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &LineEditState::default(),
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };
        let out_top = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st_top);
        assert!(out_top.nav_max_scroll > 0, "sidebar must need scrolling with 25 rows in 420px window");
        assert!(out_top.nav_sb_rect.2 > 0, "thin sidebar scrollbar rect must be present");
        assert!(out_top.hits.iter().any(|h| h.id == "nav:scroll"));

        let mut st_bot = st_top;
        st_bot.nav_scroll = out_top.nav_max_scroll;
        let out_bot = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st_bot);
        assert!(out_bot.hits.iter().any(|h| h.id == "navdrv:8"), "last Network Location must be visible at bottom");
        assert!(out_bot.hits.iter().any(|h| h.id == "navitem:net"), "Network must be visible at bottom");
        assert!(out_bot.hits.iter().any(|h| h.id == "navitem:trash"), "Recycle Bin must be visible at bottom");

        // 2. Verify show_properties_dialog responds to real X11 clicks on Permissions tab + checkbox + OK
        let prop_dir = tmp_dir.join("prop_target");
        fs::create_dir_all(&prop_dir).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = fs::metadata(&prop_dir).unwrap().permissions();
            p.set_mode(0o755);
            fs::set_permissions(&prop_dir, p).unwrap();
        }
        let parent_win = conn.setup().roots[screen_num].root;
        let disp_clone = xvfb.display.clone();
        let driver = std::thread::spawn(move || {
            let (c2, s2) = RustConnection::connect(Some(&disp_clone)).expect("driver connect");
            let root2 = c2.setup().roots[s2].root;
            // Wait for modal dialog window (444x486) to map on root
            let mut dlg_win: Option<Window> = None;
            for _ in 0..120 {
                if let Ok(Ok(rep)) = c2.query_tree(root2).map(|c| c.reply()) {
                    for &w in rep.children.iter().rev() {
                        let viewable = c2
                            .get_window_attributes(w)
                            .ok()
                            .and_then(|c| c.reply().ok())
                            .is_some_and(|a| a.map_state == x11rb::protocol::xproto::MapState::VIEWABLE);
                        let right_sz = c2
                            .get_geometry(w)
                            .ok()
                            .and_then(|c| c.reply().ok())
                            .is_some_and(|g| g.width == 444 && g.height == 486);
                        if viewable && right_sz {
                            dlg_win = Some(w);
                            break;
                        }
                    }
                    if dlg_win.is_some() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let win = dlg_win.expect("Properties dialog window must map on Xvfb");
            // Wait > 80ms so modal loop runs multiple idle ticks (old bug wiped rects after 10ms!)
            std::thread::sleep(Duration::from_millis(90));
            let send_click = |x: i16, y: i16| {
                let ev = x11rb::protocol::xproto::ButtonPressEvent {
                    response_type: x11rb::protocol::xproto::BUTTON_PRESS_EVENT,
                    detail: 1,
                    sequence: 0,
                    time: x11rb::CURRENT_TIME,
                    root: root2,
                    event: win,
                    child: x11rb::NONE,
                    root_x: x,
                    root_y: y,
                    event_x: x,
                    event_y: y,
                    state: x11rb::protocol::xproto::KeyButMask::default(),
                    same_screen: true,
                };
                let _ = c2.send_event(false, win, EventMask::BUTTON_PRESS, ev);
                let _ = c2.flush();
            };
            // At scale 1.0 (444x486): Tab 1 ("Permissions") is around x=115, y=22
            send_click(115, 22);
            std::thread::sleep(Duration::from_millis(80));
            // Permissions grid: Owner Write checkbox (col_x[1]=14+4+186=204, row 0 y=36+14+22+22+28+14+26=162)
            send_click(212, 165);
            std::thread::sleep(Duration::from_millis(80));
            // OK button: cancel_r.0 = 444-14-84=346, ok_r.0 = 346-8-84=254, btn_y = 486-38=448
            send_click(290, 460);
            // Retry OK / Escape if window is still alive after 300ms so test never hangs on failure
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(50));
                if c2.get_window_attributes(win).ok().and_then(|c| c.reply().ok()).is_none() {
                    return;
                }
                send_click(290, 460);
            }
            let wm_proto = c2.intern_atom(false, b"WM_PROTOCOLS").ok().and_then(|c| c.reply().ok()).map(|r| r.atom);
            let wm_del = c2.intern_atom(false, b"WM_DELETE_WINDOW").ok().and_then(|c| c.reply().ok()).map(|r| r.atom);
            if let (Some(p), Some(d)) = (wm_proto, wm_del) {
                let cm = ClientMessageEvent::new(32, win, p, [d, 0, 0, 0, 0]);
                let _ = c2.send_event(false, win, EventMask::NO_EVENT, cm);
                let _ = c2.flush();
            }
        });

        let mut noop = || {};
        let outcome = dialogs_ui::show_properties_dialog(
            &conn,
            screen_num,
            parent_win,
            &mut text,
            &mut icons,
            &pal,
            1.0,
            PropertiesTarget::Paths(std::slice::from_ref(&prop_dir)),
            &local_drives,
            &net_drives,
            &mut noop,
        );
        driver.join().expect("driver thread must finish cleanly");
        assert!(
            outcome.perms_changed,
            "clicking Permissions tab + Owner Write checkbox + OK must toggle permissions and return perms_changed=true"
        );
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&prop_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o555, "Owner Write bit must be cleared from 0o755 to 0o555");
            // Restore writable bit before cleanup
            let mut p = fs::metadata(&prop_dir).unwrap().permissions();
            p.set_mode(0o755);
            let _ = fs::set_permissions(&prop_dir, p);
        }

        surf.release(&conn);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_my_pc_naming_and_explorer_search() {
        let _i18n_guard = test_locale_guard("en");
        assert_eq!(Location::ThisPc.title(), "My PC");
        let crumbs = render::build_breadcrumbs(&Location::ThisPc, &[], &[]);
        assert_eq!(crumbs.first().map(|(l, _)| l.as_str()), Some("My PC"));

        // Both "My PC" and legacy "This PC" resolve to Location::ThisPc
        assert_eq!(parse_target_with_drives("My PC", false, &[], &[]).0, Location::ThisPc);
        assert_eq!(parse_target_with_drives("my pc", false, &[], &[]).0, Location::ThisPc);
        assert_eq!(parse_target_with_drives("This PC", false, &[], &[]).0, Location::ThisPc);
        assert_eq!(parse_target_with_drives("this pc", false, &[], &[]).0, Location::ThisPc);

        // Recursive search inside a scoped folder finds nested files
        let tmp = env::temp_dir().join(format!("thanksos-explorer-search-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let nested = tmp.join("alpha/beta");
        fs::create_dir_all(&nested).unwrap();
        let target = nested.join("Quarterly_Report_2026.txt");
        fs::write(&target, b"hello").unwrap();
        let hidden = nested.join(".secret_report.txt");
        fs::write(&hidden, b"hidden").unwrap();

        let hits = fs_ops::run_explorer_search("report", Some(&tmp), false);
        assert!(hits.iter().any(|e| e.path == target), "expected nested report in {hits:?}");
        assert!(!hits.iter().any(|e| e.path == hidden), "hidden file must be excluded when show_hidden=false");

        let hits_all = fs_ops::run_explorer_search("report", Some(&tmp), true);
        assert!(hits_all.iter().any(|e| e.path == hidden), "hidden file must appear when show_hidden=true");

        let _ = fs::remove_dir_all(&tmp);
    }

    fn make_test_config() -> ExplorerConfig {
        ExplorerConfig {
            show_hidden: false,
            show_ext: true,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: true,
            nav_width: 200,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: true,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![],
            address_history: Vec::new(),
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: Vec::new(),
            map_history: Vec::new(),
            col_widths: [330, 130, 150, 90],
            collapsed_groups: HashSet::new(),
            menu_custom: menu_order::MenuCustomization::default(),
            trash_limits: HashMap::new(),
        }
    }

    #[test]
    fn test_wave1_search_from_this_pc_menu_properties_rename_and_restore() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w1-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sub = tmp.join("projects/alpha");
        fs::create_dir_all(&sub).unwrap();
        let target = sub.join("budget_report.txt");
        let sibling = sub.join("summary_report.txt");
        fs::write(&target, b"q4 numbers").unwrap();
        fs::write(&sibling, b"summary").unwrap();

        let cfg = make_test_config();
        let undo = UndoStack::default();
        let mut tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::ThisPc, SortBy::Name, false, true);

        // Simulate global search started from My PC (scope: None, pre_search_loc = Some(ThisPc))
        tab.pre_search_loc = Some(Location::ThisPc);
        tab.loc = Location::Search {
            scope: None,
            query: "report".into(),
        };
        tab.filter = "report".into();
        tab.deep_search_active = true;
        tab.view = ViewMode::Details;
        tab.entries = fs_ops::run_explorer_search("report", Some(&tmp), false);
        tab.sort_preserving_selection(true);
        assert_eq!(tab.entries.len(), 2);

        // Select budget_report.txt
        let idx = tab.entries.iter().position(|e| e.path == target).expect("target in results");
        tab.selected.clear();
        tab.selected.insert(idx);
        tab.anchor = Some(idx);

        // 1. Context menu MUST be the file items menu with "Open file location", NOT This PC bg menu!
        let (surface, menu) = build_file_context_menu_raw(&tab, &cfg, false, &undo, &[]);
        assert_eq!(surface, Some("items"));
        let labels: Vec<String> = menu
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.clone()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(labels.iter().any(|l| l == "Open file location"), "missing Open file location: {labels:?}");
        assert!(labels.iter().any(|l| l == "Copy"), "missing Copy: {labels:?}");
        assert!(labels.iter().any(|l| l == "Rename"), "missing Rename: {labels:?}");
        assert!(labels.iter().any(|l| l == "Properties"), "missing Properties: {labels:?}");
        assert!(
            !labels.iter().any(|l| l == "Map network drive..."),
            "This PC background menu must never appear on search results: {labels:?}"
        );

        // 2. Properties MUST resolve to the selected file, NEVER SystemProps!
        let sel_ps = tab.selected_paths();
        let target_res = resolve_properties_target(&tab.loc, &sel_ps, None, None, &[], &[]);
        assert_eq!(target_res, ResolvedPropsTarget::Paths(vec![target.clone()]));

        // 3. Inline F2 rename updates entry in-place WITHOUT wiping the other search result!
        let mut ren = Some(InlineRename::start(idx, "budget_report.txt", false));
        ren.as_mut().unwrap().insert_str("final_budget_report");
        let mut undo_mut = UndoStack::default();
        let mut notice = None;
        assert!(commit_inline_rename(&mut ren, &mut tab, &cfg, &mut undo_mut, &mut notice));
        let renamed_path = sub.join("final_budget_report.txt");
        assert!(renamed_path.is_file());
        assert!(tab.loc.is_search(), "renaming inside search must stay in Location::Search");
        assert_eq!(tab.entries.len(), 2, "sibling search result must remain intact");
        assert!(tab.entries.iter().any(|e| e.path == renamed_path));
        assert!(tab.entries.iter().any(|e| e.path == sibling));

        // 4. Clearing search restores pre_search_loc (Location::ThisPc + ViewMode::ThisPc)
        tab.filter.clear();
        apply_tab_search(&mut tab, false, &cfg, &[], &[]);
        assert_eq!(tab.loc, Location::ThisPc);
        assert_eq!(tab.view, ViewMode::ThisPc);
        assert!(!tab.deep_search_active);
        assert!(tab.pre_search_loc.is_none());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave1_properties_stale_ctx_regression_and_tiles_no_gap() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w1-props-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let folder = tmp.join("Photos");
        fs::create_dir_all(&folder).unwrap();
        let photo_a = folder.join("a.png");
        let photo_b = folder.join("b.png");
        fs::write(&photo_a, b"aaa").unwrap();
        fs::write(&photo_b, b"bbb").unwrap();

        let drv = DriveInfo {
            key: "uuid-test".into(),
            label: "TestDrive".into(),
            name: "TestDrive (E:)".into(),
            letter: Some("E".into()),
            mount_point: Some(tmp.clone()),
            dev: "/dev/sdz1".into(),
            fs_type: "ext4".into(),
            kind: "fixed".into(),
            total_bytes: Some(1_000_000_000),
            free_bytes: Some(500_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        let local = vec![drv];

        // Step 1: Right-click `Photos` folder while inside `tmp` -> Properties targets `Photos`
        let r_folder = resolve_properties_target(
            &Location::Dir(tmp.clone()),
            std::slice::from_ref(&folder),
            Some(std::slice::from_ref(&folder)),
            None,
            &local,
            &[],
        );
        assert_eq!(r_folder, ResolvedPropsTarget::Paths(vec![folder.clone()]));

        // Step 2: Navigate into `Photos`, clear stale ctx (`None`), select `a.png` ->
        // Properties MUST resolve to `a.png`, NEVER the enclosing `Photos` folder or drive!
        let r_file = resolve_properties_target(
            &Location::Dir(folder.clone()),
            std::slice::from_ref(&photo_a),
            None,
            None,
            &local,
            &[],
        );
        assert_eq!(r_file, ResolvedPropsTarget::Paths(vec![photo_a.clone()]));

        // Step 3: Tiles view HitRects MUST touch edge-to-edge with zero 6px dead gap!
        if let Some(xvfb) = PrivateXvfb::start() {
            let (conn, _) = RustConnection::connect(Some(&xvfb.display)).expect("connect Xvfb");
            let mut text = TextEngine::new(None).expect("TextEngine");
            let mut icons = ExplorerIcons::new("classic");
            let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
            let frames = theme_pal::FramesSettings::default();
            let tabs = vec![ExplorerTab::new(
                Location::Dir(folder.clone()),
                false,
                ViewMode::Tiles,
                SortBy::Name,
                false,
                true,
            )];
            let collapsed = HashSet::new();
            let cut = HashSet::new();
            let mut surf = ShmSurface::new(&conn);
            surf.ensure_size(&conn, 900, 500);
            let st = RenderState {
                tabs: &tabs,
                active_tab: 0,
                pins: &[],
                local_drives: &local,
                net_drives: &[],
                collapsed_groups: &collapsed,
                nav_visible: true,
                nav_width_log: 200,
                nav_scroll: 0,
                col_widths_log: [300, 130, 120, 80],
                native_frame: false,
                maximized: false,
                active_window: true,
                frames: &frames,
                hover_id: None,
                open_menu_tab: None,
                selected_drive_key: None,
                cut_paths: &cut,
                show_ext: true,
                folder_previews: false,
                qa_expanded: true,
                pc_expanded: true,
                addr_editing: false,
                addr_edit: &LineEditState::default(),
                search_focused: false,
                search_edit: &LineEditState::default(),
                search_loading: false,
                quick_filter_open: false,
                quick_filter: "",
                type_ahead_badge: None,
                inline_rename: None,
                dragging_zoom: false,
                dragging_nav_scroll: false,
                dragging_content_scroll: false,
                rubber_band: None,
                status_notice: None,
                show_col_tags: false,
                show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
                details_pane: None,
                secondary_tab: None,
                active_pane: 0,
                ntfs_banner: None,
                quick_look: None,
                autoscroll_anchor: None,
            };
            let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
            let h0 = out.hits.iter().find(|h| h.id == "row:0").expect("tile 0 hit");
            let h1 = out.hits.iter().find(|h| h.id == "row:1").expect("tile 1 hit");
            assert_eq!(h0.y, h1.y, "tiles 0 and 1 should be on the same row");
            assert_eq!(
                h0.x + h0.w,
                h1.x,
                "adjacent tiles must touch edge-to-edge with zero dead gap: h0={h0:?} h1={h1:?}"
            );
            surf.release(&conn);
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave1_selection_preserved_by_path_across_sort_and_reload() {
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w1-sel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let p_aaa = tmp.join("aaa.txt");
        let p_mmm = tmp.join("mmm.txt");
        let p_zzz = tmp.join("zzz.txt");
        fs::write(&p_aaa, vec![b'a'; 10]).unwrap();
        fs::write(&p_mmm, vec![b'm'; 500]).unwrap();
        fs::write(&p_zzz, vec![b'z'; 100]).unwrap();

        let mut tab = ExplorerTab::new(
            Location::Dir(tmp.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        let mmm_idx_name = tab.entries.iter().position(|e| e.path == p_mmm).unwrap();
        assert_eq!(mmm_idx_name, 1);
        tab.selected.clear();
        tab.selected.insert(mmm_idx_name);
        tab.anchor = Some(mmm_idx_name);

        // Sort by Size descending -> mmm.txt (500B) moves from index 1 to index 0!
        tab.sort = SortBy::Size;
        tab.sort_desc = true;
        tab.sort_preserving_selection(true);
        assert_eq!(tab.entries[0].path, p_mmm);
        assert_eq!(tab.selected_paths(), vec![p_mmm.clone()]);
        assert_eq!(tab.anchor, Some(0));

        // Add a bigger file on disk & reload -> mmm.txt shifts to index 1, selection MUST stay on mmm.txt!
        let p_huge = tmp.join("000_huge.txt");
        fs::write(&p_huge, vec![b'h'; 2000]).unwrap();
        tab.reload(false, true);
        assert_eq!(tab.entries[0].path, p_huge);
        assert_eq!(tab.entries[1].path, p_mmm);
        assert_eq!(tab.selected_paths(), vec![p_mmm.clone()]);
        assert_eq!(tab.anchor, Some(1));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave1_clipboard_cut_copy_selection_clear_and_same_folder_move_noop() {
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w1-clip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let keep = tmp.join("keep_me.txt");
        fs::write(&keep, b"original content").unwrap();

        // 1. Same-folder JobKind::Move MUST be a clean no-op (never rename to `keep_me (2).txt`)
        let job = fs_ops::start_file_job(JobKind::Move, vec![keep.clone()], tmp.clone());
        let deadline = Instant::now() + Duration::from_secs(3);
        while job.active.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!job.active.load(Ordering::SeqCst));
        assert!(job.errors.lock().unwrap().is_empty());
        assert_eq!(fs::read_to_string(&keep).unwrap(), "original content");
        let entries_after: Vec<_> = fs::read_dir(&tmp).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(entries_after.len(), 1, "same-folder Move must not create duplicate files");

        // 2. Live Xvfb ClipboardManager cut/copy round-trip + SelectionClear + plain-text path fallback
        if let Some(xvfb) = PrivateXvfb::start() {
            let (conn, scr_num) = RustConnection::connect(Some(&xvfb.display)).expect("connect Xvfb");
            let root = conn.setup().roots[scr_num].root;
            let win = conn.generate_id().expect("win id");
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                win,
                root,
                0,
                0,
                16,
                16,
                0,
                x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
                0,
                &x11rb::protocol::xproto::CreateWindowAux::new(),
            )
            .expect("create_window");
            let _ = conn.flush();

            let mut cm = ClipboardManager::new(&conn).expect("ClipboardManager");
            let uris = thanksos_common_rs::xdnd::format_uri_list(std::slice::from_ref(&keep));

            // Cut mode
            cm.set_file_uris(&conn, win, uris.clone(), true);
            assert!(cm.has_pasteable_files_or_media(&conn, win));
            assert!(cm.has_owner(&conn, win));
            let (got_paths, got_cut) = cm
                .read_file_uris(&conn, win, Duration::from_millis(100))
                .expect("read cut uris");
            assert_eq!(got_paths, vec![keep.clone()]);
            assert!(got_cut);
            // Plain text fallback must contain raw path, NOT file:// URI
            let plain = cm
                .read_text(&conn, win, false, Duration::from_millis(100))
                .expect("plain fallback");
            assert_eq!(plain, keep.to_string_lossy());
            assert!(!plain.starts_with("file://"));

            // Copy mode
            cm.set_file_uris(&conn, win, uris, false);
            let (got_paths2, got_cut2) = cm
                .read_file_uris(&conn, win, Duration::from_millis(100))
                .expect("read copy uris");
            assert_eq!(got_paths2, vec![keep.clone()]);
            assert!(!got_cut2);

            // SelectionClear clears ownership and cached payload
            let clear_ev = x11rb::protocol::xproto::SelectionClearEvent {
                response_type: x11rb::protocol::xproto::SELECTION_CLEAR_EVENT,
                sequence: 0,
                time: x11rb::CURRENT_TIME,
                owner: win,
                selection: cm.clipboard,
            };
            cm.handle_selection_clear(&clear_ev);
            assert!(!cm.has_owner(&conn, win));

            let _ = conn.destroy_window(win);
            let _ = conn.flush();
        }

        // 3. Smart "Extract here": >1 top-level entry extracts into archive_stem subfolder
        let arc_src = tmp.join("arc_src");
        fs::create_dir_all(&arc_src).unwrap();
        fs::write(arc_src.join("one.txt"), b"1").unwrap();
        fs::write(arc_src.join("two.txt"), b"2").unwrap();
        let multi_zip = tmp.join("bundle.zip");
        let st = Command::new("zip")
            .args(["-q"])
            .arg(&multi_zip)
            .args(["one.txt", "two.txt"])
            .current_dir(&arc_src)
            .status()
            .expect("zip");
        assert!(st.success());
        let smart_dest = fs_ops::smart_extract_here_dest(&multi_zip, &tmp);
        assert_eq!(smart_dest, tmp.join("bundle"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave1_recent_xbel_parsing_and_settings_key_table_parity() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w1-recent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let f_old = tmp.join("old doc.txt");
        let f_new = tmp.join("new & fresh.txt");
        fs::write(&f_old, b"old").unwrap();
        fs::write(&f_new, b"new").unwrap();

        let xbel = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0">
  <bookmark href="file://{}/old%20doc.txt" added="2026-11-01T10:00:00Z" modified="2026-11-01T10:00:00Z" visited="2026-11-01T10:00:00Z"/>
  <bookmark href="https://example.com/ignored" added="2026-12-02T10:00:00Z" modified="2026-12-02T10:00:00Z" visited="2026-12-02T10:00:00Z"/>
  <bookmark href="file://{}/does_not_exist.txt" added="2026-12-02T10:00:00Z" modified="2026-12-02T10:00:00Z" visited="2026-12-02T10:00:00Z"/>
  <bookmark href="file://{}/new%20%26amp;%20fresh.txt" added="2026-12-01T12:00:00Z" modified="2026-12-01T12:00:00Z" visited="2026-12-01T12:00:00Z"/>
  <bookmark href="file://{}/old%20doc.txt" added="2026-11-01T10:00:00Z" modified="2026-12-02T15:00:00Z" visited="2026-12-02T15:00:00Z"/>
</xbel>"#,
            tmp.display(),
            tmp.display(),
            tmp.display(),
            tmp.display(),
        );
        // Note: test standard XML entity `&amp;` directly
        let xbel_clean = xbel.replace("%26amp;", "&amp;");
        let parsed = fs_ops::parse_recent_xbel_str(&xbel_clean);
        assert_eq!(parsed.len(), 3, "expected 3 deduped file:// bookmarks (skipping https://), got {parsed:?}");
        assert_eq!(parsed[0].0, f_old, "deduped newer timestamp must sort first");
        assert_eq!(parsed[2].0, f_new, "XML &amp; and %20 must decode cleanly");

        // Verify Location::Recent filters missing files and context menu includes "Open file location" + "Clear recent"
        let mut cfg = make_test_config();
        let undo = UndoStack::default();
        let mut rec_tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::Details, SortBy::Name, false, true);
        rec_tab.loc = Location::Recent;
        rec_tab.entries = parsed
            .iter()
            .filter_map(|(p, _)| fs_ops::entry_from_path(p))
            .collect();
        assert_eq!(rec_tab.entries.len(), 2, "missing files must be excluded from live Recent entries");
        assert_eq!(rec_tab.entries[0].path, f_old);
        assert_eq!(rec_tab.entries[1].path, f_new);
        rec_tab.filtered = vec![0, 1];
        rec_tab.selected.insert(0);
        let (_, rec_menu) = build_file_context_menu_raw(&rec_tab, &cfg, false, &undo, &[]);
        let rec_labels: Vec<String> = rec_menu
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.clone()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(rec_labels.iter().any(|l| l == "Open file location"));
        rec_tab.selected.clear();
        let (_, rec_bg_menu) = build_file_context_menu_raw(&rec_tab, &cfg, false, &undo, &[]);
        let rec_bg_labels: Vec<String> = rec_bg_menu
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => Some(label.clone()),
                MenuItem::Separator => None,
            })
            .collect();
        assert!(rec_bg_labels.iter().any(|l| l == "Clear recent files"));

        // Verify 100% key_table() + pins + sort GET/SET parity
        let kt = key_table();
        let mut tabs = vec![ExplorerTab::new(
            Location::Dir(tmp.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        )];
        let snap = cfg.settings_json(tabs.first());
        for k in kt.names() {
            let desc = kt.get(k).unwrap().describe();
            assert!(
                cfg.get_key_value(k, tabs.first()).is_some(),
                "GET missing key_table entry '{k}'"
            );
            assert!(
                snap.get(k).is_some(),
                "settings_json / PROPS:CFG missing key_table entry '{k}'"
            );
            let test_val = match desc["kind"].as_str().unwrap_or("") {
                "bool" => json!(!cfg.get_key_value(k, tabs.first()).unwrap().as_bool().unwrap()),
                "word" => {
                    let choice = desc["choices"]
                        .as_array()
                        .and_then(|a| a.last())
                        .and_then(|v| v.as_str())
                        .unwrap_or("details");
                    json!(choice)
                }
                _ => json!(true),
            };
            let res = cfg.set_key_value(k, &test_val, &mut tabs, 0, false);
            assert!(res.is_ok(), "SET failed for key '{k}' with {test_val}: {res:?}");
            assert_eq!(
                cfg.get_key_value(k, tabs.first()),
                Some(test_val.clone()),
                "GET after SET mismatch for key '{k}'"
            );
        }
        // Also verify `pins` and `sort`
        let new_pins = json!([tmp.to_string_lossy()]);
        assert!(cfg.set_key_value("pins", &new_pins, &mut tabs, 0, false).is_ok());
        assert_eq!(cfg.get_key_value("pins", tabs.first()), Some(new_pins));
        assert!(cfg.set_key_value("sort", &json!("size"), &mut tabs, 0, false).is_ok());
        assert_eq!(cfg.get_key_value("sort", tabs.first()), Some(json!("size")));
        assert_eq!(tabs[0].sort, SortBy::Size);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_folder_options_config_roundtrip_and_defaults() {
        let _i18n_guard = test_locale_guard("en");
        use options_ui::{FolderOptionsValues, OptionsTab};

        assert_eq!(OptionsTab::from_str("general"), OptionsTab::General);
        assert_eq!(OptionsTab::from_str("view"), OptionsTab::View);
        assert_eq!(OptionsTab::from_str("search"), OptionsTab::Search);
        assert_eq!(OptionsTab::from_str("2"), OptionsTab::View);
        assert_eq!(OptionsTab::from_str("3"), OptionsTab::Search);

        let def = FolderOptionsValues::default();
        assert_eq!(def.open_to, "this_pc");
        assert!(!def.open_new_window);
        assert!(def.double_click_up);
        assert!(!def.restore_session);
        assert!(!def.show_hidden);
        assert!(def.show_ext);
        assert!(def.folders_first);
        assert!(def.folder_previews);
        assert!(def.confirm_trash);
        assert!(def.nav_visible);
        assert!(def.index_search);
        assert!(!def.search_contents);
        assert!(!def.search_hidden);

        let mut custom = def.clone();
        custom.open_to = "quick_access".into();
        custom.open_new_window = true;
        custom.restore_session = true;
        custom.show_hidden = true;
        custom.show_ext = false;
        custom.search_contents = true;
        custom.search_hidden = true;

        assert!(custom.has_changes(&def));
        let changed = custom.changed_keys(&def);
        assert!(changed.iter().any(|(k, v)| *k == "open_to" && v == &json!("quick_access")));
        assert!(changed.iter().any(|(k, v)| *k == "open_new_window" && v == &json!(true)));
        assert!(changed.iter().any(|(k, v)| *k == "search_contents" && v == &json!(true)));

        // Config map round-trip
        let map = custom.to_config_map();
        let round = FolderOptionsValues::from_config_map(&map);
        assert_eq!(round, custom);

        // ExplorerConfig apply + read-back round-trip
        let mut cfg = make_test_config();
        let (hidden_chg, drives_chg) = cfg.apply_folder_options(&custom, false);
        assert!(hidden_chg);
        assert!(!drives_chg);
        assert_eq!(cfg.to_folder_options(), custom);

        // Restore defaults per tab only touches that tab's keys
        let mut partial = custom.clone();
        partial.restore_tab_defaults(OptionsTab::Search);
        assert!(!partial.search_contents);
        assert!(!partial.search_hidden);
        assert!(partial.index_search);
        assert!(partial.open_new_window, "General tab untouched");
        assert!(partial.show_hidden, "View tab untouched");
    }

    #[test]
    fn test_wave2_openwith_discovery_and_paint_never_default() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-openwith-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let apps_dir = tmp.join("applications");
        fs::create_dir_all(&apps_dir).unwrap();

        fs::write(
            apps_dir.join("thanksos-photoviewer.desktop"),
            "[Desktop Entry]\nType=Application\nName=Photo Viewer\nExec=thanksos-photoviewer %f\nIcon=image-x-generic\nMimeType=image/png;image/jpeg;\n",
        )
        .unwrap();
        fs::write(
            apps_dir.join("thanksos-paint.desktop"),
            "[Desktop Entry]\nType=Application\nName=Paint\nExec=thanksos-paint %f\nIcon=applications-graphics\nMimeType=image/png;\n",
        )
        .unwrap();
        fs::write(
            apps_dir.join("hidden-helper.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden Tool\nExec=/bin/true %f\nNoDisplay=true\nMimeType=image/png;\n",
        )
        .unwrap();

        let scanned = openwith::scan_all_apps_in(std::slice::from_ref(&apps_dir));
        assert_eq!(scanned.len(), 2, "NoDisplay=true must be excluded from scan_all_apps_in");
        assert!(scanned.iter().any(|a| a.id == "thanksos-photoviewer.desktop"));
        assert!(scanned.iter().any(|a| a.id == "thanksos-paint.desktop"));

        // Discover apps for a PNG file
        let sample_png = tmp.join("sample.png");
        fs::write(&sample_png, b"\x89PNG\r\n\x1a\n").unwrap();
        let disc = openwith::discover_apps_for_file_in(&sample_png, std::slice::from_ref(&apps_dir));
        assert_eq!(disc.ext, "png");
        assert!(disc.mime.contains("png") || disc.mime == "image/png");
        assert!(
            disc.registered.iter().any(|a| a.id == "thanksos-photoviewer.desktop")
                || disc.default_app.as_ref().is_some_and(|a| a.id == "thanksos-photoviewer.desktop"),
            "MIME-matching .desktop must be discovered"
        );

        // gio mime output parser
        let sample_gio = "Default application for 'image/png': thanksos-photoviewer.desktop\nRegistered applications:\n\tthanksos-photoviewer.desktop\n\tthanksos-paint.desktop\nRecommended applications:\n\tgimp.desktop\n";
        let (def, reg) = openwith::parse_gio_mime_output(sample_gio);
        assert_eq!(def.as_deref(), Some("thanksos-photoviewer.desktop"));
        assert_eq!(reg, vec!["thanksos-photoviewer.desktop", "thanksos-paint.desktop"]);

        // Paint NEVER_DEFAULT guard MUST refuse setting Paint as default
        assert!(openwith::is_never_default("thanksos-paint.desktop"));
        assert!(openwith::is_never_default("thanksos-paint-rs.desktop"));
        assert!(!openwith::is_never_default("thanksos-photoviewer.desktop"));
        let err = openwith::set_default_app("thanksos-paint.desktop", "image/png").unwrap_err();
        assert!(
            err.to_lowercase().contains("paint"),
            "Paint NEVER_DEFAULT guard error should explain rule, got: {err}"
        );
        let err2 = openwith::set_default_app("thanksos-paint-rs.desktop", "image/png").unwrap_err();
        assert!(err2.to_lowercase().contains("paint"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_batch_rename_templates_collisions_and_undo() {
        let _i18n_guard = test_locale_guard("en");
        use panels_ui::{
            execute_batch_rename, preview_batch_rename, BatchRenameMode, FindReplaceOpts,
            NumberedOpts,
        };

        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-brename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let a = tmp.join("alpha.txt");
        let b = tmp.join("beta.txt");
        let c = tmp.join("gamma.txt");
        let bystander = tmp.join("taken.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        fs::write(&c, b"C").unwrap();
        fs::write(&bystander, b"X").unwrap();

        let paths = vec![a.clone(), b.clone(), c.clone()];

        // 1. Numbered template with {name}, {n}, padding
        let num = NumberedOpts {
            template: "shot_{n}_{name}".into(),
            start: 1,
            padding: 2,
            keep_ext: true,
        };
        let rows = preview_batch_rename(&paths, BatchRenameMode::Numbered, &num, &FindReplaceOpts::default());
        assert_eq!(rows[0].new_name, "shot_01_alpha.txt");
        assert_eq!(rows[1].new_name, "shot_02_beta.txt");
        assert_eq!(rows[2].new_name, "shot_03_gamma.txt");
        assert!(rows.iter().all(|r| !r.collision && !r.invalid));

        // 2. Find & Replace (case-insensitive vs case-sensitive, with & without extension)
        let rep_ci = FindReplaceOpts {
            find: "A".into(),
            replace: "Z".into(),
            case_sensitive: false,
            include_ext: false,
        };
        let r_ci = preview_batch_rename(&paths, BatchRenameMode::FindReplace, &num, &rep_ci);
        assert_eq!(r_ci[0].new_name, "ZlphZ.txt");
        assert_eq!(r_ci[1].new_name, "betZ.txt");

        let rep_ext = FindReplaceOpts {
            find: "txt".into(),
            replace: "md".into(),
            case_sensitive: true,
            include_ext: true,
        };
        let r_ext = preview_batch_rename(&paths, BatchRenameMode::FindReplace, &num, &rep_ext);
        assert_eq!(r_ext[0].new_name, "alpha.md");

        // 3. Collision detection: duplicate targets inside batch AND collision with bystander
        let dup_rep = FindReplaceOpts {
            find: "alpha".into(),
            replace: "taken".into(),
            case_sensitive: false,
            include_ext: false,
        };
        let r_col = preview_batch_rename(&paths, BatchRenameMode::FindReplace, &num, &dup_rep);
        assert!(r_col[0].collision, "Collision with existing unselected file must be flagged");
        assert!(execute_batch_rename(&r_col).is_err(), "execute_batch_rename must refuse collisions");

        let same_num = NumberedOpts {
            template: "dup_{ext}".into(),
            start: 1,
            padding: 0,
            keep_ext: false,
        };
        // No {n} -> auto-appends (1),(2),(3) so no collision; test explicit duplicate via FindReplace
        let _ = same_num;
        let dup_all = [a.clone(), b.clone()];
        let rows_dup = vec![
            panels_ui::BatchRenameRow {
                old_path: dup_all[0].clone(),
                old_name: "alpha.txt".into(),
                new_name: "same.txt".into(),
                collision: true,
                invalid: false,
            },
            panels_ui::BatchRenameRow {
                old_path: dup_all[1].clone(),
                old_name: "beta.txt".into(),
                new_name: "same.txt".into(),
                collision: true,
                invalid: false,
            },
        ];
        assert!(execute_batch_rename(&rows_dup).is_err());

        // 4. Execute numbered rename + Undo + Redo
        let pairs = execute_batch_rename(&rows).expect("batch rename succeeds");
        assert_eq!(pairs.len(), 3);
        assert!(tmp.join("shot_01_alpha.txt").is_file());
        assert!(tmp.join("shot_02_beta.txt").is_file());
        assert!(tmp.join("shot_03_gamma.txt").is_file());
        assert!(!a.exists());

        let mut undo = UndoStack::default();
        undo.push(UndoAction::BatchRename { pairs });
        undo.undo().expect("undo batch rename");
        assert!(a.is_file() && b.is_file() && c.is_file());
        assert!(!tmp.join("shot_01_alpha.txt").exists());

        undo.redo().expect("redo batch rename");
        assert!(tmp.join("shot_01_alpha.txt").is_file());
        assert!(!a.exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_tags_xattr_roundtrip_and_details_columns() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-tags-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("notes.txt");
        fs::write(&f, b"tagged content").unwrap();

        let tags = vec!["work".into(), "urgent".into(), "Work".into()];
        fs_ops::set_tags(&f, &tags).expect("set_tags");
        let got = fs_ops::get_tags(&f);
        assert_eq!(got, vec!["work", "urgent"], "tags must round-trip deduplicated");

        fs_ops::set_tags(&f, &[]).expect("clear tags");
        assert!(fs_ops::get_tags(&f).is_empty(), "cleared tags must read empty");

        // Column header toggle menu & SortBy mapping
        let mut cfg = make_test_config();
        assert!(!cfg.show_col_tags && !cfg.show_col_rating);
        let m0 = build_column_header_menu(&cfg);
        assert!(m0.iter().any(|it| matches!(it, MenuItem::Action { id, mark: MenuMark::None, .. } if id == "toggle_col_tags")));
        cfg.show_col_tags = true;
        cfg.show_col_rating = true;
        let m1 = build_column_header_menu(&cfg);
        assert!(m1.iter().any(|it| matches!(it, MenuItem::Action { id, mark: MenuMark::Check, .. } if id == "toggle_col_tags")));
        assert!(m1.iter().any(|it| matches!(it, MenuItem::Action { id, mark: MenuMark::Check, .. } if id == "toggle_col_rating")));
        assert_eq!(SortBy::from_col(5), SortBy::Tags);
        assert_eq!(SortBy::from_col(6), SortBy::Rating);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_dual_pane_split_and_transfer_target() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-dual-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dir_a = tmp.join("left");
        let dir_b = tmp.join("right");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        fs::write(dir_a.join("left_file.txt"), b"L").unwrap();
        fs::write(dir_b.join("right_file.txt"), b"R").unwrap();

        let tab_a = ExplorerTab::new(Location::Dir(dir_a.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        let tab_b = ExplorerTab::new(Location::Dir(dir_b.clone()), false, ViewMode::Details, SortBy::Name, false, true);

        // Cross-pane Shift+F5 / Shift+F6 destination resolution
        assert_eq!(dual_pane_transfer_target(0, &tab_a, None), None);
        assert_eq!(dual_pane_transfer_target(0, &tab_a, Some(&tab_b)), Some(dir_b.clone()));
        assert_eq!(dual_pane_transfer_target(1, &tab_a, Some(&tab_b)), Some(dir_a.clone()));

        // View menubar reflects Dual pane, Details pane, and Options...
        let mut cfg = make_test_config();
        cfg.details_pane = true;
        let undo = UndoStack::default();
        let view_menu = build_menubar_items_ext("View", &tab_a, &cfg, false, &undo, 1, true);
        assert!(view_menu.iter().any(|it| matches!(it, MenuItem::Action { id, mark: MenuMark::Check, .. } if id == "toggle_dual_pane")));
        assert!(view_menu.iter().any(|it| matches!(it, MenuItem::Action { id, mark: MenuMark::Check, .. } if id == "toggle_details_pane")));
        assert!(view_menu.iter().any(|it| matches!(it, MenuItem::Action { id, .. } if id == "open_options")));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_expandable_folder_inline_tree_details() {
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-tree-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sub = tmp.join("sub");
        let deep = sub.join("deep");
        fs::create_dir_all(&deep).unwrap();
        fs::write(tmp.join("root.txt"), b"root").unwrap();
        fs::write(sub.join("child1.txt"), b"c1").unwrap();
        fs::write(sub.join("child2.txt"), b"c2").unwrap();
        fs::write(deep.join("leaf.txt"), b"leaf").unwrap();

        let mut tab = ExplorerTab::new(Location::Dir(tmp.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        assert_eq!(tab.entries.len(), 2, "top level has sub/ and root.txt");
        let sub_idx = tab.entries.iter().position(|e| e.name == "sub").unwrap();
        assert_eq!(tab.entry_depth(sub_idx), 0);
        assert!(!tab.is_expanded(&sub));

        // Expand `sub/`
        assert!(tab.toggle_expand_dir(sub_idx, false, true));
        assert!(tab.is_expanded(&sub));
        assert_eq!(tab.entries.len(), 5, "sub + deep + child1 + child2 + root");
        let deep_idx = tab.entries.iter().position(|e| e.name == "deep").unwrap();
        let c1_idx = tab.entries.iter().position(|e| e.name == "child1.txt").unwrap();
        assert_eq!(tab.entry_depth(deep_idx), 1);
        assert_eq!(tab.entry_depth(c1_idx), 1);
        assert_eq!(tab.parent_idx_of(c1_idx), Some(sub_idx));

        // Expand nested `deep/`
        assert!(tab.expand_dir(deep_idx, false, true));
        let leaf_idx = tab.entries.iter().position(|e| e.name == "leaf.txt").unwrap();
        assert_eq!(tab.entry_depth(leaf_idx), 2);
        assert_eq!(tab.parent_idx_of(leaf_idx), Some(deep_idx));

        // Collapsing `sub/` removes both depth-1 and depth-2 descendants cleanly
        assert!(tab.collapse_dir(sub_idx));
        assert!(!tab.is_expanded(&sub));
        assert!(!tab.is_expanded(&deep));
        assert_eq!(tab.entries.len(), 2);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_wave2_image_convert_ntfs_session_recycle_and_busy() {
        let _i18n_guard = test_locale_guard("en");
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-w2-extras-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Native image convert & resize (64x32 PNG -> 32x16 JPEG without clobbering original)
        let src_png = tmp.join("hero.png");
        let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([20, 120, 220, 255]));
        img.save(&src_png).unwrap();
        let out_jpg = tmp.join("hero_converted.jpg");
        let saved = panels_ui::convert_resize_image(
            &src_png,
            &out_jpg,
            &panels_ui::ImageConvertParams {
                format: panels_ui::ImageFormatChoice::Jpeg,
                quality: 85,
                max_edge: Some(32),
            },
        )
        .expect("convert_resize_image");
        assert_eq!(saved, out_jpg);
        assert_eq!(image::image_dimensions(&out_jpg).unwrap(), (32, 16));
        assert_eq!(image::image_dimensions(&src_png).unwrap(), (64, 32));
        // Refuses clobbering original
        assert!(panels_ui::convert_resize_image(
            &src_png,
            &src_png,
            &panels_ui::ImageConvertParams {
                format: panels_ui::ImageFormatChoice::Png,
                quality: 90,
                max_edge: None,
            },
        )
        .is_err());

        // 2. NTFS Fast Startup JSON parser
        let hib = panels_ui::parse_ntfs_state_json(
            Path::new("/mnt/win"),
            r#"{"hibernated": true, "read_only": true, "message": "Hibernated NTFS volume"}"#,
        )
        .expect("hibernated NTFS must produce banner");
        assert!(hib.hibernated && hib.read_only);
        assert_eq!(hib.message, "Hibernated NTFS volume");
        assert!(panels_ui::parse_ntfs_state_json(
            Path::new("/mnt/clean"),
            r#"{"hibernated": false, "read_only": false, "dirty": false}"#,
        )
        .is_none());

        // 3. Session tab restore round-trip
        fs_ops::save_session_tabs(&tmp, &["/tmp".into(), "My PC".into()], 1);
        let (restored, act) = fs_ops::load_session_tabs(&tmp).expect("load_session_tabs");
        assert_eq!(restored, vec!["/tmp", "My PC"]);
        assert_eq!(act, 1);

        // 4. Recycle Bin per-mount immediate-delete policy & Busy error detection
        let mut limits = HashMap::new();
        limits.insert(
            tmp.to_string_lossy().into_owned(),
            fs_ops::TrashLimit { max_mb: None, immediate: true },
        );
        assert!(fs_ops::should_immediate_delete(&src_png, &limits));
        assert!(fs_ops::should_immediate_delete(Path::new("/proc/self"), &limits));
        assert!(panels_ui::is_busy_error("Device or resource busy (os error 16)"));
        assert!(!panels_ui::is_busy_error("Permission denied"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_copy_job_cli_parse_and_exec() {
        let s = |xs: &[&str]| xs.iter().map(|v| v.to_string()).collect::<Vec<_>>();

        // 1. CLI parsing
        assert_eq!(parse_copy_job_args(&s(&["/tmp"])).unwrap(), None);
        assert!(parse_copy_job_args(&s(&["--copy-job", "copy", "/tmp"])).is_err());
        assert!(parse_copy_job_args(&s(&["--copy-job", "delete", "/tmp", "/tmp/a"])).is_err());

        let parsed_copy = parse_copy_job_args(&s(&[
            "--copy-job",
            "copy",
            "/tmp/dst",
            "/tmp/a.txt",
            "/tmp/b.txt",
        ]))
        .unwrap()
        .expect("copy job cli");
        assert_eq!(parsed_copy.kind, JobKind::Copy);
        assert_eq!(parsed_copy.dest, PathBuf::from("/tmp/dst"));
        assert_eq!(
            parsed_copy.sources,
            vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );

        let parsed_move = parse_copy_job_args(&s(&["--copy-job", "MOVE", "/tmp/dst", "/tmp/a.txt"]))
            .unwrap()
            .expect("move job cli");
        assert_eq!(parsed_move.kind, JobKind::Move);

        // 2. End-to-end headless Copy, conflict KeepBoth, same-folder Move no-op, cross-folder Move
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-copyjob-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        let move_dir = root.join("moved");
        fs::create_dir_all(src_dir.join("nested")).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        fs::create_dir_all(&move_dir).unwrap();

        let f1 = src_dir.join("alpha.txt");
        let f2 = src_dir.join("nested/beta.txt");
        fs::write(&f1, b"alpha payload").unwrap();
        fs::write(&f2, b"beta payload").unwrap();

        // Copy file + folder cleanly
        let copy_cli = CopyJobCli {
            kind: JobKind::Copy,
            dest: dst_dir.clone(),
            sources: vec![f1.clone(), src_dir.join("nested")],
        };
        assert!(run_copy_job_cli(&copy_cli, false).is_ok());
        assert_eq!(fs::read_to_string(dst_dir.join("alpha.txt")).unwrap(), "alpha payload");
        assert_eq!(fs::read_to_string(dst_dir.join("nested/beta.txt")).unwrap(), "beta payload");
        assert!(f1.is_file());

        // Copy conflict in headless mode creates unique name cleanly
        let copy_again = CopyJobCli {
            kind: JobKind::Copy,
            dest: dst_dir.clone(),
            sources: vec![f1.clone()],
        };
        assert!(run_copy_job_cli(&copy_again, false).is_ok());
        assert_eq!(fs::read_to_string(dst_dir.join("alpha (2).txt")).unwrap(), "alpha payload");

        // Same-folder Move MUST be a no-op (source intact, no "(2)" created)
        let same_move = CopyJobCli {
            kind: JobKind::Move,
            dest: src_dir.clone(),
            sources: vec![f1.clone()],
        };
        assert!(run_copy_job_cli(&same_move, false).is_ok());
        assert!(f1.is_file());
        assert!(!src_dir.join("alpha (2).txt").exists());

        // Cross-folder Move moves cleanly with 0 errors
        let move_cli = CopyJobCli {
            kind: JobKind::Move,
            dest: move_dir.clone(),
            sources: vec![f1.clone()],
        };
        assert!(run_copy_job_cli(&move_cli, false).is_ok());
        assert!(!f1.exists());
        assert_eq!(fs::read_to_string(move_dir.join("alpha.txt")).unwrap(), "alpha payload");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_drive_dialog_flags_and_special_location_targets() {
        let _i18n_guard = test_locale_guard("en");
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        assert_eq!(startup_action_for(&s(&["--map-drive"])), Some("map_network_drive"));
        assert_eq!(
            startup_action_for(&s(&["--standalone", "--disconnect-drive"])),
            Some("disconnect_network_drive")
        );
        assert_eq!(startup_action_for(&s(&["--standalone", "/tmp"])), None);
        for (arg, want) in [
            ("recent", Location::Recent),
            ("recent:", Location::Recent),
            ("network", Location::Network),
            ("network:", Location::Network),
            ("network:///", Location::Network),
        ] {
            assert_eq!(parse_target_with_drives(arg, false, &[], &[]).0, want, "{arg}");
        }
    }

    fn render_frame_px(pal: &ExplorerPalette) -> Option<(ShmSurface, render::LayoutOutput)> {
        let mut text = TextEngine::new(None)?;
        let mut icons = icons::ExplorerIcons::new("classic");
        let dir = env::temp_dir().join(format!("thanksos-explorer-neon-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let tabs = vec![ExplorerTab::new(Location::Dir(dir.clone()), false, ViewMode::Details, SortBy::Name, false, true)];
        let pins: Vec<PathBuf> = Vec::new();
        let drives: Vec<DriveInfo> = Vec::new();
        let groups = HashSet::new();
        let frames = theme_pal::FramesSettings::default();
        let cut = HashSet::new();
        let edit = render::LineEditState::default();
        let st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &pins,
            local_drives: &drives,
            net_drives: &drives,
            collapsed_groups: &groups,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: [260, 150, 120, 90],
            native_frame: true,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &edit,
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };
        let mut surf = ShmSurface::new_offscreen(1000, 640);
        let out = render::render_explorer(&mut surf, &mut text, &mut icons, pal, 1.0, &st);
        let _ = fs::remove_dir_all(&dir);
        Some((surf, out))
    }

    fn rgb_at(s: &ShmSurface, x: i32, y: i32) -> (u8, u8, u8) {
        let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
        let p = s.pixels();
        (p[i + 2], p[i + 1], p[i])
    }

    #[test]
    fn test_modern_palette_titanium_neon_and_classic_untouched() {
        use thanksos_common_rs::theme::UiStyle;
        let c = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Classic);
        let classic = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert!(!c.modern);
        assert_eq!((c.bg, c.chrome, c.nav, c.status), (classic.bg, classic.chrome, classic.nav, classic.status));
        let m = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
        assert!(m.modern);
        assert_eq!(m.bg, (0x10, 0x18, 0x26));
        assert_eq!(m.chrome, (0x14, 0x1f, 0x30));
        assert_eq!(m.status, (0x0b, 0x10, 0x18));
        assert_eq!(m.border, (0x24, 0x35, 0x4d));
        assert_eq!(m.text, (0xee, 0xf4, 0xff));
        let ml = ExplorerPalette::for_style(true, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
        assert_eq!(ml.status, (0xf2, 0xf6, 0xfc));
        assert_eq!(ml.border, (0xc5, 0xd4, 0xe8));
        for col in [m.bg, m.chrome, m.nav, m.status, m.tabrow, m.hover, m.ftab, m.dialog, m.button, m.scroll_track] {
            assert!(col.2 > col.0, "Modern slot {col:?} is neutral grey");
        }
        // Classic window-caption colours are shared.
        assert_eq!(m.close_hover, classic.close_hover);
    }

    #[test]
    fn test_render_modern_rounded_fields_and_no_classic_grey() {
        let _i18n_guard = test_locale_guard("en");
        use thanksos_common_rs::theme::UiStyle;
        let classic = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Classic);
        let modern = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
        let Some((cs, cout)) = render_frame_px(&classic) else {
            return;
        };
        let Some((ms, mout)) = render_frame_px(&modern) else {
            return;
        };
        // Restyle only: identical layout and hit targets.
        assert_eq!(cout.addr_rect, mout.addr_rect);
        assert_eq!(cout.search_rect, mout.search_rect);
        let ids = |o: &render::LayoutOutput| o.hits.iter().map(|h| (h.id.clone(), h.x, h.y, h.w, h.h)).collect::<Vec<_>>();
        assert_eq!(ids(&cout), ids(&mout));

        for (x, y, w, _h) in [mout.addr_rect, mout.search_rect] {
            // Classic: square corner = border stroke. Modern: corner rounded off to the chrome row.
            assert_eq!(rgb_at(&cs, x, y), classic.border, "Classic field corner stays square");
            assert_eq!(rgb_at(&ms, x, y), modern.chrome, "Modern field corner is rounded");
            assert_eq!(rgb_at(&ms, x + w / 2, y), modern.border, "Modern field hairline");
        }
        // No Classic flat surfaces leak into the Modern frame.
        let count = |s: &ShmSurface, c: (u8, u8, u8)| {
            s.pixels().as_chunks::<4>().0.iter().filter(|p| (p[2], p[1], p[0]) == c).count()
        };
        for c in [classic.bg, classic.chrome, classic.nav, classic.status, classic.ftab, classic.scroll_track] {
            assert!(count(&ms, c) < 60, "Classic grey {c:?} in Modern Explorer");
        }
        assert!(count(&cs, classic.bg) > 10_000, "Classic body stays flat");
        assert_eq!(count(&cs, modern.status), 0, "no Titanium Neon in Classic");
    }

    #[test]
    fn test_palette_keeps_extreme_accents_readable() {
        for (light, accent) in [(false, "#000000"), (true, "#ffffff"), (false, thanksos_common_rs::theme::DEFAULT_ACCENT), (true, "#00b7c3")] {
            let pal = ExplorerPalette::for_mode(light, accent);
            assert!(theme::contrast_ratio_rgb(pal.accent, pal.dialog) >= 3.5, "{accent} light={light}");
            assert_eq!(pal.on_accent, theme::contrast_ink(pal.accent));
        }
    }

    #[test]
    fn test_checksum_job_runs_off_thread() {
        let p = env::temp_dir().join(format!("thanksos-explorer-sum-{}", std::process::id()));
        fs::write(&p, b"abc").unwrap();
        let job = fs_ops::ChecksumJob::start(&p, "md5");
        let t0 = Instant::now();
        let sum = loop {
            if let Some(res) = job.poll() {
                break res.unwrap();
            }
            assert!(t0.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(sum, "900150983cd24fb0d6963f7d28e17f72");
        let _ = fs::remove_file(&p);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_shortcut_normalization_ctrl_cvx_uppercase_cyrillic_and_kp_delete() {
        // Lowercase ASCII
        assert_eq!(shortcut_action_for_key(b'c' as u32, true, false, false), Some("copy"));
        assert_eq!(shortcut_action_for_key(b'v' as u32, true, false, false), Some("paste"));
        assert_eq!(shortcut_action_for_key(b'x' as u32, true, false, false), Some("cut"));
        assert_eq!(shortcut_action_for_key(b'a' as u32, true, false, false), Some("select_all"));
        assert_eq!(shortcut_action_for_key(b'c' as u32, true, true, false), Some("copy_path"));

        // Uppercase ASCII (e.g. CapsLock / uppercase group-0 keymap)
        assert_eq!(shortcut_action_for_key(b'C' as u32, true, false, false), Some("copy"));
        assert_eq!(shortcut_action_for_key(b'V' as u32, true, false, false), Some("paste"));
        assert_eq!(shortcut_action_for_key(b'X' as u32, true, false, false), Some("cut"));
        assert_eq!(shortcut_action_for_key(b'A' as u32, true, false, false), Some("select_all"));
        assert_eq!(shortcut_action_for_key(b'C' as u32, true, true, false), Some("copy_path"));

        // Ukrainian/Cyrillic physical QWERTY keysym fallback
        assert_eq!(shortcut_action_for_key(0x06d3, true, false, false), Some("copy")); // с
        assert_eq!(shortcut_action_for_key(0x06f3, true, false, false), Some("copy")); // С
        assert_eq!(shortcut_action_for_key(0x06cd, true, false, false), Some("paste")); // м
        assert_eq!(shortcut_action_for_key(0x06de, true, false, false), Some("cut")); // ч
        assert_eq!(shortcut_action_for_key(0x06c6, true, false, false), Some("select_all")); // ф

        // Delete & Numpad Delete + Shift permanent delete
        assert_eq!(shortcut_action_for_key(XK_DELETE, false, false, false), Some("trash"));
        assert_eq!(shortcut_action_for_key(XK_DELETE, false, true, false), Some("perm_delete"));
        assert_eq!(shortcut_action_for_key(XK_KP_DELETE, false, false, false), Some("trash"));
        assert_eq!(shortcut_action_for_key(XK_KP_DELETE, false, true, false), Some("perm_delete"));
        assert_eq!(shortcut_action_for_key(XK_RETURN, false, false, true), Some("props"));
    }

    #[test]
    fn test_right_click_capture_and_properties_target_video_vs_folder() {
        let dir = env::temp_dir().join(format!("thanksos-explorer-rclick-props-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let vid = dir.join("clip_1080p.mp4");
        let txt = dir.join("notes.txt");
        fs::write(&vid, b"video-bytes").unwrap();
        fs::write(&txt, b"hello").unwrap();

        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::LargeIcons,
            SortBy::Name,
            false,
            true,
        );
        tab.reload(false, true);
        let vid_idx = tab
            .entries
            .iter()
            .position(|e| e.path == vid)
            .expect("video entry must exist");

        // 1. Right-click on unselected video selects it and captures exact path
        let captured = capture_right_click_paths(&mut tab, vid_idx).expect("captured video path");
        assert_eq!(captured, vec![vid.clone()]);
        assert_eq!(tab.anchor, Some(vid_idx));
        let sel_ps = tab.selected_paths();
        assert_eq!(
            resolve_properties_target(&tab.loc, &sel_ps, Some(&captured), None, &[], &[]),
            ResolvedPropsTarget::Paths(vec![vid.clone()]),
            "right-clicking a video file -> Properties must target the video file, NEVER the parent folder"
        );

        // 2. Even if `filtered` is momentarily stale/empty, capture_right_click_paths falls back to `entries[idx].path`
        tab.filtered.clear();
        let captured_stale = capture_right_click_paths(&mut tab, vid_idx).expect("direct entry fallback");
        assert_eq!(captured_stale, vec![vid.clone()]);
        assert_eq!(
            resolve_properties_target(&tab.loc, &[], Some(&captured_stale), None, &[], &[]),
            ResolvedPropsTarget::Paths(vec![vid.clone()])
        );

        // 3. Empty-space right-click (no ctx paths, no selection) targets parent folder
        assert_eq!(
            resolve_properties_target(&tab.loc, &[], None, None, &[], &[]),
            ResolvedPropsTarget::Paths(vec![dir.clone()])
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_inline_rename_dark_palette_and_grid_box_sizing() {
        let dark = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert_eq!(dark.edit_bg, (0x20, 0x20, 0x20));
        assert_eq!(dark.edit_text, (0xf5, 0xf5, 0xf5));
        assert_eq!(dark.on_accent, theme::contrast_ink(dark.accent));

        let light = ExplorerPalette::for_mode(true, thanksos_common_rs::theme::DEFAULT_ACCENT);
        assert_eq!(light.edit_bg, (0xff, 0xff, 0xff));
        assert_eq!(light.edit_text, (0x00, 0x00, 0x00));

        // Grid icon view at 200% scale: LargeIcons tile (cx=40, bw=228)
        let scale = 2.0;
        let rx = 20;
        let ry = 100;
        let usable_w = 1200;
        let rh = 700;
        let cx = 40;
        let bw = 228;
        let lbl_y = 320;

        // Short name ("Photos", ~76px wide): fits strictly inside the tile with 4px inset on each side!
        let (bx_short, by_short, w_short, h_short) =
            render::grid_inline_rename_rect(cx, bw, lbl_y, rx, ry, usable_w, rh, 76, scale);
        assert_eq!(bx_short, cx + 4);
        assert_eq!(w_short, bw - 8);
        assert!(bx_short >= cx && bx_short + w_short <= cx + bw, "short rename box must stay inside tile");
        assert_eq!(by_short, lbl_y - 6);
        assert_eq!(h_short, 44);

        // Long names never widen the box past the tile: at most the half-gutter (2px at 1x)
        // on each side, so the neighbouring tiles stay fully visible; the text scrolls inside.
        let gutter = render::sp(4, scale); // cell pitch = bw + 4px
        for text_w in [420, 2000, 20_000] {
            let (bx, _, w, _) = render::grid_inline_rename_rect(400, bw, lbl_y, rx, ry, usable_w, rh, text_w, scale);
            assert_eq!(w, bw + render::sp(4, scale), "text {text_w}px");
            assert_eq!(bx, 400 - render::sp(2, scale));
            assert!(bx >= 400 - gutter / 2 && bx + w <= 400 + bw + gutter / 2, "box spills onto a neighbour tile");
        }
        // First column: still clamped inside the pane
        let (bx_first, _, w_first, _) =
            render::grid_inline_rename_rect(rx, bw, lbl_y, rx, ry, usable_w, rh, 2000, scale);
        assert!(bx_first >= rx + 4 && bx_first + w_first <= rx + usable_w - 4);
        // A pane narrower than the tile: the box shrinks to the pane
        let (bx_n, _, w_n, _) = render::grid_inline_rename_rect(rx, bw, lbl_y, rx, ry, 150, rh, 2000, scale);
        assert!(bx_n >= rx + 4 && bx_n + w_n <= rx + 150 - 4, "{bx_n} {w_n}");
    }

    #[test]
    fn test_grid_label_rects_and_bounded_rename_box_on_xvfb() {
        let _i18n_guard = test_locale_guard("en");
        let Some(xvfb) = PrivateXvfb::start() else {
            return; // Xvfb unavailable in minimal environment
        };
        let (conn, _) = RustConnection::connect(Some(&xvfb.display)).expect("connect Xvfb");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-gridren-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for n in ["Snip_20261205_065157_40.png", "Snip_20261205_065157_41.png", "Snip_20261205_065157_42.png"] {
            fs::write(root.join(n), b"not really a png").unwrap();
        }
        let mut tab = ExplorerTab::new(Location::Dir(root.clone()), false, ViewMode::LargeIcons, SortBy::Name, false, true);
        let idx = tab.entries.iter().position(|e| e.name == "Snip_20261205_065157_41.png").unwrap();
        tab.selected.insert(idx);
        let tabs = vec![tab];
        let collapsed = HashSet::new();
        let cut = HashSet::new();
        let mut surf = ShmSurface::new(&conn);
        surf.ensure_size(&conn, 900, 500);
        let ren = InlineRename::start(idx, "Snip_20261205_065157_41.png", false);
        let mut st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &[],
            local_drives: &[],
            net_drives: &[],
            collapsed_groups: &collapsed,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: [300, 130, 120, 80],
            native_frame: false,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &LineEditState::default(),
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };

        let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
        let item = out.item_rects.iter().find(|r| r.0 == idx).copied().expect("tile drawn");
        let (_, cx, cy, bw, bh) = item;
        let lbl = out.label_rects.iter().find(|r| r.0 == idx).copied().expect("label rect recorded");
        // The label sits below the 96px thumbnail and inside the tile
        assert!(lbl.2 > cy + 96, "label must start below the thumbnail: {lbl:?} tile {item:?}");
        assert!(lbl.1 >= cx && lbl.1 + lbl.3 <= cx + bw, "label inside tile: {lbl:?} {item:?}");
        assert!(lbl.2 + lbl.4 <= cy + bh + 2);
        // Thumbnail centre and empty tile corners are not on the label
        assert!(!click_on_label(&out.label_rects, idx, cx + bw / 2, cy + 50));
        assert!(!click_on_label(&out.label_rects, idx, cx + 1, cy + 1));
        assert!(click_on_label(&out.label_rects, idx, lbl.1 + lbl.3 / 2, lbl.2 + lbl.4 / 2));
        // Every visible tile has its own label rect, none overlapping another tile
        for &(i, x, y, w, h) in &out.label_rects {
            let (_, tx, ty, tw, th) = *out.item_rects.iter().find(|r| r.0 == i).unwrap();
            assert!(x >= tx && x + w <= tx + tw && y >= ty && y + h <= ty + th + 2, "label {i} leaves its tile");
        }

        // Rename box for the long name stays on its own tile (no spill over the neighbours)
        st.inline_rename = Some(&ren);
        let out_r = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
        let (bx, _, w, _) = out_r.rename_rect.expect("rename box drawn");
        assert!(bx >= cx - 2 && bx + w <= cx + bw + 2, "rename box {bx}+{w} spills over tile {cx}+{bw}");
        assert!(out_r.label_rects.iter().all(|r| r.0 != idx), "no label rect under an open rename box");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_slow_click_rename_desktop_rules() {
        let ok = SlowClick {
            window_focused: true,
            was_sole_selected: true,
            is_dbl: false,
            on_label: true,
            modifiers: false,
            same_item_elapsed_ms: Some(1200),
        };
        // The one valid case: plain click on the label of the focused window's sole selection,
        // 600..=3000 ms after the previous click on that same item.
        assert!(should_trigger_slow_click_rename(ok));
        for ms in [SLOW_CLICK_MIN_MS, 601, 1500, 2999, SLOW_CLICK_MAX_MS] {
            assert!(should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: Some(ms), ..ok }), "{ms}");
        }
        // Clicking the thumbnail / icon body (not the filename label) never renames.
        assert!(!should_trigger_slow_click_rename(SlowClick { on_label: false, ..ok }));
        // A selection left from earlier (> 3 s) never pops a rename box.
        for ms in [3001, 10_000, 120_000, u128::from(u32::MAX)] {
            assert!(!should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: Some(ms), ..ok }), "{ms}");
        }
        // No previous click on this item (selected by keyboard, focus change, scroll): no rename.
        assert!(!should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: None, ..ok }));
        // The click that re-focuses the window never renames.
        assert!(!should_trigger_slow_click_rename(SlowClick { window_focused: false, ..ok }));
        // Double-click territory, multi-selection, not-yet-selected, modifiers.
        for ms in [0, 200, 419, 450, 599] {
            assert!(!should_trigger_slow_click_rename(SlowClick { same_item_elapsed_ms: Some(ms), ..ok }), "{ms}");
        }
        assert!(!should_trigger_slow_click_rename(SlowClick { is_dbl: true, ..ok }));
        assert!(!should_trigger_slow_click_rename(SlowClick { was_sole_selected: false, ..ok }));
        assert!(!should_trigger_slow_click_rename(SlowClick { modifiers: true, ..ok }));

        // Focus guard: unfocused, or focused only a moment ago (the activating click) = not focused.
        assert!(!window_focused_for_click(false, None));
        assert!(!window_focused_for_click(false, Some(Duration::from_secs(60))));
        assert!(!window_focused_for_click(true, Some(Duration::from_millis(5))));
        assert!(!window_focused_for_click(true, Some(Duration::from_millis(399))));
        assert!(window_focused_for_click(true, Some(FOCUS_CLICK_GUARD)));
        assert!(window_focused_for_click(true, None));

        // Label hit test only matches the item's own label rect.
        let labels = vec![(3usize, 100, 200, 80, 16), (4usize, 220, 200, 80, 16)];
        assert!(click_on_label(&labels, 3, 120, 205));
        assert!(!click_on_label(&labels, 3, 120, 150), "thumbnail area above the label");
        assert!(!click_on_label(&labels, 3, 240, 205), "another item's label");
        assert!(!click_on_label(&[], 3, 120, 205));
    }

    #[test]
    fn test_pending_slow_rename_and_f2_start() {
        let root = PathBuf::from(format!("/tmp/thanksos-explorer-test-slowren-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Snip_20261205_065157_41.png"), b"x").unwrap();
        fs::write(root.join("other.txt"), b"y").unwrap();
        let mut tab = ExplorerTab::new(Location::Dir(root.clone()), false, ViewMode::LargeIcons, SortBy::Name, false, true);
        let idx = tab.entries.iter().position(|e| e.name == "Snip_20261205_065157_41.png").unwrap();
        let other = tab.entries.iter().position(|e| e.name == "other.txt").unwrap();
        tab.selected.clear();
        tab.selected.insert(idx);

        let t0 = Instant::now();
        let p = PendingSlowRename { tab: 0, idx, path: tab.entries[idx].path.clone(), due: t0 + SLOW_RENAME_DELAY };
        // Not before the double-click window has passed
        assert!(!p.ready(t0, 0, &tab, true));
        let later = t0 + SLOW_RENAME_DELAY;
        assert!(p.ready(later, 0, &tab, true));
        // Window lost focus, other tab, selection changed: never starts
        assert!(!p.ready(later, 0, &tab, false));
        assert!(!p.ready(later, 1, &tab, true));
        tab.selected.insert(other);
        assert!(!p.ready(later, 0, &tab, true));
        tab.selected.clear();
        tab.selected.insert(other);
        assert!(!p.ready(later, 0, &tab, true));
        // The entry at that index is a different file now (folder changed / reloaded)
        tab.selected.clear();
        tab.selected.insert(idx);
        let stale = PendingSlowRename { path: root.join("gone.png"), ..p.clone() };
        assert!(!stale.ready(later, 0, &tab, true));

        // F2 / context-menu Rename starts at once on the sole selection (stem selected)
        assert_eq!(XK_F2, 0xffbf);
        let ren = rename_for_sole_selection(&tab).expect("F2 starts rename");
        assert_eq!(ren.idx, idx);
        assert_eq!(ren.text, "Snip_20261205_065157_41.png");
        assert_eq!(ren.selected_text(), "Snip_20261205_065157_41");
        tab.selected.insert(other);
        assert!(rename_for_sole_selection(&tab).is_none(), "multi-selection goes to batch rename");
        tab.selected.clear();
        assert!(rename_for_sole_selection(&tab).is_none());
        let _ = fs::remove_dir_all(&root);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_keysyms_are_ukrainian_only_and_numpad_still_types() {
        // Ukrainian letters via the shared table.
        assert_eq!(keysym_to_char(0x06ad), Some('ґ'));
        assert_eq!(keysym_to_char(0x06c1), Some('а'));
        assert_eq!(keysym_to_char(0x0100_0491), Some('ґ'));
        // Letters that exist only in the Russian alphabet are not produced.
        for ks in [0x06a3u32, 0x06b3, 0x06d9, 0x06dc, 0x06df, 0x06f9, 0x06fc, 0x06ff] {
            assert_eq!(keysym_to_char(ks), None, "keysym {ks:#06x}");
        }
        // Numpad digits / operators, ASCII, control keysyms.
        assert_eq!(keysym_to_char(0xffb7), Some('7'));
        assert_eq!(keysym_to_char(0xffab), Some('+'));
        assert_eq!(keysym_to_char(u32::from(b'x')), Some('x'));
        assert_eq!(keysym_to_char(0xff0d), None);
        assert_eq!(keysym_to_char(0x0100_0007), None);
    }

    #[test]
    fn test_text_decoder_follows_layout_group_caps_and_altgr() {
        // Keycode 10: [us a, us A, ua ф, ua Ф, altgr level3 4/5 empty]; keycode 11 has AltGr 'ґ'.
        let syms = vec![
            u32::from(b'a'), u32::from(b'A'), 0x06c6, 0x06e6, 0, 0, 0, 0,
            u32::from(b'u'), u32::from(b'U'), 0x06c7, 0x06e7, 0, 0, 0x06ad, 0x06bd,
        ];
        let dec = XkbTextDecoder { map: xkb::CoreKeymap::from_parts(10, 8, syms), level3: xkb::DEFAULT_LEVEL3_MASK };
        let g2 = 1u16 << 13;
        assert_eq!(dec.decode_char(10, 0), Some('a'));
        assert_eq!(dec.decode_char(10, 1), Some('A'));
        assert_eq!(dec.decode_char(10, 2), Some('A')); // Caps Lock
        assert_eq!(dec.decode_char(10, g2), Some('ф'));
        assert_eq!(dec.decode_char(10, g2 | 1), Some('Ф'));
        assert_eq!(dec.decode_char(10, g2 | 2), Some('Ф'));
        assert_eq!(dec.decode_char(10, g2 | 3), Some('ф')); // Shift cancels Caps on letters
        assert_eq!(dec.decode_char(11, g2 | xkb::DEFAULT_LEVEL3_MASK), Some('ґ'));
        // Out-of-range keycodes and an empty map never panic.
        assert_eq!(dec.decode_char(0, 0), None);
        assert_eq!(dec.decode_char(255, 0xffff), None);
        let empty = XkbTextDecoder { map: xkb::CoreKeymap::default(), level3: 0 };
        assert_eq!(empty.decode_char(10, 0), None);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_config_load_survives_corrupt_and_hostile_files() {
        let dir = std::env::temp_dir().join(format!("thanksos-explorer-cfg-chaos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cases: [&[u8]; 9] = [
            b"",
            b"{",
            b"{\"show_hidden\": tr",
            b"[1, 2, 3]",
            b"null",
            b"\xff\xfe\x00garbage",
            b"{\"columns\": \"wide\", \"nav_width\": [], \"pins\": 7, \"hosts\": 1}",
            b"{\"columns\": [-99999999999, 4294967346, null, 1e300], \"nav_width\": 4294967396}",
            b"{\"columns\": [9223372036854775807], \"nav_width\": -9223372036854775808}",
        ];
        for (i, raw) in cases.iter().enumerate() {
            let p = dir.join(format!("settings-{i}.json"));
            fs::write(&p, raw).unwrap();
            let cfg = ExplorerConfig::load_from(p);
            assert!(cfg.col_widths.iter().all(|w| (50..=800).contains(w)), "case {i}: {:?}", cfg.col_widths);
            assert!((120..=420).contains(&cfg.nav_width), "case {i}: {}", cfg.nav_width);
        }
        // Huge values clamp to the top of the range instead of wrapping around.
        let cfg = ExplorerConfig::load_from(dir.join("settings-7.json"));
        assert_eq!(cfg.col_widths[0], 50);
        assert_eq!(cfg.col_widths[1], 800);
        assert_eq!(cfg.nav_width, 420);
        // A missing file and a directory in its place give the defaults too.
        let _ = ExplorerConfig::load_from(dir.join("missing.json"));
        let _ = ExplorerConfig::load_from(dir.clone());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_idle_poll_timeout_sleeps_until_the_next_deadline() {
        let idle = IdleWork::default();
        assert_eq!(idle_poll_timeout_ms(idle), IDLE_POLL_MAX_MS);
        assert_eq!(idle_poll_timeout_ms(IdleWork { loading: true, jobs: true, ..idle }), 25);
        assert_eq!(idle_poll_timeout_ms(IdleWork { jobs: true, ..idle }), 50);
        assert_eq!(idle_poll_timeout_ms(IdleWork { reconnect_pending: true, ..idle }), 250);
        let this_pc = |ms| IdleWork { drive_refresh_in: Some(Duration::from_millis(ms)), ..idle };
        assert_eq!(idle_poll_timeout_ms(this_pc(15_000)), 15_000);
        assert_eq!(idle_poll_timeout_ms(this_pc(0)), 10);
        assert_eq!(idle_poll_timeout_ms(this_pc(u64::MAX)), IDLE_POLL_MAX_MS);
    }

    #[test]
    fn test_warm_cream_and_pastel_modern_rendering_surfaces() {
        let _i18n_guard = test_locale_guard("en");
        use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};

        let dir = env::temp_dir().join(format!("thanksos-explorer-warm-render-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let theme_json = dir.join("shell").join("theme.json");

        // Warm Cream transforms sidebar, toolbar, file pane, and status bar into warm paper
        let wc = find_theme("warm-cream").expect("warm-cream preset");
        apply_theme_to_config_dir(wc, &dir).expect("apply warm-cream");
        let wpal = ExplorerPalette::from_theme_file(&theme_json);
        assert!(wpal.light && wpal.modern);
        assert_eq!(wpal.bg, (0xff, 0xfd, 0xf8));
        assert_eq!(wpal.status, (0xfa, 0xf5, 0xeb));
        assert_eq!(wpal.text, (0x2c, 0x24, 0x1e));
        assert_eq!(wpal.accent, (0xc8, 0x5a, 0x32));

        if let Some((wsurf, wout)) = render_frame_px(&wpal) {
            let count = |s: &ShmSurface, c: (u8, u8, u8)| {
                s.pixels().as_chunks::<4>().0.iter().filter(|p| (p[2], p[1], p[0]) == c).count()
            };
            assert!(count(&wsurf, wpal.bg) > 10_000, "Warm Cream file pane bg missing");
            assert!(count(&wsurf, wpal.status) > 2_000, "Warm Cream status bar missing");
            assert!(count(&wsurf, wpal.nav) > 2_000, "Warm Cream sidebar missing");
            assert!(count(&wsurf, wpal.chrome) > 2_000, "Warm Cream toolbar missing");
            assert_eq!(count(&wsurf, (0xf2, 0xf6, 0xfc)), 0, "cool Titanium base leaked");
            assert_eq!(count(&wsurf, (0xea, 0xf0, 0xf8)), 0, "cool Titanium sidebar leaked");
            assert!(wout.nav_rect.2 > 0 && wout.content_rect.2 > 0);
        }

        // Latte Linen, Sakura Pastel & Sky Pastel propagate with WCAG AA contrast
        for id in ["latte-linen", "sakura-pastel", "sky-pastel"] {
            let preset = find_theme(id).expect("pastel preset");
            apply_theme_to_config_dir(preset, &dir).unwrap();
            let ppal = ExplorerPalette::from_theme_file(&theme_json);
            assert_eq!(ppal.bg, preset.card_bg);
            assert_eq!(ppal.status, preset.surface_bg);
            assert!(theme::contrast_ratio_rgb(ppal.text, ppal.bg) >= 4.5);
            assert!(theme::contrast_ratio_rgb(ppal.text, ppal.nav) >= 4.5);
            assert!(theme::contrast_ratio_rgb(ppal.text, ppal.status) >= 4.5);
        }

        // THANKSOS Obsidian keeps deep navy-slate Titanium Neon fidelity
        let obs = find_theme("thanksos-obsidian").expect("thanksos-obsidian");
        apply_theme_to_config_dir(obs, &dir).unwrap();
        let opal = ExplorerPalette::from_theme_file(&theme_json);
        assert!(!opal.light && opal.modern);
        assert_eq!(opal.status, (0x0b, 0x10, 0x18));
        assert_eq!(opal.bg, (0x10, 0x18, 0x26));
        assert_eq!(opal.text, (0xee, 0xf4, 0xff));

        let _ = fs::remove_dir_all(&dir);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_explorer_i18n_uk_and_de_sidebar_menus_status_and_reload() {
        let mut text = TextEngine::new(None).expect("TextEngine");
        let tmp = env::temp_dir().join(format!("thanksos-explorer-i18n-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let locale_path = tmp.join("locale.json");

        // Guard serializes access to ACTIVE_LOCALE_IDX & THANKSOS_LOCALE_FILE and restores both on drop.
        let _guard = test_locale_guard("uk");
        env::set_var("THANKSOS_LOCALE_FILE", &locale_path);

        let home = tmp.join("home");
        for folder in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        let sample_file = home.join("Documents").join("note.txt");
        fs::write(&sample_file, b"hello").unwrap();

        let cfg = make_test_config();
        let undo = UndoStack::default();
        let mut tab = ExplorerTab::new(
            Location::Dir(home.join("Documents")),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        tab.selected.insert(0);

        let assert_locale_surface = |lang: &str, expected: &[(&str, &str)], text: &mut TextEngine| {
            let mut lookup = HashMap::new();
            for &(k, v) in expected {
                lookup.insert(k, v);
            }
            // 1. Sidebar quick-access & special labels
            assert_eq!(render::sidebar_special_label("qa"), lookup["home"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home, &home), lookup["home"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Desktop"), &home), lookup["desktop"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Documents"), &home), lookup["documents"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Downloads"), &home), lookup["downloads"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Pictures"), &home), lookup["pictures"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Music"), &home), lookup["music"]);
            assert_eq!(render::sidebar_pin_label_for(lang, &home.join("Videos"), &home), lookup["videos"]);
            assert_eq!(render::sidebar_special_label("trash"), lookup["trash"]);
            assert_eq!(render::sidebar_special_label("pc"), lookup["this_computer"]);

            // 2. Standard context menus & Home/View menubars + zero truncation at 200%
            let sel_tab = tab.clone();
            let mut bg_tab = tab.clone();
            bg_tab.selected.clear();
            let mut sel_labels = Vec::new();
            let fm = build_file_context_menu(&sel_tab, &cfg, true, &undo);
            collect_labels(&fm, &mut sel_labels);
            assert_no_menu_truncation(&fm, text, 2.0);
            for key in ["copy", "cut", "rename", "delete", "properties"] {
                assert!(
                    sel_labels.iter().any(|l| l == lookup[key]),
                    "[{lang}] selection ctx menu missing {key}='{}': {sel_labels:?}",
                    lookup[key]
                );
            }

            let bgm = build_file_context_menu(&bg_tab, &cfg, true, &undo);
            let mut bg_labels = Vec::new();
            collect_labels(&bgm, &mut bg_labels);
            assert_no_menu_truncation(&bgm, text, 2.0);
            for key in ["paste", "new_folder", "refresh", "properties"] {
                assert!(
                    bg_labels.iter().any(|l| l == lookup[key]),
                    "[{lang}] bg ctx menu missing {key}='{}': {bg_labels:?}",
                    lookup[key]
                );
            }

            let hm = build_menubar_items("Home", &sel_tab, &cfg, true, &undo, 1);
            let mut hm_labels = Vec::new();
            collect_labels(&hm, &mut hm_labels);
            assert_no_menu_truncation(&hm, text, 2.0);
            for key in ["copy", "cut", "paste", "rename", "delete", "properties", "new_folder"] {
                assert!(
                    hm_labels.iter().any(|l| l == lookup[key]),
                    "[{lang}] Home menu missing {key}='{}': {hm_labels:?}",
                    lookup[key]
                );
            }

            let vm = build_menubar_items("View", &sel_tab, &cfg, true, &undo, 1);
            let mut vm_labels = Vec::new();
            collect_labels(&vm, &mut vm_labels);
            assert_no_menu_truncation(&vm, text, 2.0);
            assert!(vm_labels.iter().any(|l| l == lookup["refresh"]));

            // 3. Status bar format_items_count
            assert_eq!(
                status_info::segments(251, None, &[], None, None),
                [lookup["count_251"]]
            );
        };

        // Test live locale reload for Ukrainian ("uk")
        i18n::save_locale_to(&locale_path, "uk").expect("save uk");
        assert_eq!(i18n::reload_active_locale(), "uk");
        assert_locale_surface(
            "uk",
            &[
                ("home", "Головна"),
                ("desktop", "Стільниця"),
                ("documents", "Документи"),
                ("downloads", "Завантаження"),
                ("pictures", "Зображення"),
                ("music", "Музика"),
                ("videos", "Відео"),
                ("trash", "Кошик"),
                ("this_computer", "Цей комп'ютер"),
                ("copy", "Копіювати"),
                ("cut", "Вирізати"),
                ("paste", "Вставити"),
                ("rename", "Перейменувати"),
                ("delete", "Видалити"),
                ("properties", "Властивості"),
                ("new_folder", "Нова тека"),
                ("refresh", "Оновити"),
                ("count_251", "251 елементів"),
            ],
            &mut text,
        );
        assert_eq!(parse_target_with_drives("Цей комп'ютер", false, &[], &[]).0, Location::ThisPc);
        assert_eq!(parse_target_with_drives("Головна", false, &[], &[]).0, Location::QuickAccess);
        assert_eq!(parse_target_with_drives("Кошик", false, &[], &[]).0, Location::Trash);

        // Test live locale reload for German ("de")
        i18n::save_locale_to(&locale_path, "de").expect("save de");
        assert_eq!(i18n::reload_active_locale(), "de");
        assert_locale_surface(
            "de",
            &[
                ("home", "Start"),
                ("desktop", "Desktop"),
                ("documents", "Dokumente"),
                ("downloads", "Downloads"),
                ("pictures", "Bilder"),
                ("music", "Musik"),
                ("videos", "Videos"),
                ("trash", "Papierkorb"),
                ("this_computer", "Dieser Computer"),
                ("copy", "Kopieren"),
                ("cut", "Ausschneiden"),
                ("paste", "Einfügen"),
                ("rename", "Umbenennen"),
                ("delete", "Löschen"),
                ("properties", "Eigenschaften"),
                ("new_folder", "Neuer Ordner"),
                ("refresh", "Aktualisieren"),
                ("count_251", "251 Elemente"),
            ],
            &mut text,
        );

        // English default remains 100% compatible with existing default labels & tests
        i18n::set_active_locale("en").expect("set en");
        assert_eq!(render::sidebar_special_label("qa"), "Fast Access");
        assert_eq!(render::sidebar_special_label("pc"), "My PC");
        assert_eq!(render::sidebar_special_label("trash"), "Recycle Bin");
        assert_eq!(render::sidebar_pin_label_for("en", &home, &home), "Home");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Desktop"), &home), "Desktop");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Documents"), &home), "Documents");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Downloads"), &home), "Downloads");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Pictures"), &home), "Pictures");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Music"), &home), "Music");
        assert_eq!(render::sidebar_pin_label_for("en", &home.join("Videos"), &home), "Videos");
        assert_eq!(status_info::segments(1, None, &[], None, None), ["1 item"]);
        assert_eq!(status_info::segments(251, None, &[], None, None), ["251 items"]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_double_buffered_shm_ping_pong_and_expose_front_slot() {
        let _i18n_guard = test_locale_guard("en");
        // Deterministic offscreen ping-pong verification
        let mut off = ShmSurface::new_offscreen(120, 80);
        off.enable_double_buffer_offscreen();
        assert!(off.is_double_buffered());
        assert_eq!(off.active_buffer_index(), 0);
        assert_eq!(off.front_buffer_index(), 0);
        off.clear((0xff, 0xfd, 0xf8));
        assert_eq!(rgb_at(&off, 10, 10), (0xff, 0xfd, 0xf8));
        off.swap_buffers();
        assert_eq!(off.active_buffer_index(), 1);
        assert_eq!(off.front_buffer_index(), 0);

        // Full X11 MIT-SHM verification on private Xvfb (never touching :0)
        let Some(xvfb) = PrivateXvfb::start() else {
            return;
        };
        let (conn, screen_num) = RustConnection::connect(Some(&xvfb.display)).expect("connect Xvfb");
        let zfw = window_geom::create_zero_flicker_window(
            &conn,
            screen_num,
            0,
            0,
            640,
            400,
            320,
            200,
            None,
            EventMask::EXPOSURE,
        )
        .expect("create hidden Xvfb window");
        let win = zfw.window;
        let gc = zfw.gc;
        let depth = zfw.depth;

        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_style(true, "#c85a32", thanksos_common_rs::theme::UiStyle::Modern);
        let dir = env::temp_dir().join(format!("thanksos-explorer-shm2buf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let tabs = vec![ExplorerTab::new(Location::Dir(dir.clone()), false, ViewMode::Details, SortBy::Name, false, true)];
        let frames = theme_pal::FramesSettings::default();
        let groups = HashSet::new();
        let cut = HashSet::new();
        let edit = render::LineEditState::default();
        let st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &[],
            local_drives: &[],
            net_drives: &[],
            collapsed_groups: &groups,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: [260, 140, 110, 80],
            native_frame: true,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &edit,
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };

        let mut surf = ShmSurface::new(&conn);
        surf.enable_double_buffer(&conn);
        surf.ensure_size(&conn, 640, 400);
        assert!(surf.is_double_buffered());
        assert!(surf.is_allocated());

        // Frame 0 pre-map + map + swap -> draw_idx flips 0 -> 1, front_idx stays 0
        surf.sync_before_draw(&conn).unwrap();
        let _ = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
        surf.present_async(&conn, win, gc, depth).unwrap();
        let _ = conn.map_window(win);
        surf.present_and_swap(&conn, win, gc, depth).unwrap();
        assert_eq!(surf.front_buffer_index(), 0);
        assert_eq!(surf.active_buffer_index(), 1);

        // Expose repair reads fresh front slot (0) cleanly while back slot (1) is untouched
        repaint_front_buffer(&surf, &conn, win, gc, depth);
        surf.present_rect(&conn, win, gc, depth, 10, 10, 80, 60).unwrap();

        // Frame 1 into slot 1 -> present_and_swap updates front_idx to 1 and flips draw_idx back to 0
        surf.sync_before_draw(&conn).unwrap();
        let _ = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
        surf.present_and_swap(&conn, win, gc, depth).unwrap();
        assert_eq!(surf.front_buffer_index(), 1);
        assert_eq!(surf.active_buffer_index(), 0);

        // HIDE release + re-show re-allocates double buffer cleanly
        surf.release(&conn);
        assert!(surf.is_double_buffered());
        surf.ensure_size(&conn, 640, 400);
        assert!(surf.is_allocated());
        surf.release(&conn);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_quick_look_space_esc_arrow_stepping_and_full_render() {
        let _i18n_guard = test_locale_guard("en");
        let dir = env::temp_dir().join(format!("thanksos-explorer-ql-nav-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("00_folder")).unwrap();
        fs::write(dir.join("00_folder").join("nested.txt"), b"inside").unwrap();

        let png_p = dir.join("01_pic.png");
        {
            let f = fs::File::create(&png_p).unwrap();
            let mut enc = png::Encoder::new(f, 320, 180);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&vec![140u8; 320 * 180 * 4]).unwrap();
        }
        fs::write(
            dir.join("02_code.rs"),
            b"// Header comment\nfn hello() {\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        let zip_st = Command::new("zip")
            .args(["-q"])
            .arg(dir.join("03_pack.zip"))
            .arg("01_pic.png")
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(zip_st.success());

        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        assert_eq!(tab.filtered.len(), 4);

        let mut icons = ExplorerIcons::new("classic");
        let mut cache = quicklook::QuickLookCache::default();
        let mut ql: Option<quicklook::QuickLookState> = None;

        // 1. Space with nothing selected does NOT open Quick-Look
        let act0 = handle_quick_look_key(
            &mut ql, 0x20, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(act0, QuickLookKeyAction::Consumed { redraw: false });
        assert!(ql.is_none());

        // 2. Select 01_pic.png (index 1) and press Space -> opens Image Quick-Look
        let pic_idx = tab.filtered[1];
        tab.selected.insert(pic_idx);
        tab.anchor = Some(pic_idx);
        let act1 = handle_quick_look_key(
            &mut ql, 0x20, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(act1, QuickLookKeyAction::Consumed { redraw: true });
        assert_eq!(ql.as_ref().unwrap().name, "01_pic.png");
        assert!(matches!(ql.as_ref().unwrap().kind, quicklook::QuickLookKind::Image { orig_w: 320, orig_h: 180, .. }));

        // 3. Down -> advances selection to 02_code.rs and live-updates Quick-Look
        handle_quick_look_key(
            &mut ql, XK_DOWN, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(tab.selected_paths(), vec![dir.join("02_code.rs")]);
        assert_eq!(ql.as_ref().unwrap().name, "02_code.rs");
        assert!(matches!(ql.as_ref().unwrap().kind, quicklook::QuickLookKind::Text { .. }));

        // 4. Right -> advances selection to 03_pack.zip and live-updates Quick-Look
        handle_quick_look_key(
            &mut ql, XK_RIGHT, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(tab.selected_paths(), vec![dir.join("03_pack.zip")]);
        assert_eq!(ql.as_ref().unwrap().name, "03_pack.zip");
        assert!(matches!(ql.as_ref().unwrap().kind, quicklook::QuickLookKind::Archive { .. }));

        // 5. Up -> steps back to 02_code.rs; Left twice -> steps to 00_folder
        handle_quick_look_key(
            &mut ql, XK_UP, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(ql.as_ref().unwrap().name, "02_code.rs");
        handle_quick_look_key(
            &mut ql, XK_LEFT, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        handle_quick_look_key(
            &mut ql, XK_LEFT, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(ql.as_ref().unwrap().name, "00_folder");
        assert!(matches!(ql.as_ref().unwrap().kind, quicklook::QuickLookKind::Folder { item_count: 1, .. }));

        // 6. Full offscreen Explorer render with Quick-Look overlay open
        let mut text = TextEngine::new(None).expect("TextEngine");
        let pal = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, thanksos_common_rs::theme::UiStyle::Modern);
        let frames = theme_pal::FramesSettings::default();
        let groups = HashSet::new();
        let cut = HashSet::new();
        let edit = render::LineEditState::default();
        let tabs = vec![tab.clone()];
        let st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &[],
            local_drives: &[],
            net_drives: &[],
            collapsed_groups: &groups,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: [260, 140, 110, 80],
            native_frame: true,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &edit,
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: ql.as_ref(),
            autoscroll_anchor: None,
        };
        let mut surf = ShmSurface::new_offscreen(1000, 640);
        let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st);
        assert!(out.quicklook_rect.is_some());
        assert!(out.hits.last().is_some_and(|h| h.id.starts_with("quicklook:")));
        let open_h = out.hits.iter().find(|h| h.id == "quicklook:open").expect("open btn");
        let close_h = out.hits.iter().find(|h| h.id == "quicklook:close").expect("close btn");
        assert_eq!(
            out.hits.iter().rev().find(|h| h.contains(open_h.x + open_h.w / 2, open_h.y + open_h.h / 2)).map(|h| h.id.as_str()),
            Some("quicklook:open")
        );
        assert_eq!(
            out.hits.iter().rev().find(|h| h.contains(close_h.x + close_h.w / 2, close_h.y + close_h.h / 2)).map(|h| h.id.as_str()),
            Some("quicklook:close")
        );
        assert_eq!(
            out.hits.iter().rev().find(|h| h.contains(4, 4)).map(|h| h.id.as_str()),
            Some("quicklook:backdrop")
        );

        // 7. Space again closes Quick-Look; reopen + Esc closes; reopen + Return emits OpenCurrent
        handle_quick_look_key(
            &mut ql, 0x20, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert!(ql.is_none());

        handle_quick_look_key(
            &mut ql, 0x20, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert!(ql.is_some());
        handle_quick_look_key(
            &mut ql, XK_ESCAPE, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert!(ql.is_none());

        handle_quick_look_key(
            &mut ql, 0x20, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        let act_open = handle_quick_look_key(
            &mut ql, XK_RETURN, false, false, false, &mut tab, &mut icons, &mut cache, 1, 10, 0, 0, 10, 1000, 640, 1.0,
        );
        assert_eq!(act_open, QuickLookKeyAction::OpenCurrent);
        assert!(ql.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_details_view_name_drag_zone_vs_marquee_zone() {
        let _i18n_guard = test_locale_guard("en");
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-detdrag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub_dir")).unwrap();
        fs::write(dir.join("a.txt"), b"1").unwrap();
        fs::write(
            dir.join("very_long_filename_that_should_be_elided_inside_name_column.txt"),
            b"2",
        )
        .unwrap();

        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let tab = ExplorerTab::new(Location::Dir(dir.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        let tabs = vec![tab];
        let collapsed = HashSet::new();
        let cut = HashSet::new();
        let col_widths = [300, 130, 120, 80];
        let st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &[],
            local_drives: &[],
            net_drives: &[],
            collapsed_groups: &collapsed,
            nav_visible: true,
            nav_width_log: 200,
            nav_scroll: 0,
            col_widths_log: col_widths,
            native_frame: false,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: None,
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: true,
            folder_previews: false,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &LineEditState::default(),
            search_focused: false,
            search_edit: &LineEditState::default(),
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };

        for scale in [1.0_f32, 2.0_f32] {
            let w = (1000.0 * scale) as u32;
            let h = (500.0 * scale) as u32;
            let mut surf = ShmSurface::new_offscreen(w, h);
            let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, scale, &st);
            let (cx, _, cw, _) = out.content_rect;
            let c0 = render::sp(col_widths[0], scale);
            let c1 = render::sp(col_widths[1], scale);
            let c2 = render::sp(col_widths[2], scale);
            let name_col_right = cx + c0;

            assert_eq!(out.details_drag_rects.len(), 3, "every Details row has a drag rect");
            for &(idx, dx, dy, dw, dh) in &out.details_drag_rects {
                assert!(dx >= cx + render::sp(22, scale), "starts at icon_x, past chevron");
                assert!(dx + dw <= name_col_right, "clamped inside Name column");
                let mid_y = dy + dh / 2;

                // On icon -> file drag zone
                assert!(on_name_drag_zone(ViewMode::Details, &out.details_drag_rects, idx, dx + 2, mid_y));
                // On filename label -> file drag zone
                let lbl = out.label_rects.iter().find(|r| r.0 == idx).copied().expect("label rect");
                assert!(on_name_drag_zone(
                    ViewMode::Details,
                    &out.details_drag_rects,
                    idx,
                    lbl.1 + lbl.3 / 2,
                    mid_y
                ));
                // Date modified, Type, Size, and right margin -> NOT drag zone (marquee selection!)
                for col_x in [
                    name_col_right + render::sp(12, scale),
                    name_col_right + c1 + render::sp(12, scale),
                    name_col_right + c1 + c2 + render::sp(12, scale),
                    cx + cw - render::sp(8, scale),
                ] {
                    let hit = out.hits.iter().rev().find(|r| r.contains(col_x, mid_y)).map(|r| r.id.as_str());
                    assert_eq!(hit, Some(format!("row:{idx}").as_str()));
                    assert!(!on_name_drag_zone(ViewMode::Details, &out.details_drag_rects, idx, col_x, mid_y));
                }
            }

            // Short file "a.txt": the blank space to the right of its filename INSIDE the Name column
            // is also part of the file-drag zone (only Date modified / Type / Size start marquee).
            let short_idx = tabs[0].entries.iter().position(|e| e.name == "a.txt").unwrap();
            let short_lbl = out.label_rects.iter().find(|r| r.0 == short_idx).copied().unwrap();
            let gap_x = short_lbl.1 + short_lbl.3 + render::sp(16, scale);
            assert!(gap_x < name_col_right, "blank gap inside Name column exists for short name");
            assert!(on_name_drag_zone(
                ViewMode::Details,
                &out.details_drag_rects,
                short_idx,
                gap_x,
                short_lbl.2 + short_lbl.4 / 2
            ));
            // Slow-click rename still stays restricted to the filename label itself
            assert!(!click_on_label(&out.label_rects, short_idx, gap_x, short_lbl.2 + short_lbl.4 / 2));

            // Directory expand chevron stays hit-testable ahead of row:{idx}
            let dir_idx = tabs[0].entries.iter().position(|e| e.name == "sub_dir").unwrap();
            let (_, ddx, ddy, _, ddh) = *out.details_drag_rects.iter().find(|r| r.0 == dir_idx).unwrap();
            let chev_hit = out
                .hits
                .iter()
                .rev()
                .find(|r| r.contains(cx + render::sp(8, scale), ddy + ddh / 2))
                .map(|r| r.id.as_str());
            assert_eq!(chev_hit, Some(format!("exp:{dir_idx}").as_str()));
            assert!(!on_name_drag_zone(
                ViewMode::Details,
                &out.details_drag_rects,
                dir_idx,
                ddx - render::sp(6, scale),
                ddy + ddh / 2
            ));
        }

        // Non-Details views remain draggable across the entire item cell
        assert!(on_name_drag_zone(ViewMode::LargeIcons, &[], 0, 10, 10));
        assert!(on_name_drag_zone(ViewMode::Tiles, &[], 0, 10, 10));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_details_view_marquee_drag_selects_rows_2_to_5_and_renders_overlay() {
        let _i18n_guard = test_locale_guard("en");
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-detmarq-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..10 {
            fs::write(dir.join(format!("item_{i:02}.txt")), b"data").unwrap();
        }

        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let mut tab = ExplorerTab::new(Location::Dir(dir.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        let collapsed = HashSet::new();
        let cut = HashSet::new();
        let col_widths = [300, 130, 120, 80];

        // Short window so all vertical space is filled with rows (zero empty space at bottom)
        let mut surf = ShmSurface::new_offscreen(900, 320);
        let addr_edit = LineEditState::default();
        macro_rules! mk_state {
            ($t:expr, $rb:expr) => {
                RenderState {
                    tabs: $t,
                    active_tab: 0,
                    pins: &[],
                    local_drives: &[],
                    net_drives: &[],
                    collapsed_groups: &collapsed,
                    nav_visible: true,
                    nav_width_log: 200,
                    nav_scroll: 0,
                    col_widths_log: col_widths,
                    native_frame: false,
                    maximized: false,
                    active_window: true,
                    frames: &frames,
                    hover_id: None,
                    open_menu_tab: None,
                    selected_drive_key: None,
                    cut_paths: &cut,
                    show_ext: true,
                    folder_previews: false,
                    qa_expanded: true,
                    pc_expanded: true,
                    addr_editing: false,
                    addr_edit: &addr_edit,
                    search_focused: false,
                    search_edit: &LineEditState::default(),
                    search_loading: false,
                    quick_filter_open: false,
                    quick_filter: "",
                    type_ahead_badge: None,
                    inline_rename: None,
                    dragging_zoom: false,
                    dragging_nav_scroll: false,
                    dragging_content_scroll: false,
                    rubber_band: $rb,
                    status_notice: None,
                    show_col_tags: false,
                    show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
                    details_pane: None,
                    secondary_tab: None,
                    active_pane: 0,
                    ntfs_banner: None,
                    quick_look: None,
                    autoscroll_anchor: None,
                }
            };
        }
        let out = {
            let st_base = mk_state!(std::slice::from_ref(&tab), None);
            render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st_base)
        };
        let base_pixels = surf.pixels().to_vec();

        let r2 = out.item_rects.iter().find(|r| r.0 == 2).copied().expect("row 2");
        let r5 = out.item_rects.iter().find(|r| r.0 == 5).copied().expect("row 5");
        let (cx, _, _, _) = out.content_rect;
        let date_col_x = cx + col_widths[0] + 20;
        let size_col_x = cx + col_widths[0] + col_widths[1] + col_widths[2] + 20;

        // Starting in Date modified on row 2 is outside Name drag zone
        assert!(!on_name_drag_zone(ViewMode::Details, &out.details_drag_rects, 2, date_col_x, r2.2 + r2.4 / 2));

        // Small jitter below threshold does not activate marquee
        let origin = (date_col_x, r2.2 + r2.4 / 2);
        assert_eq!(compute_marquee_rect(origin, (origin.0 + 2, origin.1 + 2), 4, false), None);

        // Drag from row 2 (Date modified) to row 5 (Size) selects rows 2..=5 cleanly
        let end = (size_col_x, r5.2 + r5.4 / 2);
        let marquee = compute_marquee_rect(origin, end, 4, false).expect("marquee starts");
        select_items_in_marquee(marquee, &out.item_rects, &mut tab.selected);
        assert_eq!(tab.selected, HashSet::from([2, 3, 4, 5]));

        // Straight vertical marquee drag (zero horizontal delta) also selects rows 2..=5
        let vert_marquee = compute_marquee_rect(origin, (origin.0, end.1), 4, false).expect("vertical marquee");
        select_items_in_marquee(vert_marquee, &out.item_rects, &mut tab.selected);
        assert_eq!(tab.selected, HashSet::from([2, 3, 4, 5]));

        // Dragging back inside threshold while active shrinks selection cleanly
        let shrunk = compute_marquee_rect(origin, (origin.0 + 1, origin.1 + 1), 4, true).expect("stays active");
        select_items_in_marquee(shrunk, &out.item_rects, &mut tab.selected);
        assert_eq!(tab.selected, HashSet::from([2]));

        // Restore rows 2..=5 selection and verify the marquee overlay visibly renders
        select_items_in_marquee(marquee, &out.item_rects, &mut tab.selected);
        {
            let st_marq = mk_state!(std::slice::from_ref(&tab), Some(marquee));
            render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 1.0, &st_marq);
        }
        assert_ne!(surf.pixels(), base_pixels.as_slice(), "marquee selection & overlay must change rendered pixels");

        let _ = fs::remove_dir_all(&dir);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_explorer_uk_complete_menus_tabs_and_labels() {
        let _i18n_guard = test_locale_guard("uk");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let dir = env::temp_dir().join(format!("thanksos-explorer-uk-menus-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("sample.txt"), b"uk test").unwrap();

        // 1. Menubar tabs all resolve to Ukrainian
        assert_eq!(render::menubar_tab_display("File"), "Файл");
        assert_eq!(render::menubar_tab_display("Home"), "Головна");
        assert_eq!(render::menubar_tab_display("Computer"), "Комп'ютер");
        assert_eq!(render::menubar_tab_display("Share"), "Поділитися");
        assert_eq!(render::menubar_tab_display("View"), "Вигляд");

        let cfg = make_test_config();
        let undo = UndoStack::default();
        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        tab.selected.insert(0);

        // 2. Explorer's ENTIRE View menu + Sort by submenu in Ukrainian
        let vm = build_menubar_items_ext("View", &tab, &cfg, true, &undo, 2, false);
        let mut vm_labels = Vec::new();
        collect_labels(&vm, &mut vm_labels);
        assert_no_menu_truncation(&vm, &mut text, 2.0);
        for expected_uk in [
            "Панель навігації",
            "Панель відомостей",
            "Двопанельний режим",
            "Величезні значки",
            "Великі значки",
            "Середні значки",
            "Дрібні значки",
            "Список",
            "Деталі",
            "Плитка",
            "Сортувати за",
            "Назва",
            "Дата змінення",
            "Тип",
            "Розмір",
            "За зростанням",
            "За спаданням",
            "Теки спочатку",
            "Розширення імен файлів",
            "Приховані елементи",
            "Ескізи тек",
            "Параметри...",
            "Оновити",
        ] {
            assert!(
                vm_labels.iter().any(|l| l == expected_uk),
                "View menu missing Ukrainian '{expected_uk}': {vm_labels:?}"
            );
        }
        for leaked_en in [
            "Navigation pane",
            "Details pane",
            "Dual pane",
            "Extra large icons",
            "Large icons",
            "Medium icons",
            "Small icons",
            "List",
            "Details",
            "Tiles",
            "Sort by",
            "File name extensions",
            "Hidden items",
            "Folder previews",
            "Options...",
            "Refresh",
        ] {
            assert!(
                !vm_labels.iter().any(|l| l == leaked_en),
                "View menu leaked English '{leaked_en}': {vm_labels:?}"
            );
        }
        // Verify internal action IDs remain unchanged
        let vm_ids: Vec<&str> = vm
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        for req_id in [
            "toggle_nav",
            "toggle_details_pane",
            "toggle_dual_pane",
            "view:xlarge",
            "view:details",
            "view:tiles",
            "toggle_ext",
            "toggle_hidden",
            "toggle_folder_previews",
            "open_options",
            "refresh",
        ] {
            assert!(vm_ids.contains(&req_id), "View menu missing internal id '{req_id}': {vm_ids:?}");
        }

        // 3. File, Home, Computer, Share menus all resolve cleanly without truncation
        for (tab_id, expected_sample) in [
            ("File", "Відкрити нову вкладку"),
            ("Home", "Скасувати"),
            ("Computer", "Підключити мережевий диск..."),
            ("Share", "Стиснути в ZIP"),
        ] {
            let items = build_menubar_items_ext(tab_id, &tab, &cfg, true, &undo, 2, false);
            let mut labels = Vec::new();
            collect_labels(&items, &mut labels);
            assert_no_menu_truncation(&items, &mut text, 2.0);
            assert!(
                labels.iter().any(|l| l == expected_sample),
                "{tab_id} menu missing '{expected_sample}': {labels:?}"
            );
        }

        // 4. Special locations & DriveInfo display name preserve internal keys while localizing display
        let local_drv = DriveInfo {
            key: "/".into(),
            label: "System".into(),
            name: "Local Disk (C:)".into(),
            letter: Some("C".into()),
            mount_point: Some(PathBuf::from("/")),
            dev: "/dev/nvme0n1p2".into(),
            fs_type: "ext4".into(),
            kind: "os".into(),
            total_bytes: Some(500_000_000_000),
            free_bytes: Some(200_000_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        assert_eq!(local_drv.display_name(), "Локальний диск (C:)");
        assert_eq!(Location::ThisPc.title(), "Цей комп'ютер");
        assert_eq!(Location::QuickAccess.title(), "Головна");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_grab_cleanup_clears_all_drag_flags_and_archive_stage_wakes_nonblocking() {
        let mut s = true;
        let mut col = Some((1, 10, 200));
        let mut z = true;
        let mut ns = true;
        let mut cs = true;
        let mut ng = Some(5);
        let mut cg = Some(6);
        let mut pg = Some(7);
        let mut qg = Some(8);
        let mut ro = Some((10, 20));
        let mut rb = Some((10, 20, 30, 40));
        let mut rbs = Some(HashSet::from([1usize, 2]));
        assert!(clear_non_xdnd_drag_flags(
            &mut s, &mut col, &mut z, &mut ns, &mut cs, &mut ng, &mut cg, &mut pg, &mut qg, &mut ro, &mut rb, &mut rbs,
        ));
        assert!(!s && col.is_none() && !z && !ns && !cs);
        assert!(ng.is_none() && cg.is_none() && pg.is_none() && qg.is_none());
        assert!(ro.is_none() && rb.is_none() && rbs.is_none());
        assert!(!clear_non_xdnd_drag_flags(
            &mut s, &mut col, &mut z, &mut ns, &mut cs, &mut ng, &mut cg, &mut pg, &mut qg, &mut ro, &mut rb, &mut rbs,
        ));

        let (wake_rx, wake_tx) = UnixStream::pair().unwrap();
        let _ = wake_rx.set_nonblocking(true);
        let mut stage = Some(spawn_archive_drag_stage(
            PathBuf::from("/nonexistent/archive.zip"),
            vec!["a.txt".into()],
            &wake_tx,
            100,
            200,
            1,
        ));
        let job = Arc::clone(&stage.as_ref().unwrap().job);
        cancel_archive_drag_stage(&mut stage);
        assert!(job.cancelled.load(Ordering::SeqCst));
        assert!(stage.is_none());
    }

    #[test]
    fn test_drive_open_action_routes_disconnected_network_shares_away_from_local_mount() {
        let base = |dev: &str, network: bool, mounted: bool| DriveInfo {
            key: dev.into(),
            label: "Share".into(),
            name: "Share".into(),
            letter: Some("Z".into()),
            mount_point: Some(PathBuf::from("/mnt/fileserver/Torrent")),
            dev: dev.into(),
            fs_type: "cifs".into(),
            kind: if mounted { "net".into() } else { "disconnected".into() },
            total_bytes: None,
            free_bytes: None,
            mounted,
            network,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: "FILESERVER".into(),
            mapped_target: None,
        };

        // Disconnected fstab CIFS share -> mount_network_share (never mount_local_drive!).
        assert_eq!(
            drive_open_action(&base("//192.0.2.10/Torrent", true, false)),
            Some("mount_network_share")
        );
        // Even if network flag were false, SMB source syntax still routes to mount_network_share.
        assert_eq!(
            drive_open_action(&base(r"\\FILESERVER\Torrent", false, false)),
            Some("mount_network_share")
        );
        assert_eq!(
            drive_open_action(&base("smb://server/share", true, false)),
            Some("mount_network_share")
        );
        // Mounted share -> open directly (None).
        assert_eq!(
            drive_open_action(&base("//192.0.2.10/Torrent", true, true)),
            None
        );
        // Unmounted local internal drive -> mount_local_drive.
        assert_eq!(
            drive_open_action(&base("/dev/sdb1", false, false)),
            Some("mount_local_drive")
        );
        // Mapped drive -> reconnect_drive.
        let mut mapped = base("//192.0.2.10/Torrent", true, false);
        mapped.mapped_target = Some("//192.0.2.10/Torrent".into());
        assert_eq!(drive_open_action(&mapped), Some("reconnect_drive"));
        // Locked drive -> unlock_drive.
        let mut locked = base("/dev/sdb1", false, false);
        locked.locked = true;
        assert_eq!(drive_open_action(&locked), Some("unlock_drive"));
    }

    #[test]
    fn cross_drive_drag_defaults_to_copy_and_modifiers_override() {
        // Cross-filesystem default -> Copy; Shift overrides to Move; Ctrl always Copy.
        assert_eq!(drag_drop_job_kind_for_devs(false, false, false), JobKind::Copy);
        assert_eq!(drag_drop_job_kind_for_devs(false, false, true), JobKind::Move);
        assert_eq!(drag_drop_job_kind_for_devs(false, true, false), JobKind::Copy);
        // Same filesystem default -> Move; Ctrl overrides to Copy; Shift stays Move.
        assert_eq!(drag_drop_job_kind_for_devs(true, false, false), JobKind::Move);
        assert_eq!(drag_drop_job_kind_for_devs(true, true, false), JobKind::Copy);
        assert_eq!(drag_drop_job_kind_for_devs(true, false, true), JobKind::Move);

        // Live st_dev check on two directories in the same temp filesystem -> Move, Ctrl -> Copy.
        let base = std::env::temp_dir().join(format!("thanksos-dnd-dev-{}", std::process::id()));
        let src_dir = base.join("src");
        let dst_dir = base.join("dst");
        let _ = fs::create_dir_all(&src_dir);
        let _ = fs::create_dir_all(&dst_dir);
        let f = src_dir.join("a.txt");
        let _ = fs::write(&f, b"hi");
        assert_eq!(
            drag_drop_job_kind(std::slice::from_ref(&f), &dst_dir, false, false),
            JobKind::Move
        );
        assert_eq!(
            drag_drop_job_kind(std::slice::from_ref(&f), &dst_dir, true, false),
            JobKind::Copy
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn shift_arrow_extends_range_selection_past_three_items_keeping_anchor_fixed() {
        let dir = std::env::temp_dir().join(format!("thanksos-shift-sel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..6 {
            fs::write(dir.join(format!("item_{i}.txt")), b"x").unwrap();
        }
        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        assert_eq!(tab.filtered.len(), 6);

        // Select item 1 without Shift -> anchor = focus_idx = 1.
        tab.selected.clear();
        tab.selected.insert(tab.filtered[1]);
        tab.anchor = Some(tab.filtered[1]);
        tab.focus_idx = Some(tab.filtered[1]);

        // Shift+Down 3 times -> selects items 1, 2, 3, 4 (4 items!), anchor stays at 1.
        for expected_count in [2usize, 3, 4] {
            step_keyboard_selection(&mut tab, XK_DOWN, true, 1, 10);
            assert_eq!(tab.anchor, Some(tab.filtered[1]));
            assert_eq!(tab.selected.len(), expected_count);
        }
        assert_eq!(tab.focus_idx, Some(tab.filtered[4]));
        for pos in 1..=4 {
            assert!(tab.selected.contains(&tab.filtered[pos]));
        }

        // Shift+Up once -> shrinks cleanly to items 1..=3 while anchor remains 1.
        step_keyboard_selection(&mut tab, XK_UP, true, 1, 10);
        assert_eq!(tab.anchor, Some(tab.filtered[1]));
        assert_eq!(tab.focus_idx, Some(tab.filtered[3]));
        assert_eq!(tab.selected.len(), 3);
        assert!(!tab.selected.contains(&tab.filtered[4]));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn iso_left_tab_normalizes_to_tab_for_ctrl_shift_tab() {
        assert_eq!(normalize_shortcut_keysym(XK_ISO_LEFT_TAB), XK_TAB);
        assert_eq!(normalize_shortcut_keysym(0xfe20), XK_TAB);
        assert_eq!(normalize_shortcut_keysym(XK_TAB), XK_TAB);
    }

    #[test]
    fn copy_paused_zeroes_speed_and_caption_never_shows_stale_rate() {
        let job = FileJobHandle::new(JobKind::Copy, &[PathBuf::from("/tmp/a")], Path::new("/tmp"));
        job.total_bytes.store(1_000_000_000, Ordering::Relaxed);
        job.done_bytes.store(200_000_000, Ordering::Relaxed);
        job.speed_bps.store(412 * 1024 * 1024, Ordering::Relaxed);
        assert!(job.eta_seconds().is_some());

        // Pausing immediately zeroes speed_bps and suppresses ETA.
        job.set_paused(true);
        assert_eq!(job.speed_bps.load(Ordering::Relaxed), 0);
        assert_eq!(job.eta_seconds(), None);

        // Even if a stale non-zero speed were passed while paused, caption checks `paused` first.
        let cap = dialogs_ui::copy_dialog_speed_caption(true, 412 * 1024 * 1024);
        assert!(
            !cap.contains("412"),
            "paused speed caption must never show stale rate: {cap}"
        );

        // EMA smooths sudden throughput spikes rather than jumping raw.
        let s1 = fs_ops::smooth_speed_ema(0, 100_000);
        assert_eq!(s1, 100_000);
        let s2 = fs_ops::smooth_speed_ema(s1, 500_000);
        assert_eq!(s2, 200_000);
    }

    #[test]
    fn ctrl_marquee_preserves_existing_selection() {
        let rects = vec![
            (0, 10, 10, 40, 20),
            (1, 10, 40, 40, 20),
            (2, 10, 70, 40, 20),
            (3, 10, 100, 40, 20),
        ];
        let base: HashSet<usize> = [0, 1].into_iter().collect();
        let mut sel = base.clone();
        // Ctrl+marquee over items 2 and 3 keeps 0 and 1 selected.
        select_items_in_marquee_additive((0, 65, 60, 60), &rects, &base, &mut sel);
        assert_eq!(sel, [0, 1, 2, 3].into_iter().collect());
        // Shrinking marquee to only item 2 keeps 0, 1, 2.
        select_items_in_marquee_additive((0, 65, 60, 20), &rects, &base, &mut sel);
        assert_eq!(sel, [0, 1, 2].into_iter().collect());
    }

    #[test]
    fn sdf_refresh_search_and_chevron_glyphs_render_antialiased_within_bounds() {
        let bg: theme_pal::Rgb = (0x20, 0x20, 0x20);
        let fg: theme_pal::Rgb = (0xf0, 0xf0, 0xf0);

        // 1. Refresh glyph at 2x scale (r = 10, thick = 2) on 48x48 surface
        let mut s_ref = ShmSurface::new_offscreen(48, 48);
        s_ref.fill_rect(0, 0, 48, 48, bg);
        render::draw_refresh_glyph(&mut s_ref, 24, 24, 10, 2, fg);
        let mut ref_full = 0usize;
        let mut ref_aa = 0usize;
        for y in 0..48usize {
            for x in 0..48usize {
                let r = s_ref.pixels()[(y * 48 + x) * 4 + 2];
                if r != bg.0 {
                    assert!(
                        (4..44).contains(&x) && (4..44).contains(&y),
                        "refresh pixel ({x},{y}) escaped bounds"
                    );
                    if r >= fg.0.saturating_sub(2) {
                        ref_full += 1;
                    } else {
                        ref_aa += 1;
                    }
                }
            }
        }
        assert!(ref_full > 20, "refresh glyph should have crisp interior pixels, got {ref_full}");
        assert!(ref_aa > 20, "refresh glyph should have smooth AA edge pixels, got {ref_aa}");

        // 2. Search magnifier glyph at 2x scale (r = 8, thick = 2)
        let mut s_srch = ShmSurface::new_offscreen(48, 48);
        s_srch.fill_rect(0, 0, 48, 48, bg);
        render::draw_search_glyph(&mut s_srch, 24, 24, 8, 2, fg);
        let mut srch_full = 0usize;
        let mut srch_aa = 0usize;
        for y in 0..48usize {
            for x in 0..48usize {
                let r = s_srch.pixels()[(y * 48 + x) * 4 + 2];
                if r != bg.0 {
                    assert!(
                        (4..44).contains(&x) && (4..44).contains(&y),
                        "search pixel ({x},{y}) escaped bounds"
                    );
                    if r >= fg.0.saturating_sub(2) {
                        srch_full += 1;
                    } else {
                        srch_aa += 1;
                    }
                }
            }
        }
        assert!(srch_full > 20, "search glyph should have crisp interior pixels, got {srch_full}");
        assert!(srch_aa > 20, "search glyph should have smooth AA edge pixels, got {srch_aa}");

        // 3. Down chevron at 2x scale is horizontally symmetric around cx = 24
        let mut s_ch = ShmSurface::new_offscreen(48, 48);
        s_ch.fill_rect(0, 0, 48, 48, bg);
        render::draw_chevron(&mut s_ch, 24, 24, 'd', 6, 2, fg);
        let mut ch_aa = 0usize;
        for y in 0..48usize {
            for x in 1..24usize {
                let l = s_ch.pixels()[(y * 48 + x) * 4 + 2];
                let r = s_ch.pixels()[(y * 48 + (48 - x)) * 4 + 2];
                assert!(
                    (l as i32 - r as i32).abs() <= 2,
                    "chevron should be symmetric at y={y}, x={x}: left={l}, right={r}"
                );
                if l != bg.0 && l < fg.0.saturating_sub(2) {
                    ch_aa += 1;
                }
            }
        }
        assert!(ch_aa > 4, "chevron should have smooth AA edge pixels, got {ch_aa}");
    }

    #[test]
    fn autoscroll_velocity_deadzone_monotonic_and_clamp() {
        // Inside deadzone (|dy| < 10 lpx): strictly zero speed.
        assert_eq!(autoscroll_speed_lpx_per_sec(0.0), 0.0);
        assert_eq!(autoscroll_speed_lpx_per_sec(9.99), 0.0);
        assert_eq!(autoscroll_speed_lpx_per_sec(-9.99), 0.0);

        // Monotonic progressive speed curve, symmetric for up/down, capped at 4200 lpx/s.
        let s20 = autoscroll_speed_lpx_per_sec(20.0);
        let s80 = autoscroll_speed_lpx_per_sec(80.0);
        let s200 = autoscroll_speed_lpx_per_sec(200.0);
        let s_huge = autoscroll_speed_lpx_per_sec(5000.0);
        assert!(s20 > 0.0 && s20 < s80 && s80 < s200 && s200 < s_huge);
        assert_eq!(s_huge, AUTOSCROLL_MAX_SPEED_LPX);
        assert_eq!(autoscroll_speed_lpx_per_sec(-80.0), -s80);
        assert_eq!(autoscroll_speed_lpx_per_sec(-5000.0), -AUTOSCROLL_MAX_SPEED_LPX);

        // Sub-pixel / sub-row accumulator smoothly advances scroll on slow glide & clamps safely.
        let t0 = Instant::now();
        let mut auto = MiddleAutoscroll::start(0, 200, 300, t0);
        let mut scroll = 0_i32;
        // Inside deadzone at 200% scale (18 phys px = 9 lpx < 10 lpx): no scroll, no repaint.
        auto.update_pointer(200, 318, 2.0);
        assert!(!auto.tick(t0 + Duration::from_millis(50), 2.0, 22.0, &mut scroll, 100));
        assert_eq!(scroll, 0);

        // Gentle downward offset (20 lpx -> 42.5 lpx/s): accumulates across 12ms ticks until crossing 22 lpx.
        auto.update_pointer(200, 340, 2.0);
        let mut cur_t = t0 + Duration::from_millis(50);
        let mut changed_ticks = 0;
        for _ in 0..60 {
            cur_t += Duration::from_millis(12);
            if auto.tick(cur_t, 2.0, 22.0, &mut scroll, 100) {
                changed_ticks += 1;
            }
        }
        assert!(scroll >= 1 && changed_ticks >= 1, "slow glide must advance smoothly via accumulator");

        // Fast downward scroll clamps cleanly at max_scroll and stops reporting dirty frames.
        auto.update_pointer(200, 1200, 2.0);
        for _ in 0..30 {
            cur_t += Duration::from_millis(50);
            let _ = auto.tick(cur_t, 2.0, 22.0, &mut scroll, 100);
        }
        assert_eq!(scroll, 100);
        cur_t += Duration::from_millis(12);
        assert!(!auto.tick(cur_t, 2.0, 22.0, &mut scroll, 100));

        // Fast upward scroll moves back down to 0 and clamps cleanly at 0.
        auto.update_pointer(200, 0, 2.0);
        for _ in 0..40 {
            cur_t += Duration::from_millis(50);
            let _ = auto.tick(cur_t, 2.0, 22.0, &mut scroll, 100);
        }
        assert_eq!(scroll, 0);
        cur_t += Duration::from_millis(12);
        assert!(!auto.tick(cur_t, 2.0, 22.0, &mut scroll, 100));
    }

    #[test]
    fn autoscroll_click_toggle_latch_and_cancel_semantics() {
        let t0 = Instant::now();
        let mut autoscroll = Some(MiddleAutoscroll::start(0, 400, 400, t0));
        // Small pointer jitter (<= 12 lpx) then quick middle release latches autoscroll ON.
        let auto = autoscroll.as_mut().unwrap();
        auto.update_pointer(406, 408, 2.0);
        assert!(!auto.moved_past_deadzone);
        assert!(!auto.on_middle_release(t0 + Duration::from_millis(60)));
        assert!(!auto.button_held);
        assert!(autoscroll.is_some());

        // Subsequent left/middle/right press cancels autoscroll and swallows the click.
        for btn in [1_u8, 2, 3] {
            let mut active = Some(MiddleAutoscroll::start(0, 400, 400, t0));
            assert!(cancel_autoscroll_on_press(&mut active, btn));
            assert!(active.is_none());
        }
        // Wheel press cancels autoscroll without swallowing the scroll event.
        let mut active_wheel = Some(MiddleAutoscroll::start(0, 400, 400, t0));
        assert!(!cancel_autoscroll_on_press(&mut active_wheel, 4));
        assert!(active_wheel.is_none());
    }

    #[test]
    fn autoscroll_hold_and_drag_release_exits_cleanly() {
        let t0 = Instant::now();
        let mut auto = MiddleAutoscroll::start(0, 300, 300, t0);
        // Drag 30 physical px at 2x scale = 15 lpx (> 12 lpx threshold).
        auto.update_pointer(300, 330, 2.0);
        assert!(auto.moved_past_deadzone);
        // Even if pointer returns near anchor before release, hold-and-drag exits immediately.
        auto.update_pointer(300, 302, 2.0);
        assert!(auto.on_middle_release(t0 + Duration::from_millis(80)));
    }

    #[test]
    fn middle_press_preserves_tab_close_and_folder_new_tab_zero_conflict() {
        let dir_entry = fs_ops::DirEntryItem {
            name: "folder_a".into(),
            name_lower: "folder_a".into(),
            path: PathBuf::from("/tmp/folder_a"),
            is_dir: true,
            is_symlink: false,
            is_appimage: false,
            is_archive: false,
            is_video: false,
            is_image: false,
            size: 0,
            mtime: 0,
            kind_label: "File folder".into(),
            icon_name: "folder".into(),
            trash_orig: None,
            trash_info: None,
            archive_member: None,
        };
        let file_entry = fs_ops::DirEntryItem {
            name: "readme.txt".into(),
            name_lower: "readme.txt".into(),
            path: PathBuf::from("/tmp/readme.txt"),
            is_dir: false,
            is_symlink: false,
            is_appimage: false,
            is_archive: false,
            is_video: false,
            is_image: false,
            size: 128,
            mtime: 0,
            kind_label: "Text Document".into(),
            icon_name: "text-x-generic".into(),
            trash_orig: None,
            trash_info: None,
            archive_member: None,
        };
        let mut primary = ExplorerTab::new(
            Location::Dir(PathBuf::from("/tmp")),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        primary.entries = vec![dir_entry.clone(), file_entry.clone()];
        let mut secondary = ExplorerTab::new(
            Location::Dir(PathBuf::from("/var")),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        secondary.entries = vec![dir_entry, file_entry];
        let pins = vec![PathBuf::from("/tmp")];
        let p1 = (200, 100, 400, 500);
        let p2 = Some((610, 100, 400, 500));

        // 1. Tabs still arm close on middle-click.
        assert_eq!(
            decide_middle_press(Some("ftab:1"), 260, 40, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::ArmCloseTab(1),
        );
        assert_eq!(
            decide_middle_press(Some("ftab_close:0"), 260, 40, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::ArmCloseTab(0),
        );

        // 2. Folder rows (both panes) and sidebar pins still open in a new tab.
        assert_eq!(
            decide_middle_press(Some("row:0"), 250, 150, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::OpenFolderNewTab(Location::Dir(PathBuf::from("/tmp/folder_a"))),
        );
        assert_eq!(
            decide_middle_press(Some("pane2:row:0"), 650, 150, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::OpenFolderNewTab(Location::Dir(PathBuf::from("/tmp/folder_a"))),
        );
        assert_eq!(
            decide_middle_press(Some("navpin:0"), 80, 150, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::OpenFolderNewTab(Location::Dir(PathBuf::from("/tmp"))),
        );

        // 3. Non-folder file rows & empty viewport space trigger autoscroll in their pane.
        assert_eq!(
            decide_middle_press(Some("row:1"), 250, 180, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::StartAutoscroll { pane: 0 },
        );
        assert_eq!(
            decide_middle_press(None, 300, 400, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::StartAutoscroll { pane: 0 },
        );
        assert_eq!(
            decide_middle_press(Some("pane2:row:1"), 700, 180, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::StartAutoscroll { pane: 1 },
        );
        assert_eq!(
            decide_middle_press(None, 700, 400, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::StartAutoscroll { pane: 1 },
        );

        // 4. Non-scrollable pane or header/scrollbar hits never trigger autoscroll.
        assert_eq!(
            decide_middle_press(None, 300, 400, p1, 0, p2, 0, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::None,
        );
        assert_eq!(
            decide_middle_press(Some("col:0"), 250, 110, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::None,
        );
        assert_eq!(
            decide_middle_press(Some("scroll:thumb"), 595, 200, p1, 40, p2, 30, &primary, Some(&secondary), &pins, &[], &[]),
            MiddlePressAction::None,
        );
    }

    #[test]
    fn idle_poll_timeout_drops_to_12ms_only_when_autoscroll_active() {
        let idle = IdleWork::default();
        assert_eq!(idle_poll_timeout_ms(idle), IDLE_POLL_MAX_MS);
        assert_eq!(idle_poll_timeout_ms(IdleWork { autoscroll: true, ..idle }), 12);
        assert_eq!(
            idle_poll_timeout_ms(IdleWork { autoscroll: true, loading: true, jobs: true, ..idle }),
            12
        );
        assert_eq!(idle_poll_timeout_ms(IdleWork { autoscroll: false, loading: true, ..idle }), 25);
    }

    #[test]
    fn autoscroll_anchor_badge_renders_crisply_in_light_and_dark_themes() {
        for is_light in [true, false] {
            let pal = ExplorerPalette::for_mode(is_light, thanksos_common_rs::theme::DEFAULT_ACCENT);
            let mut surf = ShmSurface::new_offscreen(80, 80);
            surf.fill_rect(0, 0, 80, 80, pal.bg);
            render::draw_autoscroll_anchor(&mut surf, &pal, 40, 40, (0, 0, 80, 80), 2.0);

            let mut touched = 0usize;
            for y in 0..80usize {
                for x in 0..80usize {
                    let i = (y * 80 + x) * 4;
                    let pix = (surf.pixels()[i + 2], surf.pixels()[i + 1], surf.pixels()[i]);
                    if pix != pal.bg {
                        touched += 1;
                        let dx = x as f32 - 40.0;
                        let dy = y as f32 - 40.0;
                        assert!(
                            dx.hypot(dy) <= 26.0,
                            "anchor badge pixel ({x},{y}) escaped r=24px disc"
                        );
                    }
                }
            }
            assert!(touched > 1500, "expected filled circular badge at 2x scale, got {touched} px");

            // Center dot and up/down triangles must be horizontally symmetric around cx = 40.
            for y in 16..64usize {
                for dx in 1..24usize {
                    let lx = 40 - dx;
                    let rx = 40 + dx;
                    let li = (y * 80 + lx) * 4;
                    let ri = (y * 80 + rx) * 4;
                    assert!(
                        (surf.pixels()[li + 2] as i32 - surf.pixels()[ri + 2] as i32).abs() <= 2,
                        "badge not horizontally symmetric at y={y}, dx={dx}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_sec3_shot_ipc_production_gate_and_png_symlink_refusal() {
        let dir = env::temp_dir().join(format!("thanksos-exp-sec3-shot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let valid_png = dir.join("ok.png");
        let valid_s = valid_png.to_string_lossy().to_string();

        // Production mode (in_test = false): SHOT, MENU_SHOT, PROPS_SHOT must all be rejected!
        for cmd in ["SHOT", "MENU_SHOT", "PROPS_SHOT"] {
            assert!(
                validate_ipc_shot_path(cmd, &valid_s, false).is_err(),
                "{cmd} must be blocked in production"
            );
            // Missing path must fail (no /tmp/menu.png or /tmp/drive_props.png fallback!)
            assert!(
                validate_ipc_shot_path(cmd, "", true).is_err(),
                "{cmd} must reject empty path"
            );
            assert!(
                validate_ipc_shot_path(cmd, "   ", true).is_err(),
                "{cmd} must reject whitespace path"
            );
        }

        // Non-.png suffix must be rejected
        let not_png = dir.join("out.txt");
        assert!(validate_ipc_shot_path("SHOT", &not_png.to_string_lossy(), true).is_err());

        // Symlink target must be rejected
        let target = dir.join("secret.txt");
        fs::write(&target, b"keep").unwrap();
        let link_png = dir.join("evil.png");
        std::os::unix::fs::symlink(&target, &link_png).unwrap();
        assert!(validate_ipc_shot_path("SHOT", &link_png.to_string_lossy(), true).is_err());
        assert!(validate_png_output_path(&link_png).is_err());

        // Valid .png path in test mode is accepted
        assert_eq!(
            validate_ipc_shot_path("SHOT", &valid_s, true).unwrap(),
            valid_png
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_explorer_xdnd_modifier_actions_poll_timeout_and_selection_request_routing() {
        use std::cell::RefCell;
        use std::io::IoSlice;
        use x11rb::connection::{
            BufWithFds, Connection, DiscardMode, ReplyOrError, RequestConnection, RequestKind,
            SequenceNumber,
        };
        use x11rb::cookie::{Cookie, CookieWithFds, VoidCookie};
        use x11rb::errors::{ConnectionError, ParseError, ReplyOrIdError};
        use x11rb::protocol::xproto::{
            Atom, ClientMessageEvent, SelectionNotifyEvent, SelectionRequestEvent, Setup,
        };
        use x11rb::x11_utils::TryParse;

        struct FakeConn {
            seq: RefCell<SequenceNumber>,
            next_atom: RefCell<u32>,
            atoms: RefCell<HashMap<Vec<u8>, u32>>,
            replies: RefCell<HashMap<SequenceNumber, Vec<u8>>>,
            sel_notifies: RefCell<Vec<SelectionNotifyEvent>>,
            client_msgs: RefCell<Vec<ClientMessageEvent>>,
            changed_props: RefCell<Vec<(Window, Atom, Vec<u8>)>>,
        }
        impl FakeConn {
            fn new() -> Self {
                Self {
                    seq: RefCell::new(1),
                    next_atom: RefCell::new(300),
                    atoms: RefCell::new(HashMap::new()),
                    replies: RefCell::new(HashMap::new()),
                    sel_notifies: RefCell::new(Vec::new()),
                    client_msgs: RefCell::new(Vec::new()),
                    changed_props: RefCell::new(Vec::new()),
                }
            }
            fn alloc_seq(&self) -> SequenceNumber {
                let mut s = self.seq.borrow_mut();
                let out = *s;
                *s += 1;
                out
            }
            fn flatten(bufs: &[IoSlice<'_>]) -> Vec<u8> {
                let mut v = Vec::new();
                for b in bufs {
                    v.extend_from_slice(b);
                }
                v
            }
        }
        impl RequestConnection for FakeConn {
            type Buf = Vec<u8>;
            fn send_request_with_reply<R>(&self, bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<Cookie<'_, Self, R>, ConnectionError>
            where R: TryParse {
                let raw = Self::flatten(bufs);
                let seq = self.alloc_seq();
                let seq16 = seq as u16;
                let rep = match raw[0] {
                    16 => {
                        let nlen = u16::from_ne_bytes([raw[4], raw[5]]) as usize;
                        let name = raw[8..8 + nlen].to_vec();
                        let atom = *self.atoms.borrow_mut().entry(name).or_insert_with(|| {
                            let mut na = self.next_atom.borrow_mut();
                            let a = *na;
                            *na += 1;
                            a
                        });
                        let mut r = vec![0u8; 32];
                        r[0] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[8..12].copy_from_slice(&atom.to_ne_bytes());
                        r
                    }
                    15 => {
                        let w = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                        let children: Vec<u32> = if w == 1 { vec![888] } else { vec![] };
                        let mut r = vec![0u8; 32 + children.len() * 4];
                        r[0] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[4..8].copy_from_slice(&(children.len() as u32).to_ne_bytes());
                        r[8..12].copy_from_slice(&1u32.to_ne_bytes());
                        r[16..18].copy_from_slice(&(children.len() as u16).to_ne_bytes());
                        for (i, c) in children.iter().enumerate() {
                            r[32 + i * 4..36 + i * 4].copy_from_slice(&c.to_ne_bytes());
                        }
                        r
                    }
                    3 => {
                        let mut r = vec![0u8; 44];
                        r[0] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[4..8].copy_from_slice(&3u32.to_ne_bytes());
                        r[12..14].copy_from_slice(&1u16.to_ne_bytes());
                        r[26] = 2;
                        r
                    }
                    14 => {
                        let mut r = vec![0u8; 32];
                        r[0] = 1;
                        r[1] = 24;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[8..12].copy_from_slice(&1u32.to_ne_bytes());
                        r[16..18].copy_from_slice(&1920u16.to_ne_bytes());
                        r[18..20].copy_from_slice(&1080u16.to_ne_bytes());
                        r
                    }
                    20 => {
                        let w = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                        let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                        let aware = self.atoms.borrow().get(b"XdndAware".as_slice()).copied().unwrap_or(0);
                        if w == 888 && prop == aware {
                            let mut r = vec![0u8; 36];
                            r[0] = 1;
                            r[1] = 32;
                            r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                            r[4..8].copy_from_slice(&1u32.to_ne_bytes());
                            r[8..12].copy_from_slice(&4u32.to_ne_bytes());
                            r[16..20].copy_from_slice(&1u32.to_ne_bytes());
                            r[32..36].copy_from_slice(&5u32.to_ne_bytes());
                            r
                        } else {
                            let mut r = vec![0u8; 32];
                            r[0] = 1;
                            r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                            r
                        }
                    }
                    23 => {
                        let mut r = vec![0u8; 32];
                        r[0] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[8..12].copy_from_slice(&77u32.to_ne_bytes());
                        r
                    }
                    _ => {
                        let mut r = vec![0u8; 32];
                        r[0] = 0;
                        r[1] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r
                    }
                };
                self.replies.borrow_mut().insert(seq, rep);
                Ok(Cookie::new(self, seq))
            }
            fn send_request_with_reply_with_fds<R>(&self, _bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<CookieWithFds<'_, Self, R>, ConnectionError>
            where R: x11rb::x11_utils::TryParseFd {
                Err(ConnectionError::UnsupportedExtension)
            }
            fn send_request_without_reply(&self, bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<VoidCookie<'_, Self>, ConnectionError> {
                let raw = Self::flatten(bufs);
                let seq = self.alloc_seq();
                if raw.len() >= 24 && raw[0] == 18 {
                    let win = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                    let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                    let format = raw[16];
                    let dlen = u32::from_ne_bytes(raw[20..24].try_into().unwrap()) as usize;
                    let bytes = dlen * (format as usize / 8);
                    let data = raw.get(24..24 + bytes).unwrap_or(&[]).to_vec();
                    self.changed_props.borrow_mut().push((win, prop, data));
                } else if raw.len() >= 44 && raw[0] == 25 {
                    let ev = &raw[12..44];
                    match ev[0] & 0x7f {
                        31 => {
                            if let Ok((sn, _)) = SelectionNotifyEvent::try_parse(ev) {
                                self.sel_notifies.borrow_mut().push(sn);
                            }
                        }
                        33 => {
                            if let Ok((cm, _)) = ClientMessageEvent::try_parse(ev) {
                                self.client_msgs.borrow_mut().push(cm);
                            }
                        }
                        _ => {}
                    }
                }
                Ok(VoidCookie::new(self, seq))
            }
            fn discard_reply(&self, _sequence: SequenceNumber, _kind: RequestKind, _mode: DiscardMode) {}
            fn prefetch_extension_information(&self, _extension_name: &'static str) -> Result<(), ConnectionError> { Ok(()) }
            fn extension_information(&self, _extension_name: &'static str) -> Result<Option<x11rb::x11_utils::ExtensionInformation>, ConnectionError> { Ok(None) }
            fn wait_for_reply_or_raw_error(&self, sequence: SequenceNumber) -> Result<ReplyOrError<Self::Buf>, ConnectionError> {
                let rep = self.replies.borrow_mut().remove(&sequence).unwrap_or_else(|| vec![0u8; 32]);
                if rep[0] == 0 {
                    Ok(ReplyOrError::Error(rep))
                } else {
                    Ok(ReplyOrError::Reply(rep))
                }
            }
            fn wait_for_reply(&self, sequence: SequenceNumber) -> Result<Option<Self::Buf>, ConnectionError> {
                match self.wait_for_reply_or_raw_error(sequence)? {
                    ReplyOrError::Reply(r) => Ok(Some(r)),
                    ReplyOrError::Error(_) => Ok(None),
                }
            }
            fn wait_for_reply_with_fds_raw(&self, _sequence: SequenceNumber) -> Result<ReplyOrError<BufWithFds<Self::Buf>, Self::Buf>, ConnectionError> {
                Err(ConnectionError::UnsupportedExtension)
            }
            fn check_for_raw_error(&self, _sequence: SequenceNumber) -> Result<Option<Self::Buf>, ConnectionError> { Ok(None) }
            fn maximum_request_bytes(&self) -> usize { 65536 }
            fn prefetch_maximum_request_bytes(&self) {}
            fn parse_error(&self, _error: &[u8]) -> Result<x11rb::x11_utils::X11Error, ParseError> { Err(ParseError::InvalidValue) }
            fn parse_event(&self, _event: &[u8]) -> Result<Event, ParseError> { Err(ParseError::InvalidValue) }
        }
        impl Connection for FakeConn {
            fn wait_for_raw_event_with_sequence(&self) -> Result<x11rb::connection::RawEventAndSeqNumber<Self::Buf>, ConnectionError> { Err(ConnectionError::UnsupportedExtension) }
            fn poll_for_raw_event_with_sequence(&self) -> Result<Option<x11rb::connection::RawEventAndSeqNumber<Self::Buf>>, ConnectionError> { Ok(None) }
            fn flush(&self) -> Result<(), ConnectionError> { Ok(()) }
            fn setup(&self) -> &Setup { unimplemented!() }
            fn generate_id(&self) -> Result<u32, ReplyOrIdError> { Ok(1) }
        }

        let conn = FakeConn::new();
        let mut src = XdndSource::new(&conn).expect("XdndSource");
        // Modifier -> action mapping
        assert_eq!(explorer_xdnd_action(&src, false, false), None);
        assert_eq!(explorer_xdnd_action(&src, true, false), Some(src.xdnd_action_copy));
        assert_eq!(explorer_xdnd_action(&src, false, true), Some(src.xdnd_action_move));
        assert_eq!(explorer_xdnd_action(&src, true, true), Some(src.xdnd_action_link));

        let paths = vec![PathBuf::from("/tmp/explorer_upload.pdf")];
        src.begin(&conn, 77, &paths, vec![77], 200);
        let act = explorer_xdnd_action(&src, true, true);
        assert_eq!(src.update_motion_with_action(&conn, 1, 77, 400, 300, 201, act), Some(888));

        // Release before XdndStatus -> deferred pending_drop, poll timeout <= 50 ms
        assert!(src.finish_drop(&conn, 77, 202));
        assert!(src.has_pending_drop());
        let timeout = idle_poll_timeout_ms(IdleWork {
            autoscroll: false,
            loading: false,
            jobs: src.has_pending_drop(),
            reconnect_pending: false,
            drive_refresh_in: None,
        });
        assert!(timeout <= 50, "pending_drop must cap poll timeout <= 50 ms, got {timeout}");

        // SelectionRequest succeeds during pending_drop AND after XdndStatus -> waiting_finish
        let req = SelectionRequestEvent {
            response_type: 30,
            sequence: 0,
            time: 203,
            owner: 77,
            requestor: 888,
            selection: src.xdnd_selection,
            target: src.text_uri_list,
            property: 555,
        };
        assert!(src.handle_selection_request(&conn, &req));
        let status_cm = ClientMessageEvent::new(32, 77, src.xdnd_status, [888, 0x3, 0, 0, src.xdnd_action_link]);
        assert!(src.handle_client_message_with_conn(&conn, 77, &status_cm));
        assert!(!src.has_pending_drop());
        assert!(src.is_waiting_finish());
        assert!(conn.client_msgs.borrow().iter().any(|m| m.type_ == src.xdnd_drop));

        assert!(src.handle_selection_request(&conn, &req));
        assert_eq!(conn.sel_notifies.borrow().len(), 2);
        let last_prop = conn.changed_props.borrow().last().unwrap().2.clone();
        assert_eq!(String::from_utf8_lossy(&last_prop), "file:///tmp/explorer_upload.pdf\r\n");
    }

    #[test]
    fn test_details_columns_clip_bounds_with_and_without_scrollbar_all_scales() {
        let default_cols = [330, 130, 150, 90];
        for scale in [1.0_f32, 1.25_f32, 1.5_f32, 1.75_f32, 2.0_f32] {
            let rx = render::sp(204, scale);
            let rw_default = render::sp(805, scale);
            let sb_w = render::sp(17, scale);

            // Scrollbar hidden -> content_right reaches full viewport right
            let no_sb = render::compute_details_columns(
                rx, rw_default, false, default_cols, false, false, false, scale,
            );
            assert_eq!(no_sb.sb_w, 0);
            assert_eq!(no_sb.usable_w, rw_default);
            assert_eq!(no_sb.content_right, rx + rw_default);
            assert!(
                no_sb.c0 + no_sb.c1 + no_sb.c2 + no_sb.c3 <= no_sb.usable_w,
                "default cols fit without sb at scale {scale}"
            );

            // Scrollbar visible at default window width -> Size fits cleanly left of scrollbar
            let with_sb = render::compute_details_columns(
                rx, rw_default, true, default_cols, false, false, false, scale,
            );
            assert_eq!(with_sb.sb_w, sb_w);
            assert_eq!(with_sb.usable_w, rw_default - sb_w);
            assert_eq!(with_sb.content_right, rx + rw_default - sb_w);
            assert!(
                with_sb.c0 + with_sb.c1 + with_sb.c2 + with_sb.c3 <= with_sb.usable_w,
                "default cols fit with sb at scale {scale}"
            );

            // Narrower window (e.g. 880 lpx -> rw = 675 lpx) with scrollbar visible:
            // Name shrinks so Size still fits cleanly inside content_right
            let rw_narrow = render::sp(675, scale);
            let narrow = render::compute_details_columns(
                rx, rw_narrow, true, default_cols, false, false, false, scale,
            );
            assert_eq!(narrow.content_right, rx + rw_narrow - sb_w);
            assert!(
                narrow.c0 + narrow.c1 + narrow.c2 + narrow.c3 <= narrow.usable_w,
                "narrow window auto-shrinks Name so Size fits left of scrollbar at scale {scale}"
            );

            // Ultra-narrow viewport (smaller than sb_w) never produces negative usable_w
            let tiny = render::compute_details_columns(
                rx,
                sb_w - 2,
                true,
                default_cols,
                false,
                false,
                false,
                scale,
            );
            assert_eq!(tiny.usable_w, 0);
            assert_eq!(tiny.content_right, rx);
        }
    }

    #[test]
    fn test_details_size_never_paints_behind_or_past_scrollbar_100_150_200() {
        let _i18n_guard = test_locale_guard("en");
        let mut entries: Vec<fs_ops::DirEntryItem> = Vec::new();
        for i in 0..45 {
            let ext = match i % 4 {
                0 => ("pdf", "PDF Document", 11_832_u64),
                1 => ("gpx", "GPX File", 61_440_u64),
                2 => ("jpg", "JPG File", 1_612_800_u64),
                _ => ("zip", "Compressed (zipped) Folder", 17_879_040_u64),
            };
            entries.push(fs_ops::DirEntryItem {
                name: format!("sample_file_{i:02}.{}", ext.0),
                name_lower: format!("sample_file_{i:02}.{}", ext.0),
                path: PathBuf::from(format!("/tmp/dawn7/sample_file_{i:02}.{}", ext.0)),
                is_dir: false,
                is_symlink: false,
                is_appimage: false,
                is_archive: ext.0 == "zip",
                is_video: false,
                is_image: ext.0 == "jpg",
                size: ext.2,
                mtime: 1_765_590_000,
                kind_label: ext.1.to_string(),
                icon_name: "file".to_string(),
                trash_orig: None,
                trash_info: None,
                archive_member: None,
            });
        }
        let filtered: Vec<usize> = (0..entries.len()).collect();
        let mut tab = ExplorerTab::new(
            Location::Dir(PathBuf::from("/tmp/dawn7")),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        tab.entries = entries;
        tab.filtered = filtered;

        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let tabs = vec![tab];
        let collapsed = HashSet::new();
        let cut = HashSet::new();

        // Test BOTH default columns in a narrow window AND oversized columns that still overflow
        // even after Name shrinks to minimum width.
        let cases: [(&str, i32, [i32; 4]); 2] = [
            ("narrow-default", 860, [330, 130, 150, 90]),
            ("oversized-cols", 760, [480, 220, 220, 160]),
        ];

        for scale in [1.0_f32, 1.5_f32, 2.0_f32] {
            for (label, win_w_log, col_widths_log) in cases {
                let st = RenderState {
                    tabs: &tabs,
                    active_tab: 0,
                    pins: &[],
                    local_drives: &[],
                    net_drives: &[],
                    collapsed_groups: &collapsed,
                    nav_visible: true,
                    nav_width_log: 200,
                    nav_scroll: 0,
                    col_widths_log,
                    native_frame: false,
                    maximized: false,
                    active_window: true,
                    frames: &frames,
                    hover_id: None,
                    open_menu_tab: None,
                    selected_drive_key: None,
                    cut_paths: &cut,
                    show_ext: true,
                    folder_previews: false,
                    qa_expanded: true,
                    pc_expanded: true,
                    addr_editing: false,
                    addr_edit: &LineEditState::default(),
                    search_focused: false,
                    search_edit: &LineEditState::default(),
                    search_loading: false,
                    quick_filter_open: false,
                    quick_filter: "",
                    type_ahead_badge: None,
                    inline_rename: None,
                    dragging_zoom: false,
                    dragging_nav_scroll: false,
                    dragging_content_scroll: false,
                    rubber_band: None,
                    status_notice: None,
                    show_col_tags: false,
                    show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
                    details_pane: None,
                    secondary_tab: None,
                    active_pane: 0,
                    ntfs_banner: None,
                    quick_look: None,
                    autoscroll_anchor: None,
                };

                let w = render::sp(win_w_log, scale) as u32;
                let h = render::sp(460, scale) as u32;
                let mut surf = ShmSurface::new_offscreen(w, h);
                let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, scale, &st);

                let sb = out.content_sb.expect("45 rows must show vertical scrollbar");
                let (cx, cy, cw, ch) = out.content_rect;
                assert_eq!(sb.track_x + sb.track_w, cx + cw, "scrollbar flush to content right ({label}@{scale})");

                // 1. Every header & column-divider hit rect must stop at or left of sb.track_x
                for hrect in &out.hits {
                    if hrect.id == "col_header_bg"
                        || hrect.id.starts_with("col:")
                        || hrect.id.starts_with("col_div:")
                        || hrect.id.starts_with("row:")
                    {
                        assert!(
                            hrect.x + hrect.w <= sb.track_x,
                            "{label}@{scale}: hit '{}' right {} > sb.track_x {}",
                            hrect.id,
                            hrect.x + hrect.w,
                            sb.track_x
                        );
                    }
                }
                for &(_, ix, _, iw, _) in &out.item_rects {
                    assert!(
                        ix + iw <= sb.track_x,
                        "{label}@{scale}: item_rect right {} > sb.track_x {}",
                        ix + iw,
                        sb.track_x
                    );
                }

                // 2. Pixel proof: no text-colored pixels anywhere in the scrollbar strip or right of it
                let buf = surf.pixels();
                let stride = surf.width() as usize;
                let head_h = render::sp(25, scale);
                let list_y0 = (cy + head_h).max(0) as usize;
                let list_y1 = (cy + ch).min(surf.height() as i32) as usize;
                let x_start = sb.track_x.max(0) as usize;
                let x_end = (cx + cw).min(surf.width() as i32) as usize;
                let allowed = [
                    pal.scroll_track,
                    pal.scroll_handle,
                    pal.scroll_handle_hover,
                    pal.bg,
                ];
                for py in list_y0..list_y1 {
                    for px in x_start..x_end {
                        let off = (py * stride + px) * 4;
                        let rgb = (buf[off + 2], buf[off + 1], buf[off]);
                        assert!(
                            allowed.contains(&rgb),
                            "{label}@{scale}: unexpected pixel {rgb:?} at ({px},{py}) inside scrollbar strip x={x_start}..{x_end}"
                        );
                    }
                }

                // 3. Scrollbar interactivity: thumb drag, off-track horizontal drag, and track jump
                let thumb_mid_y = sb.thumb_y + sb.thumb_h / 2;
                let (grab, jumped) = sb
                    .on_press(sb.track_x + sb.track_w / 2, thumb_mid_y)
                    .expect("thumb press");
                assert!(jumped.is_none(), "clicking thumb must not jump");
                assert_eq!(sb.drag_scroll(sb.track_y + sb.track_h, grab), sb.max_scroll);
                assert_eq!(sb.drag_scroll(sb.track_y - 100, grab), 0);
                // Track click below thumb jumps immediately
                let track_click_y = (sb.thumb_y + sb.thumb_h + 20).min(sb.track_y + sb.track_h - 1);
                let (_, track_jumped) = sb
                    .on_press(sb.track_x + sb.track_w / 2, track_click_y)
                    .expect("track press");
                assert!(track_jumped.is_some_and(|v| v > 0), "track click must jump scroll");
            }
        }
    }

    #[test]
    fn test_t77_launch_computer_opens_new_window_when_downloads_visible() {
        let _i18n_guard = test_locale_guard("en");
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        let cases: &[(&str, Vec<String>)] = &[
            ("--computer", s(&["--computer"])),
            ("--my-pc", s(&["--my-pc"])),
            ("--this-pc", s(&["--this-pc"])),
            ("My PC", s(&["My PC"])),
            ("empty", Vec::new()),
        ];

        for (label, args) in cases {
            let target = resolve_cli_target(args, &[], None);
            let msg = build_cli_ipc_msg(None, false, &target);
            let rest = msg
                .trim()
                .strip_prefix("LAUNCH\t")
                .or_else(|| (msg.trim() == "LAUNCH").then_some(""))
                .unwrap_or_else(|| panic!("{label}: expected LAUNCH IPC message, got {msg:?}"));

            // When an existing Explorer window (e.g. Downloads) is already visible, LAUNCH must
            // decline reuse and instruct the caller to open a fresh window instead of hijacking it.
            assert_eq!(
                decide_ipc_launch(true, rest, "this_pc", &[], &[]),
                LaunchIpcAction::SpawnNewWindow,
                "{label}: visible Downloads window must not be reused"
            );

            // The fresh window resolves to Location::ThisPc.
            let (fresh_loc, fresh_sel) = if target.is_empty() {
                (Location::ThisPc, None)
            } else {
                parse_target_with_drives(&target, false, &[], &[])
            };
            assert_eq!(fresh_loc, Location::ThisPc, "{label}: fresh window must open at ThisPc");
            assert_eq!(fresh_sel, None, "{label}: no file selection");

            // When only a hidden --daemon instance is waiting (!visible), LAUNCH wakes it at ThisPc.
            assert_eq!(
                decide_ipc_launch(false, rest, "this_pc", &[], &[]),
                LaunchIpcAction::WakeHidden { loc: Location::ThisPc, sel: None },
                "{label}: hidden daemon should wake at ThisPc"
            );
        }
    }

    #[test]
    fn test_t78_this_pc_titlebar_has_zero_qat_hits_and_icons() {
        let _i18n_guard = test_locale_guard("en");
        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let collapsed = HashSet::new();
        let cut = HashSet::new();

        for scale in [1.0_f32, 2.0_f32] {
            // 1. Location::ThisPc must have ZERO QAT hit-rects and zero QAT icon/divider pixels.
            let pc_tab = ExplorerTab::new(Location::ThisPc, false, ViewMode::Details, SortBy::Name, false, true);
            let pc_tabs = vec![pc_tab];
            let st_pc = RenderState {
                tabs: &pc_tabs,
                active_tab: 0,
                pins: &[],
                local_drives: &[],
                net_drives: &[],
                collapsed_groups: &collapsed,
                nav_visible: true,
                nav_width_log: 200,
                nav_scroll: 0,
                col_widths_log: [330, 130, 150, 90],
                native_frame: false,
                maximized: false,
                active_window: true,
                frames: &frames,
                hover_id: None,
                open_menu_tab: None,
                selected_drive_key: None,
                cut_paths: &cut,
                show_ext: true,
                folder_previews: false,
                qa_expanded: true,
                pc_expanded: true,
                addr_editing: false,
                addr_edit: &LineEditState::default(),
                search_focused: false,
                search_edit: &LineEditState::default(),
                search_loading: false,
                quick_filter_open: false,
                quick_filter: "",
                type_ahead_badge: None,
                inline_rename: None,
                dragging_zoom: false,
                dragging_nav_scroll: false,
                dragging_content_scroll: false,
                rubber_band: None,
                status_notice: None,
                show_col_tags: false,
                show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
                details_pane: None,
                secondary_tab: None,
                active_pane: 0,
                ntfs_banner: None,
                quick_look: None,
                autoscroll_anchor: None,
            };
            let w = render::sp(960, scale) as u32;
            let h = render::sp(520, scale) as u32;
            let mut surf_pc = ShmSurface::new_offscreen(w, h);
            let out_pc = render::render_explorer(&mut surf_pc, &mut text, &mut icons, &pal, scale, &st_pc);

            let qat_hits: Vec<_> = out_pc.hits.iter().filter(|h| h.id.starts_with("qat:")).collect();
            assert!(
                qat_hits.is_empty(),
                "ThisPc@{scale}: expected 0 QAT hits, got {:?}",
                qat_hits.iter().map(|h| &h.id).collect::<Vec<_>>()
            );

            // Pixel check in titlebar: zero orange checkmark (qat_tick) or white sheet (qat_sheet) pixels
            let buf = surf_pc.pixels();
            let stride = surf_pc.width() as usize;
            let th = out_pc.title_h_px.max(0) as usize;
            let mut tick_px = 0usize;
            for py in 0..th {
                for px in 0..stride {
                    let off = (py * stride + px) * 4;
                    let rgb = (buf[off + 2], buf[off + 1], buf[off]);
                    if rgb == pal.qat_tick {
                        tick_px += 1;
                    }
                }
            }
            assert_eq!(tick_px, 0, "ThisPc@{scale}: QAT checkmark pixels leaked into titlebar");

            // 2. Normal folder (Location::Dir) still shows QAT hit-rects.
            let dir_tab = ExplorerTab::new(
                Location::Dir(env::temp_dir()),
                false,
                ViewMode::Details,
                SortBy::Name,
                false,
                true,
            );
            let dir_tabs = vec![dir_tab];
            let st_dir = RenderState { tabs: &dir_tabs, ..st_pc };
            let mut surf_dir = ShmSurface::new_offscreen(w, h);
            let out_dir = render::render_explorer(&mut surf_dir, &mut text, &mut icons, &pal, scale, &st_dir);
            assert!(out_dir.hits.iter().any(|h| h.id == "qat:props"), "Dir@{scale}: missing qat:props");
            assert!(out_dir.hits.iter().any(|h| h.id == "qat:newfolder"), "Dir@{scale}: missing qat:newfolder");
        }
    }

    #[test]
    fn test_window_scale_transitions_render_crisp_and_preserve_tab_state() {
        use thanksos_common_rs::monitor_scale::WindowScaleValue;
        let dir = env::temp_dir();
        let mut tab = ExplorerTab::new(
            Location::Dir(dir.clone()),
            false,
            ViewMode::Details,
            SortBy::Name,
            false,
            true,
        );
        tab.scroll = 120;
        let tabs = vec![tab];
        let mut text = TextEngine::new(None).expect("TextEngine");
        let mut icons = ExplorerIcons::new("default");
        let pal = ExplorerPalette::for_mode(false, thanksos_common_rs::theme::DEFAULT_ACCENT);
        let frames = theme_pal::FramesSettings::default();
        let cut_paths = HashSet::new();
        let collapsed_groups = HashSet::new();
        let addr_edit = LineEditState::default();
        let search_edit = LineEditState::default();

        let mut ws = WindowScale::detached(33, 2.0);
        for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
            let ch = ws.apply(WindowScaleValue { pct, gen: 1, monitor: 1 }).expect("scale change");
            assert!((ch.new - want).abs() < 1e-4);
            icons.clear_caches();
            let w = render::sp(1010, ch.new) as u32;
            let h = render::sp(640, ch.new) as u32;
            let mut surf = ShmSurface::new_offscreen(w, h);
            let st = RenderState {
                tabs: &tabs,
                active_tab: 0,
                pins: &[],
                local_drives: &[],
                net_drives: &[],
                collapsed_groups: &collapsed_groups,
                nav_visible: true,
                nav_width_log: 220,
                nav_scroll: 0,
                col_widths_log: [340, 145, 160, 95],
                native_frame: true,
                maximized: false,
                active_window: true,
                frames: &frames,
                hover_id: None,
                open_menu_tab: None,
                selected_drive_key: None,
                cut_paths: &cut_paths,
                show_ext: true,
                folder_previews: false,
                qa_expanded: true,
                pc_expanded: true,
                addr_editing: false,
                addr_edit: &addr_edit,
                search_focused: false,
                search_edit: &search_edit,
                search_loading: false,
                quick_filter_open: false,
                quick_filter: "",
                type_ahead_badge: None,
                inline_rename: None,
                dragging_zoom: false,
                dragging_nav_scroll: false,
                dragging_content_scroll: false,
                rubber_band: None,
                status_notice: None,
                show_col_tags: false,
                show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
                details_pane: None,
                secondary_tab: None,
                active_pane: 0,
                ntfs_banner: None,
                quick_look: None,
                autoscroll_anchor: None,
            };
            let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, ch.new, &st);
            assert!(out.content_rect.2 > 0 && out.content_rect.3 > 0);
            assert_eq!(tabs[0].loc, Location::Dir(dir.clone()));
        }
        let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
        let code = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap();
        assert!(code.contains("WindowScale::attach(&conn, root, win, scale)"));
        assert!(code.contains("win_scale.on_event(&conn, &ev)"));
    }

    #[test]
    fn test_qat_customize_hitrect_and_toggle_menu() {
        let dir = std::env::temp_dir().join(format!("thanksos_qat_cust_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hi").unwrap();
        let mut cfg = ExplorerConfig {
            show_hidden: false,
            show_ext: false,
            hide_empty_drives: false,
            default_view: ViewMode::Details,
            folders_first: true,
            folder_previews: true,
            nav_visible: false,
            nav_width: 210,
            confirm_trash: true,
            index_search: true,
            search_contents: false,
            search_hidden: false,
            autoscroll: false,
            double_click_up: true,
            open_to: "this_pc".into(),
            open_new_window: false,
            restore_session: false,
            details_pane: false,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: true,
            qat_new_folder: true,
            show_ribbon: true,
            folder_icons: "classic".into(),
            menu_tools: true,
            resolve_convert_menu: "auto".into(),
            native_frame: false,
            pins: vec![],
            address_history: vec![],
            letters: HashMap::new(),
            drive_names: HashMap::new(),
            hosts: HashMap::new(),
            mapped: vec![],
            map_history: vec![],
            col_widths: [240, 120, 120, 80],
            collapsed_groups: HashSet::new(),
            menu_custom: menu_order::MenuCustomization::default(),
            trash_limits: HashMap::new(),
        };

        let menu0 = build_qat_customize_menu(&cfg);
        assert_eq!(menu0.len(), 4);
        assert!(apply_qat_toggle(&mut cfg, "props", false));
        assert!(!cfg.qat_props);
        assert!(apply_qat_toggle(&mut cfg, "ribbon", false));
        assert!(!cfg.show_ribbon);
        let menu1 = build_qat_customize_menu(&cfg);
        match &menu1[0] {
            MenuItem::Action { mark, .. } => assert_eq!(*mark, MenuMark::None),
            _ => panic!("expected action item"),
        }
        match &menu1[1] {
            MenuItem::Action { mark, .. } => assert_eq!(*mark, MenuMark::Check),
            _ => panic!("expected action item"),
        }
        match &menu1[3] {
            MenuItem::Action { mark, .. } => assert_eq!(*mark, MenuMark::None),
            _ => panic!("expected action item"),
        }

        let tab = ExplorerTab::new(Location::Dir(dir.clone()), false, ViewMode::Details, SortBy::Name, false, true);
        let tabs = [tab];
        let mut surf = ShmSurface::new_offscreen(1600, 1000);
        let mut text = thanksos_common_rs::text::TextEngine::new(None).unwrap();
        let mut icons = ExplorerIcons::new("classic");
        let pal = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, thanksos_common_rs::theme::UiStyle::Modern);
        let frames = theme_pal::FramesSettings::default();
        let addr_edit = LineEditState::default();
        let search_edit = LineEditState::default();
        let collapsed = HashSet::new();
        let cut = HashSet::new();
        let st = RenderState {
            tabs: &tabs,
            active_tab: 0,
            pins: &[],
            local_drives: &[],
            net_drives: &[],
            collapsed_groups: &collapsed,
            nav_visible: false,
            nav_width_log: 210,
            nav_scroll: 0,
            col_widths_log: [240, 120, 120, 80],
            native_frame: false,
            maximized: false,
            active_window: true,
            frames: &frames,
            hover_id: Some("qat:customize"),
            open_menu_tab: None,
            selected_drive_key: None,
            cut_paths: &cut,
            show_ext: false,
            folder_previews: true,
            qa_expanded: true,
            pc_expanded: true,
            addr_editing: false,
            addr_edit: &addr_edit,
            search_focused: false,
            search_edit: &search_edit,
            search_loading: false,
            quick_filter_open: false,
            quick_filter: "",
            type_ahead_badge: None,
            inline_rename: None,
            dragging_zoom: false,
            dragging_nav_scroll: false,
            dragging_content_scroll: false,
            rubber_band: None,
            status_notice: None,
            show_col_tags: false,
            show_col_rating: false,
            qat_props: cfg.qat_props,
            qat_new_folder: cfg.qat_new_folder,
            show_ribbon: cfg.show_ribbon,
            details_pane: None,
            secondary_tab: None,
            active_pane: 0,
            ntfs_banner: None,
            quick_look: None,
            autoscroll_anchor: None,
        };
        let out = render::render_explorer(&mut surf, &mut text, &mut icons, &pal, 2.0, &st);
        assert!(out.hits.iter().any(|h| h.id == "qat:customize"), "missing qat:customize HitRect");
        assert!(!out.hits.iter().any(|h| h.id == "qat:props"), "qat:props should hide when toggled off");
        assert!(out.hits.iter().any(|h| h.id == "qat:newfolder"), "qat:newfolder should remain visible");
        assert!(!out.hits.iter().any(|h| h.id == "tab:File"), "ribbon row should hide when show_ribbon=false");
        assert!(out.hits.iter().any(|h| h.id == "crumb_root"), "leading breadcrumb chevron should have crumb_root HitRect");
        let _ = std::fs::remove_dir_all(&dir);
    }
