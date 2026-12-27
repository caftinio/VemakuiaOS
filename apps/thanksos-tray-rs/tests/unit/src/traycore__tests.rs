// Tests moved from src/traycore.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_taskbar_status_m79_defaults_and_xembed() {
    let omitted = json!({
        "items": ["start", "tasks", "tray", "clock"],
        "available": ["tray", "clock"],
        "tray": {
            "cfg_order": ["a"],
            "cfg_shown": ["a"],
            "shown": ["a"],
            "hidden": []
        }
    });
    let st = parse_taskbar_status_json(&omitted).unwrap();
    assert!(!st.hide_new, "M-79: omitted new_icons defaults to bar");

    let overflow = json!({
        "items": ["start", "tasks", "tray", "volume", "clock"],
        "available": ["tray", "volume", "clock"],
        "tray": {
            "cfg_order": ["watch-stand-in"],
            "cfg_shown": ["watch-stand-in"],
            "new_icons": "overflow",
            "shown": ["watch-stand-in", "old-icon"],
            "hidden": [],
            "xembed": {
                "host": true,
                "icons": [
                    {"id": "watch-stand-in", "title": "Watch"},
                    {"id": "old-icon", "title": "Old icon"}
                ]
            }
        }
    });
    let st2 = parse_taskbar_status_json(&overflow).unwrap();
    assert!(st2.hide_new);
    assert_eq!(st2.running, vec!["watch-stand-in", "old-icon"]);
    assert_eq!(st2.xembed.get("old-icon").map(String::as_str), Some("Old icon"));
    assert_eq!(st2.extra, vec!["bar:volume", "bar:clock"]);

    let mut cfg = TrayConfig::default();
    cfg.apps.insert(
        "watch-stand-in".into(),
        AppRecord {
            title: Some("watch-stand-in".into()),
            exe: Some("/bin/true".into()),
            first_seen: 1,
            last_seen: 1,
            ..Default::default()
        },
    );
    let (apps, sysi) = collect(Some(&st2), &HashMap::new(), &cfg);
    let r = apps.iter().find(|a| a.id == "watch-stand-in").unwrap();
    assert!(r.running);
    let o = apps.iter().find(|a| a.id == "old-icon").unwrap();
    assert!(o.running);
    assert_eq!(o.title, "Old icon");
    assert_eq!(o.sub, "old-style tray icon");
    assert_eq!(sysi.len(), TASKBAR_SYSTEM_ICONS.len());
}

#[test]
fn test_choice_and_write_builders() {
    let bar = json!({
        "items": ["start", "tasks", "tray", "volume", "clock", "peek"],
        "available": ["tasks", "tray", "network", "volume", "clock"],
        "tray": {
            "cfg_order": ["alpha", "beta"],
            "cfg_shown": ["alpha"],
            "new_icons": "overflow",
            "shown": ["alpha"],
            "hidden": ["beta"]
        }
    });
    let st = parse_taskbar_status_json(&bar).unwrap();
    assert_eq!(choice_of(Some(&st), "alpha", false), Choice::Show);
    assert_eq!(choice_of(Some(&st), "beta", false), Choice::Notify);
    assert_eq!(choice_of(Some(&st), "bar:volume", true), Choice::Show);
    assert_eq!(choice_of(Some(&st), "bar:network", true), Choice::Off);

    // Move alpha to overflow
    let req = set_choice(&st, "alpha", Choice::Notify, false);
    let payload = build_taskbar_tray_set(&st, &req).unwrap();
    assert_eq!(payload["shown"], json!([]));
    assert_eq!(payload["order"], json!(["alpha", "beta"]));

    // Turn network on -> inserted before volume
    let sys_req = set_choice(&st, "bar:network", Choice::Show, true);
    let items = build_taskbar_items_set(&st, sys_req.extra.as_ref().unwrap()).unwrap();
    assert_eq!(
        items,
        vec!["start", "tasks", "tray", "network", "volume", "clock", "peek"]
    );
}

#[test]
fn test_best_sni_pixmap_and_split_entry() {
    assert_eq!(split_entry(":1.42/org/ayatana/item"), (":1.42", "/org/ayatana/item".into()));
    assert_eq!(split_entry(":1.42"), (":1.42", "/StatusNotifierItem".into()));

    // Prefer 64 over 32 and 128
    let p32 = (32, 32, vec![255u8; 32 * 32 * 4]);
    let p64 = (64, 64, [255u8, 10, 20, 30].repeat(64 * 64));
    let p128 = (128, 128, vec![255u8; 128 * 128 * 4]);
    let best = best_sni_pixmap(&[p32, p128, p64], 64).unwrap();
    assert_eq!((best.w, best.h), (64, 64));
    // ARGB -> RGBA
    assert_eq!(&best.rgba[0..4], &[10, 20, 30, 255]);
}

fn scratch_dir(tag: &str) -> PathBuf {
    let d = env::temp_dir().join(format!("thanksos-tray-test-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_chaos_config_corrupt_truncated_empty_wrong_types() {
    let d = scratch_dir("cfg");
    let p = d.join("config.json");
    // Missing file
    assert!(load_config_from(&p).apps.is_empty());
    for body in [
        "",
        "{",
        "{\"apps\": {\"a\": {\"first_seen\": 1",
        "null",
        "[]",
        "{\"apps\": 5}",
        "{\"apps\": {\"a\": {\"first_seen\": -3}}}",
        "{\"apps\": {\"a\": {\"title\": 7}}}",
    ] {
        fs::write(&p, body).unwrap();
        assert!(load_config_from(&p).apps.is_empty(), "body {body:?}");
    }
    // Invalid UTF-8 bytes
    fs::write(&p, [0xff, 0xfe, b'{', 0x80]).unwrap();
    assert!(load_config_from(&p).apps.is_empty());
    // Unknown keys are ignored, known ones survive
    fs::write(&p, "{\"apps\": {\"x\": {\"title\": \"X\", \"bogus\": [1]}}, \"more\": 1}").unwrap();
    assert_eq!(load_config_from(&p).apps["x"].title.as_deref(), Some("X"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn test_save_config_creates_dirs_round_trips_and_cleans_tmp_on_failure() {
    let d = scratch_dir("save");
    let p = d.join("deep").join("nested").join("config.json");
    let mut cfg = TrayConfig::default();
    cfg.apps.insert(
        "\u{0456}d-\u{0457}".into(),
        AppRecord {
            title: Some("\u{0422}\u{0435}\u{0441}\u{0442} \"q\"".into()),
            ..Default::default()
        },
    );
    save_config_to(&p, &cfg).unwrap();
    let back = load_config_from(&p);
    assert_eq!(back.apps.len(), 1);
    // Target path is a directory -> rename fails -> no tmp file may be left behind
    let blocked = d.join("blocked.json");
    fs::create_dir_all(&blocked).unwrap();
    assert!(save_config_to(&blocked, &cfg).is_err());
    let leftovers: Vec<_> = fs::read_dir(&d)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "tmp file left: {leftovers:?}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn test_chaos_taskbar_status_malformed_json() {
    assert!(parse_taskbar_status_json(&json!(null)).is_err());
    assert!(parse_taskbar_status_json(&json!({"tray": 3})).is_err());
    assert!(parse_taskbar_status_json(&json!({"tray": {}})).is_err());
    // Wrong element types are skipped, never panic
    let st = parse_taskbar_status_json(&json!({
        "items": [1, null, "clock", {"x": 1}],
        "available": "nope",
        "tray": {
            "cfg_order": [1, "a", null],
            "cfg_shown": "a",
            "shown": {"a": 1},
            "hidden": [true],
            "new_icons": 5,
            "xembed": {"icons": [{"title": "no id"}, {"id": 3}, {"id": "ok"}]}
        }
    }))
    .unwrap();
    assert_eq!(st.known, vec!["a"]);
    assert!(st.shown.is_empty());
    assert_eq!(st.hidden, vec!["a"]);
    assert!(!st.hide_new);
    assert_eq!(st.extra, vec!["bar:clock"]);
    assert_eq!(st.xembed.get("ok").map(String::as_str), Some("ok"));
    assert_eq!(st.available.len(), TASKBAR_ORDER.len());
    // collect() on this half-broken state with an empty config stays well-formed
    let (apps, sysi) = collect(Some(&st), &HashMap::new(), &TrayConfig::default());
    assert!(apps.iter().any(|a| a.id == "a"));
    assert_eq!(sysi.len(), TASKBAR_SYSTEM_ICONS.len());
    let (apps0, sysi0) = collect(None, &HashMap::new(), &TrayConfig::default());
    assert!(apps0.is_empty());
    assert!(sysi0.iter().all(|s| s.choice == Choice::Auto));
}

#[test]
fn test_hostile_sni_pixmaps_rejected() {
    // Negative / zero / oversized / truncated buffers -> None, never panic or huge allocs
    assert!(best_sni_pixmap(&[], 64).is_none());
    assert!(best_sni_pixmap(&[(-1, 4, vec![0; 64])], 64).is_none());
    assert!(best_sni_pixmap(&[(0, 0, vec![])], 64).is_none());
    assert!(best_sni_pixmap(&[(4, 4, vec![0; 10])], 64).is_none());
    assert!(best_sni_pixmap(&[(i32::MAX, i32::MAX, vec![0; 16])], 64).is_none());
    assert!(best_sni_pixmap(&[(MAX_SNI_PIXMAP_SIDE + 1, 1, vec![0; 8 * 1024])], 64).is_none());
    // Extreme `want` must not overflow the score
    let ok = best_sni_pixmap(&[(2, 2, vec![255; 16])], i32::MIN).unwrap();
    assert_eq!((ok.w, ok.h), (2, 2));
    // Longer-than-needed buffer is trimmed to w*h*4
    let ok2 = best_sni_pixmap(&[(1, 1, vec![9; 40])], 1).unwrap();
    assert_eq!(ok2.rgba.len(), 4);
}

#[test]
fn test_thread_name_never_panics_on_hostile_keys() {
    assert_eq!(thread_name_for("state"), "tray-state");
    assert_eq!(thread_name_for(":1.42/StatusNotifierItem"), "tray-:1.42/Stat");
    // Multi-byte char straddling the old 10-byte cut + interior NUL
    let hostile = "\u{0491}\u{0491}\u{0491}\u{0491}\u{0491}x\0y\u{1F600}";
    let n = thread_name_for(hostile);
    assert!(n.is_ascii() && !n.contains('\0'));
    assert!(thread::Builder::new().name(n).spawn(|| ()).unwrap().join().is_ok());
    assert_eq!(thread_name_for(""), "tray-");
}

#[test]
fn test_next_plugin_id_overflow_safe() {
    let mut m = HashMap::new();
    assert_eq!(next_plugin_id(&m), Some(1));
    m.insert(-5, "x".into());
    assert_eq!(next_plugin_id(&m), Some(1));
    m.insert(41, "systray".into());
    assert_eq!(next_plugin_id(&m), Some(42));
    m.insert(i32::MAX, "corrupt".into());
    assert_eq!(next_plugin_id(&m), None);
}

#[test]
fn test_chaos_systemd_unescape_cgroup_and_desktop_parsing() {
    // Truncated / invalid escapes are kept literally
    assert_eq!(unescape_systemd("a\\x"), "a\\x");
    assert_eq!(unescape_systemd("a\\x2"), "a\\x2");
    assert_eq!(unescape_systemd("a\\xzz"), "a\\xzz");
    assert_eq!(unescape_systemd("\\xff"), "\u{FFFD}");
    assert_eq!(parse_cgroup_app_id(""), None);
    assert_eq!(parse_cgroup_app_id("garbage\n0::/\n0::/app-.service"), None);
    assert_eq!(parse_cgroup_app_id("0::/app-x-.scope"), None);
    assert!(!safe_id(""));
    assert!(!safe_id(".hidden"));
    assert!(!safe_id("\u{0491}"));
    assert!(!safe_id(&"a".repeat(201)));
    assert!(find_desktop("../../etc/passwd").is_none());
    assert!(desktop_icon_for("a/b").is_none());

    let d = scratch_dir("desk");
    let p = d.join("x.desktop");
    fs::write(&p, b"[Desktop Entry]\nName=Ok\nExec=\xff\xfe\n").unwrap();
    assert!(read_desktop(&p).is_empty(), "invalid UTF-8 file reads as empty");
    fs::write(
        &p,
        "junk=1\n[Desktop Entry]\nName = A\nName=B\nIcon=\nnoequals\n[Desktop Action x]\nName=C\n",
    )
    .unwrap();
    let de = read_desktop(&p);
    assert_eq!(de.get("Name").map(String::as_str), Some("A"));
    assert_eq!(de.get("Icon").map(String::as_str), Some(""));
    assert!(!de.contains_key("junk"));
    assert!(read_desktop(&d.join("missing.desktop")).is_empty());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn test_set_choice_and_optimistic_apply_edge_cases() {
    let st = parse_taskbar_status_json(&json!({
        "items": [], "tray": {"cfg_order": [], "cfg_shown": []}
    }))
    .unwrap();
    // Unknown id -> Auto is a no-op request
    assert!(set_choice(&st, "nobody", Choice::Auto, false).is_empty());
    assert!(set_choice(&st, "bar:volume", Choice::Off, true).is_empty());
    let req = set_choice(&st, "new", Choice::Show, false);
    let mut st2 = st.clone();
    apply_optimistic(&mut st2, &req);
    assert_eq!(st2.shown, vec!["new"]);
    // Empty items list -> system icon inserted at position 0, no panic
    let items = build_taskbar_items_set(&st, &["bar:clock".into()]).unwrap();
    assert_eq!(items, vec!["clock"]);
    assert!(build_taskbar_tray_set(&st, &TrayWriteReq::default()).is_none());
}

#[test]
fn test_cgroup_parsing_and_safe_id() {
    assert_eq!(
        parse_cgroup_app_id("0::/user.slice/app-org.foo\\x2dbar@123.service\n").as_deref(),
        Some("org.foo-bar")
    );
    assert_eq!(
        parse_cgroup_app_id("0::/user.slice/app-firefox-abcdef12.scope\n").as_deref(),
        Some("firefox")
    );
    assert!(safe_id("thanksos-eventviewer"));
    assert!(!safe_id("../etc/passwd"));
    assert!(!safe_id("has space"));
}
