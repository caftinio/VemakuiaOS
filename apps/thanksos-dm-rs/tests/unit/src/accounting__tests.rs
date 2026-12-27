// Tests moved from src/accounting.rs (module `tests`). Compiled only in test builds.
use super::*;

fn s(buf: &[c_char]) -> String {
    buf.iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8 as char)
        .collect()
}

#[test]
fn test_records_match_lightdm_layout() {
    let rec = LoginRecord {
        user: "alice".into(),
        display: ":0".into(),
        pid: 4242,
    };
    let up = build_record(libc::USER_PROCESS, &rec);
    assert_eq!(up.ut_type, libc::USER_PROCESS);
    assert_eq!(up.ut_pid, 4242);
    assert_eq!(s(&up.ut_line), ":0");
    assert_eq!(s(&up.ut_id), ":0");
    assert_eq!(s(&up.ut_host), ":0");
    assert_eq!(s(&up.ut_user), "alice");
    assert!(up.ut_tv.tv_sec > 0);
    // Logout record: same line/id, no user.
    let dead = build_record(libc::DEAD_PROCESS, &rec);
    assert_eq!(s(&dead.ut_id), ":0");
    assert_eq!(s(&dead.ut_user), "");
    // Over-long fields are truncated, never overflow.
    let long = LoginRecord {
        user: "u".repeat(400),
        display: ":1234567".into(),
        pid: 1,
    };
    let r = build_record(libc::USER_PROCESS, &long);
    assert_eq!(s(&r.ut_id), ":123");
    assert_eq!(r.ut_user.len(), libc::__UT_NAMESIZE);
}
