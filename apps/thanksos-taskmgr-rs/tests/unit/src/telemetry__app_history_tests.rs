// Tests moved from src/telemetry.rs (module `app_history_tests`). Compiled only in test builds.
use super::*;

fn rec(name: &str, cpu: f64, seen: u64) -> AppHistEntry {
    AppHistEntry {
        name: name.into(),
        icon: String::new(),
        cpu_secs: cpu,
        net_bytes: 0.0,
        gpu_secs: 0.0,
        last_seen: seen,
    }
}

#[test]
fn test_app_history_key_normalizes_case_path_and_prefixes() {
    for raw in [
        "app:SampleGame.exe",
        "SampleGame.exe",
        "samplegame.exe",
        "SampleGame.exe@1000",
        "u1000:app:SampleGame.exe",
        "app:/home/user/Games/SampleGame/SampleGame.exe",
        "Z:\\Games\\SampleGame\\SampleGame.exe",
        "  app:SAMPLEGAME.EXE  ",
    ] {
        assert_eq!(app_history_key(raw), "samplegame.exe", "{raw}");
    }
    assert_eq!(app_history_key("svc:NetworkManager"), "svc:networkmanager");
    assert_eq!(app_history_key("app:WebBrowser"), "webbrowser");
    // `@` that is not a uid suffix and a `u…:` that is not a uid prefix are kept
    assert_eq!(app_history_key("app:user@host"), "user@host");
    assert_eq!(app_history_key("updater:x"), "updater:x");
    assert_ne!(app_history_key("app:WebBrowser"), app_history_key("app:MailClient"));
}

#[test]
fn test_app_history_dedupes_same_app_into_one_row() {
    let mut map = HashMap::new();
    merge_app_history_entry(&mut map, "app:SampleGame.exe", rec("SampleGame.exe", 10.0, 100));
    merge_app_history_entry(&mut map, "SampleGame.exe", rec("SampleGame.exe", 25.0, 50));
    merge_app_history_entry(&mut map, "Z:\\Games\\SampleGame.exe", AppHistEntry { icon: "game".into(), ..rec("SampleGame.exe", 1.0, 300) });
    merge_app_history_entry(&mut map, "app:WebBrowser", rec("WebBrowser", 3.0, 10));
    assert_eq!(map.len(), 2, "SampleGame.exe must collapse into a single App History row");
    let e = &map["samplegame.exe"];
    assert_eq!(e.cpu_secs, 25.0);
    assert_eq!(e.last_seen, 300);
    assert_eq!(e.icon, "game");
    assert_eq!(e.name, "SampleGame.exe");
}
