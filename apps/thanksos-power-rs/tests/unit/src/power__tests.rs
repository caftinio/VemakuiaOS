// Tests moved from src/power.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn only_a_private_bus_address_passes_the_test_bus_check() {
    let base = env::temp_dir().join(format!("thanksos-power-busaddr-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let private = base.join("system_bus_socket");
    fs::write(&private, b"").unwrap();
    let ok = format!("unix:path={}", private.display());
    assert!(is_private_bus_address(&ok));
    assert!(is_private_bus_address(&format!("{ok},guid=0123456789abcdef")));

    for bad in [
        "",
        "unix:path=/run/dbus/system_bus_socket",
        "unix:path=/run//dbus/system_bus_socket",
        "unix:path=/run/./dbus/system_bus_socket",
        "unix:path=/tmp/../run/dbus/system_bus_socket",
        "unix:path=/var/run/dbus/system_bus_socket",
        "unix:path=%2frun%2fdbus%2fsystem_bus_socket",
        "unix:path=/run/dbus/../dbus/system_bus_socket",
        "unix:abstract=/tmp/dbus-test",
        "unix:runtime=yes",
        "unix:path=relative/socket",
        "unixexec:path=/usr/bin/dbus-daemon",
        "systemd:",
        "autolaunch:",
        "unix:path=%zz",
    ] {
        assert!(!is_private_bus_address(bad), "{bad:?} must be refused");
    }
    // A multi-address list is refused if any entry reaches the real bus.
    assert!(!is_private_bus_address(&format!(
        "{ok};unix:path=/run/dbus/system_bus_socket"
    )));
    // A symlink into the real bus directory is refused too.
    let link = base.join("link");
    std::os::unix::fs::symlink("/run/dbus/system_bus_socket", &link).unwrap();
    assert!(!is_private_bus_address(&format!("unix:path={}", link.display())));
    let dirlink = base.join("dirlink");
    std::os::unix::fs::symlink("/run/dbus", &dirlink).unwrap();
    assert!(!is_private_bus_address(&format!(
        "unix:path={}/system_bus_socket",
        dirlink.display()
    )));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn session_bus_check_refuses_the_real_runtime_dir() {
    let uid = paths::real_uid();
    assert!(!is_private_session_bus_address(&format!("unix:path=/run/user/{uid}/bus")));
    assert!(!is_private_session_bus_address(&format!("unix:path=/run//user/{uid}/bus")));
    assert!(!is_private_session_bus_address("unix:path=/run/user/12345/bus"));
    assert!(is_private_session_bus_address("unix:path=/tmp/thanksos-test-private/bus"));
}

#[test]
fn bounded_command_is_killed_at_its_deadline() {
    let t0 = Instant::now();
    let err = output_with_timeout(
        Command::new("/bin/sleep").arg("5"),
        Duration::from_millis(150),
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(t0.elapsed() < Duration::from_secs(2));
    let out = output_with_timeout(
        Command::new("/bin/echo").arg("hi"),
        Duration::from_secs(5),
    )
    .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hi");
}

#[test]
fn sleep_button_defaults_to_sleep() {
    let eff = key_table().effective(&Map::new());
    assert_eq!(eff.get("sleep_button").and_then(Value::as_str), Some("sleep"));
    assert_eq!(eff.get("sleep_button_battery").and_then(Value::as_str), Some("sleep"));
}

#[test]
fn can_cache_never_caches_unknown_and_respects_ttl() {
    let mut cache = HashMap::new();
    let t0 = Instant::now();
    let mut calls = 0;

    // First call fails -> "unknown", must NOT be cached.
    let r1 = can_with(&mut cache, t0, "suspend", |_| {
        calls += 1;
        None
    });
    assert_eq!(r1, "unknown");
    assert_eq!(calls, 1);
    assert!(cache.is_empty());

    // Next call immediately retries and succeeds -> cached.
    let r2 = can_with(&mut cache, t0, "suspend", |_| {
        calls += 1;
        Some("yes".into())
    });
    assert_eq!(r2, "yes");
    assert_eq!(calls, 2);

    // Within TTL: served from cache without calling query again.
    let r3 = can_with(&mut cache, t0 + Duration::from_secs(5), "suspend", |_| {
        calls += 1;
        Some("no".into())
    });
    assert_eq!(r3, "yes");
    assert_eq!(calls, 2);

    // After TTL expires: re-queried.
    let r4 = can_with(&mut cache, t0 + CAN_CACHE_TTL + Duration::from_secs(1), "suspend", |_| {
        calls += 1;
        Some("no".into())
    });
    assert_eq!(r4, "no");
    assert_eq!(calls, 3);
}

#[test]
fn hdd_keep_awake_skips_sata_ssds_and_nvme() {
    let root = env::temp_dir().join(format!("thanksos-power-rot-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("sda/queue")).unwrap();
    fs::create_dir_all(root.join("sdb/queue")).unwrap();
    fs::create_dir_all(root.join("sdc/queue")).unwrap();
    fs::create_dir_all(root.join("nvme0n1/queue")).unwrap();
    fs::write(root.join("sda/queue/rotational"), "0\n").unwrap(); // SATA SSD
    fs::write(root.join("sdb/queue/rotational"), "1\n").unwrap(); // Spinning HDD
    // sdc has no rotational file
    fs::write(root.join("nvme0n1/queue/rotational"), "1\n").unwrap(); // Non-sd device

    assert!(!is_rotational_sd_device(&root, "sda"), "SATA SSD must be skipped");
    assert!(is_rotational_sd_device(&root, "sdb"), "spinning HDD allowed");
    assert!(!is_rotational_sd_device(&root, "sdc"), "unknown rotational skipped");
    assert!(!is_rotational_sd_device(&root, "nvme0n1"), "non-sd skipped");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn explicit_plan_timeouts_never_spawn_powerprofilesctl() {
    use std::os::unix::fs::PermissionsExt;

    let dir = env::temp_dir().join(format!(
        "thanksos-power-no-ppctl-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let hit = dir.join("ppctl-called");
    let fake_ppctl = dir.join("fake-ppctl.sh");
    fs::write(
        &fake_ppctl,
        format!("#!/bin/sh\necho called >> '{}'\nexit 1\n", hit.display()),
    )
    .unwrap();
    let mut perms = fs::metadata(&fake_ppctl).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&fake_ppctl, perms).unwrap();

    let _env = crate::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev_ppctl = env::var_os("THANKSOS_POWER_PPCTL");
    let prev_cfg = env::var_os("XDG_CONFIG_HOME");
    // SAFETY: Test-only env setup; restored before return.
    unsafe {
        env::set_var("THANKSOS_POWER_PPCTL", &fake_ppctl);
        env::set_var("XDG_CONFIG_HOME", &dir);
    }

    let empty = Map::new();
    let bal = timeouts_for_plan(Some("balanced"), Some(&empty));
    assert!(bal.contains_key("display_off"));
    let all = all_plan_timeouts(Some(&empty));
    assert_eq!(all.len(), PLANS.len());
    let eff = settings(Some("balanced"), Some(&empty));
    assert!(eff.contains_key("display_off"));

    // Restore env before asserting so cleanup always runs cleanly.
    unsafe {
        match prev_ppctl {
            Some(v) => env::set_var("THANKSOS_POWER_PPCTL", v),
            None => env::remove_var("THANKSOS_POWER_PPCTL"),
        }
        match prev_cfg {
            Some(v) => env::set_var("XDG_CONFIG_HOME", v),
            None => env::remove_var("XDG_CONFIG_HOME"),
        }
    }

    let spawned = hit.exists();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        !spawned,
        "timeouts_for_plan / all_plan_timeouts / settings with explicit plan must NEVER spawn powerprofilesctl"
    );
}
