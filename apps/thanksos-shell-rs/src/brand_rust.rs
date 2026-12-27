//! `--brand-check --tree <Rust workspace>`: the native Rust workspace (no app of apps.toml) is
//! scanned as one repo, with the agent-session gate environment names and test deny-lists allowed.
//!
//! This file holds the brand check's own rules and test data, so it allows itself.

use crate::brand::{brand_row, BrandRow, BrandRules, RuleProblem};
use crate::env_paths::{expand_tilde, ShellContext};
use crate::licences;
use crate::regex_lite::Regex;
use std::fs;
use std::path::{Path, PathBuf};

/// Repo name of the native Rust workspace in brand reports (it is no app of apps.toml).
pub const RUST_WORKSPACE_REPO: &str = "thanksos-rust";
/// Folders of the workspace whose tracked files are scanned: every crate's sources and data.
pub const RUST_SCAN_DIRS: &[&str] = &["apps/", "crates/"];

/// Allow rules of the workspace. The functional agent-session gate environment names (the apps
/// read them to turn read-only inside an agent session and hide vendor credentials) are allowed
/// by [`blank_gate_env_tokens`], which matches them by hashed prefix (`agent_gate`), so no name
/// is spelled here. Prose, identifiers and lower-case names are still reported.
pub const RUST_GATE_ENV_ALLOW: &[&str] = &[
    // Official test deny-lists: `let banned = ["windows", …];` is the list a test checks against.
    r"(?<=let banned = \[)[^\]]*",
    // Powers of ten (`pow10`, `mul_pow10`): arithmetic, not the old short name.
    r"(?<![A-Za-z0-9])(?:[a-z0-9]+_)*pow10(?![A-Za-z0-9])",
];

/// Files whose data needs a banned word, `(GLOB, "TERM,TERM…")` as in `[allow-file]`.
pub const RUST_ALLOW_FILES: &[(&str, &str)] = &[
    // This file: the brand check's own rules and test data for the workspace.
    ("apps/thanksos-shell-rs/src/brand_rust.rs", "*"),
    // Bilinear sample weights w00 / w10 / w01 / w11.
    ("apps/thanksos-lockscreen-rs/src/graphics.rs", "w10"),
    ("apps/thanksos-photoviewer-rs/src/ui.rs", "w10"),
    ("apps/thanksos-settings-rs/src/mouseprops.rs", "w10"),
    ("crates/thanksos-common-rs/src/icon_loader.rs", "w10"),
    // The Unicode (CLDR) name of the zodiac emoji.
    ("apps/thanksos-clipboard-rs/src/emoji_data.rs", "gemini"),
];

/// A native Rust workspace: a `Cargo.toml` with a `[workspace]` table and `crates/thanksos-common-rs`.
pub fn is_rust_workspace(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path.join("Cargo.toml")) else { return false };
    let has_table = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .any(|l| l == "[workspace]");
    has_table && path.join("crates/thanksos-common-rs").is_dir()
}

/// The tracked files of a Rust workspace that belong to its crates.
pub fn rust_workspace_files(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|f| RUST_SCAN_DIRS.iter().any(|d| f.starts_with(d)))
        .cloned()
        .collect()
}

/// A gate environment name: an agent-session, vendor-credential or tool-family prefix.
fn is_gate_env_name(tok: &[u8]) -> bool {
    thanksos_common_rs::agent_gate::is_secret_env_key(tok) || thanksos_common_rs::agent_gate::is_family_env_key(tok)
}

/// Blank (same length) the gate environment names in `text`:
/// - an upper-case token `[A-Z][A-Z0-9_]*` with no letter before it and no lower-case letter
///   after it, whose prefix is a gate name (also inside a longer name after `_` or a digit);
/// - gate tests: a quoted lower-case `"name_x"` whose upper-case form is a gate name (prefixes
///   ignore case), and a quoted `"X…"` probe that a gate name follows (a non-prefix must not match).
pub fn blank_gate_env_tokens(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let is_upper_tail = |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_';
    let is_lower_tail = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        let prev = if i > 0 { b[i - 1] } else { 0 };
        if prev.is_ascii_alphabetic() || !b[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let upper = b[i].is_ascii_uppercase();
        let mut j = i + 1;
        while j < b.len() && if upper { is_upper_tail(b[j]) } else { is_lower_tail(b[j]) } {
            j += 1;
        }
        let tok = &b[i..j];
        let quoted = prev == b'"' && b.get(j) == Some(&b'"');
        let allowed = if upper {
            (!b.get(j).is_some_and(|c| c.is_ascii_lowercase()) && is_gate_env_name(tok))
                || (quoted && tok.len() > 1 && tok[0] == b'X' && is_gate_env_name(&tok[1..]))
        } else {
            quoted
                && tok.iter().position(|&c| c == b'_').is_some_and(|u| u > 0 && u + 1 < tok.len())
                && is_gate_env_name(&tok.to_ascii_uppercase())
        };
        if allowed {
            out[i..j].fill(b' ');
            i = j;
        } else {
            i += 1;
        }
    }
    // Only ASCII bytes were replaced by ASCII spaces, so the text stays valid UTF-8.
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The library's rules plus the workspace's gate-env allow list and deny-list files.
pub fn rust_workspace_rules(base: &BrandRules) -> BrandRules {
    let mut rules = base.clone();
    rules.allow_blank.push(blank_gate_env_tokens);
    for pat in RUST_GATE_ENV_ALLOW {
        match Regex::new(pat) {
            Ok(rx) => rules.allow.push(rx),
            Err(e) => rules.problems.push(RuleProblem {
                source: "rust-workspace".into(),
                line: 0,
                text: (*pat).into(),
                why: format!("bad regular expression: {e}"),
            }),
        }
    }
    for (glob, terms) in RUST_ALLOW_FILES {
        let set = terms.split(',').map(|t| t.trim().to_ascii_lowercase()).collect();
        rules.allow_file.push(((*glob).to_string(), set));
    }
    rules
}

/// Split `--tree` paths into Rust workspaces (canonical) and the rest (as given).
pub fn split_rust_trees(ctx: &ShellContext, trees: &[String]) -> (Vec<PathBuf>, Vec<String>) {
    let mut rust = Vec::new();
    let mut other = Vec::new();
    for t in trees {
        let expanded = PathBuf::from(expand_tilde(t, &ctx.home));
        let real = fs::canonicalize(&expanded).unwrap_or(expanded);
        if real.is_dir() && is_rust_workspace(&real) {
            if !rust.contains(&real) {
                rust.push(real);
            }
        } else {
            other.push(t.clone());
        }
    }
    (rust, other)
}

/// Brand row of a Rust workspace: its crates' tracked files with the workspace rules.
pub fn rust_workspace_row(root: &Path, rules: &BrandRules, shipped_only: bool) -> BrandRow {
    let all = licences::repo_files(root);
    let files = rust_workspace_files(&all);
    let rules = rust_workspace_rules(rules);
    let mut row = brand_row(RUST_WORKSPACE_REPO, root, &files, &rules, shipped_only, &[], None);
    // The root LICENSE lies beside Cargo.toml, outside the scanned crate folders.
    row.licence_file = licences::root_licence_file(root, Some(&all));
    row
}

#[cfg(test)]
#[path = "../tests/unit/src/brand_rust__tests.rs"]
mod tests;

