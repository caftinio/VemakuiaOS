// Tests moved from src/grubenv.rs (module `tests`). Compiled only in test builds.
use super::*;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("thanksos-grubenv-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn encode_is_exactly_1024_bytes_and_round_trips() {
    let mut e = Env::new();
    e.set("thanksos_tries", "1").unwrap();
    e.set("thanksos_next", "thanksos-snap-20261209-211400").unwrap();
    let b = e.encode().unwrap();
    assert_eq!(b.len(), SIZE);
    assert!(b.starts_with(HEADER.as_bytes()));
    let text = std::str::from_utf8(&b).unwrap();
    assert!(text.contains("thanksos_tries=1\nthanksos_next=thanksos-snap-20261209-211400\n#"));
    assert!(text.ends_with('#'));
    assert_eq!(Env::parse(&b).unwrap(), e);
    // A block that `grub-editenv create` writes parses as empty.
    let empty = Env::new().encode().unwrap();
    assert_eq!(&empty[..HEADER.len()], HEADER.as_bytes());
    assert!(empty[HEADER.len()..].iter().all(|b| *b == b'#'));
    assert!(Env::parse(&empty).unwrap().vars().is_empty());
}

#[test]
fn damage_is_rejected() {
    let good = {
        let mut e = Env::new();
        e.set("thanksos_tries", "2").unwrap();
        e.encode().unwrap()
    };
    assert_eq!(Env::parse(&good[..1023]), Err(EnvError::WrongSize(1023)));
    let mut long = good.to_vec();
    long.push(b'#');
    assert_eq!(Env::parse(&long), Err(EnvError::WrongSize(1025)));
    let mut no_header = good;
    no_header[0] = b'X';
    assert_eq!(Env::parse(&no_header), Err(EnvError::NoHeader));
    let mut bad_pad = good;
    bad_pad[1000] = b'x';
    assert_eq!(Env::parse(&bad_pad), Err(EnvError::BadPadding));
    let mut zeros = good;
    zeros[900] = 0;
    assert_eq!(Env::parse(&zeros), Err(EnvError::BadPadding));
    let mut line = Env::new().encode().unwrap();
    line[HEADER.len()..HEADER.len() + 6].copy_from_slice(b"oops\n#");
    assert!(matches!(Env::parse(&line), Err(EnvError::BadLine(_))));
    let mut dup = Env::new().encode().unwrap();
    let t = b"a=1\na=2\n";
    dup[HEADER.len()..HEADER.len() + t.len()].copy_from_slice(t);
    assert!(matches!(Env::parse(&dup), Err(EnvError::BadLine(_))));
}

#[test]
fn names_and_values_are_checked() {
    let mut e = Env::new();
    for bad in ["", "1a", "a-b", "a=b", "a b", &"a".repeat(65)] {
        assert!(e.set(bad, "x").is_err(), "{bad:?}");
    }
    for bad in ["a\nb", "a\\b", "\u{0}", "é"] {
        assert!(e.set("k", bad).is_err(), "{bad:?}");
    }
    // Too much text for one block.
    for i in 0..4 {
        e.set(&format!("k{i}"), &"v".repeat(256)).unwrap();
    }
    assert!(matches!(e.encode(), Err(EnvError::TooBig(_))));
}

/// Writers that change different variables at the same time never lose each other's change.
#[test]
fn concurrent_updates_are_serialized() {
    let d = temp("concurrent");
    let p = d.join("grubenv");
    update(&p, true, |e| e.set("thanksos_tries", "0")).unwrap();
    std::thread::scope(|s| {
        for i in 0..8 {
            let p = p.clone();
            s.spawn(move || {
                for k in 0..10 {
                    update(&p, false, |e| e.set(&format!("w{i}"), &k.to_string())).unwrap();
                }
            });
        }
    });
    let e = read(&p).unwrap();
    for i in 0..8 {
        assert_eq!(e.get(&format!("w{i}")), Some("9"), "writer {i}'s last change is there");
    }
    assert_eq!(e.get("thanksos_tries"), Some("0"));
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no temp file left");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn atomic_write_keeps_the_size_and_leaves_no_temp() {
    let d = temp("write");
    let p = d.join("grubenv");
    let e = update(&p, false, |e| e.set("thanksos_tries", "1")).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().len(), SIZE as u64);
    assert_eq!(read(&p).unwrap(), e);
    let e2 = update(&p, false, |e| {
        e.set("thanksos_tries", "0")?;
        e.set("saved_entry", "x")
    })
    .unwrap();
    assert_eq!(read(&p).unwrap(), e2);
    assert_eq!(read(&p).unwrap().get("thanksos_tries"), Some("0"));
    assert_eq!(fs::metadata(&p).unwrap().len(), SIZE as u64);
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no temp file left");
    // Damaged: refused, or replaced only when asked.
    fs::write(&p, b"garbage").unwrap();
    assert_eq!(update(&p, false, |_| Ok(())).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&p).unwrap(), b"garbage");
    let fresh = update(&p, true, |e| e.set("thanksos_tries", "0")).unwrap();
    assert_eq!(fresh.vars().len(), 1);
    // A link is never followed.
    let other = d.join("other");
    fs::write(&other, Env::new().encode().unwrap()).unwrap();
    let link = d.join("link");
    std::os::unix::fs::symlink(&other, &link).unwrap();
    assert!(read(&link).is_err());
    let _ = fs::remove_dir_all(&d);
}
