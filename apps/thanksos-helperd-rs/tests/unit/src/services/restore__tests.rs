// Tests moved from src/services/restore.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::polkit::Verdict;
use crate::runner::{Output, Tool};
use crate::testing::{fail, ok, temp_root, Bench, ClosedGate, MockBus, MockRunner, OpenGate, TempRoot};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const EXT4: &str = "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n";
const BTRFS: &str = "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 0:20 /@home /home rw - btrfs /dev/sda1 rw\n3 1 0:20 /@restore /var/lib/thanksos-restore/snapshots rw - btrfs /dev/sda1 rw\n";
const GIG: u64 = 1 << 30;
const SNAPS: &str = "/var/lib/thanksos-restore/snapshots";

fn root(tag: &str, mounts: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write("/proc/1/mountinfo", mounts);
    r.write("/proc/sys/kernel/osrelease", "7.0.0-1-generic\n");
    r.write("/etc/thanksos-restore/restore.json", "{\"enabled\": true}");
    r.write("/etc/fstab", "UUID=aa / ext4 defaults 0 1\n");
    r.write("/home/x", "");
    r.write("/usr/lib/systemd/system/thanksos-restore-boot.service", "");
    r
}

/// A small system tree, as rsync or btrfs would leave it.
fn fill(dir: &Path) {
    for (f, t) in [
        ("etc/fstab", "UUID=aa / ext4 defaults 0 1\n"),
        ("usr/bin/x", ""),
        ("boot/vmlinuz-7.0.0-1-generic", ""),
        ("var/lib/dpkg/status", "Package: bash\nStatus: install ok installed\nArchitecture: amd64\nVersion: 5.2\n\nPackage: old\nStatus: deinstall ok config-files\nVersion: 1\n"),
    ] {
        let p = dir.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }
}

fn system() -> Arc<MockRunner> {
    MockRunner::new(|t, a| match (t, a[0]) {
        (Tool::Rsync, _) => {
            fill(Path::new(a[a.len() - 1]));
            ok("  10  50%  1MB/s\rNumber of files: 1,000\nTotal file size: 5,000 bytes\n")
        }
        (Tool::Btrfs, "subvolume") if a[1] == "snapshot" => {
            fill(Path::new(a[4]));
            ok("")
        }
        (Tool::Btrfs, "subvolume") if a[1] == "list" => ok("ID 5 gen 1 top level 5 path @/var/lib/machines/x\n"),
        (Tool::Btrfs, "subvolume") if a[1] == "delete" => {
            std::fs::remove_dir_all(a[2]).unwrap();
            ok("")
        }
        (Tool::Du, _) => ok("4096\t/x\n"),
        (Tool::Blkid, _) => ok("DEVNAME=/dev/sda1\nUUID=AA\nTYPE=ext4\n"),
        _ => ok(""),
    })
}

struct Rig {
    b: Bench,
    svc: Arc<Restore>,
    free: Arc<AtomicU64>,
    seen: Arc<Mutex<Vec<String>>>,
}

fn rig_with(r: &TempRoot, run: Arc<MockRunner>, answer: std::result::Result<Verdict, String>, gate: Arc<dyn crate::polkit::Gate>) -> Rig {
    let free = Arc::new(AtomicU64::new(100 * GIG));
    let f = free.clone();
    let mut svc = Restore::new(r.config(), run);
    svc.disk = Arc::new(move || Ok((200 * GIG, f.load(Ordering::Relaxed))));
    let svc = Arc::new(svc);
    let bus = MockBus::new(true);
    svc.connect(bus.clone());
    let seen = bus.seen.clone();
    Rig { b: Bench::with(&r.config(), svc.clone(), answer, gate), svc, free, seen }
}

fn rig(r: &TempRoot, run: Arc<MockRunner>) -> Rig {
    rig_with(r, run, Ok(Verdict::Authorized), Arc::new(OpenGate))
}

fn req(v: Value) -> (String,) {
    (v.to_string(),)
}

fn create(g: &Rig) -> String {
    let m = g.b.json("Create", &req(json!({"token": "t1", "description": "Before  a\nchange"})));
    assert_eq!((&m["description"], &m["type"], &m["complete"]), (&json!("Before a change"), &json!("Manual"), &json!(true)));
    m["id"].as_str().unwrap().to_string()
}

#[test]
fn a_copy_is_made_listed_and_deleted() {
    let r = root("rs-copy", EXT4);
    let run = system();
    let g = rig(&r, run.clone());
    let id = create(&g);
    assert_eq!(
        *g.seen.lock().unwrap(),
        ["t1 authorize 0", "t1 prepare 0", "t1 copy 0", "t1 copy 50", "t1 done 100"]
    );
    // The copy is root's alone, the index is for everybody.
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &str| std::fs::metadata(r.path(p)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(SNAPS), mode(&format!("{SNAPS}/{id}"))), (0o700, 0o700));
    let index = format!("/var/lib/thanksos-restore/points/{id}");
    assert_eq!(mode(&format!("{index}/point.json")), 0o644);
    assert_eq!(r.read(&format!("{index}/packages.tsv")), "bash:amd64\t5.2\n");
    let m: Value = serde_json::from_str(&r.read(&format!("{index}/point.json"))).unwrap();
    assert_eq!((&m["files"], &m["kernels"]), (&json!(1000), &json!(["7.0.0-1-generic"])));
    let rsync = run.lines().into_iter().find(|l| l.starts_with("Rsync")).unwrap();
    assert!(rsync.contains("--exclude=/home/*") && rsync.contains("--exclude=/var/lib/thanksos-restore/*"));
    assert!(!rsync.contains("--link-dest") && !rsync.contains("--delete"));
    // The next one links to it.
    let second = create(&g);
    assert_ne!(id, second);
    assert!(run.lines().iter().any(|l| l.contains(&format!("--link-dest={}", r.path(&format!("{SNAPS}/{id}/root")).display()))));
    let p = g.b.json("Pin", &req(json!({"token": "t", "id": id, "pinned": true})));
    assert_eq!(p["pinned"], true);
    let d = g.b.json("Delete", &req(json!({"token": "t", "ids": [id, "20200101-000000"]})));
    assert_eq!(d, json!({"deleted": [id], "missing": ["20200101-000000"]}));
    assert!(!r.path(&format!("{SNAPS}/{id}")).exists() && !r.path(&index).exists());
    assert!(r.path(&format!("{SNAPS}/{second}/root/etc")).exists());
    assert_eq!(g.b.error("Pin", &req(json!({"token": "t", "id": id, "pinned": true}))), "NotFound");
}

#[test]
fn a_btrfs_point_is_a_read_only_snapshot() {
    let r = root("rs-btrfs", BTRFS);
    let run = system();
    let g = rig(&r, run.clone());
    assert_eq!(g.b.json("GetInfo", &())["engine"], "btrfs");
    let id = create(&g);
    let snap = r.path(&format!("{SNAPS}/{id}"));
    let sub = snap.join("snapshot");
    assert!(run.lines().contains(&format!("Btrfs subvolume snapshot -r {} {}", r.path("/").display(), sub.display())));
    // The full record sits next to the snapshot, root's alone.
    let info: Value = serde_json::from_str(&std::fs::read_to_string(snap.join("info.json")).unwrap()).unwrap();
    assert_eq!((&info["schema"], &info["id"], &info["subvol"]["ro"]), (&json!(2), &json!(id), &json!(true)));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(snap.join("info.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&snap).unwrap().permissions().mode() & 0o777, 0o700);
    let m: Value = serde_json::from_str(&r.read(&format!("/var/lib/thanksos-restore/points/{id}/point.json"))).unwrap();
    assert_eq!(m["nested_subvolumes"], json!(["var/lib/machines/x"]));
    g.b.json("Delete", &req(json!({"token": "t", "ids": [id]})));
    assert!(!snap.exists());
    // Personal files inside the system's subvolume: refused.
    r.write("/proc/1/mountinfo", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n");
    assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), "Refused");
}

#[test]
fn half_made_points_never_stay() {
    let r = root("rs-half", EXT4);
    for (script, want) in [
        // The program fails; it copies something that is not a system.
        (MockRunner::new(|t, _| if t == Tool::Rsync { fail("io error") } else { ok("") }), "Failed"),
        (MockRunner::new(|_, _| ok("")), "Failed"),
        (MockRunner::new(|_, _| Err("no such program".into())), "Failed"),
    ] {
        let g = rig(&r, script);
        assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), want);
        assert_eq!(std::fs::read_dir(r.path(SNAPS)).unwrap().count(), 0);
        assert_eq!(g.b.json("GetInfo", &())["busy"], false);
    }
    // Vanished files are normal.
    let run = MockRunner::new(|t, a| {
        if t == Tool::Rsync {
            fill(Path::new(a[a.len() - 1]));
            return Ok(Output { ok: false, code: Some(24), ..Output::default() });
        }
        ok("")
    });
    create(&rig(&r, run));
}

#[test]
fn the_disk_is_never_filled() {
    let r = root("rs-space", EXT4);
    let run = system();
    let g = rig(&r, run.clone());
    let auto = g.b.json("Create", &req(json!({"token": "t", "description": "a", "type": "Update"})));
    let manual = create(&g);
    // No room: the automatic point is given up, the user's own one is not.
    g.free.store(10 * GIG, Ordering::Relaxed);
    assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), "NoSpace");
    assert!(!r.path(&format!("{SNAPS}/{}", auto["id"].as_str().unwrap())).exists());
    assert!(r.path(&format!("{SNAPS}/{manual}")).exists());
    // Space runs out while the copy is made.
    g.free.store(100 * GIG, Ordering::Relaxed);
    let free = g.free.clone();
    let run = MockRunner::new(move |t, a| {
        if t == Tool::Rsync {
            fill(Path::new(a[a.len() - 1]));
            free.store(GIG, Ordering::Relaxed);
        }
        ok("")
    });
    let mut svc = Restore::new(r.config(), run);
    svc.disk = g.svc.disk.clone();
    let b = Bench::new(&r.config(), Arc::new(svc));
    assert_eq!(b.error("Create", &req(json!({"token": "t", "description": "x"}))), "NoSpace");
    assert_eq!(std::fs::read_dir(r.path(SNAPS)).unwrap().count(), 1);
}

#[test]
fn only_the_callers_own_job_can_be_cancelled() {
    let r = root("rs-cancel", EXT4);
    let slot: Arc<Mutex<Option<Arc<Restore>>>> = Arc::default();
    let s = slot.clone();
    // While the copy runs: a stranger cannot stop it, a second job is refused, the owner can.
    let run = MockRunner::new(move |t, a| {
        if t == Tool::Rsync {
            fill(Path::new(a[a.len() - 1]));
            let svc = s.lock().unwrap().clone().unwrap();
            assert!(!svc.cancel("t1", 1001) && !svc.cancel("other", 1000));
            assert!(svc.jobs().running.is_some());
            assert!(svc.cancel("t1", 1000));
        }
        ok("")
    });
    let g = rig(&r, run);
    *slot.lock().unwrap() = Some(g.svc.clone());
    assert_eq!(g.b.error("Create", &req(json!({"token": "t1", "description": "x"}))), "Cancelled");
    assert_eq!(std::fs::read_dir(r.path(SNAPS)).unwrap().count(), 0);
    assert_eq!(g.b.call("Cancel", &("t1",)).unwrap().reply, Reply::Bool(false));
    // Cancelled while the password prompt was open: it never starts.
    let c = crate::testing::caller(50);
    g.svc.asking("Create", &json!({"token": "w"}), &c, true);
    assert_eq!(g.b.call("Cancel", &("w",)).unwrap().reply, Reply::Bool(true));
    assert_eq!(g.svc.claim("w", 1000, "Create").err().unwrap().kind, Kind::Cancelled);
    // A running job answers Busy before any password.
    g.svc.asking("Create", &json!({"token": "w"}), &c, true);
    let held = g.svc.claim("w", 1000, "Create").unwrap();
    let asked = g.b.auth.asked.lock().unwrap().len();
    assert_eq!(g.b.error("Create", &req(json!({"token": "x", "description": "x"}))), "Busy");
    assert_eq!(g.b.auth.asked.lock().unwrap().len(), asked);
    assert_eq!(g.b.json("GetInfo", &())["job"]["op"], "Create");
    drop(held);
    *slot.lock().unwrap() = None;
    // A job of the timer or the package manager holds the same lock.
    let lock = JobLock::take(&r.config(), Duration::ZERO).unwrap();
    assert_eq!(g.b.error("Create", &req(json!({"token": "x", "description": "x"}))), "Busy");
    drop(lock);
    assert!(g.svc.jobs().waiting.is_empty());
}

#[test]
fn a_restore_is_only_scheduled() {
    let r = root("rs-sched", EXT4);
    let run = system();
    let g = rig(&r, run.clone());
    let id = create(&g);
    let ask = req(json!({"token": "t", "id": id}));
    let v = g.b.json("Restore", &ask);
    assert_eq!((&v["restart_needed"], &v["pending"]["id"], &v["pending"]["by_uid"]), (&json!(true), &json!(id), &json!(1000)));
    assert!(run.lines().contains(&"Systemctl enable thanksos-restore-boot.service".to_string()));
    assert!(!run.lines().iter().any(|l| l.contains("--delete") || l.contains("reboot")));
    assert_eq!(g.b.json("GetInfo", &())["pending"]["id"], json!(id));
    assert_eq!(g.b.call("CancelRestore", &("t",)).unwrap().reply, Reply::Bool(true));
    assert_eq!(g.b.call("CancelRestore", &("t",)).unwrap().reply, Reply::Bool(false));
    // Deleting a scheduled point takes the schedule with it.
    g.b.json("Restore", &ask);
    g.b.json("Delete", &req(json!({"token": "t", "ids": [id]})));
    assert!(!r.path("/var/lib/thanksos-restore/pending.json").exists());
    assert_eq!(g.b.error("Restore", &ask), "NotFound");
}

#[test]
fn points_that_would_not_start_are_refused() {
    let r = root("rs-bad", &format!("{EXT4}2 1 8:2 / /boot rw - ext4 /dev/sda2 rw\n"));
    r.write("/boot/vmlinuz-7.0.0-1-generic", "");
    r.write("/boot/initrd.img-7.0.0-1-generic", "");
    r.write("/boot/grub/grub.cfg", "menuentry 'THANKSOS' {}\n");
    let run = MockRunner::new(|t, a| match (t, a[0]) {
        (Tool::Rsync, _) => {
            let dst = Path::new(a[a.len() - 1]);
            if dst.to_string_lossy().contains(".thanksos-boot-archive") {
                std::fs::create_dir_all(dst.join("grub")).unwrap();
                std::fs::write(dst.join("vmlinuz-7.0.0-1-generic"), "").unwrap();
                std::fs::write(dst.join("initrd.img-7.0.0-1-generic"), "").unwrap();
                std::fs::write(dst.join("grub/grub.cfg"), "menuentry 'THANKSOS' {}\n").unwrap();
            } else {
                fill(dst);
            }
            ok("  10  50%  1MB/s\rNumber of files: 1,000\nTotal file size: 5,000 bytes\n")
        }
        (Tool::Du, _) => ok("4096\t/x\n"),
        (Tool::Blkid, _) => ok("DEVNAME=/dev/sda1\nUUID=AA\nTYPE=ext4\n"),
        _ => ok(""),
    });
    let g = rig(&r, run);
    let id = create(&g);
    let tree = format!("{SNAPS}/{id}/root");
    let ask = req(json!({"token": "t", "id": id}));
    // Archived /boot kernels are recorded in point.json metadata.
    let m: Value = serde_json::from_str(&r.read(&format!("/var/lib/thanksos-restore/points/{id}/point.json"))).unwrap();
    assert_eq!(m["kernels"], json!(["7.0.0-1-generic"]));
    // The kernel saved with the point has no modules in it.
    assert_eq!(g.b.error("Restore", &ask), "Refused");
    r.write(&format!("{tree}/usr/lib/modules/7.0.0-1-generic/modules.dep"), "");
    // Empty boot archive fails closed!
    std::fs::remove_file(r.path(&format!("{SNAPS}/{id}/.thanksos-boot-archive/vmlinuz-7.0.0-1-generic"))).unwrap();
    assert_eq!(g.b.error("Restore", &ask), "Refused");
    r.write(&format!("{SNAPS}/{id}/.thanksos-boot-archive/vmlinuz-7.0.0-1-generic"), "");
    // A drive that is gone; fine again when it may be missing or today's table knows better.
    r.write(&format!("{tree}/etc/fstab"), "UUID=aa / ext4 defaults 0 1\nUUID=gone /data ext4 defaults 0 2\n");
    assert_eq!(g.b.error("Restore", &ask), "Refused");
    r.write("/etc/fstab", "UUID=aa / ext4 defaults 0 1\nUUID=AA /data ext4 defaults 0 2\n");
    g.b.json("Restore", &ask);
    std::fs::remove_dir_all(r.path(&format!("{tree}/var/lib/dpkg"))).unwrap();
    assert_eq!(g.b.error("Restore", &ask), "Damaged");
    fill(&r.path(&tree));
    // No boot step, no schedule.
    std::fs::remove_file(r.path("/var/lib/thanksos-restore/pending.json")).unwrap();
    std::fs::remove_file(r.path("/usr/lib/systemd/system/thanksos-restore-boot.service")).unwrap();
    assert_eq!(g.b.error("Restore", &ask), "Failed");
    assert!(!r.path("/var/lib/thanksos-restore/pending.json").exists());
}

#[test]
fn settings_and_the_timer() {
    let r = root("rs-conf", EXT4);
    let run = system();
    let g = rig(&r, run.clone());
    let v = g.b.json("Configure", &req(json!({"token": "t", "settings": {"schedule": "daily"}})));
    assert_eq!((&v["settings"]["schedule"], &v["timer"]), (&json!("daily"), &json!({"enabled": true, "rc": 0})));
    assert!(r.read("/etc/systemd/system/thanksos-restore-scheduled.timer.d/10-schedule.conf").contains("OnCalendar=daily"));
    let v = g.b.json("Configure", &req(json!({"token": "t", "settings": {"enabled": false}})));
    assert_eq!(v["timer"]["enabled"], false);
    assert_eq!(run.lines().last().unwrap(), "Systemctl disable --now thanksos-restore-scheduled.timer");
    assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), "ProtectionOff");
    assert_eq!(g.b.json("Configure", &req(json!({"token": "t", "settings": {"keep_count": 3}})))["timer"], Value::Null);
}

#[test]
fn old_points_are_pruned_but_never_pinned_or_scheduled_ones() {
    let r = root("rs-prune", EXT4);
    r.write("/etc/thanksos-restore/restore.json", "{\"enabled\": true, \"keep_count\": 2}");
    let g = rig(&r, system());
    let a = create(&g);
    g.b.json("Pin", &req(json!({"token": "t", "id": a, "pinned": true})));
    let b = create(&g);
    g.b.json("Restore", &req(json!({"token": "t", "id": b})));
    let c = create(&g);
    let d = create(&g);
    let there = |id: &str| r.path(&format!("{SNAPS}/{id}")).exists();
    assert_eq!((there(&a), there(&b), there(&c), there(&d)), (true, true, false, true));
}

#[test]
fn bad_requests_never_reach_the_prompt() {
    let r = root("rs-bad-req", EXT4);
    let run = system();
    let g = rig(&r, run.clone());
    for (m, v) in [
        ("Create", json!({"description": "x"})),
        ("Create", json!({"token": "a/b", "description": "x"})),
        ("Create", json!({"token": "t", "description": ""})),
        ("Create", json!({"token": "t", "description": "x", "type": "Undo"})),
        ("Create", json!({"token": "t", "description": "x", "pinned": "yes"})),
        ("Delete", json!({"token": "t", "ids": []})),
        ("Delete", json!({"token": "t", "ids": ["../../etc"]})),
        ("Delete", json!({"token": "t", "ids": ["20260101-000000/.."]})),
        ("Restore", json!({"token": "t", "id": "/"})),
        ("Pin", json!({"token": "t", "id": 5})),
        ("Configure", json!({"token": "t", "settings": {"extra_excludes": ["/etc"]}})),
    ] {
        assert_eq!(g.b.error(m, &req(v.clone())), "Invalid", "{m} {v}");
    }
    assert_eq!(g.b.error("Create", &("not json",)), "Invalid");
    assert_eq!(g.b.error("CancelRestore", &("a b",)), "Invalid");
    assert!(g.b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
}

#[test]
fn a_snapshot_folder_that_is_a_link_refuses_every_job() {
    let r = root("rs-link", EXT4);
    r.write("/elsewhere/20260101-000000/root/etc/x", "keep");
    r.link(SNAPS, r.path("/elsewhere").to_str().unwrap());
    let g = rig(&r, system());
    assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), "Failed");
    assert_eq!(g.b.error("Delete", &req(json!({"token": "t", "ids": ["20260101-000000"]}))), "Failed");
    assert_eq!(r.read("/elsewhere/20260101-000000/root/etc/x"), "keep");
}

#[test]
fn refused_callers_change_nothing() {
    let r = root("rs-deny", EXT4);
    let id = create(&rig(&r, system()));
    for (answer, gate, want) in [
        (Ok(Verdict::Denied), Arc::new(OpenGate) as Arc<dyn crate::polkit::Gate>, "NotAuthorized"),
        (Ok(Verdict::Dismissed), Arc::new(OpenGate), "Dismissed"),
        (Err("gone".to_string()), Arc::new(OpenGate), "NotAuthorized"),
        (Ok(Verdict::Authorized), Arc::new(ClosedGate), "AutomationSession"),
    ] {
        let run = system();
        let g = rig_with(&r, run.clone(), answer, gate);
        assert_eq!(g.b.error("Create", &req(json!({"token": "t", "description": "x"}))), want);
        assert_eq!(g.b.error("Delete", &req(json!({"token": "t", "ids": [id]}))), want);
        assert_eq!(g.b.error("Restore", &req(json!({"token": "t", "id": id}))), want);
        assert_eq!(g.b.error("Pin", &req(json!({"token": "t", "id": id, "pinned": true}))), want);
        assert_eq!(g.b.error("Configure", &req(json!({"token": "t", "settings": {"enabled": false}}))), want);
        assert_eq!(g.b.error("CancelRestore", &("t",)), want);
        assert!(run.lines().is_empty());
        assert!(g.svc.jobs().waiting.is_empty() && g.svc.jobs().running.is_none());
    }
    assert!(r.path(&format!("{SNAPS}/{id}/root/etc/fstab")).exists());
    assert!(!r.path("/var/lib/thanksos-restore/pending.json").exists());
}

#[test]
fn pin_configure_and_protected_delete_use_split_polkit_actions() {
    let r = root("rs-split-auth", EXT4);
    let g = rig(&r, system());
    let id_normal = create(&g);
    let id_pinned = create(&g);
    let id_pending = create(&g);

    // Pin uses io.github.thanksos.restore.pin (not configure).
    g.b.auth.asked.lock().unwrap().clear();
    g.b.json("Pin", &req(json!({"token": "t", "id": id_pinned, "pinned": true})));
    assert_eq!(*g.b.auth.asked.lock().unwrap(), [(PIN.to_string(), true)]);

    // Configure uses io.github.thanksos.restore.configure.
    g.b.auth.asked.lock().unwrap().clear();
    g.b.json("Configure", &req(json!({"token": "t", "settings": {"keep_count": 5}})));
    assert_eq!(*g.b.auth.asked.lock().unwrap(), [(CONFIGURE.to_string(), true)]);

    // Schedule pending restore on id_pending.
    g.b.json("Restore", &req(json!({"token": "t", "id": id_pending})));

    // Unpinned, non-pending delete uses io.github.thanksos.restore.delete.
    g.b.auth.asked.lock().unwrap().clear();
    g.b.json("Delete", &req(json!({"token": "t", "ids": [id_normal]})));
    assert_eq!(*g.b.auth.asked.lock().unwrap(), [(DELETE.to_string(), true)]);

    // Deleting a pinned point escalates to io.github.thanksos.restore.restore (auth_admin).
    g.b.auth.asked.lock().unwrap().clear();
    g.b.json("Delete", &req(json!({"token": "t", "ids": [id_pinned]})));
    assert_eq!(*g.b.auth.asked.lock().unwrap(), [(RESTORE.to_string(), true)]);

    // Deleting a pending-restore target escalates to io.github.thanksos.restore.restore (auth_admin).
    g.b.auth.asked.lock().unwrap().clear();
    g.b.json("Delete", &req(json!({"token": "t", "ids": [id_pending]})));
    assert_eq!(*g.b.auth.asked.lock().unwrap(), [(RESTORE.to_string(), true)]);

    // TOCTOU defense: if elevated=false reaches delete() for a pinned or pending point, it refuses
    // and never implicitly cancels pending.json.
    let id_guard = create(&g);
    g.b.json("Restore", &req(json!({"token": "t", "id": id_guard})));
    let c = crate::testing::caller(50);
    g.svc.asking("Delete", &json!({"token": "t-toctou"}), &c, true);
    let err = g.svc.delete(&c, "t-toctou", std::slice::from_ref(&id_guard), false).unwrap_err();
    assert_eq!(err.kind, Kind::Refused);
    assert!(r.path("/var/lib/thanksos-restore/pending.json").exists(), "pending.json must stay intact");
}

/// Copies files below `from` into `to`, skipping the store and the virtual folders.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        let t = e.file_type().unwrap();
        if t.is_dir() && !matches!(e.file_name().to_str(), Some("proc" | "run")) {
            copy_tree(&a, &b);
        } else if t.is_file() {
            std::fs::copy(&a, &b).unwrap();
        }
    }
}

/// A btrfs system whose `@` lives in the top level, with a kernel a snapshot can start.
fn bootable(tag: &str) -> (TempRoot, Arc<MockRunner>, std::path::PathBuf) {
    let r = root(tag, "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 0:20 /@home /home rw - btrfs /dev/sda1 rw\n3 1 8:2 / /boot/efi rw - vfat /dev/sda2 rw\n");
    let top = r.path("/run/thanksos-restore/top");
    fill(&top.join("@"));
    for (f, t) in [
        ("boot/initrd.img-7.0.0-1-generic", "i"),
        ("usr/lib/modules/7.0.0-1-generic/modules.dep", ""),
        ("etc/version", "v1"),
    ] {
        let p = top.join("@").join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }
    r.write("/boot/grub/grub.cfg", "");
    r.write("/boot/efi/EFI/ubuntu/shimx64.efi", "");
    let run = MockRunner::new(|t, a| match (t, a.first().copied()) {
        (Tool::Btrfs, Some("subvolume")) if a[1] == "snapshot" => {
            copy_tree(Path::new(a[a.len() - 2]), Path::new(a[a.len() - 1]));
            ok("")
        }
        (Tool::Btrfs, Some("subvolume")) if a[1] == "delete" => {
            std::fs::remove_dir_all(a[2]).unwrap();
            ok("")
        }
        (Tool::Btrfs, Some("subvolume")) if a[1] == "list" => ok(""),
        (Tool::Cp, _) => {
            let (src, dst) = (Path::new(a[a.len() - 2]), Path::new(a[a.len() - 1]));
            if src.is_dir() { copy_tree(src, dst) } else { std::fs::copy(src, dst).map(drop).unwrap() }
            ok("")
        }
        (Tool::Lsinitramfs, _) => ok("scripts/local-bottom/thanksos-snapshot-overlay\n"),
        (Tool::Blkid, _) if a.contains(&"value") && a.last() == Some(&"/dev/sda2") => ok("1A2B-3C4D\n"),
        (Tool::Blkid, _) if a.contains(&"value") => ok("5f0c0a1b-0000-4000-8000-00000000abcd\n"),
        (Tool::Blkid, _) => ok("UUID=AA\n"),
        _ => ok(""),
    });
    (r, run, top)
}

#[test]
fn info_lists_the_new_methods_and_features() {
    let r = root("rs-info2", BTRFS);
    let g = rig(&r, system());
    let i = g.b.json("GetInfo", &());
    assert_eq!(i["version"], "1.1");
    assert_eq!(i["layout"], "v1");
    assert_eq!(i["boot"]["esp_env"], false);
    for f in ["instant-restore", "boot-once", "btrfs-v2", "keep-identity"] {
        assert!(i["features"].as_array().unwrap().contains(&json!(f)), "{f}");
    }
    for m in ["Describe", "BootOnce"] {
        assert!(INFO.methods.iter().any(|x| x.name == m), "{m}");
    }
}

#[test]
fn describe_is_open_and_shows_what_changed() {
    let (r, run, top) = bootable("rs-describe");
    let id = create(&rig(&r, run.clone()));
    // Readable from a refused, automation session: it is the same data as the public index.
    let closed = rig_with(&r, run.clone(), Err("no polkit".into()), Arc::new(ClosedGate));
    std::fs::write(top.join("@/var/lib/dpkg/status"), "Package: bash\nStatus: install ok installed\nArchitecture: amd64\nVersion: 5.3\n").unwrap();
    r.write("/var/lib/dpkg/status", "Package: bash\nStatus: install ok installed\nArchitecture: amd64\nVersion: 5.3\n");
    let cache = closed.svc.points().store().unwrap().join(".thanksos/initrd-cache.json");
    let _ = std::fs::remove_file(&cache);
    let d = closed.b.json("Describe", &req(json!({"id": id})));
    assert_eq!(d["info"]["id"], json!(id));
    assert_eq!(d["bootable"]["grub"], true, "{d}");
    assert_eq!(d["diff"]["changed"], json!([["bash:amd64", "5.2", "5.3"]]));
    // A read query writes nothing as root.
    assert!(!cache.exists(), "Describe never writes the initrd cache");
    assert_eq!(closed.b.error("Describe", &req(json!({"id": "20200101-000000"}))), "NotFound");
    assert_eq!(closed.b.error("Describe", &req(json!({"id": "../x"}))), "Invalid");
    // Open to everybody, so rate-limited: a flood gets Busy at once.
    let busy = (0..DESCRIBE_MAX).map(|_| closed.b.call("Describe", &req(json!({"id": id})))).filter(|r| r.is_err()).count();
    assert!(busy > 0);
    assert_eq!(closed.b.error("Describe", &req(json!({"id": id}))), "Busy");
}

#[test]
fn boot_once_writes_the_one_time_entry_and_needs_an_esp() {
    let (r, run, _) = bootable("rs-bootonce");
    let g = rig(&r, run.clone());
    let id = create(&g);
    let v = g.b.json("BootOnce", &req(json!({"token": "b1", "id": id})));
    assert_eq!(v["entry"], json!(format!("thanksos-snap-{id}")));
    let env = crate::bootmenu::esp_env(&r.config()).unwrap();
    assert_eq!(env.get("thanksos_next"), Some(format!("thanksos-snap-{id}").as_str()));
    assert!(r.read(crate::bootmenu::GRUB_CFG).contains(&format!("--id thanksos-snap-{id} ")));
    // "Go back to the current system" clears it.
    g.b.json("BootOnce", &req(json!({"token": "b2", "id": "current"})));
    assert_eq!(crate::bootmenu::esp_env(&r.config()).unwrap().get("thanksos_next"), Some(""));
    // An automation session or a refused password changes nothing.
    crate::bootmenu::esp_boot_once(&r.config(), "thanksos-snap-20200101-000000").unwrap();
    for (answer, gate, want) in crate::testing::refusals() {
        let g2 = rig_with(&r, run.clone(), answer, gate);
        assert_eq!(g2.b.error("BootOnce", &req(json!({"token": "b3", "id": "current"}))), want);
    }
    assert_eq!(crate::bootmenu::esp_env(&r.config()).unwrap().get("thanksos_next"), Some("thanksos-snap-20200101-000000"));
    // BIOS: no ESP block, not supported.
    std::fs::remove_dir_all(r.path("/boot/efi/EFI")).unwrap();
    assert_eq!(g.b.error("BootOnce", &req(json!({"token": "b4", "id": id}))), "NotSupported");
}

#[test]
fn an_instant_restore_needs_a_quiet_package_manager_then_needs_one_restart() {
    let (r, run, top) = bootable("rs-now");
    let g = rig(&r, run.clone());
    let id = create(&g);
    std::fs::write(top.join("@/etc/version"), "broken").unwrap();
    // apt holds its lock: refused, nothing changed, no restore scheduled.
    r.write("/var/lib/dpkg/lock-frontend", "");
    let f = std::fs::OpenOptions::new().read(true).write(true).open(r.path("/var/lib/dpkg/lock-frontend")).unwrap();
    // SAFETY: an all-zero value is valid for this plain C struct.
    let mut fl: libc::flock = unsafe { std::mem::zeroed() };
    fl.l_type = libc::F_WRLCK as libc::c_short;
    use std::os::fd::AsRawFd;
    // SAFETY: a valid descriptor and lock description for the call.
    assert_eq!(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_OFD_SETLK, &mut fl) }, 0);
    assert_eq!(g.b.error("Restore", &req(json!({"token": "n1", "id": id, "when": "now"}))), "Refused");
    assert_eq!(std::fs::read_to_string(top.join("@/etc/version")).unwrap(), "broken");
    drop(f);
    assert_eq!(g.b.error("Restore", &req(json!({"token": "n1", "id": id, "when": "later"}))), "Invalid");
    let v = g.b.json("Restore", &req(json!({"token": "n2", "id": id, "when": "now"})));
    assert_eq!((&v["done"], &v["restart_needed"]), (&json!(true), &json!(true)), "{v}");
    let undo = v["undo_id"].as_str().unwrap();
    assert_eq!(v["undo_label"], json!(format!("@broken-{undo}")));
    assert_eq!(std::fs::read_to_string(top.join("@/etc/version")).unwrap(), "v1");
    assert!(top.join("@/var/lib/thanksos-restore/last-result.json").is_file());
    assert!(!r.path("/var/lib/thanksos-restore/pending.json").exists(), "nothing left for the next start");
    // The copy engine has no instant restore.
    let e = root("rs-now-ext4", EXT4);
    let g = rig(&e, system());
    let id = create(&g);
    assert_eq!(g.b.error("Restore", &req(json!({"token": "n3", "id": id, "when": "now"}))), "Refused");
}

/// While the swap runs, apt's and dpkg's own locks are held: no package run can start in between.
/// A nested-subvolume listing that fails, or a separate /boot, refuses (never "probably fine").
#[test]
fn an_instant_restore_holds_the_package_locks_and_fails_closed() {
    let (r, base, top) = bootable("rs-now-locks");
    let lock = r.path("/var/lib/dpkg/lock-frontend");
    let seen_held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (seen, l) = (seen_held.clone(), lock.clone());
    let run = MockRunner::new(move |t, a| {
        if t == Tool::Btrfs && a.first() == Some(&"subvolume") && a.get(1) == Some(&"snapshot") && !a.contains(&"-r") {
            // The staging snapshot: what another apt would find right now.
            use std::os::fd::AsRawFd;
            let f = std::fs::OpenOptions::new().read(true).write(true).open(&l).unwrap();
            // SAFETY: an all-zero value is valid for this plain C struct.
            let mut fl: libc::flock = unsafe { std::mem::zeroed() };
            fl.l_type = libc::F_WRLCK as libc::c_short;
            // SAFETY: a valid descriptor and lock description for the call.
            let rc = unsafe { libc::fcntl(f.as_raw_fd(), libc::F_OFD_SETLK, &mut fl) };
            seen.store(rc != 0, Ordering::Relaxed);
        }
        base.respond(t, a)
    });
    let g = rig(&r, run);
    let id = create(&g);
    std::fs::write(top.join("@/etc/version"), "broken").unwrap();
    let v = g.b.json("Restore", &req(json!({"token": "n1", "id": id, "when": "now"})));
    assert_eq!(v["done"], true, "{v}");
    assert!(seen_held.load(Ordering::Relaxed), "dpkg's lock was held during the swap");
    // ... and given back afterwards.
    assert!(crate::store::PackageLocks::take(&r.config()).is_ok());
    // The nested subvolumes cannot be listed: refused, nothing changed.
    let (r2, base2, top2) = bootable("rs-now-nested");
    let failing = MockRunner::new(move |t, a| {
        if t == Tool::Btrfs && a.get(1) == Some(&"list") {
            return Ok(Output { ok: false, code: Some(1), stderr: "ERROR: can't access".into(), ..Output::default() });
        }
        base2.respond(t, a)
    });
    let g2 = rig(&r2, failing);
    let id2 = create(&g2);
    std::fs::write(top2.join("@/etc/version"), "broken").unwrap();
    let e = g2.b.error_text("Restore", &req(json!({"token": "n2", "id": id2, "when": "now"})));
    assert!(e.contains("could not be listed"), "{e}");
    assert_eq!(std::fs::read_to_string(top2.join("@/etc/version")).unwrap(), "broken");
    // A separate /boot: only at the next start.
    let r3 = root("rs-now-boot", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 0:20 /@home /home rw - btrfs /dev/sda1 rw\n3 1 8:2 / /boot rw - ext4 /dev/sda2 rw\n");
    let g3 = rig(&r3, system());
    let p = g3.svc.points();
    assert!(g3.svc.instant_ok(&p).err().unwrap().message.contains("separate partition"));
}

/// `keep_identity` of a scheduled restore is in pending.json, so every attempt honours it.
#[test]
fn a_scheduled_restore_keeps_the_callers_identity_choice() {
    let (r, run, _) = bootable("rs-keepid");
    let g = rig(&r, run);
    let id = create(&g);
    r.write("/usr/lib/systemd/system/thanksos-restore-boot.service", "");
    let v = g.b.json("Restore", &req(json!({"token": "k1", "id": id, "when": "next_start", "keep_identity": false})));
    assert_eq!(v["pending"]["keep_identity"], false, "{v}");
    let pending: Value = serde_json::from_str(&r.read("/var/lib/thanksos-restore/pending.json")).unwrap();
    assert_eq!(pending["keep_identity"], false);
}

/// A deleted snapshot never lingers in the boot menu.
#[test]
fn delete_rewrites_the_boot_menu() {
    let (r, run, _) = bootable("rs-del-menu");
    let g = rig(&r, run);
    let id = create(&g);
    assert!(r.read(crate::bootmenu::GRUB_CFG).contains(&format!("--id thanksos-snap-{id} ")), "Create writes the menu");
    g.b.json("Delete", &req(json!({"token": "d1", "ids": [id]})));
    assert!(!r.read(crate::bootmenu::GRUB_CFG).contains(&format!("thanksos-snap-{id}")), "Delete rewrites it");
}
