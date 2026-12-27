// Tests moved from src/clipboard.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_payload_empty_and_clear() {
    let mut p = SelectionPayload::default();
    assert!(p.is_empty());
    p.owned = true;
    p.cut = true;
    p.text = Some("hello".into());
    assert!(!p.is_empty());
    p.clear();
    assert!(!p.owned);
    assert!(!p.cut);
    assert!(p.is_empty());
}

#[test]
fn test_gnome_copied_files_cut_and_copy_roundtrip() {
    let uris = "file:///tmp/my%20file.txt\r\nfile:///tmp/dir/sub.png\r\n";

    let cut_payload = format_gnome_copied_files(uris, true);
    assert!(cut_payload.starts_with("cut\n"));
    assert!(!cut_payload.contains('\r'));
    let (cut_paths, is_cut) = parse_gnome_copied_files(&cut_payload).expect("parse cut");
    assert!(is_cut);
    assert_eq!(
        cut_paths,
        vec![
            PathBuf::from("/tmp/my file.txt"),
            PathBuf::from("/tmp/dir/sub.png")
        ]
    );

    let copy_payload = format_gnome_copied_files(uris, false);
    assert!(copy_payload.starts_with("copy\n"));
    let (copy_paths, is_cut2) = parse_gnome_copied_files(&copy_payload).expect("parse copy");
    assert!(!is_cut2);
    assert_eq!(copy_paths, cut_paths);

    assert!(parse_gnome_copied_files("invalid\nfile:///tmp/a").is_none());
    assert!(parse_gnome_copied_files("cut\n").is_none());
}

#[test]
fn test_selection_payload_secret_flag_and_targets_clear() {
    let mut p = SelectionPayload {
        owned: true,
        text: Some("s3cr3t".into()),
        secret: true,
        ..SelectionPayload::default()
    };
    assert!(!p.is_empty());
    p.clear();
    assert!(!p.secret);
    assert!(!p.owned);
}
