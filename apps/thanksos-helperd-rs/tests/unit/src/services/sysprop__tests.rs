// Tests moved from src/services/sysprop.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::polkit::Verdict;
use crate::testing::{fail, ok, snapshot, temp_root, Bench, MockRunner, OpenGate, TempRoot};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use zbus::zvariant::Value as ZValue;

const CFG: &str = "function x {\n}\nmenuentry 'ThanksOS' --class linux $menuentry_id_option 'simple-1' {\n\tif x ; then\n\tfi\n}\nsubmenu 'Advanced' $menuentry_id_option 'adv' {\n\tmenuentry 'Recovery' $menuentry_id_option 'rec' {\n\t}\n}\nmenuentry 'Other' --class other $menuentry_id_option 'osprober-x' {\n}\nmenuentry 'UEFI Firmware Settings' $menuentry_id_option 'uefi-firmware' {\n}\n";
const DEFAULT: &str = "# keep me\nGRUB_DEFAULT=0\nGRUB_TIMEOUT=5 # secs\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n";

type Req = HashMap<&'static str, ZValue<'static>>;

fn root(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write(GRUB, DEFAULT);
    r.write(GRUB_CFG, CFG);
    r.write(ENVIRONMENT, "# c\nPATH=\"/usr/bin:/bin\"\nLANG=C\nLANG=D\n");
    r.write(HOSTNAME, "old-pc\n");
    r.write(HOSTS, "127.0.0.1 localhost\n127.0.1.1 old-pc extra # mine\n::1 localhost\n");
    r.write("/proc/sys/kernel/hostname", "old-pc\n");
    r
}

fn bench(r: &TempRoot, run: Arc<MockRunner>) -> Bench {
    Bench::new(&r.config(), Arc::new(SysProp::new(r.config(), run)))
}

fn quiet() -> Arc<MockRunner> {
    MockRunner::new(|_, _| ok(""))
}

fn boot_base(b: &Bench) -> String {
    let v: Value = serde_json::from_str(&b.text("GetBootEntries", &())).unwrap();
    v["base"].as_str().unwrap().to_string()
}

#[test]
fn boot_state_has_what_the_client_reads() {
    let r = root("sp-state");
    let b = bench(&r, quiet());
    let v: Value = serde_json::from_str(&b.text("GetBootEntries", &())).unwrap();
    let values: Vec<&str> =
        v["entries"].as_array().unwrap().iter().map(|e| e["value"].as_str().unwrap()).collect();
    assert_eq!(values, ["0", "adv>rec", "osprober-x", "uefi-firmware"]);
    assert_eq!(v["entries"][1]["path"], "Advanced > Recovery");
    assert_eq!(v["entries"][3]["os"], false);
    assert_eq!(v["default_entry"], "0");
    assert_eq!(v["values"]["GRUB_TIMEOUT"], "5");
    assert_eq!(v["os_prober"], json!({"on": true, "installed": false, "in_menu": ["Other"]}));
    assert_eq!(b.auth.asked.lock().unwrap()[0], (READ.to_string(), false));
}

#[test]
fn boot_settings_are_written_atomically() {
    let r = root("sp-boot");
    let run = quiet();
    let b = bench(&r, run.clone());
    let base = boot_base(&b);
    let req = Req::from([
        ("default", "adv>rec".into()), ("menu", false.into()), ("timeout", 0i32.into()),
        ("os_prober", false.into()), ("base", base.clone().into()),
    ]);
    let mut preview = req.clone();
    preview.remove("base");
    assert!(b.text("PreviewBootSettings", &(preview,)).contains("+GRUB_DEFAULT=\"adv>rec\""));
    assert_eq!(r.read(GRUB), DEFAULT);
    let v: Value = serde_json::from_str(&b.text("SetGrub", &(req.clone(),))).unwrap();
    assert_eq!(v["changed"], true);
    let new = r.read(GRUB);
    assert!(new.starts_with("# keep me\nGRUB_DEFAULT=\"adv>rec\"\nGRUB_TIMEOUT=\"0\"\n"), "{new}");
    assert!(new.contains("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n"));
    assert!(new.contains("GRUB_DISABLE_OS_PROBER=\"true\"\n"));
    assert_eq!(run.lines(), ["UpdateGrub "]);
    let bk = v["backup"].as_str().unwrap();
    assert_eq!(r.read(&format!("/var/lib/thanksos-sysprop/backups/grub/{bk}/grub")), DEFAULT);
    // No temporary file is left, and the same base does not work twice.
    assert_eq!(std::fs::read_dir(r.path("/etc/default")).unwrap().count(), 1);
    assert_eq!(b.error("SetBootSettings", &(req,)), "Changed");
    // Back to the old settings.
    b.text("RestoreBackup", &("grub", bk));
    assert_eq!(r.read(GRUB), DEFAULT);
}

#[test]
fn failed_update_grub_brings_everything_back() {
    for mode in ["fail", "empty", "nostart"] {
        let r = root("sp-roll");
        let cfg = r.path(GRUB_CFG);
        let run = MockRunner::new(move |_, _| match mode {
            "fail" => {
                std::fs::write(&cfg, "half a menu").unwrap();
                fail("no space")
            }
            "empty" => {
                std::fs::write(&cfg, "").unwrap();
                ok("")
            }
            _ => Err("not there".into()),
        });
        let b = bench(&r, run);
        let req = Req::from([("timeout", 9i32.into()), ("base", boot_base(&b).into())]);
        let before = (snapshot(&r.path("/etc")), snapshot(&r.path("/boot")));
        assert_eq!(b.error("SetBootSettings", &(req,)), "Failed", "{mode}");
        assert_eq!(before, (snapshot(&r.path("/etc")), snapshot(&r.path("/boot"))), "{mode}");
        assert!(r.read("/var/lib/thanksos-sysprop/changes.log").contains("\"event\":\"failed\""));
    }
}

#[test]
fn bad_boot_requests() {
    let r = root("sp-badboot");
    let run = quiet();
    let b = bench(&r, run.clone());
    let bad: Vec<Req> = vec![
        Req::new(),
        Req::from([("default", "$(reboot)".into())]),
        Req::from([("default", "not-there".into())]),
        Req::from([("timeout", (-1i32).into())]),
        Req::from([("timeout", "5".into())]),
        Req::from([("timeout", 1000i32.into())]),
        Req::from([("menu", 1i32.into())]),
        Req::from([("GRUB_CMDLINE_LINUX", "x".into())]),
    ];
    for q in bad {
        assert_eq!(b.error("SetBootSettings", &(q.clone(),)), "Invalid", "{q:?}");
    }
    assert!(b.auth.asked.lock().unwrap().is_empty());
    // A drop-in file would win: say so instead of pretending.
    r.write("/etc/default/grub.d/50-x.cfg", "GRUB_TIMEOUT=1\n");
    let q = Req::from([("timeout", 3i32.into()), ("base", boot_base(&b).into())]);
    assert_eq!(b.error("SetBootSettings", &(q,)), "Failed");
    assert_eq!(r.read(GRUB), DEFAULT);
    assert!(run.lines().is_empty());
}

fn env(r: &TempRoot, b: &Bench, set: &[(&str, &str)], rm: &[&str], conf: &[&str]) -> std::result::Result<(), String> {
    let set: HashMap<&str, &str> = set.iter().copied().collect();
    let base = sha256_file(&r.path(ENVIRONMENT));
    b.call("SetSystemEnvironment", &(set, rm.to_vec(), conf.to_vec(), base))
        .map(drop)
        .map_err(|e| e.name().rsplit('.').next().unwrap().to_string())
}

#[test]
fn environment_edits_keep_the_rest() {
    let r = root("sp-env");
    std::fs::set_permissions(r.path(ENVIRONMENT), std::fs::Permissions::from_mode(0o640)).unwrap();
    let b = bench(&r, quiet());
    env(&r, &b, &[("LANG", "en_US.UTF-8"), ("TZ", "UTC")], &[], &[]).unwrap();
    assert_eq!(
        r.read(ENVIRONMENT),
        "# c\nPATH=\"/usr/bin:/bin\"\nLANG=\"en_US.UTF-8\"\nTZ=\"UTC\"\n"
    );
    assert_eq!(std::fs::metadata(r.path(ENVIRONMENT)).unwrap().permissions().mode() & 0o777, 0o640);
    env(&r, &b, &[("MY_VAR", "secret-value")], &["LANG"], &[]).unwrap();
    assert!(!r.read(ENVIRONMENT).contains("LANG"));
    let asked: Vec<String> = b.auth.asked.lock().unwrap().iter().map(|a| a.0.clone()).collect();
    assert_eq!(asked, [ENV, ENV_RISKY]);
    // Names are logged, values never.
    let log = r.read("/var/lib/thanksos-sysprop/changes.log");
    assert!(log.contains("MY_VAR") && !log.contains("secret-value"));
}

#[test]
fn risky_variables_need_their_confirmation() {
    let r = root("sp-risk");
    let b = bench(&r, quiet());
    let before = r.read(ENVIRONMENT);
    for (k, v) in [
        ("LD_PRELOAD", "/x.so"),
        ("PATH", "/opt:/usr/bin:/bin"),
        ("DISPLAY", "x"),
        ("EDITOR", "/tmp/evil"),
        ("VISUAL", "/tmp/evil"),
        ("PAGER", "/tmp/evil"),
        ("JAVA_HOME", "/tmp/evil"),
    ] {
        assert_eq!(env(&r, &b, &[(k, v)], &[], &["OTHER"]), Err("NeedsConfirmation".into()), "{k}");
    }
    assert_eq!(env(&r, &b, &[], &["PATH"], &[]), Err("NeedsConfirmation".into()));
    assert_eq!(env(&r, &b, &[("A", "x\nB=1")], &[], &[]), Err("Invalid".into()));
    assert_eq!(env(&r, &b, &[("A", "1")], &["A"], &[]), Err("Invalid".into()));
    assert_eq!(env(&r, &b, &[], &[], &[]), Err("Invalid".into()));
    let none: HashMap<&str, &str> = HashMap::from([("A", "1")]);
    assert_eq!(b.error("SetSystemEnv", &(none, Vec::<&str>::new(), Vec::<&str>::new(), "stale")), "Changed");
    assert_eq!(r.read(ENVIRONMENT), before);
    // Full control: with the confirmation it is done.
    env(&r, &b, &[("LD_PRELOAD", "/x.so")], &[], &["LD_PRELOAD"]).unwrap();
    assert!(r.read(ENVIRONMENT).contains("LD_PRELOAD=\"/x.so\""));
}

#[test]
fn root_files_that_are_links_are_not_followed() {
    let r = root("sp-link");
    r.write("/victim", "keep");
    std::fs::remove_file(r.path(ENVIRONMENT)).unwrap();
    r.link(ENVIRONMENT, r.path("/victim").to_str().unwrap());
    let b = bench(&r, quiet());
    assert_eq!(env(&r, &b, &[("LANG", "C")], &[], &[]), Err("Failed".into()));
    assert_eq!(r.read("/victim"), "keep");
}

#[test]
fn computer_name_and_tidy() {
    let r = root("sp-name");
    let b = bench(&r, quiet());
    let base = |r: &TempRoot| {
        let h = |p: &str| sha256_file(&r.path(p));
        sha256_hex(format!("{}{}", h(HOSTNAME), h(HOSTS)).as_bytes())
    };
    assert_eq!(b.error("SetComputerName", &("bad name", base(&r))), "Invalid");
    assert_eq!(b.error("SetComputerName", &("new-pc", "stale")), "Changed");
    let v: Value = serde_json::from_str(&b.text("SetHostname", &("new-pc", base(&r)))).unwrap();
    assert_eq!((&v["changed"], &v["old"]), (&json!(true), &json!("old-pc")));
    assert_eq!(r.read(HOSTNAME), "new-pc\n");
    assert!(r.read(HOSTS).contains("127.0.1.1\tnew-pc old-pc extra # mine\n"));
    assert!(r.read("/var/lib/thanksos-sysprop/hostname.json").contains("\"old\":\"old-pc\""));
    // Before the restart the running name must stay.
    assert_eq!(b.call("TidyHosts", &()).unwrap().reply, Reply::Bool(false));
    r.write("/proc/sys/kernel/hostname", "new-pc\n");
    assert_eq!(b.call("TidyHosts", &()).unwrap().reply, Reply::Bool(true));
    assert!(r.read(HOSTS).contains("127.0.1.1\tnew-pc extra # mine\n"));
    assert_eq!(b.call("TidyHosts", &()).unwrap().reply, Reply::Bool(false));
}

#[test]
fn half_written_name_change_is_rolled_back() {
    let r = root("sp-half");
    // The last file of the change cannot be written: it is a folder.
    std::fs::remove_file(r.path(HOSTNAME)).unwrap();
    r.link(HOSTNAME, "/nonexistent/name");
    let b = bench(&r, quiet());
    let hosts = r.read(HOSTS);
    let base = sha256_hex(sha256_file(&r.path(HOSTS)).as_bytes());
    assert_eq!(b.error("SetComputerName", &("new-pc", base)), "Failed");
    assert_eq!(r.read(HOSTS), hosts);
    assert!(!r.path("/var/lib/thanksos-sysprop/hostname.json").exists());
}

#[test]
fn backups_cannot_be_used_to_leave_the_folder() {
    let r = root("sp-trav");
    let b = bench(&r, quiet());
    for (kind, name) in [("environment", "../../../etc"), ("../x", "1"), ("environment", "..")] {
        assert_eq!(b.error("RestoreBackup", &(kind, name)), "Invalid");
    }
    assert_eq!(b.error("RestoreBackup", &("environment", "12345")), "Invalid");
    assert!(b.text("ListBackups", &()).contains("\"environment\":[]"));
}

#[test]
fn kexec_switch() {
    let r = root("sp-kexec");
    let b = bench(&r, quiet());
    // Without the kernel setting the file is taken back.
    assert_eq!(b.error("SetKexecDisabled", &(true,)), "Failed");
    assert!(!r.path(KEXEC_CONF).exists());
    r.write("/proc/sys/kernel/kexec_load_disabled", "0\n");
    let v: Value = serde_json::from_str(&b.text("SetKexecDisabled", &(true,))).unwrap();
    assert_eq!(v, json!({"disabled": true, "active_now": true, "restart": false}));
    assert_eq!(r.read(KEXEC_CONF), "kernel.kexec_load_disabled = 1\n");
    let v: Value = serde_json::from_str(&b.text("SetKexecDisabled", &(false,))).unwrap();
    assert_eq!(v["restart"], true);
    assert!(!r.path(KEXEC_CONF).exists());

    // When GRUB drop-in hardcodes sysctl.kernel.kexec_load_disabled=1, unlocking is refused
    // instead of silently pretending it unlocked.
    r.write(
        "/etc/default/grub.d/50-thanksos.cfg",
        "GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT sysctl.kernel.kexec_load_disabled=1\"\n",
    );
    let v: Value = serde_json::from_str(&b.text("SetKexecDisabled", &(true,))).unwrap();
    assert_eq!(v["disabled"], true);
    assert_eq!(b.error("SetKexecDisabled", &(false,)), "Blocked");
    assert!(r.path(KEXEC_CONF).exists());
}

#[test]
fn other_systems_are_listed() {
    let r = root("sp-probe");
    let b = bench(&r, MockRunner::new(|t, _| {
        assert_eq!(t, Tool::OsProber);
        ok("/dev/sdb1:Other System (loader):Other:chain\n/dev/sdc2::Short:linux\n")
    }));
    let v: Value = serde_json::from_str(&b.text("ProbeOtherSystems", &())).unwrap();
    assert_eq!(v[0], json!({"device": "/dev/sdb1", "name": "Other System (loader)"}));
    assert_eq!(v[1]["name"], "Short");
}

#[test]
fn refused_callers_change_nothing() {
    for answer in [Ok(Verdict::Denied), Ok(Verdict::Dismissed), Err("gone".to_string())] {
        let r = root("sp-deny");
        r.write("/proc/sys/kernel/kexec_load_disabled", "0\n");
        let before = snapshot(&r.path("/etc"));
        let run = quiet();
        let svc = Arc::new(SysProp::new(r.config(), run.clone()));
        let b = Bench::with(&r.config(), svc, answer, Arc::new(OpenGate));
        assert!(env(&r, &b, &[("LANG", "C")], &[], &[]).is_err());
        assert!(b.call("SetComputerName", &("new-pc", "x")).is_err());
        assert!(b.call("SetBootSettings", &(Req::from([("timeout", 1i32.into())]),)).is_err());
        assert!(b.call("SetKexecDisabled", &(true,)).is_err());
        assert!(b.call("GetBootEntries", &()).is_err());
        assert_eq!(before, snapshot(&r.path("/etc")));
        assert_eq!(r.read("/proc/sys/kernel/kexec_load_disabled"), "0\n");
        assert!(run.lines().is_empty());
    }
}

const LINUX: &str = "menuentry 'ThanksOS' --class linux $menuentry_id_option 'simple-1' {\n\tlinux /vmlinuz root=x @\n}\n";

/// update-grub stand-in: writes a menu with the parameters the files give.
fn grub(r: &TempRoot) -> Arc<MockRunner> {
    let svc = SysProp::new(r.config(), quiet());
    let menu = r.path(GRUB_CFG);
    MockRunner::new(move |_, _| {
        std::fs::write(&menu, LINUX.replace('@', &svc.next_cmdline(true).unwrap().0)).unwrap();
        ok("")
    })
}

#[test]
fn mitigations_switch_off_and_on() {
    let r = root("sp-mit");
    r.write(GRUB_CFG, &LINUX.replace('@', "quiet splash"));
    r.write("/proc/cmdline", "root=x quiet\n");
    r.write(&format!("{CPU_VULNERABILITIES}/a"), "Mitigation: x\n");
    r.write(&format!("{CPU_VULNERABILITIES}/b"), "Not affected\n");
    let before = (r.read(GRUB), r.read(GRUB_CFG));
    let run = grub(&r);
    let b = bench(&r, run.clone());
    let v = b.json("GetMitigations", &());
    assert_eq!((&v["current_boot"], &v["next_boot"], &v["base"]), (&json!(true), &json!(true), &json!("absent")));
    assert_eq!(v["summary"], json!({"total": 2, "mitigated": 1, "vulnerable": 0, "not_affected": 1, "unknown": 0}));
    assert_eq!(b.error("SetMitigations", &(false, "stale")), "Changed");
    assert_eq!(b.error("SetMitigations", &(false, "")), "Invalid");
    let v = b.json("SetMitigations", &(false, "absent"));
    assert_eq!((&v["changed"], &v["state"]["next_boot"], &v["state"]["pending_reboot"]), (&json!(true), &json!(false), &json!(true)));
    assert_eq!(r.read(MITIGATIONS_CFG), MITIGATIONS_TEXT);
    assert!(r.read(GRUB_CFG).contains("quiet splash mitigations=off"));
    assert_eq!(std::fs::metadata(r.path(MITIGATIONS_BACKUPS)).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::read_to_string(Path::new(v["backup"].as_str().unwrap()).join("grub.cfg")).unwrap(), before.1);
    // Asking for what is already there changes nothing.
    let base = v["state"]["base"].as_str().unwrap().to_string();
    assert_eq!(b.json("SetMitigations", &(false, &base))["changed"], false);
    assert_eq!(b.json("SetMitigations", &(true, &base))["state"]["next_boot"], true);
    assert!(!r.path(MITIGATIONS_CFG).exists());
    assert_eq!((r.read(GRUB), r.read(GRUB_CFG)), before);
    assert_eq!(run.lines(), ["UpdateGrub ", "UpdateGrub "]);
    let asked = b.auth.asked.lock().unwrap();
    assert!(asked.contains(&(READ.to_string(), false)) && asked.contains(&(MITIGATIONS.to_string(), true)));
}

#[test]
fn failed_mitigation_changes_are_rolled_back() {
    for mode in ["fail", "empty", "ignored", "nostart"] {
        let r = root("sp-mitroll");
        r.write(GRUB_CFG, &LINUX.replace('@', "quiet"));
        let menu = r.path(GRUB_CFG);
        let run = MockRunner::new(move |_, _| match mode {
            "fail" => {
                std::fs::write(&menu, "half").unwrap();
                fail("no space")
            }
            "empty" => {
                std::fs::write(&menu, "").unwrap();
                ok("")
            }
            // It ran, but the menu does not have the setting.
            "ignored" => ok(""),
            _ => Err("not there".into()),
        });
        let b = bench(&r, run);
        let before = (snapshot(&r.path("/etc")), snapshot(&r.path("/boot")));
        assert_eq!(b.error("SetMitigations", &(false, "absent")), "Failed", "{mode}");
        assert_eq!(before, (snapshot(&r.path("/etc")), snapshot(&r.path("/boot"))), "{mode}");
    }
}

#[test]
fn mitigation_links_and_other_files() {
    let r = root("sp-mitlink");
    r.write(GRUB_CFG, &LINUX.replace('@', ""));
    r.write("/victim", "keep");
    r.link(MITIGATIONS_CFG, r.path("/victim").to_str().unwrap());
    let b = bench(&r, grub(&r));
    assert_eq!(b.json("GetMitigations", &())["managed_is_link"], true);
    // Never written through; switching on removes the link itself, and a failure puts it back.
    assert_eq!(b.error("SetMitigations", &(false, "symlink")), "Invalid");
    let failing = bench(&r, MockRunner::new(|_, _| fail("no")));
    assert_eq!(failing.error("SetMitigations", &(true, "symlink")), "Failed");
    assert_eq!(std::fs::read_link(r.path(MITIGATIONS_CFG)).unwrap(), r.path("/victim"));
    b.json("SetMitigations", &(true, "symlink"));
    assert_eq!(r.read("/victim"), "keep");
    assert!(std::fs::symlink_metadata(r.path(MITIGATIONS_CFG)).is_err());
    // Another file has them off: said plainly, and not touched.
    r.write("/etc/default/grub.d/10-x.cfg", "GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX mitigations=off\"\n");
    let v = b.json("GetMitigations", &());
    assert_eq!((&v["next_boot"], v["external_off"].as_array().unwrap().len()), (&json!(false), 1));
    assert!(!mitigations_on("a mitigations=auto mitigations=off") && mitigations_on("mitigations=off mitigations=auto"));
}

#[test]
fn refused_callers_keep_the_mitigations() {
    for answer in [Ok(Verdict::Denied), Ok(Verdict::Dismissed), Err("gone".to_string())] {
        let r = root("sp-mitdeny");
        let run = quiet();
        let svc = Arc::new(SysProp::new(r.config(), run.clone()));
        let b = Bench::with(&r.config(), svc, answer, Arc::new(OpenGate));
        assert!(b.call("SetMitigations", &(false, "absent")).is_err());
        assert!(b.call("GetMitigations", &()).is_err());
        assert!(!r.path(MITIGATIONS_CFG).exists() && run.lines().is_empty());
    }
}

#[test]
fn repeated_hostname_changes_track_all_pending_aliases_and_backup_restore_keeps_mode() {
    use std::os::unix::fs::PermissionsExt;
    let r = root("sp-multi-host");
    let b = bench(&r, quiet());
    // Rename alpha -> beta -> gamma before reboot.
    let base1 = SysProp::new(r.config(), quiet()).name_base();
    b.json("SetComputerName", &("beta", base1.as_str()));
    let base2 = SysProp::new(r.config(), quiet()).name_base();
    b.json("SetComputerName", &("gamma", base2.as_str()));
    let hosts_mid = r.read(HOSTS);
    assert!(hosts_mid.contains("gamma") && hosts_mid.contains("beta") && hosts_mid.contains("old-pc"), "{hosts_mid}");
    // After reboot into gamma, TidyHosts removes BOTH beta and old-pc.
    r.write("/proc/sys/kernel/hostname", "gamma\n");
    assert_eq!(b.call("TidyHosts", &()).unwrap().reply, Reply::Bool(true));
    let hosts_after = r.read(HOSTS);
    assert!(hosts_after.contains("gamma"));
    assert!(!hosts_after.contains("beta") && !hosts_after.contains("old-pc"), "{hosts_after}");

    // RestoreBackup restores original file mode (e.g. 0o600) instead of widening to 0o644.
    let env_path = r.path(ENVIRONMENT);
    std::fs::set_permissions(&env_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let env_base = sha256_file(&env_path);
    let bak_reply = b
        .call(
            "SetSystemEnvironment",
            &(
                std::collections::HashMap::from([("FOO".to_string(), "bar".to_string())]),
                Vec::<String>::new(),
                Vec::<String>::new(),
                env_base.as_str(),
            ),
        )
        .unwrap()
        .reply;
    let Reply::Text(bak_name) = bak_reply else { panic!("expected backup name") };
    // Remove the target file so restore creates it fresh; mode must still come back as 0o600.
    std::fs::remove_file(&env_path).unwrap();
    b.call("RestoreBackup", &("environment", bak_name.as_str())).unwrap();
    assert_eq!(std::fs::metadata(&env_path).unwrap().permissions().mode() & 0o7777, 0o600);
}
