// Tests moved from src/locker.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_format_wrapper_scripts_multicall_and_symlink() {
    let (auth_multi, saver_multi) = format_wrapper_scripts(&[
        "/usr/lib/thanksos-os/thanksos-shell-bin".into(),
        "thanksos-lockscreen".into(),
    ]);
    assert_eq!(
        auth_multi,
        "#!/bin/sh\nexec '/usr/lib/thanksos-os/thanksos-shell-bin' 'thanksos-lockscreen' --auth \"$@\"\n"
    );
    assert!(saver_multi.contains(
        "exec '/usr/lib/thanksos-os/thanksos-shell-bin' 'thanksos-lockscreen' --saver \"$@\"\n"
    ));

    let (auth_sym, saver_sym) =
        format_wrapper_scripts(&["/home/u/.local/bin/thanksos-lockscreen".into()]);
    assert_eq!(
        auth_sym,
        "#!/bin/sh\nexec '/home/u/.local/bin/thanksos-lockscreen' --auth \"$@\"\n"
    );
    assert!(saver_sym.contains("exec '/home/u/.local/bin/thanksos-lockscreen' --saver \"$@\"\n"));

    let (auth_quote, _) = format_wrapper_scripts(&["/tmp/a'b/thanksos-lockscreen".into()]);
    assert_eq!(
        auth_quote,
        "#!/bin/sh\nexec '/tmp/a'\\''b/thanksos-lockscreen' --auth \"$@\"\n"
    );
}

#[test]
fn test_write_exec_wrapper_creates_mode_0700_atomically() {
    let dir = env::temp_dir().join(format!("thanksos-lock-wrap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("auth_thanksos");
    let body = "#!/bin/sh\nexec /bin/true\n";
    write_exec_wrapper(&target, body).unwrap();
    let md = fs::symlink_metadata(&target).unwrap();
    assert!(md.is_file());
    assert_eq!(md.permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::read_to_string(&target).unwrap(), body);
    // Re-writing identical content is a clean no-op.
    write_exec_wrapper(&target, body).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pam_service_resolution_and_check_core_fail_closed() {
    let dir = env::temp_dir().join(format!("thanksos-lock-pam-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let bin = dir.join("xsecurelock");
    let helpers = dir.join("helpers");
    let pam = dir.join("pam.d");
    fs::create_dir_all(&helpers).unwrap();
    fs::create_dir_all(&pam).unwrap();
    for p in [
        bin.clone(),
        helpers.join("authproto_pam"),
        helpers.join("auth_x11"),
        helpers.join("saver_multiplex"),
    ] {
        fs::write(&p, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    // Empty pam.d fails closed (never falls back to missing xfce4-screensaver).
    assert_eq!(pam_service_in(&pam), None);
    assert!(check_core_in(&bin, &helpers, &pam).is_some());

    // Fallback to login when thanksos-lockscreen is absent.
    fs::write(pam.join("login"), b"@include common-auth\n").unwrap();
    assert_eq!(pam_service_in(&pam), Some("login"));
    assert_eq!(check_core_in(&bin, &helpers, &pam), None);

    // Dedicated thanksos-lockscreen always takes precedence.
    fs::write(pam.join("thanksos-lockscreen"), b"@include common-auth\n").unwrap();
    assert_eq!(pam_service_in(&pam), Some("thanksos-lockscreen"));
    assert_eq!(check_core_in(&bin, &helpers, &pam), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_env_scrubs_thanksos_lockscreen_prefix_and_native_touch_rejects_symlink() {
    let mut base = BTreeMap::new();
    base.insert("DISPLAY".into(), ":105".into());
    base.insert("HOME".into(), "/tmp".into());
    base.insert("THANKSOS_LOCKSCREEN_EXTRA".into(), "evil".into());
    base.insert("THANKSOS_LOCK_OVERRIDE".into(), "evil2".into());
    let env = build_lock_env(&base, Path::new("/tmp/a"), Path::new("/tmp/s"), true).unwrap();
    assert!(!env.contains_key("THANKSOS_LOCKSCREEN_EXTRA"));
    assert!(!env.contains_key("THANKSOS_LOCK_OVERRIDE"));

    let dir = env::temp_dir().join(format!("thanksos-lock-touch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("ready");
    touch_ready_file(&marker).unwrap();
    assert!(marker.is_file());
    assert_eq!(fs::symlink_metadata(&marker).unwrap().permissions().mode() & 0o777, 0o600);
    // Symlink target MUST be refused (O_NOFOLLOW).
    let target = dir.join("victim");
    let link = dir.join("symlink_ready");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(touch_ready_file(&link).is_err());
    assert!(!target.exists());
    let _ = fs::remove_dir_all(&dir);
}
