// Tests moved from src/archive_write.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::fs_ops::{JobKind, SortBy};

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let p = PathBuf::from(format!("/tmp/thanksos-explorer-test-arcw-{tag}-{}", std::process::id()));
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
    FileJobHandle::new(JobKind::Copy, &[], Path::new("/"))
}

fn names(arc: &Path, dir: &str) -> Vec<String> {
    archive_fs::list_for_window(arc, dir, None, SortBy::Name, false, true)
        .expect("index in time")
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect()
}

/// `KESH/{a.txt, sub/b.txt, we*ird [1]/c.txt}` packed as `kind` (zip without folder entries).
fn fixture(root: &Path, file: &str) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(src.join("KESH/sub")).unwrap();
    fs::create_dir_all(src.join("KESH/we*ird [1]")).unwrap();
    fs::write(src.join("KESH/a.txt"), "a").unwrap();
    fs::write(src.join("KESH/sub/b.txt"), "b").unwrap();
    fs::write(src.join("KESH/we*ird [1]/c.txt"), "c").unwrap();
    let out = root.join(file);
    let ok = if file.ends_with(".zip") {
        Command::new("zip").args(["-qrD"]).arg(&out).args(["--", "KESH"]).current_dir(&src).status()
    } else {
        Command::new(archive_fs::find_7z().unwrap())
            .args(["a", "-bd", "--"])
            .arg(&out)
            .arg("KESH")
            .current_dir(&src)
            .stdout(Stdio::null())
            .status()
    };
    assert!(ok.unwrap().success());
    out
}

fn outside(root: &Path) -> Vec<(PathBuf, String)> {
    let o = root.join("outside");
    fs::create_dir_all(o.join("-rf dir/deep")).unwrap();
    fs::write(o.join("-rf dir/deep/x.txt"), "x").unwrap();
    fs::write(o.join("new *.txt"), "new").unwrap();
    named(&[o.join("-rf dir"), o.join("new *.txt")])
}

fn named(paths: &[PathBuf]) -> Vec<(PathBuf, String)> {
    paths.iter().map(|p| (p.clone(), plain_name(p).unwrap())).collect()
}

fn roundtrip(file: &str) {
    let t = Tmp::new(&file.replace('.', "-"));
    let arc = fixture(&t.0, file);
    assert_eq!(write_refusal(&arc), None);

    // Add into a nested folder: paths are kept under it.
    let added = add_to_archive(&arc, "KESH/sub", &outside(&t.0), &job()).unwrap();
    assert_eq!(added, vec!["KESH/sub/-rf dir".to_string(), "KESH/sub/new *.txt".into()]);
    assert_eq!(names(&arc, "KESH/sub"), vec!["-rf dir", "b.txt", "new *.txt"]);
    assert_eq!(names(&arc, "KESH/sub/-rf dir/deep"), vec!["x.txt"]);

    // Add at the root, and replace an existing file.
    fs::write(t.0.join("a.txt"), "replaced").unwrap();
    add_to_archive(&arc, "", &named(&[t.0.join("a.txt")]), &job()).unwrap();
    add_to_archive(&arc, "KESH", &named(&[t.0.join("a.txt")]), &job()).unwrap();
    assert_eq!(names(&arc, ""), vec!["KESH", "a.txt"]);
    // "Keep both" stores the item under another name
    let kept = add_to_archive(&arc, "KESH", &[(t.0.join("a.txt"), "a (2).txt".into())], &job()).unwrap();
    assert_eq!(kept, vec!["KESH/a (2).txt".to_string()]);
    delete_from_archive(&arc, &kept, &job()).unwrap();
    let dest = t.0.join("out");
    archive_fs::extract_members(&arc, &["KESH/a.txt".into()], &dest, false, &job()).unwrap();
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "replaced");

    // Rename a file and a folder whose name looks like a pattern.
    assert_eq!(rename_in_archive(&arc, "KESH/we*ird [1]", "plain", &job()).unwrap(), "KESH/plain");
    assert_eq!(names(&arc, "KESH/plain"), vec!["c.txt"]);
    assert!(rename_in_archive(&arc, "KESH/a.txt", "plain", &job()).unwrap_err().contains("already"));
    assert!(rename_in_archive(&arc, "KESH/a.txt", "x/y", &job()).is_err());

    // New folder, then delete a folder (with content) and a file.
    assert_eq!(new_folder_in_archive(&arc, "KESH", &job()).unwrap(), "KESH/New folder");
    assert_eq!(new_folder_in_archive(&arc, "KESH", &job()).unwrap(), "KESH/New folder (2)");
    delete_from_archive(&arc, &["KESH/sub".into(), "KESH/a.txt".into(), "KESH/New folder (2)".into()], &job()).unwrap();
    assert_eq!(names(&arc, "KESH"), vec!["New folder", "plain"]);

    // The archive cannot swallow a folder that holds it.
    assert!(add_to_archive(&arc, "", &named(std::slice::from_ref(&t.0)), &job()).unwrap_err().contains("itself"));
    // No staging folders are left behind.
    assert!(!PathBuf::from(format!("{}.tmp", arc.display())).exists());
}

#[test]
fn zip_add_rename_delete_roundtrip() {
    roundtrip("k.zip");
}

#[test]
fn sevenzip_add_rename_delete_roundtrip() {
    roundtrip("k.7z");
}

#[test]
fn read_only_kinds_and_nested_are_refused_with_a_reason() {
    let t = Tmp::new("ro");
    let tar = t.0.join("a.tar.gz");
    let rar = t.0.join("a.rar");
    fs::write(&tar, b"").unwrap();
    fs::write(&rar, b"").unwrap();
    assert!(write_refusal(&tar).unwrap().contains("TAR"));
    assert!(write_refusal(&rar).unwrap().contains("RAR"));
    let arc = fixture(&t.0, "n.zip");
    archive_fs::register_nested(&arc, &t.0.join("outer.zip"), "n.zip");
    assert!(write_refusal(&arc).unwrap().contains("inside another archive"));
    assert!(add_to_archive(&arc, "", &named(&[tar]), &job()).is_err());
}

#[test]
fn a_leftover_temp_file_is_never_overwritten() {
    let t = Tmp::new("tmpfile");
    let arc = fixture(&t.0, "k.zip");
    let tmp = t.0.join("k.zip.tmp");
    fs::write(&tmp, "user data").unwrap();
    assert!(delete_from_archive(&arc, &["KESH/a.txt".into()], &job()).unwrap_err().contains("in the way"));
    assert_eq!(fs::read_to_string(&tmp).unwrap(), "user data");
}

#[test]
fn percentages_are_read_from_7z_progress_output() {
    let raw: &[u8] = b"  0%\x08\x08\x08\x08    \x08\x08\x08\x08  7% 1 + big.bin\x08\x08\x08 42% 1 + big.bin\r 42%\n100%";
    let mut seen = Vec::new();
    follow_percentages(raw, |p| seen.push(p));
    assert_eq!(seen, vec![0, 7, 42, 100]);
    assert_eq!(parse_percent(b"Everything is Ok"), None);
    assert_eq!(parse_percent(b"250%"), None);
}

#[test]
fn adding_reports_progress_to_the_job() {
    let t = Tmp::new("progress");
    let arc = fixture(&t.0, "p.zip");
    fs::write(t.0.join("blob.bin"), vec![7u8; 3 << 20]).unwrap();
    let j = job();
    add_to_archive(&arc, "", &named(&[t.0.join("blob.bin")]), &j).unwrap();
    let total = j.total_bytes.load(Ordering::Relaxed);
    assert_eq!(total, 3 << 20);
    assert_eq!(j.done_bytes.load(Ordering::Relaxed), total);
}

#[test]
fn pause_holds_and_cancel_ends_a_change_without_touching_the_archive() {
    let t = Tmp::new("pause");
    let arc = fixture(&t.0, "p.7z");
    let before = fs::read(&arc).unwrap();
    // Incompressible data, so 7z is busy for a while
    let mut blob = vec![0u8; 24 << 20];
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for b in blob.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
    fs::write(t.0.join("blob.bin"), &blob).unwrap();
    let j = std::sync::Arc::new(job());
    j.paused.store(true, Ordering::SeqCst);
    let (j2, a2, src) = (j.clone(), arc.clone(), named(&[t.0.join("blob.bin")]));
    let worker = std::thread::spawn(move || add_to_archive(&a2, "", &src, &j2));
    std::thread::sleep(Duration::from_millis(600));
    assert!(!worker.is_finished(), "a paused change must not finish");
    j.cancelled.store(true, Ordering::SeqCst);
    assert_eq!(worker.join().unwrap().unwrap_err(), "Cancelled");
    assert_eq!(fs::read(&arc).unwrap(), before);
    assert!(!PathBuf::from(format!("{}.tmp", arc.display())).exists());
}

#[test]
fn keep_both_names_count_up() {
    let taken = |n: &str| ["a (2).txt", "dir (2)"].contains(&n);
    assert_eq!(unique_name_among("a.txt", &taken), "a (3).txt");
    assert_eq!(unique_name_among("dir", &taken), "dir (3)");
    assert_eq!(unique_name_among(".hidden", &taken), ".hidden (2)");
}

#[test]
fn new_names_are_single_segments() {
    assert_eq!(check_new_name("  ok.txt ").unwrap(), "ok.txt");
    for bad in ["", " ", ".", "..", "a/b", "a\\b"] {
        assert!(check_new_name(bad).is_err(), "{bad:?}");
    }
}
