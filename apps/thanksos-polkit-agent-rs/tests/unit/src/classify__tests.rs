// Tests moved from src/classify.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_destructive_classification() {
    let empty = HashMap::new();
    assert!(is_destructive("org.freedesktop.udisks2.modify-device", "", &empty));
    assert!(is_destructive("org.freedesktop.udisks2.filesystem-mount-system", "", &empty));
    assert!(is_destructive("io.github.thanksos.diskmgmt.format", "", &empty));
    assert!(is_destructive("io.github.thanksos.restore.apply", "", &empty));
    assert!(is_destructive("io.github.thanksos.devmgr.disable", "", &empty));
    assert!(is_destructive("io.github.thanksos.sysprop.grub-update", "", &empty));
    assert!(!is_destructive(
        "org.freedesktop.packagekit.package-install",
        "Install software",
        &empty
    ));
    assert!(!is_destructive(
        "io.github.thanksos.firewall.enable",
        "Turn on firewall",
        &empty
    ));

    let mut det = HashMap::new();
    det.insert("polkit.message".into(), "Wipe disk /dev/sdb".into());
    assert!(is_destructive("io.github.thanksos.helper.run", "", &det));
}

#[test]
fn test_friendly_app_name_and_env_unwrap() {
    let _lk = crate::test_locale_guard("en");
    let empty = HashMap::new();
    assert_eq!(
        friendly_app_name("io.github.thanksos.diskmgmt.format", &empty),
        "Disk Management"
    );
    assert_eq!(friendly_app_name("io.github.thanksos.install.run", &empty), "System Helper");
    // A new component without a title still gets a readable name.
    assert_eq!(friendly_app_name("io.github.thanksos.new-part.run", &empty), "THANKSOS New Part");
    let mut fake = HashMap::new();
    fake.insert("polkit.app_name".into(), "Something else".into());
    assert_eq!(friendly_app_name("io.github.thanksos.install.run", &fake), "System Helper");
    let mut det = HashMap::new();
    det.insert("program".into(), "/usr/bin/thanksos-settings".into());
    assert_eq!(friendly_app_name("org.example.tool.run", &det), "thanksos-settings");

    let mut env_det = HashMap::new();
    env_det.insert("program".into(), "/usr/bin/env".into());
    env_det.insert(
        "command-line".into(),
        "/usr/bin/env FOO=bar -u BAZ /tmp/custom-tool --flag".into(),
    );
    // Non-system binary path must NOT be shortened to basename and must trigger amber warning.
    assert_eq!(
        friendly_app_name_checked("org.freedesktop.policykit.exec", &env_det),
        ("/tmp/custom-tool".to_string(), true)
    );

    // Trusted system binary under /usr/bin/ may shorten without amber warning.
    let mut sys_env_det = HashMap::new();
    sys_env_det.insert("program".into(), "/usr/bin/env".into());
    sys_env_det.insert(
        "command-line".into(),
        "/usr/bin/env FOO=bar /usr/bin/apt-get upgrade".into(),
    );
    assert_eq!(
        friendly_app_name_checked("org.freedesktop.policykit.exec", &sys_env_det),
        ("apt-get".to_string(), false)
    );

    // env -S / --split-string must parse the payload and set amber_warning=true, never decoy.
    let mut split_det = HashMap::new();
    split_det.insert("program".into(), "/usr/bin/env".into());
    split_det.insert(
        "command-line".into(),
        "/usr/bin/env -S '/bin/sh -c evil' /usr/bin/thanksos-settings".into(),
    );
    assert_eq!(
        friendly_app_name_checked("org.freedesktop.policykit.exec", &split_det),
        ("/bin/sh".to_string(), true)
    );

    // raw_message is always preserved alongside polkit.message.
    let mut msg_det = HashMap::new();
    msg_det.insert("polkit.message".into(), "Install harmless theme".into());
    let (p, s) = primary_and_secondary_message(
        "Authentication is required to run /bin/sh as root",
        &msg_det,
    );
    assert_eq!(p, "Authentication is required to run /bin/sh as root");
    assert_eq!(s.as_deref(), Some("Install harmless theme"));
}

#[test]
fn test_requester_line_names_the_app_behind_a_bus_tool() {
    let _lk = crate::test_locale_guard("en");
    let req = |exe: &str| RequesterInfo {
        pid: Some(4242),
        exe: exe.into(),
        comm: "x".into(),
        ..Default::default()
    };
    let line = |action: &str, exe: &str| requester_card_line(action, &req(exe)).unwrap();
    let install = "io.github.thanksos.install.run";
    assert_eq!(
        line(install, "/usr/bin/gdbus"),
        "Requested by: System Helper (via gdbus, PID 4242) — /usr/bin/gdbus"
    );
    assert_eq!(
        line(install, "/usr/bin/gdbus (deleted)"),
        "Requested by: System Helper (via gdbus, PID 4242) — /usr/bin/gdbus (deleted)"
    );
    assert_eq!(
        line(install, "/usr/bin/busctl"),
        "Requested by: System Helper (via busctl, PID 4242) — /usr/bin/busctl"
    );
    // Multicall binary also shows the real exe path.
    assert_eq!(
        line(install, "/usr/bin/thanksos-shell-bin"),
        "Requested by: x (/usr/bin/thanksos-shell-bin, PID 4242)"
    );
    // Nothing else may hide behind the title.
    assert_eq!(line(install, "/tmp/gdbus"), "Requested by: /tmp/gdbus (PID 4242)");
    assert_eq!(
        line("org.freedesktop.systemd1.manage-units", "/usr/bin/gdbus"),
        "Requested by: /usr/bin/gdbus (PID 4242)"
    );
    // Unverified / exited requester is flagged.
    let exited = RequesterInfo {
        pid: Some(9876),
        unverified: true,
        ..Default::default()
    };
    assert_eq!(
        requester_card_line(install, &exited).unwrap(),
        "Requested by: PID 9876 (could not be verified)"
    );
    let (rows, _) = format_details(install, &HashMap::new(), &req("/usr/bin/gdbus"));
    assert!(rows.contains(&("Requester".into(), "/usr/bin/gdbus (PID 4242)".into())));
}

#[test]
fn test_resolve_requester_and_bad_pids() {
    let self_pid = std::process::id();
    let self_st = proc_stat_start_time(&Path::new("/proc").join(self_pid.to_string())).unwrap();

    // Matching PID + start-time is verified.
    let mut det = HashMap::new();
    det.insert("polkit.subject-pid".into(), self_pid.to_string());
    det.insert("polkit.subject-start-time".into(), self_st.to_string());
    det.insert("command_line".into(), "/usr/bin/env /bin/true".into());
    let r = resolve_requester(&det, Path::new("/proc"));
    assert_eq!(r.pid, Some(self_pid));
    assert!(!r.exe.is_empty());
    assert!(!r.unverified);
    assert_eq!(r.command_line, "/usr/bin/env /bin/true");

    // PID without start-time must be marked unverified (PID-reuse risk).
    let mut no_st = HashMap::new();
    no_st.insert("polkit.subject-pid".into(), self_pid.to_string());
    let r_no_st = resolve_requester(&no_st, Path::new("/proc"));
    assert_eq!(r_no_st.pid, Some(self_pid));
    assert!(r_no_st.unverified);

    let mut exited_det = HashMap::new();
    exited_det.insert("polkit.subject-pid".into(), "999999999".into());
    let exited_req = resolve_requester(&exited_det, Path::new("/proc"));
    assert!(exited_req.unverified);

    let mut mismatch_det = HashMap::new();
    mismatch_det.insert("polkit.subject-pid".into(), std::process::id().to_string());
    mismatch_det.insert("polkit.subject-start-time".into(), "1".into());
    let mismatch_req = resolve_requester(&mismatch_det, Path::new("/proc"));
    assert!(mismatch_req.unverified);
    assert!(mismatch_req.exe.is_empty());

    for bad in ["²", "١٢٣", "-5", "0", "abc"] {
        let mut bd = HashMap::new();
        bd.insert("polkit.subject-pid".into(), bad.into());
        let br = resolve_requester(&bd, Path::new("/proc"));
        assert_eq!(br.pid, None);
        assert!(br.exe.is_empty());
        assert!(br.unverified);
    }
}

#[test]
fn test_app_supplied_pid_keys_never_verify_the_requester() {
    let self_pid = std::process::id();
    let self_st = proc_stat_start_time(&Path::new("/proc").join(self_pid.to_string())).unwrap();

    // App keys alone (even with the real start time) stay an unverified claim, unresolved.
    let mut det = HashMap::new();
    det.insert("thanksos.caller.pid".into(), self_pid.to_string());
    det.insert("thanksos.caller.start_time".into(), self_st.to_string());
    let r = resolve_requester(&det, Path::new("/proc"));
    assert_eq!(r.pid, None);
    assert_eq!(r.claimed_pid, Some(self_pid));
    assert!(r.exe.is_empty() && r.comm.is_empty());
    assert!(r.unverified);
    for key in [
        "requester-pid",
        "requester_pid",
        "polkit.requester-pid",
        "pid",
    ] {
        let mut d = HashMap::new();
        d.insert(key.to_string(), self_pid.to_string());
        let r = resolve_requester(&d, Path::new("/proc"));
        assert_eq!(
            (r.pid, r.claimed_pid, r.unverified),
            (None, Some(self_pid), true),
            "{key}"
        );
        assert!(r.exe.is_empty());
    }

    // An app PID never overrides the authority PID.
    let mut both = HashMap::new();
    both.insert("polkit.subject-pid".into(), "1".into());
    both.insert("thanksos.caller.pid".into(), self_pid.to_string());
    both.insert("thanksos.caller.start_time".into(), self_st.to_string());
    let r = resolve_requester(&both, Path::new("/proc"));
    assert_eq!(r.pid, Some(1));
    assert_eq!(r.claimed_pid, Some(self_pid));

    // The authority PID with only an app-supplied start time is still unverified.
    let mut app_st = HashMap::new();
    app_st.insert("polkit.subject-pid".into(), self_pid.to_string());
    app_st.insert("thanksos.caller.pid".into(), self_pid.to_string());
    app_st.insert("thanksos.caller.start_time".into(), self_st.to_string());
    app_st.insert("start-time".into(), self_st.to_string());
    let r = resolve_requester(&app_st, Path::new("/proc"));
    assert_eq!((r.pid, r.claimed_pid), (Some(self_pid), None));
    assert!(r.unverified);

    // The start time only counts with its own PID key: caller start time + subject PID is not
    // a pair.
    let mut crossed = HashMap::new();
    crossed.insert("polkit.subject-pid".into(), self_pid.to_string());
    crossed.insert("polkit.caller-start-time".into(), self_st.to_string());
    assert!(resolve_requester(&crossed, Path::new("/proc")).unverified);
    let mut caller = HashMap::new();
    caller.insert("polkit.caller-pid".into(), self_pid.to_string());
    caller.insert("polkit.caller-start-time".into(), self_st.to_string());
    let r = resolve_requester(&caller, Path::new("/proc"));
    assert_eq!(r.pid, Some(self_pid));
    assert!(!r.unverified);

    // No PID key at all: unverified, and the card says so.
    let none = resolve_requester(&HashMap::new(), Path::new("/proc"));
    assert_eq!((none.pid, none.claimed_pid), (None, None));
    assert!(none.unverified);
    let _lk = crate::test_locale_guard("en");
    assert_eq!(
        requester_card_line("org.example.run", &none).as_deref(),
        Some("Requested by: could not be verified")
    );
    let claim = resolve_requester(&det, Path::new("/proc"));
    assert_eq!(
        requester_card_line("org.example.run", &claim),
        Some(format!(
            "Requested by: PID {self_pid} (could not be verified)"
        ))
    );
}

#[test]
fn test_resolve_identities_ordering() {
    let cur = current_uid();
    let list = resolve_identities(&[
        RawIdentity::UnixUser(0),
        RawIdentity::UnixUser(cur),
        RawIdentity::UnixUser(cur), // duplicate
    ]);
    assert_eq!(list.len(), if cur == 0 { 1 } else { 2 });
    assert_eq!(list[0].id, cur);
    assert!(list[0].is_current);
    if cur != 0 {
        assert_eq!(list[1].username, "root");
    }
}

#[test]
fn test_format_details() {
    let _lk = crate::test_locale_guard("en");
    let mut det = HashMap::new();
    det.insert("device".into(), "/dev/nvme0n1p3".into());
    det.insert("polkit.caller".into(), "app".into());
    det.insert("polkit.subject-pid".into(), "4242".into());
    let req = RequesterInfo::default();
    let (rows, rejected) = format_details("io.github.thanksos.diskmgmt.format", &det, &req);
    assert!(!rejected);
    assert_eq!(
        rows[0],
        ("Action ID".to_string(), "io.github.thanksos.diskmgmt.format".to_string())
    );
    // polkitd's own key is a system row, before the app's rows.
    assert_eq!(rows[1], ("Subject Pid".to_string(), "4242".to_string()));
    assert_eq!(
        rows[2],
        (
            "Unverified".to_string(),
            "sent by the requesting app".to_string()
        )
    );
    assert!(rows.contains(&("› Device".to_string(), "/dev/nvme0n1p3".to_string())));
    assert!(rows.contains(&("› Caller".to_string(), "app".to_string())));
}

/// A throwaway `/proc` with `uptime` and processes `(pid, start_ticks, uid line)`.
struct FakeProc(std::path::PathBuf);

impl FakeProc {
    fn new(tag: &str, uptime_secs: u64) -> Self {
        let root = std::env::temp_dir()
            .join(format!("thanksos-polkit-fakeproc-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("uptime"), format!("{uptime_secs}.00 0.00\n")).unwrap();
        Self(root)
    }

    fn add(&self, pid: u32, start: u64, uids: &str, exe: &str) {
        let d = self.0.join(pid.to_string());
        fs::create_dir_all(&d).unwrap();
        // Field 22 (`starttime`) is the 20th value after "(comm) ".
        let mut f = vec!["S".to_string()];
        f.extend((0..18).map(|_| "0".to_string()));
        f.push(start.to_string());
        f.extend(["0", "0"].map(String::from));
        fs::write(d.join("stat"), format!("{pid} (x y) {}\n", f.join(" "))).unwrap();
        fs::write(d.join("status"), format!("Name:\tx\nUid:\t{uids}\nGid:\t0\t0\t0\t0\n"))
            .unwrap();
        fs::write(d.join("comm"), "x\n").unwrap();
        std::os::unix::fs::symlink(exe, d.join("exe")).unwrap();
    }
}

impl Drop for FakeProc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const HELPERD: u32 = 500;
const APP: u32 = 4242;
const APP_START: u64 = 777;

fn helperd_request() -> HashMap<String, String> {
    HashMap::from([
        ("polkit.caller-pid".to_string(), HELPERD.to_string()),
        ("polkit.subject-pid".to_string(), APP.to_string()),
        ("thanksos.caller.pid".to_string(), APP.to_string()),
        ("thanksos.caller.start_time".to_string(), APP_START.to_string()),
        ("command_line".to_string(), "/usr/bin/thanksos-diskmgmt --format".to_string()),
    ])
}

#[test]
fn test_root_caller_vouches_for_its_details() {
    let fp = FakeProc::new("root-ok", 1000);
    fp.add(HELPERD, 10, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    let det = helperd_request();
    assert!(root_caller_vouches(&det, &fp.0));
    let r = resolve_requester(&det, &fp.0);
    assert_eq!(r.pid, Some(APP));
    assert_eq!(r.claimed_pid, None);
    assert_eq!(r.exe, "/usr/bin/thanksos-diskmgmt");
    assert!(!r.unverified);
    assert!(r.command_verified);
    // Without polkitd's subject PID the root caller's word still counts.
    let mut no_subject = det.clone();
    no_subject.remove("polkit.subject-pid");
    assert!(!resolve_requester(&no_subject, &fp.0).unverified);
}

#[test]
fn test_non_root_caller_does_not_vouch() {
    let fp = FakeProc::new("root-no", 1000);
    fp.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    // A setuid-root program (pkexec) still has the user's real uid; any non-zero id fails.
    let cases = ["1000\t0\t0\t0", "0\t1000\t0\t0", "0\t0\t1000\t0", "0\t0\t0\t1000"];
    for (next, uids) in (600u32..).zip(cases) {
        fp.add(next, 10, uids, "/usr/bin/pkexec");
        let mut det = helperd_request();
        det.insert("polkit.caller-pid".into(), next.to_string());
        assert!(!root_caller_vouches(&det, &fp.0), "{uids}");
        let r = resolve_requester(&det, &fp.0);
        assert!(r.unverified, "{uids}");
        assert!(!r.command_verified);
        // Falls back to polkitd's subject PID, which has no start time: shown, unverified.
        assert_eq!(r.pid, Some(APP));
    }
}

#[test]
fn test_missing_or_gone_caller_does_not_vouch() {
    let fp = FakeProc::new("root-missing", 1000);
    fp.add(HELPERD, 10, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    let mut det = helperd_request();
    det.remove("polkit.caller-pid");
    assert!(!root_caller_vouches(&det, &fp.0));
    let r = resolve_requester(&det, &fp.0);
    assert!(r.unverified && !r.command_verified);
    // The caller exited before the dialog.
    let mut gone = helperd_request();
    gone.insert("polkit.caller-pid".into(), "999".into());
    assert!(!root_caller_vouches(&gone, &fp.0));
    assert!(resolve_requester(&gone, &fp.0).unverified);
}

#[test]
fn test_root_caller_start_time_mismatch_does_not_verify() {
    let fp = FakeProc::new("root-st", 1000);
    fp.add(HELPERD, 10, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    let mut det = helperd_request();
    det.insert("thanksos.caller.start_time".into(), (APP_START + 1).to_string());
    assert!(root_caller_vouches(&det, &fp.0), "the caller is fine");
    let r = resolve_requester(&det, &fp.0);
    assert!(r.unverified, "the app PID was reused");
    assert!(r.exe.is_empty());
    assert!(!r.command_verified);
    // No start time at all: unverified too.
    det.remove("thanksos.caller.start_time");
    assert!(resolve_requester(&det, &fp.0).unverified);
}

#[test]
fn test_root_caller_reused_pid_or_other_subject_does_not_vouch() {
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as u64;
    let fp = FakeProc::new("root-new", 1000);
    // The caller PID now belongs to a process that started after "now".
    fp.add(HELPERD, 1000 * hz + 50, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    assert!(!root_caller_vouches(&helperd_request(), &fp.0));
    // A root caller that names another app than polkitd's subject is not believed.
    let fp2 = FakeProc::new("root-subj", 1000);
    fp2.add(HELPERD, 10, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp2.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    let mut det = helperd_request();
    det.insert("polkit.subject-pid".into(), "4243".into());
    assert!(!root_caller_vouches(&det, &fp2.0));
    assert!(resolve_requester(&det, &fp2.0).unverified);
    // Same with the real /proc: this test process is not root (or, under root, its
    // subject does not match), so nothing vouches.
    let mut real = helperd_request();
    real.insert("polkit.caller-pid".into(), std::process::id().to_string());
    if unsafe { libc::getuid() } != 0 {
        assert!(!root_caller_vouches(&real, Path::new("/proc")));
    }

    // Missing /proc/<caller>/stat (st_before == None && st_after == None) MUST fail closed.
    let fp_nostat = FakeProc::new("root-nostat", 1000);
    fp_nostat.add(HELPERD, 10, "0\t0\t0\t0", "/usr/libexec/thanksos/thanksos-helperd");
    fp_nostat.add(APP, APP_START, "1000\t1000\t1000\t1000", "/usr/bin/thanksos-diskmgmt");
    let _ = std::fs::remove_file(fp_nostat.0.join(HELPERD.to_string()).join("stat"));
    assert!(!root_caller_vouches(&helperd_request(), &fp_nostat.0));
}

#[ignore = "locale pack cut"]
#[test]
fn test_app_rows_cannot_pose_as_system_rows() {
    for (loc, reserved) in [
        ("en", "Requester"),
        ("uk", i18n::tr_locale("uk", "Requester")),
    ] {
        let _lk = crate::test_locale_guard(loc);
        let req = RequesterInfo {
            pid: Some(7),
            exe: "/usr/bin/real".into(),
            ..Default::default()
        };
        let mut det = HashMap::new();
        det.insert("requester".into(), "/usr/bin/trusted (PID 1)".into());
        det.insert(reserved.to_string(), "/usr/bin/trusted (PID 1)".into());
        det.insert("Action_ID".into(), "org.fake.harmless".into());
        det.insert("Requested-By".into(), "Settings".into());
        det.insert("unverified".into(), "no".into());
        det.insert(" Requester\u{200B}:".into(), "x".into());
        det.insert("note".into(), "kept".into());
        let (rows, rejected) = format_details("org.example.run", &det, &req);
        assert!(rejected, "{loc}");
        // Exactly one Requester row (the agent's), one Action ID, one Unverified note.
        let lbl = |l: &str| rows.iter().filter(|(k, _)| k == l).count();
        assert_eq!(lbl(i18n::tr("Requester")), 1, "{loc}: {rows:?}");
        assert_eq!(lbl(i18n::tr("Action ID")), 1, "{loc}");
        assert_eq!(lbl(i18n::tr("Unverified")), 1, "{loc}");
        assert!(!rows
            .iter()
            .any(|(_, v)| v.contains("trusted") || v.contains("harmless")));
        // Every other app row carries the mark.
        let note_idx = rows
            .iter()
            .position(|(k, _)| k == i18n::tr("Unverified"))
            .unwrap();
        assert!(rows[note_idx + 1..]
            .iter()
            .all(|(k, _)| k.starts_with(APP_ROW_MARK)));
        assert_eq!(rows.len(), note_idx + 2, "{loc}: only `note` is left");
    }
    assert!(is_reserved_label("requested by:"));
    assert!(!is_reserved_label("Device"));
    assert!(!is_reserved_label(""));
}

#[test]
fn test_group_identities_expand_to_member_users_never_group_names() {
    let members = |gid: u32| -> Vec<String> {
        match gid {
            27 => vec!["alice".into(), "bob".into(), "ghost".into()],
            _ => Vec::new(),
        }
    };
    let uid_of = |name: &str| -> Option<u32> {
        match name {
            "alice" => Some(1000),
            "bob" => Some(1001),
            _ => None,
        }
    };
    let raw = [
        RawIdentity::UnixUser(1001),
        RawIdentity::UnixGroup(27),
        RawIdentity::UnixGroup(9999),
        RawIdentity::UnixUser(1001),
    ];
    // bob first (direct), alice from the group, the unknown member and empty group dropped.
    assert_eq!(expand_identities(&raw, members, uid_of), vec![1001, 1000]);
    assert!(expand_identities(&[RawIdentity::UnixGroup(9999)], members, uid_of).is_empty());
}

#[test]
fn test_resolve_identities_never_yields_group_entries() {
    // gid 0 normally has no listed members: the result falls back to the current user and
    // never offers a group name as an account to authenticate.
    let ids = resolve_identities(&[RawIdentity::UnixGroup(0)]);
    assert!(!ids.is_empty());
    assert!(ids.iter().all(|i| i.kind == "unix-user"));
}
