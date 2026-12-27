// Tests moved from src/services/locale.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{fail, ok, refusals, temp_root, Bench, MockRunner, TempRoot};

fn root(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write(SUPPORTED, "de_AT.UTF-8 UTF-8\nde_AT ISO-8859-1\nsr_RS.UTF-8@latin UTF-8\nfr_FR ISO-8859-1\nuk_UA.UTF-8 UTF-8\n");
    r
}

fn system(broken: bool) -> Arc<MockRunner> {
    let made = std::sync::Arc::new(std::sync::Mutex::new(vec!["C".to_string(), "uk_UA.utf8".to_string()]));
    MockRunner::new(move |t, a| match t {
        Tool::Locale => ok(&(made.lock().unwrap().join("\n") + "\n")),
        Tool::LocaleGen if broken => fail("cannot open"),
        Tool::LocaleGen => {
            made.lock().unwrap().push(a[0].replace(".UTF-8", ".utf8"));
            ok(&format!("Generating locales\n  {} done\n", a[0]))
        }
        _ => fail("?"),
    })
}

fn bench(r: &TempRoot, run: &Arc<MockRunner>) -> Bench {
    Bench::new(&r.config(), Arc::new(Locale::new(r.config(), run.clone())))
}

#[test]
fn one_fixed_command_with_the_checked_name() {
    let (r, run) = (root("loc-add"), system(false));
    let b = bench(&r, &run);
    assert_eq!(b.json("AddLocale", &("de_AT",))["added"], "de_AT.UTF-8");
    assert_eq!(b.json("AddLocale", &("sr_RS@latin",))["added"], "sr_RS.UTF-8@latin");
    assert_eq!(run.lines().iter().filter(|l| l.starts_with("LocaleGen")).collect::<Vec<_>>(), ["LocaleGen de_AT.UTF-8", "LocaleGen sr_RS.UTF-8@latin"]);
    assert_eq!(b.auth.asked.lock().unwrap().len(), 2);
    // Already there: nothing runs, but polkit is asked first, so a refused caller never learns
    // what is installed.
    assert_eq!(b.json("AddLocale", &("uk_UA",))["already"], true);
    assert_eq!(b.auth.asked.lock().unwrap().len(), 3);
    assert_eq!(run.lines().iter().filter(|l| l.starts_with("LocaleGen")).count(), 2);
    for (answer, gate, kind) in refusals() {
        let denied = Bench::with(&r.config(), Arc::new(Locale::new(r.config(), run.clone())), answer, gate);
        assert_eq!(denied.error("AddLocale", &("uk_UA",)), kind, "installed or not, the refusal is the same");
    }
    assert_eq!(bench(&r, &system(true)).error("AddLocale", &("de_AT",)), "Failed");
    // If locale-gen exits 0 without making the locale appear in `locale -a`, fail honestly.
    let silent = MockRunner::new(|t, _| match t {
        Tool::Locale => ok("C\nuk_UA.utf8\n"),
        Tool::LocaleGen => ok("Generating locales\n"),
        _ => fail("?"),
    });
    assert_eq!(bench(&r, &silent).error("AddLocale", &("de_AT",)), "Failed");
}

#[test]
fn other_names_start_nothing() {
    let (r, run) = (root("loc-bad"), system(false));
    let b = bench(&r, &run);
    for no in ["", "fr_FR", "xx_XX", "de_AT.UTF-8", "--help", "de_AT;id", "../de", "de_AT ", "de_AT@", "DE_at", "de_AT\n"] {
        assert_eq!(b.error("AddLocale", &(no,)), "Invalid", "{no:?}");
    }
    assert!(run.lines().is_empty() && b.auth.asked.lock().unwrap().is_empty());
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let (r, run) = (root("loc-deny"), system(false));
        let b = Bench::with(&r.config(), Arc::new(Locale::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("AddLocale", &("de_AT",)), kind);
        assert!(!run.lines().iter().any(|l| l.starts_with("LocaleGen")));
    }
}
