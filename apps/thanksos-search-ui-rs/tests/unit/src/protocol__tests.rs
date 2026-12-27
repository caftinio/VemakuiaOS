// Tests moved from src/protocol.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_take_complete_lines_keeps_partial_tail_and_handles_garbage() {
    let mut buf = b"{\"a\":1}\n\n{\"b\":2}\n{\"c\"".to_vec();
    let mut out = Vec::new();
    take_complete_lines(&mut buf, &mut out);
    assert_eq!(out, vec![b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()]);
    assert_eq!(buf, b"{\"c\"".to_vec(), "partial line stays buffered");
    // No newline: nothing taken
    take_complete_lines(&mut buf, &mut out);
    assert_eq!(out.len(), 2);
    // Invalid UTF-8 / truncated JSON lines are passed through and later skipped by serde
    let mut buf = vec![0xff, 0xfe, b'\n', b'{', b'\n'];
    let mut out = Vec::new();
    take_complete_lines(&mut buf, &mut out);
    assert_eq!(out.len(), 2);
    assert!(buf.is_empty());
    assert!(out.iter().all(|l| serde_json::from_slice::<Value>(l).is_err()));
    // Many complete lines larger in total than the cap leave nothing behind
    let line = format!("{{\"pad\":\"{}\"}}\n", "x".repeat(1024));
    let mut buf = line.repeat(MAX_PARTIAL_LINE / 1024 + 8).into_bytes();
    let mut out = Vec::new();
    take_complete_lines(&mut buf, &mut out);
    assert!(buf.is_empty() && out.len() > MAX_PARTIAL_LINE / 1100);
}

#[test]
fn test_eval_math_expr_comprehensive() {
    assert_eq!(eval_math_expr("160 * 24"), Some("3840".into()));
    assert_eq!(eval_math_expr("(1920 + 1920) / 2"), Some("1920".into()));
    assert_eq!(eval_math_expr("2^10"), Some("1024".into()));
    assert_eq!(eval_math_expr("sqrt(144)"), Some("12".into()));
    assert_eq!(eval_math_expr("10 % 3"), Some("1".into()));
    assert_eq!(eval_math_expr("not math"), None);
    assert_eq!(eval_math_expr("1 / 0"), None);
}

#[test]
fn test_parse_wire_reply_search_and_home() {
    let v = json!({
        "id": 7, "ok": true, "q": "plan", "cat": "all",
        "best": {"type": "file", "key": "file:/tmp/a.txt", "name": "a.txt", "path": "/tmp/a.txt", "dir": "/tmp", "size": 12},
        "groups": [{"cat": "apps", "title": "Apps", "items": [{"type": "app", "key": "app:x", "name": "X"}], "more": 2}],
        "items": [], "state": "idle", "took_ms": 0.42
    });
    let Some(SearchReply::Search { id, resp }) = parse_wire_reply(&v) else {
        panic!("expected Search reply");
    };
    assert_eq!(id, 7);
    assert_eq!(resp.best.as_ref().unwrap().name, "a.txt");
    assert_eq!(resp.groups.len(), 1);
    assert_eq!(resp.groups[0].more, 2);
}
