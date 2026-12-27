// Tests moved from src/instance.rs (module `tests`). Compiled only in test builds.
use super::*;

fn facts(started: Option<u64>, x: Option<u64>, age_secs: f64) -> OwnerFacts {
    OwnerFacts {
        started_ticks: started,
        x_server_started_ticks: x,
        age_secs,
    }
}

#[test]
fn owner_from_an_earlier_x_server_is_stale_even_when_it_answers() {
    // Old daemon started at tick 10_000 (first login), X server restarted at 500_000.
    let f = facts(Some(10_000), Some(500_000), 4_900.0);
    for p in [
        Probe::Skipped,
        Probe::Answered,
        Probe::BadReply,
        Probe::Silent,
        Probe::NoListener,
    ] {
        assert!(matches!(judge_owner(f, p), Verdict::Stale(_)), "{p:?}");
    }
}

#[test]
fn owner_started_after_its_x_server_is_kept_when_healthy() {
    let f = facts(Some(100_300), Some(100_000), 60.0);
    assert_eq!(judge_owner(f, Probe::Answered), Verdict::Keep);
    assert_eq!(judge_owner(f, Probe::Skipped), Verdict::Keep);
    // Same tick (10 ms granularity) is not "before".
    let f = facts(Some(100_000), Some(100_000), 60.0);
    assert_eq!(judge_owner(f, Probe::Answered), Verdict::Keep);
}

#[test]
fn unresponsive_owner_is_stale_only_after_its_grace_period() {
    let (t, x) = (Some(2_000), Some(1_000));
    // Lock held, nothing listening: a starter may be between lock and bind.
    assert_eq!(
        judge_owner(facts(t, x, 1.0), Probe::NoListener),
        Verdict::Keep
    );
    assert!(matches!(
        judge_owner(facts(t, x, 4.0), Probe::NoListener),
        Verdict::Stale(_)
    ));
    // Accepts but never answers: a slow first catalog load gets longer.
    assert_eq!(judge_owner(facts(t, x, 5.0), Probe::Silent), Verdict::Keep);
    assert!(matches!(
        judge_owner(facts(t, x, 11.0), Probe::Silent),
        Verdict::Stale(_)
    ));
    assert!(matches!(
        judge_owner(facts(t, x, 11.0), Probe::BadReply),
        Verdict::Stale(_)
    ));
    // Unknown X server (TCP display / no lock file): only liveness decides.
    assert_eq!(
        judge_owner(facts(t, None, 9_999.0), Probe::Answered),
        Verdict::Keep
    );
    assert!(matches!(
        judge_owner(facts(t, None, 9_999.0), Probe::Silent),
        Verdict::Stale(_)
    ));
}

#[test]
fn vanished_owner_is_never_signalled() {
    assert_eq!(
        judge_owner(facts(None, Some(5_000), 600.0), Probe::Silent),
        Verdict::Keep
    );
}

#[test]
fn probe_maps_ask_results() {
    assert_eq!(
        Probe::from_ask(&AskResult::Reply("OK".into()), "OK"),
        Probe::Answered
    );
    assert_eq!(
        Probe::from_ask(&AskResult::Reply("ERR x".into()), "OK"),
        Probe::BadReply
    );
    assert_eq!(Probe::from_ask(&AskResult::NoReply, "OK"), Probe::Silent);
    assert_eq!(
        Probe::from_ask(&AskResult::NoServer, "OK"),
        Probe::NoListener
    );
}

#[test]
fn x_lock_path_for_local_displays_only() {
    assert_eq!(
        x_server_lock_path(":0"),
        Some(PathBuf::from("/tmp/.X0-lock"))
    );
    assert_eq!(
        x_server_lock_path(":134.0"),
        Some(PathBuf::from("/tmp/.X134-lock"))
    );
    assert_eq!(
        x_server_lock_path("unix:1"),
        Some(PathBuf::from("/tmp/.X1-lock"))
    );
    assert_eq!(x_server_lock_path("localhost:10.0"), None);
    assert_eq!(x_server_lock_path(""), None);
    assert_eq!(x_server_lock_path(":x"), None);
    assert_eq!(parse_x_lock_pid("      1216\n"), Some(1216));
    assert_eq!(parse_x_lock_pid("0\n"), None);
    assert_eq!(parse_x_lock_pid("junk"), None);
}

#[test]
fn proc_stat_parsing_handles_odd_command_names() {
    let stat = "4242 (thanksos (start) menu) S 1 4242 4242 0 -1 4194560 100 0 0 0 5 3 0 0 20 0 3 0 987654 1000 10";
    assert_eq!(parse_stat_start_ticks(stat), Some(987654));
    assert!(!is_zombie_stat(stat));
    assert!(is_zombie_stat(
        "7 (x) Z 1 7 7 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 5 0 0"
    ));
}

#[test]
fn own_process_start_ticks_are_sane() {
    let me = std::process::id();
    let mine = process_start_ticks(me).expect("own start ticks");
    let parent = process_start_ticks(std::os::unix::process::parent_id()).unwrap_or(0);
    assert!(mine >= parent, "a child can't start before its parent");
    let up = uptime_secs().expect("uptime");
    assert!(mine as f64 / clock_ticks_per_sec() <= up + 1.0);
    // This test binary is not a Start menu, and never counts itself.
    assert!(!is_start_menu_process(me));
}

#[test]
fn socket_identity_tracks_the_inode_not_the_path() {
    let dir = std::env::temp_dir().join(format!("thanksos-sm-sockid-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("s.sock");
    let l1 = std::os::unix::net::UnixListener::bind(&p).unwrap();
    let id = SocketIdentity::of(&p).unwrap();
    assert!(id.still_owns(&p));
    // A successor replaced the path: we no longer own it.
    fs::remove_file(&p).unwrap();
    let _l2 = std::os::unix::net::UnixListener::bind(&p).unwrap();
    assert!(!id.still_owns(&p));
    drop(l1);
    fs::remove_file(&p).unwrap();
    assert!(!id.still_owns(&p));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dead_socket_file_is_unlinked_live_one_is_kept() {
    let dir = std::env::temp_dir().join(format!("thanksos-sm-deadsock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let live = dir.join("live.sock");
    let _l = std::os::unix::net::UnixListener::bind(&live).unwrap();
    unlink_dead_socket(&live);
    assert!(live.exists());
    let dead = dir.join("dead.sock");
    drop(std::os::unix::net::UnixListener::bind(&dead).unwrap());
    assert!(dead.exists());
    unlink_dead_socket(&dead);
    assert!(!dead.exists());
    let _ = fs::remove_dir_all(&dir);
}
