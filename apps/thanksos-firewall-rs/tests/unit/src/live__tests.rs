// Tests moved from src/live.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn deltas_merge_and_keep_keys() {
    let mut st = LiveState::default();
    st.apply(demo_mock_live());
    assert_eq!(st.conns.len(), 7);
    assert_eq!(st.events.len(), 3);
    let d = MonitorDelta {
        seq: 2,
        full: false,
        gone: vec!["a7".into()],
        upsert: vec![LiveConn { key: "a8".into(), pid: 9, proto: "TCP".into(), remote: "1.1.1.1".into(), ..Default::default() }],
        ..Default::default()
    };
    st.apply(d);
    assert!(!st.conns.contains_key("a7"));
    assert!(st.conns.contains_key("a8"));
    assert_eq!(st.seq, 2);
    // A full reply replaces everything.
    st.apply(MonitorDelta { seq: 3, full: true, ..Default::default() });
    assert!(st.conns.is_empty());
}

#[test]
fn grouping_filters_and_search() {
    let mut st = LiveState::default();
    st.apply(demo_mock_live());
    let lines = st.lines(0, true);
    let apps: Vec<_> = lines.iter().filter_map(|l| if let LiveLine::App(a) = l { Some(a.name.clone()) } else { None }).collect();
    assert_eq!(apps.len(), 4);
    assert!(lines.iter().all(|l| matches!(l, LiveLine::App(_))));
    st.expanded.insert("/usr/lib/browser/browser".into());
    assert_eq!(st.lines(0, true).len(), 4 + 3);
    st.group_by_app = false;
    st.filter = LiveFilter::Udp;
    assert_eq!(st.lines(0, true).len(), 2);
    st.filter = LiveFilter::All;
    st.search = "game.example".into();
    assert_eq!(st.lines(0, true).len(), 1);
    st.search.clear();
    // Sorting by remote port, descending.
    let l = st.lines(8, false);
    let first = match &l[0] { LiveLine::Conn(k) => st.conns[k].rport, _ => 0 };
    assert_eq!(first, 27016);
}

#[test]
fn events_are_capped() {
    let mut st = LiveState::default();
    for i in 0..(MAX_EVENTS + 50) {
        st.apply(MonitorDelta { events: vec![BlockedEvent { pid: i as u32, ..Default::default() }], ..Default::default() });
    }
    assert_eq!(st.events.len(), MAX_EVENTS);
    assert_eq!(st.events.front().unwrap().pid as usize, MAX_EVENTS + 49);
}

#[test]
fn clock_runs_only_while_watched() {
    assert_eq!(wanted_clock(true, false, true, false, true), ClockMode::Live);
    assert_eq!(wanted_clock(true, false, true, false, false), ClockMode::Live);
    assert_eq!(wanted_clock(false, false, true, false, true), ClockMode::Closing);
    assert_eq!(wanted_clock(true, true, true, false, true), ClockMode::Closing);
    assert_eq!(wanted_clock(true, false, false, false, true), ClockMode::Closing);
    assert_eq!(wanted_clock(true, false, true, true, true), ClockMode::Closing);
    assert_eq!(wanted_clock(false, false, false, false, false), ClockMode::Off);
    let mut c = LiveClock::new();
    assert!(c.fd().is_none());
    c.set(ClockMode::Live);
    assert!(c.fd().is_some());
    assert!(!c.fired());
    c.set(ClockMode::Off);
    assert!(c.fd().is_none());
}

#[test]
fn replies_of_an_old_session_are_dropped() {
    let mut st = LiveState::default();
    // Session 2 is open; session 1's late failure must not touch it.
    assert_eq!(st.take_reply(Some(2), 1, LiveMsg::Failed("old".into())), LiveOutcome::Stale);
    assert!(st.error.is_none() && st.retry_after.is_none());
    // Nor may its late delta fill the new session.
    assert_eq!(st.take_reply(Some(2), 1, LiveMsg::Delta(demo_mock_live())), LiveOutcome::Stale);
    assert!(st.conns.is_empty() && st.seq == 0);
    // With no session open everything is stale.
    assert_eq!(st.take_reply(None, 2, LiveMsg::Failed("x".into())), LiveOutcome::Stale);
    // The open session's replies land.
    assert_eq!(st.take_reply(Some(2), 2, LiveMsg::Delta(demo_mock_live())), LiveOutcome::Applied);
    assert_eq!(st.conns.len(), 7);
    assert_eq!(st.take_reply(Some(2), 2, LiveMsg::Failed("gone".into())), LiveOutcome::Failed);
    assert_eq!(st.error.as_deref(), Some("gone"));
    assert!(st.retry_after.is_some());
}

#[test]
fn late_status_reads_do_not_overwrite_newer_ones() {
    let mut st = LiveState::default();
    assert!(st.accept_guard_read(1));
    assert!(st.accept_guard_read(3));
    assert!(!st.accept_guard_read(2));
    assert!(st.accept_guard_read(3));
}

#[test]
fn undo_bar_only_after_the_helper_accepted() {
    let mut st = LiveState::default();
    // Refused (agent gate, polkit, helper error): no bar.
    st.settle_undo(UndoBar::Show, "Blocked Game", false);
    assert!(st.undo_bar.is_none() && !st.undo_visible());
    st.settle_undo(UndoBar::Show, "Blocked Game", true);
    assert_eq!(st.undo_bar.as_ref().map(|b| b.0.as_str()), Some("Blocked Game"));
    assert!(st.undo_visible() && st.has_countdown());
    // A refused undo leaves the bar; an accepted one removes it.
    st.settle_undo(UndoBar::Clear, "Undo", false);
    assert!(st.undo_bar.is_some());
    st.settle_undo(UndoBar::Keep, "Options", true);
    assert!(st.undo_bar.is_some());
    st.settle_undo(UndoBar::Clear, "Undo", true);
    assert!(st.undo_bar.is_none());
    // An old bar stops counting down.
    st.undo_bar = Some(("x".into(), std::time::Instant::now() - std::time::Duration::from_secs(UNDO_SECS + 1)));
    assert!(!st.undo_visible() && !st.has_countdown());
    st.status.pending = Some(PendingGen { generation: 2, previous: 1, deadline: 0 });
    assert!(st.has_countdown());
}

#[test]
fn countdown_ticks_where_the_live_clock_does_not() {
    // App Network Access with a bar: ticks.
    assert!(wanted_countdown(true, true, true, ClockMode::Off));
    assert!(wanted_countdown(true, true, true, ClockMode::Closing));
    // The live clock already repaints.
    assert!(!wanted_countdown(true, true, true, ClockMode::Live));
    // Not on screen, not a guard view, or nothing counting down: no wakeups.
    assert!(!wanted_countdown(false, true, true, ClockMode::Off));
    assert!(!wanted_countdown(true, false, true, ClockMode::Off));
    assert!(!wanted_countdown(true, true, false, ClockMode::Off));
}

#[test]
fn shown_names_are_printable_and_selections_absolute() {
    assert_eq!(printable("/opt/a\nb\u{1b}[31m"), "/opt/a?b?[31m");
    assert_eq!(printable("evil\u{202e}gpj.exe"), "evil?gpj.exe");
    assert_eq!(printable("/usr/bin/ssh"), "/usr/bin/ssh");
    assert_eq!(printable("Програма"), "Програма");
    assert!(selectable_path("/usr/bin/ssh"));
    assert!(!selectable_path("--help"));
    assert!(!selectable_path("relative/path"));
    assert!(!selectable_path(""));
    assert!(!selectable_path("/a\nb"));
}

#[ignore = "locale pack cut"]
#[test]
fn texts() {
    assert_eq!(bytes_text(None), "\u{2014}");
    assert_eq!(bytes_text(Some(512)), "512 B");
    assert_eq!(bytes_text(Some(2048)), "2.0 KB");
    assert_eq!(mono_to_clock(0), "\u{2014}");
    assert_eq!(mono_to_clock(1).len(), 8);
    let st = parse_status(&demo_status_json());
    assert!(st.loaded && st.hooks.len() == 8 && st.generation == 41);
    let rules = parse_rules(&demo_rules_json());
    assert_eq!(rules.len(), 4);
    assert_eq!(rules[2].matcher, "exe+children");
    assert_eq!(parse_rules("x"), Vec::new());
    let v = json!({"critical": {"en": "a", "uk": "б"}, "interpreter": null});
    assert_eq!(identify_warnings(&v, true), (Some("б".into()), None));
}
