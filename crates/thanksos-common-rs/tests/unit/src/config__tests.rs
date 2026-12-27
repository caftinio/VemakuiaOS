// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-rust-lab-cfg-test-{}-{}-{}",
        name,
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_atomic_write_and_merge_preserves_siblings() {
    let dir = temp_dir("merge");
    let path = dir.join("config.json");

    let mut initial = Map::new();
    initial.insert("enabled".into(), json!(true));
    initial.insert("step".into(), json!(2));
    atomic_write_json(&path, &initial).unwrap();

    let mut patch = Map::new();
    patch.insert("step".into(), json!(5));
    patch.insert("nested.value".into(), json!("ok"));
    let merged = merge_write(&path, &patch, &[], false).unwrap();

    assert_eq!(merged.get("enabled"), Some(&json!(true)));
    assert_eq!(merged.get("step"), Some(&json!(5)));
    assert_eq!(get_in(&merged, "nested.value"), Some(&json!("ok")));

    let reread = read_checked(&path).unwrap();
    assert_eq!(reread, merged);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_file_resilience_and_lastgood() {
    let dir = temp_dir("corrupt");
    let path = dir.join("config.json");

    let mut defaults = Map::new();
    defaults.insert("timeout".into(), json!(3000));
    defaults.insert("step".into(), json!(2));

    let mut first = Map::new();
    first.insert("step".into(), json!(4));
    atomic_write_json(&path, &first).unwrap();

    let mut store = ConfigStore::new(path.clone(), defaults.clone());
    assert_eq!(store.data.get("step"), Some(&json!(4)));
    assert_eq!(store.data.get("timeout"), Some(&json!(3000)));
    assert!(store.last_error.is_none());

    // Corrupt the file on disk.
    fs::write(&path, "{ not valid json !!!").unwrap();
    assert!(store.changed_on_disk());
    store.load();
    assert!(store.last_error.is_some());
    // Last good settings stay in force.
    assert_eq!(store.data.get("step"), Some(&json!(4)));

    // A brand-new ConfigStore instance recovers from `.lastgood` across restarts.
    let store2 = ConfigStore::new(path.clone(), defaults);
    assert!(store2.last_error.is_some());
    assert_eq!(store2.data.get("step"), Some(&json!(4)));

    // merge_write refuses to clobber broken file when replace_broken=false.
    let mut patch = Map::new();
    patch.insert("step".into(), json!(6));
    assert!(merge_write(&path, &patch, &[], false).is_err());

    // With replace_broken=true, backs up to `.broken` and writes clean file.
    let replaced = merge_write(&path, &patch, &[], true).unwrap();
    assert_eq!(replaced.get("step"), Some(&json!(6)));
    assert!(PathBuf::from(format!("{}.broken", path.display())).exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lastgood_0600_nofollow_and_new_dir_0700() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("sec");
    let nested_cfg = dir.join("sub").join("config.json");
    let mut defaults = Map::new();
    defaults.insert("k".into(), json!("default"));

    let mut init = Map::new();
    init.insert("k".into(), json!("user"));
    atomic_write_json(&nested_cfg, &init).unwrap();

    let sub_mode = fs::symlink_metadata(dir.join("sub"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(sub_mode, 0o700);

    let _store = ConfigStore::new(nested_cfg.clone(), defaults.clone());
    let lg = PathBuf::from(format!("{}.lastgood", nested_cfg.display()));
    let lg_mode = fs::symlink_metadata(&lg).unwrap().permissions().mode() & 0o777;
    assert_eq!(lg_mode, 0o600);

    // If `.lastgood` is replaced by a symlink, recovery must refuse to follow it.
    fs::remove_file(&lg).unwrap();
    let decoy = dir.join("decoy.json");
    fs::write(&decoy, "{\"k\":\"decoy\"}\n").unwrap();
    symlink(&decoy, &lg).unwrap();
    fs::write(&nested_cfg, "{ broken").unwrap();
    let store2 = ConfigStore::new(nested_cfg.clone(), defaults);
    assert_eq!(store2.data.get("k"), Some(&json!("default")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_atomic_write_private_enforces_0600_and_refuses_symlinks() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("private");
    let path = dir.join("nested").join("secret.json");
    atomic_write_private(&path, "{\"token\":\"a\"}\n").unwrap();
    let mode = fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let dir_mode = fs::symlink_metadata(dir.join("nested"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700);

    // Even if permissions were loosened on disk, atomic_write_private restores 0600.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    atomic_write_private(&path, "{\"token\":\"b\"}\n").unwrap();
    let mode2 = fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode2, 0o600);

    // Symlink target is refused and the pointed-to file stays untouched.
    let victim = dir.join("victim.txt");
    fs::write(&victim, "keep").unwrap();
    let link = dir.join("link.json");
    symlink(&victim, &link).unwrap();
    assert!(atomic_write_private(&link, "overwrite").is_err());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");

    let _ = fs::remove_dir_all(&dir);
}
