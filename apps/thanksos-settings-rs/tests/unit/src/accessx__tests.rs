// Tests moved from src/accessx.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Xvfb(Child);
impl Drop for Xvfb {
    fn drop(&mut self) {
        stop_child(&mut self.0);
    }
}

/// Stop our own child by its PID: SIGTERM first so an Xvfb removes its own lock file and
/// socket; SIGKILL only if it hangs, and then remove the lock (and socket) that still names its
/// PID. A SIGKILLed server cannot clean up, and stale locks use up the hidden display range of
/// every later test run.
fn stop_child(c: &mut Child) {
    let pid = c.id();
    // SAFETY: plain kill(2) on the PID of our own child, which is not reaped yet.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if c.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = c.kill();
    let _ = c.wait();
    let Ok(rd) = std::fs::read_dir("/tmp") else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(n) = name.to_str().and_then(|s| s.strip_prefix(".X")?.strip_suffix("-lock")) else { continue };
        if std::fs::read_to_string(e.path()).ok().and_then(|t| t.trim().parse::<u32>().ok()) == Some(pid) {
            let _ = std::fs::remove_file(e.path());
            let _ = std::fs::remove_file(format!("/tmp/.X11-unix/X{n}"));
        }
    }
}

/// A private hidden screen, never the real one.
fn xvfb() -> Option<(Xvfb, String)> {
    for n in 335..350 {
        let sock = format!("/tmp/.X11-unix/X{n}");
        if Path::new(&sock).exists() || Path::new(&format!("/tmp/.X{n}-lock")).exists() {
            continue;
        }
        let child = Command::new("prlimit")
            .args(["--core=1:1", "Xvfb", &format!(":{n}"), "-nolisten", "tcp", "-noreset"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let guard = Xvfb(child);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            if x11rb::connect(Some(&format!(":{n}"))).is_ok() {
                return Some((guard, format!(":{n}")));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    None
}

#[test]
fn switches_reach_the_x_server_one_by_one() {
    assert!(control_of("/Nope").is_none());
    let Some((_server, display)) = xvfb() else {
        eprintln!("NOT TESTED: no Xvfb");
        return;
    };
    let d = Some(display.as_str());
    let flags = || {
        let s = read_on(d).unwrap();
        [s.sticky_keys, s.slow_keys, s.bounce_keys, s.mouse_keys]
    };
    let before = {
        let c = connect(d).unwrap();
        xkb::get_controls(&c, USE_CORE_KEYBOARD).unwrap().reply().unwrap()
    };
    assert_eq!(flags(), [false; 4]);
    for (i, prop) in ["/StickyKeys", "/SlowKeys", "/BounceKeys", "/MouseKeys"].iter().enumerate() {
        set_on(d, prop, true).unwrap();
        let mut want = [false; 4];
        want[i] = true;
        assert_eq!(flags(), want, "{prop}");
        set_on(d, prop, false).unwrap();
        assert_eq!(flags(), [false; 4], "{prop}");
    }
    let c = connect(d).unwrap();
    let after = xkb::get_controls(&c, USE_CORE_KEYBOARD).unwrap().reply().unwrap();
    let rest = |r: &xkb::GetControlsReply| {
        let delays = [r.repeat_delay, r.repeat_interval, r.slow_keys_delay, r.debounce_delay, r.mouse_keys_delay];
        (r.enabled_controls, delays, r.groups_wrap, r.mouse_keys_dflt_btn, r.per_key_repeat)
    };
    assert_eq!(rest(&after), rest(&before), "only the switches are touched");
}
