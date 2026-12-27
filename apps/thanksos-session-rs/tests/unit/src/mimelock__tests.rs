// Tests moved from src/mimelock.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;

fn locked() -> Map<String, Value> {
    json!({"text/html": "browser.desktop", "image/png": "viewer.desktop;second.desktop", "application/pdf": "gone.desktop"})
        .as_object()
        .unwrap()
        .clone()
}

fn there(id: &str) -> bool {
    id != "gone.desktop"
}

#[test]
fn only_overwritten_lines_change() {
    let text = "# mine\n[Added Associations]\ntext/html=evil.desktop;\n\n[Default Applications]\n\
                text/html=evil.desktop\nx-scheme-handler/new = new.desktop\nimage/png=viewer.desktop\n\
                application/pdf=other.desktop\n\n[Removed Associations]\ntext/html=old.desktop\n";
    let (now, types) = restore(text, &locked(), &there).unwrap();
    assert_eq!(now, text.replace("[Default Applications]\ntext/html=evil", "[Default Applications]\ntext/html=browser"));
    assert_eq!(types, ["text/html"]);
    assert!(restore(&now, &locked(), &there).is_none(), "nothing left to do");
}

#[test]
fn missing_entries_return_to_their_section() {
    let text = "[Default Applications]\ntext/plain=edit.desktop\n\n[Added Associations]\na/b=c.desktop\n";
    let (now, types) = restore(text, &locked(), &there).unwrap();
    assert_eq!(types.len(), 2);
    let (section, rest) = now.split_once("\n\n").unwrap();
    assert!(section.starts_with("[Default Applications]\ntext/plain=edit.desktop\n"));
    assert!(section.contains("text/html=browser.desktop") && section.contains("image/png=viewer.desktop;second.desktop"));
    assert_eq!(rest, "[Added Associations]\na/b=c.desktop\n");
    assert!(restore(&now, &locked(), &there).is_none());
    for empty in ["", "[Added Associations]\na/b=c.desktop\n", "[Default Applications]"] {
        let (now, _) = restore(empty, &locked(), &there).unwrap();
        assert!(now.starts_with(empty) && now.contains("[Default Applications]\n"), "{now}");
        assert!(restore(&now, &locked(), &there).is_none(), "{now}");
    }
}

#[test]
fn every_copy_of_an_overwritten_type_is_fixed() {
    let text = "[Default Applications]\ntext/html=a.desktop\nimage/png=viewer.desktop\ntext/html=b.desktop\n";
    let (now, types) = restore(text, &locked(), &there).unwrap();
    assert_eq!(now.matches("text/html=browser.desktop\n").count(), 2);
    assert_eq!(types, ["text/html"]);
}

#[test]
fn desktop_files_are_found_in_folders_too() {
    let base = std::env::temp_dir().join(format!("thanksos-mimelock-ids-{}", std::process::id()));
    fs::create_dir_all(base.join("applications/kde")).unwrap();
    fs::write(base.join("applications/a-b.desktop"), "").unwrap();
    fs::write(base.join("applications/kde/c.desktop"), "").unwrap();
    let dirs = [base.clone()];
    for (id, want) in [("a-b.desktop", true), ("kde-c.desktop", true), ("c.desktop", false), ("../a-b.desktop", false), ("", false)] {
        assert_eq!(installed_in(&dirs, id), want, "{id:?}");
    }
    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn checks_wait_notify_once_and_calm_down() {
    let base = std::env::temp_dir().join(format!("thanksos-mimelock-{}", std::process::id()));
    fs::create_dir_all(&base).unwrap();
    let (lock, list) = (base.join("lock.json"), base.join("mimeapps.list"));
    let hijacked = "[Default Applications]\ntext/html=evil.desktop\nimage/png=viewer.desktop\n";
    fs::write(&list, hijacked).unwrap();
    let mut m = MimeLock::default();
    let t = Instant::now();
    // No lock, off, broken: the file is left alone.
    assert_eq!(m.check(&lock, &list, &there, t), Ok(None));
    let write = |on: bool| fs::write(&lock, json!({"enabled": on, "associations": locked()}).to_string()).unwrap();
    write(false);
    assert_eq!(m.check(&lock, &list, &there, t), Ok(None));
    fs::write(&lock, "{").unwrap();
    assert!(m.check(&lock, &list, &there, t).is_err());
    assert_eq!(fs::read_to_string(&list).unwrap(), hijacked);

    write(true);
    for round in 0..BURST {
        fs::write(&list, hijacked).unwrap();
        m.due = None;
        m.schedule(t);
        m.schedule(t + SETTLE / 2);
        assert_eq!(m.deadline(), Some(t + SETTLE), "{round}");
        let r = m.check(&lock, &list, &there, t).unwrap().unwrap();
        assert_eq!((r.types, r.notify), (vec!["text/html".to_string()], round == 0));
        assert_eq!(m.check(&lock, &list, &there, t), Ok(None), "our own write is no hijack");
    }
    m.due = None;
    m.schedule(t);
    assert_eq!(m.deadline(), Some(t + CALM), "somebody fights back");
    m.due = None;
    m.schedule(t + CALM);
    assert_eq!(m.deadline(), Some(t + CALM + SETTLE));
    assert_eq!(m.tick(t), Ok(None), "not due");
    fs::remove_dir_all(&base).unwrap();
}
