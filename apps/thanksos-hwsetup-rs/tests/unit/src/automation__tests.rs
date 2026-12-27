// Tests moved from src/automation.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_in_tree_and_ancestor_walk() {
    let dir = env::temp_dir().join(format!("thanksos-hwsetup-auto-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mk = |pid: i32, ppid: i32, envb: &[u8]| {
        let p = dir.join(pid.to_string());
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("stat"), format!("{pid} (sh) S {ppid} 0 0")).unwrap();
        fs::write(p.join("environ"), envb).unwrap();
    };
    mk(10, 1, b"PATH=/bin\0");
    mk(11, 10, b"ANTIGRAVITY_AGENT=1\0");
    mk(12, 10, b"AGY_ACCOUNT=x\0");
    mk(13, 10, b"CLAUDE_X=1\0");
    mk(20, 21, b"PATH=/bin\0");
    mk(21, 20, b"PATH=/bin\0");
    mk(22, 0, b"PATH=/bin\0");

    assert_eq!(in_tree(10, 1, &dir, MAX_DEPTH), None);
    assert_eq!(in_tree(11, 1, &dir, MAX_DEPTH), Some(11));
    assert_eq!(in_tree(12, 1, &dir, MAX_DEPTH), Some(12));
    assert_eq!(in_tree(13, 1, &dir, MAX_DEPTH), Some(13));
    assert_eq!(in_tree(20, 1, &dir, MAX_DEPTH), Some(-1));
    assert_eq!(in_tree(22, 1, &dir, MAX_DEPTH), Some(-1));
    assert_eq!(in_tree(0, 1, &dir, MAX_DEPTH), Some(-1));
    assert_eq!(in_tree(-5, 1, &dir, MAX_DEPTH), Some(-1));

    assert!(agent_ancestor_problem(&dir, Some(10), MAX_DEPTH).is_none());
    assert!(agent_ancestor_problem(&dir, Some(11), MAX_DEPTH)
        .unwrap()
        .contains("ANTIGRAVITY_AGENT"));
    assert!(agent_ancestor_problem(&dir, Some(12), MAX_DEPTH)
        .unwrap()
        .contains("AGY_ACCOUNT"));
    assert!(agent_ancestor_problem(&dir, Some(20), MAX_DEPTH)
        .unwrap()
        .contains("loops"));
    assert!(agent_ancestor_problem(&dir, Some(22), MAX_DEPTH)
        .unwrap()
        .contains("invalid parent pid 0"));

    let _ = fs::remove_dir_all(&dir);
}
