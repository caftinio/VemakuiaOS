// Tests moved from src/debver.rs (module `tests`). Compiled only in test builds.
use super::*;
use Ordering::*;

#[test]
fn vectors() {
    for (a, b, want) in [
        ("7.3.8-thanksos10-1", "7.3.8-thanksos2-1", Greater),
        ("7.0.0-48.48", "7.0.0-9.9", Greater),
        ("1:1.0", "2.0", Greater),
        ("1.0~rc1", "1.0", Less),
        ("1.0~~", "1.0~", Less),
        ("1.0", "1.0", Equal),
        ("1.0-1", "1.0", Greater),
        ("1.0a", "1.0", Greater),
        ("1.0+b1", "1.0a", Greater),
        ("1.01", "1.1", Equal),
        ("7.3.8-thanksos2-1", "7.3.8-thanksos1-1", Greater),
        ("7.0.14-thanksos2-1", "7.3.8-thanksos1-1", Less),
        ("595.31-0ubuntu1", "595.24-0ubuntu1", Greater),
        ("2.0", "garbage version", Greater),
    ] {
        assert_eq!(compare(a, b), want, "{a} vs {b}");
        assert_eq!(compare(b, a), want.reverse(), "{b} vs {a}");
    }
}

#[test]
fn parse_refuses_what_dpkg_refuses() {
    for bad in ["", " ", "a b", "x:1.0", "1:", "-1", "1.0_1", "1.0-", "2:1.0-", "abc", "v1.0", "1:a1.0", "~1", ".1", "+1-1"] {
        assert!(parse(bad).is_none(), "{bad:?}");
    }
    // Valid edge cases stay valid.
    for good in ["0", "1.0-1", "1:0.9~rc1-0ubuntu1", "7.3.8-thanksos2-1", "1.0-1-2", "2:7.0.0-48.48"] {
        assert!(parse(good).is_some(), "{good:?}");
    }
    let v = parse("2:7.0.0-48.48").unwrap();
    assert_eq!((v.epoch, v.upstream, v.revision), (2, "7.0.0", "48.48"));
}

/// Cross-check against the real dpkg, read-only (skipped where dpkg is not installed).
#[test]
#[ignore = "needs /usr/bin/dpkg; run with --ignored"]
fn agrees_with_dpkg() {
    if !std::path::Path::new("/usr/bin/dpkg").exists() {
        return;
    }
    let parts = ["0", "1", "1.0", "1.0~rc1", "1.0+b1", "1a", "1.10", "1.9", "7.3.8-thanksos2", "thanksos10", "48.48", "9.9", "1~"];
    let epochs = ["", "", "", "1:", "2:"];
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..2000 {
        let mut make = || {
            let e = epochs[(next() % epochs.len() as u64) as usize];
            let u = parts[(next() % parts.len() as u64) as usize];
            let r = parts[(next() % parts.len() as u64) as usize].replace('-', ".");
            format!("{e}{u}-{r}")
        };
        let (a, b) = (make(), make());
        let ok = |op: &str| {
            std::process::Command::new("/usr/bin/dpkg").args(["--compare-versions", &a, op, &b]).status().is_ok_and(|s| s.success())
        };
        let want = if ok("lt") { Less } else if ok("gt") { Greater } else { Equal };
        assert_eq!(compare(&a, &b), want, "{a} vs {b}");
    }
}
