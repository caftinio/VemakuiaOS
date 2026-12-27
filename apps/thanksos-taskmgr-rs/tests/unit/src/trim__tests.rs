// Tests moved from src/trim.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct Tmp(std::path::PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!(
            "thanksos-tm-trim-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The start time the fixture gives `pid`.
fn start_of(pid: u32) -> u64 {
    u64::from(pid) * 7 + 1000
}

/// A `/proc/<pid>` folder: `status`, `comm`, `stat`, `cmdline`, and `smaps_rollup` with PSS.
#[allow(clippy::too_many_arguments)]
fn proc_dir(root: &Path, pid: u32, ppid: u32, uid: u32, comm: &str, rss: u64, pss: Option<u64>, kthread: bool) {
    let d = root.join(pid.to_string());
    fs::create_dir_all(&d).unwrap();
    let rss_line = if kthread { String::new() } else { format!("VmRSS:\t{rss} kB\n") };
    fs::write(d.join("status"), format!("Name:\t{comm}\nPPid:\t{ppid}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n{rss_line}")).unwrap();
    fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
    let flags = if kthread { PF_KTHREAD } else { 0x400000 };
    let start = start_of(pid);
    fs::write(
        d.join("stat"),
        format!("{pid} ({comm}) S {ppid} 1 1 0 -1 {flags} 0 0 0 0 1 2 0 0 20 0 1 0 {start} 1000 200 0"),
    )
    .unwrap();
    let cmd = if kthread { String::new() } else { format!("/usr/bin/{comm}\0--x\0") };
    fs::write(d.join("cmdline"), cmd).unwrap();
    if let Some(p) = pss {
        fs::write(d.join("smaps_rollup"), format!("00-ff ---p 0 00:00 0 [rollup]\nRss: {rss} kB\nPss: {p} kB\n")).unwrap();
    }
}

/// A session: system parts, two multi-process apps, a terminal with a program in it, a game,
/// another user's app, and Task Manager.
fn fixture(t: &Tmp) -> Vec<ProcRec> {
    let r = &t.0;
    proc_dir(r, 1, 0, 0, "systemd", 12000, None, false);
    proc_dir(r, 2, 0, 0, "kthreadd", 0, None, true);
    proc_dir(r, 30, 2, 0, "kworker/0:1", 0, None, true);
    proc_dir(r, 100, 1, 1000, "systemd", 9000, Some(9000), false);
    proc_dir(r, 110, 1, 1000, "thanksos-sessiond", 20000, Some(20000), false);
    proc_dir(r, 120, 110, 1000, "thanksos-startmenu", 30000, Some(30000), false);
    proc_dir(r, 121, 110, 1000, "thanksos-wm", 25000, Some(25000), false);
    proc_dir(r, 122, 100, 1000, "pipewire", 40000, Some(40000), false);
    proc_dir(r, 123, 1, 0, "Xorg", 400000, None, false);
    // A browser: main process owns the window, renderers below a zygote.
    proc_dir(r, 200, 120, 1000, "browser", 300000, Some(200000), false);
    proc_dir(r, 201, 200, 1000, "browser", 100000, Some(60000), false);
    proc_dir(r, 202, 201, 1000, "browser", 900000, Some(700000), false);
    proc_dir(r, 203, 200, 1000, "browser", 150000, None, false);
    // An editor with a big language server child (different name, no window).
    proc_dir(r, 300, 120, 1000, "editor", 200000, Some(150000), false);
    proc_dir(r, 301, 300, 1000, "langserver", 2000000, Some(1900000), false);
    // A terminal, a shell, and a paint program started from it (own window).
    proc_dir(r, 400, 120, 1000, "terminal", 50000, Some(40000), false);
    proc_dir(r, 401, 400, 1000, "bash", 5000, Some(4000), false);
    proc_dir(r, 402, 401, 1000, "paint", 500000, Some(450000), false);
    // Steam with a running game below it.
    proc_dir(r, 500, 120, 1000, "steam", 600000, Some(500000), false);
    proc_dir(r, 501, 500, 1000, "game.exe", 4000000, Some(3900000), false);
    // Small app, and another user's big one.
    proc_dir(r, 600, 120, 1000, "notes", 30000, Some(25000), false);
    proc_dir(r, 700, 1, 1001, "bigapp", 9000000, Some(9000000), false);
    // Task Manager itself, started by the session.
    proc_dir(r, 800, 110, 1000, "thanksos-taskmgr", 80000, Some(70000), false);
    // A music player.
    proc_dir(r, 900, 120, 1000, "player", 120000, Some(100000), false);
    scan_procs(r)
}

fn windows() -> HashSet<u32> {
    // The shell's own windows are listed too; they must be filtered by the protected list.
    [200, 300, 400, 402, 500, 501, 600, 700, 800, 900, 120].into_iter().collect()
}

#[test]
fn scan_reads_the_fixture_tree() {
    let t = Tmp::new("scan");
    let procs = fixture(&t);
    assert_eq!(procs.len(), 24);
    let kw = procs.iter().find(|p| p.pid == 30).unwrap();
    assert!(kw.kthread && kw.rss_kb == 0);
    let b = procs.iter().find(|p| p.pid == 202).unwrap();
    assert_eq!((b.ppid, b.uid, b.rss_kb, b.comm.as_str()), (201, 1000, 900000, "browser"));
    assert_eq!(b.cmdline, ["/usr/bin/browser", "--x"]);
    assert_eq!(b.start, start_of(202));
    assert_eq!(read_start(&t.0, 202), Some(start_of(202)));
    assert_eq!(read_pss_kb(&t.0, 202), Some(700000));
    assert_eq!(read_pss_kb(&t.0, 203), None);
    assert!(scan_procs(&t.0.join("absent")).is_empty());
}

#[test]
fn top_apps_exclude_system_self_other_users_and_games() {
    let t = Tmp::new("select");
    let procs = fixture(&t);
    let games: HashSet<u32> = [501].into_iter().collect();
    let win = windows();
    let ex = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: Some(&win) };
    let got = select_candidates(&procs, &ex, |p| read_pss_kb(&t.0, p), 5);
    let names: Vec<(&str, u64)> = got.iter().map(|c| (c.name.as_str(), c.mem_kb)).collect();
    assert_eq!(
        names,
        [
            // editor + its language server, by PSS
            ("editor", 150000 + 1900000),
            // browser: PSS of three, RSS of the one without smaps_rollup
            ("browser", 200000 + 60000 + 700000 + 150000),
            // paint is its own app, not part of the terminal it was started from
            ("paint", 450000),
            ("player", 100000),
            ("terminal", 40000 + 4000),
        ]
    );
    assert_eq!(got[1].pids, [200, 201, 202, 203]);
    assert_eq!(got[1].starts, [200, 201, 202, 203].map(start_of));
    assert_eq!(got[1].start_of(202), Some(start_of(202)));
    assert_eq!(got[0].root_pid, 300);
    // The sixth is cut by the limit.
    assert!(got.iter().all(|c| c.name != "notes"));
    // Nothing protected, nothing of uid 1001, not Task Manager, not Steam or the game.
    let all: Vec<u32> = got.iter().flat_map(|c| c.pids.clone()).collect();
    for never in [1, 2, 30, 100, 110, 120, 121, 122, 123, 500, 501, 700, 800] {
        assert!(!all.contains(&never), "{never} offered");
    }
}

#[test]
fn without_a_window_list_the_tops_of_user_trees_count() {
    let t = Tmp::new("nowin");
    let procs = fixture(&t);
    let games = HashSet::new();
    let ex = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: None };
    let got = select_candidates(&procs, &ex, |p| read_pss_kb(&t.0, p), 3);
    let names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
    // No game mode: Steam with its game is the biggest; the terminal holds paint now.
    assert_eq!(names, ["steam", "editor", "browser"]);
    assert_eq!(got[0].pids, [500, 501]);
}

#[test]
fn a_tree_holding_task_manager_is_never_offered() {
    let t = Tmp::new("self");
    let mut procs = fixture(&t);
    // Task Manager started from the terminal this time.
    procs.iter_mut().find(|p| p.pid == 800).unwrap().ppid = 401;
    let games = HashSet::new();
    let win = windows();
    let ex = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: Some(&win) };
    let got = select_candidates(&procs, &ex, |_| None, 10);
    assert!(got.iter().all(|c| c.root_pid != 400), "{got:?}");
    assert!(got.iter().any(|c| c.root_pid == 402));
    // Ordering by RSS when no PSS can be read; ties by pid.
    assert!(got.windows(2).all(|w| w[0].mem_kb >= w[1].mem_kb));
}

#[test]
fn game_mode_file_lists_only_while_on() {
    let t = Tmp::new("gm");
    let gm = t.0.join("thanksos/gamemode");
    fs::create_dir_all(&gm).unwrap();
    assert!(read_game_pids(&t.0).is_empty());
    fs::write(gm.join("state.json"), r#"{"on": true, "game_pids": [1234, 1, 5678]}"#).unwrap();
    assert_eq!(read_game_pids(&t.0), [1234, 5678].into_iter().collect());
    fs::write(gm.join("sched.json"), r#"{"on": false, "game_pids": [42]}"#).unwrap();
    assert!(read_game_pids(&t.0).is_empty(), "sched.json wins");
    fs::write(gm.join("sched.json"), "garbage").unwrap();
    assert!(read_game_pids(&t.0).is_empty());
}

#[test]
fn start_time_is_read_after_the_last_parenthesis() {
    // A name with spaces, `) (` and digits must not shift the fields.
    let line = "4242 (evil) (1 2 3) x) S 1 4242 4242 0 -1 4194560 10 0 0 0 5 6 0 0 20 0 3 0 987654 1000 200 0\n";
    assert_eq!(parse_stat_start(line), Some(987_654));
    assert_eq!(parse_stat_start("1 (a b) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 77"), Some(77));
    assert_eq!(parse_stat_start("1 (short) S 0 1"), None);
    assert_eq!(parse_stat_start("no parenthesis"), None);
    // The real stat of this test process.
    let own = std::process::id();
    assert!(read_start(Path::new("/proc"), own).is_some_and(|s| s > 0));
}

#[test]
fn scheduler_state_is_read_with_and_without_game_pids() {
    let s = parse_sched_state("mode=esports\ngames=2\nnames=dota2(4242),my_game(77)\ngame_pids=4242,77\n");
    assert_eq!(s.pids, [4242, 77].into_iter().collect());
    assert!(s.names.is_empty(), "PIDs are given: names are not needed");
    let s = parse_sched_state("mode=balanced\ngames=0\nnames=none\ngame_pids=none\n");
    assert_eq!(s, SchedGames::default());
    // An older scheduler: PIDs come from the names, and the names count as well.
    let s = parse_sched_state("mode=esports\ngames=2\nnames=dota2(4242),odd(name)(77)\n");
    assert_eq!(s.pids, [4242, 77].into_iter().collect());
    assert_eq!(s.names, ["dota2", "odd(name)"]);
    let s = parse_sched_state("mode=balanced\ngames=0\nnames=none\n");
    assert_eq!(s, SchedGames::default());
    // Junk and PID 0/1 never count.
    let s = parse_sched_state("game_pids=0,1,x,,99999999999,55\n");
    assert_eq!(s.pids, [55].into_iter().collect());

    let t = Tmp::new("sched");
    let path = t.0.join("state");
    assert_eq!(read_sched_games(&path), SchedGames::default());
    fs::write(&path, "mode=esports\ngames=1\nnames=game.exe(501)\ngame_pids=501\n").unwrap();
    assert_eq!(read_sched_games(&path).pids, [501].into_iter().collect());
}

#[test]
fn games_come_from_game_mode_and_the_scheduler() {
    let t = Tmp::new("gamesnow");
    let procs = fixture(&t);
    let rt = t.0.join("rt");
    let gm = rt.join("thanksos/gamemode");
    fs::create_dir_all(&gm).unwrap();
    fs::write(gm.join("state.json"), r#"{"on": true, "game_pids": [900]}"#).unwrap();
    let state = t.0.join("state");
    fs::write(&state, "mode=esports\ngames=1\nnames=game.exe(501)\ngame_pids=501\n").unwrap();
    assert_eq!(game_pids_now(&procs, &rt, &state), [900, 501].into_iter().collect());
    // An older scheduler that names the game without its PID in a form we can read.
    fs::write(&state, "mode=esports\ngames=1\nnames=game.exe\n").unwrap();
    assert_eq!(game_pids_now(&procs, &rt, &state), [900, 501].into_iter().collect());
    // The scheduler's game is never offered, even with Game Mode off.
    fs::remove_file(gm.join("state.json")).unwrap();
    fs::write(&state, "mode=esports\ngames=1\nnames=game.exe(501)\ngame_pids=501\n").unwrap();
    let games = game_pids_now(&procs, &rt, &state);
    let ex = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: None };
    let got = select_candidates(&procs, &ex, |p| read_pss_kb(&t.0, p), 10);
    assert!(got.iter().all(|c| !c.pids.contains(&500) && !c.pids.contains(&501)), "{got:?}");
}

#[test]
fn confirmation_drops_apps_that_changed_since_the_list() {
    let t = Tmp::new("reval");
    let procs = fixture(&t);
    let none = HashSet::new();
    let win = windows();
    let ex = Exclude { uid: 1000, own_pid: 800, game_pids: &none, window_pids: Some(&win) };
    let got = select_candidates(&procs, &ex, |p| read_pss_kb(&t.0, p), 10);
    let browser = got.iter().find(|c| c.name == "browser").unwrap().clone();
    let player = got.iter().find(|c| c.name == "player").unwrap().clone();
    let fresh = Exclude { uid: 1000, own_pid: 800, game_pids: &none, window_pids: None };

    // Unchanged: kept as it is.
    assert_eq!(revalidate(&browser, &procs, &fresh).as_ref(), Some(&browser));

    // The top process ended and its PID went to another process.
    let mut later = procs.clone();
    later.iter_mut().find(|p| p.pid == 200).unwrap().start += 1;
    assert_eq!(revalidate(&browser, &later, &fresh), None);
    // The top process is gone.
    let later: Vec<ProcRec> = procs.iter().filter(|p| p.pid != 900).cloned().collect();
    assert_eq!(revalidate(&player, &later, &fresh), None);

    // A helper ended (its PID reused by someone else): it is left out, the rest stays.
    let mut later = procs.clone();
    later.iter_mut().find(|p| p.pid == 202).unwrap().start += 5;
    let kept = revalidate(&browser, &later, &fresh).unwrap();
    assert_eq!(kept.pids, [200, 201, 203]);
    assert_eq!(kept.starts, [200, 201, 203].map(start_of));

    // The player became a game after the list was made (Game Mode or the scheduler).
    let games: HashSet<u32> = [900].into_iter().collect();
    let gm = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: None };
    assert_eq!(revalidate(&player, &procs, &gm), None);
    // A game started below the browser: closing it would take the game along.
    let mut later = procs.clone();
    later.push(ProcRec { pid: 950, ppid: 202, comm: "game".into(), start: 1, ..procs[10].clone() });
    let games: HashSet<u32> = [950].into_iter().collect();
    let gm = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: None };
    assert_eq!(revalidate(&browser, &later, &gm), None);
    // A helper turned into a game itself.
    let games: HashSet<u32> = [201].into_iter().collect();
    let gm = Exclude { uid: 1000, own_pid: 800, game_pids: &games, window_pids: None };
    assert_eq!(revalidate(&browser, &procs, &gm), None);
    // Task Manager now runs under the player.
    let mut later = procs.clone();
    later.iter_mut().find(|p| p.pid == 800).unwrap().ppid = 900;
    assert_eq!(revalidate(&player, &later, &fresh), None);
    // Another user's now.
    let mut later = procs.clone();
    later.iter_mut().find(|p| p.pid == 900).unwrap().uid = 1001;
    assert_eq!(revalidate(&player, &later, &fresh), None);
    // A malformed candidate is never acted on.
    let mut bad = player.clone();
    bad.starts.clear();
    assert_eq!(revalidate(&bad, &procs, &fresh), None);
}

/// Our own `sleep` child: a wrong start time refuses, the right one ends it through a pidfd.
#[test]
fn pidfd_terminate_hits_only_the_checked_process() {
    use std::os::unix::process::ExitStatusExt;
    let Ok(mut child) = std::process::Command::new("sleep")
        .arg("30")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        eprintln!("sleep is not available; skipped");
        return;
    };
    struct Reap<'a>(&'a mut std::process::Child);
    impl Drop for Reap<'_> {
        fn drop(&mut self) {
            // Our own child, by PID.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let pid = child.id();
    let proc_root = Path::new("/proc");
    let start = read_start(proc_root, pid).expect("child start time");
    let guard = Reap(&mut child);
    match terminate_verified(proc_root, pid, start + 1) {
        Err(NotSent::Changed) => {}
        Err(NotSent::Unsupported) => {
            eprintln!("no pidfd support in this kernel; skipped");
            return;
        }
        other => panic!("a wrong start time must refuse: {other:?}"),
    }
    assert!(guard.0.try_wait().unwrap().is_none(), "the child must still run");
    assert_eq!(terminate_verified(proc_root, pid, start), Ok(()));
    let status = guard.0.wait().unwrap();
    assert_eq!(status.signal(), Some(libc::SIGTERM));
    // Reaped now: the PID is free, nothing more is sent.
    assert!(matches!(terminate_verified(proc_root, pid, start), Err(NotSent::Gone | NotSent::Changed)));
    assert_eq!(terminate_verified(proc_root, 1, start), Err(NotSent::Failed));
    assert_eq!(terminate_verified(proc_root, 0, start), Err(NotSent::Failed));
}

#[test]
fn memory_sizes_read_naturally() {
    assert_eq!(format_mem_kb(655_360, false), "640 MB");
    assert_eq!(format_mem_kb(1_572_864, false), "1.5 GB");
    assert_eq!(format_mem_kb(1_572_864, true), "1,5 ГБ");
    assert_eq!(format_mem_kb(0, true), "0 МБ");
}
