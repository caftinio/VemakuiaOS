// Tests moved from src/snapshots.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mk_pos(items: &[(&str, f64, f64)]) -> HashMap<String, (f64, f64)> {
    items
        .iter()
        .map(|&(k, x, y)| (k.to_string(), (x, y)))
        .collect()
}

#[test]
fn test_snapshot_take_dedup_list_and_prune() {
    let _g = crate::LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-test-snaps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let p1 = mk_pos(&[("::pc", 0.0, 0.0), ("a.txt", 1.0, 2.0)]);
    // 1. Named snapshot is always written
    let named = take_snapshot_at(&dir, "25x10@76x101", 25, 10, &p1, "Saved", Some("My work"), 1_700_000_000.0)
        .expect("named snapshot written");
    assert!(named.file_name().unwrap().to_str().unwrap().ends_with("-named.json"));

    // 2. Auto snapshot with identical pos & screen is skipped
    let dup = take_snapshot_at(&dir, "25x10@76x101", 25, 10, &p1, "Before Sort", None, 1_700_000_010.0);
    assert!(dup.is_none(), "duplicate auto snapshot should be skipped");

    // 3. Create 25 distinct auto snapshots -> pruned to 20 autos + 1 named = 21 total
    for i in 0..25u32 {
        let p = mk_pos(&[("::pc", 0.0, 0.0), ("a.txt", (i % 10) as f64, (i / 10) as f64 + 1.0)]);
        let res = take_snapshot_at(
            &dir,
            "25x10@76x101",
            25,
            10,
            &p,
            &format!("Auto {i}"),
            None,
            1_700_000_100.0 + f64::from(i) * 10.0,
        );
        assert!(res.is_some());
    }
    let snaps = list_snapshots(&dir);
    assert_eq!(snaps.len(), 21, "expected 20 auto + 1 named");
    assert!(snaps.iter().any(|s| s.name.as_deref() == Some("My work")));
    assert!(snaps[0].time >= snaps[1].time);
    assert_eq!(snaps[0].reason, "Auto 24");

    let named_snap = snaps.iter().find(|s| s.name.is_some()).unwrap();
    assert_eq!(menu_label(named_snap), "★ My work (2 icons)");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_restore_snapshot_clamps_and_keeps_new_icons_free() {
    let snap = LayoutSnapshot {
        path: PathBuf::from("test.json"),
        time: 100.0,
        name: Some("Big screen".into()),
        reason: "Saved".into(),
        screen: "20x10@76x101".into(),
        cols: 20,
        rows: 10,
        count: 2,
        pos: mk_pos(&[("::pc", 0.0, 0.0), ("corner.txt", 19.0, 9.0)]),
    };
    let mut lay = Layout::new(10, 5, None);
    let live: Vec<String> = vec!["::pc".into(), "corner.txt".into(), "brand_new.txt".into()];
    lay.live = live.clone();

    let (placed, missing, scaled) = restore_snapshot(&snap, &mut lay, &live);
    assert_eq!(placed, 2);
    assert_eq!(missing, 0);
    assert!(scaled);
    assert_eq!(lay.pos["::pc"], (0.0, 0.0));
    assert_eq!(lay.pos["corner.txt"], (9.0, 4.0));
    // New icon must not collide with ::pc at (0, 0)
    assert_ne!(lay.pos["brand_new.txt"], (0.0, 0.0));
    assert_ne!(lay.pos["brand_new.txt"], (9.0, 4.0));
}
