// Tests moved from src/debconf.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::temp_root;

/// What the package tools say for one licence question; the answer they read back.
pub fn talk(path: &Path) -> String {
    let s = UnixStream::connect(path).unwrap();
    let (mut out, mut from) = (s.try_clone().unwrap(), BufReader::new(s));
    let mut last = String::new();
    for l in [
        "CAPB backup", "DATA x/accept-eula type boolean", "DATA x/accept-eula description Accept ${WHAT}?",
        "DATA x/accept-eula extended_description a\\nb", "SUBST x/accept-eula WHAT this", "SET x/accept-eula false",
        "INPUT high x/accept-eula", "GO", "GET x/accept-eula",
    ] {
        out.write_all(format!("{l}\n").as_bytes()).unwrap();
        last.clear();
        from.read_line(&mut last).unwrap();
        assert!(last.starts_with('0'), "{l}");
    }
    last.trim().into()
}

type SeenQuestions = Arc<Mutex<Vec<(String, String)>>>;

fn server(dir: &Path, wait: u64, here: bool) -> (Arc<Debconf>, SeenQuestions) {
    let seen: SeenQuestions = Arc::default();
    let s = seen.clone();
    let ask: Ask = Box::new(move |q, t| s.lock().unwrap().push((q.into(), t.into())));
    let d = Debconf::start(dir, "0123456789abcdef0", Duration::from_secs(wait), ask, Box::new(move || here)).unwrap();
    (d, seen)
}

#[test]
fn a_question_reaches_the_user_and_its_answer_the_package() {
    let r = temp_root("dc");
    let (d, seen) = server(&r.path("/run"), 30, true);
    assert_eq!(fs::metadata(r.path("/run")).unwrap().permissions().mode() & 0o777, 0o700);
    let (path, me) = (d.path.clone(), d.clone());
    let t = std::thread::spawn(move || talk(&path));
    while !me.waiting() || seen.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let (qid, text) = seen.lock().unwrap()[0].clone();
    let q: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((&q[0]["description"], &q[0]["extended"], &q[0]["licence"]), (&json!("Accept this?"), &json!("a\nb"), &json!(true)));
    assert!(!d.take("99", Answers::new()));
    assert!(d.take(&qid, Answers::from([("x/accept-eula".into(), "true".into())])));
    assert_eq!(t.join().unwrap(), "0 true");
    assert!(d.asked()[0].answered && !d.take(&qid, Answers::new()));
    d.stop();
    assert!(!d.path.exists());
}

#[test]
fn nothing_is_answered_for_the_user() {
    // Nobody answers in time, the user's program is gone, the user wants no questions.
    for (wait, here, cancel) in [(0, true, false), (60, false, false), (60, true, true)] {
        let r = temp_root("dc-none");
        let (d, _) = server(&r.path("/run"), wait, here);
        if cancel {
            d.cancel();
        }
        assert_eq!(talk(&d.path), "0 false");
        let a = &d.asked()[0];
        assert!(a.licence && !a.answered && a.answer == "false");
        d.stop();
    }
}

#[test]
fn password_defaults_and_answers_are_redacted_while_still_delivered_to_package() {
    let r = temp_root("dc-pw");
    let (d, seen) = server(&r.path("/run"), 30, true);
    let (path, me) = (d.path.clone(), d.clone());
    let t = std::thread::spawn(move || {
        let s = UnixStream::connect(&path).unwrap();
        let (mut out, mut from) = (s.try_clone().unwrap(), BufReader::new(s));
        let mut last = String::new();
        for l in [
            "DATA pkg/secret type password",
            "DATA pkg/secret description Enter passphrase",
            "SET pkg/secret prefilled-secret",
            "INPUT high pkg/secret",
            "GO",
            "GET pkg/secret",
        ] {
            out.write_all(format!("{l}\n").as_bytes()).unwrap();
            last.clear();
            from.read_line(&mut last).unwrap();
            assert!(last.starts_with('0'), "{l}");
        }
        last.trim().to_string()
    });
    while !me.waiting() || seen.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let (qid, text) = seen.lock().unwrap()[0].clone();
    let q: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(q[0]["type"], "password");
    assert_eq!(q[0]["default"], "");
    assert!(!text.contains("prefilled-secret"));
    assert!(d.take(&qid, Answers::from([("pkg/secret".into(), "user-secret".into())])));
    // Package still receives the real answer via GET.
    assert_eq!(t.join().unwrap(), "0 user-secret");
    // Recorded history redacts the password answer.
    let asked = d.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].answered);
    assert_eq!(asked[0].answer, "");
    d.stop();
}
