// Tests moved from src/regex.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_basic_and_case_insensitive() {
    let r = Regex::new("^WMPRE$").unwrap();
    assert!(r.is_match("wmpre"));
    assert!(r.is_match("WMPRE"));
    assert!(!r.is_match("xwmpre"));
    assert!(!r.is_match("wmprex"));

    let r2 = Regex::new(r"^127\.0\.0\.1$").unwrap();
    assert!(r2.is_match("127.0.0.1"));
    assert!(!r2.is_match("127a0b0c1"));
}

#[test]
fn test_alternation_classes_and_quantifiers() {
    let r = Regex::new(r"^(?:app|web)-[a-z0-9_]+\.\d{1,3}$").unwrap();
    assert!(r.is_match("APP-Host_1.42"));
    assert!(r.is_match("web-x.7"));
    assert!(!r.is_match("app-host.1234"));
    assert!(!r.is_match("other-host.1"));
}

#[test]
fn test_zero_width_loop_terminates() {
    let r = Regex::new("(a*)*b").unwrap();
    assert!(r.is_match("aaaaab"));
    assert!(!r.is_match("aaaaa"));
}

#[test]
fn test_invalid_patterns() {
    assert!(Regex::new("(unclosed").is_err());
    assert!(Regex::new("[unclosed").is_err());
    assert!(Regex::new("*bad").is_err());
    assert!(Regex::new("trail\\").is_err());
}

#[test]
fn test_hostile_patterns_are_rejected_not_fatal() {
    // Deep nesting would overflow the recursive parser's stack.
    let deep = format!("{}a{}", "(".repeat(100_000), ")".repeat(100_000));
    assert!(Regex::new(&deep).is_err());
    let ok_depth = format!("{}a{}", "(".repeat(64), ")".repeat(64));
    assert!(Regex::new(&ok_depth).unwrap().is_match("A"));
    // Exponential expansion would exhaust memory.
    assert!(Regex::new("((a{1000}){1000}){1000}").is_err());
    assert!(Regex::new("(a{1000}){1000}").is_err());
    assert!(Regex::new("a{1000}").is_ok());
    // Unbounded quantifier stacking.
    assert!(Regex::new(&format!("a{}", "*".repeat(100_000))).is_err());
    assert!(Regex::new("a**").is_err());
    assert!(Regex::new("a{2}{3}").is_err());
    assert!(Regex::new("a*?*").is_err());
    // Oversized pattern.
    assert!(Regex::new(&"a".repeat(5000)).is_err());
    // Unclosed / stray parens.
    assert!(Regex::new(")").is_err());
    assert!(Regex::new("a)").is_err());
    assert!(Regex::new("(?").is_err());
    assert!(Regex::new("[").is_err());
    assert!(Regex::new("[\\").is_err());
    assert!(Regex::new("[a-").is_err());
}

#[test]
fn test_lazy_possessive_and_literal_braces() {
    assert!(Regex::new("^ab*?c$").unwrap().is_match("abbc"));
    assert!(Regex::new("^ab*+c$").unwrap().is_match("abbc"));
    assert!(Regex::new("^ab{1,2}?c$").unwrap().is_match("abc"));
    // `{` that is not a valid quantifier is a literal, as in Python.
    let r = Regex::new("a{x").unwrap();
    assert!(r.is_match("A{X"));
    assert!(!r.is_match("ax"));
    assert!(Regex::new("a{,").unwrap().is_match("a{,"));
    assert!(Regex::new("a{2,1}").unwrap().is_match("a{2,1}"));
    assert!(Regex::new("a{99999999999999999999999}").unwrap().is_match("a{99999999999999999999999}"));
    // Non-ASCII / Ukrainian WM_CLASS instances fold case.
    assert!(Regex::new("^ПРИВІТ$").unwrap().is_match("привіт"));
    assert!(Regex::new("").unwrap().is_match(""));
}
