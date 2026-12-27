// Tests moved from src/budget.rs (module `tests`). Compiled only in test builds.
use super::*;

fn d(total: u64, packed: u64) -> Declared {
    Declared { total, largest: total, entries: 1, packed, overlapping: false }
}

#[test]
fn verdicts() {
    let l = Limits::default();
    assert_eq!(preflight(d(1 << 20, 1 << 19), &l, Some(1 << 40)), Verdict::Ok);
    // 10 GB declared from 10 KB: confirm, not refuse.
    let v = preflight(d(10_000_000_000, 10_000), &l, Some(1 << 40));
    let Verdict::NeedsConfirm(r) = v else { panic!("{v:?}") };
    assert!(r.summary().contains(":1"), "{}", r.summary());
    assert!(r.reasons.iter().any(|x| x.contains("One file")));
    // Small archives with a high ratio are fine (below the floor).
    assert_eq!(preflight(d(100 << 20, 1), &l, None), Verdict::Ok);
    let many = Declared { entries: 1_000_001, ..d(10, 10) };
    assert!(matches!(preflight(many, &l, None), Verdict::NeedsConfirm(_)));
    let ov = Declared { overlapping: true, ..d(10, 10) };
    assert!(matches!(preflight(ov, &l, None), Verdict::NeedsConfirm(_)));
    assert_eq!(preflight(d(100, 10), &l, Some(50)), Verdict::Impossible { need: 100, free: 50 });
}

#[test]
fn limits_file_and_units() {
    let p = std::env::temp_dir().join(format!("thanksos-arc-limits-{}.conf", std::process::id()));
    std::fs::write(&p, "max_total = 2G\nmax_ratio=50 # comment\nbogus = x\n").unwrap();
    let l = Limits::load(&p);
    assert_eq!((l.max_total, l.max_ratio, l.max_entry), (2 << 30, 50, 8 << 30));
    let _ = std::fs::remove_file(&p);
    assert_eq!(human(12 * 1024), "12 KB");
    assert_eq!(human(48 << 30), "48.0 GB");
    assert!(free_space(&std::env::temp_dir()).is_some());
}

#[test]
fn ratio_watch() {
    let mut w = RatioWatch::new(1 << 30, 200, 0);
    assert!(!w.over(10 << 20, 1));
    assert!(w.over(64 << 20, 1024), "65536:1 after 64 MiB");
    let mut w = RatioWatch::new(1 << 40, 200, 0);
    assert!(!w.over(64 << 20, 32 << 20));
    // Below the floor a high ratio is fine; over the total limit is not.
    let mut w = RatioWatch::new(100 << 20, 200, 256 << 20);
    assert!(!w.over(64 << 20, 1));
    assert!(w.over(128 << 20, 1 << 20), "over the total limit");
    let mut w = RatioWatch::new(u64::MAX, 200, 0);
    assert!(!w.over(u64::MAX - 1, u64::MAX), "no overflow at the very end");
}
