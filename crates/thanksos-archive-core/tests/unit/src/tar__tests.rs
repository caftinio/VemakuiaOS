// Tests moved from src/tar.rs (module `tests`). Compiled only in test builds.
use super::*;

fn sample() -> Vec<u8> {
    let mut w = TarWriter::new(Vec::new());
    w.append_dir("Звіт_2026", 0o755, 1_700_000_000).unwrap();
    w.append_file("Звіт_2026/їжак ґанок є.txt", 0o644, 1_700_000_001, 5, &mut &b"hello"[..]).unwrap();
    let long = format!("{}/deep.txt", "d".repeat(150));
    w.append_file(&long, 0o4755, 5, 3, &mut &b"abc"[..]).unwrap();
    w.append_symlink("link", "Звіт_2026/їжак ґанок є.txt", 7).unwrap();
    w.append_file("empty", 0o600, 0, 0, &mut &b""[..]).unwrap();
    w.finish().unwrap()
}

#[test]
fn round_trip_with_pax_names_links_and_modes() {
    let bytes = sample();
    assert_eq!(bytes.len() % 512, 0);
    let mut r = TarReader::new(&bytes[..]);
    let mut seen = Vec::new();
    while let Some(h) = r.next_entry().unwrap() {
        let mut data = Vec::new();
        r.data().read_to_end(&mut data).unwrap();
        seen.push((h, data));
    }
    assert_eq!(seen.len(), 5);
    assert_eq!(seen[0].0.kind, Kind::Dir);
    assert_eq!(seen[1].0.name, "Звіт_2026/їжак ґанок є.txt");
    assert_eq!((seen[1].0.mtime, seen[1].1.as_slice()), (1_700_000_001, &b"hello"[..]));
    assert!(seen[2].0.name.ends_with("/deep.txt") && seen[2].0.name.len() > 150);
    assert_eq!(seen[2].0.mode, 0o755, "setuid not written");
    assert_eq!(seen[3].0.kind, Kind::Symlink("Звіт_2026/їжак ґанок є.txt".into()));
    assert_eq!(seen[4].0.size, 0);
}

#[test]
fn interop_with_system_tar() {
    let dir = std::env::temp_dir().join(format!("thanksos-arc-tar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("t.tar");
    std::fs::write(&f, sample()).unwrap();
    let out = std::process::Command::new("tar").arg("-tf").arg(&f).env("LC_ALL", "C.UTF-8").output();
    if let Ok(out) = out {
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let list = String::from_utf8_lossy(&out.stdout);
        assert!(list.contains("Звіт_2026/їжак ґанок є.txt"), "{list}");
        assert!(list.contains("/deep.txt"));
        // And the other way: a GNU tar made by the system tool reads back.
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("ї")).unwrap();
        std::fs::write(src.join("ї").join("f.txt"), "data").unwrap();
        std::fs::write(src.join("x".repeat(120)), "long").unwrap();
        let g = dir.join("g.tar");
        let st = std::process::Command::new("tar").args(["--format=gnu", "-cf"]).arg(&g).arg("-C").arg(&src).arg(".").status().unwrap();
        assert!(st.success());
        let bytes = std::fs::read(&g).unwrap();
        let mut r = TarReader::new(&bytes[..]);
        let mut names = Vec::new();
        while let Some(h) = r.next_entry().unwrap() {
            names.push(h.name);
        }
        assert!(names.iter().any(|n| n.ends_with(&"x".repeat(120))), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with("ї/f.txt")), "{names:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A raw extension record (`typ` = `x`, `L`, ...) with its data and padding.
fn meta_record(w: &mut TarWriter<Vec<u8>>, typ: u8, data: &[u8]) {
    w.raw_header("ext", typ, data.len() as u64, 0o644, 0, "").unwrap();
    w.out.extend_from_slice(data);
    w.pad(data.len() as u64).unwrap();
}

fn first_entry(bytes: Vec<u8>) -> Result<Option<Header>> {
    TarReader::new(&bytes[..]).next_entry()
}

#[test]
fn extension_headers_are_bounded_per_entry() {
    // Two 40 KiB PAX records in front of one entry: over the 64 KiB budget.
    let mut w = TarWriter::new(Vec::new());
    let big = pax_record("comment", &"c".repeat(40 * 1024));
    meta_record(&mut w, b'x', &big);
    meta_record(&mut w, b'x', &big);
    w.append_file("f", 0o644, 0, 1, &mut &b"x"[..]).unwrap();
    assert!(matches!(first_entry(w.finish().unwrap()), Err(Error::Damaged(_))));
    // One record over the budget on its own.
    let mut w = TarWriter::new(Vec::new());
    meta_record(&mut w, b'g', &vec![b'g'; MAX_META as usize + 1]);
    assert!(matches!(first_entry(w.finish().unwrap()), Err(Error::Damaged(_))));
    // An endless chain of empty records.
    let mut w = TarWriter::new(Vec::new());
    for _ in 0..=MAX_META_HEADERS {
        meta_record(&mut w, b'x', b"");
    }
    assert!(matches!(first_entry(w.finish().unwrap()), Err(Error::Damaged(_))));
    // Just under the budget is fine.
    let mut w = TarWriter::new(Vec::new());
    meta_record(&mut w, b'x', &pax_record("comment", &"c".repeat(60 * 1024)));
    w.append_file("f", 0o644, 0, 1, &mut &b"x"[..]).unwrap();
    assert_eq!(first_entry(w.finish().unwrap()).unwrap().unwrap().name, "f");
}

#[test]
fn names_over_the_path_limit_are_refused_while_parsing() {
    let mut w = TarWriter::new(Vec::new());
    meta_record(&mut w, b'L', "n".repeat(MAX_PATH + 1).as_bytes());
    w.append_file("f", 0o644, 0, 1, &mut &b"x"[..]).unwrap();
    assert!(matches!(first_entry(w.finish().unwrap()), Err(Error::Damaged(_))));
    let mut w = TarWriter::new(Vec::new());
    w.append_symlink("l", &"t".repeat(MAX_PATH + 1), 0).unwrap();
    assert!(matches!(first_entry(w.finish().unwrap()), Err(Error::Damaged(_))));
    let mut w = TarWriter::new(Vec::new());
    w.append_file(&"d/".repeat(MAX_PATH / 2 - 1), 0o644, 0, 0, &mut &b""[..]).unwrap();
    assert!(first_entry(w.finish().unwrap()).is_ok(), "4094 bytes still fit");
}

#[test]
fn huge_declared_sizes_do_not_overflow() {
    let mut w = TarWriter::new(Vec::new());
    meta_record(&mut w, b'x', &pax_record("size", &u64::MAX.to_string()));
    w.raw_header("f", b'0', 0, 0o644, 0, "").unwrap();
    let bytes = w.finish().unwrap();
    let mut r = TarReader::new(&bytes[..]);
    let h = r.next_entry().unwrap().unwrap();
    assert_eq!(h.size, u64::MAX);
    assert!(matches!(r.next_entry(), Err(Error::Damaged(_))), "skipping it runs out of archive");
    assert_eq!(padding(u64::MAX), 1);
}

#[test]
fn damaged_and_hostile_input_never_panics() {
    let good = sample();
    assert!(TarReader::new(&good[..1536]).next_entry().is_ok(), "PAX record + header fit");
    let mut r = TarReader::new(&good[..1200]);
    let mut err = false;
    for _ in 0..5 {
        match r.next_entry() {
            Ok(Some(_)) => {
                let mut v = Vec::new();
                if r.data().read_to_end(&mut v).is_err() {
                    err = true;
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => {
                err = true;
                break;
            }
        }
    }
    assert!(err, "a cut archive is reported");
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    for i in 0..2000 {
        let mut b = good.clone();
        for _ in 0..4 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let at = (x as usize) % b.len();
            b[at] ^= (x >> 32) as u8 | 1;
        }
        let mut r = TarReader::new(&b[..]);
        for _ in 0..20 {
            match r.next_entry() {
                Ok(Some(_)) => {
                    let _ = r.data().read_to_end(&mut Vec::new());
                }
                _ => break,
            }
        }
        let _ = i;
    }
    // Bad checksum.
    let mut b = good.clone();
    b[0] ^= 1;
    assert!(matches!(TarReader::new(&b[..]).next_entry(), Err(Error::Damaged(_))));
    assert_eq!(parse_pax(b"30 path=a\n"), vec![]);
    assert_eq!(parse_pax(b"10 path=a\n"), vec![("path".into(), "a".into())]);
    assert_eq!(pax_record("path", "a"), b"9 path=a\n");
    assert_eq!(pax_record("path", &"x".repeat(95)).len(), 105, "3-digit length counts itself");
}
