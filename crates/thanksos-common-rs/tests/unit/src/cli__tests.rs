// Tests moved from src/cli.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_embed_hello_line_format_and_write() {
    let line = embed_hello_line(0x1c0_0003, 4242, "thanksos-devmgr", EmbedCaps::default());
    let (verb, rest) = line.split_once(' ').unwrap();
    assert_eq!(verb, "EMBED");
    let v: Value = serde_json::from_str(rest).unwrap();
    assert_eq!(v["proto"], json!(1));
    assert_eq!(v["wid"], json!(0x1c0_0003));
    assert_eq!(v["pid"], json!(4242));
    assert_eq!(v["app"], json!("thanksos-devmgr"));
    assert_eq!((v["pane"].as_bool(), v["tree"].as_bool(), v["toolbar"].as_bool()), (Some(false), Some(false), Some(false)));
    assert!(!line.contains('\n'));

    let mut buf = Vec::new();
    write_embed_hello(&mut buf, 77, "thanksos-eventviewer", EmbedCaps { toolbar: true, ..Default::default() }).unwrap();
    let out = String::from_utf8(buf).unwrap();
    assert!(out.starts_with("EMBED {") && out.ends_with("}\n") && out.lines().count() == 1);
    let v: Value = serde_json::from_str(out.trim().strip_prefix("EMBED ").unwrap()).unwrap();
    assert_eq!(v["wid"], json!(77));
    assert_eq!(v["pid"], json!(std::process::id()));
    assert_eq!(v["toolbar"], json!(true));
}
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn sample_keys() -> KeyTable {
    let mut t = KeyTable::new();
    t.insert("enabled", KeySpec::bool(true, "show panel"));
    t.insert("step", KeySpec::int(2, 1, 20, "volume step"));
    t.insert(
        "position",
        KeySpec::word("top-left", &["top-left", "top-right"], "corner"),
    );
    t
}

#[test]
fn test_key_parsing_and_effective() {
    let t = sample_keys();
    assert_eq!(t.parse("enabled", &json!("off")).unwrap(), json!(false));
    assert_eq!(t.parse("step", &json!("5")).unwrap(), json!(5));
    assert!(t.parse("step", &json!("99")).is_err());
    assert_eq!(t.parse("position", &json!("TOP-RIGHT")).unwrap(), json!("top-right"));
    assert!(t.parse("unknown", &json!("1")).is_err());

    let mut stored = Map::new();
    stored.insert("step".into(), json!(999)); // out of range -> default 2
    stored.insert("enabled".into(), json!(false));
    let eff = t.effective(&stored);
    assert_eq!(eff.get("step"), Some(&json!(2)));
    assert_eq!(eff.get("enabled"), Some(&json!(false)));
    assert_eq!(eff.get("position"), Some(&json!("top-left")));
}

#[test]
fn test_offline_hooks_status_get_set_keys() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-cli-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("config.json");
    let t = sample_keys();

    let mut out = Vec::new();
    let mut err = Vec::new();
    let rc = run_hooks(
        &["--set".into(), "step=5".into(), "enabled=off".into()],
        "test-app",
        &t,
        None,
        &cfg,
        true,
        Map::new,
        || None,
        &mut out,
        &mut err,
    );
    assert_eq!(rc, Some(OK));

    out.clear();
    let rc = run_hooks(
        &["--get".into(), "step".into()],
        "test-app",
        &t,
        None,
        &cfg,
        true,
        Map::new,
        || None,
        &mut out,
        &mut err,
    );
    assert_eq!(rc, Some(OK));
    assert_eq!(String::from_utf8(out).unwrap().trim(), "5");

    let mut out = Vec::new();
    let rc = run_hooks(
        &["--keys".into(), "--json".into()],
        "test-app",
        &t,
        None,
        &cfg,
        true,
        Map::new,
        || None,
        &mut out,
        &mut err,
    );
    assert_eq!(rc, Some(OK));
    let schema: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(schema["step"]["min"], json!(1));
    assert_eq!(schema["step"]["max"], json!(20));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_serve_hook_protocol() {
    let t = sample_keys();
    let data = std::cell::RefCell::new(Map::new());
    let reply = serve_hook(
        "SET step \"7\"",
        &t,
        || data.borrow().clone(),
        |k, v| {
            data.borrow_mut().insert(k.to_string(), v);
            Ok(())
        },
        Map::new,
    )
    .unwrap();
    assert_eq!(reply, "OK 7");

    let st_reply = serve_hook(
        "STATUS",
        &t,
        || data.borrow().clone(),
        |_, _| Ok(()),
        || {
            let mut m = Map::new();
            m.insert("visible".into(), json!(false));
            m
        },
    )
    .unwrap();
    let v: Value = serde_json::from_str(&st_reply).unwrap();
    assert_eq!(v["running"], json!(true));
    assert_eq!(v["visible"], json!(false));
    assert_eq!(v["settings"]["step"], json!(7));
}
