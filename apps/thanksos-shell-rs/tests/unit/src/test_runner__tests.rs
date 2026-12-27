// Tests moved from src/test_runner.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_profile_variants_sysroot_and_tools() {
    let all = profile_variants("all").unwrap();
    let labels: Vec<&str> = all.iter().map(|v| v.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["vm", "laptop", "small@1366x768", "small@1280x800", "intel", "amd"]
    );
    assert!(profile_variants("bogus").is_err());

    let base = env::temp_dir().join(format!("thanksos-shell-prof-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("fake_path")).unwrap();

    // Seed fake executables in caller PATH (including one that vm must hide)
    for bin in ["sh", "nvidia-smi", "Xvfb"] {
        let p = base.join("fake_path").join(bin);
        fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let fake_path = base.join("fake_path").to_string_lossy().into_owned();

    // 1. VM profile: hypervisor flag, no battery, nvidia-smi stripped from PATH
    let vm = prepare_profile(&all[0], &base.join("out"), &fake_path, &[]).unwrap();
    let vm_sys = PathBuf::from(&vm.env["THANKSOS_SYSROOT"]);
    assert!(fs::read_to_string(vm_sys.join("proc/cpuinfo"))
        .unwrap()
        .contains("hypervisor"));
    assert!(!vm_sys.join("sys/class/power_supply/BAT0/status").exists());
    let vm_bin = PathBuf::from(&vm.env["THANKSOS_TEST_TOOLS"]);
    assert!(vm_bin.join("sh").exists());
    assert!(!vm_bin.join("nvidia-smi").exists());

    // 2. Laptop profile: battery BAT0 Discharging + intel_backlight
    let lap = prepare_profile(&all[1], &base.join("out"), &fake_path, &[]).unwrap();
    let lap_sys = PathBuf::from(&lap.env["THANKSOS_SYSROOT"]);
    assert_eq!(
        fs::read_to_string(lap_sys.join("sys/class/power_supply/BAT0/status"))
            .unwrap()
            .trim(),
        "Discharging"
    );
    assert!(lap_sys.join("sys/class/backlight/intel_backlight/brightness").is_file());

    // 3. Small profile: THANKSOS_TEST_SCREEN + Xvfb wrapper script
    let small = prepare_profile(&all[2], &base.join("out"), &fake_path, &[]).unwrap();
    assert_eq!(small.env.get("THANKSOS_TEST_SCREEN").map(String::as_str), Some("1366x768"));
    assert_eq!(small.env.get("THANKSOS_TEST_SCALE").map(String::as_str), Some("1"));
    let xvfb_wrap = fs::read_to_string(PathBuf::from(&small.env["THANKSOS_TEST_TOOLS"]).join("Xvfb")).unwrap();
    assert!(xvfb_wrap.contains("size=1366x768"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_git_archive_snapshot_excludes_dirty_and_keeps_ignored_builds() {
    let base = env::temp_dir().join(format!("thanksos-shell-snap-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let repo = base.join("repo");
    let dest = base.join("export");
    fs::create_dir_all(repo.join("build")).unwrap();

    let git = |args: &[&str]| {
        let st = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Tester")
            .env("GIT_AUTHOR_EMAIL", "test@example.org")
            .env("GIT_COMMITTER_NAME", "Tester")
            .env("GIT_COMMITTER_EMAIL", "test@example.org")
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?} failed");
    };

    git(&["init", "-q"]);
    fs::write(repo.join(".gitignore"), "build/\n*.pyc\n").unwrap();
    fs::write(repo.join("committed.txt"), "clean-head-version\n").unwrap();
    git(&["add", ".gitignore", "committed.txt"]);
    git(&["commit", "-q", "-m", "initial"]);

    // Now dirty the working tree + add untracked WIP + add gitignored build output
    fs::write(repo.join("committed.txt"), "UNCOMMITTED-DIRTY-EDIT\n").unwrap();
    fs::write(repo.join("wip_untracked.txt"), "should not appear").unwrap();
    fs::write(repo.join("build/artifact.bin"), b"compiled-bytes").unwrap();
    assert_eq!(git_uncommitted_count(&repo), Some(2));

    let (commit, left) = export_git_snapshot(&repo, &dest).unwrap();
    assert!(!commit.is_empty());
    assert!(left.is_empty());
    assert_eq!(
        fs::read_to_string(dest.join("committed.txt")).unwrap(),
        "clean-head-version\n"
    );
    assert!(!dest.join("wip_untracked.txt").exists());
    assert_eq!(fs::read(dest.join("build/artifact.bin")).unwrap(), b"compiled-bytes");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_concurrent_jobs_runs_non_conflicting_suites_in_parallel() {
    let base = env::temp_dir().join(format!("thanksos-shell-jobs-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("apps");
    let here = root.join("thanksos-shell");
    let cache = base.join("cache");
    let logs = base.join("logs");
    fs::create_dir_all(here.join("tools/test-sudo")).unwrap();
    fs::create_dir_all(root.join("app-a")).unwrap();
    fs::create_dir_all(root.join("app-b")).unwrap();
    fs::create_dir_all(&cache).unwrap();
    fs::create_dir_all(&logs).unwrap();

    // Build minimal ShellContext with two independent apps
    let mk_app = |id: &str, dir: &str| AppSpec {
        id: id.into(),
        name: id.into(),
        dir: dir.into(),
        new_dir: dir.into(),
        old_dirs: Vec::new(),
        path: root.join(dir),
        kind: "app".into(),
        launcher: None,
        hotkeys: Vec::new(),
        autostart: Vec::new(),
        startup_items: Vec::new(),
        unit: None,
        order: 0,
        procs: Vec::new(),
        status: None,
        status_kind: String::new(),
        status_limit: None,
        status_needs: None,
        restart: None,
        switched_on_when: None,
        theme: None,
        theme_scaled: Vec::new(),
        x_events: None,
        shares: None,
        distro: false,
        not_shipped: Vec::new(),
        packaged: crate::env_paths::PackagedSpec::default(),
        derived_licence: BTreeMap::new(),
        root_licence: None,
        copyright: None,
        no_test: None,
        not_run: Vec::new(),
        tests: vec![TestSpec {
            name: "fast".into(),
            cmd: "sleep 0.35; echo '1 passed, 0 failed'".into(),
            timeout: 15,
            slow: false,
            exclusive: false,
            light: true,
            snapshots: false,
            shares: None,
            locks: Vec::new(),
            root: Vec::new(),
            root_refused_ok: Vec::new(),
            expected_crashes: Vec::new(),
            reads: Vec::new(),
            note: String::new(),
            summary: None,
        }],
    };
    let apps = vec![mk_app("appa", "app-a"), mk_app("appb", "app-b")];
    let ctx = ShellContext {
        here,
        root,
        home: base.clone(),
        cache,
        autostart_dir: base.join("autostart"),
        packaged_root: base.join("pkg"),
        system_bin: Vec::new(),
        legacy: BTreeMap::new(),
        agent_prefixes: Vec::new(),
        keep_displays: BTreeSet::new(),
        packaged_dirs: BTreeMap::new(),
        packaged_commands: BTreeMap::new(),
        packaged_launchers: BTreeMap::new(),
        packaged_autostart: BTreeMap::new(),
        test_slots: Some(3),
        test_slots_light: Some(4),
        apps,
    };

    let todo: Vec<(&AppSpec, &TestSpec)> = ctx
        .apps
        .iter()
        .map(|a| (a, &a.tests[0]))
        .collect();
    let t0 = Instant::now();
    let (res, skipped) = execute_suites_concurrent(
        &ctx,
        &todo,
        2,
        &logs,
        &BTreeMap::new(),
        None,
        None,
        None,
        true,
        false,
        false,
        None,
    );
    let elapsed = t0.elapsed();
    assert!(skipped.is_empty());
    assert_eq!(res.len(), 2);
    assert!(res.iter().all(|r| r.ok));
    // Two 350ms suites run in parallel should finish well under sequential 700ms!
    assert!(
        elapsed < Duration::from_millis(650),
        "expected concurrent execution < 650ms, took {:?}",
        elapsed
    );

    let _ = fs::remove_dir_all(&base);
}

/// A stopped or timed-out suite takes its whole process group with it:
/// background grandchildren (Xvfb, apps under test) do not outlive it.
#[test]
fn test_stop_group_kills_the_suite_and_its_background_children() {
    let base = std::env::temp_dir().join(format!("thanksos-shell-stopgrp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let pidf = base.join("bg.pid");
    let mut cmd = Command::new("sh");
    cmd.args(["-c", &format!("sleep 30 & echo $! > '{}'; exec sleep 30", pidf.display())])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().unwrap();
    let pgid = child.id() as i32;
    let t0 = Instant::now();
    let mut bg = 0i32;
    while t0.elapsed() < Duration::from_secs(5) {
        if let Some(p) = fs::read_to_string(&pidf).ok().and_then(|t| t.trim().parse::<i32>().ok()) {
            bg = p;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(bg > 1, "background pid not written");
    assert!(pause(Duration::from_millis(30)));
    stop_group(&mut child, pgid);
    assert!(t0.elapsed() < Duration::from_secs(6));
    let mut gone = false;
    for _ in 0..50 {
        // The background sleep is reparented to a subreaper / init: gone or a zombie.
        let st = fs::read_to_string(format!("/proc/{bg}/stat")).unwrap_or_default();
        let state = st.rsplit(')').next().unwrap_or("").split_whitespace().next().unwrap_or("");
        if st.is_empty() || state == "Z" {
            gone = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !gone {
        unsafe {
            libc::kill(bg, libc::SIGKILL);
        }
    }
    assert!(gone, "background child {bg} survived stop_group");
    let _ = fs::remove_dir_all(&base);
}
