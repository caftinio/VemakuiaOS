// Tests moved from src/wall.rs (module `tests`). Compiled only in test builds.
use super::*;

fn resident(comm: &str, line: &str) -> bool {
    is_resident_cmdline(comm, &line.split(' ').map(str::to_string).collect::<Vec<_>>())
}

#[test]
fn resident_daemons_never_go_on_the_wall() {
    for app in [
        "thanksos-snip", "thanksos-clipboard", "thanksos-taskmgr", "thanksos-search-ui", "thanksos-filedialog",
        "thanksos-startmenu", "thanksos-alttab", "thanksos-osd",
    ] {
        assert!(is_resident_shell_daemon(0, app), "{app} by window class");
        // The kernel keeps 15 characters of a process name.
        let comm = &app[..app.len().min(15)];
        for flag in ["--daemon", "--hidden", "--resident", "--serve"] {
            assert!(resident(comm, &format!("/usr/bin/{app} {flag}")), "{app} {flag}");
        }
    }
    assert!(resident("thanksos-shell-bin", "/usr/lib/thanksos-os/thanksos-shell-bin thanksos-snip --daemon"));
    assert!(resident("thanksos-brand-new", "thanksos-brand-new --daemon"), "later programs need no entry");
    assert!(!resident("mousepad", "/usr/bin/mousepad notes.txt"), "an ordinary window");
    assert!(!resident("game", "./game --daemon"), "not one of ours");
}

#[test]
fn protected_and_portal_daemons_never_go_on_the_wall() {
    // Protected PIDs (PID 1 and self) must never be kept on the Wall.
    assert!(should_exclude_from_wall(1, "ordinary-app"));
    assert!(should_exclude_from_wall(std::process::id(), "ordinary-app"));
    assert!(should_exclude_from_wall_info(
        true,
        "ordinary-app",
        "ordinary-app",
        &[],
        "",
    ));

    // Portal, polkit, prompt, and keyring services must never stick on the Wall,
    // whether matched by WM_CLASS (app_id), full comm, 15-char kernel comm, argv[0], or exe.
    let portal_names = [
        "xdg-desktop-portal",
        "xdg-desktop-portal-gtk",
        "xdg-desktop-portal-kde",
        "xdg-desktop-portal-gtk.desktop",
        "xdg-document-portal",
        "xdg-permission-store",
        "polkit-gnome-authentication-agent-1",
        "polkit-kde-authentication-agent-1",
        "gcr-prompter",
        "pinentry",
        "pinentry-gtk-2",
        "pinentry-qt",
        "kwalletd5",
        "kwalletd6",
        "gnome-keyring-daemon",
    ];
    for name in portal_names {
        assert!(
            should_exclude_from_wall(0, name),
            "{name} must be excluded by app_id"
        );
        assert!(
            should_exclude_from_wall_info(false, "dialog", name, &[], ""),
            "{name} must be excluded by comm"
        );
        let comm15: String = name.chars().take(15).collect();
        assert!(
            should_exclude_from_wall_info(false, "dialog", &comm15, &[], ""),
            "{name} (15-char comm `{comm15}`) must be excluded"
        );
        let exe = format!("/usr/libexec/{name}");
        assert!(
            should_exclude_from_wall_info(false, "dialog", "worker", std::slice::from_ref(&exe), ""),
            "{name} must be excluded by argv[0]"
        );
        assert!(
            should_exclude_from_wall_info(false, "dialog", "worker", &[], &exe),
            "{name} must be excluded by exe"
        );
    }

    // Ordinary user apps remain eligible for the Hidden-Process Wall.
    for normal in ["firefox", "steam_app_730", "vlc", "thanksos-notepad"] {
        assert!(
            !should_exclude_from_wall_info(
                false,
                normal,
                normal,
                &[format!("/usr/bin/{normal}")],
                &format!("/usr/bin/{normal}"),
            ),
            "{normal} must remain eligible for the Wall"
        );
    }
}

#[test]
fn dismiss_wall_entry_and_pid_remove_cleanly() {
    let mk_entry = |xid: Window, pid: u32, app: &str| WallEntry {
        xid,
        pid,
        starttime: 100,
        comm: app.into(),
        app_id: app.into(),
        title: app.into(),
        icon: None,
        is_game: false,
        game_reason: String::new(),
        steam_app_id: None,
        pending_until: None,
        kill_escalate_at: None,
    };

    let mut entries: HashMap<Window, WallEntry> = HashMap::new();
    entries.insert(101, mk_entry(101, 5001, "stuck-app"));
    entries.insert(102, mk_entry(102, 5001, "stuck-app"));
    entries.insert(201, mk_entry(201, 5002, "other-app"));
    let mut order = vec![101, 102, 201, 999];

    let res = dismiss_wall_entry(&mut entries, &mut order, 101).expect("entry 101 dismissed");
    assert_eq!(res.action, "dismiss");
    assert_eq!(res.pid, 5001);
    assert!(res.ok && !res.refused);
    assert!(!entries.contains_key(&101));
    assert!(!entries.contains_key(&102), "sibling wall entry for same PID must also clear");
    assert!(entries.contains_key(&201), "unrelated wall entry must remain");
    assert_eq!(order, vec![201, 999]);

    let res2 = dismiss_wall_pid(&mut entries, &mut order, 5002).expect("pid 5002 dismissed");
    assert_eq!(res2.action, "dismiss");
    assert_eq!(res2.pid, 5002);
    assert!(res2.ok);
    assert!(entries.is_empty());
    assert_eq!(order, vec![999]);

    assert!(dismiss_wall_entry(&mut entries, &mut order, 101).is_none());
    assert!(dismiss_wall_pid(&mut entries, &mut order, 5002).is_none());
}

#[test]
fn wall_pid_monitor_wakes_on_exit_and_closes_fd_on_removal() {
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .expect("spawn sleep child");
    let pid = child.id();
    let st = read_stat(pid).expect("child /proc stat");

    let mut entries: HashMap<Window, WallEntry> = HashMap::new();
    entries.insert(
        777,
        WallEntry {
            xid: 777,
            pid,
            starttime: st.starttime,
            comm: st.comm,
            app_id: "sleep".into(),
            title: "sleep".into(),
            icon: None,
            is_game: false,
            game_reason: String::new(),
            steam_app_id: None,
            pending_until: None,
            kill_escalate_at: None,
        },
    );

    let mut mon = WallPidMonitor::new();
    mon.sync(&entries);
    assert_eq!(mon.tracked_count(), 1);
    assert!(!mon.has_fallback_pids(), "pidfd_open should succeed for live child");

    let mut pfds = Vec::new();
    let keys = mon.append_poll_fds(&mut pfds);
    assert_eq!(keys, vec![(pid, st.starttime)]);
    assert_eq!(pfds.len(), 1);
    let raw_fd = pfds[0].fd;

    // While child is alive, poll(0) must return 0 (no spurious wakeup).
    let rc_alive = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 0) };
    assert_eq!(rc_alive, 0, "live child pidfd must stay quiet in poll");

    // Kill child -> pidfd must become immediately readable (POLLIN).
    let _ = child.kill();
    let _ = child.wait();
    let rc_dead = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 500) };
    assert_eq!(rc_dead, 1, "exited child pidfd must wake poll immediately");
    assert_ne!(pfds[0].revents & libc::POLLIN, 0);

    // Removing the wall entry must drop and close the pidfd cleanly.
    entries.clear();
    mon.sync(&entries);
    assert_eq!(mon.tracked_count(), 0);
    assert!(!mon.has_fallback_pids());
    let closed_check = unsafe { libc::fcntl(raw_fd, libc::F_GETFD) };
    assert_eq!(closed_check, -1, "removed wall entry must close its pidfd");
}

#[test]
fn wall_pid_monitor_falls_back_when_pidfd_open_fails() {
    let mut entries: HashMap<Window, WallEntry> = HashMap::new();
    entries.insert(
        888,
        WallEntry {
            xid: 888,
            pid: 0,
            starttime: 42,
            comm: "gone".into(),
            app_id: "gone".into(),
            title: "gone".into(),
            icon: None,
            is_game: false,
            game_reason: String::new(),
            steam_app_id: None,
            pending_until: None,
            kill_escalate_at: None,
        },
    );
    let mut mon = WallPidMonitor::new();
    mon.sync(&entries);
    assert_eq!(mon.tracked_count(), 1);
    assert!(mon.has_fallback_pids());
    let mut pfds = Vec::new();
    let keys = mon.append_poll_fds(&mut pfds);
    assert!(keys.is_empty() && pfds.is_empty());
}
