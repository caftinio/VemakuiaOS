// Tests moved from src/lib.rs (module `journal_gate_tests`). Compiled only in test builds.
use super::*;

fn req(n: &str) -> JournalReq {
    (n.to_string(), Scope::System, n.to_string(), true)
}

#[test]
fn only_one_fetch_runs_and_the_latest_queued_request_wins() {
    let mut g = JournalGate::default();
    assert_eq!(g.request(req("a")).map(|r| r.0), Some("a".into()));
    // Key repeat while "a" runs: nothing new starts, only the last one is kept.
    assert!(g.request(req("b")).is_none());
    assert!(g.request(req("c")).is_none());
    assert!(g.request(req("d")).is_none());
    assert_eq!(g.finished().map(|r| r.0), Some("d".into()));
    assert!(g.request(req("e")).is_none());
    assert_eq!(g.finished().map(|r| r.0), Some("e".into()));
    assert!(g.finished().is_none());
    assert!(!g.in_flight);
    assert_eq!(g.request(req("f")).map(|r| r.0), Some("f".into()));
}
