// Tests moved from src/trial.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::testing::temp_root;
    use std::os::unix::fs::MetadataExt;
    use std::sync::Mutex;

/// Copy a file or folder tree, keeping mode and (when allowed) owner; links stay links.
pub(super) fn copy_keep(from: &Path, to: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(from)?;
    if let Some(p) = to.parent() {
        fs::create_dir_all(p)?;
    }
    if m.file_type().is_symlink() {
        let _ = fs::remove_file(to);
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
    } else if m.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_keep(&e.path(), &to.join(e.file_name()))?;
        }
        fs::set_permissions(to, fs::Permissions::from_mode(m.mode() & 0o7777))?;
    } else if m.is_file() {
        fs::copy(from, to)?;
        fs::set_permissions(to, fs::Permissions::from_mode(m.mode() & 0o7777))?;
    } else {
        return Ok(());
    }
    let _ = std::os::unix::fs::lchown(to, Some(m.uid()), Some(m.gid()));
    Ok(())
}


    /// Moves are renames, the top level is a fixture folder, everything is recorded.
    struct Mock {
        calls: Mutex<Vec<String>>,
        top_fixture: PathBuf,
        ro: bool,
        fail_overlay: bool,
    }

    impl Mounter for Mock {
        fn mount(&self, src: &str, target: &Path, fstype: Option<&str>, flags: libc::c_ulong, data: &str) -> io::Result<()> {
            self.calls.lock().unwrap().push(format!("mount {src} {} {fstype:?} {flags:#x} {data}", target.display()));
            if flags & libc::MS_MOVE != 0 {
                fs::remove_dir(target)?;
                fs::rename(src, target)?;
                fs::create_dir(src)?;
            } else if data == "subvolid=5" {
                copy_keep(&self.top_fixture, target)?;
            } else if fstype == Some("overlay") && self.fail_overlay {
                return Err(io::Error::other("overlay not supported"));
            }
            Ok(())
        }
        fn umount(&self, target: &Path) -> io::Result<()> {
            self.calls.lock().unwrap().push(format!("umount {}", target.display()));
            Ok(())
        }
        fn root_facts(&self, _: &Path) -> io::Result<(bool, bool, u64, String)> {
            Ok((true, self.ro, 312, "uuid-312".into()))
        }
    }

    const CMD: &str = "root=UUID=5f0c-aa rootflags=subvol=@snapshots/20261209-211400/snapshot ro thanksos.snapshot=20261209-211400 thanksos.snapshot.mode=trial quiet";

    #[test]
    fn the_command_line_must_name_exactly_that_snapshot() {
        let r = parse_cmdline(CMD).unwrap();
        assert_eq!((r.id.as_str(), r.mode.as_str(), r.subvol.as_str()), ("20261209-211400", "trial", "@snapshots/20261209-211400/snapshot"));
        assert!(parse_cmdline(&CMD.replace("subvol=@snapshots/20261209-211400/snapshot", "subvol=@")).is_err());
        assert!(parse_cmdline(&CMD.replace("subvol=@snapshots/20261209-211400", "subvol=@snapshots/20261209-211401")).is_err());
        assert!(parse_cmdline(&CMD.replace("thanksos.snapshot=20261209-211400", "thanksos.snapshot=../../x")).is_err());
        assert!(parse_cmdline(&CMD.replace("mode=trial", "mode=wipe")).is_err());
        assert_eq!(parse_cmdline(&CMD.replace("rootflags=subvol=@snapshots/20261209-211400/snapshot", "rootflags=compress=zstd,subvol=/@restore/20261209-211400")).unwrap().subvol, "@restore/20261209-211400");
    }

    #[test]
    fn the_trial_fstab_never_lets_a_trial_change_shared_data() {
        let t = "UUID=a / btrfs defaults,subvol=@ 0 0\n\
                 UUID=a /home btrfs rw,subvol=@home,compress=zstd 0 0\n\
                 UUID=a /var/log btrfs subvol=@var_log 0 0\n\
                 # UUID=x / ext4\n\
                 UUID=e /boot/efi vfat umask=0077 0 2\n\
                 UUID=a /.snapshots btrfs subvol=@snapshots 0 0\n\
                 /swap.img none swap sw 0 0\n\
                 nas:/share /mnt/nas nfs rw,_netdev 0 0\n";
        let (f, shared) = trial_fstab(t);
        let rows: Vec<Vec<&str>> = f.lines().filter(|l| !l.starts_with('#')).map(|l| l.split_whitespace().collect()).collect();
        let at = |point: &str| rows.iter().find(|r| r[1] == point).cloned();
        // The root line is gone.
        assert!(at("/").is_none());
        // /home and /var/log: the real data read-only below /run, a memory layer on top.
        assert_eq!(shared, [Shared { n: 0, point: "/home".into() }, Shared { n: 1, point: "/var/log".into() }]);
        let home_lower = at("/run/thanksos-snap/shared/0").unwrap();
        assert_eq!(home_lower[3], "subvol=@home,compress=zstd,ro");
        let home = at("/home").unwrap();
        assert_eq!(home[2], "overlay");
        assert!(home[3].contains("lowerdir=/run/thanksos-snap/shared/0,upperdir=/run/thanksos-snap/rw/shared/0/upper"));
        assert!(home[3].contains("x-systemd.requires-mounts-for=/run/thanksos-snap/shared/0"));
        // Nothing writable reaches the real /home: no rw line for its device at all.
        assert!(!rows.iter().any(|r| r[0] == "UUID=a" && r[3].split(',').any(|o| o == "rw")));
        // Recovery mounts and swap stay; a network mount is read-only.
        assert_eq!(at("/boot/efi").unwrap()[3], "umask=0077");
        assert_eq!(at("/.snapshots").unwrap()[3], "subvol=@snapshots");
        assert!(at("none").is_some());
        assert_eq!(at("/mnt/nas").unwrap()[3], "_netdev,ro");
        assert!(f.contains("# UUID=x / ext4"));
    }

    /// Identity is copied below descriptors: a link anywhere on the way (in today's system) is never
    /// followed, the accounts are all or nothing, and folders made in the memory layer carry the
    /// snapshot's owner and mode.
    #[test]
    fn identity_copies_are_confined_and_checked() {
        let r = temp_root("trial-confined");
        let (today, lower, upper) = (r.path("/today"), r.path("/lower"), r.path("/upper"));
        for d in [&today, &lower, &upper] {
            fs::create_dir_all(d).unwrap();
        }
        r.write("/today/etc/passwd", "u:x:1000:1000::/home/u:/bin/bash\n");
        r.write("/today/etc/shadow", "u:NEW:2::::::\n");
        fs::set_permissions(today.join("etc/shadow"), fs::Permissions::from_mode(0o640)).unwrap();
        r.write("/today/var/lib/AccountsService/users/u", "[User]\n");
        r.write("/lower/var/lib/AccountsService/users/u", "[User]\nold\n");
        fs::set_permissions(lower.join("var/lib"), fs::Permissions::from_mode(0o751)).unwrap();
        // The pairing folder of today's system is a link to somewhere else: never followed.
        r.write("/elsewhere/secret", "x");
        fs::create_dir_all(today.join("var/lib")).unwrap();
        std::os::unix::fs::symlink(r.path("/elsewhere"), today.join("var/lib/bluetooth")).unwrap();
        let (t, l, u) = (Dir::open(&today).unwrap(), Dir::open(&lower).unwrap(), Dir::open(&upper).unwrap());
        let (ok, failed) = copy_identity(&t, &l, &u);
        assert!(ok.contains(&"/etc/passwd") && ok.contains(&"/etc/shadow") && ok.contains(&"/var/lib/AccountsService"), "{ok:?} {failed:?}");
        assert_eq!(fs::metadata(upper.join("etc/shadow")).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::metadata(upper.join("var/lib")).unwrap().permissions().mode() & 0o777, 0o751, "the snapshot's mode, not 0755");
        // The link itself is copied as a link (pointing where it pointed), nothing behind it is read.
        let b = upper.join("var/lib/bluetooth");
        assert!(fs::symlink_metadata(&b).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&b).unwrap(), r.path("/elsewhere"));
        assert!(!r.path("/upper/elsewhere").exists());
        // An ancestor that is a link: the copy is refused, nothing is written through it.
        let (today2, upper2) = (r.path("/today2"), r.path("/upper2"));
        fs::create_dir_all(&upper2).unwrap();
        fs::create_dir_all(&today2).unwrap();
        r.write("/real-etc/shadow", "evil");
        std::os::unix::fs::symlink(r.path("/real-etc"), today2.join("etc")).unwrap();
        r.write("/today2/etc-ok/passwd", "");
        let (t2, u2) = (Dir::open(&today2).unwrap(), Dir::open(&upper2).unwrap());
        assert!(u2.copy_confined_from(&t2, "etc/shadow").is_err());
        assert!(!upper2.join("etc/shadow").exists());
        // The accounts are all or nothing: a shadow that cannot be read drops passwd too.
        let (today3, upper3) = (r.path("/today3"), r.path("/upper3"));
        fs::create_dir_all(&upper3).unwrap();
        r.write("/today3/etc/passwd", "u");
        std::os::unix::fs::symlink("/nonexistent", today3.join("etc/group")).unwrap();
        r.write("/today3/etc/shadow", "s");
        fs::set_permissions(today3.join("etc/shadow"), fs::Permissions::from_mode(0o000)).unwrap();
        let (t3, u3) = (Dir::open(&today3).unwrap(), Dir::open(&upper3).unwrap());
        let (ok3, failed3) = copy_identity(&t3, &l, &u3);
        // SAFETY: `geteuid` has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            assert!(!ok3.iter().any(|f| ACCOUNTS.contains(f)), "{ok3:?}");
            assert!(!upper3.join("etc/passwd").exists());
            assert!(failed3.iter().any(|f| f.contains("all or nothing")));
        }
        fs::set_permissions(today3.join("etc/shadow"), fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn rig(tag: &str, ro: bool, fail_overlay: bool) -> (crate::testing::TempRoot, Mock, PathBuf) {
        let r = temp_root(tag);
        let rootmnt = r.path("/root");
        fs::create_dir_all(rootmnt.join("etc/thanksos-restore")).unwrap();
        fs::write(rootmnt.join("etc/fstab"), "UUID=a / btrfs defaults,subvol=@ 0 0\nUUID=a /home btrfs subvol=@home 0 0\n").unwrap();
        fs::write(rootmnt.join("etc/shadow"), "u:OLD:1::::::\n").unwrap();
        r.write("/proc/mounts", &format!("/dev/sda2 {} btrfs ro,subvol=/@snapshots/20261209-211400/snapshot 0 0\n", rootmnt.display()));
        let top = r.path("/fixture-top");
        fs::create_dir_all(top.join("@/etc")).unwrap();
        fs::write(top.join("@/etc/shadow"), "u:TODAY:2::::::\n").unwrap();
        fs::set_permissions(top.join("@/etc/shadow"), fs::Permissions::from_mode(0o640)).unwrap();
        (r, Mock { calls: Mutex::default(), top_fixture: top, ro, fail_overlay }, rootmnt)
    }

    #[test]
    fn a_trial_is_an_overlay_with_todays_accounts() {
        let (r, m, rootmnt) = rig("trial-ok", true, false);
        let a = overlay(&r.config(), &rootmnt, &m, CMD).unwrap();
        assert_eq!((&a["id"], &a["mode"], &a["device"], &a["treeid"]), (&json!("20261209-211400"), &json!("trial"), &json!("/dev/sda2"), &json!(312)));
        let run = r.path(RUN_DIR);
        let upper = run.join("rw/upper");
        assert!(!fs::read_to_string(upper.join("etc/fstab")).unwrap().contains("subvol=@ 0 0\n"));
        assert_eq!(fs::read_to_string(upper.join("etc/shadow")).unwrap(), "u:TODAY:2::::::\n");
        assert_eq!(fs::metadata(upper.join("etc/shadow")).unwrap().permissions().mode() & 0o777, 0o640);
        // The snapshot itself is untouched (it is the read-only lower layer).
        assert_eq!(fs::read_to_string(run.join("lower/etc/shadow")).unwrap(), "u:OLD:1::::::\n");
        let calls = m.calls.lock().unwrap().join("\n");
        assert!(calls.contains("tmpfs") && calls.contains("mode=0755,size=25%"));
        assert!(calls.contains(&format!("lowerdir={},upperdir={},workdir={},redirect_dir=off,index=off,metacopy=off", run.join("lower").display(), upper.display(), run.join("rw/work").display())));
        assert!(calls.contains(&format!("umount {}", run.join("top").display())), "the top level is unmounted again");
        let saved: Value = serde_json::from_str(&fs::read_to_string(run.join("active.json")).unwrap()).unwrap();
        assert_eq!(saved["id"], "20261209-211400");
        assert_eq!(fs::metadata(&run).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn keep_identity_off_leaves_the_snapshot_accounts() {
        let (r, m, rootmnt) = rig("trial-noid", true, false);
        fs::write(rootmnt.join("etc/thanksos-restore/restore.json"), r#"{"keep_identity": false}"#).unwrap();
        overlay(&r.config(), &rootmnt, &m, CMD).unwrap();
        assert!(!r.path(RUN_DIR).join("rw/upper/etc/shadow").exists());
    }

    #[test]
    fn a_writable_root_or_a_failed_overlay_is_an_error_and_fallback_mounts_at() {
        let (r, m, rootmnt) = rig("trial-rw", false, false);
        assert!(overlay(&r.config(), &rootmnt, &m, CMD).unwrap_err().contains("read-only"));
        let (r, m, rootmnt) = rig("trial-fail", true, true);
        let why = overlay(&r.config(), &rootmnt, &m, CMD).unwrap_err();
        let f = fallback(&r.config(), &rootmnt, &m, CMD, &why).unwrap();
        assert!(f["why"].as_str().unwrap().contains("overlay"));
        let calls = m.calls.lock().unwrap().join("\n");
        assert!(calls.contains(&format!("mount /dev/disk/by-uuid/5f0c-aa {} Some(\"btrfs\") 0x1 subvol=@", rootmnt.display())), "{calls}");
        assert!(r.path(RUN_DIR).join("failed.json").is_file());
        assert!(!r.path(RUN_DIR).join("active.json").exists());
        assert!(fallback(&r.config(), &rootmnt, &m, "root=$(x)", "x").is_err());
    }
