// Tests moved from src/idle_inhibit.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::io::Write;

#[test]
fn js_event_filters_init_and_deadzone() {
    let init_btn = JsEvent {
        time: 10,
        value: 1,
        event_type: JS_EVENT_INIT | JS_EVENT_BUTTON,
        number: 0,
    };
    assert!(!init_btn.is_real_activity());

    let init_axis = JsEvent {
        time: 11,
        value: 32000,
        event_type: JS_EVENT_INIT | JS_EVENT_AXIS,
        number: 0,
    };
    assert!(!init_axis.is_real_activity());

    let drift = JsEvent {
        time: 12,
        value: 1500,
        event_type: JS_EVENT_AXIS,
        number: 0,
    };
    assert!(!drift.is_real_activity());

    let big_axis_pos = JsEvent {
        time: 13,
        value: 20000,
        event_type: JS_EVENT_AXIS,
        number: 1,
    };
    assert!(big_axis_pos.is_real_activity());

    let big_axis_min = JsEvent {
        time: 14,
        value: i16::MIN,
        event_type: JS_EVENT_AXIS,
        number: 1,
    };
    assert!(big_axis_min.is_real_activity());

    let button_press = JsEvent {
        time: 15,
        value: 1,
        event_type: JS_EVENT_BUTTON,
        number: 2,
    };
    assert!(button_press.is_real_activity());

    let roundtrip = JsEvent::from_bytes(button_press.to_bytes());
    assert_eq!(roundtrip, button_press);
}

#[test]
fn gamepad_tracker_reads_js_packets_and_expires_after_60s() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-lock-gp-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let js0 = dir.join("js0");
    // Write only synthetic INIT events first -> must not trigger activity.
    {
        let mut f = File::create(&js0).unwrap();
        let ev = JsEvent {
            time: 1,
            value: 1,
            event_type: JS_EVENT_INIT | JS_EVENT_BUTTON,
            number: 0,
        };
        f.write_all(&ev.to_bytes()).unwrap();
    }

    let t0 = Instant::now();
    let mut tracker = GamepadTracker::with_dir(dir.clone());
    assert!(!tracker.poll(t0), "INIT burst must not count as activity");

    // Now write a real button press -> activates 60s inhibition window.
    {
        let mut f = File::create(&js0).unwrap();
        let ev = JsEvent {
            time: 2,
            value: 1,
            event_type: JS_EVENT_BUTTON,
            number: 0,
        };
        f.write_all(&ev.to_bytes()).unwrap();
    }
    assert!(tracker.poll(t0));
    assert!(should_inhibit_idle(false, tracker.last_activity(), t0 + Duration::from_secs(59)));
    assert!(!should_inhibit_idle(false, tracker.last_activity(), t0 + Duration::from_secs(60)));
    assert!(should_inhibit_idle(true, None, t0 + Duration::from_secs(120)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn x11_fullscreen_probe_reads_root_property_and_ewmh_fallback() {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use x11rb::protocol::xproto::{CreateWindowAux, PropMode, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    // Pick a private hidden display >= :100.
    let mut xvfb = None;
    for d in 565..=569 {
        if Path::new(&format!("/tmp/.X{d}-lock")).exists()
            || Path::new(&format!("/tmp/.X11-unix/X{d}")).exists()
        {
            continue;
        }
        let disp = format!(":{d}");
        let Ok(mut child) = Command::new("prlimit")
            .args(["--core=1:1", "Xvfb", &disp, "-screen", "0", "800x600x24", "-ac", "-noreset"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let dl = Instant::now() + Duration::from_secs(3);
        let mut ready = false;
        while Instant::now() < dl {
            if Path::new(&format!("/tmp/.X11-unix/X{d}")).exists() {
                ready = true;
                break;
            }
            if child.try_wait().ok().flatten().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if ready {
            xvfb = Some((child, disp));
            break;
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    let Some((mut child, disp)) = xvfb else { return };

    let check = (|| -> Result<(), String> {
        let probe = X11FullscreenProbe::open(Some(&disp))
            .ok_or_else(|| "cannot connect X11FullscreenProbe".to_string())?;
        let (conn, screen) = RustConnection::connect(Some(&disp)).map_err(|e| e.to_string())?;
        let root = conn.setup().roots[screen].root;
        let a = FullscreenAtoms::intern(&conn).ok_or_else(|| "intern atoms".to_string())?;

        // Initially neither property exists -> false.
        assert!(!probe.is_fullscreen_active());

        // Spoofed _THANKSOS_FULLSCREEN_ACTIVE=1 with no WM or active window MUST be ignored.
        conn.change_property32(PropMode::REPLACE, root, a.thanksos_fullscreen_active, AtomEnum::CARDINAL, &[1])
            .map_err(|e| e.to_string())?;
        conn.sync().map_err(|e| e.to_string())?;
        assert!(
            !probe.is_fullscreen_active(),
            "spoofed _THANKSOS_FULLSCREEN_ACTIVE=1 without live WM & fullscreen window must not inhibit"
        );

        // Establish valid _NET_SUPPORTING_WM_CHECK window.
        let wm_win = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            wm_win,
            root,
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .map_err(|e| e.to_string())?;
        conn.change_property32(PropMode::REPLACE, root, a.net_supporting_wm_check, AtomEnum::WINDOW, &[wm_win])
            .map_err(|e| e.to_string())?;
        conn.change_property32(PropMode::REPLACE, wm_win, a.net_supporting_wm_check, AtomEnum::WINDOW, &[wm_win])
            .map_err(|e| e.to_string())?;

        // Unmapped _NET_ACTIVE_WINDOW with _NET_WM_STATE_FULLSCREEN -> must NOT inhibit.
        let win = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            win,
            root,
            0,
            0,
            400,
            300,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .map_err(|e| e.to_string())?;
        conn.change_property32(PropMode::REPLACE, root, a.net_active_window, AtomEnum::WINDOW, &[win])
            .map_err(|e| e.to_string())?;
        conn.change_property32(
            PropMode::REPLACE,
            win,
            a.net_wm_state,
            AtomEnum::ATOM,
            &[a.net_wm_state_fullscreen],
        )
        .map_err(|e| e.to_string())?;
        conn.sync().map_err(|e| e.to_string())?;
        assert!(!probe.is_fullscreen_active(), "unmapped window must not inhibit");

        // Mapping the fullscreen active window makes it viewable -> true.
        conn.map_window(win).map_err(|e| e.to_string())?;
        conn.sync().map_err(|e| e.to_string())?;
        assert!(probe.is_fullscreen_active(), "viewable fullscreen active window must inhibit");

        // Explicit _THANKSOS_FULLSCREEN_ACTIVE = 0 overrides to false.
        conn.change_property32(PropMode::REPLACE, root, a.thanksos_fullscreen_active, AtomEnum::CARDINAL, &[0])
            .map_err(|e| e.to_string())?;
        conn.sync().map_err(|e| e.to_string())?;
        assert!(!probe.is_fullscreen_active(), "explicit _THANKSOS_FULLSCREEN_ACTIVE=0 must win");

        // Spoofed _THANKSOS_FULLSCREEN_ACTIVE = 1 with no active window MUST still be false.
        conn.delete_property(root, a.net_active_window).map_err(|e| e.to_string())?;
        conn.change_property32(PropMode::REPLACE, root, a.thanksos_fullscreen_active, AtomEnum::CARDINAL, &[1])
            .map_err(|e| e.to_string())?;
        conn.sync().map_err(|e| e.to_string())?;
        assert!(
            !probe.is_fullscreen_active(),
            "spoofed _THANKSOS_FULLSCREEN_ACTIVE=1 without viewable fullscreen window must not inhibit"
        );

        Ok(())
    })();

    let pid = child.id();
    if let Ok(cmd) = fs::read(format!("/proc/{pid}/cmdline")) {
        if String::from_utf8_lossy(&cmd).contains(&disp) {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    let _ = child.wait();
    check.unwrap();
}
