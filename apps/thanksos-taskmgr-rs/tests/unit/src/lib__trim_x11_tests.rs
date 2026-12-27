// Tests moved from src/lib.rs (module `trim_x11_tests`). Compiled only in test builds.
use super::*;
use std::path::Path;
use std::process::Stdio;
use x11rb::protocol::xproto::ChangeWindowAttributesAux;

/// A hidden X server of this test, ended by PID.
struct Xvfb(std::process::Child, String);

impl Drop for Xvfb {
    fn drop(&mut self) {
        // SIGTERM first, so the server removes its lock file.
        if let Ok(pid) = libc::pid_t::try_from(self.0.id()) {
            // SAFETY: our own child, by PID.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        for _ in 0..40 {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_xvfb() -> Option<Xvfb> {
    for d in 150..160 {
        if Path::new(&format!("/tmp/.X{d}-lock")).exists() || Path::new(&format!("/tmp/.X11-unix/X{d}")).exists() {
            continue;
        }
        let child = Command::new("Xvfb")
            .args([&format!(":{d}"), "-nolisten", "tcp", "-noreset", "-screen", "0", "320x240x24"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut x = Xvfb(child, format!(":{d}"));
        for _ in 0..100 {
            if RustConnection::connect(Some(&x.1)).is_ok() {
                return Some(x);
            }
            if matches!(x.0.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    None
}

/// Only a listed window that still names the listed process, whose process is still the one
/// listed, and that takes `WM_DELETE_WINDOW` is asked to close.
#[test]
fn trim_asks_only_verified_windows_that_take_delete_window() {
    let Some(x) = start_xvfb() else {
        eprintln!("no free hidden Xvfb display in :150-:159; skipped");
        return;
    };
    let (conn, screen) = RustConnection::connect(Some(&x.1)).unwrap();
    let root = conn.setup().roots[screen].root;
    let atoms = XAtoms::intern(&conn).unwrap();
    let net_close = conn.intern_atom(false, b"_NET_CLOSE_WINDOW").unwrap().reply().unwrap().atom;
    // A stand-in window manager receives the close requests.
    let (wm, _) = RustConnection::connect(Some(&x.1)).unwrap();
    wm.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_REDIRECT))
        .unwrap()
        .check()
        .unwrap();

    let me = std::process::id();
    let proc_root = Path::new("/proc");
    let start = trim::read_start(proc_root, me).unwrap();
    let mk = |pid: u32, delete: bool| -> Window {
        let w = conn.generate_id().unwrap();
        conn.create_window(0, w, root, 0, 0, 10, 10, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())
            .unwrap();
        conn.change_property32(PropMode::REPLACE, w, atoms.net_wm_pid, AtomEnum::CARDINAL, &[pid]).unwrap();
        if delete {
            conn.change_property32(PropMode::REPLACE, w, atoms.wm_protocols, AtomEnum::ATOM, &[atoms.wm_delete])
                .unwrap();
        }
        w
    };
    let polite = mk(me, true);
    let no_delete = mk(me, false);
    // Listed for this process, but its _NET_WM_PID names another one now.
    let moved = mk(me.wrapping_add(1), true);
    let wins = [(polite, me), (no_delete, me), (moved, me)];
    let c = trim::Candidate { root_pid: me, name: "t".into(), pids: vec![me], starts: vec![start], mem_kb: 1 };

    assert_eq!(request_window_close(&conn, root, &atoms, net_close, proc_root, &c, &wins), 1);
    // The process behind the PID is another one than listed: nothing is asked.
    let stale = trim::Candidate { starts: vec![start + 1], ..c.clone() };
    assert_eq!(request_window_close(&conn, root, &atoms, net_close, proc_root, &stale, &wins), 0);
    conn.flush().unwrap();
    conn.get_input_focus().unwrap().reply().unwrap();
    wm.get_input_focus().unwrap().reply().unwrap();

    let mut asked = Vec::new();
    while let Ok(Some(ev)) = wm.poll_for_event() {
        if let Event::ClientMessage(m) = ev {
            if m.type_ == net_close {
                asked.push(m.window);
            }
        }
    }
    assert_eq!(asked, [polite]);
    drop(x);
}

#[test]
fn scale_change_renders_crisp_across_scales_and_preserves_tab_state() {
    use thanksos_common_rs::monitor_scale::WindowScaleValue;
    let tel = Telemetry::new();
    let cfg = TaskMgrConfig::default();
    let mut ui = UiState {
        tab: MainTab::Performance,
        search_text: "thanksos".into(),
        ..Default::default()
    };
    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = IconLoader::new();
    let pal = TmPalette::current(false);
    let mut ws = WindowScale::detached(21, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws.apply(WindowScaleValue { pct, gen: 1, monitor: 1 }).expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = (980.0 * ch.new).round() as u32;
        let h = (640.0 * ch.new).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let mut hits = Vec::new();
        render_frame_into(&mut surf, &mut text, &mut icons, &tel, &cfg, &mut ui, &pal, ch.new, &mut hits);
        assert!(!hits.is_empty());
        assert_eq!(ui.tab, MainTab::Performance);
        assert_eq!(ui.search_text, "thanksos");
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let code = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, root, win, scale)"));
    assert!(code.contains("x.win_scale.on_event(&x.conn, &ev)"));
}
