// Tests moved from src/paths.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_env_name_formatting() {
    assert_eq!(env_name("thanksos-osd", "CONFIG"), "THANKSOS_OSD_CONFIG");
    assert_eq!(env_name("thanksos-osd", "SERVER"), "THANKSOS_OSD_SERVER");
    assert_eq!(env_name("thanksos.app-1", "SCALE"), "THANKSOS_APP_1_SCALE");
}

#[test]
fn test_app_name_validation() {
    assert!(is_valid_app_name("osd"));
    assert!(is_valid_app_name("thanksos-osd"));
    assert!(is_valid_app_name("app_1.2"));
    assert!(!is_valid_app_name(""));
    assert!(!is_valid_app_name("."));
    assert!(!is_valid_app_name(".."));
    assert!(!is_valid_app_name("../escape"));
    assert!(!is_valid_app_name("a/b"));
    assert!(!is_valid_app_name("-leading-dash"));
}

#[test]
fn test_shell_file_suffix() {
    let f = shell_file("theme.json");
    assert!(f.ends_with("thanksos/shell/theme.json"));
}

#[test]
fn test_app_dir_rejects_bad_names() {
    assert!(config_dir("../bad").is_err());
    let ok = config_dir("osd").unwrap();
    assert!(ok.ends_with("thanksos/osd"));
}

#[test]
fn test_in_automation_builtin_prefixes_and_extra_file() {
    let no_files: &[PathBuf] = &[];
    let clean: Vec<(String, String)> = vec![("HOME".into(), "/home/test".into())];
    assert!(!in_automation_with(clean, no_files));

    // Built-in prefixes must fire even when /usr/share/thanksos/automation.txt is absent
    assert!(in_automation_with(
        vec![("CLAUDE_TEST".into(), "1".into())],
        no_files
    ));
    assert!(in_automation_with(
        vec![("ANTIGRAVITY_TEST".into(), "1".into())],
        no_files
    ));
    assert!(in_automation_with(
        vec![("AGY_TEST".into(), "1".into())],
        no_files
    ));

    // Empty value must not trigger
    assert!(!in_automation_with(
        vec![
            ("CLAUDE_TEST".into(), "".into()),
            ("THANKSOS_AUTOMATION".into(), "0".into()),
        ],
        no_files
    ));
    assert!(in_automation_with(
        vec![("THANKSOS_AUTOMATION".into(), "1".into())],
        no_files
    ));

    // Extra prefixes merged from automation file
    let tmp = env::temp_dir().join(format!("thanksos-auto-test-{}.txt", std::process::id()));
    fs::write(&tmp, "# comment\nprefix CUSTOM_AGENT_\n").unwrap();
    assert!(in_automation_with(
        vec![("CUSTOM_AGENT_ID".into(), "42".into())],
        std::slice::from_ref(&tmp)
    ));
    let _ = fs::remove_file(&tmp);
}

#[test]
fn test_install_kind_and_clean_exe() {
    let home = Path::new("/home/tester");
    assert_eq!(
        install_kind_for_path(Path::new("/usr/lib/thanksos-os/thanksos-shell-bin"), home),
        InstallKind::System
    );
    assert_eq!(
        install_kind_for_path(Path::new("/usr/lib/thanksos/thanksos-shell-bin"), home),
        InstallKind::System
    );
    assert_eq!(
        install_kind_for_path(Path::new("/usr/libexec/thanksos/thanksos-shell-bin"), home),
        InstallKind::System
    );
    assert_eq!(
        install_kind_for_path(Path::new("/usr/bin/thanksos-taskbar"), home),
        InstallKind::System
    );
    assert_eq!(
        install_kind_for_path(Path::new("/home/tester/.local/libexec/thanksos/thanksos-shell-bin"), home),
        InstallKind::User
    );
    assert_eq!(
        install_kind_for_path(Path::new("/home/tester/.local/bin/thanksos-taskbar"), home),
        InstallKind::User
    );
    assert_eq!(
        install_kind_for_path(Path::new("/opt/build/target/release/thanksos-shell-bin"), home),
        InstallKind::Dev
    );
    assert_eq!(
        clean_exe_path(PathBuf::from("/usr/lib/thanksos-os/thanksos-shell-bin (deleted)")),
        PathBuf::from("/usr/lib/thanksos-os/thanksos-shell-bin")
    );
}

#[test]
fn test_self_applet_name_and_resolve_and_exec_argv() {
    assert_eq!(
        self_applet_name_from(Some("thanksos-calc"), Some("/usr/lib/thanksos-os/thanksos-shell-bin")).as_deref(),
        Some("thanksos-calc")
    );
    assert_eq!(
        self_applet_name_from(None, Some("/usr/bin/thanksos-taskbar")).as_deref(),
        Some("thanksos-taskbar")
    );
    assert_eq!(
        self_applet_name_from(None, Some("/usr/lib/thanksos-os/thanksos-shell-bin")),
        None
    );

    let root = env::temp_dir().join(format!("thanksos-resolve-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let fake_home = root.join("home");
    let user_bin = fake_home.join(".local/bin");
    let sys_bin = root.join("usr/bin");
    let path_bin = root.join("extra/bin");
    fs::create_dir_all(&user_bin).unwrap();
    fs::create_dir_all(&sys_bin).unwrap();
    fs::create_dir_all(&path_bin).unwrap();

    let u_calc = user_bin.join("thanksos-calc");
    let s_calc = sys_bin.join("thanksos-calc");
    fs::write(&u_calc, b"").unwrap();
    fs::write(&s_calc, b"").unwrap();

    // System prefers sys_bin; User/Dev prefers user_bin
    assert_eq!(
        resolve_applet_bin_with("thanksos-calc", InstallKind::System, &fake_home, None, &sys_bin, None),
        s_calc
    );
    assert_eq!(
        resolve_applet_bin_with("thanksos-calc", InstallKind::User, &fake_home, None, &sys_bin, None),
        u_calc
    );
    assert_eq!(
        resolve_applet_bin_with("thanksos-calc", InstallKind::Dev, &fake_home, None, &sys_bin, None),
        u_calc
    );

    // Missing applet falls back to cleaned current_exe
    let multi_exe = Path::new("/opt/thanksos/thanksos-shell-bin (deleted)");
    assert_eq!(
        resolve_applet_bin_with(
            "thanksos-missing",
            InstallKind::Dev,
            &fake_home,
            None,
            &sys_bin,
            Some(multi_exe)
        ),
        PathBuf::from("/opt/thanksos/thanksos-shell-bin")
    );

    // self_exec_argv: installed symlink vs multi-call fallback vs standalone fallback
    assert_eq!(
        self_exec_argv_with("thanksos-calc", InstallKind::System, &fake_home, &sys_bin, Some(multi_exe)),
        vec![s_calc.to_string_lossy().into_owned()]
    );
    assert_eq!(
        self_exec_argv_with("thanksos-missing", InstallKind::Dev, &fake_home, &sys_bin, Some(multi_exe)),
        vec!["/opt/thanksos/thanksos-shell-bin".to_string(), "thanksos-missing".to_string()]
    );
    assert_eq!(
        self_exec_argv_with(
            "thanksos-missing",
            InstallKind::Dev,
            &fake_home,
            &sys_bin,
            Some(Path::new("/opt/thanksos/thanksos-calc-rs"))
        ),
        vec!["/opt/thanksos/thanksos-calc-rs".to_string()]
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_spawn_reaped_and_safe_tmp_dir() {
    let mut cmd = Command::new("/bin/sh");
    cmd.args([
        "-c",
        "test -z \"$THANKSOS_SHELL_APPLET\" && test -z \"$THANKSOS_SHELL_APPLET_PID\"",
    ]);
    let pid = spawn_reaped(&mut cmd).expect("spawn_reaped /bin/sh");
    assert!(pid > 0);

    let tag = format!("unit-{}", std::process::id());
    let dir = safe_tmp_dir(&tag);
    assert!(dir.is_dir());
    assert!(verify_private_dir(&dir, effective_uid()));
    let mode = fs::symlink_metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let _ = fs::remove_dir(&dir);
}

#[test]
fn test_runtime_dir_rejects_tmp_and_symlink_and_safe_tmp_dir_handles_contested() {
    use std::os::unix::fs::symlink;

    let uid = effective_uid();
    assert!(!is_sane_runtime_dir(Path::new("/tmp"), uid));
    assert!(!is_sane_runtime_dir(Path::new("/var/tmp"), uid));
    assert!(!is_sane_runtime_dir(Path::new("/dev/shm"), uid));
    assert!(!is_sane_runtime_dir(Path::new("relative/dir"), uid));
    assert!(!is_sane_runtime_dir(Path::new("/tmp/../tmp"), uid));

    let real_sub = env::temp_dir().join(format!("thanksos-rt-real-{}", std::process::id()));
    let _ = fs::remove_dir_all(&real_sub);
    fs::DirBuilder::new().mode(0o700).create(&real_sub).unwrap();
    assert!(is_sane_runtime_dir(&real_sub, uid));
    let sym_sub = env::temp_dir().join(format!("thanksos-rt-sym-{}", std::process::id()));
    let _ = fs::remove_file(&sym_sub);
    symlink(&real_sub, &sym_sub).unwrap();
    assert!(!is_sane_runtime_dir(&sym_sub, uid));
    let _ = fs::remove_file(&sym_sub);
    let _ = fs::remove_dir_all(&real_sub);

    // If the primary deterministic `/tmp/thanksos-<tag>-<uid>` path is pre-planted as a symlink,
    // `safe_tmp_dir` falls back via `mkdtemp(3)` to a verified private directory.
    let tag = format!("contested-{}", std::process::id());
    let primary = PathBuf::from(format!("/tmp/thanksos-{tag}-{uid}"));
    let _ = fs::remove_dir_all(&primary);
    let _ = fs::remove_file(&primary);
    symlink("/tmp", &primary).unwrap();
    let chosen = safe_tmp_dir(&tag);
    assert_ne!(chosen, primary);
    assert!(verify_private_dir(&chosen, uid));
    let _ = fs::remove_file(&primary);
    let _ = fs::remove_dir(&chosen);
}

#[test]
fn test_create_dir_0700_refuses_symlinks_and_tightens_existing_mode() {
    use std::os::unix::fs::symlink;

    let root = env::temp_dir().join(format!("thanksos-cdir700-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    // Creates nested directories with 0700 leaf
    let nested = root.join("a/b/c");
    create_dir_0700(&nested).expect("create nested 0700");
    assert_eq!(
        fs::symlink_metadata(&nested).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // Tightens an existing directory with looser 0755 permissions to 0700
    let loose = root.join("loose");
    fs::DirBuilder::new().mode(0o755).create(&loose).unwrap();
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        fs::symlink_metadata(&loose).unwrap().permissions().mode() & 0o777,
        0o755
    );
    create_dir_0700(&loose).expect("tighten existing dir");
    assert_eq!(
        fs::symlink_metadata(&loose).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // Refuses symlink to directory and leaves target untouched
    let target = root.join("target");
    fs::DirBuilder::new().mode(0o755).create(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
    let link = root.join("link");
    symlink(&target, &link).unwrap();
    assert!(create_dir_0700(&link).is_err());
    assert_eq!(
        fs::symlink_metadata(&target).unwrap().permissions().mode() & 0o777,
        0o755
    );

    // Refuses regular file
    let reg = root.join("file");
    fs::write(&reg, b"x").unwrap();
    assert!(create_dir_0700(&reg).is_err());

    let _ = fs::remove_dir_all(&root);
}
