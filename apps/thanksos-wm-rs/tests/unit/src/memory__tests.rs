// Tests moved from src/memory.rs (module `tests`). Compiled only in test builds.
use super::*;

const E: Extents = Extents { left: 2, right: 2, top: 62, bottom: 2 };

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-memory-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn class_names_are_normalised() {
    assert_eq!(key("Editor", "editor", "", true).as_deref(), Some("editor"));
    assert_eq!(key(" page_1 ", "Viewer", "", true).as_deref(), Some("page_1.viewer"));
    assert_eq!(key("", "Viewer\n", "", false).as_deref(), Some("viewer#bare"));
    assert_eq!(key(" ", "", "", true), None);
    // The role tells a program's main window from its pop-ups.
    assert_eq!(key("browser", "Browser", "browser", true).as_deref(), Some("browser@browser"));
    assert_eq!(key("browser", "Browser", " Pop-Up ", false).as_deref(), Some("browser@pop-up#bare"));
    assert_eq!(key(&"x".repeat(500), "", "", true), None);
}

#[test]
fn roles_new_for_every_window_are_left_out_of_the_key() {
    for role in [
        "terminal-window-5b7c2a1e-0c39-4b6a-9b1a-3e2f1d0c9b8a",
        "5B7C2A1E",
        "term-1733829142",
        "dialog_20261209",
        "win-0x3a00007",
        "w4f2a9c1d7",
    ] {
        assert!(volatile_role(role), "{role}");
        assert_eq!(key("term", "Term", role, true).as_deref(), Some("term"), "{role}");
    }
    for role in ["browser", "pop-up", "MainWindow#1", "image-window-12", "preferences", "3pane", "deadbeef", "2048"] {
        assert!(!volatile_role(role), "{role}");
    }
    assert_eq!(key("img", "Img", "image-window-12", true).as_deref(), Some("img@image-window-12"));
}

#[test]
fn a_role_without_an_entry_of_its_own_falls_back_to_the_program() {
    let dir = scratch("fallback");
    let mut m = Memory::load(dir.join("window-memory.json"));
    let main = Rect::new(100, 100, 1200, 800);
    let popup = Rect::new(300, 300, 500, 400);
    m.remember(&key("browser", "Browser", "", true).unwrap(), main, Instant::now());
    assert_eq!(lookup_keys("browser", "Browser", "pop-up", true), ["browser@pop-up", "browser"]);
    assert_eq!(lookup_keys("browser", "Browser", "", true), ["browser"]);
    assert_eq!(m.recall(&lookup_keys("browser", "Browser", "pop-up", true)), Some(main), "fallback");
    m.remember(&key("browser", "Browser", "pop-up", true).unwrap(), popup, Instant::now());
    assert_eq!(m.recall(&lookup_keys("browser", "Browser", "pop-up", true)), Some(popup), "own entry first");
    assert_eq!(m.recall(&lookup_keys("browser", "Browser", "", true)), Some(main));
    assert_eq!(m.recall(&lookup_keys("other", "Other", "pop-up", true)), None);
    // Volatile roles share the program's entry instead of filling the list.
    for i in 0..200 {
        let role = format!("term-{}", 1_733_829_142 + i);
        m.remember(&key("term", "Term", &role, true).unwrap(), Rect::new(i, 0, 640, 480), Instant::now());
    }
    assert_eq!(m.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn survives_a_restart_and_is_written_late_and_once() {
    let dir = scratch("roundtrip");
    let file = dir.join("window-memory.json");
    let t0 = Instant::now();
    let mut m = Memory::load(file.clone());
    assert!(m.is_empty() && m.due().is_none());
    m.remember("editor", Rect::new(100, 200, 800, 600), t0);
    let due = m.due().unwrap();
    m.remember("editor", Rect::new(-50, 210, 810, 610), t0 + Duration::from_millis(300));
    assert_eq!(m.due(), Some(due), "a steady stream of changes cannot postpone the write for ever");
    m.save_if_due(t0);
    assert!(!file.exists(), "debounced");
    m.save_if_due(due);
    assert!(m.due().is_none());
    let mut again = Memory::load(file);
    assert_eq!(again.get("editor"), Some(Rect::new(-50, 210, 810, 610)));
    again.remember("editor", Rect::new(-50, 210, 810, 610), t0);
    assert!(again.due().is_none(), "nothing changed, nothing to write");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bounded_and_the_oldest_go_first() {
    let dir = scratch("bound");
    let file = dir.join("window-memory.json");
    let mut m = Memory::load(file.clone());
    for i in 0..MAX_ENTRIES as i32 + 40 {
        m.remember(&format!("app{i}"), Rect::new(i, 0, 300, 300), Instant::now());
    }
    assert_eq!(m.len(), MAX_ENTRIES);
    assert!(m.get("app39").is_none() && m.get("app40").is_some());
    m.flush();
    assert_eq!(Memory::load(file).len(), MAX_ENTRIES);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn damaged_files_are_survived() {
    let dir = scratch("broken");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("window-memory.json");
    std::fs::write(&file, "{ nope").unwrap();
    assert!(Memory::load(file.clone()).is_empty());
    let text = r#"{"windows":{"a":{"x":1,"y":2,"w":0,"h":5},"b":{"x":1,"y":2,"w":99999999999,"h":5},
        "c":7,"d":{"x":1,"y":2,"w":300,"h":400}}}"#;
    std::fs::write(&file, text).unwrap();
    let m = Memory::load(file);
    assert_eq!((m.len(), m.get("d")), (1, Some(Rect::new(1, 2, 300, 400))));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tiny_entries_from_older_versions_are_dropped_on_load() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-mem-purge-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("window-memory.json");
    std::fs::write(
        &file,
        r#"{"windows": {"launcher_helper#bare": {"x": 124, "y": 124, "w": 1, "h": 1, "used": 3},
            "launcher#bare": {"x": 0, "y": 0, "w": 480, "h": 76, "used": 4},
            "editor": {"x": 10, "y": 20, "w": 1200, "h": 800, "used": 5}}}"#,
    )
    .unwrap();
    let m = Memory::load(file.clone());
    assert_eq!(m.len(), 1);
    assert_eq!(m.get("editor"), Some(Rect::new(10, 20, 1200, 800)));
    assert!(m.due().is_some(), "the cleaned file is written back");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remembered_geometry_is_clamped_into_the_workarea() {
    let wa = Rect::new(1920, 0, 1920, 1040);
    let inside = |r: Rect| {
        let (w, h) = E.outer_size(r.w, r.h);
        Rect::new(r.x, r.y, w, h).overlap(wa) == i64::from(w) * i64::from(h)
    };
    let keep = Rect::new(2000, 100, 800, 600);
    assert_eq!(fit(keep, E, wa), keep);
    assert_eq!(fit(Rect::new(3700, 900, 800, 600), E, wa), Rect::new(3036, 376, 800, 600));
    for r in [
        Rect::new(-5000, -5000, 300, 200), Rect::new(9000, 9000, 300, 200),
        Rect::new(1900, -40, 5000, 5000), Rect::new(3839, 1039, 1916, 976),
    ] {
        assert!(inside(fit(r, E, wa)), "{r:?}");
    }
}

#[test]
fn a_huge_use_counter_in_the_file_cannot_overflow_the_clock() {
    let dir = scratch("clock");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.json");
    let text = r#"{"windows":{"a":{"x":1,"y":2,"w":300,"h":400,"used":18446744073709551615}}}"#;
    std::fs::write(&file, text).unwrap();
    let mut m = Memory::load(file);
    assert_eq!(m.get("a"), Some(Rect::new(1, 2, 300, 400)));
    m.remember("b", Rect::new(5, 5, 500, 500), Instant::now());
    m.remember("c", Rect::new(6, 6, 600, 600), Instant::now());
    assert_eq!(m.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn truncated_and_wrong_typed_files_load_empty() {
    let dir = scratch("junk");
    std::fs::create_dir_all(&dir).unwrap();
    for (i, text) in ["", "{", "[]", "null", r#"{"windows":[]}"#, r#"{"windows":{"a":"x"}}"#]
        .iter()
        .enumerate()
    {
        let file = dir.join(format!("{i}.json"));
        std::fs::write(&file, text).unwrap();
        assert!(Memory::load(file).is_empty(), "{text:?}");
    }
    std::fs::write(dir.join("bin.json"), [0xff, 0xfe, 0x00, 0x7b]).unwrap();
    assert!(Memory::load(dir.join("bin.json")).is_empty());
    assert!(Memory::load(dir.join("missing").join("m.json")).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn background_writer_coalesces_and_flushes_cleanly() {
    let dir = scratch("bg-writer");
    let file = dir.join("window-memory.json");
    let t0 = Instant::now();
    let mut m = Memory::load(file.clone());
    m.remember("editor", Rect::new(10, 20, 800, 600), t0);
    let snap1 = m.snapshot();
    m.submit_async(snap1);
    m.remember("editor", Rect::new(30, 40, 900, 700), t0 + Duration::from_millis(50));
    m.flush_sync();
    assert!(m.due().is_none());
    let reloaded = Memory::load(file);
    assert_eq!(reloaded.get("editor"), Some(Rect::new(30, 40, 900, 700)));
    let _ = std::fs::remove_dir_all(&dir);
}
