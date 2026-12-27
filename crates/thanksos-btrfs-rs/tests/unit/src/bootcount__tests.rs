// Tests moved from src/bootcount.rs (module `tests`). Compiled only in test builds.
use super::*;

fn trials() -> Vec<String> {
    vec!["thanksos-snap-20261209-211400".into(), "thanksos-snap-20261209-211400-k1".into()]
}

/// One boot: the menu choice, then (only for a Linux system entry) the count.
fn boot(env: &Env, linux: bool) -> (Start, Env) {
    let (s, after) = grub_start(env, true, &trials(), true);
    let after = if linux && s.choice == Choice::Default { linux_start(&after) } else { after };
    (s, after)
}

#[test]
fn two_unblessed_starts_fall_back_on_the_third() {
    let mut env = Env::new();
    // An update was installed; the machine restarts into a broken desktop and nobody blesses it.
    let (s1, e1) = boot(&env, true);
    assert_eq!(s1, Start { choice: Choice::Default, menu_visible: false });
    let (s2, e2) = boot(&e1, true);
    assert_eq!(s2, Start { choice: Choice::Default, menu_visible: true });
    let (s3, e3) = boot(&e2, true);
    assert_eq!(s3, Start { choice: Choice::Fallback, menu_visible: true });
    // It keeps starting the working snapshot until the user decides.
    let (s4, _) = boot(&e3, true);
    assert_eq!(s4.choice, Choice::Fallback);
    // A healthy start resets everything.
    env = e3;
    bless(&mut env).unwrap();
    let (s5, e5) = boot(&env, true);
    assert_eq!(s5, Start { choice: Choice::Default, menu_visible: false });
    assert_eq!(tries(&e5), 1);
}

#[test]
fn blessed_starts_never_fall_back() {
    let mut env = Env::new();
    for _ in 0..10 {
        let (s, mut after) = boot(&env, true);
        assert_eq!(s.choice, Choice::Default);
        bless(&mut after).unwrap();
        env = after;
    }
}

/// Windows, the firmware setup, a recovery entry or a trial picked by hand: no Linux system
/// start, no count. Any number of them never makes the next normal start fall back.
#[test]
fn starts_that_are_not_thanksos_os_never_count() {
    let mut env = Env::new();
    for _ in 0..5 {
        let (s, after) = boot(&env, false);
        assert_eq!(s.choice, Choice::Default);
        env = after;
    }
    assert_eq!(tries(&env), 0);
    let (s, _) = boot(&env, true);
    assert_eq!(s, Start { choice: Choice::Default, menu_visible: false });
    // The script counts only in recordfail, never at the top, and skips recovery entries.
    let script = grub_script("1A2B-3C4D", true, &trials(), false);
    let top = script.split("function thanksos_count_start").next().unwrap();
    assert!(!top.contains(&format!("set {TRIES}=")), "the menu itself never counts:\n{top}");
    assert!(!top.contains(&format!("save_env -f \"$thanksos_env\" {TRIES}")));
    assert!(script.contains("function recordfail {") && script.contains("  thanksos_count_start\n"));
    assert!(script.contains("if regexp \"recovery\" \"$chosen\"; then return; fi"));
    // Entries inside a submenu (the distribution's "Advanced options") run in a new GRUB context
    // that only sees exported variables: the counter must be exported to count there too.
    assert!(script.contains("  export thanksos_env\n") && script.contains("  export thanksos_tries\n"));
    // On btrfs /boot GRUB cannot save its own grubenv: recordfail stays as the distribution has it.
    assert!(!script.contains("save_env recordfail"));
    assert!(grub_script("1A2B-3C4D", true, &trials(), true).contains("save_env recordfail"));
}

#[test]
fn without_a_previous_snapshot_the_menu_just_shows() {
    let mut env = Env::new();
    env.set(TRIES, "2").unwrap();
    assert_eq!(grub_start(&env, false, &trials(), true).0, Start { choice: Choice::Default, menu_visible: true });
}

#[test]
fn one_shot_selects_the_submenu_entry_once_and_only_a_real_trial() {
    let mut env = Env::new();
    boot_once(&mut env, "thanksos-snap-20261209-211400").unwrap();
    let (s, after) = grub_start(&env, true, &trials(), true);
    assert_eq!(s.choice, Choice::OneShot("thanksos-snapshots>thanksos-snap-20261209-211400".into()));
    assert_eq!(after.get(NEXT), Some(""));
    assert_eq!(grub_start(&after, true, &trials(), true).0.choice, Choice::Default);
    // The clear could not be saved: not used (never replayed), the block is as it was.
    let (s, kept) = grub_start(&env, true, &trials(), false);
    assert_eq!(s.choice, Choice::Default);
    assert_eq!(kept.get(NEXT), Some("thanksos-snap-20261209-211400"));
    // An entry this menu does not have (deleted snapshot): cleared, the normal start runs.
    let mut gone = Env::new();
    boot_once(&mut gone, "thanksos-snap-20200101-000000").unwrap();
    let (s, after) = grub_start(&gone, true, &trials(), true);
    assert_eq!(s.choice, Choice::Default);
    assert_eq!(after.get(NEXT), Some(""));
    for bad in ["menuentry", "thanksos-snap-x;reboot", "thanksos-snap-$x", "", PREV_ENTRY, "thanksos-snap-20261209-211400-r"] {
        assert!(boot_once(&mut env, bad).is_err(), "{bad}");
    }
    reset(&mut env).unwrap();
    assert_eq!((env.get(TRIES), env.get(NEXT)), (Some("0"), Some("")));
    // The block stays inside its 1024 bytes.
    assert_eq!(env.encode().unwrap().len(), 1024);
}

#[test]
#[ignore = "prints the script"]
fn print_script() {
    println!("{}", grub_script("1A2B-3C4D", true, &trials(), false));
}

#[test]
fn garbage_counter_counts_as_zero() {
    let mut env = Env::new();
    env.set(TRIES, "7").unwrap();
    assert_eq!(tries(&env), 0);
    assert_eq!(grub_start(&env, true, &trials(), true).0.choice, Choice::Default);
    assert_eq!(tries(&linux_start(&env)), 1);
}

#[test]
fn the_script_matches_the_model() {
    let s = grub_script("1A2B-3C4D", true, &trials(), false);
    assert!(s.contains("search --no-floppy --fs-uuid --set=thanksos_esp 1A2B-3C4D\n"));
    assert!(s.contains("load_env -f \"$thanksos_env\" thanksos_tries thanksos_next"));
    assert!(s.contains(&format!("elif [ \"$thanksos_tries\" = \"{FALLBACK_AFTER}\" ]")));
    // If the snapshot entry itself cannot load, GRUB falls back to the normal first entry.
    assert!(s.contains("set default=\"thanksos-snap-prev\"; set fallback=\"0\"; set thanksos_auto=1;"));
    assert!(s.contains("set timeout=10"));
    // The one-shot: cleared and saved first, then matched against the real trial entries, and
    // selected with its full submenu path.
    let clear = s.find("if save_env -f \"$thanksos_env\" thanksos_next; then").unwrap();
    let select = s.find("set default=\"thanksos-snapshots>$thanksos_e\"").unwrap();
    assert!(clear < select);
    assert!(s.contains("for thanksos_e in thanksos-snap-20261209-211400 thanksos-snap-20261209-211400-k1; do"));
    assert!(!s.contains("set default=\"${thanksos_next}\""), "a bare child id never reaches default");
    assert!(s.contains("save_env -f \"$thanksos_env\" thanksos_tries"));
    assert!(!grub_script("x", false, &[], false).contains("thanksos-snap-prev"));
    assert!(!grub_script("x", false, &[], false).contains("for thanksos_e"));
    // Nothing from the caller reaches the script unfiltered.
    assert!(!grub_script("1A2B\"; reboot; \"", true, &[], false).contains("reboot"));
    assert!(!grub_script("1A2B", true, &["thanksos-snap-x;reboot".into(), "thanksos-snap-1-r".into()], false).contains("reboot"));
    assert!(!grub_script("1A2B", true, &["thanksos-snap-1-r".into()], false).contains("thanksos-snap-1-r"));
    assert_eq!(s.matches('{').count(), s.matches('}').count());
}

/// GRUB's own parser accepts every variant (skipped where `grub-script-check` is missing).
#[test]
fn grub_script_check_accepts_the_script() {
    let tool = ["/usr/bin/grub-script-check", "/usr/sbin/grub-script-check"].into_iter().find(|p| std::path::Path::new(p).is_file());
    let Some(tool) = tool else { return };
    for (prev, t, w) in [(true, trials(), false), (false, vec![], true), (true, vec![], true)] {
        let dir = std::env::temp_dir().join(format!("thanksos-bootcount-{}-{prev}-{}-{w}", std::process::id(), t.len()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.cfg");
        std::fs::write(&f, grub_script("1A2B-3C4D", prev, &t, w)).unwrap();
        let out = std::process::Command::new(tool).arg(&f).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
