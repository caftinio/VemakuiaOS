// Tests moved from src/services/install.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::hash::sha256_hex;
use crate::runner::Output;
use crate::testing::{fail, ok, refusals, snapshot, temp_root, Bench, MockBus, MockRunner, TempRoot};
use std::sync::atomic::AtomicU32;

const T: &str = "0123456789abcdef";
/// The user who runs the tests: files are opened with the caller's rights.
const ME: &str = ":1.7";

fn root(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    r.write("/var/lib/apt/lists/x_Packages", "");
    r.write("/proc/sys/kernel/osrelease", "7.0.0-9-generic\n");
    r
}

fn file_says(path: &str) -> std::result::Result<Output, String> {
    let name = Path::new(path).file_name().unwrap().to_str().unwrap();
    match pk::cache_name(name) {
        Some((p, v)) => ok(&format!("Package: {p}\nVersion: {v}\nArchitecture: amd64\n")),
        None => ok("Package: local1\nVersion: 1.0\nArchitecture: amd64\n"),
    }
}

/// A package manager with `plan` as its simulation; `real` answers the real run.
fn system(
    plan: &'static str,
    real: impl Fn(&[&str]) -> std::result::Result<Output, String> + Send + Sync + 'static,
) -> Arc<MockRunner> {
    MockRunner::new(move |t, a| match (t, a) {
        (Tool::AptGet, ["-s", ..]) => ok(plan),
        (Tool::AptGet, ["--print-uris", ..]) => ok(""),
        (Tool::AptGet, _) => real(a),
        (Tool::DpkgQuery, _) => ok("up1\tamd64\t1.0\tinstalled\t10\nold1\tall\t0.9\tinstalled\t10\nlocal1\tamd64\t1.0\tinstalled\t1\n"),
        (Tool::DpkgDeb, [_, f, ..]) => file_says(f),
        (Tool::AptCache, _) => ok(""),
        (Tool::Systemctl, _) => ok(""),
        _ => fail("not expected"),
    })
}

/// Write to the status pipe of a running call, like the package manager does.
fn say(a: &[&str], text: &str) {
    let fd: i32 = a.iter().find_map(|w| w.strip_prefix("APT::Status-Fd=")).unwrap().parse().unwrap();
    // SAFETY: `fd` is open and the buffer is valid for its length.
    assert_eq!(unsafe { libc::write(fd, text.as_ptr().cast(), text.len()) }, text.len() as isize);
}

struct Rig {
    b: Bench,
    svc: Arc<Install>,
    bus: Arc<MockBus>,
    run: Arc<MockRunner>,
}

fn rig(r: &TempRoot, run: Arc<MockRunner>) -> Rig {
    let svc = Arc::new(Install::new(r.config(), run.clone()));
    let bus = MockBus::new(true);
    svc.connect(bus.clone());
    Rig { b: Bench::new(&r.config(), svc.clone()), svc, bus, run }
}

/// A rig that fetches package data like on the real system (the runner is still the mock).
fn rig_live(r: &TempRoot, run: Arc<MockRunner>) -> Rig {
    let mut svc = Install::new(r.config(), run.clone());
    svc.data_downloads = true;
    let svc = Arc::new(svc);
    let bus = MockBus::new(true);
    svc.connect(bus.clone());
    Rig { b: Bench::new(&r.config(), svc.clone()), svc, bus, run }
}

impl Rig {
    fn go(&self, method: &str, mut v: Value) -> std::result::Result<Value, (String, String)> {
        v["token"] = json!(T);
        match self.b.call_as(ME, method, &(v.to_string(),)) {
            Ok(d) => match d.reply {
                Reply::Text(t) => Ok(serde_json::from_str(&t).unwrap()),
                other => panic!("{other:?}"),
            },
            Err(e) => Err((e.name().rsplit('.').next().unwrap().into(), e.message().into())),
        }
    }
    fn kind(&self, method: &str, v: Value) -> String {
        self.go(method, v).unwrap_err().0
    }
    fn real_runs(&self) -> Vec<String> {
        self.run
            .lines()
            .into_iter()
            .filter(|l| l.starts_with("AptGet") && !l.starts_with("AptGet -s") && !l.starts_with("AptGet --print-uris"))
            .collect()
    }
}

#[test]
fn an_update_keeps_the_old_version_and_undo_brings_it_back() {
    let r = root("in-undo");
    r.write("/var/cache/apt/archives/up1_1.0_amd64.deb", "old file");
    r.write("/var/cache/apt/archives/other1_1.0_amd64.deb", "x");
    let updated = Arc::new(AtomicBool::new(false));
    let u = updated.clone();
    let run = MockRunner::new(move |t, a| match (t, a) {
        (Tool::AptGet, ["-s", ..]) if u.load(Ordering::Relaxed) => {
            ok("The following packages will be DOWNGRADED:\n  up1\nInst up1 [2.0] (1.0 x [amd64])\n")
        }
        (Tool::AptGet, ["-s", ..]) => ok("Inst up1 [1.0] (2.0 x [amd64])\n"),
        (Tool::AptGet, ["--print-uris", ..]) => ok(""),
        (Tool::AptGet, _) => {
            say(a, "dlstatus:1:50.5:Getting it\npmstatus:up1:amd64:20:Unpacking\n");
            u.store(true, Ordering::Relaxed);
            ok("Reading\nSetting up up1\n")
        }
        (Tool::DpkgQuery, _) => ok(&format!("up1\tamd64\t{}\tinstalled\t10\n", if u.load(Ordering::Relaxed) { "2.0" } else { "1.0" })),
        (Tool::DpkgDeb, [_, f, ..]) => file_says(f),
        _ => fail("?"),
    });
    let g = rig(&r, run);
    let v = g.go("Run", json!({"op": "update", "packages": ["up1"], "note": "why"})).unwrap();
    assert_eq!((&v["ok"], &v["rc"], &v["phase"]), (&json!(true), &json!(0), &json!("done")));
    let id = v["set"].as_str().unwrap().to_string();
    let dir = format!("/var/lib/thanksos-install/rollback/{id}");
    assert_eq!(r.read(&format!("{dir}/up1_1.0_amd64.deb")), "old file");
    assert!(g.real_runs()[0].contains("--no-remove install --only-upgrade up1"));
    let seen = g.bus.seen.lock().unwrap().join("|");
    for part in ["authorize 0", "step download  50.5", "step install up1 20", "output Setting up up1", "done 100"] {
        assert!(seen.contains(part), "{part}: {seen}");
    }
    assert!(g.run.env.lock().unwrap().contains(&"THANKSOS_RESTORE_DESCRIPTION=why".to_string()));
    assert!(g.b.auth.asked.lock().unwrap().iter().all(|a| a.0 == CHANGE));

    // The downgrade must be accepted, and the kept file must still be the same one.
    assert_eq!(g.kind("Undo", json!({"set": id})), "PlanChanged");
    r.write(&format!("{dir}/up1_1.0_amd64.deb"), "other file");
    assert_eq!(g.kind("Undo", json!({"set": id, "accept": {"downgrade": ["up1"]}})), "Failed");
    r.write(&format!("{dir}/up1_1.0_amd64.deb"), "old file");
    assert_eq!(g.real_runs().len(), 1);
    assert_eq!(g.go("Undo", json!({"set": id, "accept": {"downgrade": ["up1"]}})).unwrap()["ok"], true);
    assert!(g.real_runs()[1].ends_with(&format!("--allow-downgrades install {}", r.path(&dir).join("up1_1.0_amd64.deb").display())));
    assert!(r.read(&format!("{dir}/set.json")).contains("\"undone\""));
    assert_eq!(g.kind("Undo", json!({"set": id})), "Invalid");
    assert_eq!(g.kind("Undo", json!({"set": "../../x"})), "Invalid");
}

#[test]
fn a_package_file_is_installed_only_from_the_checked_copy() {
    let r = root("in-deb");
    r.write("/home/u/local.deb", "package");
    let sha = sha256_hex(b"package");
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s = seen.clone();
    let g = rig(&r, system("Inst local1 (1.0 x [amd64])\n", move |a| {
        s.lock().unwrap().push(std::fs::read_to_string(a[a.len() - 1]).unwrap());
        ok("")
    }));
    let v = g.go("Run", json!({"op": "deb", "deb": "/home/u/local.deb", "sha256": sha})).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(*seen.lock().unwrap(), ["package"]);
    let run = &g.real_runs()[0];
    assert!(run.ends_with(&format!("/var/lib/thanksos-install/staging/{sha}.deb")) && !run.contains("/home/u"));
    assert_eq!(std::fs::read_dir(r.path("/var/lib/thanksos-install/staging")).unwrap().count(), 0);
}

#[test]
fn a_changed_linked_or_foreign_package_file_is_refused() {
    let r = root("in-debbad");
    r.write("/home/u/local.deb", "package");
    r.link("/home/u/link.deb", "local.deb");
    r.link("/home/v", "u");
    let g = rig(&r, system("Inst local1 (1.0 x [amd64])\n", |_| ok("")));
    let ask = |path: &str, sha: String| json!({"op": "deb", "deb": path, "sha256": sha});
    let good = sha256_hex(b"package");
    let (kind, why) = g.go("Run", ask("/home/u/local.deb", sha256_hex(b"something else"))).unwrap_err();
    assert!(kind == "Invalid" && why.contains("checksum"), "{why}");
    for p in ["/home/u/link.deb", "/home/v/local.deb"] {
        let (kind, why) = g.go("Run", ask(p, good.clone())).unwrap_err();
        assert!(kind == "Invalid" && why.contains("link"), "{why}");
    }
    assert_eq!(g.kind("Run", ask("/home/u/none.deb", good.clone())), "Invalid");
    // A caller whose rights this helper cannot take on (the tests do not run as root).
    // SAFETY: `geteuid` has no preconditions.
    if unsafe { libc::geteuid() } != 0 {
        let mut v = ask("/home/u/local.deb", good);
        v["token"] = json!(T);
        // SAFETY: `getuid` has no preconditions.
        let other = if unsafe { libc::getuid() } == 1001 { ":1.5" } else { ":1.6" };
        assert!(g.b.call_as(other, "Run", &(v.to_string(),)).is_err());
    }
    assert!(g.run.lines().is_empty(), "{:?}", g.run.lines());
    assert_eq!(std::fs::read_dir(r.path("/var/lib/thanksos-install/staging")).unwrap().count(), 0);
    assert!(g.svc.jobs().running.is_none() && g.svc.jobs().waiting.is_empty());
}

#[test]
fn a_file_that_is_no_package_is_refused() {
    let r = root("in-debno");
    r.write("/home/u/local.deb", "x");
    let g = rig(&r, MockRunner::new(|_, _| fail("not a package")));
    assert_eq!(g.kind("Run", json!({"op": "deb", "deb": "/home/u/local.deb", "sha256": sha256_hex(b"x")})), "Invalid");
    assert!(g.real_runs().is_empty());
}

#[test]
fn nothing_runs_when_the_plan_is_not_what_was_accepted() {
    let r = root("in-plan");
    let g = rig(&r, system("Inst new1 (1 x [all])\nRemv old1 [0.9]\n", |_| ok("")));
    let (kind, text) = g.go("Run", json!({"op": "install", "packages": ["new1"]})).unwrap_err();
    assert_eq!(kind, "PlanChanged");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["unaccepted"]["remove"], json!(["old1"]));
    assert!(g.real_runs().is_empty() && !r.path("/var/lib/thanksos-install/rollback").exists());
    let v = g.go("Run", json!({"op": "install", "packages": ["new1"], "accept": {"remove": ["old1"]}})).unwrap();
    assert_eq!(v["ok"], true);
    assert!(!g.real_runs()[0].contains("--no-remove"));
    // A critical package in the plan is refused whatever was accepted.
    let g = rig(&r, system("Remv old1 [1]\nRemv xfwm4 [1]\n", |_| ok("")));
    assert_eq!(g.kind("Run", json!({"op": "remove", "packages": ["old1"]})), "Invalid");
    assert!(g.real_runs().is_empty());
}

#[test]
fn operations_map_to_fixed_commands_and_actions() {
    let r = root("in-ops");
    for (v, end, action) in [
        (json!({"op": "refresh"}), " update", REFRESH),
        (json!({"op": "remove", "packages": ["old1"]}), " remove old1", CHANGE),
        (json!({"op": "purge", "packages": ["old1"]}), " purge old1", CHANGE),
        (json!({"op": "update-all"}), " --no-remove upgrade --with-new-pkgs", CHANGE),
        (json!({"op": "full-upgrade"}), " --no-remove full-upgrade", CHANGE),
        (json!({"op": "reinstall", "packages": ["up1"]}), " install --reinstall up1", CHANGE),
        (json!({"op": "change", "packages": ["new1"], "remove": ["old1"]}), " install new1 old1-", CHANGE),
        (json!({"op": "autoremove"}), " autoremove", CHANGE),
    ] {
        let g = rig(&r, system("", |_| ok("")));
        assert_eq!(g.go("Run", v.clone()).unwrap()["ok"], true, "{v}");
        assert!(g.real_runs()[0].ends_with(end), "{v}: {:?}", g.real_runs());
        assert_eq!(*g.b.auth.asked.lock().unwrap(), [(action.to_string(), true)]);
    }
}

#[test]
fn unverified_fonts_never_reach_debconf_or_dpkg() {
    let r = root("in-fonts");
    let run = system("Inst ttf-mscorefonts-installer (3.8 x [all])\n", |_| panic!("unexpected install"));
    let g = rig(&r, run);
    let mut req = json!({"op":"install", "packages":["other"], "debconf":true, "mscorefonts_accepted":true});
    assert_eq!(g.kind("Run", req.clone()), "Invalid");
    req["packages"] = json!(["ttf-mscorefonts-installer"]);
    assert_eq!(g.kind("Run", req), "Failed");
    let calls = g.run.lines();
    assert!(calls.iter().any(|l| l.starts_with("AptGet -s --no-install-recommends")));
    assert!(calls.iter().any(|l| l.starts_with("Curl ") && l.contains("pilotfiber")));
    assert!(!calls.iter().any(|l| l.starts_with("DebconfSetSelections")));
    assert!(!r.path(&format!("/run/thanksos-install/fonts-{T}")).exists());
    assert_eq!(g.svc.get_job(0), json!({}));
}

#[test]
fn cancel_interrupts_download_and_install_and_releases_the_slot() {
    for (status, touched) in [("dlstatus:1:10:x\n", false), ("pmstatus:new1:10:x\n", true)] {
        let r = root("in-cancel");
        let me: Arc<Mutex<Option<Arc<Install>>>> = Arc::default();
        let m = me.clone();
        let g = rig(&r, system("Inst new1 (1 x [all])\n", move |a| {
            let svc = m.lock().unwrap().clone().unwrap();
            say(a, status);
            let want = if touched { "install" } else { "download" };
            while svc.jobs().running.as_ref().unwrap().phase != want {
                std::thread::sleep(Duration::from_millis(2));
            }
            let uid = svc.jobs().running.as_ref().unwrap().uid;
            assert_eq!(svc.get_job(uid)["can_cancel"], true);
            assert_eq!(svc.get_job(uid + 1)["can_cancel"], false);
            assert!(!svc.cancel(T, uid + 1) && !svc.cancel("other", uid));
            assert!(svc.cancel(T, uid));
            // A second job is refused at once, without a password prompt.
            assert!(svc.claim("Run", "x", 1, "install").is_err());
            ok("line\n")
        }));
        *me.lock().unwrap() = Some(g.svc.clone());
        let v = g.go("Run", json!({"op": "install", "packages": ["new1"]})).unwrap();
        assert_eq!((&v["cancelled"], &v["ok"]), (&json!(true), &json!(false)));
        // No exit code: the program itself was stopped, not only the result marked.
        assert_eq!(v["rc"], Value::Null);
        let sets = std::fs::read_dir(r.path("/var/lib/thanksos-install/rollback")).unwrap().count();
        assert_eq!(sets, usize::from(touched));
        assert_eq!(g.svc.get_job(0), json!({}));
        *me.lock().unwrap() = None;
    }
}

#[test]
fn cancelled_at_the_prompt_never_starts_and_the_timer_lock_is_respected() {
    let r = root("in-wait");
    let g = rig(&r, system("", |_| ok("")));
    let c = crate::testing::caller(5);
    g.svc.asking("Run", &json!({"token": T}), &c, true);
    assert!(g.svc.cancel(T, c.uid));
    let v = g.svc.run(&c, Request { token: T.into(), change: Change::refresh(), ..Request::default() }).unwrap();
    assert_eq!((&v["cancelled"], &v["rc"]), (&json!(true), &Value::Null));
    let held = store::lock(&r.path("/var/lib/thanksos-install/job.lock"), Duration::ZERO).unwrap().unwrap();
    assert_eq!(g.kind("Run", json!({"op": "refresh"})), "Busy");
    drop(held);
    assert!(g.run.lines().is_empty());
    assert_eq!(g.go("Run", json!({"op": "refresh"})).unwrap()["ok"], true);
}

#[test]
fn a_declined_licence_removes_what_the_job_added() {
    let r = root("in-licence");
    let calls = Arc::new(AtomicU32::new(0));
    let n = calls.clone();
    let path = r.path("/run/thanksos-install/q-0123456789abcdef.sock");
    let run = MockRunner::new(move |t, a| match (t, a) {
        (Tool::AptGet, ["-s", "remove", ..]) => ok("Remv local1 [1.0]\n"),
        (Tool::AptGet, ["-s", ..]) => ok("Inst local1 (1.0 x [amd64])\n"),
        (Tool::AptGet, ["--print-uris", ..]) => ok(""),
        (Tool::AptGet, _) if n.fetch_add(1, Ordering::Relaxed) == 0 => {
            assert_eq!(crate::debconf::tests::talk(&path), "0 false");
            ok("")
        }
        (Tool::AptGet, _) => ok(""),
        (Tool::DpkgQuery, _) => ok("local1\tamd64\t1.0\tinstalled\t1\n"),
        _ => fail("?"),
    });
    let g = rig(&r, run);
    // The caller's program is gone, so nobody can answer.
    g.bus.here.store(false, Ordering::Relaxed);
    let v = g.go("Run", json!({"op": "install", "packages": ["local1"], "debconf": true})).unwrap();
    assert_eq!((&v["ok"], &v["declined"], &v["cleaned"]), (&json!(false), &json!(["x/accept-eula"]), &json!(["local1"])));
    assert!(g.real_runs()[1].ends_with(" remove local1"));
    assert!(g.bus.seen.lock().unwrap().iter().any(|l| l.contains("question 1 [{")));
    assert!(g.run.env.lock().unwrap().contains(&"DEBIAN_FRONTEND=passthrough".to_string()));
    assert!(!r.path("/run/thanksos-install/q-0123456789abcdef.sock").exists());
    // No job: an answer goes nowhere.
    let done = g.b.call_as(ME, "Answer", &(T, "1", "{}")).unwrap();
    assert_eq!(done.reply, Reply::Bool(false));
    assert!(check_answers(r#"{"a": "b"}"#).is_some() && check_answers(r#"{"a": "b\nc"}"#).is_none() && check_answers("[]").is_none());
}

/// What the font package's set-up says through the passthrough frontend: first its licence note
/// (the whole text), then the yes / no licence question; returns what it reads back.
fn talk_licence_note_then_question(path: &Path) -> String {
    use std::io::{BufRead, BufReader, Write};
    let s = std::os::unix::net::UnixStream::connect(path).unwrap();
    let (mut out, mut from) = (s.try_clone().unwrap(), BufReader::new(s));
    let note = "msttcorefonts/present-mscorefonts-eula";
    let q = "msttcorefonts/accepted-mscorefonts-eula";
    let long: String = (1..=60).map(|i| format!("{i}. Licence paragraph number {i}, read it.\\n\\n")).collect();
    let lines = [
        "CAPB backup".to_string(),
        "TITLE Configuring fonts".to_string(),
        format!("DATA {note} type note"),
        format!("DATA {note} description EXAMPLE FONTS END-USER LICENSE AGREEMENT"),
        format!("DATA {note} extended_description {long}The end."),
        format!("INPUT critical {note}"),
        "GO".to_string(),
        format!("DATA {q} type boolean"),
        format!("DATA {q} description Do you accept the EULA license terms?"),
        format!("DATA {q} extended_description In order to install this package, you must accept."),
        format!("SET {q} false"),
        format!("INPUT critical {q}"),
        "GO".to_string(),
        format!("GET {q}"),
        "STOP".to_string(),
    ];
    let mut got = String::new();
    let mut last = String::new();
    for l in lines {
        out.write_all(format!("{l}\n").as_bytes()).unwrap();
        last.clear();
        from.read_line(&mut last).unwrap();
        assert!(last.starts_with('0'), "{l}: {last}");
        if l.starts_with("GET") {
            got = last.trim().to_string();
        }
    }
    got
}

#[test]
fn the_font_licence_note_and_question_reach_the_user_and_an_accept_sets_it_up() {
    let r = root("in-eula");
    let path = r.path("/run/thanksos-install/q-0123456789abcdef.sock");
    let heard = Arc::new(Mutex::new(String::new()));
    let h = heard.clone();
    let run = MockRunner::new(move |t, a| match (t, a) {
        (Tool::AptGet, ["-s", ..]) => ok("Inst ttf-mscorefonts-installer (3.8 x [all])\n"),
        (Tool::AptGet, ["--print-uris", ..]) => ok(""),
        (Tool::AptGet, _) => {
            *h.lock().unwrap() = talk_licence_note_then_question(&path);
            ok("")
        }
        (Tool::DpkgQuery, _) => ok("ttf-mscorefonts-installer\tall\t3.8\tinstalled\t1\n"),
        _ => fail("?"),
    });
    let g = rig(&r, run);
    let wait_for = |what: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        while !g.bus.seen.lock().unwrap().iter().any(|l| l.contains(what)) {
            assert!(Instant::now() < end, "never saw {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
        g.bus.seen.lock().unwrap().iter().find(|l| l.contains(what)).cloned().unwrap()
    };
    let v = std::thread::scope(|sc| {
        let job = sc.spawn(|| {
            g.go("Run", json!({"op": "install", "packages": ["ttf-mscorefonts-installer"], "debconf": true}))
        });
        // 1: the note carries the whole licence text; it is not a yes / no question.
        let first = wait_for("question 1 [");
        let list: Value = serde_json::from_str(&first[first.find('[').unwrap()..]).unwrap();
        assert_eq!(list[0]["type"], json!("note"));
        assert_eq!(list[0]["licence"], json!(false));
        let ext = list[0]["extended"].as_str().unwrap();
        assert!(ext.starts_with("1. Licence paragraph") && ext.ends_with("The end.") && ext.contains("\n\n60."), "{ext:.80}");
        assert_eq!(g.b.call_as(ME, "Answer", &(T, "1", "{}")).unwrap().reply, Reply::Bool(true));
        // 2: the licence question; the user accepted it.
        let second = wait_for("question 2 [");
        assert!(second.contains("\"licence\":true"), "{second}");
        let yes = r#"{"msttcorefonts/accepted-mscorefonts-eula": "true"}"#;
        assert_eq!(g.b.call_as(ME, "Answer", &(T, "2", yes)).unwrap().reply, Reply::Bool(true));
        job.join().unwrap()
    })
    .unwrap();
    assert_eq!(*heard.lock().unwrap(), "0 true", "the package reads the acceptance back");
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(v.get("declined").is_none(), "{v}");
    let qs = v["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 2);
    assert_eq!((&qs[1]["answer"], &qs[1]["answered"], &qs[1]["licence"]), (&json!("true"), &json!(true), &json!(true)));
    assert_eq!(qs[0]["answered"], json!(false), "the note keeps its default");
    assert!(!r.path("/run/thanksos-install/q-0123456789abcdef.sock").exists());
}

#[test]
fn package_data_is_fetched_after_an_install_only_on_the_real_system() {
    let r = root("in-data");
    r.write("/usr/share/package-data-downloads/local1", "Url: data\n");
    r.write("/usr/lib/update-notifier/package-data-downloader", "");
    r.write("/usr/bin/fc-cache", "");
    let font = r.path("/usr/share/fonts/truetype/pack/a.ttf");
    let calls = Arc::new(AtomicU32::new(0));
    let n = calls.clone();
    let run = MockRunner::new(move |t, a| match (t, a) {
        (Tool::AptGet, ["-s", "remove", ..]) => ok("Remv local1 [1.0]\n"),
        (Tool::AptGet, ["-s", ..]) => ok("Inst local1 (1.0 x [amd64])\n"),
        (Tool::AptGet, _) => ok(""),
        (Tool::DpkgQuery, _) => ok("local1\tamd64\t1.0\tinstalled\t1\n"),
        // The first fetch brings a font, the second finds no network.
        (Tool::PackageData, []) if n.fetch_add(1, Ordering::Relaxed) == 0 => {
            std::fs::create_dir_all(font.parent().unwrap()).unwrap();
            std::fs::write(&font, "").unwrap();
            ok("fetched\n")
        }
        (Tool::PackageData, []) => fail("no network"),
        (Tool::FcCache, ["-f"]) => ok(""),
        _ => fail("?"),
    });
    let install = json!({"op": "install", "packages": ["local1"]});
    // Below a test root the downloader never runs.
    let g = rig(&r, run.clone());
    assert!(!g.svc.data_downloads && !cfg_is_live(&r.config()) && cfg_is_live(&Config::default()));
    let v = g.go("Run", install.clone()).unwrap();
    assert!(v["ok"] == true && v["data_downloads"].is_null());
    assert!(!run.lines().iter().any(|l| l.starts_with("PackageData") || l.starts_with("FcCache")));
    // As on the real system: the data comes, and the font cache is rebuilt.
    let g = rig_live(&r, run.clone());
    let v = g.go("Run", install.clone()).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["data_downloads"], json!({"packages": ["local1"], "ok": true, "fonts": 1, "font_cache": true}));
    assert!(run.lines().iter().any(|l| l == "FcCache -f"));
    // Offline: the install still counts, the note says what is missing, no cache rebuild.
    let before = run.lines().iter().filter(|l| l.starts_with("FcCache")).count();
    let v = g.go("Run", install).unwrap();
    assert_eq!((&v["ok"], &v["data_downloads"]["ok"], &v["data_downloads"]["font_cache"]), (&json!(true), &json!(false), &Value::Null));
    assert!(v["note"].as_str().unwrap().contains("tried again later"));
    assert_eq!(run.lines().iter().filter(|l| l.starts_with("FcCache")).count(), before);
    // Only packages that left a descriptor count; removals never fetch anything.
    assert_eq!(data_hooks(&r.config(), ["local1:amd64", "other", "../local1", "local1"]), vec!["local1".to_string()]);
    let runs = run.lines().iter().filter(|l| l.starts_with("PackageData")).count();
    let v = g.go("Run", json!({"op": "remove", "packages": ["local1"], "accept": {"remove": ["local1"]}})).unwrap();
    assert!(v["ok"] == true && v["data_downloads"].is_null());
    assert_eq!(run.lines().iter().filter(|l| l.starts_with("PackageData")).count(), runs);
}

#[test]
fn components_come_back_when_the_lists_cannot_be_read() {
    let r = root("in-comp");
    let host = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/distribution.txt")).lines().find_map(|l| l.strip_prefix("archive ")).unwrap();
    let text = format!("Types: deb\nURIs: http://{host}/d\nSuites: x\nComponents: main\n");
    let file = "/etc/apt/sources.list.d/own.sources";
    r.write(file, &text);
    let ask = json!({"op": "install", "packages": ["new1"], "components": ["universe"]});
    let g = rig(&r, system("Inst new1 (1 x [all])\n", |_| fail("E: broken")));
    assert_eq!(g.kind("Run", ask.clone()), "Failed");
    assert_eq!(r.read(file), text);
    let g = rig(&r, system("Inst new1 (1 x [all])\n", |_| ok("")));
    assert_eq!(g.go("Run", ask).unwrap()["ok"], true);
    assert_eq!(r.read(file), text.replace("main", "main universe"));
    assert!(g.real_runs()[0].ends_with(" update") && g.real_runs()[1].ends_with(" install new1"));
}

#[test]
fn clean_removes_only_what_it_offers() {
    let r = root("in-clean");
    for f in ["up1_1.0_amd64.deb", "up1_0.5_amd64.deb", "gone1_1_all.deb"] {
        r.write(&format!("/var/cache/apt/archives/{f}"), "1234");
    }
    r.write("/var/lib/thanksos-install/rollback/20260101-000000/set.json", "{\"id\": \"20260101-000000\"}");
    let g = rig(&r, system("", |_| ok("")));
    let v = g.go("Clean", json!({"cache": ["up1_1.0_amd64.deb", "gone1_1_all.deb"], "sets": ["20260101-000000"]})).unwrap();
    assert_eq!((&v["freed"]["cache"], &v["skipped_cache"]), (&json!(4), &json!(["up1_1.0_amd64.deb"])));
    assert!(r.path("/var/cache/apt/archives/up1_1.0_amd64.deb").exists() && !r.path("/var/cache/apt/archives/gone1_1_all.deb").exists());
    assert!(!r.path("/var/lib/thanksos-install/rollback/20260101-000000").exists());
    assert_eq!(g.kind("Clean", json!({"kernels": ["linux-image-7.0.0-9-generic"]})), "Invalid");
    assert!(g.real_runs().is_empty());
}

#[test]
fn languages_are_added_and_removed_but_never_the_one_in_use() {
    let r = root("in-lang");
    r.write("/usr/share/i18n/SUPPORTED", "de_DE.UTF-8 UTF-8\nuk_UA.UTF-8 UTF-8\nen_AG UTF-8\n");
    r.write("/etc/default/locale", "LANG=uk_UA.UTF-8\n");
    r.write(LOCALE_GEN, "# x\nde_DE.UTF-8 UTF-8\nuk_UA.UTF-8 UTF-8\n");
    let run = MockRunner::new(|t, _| if matches!(t, Tool::LocaleGen | Tool::LocaleDef) { ok("done") } else { fail("?") });
    let g = rig(&r, run);
    assert_eq!(g.go("Language", json!({"op": "add", "locale": "de_DE.utf8"})).unwrap()["locale"], "de_DE.UTF-8");
    assert_eq!(g.go("Language", json!({"op": "add", "locale": "en_AG"})).unwrap()["ok"], true);
    assert_eq!(g.go("Language", json!({"op": "remove", "locale": "de_DE.UTF-8"})).unwrap()["ok"], true);
    assert_eq!(r.read(LOCALE_GEN), "# x\n# de_DE.UTF-8 UTF-8\nuk_UA.UTF-8 UTF-8\n");
    assert_eq!(g.run.lines(), ["LocaleGen de_DE.UTF-8", "LocaleGen en_AG", "LocaleDef --delete-from-archive de_DE.utf8"]);
    for (op, l) in [("remove", "uk_UA.UTF-8"), ("remove", "C.UTF-8"), ("add", "xx_XX"), ("add", "--help"), ("add", "../x"), ("other", "de_DE")] {
        assert_eq!(g.kind("Language", json!({"op": op, "locale": l})), "Invalid", "{op} {l}");
    }
    assert_eq!(g.run.lines().len(), 3);
}

#[test]
fn automatic_updates_write_their_settings_and_switch_the_timer() {
    let r = root("in-auto");
    let g = rig(&r, system("", |_| ok("")));
    let want = json!({"settings": {"enabled": true, "schedule": "weekly", "day": 2, "time": "04:15"}});
    assert_eq!(g.kind("SetAuto", want.clone()), "Failed");
    r.write(&format!("/usr/lib/systemd/system/{AUTO_TIMER}"), "");
    let v = g.go("SetAuto", want).unwrap();
    assert_eq!((&v["ok"], &v["settings"]["keep_sets"]), (&json!(true), &json!(3)));
    assert!(r.read(AUTO_DROPIN).ends_with("OnCalendar=\nOnCalendar=Wed *-*-* 04:15:00\n"));
    assert_eq!(g.run.lines(), ["Systemctl daemon-reload", "Systemctl enable --now thanksos-update.timer"]);
    assert_eq!(g.b.auth.asked.lock().unwrap()[0].0, AUTO);
    for s in [json!({"time": "4:15"}), json!({"time": "24:00"}), json!({"time": "04:15\nX=1"}), json!({"day": 7}), json!({"enabled": "yes"}), json!({"x": 1}), json!({"keep_sets": 0})] {
        assert_eq!(g.kind("SetAuto", json!({"settings": s})), "Invalid", "{s}");
    }
    // A timer that cannot be switched: the settings come back.
    let before = snapshot(&r.path("/etc"));
    let g = rig(&r, MockRunner::new(|_, _| fail("no")));
    assert_eq!(g.go("SetAuto", json!({"settings": {"enabled": false}})).unwrap()["ok"], false);
    assert_eq!(before, snapshot(&r.path("/etc")));
}

#[test]
fn info_and_the_method_that_is_not_there() {
    let r = root("in-info");
    let g = rig(&r, system("", |_| ok("")));
    let v = g.b.json("GetInfo", &());
    assert_eq!((&v["busy"], v["operations"].as_array().unwrap().len()), (&json!(false), 11));
    assert!(!v["methods"].to_string().contains("Resolve"));
    assert_eq!(g.kind("InstallResolve", json!({})), "NotSupported");
    assert!(g.b.auth.asked.lock().unwrap().is_empty());
    assert_eq!(status_line("pmstatus:a:i386:12.5:b: c"), Some(("pmstatus", "a:i386", 12.5, "b: c")));
    assert_eq!(status_line("nothing"), None);
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let r = root("in-deny");
        r.write("/home/u/local.deb", "package");
        r.write("/usr/share/i18n/SUPPORTED", "de_DE.UTF-8 UTF-8\n");
        r.write("/var/cache/apt/archives/gone1_1_all.deb", "x");
        r.write(&format!("/usr/lib/systemd/system/{AUTO_TIMER}"), "");
        let run = system("", |_| ok(""));
        let svc = Arc::new(Install::new(r.config(), run.clone()));
        let g = Rig { b: Bench::with(&r.config(), svc.clone(), answer, gate), svc, bus: MockBus::new(true), run };
        for (m, v) in [
            ("Run", json!({"op": "install", "packages": ["new1"]})),
            ("Run", json!({"op": "refresh"})),
            ("Run", json!({"op": "deb", "deb": "/home/u/local.deb", "sha256": sha256_hex(b"package")})),
            ("Clean", json!({"cache": ["gone1_1_all.deb"]})),
            ("Language", json!({"op": "add", "locale": "de_DE"})),
            ("SetAuto", json!({"settings": {"enabled": true}})),
        ] {
            assert_eq!(g.kind(m, v), kind, "{m}");
        }
        assert!(g.run.lines().iter().all(|l| l.starts_with("DpkgQuery")), "{:?}", g.run.lines());
        assert!(g.svc.jobs().waiting.is_empty() && !r.path("/var/lib/thanksos-install/staging").exists());
        assert!(r.path("/var/cache/apt/archives/gone1_1_all.deb").exists() && !r.path("/etc").exists());
    }
}
