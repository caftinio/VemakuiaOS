// Tests moved from src/archive_fs.rs (module `tests`). Compiled only in test builds.
use super::*;

struct Tmp(PathBuf);

extern "C" fn remove_stage() {
    let _ = fs::remove_dir_all(test_stage());
}

impl Tmp {
    fn new(tag: &str) -> Self {
        static AT_EXIT: std::sync::Once = std::sync::Once::new();
        AT_EXIT.call_once(|| {
            unsafe { libc::atexit(remove_stage) };
        });
        let p = PathBuf::from(format!("/tmp/thanksos-explorer-test-arc-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn job() -> FileJobHandle {
    FileJobHandle::new(JobKind::Extract, &[], Path::new("/"))
}

fn extract(arc: &Path, members: &[&str], dest: &Path) -> Result<Extracted, String> {
    let members: Vec<String> = members.iter().map(|m| m.to_string()).collect();
    extract_members(arc, &members, dest, false, &job())
}

fn names(items: &[DirEntryItem]) -> Vec<&str> {
    items.iter().map(|e| e.name.as_str()).collect()
}

fn list(arc: &Path, dir: &str) -> Result<Vec<DirEntryItem>, String> {
    list_for_window(arc, dir, None, SortBy::Name, false, true).expect("index in time")
}

/// Incompressible-ish text, so pipes and buffers are really used.
fn big_text() -> String {
    (0..60_000u64).map(|n| format!("{:x}\n", n.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect()
}

/// Names that break careless command lines, and a small tree.
fn sources(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(src.join("docs/Нова папка")).unwrap();
    fs::create_dir_all(src.join("empty dir")).unwrap();
    fs::write(src.join("hello world [1]*.txt"), "root hello").unwrap();
    fs::write(src.join("-rf.txt"), "dash").unwrap();
    fs::write(src.join("@list"), "").unwrap();
    fs::write(src.join("docs/guide.md"), "# guide").unwrap();
    fs::write(src.join("docs/big.txt"), big_text()).unwrap();
    fs::write(src.join("docs/Нова папка/файл ї.txt"), "глибоко").unwrap();
    fs::write(src.join("docs/run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(src.join("docs/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", src.join("docs/link")).unwrap();
    src
}

fn pack(src: &Path, out: &Path) {
    let name = out.file_name().unwrap().to_str().unwrap();
    let mut c = if name.ends_with(".zip") {
        let mut c = Command::new("zip");
        c.args(["-qry", "-X"]).arg(out).args(["--", "."]);
        c
    } else if name.ends_with(".7z") {
        let mut c = Command::new(find_7z().unwrap());
        c.args(["a", "-bd", "-snl", "--"]).arg(out).arg(".").stdout(Stdio::null());
        c
    } else {
        let mut c = Command::new("tar");
        c.arg("-caf").arg(out).arg(".");
        c
    };
    assert!(c.current_dir(src).status().expect("packer").success(), "packing {name}");
}

#[test]
fn real_archives_browse_and_extract_like_folders() {
    let t = Tmp::new("real");
    let src = sources(&t.0);
    let mut kinds = vec!["a.zip", "a.tar", "a.tar.gz", "a.tgz", "a.tar.xz", "a.txz", "a.tar.zst", "a.tzst"];
    if find_7z().is_ok() {
        kinds.push("a.7z");
    }
    for kind in kinds {
        // The archive's own name is awkward too.
        let arc = t.0.join(format!("мій: архів -{kind}"));
        pack(&src, &arc);

        let root = list(&arc, "").unwrap();
        assert_eq!(names(&root), ["docs", "empty dir", "-rf.txt", "@list", "hello world [1]*.txt"], "{kind}");
        let hello = root.iter().find(|e| e.name.starts_with("hello")).unwrap();
        assert_eq!((hello.size, hello.is_dir), (10, false), "{kind}");
        let on_disk = fs::metadata(src.join("-rf.txt")).unwrap().mtime();
        assert!((root[2].mtime - on_disk).abs() <= 2, "{kind}: time {} / {on_disk}", root[2].mtime);
        assert_eq!(list(&arc, "empty dir").unwrap().len(), 0, "{kind}");
        let docs = list(&arc, "docs").unwrap();
        assert_eq!(names(&docs), ["Нова папка", "big.txt", "guide.md", "link", "run.sh"], "{kind}");
        assert_eq!(docs[1].size, big_text().len() as u64, "{kind}");
        assert!(docs[3].is_symlink, "{kind}");
        assert_eq!(names(&list(&arc, "docs/Нова папка").unwrap()), ["файл ї.txt"], "{kind}");
        assert!(list(&arc, "nowhere").is_err() && list(&arc, "docs/guide.md").is_err(), "{kind}");

        // One file, nothing else.
        let one = t.0.join(format!("one-{kind}"));
        let got = extract(&arc, &["docs/Нова папка/файл ї.txt"], &one).unwrap();
        assert_eq!(got, Extracted { top: vec![one.join("файл ї.txt")], files: 1, skipped: 0 }, "{kind}");
        assert_eq!(fs::read_to_string(&got.top[0]).unwrap(), "глибоко", "{kind}");
        assert_eq!(fs::read_dir(&one).unwrap().count(), 1, "{kind}");

        // A whole selection: folders, odd names, an empty file. Links stay out.
        let all = t.0.join(format!("all-{kind}"));
        let got = extract(&arc, &["docs", "empty dir", "-rf.txt", "@list", "hello world [1]*.txt"], &all).unwrap();
        assert_eq!((got.top.len(), got.files, got.skipped), (5, 7, 1), "{kind}");
        for f in ["docs/big.txt", "docs/guide.md", "docs/run.sh", "docs/Нова папка/файл ї.txt", "-rf.txt", "@list"] {
            assert_eq!(fs::read(all.join(f)).unwrap(), fs::read(src.join(f)).unwrap(), "{kind}: {f}");
        }
        assert!(all.join("empty dir").is_dir());
        assert!(fs::symlink_metadata(all.join("docs/link")).is_err(), "{kind}");
        let mode = |f: &str| fs::metadata(all.join(f)).unwrap().mode() & 0o100;
        assert_eq!((mode("docs/run.sh"), mode("docs/guide.md")), (0o100, 0), "{kind}");

        // Again: nothing is overwritten.
        fs::write(all.join("-rf.txt"), "mine").unwrap();
        let got = extract(&arc, &["-rf.txt", "docs"], &all).unwrap();
        assert_eq!(got.top, [all.join("-rf (2).txt"), all.join("docs (2)")], "{kind}");
        assert_eq!(fs::read_to_string(all.join("-rf.txt")).unwrap(), "mine");
        assert!(all.join("docs (2)/Нова папка/файл ї.txt").is_file());
        assert!(extract(&arc, &["docs/link"], &all).is_err(), "{kind}: a lone link");
    }
}

/// A ZIP with stored members under any names: (name, unix mode, content).
fn raw_zip(members: &[(&[u8], u32, &[u8])]) -> Vec<u8> {
    let (mut out, mut cd) = (Vec::new(), Vec::new());
    for (name, mode, data) in members {
        let at = out.len() as u32;
        let mut common = vec![0u8; 10];
        common.extend(crc32_update(0, data).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(*name);
        out.extend(*data);
        cd.extend(b"PK\x01\x02\x14\x03");
        cd.extend(&common);
        cd.extend([0; 6]);
        cd.extend((mode << 16).to_le_bytes());
        cd.extend(at.to_le_bytes());
        cd.extend(*name);
    }
    let at = out.len() as u32;
    out.extend(&cd);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([members.len() as u8, 0, members.len() as u8, 0]);
    out.extend((cd.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// A plain old tar: (name, type, link target, content).
fn raw_tar(members: &[(&str, u8, &str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, kind, link, data) in members {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000644");
        h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        h[136..147].copy_from_slice(b"00000000001");
        h[148..156].fill(b' ');
        h[156] = *kind;
        h[157..157 + link.len()].copy_from_slice(link.as_bytes());
        let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend(h);
        out.extend(data.as_bytes());
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.extend([0; 1024]);
    out
}

#[test]
fn zip_slip_members_are_never_listed_or_written() {
    let t = Tmp::new("slip");
    let zip = t.0.join("evil.zip");
    fs::write(
        &zip,
        raw_zip(&[
            (b"../../evil", 0o100644, b"x"),
            (b"/abs", 0o100644, b"x"),
            (b"C:\\evil.txt", 0o100644, b"x"),
            (b"a/../../evil", 0o100644, b"x"),
            (b"..\\evil", 0o100644, b"x"),
            (b"out", 0o120777, b"/tmp"),
            (b"out/evil", 0o100644, b"x"),
            (b"good/file.txt", 0o100644, b"fine"),
        ]),
    )
    .unwrap();
    let tar = t.0.join("evil.tar");
    fs::write(
        &tar,
        raw_tar(&[
            ("../../evil", b'0', "", "x"),
            ("/abs", b'0', "", "x"),
            ("C:\\evil.txt", b'0', "", "x"),
            ("a/../../evil", b'0', "", "x"),
            ("../hard", b'1', "/etc/passwd", ""),
            ("stolen", b'1', "../../etc/passwd", ""),
            ("out", b'2', "/tmp", ""),
            ("out/evil", b'0', "", "x"),
            ("good/file.txt", b'0', "", "fine"),
        ]),
    )
    .unwrap();
    for arc in [&zip, &tar] {
        assert_eq!(open_index(arc).unwrap().rejected, if arc == &zip { 5 } else { 4 }, "{arc:?}");
        let root = list(arc, "").unwrap();
        assert_eq!(names(&root), ["good", "out"], "{arc:?}");
        let box_dir = t.0.join(format!("box-{}/in/ner", arc.extension().unwrap().to_str().unwrap()));
        let got = extract(arc, &["good", "out"], &box_dir).unwrap();
        assert_eq!(got.files, 2);
        // The link became a real folder of our own.
        assert!(fs::symlink_metadata(box_dir.join("out")).unwrap().is_dir());
        assert_eq!(fs::read_to_string(box_dir.join("good/file.txt")).unwrap(), "fine");
        for bad in ["../../evil", "../evil.txt", "good/../../evil", "/etc/passwd", "C:\\evil.txt", "bad\0name", "", "."] {
            assert!(extract(arc, &[bad], &box_dir).is_err(), "{bad:?}");
            assert!(extract_for_preview(arc, bad, &job()).is_err(), "{bad:?}");
        }
        assert_eq!(fs::read_dir(box_dir.parent().unwrap()).unwrap().count(), 1, "nothing beside the target");
    }
    assert!(!t.0.join("evil").exists() && !Path::new("/tmp/evil").exists());
}

#[test]
fn links_waiting_in_the_destination_are_not_followed() {
    let t = Tmp::new("dest");
    let arc = t.0.join("a.zip");
    fs::write(&arc, raw_zip(&[(b"d/f.txt", 0o100644, b"new")])).unwrap();
    let (victim, dest) = (t.0.join("victim"), t.0.join("dest"));
    fs::create_dir_all(&victim).unwrap();
    fs::create_dir_all(&dest).unwrap();
    std::os::unix::fs::symlink(&victim, dest.join("d")).unwrap();
    let all = ["d".to_string()];
    assert!(extract_members(&arc, &all, &dest, true, &job()).is_err());
    assert_eq!(extract(&arc, &["d"], &dest).unwrap().top, [dest.join("d (2)")]);
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
}

#[test]
fn damaged_archives_say_so_and_leave_nothing_behind() {
    let t = Tmp::new("damage");
    let src = sources(&t.0);
    for kind in ["a.zip", "a.tar.gz", "a.tar.xz", "a.tar.zst"] {
        let arc = t.0.join(kind);
        pack(&src, &arc);
        let whole = fs::read(&arc).unwrap();
        let cut = t.0.join(format!("cut-{kind}"));
        fs::write(&cut, &whole[..whole.len() / 2]).unwrap();
        assert!(list(&cut, "").is_err(), "{kind}");
        // Flip bytes inside the compressed data of the big file.
        let mut bad = whole.clone();
        let mid = bad.len() / 2;
        bad[mid..mid + 64].iter_mut().for_each(|b| *b ^= 0x5a);
        let broken = t.0.join(format!("bad-{kind}"));
        fs::write(&broken, bad).unwrap();
        let dest = t.0.join(format!("out-{kind}"));
        assert!(extract(&broken, &["docs"], &dest).is_err(), "{kind}");
        assert_eq!(fs::read_dir(&dest).into_iter().flatten().count(), 0, "{kind}: leftovers");
    }
    let stored = t.0.join("crc.zip");
    let mut z = raw_zip(&[(b"f.txt", 0o100644, b"payload")]);
    let at = z.windows(7).position(|w| w == b"payload").unwrap();
    z[at] = b'P';
    fs::write(&stored, z).unwrap();
    assert!(extract(&stored, &["f.txt"], &t.0.join("crc")).is_err());
    for junk in ["empty.zip", "empty.7z", "text.tar"] {
        let p = t.0.join(junk);
        fs::write(&p, if junk == "text.tar" { "just text ".repeat(200) } else { String::new() }).unwrap();
        assert!(list(&p, "").is_err(), "{junk}");
    }
    assert!(list(&t.0.join("gone.zip"), "").unwrap_err().contains("does not exist"));
}

#[test]
fn passwords_are_refused_without_asking_a_terminal() {
    let Ok(bin) = find_7z() else { return };
    let t = Tmp::new("pass");
    fs::write(t.0.join("s.txt"), "secret").unwrap();
    for (name, extra) in [("open.7z", "-mhe=off"), ("names.7z", "-mhe=on"), ("p.zip", "-tzip")] {
        let st = Command::new(&bin).args(["a", "-psecret", extra, "--", name, "s.txt"]).current_dir(&t.0).stdout(Stdio::null()).status();
        assert!(st.unwrap().success());
        let arc = t.0.join(name);
        if name == "names.7z" {
            assert!(list(&arc, "").unwrap_err().contains("password"));
            continue;
        }
        assert_eq!(names(&list(&arc, "").unwrap()), ["s.txt"]);
        assert!(extract(&arc, &["s.txt"], &t.0.join("o")).unwrap_err().contains("password"), "{name}");
    }
}

#[test]
fn index_is_cached_until_the_file_changes() {
    let t = Tmp::new("cache");
    let arc = t.0.join("a.zip");
    fs::write(&arc, raw_zip(&[(b"one", 0o100644, b"1")])).unwrap();
    let first = open_index(&arc).unwrap();
    assert!(Arc::ptr_eq(&first, &open_index(&arc).unwrap()), "read twice");
    fs::write(&arc, raw_zip(&[(b"one", 0o100644, b"1"), (b"two", 0o100644, b"2")])).unwrap();
    let second = open_index(&arc).unwrap();
    assert_eq!((first.members.len(), second.members.len()), (1, 2));
    forget_index(&arc);
    assert!(!Arc::ptr_eq(&second, &open_index(&arc).unwrap()));
    fs::remove_file(&arc).unwrap();
    assert!(open_index(&arc).is_err());
}

/// A slow archive must not hold the window: the first answer is "not yet".
#[test]
fn large_archives_open_in_the_background() {
    let t = Tmp::new("large");
    let arc = t.0.join("big.tar");
    let mut tar = Vec::new();
    for d in 0..200 {
        for f in 0..200 {
            let name = format!("dir{d}/sub/file{f}.txt");
            let one = raw_tar(&[(&name, b'0', "", "data")]);
            tar.extend(&one[..1024]);
        }
    }
    tar.extend([0; 1024]);
    fs::write(&arc, tar).unwrap();
    let t0 = Instant::now();
    while index_within(&arc, Duration::ZERO).is_none() {
        assert!(t0.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(is_index_ready(&arc));
    assert_eq!(list(&arc, "").unwrap().len(), 200);
    let t0 = Instant::now();
    for d in 0..200 {
        assert_eq!(list(&arc, &format!("dir{d}/sub")).unwrap().len(), 200);
    }
    assert!(t0.elapsed() < Duration::from_secs(5), "moving around took {:?}", t0.elapsed());
    let found = list_for_window(&arc, "dir7", Some("FILE19"), SortBy::Name, false, true).unwrap().unwrap();
    assert_eq!(found.len(), 11);
    assert!(found.iter().all(|e| e.archive_member.as_deref().unwrap().starts_with("dir7/sub/file19")));
}

#[test]
fn tar_extras_long_names_hard_links_and_repeated_members() {
    let t = Tmp::new("tarx");
    let src = t.0.join("src");
    let long = format!("{}/{}", "d".repeat(120), "ж".repeat(110));
    fs::create_dir_all(src.join("d".repeat(120))).unwrap();
    fs::write(src.join(&long), "long").unwrap();
    fs::write(src.join("a.txt"), "shared").unwrap();
    fs::hard_link(src.join("a.txt"), src.join("b.txt")).unwrap();
    for format in ["gnu", "pax"] {
        let arc = t.0.join(format!("{format}.tar"));
        let st = Command::new("tar")
            .arg(format!("--format={format}"))
            .arg("-cf")
            .arg(&arc)
            .args(["a.txt", "b.txt", &long])
            .current_dir(&src)
            .status();
        assert!(st.unwrap().success());
        let root = list(&arc, "").unwrap();
        assert_eq!(root[2].size, 6, "a hard link has the size of its file");
        let dest = t.0.join(format!("out-{format}"));
        assert_eq!(extract(&arc, &["a.txt", "b.txt", &long], &dest).unwrap().files, 3);
        assert_eq!(fs::read_to_string(dest.join("b.txt")).unwrap(), "shared");
        assert_eq!(fs::read_to_string(dest.join("ж".repeat(110))).unwrap(), "long");
    }
    // `tar -r` adds a newer version at the end: that one counts.
    let arc = t.0.join("twice.tar");
    fs::write(&arc, raw_tar(&[("f", b'0', "", "old"), ("g", b'0', "", "g"), ("f", b'0', "", "newer")])).unwrap();
    assert_eq!(list(&arc, "").unwrap()[0].size, 5);
    extract(&arc, &["f", "g"], &t.0.join("twice")).unwrap();
    assert_eq!(fs::read_to_string(t.0.join("twice/f")).unwrap(), "newer");
}

#[test]
fn tar_extension_headers_share_one_small_budget() {
    let t = Tmp::new("paxchain");
    let rec = |n: usize| {
        let body = format!(" comment={}\n", "c".repeat(n));
        let mut len = body.len() + 5;
        while len != body.len() + len.to_string().len() {
            len = body.len() + len.to_string().len();
        }
        format!("{len}{body}")
    };
    let big = rec(40 * 1024);
    let arc = t.0.join("chain.tar");
    fs::write(&arc, raw_tar(&[("p", b'x', "", big.as_str()), ("p", b'x', "", big.as_str()), ("f", b'0', "", "x")])).unwrap();
    assert!(list(&arc, "").is_err(), "two 40 KiB records for one member");
    let empty: Vec<(&str, u8, &str, &str)> = (0..=MAX_TAR_META_HEADERS).map(|_| ("p", b'x', "", "")).chain([("f", b'0', "", "x")]).collect();
    fs::write(&arc, raw_tar(&empty)).unwrap();
    assert!(list(&arc, "").is_err(), "an endless chain of empty records");
    let ok = rec(30 * 1024);
    fs::write(&arc, raw_tar(&[("p", b'x', "", ok.as_str()), ("f", b'0', "", "x")])).unwrap();
    assert_eq!(list(&arc, "").unwrap().len(), 1);
}

#[test]
fn old_dos_names_and_prefixed_zip() {
    assert_eq!(decode_dos_name(b"caf\x82.txt"), "café.txt");
    assert_eq!(decode_dos_name(b"\x8f\xe0\xa8\xa2\xf5\xe2.txt"), "Привїт.txt");
    assert_eq!(decode_dos_name(&[0xff, 0x80]).chars().count(), 2);
    assert_eq!(crc32_update(0, b"123456789"), 0xcbf4_3926);
    let t = Tmp::new("dos");
    let arc = t.0.join("sfx.zip");
    let mut z = b"#!/bin/sh\nself extractor\n".to_vec();
    z.extend(raw_zip(&[(b"\x8f\xe0\xa8/\x82.txt", 0o100644, b"ok")]));
    fs::write(&arc, z).unwrap();
    let idx = open_index(&arc).unwrap();
    let file = idx.members.iter().find(|m| !m.is_dir).unwrap().rel_path.clone();
    let got = extract(&arc, &[&file], &t.0.join("o")).unwrap();
    assert_eq!(fs::read_to_string(&got.top[0]).unwrap(), "ok");
}

#[test]
fn previews_are_private_read_only_and_reused() {
    let t = Tmp::new("preview");
    let arc = t.0.join("a.zip");
    fs::write(&arc, raw_zip(&[(b"d/run.sh", 0o100755, b"echo"), (b"run.sh", 0o100755, b"other")])).unwrap();
    let p = extract_for_preview(&arc, "d/run.sh", &job()).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "echo");
    assert_eq!(p.file_name().unwrap(), "run.sh");
    assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o400);
    assert_eq!(fs::metadata(p.parent().unwrap()).unwrap().mode() & 0o777, 0o700);
    let ino = fs::metadata(&p).unwrap().ino();
    assert_eq!(fs::metadata(extract_for_preview(&arc, "d/run.sh", &job()).unwrap()).unwrap().ino(), ino);
    assert_ne!(extract_for_preview(&arc, "run.sh", &job()).unwrap(), p);

    let copy = extract_for_clipboard(&arc, &["d".into(), "run.sh".into()], &job()).unwrap();
    assert!(copy.top[0].is_dir() && copy.top[0].join("run.sh").is_file() && copy.top[1].is_file());
    discard_clipboard_stage(&arc);
    assert!(arc.exists(), "only our own staging folders");
    discard_clipboard_stage(&copy.top[0]);
    assert!(!copy.top[1].exists() && p.exists());
}

#[test]
fn old_staging_is_pruned() {
    let t = Tmp::new("prune");
    fs::create_dir_all(t.0.join("s/old/deep")).unwrap();
    prune_stage(&t.0.join("s"), Duration::from_secs(3600));
    assert!(t.0.join("s/old").exists());
    prune_stage(&t.0.join("s"), Duration::ZERO);
    assert!(t.0.join("s").exists() && !t.0.join("s/old").exists());
}

#[test]
fn jobs_report_and_cancel() {
    let t = Tmp::new("job");
    let arc = t.0.join("a.zip");
    fs::write(&arc, raw_zip(&[(b"f.txt", 0o100644, b"data")])).unwrap();
    let dest = t.0.join("o");
    let j = ArchiveJob::start(ArchiveTask::ExtractTo(dest.clone()), arc.clone(), vec!["f.txt".into()]);
    assert!(j.wait_briefly(Duration::from_secs(20)));
    assert_eq!(j.take_result().unwrap().unwrap().unwrap().top, [dest.join("f.txt")]);
    assert_eq!(j.handle.done_bytes.load(Ordering::SeqCst), 4);
    let stop = job();
    stop.cancelled.store(true, Ordering::SeqCst);
    assert!(extract_members(&arc, &["f.txt".into()], &t.0.join("c"), false, &stop).is_err());
    assert_eq!(fs::read_dir(t.0.join("c")).unwrap().count(), 0);
}

#[test]
fn addresses_and_nested_archives() {
    let t = Tmp::new("nest");
    let arc = t.0.join("outer.zip");
    let inner = raw_zip(&[(b"sub/deep.txt", 0o100644, b"deep")]);
    fs::write(&arc, raw_zip(&[(b"box/inner.zip", 0o100644, &inner)])).unwrap();
    assert_eq!(resolve_address(&arc), Some((arc.clone(), String::new())));
    assert_eq!(resolve_address(&arc.join("box")), Some((arc.clone(), "box".into())));
    assert_eq!(resolve_address(&t.0), None);
    assert_eq!(resolve_address(&t.0.join("missing.zip")), None);
    let file = extract_for_preview(&arc, "box/inner.zip", &job()).unwrap();
    register_nested(&file, &arc, "box/inner.zip");
    assert_eq!(outermost(&file), arc);
    let shown = display_address(&file, "sub");
    assert_eq!(shown, arc.join("box/inner.zip/sub"));
    assert_eq!(resolve_address(&shown), Some((file.clone(), "sub".into())));
    assert_eq!(names(&list(&file, "sub").unwrap()), ["deep.txt"]);
}

#[test]
fn zip64_archives_are_read() {
    let t = Tmp::new("zip64");
    fs::write(t.0.join("f.txt"), big_text()).unwrap();
    let st = Command::new("zip").args(["-q", "-fz", "big.zip", "f.txt"]).current_dir(&t.0).status();
    assert!(st.unwrap().success());
    let arc = t.0.join("big.zip");
    let idx = read_zip(&arc).unwrap();
    assert_eq!(idx.find("f.txt").unwrap().size, big_text().len() as u64);
    let got = extract(&arc, &["f.txt"], &t.0.join("o")).unwrap();
    assert_eq!(fs::read_to_string(&got.top[0]).unwrap(), big_text());
}

/// "Extract all" uses the plain tools on the whole archive.
#[test]
fn extract_all_takes_every_kind_and_odd_archive_names() {
    let t = Tmp::new("all");
    let src = sources(&t.0);
    for kind in ["-x: y.zip", "-x: y.tar.gz", "-x: y.tzst", "-x: y.7z"] {
        if kind.ends_with("7z") && find_7z().is_err() {
            continue;
        }
        let arc = t.0.join(kind);
        pack(&src, &arc);
        let dest = t.0.join(format!("out{kind}"));
        fs_ops::run_extract_sync(&arc, &dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("docs/Нова папка/файл ї.txt")).unwrap(), "глибоко", "{kind}");
    }
}

#[test]
fn tar_stream_enforces_decompressed_byte_cap_and_zip_cd_cap_is_64mib() {
    assert_eq!(MAX_ZIP_DIRECTORY, 64 * 1024 * 1024);
    assert_eq!(MAX_TAR_DECOMPRESSED, 2 * 1024 * 1024 * 1024);

    let t = Tmp::new("tarcap");
    let payload = t.0.join("payload.bin");
    fs::write(&payload, vec![b'A'; 64 * 1024]).unwrap();
    let tgz = t.0.join("big.tar.gz");
    let st = Command::new("tar")
        .args(["--force-local", "-czf"])
        .arg(&tgz)
        .arg("-C")
        .arg(&t.0)
        .arg("--")
        .arg("payload.bin")
        .status()
        .unwrap();
    assert!(st.success());

    // Reading a 64 KiB compressed tar with a 4 KiB decompressed cap must fail closed!
    let mut stream = TarStream::open_with_limit(&tgz, 4096).unwrap();
    let mut sink = Vec::new();
    let res = stream.read_to_end(&mut sink);
    assert!(res.is_err(), "TarStream must abort when decompressed bytes exceed cap");
}
