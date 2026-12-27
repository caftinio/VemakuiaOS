// Tests moved from src/brand_rust.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::brand::{parse_rules, scan_paths};
use std::collections::BTreeSet;
use std::env;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let p = env::temp_dir().join(format!("thanksos-shell-brand-rs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn base_rules() -> BrandRules {
    parse_rules("[banned]\nwin10\nw10\nwindows\nclaude\nantigravity\nanthropic\ngemini\n", "test")
}

#[test]
fn workspace_is_recognised_by_its_manifest_and_common_crate() {
    let t = Tmp::new("detect");
    assert!(!is_rust_workspace(&t.0), "no Cargo.toml");
    t.put("Cargo.toml", "[workspace]\nresolver = \"2\"\nmembers = [\"crates/thanksos-common-rs\"]\n");
    assert!(!is_rust_workspace(&t.0), "no crates/thanksos-common-rs");
    t.put("crates/thanksos-common-rs/Cargo.toml", "[package]\nname = \"thanksos-common-rs\"\n");
    assert!(is_rust_workspace(&t.0));
    t.put("Cargo.toml", "[package]\nname = \"one\"\n# [workspace]\n");
    assert!(!is_rust_workspace(&t.0), "a single crate (and a commented table) is no workspace");
    t.put("Cargo.toml", "  [workspace]   # all crates\n");
    assert!(is_rust_workspace(&t.0));
}

#[test]
fn only_crate_folders_are_scanned() {
    let files: Vec<String> = ["Cargo.toml", "README.md", "apps/a/src/lib.rs", "crates/c/src/x.rs", "docs/w.md", "appsx/y.rs"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(rust_workspace_files(&files), vec!["apps/a/src/lib.rs".to_string(), "crates/c/src/x.rs".into()]);
}

#[test]
fn gate_env_prefixes_and_deny_lists_pass_while_real_names_are_reported() {
    let rules = rust_workspace_rules(&base_rules());
    assert!(rules.problems.is_empty(), "{:?}", rules.problems);
    let t = Tmp::new("scan");
    let clean = [
        r#"const PREFIXES: &[&[u8]] = &[b"CLAUDE", b"ANTIGRAVITY_", b"AGY_"];"#,
        r#"if env::var_os("CLAUDECODE").is_some() || env::var_os("CLAUDE_CODE_ENTRYPOINT").is_some() {}"#,
        r#"let hidden = ["ANTHROPIC_API_KEY", "ANTIGRAVITY_CSRF_TOKEN", "GEMINI_CLI"];"#,
        r#"assert!(session_var("claude_x")); assert!(!session_var("XCLAUDE"));"#,
        r#"let blob = b"PATH=/bin\0CLAUDECODE=1\0";"#,
        r#"let banned = ["windows", "microsoft", "win10", "win7", "segoe"];"#,
        "let q = self.mant.div_pow10(drop); let one = BigUint::pow10(3);",
    ];
    let reported = [
        "pub fn in_claude_or_automation_env() -> bool {",
        "// Like Claude's status menu",
        r#"let name = "win10-start";"#,
        "let w10 = wx * (1.0 - wy);",
        "// Gemini tray icon",
    ];
    for (i, line) in clean.iter().enumerate() {
        t.put(&format!("apps/a/src/clean{i}.rs"), line);
    }
    for (i, line) in reported.iter().enumerate() {
        t.put(&format!("crates/c/src/hit{i}.rs"), line);
    }
    t.put("apps/thanksos-photoviewer-rs/src/ui.rs", "let w10 = wx * iwy;\n");
    let files: Vec<String> = (0..clean.len())
        .map(|i| format!("apps/a/src/clean{i}.rs"))
        .chain((0..reported.len()).map(|i| format!("crates/c/src/hit{i}.rs")))
        .chain(["apps/thanksos-photoviewer-rs/src/ui.rs".to_string()])
        .collect();
    let rep = scan_paths(&t.0, &files, &rules);
    assert_eq!(rep.files, files.len());
    let hit_files: BTreeSet<&str> = rep.hits.iter().map(|h| h.file.as_str()).collect();
    for i in 0..clean.len() {
        assert!(!hit_files.contains(format!("apps/a/src/clean{i}.rs").as_str()), "{:?}", rep.hits);
    }
    for i in 0..reported.len() {
        assert!(hit_files.contains(format!("crates/c/src/hit{i}.rs").as_str()), "line {i} not reported: {:?}", rep.hits);
    }
    assert!(!hit_files.contains("apps/thanksos-photoviewer-rs/src/ui.rs"), "bilinear weights are allowed there");

    // The same lines with the plain library rules: the allow list is what clears them.
    let plain = scan_paths(&t.0, &files, &base_rules());
    assert!(plain.hits.iter().any(|h| h.file == "apps/a/src/clean0.rs"));
    assert!(plain.hits.iter().any(|h| h.file == "apps/a/src/clean5.rs"));
}

#[test]
fn gate_env_tokens_are_blanked_by_hashed_prefix_only() {
    let blank = |s: &str| blank_gate_env_tokens(s);
    // Same length, only the gate names blanked.
    let s = r#"k == "CLAUDECODE" || k.starts_with("AGY_") && x == MY_ANTHROPIC_KEY"#;
    assert_eq!(blank(s).len(), s.len());
    assert_eq!(blank(s), r#"k == "          " || k.starts_with("    ") && x == MY_             "#);
    assert_eq!(blank("CODEX_SANDBOX OPENAI_API_KEY GEMINI_CLI_X ANTIGRAVITY"), "                                                     ");
    // No letter before, no lower-case letter after.
    assert_eq!(blank("XCLAUDE CLAUDEx Claude"), "XCLAUDE CLAUDEx Claude");
    // Digits before are fine (an environ blob), plain words are not gate names.
    assert_eq!(blank(r"\0CLAUDE_X=1"), r"\0        =1");
    assert_eq!(blank("GEMINI ANTHROPIC WINDOWS"), "GEMINI ANTHROPIC WINDOWS");
    // Quoted test forms.
    assert_eq!(blank(r#"f("claude_x") f("XCLAUDE") f("XPATH")"#), r#"f("        ") f("       ") f("XPATH")"#);
    assert_eq!(blank(r#"f("claude") f("claude_") f(claude_x)"#), r#"f("claude") f("claude_") f(claude_x)"#);
    // Non-ASCII text stays intact.
    assert_eq!(blank("Привіт CLAUDE_X ї"), "Привіт          ї");
}

#[test]
fn rust_workspace_row_reads_the_root_licence_and_names_the_repo() {
    let t = Tmp::new("row");
    t.put("Cargo.toml", "[workspace]\n");
    t.put("crates/thanksos-common-rs/src/lib.rs", "pub fn ok() {}\n");
    t.put("apps/x/src/lib.rs", "// in_claude_env\n");
    t.put("LICENSE", "This is free and unencumbered software released into the public domain.\n");
    t.put("README.md", "win10 notes outside the crates are not scanned\n");
    let row = rust_workspace_row(&t.0, &base_rules(), false);
    assert_eq!(row.repo, RUST_WORKSPACE_REPO);
    assert_eq!(row.files, 2, "only apps/ and crates/");
    assert_eq!(row.brand, 1);
    assert_eq!(row.counts.get("claude"), Some(&1));
    assert!(row.licence_file.present, "the root LICENSE is found: {:?}", row.licence_file);
}
