// Tests moved from src/usage.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_usage_boost_and_picks() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-usage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("usage.json");

    let mut u = UsageStore::load(path.clone());
    u.opened("file:/tmp/report.txt", "report.txt", "rep");
    let now = now_secs();
    assert!(u.boost("file:/tmp/report.txt", now) > 5.0);
    assert!(u.pick_boost("re", "file:/tmp/report.txt", now) > 35.0);
    assert_eq!(u.recent_searches(5), vec!["rep".to_string()]);

    // Persists across reload
    let u2 = UsageStore::load(path);
    assert!(u2.boost("file:/tmp/report.txt", now) > 5.0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_usage_corrupt_file_and_hostile_ipc_inputs() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-usage-bad-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("usage.json");

    // Truncated / wrong-typed JSON is moved aside and the store starts empty.
    for bad in ["{\"use_map\": {\"a\": ", "[]", "{\"use_map\": 5}", "\u{0}"] {
        fs::write(&path, bad).unwrap();
        let u = UsageStore::load(path.clone());
        assert_eq!(u.boost("a", now_secs()), 0.0);
        assert!(dir.join("usage.json.broken").is_file());
    }

    let mut u = UsageStore::load(path.clone());
    u.opened("", "empty", "q");
    u.opened(&"k".repeat(MAX_KEY_BYTES + 1), "huge", "q");
    assert!(u.top("", 10).is_empty());
    u.opened("app:x", &"n".repeat(10_000), "q");
    assert_eq!(u.data.use_map["app:x"].name.chars().count(), MAX_NAME_CHARS);

    // The search list stays bounded while resident.
    for i in 0..(MAX_SEARCHES * 2 + 5) {
        u.opened("app:x", "x", &format!("query {i}"));
    }
    assert!(u.data.searches.len() <= MAX_SEARCHES * 2);

    let _ = fs::remove_dir_all(&dir);
}
