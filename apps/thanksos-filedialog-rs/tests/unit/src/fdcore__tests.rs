// Tests moved from src/fdcore.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_bus_scope_distinct_per_bus_and_shared_for_same_bus() {
    let rt = Path::new("/run/user/4242");
    // Default user bus (unset, empty, canonical path, with guid) = historic scope
    assert_eq!(bus_scope_for(None, rt), None);
    assert_eq!(bus_scope_for(Some(""), rt), None);
    assert_eq!(bus_scope_for(Some("unix:path=/run/user/4242/bus"), rt), None);
    assert_eq!(bus_scope_for(Some(" unix:path=/run/user/4242/bus,guid=abc "), rt), None);

    let a = "unix:path=/tmp/dbus-AAAA1111,guid=0123";
    let b = "unix:path=/tmp/dbus-BBBB2222,guid=4567";
    let sa = bus_scope_for(Some(a), rt).expect("private bus gets its own scope");
    let sb = bus_scope_for(Some(b), rt).expect("private bus gets its own scope");
    assert_ne!(sa, sb, "different buses never share a scope");
    assert_eq!(bus_scope_for(Some(a), rt), Some(sa.clone()), "identical address = same scope");
    // Same bus advertised with a different / no guid is still the same scope
    assert_eq!(bus_scope_for(Some("unix:path=/tmp/dbus-AAAA1111"), rt), Some(sa.clone()));
    assert!(sa.starts_with("bus") && sa.len() == 19);
    assert_eq!(normalize_bus_address("unix:path=/x,guid=1;tcp:host=h,port=1"), "unix:path=/x;tcp:host=h,port=1");

    // File names: default keeps the historic name, scopes differ
    assert_eq!(scoped_file_name(None, 1000, "lock"), "thanksos-filedialog-1000.lock");
    assert_ne!(
        scoped_file_name(Some(&sa), 1000, "lock"),
        scoped_file_name(Some(&sb), 1000, "lock")
    );
    assert_ne!(scoped_file_name(Some(&sa), 1000, "lock"), scoped_file_name(None, 1000, "lock"));
}

#[test]
fn test_bus_scoped_locks_do_not_lock_each_other_out() {
    use thanksos_common_rs::ipc::InstanceLock;
    use std::time::Duration;
    let rt = Path::new("/run/user/4242");
    let dir = env::temp_dir().join(format!("thanksos-fd-scope-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let real = bus_scope_for(Some("unix:path=/run/user/4242/bus"), rt);
    let test_bus = bus_scope_for(Some("unix:path=/tmp/dbus-TEST,guid=9"), rt);
    let real_lock = dir.join(scoped_file_name(real.as_deref(), 4242, "lock"));
    let test_lock = dir.join(scoped_file_name(test_bus.as_deref(), 4242, "lock"));

    // A test instance holds its private bus's lock...
    let held = InstanceLock::acquire_at(&test_lock, Duration::from_millis(20)).unwrap();
    assert!(held.is_some());
    // ...and the real desktop bus instance still gets its own lock.
    let real_held = InstanceLock::acquire_at(&real_lock, Duration::from_millis(20)).unwrap();
    assert!(real_held.is_some(), "private test bus must never lock out the real bus");
    // Same bus address = same scope = second instance is refused.
    let same = dir.join(scoped_file_name(
        bus_scope_for(Some("unix:path=/tmp/dbus-TEST"), rt).as_deref(),
        4242,
        "lock",
    ));
    assert_eq!(same, test_lock);
    let dup = InstanceLock::acquire_at(&same, Duration::from_millis(20)).unwrap();
    assert!(dup.is_none(), "same bus shares one scope");
    drop((held, real_held));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sanitize_name_blocks_traversal_and_bidi() {
    assert_eq!(sanitize_name("../../etc/passwd"), "passwd");
    assert_eq!(sanitize_name("..\\..\\secret.txt"), "secret.txt");
    assert_eq!(sanitize_name(".."), "");
    assert_eq!(sanitize_name("."), "");
    assert_eq!(sanitize_name("~root"), "");
    assert_eq!(sanitize_name("report\u{202e}txt.exe"), "reporttxt.exe");
    assert_eq!(sanitize_name("notes.txt\x00evil"), "notes.txt");
    assert_eq!(sanitize_name("\"id_rsa\" \"known_hosts\""), "id_rsa known_hosts");
}

#[test]
fn test_uri_roundtrip_utf8_and_spaces() {
    let p = PathBuf::from("/tmp/My Folder/Привіт 2026.txt");
    let u = path_to_uri(&p);
    assert!(u.starts_with("file:///tmp/My%20Folder/"));
    assert_eq!(path_from_uri(&u), Some(p));
    assert_eq!(
        path_from_uri("file://localhost/tmp/ok.txt"),
        Some(PathBuf::from("/tmp/ok.txt"))
    );
    // Reject remote hosts and encoded NUL bytes
    assert_eq!(path_from_uri("file://evil.example/etc/passwd"), None);
    assert_eq!(path_from_uri("file:///tmp/bad%00.txt"), None);
}

#[test]
fn test_portal_sanitizers_and_sensitive_start_folder() {
    let _guard = crate::test_locale_guard("en");
    assert_eq!(sanitize_accept_label("_Cancel", DialogMode::Open), "Open");
    assert_eq!(sanitize_accept_label("Close", DialogMode::Save), "Save");
    assert_eq!(sanitize_accept_label("Dismiss", DialogMode::Open), "Open");
    assert_eq!(sanitize_accept_label("No", DialogMode::Open), "Open");
    assert_eq!(sanitize_accept_label("_Attach", DialogMode::Open), "Attach");

    assert!(is_sensitive_start_folder(Path::new("/etc")));
    assert!(is_sensitive_start_folder(Path::new("/proc/self")));
    assert!(is_sensitive_start_folder(Path::new("/sys/class")));
    assert!(is_sensitive_start_folder(Path::new("/dev")));
    let home = paths::home_dir();
    assert!(is_sensitive_start_folder(&home.join(".ssh")));
    assert!(is_sensitive_start_folder(&home.join(".gnupg")));
    assert!(is_sensitive_start_folder(&home.join(".config/autostart")));
    assert!(is_sensitive_start_folder(&home.join(".local/share/systemd")));
    assert!(!is_sensitive_start_folder(Path::new("/tmp")));
}

#[test]
fn case_fold_globs_get_a_clean_label_but_match_exactly_as_sent() {
    let _guard = crate::test_locale_guard("en");
    assert_eq!(display_glob("*.[pP][nN][gG]"), "*.png");
    assert_eq!(display_glob("*.[Pp][Nn][Gg]"), "*.png");
    assert_eq!(display_glob("*.[jJ][pP][eE][gG]"), "*.jpeg");
    assert_eq!(display_glob("*.[wW][eE][bB][pP]"), "*.webp");
    assert_eq!(display_glob("*.[mM]4[vV]"), "*.m4v");
    assert_eq!(display_glob("*.[тТ][xX][tT]"), "*.тxt");
    // Not single-letter case folds: kept as written
    assert_eq!(display_glob("*.[ab]"), "*.[ab]");
    assert_eq!(display_glob("*.[!xX]"), "*.[!xX]");
    assert_eq!(display_glob("*.[0-9]"), "*.[0-9]");
    assert_eq!(display_glob("*.[pp]"), "*.[pp]");
    assert_eq!(display_glob("*.[pP"), "*.[pP");
    assert_eq!(display_glob("*.[]"), "*.[]");
    assert_eq!(display_glob(""), "");
    assert_eq!(display_glob("*"), "*");

    // What a browser sends for "Add images or videos"
    let f = FileFilter::new(
        "Custom Files",
        vec![
            (0, "*.[pP][jJ][pP]".into()),
            (0, "*.[jJ][pP][eE][gG]".into()),
            (0, "*.[pP][nN][gG]".into()),
            (0, "*.png".into()),
            (0, "*.PNG".into()),
            (0, "*.[jJ][pP][gG]".into()),
        ],
    );
    assert_eq!(f.label(), "Custom Files (*.pjp;*.jpeg;*.png;*.jpg)");
    assert!(!f.label().contains('['));
    // Raw globs are untouched and still match any case
    assert!(f.globs.contains(&"*.[pP][nN][gG]".to_string()));
    assert!(f.matches("Snip_20261204_173243_59.PNG"));
    assert!(f.matches("photo.JpEg"));
    assert!(!f.matches("clip.mp4"));

    // More than 6 distinct display patterns still gets the "..." tail
    let many: Vec<(u32, String)> = ["a", "b", "c", "d", "e", "f", "g"]
        .iter()
        .map(|e| (0u32, format!("*.[{}{}]", e, e.to_uppercase())))
        .collect();
    let f = FileFilter::new("Many", many);
    assert_eq!(f.label(), "Many (*.a;*.b;*.c;*.d;*.e;*.f;...)");
    // Case duplicates collapse before the 6-item cut-off
    let dup = FileFilter::new(
        "Dup",
        vec![(0, "*.[tT][xX][tT]".into()), (0, "*.TXT".into()), (0, "*.Txt".into())],
    );
    assert_eq!(dup.label(), "Dup (*.txt)");
}

#[test]
fn test_filter_label_matches_and_ext() {
    let _guard = crate::test_locale_guard("en");
    let f_txt = FileFilter::new(
        "Text Documents",
        vec![(0, "*.txt".into()), (0, "*.md".into())],
    );
    assert_eq!(f_txt.label(), "Text Documents (*.txt;*.md)");
    assert!(f_txt.matches("notes.TXT"));
    assert!(f_txt.matches("README.md"));
    assert!(!f_txt.matches("photo.png"));
    assert_eq!(f_txt.default_ext(), ".txt");
    assert_eq!(with_ext("report", Some(&f_txt)), "report.txt");
    assert_eq!(with_ext("report.md", Some(&f_txt)), "report.md");
    assert_eq!(with_ext("archive.tar.gz", Some(&f_txt)), "archive.tar.gz");

    let f_md = FileFilter::new("Markdown", vec![(0, "*.md".into())]);
    assert_eq!(
        change_ext("notes.txt", Some(&f_txt), Some(&f_md)),
        "notes.md"
    );
    assert_eq!(change_ext("notes", Some(&f_txt), Some(&f_md)), "notes.md");
}

#[test]
fn test_format_and_split_names() {
    let names = vec!["a.txt".to_string(), "my file.md".to_string()];
    let formatted = format_names(&names);
    assert_eq!(formatted, "\"a.txt\" \"my file.md\"");
    assert_eq!(split_names(&formatted), names);
}

#[test]
fn test_interpret_modes() {
    let _guard = crate::test_locale_guard("en");
    let tmp = env::temp_dir().join(format!("thanksos-rust-lab-fdcore-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("sub")).unwrap();
    fs::write(tmp.join("exist.txt"), b"hi").unwrap();

    let flt = FileFilter::new("Text", vec![(0, "*.txt".into())]);
    assert_eq!(
        interpret("*.rs;*.txt", &tmp, DialogMode::Open, Some(&flt), false, true),
        InterpretAction::Filter(vec!["*.rs".into(), "*.txt".into()])
    );
    assert_eq!(
        interpret("sub", &tmp, DialogMode::Open, Some(&flt), false, true),
        InterpretAction::Navigate(tmp.join("sub"))
    );
    assert_eq!(
        interpret("exist.txt", &tmp, DialogMode::Open, Some(&flt), false, true),
        InterpretAction::Accept(vec![tmp.join("exist.txt")])
    );
    assert_eq!(
        interpret("exist", &tmp, DialogMode::Save, Some(&flt), false, true),
        InterpretAction::Replace(tmp.join("exist.txt"))
    );
    assert_eq!(
        interpret("brand_new", &tmp, DialogMode::Save, Some(&flt), false, true),
        InterpretAction::Accept(vec![tmp.join("brand_new.txt")])
    );
    assert_eq!(
        interpret("sub", &tmp, DialogMode::Folder, None, false, true),
        InterpretAction::Accept(vec![tmp.join("sub")])
    );

    // Typed and selected filenames beginning with '~' (e.g. backup/temp files) stay preserved
    // cleanly without breaking portal `sanitize_name("~root") == ""`.
    let tilde_file = tmp.join("~notes.txt");
    fs::write(&tilde_file, b"tilde").unwrap();
    assert_eq!(
        interpret("~notes.txt", &tmp, DialogMode::Open, None, false, true),
        InterpretAction::Accept(vec![tilde_file.clone()])
    );
    assert_eq!(
        interpret("~notes.txt", &tmp, DialogMode::Open, None, false, false),
        InterpretAction::Accept(vec![tilde_file.clone()])
    );
    assert_eq!(
        interpret("~new_draft", &tmp, DialogMode::Save, Some(&flt), false, true),
        InterpretAction::Accept(vec![tmp.join("~new_draft.txt")])
    );
    assert_eq!(
        interpret("~notes.txt", &tmp, DialogMode::Save, Some(&flt), false, false),
        InterpretAction::Replace(tilde_file)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn corrupt_or_hostile_settings_fall_back_to_safe_values() {
    let tmp = std::env::temp_dir().join(format!("thanksos-fd-settings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let st = DialogSettings {
        path: tmp.join("settings.json"),
    };
    // Missing file → defaults
    assert_eq!(st.saved_size(), (DEFAULT_W, DEFAULT_H));
    assert_eq!(st.idle_minutes(), 30);
    // Truncated / empty / binary garbage → defaults, never a panic
    for junk in [&b"{\"size\": [12"[..], b"", b"\xff\xfe\x00garbage", b"[]", b"null"] {
        fs::write(&st.path, junk).unwrap();
        assert_eq!(st.saved_size(), (DEFAULT_W, DEFAULT_H));
        assert_eq!(st.idle_minutes(), 30);
        assert_eq!(st.view(), "details");
        assert!(!st.save_collapsed());
        assert!(st.recent_names_for("app").is_empty());
    }
    // Wrong types / out-of-range numbers are clamped, not wrapped
    fs::write(
        &st.path,
        br#"{"size":[5000000000,-7],"idle_minutes":-5,"view":42,"save_collapsed":"yes","names":7}"#,
    )
    .unwrap();
    assert_eq!(st.saved_size(), (MAX_SIZE as i32, MIN_H));
    assert_eq!(st.idle_minutes(), 0);
    assert_eq!(st.view(), "details");
    assert!(!st.save_collapsed());
    assert!(st.recent_names_for("app").is_empty());
    fs::write(&st.path, br#"{"size":["wide",null],"idle_minutes":999999}"#).unwrap();
    assert_eq!(st.saved_size(), (DEFAULT_W, DEFAULT_H));
    assert_eq!(st.idle_minutes(), 1440);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sensitive_start_folder_blocks_keyrings_thanksos_and_cloud_creds() {
    let home = paths::home_dir();
    for rel in [
        ".ssh",
        ".gnupg",
        ".config/thanksos",
        ".config/thanksos/phonelink",
        ".local/share/keyrings",
        ".aws",
        ".kube",
    ] {
        assert!(
            is_sensitive_start_folder(&home.join(rel)),
            "expected sensitive folder: {rel}"
        );
    }
    assert!(is_sensitive_start_folder(Path::new("/etc/shadow")));
    assert!(!is_sensitive_start_folder(&home.join("Documents")));
}
