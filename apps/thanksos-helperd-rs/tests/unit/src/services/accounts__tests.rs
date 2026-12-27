// Tests moved from src/services/accounts.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::polkit::Verdict;
use crate::testing::{fail, ok, snapshot, temp_root, Bench, ClosedGate, MockRunner, OpenGate, TempRoot};
use std::os::unix::fs::PermissionsExt;

const NONE: &[&str] = &[];

/// alice (the caller) and bob are administrators, carol is not, dave is a locked administrator.
fn root(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write(
        "/etc/passwd",
        "root:x:0:0:root:/root:/bin/sh\nalice:x:1000:1000:Alice,,,:/home/alice:/bin/sh\n\
         bob:x:1001:1001:Bob B:/home/bob:/bin/sh\ncarol:x:1002:1002::/home/carol:/bin/sh\n\
         dave:x:1003:1003::/home/dave:/bin/sh\n",
    );
    r.write(
        "/etc/group",
        "root:x:0:\nsudo:x:27:alice,bob,dave\ndocker:x:990:\nalice:x:1000:\nbob:x:1001:\ncarol:x:1002:\n\
         dave:x:1003:\nteam:x:1100:carol\n",
    );
    r.write("/etc/shadow", "root:*:1::\nalice:$y$a:1::\nbob:$y$b:1::\ncarol:$y$c:1::\ndave:!$y$d:1::\n");
    r
}

fn bench(r: &TempRoot, run: Arc<MockRunner>) -> Bench {
    Bench::new(&r.config(), Arc::new(Accounts::new(r.config(), run)))
}

fn quiet() -> Arc<MockRunner> {
    MockRunner::new(|_, _| ok(""))
}

#[test]
fn groups_and_descriptions() {
    let r = root("ac-groups");
    let run = quiet();
    let b = bench(&r, run.clone());
    b.call("CreateGroup", &("makers", "People who make")).unwrap();
    b.call("SetDescription", &("group", "team", "The team")).unwrap();
    b.call("SetDescription", &("user", "carol", "Guest")).unwrap();
    assert_eq!(
        b.json("GetDescriptions", &()),
        json!({"users": {"carol": "Guest"}, "groups": {"makers": "People who make", "team": "The team"}})
    );
    b.call("RenameGroup", &("team", "crew")).unwrap();
    b.call("DeleteGroup", &("team",)).unwrap();
    assert_eq!(b.json("GetDescriptions", &())["groups"]["crew"], "The team");
    assert_eq!(run.lines(), ["GroupAdd -- makers", "GroupMod -n crew -- team", "GroupDel -- team"]);
    // Reading the descriptions asks polkit nothing.
    let asked: Vec<String> = b.auth.asked.lock().unwrap().iter().map(|a| a.0.clone()).collect();
    assert_eq!(asked, [GROUPS, GROUPS, USER_FLAGS, GROUPS, GROUPS]);
}

#[test]
fn privileged_groups_never_use_the_remembered_password() {
    let r = root("ac-tier");
    let groups = r.read("/etc/group");
    r.write("/etc/group", &format!("{groups}video:x:44:\nrender:x:109:\n"));
    let b = bench(&r, quiet());
    b.call("SetMembers", &("docker", &["carol"][..], NONE)).unwrap();
    b.call("SetMembers", &("team", &["bob"][..], NONE)).unwrap();
    let _ = b.call("RenameGroup", &("team", "lxd"));
    let _ = b.call("CreateGroup", &("kvm", ""));
    // Newly added root-equivalent groups (input, kmem, systemd-journal, staff, wheel, incus-admin)
    // and any system group (gid < 1000) require fresh admin authentication.
    for g in ["input", "kmem", "systemd-journal", "staff", "wheel", "incus-admin"] {
        b.call("CreateGroup", &(g, "")).unwrap();
    }
    b.call("SetMembers", &("video", &["carol"][..], NONE)).unwrap();
    b.call("SetMembers", &("render", &["carol"][..], NONE)).unwrap();
    // Another user's primary group (UPG, gid >= 1000 matching /etc/passwd) also requires admin-groups.
    b.call("SetMembers", &("bob", &["carol"][..], NONE)).unwrap();
    let asked: Vec<String> = b.auth.asked.lock().unwrap().iter().map(|a| a.0.clone()).collect();
    assert_eq!(
        asked,
        [
            ADMIN_GROUPS_ACTION,
            GROUPS,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
            ADMIN_GROUPS_ACTION,
        ]
    );
}

#[test]
fn built_in_and_personal_groups_stay() {
    let r = root("ac-builtin");
    let run = quiet();
    let b = bench(&r, run.clone());
    for g in ["sudo", "docker", "root", "alice", "gone"] {
        assert_eq!(b.error("DeleteGroup", &(g,)), "Invalid", "{g}");
        assert_eq!(b.error("RenameGroup", &(g, "other")), "Invalid", "{g}");
    }
    for g in ["team", "carol"] {
        assert_eq!(b.error("CreateGroup", &(g, "")), "Invalid");
    }
    assert_eq!(b.error("RenameGroup", &("team", "bob")), "Invalid");
    assert!(run.lines().is_empty());
}

#[test]
fn the_last_administrator_stays_one() {
    let r = root("ac-last");
    let run = quiet();
    let b = bench(&r, run.clone());
    // dave is locked, so he does not count as the one who is left.
    assert_eq!(b.error("SetMembers", &("sudo", NONE, &["alice", "bob"][..])), "Invalid");
    // Adding someone in the same request does not make up for it: the add could fail.
    assert_eq!(b.error("SetMembers", &("sudo", &["carol"][..], &["alice", "bob"][..])), "Invalid");
    assert_eq!(b.error("SetMembers", &("sudo", &["bob"][..], &["bob"][..])), "Invalid");
    assert!(run.lines().is_empty());
    b.call("SetMembers", &("sudo", NONE, &["bob"][..])).unwrap();
    assert_eq!(run.lines(), ["Gpasswd -d bob sudo"]);
    // Without the password file nobody can be counted: refused, not guessed.
    std::fs::remove_file(r.path("/etc/shadow")).unwrap();
    assert_eq!(b.error("SetMembers", &("sudo", NONE, &["bob"][..])), "Failed");
    assert_eq!(run.lines().len(), 1);
}

#[test]
fn half_done_member_changes_are_taken_back() {
    let r = root("ac-half");
    let run = MockRunner::new(|_, a| if a == ["-a", "bob", "team"] { fail("busy") } else { ok("") });
    let b = bench(&r, run.clone());
    assert_eq!(b.error("SetMembers", &("team", &["alice", "bob"][..], &["carol"][..])), "Failed");
    assert_eq!(
        run.lines(),
        [
            "Gpasswd -d carol team", "Gpasswd -a alice team", "Gpasswd -a bob team",
            "Gpasswd -d alice team", "Gpasswd -a carol team",
        ]
    );
    assert_eq!(b.error("SetMembers", &("carol", NONE, &["carol"][..])), "Invalid");
    assert_eq!(b.error("SetMembers", &("team", &["nobody"][..], NONE)), "Invalid");
    assert_eq!(b.error("SetMembers", &("team", vec!["alice"; 65], NONE)), "Invalid");
}

#[test]
fn expired_passwords_never_lock_out_the_caller_or_the_last_admin() {
    let r = root("ac-expire");
    let run = quiet();
    let b = bench(&r, run.clone());
    assert_eq!(b.error("ExpirePassword", &("alice", true)), "Invalid");
    // The same account under another name is still the caller's.
    let passwd = r.read("/etc/passwd");
    r.write("/etc/passwd", &format!("{passwd}alias:x:1000:1000::/home/alice:/bin/sh\n"));
    assert_eq!(b.error("ExpirePassword", &("alias", true)), "Invalid");
    r.write("/etc/lightdm/lightdm.conf.d/50-x.conf", "[Seat:*]\nautologin-user=bob\n");
    r.write("/etc/lightdm/lightdm.conf", "[LightDM]\nautologin-user=bob\n[SeatDefaults]\nautologin-user = carol\n");
    assert_eq!(b.error("ExpirePassword", &("carol", true)), "Invalid");
    r.write("/etc/shadow", "alice:!x:1::\nbob:$y$b:1::\ncarol:$y$c:1::\ndave:!x:1::\n");
    assert_eq!(b.error("ExpirePassword", &("bob", true)), "Invalid");
    for system in ["root", "gone"] {
        assert_eq!(b.error("ExpirePassword", &(system, true)), "Invalid");
    }
    assert!(run.lines().is_empty());
    b.call("ExpirePassword", &("dave", true)).unwrap();
    b.call("ExpirePassword", &("alice", false)).unwrap();
    assert_eq!(run.lines()[0], "Chage -d 0 -- dave");
    assert!(run.lines()[1].starts_with("Chage -d 2") && run.lines()[1].ends_with(" -- alice"));
    let asked: Vec<String> = b.auth.asked.lock().unwrap().iter().map(|a| a.0.clone()).collect();
    assert!(asked.iter().all(|a| a == EXPIRE_PASSWORD), "{asked:?}");
}

#[test]
fn names_never_become_options_or_paths() {
    let r = root("ac-names");
    let run = quiet();
    let b = bench(&r, run.clone());
    for n in ["", "-r", "a b", "a:b", "../x", "A", "a\n", "1a", &"a".repeat(33)] {
        assert_eq!(b.error("DeleteGroup", &(n,)), "Invalid", "{n:?}");
        assert_eq!(b.error("SetMembers", &("team", &[n][..], NONE)), "Invalid", "{n:?}");
        assert_eq!(b.error("KeepFiles", &(n, "alice")), "Invalid", "{n:?}");
    }
    assert_eq!(b.error("CreateGroup", &("ok", "a\nb")), "Invalid");
    assert_eq!(b.error("SetDescription", &("thing", "carol", "x")), "Invalid");
    assert!(b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
}

#[test]
fn refused_callers_change_nothing() {
    for answer in [Ok(Verdict::Denied), Ok(Verdict::Dismissed), Err("gone".to_string())] {
        let r = root("ac-deny");
        let run = quiet();
        let svc = Arc::new(Accounts::new(r.config(), run.clone()));
        let b = Bench::with(&r.config(), svc, answer.clone(), Arc::new(OpenGate));
        let want = if answer == Ok(Verdict::Dismissed) { "Dismissed" } else { "NotAuthorized" };
        let before = snapshot(&r.path("/etc"));
        assert_eq!(b.error("CreateGroup", &("new", "")), want);
        assert_eq!(b.error("SetMembers", &("sudo", &["carol"][..], NONE)), want);
        assert_eq!(b.error("ExpirePassword", &("carol", true)), want);
        assert_eq!(b.error("KeepFiles", &("carol", "alice")), want);
        assert_eq!(b.error("SetDescription", &("user", "carol", "x")), want);
        assert!(run.lines().is_empty());
        assert_eq!(before, snapshot(&r.path("/etc")));
        assert!(!r.path("/var/lib/thanksos-accounts/descriptions.json").exists());
    }
    let r = root("ac-gate");
    let run = quiet();
    let svc = Arc::new(Accounts::new(r.config(), run.clone()));
    let b = Bench::with(&r.config(), svc, Ok(Verdict::Authorized), Arc::new(ClosedGate));
    assert_eq!(b.error("CreateGroup", &("new", "")), "AutomationSession");
    assert!(b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
}

// ---- keep files: real folders, so every account has the uid of whoever runs the tests ----

fn homes(tag: &str) -> Option<TempRoot> {
    // SAFETY: `getuid` has no preconditions.
    let uid = unsafe { libc::getuid() };
    if !PEOPLE.contains(&uid) {
        return None;
    }
    let r = root(tag);
    // SAFETY: `getgid` has no preconditions.
    let gid = unsafe { libc::getgid() };
    r.write(
        "/etc/passwd",
        &format!("old:x:{uid}:{gid}:Old/User,x:/home/old:/bin/sh\nme:x:{uid}:{gid}::/home/me:/bin/sh\n"),
    );
    r.write("/home/old/docs/a.txt", "hello");
    r.write("/home/old/tool", "#!");
    std::fs::set_permissions(r.path("/home/old/tool"), std::fs::Permissions::from_mode(0o4755)).unwrap();
    r.link("/home/old/link", "/etc/passwd");
    r.write("/home/me/x", "");
    Some(r)
}

/// Stands in for `cp -a SRC/. DST/.`.
fn copier() -> Arc<MockRunner> {
    fn copy(a: &Path, b: &Path) {
        for e in std::fs::read_dir(a).unwrap().flatten() {
            let (t, to) = (e.file_type().unwrap(), b.join(e.file_name()));
            if t.is_dir() {
                std::fs::create_dir(&to).unwrap();
                copy(&e.path(), &to);
            } else if t.is_symlink() {
                std::os::unix::fs::symlink(std::fs::read_link(e.path()).unwrap(), to).unwrap();
            } else if t.is_file() {
                std::fs::copy(e.path(), to).unwrap();
            } else {
                use std::os::unix::ffi::OsStrExt;
                if let Ok(c_to) = std::ffi::CString::new(to.as_os_str().as_bytes()) {
                    // SAFETY: a valid C string for the call.
                    let _ = unsafe { libc::mkfifo(c_to.as_ptr(), 0o600) };
                }
            }
        }
    }
    MockRunner::new(|t, a| {
        assert_eq!((t, &a[..4]), (Tool::Cp, &["-a", "-x", "--no-preserve=ownership", "--"][..]));
        assert!(a[4].starts_with("/proc/self/fd/") && a[5].starts_with("/proc/self/fd/"));
        copy(Path::new(a[4]), Path::new(a[5]));
        ok("")
    })
}

#[test]
fn kept_files_land_on_the_callers_desktop() {
    let Some(r) = homes("ac-keep") else { return };
    let b = bench(&r, copier());
    let keep = || match b.call_as(":1.7", "KeepFiles", &("old", "me")).unwrap().reply {
        Reply::Text(s) => s,
        other => panic!("{other:?}"),
    };
    assert!(keep().ends_with("/home/me/Desktop/Old_User's files"));
    let at = "/home/me/Desktop/Old_User's files";
    assert_eq!(r.read(&format!("{at}/docs/a.txt")), "hello");
    let mode = |p: &str| std::fs::metadata(r.path(p)).unwrap().permissions().mode() & 0o7777;
    assert_eq!((mode(at), mode(&format!("{at}/tool"))), (0o700, 0o755));
    assert!(keep().ends_with("Old_User's files (2)"));
    assert_eq!(std::fs::read_dir(r.path("/home/me/Desktop")).unwrap().count(), 2);
    assert_eq!(r.read("/home/old/docs/a.txt"), "hello");
}

#[test]
fn kept_files_never_follow_links_or_go_to_someone_else() {
    let Some(r) = homes("ac-keeplink") else { return };
    let run = copier();
    let b = bench(&r, run.clone());
    let kind = |u: &str, o: &str| {
        let e = b.call_as(":1.7", "KeepFiles", &(u, o)).unwrap_err();
        e.name().rsplit('.').next().unwrap().to_string()
    };
    assert_eq!(kind("me", "me"), "Invalid");
    assert_eq!(kind("old", "alice"), "Invalid");
    r.write("/elsewhere/x", "");
    r.link("/home/me/Desktop", r.path("/elsewhere").to_str().unwrap());
    assert_eq!(kind("old", "me"), "Invalid");
    std::fs::remove_file(r.path("/home/me/Desktop")).unwrap();
    // A home folder that is a link, or a folder above all homes.
    std::fs::rename(r.path("/home/old"), r.path("/home/real")).unwrap();
    r.link("/home/old", r.path("/elsewhere").to_str().unwrap());
    assert_eq!(kind("old", "me"), "Invalid");
    let passwd = r.read("/etc/passwd");
    for home in ["/", "/home", "/home/../home"] {
        r.write("/etc/passwd", &passwd.replace("/home/old", home));
        assert_eq!(kind("old", "me"), "Invalid", "{home}");
    }
    assert!(run.lines().is_empty());
    assert_eq!(std::fs::read_dir(r.path("/elsewhere")).unwrap().count(), 1);
}

#[test]
fn a_failed_copy_leaves_nothing_behind() {
    let Some(r) = homes("ac-keepfail") else { return };
    // cp fails; then cp says yes but copied nothing.
    for run in [MockRunner::new(|_, _| fail("disk error")), quiet()] {
        let b = bench(&r, run);
        assert!(b.call_as(":1.7", "KeepFiles", &("old", "me")).is_err());
        assert_eq!(std::fs::read_dir(r.path("/home/me/Desktop")).unwrap().count(), 0);
    }
}

#[test]
fn keep_files_blocks_running_processes_skips_fifos_and_guards_new_privileged_groups() {
    let r_priv = root("ac-priv-new");
    r_priv.write(
        "/etc/group",
        "sudo:x:27:alice\nplugdev:x:46:\nnopasswdlogin:x:1001:\ntty:x:1002:\nvideo:x:1003:\nlpadmin:x:1004:\n",
    );
    let b_priv = bench(&r_priv, quiet());
    for g in ["nopasswdlogin", "tty", "video", "lpadmin"] {
        b_priv.call("SetMembers", &(g, vec!["bob"], Vec::<&str>::new())).unwrap();
        assert_eq!(
            b_priv.auth.asked.lock().unwrap().pop().unwrap().0,
            ADMIN_GROUPS_ACTION,
            "group {g} must ask admin-groups action"
        );
    }

    let Some(r) = homes("ac-proc-fifo") else { return };
    // Special FIFO inside source home is stripped during copy and never chown'd or counted.
    let fifo = r.path("/home/old/pipe.fifo");
    let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: a valid C string for the call.
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
    let b = bench(&r, copier());
    b.call_as(":1.7", "KeepFiles", &("old", "me")).unwrap();
    let copied = r.path("/home/me/Desktop/Old_User's files");
    assert!(copied.join("docs/a.txt").is_file());
    assert!(std::fs::symlink_metadata(copied.join("pipe.fifo")).is_err(), "FIFO must be dropped");

    // Running process matching target UID stops KeepFiles.
    // SAFETY: `getuid` has no preconditions.
    let uid = unsafe { libc::getuid() };
    r.write("/proc/4242/status", &format!("Name:\tsh\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"));
    assert_eq!(b.call_as(":1.7", "KeepFiles", &("old", "me")).unwrap_err().name().rsplit('.').next().unwrap(), "Invalid");
}

#[test]
fn autologin_user_prefers_thanksos_dm_conf_over_lightdm() {
    let r = root("ac-thanksosdm");
    r.write("/etc/lightdm/lightdm.conf", "[SeatDefaults]\nautologin-user=alice\n");
    assert_eq!(autologin_user(&r.config()), "alice");
    r.write("/etc/thanksos-dm/thanksos-dm.conf", "[Seat:*]\nautologin-user=bob\n");
    assert_eq!(autologin_user(&r.config()), "bob");
    r.write("/etc/thanksos-dm/thanksos-dm.conf.d/90-local.conf", "[Seat:*]\nautologin-user=carol\n");
    assert_eq!(autologin_user(&r.config()), "carol");
}
