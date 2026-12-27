// Tests moved from src/idle.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn idle_main_loop_sleeps_without_timeout() {
    assert_eq!(loop_poll_ms(false, true), -1);
    assert_eq!(loop_poll_ms(true, true), 0);
    assert_eq!(loop_poll_ms(true, false), 0);
    assert_eq!(loop_poll_ms(false, false), 1000);
}

#[test]
fn launched_children_are_reaped() {
    let child = Command::new("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn true");
    let pid = child.id() as libc::pid_t;
    reap_in_background(child);
    let dl = Instant::now() + Duration::from_secs(5);
    let mut gone = false;
    while Instant::now() < dl {
        // A zombie keeps its /proc entry; a reaped child has none.
        if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
            gone = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(gone, "launched child stayed a zombie");
}
