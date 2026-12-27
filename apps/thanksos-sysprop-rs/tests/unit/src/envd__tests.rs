// Tests moved from src/envd.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_and_expand_systemd_rules() {
    let text = "# comment\nFOO=bar\nQUOTED=\"hello \\\"world\\\"\"\nEMPTY=\nPATH=${PATH}:/opt/bin\n";
    let parsed = parse(text);
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed[0].key, "FOO");
    assert_eq!(parsed[0].value.as_deref(), Some("bar"));
    assert_eq!(parsed[1].value.as_deref(), Some("hello \"world\""));
    assert_eq!(parsed[2].value, None);
    assert_eq!(parsed[3].value.as_deref(), Some("${PATH}:/opt/bin"));

    let mut fb = HashMap::new();
    fb.insert("PATH".into(), "/usr/bin:/bin".into());
    assert_eq!(
        expand("${PATH}:/opt/bin:$$:${UNSET:-fallback}", &HashMap::new(), Some(&fb)),
        "/usr/bin:/bin:/opt/bin:$:fallback"
    );
}

#[test]
fn test_percent_to_template_and_quote_roundtrip() {
    assert_eq!(percent_to_template("%HOME%/bin"), "${HOME}/bin");
    let q = quote("hello world").unwrap();
    let parsed = parse(&format!("X={q}\n"));
    assert_eq!(parsed[0].value.as_deref(), Some("hello world"));
}

#[test]
fn test_set_and_remove_in_text() {
    let orig = "# header\nA=1\nB=2\n";
    let updated = set_in_text(orig, "A", "42").unwrap();
    assert_eq!(updated, "# header\nA=42\nB=2\n");
    let added = set_in_text(&updated, "C", "three").unwrap();
    assert_eq!(added, "# header\nA=42\nB=2\nC=three\n");
    let removed = remove_in_text(&added, "B");
    assert_eq!(removed, "# header\nA=42\nC=three\n");
}

#[test]
fn test_signin_never_replaces_path_and_skips_session() {
    let tmp = env::temp_dir().join(format!("thanksos-sysprop-envd-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    fs::write(
        tmp.join(OWN_FILE),
        "MY_VAR=hello\nDISPLAY=:99\nPATH=/my/before:${PATH}:/my/after\n",
    )
    .unwrap();

    let mut env_map = HashMap::new();
    env_map.insert("PATH".into(), "/usr/bin:/bin".into());
    env_map.insert("DISPLAY".into(), ":1".into());
    let imp = signin_compute(&env_map, true, Some(&tmp));
    assert_eq!(imp.exports_map.get("MY_VAR").map(String::as_str), Some("hello"));
    assert_eq!(
        imp.exports_map.get("PATH").map(String::as_str),
        Some("/my/before:/usr/bin:/bin:/my/after")
    );
    assert_eq!(imp.skipped.get("DISPLAY").map(String::as_str), Some("session"));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn user_files_are_written_owner_only_and_never_through_a_symlink() {
    let tmp = env::temp_dir().join(format!("thanksos-sysprop-envd-atomic-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let target = tmp.join("50-test.conf");
    let staging = tmp.join("50-test.conf.thanksos-sysprop-tmp");
    // A planted symlink at the temp path must not redirect the write.
    let victim = tmp.join("victim");
    fs::write(&victim, "keep").unwrap();
    std::os::unix::fs::symlink(&victim, &staging).unwrap();
    write_atomic(&target, &staging, "API_TOKEN=abc\n").unwrap();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    assert_eq!(fs::read_to_string(&target).unwrap(), "API_TOKEN=abc\n");
    assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
    // An existing file keeps the mode its owner chose.
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    write_atomic(&target, &staging, "A=1\n").unwrap();
    assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o640);
    assert!(!staging.exists());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn hostile_env_files_parse_without_panics() {
    let long = "X".repeat(200_000);
    let cases = [
        String::new(),
        "=\n".into(),
        "A\n".into(),
        "A=\"unterminated\n".into(),
        "A=${\n".into(),
        "A=$\n".into(),
        "A=${B:-${C\n".into(),
        "A=\\\n".into(),
        "\u{0}\u{1}=\u{7f}\n".into(),
        format!("{long}={long}\n"),
        "A='x\nB=2\n".into(),
        "ПРИВІТ=ґ\n".into(),
    ];
    for text in &cases {
        let parsed = parse(text);
        for a in &parsed {
            let _ = set_in_text(text, &a.key, "v");
            let _ = remove_in_text(text, &a.key);
        }
        let _ = set_in_text(text, "NEW", "value with spaces $HOME");
    }
}
