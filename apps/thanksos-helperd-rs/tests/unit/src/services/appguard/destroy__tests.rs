// Tests moved from src/services/appguard/destroy.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::net::sockdiag::DiagRow;

fn owned(cookie: u64, start: u64, dport: u16, state: u8, ident: Option<FwIdent>) -> Owned {
    Owned {
        row: DiagRow { cookie, dport, state, protocol: 6, family: 2, ..DiagRow::default() },
        tgid: 100,
        start,
        ident,
        exact: true,
    }
}

#[test]
fn exact_targets_need_the_same_process_start() {
    let all = vec![owned(1, 50, 443, 1, None), owned(2, 60, 443, 1, None)];
    // Cookie 1 but a different start: a reused socket of another process. Not touched.
    assert!(select(&all, &Target::Exact(&[(1, 51)])).is_empty());
    let hit = select(&all, &Target::Exact(&[(1, 50), (2, 60)]));
    assert_eq!(hit.len(), 2);
}

#[test]
fn blocking_an_app_closes_only_its_connections() {
    let app = FwIdent::new(1, 10, 0);
    let other = FwIdent::new(1, 11, 0);
    let all = vec![
        owned(1, 5, 443, 1, Some(app)),
        owned(2, 5, 0, 10, Some(app)),
        owned(3, 5, 443, 1, Some(other)),
        owned(4, 5, 80, 1, None),
    ];
    let keys: BTreeSet<FwIdent> = [app].into();
    let hit: Vec<u64> = select(&all, &Target::Idents(&keys)).iter().map(|o| o.row.cookie).collect();
    assert_eq!(hit, vec![1]);
}

#[test]
fn only_administrators_close_other_users_connections() {
    let mut all = vec![owned(1, 5, 443, 1, None), owned(2, 6, 443, 1, None)];
    all[0].row.uid = 1000;
    all[1].row.uid = 0;
    assert!(!foreign(&all, &[(1, 5)], 1000));
    assert!(foreign(&all, &[(1, 5), (2, 6)], 1000), "a root socket in the list");
    // A socket that is gone is simply not there: nothing foreign about it.
    assert!(!foreign(&all, &[(9, 9)], 1000));
}

#[test]
fn blocking_a_user_closes_only_that_users_connections() {
    let mut all = vec![owned(1, 5, 443, 1, None), owned(2, 5, 443, 1, None), owned(3, 5, 0, 10, None)];
    all[0].row.uid = 42;
    all[1].row.uid = 1000;
    all[2].row.uid = 42;
    let uids: BTreeSet<u32> = [42].into();
    let hit: Vec<u64> = select(&all, &Target::Uids(&uids)).iter().map(|o| o.row.cookie).collect();
    assert_eq!(hit, vec![1], "listening sockets stay");
}
