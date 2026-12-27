// Tests moved from src/place.rs (module `tests`). Compiled only in test builds.
use super::*;

fn fake_sys(tag: &str, online: &str, l3: &[(usize, &str)]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-arc-place-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let cpu = d.join("devices/system/cpu");
    fs::create_dir_all(&cpu).unwrap();
    fs::write(cpu.join("online"), online).unwrap();
    for (n, list) in l3 {
        let c = cpu.join(format!("cpu{n}/cache/index3"));
        fs::create_dir_all(&c).unwrap();
        fs::write(c.join("shared_cpu_list"), list).unwrap();
    }
    d
}

#[test]
fn state_file_and_cpu_lists() {
    let st = parse_state("mode=esports\ngames=1\nnames=game.exe, other\n");
    assert_eq!(st, SchedState { mode: "esports".into(), games: 1, names: vec!["game.exe".into(), "other".into()] });
    assert_eq!(parse_state("mode=balanced\ngames=0\nnames=none\n").names, Vec::<String>::new());
    assert_eq!(parse_cpu_list("0-3,8,10-11\n"), vec![0, 1, 2, 3, 8, 10, 11]);
    assert_eq!(parse_cpu_list("garbage"), Vec::<usize>::new());
}

#[test]
fn two_ccds_fence_to_the_other_one_during_a_game() {
    let mut l3: Vec<(usize, &str)> = (0..8).map(|n| (n, "0-7")).collect();
    l3.extend((8..16).map(|n| (n, "8-15")));
    let sys = fake_sys("ccd", "0-15", &l3);
    let topo = topology(&sys);
    assert_eq!(topo.non_game, (8..16).collect::<Vec<_>>());
    let idle = decide(Some(&parse_state("games=0")), &topo);
    assert_eq!((idle.cpus.len(), idle.threads, idle.nice, idle.idle_io), (16, 16, 0, false));
    let game = decide(Some(&parse_state("games=1")), &topo);
    assert_eq!(game.cpus, (8..16).collect::<Vec<_>>());
    assert_eq!((game.threads, game.nice, game.idle_io), (7, 10, true));
    let state = sys.join("state");
    fs::write(&state, "mode=esports\ngames=0\n").unwrap();
    let mut p = Placer::new(&state, &sys);
    assert!(!p.tick().unwrap().game_running);
    assert!(p.tick().is_none(), "nothing changed");
    fs::write(&state, "mode=esports\ngames=2\nnames=a,b\n").unwrap();
    assert!(p.tick().unwrap().game_running);
    assert_eq!(p.threads(), 7);
    let _ = fs::remove_dir_all(&sys);
}

#[test]
fn single_ccd_and_missing_state() {
    let l3: Vec<(usize, &str)> = (0..4).map(|n| (n, "0-3")).collect();
    let sys = fake_sys("one", "0-3", &l3);
    let topo = topology(&sys);
    assert!(topo.non_game.is_empty());
    let game = decide(Some(&parse_state("games=1")), &topo);
    assert_eq!((game.cpus.len(), game.threads, game.batch), (4, 2, true));
    assert_eq!(decide(None, &topo).threads, 4, "no scheduler: all CPUs");
    let _ = fs::remove_dir_all(&sys);
}

#[test]
#[ignore = "requires /proc/thread-self/status with Cpus_allowed_list (not available in this VM)"]
fn applying_to_own_threads_pins_them() {
    // Pin to the CPUs we already have (never something unavailable), then check.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) }, 0);
    let mine: Vec<usize> = (0..libc::CPU_SETSIZE as usize).filter(|&c| unsafe { libc::CPU_ISSET(c, &set) }).collect();
    let p = Placement { cpus: mine.clone(), threads: 1, nice: 0, idle_io: false, batch: false, game_running: false };
    apply(&p).unwrap();
    let status = fs::read_to_string("/proc/thread-self/status").unwrap();
    assert!(status.contains("Cpus_allowed_list"));
}
