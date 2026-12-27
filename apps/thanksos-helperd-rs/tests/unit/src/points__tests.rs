// Tests moved from src/points.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{ok, temp_root, MockRunner};

#[test]
fn ids_and_tokens_are_never_paths() {
    assert!(is_id("20260131-235958") && is_id("20260131-235958-2") && is_id("20260131-235958-999"));
    for no in ["", "..", "20260131", "20260131-235958-", "20260131-235958-1000", "20260131-23595a", "20260131-235958/..", "20260131-235958-1-1", "20260131-235958\n"] {
        assert!(!is_id(no), "{no:?}");
    }
    assert!(is_token("a-B_1.x") && !is_token("") && !is_token("a/b") && !is_token(&"a".repeat(65)));
    assert_eq!(clean_description(&json!(" a\n\tb  c ")).unwrap(), "a b c");
    assert!(clean_description(&json!("\n")).is_err() && clean_description(&json!(5)).is_err());
}

#[test]
fn settings_are_checked_and_merged() {
    let r = temp_root("pt-set");
    let cfg = r.config();
    for bad in [
        json!({}), json!([]), json!({"other": 1}), json!({"enabled": 1}), json!({"keep_count": 0}),
        json!({"keep_count": 1.5}), json!({"schedule": "hourly"}), json!({"extra_excludes": "x"}),
        json!({"extra_excludes": ["rel"]}), json!({"extra_excludes": ["/a/../b"]}),
        json!({"extra_excludes": ["/a*"]}), json!({"extra_excludes": ["/etc/"]}), json!({"extra_excludes": ["/"]}),
        json!({"extra_excludes": ["/etc/sudoers.d"]}), json!({"extra_excludes": ["/etc/polkit-1"]}),
        json!({"extra_excludes": ["/etc/systemd/system"]}), json!({"extra_excludes": ["/etc//sudoers.d"]}),
        json!({"extra_excludes": ["/boot/grub"]}), json!({"extra_excludes": ["/var/lib/dpkg/status"]}),
    ] {
        assert!(check_settings(&bad).is_err(), "{bad}");
    }
    assert_eq!(load_settings(&cfg)["enabled"], false);
    let c = check_settings(&json!({"enabled": true, "extra_excludes": ["/opt/big/"]})).unwrap();
    save_settings(&cfg, &c).unwrap();
    let now = load_settings(&cfg);
    assert_eq!((&now["enabled"], &now["extra_excludes"], &now["keep_count"]), (&json!(true), &json!(["/opt/big"]), &json!(10)));
    // A broken file switches protection off rather than guessing.
    r.write(CONF, "{\"enabled\": \"yes\"}");
    assert_eq!(load_settings(&cfg)["enabled"], false);
    assert!(load_settings(&cfg).contains_key("error"));
}

#[test]
fn the_job_lock_is_exclusive() {
    let r = temp_root("pt-lock");
    let one = JobLock::take(&r.config(), Duration::ZERO).unwrap();
    assert_eq!(JobLock::take(&r.config(), Duration::ZERO).err().unwrap().kind, ErrorKind::Busy);
    drop(one);
    assert!(JobLock::take(&r.config(), Duration::ZERO).is_ok());
}

#[test]
fn the_snapshot_folder_is_closed_and_never_a_link() {
    let r = temp_root("pt-dir");
    let p = Points::new(&r.config(), MockRunner::new(|_, _| ok("")), Arc::new(|| Ok((0, 0))));
    let dir = r.path(SNAPSHOTS);
    let mode = || fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    p.private_dir(&dir).unwrap();
    assert_eq!(mode(), 0o700);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    p.private_dir(&dir).unwrap();
    assert_eq!(mode(), 0o700);
    fs::remove_dir(&dir).unwrap();
    r.write("/elsewhere/x", "");
    r.link(SNAPSHOTS, r.path("/elsewhere").to_str().unwrap());
    assert!(p.private_dir(&dir).is_err());
}

#[test]
fn output_of_the_copy_program() {
    assert_eq!(percent("  1,234,567  42%  10.00MB/s    0:00:01 (xfr#1, to-chk=0/1)"), Some(42));
    assert_eq!(percent("nothing"), None);
    assert_eq!(stat_line("Number of files: 1,234 (reg: 1)"), Some(("files", 1234)));
    assert_eq!(stat_line("Total transferred file size: 5 bytes"), Some(("new_bytes", 5)));
}

#[test]
fn tables_name_their_drives() {
    assert_eq!(device_tag("UUID=AB-1"), Some(("uuid", "ab-1".into())));
    assert_eq!(device_tag("/dev/disk/by-label/My\\040Disk"), Some(("label", "My Disk".into())));
    assert_eq!(device_tag("/dev/sda1"), None);
    assert_eq!(table_entry("UUID=1 none swap sw 0 0", true), Some(("swap".into(), "UUID=1".into(), true)));
    assert!(!table_entry("UUID=1 /d ext4 rw,nofail 0 0", true).unwrap().2);
    assert_eq!(table_entry("root UUID=1 none luks", false).unwrap().0, "root");
    assert_eq!(table_entry("# x y z w", true), None);
}

#[test]
fn btrfs_delete_requires_subvolume_inode_256_and_skips_failing_prune() {
    let r = temp_root("pt-ino");
    let run = MockRunner::new(|_, _| ok(""));
    let p = Points::new(&r.config(), run.clone(), Arc::new(|| Ok((200 * GB, 100 * GB))));
    let plain = r.path("/var/lib/thanksos-restore/snapshots/plain-dir");
    fs::create_dir_all(&plain).unwrap();
    assert!(p.delete_subvolume_checked(&plain, true).unwrap_err().message.contains("256"));
    let link = r.path("/var/lib/thanksos-restore/snapshots/sym");
    std::os::unix::fs::symlink(&plain, &link).unwrap();
    assert!(p.delete_subvolume_checked(&link, false).unwrap_err().message.contains("non-directory"));
    assert!(run.lines().is_empty());

    // When deleting the oldest candidate fails during prune, prune skips it and continues to the next one.
    let r2 = temp_root("pt-prune-skip");
    r2.write(
        "/proc/1/mountinfo",
        "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 0:20 /@home /home rw - btrfs /dev/sda1 rw\n",
    );
    r2.write("/etc/thanksos-restore/restore.json", "{\"enabled\": true, \"keep_count\": 2, \"max_age_days\": 0}");
    for f in ["etc/fstab", "usr/bin/x", "var/lib/dpkg/status"] {
        r2.write(&format!("/run/thanksos-restore/top/@/{f}"), "");
        r2.write(&format!("/{f}"), "");
    }
    let fail_id = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let fail_id_cb = fail_id.clone();
    let run2 = MockRunner::new(move |t, a| match (t, a.first().copied()) {
        (Tool::Btrfs, Some("subvolume")) if a[1] == "snapshot" => {
            fs::create_dir_all(a[a.len() - 1]).unwrap();
            ok("")
        }
        (Tool::Btrfs, Some("subvolume")) if a[1] == "delete" => {
            let locked = fail_id_cb.lock().unwrap();
            if !locked.is_empty() && a.last().is_some_and(|p| p.contains(&format!("/{locked}/"))) {
                return crate::testing::fail("subvolume busy");
            }
            let _ = fs::remove_dir_all(a[a.len() - 1]);
            ok("")
        }
        _ => ok(""),
    });
    let p2 = Points::new(&r2.config(), run2, Arc::new(|| Ok((200 * GB, 100 * GB))));
    let a = p2.create("A", "Install", false, &|_, _, _| {}, &|| false).unwrap()["id"].as_str().unwrap().to_string();
    let b = p2.create("B", "Update", false, &|_, _, _| {}, &|| false).unwrap()["id"].as_str().unwrap().to_string();
    let mut ma = p2.get(&a).unwrap();
    ma["time"] = json!(1.0);
    write_json(&p2.state(&format!("points/{a}/point.json")), &ma, 0o644).unwrap();
    let mut mb = p2.get(&b).unwrap();
    mb["time"] = json!(2.0);
    write_json(&p2.state(&format!("points/{b}/point.json")), &mb, 0o644).unwrap();
    *fail_id.lock().unwrap() = a.clone();
    let c = p2.create("C", "Manual", false, &|_, _, _| {}, &|| false).unwrap()["id"].as_str().unwrap().to_string();
    let ids: Vec<String> = p2.all().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, [a, c], "failing delete on a is skipped so b is pruned instead");
}
