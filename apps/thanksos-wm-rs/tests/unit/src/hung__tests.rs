// Tests moved from src/hung.rs (module `tests`). Compiled only in test builds.
use super::*;

fn vec_s(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn parse_args_accepts_hex_and_decimal_window_ids() {
    let hex = HungDialogArgs::parse(&vec_s(&[
        "--window",
        "0x2a0004",
        "--pid",
        "12345",
        "--title",
        "My Editor",
    ]))
    .unwrap();
    assert_eq!(hex.window, 0x2a0004);
    assert_eq!(hex.pid, 12345);
    assert_eq!(hex.title, "My Editor");

    let dec = HungDialogArgs::parse(&vec_s(&["--window", "4242"])).unwrap();
    assert_eq!(dec.window, 4242);
    assert_eq!(dec.pid, 0);
    assert_eq!(dec.title, "");

    let upper_hex = HungDialogArgs::parse(&vec_s(&["--window", "0X1F"])).unwrap();
    assert_eq!(upper_hex.window, 0x1f);
}

#[test]
fn parse_args_rejects_missing_zero_or_unknown() {
    assert!(HungDialogArgs::parse(&[]).is_err());
    assert!(HungDialogArgs::parse(&vec_s(&["--window", "0"])).is_err());
    assert!(HungDialogArgs::parse(&vec_s(&["--window", "0x0"])).is_err());
    assert!(HungDialogArgs::parse(&vec_s(&["--window", "nope"])).is_err());
    assert!(HungDialogArgs::parse(&vec_s(&["--window", "12", "--pid", "abc"])).is_err());
    assert!(HungDialogArgs::parse(&vec_s(&["--window", "12", "--bogus"])).is_err());
}

#[test]
fn display_title_handles_empty_and_strips_existing_suffix() {
    assert_eq!(display_title(""), "This application");
    assert_eq!(display_title("   "), "This application");
    assert_eq!(display_title("Text Pad"), "Text Pad");
    assert_eq!(display_title("Text Pad (Not Responding)"), "Text Pad");
    assert_eq!(display_title("Text Pad (not responding)  "), "Text Pad");
    assert_eq!(display_title("(Not Responding)"), "This application");
}

#[test]
fn argv_titles_are_bounded_and_clean() {
    assert_eq!(argv_title("Text Pad"), "Text Pad");
    assert_eq!(argv_title("a\0b\nc\u{7f}"), "abc");
    assert_eq!(argv_title("Вікно"), "Вікно");
    let huge = "ї".repeat(1_000_000);
    let t = argv_title(&huge);
    assert_eq!(t.chars().count(), MAX_TITLE_CHARS);
    // A value that starts like an option is still a plain value for the parser.
    let parsed = HungDialogArgs::parse(&vec_s(&["--window", "7", "--title", &argv_title("--pid")])).unwrap();
    assert_eq!((parsed.title.as_str(), parsed.pid), ("--pid", 0));
}

#[test]
fn decide_kill_enforces_automation_and_protected_guards() {
    assert_eq!(
        decide_kill(5000, true, false, true, 9999),
        KillDecision::RefuseAutomation
    );
    assert_eq!(
        decide_kill(1, false, false, false, 9999),
        KillDecision::RefuseProtected
    );
    assert_eq!(
        decide_kill(5000, false, true, true, 9999),
        KillDecision::RefuseProtected
    );
    assert_eq!(
        decide_kill(9999, false, false, true, 9999),
        KillDecision::RefuseProtected
    );
    assert_eq!(
        decide_kill(0, false, false, false, 9999),
        KillDecision::KillWindowOnly
    );
    assert_eq!(
        decide_kill(5000, false, false, false, 9999),
        KillDecision::KillWindowOnly
    );
    assert_eq!(
        decide_kill(5000, false, false, true, 9999),
        KillDecision::KillWindowAndPid(5000)
    );
    assert!(protected::is_protected(1));
}

#[test]
fn stopped_and_traced_processes_are_frozen_not_hung() {
    assert!(stat_is_stopped("4242 (Web Content (2)) T 1 4242 1 0 -1"));
    assert!(stat_is_stopped("4242 (traced one) t 1 4242 1 0 -1"));
    assert!(!stat_is_stopped("4242 (editor) S 1 4242 1 0 -1"));
    assert!(!stat_is_stopped("4242 (busy) R 1 4242 1 0 -1"));
    assert!(!stat_is_stopped("4242 (odd) D 1 4242 1 0 -1"));
    assert!(!stat_is_stopped("garbage"));
    assert!(!pid_is_stopped(0));
    assert!(!pid_is_stopped(1));

    let mut child = Command::new("/bin/sleep")
        .arg("30")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let pid = child.id();
    assert!(!pid_is_stopped(pid));
    // SAFETY: stopping our own direct child.
    assert_eq!(unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) }, 0);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !pid_is_stopped(pid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(pid_is_stopped(pid));
    // SAFETY: resuming our own direct child.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGCONT) };
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn resolve_target_pid_prefers_xres_and_falls_back_safely() {
    assert_eq!(resolve_target_pid(XresPid::Local(4242), 9999), 4242);
    assert_eq!(resolve_target_pid(XresPid::NoLocalPid, 9999), 0);
    assert_eq!(resolve_target_pid(XresPid::Unavailable, 4242), 4242);
    assert_eq!(resolve_target_pid(XresPid::Unavailable, 0), 0);
}
