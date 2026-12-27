// Tests moved from src/tokidx.rs (module `tests`). Compiled only in test builds.
use super::*;

fn ids(p: Postings<'_>) -> Vec<u32> {
    p.iter().collect()
}

#[test]
fn test_live_bulk_compact_and_merged_prefix_iteration() {
    let mut t = TokenIndex::with_caps(usize::MAX, usize::MAX);
    t.begin_bulk();
    t.push("photo", 1);
    t.push("holiday", 1);
    t.push("photo", 2);
    t.push("photo", 2); // consecutive duplicate ignored
    t.push("photos", 300_000);
    t.finish_bulk(|_| true);
    assert_eq!(t.len(), 3);
    assert_eq!(ids(t.get("photo")), vec![1, 2]);
    assert_eq!(t.get("photo").len(), 2);

    // Live delta merges into the same sorted view.
    t.push("photo", 400_000);
    t.push("phone", 400_001);
    assert_eq!(t.len(), 4);
    assert_eq!(ids(t.get("photo")), vec![1, 2, 400_000]);
    let toks: Vec<&str> = t.prefix("ph").map(|(k, _)| k).collect();
    assert_eq!(toks, vec!["phone", "photo", "photos"]);
    let all: Vec<&str> = t.iter_from("").map(|(k, _)| k).collect();
    assert_eq!(all, vec!["holiday", "phone", "photo", "photos"]);

    // Compaction drops dead IDs and empty tokens.
    t.compact(|eid| eid != 1 && eid != 400_001);
    assert_eq!(t.len(), 2); // photo + photos
    assert_eq!(ids(t.get("photo")), vec![2, 400_000]);
    assert!(t.get("holiday").is_empty());
    assert!(t.get("phone").is_empty());
}

#[test]
fn test_caps_hold_across_base_delta_and_bulk() {
    let mut t = TokenIndex::with_caps(2, 3);
    t.begin_bulk();
    for eid in 1..=10 {
        t.push("alpha", eid);
    }
    t.push("beta", 1);
    t.push("gamma", 1); // vocab full
    t.finish_bulk(|_| true);
    assert_eq!(ids(t.get("alpha")), vec![1, 2, 3]);
    assert!(t.get("gamma").is_empty());
    t.push("beta", 20);
    t.push("beta", 21);
    t.push("beta", 22); // cap 3 reached (1, 20, 21)
    t.push("delta", 23); // vocab full
    assert_eq!(ids(t.get("beta")), vec![1, 20, 21]);
    assert_eq!(t.len(), 2);
    t.begin_bulk();
    t.push("beta", 30);
    t.finish_bulk(|_| true);
    assert_eq!(ids(t.get("beta")), vec![1, 20, 21]);
}
