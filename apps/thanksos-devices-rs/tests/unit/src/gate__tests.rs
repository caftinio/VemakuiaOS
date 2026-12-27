// Tests moved from src/gate.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = env::temp_dir().join(format!("thanksos-devices-gate-{tag}-{}-{ns}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_fake_requires_harness_and_respects_readonly() {
    static GATE_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = GATE_ENV_LOCK.lock().unwrap();
    let prev_ro = env::var_os("THANKSOS_DEVICES_READONLY");
    let prev_h = env::var_os("THANKSOS_HARNESS");

    env::remove_var("THANKSOS_DEVICES_READONLY");
    env::remove_var("THANKSOS_HARNESS");
    assert!(check(true).is_some(), "stand-in outside harness must be rejected");

    env::set_var("THANKSOS_HARNESS", "1");
    assert_eq!(check(true), None);
    assert!(check(false).is_some());

    env::set_var("THANKSOS_DEVICES_READONLY", "1");
    assert!(check(true).is_some(), "readonly must block even fake stand-ins");

    if let Some(v) = prev_ro {
        env::set_var("THANKSOS_DEVICES_READONLY", v);
    } else {
        env::remove_var("THANKSOS_DEVICES_READONLY");
    }
    if let Some(v) = prev_h {
        env::set_var("THANKSOS_HARNESS", v);
    } else {
        env::remove_var("THANKSOS_HARNESS");
    }
}

#[test]
fn test_automation_in_chain_detects_parent_env() {
    let proc = tmp_dir("chain");
    let p10 = proc.join("10");
    let p20 = proc.join("20");
    fs::create_dir_all(&p10).unwrap();
    fs::create_dir_all(&p20).unwrap();
    fs::write(p20.join("environ"), b"PATH=/usr/bin\0HOME=/tmp\0").unwrap();
    fs::write(p20.join("comm"), b"child\n").unwrap();
    fs::write(p20.join("stat"), b"20 (child) S 10 10 10\n").unwrap();

    fs::write(p10.join("environ"), b"CLAUDECODE=1\0PATH=/usr/bin\0").unwrap();
    fs::write(p10.join("comm"), b"agent\n").unwrap();
    fs::write(p10.join("stat"), b"10 (agent) S 1 1 1\n").unwrap();

    let hit = automation_in_chain(Some(20), &proc);
    assert_eq!(hit.as_deref(), Some("10 (agent)"));
    let _ = fs::remove_dir_all(&proc);
}

#[test]
fn test_automation_in_chain_clean_tree() {
    let proc = tmp_dir("clean");
    let p20 = proc.join("20");
    fs::create_dir_all(&p20).unwrap();
    fs::write(p20.join("environ"), b"PATH=/usr/bin\0HOME=/tmp\0").unwrap();
    fs::write(p20.join("comm"), b"desktop\n").unwrap();
    fs::write(p20.join("stat"), b"20 (desktop) S 1 1 1\n").unwrap();

    assert_eq!(automation_in_chain(Some(20), &proc), None);
    let _ = fs::remove_dir_all(&proc);
}

#[test]
fn test_automation_in_chain_fails_closed_on_missing_stat() {
    let proc = tmp_dir("failclosed");
    let p20 = proc.join("20");
    fs::create_dir_all(&p20).unwrap();
    fs::write(p20.join("environ"), b"PATH=/usr/bin\0").unwrap();
    assert!(automation_in_chain(Some(20), &proc).is_some());
    let _ = fs::remove_dir_all(&proc);
}

#[test]
fn test_automation_in_chain_stops_cleanly_at_user_systemd() {
    use std::os::unix::fs::PermissionsExt;
    let proc = tmp_dir("user-systemd");
    let p20 = proc.join("20");
    let p10 = proc.join("10");
    fs::create_dir_all(&p20).unwrap();
    fs::create_dir_all(&p10).unwrap();
    fs::write(p20.join("environ"), b"PATH=/usr/bin\0").unwrap();
    fs::write(p20.join("stat"), b"20 (thanksos-devices) S 10 10 10\n").unwrap();

    fs::write(p10.join("stat"), b"10 (systemd) S 1 10 10\n").unwrap();
    fs::write(p10.join("cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    let sd_env = p10.join("environ");
    fs::write(&sd_env, b"PATH=/usr/bin\0").unwrap();
    fs::set_permissions(&sd_env, fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(automation_in_chain(Some(20), &proc), None);

    // Non-systemd unreadable ancestor still fails closed
    fs::write(p10.join("stat"), b"10 (sh) S 1 10 10\n").unwrap();
    fs::write(p10.join("cmdline"), b"/bin/sh\0").unwrap();
    assert!(automation_in_chain(Some(20), &proc).is_some());

    let _ = fs::set_permissions(&sd_env, fs::Permissions::from_mode(0o600));
    let _ = fs::remove_dir_all(&proc);
}
