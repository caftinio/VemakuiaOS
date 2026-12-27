// Tests moved from src/memtools.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct Tmp(std::path::PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!(
            "thanksos-tm-mem-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn freed_text_is_honest_and_rounded() {
    assert_eq!(format_freed(655_360, false), "Freed 640 MB");
    assert_eq!(format_freed(655_360, true), "Звільнено 640 МБ");
    assert_eq!(format_freed(1535, false), "Freed 1 MB");
    assert_eq!(format_freed(1536, false), "Freed 2 MB");
    assert_eq!(format_freed(511, false), "Freed 0 MB — nothing to reclaim");
    assert_eq!(format_freed(0, true), "Звільнено 0 МБ — нічого звільняти");
}

#[test]
fn reply_and_errors_are_read_like_the_helper_sends_them() {
    let r = parse_reclaim_reply(r#"{"before_kb": 100, "after_kb": 2148, "freed_kb": 9999, "compacted": true}"#).unwrap();
    assert_eq!(r, Reclaimed { before_kb: 100, after_kb: 2148, freed_kb: 2048, compact_skipped: false });
    let r = parse_reclaim_reply(
        r#"{"before_kb": 100, "after_kb": 2148, "freed_kb": 2048, "compacted": false, "compact_skipped": true, "status": "x"}"#,
    )
    .unwrap();
    assert!(r.compact_skipped);
    assert_eq!(parse_reclaim_reply(r#"{"before_kb": 5000, "after_kb": 10}"#).unwrap().freed_kb, 0);
    assert!(parse_reclaim_reply("{}").is_err() && parse_reclaim_reply("x").is_err());
    let e = |n: &str| classify_error(n, "why");
    assert_eq!(e("io.github.thanksos.Memory1.Error.Dismissed"), ReclaimError::Dismissed);
    assert_eq!(e("io.github.thanksos.Memory1.Error.NotAuthorized"), ReclaimError::NotAuthorized);
    assert_eq!(e("io.github.thanksos.Memory1.Error.Busy"), ReclaimError::TooSoon);
    assert_eq!(
        classify_error(
            "io.github.thanksos.Memory1.Error.Busy",
            "Memory is being freed right now. Nothing else was started."
        ),
        ReclaimError::Running
    );
    assert_eq!(e("io.github.thanksos.Memory1.Error.AutomationSession"), ReclaimError::Automation);
    assert_eq!(e("org.freedesktop.DBus.Error.ServiceUnknown"), ReclaimError::NotInstalled);
    assert_eq!(e("io.github.thanksos.Memory1.Error.Failed"), ReclaimError::Failed("why".into()));
    // Another service's Dismissed is not ours.
    assert_eq!(e("io.example.Other.Error.Dismissed"), ReclaimError::Failed("why".into()));
}

#[test]
fn button_state_machine() {
    let mut s = FreeRamState::default();
    assert_eq!((s.button_label(false), s.status(false)), ("Free RAM", None));
    assert!(s.start());
    assert!(!s.start(), "a second click while running does nothing");
    assert_eq!(s.button_label(false), "Freeing…");
    assert_eq!(s.button_label(true), "Звільнення…");
    s.finish(Ok(Reclaimed { before_kb: 1, after_kb: 655_361, freed_kb: 655_360, compact_skipped: false }), false);
    assert_eq!(s.status(false), Some(("Freed 640 MB".into(), false)));
    // A game was running: the line says compaction was left out, and it is not an error.
    let mut g = FreeRamState::default();
    g.finish(Ok(Reclaimed { before_kb: 1, after_kb: 655_361, freed_kb: 655_360, compact_skipped: true }), false);
    assert_eq!(
        g.status(false),
        Some(("Freed 640 MB; not compacted: a game is running".into(), false))
    );
    assert_eq!(g.status(true), Some(("Звільнено 640 МБ; без ущільнення: працює гра".into(), false)));
    assert_eq!(s.button_label(false), "Free RAM");
    // Dismissing the password prompt quietly goes back to idle.
    assert!(s.start());
    s.finish(Err(ReclaimError::Dismissed), false);
    assert_eq!(s, FreeRamState::Idle);
    assert!(s.start());
    s.finish(Err(ReclaimError::TooSoon), true);
    assert_eq!(s.status(true), Some((tr_in(Str::TooSoon, true).to_string(), true)));
    assert!(s.start());
    s.finish(Err(ReclaimError::Failed("disk on fire".into())), false);
    assert_eq!(s.status(false), Some(("Could not free memory: disk on fire".into(), true)));
}

#[test]
fn every_string_has_both_languages() {
    for (k, en, uk) in STRINGS {
        assert!(!en.is_empty() && !uk.is_empty(), "{k:?}");
        assert_ne!(en, uk, "{k:?}");
        // Ukrainian letters only: none of the letters that exist only in Russian.
        assert!(!uk.chars().any(|c| "ыэёъЫЭЁЪ".contains(c)), "{k:?}: {uk}");
        let holes = |s: &str| {
            let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string())).collect();
            v.sort();
            v
        };
        assert_eq!(holes(en), holes(uk), "{k:?}: placeholders differ");
    }
    let mut keys = std::collections::HashSet::new();
    for (k, _, _) in STRINGS {
        assert!(keys.insert(format!("{k:?}")), "{k:?} is listed twice");
    }
    assert_eq!(tr_in(Str::FreeRam, true), "Звільнити RAM");
    assert_eq!(tr_in(Str::TrimApps, true), "Закрити неактивні програми…");
}

#[test]
fn wait_chain_texts_read_in_ukrainian() {
    for (en, uk) in WAIT_CHAIN {
        assert!(!uk.chars().any(|c| "ыэёъЫЭЁЪ".contains(c)), "{uk}");
        assert_ne!(en, uk);
    }
    let cases = [
        ("Waiting on pipe I/O", "Очікує на введення-виведення каналу"),
        ("Waiting on pipe (fd 3, inode 1234)", "Очікує на канал (fd 3, inode 1234)"),
        ("Waiting on file lock (/tmp/x.lock)", "Очікує на блокування файлу (/tmp/x.lock)"),
        ("Waiting on file lock", "Очікує на блокування файлу"),
        ("Idle — waiting for events (ep_poll)", "Простій — очікує подій (ep_poll)"),
        ("Sleeping (hrtimer_nanosleep)", "Сон (hrtimer_nanosleep)"),
        ("Waiting in read() on pipe (fd 0)", "Очікує в read() на pipe (fd 0)"),
        ("Waiting in ppoll() (do_sys_poll)", "Очікує в ppoll() (do_sys_poll)"),
        ("Holds other end of socket (running)", "Утримує інший кінець socket (виконується)"),
        ("Holds other end of pipe (waiting in pipe_read)", "Утримує інший кінець pipe (очікує в pipe_read)"),
        ("Waiting (0)", "Очікує (0)"),
        (
            "\"game\" is running normally and is not waiting for another process.",
            "«game» працює нормально й не очікує на інший процес.",
        ),
    ];
    for (en, uk) in cases {
        assert_eq!(wait_chain_text_in(en, true), uk);
        assert_eq!(wait_chain_text_in(en, false), en);
    }
    // Something unknown stays as it came.
    assert_eq!(wait_chain_text_in("Thread 42", true), "Thread 42");
}

#[test]
fn dialog_templates_keep_their_placeholders() {
    assert_eq!(
        tr_in(Str::EndHeading, true).replace("{name}", "game"),
        "Завершити «game»?"
    );
    for k in [Str::VerbStart, Str::VerbStop, Str::VerbRestart, Str::ScopeUser, Str::ScopeSystem, Str::SignOutBlocked] {
        assert!(!tr_in(k, true).is_empty() && !tr_in(k, false).is_empty(), "{k:?}");
    }
}

#[test]
fn background_call_wakes_poll_and_hands_over_its_answer() {
    let call = BgCall::spawn("t-mem", || 42u32).unwrap();
    let mut pfd = libc::pollfd { fd: call.fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    let n = unsafe { libc::poll(&mut pfd, 1, 5000) };
    assert_eq!(n, 1, "the eventfd must wake poll");
    assert_eq!(call.take(), Some(42));
    // Drained: the next poll would sleep again.
    let mut pfd = libc::pollfd { fd: call.fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    assert_eq!(unsafe { libc::poll(&mut pfd, 1, 0) }, 0);
    assert_eq!(call.take(), None);
}

/// A private `dbus-daemon` and a stand-in `Memory1` object answer like the helper does.
#[test]
fn client_talks_to_a_stand_in_helper_on_a_private_bus() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    struct Daemon(std::process::Child);
    impl Drop for Daemon {
        fn drop(&mut self) {
            // Our own child, by PID.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let t = Tmp::new("bus");
    let conf = t.0.join("bus.conf");
    fs::write(
        &conf,
        format!(
            "<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>",
            t.0.join("bus").display()
        ),
    )
    .unwrap();
    let Ok(child) = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", conf.display()))
        .args(["--nofork", "--print-address=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        eprintln!("dbus-daemon is not available; skipped");
        return;
    };
    let mut daemon = Daemon(child);
    let mut addr = String::new();
    BufReader::new(daemon.0.stdout.take().unwrap()).read_line(&mut addr).unwrap();
    let addr = addr.trim().to_string();

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "io.github.thanksos.Memory1.Error")]
    enum StandInError {
        #[zbus(error)]
        ZBus(zbus::Error),
        Dismissed(String),
        Busy(String),
    }

    struct StandIn {
        answers: std::sync::Mutex<Vec<Result<String, StandInError>>>,
    }

    #[zbus::interface(name = "io.github.thanksos.Memory1")]
    impl StandIn {
        #[zbus(name = "ReclaimMemory")]
        fn reclaim_memory(&self) -> Result<String, StandInError> {
            self.answers.lock().unwrap().remove(0)
        }
    }

    let answers = vec![
        Ok(r#"{"before_kb": 1000, "after_kb": 656360, "freed_kb": 655360, "compacted": true}"#.to_string()),
        Err(StandInError::Dismissed("closed".into())),
        Err(StandInError::Busy("wait".into())),
    ];
    let server = crate::bus::builder_for_address(&addr)
        .unwrap()
        .name(MEMORY_DEST)
        .unwrap()
        .serve_at(MEMORY_PATH, StandIn { answers: std::sync::Mutex::new(answers) })
        .unwrap()
        .build()
        .unwrap();
    let client = crate::bus::builder_for_address(&addr).unwrap().build().unwrap();
    assert_eq!(
        reclaim_memory_on(&client),
        Ok(Reclaimed { before_kb: 1000, after_kb: 656360, freed_kb: 655360, compact_skipped: false })
    );
    assert_eq!(reclaim_memory_on(&client), Err(ReclaimError::Dismissed));
    assert_eq!(reclaim_memory_on(&client), Err(ReclaimError::TooSoon));
    drop(server);
    // The bus drops the name a moment after the owner's connection closes; a call sent in
    // between reaches the leaving owner. Wait until the name is really gone.
    let dbus = zbus::blocking::fdo::DBusProxy::new(&client).unwrap();
    let name = zbus::names::BusName::try_from(MEMORY_DEST).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while dbus.name_has_owner(name.clone()).unwrap_or(false) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Nobody owns the name any more: the service is missing.
    assert_eq!(reclaim_memory_on(&client), Err(ReclaimError::NotInstalled));
}
