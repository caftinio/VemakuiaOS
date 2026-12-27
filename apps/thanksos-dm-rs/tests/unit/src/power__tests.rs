// Tests moved from src/power.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_power_methods_always_check_inhibitors() {
    assert_eq!(logind_method(PowerAction::Shutdown), ("PowerOffWithFlags", 1));
    assert_eq!(logind_method(PowerAction::Restart), ("RebootWithFlags", 1));
    assert_eq!(logind_method(PowerAction::Suspend), ("SuspendWithFlags", 1));
    assert_eq!(SD_LOGIND_ROOT_CHECK_INHIBITORS, 1);
}

#[test]
fn test_other_signed_in_sessions_refuse_power() {
    let s = |uid, class: &str, state: &str| SessionInfo {
        uid,
        class: class.into(),
        state: state.into(),
    };
    // Only the greeter (and per-user managers / background sessions): allowed.
    assert!(sessions_block_power(&[s(115, "greeter", "active"), s(1000, "manager", "online")]).is_ok());
    assert!(sessions_block_power(&[s(1000, "background", "online")]).is_ok());
    assert!(sessions_block_power(&[]).is_ok());
    // Somebody over SSH or on another VT: refused as an authorization refusal.
    let e = sessions_block_power(&[s(115, "greeter", "active"), s(1001, "user", "online")]).unwrap_err();
    assert!(e.auth_refused);
    assert!(sessions_block_power(&[s(0, "user", "active")]).is_err());
    assert!(sessions_block_power(&[s(1000, "user-early", "online")]).is_err());
    // Unknown class fails closed; a session already closing after logout does not count.
    assert!(sessions_block_power(&[s(1000, "", "online")]).is_err());
    assert!(sessions_block_power(&[s(1000, "user", "closing")]).is_ok());
}

#[test]
fn test_helper_power_parses_caps_and_errors_with_timeout() {
    let dir = std::env::temp_dir().join(format!("thanksos-dm-power-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("fake-power");
    std::fs::write(
        &script,
        "#!/bin/sh\ncase \"$1\" in\n--power-caps) echo '{\"suspend\":true,\"shutdown\":false,\"restart\":true}';;\n--power-action) echo '{\"message\":\"denied\",\"auth_refused\":true}'; exit 1;;\nesac\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let p = HelperPower {
        exe: script.clone(),
        timeout: Duration::from_secs(5),
    };
    assert_eq!(
        p.caps(),
        PowerCaps {
            suspend: true,
            shutdown: false,
            restart: true
        }
    );
    let e = p.execute(PowerAction::Shutdown).unwrap_err();
    assert!(e.auth_refused);
    assert_eq!(e.message, "denied");

    // A hung helper never wedges the daemon.
    std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
    let slow = HelperPower {
        exe: script,
        timeout: Duration::from_millis(200),
    };
    let t0 = std::time::Instant::now();
    assert_eq!(slow.caps(), PowerCaps::default());
    assert!(t0.elapsed() < Duration::from_secs(3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_power_from_login_screen_blesses_the_boot_first() {
    use std::os::unix::fs::PermissionsExt;
    assert!(blesses_boot(PowerAction::Shutdown) && blesses_boot(PowerAction::Restart));
    assert!(!blesses_boot(PowerAction::Suspend));

    let dir = std::env::temp_dir().join(format!("thanksos-dm-bless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let seen = dir.join("args");
    let tool = dir.join("thanksos-snapshot");
    std::fs::write(&tool, format!("#!/bin/sh\necho \"$@\" > '{}'\nexit 0\n", seen.display())).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(bless_boot_from_login_screen(&tool, Duration::from_secs(5)));
    assert_eq!(std::fs::read_to_string(&seen).unwrap().trim(), "boot-good");

    // A refusal or a hang never blocks the power action for long.
    std::fs::write(&tool, "#!/bin/sh\nexit 1\n").unwrap();
    assert!(!bless_boot_from_login_screen(&tool, Duration::from_secs(5)));
    std::fs::write(&tool, "#!/bin/sh\nexec sleep 30\n").unwrap();
    let t = std::time::Instant::now();
    assert!(!bless_boot_from_login_screen(&tool, Duration::from_millis(300)));
    assert!(t.elapsed() < Duration::from_secs(5));
    // No boot guard installed: nothing to do.
    assert!(!bless_boot_from_login_screen(&dir.join("missing"), Duration::from_secs(1)));
    let _ = std::fs::remove_dir_all(&dir);
}
