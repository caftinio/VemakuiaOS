// Tests moved from src/main.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn only_the_print_macros_broken_pipe_panic_is_swallowed() {
    let epipe = libc::EPIPE;
    assert!(is_closed_stdio_pipe_panic(&format!(
        "failed printing to stdout: Broken pipe (os error {epipe})"
    )));
    assert!(is_closed_stdio_pipe_panic(&format!(
        "failed printing to stderr: Broken pipe (os error {epipe})"
    )));
    assert!(!is_closed_stdio_pipe_panic(
        "failed printing to stdout: No space left on device (os error 28)"
    ));
    assert!(!is_closed_stdio_pipe_panic(&format!(
        "index out of bounds (os error {epipe})"
    )));
    assert!(!is_closed_stdio_pipe_panic(""));
}

#[test]
fn test_all_applets_registered_and_unique() {
    assert_eq!(APPLETS.len(), 42, "expected 42 applets, got {}", APPLETS.len());
    let mut seen = std::collections::BTreeSet::new();
    for &name in APPLETS {
        assert!(seen.insert(name), "duplicate applet name: {name}");
        assert!(lookup_applet(name).is_some(), "missing dispatch arm for {name}");
    }
    // Also check -rs suffixes resolve cleanly
    assert!(lookup_applet("thanksos-taskbar-rs").is_some());
    assert!(lookup_applet("thanksos-powerd-rs").is_some());
    assert!(lookup_applet("thanksos-polkit-agent-rs").is_some());
    assert!(lookup_applet("thanksos-shell-rs").is_some());
    assert!(lookup_applet("thanksos-archive-rs").is_some());
    assert!(lookup_applet("thanksos-arcworker-rs").is_some());
}
