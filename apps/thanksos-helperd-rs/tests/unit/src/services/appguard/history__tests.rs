// Tests moved from src/services/appguard/history.rs (module `tests`). Compiled only in test builds.
use super::*;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-ag-hist-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn keeps_the_last_32() {
    let d = tmp("ring");
    let h = History::new(d.clone());
    for g in 1..=40 {
        h.save(&Record { generation: g, what: format!("c{g}"), ..Record::default() }).unwrap();
    }
    let gens = h.generations();
    assert_eq!(gens.len(), KEEP);
    assert_eq!(gens.first(), Some(&9));
    assert_eq!(h.latest(), 40);
    assert_eq!(h.before(40), Some(39));
    assert_eq!(h.before(9), None);
    assert_eq!(h.load(40).unwrap().what, "c40");
    assert_eq!(h.list().len(), KEEP);
    assert_eq!(h.list()[0]["generation"], 40);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pending_round_trip() {
    let d = tmp("pending");
    let h = History::new(d.clone());
    assert!(h.pending().is_none());
    let p = Pending { generation: 5, previous: 4, deadline: 99 };
    h.set_pending(Some(&p)).unwrap();
    assert_eq!(h.pending(), Some(p));
    h.set_pending(None).unwrap();
    h.set_pending(None).unwrap();
    assert!(h.pending().is_none());
    let _ = std::fs::remove_dir_all(d);
}
