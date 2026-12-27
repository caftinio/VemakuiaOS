// Tests moved from src/services/hwsetup.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{fail, ok, refusals, temp_root, Bench, MockRunner, TempRoot};

fn root(tag: &str) -> TempRoot {
    let r = temp_root(tag);
    std::fs::create_dir_all(r.path("/lib/firmware")).unwrap();
    std::fs::write(r.path("/lib/firmware/regulatory.db"), b"RGDB\0\0\0\x14DE\0\x08UA\0\x0900\0\x0a\0\0\0\0FR\0\x01").unwrap();
    r.write("/etc/default/locale", "LANG=en_FR.UTF-8\nLC_TIME=\"uk_UA.UTF-8\"\n");
    r.write("/etc/timezone", "Old/Town\n");
    r.write("/usr/share/zoneinfo/tzdata.zi", "L New/Town Old/Town\n");
    r.write("/usr/share/zoneinfo/zone.tab", "# x\nDE\t+1\tNew/Town\n");
    r
}

fn bench(r: &TempRoot, run: Arc<MockRunner>) -> Bench {
    Bench::new(&r.config(), Arc::new(HwSetup::new(r.config(), run)))
}

#[test]
fn country_is_kept_applied_and_taken_away() {
    let r = root("hw-set");
    let run = MockRunner::new(|_, _| ok(""));
    let b = bench(&r, run.clone());
    let v = b.json("SetRegdomain", &("ua",));
    assert_eq!((&v["applied"], &v["previous"], &v["applied_now"]), (&json!("UA"), &Value::Null, &json!(true)));
    assert!(r.read(OPTION_FILE).ends_with("\noptions cfg80211 ieee80211_regdom=UA\n"));
    assert_eq!(b.auth.asked.lock().unwrap()[0], (ACTION.to_string(), true));
    let i = b.json("GetInfo", &());
    assert_eq!((&i["configured"], &i["configured_in"]), (&json!("UA"), &json!(OPTION_FILE)));
    assert_eq!(i["countries"], json!(["DE", "UA"]));
    let v = b.json("SetRegdomain", &("00",));
    assert_eq!((&v["previous"], &v["file"]), (&json!("UA"), &Value::Null));
    assert!(!r.path(OPTION_FILE).exists());
    assert_eq!(run.lines(), ["Iw reg set UA", "Iw reg set 00"]);
    // Without a working iw it is kept for the next start, and said so.
    let b = bench(&r, MockRunner::new(|_, _| fail("no such device")));
    assert_eq!(b.json("SetRegdomain", &("DE",))["applied_now"], false);
    assert!(r.path(OPTION_FILE).exists());
}

#[test]
fn bad_codes_are_refused_before_the_prompt() {
    let r = root("hw-bad");
    let run = MockRunner::new(|_, _| ok(""));
    let b = bench(&r, run.clone());
    for no in ["", "U", "U A", "UA\noptions x", "../x", "01"] {
        assert_eq!(b.error("SetRegdomain", &(no,)), "Invalid", "{no:?}");
    }
    assert!(b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
    // Codes this computer's rules do not know are refused after polkit (the installed tables
    // are never shown to a refused caller).
    for no in ["FR", "XX"] {
        assert_eq!(b.error("SetRegdomain", &(no,)), "Invalid", "{no:?}");
    }
    assert_eq!(b.auth.asked.lock().unwrap().len(), 2);
    assert!(run.lines().is_empty());
    // No table at all: nothing is valid.
    let r = temp_root("hw-none");
    assert_eq!(bench(&r, run).error("SetRegdomain", &("DE",)), "Invalid");
}

#[test]
fn the_proposal_prefers_regional_settings_then_the_time_zone() {
    let r = root("hw-derive");
    let b = bench(&r, MockRunner::new(|_, _| ok("")));
    assert_eq!(b.json("GetInfo", &())["derived"]["country"], "UA");
    r.write("/etc/default/locale", "LANG=en_FR.UTF-8\n");
    assert_eq!(b.json("GetInfo", &())["derived"], json!({"country": "DE", "source": "time zone Old/Town"}));
    r.write("/etc/timezone", "Etc/UTC\n");
    assert_eq!(b.json("GetInfo", &())["derived"]["country"], Value::Null);
    for no in ["C", "en_150", "uk_UA.UTF-8 x", "uk_UA.", "UA", "uk_UA@"] {
        assert_eq!(territory(no), None, "{no}");
    }
    assert_eq!(option_of("# options cfg80211 ieee80211_regdom=DE\n options  cfg80211 a=1 ieee80211_regdom=ua\n").unwrap(), "UA");
    assert_eq!(option_of("options cfg80211 ieee80211_regdom=UAX"), None);
}

#[test]
fn refused_callers_change_nothing() {
    for (answer, gate, kind) in refusals() {
        let r = root("hw-deny");
        let run = MockRunner::new(|_, _| ok(""));
        let b = Bench::with(&r.config(), Arc::new(HwSetup::new(r.config(), run.clone())), answer, gate);
        assert_eq!(b.error("SetRegdomain", &("DE",)), kind);
        assert!(run.lines().is_empty() && !r.path(OPTION_FILE).exists());
    }
}
