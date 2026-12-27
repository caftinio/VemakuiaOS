// Tests moved from src/portal.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_startup_exits_zero_only_when_name_owned_on_same_bus() {
    assert_eq!(startup_bus_outcome(&zbus::Error::NameTaken), BusStartup::AlreadyOwned);
    assert_eq!(
        startup_bus_outcome(&zbus::Error::Address("no bus".into())),
        BusStartup::Failed
    );
    assert_eq!(startup_bus_outcome(&zbus::Error::InvalidReply), BusStartup::Failed);
}

#[test]
fn test_portal_name_request_never_steals_or_allows_replacement() {
    // zbus 5 defaults to AllowReplacement|ReplaceExisting|DoNotQueue (7): a 2nd `--serve`
    // would steal the portal name instead of getting NameTaken -> exit 0.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/portal.rs"));
    let daemon = &src[src.find("pub fn run_portal_daemon").unwrap()..];
    let claim = &daemon[daemon.find("Builder::session()").unwrap()..];
    let claim = &claim[..claim.find(".build()").unwrap()];
    assert!(claim.contains(".allow_name_replacements(false)"));
    assert!(claim.contains(".replace_existing_names(false)"));
}

#[test]
fn test_decode_portal_request_filters_and_bytes_folder() {
    let _guard = crate::test_locale_guard("en");
    let mut opts: HashMap<String, Value<'_>> = HashMap::new();
    opts.insert("multiple".into(), Value::Bool(true));
    opts.insert("accept_label".into(), Value::Str("_Choose".into()));
    opts.insert("current_name".into(), Value::Str("../../evil.txt".into()));
    let folder_bytes: Vec<u8> = b"/tmp\0".to_vec();
    opts.insert("current_folder".into(), Value::from(folder_bytes));

    let req = decode_portal_request("open", "Pick File", "org.test.App", "x11:1234", &opts);
    assert_eq!(req.mode, DialogMode::Open);
    assert!(req.multiple);
    assert_eq!(req.accept_label, "Choose");
    // OpenFile must never pre-populate current_name from untrusted portal options.
    assert_eq!(req.current_name, "");
    assert_eq!(req.current_folder, Some(PathBuf::from("/tmp")));
    assert_eq!(req.parent_window, "x11:1234");

    // SaveFile sanitizes current_name (stripping path traversal and quotes) and blocks deceptive accept_label.
    let mut save_opts: HashMap<String, Value<'_>> = HashMap::new();
    save_opts.insert("current_name".into(), Value::Str("../../\"evil\".txt".into()));
    save_opts.insert("accept_label".into(), Value::Str("_Cancel".into()));
    let sreq = decode_portal_request("save", "Save", "org.test.App", "", &save_opts);
    assert_eq!(sreq.current_name, "evil.txt");
    assert_eq!(sreq.accept_label, "Save");
}

#[test]
fn test_decode_portal_request_directory_mode() {
    let _guard = crate::test_locale_guard("en");
    let mut opts: HashMap<String, Value<'_>> = HashMap::new();
    opts.insert("directory".into(), Value::Bool(true));
    let req = decode_portal_request("open", "", "org.test.App", "", &opts);
    assert_eq!(req.mode, DialogMode::Folder);
    assert_eq!(req.title, "Select Folder");
    assert_eq!(req.accept_label, "Select Folder");
}

#[test]
fn test_try_dialog_usage_automation_gate_and_response_format() {
    assert_eq!(run_try_dialog("bogus"), cli::USAGE);
    let mut results: HashMap<String, OwnedValue> = HashMap::new();
    results.insert(
        "uris".to_string(),
        OwnedValue::try_from(Value::from(vec!["file:///tmp/demo.txt".to_string()])).unwrap(),
    );
    let j = format_try_response(0, &results);
    assert_eq!(j["code"], 0);
    assert_eq!(j["results"]["uris"][0], "file:///tmp/demo.txt");

    // Verify recursive search in fs_data finds nested subfolder matches
    let tmp = std::env::temp_dir().join(format!("thanksos-fd-recsearch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("sub/deep")).unwrap();
    std::fs::write(tmp.join("top.txt"), "a").unwrap();
    std::fs::write(tmp.join("sub/deep/needle_report.txt"), "b").unwrap();

    let flat = crate::fs_data::list_directory(
        &tmp,
        false,
        false,
        None,
        None,
        "needle",
        crate::fs_data::SortOrder { col: crate::fs_data::SortCol::Name, asc: true },
    );
    assert!(flat.is_empty());

    let rec = crate::fs_data::search_directory_recursive(
        &tmp,
        false,
        false,
        None,
        None,
        "needle",
        crate::fs_data::SortCol::Name,
        true,
    );
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].name, "needle_report.txt");

    let _ = std::fs::remove_dir_all(&tmp);
}

fn poll_once<F: Future + Unpin>(f: &mut F) -> Poll<F::Output> {
    let mut cx = Context::from_waker(Waker::noop());
    Pin::new(f).poll(&mut cx)
}

fn test_shared() -> DaemonShared {
    DaemonShared {
        active_count: AtomicUsize::new(0),
        active_dialogs: Mutex::new(HashMap::new()),
        last_activity: Mutex::new(Instant::now()),
        stop: Arc::new(AtomicBool::new(false)),
        settings: DialogSettings::open(),
        mock_uri: None,
        bus: "test".into(),
        worker_busy: AtomicBool::new(false),
        worker_tx: Mutex::new(None),
    }
}

fn info() -> ActiveDialogInfo {
    ActiveDialogInfo {
        mode: "open".into(),
        title: "Open Files".into(),
        app_id: "org.test.App".into(),
        cancel: Arc::new(AtomicBool::new(false)),
        wake: Wake::new(),
    }
}

#[test]
fn reply_resolves_when_the_ui_thread_dies_without_answering() {
    // A UI thread that vanished (panic, failed spawn) used to leave the portal call -- and
    // the calling browser -- waiting forever.
    let (tx, mut rx) = oneshot::<DialogResult>();
    assert!(poll_once(&mut rx).is_pending());
    drop(tx);
    match poll_once(&mut rx) {
        Poll::Ready(None) => {}
        other => panic!("expected Ready(None), got pending={}", other.is_pending()),
    }

    let (tx, mut rx) = oneshot::<u32>();
    assert!(poll_once(&mut rx).is_pending());
    tx.send(7);
    assert!(matches!(poll_once(&mut rx), Poll::Ready(Some(7))));

    // Sender dropped on another thread wakes a receiver blocked on it
    let (tx, rx) = oneshot::<u32>();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        drop(tx);
    });
    let got = zbus::block_on(rx);
    t.join().unwrap();
    assert_eq!(got, None);
}

#[test]
fn active_dialog_bookkeeping_is_undone_on_every_exit_path() {
    let shared = test_shared();
    {
        let _g = ActiveDialogGuard::try_acquire(&shared, "/req/1".into(), info()).unwrap();
        assert_eq!(shared.active_count.load(Ordering::SeqCst), 1);
        assert!(shared.idle_remaining_secs().is_none());
    }
    assert_eq!(shared.active_count.load(Ordering::SeqCst), 0);
    assert!(shared.active_dialogs.lock().unwrap().is_empty());

    // Unwinding through the guard also unregisters the dialog
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _g = ActiveDialogGuard::try_acquire(&shared, "/req/2".into(), info()).unwrap();
        panic!("ui blew up");
    }));
    assert!(r.is_err());
    assert_eq!(shared.active_count.load(Ordering::SeqCst), 0);
    assert!(shared.active_dialogs.lock().unwrap().is_empty());

    // Concurrent active dialogs are capped at MAX_ACTIVE_DIALOGS (8)
    let mut guards = Vec::new();
    for i in 0..MAX_ACTIVE_DIALOGS {
        guards.push(
            ActiveDialogGuard::try_acquire(&shared, format!("/req/cap/{i}"), info())
                .expect("within cap"),
        );
    }
    assert!(ActiveDialogGuard::try_acquire(&shared, "/req/cap/overflow".into(), info()).is_none());
    drop(guards);
    assert_eq!(shared.active_count.load(Ordering::SeqCst), 0);
}

#[test]
fn warm_worker_is_freed_even_when_the_dialog_ui_panics() {
    let busy = AtomicBool::new(true);
    let (res, panicked) = {
        let _g = BusyGuard(&busy);
        run_ui_catching(|| panic!("render bug"))
    };
    assert!(panicked);
    assert_eq!(res.code, 2, "a dead UI must answer 'failed', not hang");
    assert!(!busy.load(Ordering::SeqCst));

    let (res, panicked) = run_ui_catching(|| DialogResult {
        code: 1,
        paths: Vec::new(),
        filter_index: None,
        choices: Vec::new(),
    });
    assert!(!panicked);
    assert_eq!(res.code, 1);
}

#[test]
fn dead_warm_worker_falls_back_instead_of_cancelling_the_call() {
    // The warm worker's channel is gone: dispatch must not leave worker_busy stuck, and
    // must forget the dead channel so the next call does not try it again.
    let shared = test_shared();
    let (tx, rx) = std::sync::mpsc::channel::<UiJob>();
    drop(rx);
    *shared.worker_tx.lock().unwrap() = Some(tx);
    let req = DialogRequest::new(DialogMode::Open);
    let opts = RunOptions::default();
    // Stub UI (never touches X): proves the job really ran on the fallback thread.
    fn stub(_: DialogRequest, _: RunOptions) -> DialogResult {
        DialogResult {
            code: 1,
            paths: Vec::new(),
            filter_index: None,
            choices: Vec::new(),
        }
    }
    let rx = shared.dispatch_ui_with(req, opts, Instant::now(), stub);
    assert!(!shared.worker_busy.load(Ordering::SeqCst));
    assert!(shared.worker_tx.lock().unwrap().is_none());
    let res = zbus::block_on(rx).expect("fallback thread answered");
    assert_eq!(res.code, 1);

    // A panicking fallback UI still answers (as failed)
    fn boom(_: DialogRequest, _: RunOptions) -> DialogResult {
        panic!("ui bug")
    }
    let rx = shared.dispatch_ui_with(
        DialogRequest::new(DialogMode::Open),
        RunOptions::default(),
        Instant::now(),
        boom,
    );
    assert_eq!(zbus::block_on(rx).map(|r| r.code), Some(2));
}

#[test]
fn idle_daemon_blocks_until_the_deadline_capped_at_a_minute() {
    // Idle: sleep exactly until the deadline (never a 0 ms busy loop) …
    assert_eq!(daemon_poll_timeout_ms(Some(Duration::from_secs(5)), false), 5000);
    assert_eq!(daemon_poll_timeout_ms(Some(Duration::ZERO), false), 10);
    // … but wake at least once a minute to re-read idle_minutes
    assert_eq!(daemon_poll_timeout_ms(Some(Duration::from_secs(1800)), false), 60_000);
    assert_eq!(daemon_poll_timeout_ms(None, false), 60_000);
    // A finishing paste job is re-checked every second
    assert_eq!(daemon_poll_timeout_ms(None, true), 1000);
    assert_eq!(daemon_poll_timeout_ms(Some(Duration::from_secs(3)), true), 1000);
}

// -----------------------------------------------------------------------
// Settings Portal (v2) Tests
// -----------------------------------------------------------------------

fn snap(mode: ThemeMode, accent: &str) -> ThemeSnapshot {
    ThemeSnapshot {
        apps_mode: mode,
        shell_mode: mode,
        accent: accent.to_string(),
        font_smoothing: theme::FontSmoothing::Off,
    }
}

#[test]
fn test_settings_portal_dark_and_light_theme_mapping() {
    let dark = snap(ThemeMode::Dark, "#ff8000");
    let all_dark = settings_read_all_from(&dark, &[]);
    assert_eq!(all_dark.len(), 2);

    let cs = u32::try_from(
        settings_read_one_from(&dark, NS_APPEARANCE, "color-scheme").unwrap(),
    )
    .unwrap();
    assert_eq!(cs, 1, "dark theme maps to freedesktop color-scheme 1");

    let contrast = u32::try_from(
        settings_read_one_from(&dark, NS_APPEARANCE, "contrast").unwrap(),
    )
    .unwrap();
    assert_eq!(contrast, 0);

    let accent: (f64, f64, f64) =
        settings_read_one_from(&dark, NS_APPEARANCE, "accent-color")
            .unwrap()
            .try_into()
            .unwrap();
    assert!((accent.0 - 1.0).abs() < 1e-6);
    assert!((accent.1 - (128.0 / 255.0)).abs() < 1e-6);
    assert!((accent.2 - 0.0).abs() < 1e-6);

    let gnome_cs = String::try_from(
        settings_read_one_from(&dark, NS_GNOME_INTERFACE, "color-scheme").unwrap(),
    )
    .unwrap();
    assert_eq!(gnome_cs, "prefer-dark");
    let font = String::try_from(
        settings_read_one_from(&dark, NS_GNOME_INTERFACE, "font-name").unwrap(),
    )
    .unwrap();
    assert_eq!(font, "Arial 10");
    let cursor = String::try_from(
        settings_read_one_from(&dark, NS_GNOME_INTERFACE, "cursor-theme").unwrap(),
    )
    .unwrap();
    assert_eq!(cursor, "thanksos");

    // Light mode + invalid accent falls back cleanly to DEFAULT_ACCENT (#0063b1)
    let light = snap(ThemeMode::Light, "not-a-hex");
    assert_eq!(
        u32::try_from(settings_read_one_from(&light, NS_APPEARANCE, "color-scheme").unwrap())
            .unwrap(),
        2
    );
    assert_eq!(
        String::try_from(
            settings_read_one_from(&light, NS_GNOME_INTERFACE, "color-scheme").unwrap()
        )
        .unwrap(),
        "prefer-light"
    );
    let fallback_accent: (f64, f64, f64) =
        settings_read_one_from(&light, NS_APPEARANCE, "accent-color")
            .unwrap()
            .try_into()
            .unwrap();
    let (fr, fg, fb) = theme::hex_to_rgb(theme::DEFAULT_ACCENT).unwrap();
    assert!((fallback_accent.0 - f64::from(fr) / 255.0).abs() < 1e-6);
    assert!((fallback_accent.1 - f64::from(fg) / 255.0).abs() < 1e-6);
    assert!((fallback_accent.2 - f64::from(fb) / 255.0).abs() < 1e-6);
}

#[test]
fn test_settings_portal_read_all_glob_and_read_errors() {
    let dark = snap(ThemeMode::Dark, "#000000");

    // Empty pattern string matches everything per XDG spec
    let all = settings_read_all_from(&dark, &["".to_string()]);
    assert_eq!(all.len(), 2);

    // Exact match
    let only_app = settings_read_all_from(&dark, &[NS_APPEARANCE.to_string()]);
    assert_eq!(only_app.len(), 1);
    assert!(only_app.contains_key(NS_APPEARANCE));

    // Wildcard glob match
    let gnome_glob = settings_read_all_from(&dark, &["org.gnome.*".to_string()]);
    assert_eq!(gnome_glob.len(), 1);
    assert!(gnome_glob.contains_key(NS_GNOME_INTERFACE));

    let star = settings_read_all_from(&dark, &["*".to_string()]);
    assert_eq!(star.len(), 2);

    // Unmatched namespace returns empty map
    let none = settings_read_all_from(&dark, &["org.kde.*".to_string()]);
    assert!(none.is_empty());

    // Arbitrary substring / mid-wildcard globs are rejected (spec allows exact, "", "*", or trailing .*)
    assert!(!namespace_matches_glob("*gnome*", NS_GNOME_INTERFACE));
    assert!(!namespace_matches_glob("org.gnome*", NS_GNOME_INTERFACE));
    assert!(!namespace_matches_glob("org.*.interface", NS_GNOME_INTERFACE));
    assert!(!namespace_matches_glob(".*", NS_GNOME_INTERFACE));
    assert!(!namespace_matches_glob("org.gnome.*", "org.gnome"));
    assert!(!namespace_matches_glob("org.gnome.*", "org.gnome."));
    assert!(!namespace_matches_glob("org.gnome.*", "org.gnome2.desktop"));
    assert!(namespace_matches_glob("org.gnome.*", NS_GNOME_INTERFACE));

    // DoS bounds on namespaces count and pattern/key length
    assert!(validate_settings_namespaces(&vec!["org.gnome.*".into(); MAX_SETTINGS_NAMESPACES]).is_ok());
    assert!(validate_settings_namespaces(&vec!["org.gnome.*".into(); MAX_SETTINGS_NAMESPACES + 1]).is_err());
    assert!(validate_settings_namespaces(&["a".repeat(MAX_SETTINGS_PATTERN_LEN)]).is_ok());
    assert!(validate_settings_namespaces(&["a".repeat(MAX_SETTINGS_PATTERN_LEN + 1)]).is_err());
    assert!(validate_settings_key(&"a".repeat(MAX_SETTINGS_PATTERN_LEN + 1), "k").is_err());
    assert!(validate_settings_key("ns", &"k".repeat(MAX_SETTINGS_PATTERN_LEN + 1)).is_err());
    assert!(!namespace_matches_glob(&"a".repeat(MAX_SETTINGS_PATTERN_LEN + 1), NS_APPEARANCE));

    // Unknown namespace or key returns D-Bus error
    assert!(settings_read_one_from(&dark, NS_APPEARANCE, "no-such-key").is_err());
    assert!(settings_read_one_from(&dark, "org.unknown.ns", "color-scheme").is_err());

    // PortalSettings version property
    let iface = PortalSettings {
        shared: Arc::new(test_shared()),
    };
    assert_eq!(iface.version(), SETTINGS_PORTAL_VERSION);
}

#[test]
fn test_request_close_sender_and_direct_bypass_isolation() {
    // Request.Close allows creator sender or org.freedesktop.portal.Desktop owner only
    assert!(authorize_request_close_sender(Some(":1.42"), Some(":1.42"), None).is_ok());
    assert!(authorize_request_close_sender(Some(":1.10"), Some(":1.42"), Some(":1.10")).is_ok());
    assert!(authorize_request_close_sender(Some(":1.99"), Some(":1.42"), Some(":1.10")).is_err());
    assert!(authorize_request_close_sender(Some(":1.99"), Some(":1.42"), None).is_err());
    assert!(authorize_request_close_sender(None, Some(":1.42"), Some(":1.10")).is_err());
    assert!(authorize_request_close_sender(Some(""), Some(":1.42"), Some(":1.10")).is_err());

    // Production direct-call/mock bypass isolation:
    // Never active in non-test builds without BOTH explicit env var AND private bus scope.
    assert!(direct_call_bypass_allowed(true, false, false));
    assert!(!direct_call_bypass_allowed(false, false, false));
    assert!(!direct_call_bypass_allowed(false, false, true));
    assert!(!direct_call_bypass_allowed(false, true, false));
    assert!(direct_call_bypass_allowed(false, true, true));

    // verify_portal_sender must not rely on paths::in_test() / THANKSOS_HIDDEN_DISPLAY
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/portal.rs"));
    let start = src.find("async fn verify_portal_sender").unwrap();
    let end = start + src[start..].find("\n}\n").unwrap();
    let fn_body = &src[start..end];
    assert!(!fn_body.contains("in_test"), "verify_portal_sender must not trust paths::in_test()");
    assert!(!fn_body.contains("THANKSOS_HIDDEN_DISPLAY"));
}

// -----------------------------------------------------------------------
// OpenURI Portal (v4) Security & FD Tests
// -----------------------------------------------------------------------

#[test]
fn test_open_uri_allowed_schemes() {
    assert_eq!(
        validate_open_uri("https://thanksos.org/docs?q=1#top"),
        Ok(ValidatedOpenTarget::ExternalUri(
            "https://thanksos.org/docs?q=1#top".into()
        ))
    );
    assert_eq!(
        validate_open_uri("HTTP://example.com:8080/path"),
        Ok(ValidatedOpenTarget::ExternalUri(
            "HTTP://example.com:8080/path".into()
        ))
    );
    assert_eq!(
        validate_open_uri("http://[::1]:8080/status?email=a@b"),
        Ok(ValidatedOpenTarget::ExternalUri(
            "http://[::1]:8080/status?email=a@b".into()
        ))
    );
    assert_eq!(
        validate_open_uri("mailto:hello@example.com?subject=Hi&body=Hello%20World"),
        Ok(ValidatedOpenTarget::ExternalUri(
            "mailto:hello@example.com?subject=Hi&body=Hello%20World".into()
        ))
    );

    let tmp = env::temp_dir().join(format!("thanksos-openuri-allowed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let demo = tmp.join("demo.txt");
    fs::write(&demo, "ok").unwrap();
    let uri = path_to_uri(&demo);
    // P1-12: raw `file://` URIs are rejected by OpenURI (must use OpenFile with an FD).
    assert!(validate_open_uri(&uri).is_err());
    assert!(validate_open_uri(&path_to_uri(&tmp.join("does-not-exist.txt"))).is_err());

    // Executable / script / .desktop detection via extension, mode bit, and ELF/shebang magic.
    let txt_f = fs::File::open(&demo).unwrap();
    let resolved_txt = resolve_safe_fd_target(txt_f.as_raw_fd(), false).unwrap();
    assert!(!is_dangerous_executable_target(
        &resolved_txt.path,
        resolved_txt.mode,
        resolved_txt.executable_magic
    ));
    let script = tmp.join("payload.txt");
    fs::write(&script, "#!/bin/sh\necho hi\n").unwrap();
    let sf = fs::File::open(&script).unwrap();
    let resolved_sh = resolve_safe_fd_target(sf.as_raw_fd(), false).unwrap();
    assert!(resolved_sh.executable_magic);
    assert!(is_dangerous_executable_target(
        &resolved_sh.path,
        resolved_sh.mode,
        resolved_sh.executable_magic
    ));
    let desk = tmp.join("evil.desktop");
    fs::write(&desk, "[Desktop Entry]\nExec=sh\n").unwrap();
    let df = fs::File::open(&desk).unwrap();
    let resolved_d = resolve_safe_fd_target(df.as_raw_fd(), false).unwrap();
    assert!(is_dangerous_executable_target(
        &resolved_d.path,
        resolved_d.mode,
        resolved_d.executable_magic
    ));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_open_uri_rejects_dangerous_schemes_and_injections() {
    let blocked = [
        "",
        "javascript:alert(1)",
        "JAVASCRIPT:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "ssh://root@127.0.0.1",
        "ftp://example.com/file",
        "about:blank",
        "file:relative/path",
        "http://",
        "https:///no-host",
        "http://:8080/path",
        "https://example.com:/path",
        "https://example.com:abc/path",
        "https://user:pass@example.com/",
        "https://good.com@evil.com/phish",
        "https://evil.com\\@good.com/",
        "https://evil.com\\path",
        "http://[]/path",
        "http://[::1/path",
        "http://.example.com/",
        "http://example..com/",
        "mailto:",
        "mailto:-evil@example.com",
        "mailto:hello@example.com?attach=/etc/passwd",
        "mailto:hello@example.com?attachment=/etc/passwd",
        "mailto:hello@example.com?ATTACHMENT=/etc/passwd",
        "mailto:hello@example.com?%61ttach=/etc/passwd",
        "mailto:hello@example.com?x-attach=/etc/shadow",
        "mailto:hello@example.com?file=/etc/passwd",
        "mailto:hello@example.com?include=/etc/passwd",
        "mailto:hello@example.com?from=spoof@evil.com",
        "mailto:hello@example.com?--attach=/etc/passwd",
        "mailto:hello@example.com?subject=Hi%0ABcc:evil@x.com",
        "mailto:hello@example.com?subject=Hi%0D%0AX-Evil:1",
        "mailto:hello@example.com?subject=Hi%00Null",
        "mailto:hello@example.com?subject=Hi%7fDel",
        "mailto:hello@example.com?subject=Bad%2",
        "-https://example.com",
        "--open",
        " https://example.com",
        "https://example.com ",
        "https://example.com/foo bar",
        "https://example.com/\nInjected",
        "https://example.com/\rInjected",
        "https://example.com/\tTab",
        "https://example.com/\0Null",
        "https://example.com/\x7fDel",
        "https://example.com/\u{0085}Ctrl",
        "file:///proc/self/environ",
        "file:///sys/power/state",
        "file:///dev/null",
        "file:///tmp/../etc/passwd",
        "file:///tmp/file%20(deleted)",
    ];
    for bad in blocked {
        assert!(
            validate_open_uri(bad).is_err(),
            "expected URI to be rejected: {bad:?}"
        );
    }

    // Exact boundary on 4096-byte cap
    let prefix = "https://example.com/";
    let ok_exact = format!("{prefix}{}", "a".repeat(MAX_OPEN_URI_LEN - prefix.len()));
    assert_eq!(ok_exact.len(), MAX_OPEN_URI_LEN);
    assert!(validate_open_uri(&ok_exact).is_ok());

    let too_long = format!("{ok_exact}a");
    assert_eq!(too_long.len(), MAX_OPEN_URI_LEN + 1);
    assert!(validate_open_uri(&too_long).is_err());
}

#[test]
fn test_validate_open_path_canonicalizes_checks_type_and_non_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::net::UnixListener;

    let tmp = env::temp_dir().join(format!("thanksos-openpath-hard-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Symlink to regular file returns canonicalized target path
    let real_file = tmp.join("real.txt");
    fs::write(&real_file, "hi").unwrap();
    let link_file = tmp.join("alias.txt");
    std::os::unix::fs::symlink(&real_file, &link_file).unwrap();
    assert_eq!(
        validate_open_path(&link_file).unwrap(),
        fs::canonicalize(&real_file).unwrap()
    );

    // 2. Broken symlink and nonexistent path fail closed
    let broken = tmp.join("broken.txt");
    std::os::unix::fs::symlink(tmp.join("missing.txt"), &broken).unwrap();
    assert!(validate_open_path(&broken).is_err());
    assert!(validate_open_path(&tmp.join("never-existed.txt")).is_err());

    // 3. Symlink into /proc or /dev is rejected
    let proc_link = tmp.join("sneaky_proc");
    std::os::unix::fs::symlink("/proc/self/cmdline", &proc_link).unwrap();
    assert!(validate_open_path(&proc_link).is_err());

    // 4. FIFO and Unix socket are rejected (only regular files and dirs allowed)
    let fifo = tmp.join("pipe.fifo");
    let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
    assert!(validate_open_path(&fifo).is_err());

    let sock = tmp.join("srv.sock");
    let _listener = UnixListener::bind(&sock).unwrap();
    assert!(validate_open_path(&sock).is_err());

    // 5. Non-UTF-8 paths with leading '-' or trailing " (deleted)" are rejected on raw bytes
    let non_utf8_dash = Path::new(OsStr::from_bytes(b"-\xff/file"));
    assert!(validate_open_path(non_utf8_dash).is_err());
    let non_utf8_del = Path::new(OsStr::from_bytes(b"/tmp/foo\xff (deleted)"));
    assert!(validate_open_path(non_utf8_del).is_err());

    // 6. Valid non-UTF-8 directory path is accepted and preserved losslessly as OsString in build_open_command
    let mut raw_dir_bytes = tmp.as_os_str().as_bytes().to_vec();
    raw_dir_bytes.extend_from_slice(b"/dir_\xff_raw");
    let non_utf8_dir = PathBuf::from(OsStr::from_bytes(&raw_dir_bytes));
    fs::create_dir(&non_utf8_dir).unwrap();
    let validated_dir = validate_open_path(&non_utf8_dir).unwrap();
    assert!(validated_dir.as_os_str().as_bytes().ends_with(b"/dir_\xff_raw"));

    let (prog, args) = build_open_command(&ValidatedOpenTarget::LocalPath(validated_dir.clone()), true);
    assert_eq!(prog, "thanksos-explorer");
    assert_eq!(args[0], OsString::from("--"));
    assert_eq!(args[1], validated_dir.as_os_str());
    assert!(args[1].as_bytes().ends_with(b"/dir_\xff_raw"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_open_uri_fd_resolution_safety_and_commands() {
    use std::os::fd::FromRawFd;

    // Negative fd rejected
    assert!(resolve_safe_fd_path(-1, false).is_err());

    // Pipe fd rejected (non-filesystem / FIFO)
    let mut pfds = [0i32; 2];
    assert_eq!(unsafe { libc::pipe2(pfds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
    let pipe_r = unsafe { std::fs::File::from_raw_fd(pfds[0]) };
    let pipe_w = unsafe { std::fs::File::from_raw_fd(pfds[1]) };
    assert!(resolve_safe_fd_path(pipe_r.as_raw_fd(), false).is_err());
    assert!(resolve_safe_fd_path(pipe_r.as_raw_fd(), true).is_err());
    drop((pipe_r, pipe_w));

    // /proc and /dev fds rejected
    if let Ok(proc_f) = fs::File::open("/proc/self/cmdline") {
        assert!(resolve_safe_fd_path(proc_f.as_raw_fd(), false).is_err());
    }
    if let Ok(dev_f) = fs::File::open("/dev/null") {
        assert!(resolve_safe_fd_path(dev_f.as_raw_fd(), false).is_err());
    }

    // Valid live file & directory fds pass, while deleted file fd is rejected
    let tmp = env::temp_dir().join(format!("thanksos-openuri-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let file_p = tmp.join("report.txt");
    fs::write(&file_p, "hello").unwrap();

    let f = fs::File::open(&file_p).unwrap();
    let resolved_file = resolve_safe_fd_path(f.as_raw_fd(), false).unwrap();
    assert_eq!(resolved_file, fs::canonicalize(&file_p).unwrap());

    // OpenDirectory on a file fd resolves to its parent directory
    let resolved_parent = resolve_safe_fd_path(f.as_raw_fd(), true).unwrap();
    assert_eq!(resolved_parent, fs::canonicalize(&tmp).unwrap());

    // OpenDirectory on a directory fd resolves to the directory itself
    let d = fs::File::open(&tmp).unwrap();
    let resolved_dir = resolve_safe_fd_path(d.as_raw_fd(), true).unwrap();
    assert_eq!(resolved_dir, fs::canonicalize(&tmp).unwrap());

    // Deleting the open file causes resolve_safe_fd_path to reject it
    fs::remove_file(&file_p).unwrap();
    assert!(resolve_safe_fd_path(f.as_raw_fd(), false).is_err());
    drop((f, d));

    // Command builder uses `--` for thanksos-explorer and scheme-safe URI for xdg-open
    let (prog_dir, args_dir) =
        build_open_command(&ValidatedOpenTarget::LocalPath(tmp.clone()), true);
    assert_eq!(prog_dir, "thanksos-explorer");
    assert_eq!(args_dir[0], OsString::from("--"));
    assert_eq!(args_dir[1], tmp.as_os_str());

    let (prog_uri, args_uri) = build_open_command(
        &ValidatedOpenTarget::ExternalUri("https://thanksos.org".into()),
        false,
    );
    assert_eq!(prog_uri, "xdg-open");
    assert_eq!(args_uri, vec![OsString::from("https://thanksos.org")]);

    // Dry-run safety gate guarantees tests never spawn real apps
    assert!(open_uri_dry_run());
    assert!(launch_open_target(
        &ValidatedOpenTarget::ExternalUri("https://thanksos.org".into()),
        false
    )
    .is_ok());

    let _ = fs::remove_dir_all(&tmp);
}
