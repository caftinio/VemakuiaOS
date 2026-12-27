// Tests moved from src/server.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_save_timeout_sleeps_forever_when_clean_and_bounded_when_dirty() {
    // Clean index: poll(2) must block forever (0.00 % idle CPU).
    assert_eq!(save_timeout_ms(false, Duration::ZERO), -1);
    assert_eq!(save_timeout_ms(false, Duration::from_secs(3600)), -1);
    // Dirty: wait only for the rest of the save window, never 0 (no busy loop).
    assert_eq!(save_timeout_ms(true, Duration::ZERO), 120_000);
    assert_eq!(save_timeout_ms(true, Duration::from_secs(100)), 20_000);
    assert_eq!(save_timeout_ms(true, Duration::from_secs(120)), 1);
    assert_eq!(save_timeout_ms(true, Duration::from_secs(99_999)), 1);
}

#[test]
fn test_overflow_during_cooldown_stays_pending_and_runs_at_the_deadline() {
    let t0 = Instant::now();
    let mut w = WorkState::new(t0);
    // Clean and idle: no timer at all.
    assert_eq!(w.poll_timeout_ms(t0, false, None), -1);

    // First overflow: reconcile due at once.
    w.note_overflow(t0);
    assert_eq!(w.reconcile_due(t0), Some(Reconcile::Snapshot));
    w.reconcile_started(t0);
    assert_eq!(w.poll_timeout_ms(t0, false, None), -1);

    // A second overflow 10 s later falls in the cooldown: kept, not dropped, and the loop
    // sleeps exactly until the cooldown ends (no busy loop, no lost reconcile).
    let t1 = t0 + Duration::from_secs(10);
    w.note_overflow(t1);
    assert_eq!(w.reconcile_due(t1), None);
    assert_eq!(w.poll_timeout_ms(t1, false, None), 110_000);
    let t2 = t0 + OVERFLOW_COOLDOWN;
    assert_eq!(w.reconcile_due(t2), Some(Reconcile::Snapshot));
    assert_eq!(w.poll_timeout_ms(t2, false, None), 1);

    // While paused the pending reconcile sets no timer; it runs after resume.
    assert_eq!(w.poll_timeout_ms(t2, true, None), -1);
    assert_eq!(w.poll_timeout_ms(t2, true, Some(GAMEMODE_RECHECK)), 30_000);

    // An explicit rescan is not delayed by the overflow cooldown, and a rebuild wins.
    w.request_reconcile(Reconcile::Snapshot);
    assert_eq!(w.reconcile_due(t1), Some(Reconcile::Snapshot));
    w.note_overflow(t1);
    assert_eq!(w.reconcile_due(t1), Some(Reconcile::Snapshot));
    w.request_reconcile(Reconcile::Rebuild);
    w.request_reconcile(Reconcile::Snapshot);
    assert_eq!(w.reconcile_due(t1), Some(Reconcile::Rebuild));
    w.reconcile_started(t1);
    assert_eq!(w.reconcile, None);
    // That run was not caused by an overflow, so the cooldown clock is unchanged.
    assert_eq!(w.last_overflow_scan, Some(t0));
}

#[test]
fn test_paused_changes_are_bounded_and_overflow_into_one_reconcile() {
    let t0 = Instant::now();
    let mut w = WorkState::new(t0);
    for i in 0..MAX_DEFERRED_OPS {
        w.defer(DeferredOp::Event(PathBuf::from(format!("/x/{i}")), false));
    }
    assert_eq!(w.deferred.len(), MAX_DEFERRED_OPS);
    assert_eq!(w.reconcile, None);
    // Pending held-back work is due right after resume.
    assert_eq!(w.poll_timeout_ms(t0, false, None), 1);
    assert_eq!(w.poll_timeout_ms(t0, true, None), -1);
    w.defer(DeferredOp::Check(PathBuf::from("/x/overflow")));
    assert!(w.deferred.is_empty());
    assert_eq!(w.reconcile, Some(Reconcile::Snapshot));
    // Once a reconcile is queued, further changes are covered by it.
    w.defer(DeferredOp::Event(PathBuf::from("/x/later"), true));
    assert!(w.deferred.is_empty());
    // Overflow while held-back changes exist drops them for the reconcile.
    let mut w2 = WorkState::new(t0);
    w2.defer(DeferredOp::Rescan(PathBuf::from("/x")));
    w2.note_overflow(t0);
    assert!(w2.deferred.is_empty());
    assert_eq!(w2.reconcile_due(t0), Some(Reconcile::Snapshot));
}

#[test]
fn test_failed_save_stays_dirty_and_retries_one_interval_later() {
    let t0 = Instant::now();
    let mut w = WorkState::new(t0);
    w.index_dirty = true;
    assert!(!w.save_due(t0));
    assert_eq!(w.poll_timeout_ms(t0, false, None), 120_000);
    let t1 = t0 + SAVE_INTERVAL;
    assert!(w.save_due(t1));
    w.record_save(&Err(std::io::Error::other("disk full")), t1);
    assert!(w.index_dirty, "a failed save must keep the dirty flag");
    assert_eq!(w.save_failures, 1);
    assert_eq!(w.save_error.as_deref(), Some("disk full"));
    assert!(!w.save_due(t1));
    assert_eq!(w.poll_timeout_ms(t1, false, None), 120_000);
    let t2 = t1 + SAVE_INTERVAL;
    assert!(w.save_due(t2));
    w.record_save(&Ok(()), t2);
    assert!(!w.index_dirty);
    assert_eq!(w.save_error, None);
    assert_eq!(w.poll_timeout_ms(t2, false, None), -1);
}

#[test]
fn test_save_failure_on_unwritable_dir_is_reported() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-savefail-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // A directory where the snapshot file should be: rename onto it fails.
    let target = dir.join("index.db");
    fs::create_dir_all(target.join("blocker")).unwrap();
    let idx = SearchIndex::new();
    assert!(idx.save_to_disk(&target).is_err());
    let leftovers = fs::read_dir(&dir).unwrap().count();
    assert_eq!(leftovers, 1, "a failed save must not leave temp files");
    // Stale temps from an interrupted run are cleaned at start.
    fs::write(dir.join("index.db.tmp.1.2"), "x").unwrap();
    fs::write(dir.join("keep.txt"), "x").unwrap();
    remove_stale_snapshot_temps(&target);
    assert!(!dir.join("index.db.tmp.1.2").exists());
    assert!(dir.join("keep.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_find_batch_line_is_one_valid_json_line() {
    let items = vec![
        serde_json::to_string(&json!({"name": "a \"q\" b", "path": "/x/a"})).unwrap(),
        serde_json::to_string(&json!({"name": "b", "path": "/x/b"})).unwrap(),
    ];
    let line = find_batch_line(&serde_json::to_string(&json!(7)).unwrap(), &items);
    assert!(line.ends_with('\n'));
    assert_eq!(line.matches('\n').count(), 1);
    let v: Value = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(v["id"], 7);
    assert_eq!(v["ok"], true);
    assert_eq!(v["batch"].as_array().unwrap().len(), 2);
    assert_eq!(v["batch"][0]["name"], "a \"q\" b");
    let empty: Value = serde_json::from_str(find_batch_line("null", &[]).trim_end()).unwrap();
    assert!(empty["batch"].as_array().unwrap().is_empty());
}

#[test]
fn test_watch_table_skips_network_paths_and_retries_missed_folders() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-watch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for d in ["a", "b", "c", "share/inner"] {
        fs::create_dir_all(dir.join(d)).unwrap();
    }
    let mut wt = WatchTable::new(2).unwrap();
    wt.excluded = vec![dir.join("share").to_string_lossy().into_owned()];
    wt.add(&dir.join("share"), WatchKind::IndexedDir);
    wt.add(&dir.join("share/inner"), WatchKind::IndexedDir);
    assert_eq!(wt.count(), 0, "nothing on a network share is watched");
    assert_eq!(wt.unwatched(), 0);
    assert!(!wt.is_excluded(&dir.join("shared")));

    // A folder that vanished before it could be watched is not "unwatched".
    wt.add(&dir.join("missing"), WatchKind::IndexedDir);
    assert_eq!(wt.unwatched(), 0);
    wt.add(&dir.join("a"), WatchKind::IndexedDir);
    wt.add(&dir.join("b"), WatchKind::IndexedDir);
    wt.add(&dir.join("c"), WatchKind::IndexedDir);
    assert_eq!(wt.count(), 2);
    assert_eq!(wt.unwatched(), 1, "budget-full folder is remembered");

    // No room: a retry is a no-op.
    wt.retry_missed(8);
    assert_eq!(wt.unwatched(), 1);
    // A slot frees up (folder deleted) -> the remembered folder gets watched.
    let wd = *wt.path_to_wd.get(dir.join("a").as_path()).unwrap();
    wt.remove_wd(wd);
    wt.retry_missed(8);
    assert_eq!(wt.count(), 2);
    assert_eq!(wt.unwatched(), 0);
    assert!(wt.path_to_wd.contains_key(dir.join("c").as_path()));
    // Gone folders are dropped instead of retried forever.
    wt.note_missed(&dir.join("gone"));
    wt.budget = 10;
    wt.retry_missed(8);
    assert_eq!(wt.unwatched(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_private_socket_bind_0600_refuses_symlink_and_caps_clients() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-sock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let sock = dir.join("searchd.sock");
    let listener = bind_private_unix_listener(&sock).unwrap();
    let mode = fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    drop(listener);
    let _ = fs::remove_file(&sock);

    // Symlink target is refused.
    let decoy = dir.join("decoy");
    fs::write(&decoy, "x").unwrap();
    std::os::unix::fs::symlink(&decoy, &sock).unwrap();
    assert!(bind_private_unix_listener(&sock).is_err());

    // Client cap enforces MAX_CLIENTS and releases slots on drop.
    let active = Arc::new(AtomicUsize::new(0));
    let mut guards = Vec::new();
    for _ in 0..MAX_CLIENTS {
        guards.push(try_acquire_client_slot(&active).expect("slot"));
    }
    assert!(try_acquire_client_slot(&active).is_none());
    guards.pop();
    assert!(try_acquire_client_slot(&active).is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_effective_pause_reason_precedence() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-pause-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let gm_dir = dir.join("thanksos/gamemode");
    fs::create_dir_all(&gm_dir).unwrap();

    assert_eq!(effective_pause_reason(false, "", true, &dir), "");
    assert_eq!(effective_pause_reason(false, "cpu", true, &dir), "cpu");
    assert_eq!(effective_pause_reason(true, "cpu", true, &dir), "manual");

    fs::write(gm_dir.join("sched.json"), r#"{"on": true}"#).unwrap();
    assert_eq!(effective_pause_reason(false, "", true, &dir), "fullscreen");
    assert_eq!(effective_pause_reason(false, "", false, &dir), "");
    assert_eq!(effective_pause_reason(true, "", true, &dir), "manual");

    let _ = fs::remove_dir_all(&dir);
}
