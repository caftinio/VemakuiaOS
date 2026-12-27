// Tests moved from src/pty.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_prompt_sel_and_delete_span_bytes() {
    let ps = PromptSel {
        row: 0,
        anchor: 20,
        active: 15,
    };
    assert_eq!(ps.range(), (15, 20));
    // Cursor already at sel_end (20): just 5 backspaces
    assert_eq!(
        PtyPane::build_delete_span_bytes(20, 15, 20),
        vec![0x7f; 5]
    );
    // Cursor at sel_start (15): 5 right arrows + 5 backspaces
    let mut expected = b"\x1b[C".repeat(5);
    expected.extend_from_slice(&[0x7f; 5]);
    assert_eq!(PtyPane::build_delete_span_bytes(15, 15, 20), expected);
    // Cursor past sel_end (26): 6 left arrows + 5 backspaces
    let mut expected2 = b"\x1b[D".repeat(6);
    expected2.extend_from_slice(&[0x7f; 5]);
    assert_eq!(PtyPane::build_delete_span_bytes(26, 15, 20), expected2);
}

#[test]
fn test_closed_pane_shell_is_reaped_not_left_as_zombie() {
    let args = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        // Ignore SIGHUP for a moment so the shell is still running at drop time.
        "trap '' HUP; sleep 0.3".to_string(),
    ];
    let pane = PtyPane::spawn(1, 40, 10, true, 1000, None, Some(&args)).expect("spawn pane");
    let pid = pane.child_pid;
    std::thread::sleep(std::time::Duration::from_millis(80));
    drop(pane);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        reap_closed_shells();
        let pending = PENDING_REAP.lock().unwrap().iter().any(|&(p, _)| p == pid);
        if !pending {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "shell {pid} never reaped");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // No zombie entry is left in the process table.
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    assert!(!stat.contains(") Z "), "zombie left behind: {stat}");
}

/// A closed pane's shell that ignores SIGHUP forever is SIGKILLed after
/// `REAP_KILL_AFTER`, so it neither lingers nor keeps the loop waking up.
#[test]
fn test_closed_shell_ignoring_hup_is_killed_and_reaped() {
    let args = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        "trap '' HUP; exec sleep 30".to_string(),
    ];
    let pane = PtyPane::spawn(3, 40, 10, true, 1000, None, Some(&args)).expect("spawn pane");
    let pid = pane.child_pid;
    std::thread::sleep(std::time::Duration::from_millis(80));
    drop(pane);
    let deadline = std::time::Instant::now() + REAP_KILL_AFTER + std::time::Duration::from_secs(5);
    loop {
        reap_closed_shells();
        let pending = PENDING_REAP.lock().unwrap().iter().any(|&(p, _)| p == pid);
        if !pending {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "stubborn shell {pid} never killed");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists(), "pid {pid} still exists");
}

#[test]
fn test_selected_text_skips_wide_spacers() {
    let args = vec!["/bin/sh".to_string(), "-c".to_string(), "sleep 2".to_string()];
    let mut pane = PtyPane::spawn(2, 20, 4, true, 1000, None, Some(&args)).expect("spawn pane");
    pane.grid.feed("a日本b".as_bytes());
    pane.sel_start = Some((0, 0));
    pane.sel_end = Some((0, 5));
    assert_eq!(pane.selected_text(), "a日本b");
}

#[test]
fn test_paste_bytes_strips_esc_c0_c1_and_preserves_utf8() {
    // Attempting bracketed-paste breakout with ESC or C1 CSI must fail cleanly.
    let payload = "hello\x1b[201~;rm -rf /\u{009b}201~!\x03\x07\x7f\t\n\rПривіт";
    let bracketed = paste_bytes(payload, true);
    let s = std::str::from_utf8(&bracketed).unwrap();
    assert!(s.starts_with("\x1b[200~"));
    assert!(s.ends_with("\x1b[201~"));
    let inner = &s["\x1b[200~".len()..s.len() - "\x1b[201~".len()];
    assert_eq!(inner, "hello[201~;rm -rf /201~!\t\n\rПривіт");
    assert!(!inner.contains('\x1b'));
    assert!(!inner.contains('\x03'));
    assert!(!inner.contains('\u{009b}'));
    assert_eq!(paste_bytes("\x1b\x00\u{009b}", true), Vec::<u8>::new());
}

#[test]
fn test_pty_child_sigpipe_is_default() {
    let args = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        "yes | head -n 1".to_string(),
    ];
    let mut pane = PtyPane::spawn(9, 40, 10, true, 1000, None, Some(&args)).expect("spawn");
    let dl = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while pane.alive && std::time::Instant::now() < dl {
        let mut pfd = libc::pollfd {
            fd: pane.master_fd,
            events: libc::POLLIN | libc::POLLHUP,
            revents: 0,
        };
        unsafe { libc::poll(&mut pfd, 1, 50) };
        pane.read_available();
    }
    assert!(!pane.alive, "yes | head -n 1 must exit cleanly instead of hanging on SIGPIPE");
}

#[test]
fn test_read_available_caps_per_tick() {
    let args = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        "dd if=/dev/zero bs=65536 count=8 2>/dev/null | tr '\\0' 'A'".to_string(),
    ];
    let mut pane = PtyPane::spawn(10, 40, 10, true, 1000, None, Some(&args)).expect("spawn");
    std::thread::sleep(std::time::Duration::from_millis(120));
    // One call reads at most 256 KiB; pane stays alive/readable for remaining bytes.
    assert!(pane.read_available());
}
