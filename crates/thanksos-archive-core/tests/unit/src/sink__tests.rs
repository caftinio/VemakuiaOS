// Tests moved from src/sink.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("thanksos-arc-sink-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::process::Command::new("chmod").args(["-R", "u+rwx"]).arg(&self.0).status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn snapshot(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = walk(dir).into_iter().map(|p| p.strip_prefix(dir).unwrap().display().to_string()).collect();
    v.sort();
    v
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        out.push(p.clone());
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            out.extend(walk(&p));
        }
    }
    out
}

#[test]
fn writes_files_dirs_modes_and_refuses_escapes() {
    let t = Tmp::new("basic");
    let root = t.0.join("dest");
    fs::create_dir(&root).unwrap();
    let outside = snapshot(&t.0);
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&root, SymlinkPolicy::Skip).unwrap();
    tree.mkdir("Звіт_2026/", Some(0o755), 1_700_000_000).unwrap();
    tree.write_file("Звіт_2026/їжак ґанок є.txt", &mut &b"hello"[..], Some(5), Some(0o4755), 1_700_000_000, &ctl).unwrap();
    tree.write_file("run.desktop", &mut &b"x"[..], Some(1), Some(0o755), 0, &ctl).unwrap();
    tree.write_file("../evil", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap();
    tree.write_file("/etc/evil", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap();
    tree.write_file("a\nb.txt", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap();
    tree.special("dev/null", Special::Device);
    tree.symlink("l", "/etc", 0);
    let rep = tree.finish(&ctl).unwrap();
    assert_eq!(rep.files, 3);
    assert_eq!(rep.rejected, ["../evil", "/etc/evil"]);
    assert_eq!(rep.skipped_special, 1);
    assert_eq!(rep.skipped_links, 1);
    assert_eq!(rep.renamed, [("a\nb.txt".to_string(), "a_b.txt".to_string())]);
    let f = root.join("Звіт_2026/їжак ґанок є.txt");
    assert_eq!(fs::read(&f).unwrap(), b"hello");
    let m = fs::metadata(&f).unwrap().permissions().mode() & 0o7777;
    assert_eq!(m & 0o7000, 0, "setuid stripped");
    assert_eq!(m, 0o755 & !umask());
    assert_eq!(fs::metadata(root.join("run.desktop")).unwrap().permissions().mode() & 0o111, 0);
    assert_eq!(std::os::unix::fs::MetadataExt::mtime(&fs::metadata(&f).unwrap()), 1_700_000_000);
    // Nothing appeared outside the destination, no .part file is left.
    let after: Vec<String> = snapshot(&t.0).into_iter().filter(|p| !p.starts_with("dest")).collect();
    assert_eq!(after, outside.into_iter().filter(|p| !p.starts_with("dest")).collect::<Vec<_>>());
    assert!(snapshot(&root).iter().all(|p| !p.contains(".part")));
}

#[test]
fn planted_symlinks_are_never_followed() {
    let t = Tmp::new("planted");
    let root = t.0.join("dest");
    let out = t.0.join("out");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&out).unwrap();
    std::os::unix::fs::symlink(&out, root.join("sub")).unwrap();
    std::os::unix::fs::symlink(out.join("f"), root.join("file")).unwrap();
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&root, SymlinkPolicy::SafeRelative).unwrap();
    let e = tree.write_file("sub/x", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap_err();
    assert!(matches!(e, Error::Refused(_)), "{e}");
    // A file over an existing symlink is refused, not written through it.
    let e = tree.write_file("file", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap_err();
    assert!(matches!(e, Error::Refused(_)), "{e}");
    assert!(fs::read_dir(&out).unwrap().next().is_none(), "nothing written outside");
    // The root itself may not be a symlink.
    std::os::unix::fs::symlink(&out, t.0.join("rootlink")).unwrap();
    assert!(SafeTree::open(&t.0.join("rootlink"), SymlinkPolicy::Skip).is_err());
}

#[test]
fn archive_symlink_then_write_through_it_is_refused() {
    // tar: `l -> ..`, then `l/escape`: the link only exists at the end, and writes never
    // follow links anyway.
    let t = Tmp::new("linkfirst");
    let root = t.0.join("dest");
    fs::create_dir(&root).unwrap();
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&root, SymlinkPolicy::SafeRelative).unwrap();
    tree.symlink("l", "..", 0);
    tree.symlink("top/in", "sub/target", 0);
    // Top-level links and links into another top-level item are never made.
    tree.symlink("in", "top/sub/target", 0);
    tree.symlink("top/out", "../other/f", 0);
    tree.write_file("l/escape", &mut &b"x"[..], Some(1), None, 0, &ctl).unwrap();
    let rep = tree.finish(&ctl).unwrap();
    assert!(!t.0.join("escape").exists());
    assert!(root.join("l/escape").is_file(), "l became a real directory");
    assert_eq!(rep.links, 1, "only the link inside its own item");
    assert_eq!(rep.skipped_links, 3);
    assert_eq!(fs::read_link(root.join("top/in")).unwrap(), Path::new("sub/target"));
}

#[test]
fn race_flipping_dir_and_symlink_never_escapes() {
    let t = Tmp::new("race");
    let root = t.0.join("dest");
    let out = t.0.join("out");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&out).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flipper = {
        let (root, out, stop) = (root.clone(), out.clone(), stop.clone());
        std::thread::spawn(move || {
            let d = root.join("d");
            while !stop.load(Ordering::Relaxed) {
                let _ = fs::remove_dir_all(&d);
                let _ = fs::remove_file(&d);
                let _ = std::os::unix::fs::symlink(&out, &d);
                std::thread::yield_now();
                let _ = fs::remove_file(&d);
                let _ = fs::create_dir(&d);
            }
        })
    };
    let ctl = JobControl::new();
    for i in 0..1000 {
        let mut tree = SafeTree::open(&root, SymlinkPolicy::Skip).unwrap();
        let _ = tree.write_file(&format!("d/f{i}"), &mut &b"x"[..], Some(1), None, 0, &ctl);
    }
    stop.store(true, Ordering::Relaxed);
    flipper.join().unwrap();
    assert!(fs::read_dir(&out).unwrap().next().is_none(), "a write escaped through the flipping link");
}

#[test]
fn sizes_caps_and_duplicates() {
    let t = Tmp::new("caps");
    let root = t.0.join("dest");
    fs::create_dir(&root).unwrap();
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&root, SymlinkPolicy::Skip).unwrap();
    // Lying sizes: more or fewer bytes than declared are damage, and nothing stays.
    assert!(matches!(tree.write_file("big", &mut &[0u8; 100][..], Some(10), None, 0, &ctl), Err(Error::Damaged(_))));
    assert!(matches!(tree.write_file("short", &mut &[0u8; 5][..], Some(10), None, 0, &ctl), Err(Error::Damaged(_))));
    assert!(!root.join("big").exists() && !root.join("short").exists());
    // Duplicate member names: the later one wins, still a regular file.
    tree.write_file("dup", &mut &b"one"[..], Some(3), None, 0, &ctl).unwrap();
    tree.write_file("dup", &mut &b"two"[..], Some(3), None, 0, &ctl).unwrap();
    assert_eq!(fs::read(root.join("dup")).unwrap(), b"two");
    // A directory is never replaced by a file.
    tree.mkdir("adir", None, 0).unwrap();
    assert!(tree.write_file("adir", &mut &b"x"[..], Some(1), None, 0, &ctl).is_err());
    // Global cap.
    tree.set_total_cap(tree.bytes + 4);
    assert!(matches!(tree.write_file("over", &mut &[1u8; 8][..], None, None, 0, &ctl), Err(Error::Refused(_))));
    // Cancel mid-file leaves no .part.
    let ctl2 = JobControl::new();
    ctl2.cancel();
    assert!(matches!(tree.write_file("c", &mut &[1u8; 4][..], Some(4), None, 0, &ctl2), Err(Error::Cancelled)));
    assert!(snapshot(&root).iter().all(|p| !p.contains(".part")));
}

#[test]
fn hardlinks_copy_only_members_of_this_job() {
    let t = Tmp::new("hard");
    let root = t.0.join("dest");
    fs::create_dir(&root).unwrap();
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&root, SymlinkPolicy::Skip).unwrap();
    tree.write_file("a/orig", &mut &b"data"[..], Some(4), Some(0o640), 0, &ctl).unwrap();
    tree.hardlink("copy", "a/orig");
    tree.hardlink("shadow", "/etc/shadow");
    tree.hardlink("up", "../x");
    tree.hardlink("later", "not/written");
    let rep = tree.finish(&ctl).unwrap();
    assert_eq!(fs::read(root.join("copy")).unwrap(), b"data");
    use std::os::unix::fs::MetadataExt;
    assert_ne!(fs::metadata(root.join("copy")).unwrap().ino(), fs::metadata(root.join("a/orig")).unwrap().ino());
    assert_eq!(rep.skipped_hardlinks, 3);
}

fn fill(stage_fd: &OwnedFd, files: &[(&str, &[u8])]) {
    let ctl = JobControl::new();
    let mut tree = SafeTree::from_fd(stage_fd.try_clone().unwrap(), SymlinkPolicy::Skip);
    for (name, data) in files {
        tree.write_file(name, &mut &data[..], Some(data.len() as u64), None, 0, &ctl).unwrap();
    }
    tree.finish(&ctl).unwrap();
}

#[test]
fn stage_publish_conflicts_and_undo() {
    let t = Tmp::new("stage");
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), "old").unwrap();
    fs::create_dir(dest.join("dir")).unwrap();
    let dfd = open_root(&dest).unwrap();
    let ctl = JobControl::new();
    let content: &[(&str, &[u8])] = &[("a.txt", b"new"), ("dir/x", b"x"), ("fresh", b"f")];
    // Keep both.
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    fill(&sfd, content);
    let names = publish(dfd.as_raw_fd(), &s, &sfd, &ctl, &mut |_, _| Conflict::KeepBoth).unwrap();
    assert_eq!(names, ["a (2).txt", "dir (2)", "fresh"]);
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "old");
    assert!(!dest.join(&s).exists(), "stage removed");
    // Replace: files only; a directory is never replaced.
    fs::remove_file(dest.join("fresh")).unwrap();
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    fill(&sfd, content);
    let names = publish(dfd.as_raw_fd(), &s, &sfd, &ctl, &mut |_, _| Conflict::Replace).unwrap();
    assert_eq!(names, ["a.txt", "dir (3)", "fresh"]);
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "new");
    assert!(!dest.join(&s).exists(), "stage (and the replaced original) removed");
    // Abort undoes what was moved.
    let before = snapshot(&dest);
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    fill(&sfd, content);
    let mut asked = 0;
    let r = publish(dfd.as_raw_fd(), &s, &sfd, &ctl, &mut |_, _| {
        asked += 1;
        if asked == 2 { Conflict::Abort } else { Conflict::KeepBoth }
    });
    assert!(matches!(r, Err(Error::Cancelled)));
    assert_eq!(snapshot(&dest), before, "undo left the destination as it was");
    assert_eq!(numbered("a.tar.gz", 2), "a.tar (2).gz");
    assert_eq!(numbered("noext", 3), "noext (3)");
}

#[test]
fn replace_then_abort_restores_the_original_byte_for_byte() {
    let t = Tmp::new("replace-abort");
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let original: Vec<u8> = (0..70_000u32).map(|i| (i * 7 + 3) as u8).collect();
    fs::write(dest.join("a.txt"), &original).unwrap();
    fs::set_permissions(dest.join("a.txt"), fs::Permissions::from_mode(0o640)).unwrap();
    let ino = std::os::unix::fs::MetadataExt::ino(&fs::metadata(dest.join("a.txt")).unwrap());
    fs::write(dest.join("b.txt"), "keep me").unwrap();
    let dfd = open_root(&dest).unwrap();
    let ctl = JobControl::new();
    let before = snapshot(&dest);
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    fill(&sfd, &[("a.txt", b"replacement"), ("b.txt", b"second"), ("c.txt", b"new")]);
    // Replace a.txt, then abort on b.txt.
    let r = publish(dfd.as_raw_fd(), &s, &sfd, &ctl, &mut |name, _| if name == "a.txt" { Conflict::Replace } else { Conflict::Abort });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), original, "the original is back");
    let m = fs::metadata(dest.join("a.txt")).unwrap();
    assert_eq!((std::os::unix::fs::MetadataExt::ino(&m), m.permissions().mode() & 0o777), (ino, 0o640), "the very same file");
    assert_eq!(fs::read_to_string(dest.join("b.txt")).unwrap(), "keep me");
    assert_eq!(snapshot(&dest), before);
    // Cancel after a replace: the same.
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    fill(&sfd, &[("a.txt", b"replacement"), ("z.txt", b"z")]);
    let cancel = JobControl::new();
    let r = publish(dfd.as_raw_fd(), &s, &sfd, &cancel, &mut |_, _| {
        cancel.cancel();
        Conflict::Replace
    });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), original);
    assert_eq!(snapshot(&dest), before);
}

#[test]
fn stage_is_reached_only_through_its_descriptor_and_never_pruned() {
    let t = Tmp::new("stagefd");
    let dest = t.0.join("dest");
    let elsewhere = t.0.join("elsewhere");
    fs::create_dir_all(&dest).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    // A folder that only looks like a dead process's stage is the user's: it stays.
    let lookalike = dest.join(format!("{STAGE_PREFIX}999999999-1"));
    fs::create_dir(&lookalike).unwrap();
    fs::write(lookalike.join("data"), "mine").unwrap();
    let dfd = open_root(&dest).unwrap();
    let (s, sfd) = create_stage(dfd.as_raw_fd()).unwrap();
    assert!(s.starts_with(STAGE_PREFIX));
    // Swap the stage's name for a symlink elsewhere: writes still land in the real stage.
    let real = t.0.join("moved-stage");
    fs::rename(dest.join(&s), &real).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dest.join(&s)).unwrap();
    fill(&sfd, &[("f", b"x")]);
    assert!(real.join("f").is_file(), "written through the descriptor");
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing followed the swapped name");
    // Removal never deletes what the name points to now.
    assert!(remove_private_dir(dfd.as_raw_fd(), &s, &sfd).is_err());
    assert!(dest.join(&s).is_symlink() && elsewhere.is_dir());
    assert_eq!(fs::read_to_string(lookalike.join("data")).unwrap(), "mine");
}

#[test]
fn read_only_directories_can_still_be_removed() {
    let t = Tmp::new("ro");
    let dest = t.0.join("dest");
    fs::create_dir(&dest).unwrap();
    let ctl = JobControl::new();
    let mut tree = SafeTree::open(&dest, SymlinkPolicy::Skip).unwrap();
    tree.mkdir("ro", Some(0o555), 0).unwrap();
    tree.write_file("ro/f", &mut &b"x"[..], Some(1), Some(0o444), 0, &ctl).unwrap();
    tree.finish(&ctl).unwrap();
    let dfd = open_root(&dest).unwrap();
    remove_tree_at(dfd.as_raw_fd(), "ro").unwrap();
    assert!(!dest.join("ro").exists());
}
