// Tests moved from src/fs_ops.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_up_from_drive_root_and_drive_letters() {
        let drv_c = DriveInfo {
            key: "/".into(),
            label: "System".into(),
            name: "System (C:)".into(),
            letter: Some("C".into()),
            mount_point: Some(PathBuf::from("/")),
            dev: "/dev/nvme0n1p2".into(),
            fs_type: "ext4".into(),
            kind: "os".into(),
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
        let drv_d = DriveInfo {
            key: "uuid-data-1".into(),
            label: "DataDisk".into(),
            name: "DataDisk (D:)".into(),
            letter: Some("D".into()),
            mount_point: Some(PathBuf::from("/run/media/testuser/DataDisk")),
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
        let drv_e = DriveInfo {
            key: "uuid-backup-2".into(),
            label: "Backup".into(),
            name: "Backup (E:)".into(),
            letter: Some("E".into()),
            mount_point: Some(PathBuf::from("/run/media/testuser/Backup")),
            dev: "/dev/sdb1".into(),
            fs_type: "ext4".into(),
            kind: "fixed".into(),
            total_bytes: Some(2_000_000_000_000),
            free_bytes: Some(800_000_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        let local = vec![drv_c, drv_d, drv_e];
        let net: Vec<DriveInfo> = Vec::new();

        // Up from drive roots MUST return None (meaning navigate to This PC)!
        assert_eq!(resolve_up_target(Path::new("/"), &local, &net), None);
        assert_eq!(
            resolve_up_target(Path::new("/run/media/testuser/DataDisk"), &local, &net),
            None
        );
        assert_eq!(
            resolve_up_target(Path::new("/run/media/testuser/DataDisk/"), &local, &net),
            None
        );
        // Up from a subfolder inside D: goes to D:'s root first
        assert_eq!(
            resolve_up_target(Path::new("/run/media/testuser/DataDisk/Videos"), &local, &net),
            Some(PathBuf::from("/run/media/testuser/DataDisk"))
        );

        // Drive letter change + C: protection + swap
        let mut letters: HashMap<String, String> = HashMap::new();
        letters.insert("/".into(), "C".into());
        letters.insert("uuid-data-1".into(), "D".into());
        letters.insert("uuid-backup-2".into(), "E".into());
        assert!(set_drive_letter(&mut letters, &local, "/", Some("Z"), false).is_err());
        assert!(set_drive_letter(&mut letters, &local, "uuid-data-1", Some("C"), false).is_err());
        assert!(set_drive_letter(&mut letters, &local, "uuid-data-1", Some("E"), false).is_err());
        assert_eq!(
            set_drive_letter(&mut letters, &local, "uuid-data-1", Some("E"), true).unwrap(),
            Some("E".into())
        );
        assert_eq!(letters.get("uuid-data-1").map(String::as_str), Some("E"));
        assert_eq!(letters.get("uuid-backup-2").map(String::as_str), Some("D"));
        assert_eq!(
            set_drive_letter(&mut letters, &local, "uuid-data-1", Some("G"), false).unwrap(),
            Some("G".into())
        );
        assert_eq!(letters.get("uuid-data-1").map(String::as_str), Some("G"));

        // drives.json round-trip
        let tmp = PathBuf::from(format!("/tmp/thanksos-explorer-test-drvjson-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut names = HashMap::new();
        names.insert("uuid-data-1".into(), "MediaVault".into());
        save_drives_json(&tmp, &letters, &names, &local, &net);
        assert!(tmp.join("drives.json").is_file());
        let mut l2 = HashMap::new();
        let mut n2 = HashMap::new();
        load_drives_json_overrides(&tmp, &mut l2, &mut n2);
        assert_eq!(l2.get("uuid-data-1").map(String::as_str), Some("G"));
        assert_eq!(n2.get("uuid-data-1").map(String::as_str), Some("MediaVault"));
        let _ = fs::remove_dir_all(&tmp);

        assert_eq!(filemode_string(libc::S_IFREG | 0o644), "-rw-r--r--");
        assert_eq!(filemode_string(libc::S_IFDIR | 0o755), "drwxr-xr-x");
    }

    #[test]
    fn test_natural_sort_and_formatting() {
        assert_eq!(natural_cmp("file2.txt", "file10.txt"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("Item_1", "item_02"), std::cmp::Ordering::Less);
        let us = crate::region::RegionFmt::from_parts("en_US", "en_US", "24", "en_US", "en_US", "", "", "", "");
        assert_eq!(us.fmt_kb(0), "0 KB");
        assert_eq!(us.fmt_kb(1), "1 KB");
        assert_eq!(us.fmt_kb(4096), "4 KB");
        assert_eq!(us.fmt_kb(1_263_616), "1,234 KB");
        assert_eq!(us.fmt_size(396 * 1024 * 1024 * 1024), "396 GB");
        assert_eq!(type_name("archive.zip", false), "Compressed (zipped) Folder");
        assert_eq!(type_name("clip.mp4", false), "MP4 File");
        assert_eq!(type_name("notes.txt", false), "Text Document");
        assert_eq!(type_name("report.pdf", false), "PDF Document");
        assert_eq!(type_name("StudioApp.AppImage", false), "Application");
    }

    #[test]
    fn test_zoom_slider_steps_and_exact_icon_sizes() {
        assert_eq!(ZOOM_STEPS.len(), 6);
        assert_eq!(zoom_step_from_frac(0.0), ViewMode::Details);
        assert_eq!(zoom_step_from_frac(0.2), ViewMode::List);
        assert_eq!(zoom_step_from_frac(0.4), ViewMode::SmallIcons);
        assert_eq!(zoom_step_from_frac(0.6), ViewMode::MediumIcons);
        assert_eq!(zoom_step_from_frac(0.8), ViewMode::LargeIcons);
        assert_eq!(zoom_step_from_frac(1.0), ViewMode::ExtraLargeIcons);
        assert_eq!(zoom_step_from_x(100, 100, 100), ViewMode::Details);
        assert_eq!(zoom_step_from_x(180, 100, 100), ViewMode::LargeIcons);
        assert_eq!(zoom_step_from_x(250, 100, 100), ViewMode::ExtraLargeIcons);

        assert_eq!(zoom_step_delta(ViewMode::Details, 1), ViewMode::List);
        assert_eq!(zoom_step_delta(ViewMode::LargeIcons, 1), ViewMode::ExtraLargeIcons);
        assert_eq!(zoom_step_delta(ViewMode::ExtraLargeIcons, 1), ViewMode::ExtraLargeIcons);
        assert_eq!(zoom_step_delta(ViewMode::Details, -1), ViewMode::Details);

        assert_eq!(ViewMode::ExtraLargeIcons.icon_logical_px(), 256);
        assert_eq!(ViewMode::ExtraLargeIcons.cell_logical_size(), (276, 316));
        assert_eq!(ViewMode::LargeIcons.icon_logical_px(), 96);
        assert_eq!(ViewMode::LargeIcons.cell_logical_size(), (118, 156));
        assert_eq!(ViewMode::MediumIcons.icon_logical_px(), 48);
        assert_eq!(ViewMode::MediumIcons.cell_logical_size(), (78, 94));
        assert_eq!(ViewMode::SmallIcons.icon_logical_px(), 16);
        assert_eq!(ViewMode::List.icon_logical_px(), 16);
    }

    #[test]
    fn test_fstab_and_mounts_cifs_unescaping_hosts_and_dedup() {
        let fstab = "\
# Static shares
//10.0.0.50/16TB\\040Share /mnt/server/16TB\\040Share cifs username=guest,x-systemd.automount,nofail 0 0
//10.0.0.50/Torrent /mnt/server/Torrent cifs username=guest,x-systemd.automount,nofail 0 0
//10.0.0.50/CAMERA /mnt/server/CAMERA cifs username=guest,x-systemd.automount,nofail 0 0
//10.0.0.50/Offline\\040Backup /mnt/server/Offline\\040Backup cifs username=guest,x-systemd.automount,nofail 0 0
";
        let mounts = "\
//10.0.0.50/16TB\\040Share /mnt/server/16TB\\040Share cifs rw,relatime,vers=3.0 0 0
//10.0.0.50/Torrent /mnt/server/Torrent cifs rw,relatime,vers=3.0 0 0
//10.0.0.50/CAMERA /mnt/server/CAMERA cifs rw,relatime,vers=3.0 0 0
";
        let mut hosts = HashMap::new();
        hosts.insert("10.0.0.50".to_string(), "FILESERVER".to_string());

        let shares = parse_network_shares(fstab, mounts, &hosts);
        assert_eq!(shares.len(), 4, "must deduplicate mounted + fstab and keep unmounted automount");
        let share16 = shares
            .iter()
            .find(|s| s.key == "//10.0.0.50/16TB Share")
            .expect("escaped space share must unescape \\040");
        assert_eq!(share16.mount_point, "/mnt/server/16TB Share");
        assert_eq!(share16.share_label, "16TB Share");
        assert_eq!(share16.host_disp, "FILESERVER");
        assert!(shares.iter().any(|s| s.key == "//10.0.0.50/Offline Backup"));
        assert_eq!(unescape_mount(r"/mnt/a\040b\011c\134d"), "/mnt/a b\tc\\d");
    }

    #[test]
    fn test_uuid_drive_letter_persistence_and_drive_names() {
        let mut letters = HashMap::new();
        letters.insert("/".into(), "C".into());
        letters.insert("97fa1131-18df-4921-bbac-50875a25d2eb".into(), "D".into());
        letters.insert("01DD6EA39D51C7D0".into(), "E".into());
        letters.insert("09bb05e6-976c-4f9c-ada8-ce119da19ba7".into(), "F".into());
        letters.insert("9e4e833b-6524-427a-8b6a-780b91cc16b3".into(), "G".into());
        letters.insert("F482-B136".into(), "M".into());
        letters.insert("//10.0.0.50/CAMERA".into(), "X".into());
        letters.insert("//10.0.0.50/Torrent".into(), "Y".into());
        letters.insert("//10.0.0.50/16TB Share".into(), "Z".into());

        let mk_local = |key: &str, label: &str, kind: &str, mp: &str| DriveInfo {
            key: key.into(),
            label: label.into(),
            name: label.into(),
            letter: None,
            mount_point: Some(PathBuf::from(mp)),
            dev: "/dev/sdx1".into(),
            fs_type: "ext4".into(),
            kind: kind.into(),
            total_bytes: Some(1_000_000_000_000),
            free_bytes: Some(500_000_000_000),
            mounted: true,
            network: false,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: String::new(),
            mapped_target: None,
        };
        let mk_net = |key: &str, label: &str, host: &str| DriveInfo {
            key: key.into(),
            label: label.into(),
            name: String::new(),
            letter: None,
            mount_point: Some(PathBuf::from(format!("/mnt/net/{label}"))),
            dev: key.into(),
            fs_type: "NTFS".into(),
            kind: "net".into(),
            total_bytes: Some(1_000_000_000_000),
            free_bytes: Some(500_000_000_000),
            mounted: true,
            network: true,
            encrypted: false,
            locked: false,
            enc_type: String::new(),
            clear_key: false,
            host: host.into(),
            mapped_target: None,
        };

        let mut local = vec![
            mk_local("9e4e833b-6524-427a-8b6a-780b91cc16b3", "Torrent", "fixed", "/run/media/u/Torrent"),
            mk_local("97fa1131-18df-4921-bbac-50875a25d2eb", "Dawn7", "fixed", "/run/media/u/Dawn7"),
            mk_local("01dd6ea39d51c7d0", "OPTANE", "fixed", "/run/media/u/OPTANE"), // lowercase UUID test!
            mk_local("09bb05e6-976c-4f9c-ada8-ce119da19ba7", "kubuntu_qvo", "fixed", "/run/media/u/kubuntu_qvo"),
            mk_local("F482-B136", "Ventoy", "usb", "/run/media/u/Ventoy"),
            mk_local("/", "kubuntu_nvme", "os", "/"),
        ];
        let mut net = vec![
            mk_net("//10.0.0.50/16TB Share", "16TB Share", "FILESERVER"),
            mk_net("//10.0.0.50/CAMERA", "CAMERA", "FILESERVER"),
            mk_net("//10.0.0.50/Torrent", "Torrent", "FILESERVER"),
        ];

        finalize_drive_letters(&mut local, &mut net, &mut letters);

        let mut names = HashMap::new();
        names.insert("/".into(), "Disk".into());
        names.insert("01DD6EA39D51C7D0".into(), "Archive Drive".into());
        apply_drive_names(&mut local, &mut net, &names);

        let local_summary: Vec<String> = local.iter().map(|d| d.name.clone()).collect();
        assert_eq!(
            local_summary,
            vec![
                "Disk (C:)",
                "Dawn7 (D:)",
                "Archive Drive (E:)",
                "kubuntu_qvo (F:)",
                "Torrent (G:)",
                "Ventoy (M:)",
            ]
        );
        let net_summary: Vec<String> = net.iter().map(|d| d.name.clone()).collect();
        assert_eq!(
            net_summary,
            vec![
                r"CAMERA (\\FILESERVER) (X:)",
                r"Torrent (\\FILESERVER) (Y:)",
                r"16TB Share (\\FILESERVER) (Z:)",
            ]
        );
    }

    #[test]
    fn test_regional_date_and_number_formatting_from_region_json() {
        let tmp_dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-region-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let reg_file = tmp_dir.join("region.json");

        let saved_pin = env::var("THANKSOS_SHELL_REGION").ok();
        let saved_file = env::var("THANKSOS_SHELL_REGION_FILE").ok();
        env::remove_var("THANKSOS_SHELL_REGION");
        env::set_var("THANKSOS_SHELL_REGION_FILE", &reg_file);

        // 1. uk_UA regional format: DD.MM.YYYY HH:MM + NBSP thousands + comma decimal
        fs::write(
            &reg_file,
            r#"{"numbers":"uk_UA","dates":"uk_UA","clock":"24"}"#,
        )
        .unwrap();
        assert_eq!(fmt_num_commas(1065), "1\u{00a0}065");
        assert_eq!(fmt_size(31_232), "30,5 KB");
        assert_eq!(fmt_kb(1_263_616), "1\u{00a0}234 KB");
        let dt_ua = fmt_mtime(1_795_380_480); // 2026-11-23 UTC
        assert!(
            dt_ua.contains(".11.2026 ") && dt_ua.contains(':'),
            "expected DD.MM.YYYY HH:MM, got {dt_ua:?}"
        );

        // 2. Explicit date_format + custom separators override in region.json
        fs::write(
            &reg_file,
            r#"{"numbers":"en_US","dates":"en_US","date_format":"DD.MM.YYYY","time_format":"HH:MM","decimal":",","group":" "}"#,
        )
        .unwrap();
        assert_eq!(fmt_num_commas(1065), "1 065");
        assert_eq!(fmt_size(31_232), "30,5 KB");
        let dt_custom = fmt_mtime(1_795_380_480);
        assert!(dt_custom.contains(".11.2026 "), "expected custom DD.MM.YYYY, got {dt_custom:?}");

        // Restore env & clean up temp dir
        match saved_pin {
            Some(v) => env::set_var("THANKSOS_SHELL_REGION", v),
            None => env::remove_var("THANKSOS_SHELL_REGION"),
        }
        match saved_file {
            Some(v) => env::set_var("THANKSOS_SHELL_REGION_FILE", v),
            None => env::remove_var("THANKSOS_SHELL_REGION_FILE"),
        }
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_bitlocker_and_resolve_helpers() {
        let raw = "123456789012345678901234567890123456789012345678";
        let norm = normalize_bitlocker_key(raw).unwrap();
        assert_eq!(norm, "123456-789012-345678-901234-567890-123456-789012-345678");
        assert!(normalize_bitlocker_key("12345").is_err());
        assert!(normalize_bitlocker_key("abcdef").is_err());
        assert!(parse_bitlk_dump("Keyslot 0:\n  Protection type: Clear key\n"));
        assert!(!parse_bitlk_dump("Protection type: Recovery passphrase"));

        let src = PathBuf::from("/tmp/thanksos-explorer-test-resolve/clip.mp4");
        let out_audio = resolve_output_path(&src, false, false);
        assert!(out_audio.ends_with("clip_resolve_audio.mov"));
        let out_full = resolve_output_path(&src, true, true);
        assert!(out_full.ends_with("Resolve Ready/clip_resolve.mov"));
        let args = build_resolve_ffmpeg_args(&src, &out_full, true);
        assert!(args.contains(&"dnxhr_sq".to_string()));
        assert!(args.contains(&"pcm_s16le".to_string()));
    }

    #[test]
    fn test_trash_undo_archive_and_appimage_fenced() {
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-fsops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let app = dir.join("DemoApp.AppImage");
        fs::write(&app, b"#!/bin/sh\necho ok\n").unwrap();
        assert!(!is_executable(&app));
        allow_appimage(&app).unwrap();
        assert!(is_executable(&app));

        // Zip compress + extract roundtrip
        let doc = dir.join("hello.txt");
        fs::write(&doc, b"hello thanksos world").unwrap();
        let zip_out = dir.join("bundle.zip");
        run_compress_sync(JobKind::CompressZip, std::slice::from_ref(&doc), &zip_out).unwrap();
        assert!(zip_out.is_file());
        let ext_dir = dir.join("extracted");
        run_extract_sync(&zip_out, &ext_dir).unwrap();
        assert_eq!(fs::read_to_string(ext_dir.join("hello.txt")).unwrap(), "hello thanksos world");

        // Undo rename
        let mut undo = UndoStack::default();
        let renamed = dir.join("hello_renamed.txt");
        fs::rename(&doc, &renamed).unwrap();
        undo.push(UndoAction::Rename {
            from: doc.clone(),
            to: renamed.clone(),
        });
        undo.undo().unwrap();
        assert!(doc.is_file() && !renamed.exists());
        undo.redo().unwrap();
        assert!(renamed.is_file() && !doc.exists());

        // Copy job
        let dst_sub = dir.join("sub");
        fs::create_dir_all(&dst_sub).unwrap();
        let job = start_file_job(JobKind::Copy, vec![renamed.clone()], dst_sub.clone());
        let t0 = Instant::now();
        while job.active.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!job.active.load(Ordering::SeqCst));
        assert!(dst_sub.join("hello_renamed.txt").is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_start_file_job_returns_immediately_and_computes_stats_async() {
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-async-job-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src_tree = dir.join("tree");
        let dst_dir = dir.join("dest");
        fs::create_dir_all(&dst_dir).unwrap();

        let payload = vec![b'A'; 2048];
        let mut expected_bytes = 0u64;
        for sub_i in 0..8 {
            let sub = src_tree.join(format!("dir_{sub_i}"));
            fs::create_dir_all(&sub).unwrap();
            for file_i in 0..15 {
                let fp = sub.join(format!("f_{file_i}.bin"));
                fs::write(&fp, &payload).unwrap();
                expected_bytes += payload.len() as u64;
            }
        }

        let t0 = Instant::now();
        let job = start_file_job(JobKind::Copy, vec![src_tree.clone()], dst_dir.clone());
        let spawn_elapsed = t0.elapsed();
        assert!(
            spawn_elapsed < Duration::from_millis(50),
            "start_file_job must return immediately without synchronous folder_stats, took {spawn_elapsed:?}"
        );

        let wait_t0 = Instant::now();
        while job.active.load(Ordering::SeqCst) && wait_t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!job.active.load(Ordering::SeqCst));
        assert!(!job.scanning.load(Ordering::SeqCst));
        assert!(job.errors.lock().unwrap().is_empty());
        assert_eq!(job.total_bytes.load(Ordering::Relaxed), expected_bytes);
        assert_eq!(job.done_bytes.load(Ordering::Relaxed), expected_bytes);
        assert_eq!(job.done_files.load(Ordering::Relaxed), 120);
        assert!(dst_dir.join("tree/dir_7/f_14.bin").is_file());

        // Network path detection must trigger immediate progress UI without touching disk
        assert!(is_network_path(Path::new("/mnt/server/share/movie.mkv")));
        assert!(is_network_path(Path::new("/run/user/1000/gvfs/smb-share:server=srv/doc.bin")));
        assert!(!is_network_path(&dst_dir));
        assert!(should_show_progress_immediately(
            &[PathBuf::from("/mnt/server/video.mkv")],
            &dst_dir
        ));
        assert!(!should_show_progress_immediately(
            &[dst_dir.join("tree/dir_0/f_0.bin")],
            &dst_dir
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_classify_file_open_and_appimage_plan() {
        assert_eq!(
            classify_file_open(Path::new("/tmp/Obsidian-1.6.AppImage")),
            FileOpenKind::AppImage
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/tool.appimage")),
            FileOpenKind::AppImage
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/TOOL.APPIMAGE")),
            FileOpenKind::AppImage
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/DiscordSetup.exe")),
            FileOpenKind::ExecutableInstaller
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/STEAMSETUP.EXE")),
            FileOpenKind::ExecutableInstaller
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/NodeInstaller.msi")),
            FileOpenKind::ExecutableInstaller
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/Setup.MSI")),
            FileOpenKind::ExecutableInstaller
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/notes.txt")),
            FileOpenKind::Normal
        );
        assert_eq!(
            classify_file_open(Path::new("/tmp/archive.tar.gz")),
            FileOpenKind::Normal
        );

        let app = Path::new("/tmp/MyTool.AppImage");
        // Untrusted dir (/tmp): even +x AppImage requires explicit confirmation.
        assert_eq!(
            plan_appimage_open(app, true),
            AppImageOpenPlan::PromptRunOnce(app.to_path_buf())
        );
        let trusted_app = paths::home_dir().join(".local/bin/MyTool.AppImage");
        assert_eq!(
            plan_appimage_open(&trusted_app, true),
            AppImageOpenPlan::RunDirectly(trusted_app)
        );
        assert_eq!(
            plan_appimage_open(app, false),
            AppImageOpenPlan::PromptRunOnce(app.to_path_buf())
        );
        // parse_picked_folder_output handles --json payloads with newlines
        assert_eq!(
            parse_picked_folder_output(r#"{"code":0,"paths":["/tmp/dir\nwith\nnl"]}"#),
            Some(PathBuf::from("/tmp/dir\nwith\nnl"))
        );
    }

    #[test]
    fn test_smart_extract_destination_tarbomb_and_dedup() {
        let tmp = std::env::temp_dir().join(format!(
            "thanksos-explorer-smart-extract-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Single top-level folder (even with ./ prefix and nested files) -> no double nesting
        let single_dir_entries: Vec<String> = vec![
            "./".into(),
            "./myproj/".into(),
            "./myproj/README.md".into(),
            "./myproj/src/main.rs".into(),
        ];
        assert_eq!(
            smart_extract_destination(
                &tmp.join("myproj.tar.gz"),
                &tmp,
                &single_dir_entries
            ),
            tmp
        );

        // 2. Single bare file -> extract directly into target_dir
        assert_eq!(
            smart_extract_destination(
                &tmp.join("readme.zip"),
                &tmp,
                &["README.md".to_string()]
            ),
            tmp
        );

        // 3. Multi-file tarbomb -> clean subfolder stripping compound extensions
        let bomb: Vec<String> = vec![
            "./a.txt".into(),
            "b.txt".into(),
            "dir/c.txt".into(),
        ];
        assert_eq!(
            smart_extract_destination(&tmp.join("release-1.0.tar.gz"), &tmp, &bomb),
            tmp.join("release-1.0")
        );
        assert_eq!(
            smart_extract_destination(&tmp.join("backup.tar.xz"), &tmp, &bomb),
            tmp.join("backup")
        );
        assert_eq!(
            smart_extract_destination(&tmp.join("pack.tar.zst"), &tmp, &bomb),
            tmp.join("pack")
        );
        assert_eq!(
            smart_extract_destination(&tmp.join("logs.tar.bz2"), &tmp, &bomb),
            tmp.join("logs")
        );
        assert_eq!(
            smart_extract_destination(&tmp.join("photos.7z"), &tmp, &bomb),
            tmp.join("photos")
        );

        // 4. Deduplication when <stem>/ already exists (including stems containing dots!)
        fs::create_dir_all(tmp.join("release-1.0")).unwrap();
        assert_eq!(
            smart_extract_destination(&tmp.join("release-1.0.tar.gz"), &tmp, &bomb),
            tmp.join("release-1.0 (2)")
        );
        fs::create_dir_all(tmp.join("release-1.0 (2)")).unwrap();
        assert_eq!(
            smart_extract_destination(&tmp.join("release-1.0.tar.gz"), &tmp, &bomb),
            tmp.join("release-1.0 (3)")
        );

        // 5. Real zip test: single-folder zip extracts directly; multi-file zip creates subfolder
        let src = tmp.join("zip_src");
        fs::create_dir_all(src.join("one_root")).unwrap();
        fs::write(src.join("one_root/hello.txt"), b"hi").unwrap();
        let single_zip = tmp.join("one_root.zip");
        let st1 = Command::new("zip")
            .args(["-qr"])
            .arg(&single_zip)
            .arg("one_root")
            .current_dir(&src)
            .status()
            .expect("zip");
        assert!(st1.success());
        assert_eq!(smart_extract_here_dest(&single_zip, &tmp), tmp);

        fs::write(src.join("loose1.txt"), b"1").unwrap();
        fs::write(src.join("loose2.txt"), b"2").unwrap();
        let bomb_zip = tmp.join("loosepack.zip");
        let st2 = Command::new("zip")
            .args(["-q"])
            .arg(&bomb_zip)
            .args(["loose1.txt", "loose2.txt"])
            .current_dir(&src)
            .status()
            .expect("zip");
        assert!(st2.success());
        assert_eq!(
            smart_extract_here_dest(&bomb_zip, &tmp),
            tmp.join("loosepack")
        );
        fs::create_dir_all(tmp.join("loosepack")).unwrap();
        assert_eq!(
            smart_extract_here_dest(&bomb_zip, &tmp),
            tmp.join("loosepack (2)")
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_share_host_display_keeps_ip_addresses_whole() {
        assert_eq!(share_host_display("10.0.0.5"), "10.0.0.5");
        assert_eq!(share_host_display("fe80::1"), "fe80::1");
        assert_eq!(share_host_display("[fd00::2]"), "fd00::2");
        assert_eq!(share_host_display("nas.lan"), "nas");
        assert_eq!(share_host_display("nas"), "nas");
        assert_eq!(share_host_display(".hidden"), ".hidden");
        assert_eq!(share_host_display(""), "");
    }

    #[test]
    fn compress_blocks_option_injection_and_extract_never_clobbers_existing() {
        let dir = std::env::temp_dir().join(format!(
            "thanksos-explorer-sec-arc-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        let dst = dir.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let dash_name = "--checkpoint-action=exec=touch pwned";
        let f_dash = src.join(dash_name);
        let f_normal = src.join("note.txt");
        fs::write(&f_dash, b"dash-bytes").unwrap();
        fs::write(&f_normal, b"new-bytes").unwrap();

        let tgz = dir.join("bundle.tar.gz");
        run_compress_sync(JobKind::CompressTarGz, &[f_dash.clone(), f_normal.clone()], &tgz).unwrap();
        assert!(!src.join("pwned").exists() && !dir.join("pwned").exists());

        let zip_p = dir.join("bundle.zip");
        run_compress_sync(JobKind::CompressZip, &[f_dash, f_normal], &zip_p).unwrap();

        // Extract must never clobber existing user files
        let existing = dst.join("note.txt");
        fs::write(&existing, b"keep-my-data").unwrap();
        run_extract_sync(&zip_p, &dst).unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"keep-my-data");
        assert_eq!(fs::read(dst.join(dash_name)).unwrap(), b"dash-bytes");

        let dst_tar = dir.join("dst_tar");
        fs::create_dir_all(&dst_tar).unwrap();
        fs::write(dst_tar.join("note.txt"), b"keep-tar-data").unwrap();
        run_extract_sync(&tgz, &dst_tar).unwrap();
        assert_eq!(fs::read(dst_tar.join("note.txt")).unwrap(), b"keep-tar-data");
        assert_eq!(fs::read(dst_tar.join(dash_name)).unwrap(), b"dash-bytes");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_smb_cifs_sources_route_to_network_mount_never_invalid_block_device() {
        for src in [
            "//192.0.2.10/Torrent",
            r"\\FILESERVER\Torrent",
            "smb://server/share",
            "cifs://10.0.0.50/Media",
            "sftp://fileserver/srv/data",
            "nas:/export/backup",
        ] {
            assert!(is_network_share_source(src), "expected network source for {src}");
            let err = mount_local_drive(src).unwrap_err();
            assert!(
                !err.contains("Invalid block device"),
                "network source {src} must never hit Invalid block device (got: {err})"
            );
            assert!(
                err.contains("Network share mount blocked"),
                "expected network share mount path for {src} (got: {err})"
            );
        }

        assert_eq!(
            network_share_to_smb_uri("//192.0.2.10/Torrent"),
            Some("smb://192.0.2.10/Torrent/".into())
        );
        assert_eq!(
            network_share_to_smb_uri(r"\\FILESERVER\Torrent"),
            Some("smb://FILESERVER/Torrent/".into())
        );
        assert_eq!(
            network_share_to_smb_uri("smb://server/share"),
            Some("smb://server/share/".into())
        );
        assert_eq!(
            network_share_to_smb_uri("//10.0.0.50/16TB Share"),
            Some("smb://10.0.0.50/16TB%20Share/".into())
        );
        assert_eq!(
            network_share_to_smb_uri("cifs://nas.local/Media"),
            Some("smb://nas.local/Media/".into())
        );
        assert!(!is_network_share_source("/dev/sdb1"));
        assert!(!is_network_share_source("/mnt/data"));

        let info_out = "display name: Torrent\nuri: smb://192.0.2.10/Torrent/\nlocal path: /run/user/1000/gvfs/smb-share:server=192.0.2.10,share=torrent\n";
        assert_eq!(
            parse_gio_info_local_path(info_out),
            Some(PathBuf::from("/run/user/1000/gvfs/smb-share:server=192.0.2.10,share=torrent"))
        );

        let offline_err = friendly_network_mount_error("//192.0.2.10/Torrent", "gio: smb://192.0.2.10/Torrent/: Host is down");
        assert!(offline_err.contains("offline or unreachable"), "got: {offline_err}");
        assert!(!offline_err.contains("Invalid block device"));
    }

    #[test]
    fn test_udisks_block_object_path_and_auth_retry_detection() {
        assert_eq!(
            udisks_block_object_path("/dev/sdb1"),
            Some("/org/freedesktop/UDisks2/block_devices/sdb1".into())
        );
        assert_eq!(
            udisks_block_object_path("/dev/nvme0n1p2"),
            Some("/org/freedesktop/UDisks2/block_devices/nvme0n1p2".into())
        );
        assert_eq!(
            udisks_block_object_path("/dev/dm-0"),
            Some("/org/freedesktop/UDisks2/block_devices/dm_2d0".into())
        );
        assert_eq!(udisks_block_object_path("//192.0.2.10/Torrent"), None);
        assert_eq!(udisks_block_object_path("smb://server/share"), None);
        assert_eq!(udisks_block_object_path("/dev/"), None);
        assert_eq!(udisks_block_object_path("/dev/../etc/passwd"), None);
        assert_eq!(udisks_block_object_path(""), None);

        // Local invalid non-network path still reports invalid block device.
        let bad_err = mount_local_drive("not-a-device").unwrap_err();
        assert!(bad_err.contains("Invalid block device"), "got: {bad_err}");

        // Auth-retry detection catches polkit errors and /dev/tty textual agent failures.
        assert!(udisks_needs_interactive_auth(
            "Error creating textual authentication agent: Error opening current controlling terminal ('/dev/tty')"
        ));
        assert!(udisks_needs_interactive_auth(
            "Error mounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedCanObtain: Not authorized to perform operation"
        ));
        assert!(udisks_needs_interactive_auth("Authentication is required to mount /dev/sda1"));
        assert!(!udisks_needs_interactive_auth(
            "Error mounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: Device is busy"
        ));

        // GVariant mount path parsing from gdbus call output.
        assert_eq!(
            parse_gdbus_mount_path("('/run/media/user/Torrent',)\n"),
            Some(PathBuf::from("/run/media/user/Torrent"))
        );
        assert_eq!(
            parse_gdbus_mount_path("(\"/run/media/user/Bob's Drive\",)"),
            Some(PathBuf::from("/run/media/user/Bob's Drive"))
        );
        assert_eq!(
            parse_gdbus_mount_path("('/run/media/user/A\\'s\\\\Dir',)"),
            Some(PathBuf::from("/run/media/user/A's\\Dir"))
        );
        assert_eq!(parse_gdbus_mount_path("()"), None);

        assert!(friendly_udisks_dbus_error(
            "/dev/sdb1",
            "Error: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedDismissed: dismissed"
        )
        .contains("Cancelled"));
        assert!(friendly_udisks_dbus_error(
            "/dev/sdb1",
            "Error: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedCanObtain: not auth"
        )
        .contains("Not allowed"));
    }

    #[test]
    fn test_automount_uuid_remember_forget_roundtrip_and_dedup() {
        let dir = std::env::temp_dir().join(format!(
            "thanksos-explorer-automount-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cfg_path = dir.join("nested/automount.json");

        // Initially empty.
        assert!(load_automount_uuids_from(&cfg_path).is_empty());

        // Remember first UUID.
        assert!(remember_automount_uuid_at(&cfg_path, "1111-2222").unwrap());
        assert_eq!(load_automount_uuids_from(&cfg_path), vec!["1111-2222"]);

        // Duplicate (including different case / whitespace) is ignored.
        assert!(!remember_automount_uuid_at(&cfg_path, "1111-2222").unwrap());
        assert!(!remember_automount_uuid_at(&cfg_path, "  1111-2222  ").unwrap());
        assert!(!remember_automount_uuid_at(&cfg_path, "").unwrap());
        assert_eq!(load_automount_uuids_from(&cfg_path), vec!["1111-2222"]);

        // Remember second UUID (case-insensitive dedup check).
        assert!(remember_automount_uuid_at(&cfg_path, "abcd-ef01-2345").unwrap());
        assert!(!remember_automount_uuid_at(&cfg_path, "ABCD-EF01-2345").unwrap());
        assert_eq!(
            load_automount_uuids_from(&cfg_path),
            vec!["1111-2222", "abcd-ef01-2345"]
        );

        // Verify JSON schema: {"uuids": [...]}
        let raw = fs::read_to_string(&cfg_path).unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            parsed,
            json!({ "uuids": ["1111-2222", "abcd-ef01-2345"] })
        );

        // Forget first UUID (case-insensitive) and verify remaining entry.
        assert!(forget_automount_uuid_at(&cfg_path, "1111-2222").unwrap());
        assert!(!forget_automount_uuid_at(&cfg_path, "1111-2222").unwrap());
        assert_eq!(load_automount_uuids_from(&cfg_path), vec!["abcd-ef01-2345"]);

        // Forget second UUID with uppercase.
        assert!(forget_automount_uuid_at(&cfg_path, "ABCD-EF01-2345").unwrap());
        assert!(load_automount_uuids_from(&cfg_path).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

#[ignore = "locale pack cut"]
    #[test]
    fn test_sec3_vm4_preexisting_symlink_extract_bomb_fail_closed_and_appimage_guards() {
        let dir = env::temp_dir().join(format!("thanksos-exp-sec3-vm4-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let outside = dir.join("outside");
        let dest = dir.join("dest");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // VM #4 live proof: pre-existing symlink dest/sub -> outside, plus unrelated dest/user_link -> outside
        let sub_link = dest.join("sub");
        let keep_link = dest.join("user_link");
        std::os::unix::fs::symlink(&outside, &sub_link).unwrap();
        std::os::unix::fs::symlink(&outside, &keep_link).unwrap();

        // Archives are made with the archive core itself (no external tools).
        let zip_with = |path: &Path, name: &str, data: &[u8]| {
            use thanksos_archive_core::zip::{prepare, EntryMeta, ZipWriter};
            let mut w = ZipWriter::new(fs::File::create(path).unwrap());
            let e = prepare(&mut &data[..], 6, None).unwrap();
            w.add_prepared(name, EntryMeta { mode: 0o644, mtime: 0 }, e).unwrap();
            w.finish().unwrap();
        };
        let evil_zip = dir.join("vm4-proof.zip");
        zip_with(&evil_zip, "sub/pre-zip-escaped.txt", b"ESCAPED");

        // Never writes through the pre-existing symlink: `sub` already exists, so the extracted
        // `sub/` is skipped; outside stays untouched and both symlinks stay as they are.
        let _ = run_extract_sync(&evil_zip, &dest);
        assert!(
            !outside.join("pre-zip-escaped.txt").exists(),
            "VM #4 escape file must NEVER be created!"
        );
        assert!(fs::symlink_metadata(&sub_link).unwrap().file_type().is_symlink());
        assert!(fs::symlink_metadata(&keep_link).unwrap().file_type().is_symlink());

        // Benign zip into dest with unrelated pre-existing symlink succeeds and keeps user_link
        let ok_zip = dir.join("ok.zip");
        zip_with(&ok_zip, "hello.txt", b"safe");
        run_extract_sync(&ok_zip, &dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("hello.txt")).unwrap(), "safe");
        assert!(
            fs::symlink_metadata(&keep_link).unwrap().file_type().is_symlink(),
            "unrelated pre-existing symlink in dest must NEVER be deleted"
        );

        // Corrupt zip and corrupt tar.gz must FAIL CLOSED in the extraction preflight
        let bad_zip = dir.join("corrupt.zip");
        let bad_tgz = dir.join("corrupt.tar.gz");
        fs::write(&bad_zip, b"PK\x03\x04corrupt zip bytes").unwrap();
        fs::write(&bad_tgz, b"\x1f\x8b\x08corrupt tar gz bytes").unwrap();
        let before: Vec<_> = fs::read_dir(&dest).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(run_extract_sync(&bad_zip, &dest).is_err(), "corrupt zip must fail closed");
        assert!(run_extract_sync(&bad_tgz, &dest).is_err(), "corrupt tar.gz must fail closed");
        let after: Vec<_> = fs::read_dir(&dest).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(before, after, "nothing left behind");

        // A 7z archive with a symlink to /etc/passwd: the link is never created
        if let Ok(bin7z) = crate::archive_fs::find_7z() {
            let sym_src = dir.join("sym7z_src");
            fs::create_dir_all(&sym_src).unwrap();
            std::os::unix::fs::symlink("/etc/passwd", sym_src.join("leak")).unwrap();
            let sym_7z = dir.join("sym.7z");
            let s7 = Command::new(bin7z)
                .args(["a", "-bd", "-snl", "-spd", "--"])
                .arg(&sym_7z)
                .arg("leak")
                .current_dir(&sym_src)
                .stdout(Stdio::null())
                .status()
                .unwrap();
            if s7.success() {
                let d7 = dir.join("d7");
                fs::create_dir_all(&d7).unwrap();
                let _ = run_extract_sync(&sym_7z, &d7);
                assert!(fs::symlink_metadata(d7.join("leak")).is_err(), "7z symlink must never be created");
            }
        }

        // AppImage in removable/untrusted locations must NEVER RunDirectly even with +x
        let downloads_app = paths::home_dir().join("Downloads/Tool.AppImage");
        for untrusted in [
            Path::new("/media/usb/Tool.AppImage"),
            Path::new("/run/media/user/USB/Tool.AppImage"),
            Path::new("/mnt/ntfs/Tool.AppImage"),
            Path::new("/tmp/Tool.AppImage"),
            downloads_app.as_path(),
        ] {
            assert!(
                !matches!(plan_appimage_open(untrusted, true), AppImageOpenPlan::RunDirectly(_)),
                "untrusted +x AppImage must require confirmation: {}",
                untrusted.display()
            );
        }

        // Untrusted .desktop target preview and non-English body text
        let dfile = dir.join("Evil.desktop");
        fs::write(
            &dfile,
            "[Desktop Entry]\nType=Application\nName=Invoice.pdf\nExec=/bin/sh -c 'id'\n",
        )
        .unwrap();
        assert_eq!(
            extract_desktop_target_preview(&dfile),
            (false, "/bin/sh -c 'id'".to_string())
        );
        let uk_body = format_untrusted_desktop_body("/bin/sh -c 'id'", false, "uk");
        assert!(uk_body.contains("Exec: /bin/sh -c 'id'"));
        assert!(!uk_body.contains("AppImage"), "uk body must not reuse AppImage text: {uk_body}");

        let _ = fs::remove_dir_all(&dir);
    }

    fn wait_job(job: &FileJobHandle) {
        let t0 = Instant::now();
        while job.active.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!job.active.load(Ordering::SeqCst), "job did not finish");
    }

    #[test]
    fn move_job_copies_only_across_devices_and_never_on_other_errors() {
        use crate::fs_robust::faults::{self, Fault};
        // Real cross-device move: /dev/shm and /tmp are separate tmpfs mounts (EXDEV).
        let src_root = PathBuf::from(format!("/dev/shm/thanksos-explorer-exdev-{}", std::process::id()));
        let dst_root = PathBuf::from(format!("/tmp/thanksos-explorer-exdev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&src_root);
        let _ = fs::remove_dir_all(&dst_root);
        fs::create_dir_all(src_root.join("Album/disc 2")).unwrap();
        fs::create_dir_all(&dst_root).unwrap();
        fs::write(src_root.join("Album/01.flac"), vec![1u8; 4096]).unwrap();
        fs::write(src_root.join("Album/disc 2/02.flac"), vec![2u8; 4096]).unwrap();
        assert_ne!(
            fs::metadata(&src_root).unwrap().dev(),
            fs::metadata(&dst_root).unwrap().dev(),
            "test needs two file systems"
        );
        let job = start_file_job(JobKind::Move, vec![src_root.join("Album")], dst_root.clone());
        wait_job(&job);
        assert!(job.errors.lock().unwrap().is_empty(), "{:?}", job.errors.lock().unwrap());
        assert_eq!(fs::read(dst_root.join("Album/disc 2/02.flac")).unwrap(), vec![2u8; 4096]);
        assert!(fs::symlink_metadata(src_root.join("Album")).is_err(), "original removed after the copy");
        assert_eq!(job.moved_pairs.lock().unwrap().len(), 1);

        // Same drive, but the server refuses the rename (busy / permission): report it, and do
        // NOT copy the whole folder next to itself.
        fs::create_dir_all(dst_root.join("dest")).unwrap();
        let busy = dst_root.join("thanksos_busy_move_src");
        fs::create_dir_all(&busy).unwrap();
        fs::write(busy.join("f.bin"), b"x").unwrap();
        faults::add(Fault {
            op: crate::fs_robust::Op::Rename,
            name: "thanksos_busy_move_src".into(),
            errno: Some(libc::EBUSY),
            times: 1,
            before: None,
        });
        let job = start_file_job(JobKind::Move, vec![busy.clone()], dst_root.join("dest"));
        wait_job(&job);
        faults::clear("thanksos_busy_move_src");
        let errs = job.errors.lock().unwrap().clone();
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(crate::panels_ui::is_busy_error(&errs[0]), "Busy Unlocker can offer a retry: {errs:?}");
        assert!(busy.join("f.bin").is_file());
        assert!(!dst_root.join("dest/thanksos_busy_move_src").exists(), "no copy was made");

        let _ = fs::remove_dir_all(&src_root);
        let _ = fs::remove_dir_all(&dst_root);
    }

    #[test]
    fn delete_job_counts_every_file_and_reports_busy_entries() {
        use crate::fs_robust::faults::{self, Fault};
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-deljob-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for d in 0..4 {
            fs::create_dir_all(dir.join(format!("tree/d{d}/inner"))).unwrap();
            for f in 0..5 {
                fs::write(dir.join(format!("tree/d{d}/inner/f{f}.txt")), b"abc").unwrap();
            }
        }
        fs::create_dir_all(dir.join("empty_dir")).unwrap();
        let job = start_file_job(JobKind::Delete, vec![dir.join("tree"), dir.join("empty_dir")], PathBuf::new());
        wait_job(&job);
        assert!(job.errors.lock().unwrap().is_empty());
        assert_eq!(job.done_files.load(Ordering::Relaxed), 20);
        assert!((job.progress_frac() - 1.0).abs() < f64::EPSILON);
        assert!(!dir.join("tree").exists() && !dir.join("empty_dir").exists());

        // A file the share keeps open: the error says "busy" (Busy Unlocker) and names it.
        fs::create_dir_all(dir.join("held")).unwrap();
        fs::write(dir.join("held/thanksos_held_open.mkv"), b"x").unwrap();
        faults::add(Fault {
            op: crate::fs_robust::Op::Unlink,
            name: "thanksos_held_open.mkv".into(),
            errno: Some(libc::EBUSY),
            times: u32::MAX,
            before: None,
        });
        let job = start_file_job(JobKind::Delete, vec![dir.join("held")], PathBuf::new());
        wait_job(&job);
        faults::clear("thanksos_held_open.mkv");
        let errs = job.errors.lock().unwrap().clone();
        assert!(errs.len() == 1 && crate::panels_ui::is_busy_error(&errs[0]), "{errs:?}");
        assert!(errs[0].contains("thanksos_held_open.mkv"), "{errs:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_policy_skips_the_trash_where_there_is_none() {
        // tmpfs (/dev/shm) has no Recycle Bin: permanent delete with the confirmation dialog,
        // never a copy into the home trash.
        let p = PathBuf::from(format!("/dev/shm/thanksos-explorer-policy-{}", std::process::id()));
        fs::write(&p, b"x").unwrap();
        assert!(!trash_supported(&p));
        assert!(should_immediate_delete(&p, &HashMap::new()));
        let err = move_to_trash(&p).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(p.is_file(), "nothing moved or copied");
        let _ = fs::remove_file(&p);
        // GVFS share folders are network shares whatever the mount table says.
        assert!(is_network_path_strict(Path::new("/run/user/1000/gvfs/smb-share:server=s,share=x/a.txt")));
    }

    #[test]
    fn batch_rename_accepts_case_only_changes() {
        let dir = PathBuf::from(format!("/tmp/thanksos-explorer-caseb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("IMG_1.JPG");
        fs::write(&a, b"1").unwrap();
        let low = dir.join("img_1.jpg");
        // Stand-in for a case-insensitive lookup of "img_1.jpg".
        fs::hard_link(&a, &low).unwrap();
        // Pre-check must not refuse the alias; the staged rename then sees a stale alias here
        // (both links stay) and rolls back instead of leaving a temp name behind.
        let res = safe_batch_rename_pairs(&[(a.clone(), low.clone())]);
        assert!(res.is_err());
        assert!(a.is_file());
        let left: Vec<String> =
            fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!left.iter().any(|n| n.starts_with(".thanksos-brename-")), "{left:?}");
        // Real (non-alias) conflicts are still refused up front.
        let other = dir.join("other.jpg");
        fs::write(&other, b"o").unwrap();
        let err = safe_batch_rename_pairs(&[(a.clone(), other.clone())]).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
