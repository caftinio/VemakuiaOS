// Tests moved from src/embed.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_embed_args() {
    let args: Vec<String> = vec![
        "--embed-into".into(),
        "0x1234".into(),
        "--embed-top=5678".into(),
        "--select".into(),
        "cups".into(),
    ];
    let (spec, rest) = parse_embed_args(&args).unwrap();
    assert_eq!(
        spec,
        Some(EmbedSpec {
            slot: 0x1234,
            top: 5678
        })
    );
    assert_eq!(rest, vec!["--select", "cups"]);
}

#[test]
fn test_parse_embed_bad_xid() {
    let args = vec!["--embed-into".into(), "0".into()];
    assert!(parse_embed_args(&args).is_err());
}

#[test]
fn wire_reader_survives_bad_utf8_crlf_and_oversized_lines() {
    let mut input: Vec<u8> = Vec::new();
    input.extend_from_slice(b"@PANE 1\r\n\n");
    input.extend_from_slice(b"bad \xff\xfe utf8\n");
    input.extend(std::iter::repeat_n(b'x', MAX_WIRE_LINE + 10));
    input.extend_from_slice(b"\nSTATUS\nlast-no-newline");
    let mut got = Vec::new();
    read_wire_lines(std::io::BufReader::with_capacity(17, &input[..]), |l| {
        got.push(l);
        true
    });
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!(got[0], "@PANE 1");
    assert!(got[1].starts_with("bad ") && got[1].ends_with(" utf8"));
    assert_eq!(got[2], "STATUS");
    assert_eq!(got[3], "last-no-newline");
    // emit returning false stops reading.
    let mut n = 0;
    read_wire_lines(&b"a\nb\nc\n"[..], |_| {
        n += 1;
        false
    });
    assert_eq!(n, 1);
}
