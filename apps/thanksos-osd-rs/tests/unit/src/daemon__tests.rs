// Tests moved from src/daemon.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_show_and_text() {
    assert_eq!(parse_show("volume 40 1"), Some(("volume", 40, true)));
    assert_eq!(parse_show("media 72 0"), Some(("media", 72, false)));
    assert_eq!(parse_show("brightness 60"), Some(("brightness", 60, false)));
    assert_eq!(parse_show("brightness 999"), Some(("brightness", 100, false)));
    assert_eq!(parse_show("bogus"), None);

    let t = parse_text(
        r#"{"title":"Airplane mode on","sub":"","icon":"slot:osd.airplane-on","ms":1500}"#,
    )
    .unwrap();
    assert_eq!(t.title, "Airplane mode on");
    assert_eq!(t.slot.as_deref(), Some("osd.airplane-on"));
    assert_eq!(t.ms, Some(1500));

    assert!(parse_text(r#"{"title":"","ms":500}"#).is_none());
    assert!(parse_text(r#"{"title":"Hi","ms":50}"#).is_none());
}

#[test]
fn test_parse_show_rejects_malformed_lines() {
    assert_eq!(parse_show(""), None);
    assert_eq!(parse_show("volume"), None);
    assert_eq!(parse_show("volume abc 0"), None);
    assert_eq!(parse_show("volume 40"), None);
    assert_eq!(parse_show("volume 40 1 extra"), None);
    assert_eq!(parse_show("brightness -5"), Some(("brightness", 0, false)));
    assert_eq!(parse_show("volume 99999999999 0"), None); // i32 overflow
    assert_eq!(parse_show("volume 5000 0"), Some(("volume", 999, false)));
    assert_eq!(parse_show("media -3 yes"), Some(("media", 0, false)));
}

#[test]
fn test_parse_text_rejects_malformed_and_normalises() {
    for bad in [
        "",
        "{",
        "null",
        "[]",
        "\"title\"",
        r#"{"sub":"x"}"#,
        r#"{"title":42}"#,
        r#"{"title":"   \n\t "}"#,
        r#"{"title":"Hi","ms":-1}"#,
        r#"{"title":"Hi","ms":1.5}"#,
        r#"{"title":"Hi","ms":"500"}"#,
        r#"{"title":"Hi","ms":60001}"#,
    ] {
        assert!(parse_text(bad).is_none(), "accepted {bad:?}");
    }
    let t = parse_text(r#"{"title":"A\nB\tC\u0007D","sub":" x \r\n y ","icon":" vol ","ms":null}"#)
        .unwrap();
    assert_eq!(t.title, "A B C D");
    assert_eq!(t.sub, "x y");
    assert_eq!(t.icon, "vol");
    assert_eq!(t.ms, None);
    assert_eq!(t.slot, None);

    // Oversized titles are capped, multi-byte text is cut on a char boundary.
    let long = "Ї".repeat(100_000);
    let t = parse_text(&serde_json::json!({ "title": long }).to_string()).unwrap();
    assert_eq!(t.title.chars().count(), TEXT_MAX_CHARS);

    // Non-string sub / icon fall back to empty instead of failing the request.
    let t = parse_text(r#"{"title":"Hi","sub":7,"icon":false}"#).unwrap();
    assert_eq!((t.sub.as_str(), t.icon.as_str()), ("", ""));
}
