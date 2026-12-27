// Tests moved from src/default_lock.rs (module `tests`). Compiled only in test builds.
use super::*;

const LIST: &str = "[Added Associations]\ntext/plain=other.desktop;\n\n[Default Applications]\n\
                    # a note=x\ntext/html=browser.desktop\nimage/png=viewer.desktop;second.desktop;\nvideo/mp4=\n\
                    application/vnd.oasis.opendocument.text=office.desktop\n";

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-lock-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn locked(file: &Path, mime: &str) -> Value {
    config::read(file)["associations"].get(mime).cloned().unwrap_or(Value::Null)
}

#[test]
fn snapshot_takes_chosen_and_effective_defaults() {
    let d = dir("snap");
    let (lock, list) = (d.join("lock.json"), d.join("mimeapps.list"));
    fs::write(&list, LIST).unwrap();
    assert!(!locked_at(&lock));
    let gio = |m: &str| match m {
        "application/pdf" => Some("pdf.desktop".into()),
        "x-scheme-handler/mailto" => Some("mail.desktop".into()),
        "text/html" => Some("never asked".into()),
        _ => None,
    };
    assert_eq!(set_locked_at(&lock, &list, true, &gio).unwrap(), 5);
    assert!(locked_at(&lock));
    assert_eq!(config::read(&lock)["notify"], true);
    for (mime, app) in [
        ("text/html", "browser.desktop"),
        ("image/png", "viewer.desktop;second.desktop"),
        ("application/vnd.oasis.opendocument.text", "office.desktop"),
        ("application/pdf", "pdf.desktop"),
        ("x-scheme-handler/mailto", "mail.desktop"),
    ] {
        assert_eq!(locked(&lock, mime), app);
    }
    assert_eq!(locked(&lock, "text/plain"), Value::Null, "only added, not a default");
    // Off keeps the list, on again replaces it.
    set_locked_at(&lock, &list, false, &gio).unwrap();
    assert!(!locked_at(&lock) && locked(&lock, "text/html") == "browser.desktop");
    fs::write(&list, "[Default Applications]\ntext/html=new.desktop\n").unwrap();
    assert_eq!(set_locked_at(&lock, &list, true, &|_| None).unwrap(), 1);
    assert_eq!((locked(&lock, "text/html"), locked(&lock, "image/png")), (json!("new.desktop"), Value::Null));
    // Without a mimeapps.list only the effective defaults count.
    assert_eq!(set_locked_at(&lock, &d.join("none"), true, &gio).unwrap(), 3);
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn own_choices_move_the_lock_first_and_failures_move_it_back() {
    let d = dir("choice");
    let (lock, list) = (d.join("lock.json"), d.join("mimeapps.list"));
    fs::write(&list, LIST).unwrap();
    // Not locked: no file appears.
    with_choice_at(&lock, "x.desktop", &["text/html"], || Ok(())).unwrap();
    assert!(!lock.exists());
    set_locked_at(&lock, &list, true, &|_| None).unwrap();
    let types = ["text/html", "application/vnd.new.type"];
    with_choice_at(&lock, "x.desktop", &types, || {
        assert_eq!(locked(&lock, "text/html"), "x.desktop", "before the change itself");
        Ok(())
    })
    .unwrap();
    assert_eq!(locked(&lock, "application/vnd.new.type"), "x.desktop");
    let failed: Result<(), String> = with_choice_at(&lock, "y.desktop", &types, || Err("no".into()));
    assert_eq!(failed, Err("no".into()));
    assert_eq!(locked(&lock, "text/html"), "x.desktop");
    assert_eq!(locked(&lock, "image/png"), "viewer.desktop;second.desktop", "others stay");
    fs::remove_dir_all(&d).unwrap();
}
