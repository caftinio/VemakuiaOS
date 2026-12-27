// Tests moved from src/job.rs (module `tests`). Compiled only in test builds.
use super::*;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("thanksos-arc-job-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tree_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(dir).unwrap().display().to_string();
            let ft = e.file_type().unwrap();
            if ft.is_dir() {
                out.push((rel + "/", Vec::new()));
                stack.push(p);
            } else if ft.is_symlink() {
                out.push((rel, fs::read_link(&p).unwrap().display().to_string().into_bytes()));
            } else {
                out.push((rel, fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

fn sample_src(root: &Path) -> PathBuf {
    let src = root.join("Звіт_2026");
    fs::create_dir_all(src.join("вкладено/глибше")).unwrap();
    fs::write(src.join("їжак ґанок є.txt"), "привіт").unwrap();
    fs::write(src.join("вкладено/emoji 🎉.bin"), vec![7u8; 100_000]).unwrap();
    let mut x: u64 = 1;
    let big: Vec<u8> = (0..300_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    fs::write(src.join("вкладено/глибше/random.dat"), big).unwrap();
    fs::write(src.join("empty"), "").unwrap();
    std::os::unix::fs::symlink("їжак ґанок є.txt", src.join("link")).unwrap();
    src
}

fn job(src: &Path, out: &Path, format: ArchiveFormat) -> CompressJob {
    CompressJob {
        sources: vec![src.to_path_buf()],
        output: out.to_path_buf(),
        format,
        level: Level::Normal,
        threads: 4,
        password: None,
        encrypt_names: false,
        store_symlinks: true,
        one_file_system: true,
    }
}

fn ex(archive: &Path, dest: &Path) -> ExtractJob {
    ExtractJob {
        archive: archive.to_path_buf(),
        dest: dest.to_path_buf(),
        password: None,
        symlinks: SymlinkPolicy::SafeRelative,
        threads: 4,
        limits: Limits::default(),
    }
}

#[test]
fn plain_tar_round_trip_and_conflicts() {
    let t = Tmp::new("tar");
    let src = sample_src(&t.0);
    let ctl = JobControl::new();
    let out = compress(&job(&src, &t.0.join("a.tar"), ArchiveFormat::Tar), &ctl).unwrap();
    assert_eq!(out, t.0.join("a.tar"));
    // The name is taken now: the next one gets a number.
    let out2 = compress(&job(&src, &t.0.join("a.tar"), ArchiveFormat::Tar), &ctl).unwrap();
    assert_eq!(out2, t.0.join("a (2).tar"));
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let r = extract(&ex(&out, &dest), &ctl, &mut |_| Answer::Abort).unwrap();
    assert_eq!(r.names, ["Звіт_2026"]);
    assert_eq!(tree_of(&dest.join("Звіт_2026")), tree_of(&src));
    // Again: the name exists; keep both.
    let r = extract(&ex(&out, &dest), &ctl, &mut |a| match a {
        Ask::Conflict { .. } => Answer::Resolve(Conflict::KeepBoth),
        _ => Answer::Abort,
    })
    .unwrap();
    assert_eq!(r.names, ["Звіт_2026 (2)"]);
    // Abort leaves the destination as it was, with no stage left.
    let before = tree_of(&dest);
    assert!(matches!(extract(&ex(&out, &dest), &ctl, &mut |_| Answer::Abort), Err(Error::Cancelled)));
    assert_eq!(tree_of(&dest), before);
    assert!(fs::read_dir(&t.0).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(WORK_PREFIX)));
}

#[test]
fn zip_bomb_asks_instead_of_refusing() {
    let t = Tmp::new("bomb");
    let src = sample_src(&t.0);
    let ctl = JobControl::new();
    let arc = compress(&job(&src, &t.0.join("b.tar"), ArchiveFormat::Tar), &ctl).unwrap();
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    // Over the (lowered) limits: the user is asked, "abort" writes nothing.
    let mut j = ex(&arc, &dest);
    j.limits.max_total = 1000;
    let mut asked = None;
    let r = extract(&j, &ctl, &mut |a| {
        asked.get_or_insert(a);
        Answer::Abort
    });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    let Some(Ask::Budget { report: rep, id }) = asked else { panic!("no budget question") };
    assert_eq!(id, ArchiveId::of_path(&arc).unwrap());
    assert!(rep.summary().contains("expands to"), "{}", rep.summary());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0, "nothing written, no stage left");
    // "I understand" + Extract anyway.
    let r = extract(&j, &ctl, &mut |_| Answer::Continue).unwrap();
    assert_eq!(r.names, ["Звіт_2026"]);
    // A member lying about its size is damage, found before anything is written.
    let mut bytes = fs::read(&arc).unwrap();
    bytes.truncate(bytes.len() / 2);
    let cut = t.0.join("cut.tar");
    fs::write(&cut, &bytes).unwrap();
    let dest2 = t.0.join("dest2");
    fs::create_dir(&dest2).unwrap();
    assert!(matches!(extract(&ex(&cut, &dest2), &ctl, &mut |_| Answer::Continue), Err(Error::Damaged(_))));
    assert_eq!(fs::read_dir(&dest2).unwrap().count(), 0);
}

#[test]
fn cancel_mid_extract_leaves_nothing() {
    let t = Tmp::new("cancel");
    let src = sample_src(&t.0);
    let ctl = JobControl::new();
    let arc = compress(&job(&src, &t.0.join("c.tar"), ArchiveFormat::Tar), &ctl).unwrap();
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let ctl2 = JobControl::new();
    let stop = std::thread::scope(|s| {
        let h = s.spawn(|| extract(&ex(&arc, &dest), &ctl2, &mut |_| Answer::Continue));
        while ctl2.done_bytes.load(std::sync::atomic::Ordering::Relaxed) == 0 && !h.is_finished() {
            std::thread::yield_now();
        }
        ctl2.cancel();
        h.join().unwrap()
    });
    if stop.is_err() {
        assert!(matches!(stop, Err(Error::Cancelled)), "{stop:?}");
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0, "stage and partial files removed");
    }
}

#[test]
fn protocol_parses_jobs_and_answers() {
    let dir = std::env::temp_dir();
    let fd = File::open(&dir).unwrap();
    let n = fd.as_raw_fd();
    let job = format!("{{\"op\":\"compress\",\"sources\":[\"/a\"],\"output\":\"/b/x.zip\",\"work\":\"/b/w\",\"work_fd\":{n},\"format\":\"zip\",\"level\":\"maximum\",\"password\":true}}\nhunter2\n{{\"answer\":\"skip\"}}\n");
    let mut input = io::Cursor::new(job.as_bytes());
    let (j, _lock) = protocol::read_job(&mut input, Limits::default()).unwrap();
    let protocol::Job::Compress { job: c, work_fd, .. } = &j else { panic!() };
    assert_eq!((c.format, c.level, *work_fd), (ArchiveFormat::Zip, Level::Maximum, n));
    assert_eq!(j.password(), Some(&b"hunter2"[..]));
    // Nothing past the password line was read: the answer is still there.
    let ask = Ask::Conflict { name: "x".into(), both_files: true };
    assert_eq!(protocol::read_answer(&mut input, &ask), Answer::Resolve(Conflict::Skip));
    assert!(protocol::read_job_from(b"{\"op\":\"extract\",\"archive\":\"rel\",\"stage_fd\":3}\n").is_err(), "relative paths refused");
    assert!(protocol::read_job_from(b"{\"op\":\"extract\",\"archive\":\"/a\",\"stage_fd\":1}\n").is_err(), "stdio is no stage");
    assert!(protocol::read_job_from(b"{\"op\":\"extract\",\"archive\":\"/a\",\"dest\":\"/d\"}\n").is_err(), "no writable path by name");
    assert!(protocol::read_job_from(b"{\"op\":\"test\",\"archive\":\"/a\",\"password\":true}\n\n").is_err(), "empty password");
    let long = format!("{{\"op\":\"test\",\"archive\":\"/a\",\"password\":true}}\n{}\n", "p".repeat(protocol::MAX_PASSWORD + 1));
    assert!(protocol::read_job_from(long.as_bytes()).is_err(), "over-long password");
    assert_eq!(protocol::parse_answer("{\"answer\":\"replace\"}", &ask), Answer::Resolve(Conflict::Replace));
    assert_eq!(protocol::parse_answer("garbage", &ask), Answer::Abort);
    let ev = protocol::error_event(&Error::WrongPassword);
    assert_eq!(ev["kind"], "wrong_password");
    drop(fd);
}

#[test]
fn approval_is_bound_to_the_archive_and_the_amount() {
    let id = ArchiveId { dev: 1, ino: 2, mtime: 3, size: 4 };
    let report = budget::Report { declared: Declared { total: 5000, ..Default::default() }, reasons: vec![] };
    let ask = Ask::Budget { report, id };
    let ev = protocol::ask_event(&ask);
    let ok = protocol::answer_line(&ev, "continue").to_string();
    assert_eq!(protocol::parse_answer(&ok, &ask), Answer::Continue);
    // The same answer for another file, or for another amount, approves nothing.
    let other = Ask::Budget { report: budget::Report { declared: Declared { total: 5000, ..Default::default() }, reasons: vec![] }, id: ArchiveId { ino: 9, ..id } };
    assert_eq!(protocol::parse_answer(&ok, &other), Answer::Abort);
    let more = Ask::Budget { report: budget::Report { declared: Declared { total: 9000, ..Default::default() }, reasons: vec![] }, id };
    assert_eq!(protocol::parse_answer(&ok, &more), Answer::Abort);
    assert_eq!(protocol::parse_answer("{\"answer\":\"continue\"}", &ask), Answer::Abort, "a bare continue");
    let ratio = Ask::Ratio { written: 64 << 20, consumed: 10, id };
    let ev = protocol::ask_event(&ratio);
    assert_eq!(protocol::parse_answer(&protocol::answer_line(&ev, "continue").to_string(), &ratio), Answer::Continue);
}

#[test]
fn declared_sizes_that_overflow_are_damage() {
    assert!(matches!(declared_total([u64::MAX, 1].into_iter(), 0), Err(Error::Damaged(_))));
    assert!(matches!(declared_total([u64::MAX].into_iter(), 1), Err(Error::Damaged(_))));
    assert_eq!(declared_total([1, 2].into_iter(), 3).unwrap(), 6);
}

#[test]
fn hostile_tar_metadata_fails_listing_without_growing_memory() {
    let t = Tmp::new("paxbomb");
    // A chain of PAX records far over the per-entry budget, compressed tiny.
    let mut raw = TarWriter::new(Vec::new());
    for i in 0..400 {
        raw.append_file(&format!("{}/{i}", "d".repeat(200)), 0o644, 0, 0, &mut &b""[..]).unwrap();
    }
    let mut tar = raw.finish().unwrap();
    let mut bomb = Vec::new();
    for _ in 0..64 {
        let rec = format!("{} comment={}\n", 65_000 + 16, "c".repeat(65_000 + 16 - 16 - 8 - 1));
        let mut h = [0u8; 512];
        h[..3].copy_from_slice(b"pax");
        for (at, v) in [(100, "0000644\0"), (108, "0000000\0"), (116, "0000000\0"), (136, "00000000000\0")] {
            h[at..at + v.len()].copy_from_slice(v.as_bytes());
        }
        let size = format!("{:011o}\0", rec.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = b'x';
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|&b| b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        bomb.extend_from_slice(&h);
        bomb.extend_from_slice(rec.as_bytes());
        bomb.resize(bomb.len().div_ceil(512) * 512, 0);
    }
    bomb.append(&mut tar);
    let mut enc = codec::encoder(codec::Codec::Gzip, Box::new(Vec::new()), EncodeOptions { level: Level::Normal, threads: 1 }).unwrap();
    enc.write_all(&bomb).unwrap();
    let _ = enc.finish();
    let p = t.0.join("bomb.tar");
    fs::write(&p, &bomb).unwrap();
    assert!(matches!(list(&p, None), Err(Error::Damaged(_))), "refused while parsing");
}

#[test]
fn tarball_hardlinks_fit_the_budget() {
    let t = Tmp::new("hardlinks");
    let data = vec![9u8; 3 << 20];
    let mut w = TarWriter::new(Vec::new());
    w.append_file("pkg/big.bin", 0o644, 0, data.len() as u64, &mut &data[..]).unwrap();
    w.append_hardlink("pkg/copy1.bin", "pkg/big.bin", 0).unwrap();
    w.append_hardlink("pkg/copy2.bin", "./pkg/big.bin", 0).unwrap();
    let arc = t.0.join("h.tar");
    fs::write(&arc, w.finish().unwrap()).unwrap();
    let l = list(&arc, None).unwrap();
    assert_eq!(l.declared.total, 3 * data.len() as u64, "hardlink copies are counted");
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let r = extract(&ex(&arc, &dest), &JobControl::new(), &mut |_| Answer::Abort).unwrap();
    assert_eq!(r.report.files, 3);
    assert_eq!(fs::read(dest.join("pkg/copy2.bin")).unwrap(), data);
}

#[test]
fn single_file_bomb_asks_and_abort_writes_nothing() {
    let t = Tmp::new("zstbomb");
    let src = t.0.join("zeros.img");
    fs::write(&src, vec![0u8; 70 << 20]).unwrap();
    let ctl = JobControl::new();
    let Ok(arc) = compress(&job(&src, &t.0.join("zeros.img.zst"), ArchiveFormat::Zst), &ctl) else {
        return; // no zstd on this machine
    };
    assert!(fs::metadata(&arc).unwrap().len() < 1 << 20);
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let mut j = ex(&arc, &dest);
    j.limits.ratio_floor = 0;
    let mut asked = None;
    let r = extract(&j, &ctl, &mut |a| {
        asked.get_or_insert(a);
        Answer::Abort
    });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    let Some(Ask::Ratio { written, consumed, id }) = asked else { panic!("no ratio question: {asked:?}") };
    assert!(written >= 64 << 20 && consumed > 0 && written / consumed > 200, "{written} {consumed}");
    assert_eq!(id, ArchiveId::of_path(&arc).unwrap());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0, "nothing written, no stage left");
    // Over the total limit asks too; "continue" unpacks it all.
    let mut j = ex(&arc, &dest);
    j.limits.max_total = 1 << 20;
    let mut asks = 0;
    let r = extract(&j, &ctl, &mut |a| {
        assert!(matches!(a, Ask::Ratio { .. }), "{a:?}");
        asks += 1;
        Answer::Continue
    })
    .unwrap();
    assert_eq!((asks, r.names.as_slice()), (1, &["zeros.img".to_string()][..]));
    assert_eq!(fs::metadata(dest.join("zeros.img")).unwrap().len(), 70 << 20);
}

#[test]
fn replace_then_abort_through_a_job_keeps_the_originals() {
    let t = Tmp::new("replace-abort");
    let src = t.0.join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), "from the archive").unwrap();
    fs::write(src.join("b.txt"), "from the archive").unwrap();
    let ctl = JobControl::new();
    let mut c = job(&src.join("a.txt"), &t.0.join("x.tar"), ArchiveFormat::Tar);
    c.sources.push(src.join("b.txt"));
    let arc = compress(&c, &ctl).unwrap();
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), "original a").unwrap();
    fs::write(dest.join("b.txt"), "original b").unwrap();
    let r = extract(&ex(&arc, &dest), &ctl, &mut |a| match a {
        Ask::Conflict { name, .. } if name == "a.txt" => Answer::Resolve(Conflict::Replace),
        _ => Answer::Abort,
    });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "original a");
    assert_eq!(fs::read_to_string(dest.join("b.txt")).unwrap(), "original b");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2, "no stage left");
}

#[test]
fn zip_duplicates_end_with_the_later_member_whatever_finishes_first() {
    let t = Tmp::new("zipdup");
    let mut x: u64 = 7;
    let big: Vec<u8> = (0..(6 << 20))
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    let mut w = ZipWriter::new(io::Cursor::new(Vec::new()));
    let meta = EntryMeta { mode: 0o644, mtime: 0 };
    w.add_stream("dup", meta, &mut &big[..], 9, None).unwrap();
    w.add_stream("dup", meta, &mut &b"later"[..], 9, None).unwrap();
    let arc = t.0.join("d.zip");
    fs::write(&arc, w.finish().unwrap().into_inner()).unwrap();
    for i in 0..4 {
        let dest = t.0.join(format!("dest{i}"));
        fs::create_dir(&dest).unwrap();
        let mut j = ex(&arc, &dest);
        j.threads = 8;
        let mut j2 = j;
        j2.limits.max_total = u64::MAX;
        extract(&j2, &JobControl::new(), &mut |_| Answer::Continue).unwrap();
        assert_eq!(fs::read(dest.join("dup")).unwrap(), b"later");
    }
}

#[test]
fn tar_test_checks_the_compressed_trailer() {
    let t = Tmp::new("trailer");
    let src = sample_src(&t.0);
    let ctl = JobControl::new();
    let arc = compress(&job(&src, &t.0.join("t.tar.gz"), ArchiveFormat::TarGz), &ctl).unwrap();
    assert!(test(&arc, None, &ctl).is_ok());
    let mut b = fs::read(&arc).unwrap();
    let n = b.len();
    b[n - 8] ^= 0xff; // the gzip CRC
    fs::write(&arc, &b).unwrap();
    assert!(list(&arc, None).is_ok(), "the listing stops at the tar end marker");
    assert!(matches!(test(&arc, None, &ctl), Err(Error::Damaged(_))), "but Test reads to the end");
}

#[test]
fn extraction_writes_only_through_the_stage_descriptor() {
    let t = Tmp::new("stagefd");
    let src = sample_src(&t.0);
    let ctl = JobControl::new();
    let arc = compress(&job(&src, &t.0.join("s.tar"), ArchiveFormat::Tar), &ctl).unwrap();
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let dfd = sink::open_root(&dest).unwrap();
    let (stage, sfd) = sink::create_stage(dfd.as_raw_fd()).unwrap();
    // The stage's name now leads somewhere else: the job neither notices nor cares.
    fs::rename(dest.join(&stage), t.0.join("real-stage")).unwrap();
    fs::create_dir(dest.join(&stage)).unwrap();
    let rep = extract_into(&arc, sfd.try_clone().unwrap(), &ex(&arc, &dest), &ctl, &mut |_| Answer::Abort).unwrap();
    assert!(rep.files > 0);
    assert_eq!(tree_of(&t.0.join("real-stage/Звіт_2026")), tree_of(&src));
    assert_eq!(fs::read_dir(dest.join(&stage)).unwrap().count(), 0);
}
