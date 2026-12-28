// Tests moved from src/supervisor.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::Map;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let dir = env::temp_dir().join(format!("thanksos-session-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }
    fn program(&self, name: &str) -> PathBuf {
        let p = self.file(&format!("bin/{name}"), "#!/bin/sh\n");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cfg(v: Value) -> SessionConfig {
    SessionConfig::from_map(v.as_object().unwrap_or(&Map::new()))
}

#[test]
fn environment_files_are_read_without_a_shell() {
    let t = Tmp::new("env");
    t.file("10-a.conf", "# note\nA=one\nB = \"two words\"\nBAD-NAME=x\nDISPLAY=:0\nHOME=/x\n");
    t.file("20-b.conf", "C=$A/${B}:${NOPE:-d ${A}}:${A:+set}:${NOPE:+x}\nD='$(touch x)`y`'\nE=$$5 $ ${A\nP=/q:$PATH\nL=a\\\nb\n");
    t.file("ignored.txt", "Z=1\n");
    let env = read_environment_d(&t.0, &|n| (n == "PATH").then(|| "/bin".to_string()));
    assert_eq!(env["A"], "one");
    assert_eq!(env["B"], "two words");
    assert_eq!(env["C"], "one/two words:d one:set:");
    assert_eq!(env["D"], "$(touch x)`y`");
    assert_eq!(env["E"], "$5 $ ${A");
    assert_eq!(env["P"], "/q:/bin");
    assert_eq!(env["L"], "ab");
    assert_eq!(env.len(), 7);
}

#[test]
fn environment_d_blocks_sensitive_vars_and_preserves_path() {
    let t = Tmp::new("env-sec");
    t.file(
        "10-hostile.conf",
        "LD_PRELOAD=/tmp/evil.so\n\
         XDG_CONFIG_HOME=/tmp/cfg\n\
         DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/fake\n\
         THANKSOS_TEST_LIVE_SESSION=1\n\
         THANKSOS_LOCKSCREEN_NO_LOGIND=1\n\
         XSECURELOCK_AUTH=/tmp/fake\n\
         SHELL=/tmp/sh\n\
         SESSION_MANAGER=local/fake\n\
         PATH=\n\
         SAFE_VAR=ok\n",
    );
    let env = read_environment_d(&t.0, &|_| None);
    assert_eq!(env.get("SAFE_VAR").map(String::as_str), Some("ok"));
    for blocked in [
        "LD_PRELOAD",
        "XDG_CONFIG_HOME",
        "DBUS_SYSTEM_BUS_ADDRESS",
        "THANKSOS_TEST_LIVE_SESSION",
        "THANKSOS_LOCKSCREEN_NO_LOGIND",
        "XSECURELOCK_AUTH",
        "SHELL",
        "SESSION_MANAGER",
        "PATH",
    ] {
        assert!(!env.contains_key(blocked), "{blocked} must be blocked/ignored");
    }

    // Non-empty PATH override must never strip /usr/bin or /bin.
    t.file("20-path.conf", "PATH=/opt/tools:relative\n");
    let env2 = read_environment_d(&t.0, &|_| None);
    assert_eq!(
        env2.get("PATH").map(String::as_str),
        Some("/opt/tools:/usr/bin:/bin")
    );

    // System installs pin CORE binary lookup strictly to /usr/bin.
    let fallback = vec![PathBuf::from("/tmp/fake-bin")];
    assert_eq!(
        core_program_dirs(paths::InstallKind::System, &fallback),
        vec![PathBuf::from("/usr/bin")]
    );
    assert_eq!(
        core_program_dirs(paths::InstallKind::Dev, &fallback),
        fallback
    );
}

#[test]
fn exec_field_codes() {
    let f = Path::new("/x/a.desktop");
    let p = |s: &str| parse_exec(s, "My App", f).unwrap();
    assert_eq!(p("app %u --x %F %U %f"), ["app", "--x"]);
    assert_eq!(p("app --name=%c 100%% %k %i --file=%f"), ["app", "--name=My App", "100%", "/x/a.desktop", "--file="]);
    assert_eq!(p(r#""/opt/my app/run" "a\\$b" ''"#), ["/opt/my app/run", "a$b", ""]);
    assert!(parse_exec("%U", "", f).is_err());
    assert!(parse_exec("", "", f).is_err());
}

#[test]
fn autostart_precedence_and_filters() {
    let t = Tmp::new("autostart");
    t.program("app");
    let bins = vec![t.0.join("bin")];
    let entry = |extra: &str| format!("[Desktop Entry]\nType=Application\nName=N\nExec=app %U\n{extra}\n[Other]\nHidden=true\n");
    for (name, extra) in [
        ("plain", ""),
        ("nodisplay", "NoDisplay=true"),
        ("only-us", "OnlyShowIn=GNOME;THANKSOS;"),
        ("only-other", "OnlyShowIn=GNOME;"),
        ("not-us", "NotShowIn=THANKSOS;"),
        ("not-other", "NotShowIn=GNOME;"),
        ("try-ok", "TryExec=app"),
        ("try-bad", "TryExec=missing-program"),
        ("off", "X-GNOME-Autostart-enabled=false"),
        ("hook", "RunHook=1"),
        ("masked", ""),
        ("revived", "Hidden=true"),
        ("nulled", ""),
    ] {
        t.file(&format!("sys/{name}.desktop"), &entry(extra));
    }
    t.file("sys/noprog.desktop", "[Desktop Entry]\nExec=missing-program\n");
    t.file("sys/readme.txt", &entry(""));
    t.file("user/masked.desktop", "[Desktop Entry]\nHidden=true\n");
    t.file("user/revived.desktop", &entry("").replace("app %U", "app --user"));
    std::os::unix::fs::symlink("/dev/null", t.0.join("user/nulled.desktop")).unwrap();

    let list = scan_autostart(&[t.0.join("user"), t.0.join("sys")], &["THANKSOS".to_string()], &bins);
    let run: Vec<&str> = list
        .iter()
        .filter(|e| e.decision == Decision::Run)
        .map(|e| e.id.trim_end_matches(".desktop"))
        .collect();
    assert_eq!(run, ["nodisplay", "not-other", "only-us", "plain", "revived", "try-ok"]);
    let find = |id: &str| list.iter().find(|e| e.id == format!("{id}.desktop")).unwrap();
    assert_eq!(find("revived").argv, ["app", "--user"]);
    assert!(find("nodisplay").no_display);
    assert_eq!(find("masked").decision, Decision::Skip("hidden"));
    assert_eq!(find("nulled").decision, Decision::Skip("empty file"));
    assert_eq!(find("hook").decision, Decision::Skip("not a sign-in entry"));
    assert_eq!(list.len(), 14);
}

#[test]
fn service_list_order_fallback_and_overrides() {
    let t = Tmp::new("services");
    let bins = vec![t.0.join("bin")];
    t.program("xfwm4");
    t.program("thanksos-taskbar");
    t.program("extra");
    let list = build_services(&cfg(json!({})), &bins);
    assert_eq!((list[0].name.as_str(), list[0].argv[0].as_str()), (WM, "xfwm4"));
    assert_eq!(list.len(), 1 + CORE.len());
    assert_eq!(list[1].state, State::Missing);
    assert_eq!((list[2].name.as_str(), list[2].state), ("thanksos-taskbar", State::Waiting));

    t.program("thanksos-wm");
    let c = cfg(json!({"services": [
        {"name": "thanksos-taskbar", "command": "extra --bar", "restart": "always"},
        {"name": "thanksos-osd", "enabled": false},
        {"name": "own", "command": "extra"}
    ]}));
    let list = build_services(&c, &bins);
    assert_eq!(list[0].argv[0], "thanksos-wm");
    assert_eq!((list[2].argv.join(" ").as_str(), list[2].restart), ("extra --bar", Restart::Always));
    assert!(!list.iter().any(|s| s.name == "thanksos-osd"));
    assert_eq!(list.last().unwrap().name, "own");
}

#[test]
fn empty_or_odd_commands_never_panic() {
    let dirs = [PathBuf::from("/nonexistent-thanksos-bin")];
    for argv in [vec![], vec![String::new()], vec![String::new(), "x".into()], vec!["no-such-program-xyz".into()]] {
        assert!(spawn(&argv, &dirs, None).is_err(), "{argv:?}");
    }
    let mut sup = Supervisor::new(&cfg(json!({})));
    assert!(sup.run_app(&[]).is_err());
    assert!(sup.all_gone());
    // Stopping without children: a deadline that never spins.
    let now = Instant::now();
    sup.begin_stop(now);
    let at = sup.next_deadline(now + Duration::from_secs(60)).unwrap();
    assert!(at >= now + Duration::from_secs(60) + KILL_STEP);
}

#[test]
fn hostile_environment_and_desktop_files() {
    let t = Tmp::new("hostile");
    t.file("a.conf", "=x\n=\nX=${\nY=${A:-${B:-${C\nZ=$\nW=\"\\\nV=${A:?boom}\n\u{0}=1\n");
    let env = read_environment_d(&t.0, &|_| None);
    assert_eq!(env.get("X").map(String::as_str), Some("${"));
    assert!(env.contains_key("Y") && env.contains_key("Z"));
    // A trailing backslash joins the next line, as in a shell.
    assert!(!env.contains_key("V") && env["W"].contains("V="));
    // Garbage desktop files are skipped, not fatal.
    t.file("auto/bin.desktop", "\u{0}\u{ff}[Desktop Entry]\nExec=\"unclosed\n");
    t.file("auto/empty-exec.desktop", "[Desktop Entry]\nExec=%U %f\n");
    t.file("auto/backslash.desktop", "[Desktop Entry]\nExec=a\\\n");
    let list = scan_autostart(&[t.0.join("auto")], &[], &[]);
    assert_eq!(list.len(), 3);
    assert!(list.iter().all(|e| e.decision != Decision::Run));
}

#[test]
fn backoff_doubles_up_to_the_cap() {
    let ms = Duration::from_millis;
    let d = |n| backoff_delay(n, ms(500), ms(30_000));
    assert_eq!((d(1), d(2), d(3), d(7)), (ms(500), ms(1000), ms(2000), ms(30_000)));
    assert_eq!(d(u32::MAX), ms(30_000));
}

#[test]
fn crash_policy() {
    let c = cfg(json!({"restart_limit": 2, "restart_base_ms": 100, "stable_after_ms": 1000}));
    let mut sup = Supervisor::new(&c);
    let now = Instant::now();
    let arm = |sup: &mut Supervisor, at| {
        sup.services[0].pid = 4_000_000;
        sup.services[0].state = State::Running;
        sup.services[0].started = Some(at);
    };
    sup.services = vec![Service::new("x", vec!["x".into()], Restart::OnFailure)];
    sup.phase = Phase::Up;

    arm(&mut sup, now);
    sup.on_exit(4_000_000, Exit::Signal(libc::SIGSEGV), now);
    assert_eq!(sup.services[0].state, State::Backoff(now + Duration::from_millis(100)));
    assert_eq!(sup.next_deadline(now), Some(now + Duration::from_millis(100)));
    arm(&mut sup, now);
    sup.on_exit(4_000_000, Exit::Code(1), now);
    assert_eq!(sup.services[0].state, State::Backoff(now + Duration::from_millis(200)));
    arm(&mut sup, now);
    sup.on_exit(4_000_000, Exit::Code(1), now);
    assert_eq!(sup.services[0].state, State::Failed);

    // A long run clears the count.
    arm(&mut sup, now);
    sup.on_exit(4_000_000, Exit::Code(1), now + Duration::from_secs(2));
    assert_eq!(sup.services[0].crashes, 1);
    // A polite end is not a crash.
    for exit in [Exit::Code(0), Exit::Signal(libc::SIGTERM)] {
        arm(&mut sup, now);
        sup.on_exit(4_000_000, exit, now);
        assert_eq!(sup.services[0].state, State::Stopped);
    }
    sup.services[0].restart = Restart::Always;
    arm(&mut sup, now);
    sup.on_exit(4_000_000, Exit::Code(0), now);
    assert!(matches!(sup.services[0].state, State::Backoff(_)));
}

fn missing(name: &str) -> Service {
    let mut s = Service::new(name, vec![name.into()], Restart::OnFailure);
    s.state = State::Missing;
    s
}

#[test]
fn services_gate_waits_for_the_wm_or_its_deadline_and_the_environment() {
    let now = Instant::now();
    let later = now + Duration::from_secs(2);
    assert!(!services_due(now, later, false, false), "nothing ready yet");
    assert!(services_due(now, later, true, false), "the wm is ready: no blind wait");
    assert!(services_due(later, later, false, false), "deadline reached without a wm");
    assert!(!services_due(later, later, true, true), "environment still being updated");
}

#[test]
fn startup_order_keeps_the_wm_first_and_the_core_order() {
    let tmp = Tmp::new("order");
    tmp.program("thanksos-wm");
    let list = build_services(&cfg(json!({})), &[tmp.0.join("bin")]);
    assert_eq!(list[0].name, WM);
    assert_eq!(list[0].argv, vec!["thanksos-wm".to_string()]);
    assert_eq!(list[0].state, State::Waiting);
    let names: Vec<&str> = list[1..].iter().map(|s| s.name.as_str()).collect();
    let core: Vec<&str> = CORE.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, core);
    assert!(list[1..].iter().all(|s| s.state == State::Missing));
}

#[test]
fn wm_readiness_releases_the_services_at_once() {
    let mut sup = Supervisor::new(&cfg(json!({"wm_wait_ms": 2000, "autostart_delay_ms": 500})));
    sup.services = vec![missing(WM), missing("thanksos-taskbar")];
    let now = Instant::now();
    sup.phase = Phase::WaitWm(now + Duration::from_secs(2));
    // Short poll steps while waiting, never the whole blind wait.
    assert_eq!(sup.next_deadline(now), Some(now + WM_POLL_STEP));
    sup.tick(now, false);
    assert!(sup.waiting_for_wm());
    sup.tick(now + Duration::from_millis(5), true);
    assert_eq!(sup.phase, Phase::WaitAutostart(now + Duration::from_millis(505)));
}

#[test]
fn pending_environment_holds_the_services_until_it_is_done() {
    let mut sup = Supervisor::new(&cfg(json!({"autostart_delay_ms": 0})));
    sup.services = vec![missing(WM), missing("thanksos-desktop")];
    let now = Instant::now();
    sup.phase = Phase::WaitWm(now);
    sup.set_env_pending(true);
    sup.tick(now + Duration::from_secs(1), true);
    assert!(sup.waiting_for_wm(), "the wm is up, but the environment is not");
    sup.set_env_pending(false);
    let t = now + Duration::from_secs(1);
    sup.tick(t, true);
    assert_eq!(sup.phase, Phase::WaitAutostart(t));
    sup.tick(t, false);
    assert_eq!(sup.phase, Phase::Up, "zero autostart delay: straight on");
}

#[test]
fn wm_wait_deadline_in_the_past_never_spins() {
    let mut sup = Supervisor::new(&cfg(json!({})));
    let now = Instant::now();
    sup.phase = Phase::WaitWm(now - Duration::from_secs(1));
    assert_eq!(sup.next_deadline(now), Some(now));
}

#[test]
fn optional_core_services_respect_hidden_autostart_while_essentials_stay() {
    let t = Tmp::new("hidden-core");
    let bins = vec![t.0.join("bin")];
    for (srv, _) in CORE {
        t.program(srv);
    }
    t.program("thanksos-wm");
    let auto = t.0.join("autostart");
    for masked in [
        "thanksos-osd.desktop",
        "thanksos-startmenu.desktop",
        "thanksos-search-service.desktop",
        // Attempting to mask essential services MUST be ignored.
        "thanksos-lockscreen.desktop",
        "thanksos-power.desktop",
        "thanksos-taskbar.desktop",
        "thanksos-desktop.desktop",
        "thanksos-polkit-agent.desktop",
    ] {
        t.file(&format!("autostart/{masked}"), "[Desktop Entry]\nHidden=true\n");
    }
    let mut list = build_services(&cfg(json!({})), &bins);
    apply_optional_service_skips(&mut list, &[], &auto, &|_| false);

    let state_of = |name: &str| list.iter().find(|s| s.name == name).unwrap().state;
    assert_eq!(state_of("thanksos-osd"), State::Stopped);
    assert_eq!(state_of("thanksos-startmenu"), State::Stopped);
    assert_eq!(state_of("thanksos-searchd"), State::Stopped);
    assert_eq!(state_of("thanksos-clipboard"), State::Waiting);

    for essential in [
        WM,
        "thanksos-desktop",
        "thanksos-taskbar",
        "thanksos-power",
        "thanksos-lockscreen",
        "thanksos-polkit-agent",
    ] {
        assert_eq!(state_of(essential), State::Waiting, "{essential} must stay active");
    }
}

#[test]
fn thanksos_searchd_skips_when_systemd_unit_is_active() {
    let t = Tmp::new("searchd-unit");
    let bins = vec![t.0.join("bin")];
    t.program("thanksos-wm");
    t.program("thanksos-searchd");
    t.program("thanksos-taskbar");
    let mut list = build_services(&cfg(json!({})), &bins);
    apply_optional_service_skips(&mut list, &[], &t.0.join("empty-auto"), &|u| {
        u == "thanksos-search.service"
    });
    assert_eq!(
        list.iter().find(|s| s.name == "thanksos-searchd").unwrap().state,
        State::Stopped
    );
    assert_eq!(
        list.iter().find(|s| s.name == "thanksos-taskbar").unwrap().state,
        State::Waiting
    );
}

#[test]
fn legacy_ctrl_shift_layout_autostart_is_skipped_to_prevent_double_switch() {
    let t = Tmp::new("skip-ctrl-shift-layout");
    let bins = vec![t.0.join("bin")];
    let auto = t.0.join("autostart");
    t.program("ctrl-shift-layout");
    t.file(
        "autostart/ctrl-shift-layout.desktop",
        "[Desktop Entry]\nType=Application\nName=Ctrl+Shift\nExec=ctrl-shift-layout\n",
    );
    t.file(
        "autostart/custom-switcher.desktop",
        "[Desktop Entry]\nType=Application\nName=Custom\nExec=/usr/local/bin/ctrl-shift-layout\n",
    );
    let found = scan_autostart(&[auto], &["THANKSOS".into()], &bins);
    assert_eq!(found.len(), 2);
    for entry in found {
        assert_eq!(
            entry.decision,
            Decision::Skip("superseded by built-in layout switcher"),
            "legacy entry {} must never double-switch alongside thanksos-sessiond",
            entry.id
        );
    }
}

#[test]
fn automation_markers_never_come_from_environment_d() {
    let t = Tmp::new("env-agent");
    let mut text = String::from("THANKSOS_AGENT_READONLY=1\nTHANKSOS_AUTOMATION=1\nKEEP=1\n");
    // Whatever automation variables this process sees are rejected as well (their names are
    // not written here: the gate only knows them by hash).
    let ambient: Vec<String> = env::vars()
        .map(|(k, _)| k)
        .filter(|k| agent_gate::is_agent_env_key(k.as_bytes()) || agent_gate::is_family_env_key(k.as_bytes()))
        .collect();
    for k in &ambient {
        text.push_str(&format!("{k}=1\n"));
    }
    t.file("10-agent.conf", &text);
    let env = read_environment_d(&t.0, &|_| None);
    assert_eq!(env.keys().collect::<Vec<_>>(), ["KEEP"], "{env:?}");
    assert!(is_automation_marker("THANKSOS_AGENT_READONLY") && is_automation_marker("THANKSOS_AUTOMATION"));
    assert!(!is_automation_marker("THANKSOS_SCALE_FACTOR") && !is_automation_marker("PATH"));
}

#[test]
fn children_start_isolated_with_a_clean_environment_and_signal_state() {
    let t = Tmp::new("isolate");
    let out = t.0.join("child.txt");
    let p = t.file(
        "bin/probe",
        &format!(
            "#!/bin/sh\nenv > '{o}.env'\nexec cat /proc/self/status > '{o}'\n",
            o = out.display()
        ),
    );
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    // A blocked signal in the spawning thread must not reach the child.
    // SAFETY: plain sigset handling on this test thread only.
    let old = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        let mut old: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, &mut old);
        old
    };
    let pid = spawn(&["probe".to_string()], &[t.0.join("bin")], None).unwrap();
    // SAFETY: restores this thread's own mask.
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut()) };
    let mut status = 0;
    // SAFETY: our own child.
    assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
    let st = fs::read_to_string(&out).unwrap();
    let field = |name: &str| st.lines().find_map(|l| l.strip_prefix(name)).map(str::trim).unwrap().to_string();
    assert_eq!(u64::from_str_radix(&field("SigBlk:"), 16).unwrap(), 0, "empty signal mask");
    assert_eq!(u64::from_str_radix(&field("SigIgn:"), 16).unwrap() & (1 << (libc::SIGPIPE - 1)), 0);
    let env_text = fs::read_to_string(format!("{}.env", out.display())).unwrap();
    for line in env_text.lines() {
        let key = line.split('=').next().unwrap_or("");
        assert!(!agent_gate::is_agent_env_key(key.as_bytes()), "automation variable reached a child");
        assert!(!key.starts_with("THANKSOS_SHELL_APPLET"));
    }
    assert_eq!(
        env_text.lines().any(|l| l == "THANKSOS_AGENT_READONLY=1"),
        session_is_automation(),
        "an automation session keeps its children read-only through the neutral marker"
    );
}

#[test]
fn spawned_children_lead_their_own_session() {
    let t = Tmp::new("setsid");
    let p = t.file("bin/waiter", "#!/bin/sh\nexec sleep 30\n");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    let pid = spawn(&["waiter".to_string()], &[t.0.join("bin")], None).unwrap();
    // SAFETY: plain queries on our own unreaped child.
    let (sid, pgid) = unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
    signal_group(pid, libc::SIGKILL);
    let mut status = 0;
    // SAFETY: our own child.
    unsafe { libc::waitpid(pid, &mut status, 0) };
    assert_eq!((sid, pgid), (pid, pid));
}

#[test]
fn children_are_found_through_proc_stat() {
    let t = Tmp::new("proc");
    t.file("100/stat", "100 (a b) S 42 100 100 0");
    t.file("101/stat", "101 (x) y) S 42 101 101 0");
    t.file("102/stat", "102 (other) S 7 102 102 0");
    t.file("self/stat", "1 (no) S 42 1 1 0");
    t.file("103/stat", "garbage");
    assert_eq!(children_in(&t.0, 42), [100, 101]);
    assert!(children_in(&t.0.join("missing"), 42).is_empty());
}

#[test]
fn xfce_override_and_legacy_power_managers() {
    let t = Tmp::new("override");
    for p in ["app", "xfce4-power-manager"] {
        t.program(p);
    }
    let bins = vec![t.0.join("bin")];
    t.file("a/forced.desktop", "[Desktop Entry]\nExec=app\nOnlyShowIn=GNOME;\nX-XFCE-Autostart-Override=true\n");
    t.file("a/notforced.desktop", "[Desktop Entry]\nExec=app\nNotShowIn=THANKSOS;\nX-XFCE-Autostart-Override=true\n");
    t.file("a/hidden.desktop", "[Desktop Entry]\nExec=app\nHidden=true\nX-XFCE-Autostart-Override=true\n");
    t.file("a/plain.desktop", "[Desktop Entry]\nExec=app\nOnlyShowIn=GNOME;\n");
    t.file("a/off.desktop", "[Desktop Entry]\nExec=app\nX-GNOME-Autostart-enabled=false\n");
    t.file("a/xfpm.desktop", "[Desktop Entry]\nExec=xfce4-power-manager\nOnlyShowIn=XFCE;\n");
    let mut list = scan_autostart(&[t.0.join("a")], &["THANKSOS".into(), "XFCE".into()], &bins);
    let of = |list: &[AutostartEntry], id: &str| {
        list.iter().find(|e| e.id == format!("{id}.desktop")).unwrap().decision.clone()
    };
    assert_eq!(of(&list, "forced"), Decision::Run, "turned on in the previous desktop");
    assert_eq!(of(&list, "notforced"), Decision::Run);
    assert_eq!(of(&list, "hidden"), Decision::Skip("hidden"), "Hidden still wins");
    assert_eq!(of(&list, "plain"), Decision::Skip("for other desktops"));
    assert_eq!(of(&list, "off"), Decision::Skip("switched off"));
    assert_eq!(of(&list, "xfpm"), Decision::Run);
    suppress_superseded(&mut list, false);
    assert_eq!(of(&list, "xfpm"), Decision::Run, "no native power manager: left alone");
    suppress_superseded(&mut list, true);
    assert_eq!(of(&list, "xfpm"), Decision::Skip("superseded by thanksos-power"));
    assert_eq!(of(&list, "forced"), Decision::Run);
}

#[test]
fn failed_or_enabled_units_count_right() {
    assert!(unit_counts_as_running("loaded", "active", "enabled"));
    assert!(unit_counts_as_running("loaded", "activating", "static"));
    assert!(unit_counts_as_running("loaded", "inactive", "enabled"), "enabled, starts soon");
    assert!(!unit_counts_as_running("loaded", "failed", "enabled"), "enabled but failed");
    assert!(!unit_counts_as_running("loaded", "inactive", "disabled"));
    assert!(!unit_counts_as_running("not-found", "inactive", ""));
}

#[test]
fn foreground_services_always_come_back_and_essentials_never_give_up() {
    let t = Tmp::new("always");
    t.program("thanksos-wm");
    let list = build_services(&cfg(json!({})), &[t.0.join("bin")]);
    for s in &list {
        let want = if s.name == "thanksos-power" {
            Restart::OnFailure
        } else {
            Restart::Always
        };
        assert_eq!(s.restart, want, "{}", s.name);
    }
    let c = cfg(json!({"restart_limit": 1, "restart_base_ms": 100, "restart_cap_ms": 1000}));
    let mut sup = Supervisor::new(&c);
    sup.phase = Phase::Up;
    sup.services = vec![
        Service::new(WM, vec!["thanksos-wm".into()], Restart::Always),
        Service::new("thanksos-osd", vec!["thanksos-osd".into()], Restart::Always),
    ];
    let now = Instant::now();
    for (i, pid) in [(0usize, 4_000_001), (1, 4_000_002)] {
        sup.services[i].pid = pid;
        sup.services[i].state = State::Running;
        sup.services[i].started = Some(now);
    }
    // A clean end of a foreground service is a restart too.
    sup.on_exit(4_000_001, Exit::Code(0), now);
    assert_eq!(sup.services[0].state, State::Backoff(now + Duration::from_millis(100)));
    sup.services[0].pid = 4_000_001;
    sup.on_exit(4_000_001, Exit::Signal(libc::SIGTERM), now);
    assert_eq!(sup.services[0].state, State::Backoff(now + ESSENTIAL_RETRY), "slows down, never gives up");
    sup.on_exit(4_000_002, Exit::Code(1), now);
    sup.services[1].pid = 4_000_002;
    sup.on_exit(4_000_002, Exit::Code(1), now);
    assert_eq!(sup.services[1].state, State::Failed);
    // A failed service can be started again by hand (here it is not installed, so it backs off).
    sup.dirs = vec![t.0.join("empty")];
    assert!(sup.restart_service("thanksos-osd", now).is_ok());
    assert_eq!(sup.services[1].crashes, 1, "a fresh count");
    assert!(sup.restart_service("nope", now).is_err());
    sup.services[1].state = State::Running;
    assert!(sup.restart_service("thanksos-osd", now).is_err(), "running");
}

/// A real child in its own process group, booked like a service.
fn sleeper() -> std::process::Child {
    Command::new("sleep").arg("30").process_group(0).spawn().unwrap()
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn reap(child: &mut std::process::Child, sup: &mut Supervisor, now: Instant) {
    let end = Instant::now() + Duration::from_secs(5);
    while matches!(child.try_wait(), Ok(None)) {
        assert!(Instant::now() < end, "child did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
    sup.on_exit(child.id() as i32, Exit::Signal(libc::SIGTERM), now);
}

#[test]
fn restart_or_power_off_keeps_the_polkit_agent_until_the_request_is_done() {
    let mut sup = Supervisor::new(&cfg(json!({"shutdown_timeout_ms": 5000})));
    let (mut wm, mut agent, mut bar) = (sleeper(), sleeper(), sleeper());
    sup.services = vec![
        Service::new(WM, vec!["wm".into()], Restart::Always),
        Service::new("thanksos-polkit-agent", vec!["agent".into()], Restart::Always),
        Service::new("thanksos-taskbar", vec!["bar".into()], Restart::Always),
    ];
    for (s, c) in sup.services.iter_mut().zip([&wm, &agent, &bar]) {
        s.pid = c.id() as i32;
        s.state = State::Running;
    }
    sup.phase = Phase::Up;
    let now = Instant::now();
    sup.begin_stop_holding(now, &["thanksos-polkit-agent"]);
    reap(&mut bar, &mut sup, now);
    assert!(alive(agent.id() as i32) && alive(wm.id() as i32));
    sup.tick(now, false);
    assert!(sup.power_due(), "the programs are gone: time for the request");
    assert!(!sup.all_gone());
    assert_eq!(sup.next_deadline(now), None, "waits for the request without waking");
    assert!(alive(agent.id() as i32), "the prompt can still be answered");
    sup.power_done(now);
    reap(&mut agent, &mut sup, now);
    assert!(alive(wm.id() as i32), "the window manager goes last");
    sup.tick(now, false);
    reap(&mut wm, &mut sup, now);
    assert!(sup.all_gone());
}

#[test]
fn logout_ends_within_a_bounded_time_even_with_a_stuck_child() {
    let c = cfg(json!({"shutdown_timeout_ms": 1000}));
    let mut sup = Supervisor::new(&c);
    sup.services = vec![
        Service::new(WM, vec!["wm".into()], Restart::Always),
        Service::new("thanksos-osd", vec!["osd".into()], Restart::Always),
    ];
    // Pids that never answer and never end: as good as a child stuck in the kernel.
    for (s, pid) in sup.services.iter_mut().zip([4_100_001, 4_100_002]) {
        s.pid = pid;
        s.state = State::Running;
    }
    sup.apps.insert(4_100_003, "app".into());
    sup.phase = Phase::Up;
    let t0 = Instant::now();
    sup.begin_stop(t0);
    let mut now = t0;
    let mut steps = 0;
    while !sup.all_gone() {
        steps += 1;
        assert!(steps < 1000, "never ends");
        let at = sup.next_deadline(now).expect("a deadline while stopping");
        assert!(at >= now, "deadline in the past");
        now = at.max(now + Duration::from_millis(1));
        sup.tick(now, false);
    }
    let took = now - t0;
    assert!(took <= 2 * (Duration::from_millis(1000) + KILL_GRACE) + 2 * KILL_STEP, "{took:?}");
    assert!(sup.services.iter().all(|s| s.pid == 0));
}

#[test]
fn bounded_helpers_are_ended_at_their_deadline() {
    let t = Tmp::new("bounded");
    let p = t.file("bin/hang", "#!/bin/sh\nexec sleep 30\n");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    let mut sup = Supervisor::new(&cfg(json!({})));
    sup.dirs = vec![t.0.join("bin")];
    let now = Instant::now();
    let pid = sup.run_app_bounded(&["hang".to_string()], Duration::from_millis(50), now).unwrap();
    assert!(sup.app_running(pid));
    assert_eq!(sup.next_deadline(now), Some(now + Duration::from_millis(50)));
    sup.tick(now + Duration::from_millis(60), false);
    let mut status = 0;
    // SAFETY: our own child.
    assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
    assert!(libc::WIFSIGNALED(status) && libc::WTERMSIG(status) == libc::SIGKILL);
    sup.on_exit(pid, Exit::from_wait(status), now);
    assert!(!sup.app_running(pid));
    assert_eq!(sup.next_deadline(now), None);
}
