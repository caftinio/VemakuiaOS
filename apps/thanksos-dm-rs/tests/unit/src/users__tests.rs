// Tests moved from src/users.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use std::env;

    #[test]
    fn test_parse_passwd_users_filtering_and_accounts_merge() {
        let passwd = "\
root:x:0:0:root:/root:/bin/bash
daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin
_thanksos-dm:x:115:125:THANKSOS Display Manager:/var/lib/thanksos-dm:/usr/sbin/nologin
thanksos-dm:x:1005:1005:THANKSOS DM:/var/lib/thanksos-dm:/bin/bash
nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin
alice:x:1000:1000:Alice Smith,,,:/home/alice:/bin/bash
bob:x:1001:1001::/home/bob:/bin/zsh
locked:x:1002:1002:Locked User:/home/locked:/usr/sbin/nologin
svc:x:1003:1003:Service Account:/home/svc:/bin/bash
";
        let mut accounts = BTreeMap::new();
        accounts.insert(
            "alice".into(),
            AccountsUserMeta {
                name: "alice".into(),
                xsession: "thanksos-rust".into(),
                icon: "/var/lib/AccountsService/icons/alice".into(),
                system_account: false,
                automatic_login: false,
                login_time: 1700001234,
            },
        );
        accounts.insert(
            "svc".into(),
            AccountsUserMeta {
                name: "svc".into(),
                system_account: true,
                ..Default::default()
            },
        );
        let mut logged_in = HashSet::new();
        logged_in.insert("alice".into());

        let users = parse_passwd_users(passwd, &accounts, &logged_in);
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].name, "alice");
        assert_eq!(users[0].display_name, "Alice Smith");
        assert_eq!(users[0].session, "thanksos-rust");
        assert_eq!(users[0].image, "/var/lib/AccountsService/icons/alice");
        assert!(users[0].logged_in);
        assert_eq!(users[0].login_time, 1700001234);

        assert_eq!(users[1].name, "bob");
        assert_eq!(users[1].display_name, "bob");
        assert!(!users[1].logged_in);
    }

    #[test]
    fn test_discover_xsessions_desktop_parsing() {
        let root = env::temp_dir().join(format!("thanksos-dm-xsess-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let xdir = root.join("usr/share/xsessions");
        fs::create_dir_all(&xdir).unwrap();

        fs::write(
            xdir.join("thanksos-rust.desktop"),
            "[Desktop Entry]\nVersion=1.0\nName=ThanksOS (Pure Rust)\nExec=/usr/bin/thanksos-sessiond --start\nDesktopNames=THANKSOS\nType=Application\n",
        )
        .unwrap();
        fs::write(
            xdir.join("other-desktop.desktop"),
            "[Desktop Entry]\nName=Other Desktop\nExec=other-session\nDesktopNames=OTHER\n",
        )
        .unwrap();
        fs::write(
            xdir.join("hidden.desktop"),
            "[Desktop Entry]\nName=Hidden\nExec=/bin/true\nNoDisplay=true\n",
        )
        .unwrap();

        let sessions = discover_xsessions(&root, false);
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].key, "other-desktop");
        assert_eq!(sessions[1].key, "thanksos-rust");
        assert_eq!(sessions[1].name, "ThanksOS (Pure Rust)");
        assert_eq!(sessions[1].exec, "/usr/bin/thanksos-sessiond --start");
        assert_eq!(sessions[1].desktop_names, "THANKSOS");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_safe_user_face_path_blocks_symlinks_fifos_and_wrong_owner() {
        let root = env::temp_dir().join(format!("thanksos-dm-face-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home_ok = root.join("alice");
        let home_sym = root.join("bob");
        let home_fifo = root.join("charlie");
        fs::create_dir_all(&home_ok).unwrap();
        fs::create_dir_all(&home_sym).unwrap();
        fs::create_dir_all(&home_fifo).unwrap();

        let my_uid = unsafe { libc::geteuid() };
        fs::write(home_ok.join(".face"), b"pngdata").unwrap();
        assert_eq!(
            safe_user_face_path(home_ok.to_str().unwrap(), my_uid),
            Some(home_ok.join(".face").to_string_lossy().into_owned())
        );
        // Wrong expected UID must be rejected.
        assert_eq!(safe_user_face_path(home_ok.to_str().unwrap(), my_uid.wrapping_add(1)), None);

        // Symlinked .face must be rejected (no root existence oracle).
        let secret = root.join("secret");
        fs::write(&secret, b"topsecret").unwrap();
        std::os::unix::fs::symlink(&secret, home_sym.join(".face")).unwrap();
        assert_eq!(safe_user_face_path(home_sym.to_str().unwrap(), my_uid), None);

        // FIFO .face must be rejected immediately without blocking.
        let fifo = home_fifo.join(".face");
        let c_fifo = std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
        assert_eq!(safe_user_face_path(home_fifo.to_str().unwrap(), my_uid), None);

        let _ = fs::remove_dir_all(&root);
    }
