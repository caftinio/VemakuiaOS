// Tests moved from src/cooling.rs (module `ancestry_tests`). Compiled only in test builds.
use super::*;

fn fake_proc(base: &Path, pid: u32, ppid: u32, comm: &str, environ: Option<&[u8]>, uid: u32) {
    let d = base.join(pid.to_string());
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("stat"), format!("{pid} ({comm}) S {ppid} 0 0")).unwrap();
    fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
    fs::write(
        d.join("status"),
        format!("Name:\t{comm}\nPPid:\t{ppid}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
    )
    .unwrap();
    if let Some(e) = environ {
        fs::write(d.join("environ"), e).unwrap();
    }
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!("thanksos-power-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    base
}

/// `thanksos-power --daemon` as `thanksos-power.service`: its parent is `systemd --user`, whose
/// `environ` is unreadable (non-dumpable) although it runs as the same user.
#[test]
fn user_service_manager_parent_is_not_automation() {
    let base = scratch("user-systemd");
    fake_proc(&base, 1367, 1, "systemd", None, 1000);
    fs::write(base.join("1367/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    assert!(!ancestry_is_automation_in(&base, 1367));
    fs::write(base.join("1367/cmdline"), b"/lib/systemd/systemd\0--user\0").unwrap();
    assert!(!ancestry_is_automation_in(&base, 1367));
    // Same shape but not the real service manager: still fails closed.
    fs::write(base.join("1367/cmdline"), b"/home/u/systemd\0--user\0").unwrap();
    assert!(ancestry_is_automation_in(&base, 1367));
    fake_proc(&base, 1368, 900, "systemd", None, 1000);
    fs::write(base.join("1368/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    assert!(ancestry_is_automation_in(&base, 1368), "a nested 'systemd' is not the session boundary");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn unreadable_same_user_shell_still_fails_closed() {
    let base = scratch("bash");
    fake_proc(&base, 800, 1, "bash", None, 1000);
    fs::write(base.join("800/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    assert!(ancestry_is_automation_in(&base, 800));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn agent_markers_still_refuse() {
    // On ourselves.
    let os = |k: &str, v: &str| (std::ffi::OsString::from(k), std::ffi::OsString::from(v));
    assert!(env_is_automation([os("HOME", "/h"), os("THANKSOS_AGENT_READONLY", "1")]));
    assert!(!env_is_automation([os("HOME", "/h"), os("THANKSOS_AGENT_READONLY", "")]));
    assert!(!env_is_automation([os("HOME", "/h"), os("DISPLAY", ":0")]));
    // On a readable ancestor, even with `systemd --user` further up.
    let base = scratch("agent");
    fake_proc(&base, 1367, 1, "systemd", None, 1000);
    fs::write(base.join("1367/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    fake_proc(&base, 900, 1367, "bash", Some(b"THANKSOS_AGENT_READONLY=1\0HOME=/h\0"), 1000);
    fake_proc(&base, 901, 900, "env", Some(b""), 1000);
    assert!(ancestry_is_automation_in(&base, 900));
    assert!(ancestry_is_automation_in(&base, 901));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn launching_ancestry_marks_an_emptied_environment() {
    let base = std::env::temp_dir().join(format!("thanksos-power-ancestry-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    // marked shell (300) -> env -i wrapper (400) -> us
    fake_proc(&base, 300, 200, "bash", Some(b"THANKSOS_AGENT_READONLY=1\0HOME=/h\0"), 1000);
    fake_proc(&base, 200, 1, "systemd", None, 1000);
    fs::write(base.join("200/cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    fake_proc(&base, 400, 300, "env", Some(b""), 1000);
    assert!(ancestry_is_automation_in(&base, 400));
    // clean session: shell started by the session manager under systemd
    fake_proc(&base, 500, 200, "bash", Some(b"HOME=/h\0"), 1000);
    assert!(!ancestry_is_automation_in(&base, 500));
    // reparented to init: no launching session left
    assert!(!ancestry_is_automation_in(&base, 1));
    // unreadable root-owned parent (login manager) is the boundary
    fake_proc(&base, 600, 1, "lightdm", None, 0);
    assert!(!ancestry_is_automation_in(&base, 600));
    // unreadable parent of the same user fails closed
    fake_proc(&base, 700, 1, "mystery", None, 1000);
    assert!(ancestry_is_automation_in(&base, 700));
    let _ = fs::remove_dir_all(&base);
}
