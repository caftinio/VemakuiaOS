// Tests moved from src/rules.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_sha256_known_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_hostname_validation() {
        assert!(check_hostname("thanksos-host").is_ok());
        assert!(check_hostname("host123").is_ok());
        assert!(check_hostname("-bad").is_err());
        assert!(check_hostname("bad-").is_err());
        assert!(check_hostname("12345").is_err());
        assert!(check_hostname("bad name").is_err());
        assert!(check_hostname("").is_err());
    }

    #[test]
    fn test_risk_and_path_prepends() {
        assert_eq!(risk("DISPLAY", Some(":0"), false), Some(RiskKind::Session));
        assert_eq!(risk("LD_PRELOAD", Some("/tmp/x.so"), false), Some(RiskKind::Loader));
        assert_eq!(risk("PYTHONPATH", Some("/tmp"), false), Some(RiskKind::Loader));
        assert_eq!(risk("PATH", Some("/usr/local/bin"), false), Some(RiskKind::Path));
        assert_eq!(
            risk("PATH", Some("/tmp/evil:/usr/bin:/bin"), true),
            Some(RiskKind::Path)
        );
        assert_eq!(
            risk("PATH", Some("/usr/local/bin:/usr/bin:/bin:/opt/app"), true),
            None
        );
        assert_eq!(risk("PATH", None, true), Some(RiskKind::Path));
        for risky_var in ["EDITOR", "VISUAL", "PAGER", "JAVA_HOME"] {
            assert_eq!(risk(risky_var, Some("/tmp/x"), true), Some(RiskKind::Loader), "{risky_var}");
            assert!(!is_safe_env_name(risky_var), "{risky_var}");
        }
        assert_eq!(risk("TZ", Some("UTC"), true), None);
        assert!(is_safe_env_name("LANG"));
        assert!(is_safe_env_name("LC_ALL"));
        assert!(is_safe_env_name("TZ"));
        assert!(!is_safe_env_name("LD_PRELOAD"));
    }

    #[test]
    fn test_system_value_check() {
        assert!(check_system_value("FOO", "/usr/bin:/bin").is_ok());
        assert!(check_system_value("FOO", "$HOME").is_err());
        assert!(check_system_value("FOO", "a\"b").is_err());
        assert!(check_system_value("FOO", "a\nb").is_err());
    }

    #[test]
    fn test_parse_grub_cfg() {
        let cfg = r#"
menuentry 'ThanksOS' --class linux $menuentry_id_option 'gnulinux-simple' {
    linux /vmlinuz
}
submenu 'Advanced options' $menuentry_id_option 'gnulinux-advanced' {
    menuentry 'ThanksOS recovery' --class linux $menuentry_id_option 'gnulinux-rec' {
        linux /vmlinuz single
    }
}
menuentry 'UEFI Firmware Settings' $menuentry_id_option 'uefi-firmware' {
    fwsetup
}
"#;
        let entries = parse_grub_cfg(cfg);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].value, "0");
        assert!(entries[0].os);
        assert_eq!(entries[1].value, "gnulinux-advanced>gnulinux-rec");
        assert_eq!(entries[1].path, "Advanced options > ThanksOS recovery");
        assert!(!entries[2].os);
    }

    #[test]
    fn test_reg_bytes_crlf_ascii() {
        let b = reg_bytes();
        assert!(b.starts_with(b"REGEDIT4\r\n\r\n"));
        assert!(b.windows(2).any(|w| w == b"\r\n"));
        assert!(b.is_ascii());
    }

    #[test]
    fn secret_looking_values_are_hidden_in_lists() {
        for n in ["REPO_TOKEN", "API_TOKEN", "DB_PASSWORD", "MYSQL_PWD", "SMTP_PASS", "AWS_SECRET_ACCESS_KEY",
            "GIT_AUTHOR_EMAIL", "SSH_KEYS", "ci_pat", "ANTIGRAVITY_CSRF_TOKEN", "OPENAI_API_KEY"] {
            assert!(is_secret_name(n), "{n}");
        }
        // Ordinary names (and session paths that merely share a word) stay visible.
        for n in ["PATH", "EDITOR", "PWD", "OLDPWD", "XAUTHORITY", "SSH_AUTH_SOCK", "XDG_SESSION_ID",
            "KEYBOARD_LAYOUT", "PASSAGE", "PATHEXT", "MY_VAR", "XCURSOR_THEME"] {
            assert!(!is_secret_name(n), "{n}");
        }
        assert!(is_secret_value("ghp_abcdefgh12345678"));
        assert!(is_secret_value("\"sk-0123456789abcdef\""));
        assert!(is_secret_value("postgres://bob:pw123@db/x"));
        assert!(is_secret_value("a b https://u:p@host:8080/x"));
        assert!(!is_secret_value("https://debuginfod.ubuntu.com"));
        assert!(!is_secret_value("ssh://git@host/repo"));
        assert!(!is_secret_value("sk-short"));
        assert!(!is_secret_value("/usr/local/bin:/usr/bin"));

        assert_eq!(display_value("REPO_TOKEN", "x"), HIDDEN_VALUE);
        assert_eq!(display_value("DB_URL", "mysql://root:hunter2@localhost/db"), HIDDEN_VALUE);
        assert_eq!(display_value("EDITOR", "nano"), "nano");
        assert_eq!(display_value("API_TOKEN", ""), "", "an empty value has nothing to hide");
        assert_eq!(display_value("MY_VAR", "Привіт ґ"), "Привіт ґ");
    }

    #[test]
    fn session_list_drops_agent_variables_and_hides_secrets() {
        let session: HashMap<String, String> = [
            ("DISPLAY", ":0"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_SESSION", "x"),
            ("ANTHROPIC_API_KEY", "sk-ant-0123456789"),
            ("ANTIGRAVITY_CONVERSATION_ID", "00000000-1111-2222-3333-444444444444"),
            ("AGY_REQUIRE_AUTH", "1"),
            ("AI_AGENT", "agent"),
            ("SECRET_SESSION_PASSWORD", "hunter2"),
            ("DB_URL", "postgres://bob:pw@db/x"),
            ("editor", "vi"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let mut sources = BTreeMap::new();
        sources.insert("DISPLAY".to_string(), vec!["LightDM".to_string(), "at sign-in".to_string()]);
        let rows = session_source_rows(&session, &sources);
        let names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(names, ["DB_URL", "DISPLAY", "editor", "SECRET_SESSION_PASSWORD"]);
        assert_eq!(rows[0].1, HIDDEN_VALUE);
        assert_eq!(rows[1], ("DISPLAY".into(), ":0".into(), "LightDM; at sign-in".into()));
        assert_eq!(rows[2].1, "vi");
        assert_eq!(rows[3].1, HIDDEN_VALUE);
        assert!(rows.iter().all(|r| !r.1.contains("hunter2") && !r.1.contains("pw@")));
        for n in ["CLAUDECODE", "claude_x", "ANTHROPIC_BASE_URL", "ANTIGRAVITY_AGENT", "AGY_X", "AI_AGENT"] {
            assert!(is_agent_session_var(n), "{n}");
        }
        assert!(!is_agent_session_var("AGENT_SOCK") && !is_agent_session_var("DISPLAY"));
    }
