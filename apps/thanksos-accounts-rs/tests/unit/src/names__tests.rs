// Tests moved from src/names.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_transliterate_ukrainian() {
    assert_eq!(transliterate("Олена Петренко"), "olena petrenko");
    assert_eq!(transliterate("Згорани"), "zghorany");
    assert_eq!(transliterate("Євген Їжак Юрій Ярослав"), "yevhen yizhak yurii yaroslav");
    assert_eq!(login_from("Олена Петренко", &[]), "olena");
    assert_eq!(login_from("Олена", &["olena".into()]), "olena2");
    assert_eq!(login_from("Admin", &[]), "admin1");
}

#[test]
fn test_only_the_ukrainian_alphabet_is_mapped() {
    for ch in ['\u{451}', '\u{44b}', '\u{44d}', '\u{44a}'] {
        assert_eq!(ua_map(ch, false), None, "{ch}");
        assert_eq!(ua_map(ch, true), None, "{ch}");
    }
    // Unmapped letters never leak into a sign-in name; an all-unmapped name falls back.
    assert_eq!(login_from("\u{44d}\u{44a}", &[]), "user");
    assert_eq!(login_from("", &[]), "user");
    assert_eq!(login_from("   ", &[]), "user");
    assert_eq!(login_from("Ґанна", &[]), "ganna");
}

#[test]
fn test_login_from_never_panics_on_long_or_odd_input() {
    let long = "Я".repeat(10_000);
    let base = login_from(&long, &[]);
    assert_eq!(base.len(), MAX_LEN);
    let mut taken = vec![base.clone()];
    for _ in 0..12 {
        let next = login_from(&long, &taken);
        assert!(!taken.contains(&next));
        taken.push(next);
    }
    let name = login_from(&long, &taken);
    assert!(name.len() <= MAX_LEN, "{name}");
    assert!(is_valid_unix_name(&name), "{name}");
    assert!(!taken.contains(&name));
    let odd = login_from("\u{0}\u{202e}<script>/../..", &[]);
    assert!(is_valid_unix_name(&odd), "{odd}");
}

#[test]
fn test_validation() {
    assert!(problem("alice", &[], &[]).is_none());
    assert!(problem("Alice", &[], &[]).is_some());
    assert!(problem("root", &[], &[]).is_some());
    assert!(problem("thanksos-dm", &[], &[]).is_some());
    assert!(problem("_thanksos-dm", &[], &[]).is_some());
    assert!(problem("alice", &["alice".into()], &[]).is_some());
    assert!(problem("devs", &[], &["devs".into()]).is_some());
    assert!(display_problem("Alice Smith").is_none());
    assert!(display_problem("Alice:Smith").is_some());
    assert!(group_problem("media_team", &[], &[]).is_none());
    assert!(group_problem("root", &[], &[]).is_some());
}
