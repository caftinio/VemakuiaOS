// Tests moved from src/sevenz.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::sink::SymlinkPolicy;
use std::fs;

#[test]
fn listing_and_dates() {
    let text = "Path = a/b.txt\nSize = 5\nPacked Size = 3\nModified = 2026-12-10 01:09:01.5\nAttributes = A -rwxr-x---\nEncrypted = -\n\nPath = a\nFolder = +\nSize = \nAttributes = D drwxr-xr-x\n";
    let l = parse_listing(text).unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!((l[0].size, l[0].mode, l[0].is_dir), (5, Some(0o750), false));
    assert_eq!(l[0].mtime, 1_796_864_941, "date -u -d '2026-12-10 01:09:01' +%s");
    assert!(l[1].is_dir);
    assert_eq!(parse_datetime("1970-01-01 00:00:00"), 0);
    assert_eq!(parse_datetime("garbage"), 0);
}

#[test]
fn names_with_line_breaks_cannot_forge_members() {
    // `a` + "\nSize = 999": a repeated key.
    let forged = "Path = a\nSize = 999\nSize = 5\nAttributes = A -rw-r--r--\n";
    assert!(matches!(parse_listing(forged), Err(Error::Damaged(_))));
    // `a\n\nPath = evil`: the first block loses its Size, the second repeats one.
    let forged = "Path = a\n\nPath = evil\nSize = 9\nSize = 5\n";
    assert!(matches!(parse_listing(forged), Err(Error::Damaged(_))));
    let forged = "Path = a\n\nPath = evil\nSize = 5\n";
    assert!(matches!(parse_listing(forged), Err(Error::Damaged(_))));
    // A block not starting with Path.
    assert!(matches!(parse_listing("Size = 1\nPath = x\n"), Err(Error::Damaged(_))));
    assert!(matches!(parse_listing("Path = a\ngarbage\nSize = 1\n"), Err(Error::Damaged(_))));
    assert_eq!(parse_listing("\nEnter password (will not be echoed):\nPath = a\nSize = 1\n").unwrap().len(), 1);
    // Over-long lines are refused while streaming.
    let long = format!("Path = {}\n", "x".repeat(MAX_LINE + 1));
    let mut line = Vec::new();
    assert!(matches!(read_line_capped(&mut long.as_bytes(), &mut line), Err(Error::Damaged(_))));
    assert!(read_line_capped(&mut &b"Path = a\nSize = 1"[..], &mut line).unwrap());
    assert_eq!(line, b"Path = a");
}

#[test]
fn create_refuses_names_the_list_file_cannot_hold() {
    let ctl = JobControl::new();
    let d = std::env::temp_dir();
    let r = create(&d, &d, &["a\nb".to_string()], 5, 1, None, false, &ctl);
    assert!(matches!(r, Err(Error::Refused(_)) | Err(Error::Unsupported(_))), "{r:?}");
}

#[test]
fn round_trip_with_password_on_stdin_only() {
    if exe().is_none() {
        return;
    }
    let d = std::env::temp_dir().join(format!("thanksos-arc-7z-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("src/Звіт")).unwrap();
    fs::write(d.join("src/Звіт/їжак.txt"), "hello").unwrap();
    fs::write(d.join("src/-rf"), "not an option").unwrap();
    let ctl = JobControl::new();
    fs::create_dir(d.join("work")).unwrap();
    let names = vec!["Звіт".to_string(), "-rf".to_string()];
    let out = create(&d.join("work"), &d.join("src"), &names, 5, 2, Some(b"s3cret"), true, &ctl).unwrap();
    assert_eq!(fs::read_dir(d.join("work")).unwrap().count(), 1, "only the archive is left in the work dir");
    assert!(matches!(list(&out, None, &ctl), Err(Error::WrongPassword)), "names are encrypted");
    assert!(matches!(list(&out, Some(b"wrong"), &ctl), Err(Error::WrongPassword)));
    let junk = d.join("junk.7z");
    fs::write(&junk, b"7z\xbc\xaf\x27\x1c this is not a real archive").unwrap();
    assert!(matches!(list(&junk, None, &ctl), Err(Error::Damaged(_))), "a broken archive is not a password problem");
    let l = list(&out, Some(b"s3cret"), &ctl).unwrap();
    assert!(l.iter().any(|e| e.name == "Звіт/їжак.txt" && e.encrypted));
    test(&out, Some(b"s3cret"), &ctl).unwrap();
    assert!(test(&out, Some(b"wrong"), &ctl).is_err());
    let dest = d.join("dest");
    fs::create_dir(&dest).unwrap();
    let mut tree = SafeTree::open(&dest, SymlinkPolicy::Skip).unwrap();
    extract(&out, &l, Some(b"s3cret"), &mut tree, &ctl).unwrap();
    tree.finish(&ctl).unwrap();
    assert_eq!(fs::read_to_string(dest.join("Звіт/їжак.txt")).unwrap(), "hello");
    assert_eq!(fs::read_to_string(dest.join("-rf")).unwrap(), "not an option");
    let _ = fs::remove_dir_all(&d);
}
