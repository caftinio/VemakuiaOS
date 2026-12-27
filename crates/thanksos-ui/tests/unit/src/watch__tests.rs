// Tests moved from src/watch.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::Mutex;

// Tests in this module share process-wide env vars.
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn tmp_theme(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("thanksos-ui-watch-{}-{tag}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir.join("theme.json")
}

#[test]
fn detects_classic_modern_flip_and_per_app_override() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = tmp_theme("flip");
    fs::write(&path, r#"{"ui_style":"classic"}"#).unwrap();
    std::env::set_var("THANKSOS_SHELL_THEME_FILE", &path);
    std::env::remove_var("THANKSOS_SHELL_UI_STYLE");

    let mut w = StyleWatch::new("taskmgr");
    assert_eq!(w.style(), UiStyle::Classic);
    assert_eq!(w.poll(), WatchEvent::Unchanged);

    fs::write(&path, r##"{"ui_style":"modern","accent":"#ff0000"}"##).unwrap();
    assert_eq!(w.poll(), WatchEvent::StyleChanged(UiStyle::Modern));
    assert!(w.is_modern());

    fs::write(&path, r##"{"ui_style":"modern","accent":"#00ff00","apps":"light"}"##).unwrap();
    assert_eq!(w.poll(), WatchEvent::ThemeChanged);

    fs::write(&path, r#"{"ui_style":"modern","app_ui_styles":{"taskmgr":"classic"}}"#).unwrap();
    assert_eq!(w.poll(), WatchEvent::StyleChanged(UiStyle::Classic));
    assert!(w.poll() == WatchEvent::Unchanged);

    std::env::remove_var("THANKSOS_SHELL_THEME_FILE");
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn events_report_repaint() {
    assert!(!WatchEvent::Unchanged.needs_repaint());
    assert!(WatchEvent::ThemeChanged.needs_repaint());
    assert!(WatchEvent::StyleChanged(UiStyle::Modern).needs_repaint());
}
