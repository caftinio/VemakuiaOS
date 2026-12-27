// Tests moved from src/openwith.rs (module `tests`). Compiled only in test builds.
use super::*;

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Self {
        let d = env::temp_dir().join(format!("thanksos-explorer-lock-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn lock(&self) -> PathBuf {
        self.0.join("default-apps-lock.json")
    }
    fn names(&self) -> Vec<String> {
        let rd = fs::read_dir(&self.0).unwrap();
        rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn content(enabled: bool) -> String {
    json!({
        "enabled": enabled,
        "notify": false,
        "associations": {"image/png": "viewer.desktop", "text/html": "browser.desktop"},
    })
    .to_string()
}

#[test]
fn enabled_lock_follows_the_choice() {
    let d = Dir::new("on");
    let lock = d.lock();
    fs::write(&lock, content(true)).unwrap();
    let app_of = |mime: &str| config::read(&lock)["associations"].get(mime).cloned();
    with_locked_choice(&lock, "new.desktop", "image/png", || {
        assert_eq!(app_of("image/png"), Some(json!("new.desktop")), "before the change itself");
        Ok(())
    })
    .unwrap();
    // A type that was not locked yet, with dots in its name.
    let odt = "application/vnd.oasis.opendocument.text";
    with_locked_choice(&lock, "office.desktop", odt, || Ok(())).unwrap();
    let want = json!({
        "enabled": true,
        "notify": false,
        "associations": {"image/png": "new.desktop", "text/html": "browser.desktop", odt: "office.desktop"},
    });
    assert_eq!(Value::Object(config::read(&lock)), want);

    // A failed change moves the lock back.
    let failed = with_locked_choice(&lock, "bad.desktop", "image/png", || Err("no".into()));
    assert_eq!(failed, Err("no".to_string()));
    let failed = with_locked_choice(&lock, "bad.desktop", "video/mp4", || Err("no".into()));
    assert!(failed.is_err());
    assert_eq!(Value::Object(config::read(&lock)), want);

    // Enabled without a list.
    fs::write(&lock, "{\"enabled\": true}").unwrap();
    with_locked_choice(&lock, "new.desktop", "image/png", || Ok(())).unwrap();
    assert_eq!(app_of("image/png"), Some(json!("new.desktop")));
}

#[test]
fn disabled_lock_is_not_touched() {
    let d = Dir::new("off");
    for text in [content(false), "{}".into(), "{\"enabled\": \"yes\"}".into(), "broken {".into()] {
        fs::write(d.lock(), &text).unwrap();
        let mut ran = false;
        with_locked_choice(&d.lock(), "new.desktop", "image/png", || {
            ran = true;
            Ok(())
        })
        .unwrap();
        assert!(ran);
        assert_eq!(fs::read_to_string(d.lock()).unwrap(), text);
        assert_eq!(d.names(), ["default-apps-lock.json"], "no helper files either");
    }
}

#[test]
fn missing_lock_is_not_created() {
    let d = Dir::new("none");
    let mut ran = false;
    with_locked_choice(&d.lock(), "new.desktop", "image/png", || {
        ran = true;
        Ok(())
    })
    .unwrap();
    assert!(ran && d.names().is_empty());
    let failed = with_locked_choice(&d.lock(), "new.desktop", "image/png", || Err("no".into()));
    assert_eq!(failed, Err("no".to_string()));
    assert!(d.names().is_empty());
}
