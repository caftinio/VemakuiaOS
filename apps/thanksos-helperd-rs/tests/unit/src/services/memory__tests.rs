// Tests moved from src/services/memory.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::polkit::{AutomationGate, Verdict};
use crate::testing::{refusals, temp_root, Bench, OpenGate, TempRoot};

const BEFORE: &str = "MemTotal:       65000000 kB\nMemFree:         1000000 kB\nMemAvailable:   20000000 kB\nCached:         18000000 kB\n";
const AFTER: &str = "MemTotal:       65000000 kB\nMemFree:        19000000 kB\nMemAvailable:   20655360 kB\nCached:          1000000 kB\n";

/// A fake `/proc` with the kernel files the job writes, empty, as procfs shows them.
fn fake_proc(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write(MEMINFO, BEFORE);
    r.write(DROP_CACHES, "");
    r.write(COMPACT_MEMORY, "");
    r
}

/// Every call of the stand-in for `sync()`, with what `drop_caches` held at that moment.
type Synced = Arc<Mutex<Vec<String>>>;

/// The stand-in for `sync()` records its calls and makes the fake kernel free the caches.
fn service(r: &TempRoot, cooldown: Duration) -> (Arc<Memory>, Synced) {
    let synced: Synced = Arc::default();
    let (seen, meminfo, drop) = (synced.clone(), r.path(MEMINFO), r.path(DROP_CACHES));
    let sync: SyncFn = Box::new(move || {
        seen.lock().unwrap().push(std::fs::read_to_string(&drop).unwrap_or_else(|_| "absent".into()));
        std::fs::write(&meminfo, AFTER).unwrap();
    });
    (Arc::new(Memory::with_hooks(r.config(), sync, cooldown)), synced)
}

#[test]
fn mem_available_is_read_in_kilobytes() {
    assert_eq!(mem_available_kb(BEFORE), Some(20_000_000));
    assert_eq!(mem_available_kb("MemAvailable: 12"), Some(12));
    assert_eq!(mem_available_kb("MemFree: 5 kB\n"), None);
    assert_eq!(mem_available_kb("MemAvailable: lots kB\n"), None);
    assert_eq!(mem_available_kb("MemAvailable: 5 MB\n"), None);
}

#[test]
fn reclaim_syncs_drops_compacts_and_measures() {
    let r = fake_proc("mem-ok");
    let (svc, synced) = service(&r, Duration::ZERO);
    let b = Bench::new(&r.config(), svc);
    let v = b.json("ReclaimMemory", &());
    assert_eq!(
        v,
        json!({"before_kb": 20_000_000, "after_kb": 20_655_360, "freed_kb": 655_360, "compacted": true, "compact_skipped": false})
    );
    // `sync` ran once, before the caches were dropped.
    assert_eq!(*synced.lock().unwrap(), [""]);
    // Exactly the bytes the kernel expects, written once each.
    assert_eq!(std::fs::read(r.path(DROP_CACHES)).unwrap(), b"3");
    assert_eq!(std::fs::read(r.path(COMPACT_MEMORY)).unwrap(), b"1");
    assert_eq!(*b.auth.asked.lock().unwrap(), [(RECLAIM.to_string(), true)]);
    // The change is in the audit log.
    let log = r.read("/var/lib/thanksos-memory/changes.log");
    assert!(log.contains("\"event\":\"begin\"") && log.contains("\"event\":\"done\""), "{log}");
    assert!(log.contains(RECLAIM));
}

#[test]
fn less_available_afterwards_frees_nothing() {
    let r = fake_proc("mem-less");
    let meminfo = r.path(MEMINFO);
    let sync: SyncFn = Box::new(move || std::fs::write(&meminfo, "MemAvailable: 19999000 kB\n").unwrap());
    let b = Bench::new(&r.config(), Arc::new(Memory::with_hooks(r.config(), sync, Duration::ZERO)));
    let v = b.json("ReclaimMemory", &());
    assert_eq!((&v["before_kb"], &v["after_kb"], &v["freed_kb"]), (&json!(20_000_000), &json!(19_999_000), &json!(0)));
}

#[test]
fn a_kernel_without_compaction_still_drops_caches() {
    let r = fake_proc("mem-nocompact");
    std::fs::remove_file(r.path(COMPACT_MEMORY)).unwrap();
    let (svc, _) = service(&r, Duration::ZERO);
    let b = Bench::new(&r.config(), svc.clone());
    let v = b.json("ReclaimMemory", &());
    assert_eq!((&v["compacted"], &v["freed_kb"]), (&json!(false), &json!(655_360)));
    assert_eq!(r.read(DROP_CACHES), "3");
    // Never created.
    assert!(!r.path(COMPACT_MEMORY).exists());
    assert!(svc.compact_noted.load(Ordering::Relaxed));
    assert_eq!(b.json("ReclaimMemory", &())["compacted"], false);
}

#[test]
fn missing_kernel_files_fail_without_creating_them() {
    let r = temp_root("mem-missing");
    let (svc, synced) = service(&r, Duration::ZERO);
    let b = Bench::new(&r.config(), svc);
    // No meminfo: nothing is touched, not even sync.
    assert_eq!(b.error("ReclaimMemory", &()), "Failed");
    assert_eq!(synced.lock().unwrap().len(), 0);
    r.write(MEMINFO, BEFORE);
    assert_eq!(b.error("ReclaimMemory", &()), "Failed");
    assert!(!r.path(DROP_CACHES).exists() && !r.path(COMPACT_MEMORY).exists());
    // A link in place of the kernel file is not followed.
    r.write("/victim", "keep");
    r.link(DROP_CACHES, r.path("/victim").to_str().unwrap());
    assert_eq!(b.error("ReclaimMemory", &()), "Failed");
    assert_eq!(r.read("/victim"), "keep");
}

#[test]
fn a_second_reclaim_within_the_cooldown_is_refused() {
    let r = fake_proc("mem-cool");
    let (svc, synced) = service(&r, COOLDOWN);
    let b = Bench::new(&r.config(), svc);
    b.json("ReclaimMemory", &());
    std::fs::write(r.path(DROP_CACHES), "").unwrap();
    let e = b.call("ReclaimMemory", &()).unwrap_err();
    assert!(e.name().ends_with("Memory1.Error.Busy"), "{}", e.name());
    assert!(e.message().contains("try again in 10 s"), "{}", e.message());
    // Refused before polkit was asked, and nothing was written.
    assert_eq!(b.auth.asked.lock().unwrap().len(), 1);
    assert_eq!((synced.lock().unwrap().len(), r.read(DROP_CACHES)), (1, String::new()));
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let r = fake_proc("mem-deny");
        let (svc, synced) = service(&r, COOLDOWN);
        let b = Bench::with(&r.config(), svc.clone(), answer, gate);
        assert_eq!(b.error("ReclaimMemory", &()), kind);
        assert_eq!(synced.lock().unwrap().len(), 0, "{kind}");
        assert_eq!((r.read(DROP_CACHES), r.read(COMPACT_MEMORY)), (String::new(), String::new()), "{kind}");
        // A refusal does not start the cooldown and gives the slot back.
        assert!(svc.last.lock().unwrap().is_none(), "{kind}");
        assert!(!svc.in_flight.load(Ordering::Acquire), "{kind}");
    }
}

#[test]
fn the_real_gate_refuses_an_automation_session() {
    let r = fake_proc("mem-gate");
    // The test authority reports pid 50 as the caller; its parent is pid 1.
    r.write("/proc/50/stat", "50 (caller) S 1 50 50 0");
    for (env, want) in [("HOME=/home/u\0THANKSOS_AUTOMATION=1\0", Some("AutomationSession")), ("HOME=/home/u\0", None)] {
        r.write("/proc/50/environ", env);
        let (svc, synced) = service(&r, Duration::ZERO);
        let gate = Arc::new(AutomationGate::new(&r.config()));
        let b = Bench::with(&r.config(), svc, Ok(Verdict::Authorized), gate);
        match want {
            Some(kind) => {
                assert_eq!(b.error("ReclaimMemory", &()), kind);
                assert_eq!(synced.lock().unwrap().len(), 0);
                assert!(b.auth.asked.lock().unwrap().is_empty());
            }
            None => assert_eq!(b.json("ReclaimMemory", &())["freed_kb"], 655_360),
        }
    }
}

#[test]
fn the_scheduler_state_tells_whether_a_game_runs() {
    assert!(!game_running(""));
    assert!(!game_running("mode=balanced\ngames=0\nnames=none\n"));
    assert!(!game_running("mode=balanced\ngames=0\nnames=none\ngame_pids=none\n"));
    assert!(game_running("mode=esports\ngames=0\nnames=none\ngame_pids=none\n"));
    assert!(game_running("mode=balanced\ngames=1\nnames=game(4242)\ngame_pids=4242\n"));
    assert!(game_running("mode=creator\ngame_pids=4242,77\n"));
    // An older scheduler without game_pids: the count decides.
    assert!(game_running("mode=balanced\ngames=2\nnames=a(1),b(2)\n"));
    assert!(!game_running("mode=balanced\ngame_pids=0,x,\n"));
}

#[test]
fn compaction_is_skipped_while_a_game_runs() {
    for (state, skipped) in [
        ("mode=esports\ngames=0\nnames=none\ngame_pids=none\n", true),
        ("mode=balanced\ngames=1\nnames=game(4242)\ngame_pids=4242\n", true),
        ("mode=balanced\ngames=0\nnames=none\ngame_pids=none\n", false),
    ] {
        let r = fake_proc("mem-game");
        r.write(SCHED_STATE, state);
        let (svc, synced) = service(&r, Duration::ZERO);
        let b = Bench::new(&r.config(), svc);
        let v = b.json("ReclaimMemory", &());
        // The game state is checked before `sync`: no write-back while a game runs.
        assert_eq!(synced.lock().unwrap().len(), usize::from(!skipped), "{state}");
        // Caches are dropped either way.
        assert_eq!(r.read(DROP_CACHES), "3", "{state}");
        // (The stand-in `sync` is what frees memory in the fake kernel.)
        assert_eq!(v["freed_kb"], if skipped { 0 } else { 655_360 }, "{state}");
        assert_eq!((&v["compacted"], &v["compact_skipped"]), (&json!(!skipped), &json!(skipped)), "{state}");
        if skipped {
            assert_eq!(r.read(COMPACT_MEMORY), "", "{state}");
            assert_eq!(v["status"], SKIPPED_FOR_GAME);
        } else {
            assert_eq!(r.read(COMPACT_MEMORY), "1", "{state}");
            assert!(v.get("status").is_none());
        }
    }
}

#[test]
fn a_second_request_while_one_runs_is_busy_at_once() {
    let r = fake_proc("mem-busy");
    let (entered_tx, entered_rx) = std::sync::mpsc::channel::<()>();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    let meminfo = r.path(MEMINFO);
    let sync: SyncFn = Box::new(move || {
        // Parks the first request until it is let go; later ones find the line closed.
        let _ = entered_tx.send(());
        let _ = go_rx.lock().unwrap().recv();
        std::fs::write(&meminfo, AFTER).unwrap();
    });
    let svc = Arc::new(Memory::with_hooks(r.config(), sync, Duration::ZERO));
    let b = Bench::new(&r.config(), svc.clone());
    /// Lets the first request go on however this scope ends, so a failed check cannot hang.
    struct Release(std::sync::mpsc::Sender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    std::thread::scope(|s| {
        let release = Release(go_tx);
        let first = s.spawn(|| b.json("ReclaimMemory", &()));
        // The first request is inside sync() now.
        entered_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let t = Instant::now();
        let e = b.call_as(":1.9", "ReclaimMemory", &()).unwrap_err();
        assert!(t.elapsed() < Duration::from_secs(1), "the second request waited");
        assert!(e.name().ends_with("Memory1.Error.Busy"), "{}", e.name());
        assert!(e.message().contains("right now"), "{}", e.message());
        // Polkit was asked once: for the first request only.
        assert_eq!(b.auth.asked.lock().unwrap().len(), 1);
        drop(release);
        assert_eq!(first.join().unwrap()["freed_kb"], 655_360);
    });
    // The slot is free again.
    assert!(!svc.in_flight.load(Ordering::Acquire));
    assert_eq!(b.json("ReclaimMemory", &())["compacted"], true);
}

#[test]
fn the_slot_is_given_back_when_the_job_fails() {
    let r = temp_root("mem-fail-slot");
    let (svc, _) = service(&r, Duration::ZERO);
    let b = Bench::new(&r.config(), svc.clone());
    assert_eq!(b.error("ReclaimMemory", &()), "Failed");
    assert!(!svc.in_flight.load(Ordering::Acquire));
    // A held slot answers Busy; dropping it frees the slot.
    let held = svc.try_claim().unwrap();
    assert_eq!(b.error("ReclaimMemory", &()), "Busy");
    drop(held);
    assert_eq!(b.error("ReclaimMemory", &()), "Failed");
}

#[test]
fn the_cooldown_counts_from_the_end_of_a_slow_reclaim() {
    let r = fake_proc("mem-slow");
    let ended: Arc<Mutex<Option<Instant>>> = Arc::default();
    let (meminfo, mark) = (r.path(MEMINFO), ended.clone());
    // The job takes longer than the cooldown.
    let sync: SyncFn = Box::new(move || {
        std::thread::sleep(Duration::from_millis(600));
        std::fs::write(&meminfo, AFTER).unwrap();
        *mark.lock().unwrap() = Some(Instant::now());
    });
    let svc = Arc::new(Memory::with_hooks(r.config(), sync, Duration::from_millis(400)));
    let b = Bench::new(&r.config(), svc.clone());
    b.json("ReclaimMemory", &());
    let last = svc.last().unwrap();
    assert!(last >= ended.lock().unwrap().unwrap(), "the cooldown started before the job ended");
    // Right after a job that outlasted the cooldown, the next one is still refused.
    let e = b.call("ReclaimMemory", &()).unwrap_err();
    assert!(e.name().ends_with("Memory1.Error.Busy"), "{}", e.name());
    assert!(e.message().contains("try again"), "{}", e.message());
    std::thread::sleep(Duration::from_millis(450));
    assert_eq!(b.json("ReclaimMemory", &())["freed_kb"], 0);
}

#[test]
fn the_shipped_files_match_the_service() {
    let policy = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/memory/io.github.thanksos.memory.policy"));
    assert!(policy.contains(&format!("<action id=\"{RECLAIM}\">")));
    assert!(policy.contains("<allow_active>auth_admin_keep</allow_active>"));
    let activation = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/memory/io.github.thanksos.Memory1.service"));
    assert!(activation.contains(&format!("Name={}\n", INFO.iface)));
    assert!(activation.contains(&format!("--service {}\n", INFO.key)));
    let bus = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/memory/io.github.thanksos.Memory1.conf"));
    assert!(bus.contains(&format!("send_interface=\"{}\"", INFO.iface)));
}

#[test]
fn info_is_open_and_changes_nothing() {
    let r = fake_proc("mem-info");
    let (svc, synced) = service(&r, COOLDOWN);
    let b = Bench::with(&r.config(), svc, Ok(Verdict::Denied), Arc::new(OpenGate));
    let v = b.json("GetInfo", &());
    assert_eq!((&v["available_kb"], &v["cooldown_secs"]), (&json!(20_000_000), &json!(10)));
    assert!(b.auth.asked.lock().unwrap().is_empty());
    assert_eq!(synced.lock().unwrap().len(), 0);
    assert_eq!(b.error("Nothing", &()), "UnknownMethod");
}
