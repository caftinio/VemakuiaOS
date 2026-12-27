// Tests moved from src/counter.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn counter_names() {
    let c = Counted::parse("thanksos-7.3.8-thanksos2+3-0.efi").unwrap();
    assert_eq!((c.stem.as_str(), c.left, c.done), ("thanksos-7.3.8-thanksos2", Some(3), 0));
    assert_eq!(c.id(), "thanksos-7.3.8-thanksos2.efi");
    assert_eq!(c.after_attempt().file_name(), "thanksos-7.3.8-thanksos2+2-1.efi");
    assert_eq!(Counted::parse("x+5.conf").unwrap().file_name(), "x+5-0.conf");
    let plain = Counted::parse("thanksos-7.3.8-thanksos2.efi").unwrap();
    assert_eq!(plain.left, None);
    assert_eq!(plain.after_attempt(), plain);
    // '+' inside a version that is not a counter
    let odd = Counted::parse("thanksos-7.3.8+git.efi").unwrap();
    assert_eq!((odd.stem.as_str(), odd.left), ("thanksos-7.3.8+git", None));
    assert!(Counted::parse("readme.txt").is_none());
}

#[test]
fn three_failed_starts_make_an_entry_bad() {
    let mut c = Counted::parse(&uki_file("7.3.9-thanksos1", Flavor::Lean, Some(INITIAL_TRIES))).unwrap();
    for _ in 0..3 {
        assert!(!c.is_bad());
        c = c.after_attempt();
    }
    assert_eq!(c.file_name(), "thanksos-7.3.9-thanksos1+0-3.efi");
    assert!(c.is_bad());
    assert_eq!(c.blessed().file_name(), "thanksos-7.3.9-thanksos1.efi");
}

#[test]
fn uki_names() {
    assert_eq!(uki_file("7.3.8-thanksos2", Flavor::Lean, Some(3)), "thanksos-7.3.8-thanksos2+3-0.efi");
    assert_eq!(uki_file("7.3.8-thanksos2", Flavor::Full, None), "thanksos-7.3.8-thanksos2-full.efi");
    let (k, f, c) = parse_uki("thanksos-7.3.8-thanksos2+1-2.efi").unwrap();
    assert_eq!((k.as_str(), f, c.left), ("7.3.8-thanksos2", Flavor::Lean, Some(1)));
    let (k, f, _) = parse_uki("thanksos-7.3.8-thanksos2-full.efi").unwrap();
    assert_eq!((k.as_str(), f), ("7.3.8-thanksos2", Flavor::Full));
    assert!(parse_uki("other.efi").is_none());
    assert!(parse_uki("thanksos-.efi").is_none());
}

#[test]
fn version_order() {
    assert_eq!(vercmp("7.3.10-thanksos1", "7.3.9-thanksos1"), Ordering::Greater);
    assert_eq!(vercmp("7.3.8-thanksos2", "7.3.8-thanksos10"), Ordering::Less);
    assert_eq!(vercmp("7.0.0-48-generic", "7.0.0-48-generic"), Ordering::Equal);
    assert_eq!(vercmp("1.0~rc1", "1.0"), Ordering::Less);
    assert_eq!(vercmp("1.0", "1.0.1"), Ordering::Less);
    assert_eq!(vercmp("007", "7"), Ordering::Equal);
}

fn uki(kver: &str, flavor: Flavor, left: Option<u32>, done: u32) -> Entry {
    let (sort_key, id) = match flavor {
        Flavor::Lean => ("thanksos", format!("thanksos-{kver}.efi")),
        Flavor::Full => ("thanksos-x-full", format!("thanksos-{kver}-full.efi")),
    };
    Entry { id, sort_key: Some(sort_key.into()), version: Some(kver.into()), tries_left: left, tries_done: done }
}

#[test]
fn newest_lean_kernel_boots_and_a_bad_one_falls_back_to_the_previous() {
    let generic = Entry {
        id: "thanksos-generic-7.0.0-48-generic.conf".into(),
        sort_key: Some("thanksos-z-generic".into()),
        version: Some("7.0.0-48-generic".into()),
        tries_left: None,
        tries_done: 0,
    };
    let mut entries = vec![
        uki("7.3.8-thanksos2", Flavor::Lean, None, 0),
        uki("7.3.9-thanksos1", Flavor::Lean, Some(3), 0),
        uki("7.3.9-thanksos1", Flavor::Full, None, 0),
        generic.clone(),
    ];
    assert_eq!(select(&entries, "thanksos-*", None).unwrap().id, "thanksos-7.3.9-thanksos1.efi");
    // three failed starts: the new kernel's entry is bad, the previous kernel boots
    entries[1].tries_left = Some(0);
    entries[1].tries_done = 3;
    assert_eq!(select(&entries, "thanksos-*", None).unwrap().id, "thanksos-7.3.8-thanksos2.efi");
    // the one-shot fallback wins over everything
    assert_eq!(select(&entries, "thanksos-*", Some("thanksos-7.3.9-thanksos1-full.efi")).unwrap().id, "thanksos-7.3.9-thanksos1-full.efi");
    // a one-shot naming a missing entry is ignored
    assert_eq!(select(&entries, "thanksos-*", Some("gone.efi")).unwrap().id, "thanksos-7.3.8-thanksos2.efi");
    // the full-driver image and the Canonical kernel sort after every lean image
    let mut sorted = entries.clone();
    sorted.sort_by(compare);
    let ids: Vec<&str> = sorted.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["thanksos-7.3.8-thanksos2.efi", "thanksos-7.3.9-thanksos1-full.efi", "thanksos-generic-7.0.0-48-generic.conf", "thanksos-7.3.9-thanksos1.efi"]);
}

#[test]
fn globbing() {
    assert!(glob("thanksos-*", "thanksos-7.3.8-thanksos2.efi"));
    assert!(!glob("thanksos-*", "other.efi"));
    assert!(glob("a?c", "abc"));
    assert!(glob("*", ""));
}
