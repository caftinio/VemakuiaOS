// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_encode_bgra_png_roundtrip() {
    let mut bgra = vec![0u8; 4 * 4 * 4];
    for px in bgra.as_chunks_mut::<4>().0 {
        px[0] = 0x10; // B
        px[1] = 0x20; // G
        px[2] = 0x30; // R
        px[3] = 0xff;
    }
    let png_data = capture::encode_bgra_png(&bgra, 4, 0, 0, 4, 4, 80).unwrap();
    assert_eq!(&png_data[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn test_format_color_1to1_python() {
    assert_eq!(draw::format_color(255, 0, 0, 0), "#FF0000");
    assert_eq!(draw::format_color(255, 0, 0, 1), "rgb(255, 0, 0)");
    assert_eq!(draw::format_color(255, 0, 0, 2), "hsl(0, 100%, 50%)");
    assert_eq!(draw::format_color(128, 128, 128, 2), "hsl(0, 0%, 50%)");
    assert_eq!(draw::format_color(0, 128, 128, 0), "#008080");
    assert_eq!(draw::format_color(0, 128, 128, 2), "hsl(180, 100%, 25%)");
}

#[test]
fn test_daily_incrementing_filename() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-snip-name-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p1 = capture::write_new_snip_file(&dir, "Snip", b"png1").unwrap();
    let p2 = capture::write_new_snip_file(&dir, "Snip", b"png2").unwrap();
    assert!(p1.file_name().unwrap().to_str().unwrap().ends_with("_1.png"));
    assert!(p2.file_name().unwrap().to_str().unwrap().ends_with("_2.png"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_clean_launch_env_strips_agent_vars() {
    env::set_var("CLAUDECODE_TEST_VAR", "1");
    env::set_var("ANTIGRAVITY_TEST_VAR", "1");
    env::set_var("AGY_TEST_VAR", "1");
    let clean = capture::clean_launch_env();
    assert!(!clean.iter().any(|(k, _)| k.starts_with("CLAUDE")));
    assert!(!clean.iter().any(|(k, _)| k.starts_with("ANTIGRAVITY_")));
    assert!(!clean.iter().any(|(k, _)| k.starts_with("AGY_")));
    env::remove_var("CLAUDECODE_TEST_VAR");
    env::remove_var("ANTIGRAVITY_TEST_VAR");
    env::remove_var("AGY_TEST_VAR");
}

#[test]
fn test_poll_timeout_sleeps_forever_when_idle_and_wakes_at_deadlines() {
    let now = Instant::now();
    assert_eq!(poll_timeout_ms(now, None, &[None, None]), -1, "idle = no wakeups");
    assert_eq!(poll_timeout_ms(now, Some(6), &[None]), 6);
    let d = now + Duration::from_millis(1800);
    assert_eq!(poll_timeout_ms(now, None, &[Some(d)]), 1800, "toast: one wakeup");
    assert_eq!(poll_timeout_ms(now, Some(25), &[Some(d)]), 25, "tick wins when sooner");
    let soon = now + Duration::from_micros(300);
    assert_eq!(poll_timeout_ms(now, None, &[Some(d), Some(soon)]), 1, "rounded up, never 0 early");
    let past = now - Duration::from_millis(5);
    assert_eq!(poll_timeout_ms(now, None, &[Some(past)]), 0);
}

#[test]
fn test_ocr_large_output_does_not_deadlock_on_full_pipe() {
    // A fake `tesseract` that prints 200 KB (> 64 KiB pipe buffer) and exits. Before the
    // reader thread, it blocked on write forever and the OCR always ended "timed out".
    use std::os::unix::fs::PermissionsExt;
    let dir = env::temp_dir().join(format!("thanksos-snip-ocr-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("tesseract");
    fs::write(
        &fake,
        "#!/bin/sh\ncat >/dev/null\nhead -c 200000 /dev/zero | tr '\\0' 'a'\necho\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let old_path = env::var_os("PATH").unwrap_or_default();
    let mut parts = vec![dir.clone()];
    parts.extend(env::split_paths(&old_path));
    env::set_var("PATH", env::join_paths(parts).unwrap());
    env::set_var("SNIP_OCR_TIMEOUT_MS", "5000");
    let img = [0xffu8; 4 * 8 * 8];
    let t0 = Instant::now();
    let out = capture::run_ocr(&img, 8, 8, "eng");
    env::set_var("PATH", &old_path);
    env::remove_var("SNIP_OCR_TIMEOUT_MS");
    let _ = fs::remove_dir_all(&dir);
    match out {
        capture::OcrOutcome::Text(t) => assert_eq!(t.len(), 200_000),
        other => panic!("expected the full text, got {other:?}"),
    }
    assert!(t0.elapsed() < Duration::from_secs(4), "must not wait for the timeout");
}

#[test]
fn test_file_prefix_cannot_escape_save_dir() {
    assert_eq!(capture::sanitize_file_prefix("Snip"), "Snip");
    assert_eq!(capture::sanitize_file_prefix("../../etc/x"), "_._.._etc_x");
    assert_eq!(capture::sanitize_file_prefix(".hidden"), "_hidden");
    assert_eq!(capture::sanitize_file_prefix("a\0b\nc"), "a_b_c");
    assert_eq!(capture::sanitize_file_prefix(""), "Snip");
    assert_eq!(capture::sanitize_file_prefix("Знімок"), "Знімок");
    let dir = env::temp_dir().join(format!("thanksos-snip-prefix-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let p = capture::write_new_snip_file(&dir, "../escape", b"x").unwrap();
    assert_eq!(p.parent(), Some(dir.as_path()), "file stays inside save_dir");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_config_falls_back_to_defaults() {
    let keys = key_table();
    let dir = env::temp_dir().join(format!("thanksos-snip-cfg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cases: [&[u8]; 7] = [
        b"",
        b"{",
        b"null",
        b"[1,2]",
        b"{\"marker_width\": \"huge\", \"png_quality\": -5, \"save_dir\": 7}",
        b"\xff\xfe\x00 not utf-8",
        b"{\"default_delay\": 99999999999999999999}",
    ];
    for (i, raw) in cases.iter().enumerate() {
        let f = dir.join(format!("settings{i}.json"));
        fs::write(&f, raw).unwrap();
        let eff = keys.effective(&config::read(&f));
        let mw = setting_i64(&eff, "marker_width", 4);
        assert!((1..=20).contains(&mw), "marker_width {mw} from case {i}");
        let q = setting_i64(&eff, "png_quality", 80);
        assert!((0..=100).contains(&q), "png_quality {q} from case {i}");
        let d = setting_i64(&eff, "default_delay", 0);
        assert!((0..=30).contains(&d), "default_delay {d} from case {i}");
        assert!(!effective_save_dir(&eff).as_os_str().is_empty());
    }
    // Missing file and missing folder behave like an empty config.
    let eff = keys.effective(&config::read(&dir.join("nope/settings.json")));
    assert_eq!(setting_str(&eff, "file_prefix", "?"), "Snip");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_keymap_helper_and_inclusive_rect() {
    let mut km = [0u8; 32];
    km[1] = 1 << 1; // keycode 9 (Escape)
    assert!(key_down_in_keymap(&km, Some(9)));
    assert!(!key_down_in_keymap(&km, Some(10)));
    assert!(!key_down_in_keymap(&km, None));

    let r = inclusive_rect((600, 480), (1640, 1220), 3840, 2160);
    assert_eq!(r, PxRect::new(600, 480, 1041, 741));
}

#[test]
fn test_parse_full_args() {
    let a = vec![
        "--full".into(),
        "--at=100,200".into(),
        "--output".into(),
        "/tmp/out.png".into(),
    ];
    let (at, mon, out) = parse_full_args(&a).unwrap();
    assert_eq!(at.as_deref(), Some("100,200"));
    assert_eq!(mon, None);
    assert_eq!(out, PathBuf::from("/tmp/out.png"));

    // Conflicting --at and --monitor -> Err
    let bad = vec![
        "--full".into(),
        "--at".into(),
        "1,2".into(),
        "--monitor".into(),
        "HDMI-0".into(),
        "--output".into(),
        "/tmp/x.png".into(),
    ];
    assert!(parse_full_args(&bad).is_err());
}

#[test]
fn test_key_table_defaults_match_python() {
    let kt = key_table();
    let eff = kt.effective(&Map::new());
    assert_eq!(eff["save_dir"], json!("~/Desktop/Screenshots"));
    assert_eq!(eff["file_prefix"], json!("Snip"));
    assert_eq!(eff["default_delay"], json!(0));
    assert_eq!(eff["long_delay"], json!(9));
    assert_eq!(eff["ocr_langs"], json!("auto"));
    assert_eq!(eff["marker_width"], json!(4));
    assert_eq!(eff["marker_color"], json!("red"));
    assert_eq!(eff["png_quality"], json!(80));
    assert_eq!(eff["post_capture_bar"], json!(false));
}

#[test]
fn test_restart_and_start_daemon_cli_parsing() {
    assert_eq!(parse_cli_action(&["--restart".into()]), CliAction::Restart);
    assert_eq!(
        parse_cli_action(&["--start-daemon".into()]),
        CliAction::StartDaemon
    );
    assert_eq!(parse_cli_action(&["--daemon".into()]), CliAction::Daemon);
    assert_eq!(parse_cli_action(&["--quit".into()]), CliAction::Quit);
    assert_eq!(parse_cli_action(&["--status".into()]), CliAction::Hook);
    assert_eq!(
        parse_cli_action(&["--restart".into(), "--help".into()]),
        CliAction::Help
    );
    assert_eq!(
        parse_cli_action(&["--full".into(), "--output".into(), "/tmp/a.png".into()]),
        CliAction::Full
    );
    assert_eq!(parse_cli_action(&["--quick-save".into()]), CliAction::QuickSave);
    assert_eq!(
        parse_cli_action(&["--quick-save".into(), "--standalone".into()]),
        CliAction::QuickSave
    );
    assert_eq!(
        parse_cli_action(&["--quick-save".into(), "--help".into()]),
        CliAction::Help
    );
    assert_eq!(parse_cli_action(&["--bar".into()]), CliAction::Interactive);

    // Multi-call vs standalone daemon command construction
    assert_eq!(
        daemon_command_argv_for(Path::new("/usr/lib/thanksos-os/thanksos-shell-bin")),
        vec!["/usr/lib/thanksos-os/thanksos-shell-bin", "thanksos-snip", "--daemon"]
    );
    assert_eq!(
        daemon_command_argv_for(Path::new("/usr/local/bin/thanksos-snip-rs")),
        vec!["/usr/local/bin/thanksos-snip-rs", "--daemon"]
    );

    // Busy status detection matches Python restart_daemon guard
    assert_eq!(
        busy_status_fields(r#"{"overlay_open":true,"editor_open":false,"countdown":true}"#),
        vec!["overlay_open", "countdown"]
    );
    assert!(busy_status_fields(r#"{"overlay_open":false}"#).is_empty());
    assert!(busy_status_fields("not json").is_empty());
}

#[test]
fn test_i18n_uk_snip_labels() {
    let prev = i18n::active_locale();
    let _ = i18n::set_active_locale("uk");
    let snip = i18n::tr("Snip");
    let undo = i18n::tr("Undo");
    let save = i18n::tr("Save");
    let pin = i18n::tr("Pin on screen");
    let bar = i18n::tr(" [Bar: ON]");
    let _ = i18n::set_active_locale(&prev);
    assert_eq!(snip, "Фрагмент");
    assert_eq!(undo, "Скасувати");
    assert_eq!(save, "Зберегти");
    assert_eq!(pin, "Закріпити на екрані");
    assert_eq!(bar, " [Панель: УВІМК.]");
}

#[test]
fn test_laser34_snip_security_guards() {
    use std::os::unix::fs::PermissionsExt;

    // 1. Relative -o paths are absolutized against cwd
    let a = vec!["--full".into(), "-o".into(), "rel_shot.png".into()];
    let (_, _, out) = parse_full_args(&a).unwrap();
    assert!(out.is_absolute(), "relative -o must be absolutized: {out:?}");
    assert!(out.ends_with("rel_shot.png"));

    let a_eq = vec!["--full".into(), "-o=eq_shot.png".into()];
    let (_, _, out_eq) = parse_full_args(&a_eq).unwrap();
    assert!(out_eq.is_absolute());
    assert!(out_eq.ends_with("eq_shot.png"));

    // Empty or control chars in -o rejected
    assert!(absolutize_output_path("").is_err());
    assert!(absolutize_output_path("/tmp/bad\n.png").is_err());

    // 2. Editor resize dims capped safely (prevents huge ConfigureNotify SHM OOM)
    assert_eq!(editor::clamp_editor_dims(0, 100, 3840, 2160), None);
    assert_eq!(editor::clamp_editor_dims(65535, 65535, 3840, 2160), Some((3840, 2160)));
    assert_eq!(editor::clamp_editor_dims(1200, 800, 3840, 2160), Some((1200, 800)));

    // 3. Safe 0600 file creation, no clobber, and u32::MAX filename counter doesn't hang
    let dir = env::temp_dir().join(format!("thanksos-snip-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let atomic_p = dir.join("atomic.png");
    capture::write_atomic_bytes(&atomic_p, b"pngdata").unwrap();
    let mode_a = fs::metadata(&atomic_p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode_a, 0o600);

    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    let day = format!("{:04}{:02}{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    let max_sentinel = dir.join(format!("Snip_{day}_000000_{}.png", u32::MAX));
    fs::write(&max_sentinel, b"max").unwrap();
    let saved = capture::write_new_snip_file(&dir, "Snip", b"png2").unwrap();
    let mode_s = fs::metadata(&saved).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode_s, 0o600);
    assert_ne!(saved, max_sentinel);

    // 4. Lockwatch poll + 120s overlay timeout helpers
    let base = Instant::now();
    assert!(lock_poll_due(None, base, LOCK_POLL_INTERVAL));
    assert!(!lock_poll_due(Some(base), base + Duration::from_millis(199), LOCK_POLL_INTERVAL));
    assert!(lock_poll_due(Some(base), base + Duration::from_millis(200), LOCK_POLL_INTERVAL));
    assert!(!overlay_timed_out(Some(base), base + Duration::from_secs(119), OVERLAY_TIMEOUT));
    assert!(overlay_timed_out(Some(base), base + Duration::from_secs(120), OVERLAY_TIMEOUT));

    // 5. Invalid OCR lang flag rejected
    assert_eq!(capture::resolve_ocr_langs("-badflag"), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_finish_overlay_release_rejects_tiny_1x1_captures() {
    let mut fmt = 0u8;
    // 1x1 degenerate drag back to start must ResetClick, never emit a 1x1 PNG
    assert_eq!(
        finish_overlay_release(
            DragButton::Left,
            OverlayMode::Region,
            true,
            (500, 500),
            (500, 500),
            None,
            3840,
            2160,
            8,
            &None,
            &mut fmt,
        ),
        ReleaseAction::ResetClick
    );
    // 1-pixel-tall horizontal sliver must also ResetClick
    assert_eq!(
        finish_overlay_release(
            DragButton::Left,
            OverlayMode::Region,
            true,
            (500, 500),
            (700, 500),
            None,
            3840,
            2160,
            8,
            &None,
            &mut fmt,
        ),
        ReleaseAction::ResetClick
    );
    // Tiny 1x1 window hover must not capture
    assert_eq!(
        finish_overlay_release(
            DragButton::Left,
            OverlayMode::Window,
            false,
            (10, 10),
            (10, 10),
            Some(PxRect::new(10, 10, 1, 1)),
            3840,
            2160,
            8,
            &None,
            &mut fmt,
        ),
        ReleaseAction::ResetClick
    );
    // Valid 200x100 region succeeds cleanly
    assert_eq!(
        finish_overlay_release(
            DragButton::Left,
            OverlayMode::Region,
            true,
            (100, 100),
            (299, 199),
            None,
            3840,
            2160,
            8,
            &None,
            &mut fmt,
        ),
        ReleaseAction::Capture {
            rect: Some(PxRect::new(100, 100, 200, 100)),
            edit: false,
            ocr: false,
        }
    );
}

#[test]
fn test_quick_save_cli_and_screenshot_filename_generation() {
    assert_eq!(parse_cli_action(&["--quick-save".into()]), CliAction::QuickSave);
    assert_eq!(parse_quick_save_args(&["--quick-save".into()]), Ok(false));
    assert_eq!(
        parse_quick_save_args(&["--quick-save".into(), "--standalone".into()]),
        Ok(true)
    );
    assert!(parse_quick_save_args(&["--quick-save".into(), "--bogus".into()]).is_err());

    let dir = env::temp_dir()
        .join(format!("thanksos-snip-quicksave-{}", std::process::id()))
        .join("nested");
    let _ = fs::remove_dir_all(dir.parent().unwrap());

    let p1 = capture::write_new_snip_file(&dir, capture::QUICK_SAVE_PREFIX, b"png1").unwrap();
    let p2 = capture::write_new_snip_file(&dir, capture::QUICK_SAVE_PREFIX, b"png2").unwrap();
    let n1 = p1.file_name().unwrap().to_str().unwrap();
    let n2 = p2.file_name().unwrap().to_str().unwrap();
    assert!(n1.starts_with("Screenshot_") && n1.ends_with("_1.png"), "got {n1}");
    assert!(n2.starts_with("Screenshot_") && n2.ends_with("_2.png"), "got {n2}");
    assert_eq!(quick_save_toast_message(&p1), format!("Screenshot saved: {n1}"));

    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn test_marker_file_never_blocks_never_follows_links() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    let dir = env::temp_dir().join(format!("thanksos-snip-marker-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let is_marker = |p: &Path| {
        fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file())
            && fs::read(p).is_ok_and(|b| b == b"1")
    };

    // New file: created private.
    let plain = dir.join("plain");
    write_marker_file(&plain).unwrap();
    assert!(is_marker(&plain));
    assert_eq!(fs::metadata(&plain).unwrap().permissions().mode() & 0o777, 0o600);
    // Existing own file: rewritten in place.
    fs::write(&plain, b"old contents").unwrap();
    write_marker_file(&plain).unwrap();
    assert!(is_marker(&plain));

    // FIFO without a reader: must return at once (a blocking open would hang here).
    let fifo = dir.join("fifo");
    let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let t0 = Instant::now();
    write_marker_file(&fifo).unwrap();
    assert!(t0.elapsed() < Duration::from_secs(1));
    assert!(is_marker(&fifo), "FIFO replaced by a regular marker");
    assert!(!fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());

    // Symlink: the target stays untouched, the link becomes the marker.
    let victim = dir.join("victim");
    fs::write(&victim, b"keep").unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&victim, &link).unwrap();
    write_marker_file(&link).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"keep");
    assert!(is_marker(&link));

    // A directory is refused, and no temp file is left behind.
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    assert!(write_marker_file(&sub).is_err());
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

    assert_eq!(ready_marker_path(None), None);
    assert_eq!(ready_marker_path(Some("-")), None);
    assert_eq!(ready_marker_path(Some("")), None);
    assert_eq!(ready_marker_path(Some("/x/y")), Some(PathBuf::from("/x/y")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_client_falls_back_only_when_the_daemon_is_absent() {
    let probe_gone = || AskResult::NoServer;
    let probe_alive = || AskResult::Reply("PONG".into());
    let probe_hung = || AskResult::NoReply;
    assert_eq!(
        classify_daemon_answer(AskResult::Reply("ok".into()), probe_alive),
        DaemonAnswer::Reply("ok".into())
    );
    assert_eq!(classify_daemon_answer(AskResult::NoServer, probe_alive), DaemonAnswer::Absent);
    // Timed out but still there: the request may still open an overlay.
    assert_eq!(classify_daemon_answer(AskResult::NoReply, probe_alive), DaemonAnswer::Pending);
    assert_eq!(classify_daemon_answer(AskResult::NoReply, probe_hung), DaemonAnswer::Pending);
    // Took the request and died: X dropped its grabs, standalone is safe.
    assert_eq!(classify_daemon_answer(AskResult::NoReply, probe_gone), DaemonAnswer::Absent);
    assert_eq!(daemon_reply_error("ERR busy"), "busy: answer the open snip prompt first");
    assert_eq!(daemon_reply_error("ERR locked"), "locked");
}

#[test]
fn test_prompt_socket_answers_status_and_refuses_captures() {
    let keys = key_table();
    let mut status = Map::new();
    status.insert("prompt_open".into(), json!(true));
    status.insert("editor_open".into(), json!(true));
    let stats = r#"{"overlay_open":false}"#;
    let mut out = PromptOutcome::default();

    let st: Value =
        serde_json::from_str(&prompt_ipc_reply("STATUS", &keys, &status, stats, &mut out)).unwrap();
    assert_eq!(st["prompt_open"], json!(true));
    assert_eq!(st["running"], json!(true));
    assert_eq!(prompt_ipc_reply("PING", &keys, &status, stats, &mut out), "PONG");
    assert_eq!(prompt_ipc_reply("stats trim", &keys, &status, stats, &mut out), stats);
    for verb in CAPTURE_VERBS {
        assert_eq!(
            prompt_ipc_reply(&format!("{verb} cli -"), &keys, &status, stats, &mut out),
            "ERR busy",
            "{verb}"
        );
    }
    assert_eq!(prompt_ipc_reply("bogus", &keys, &status, stats, &mut out), "ERR unknown command");
    assert!(!out.quit && !out.settings_changed);
    assert_eq!(prompt_ipc_reply("QUIT", &keys, &status, stats, &mut out), "OK");
    assert!(out.quit);
}

#[test]
fn test_grab_deadline_bounds_the_poll_timeout() {
    let now = Instant::now();
    let grab_deadline = Some(now + Duration::from_millis(40));
    // Even with no tick and later deadlines, the wait never outlives the grab.
    assert_eq!(
        poll_timeout_ms(now, None, &[Some(now + OVERLAY_TIMEOUT), grab_deadline]),
        40
    );
    assert_eq!(poll_timeout_ms(now, Some(6), &[grab_deadline]), 6);
}
