// Tests moved from src/i18n.rs (module `tests`). Compiled only in test builds.
use super::*;

struct Reset(String);
impl Drop for Reset {
    fn drop(&mut self) {
        let _ = thanksos_common_rs::i18n::set_active_locale(&self.0);
    }
}

/// `"…"` source literals with their escapes resolved.
fn unescape(lit: &str) -> String {
    let mut out = String::new();
    let mut it = lit.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// The text of a string literal that starts at `rest` (up to its closing quote).
fn literal(rest: &str) -> Option<&str> {
    let mut esc = false;
    for (i, c) in rest.char_indices() {
        match c {
            '\\' if !esc => esc = true,
            '"' if !esc => return Some(&rest[..i]),
            _ => esc = false,
        }
    }
    None
}

#[ignore = "locale pack cut"]
#[test]
fn ukrainian_texts_have_no_russian_letters() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/i18n.rs"));
    let bad: Vec<&str> = src.lines().filter(|l| l.chars().any(|c| "ыэёъЫЭЁЪ".contains(c))).filter(|l| !l.contains("ыэёъЫЭЁЪ")).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Every literal passed to `tr` or `tr_dyn` in this crate reads in Ukrainian, from the shared
/// catalog or the table here.
#[ignore = "locale pack cut"]
#[test]
fn every_tr_literal_has_ukrainian() {
    let _guard = TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _reset = Reset(thanksos_common_rs::i18n::active_locale());
    thanksos_common_rs::i18n::set_active_locale("uk").unwrap();
    // Names that stay as they are in every language.
    let keep = ["ThanksOS"];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut missing = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        for call in ["tr(\"", "tr_dyn(\""] {
            let mut rest = text.as_str();
            while let Some(i) = rest.find(call) {
                let prev = rest[..i].chars().last();
                rest = &rest[i + call.len()..];
                if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(lit) = literal(rest) else { break };
                let en = unescape(lit);
                if keep.contains(&en.as_str()) {
                    continue;
                }
                let leaked: &'static str = Box::leak(en.clone().into_boxed_str());
                if tr(leaked) == leaked && tr_dyn(leaked) == leaked {
                    missing.push(format!("{}: {en}", e.file_name().to_string_lossy()));
                }
            }
        }
    }
    assert!(missing.is_empty(), "untranslated: {missing:#?}");
}

#[ignore = "locale pack cut"]
#[test]
fn ssh_job_messages_read_in_ukrainian() {
    let _guard = TEST_LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _reset = Reset(thanksos_common_rs::i18n::active_locale());
    thanksos_common_rs::i18n::set_active_locale("uk").unwrap();
    for m in [
        crate::ssh_install::HELPER_SILENT,
        "The package helper gave an unreadable answer.",
        "The installation was cancelled.",
        "The package manager failed.",
        "The system bus connection closed.",
        crate::remote_ssh::ENABLE_INTERRUPTED,
        crate::remote_ssh::DISABLE_INTERRUPTED,
        crate::remote_ssh::UNDO_FAILED,
        crate::remote_ssh::NOT_SERVING,
    ] {
        assert_ne!(tr_dyn(m), m, "{m}");
    }
    assert_eq!(tr_dyn("The package manager stopped with exit code 100."), "Менеджер пакунків завершився з кодом 100.");
    assert_eq!(
        ssh_detail_tr("Could not undo: stop ssh.service: denied\nE: apt said no\nAlready done: enable ssh.service"),
        "Не вдалося скасувати: stop ssh.service: denied\nE: apt said no\nУже виконано: enable ssh.service"
    );
    thanksos_common_rs::i18n::set_active_locale("en").unwrap();
    assert_eq!(ssh_detail_tr("Could not undo: x"), "Could not undo: x");
}
