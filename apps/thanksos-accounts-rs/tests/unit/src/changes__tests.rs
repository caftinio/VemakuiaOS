// Tests moved from src/changes.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_automation_key_detection() {
    assert!(has_automation_env_in_bytes(b"PATH=/usr/bin\0CLAUDECODE=1\0HOME=/tmp"));
    assert!(has_automation_env_in_bytes(b"CLAUDE_SESSION=abc"));
    assert!(has_automation_env_in_bytes(b"claudecode=1"));
    assert!(has_automation_env_in_bytes(b"ANTHROPIC_CLAUDE_CODE=1"));
    assert!(has_automation_env_in_bytes(b"ANTIGRAVITY_AGENT=1"));
    assert!(has_automation_env_in_bytes(b"CODEX_SANDBOX=seccomp"));
    assert!(has_automation_env_in_bytes(b"THANKSOS_AGENT_READONLY=1"));
    assert!(!has_automation_env_in_bytes(b"THANKSOS_AGENT_READONLY=0"));
    assert!(!has_automation_env_in_bytes(b"PATH=/usr/bin\0DISPLAY=:120\0"));
}

#[test]
fn test_readonly_gate_blocks_changes() {
    env::set_var("THANKSOS_ACCOUNTS_READONLY", "1");
    let mut bus = Bus::new(None);
    let why = gate(&mut bus);
    assert!(why.is_some());
    assert!(why.unwrap().contains("THANKSOS_ACCOUNTS_READONLY"));
    env::remove_var("THANKSOS_ACCOUNTS_READONLY");
}

#[test]
fn test_automation_tree_stops_cleanly_at_user_systemd_and_fails_closed_otherwise() {
    let tmp = PathBuf::from(format!(
        "/tmp/thanksos-rust-lab-accounts-gate-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let p_app = tmp.join("200");
    let p_sd = tmp.join("100");
    fs::create_dir_all(&p_app).unwrap();
    fs::create_dir_all(&p_sd).unwrap();
    fs::write(p_app.join("environ"), b"PATH=/usr/bin\0").unwrap();
    fs::write(p_app.join("stat"), "200 (thanksos-accounts) S 100 100 100\n").unwrap();

    // Real systemd --user with unreadable environ stops cleanly
    fs::write(p_sd.join("stat"), "100 (systemd) S 1 100 100\n").unwrap();
    fs::write(p_sd.join("cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    let sd_env = p_sd.join("environ");
    fs::write(&sd_env, b"PATH=/usr/bin\0").unwrap();
    fs::set_permissions(&sd_env, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(!automation_in_tree_in(Some(200), &tmp));

    // Non-systemd unreadable ancestor still fails closed
    fs::write(p_sd.join("stat"), "100 (bash) S 1 100 100\n").unwrap();
    fs::write(p_sd.join("cmdline"), b"/bin/bash\0").unwrap();
    assert!(automation_in_tree_in(Some(200), &tmp));

    // Spoofed cmdline with ppid != 1 still fails closed
    fs::write(p_sd.join("stat"), "100 (systemd) S 50 100 100\n").unwrap();
    fs::write(p_sd.join("cmdline"), b"/usr/lib/systemd/systemd\0--user\0").unwrap();
    assert!(automation_in_tree_in(Some(200), &tmp));

    let _ = fs::set_permissions(&sd_env, fs::Permissions::from_mode(0o600));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_gate_blocks_non_harness_custom_bus_in_automation() {
    let mut bus = Bus::new(Some("unix:path=/tmp/nonexistent-standin-accounts".into()));
    let why = gate(&mut bus);
    assert!(why.is_some());
}

#[test]
fn test_atomic_copy_face_uses_unique_o_excl_temp_and_ignores_stale_fixed_tmp() {
    let tmp = std::env::temp_dir().join(format!("thanksos-acct-face-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("src.png");
    let dst = tmp.join(".face");
    fs::write(&src, b"PNGDATA").unwrap();
    // Plant a symlink at the old predictable `.face.thanksos-accounts.tmp` name: must be untouched!
    let decoy = tmp.join("decoy");
    fs::write(&decoy, b"UNTOUCHED").unwrap();
    std::os::unix::fs::symlink(&decoy, tmp.join(".face.thanksos-accounts.tmp")).unwrap();

    atomic_copy_face(&src, &dst).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"PNGDATA");
    assert_eq!(fs::read(&decoy).unwrap(), b"UNTOUCHED");
    let _ = fs::remove_dir_all(&tmp);
}
