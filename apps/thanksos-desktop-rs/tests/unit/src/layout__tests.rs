// Tests moved from src/layout.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_layout_sync_move_collision_and_rename() {
    let mut lay = Layout::new(10, 5, None);
    let ids: Vec<String> = vec!["::pc".into(), "::home".into(), "a.txt".into(), "b.txt".into()];
    assert!(lay.sync(&ids));
    assert_eq!(lay.pos["::pc"], (0.0, 0.0));
    assert_eq!(lay.pos["::home"], (0.0, 1.0));
    assert_eq!(lay.pos["a.txt"], (0.0, 2.0));
    assert_eq!(lay.pos["b.txt"], (0.0, 3.0));

    // Drag a.txt onto (2, 1)
    assert!(lay.move_ids(&["a.txt".into()], 2.0, -1.0, true));
    assert_eq!(lay.pos["a.txt"], (2.0, 1.0));

    // Rename preserves cell!
    assert!(lay.rename("a.txt", "renamed.txt"));
    assert_eq!(lay.pos["renamed.txt"], (2.0, 1.0));
    assert!(!lay.pos.contains_key("a.txt"));

    // Drag b.txt directly onto occupied (2, 1) -> lands on nearest free cell!
    assert!(lay.move_ids(&["b.txt".into()], 2.0, -2.0, true));
    assert_ne!(lay.slot("b.txt"), (2, 1));
}

#[test]
fn test_natural_sort_special_dirs_files() {
    let meta = [
        SortMeta { id: "note10.txt", label: "note10.txt", is_dir: false, size: 10, mtime: 2, type_name: "txt" },
        SortMeta { id: "note2.txt", label: "note2.txt", is_dir: false, size: 5, mtime: 1, type_name: "txt" },
        SortMeta { id: "Projects", label: "Projects", is_dir: true, size: 0, mtime: 3, type_name: "folder" },
        SortMeta { id: "::trash", label: "Recycle Bin", is_dir: false, size: 0, mtime: 0, type_name: "sys" },
        SortMeta { id: "::pc", label: "My PC", is_dir: false, size: 0, mtime: 0, type_name: "sys" },
    ];
    let out = sort_ids(&meta, "name", false);
    assert_eq!(out, vec!["::pc", "::trash", "Projects", "note2.txt", "note10.txt"]);
}
