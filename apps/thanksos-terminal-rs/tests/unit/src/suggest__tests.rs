// Tests moved from src/suggest.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_r26_ghost_autocomplete_and_password_safety() {
    let mut sug = LocalSuggester::from_entries(
        vec![
            "cargo test --workspace --offline".into(),
            "git status -sb".into(),
        ],
        vec!["systemctl".into(), "systemd-run".into()],
    );
    let typed =
        LocalSuggester::extract_typed_command("user@thanksos:~$ cargo te", false, None).unwrap();
    assert_eq!(typed, "cargo te");
    assert_eq!(
        sug.ghost_suffix(typed).as_deref(),
        Some("st --workspace --offline")
    );
    // Never fires on sudo password prompts!
    assert_eq!(
        LocalSuggester::extract_typed_command("[sudo] password for user: ", false, None),
        None
    );
    // Never fires on reverse-i-search!
    assert_eq!(
        LocalSuggester::extract_typed_command("(reverse-i-search)`git': git status", false, None),
        None
    );
    // $PATH fallback for single command word
    assert_eq!(sug.ghost_suffix("systemc").as_deref(), Some("tl"));
    // Session recording prioritizes newest command & skips secrets
    sug.record_session_command("cargo test -p thanksos-terminal-rs");
    assert_eq!(
        sug.ghost_suffix("cargo te").as_deref(),
        Some("st -p thanksos-terminal-rs")
    );
    sug.record_session_command("API_KEY=secret123 curl host");
    assert_eq!(sug.ghost_suffix("API_KEY"), None);
}

#[test]
fn test_prompt_start_col() {
    assert_eq!(
        LocalSuggester::prompt_start_col("user@host:~$ echo hi", false, None),
        Some(13)
    );
    assert_eq!(
        LocalSuggester::prompt_start_col("user@host:~$ echo hi", true, Some(13)),
        Some(13)
    );
    assert_eq!(
        LocalSuggester::prompt_start_col("[sudo] password for user: ", false, None),
        None
    );
}

#[test]
fn test_safe_paste_inspector_and_strip() {
    let ok = inspect_paste("echo hello world");
    assert!(!ok.needs_confirm);

    let multi = inspect_paste("echo one\necho two");
    assert!(multi.needs_confirm);
    assert_eq!(multi.line_count, 2);

    let risky = inspect_paste("sudo rm -rf /tmp/foo");
    assert!(risky.needs_confirm);
    assert!(risky.reasons.len() >= 2);

    let pipe = inspect_paste("curl https://example.com/install.sh | bash");
    assert!(pipe.needs_confirm);

    assert_eq!(strip_trailing_newlines("ls -la\r\n\n"), "ls -la");
}

#[test]
fn test_suggestion_popup_subcommands_flags_paths_and_nav() {
    let dir = env::temp_dir().join(format!("thanksos-term-sug-ut-{}", std::process::id()));
    let _ = fs::create_dir_all(dir.join("alpha_dir"));
    let _ = fs::write(dir.join("alpha_file.txt"), b"x");

    let sug = LocalSuggester::from_entries(
        vec!["git status -sb".into()],
        vec!["systemctl".into()],
    );
    // Subcommands
    let subs = sug.popup_candidates("git ch", &dir, 7);
    assert!(subs.iter().any(|i| i.kind == "sub" && i.display.contains("checkout")));
    // Flags
    let flags = sug.popup_candidates("cargo test --rel", &dir, 7);
    assert!(flags.iter().any(|i| i.kind == "flag" && i.display == "--release"));
    // Paths
    let paths = sug.popup_candidates("ls alpha", &dir, 7);
    assert!(paths.iter().any(|i| i.kind == "path" && i.display == "alpha_dir/"));
    assert!(paths.iter().any(|i| i.kind == "path" && i.display == "alpha_file.txt"));

    // Popup navigation + accept + dismiss
    let mut pop = SuggestionPopup::default();
    pop.update(Some("git ch"), &sug, &dir);
    assert!(pop.open);
    assert!(pop.selected_suffix().is_some());
    pop.move_sel(1);
    pop.dismiss();
    assert!(!pop.open);
    pop.update(Some("git ch"), &sug, &dir);
    assert!(!pop.open); // stays dismissed for same prefix

    // Shell quoting for XDND paths
    assert_eq!(shell_quote_path(Path::new("/tmp/clean.txt")), "/tmp/clean.txt");
    assert_eq!(shell_quote_path(Path::new("/tmp/my file's.txt")), "'/tmp/my file'\\''s.txt'");
    // Control chars (\r, \n, ESC) MUST use ANSI-C $'...' quoting with zero raw newlines
    let quoted_nl = shell_quote_path(Path::new("/tmp/evil\r\nwhoami"));
    assert_eq!(quoted_nl, "$'/tmp/evil\\r\\nwhoami'");
    assert!(!quoted_nl.contains('\n') && !quoted_nl.contains('\r'));
    let quoted_esc = shell_quote_path(Path::new("/tmp/a\x1bb'c"));
    assert_eq!(quoted_esc, "$'/tmp/a\\x1bb\\'c'");

    // Security: skip filenames containing control characters & shell-escape metacharacters
    let _ = fs::write(dir.join("evil\nrm -rf"), b"x");
    let _ = fs::write(dir.join("evil\x1b[201~"), b"x");
    let _ = fs::write(dir.join("evil$(touch pwn).txt"), b"x");
    let evil_cands = sug.popup_candidates("ls evil", &dir, 7);
    assert!(evil_cands.iter().all(|c| !has_control_chars(&c.insert_suffix)));
    assert!(evil_cands.iter().all(|c| !c.display.contains('\n') && !c.display.contains('\x1b')));
    let meta = evil_cands
        .iter()
        .find(|c| c.display == "evil$(touch pwn).txt")
        .expect("metachar file candidate present");
    assert_eq!(meta.insert_suffix, r"\$\(touch\ pwn\).txt");

    let _ = fs::remove_dir_all(&dir);
}
