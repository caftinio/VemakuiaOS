// Tests moved from src/audio_link.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::pulse::fake::{FakeServer, FakeState, TestDir};

/// A private temp directory (`.path()`), removed at the end of the test.
fn dir(tag: &str) -> TestDir {
    TestDir::new(&format!("tb-link-{tag}")).unwrap()
}

impl AudioLink {
    fn with_path(path: Option<PathBuf>, mic_ignore: Vec<String>) -> Self {
        let routes = path.as_ref().map_or_else(
            || std::env::temp_dir().join("thanksos-tb-link-none/app-routing.json"),
            |p| p.with_file_name("app-routing.json"),
        );
        Self::with_paths(path, routes, mic_ignore)
    }
}

/// Pump the link until `ok` (each step polls its socket like the taskbar loop does).
fn pump(link: &mut AudioLink, mut ok: impl FnMut(&AudioLink) -> bool) -> Changes {
    let mut all = Changes::default();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ok(link) {
        assert!(Instant::now() < deadline, "timed out");
        let (fd, ev) = link.session_fd();
        let wfd = link.watch_fd();
        let mut fds = [
            libc::pollfd { fd, events: ev, revents: 0 },
            libc::pollfd { fd: wfd, events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: two valid pollfds (negative fds are ignored by poll).
        unsafe { libc::poll(fds.as_mut_ptr(), 2, 50) };
        if fds[0].revents != 0 {
            all.merge(link.on_session_ready(fds[0].revents));
        }
        if fds[1].revents != 0 {
            all.merge(link.on_watch_ready());
        }
        all.merge(link.on_tick());
    }
    all
}

fn quiet(link: &AudioLink, ms: i32) -> bool {
    let (fd, ev) = link.session_fd();
    let mut p = libc::pollfd { fd, events: ev, revents: 0 };
    // SAFETY: one valid pollfd.
    unsafe { libc::poll(&mut p, 1, ms) == 0 }
}

#[test]
fn unit_tests_never_reach_the_real_server() {
    if std::env::var_os(STANDIN_VAR).is_none() {
        assert_eq!(socket_path(), None);
    }
}

#[test]
fn tray_follows_external_changes_and_idles_silently() {
    let d = dir("tray");
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    assert!(link.connected());
    pump(&mut link, |l| l.master().is_some());
    assert_eq!(link.master(), Some((60, false)));
    // Closed flyout without routes: no stream events subscribed.
    assert!(srv.log().contains(&"subscribe 0x8b".to_string()), "{:?}", srv.log());
    assert!(quiet(&link, 100), "idle link must not wake up");

    // Another app changes the default output: the tray follows.
    let mut other = pulse::Client::connect(srv.path(), "o", "o").unwrap();
    other.act(Request::SetSinkVolume(Target::Name("spk".into()), Vol::flat(2, 25).0)).unwrap();
    let ch = pump(&mut link, |l| l.master() == Some((25, false)));
    assert!(ch.master);
    other.act(Request::SetSinkMute(Target::Name("spk".into()), true)).unwrap();
    pump(&mut link, |l| l.master() == Some((25, true)));
    other.act(Request::SetDefaultSink("hp".into())).unwrap();
    pump(&mut link, |l| l.master() == Some((40, false)));
    // A stream change is not even delivered while the flyout is closed.
    srv.state().add_sink_input(10, "Player", "player", 1, 50);
    other.act(Request::SetSinkInputMute(10, true)).unwrap();
    assert!(quiet(&link, 100));
}

#[test]
fn set_master_unmutes_and_keeps_balance() {
    let d = dir("master");
    let mut st = FakeState::typical();
    st.sinks[0].mute = true;
    st.sinks[0].volume = vec![0x10000, 0x8000];
    let srv = FakeServer::start(&d.path().join("native"), st).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master().is_some());
    srv.clear_log();
    link.set_master(50, true);
    pump(&mut link, |l| l.settled());
    assert_eq!(srv.log(), ["set-sink-mute spk 0", "set-sink-volume spk 50%"]);
    let s = &srv.state().sinks[0];
    assert!(!s.mute);
    assert_eq!(s.volume, vec![0x8000, 0x4000], "balance kept");
}

#[test]
fn slider_drag_has_one_request_in_flight() {
    let d = dir("drag");
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master().is_some());
    srv.clear_log();
    for pct in [61, 62, 63, 64, 65, 66, 67, 68, 69, 70] {
        link.set_master(pct, false);
    }
    pump(&mut link, |l| l.settled());
    let log = srv.log();
    assert!(log.len() <= 2, "motion events must coalesce: {log:?}");
    assert_eq!(log.last().map(String::as_str), Some("set-sink-volume spk 70%"));
    assert_eq!(link.master(), Some((70, false)));
}

#[test]
fn routes_follow_new_streams_and_reconnect_after_restart() {
    let d = dir("routes");
    let routes = d.path().join("cfg/app-routing.json");
    routing::remember(&routes, "voice-app", Some("hp")).unwrap();
    let sock = d.path().join("run/native");
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    let mut st = FakeState::typical();
    st.add_sink_input(10, "Voice", "voice-app", 1, 50);
    let srv = FakeServer::start(&sock, st).unwrap();
    let mut link = AudioLink::with_paths(Some(sock.clone()), routes, vec![]);
    assert_eq!(link.routes().get("voice-app").map(String::as_str), Some("hp"));
    // Connect: every stream goes to its remembered output.
    pump(&mut link, |_| srv.log().iter().any(|l| l == "move-sink-input 10 hp"));
    // A new stream of the same app.
    srv.state().add_sink_input(11, "Voice", "voice-app", 1, 50);
    srv.push_event(0x02, 11);
    pump(&mut link, |_| srv.log().iter().any(|l| l == "move-sink-input 11 hp"));

    // The server goes away and comes back: the link reconnects on its own.
    let st = srv.state().clone();
    drop(srv);
    pump(&mut link, |l| !l.connected());
    assert!(link.watch_fd() >= 0, "waits with inotify");
    assert!(link.retry_timeout_ms().is_some(), "and a retry timer");
    let srv = FakeServer::start(&sock, st).unwrap();
    let ch = pump(&mut link, |l| l.connected() && l.master().is_some());
    assert!(ch.link);
    assert_eq!((link.watch_fd(), link.retry_timeout_ms()), (-1, None), "connected: no wakeups");
    drop(srv);
}

#[test]
fn reconnect_backoff_doubles_to_a_cap() {
    let mut d = Duration::ZERO;
    let mut seen = Vec::new();
    for _ in 0..8 {
        d = if d.is_zero() { FIRST_BACKOFF } else { next_backoff(d) };
        seen.push(d.as_millis());
    }
    assert_eq!(seen, [250, 500, 1000, 2000, 4000, 8000, 8000, 8000]);
}

#[test]
fn reconnects_when_the_socket_never_goes_away() {
    // A socket-activated server restarting: the socket file stays, so the directory watch
    // sees nothing, and for a moment connections are closed at once.
    let d = dir("activated");
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master().is_some());
    srv.refuse(true);
    srv.drop_clients();
    pump(&mut link, |l| !l.connected());
    assert!(link.retry_timeout_ms().is_some_and(|ms| ms <= 250), "first retry soon");
    // Refused retries back off.
    let t = Instant::now();
    pump(&mut link, |l| t.elapsed() > Duration::from_millis(900) || l.connected());
    assert!(!link.connected());
    assert!(link.backoff > Duration::from_millis(500), "{:?}", link.backoff);
    srv.refuse(false);
    let ch = pump(&mut link, |l| l.connected() && l.master().is_some());
    assert!(ch.link);
    assert_eq!((link.watch_fd(), link.retry_timeout_ms()), (-1, None), "connected: no wakeups");
    assert_eq!(link.backoff, FIRST_BACKOFF);
}

#[test]
fn the_socket_directory_is_created_private() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("perm");
    let sock = d.path().join("rt/pulse/native");
    let link = AudioLink::with_path(Some(sock.clone()), vec![]);
    assert!(!link.connected());
    for p in [d.path().join("rt"), d.path().join("rt/pulse")] {
        let mode = std::fs::metadata(&p).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", p.display());
    }
}

#[test]
fn a_stream_announced_during_a_refresh_still_gets_its_route() {
    let d = dir("race");
    let routes = d.path().join("cfg/app-routing.json");
    routing::remember(&routes, "voice-app", Some("hp")).unwrap();
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    let mut link = AudioLink::with_paths(Some(srv.path().to_path_buf()), routes, vec![]);
    pump(&mut link, |l| l.synced && l.refresh_tags.is_empty());
    // A refresh of the outputs goes out, then a stream starts and its event is read before
    // that refresh's reply, which cannot list it.
    link.need = NEED_SINKS;
    link.request_refresh();
    srv.state().add_sink_input(11, "Voice", "voice-app", 1, 50);
    link.on_event(Facility::SinkInput, EventKind::New, 11);
    pump(&mut link, |_| srv.log().iter().any(|l| l == "move-sink-input 11 hp"));
}

#[test]
fn a_new_output_is_routed_to_with_the_flyout_open() {
    let d = dir("newsink");
    let routes = d.path().join("cfg/app-routing.json");
    routing::remember(&routes, "voice-app", Some("usb")).unwrap();
    let mut st = FakeState::typical();
    st.add_sink_input(10, "Voice", "voice-app", 1, 50);
    let srv = FakeServer::start(&d.path().join("native"), st).unwrap();
    let mut link = AudioLink::with_paths(Some(srv.path().to_path_buf()), routes, vec![]);
    pump(&mut link, |l| l.synced && l.refresh_tags.is_empty());
    link.set_flyout_open(true);
    assert!(!srv.log().iter().any(|l| l.starts_with("move-sink-input")));
    // The remembered headset is plugged in while the flyout is open.
    srv.state().add_sink(5, "usb", "USB Headset", 50);
    srv.push_event(0x00, 5);
    pump(&mut link, |_| srv.log().iter().any(|l| l == "move-sink-input 10 usb"));
}

#[test]
fn optimistic_changes_survive_a_refresh_already_on_its_way() {
    let d = dir("optimistic");
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master() == Some((60, false)) && l.refresh_tags.is_empty());
    // This refresh was sent before the clicks below, so it still shows the old state.
    link.need = NEED_SERVER | NEED_SINKS | NEED_SOURCES;
    link.request_refresh();
    link.set_master_mute(true);
    link.set_mic_mute(true);
    let mut flips = 0;
    pump(&mut link, |l| {
        if l.master().is_some_and(|m| !m.1) || !l.snapshot().default_source().is_some_and(|s| s.mute) {
            flips += 1;
        }
        l.refresh_tags.is_empty() && l.optimistic.is_empty()
    });
    assert_eq!(flips, 0, "never shown unmuted again");
    assert!(srv.state().sinks[0].mute && srv.state().sources[0].mute);

    link.need = NEED_SERVER;
    link.request_refresh();
    link.set_default_sink("hp");
    let mut flips = 0;
    pump(&mut link, |l| {
        if l.snapshot().server.default_sink != "hp" {
            flips += 1;
        }
        l.refresh_tags.is_empty() && l.optimistic.is_empty()
    });
    assert_eq!(flips, 0);
    assert_eq!(link.master(), Some((40, false)));
}

#[test]
fn balance_survives_a_drag_through_zero() {
    let d = dir("balance");
    let mut st = FakeState::typical();
    st.sinks[0].volume = vec![0x10000, 0x8000];
    st.add_sink_input(10, "Player", "player", 1, 0);
    st.sink_inputs[0].volume = vec![0x4000, 0x10000];
    let srv = FakeServer::start(&d.path().join("native"), st).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master().is_some());
    link.set_flyout_open(true);
    for pct in [40, 10, 0] {
        link.set_master(pct, false);
        link.set_stream(10, pct, false);
    }
    pump(&mut link, |l| l.settled());
    assert_eq!(srv.state().sinks[0].volume, vec![0, 0]);
    // The server's echo of the silence arrives before the drag goes up again.
    pump(&mut link, |l| l.snapshot().sinks[0].volume == [0, 0] && l.refresh_tags.is_empty());
    link.set_master(50, false);
    link.set_stream(10, 100, false);
    pump(&mut link, |l| l.settled());
    assert_eq!(srv.state().sinks[0].volume, vec![0x8000, 0x4000], "balance kept");
    assert_eq!(srv.state().sink_inputs[0].volume, vec![0x4000, 0x10000]);
}

#[test]
fn a_test_binary_never_resolves_the_real_socket_without_session_markers() {
    use thanksos_common_rs::pulse::client::{server_path_in, Probe};
    let rt = dir("rt");
    // No automation or harness variables at all: only what a plain shell might have.
    let vars = vec![("XDG_RUNTIME_DIR".into(), rt.path().as_os_str().to_owned()), ("HOME".into(), "/nonexistent".into())];
    let me = Probe { vars: vars.clone(), exe: std::env::current_exe().ok(), args: vec!["t".into()] };
    assert!(me.under_test(), "{:?}", me.exe);
    assert_eq!(server_path_in(STANDIN_VAR, true, &me), None);
    assert!(Probe::current().under_test());
    // The same environment in the installed program does use the server.
    let app = Probe {
        vars,
        exe: Some("/usr/libexec/thanksos/thanksos-shell-bin".into()),
        args: vec!["thanksos-taskbar".into()],
    };
    assert_eq!(server_path_in(STANDIN_VAR, true, &app), Some(rt.path().join("pulse/native")));
}

#[test]
fn microphone_indicator_ignores_monitors_paused_and_own_filters() {
    let d = dir("mic");
    let mut st = FakeState::typical();
    st.add_source_output(20, "Meter", "meter", 4, 100);
    let srv = FakeServer::start(&d.path().join("native"), st).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec!["ignored-app".into()]);
    pump(&mut link, |l| l.master().is_some());
    assert_eq!(link.mic_state(), (false, false), "monitor capture is not a microphone");

    let mut gate = pulse::SourceOutputInfo { index: 21, source: 3, ..Default::default() };
    gate.props.set("node.name", "thanksos_mic_gate.capture");
    srv.state().source_outputs.push(gate);
    srv.state().add_source_output(22, "Ignored", "ignored-app", 3, 100);
    srv.push_event(0x03, 21);
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(200) {
        pump(&mut link, |_| true);
        let _ = link.on_session_ready(libc::POLLIN);
    }
    assert_eq!(link.mic_state(), (false, false));

    srv.state().add_source_output(23, "gpu-screen-recorder", "gpu-screen-recorder", 3, 100);
    srv.push_event(0x03, 23);
    pump(&mut link, |l| l.mic_state() == (true, true));
}

#[test]
fn opening_the_flyout_reads_everything_at_once() {
    let d = dir("open");
    let mut st = FakeState::typical();
    st.add_sink_input(10, "Player", "player", 1, 80);
    st.add_source_output(20, "Rec", "rec", 3, 100);
    let srv = FakeServer::start(&d.path().join("native"), st).unwrap();
    let mut link = AudioLink::with_path(Some(srv.path().to_path_buf()), vec![]);
    pump(&mut link, |l| l.master().is_some());
    let t = Instant::now();
    link.set_flyout_open(true);
    let took = t.elapsed();
    assert_eq!(link.snapshot().sink_inputs.len(), 1);
    assert_eq!(link.snapshot().source_outputs.len(), 1);
    assert!(took < Duration::from_millis(50), "{took:?}");
    // Open: stream changes are delivered and refresh the model.
    let mut other = pulse::Client::connect(srv.path(), "o", "o").unwrap();
    other.act(Request::SetSinkInputVolume(10, Vol::flat(2, 30).0)).unwrap();
    let ch = pump(&mut link, |l| Vol(l.snapshot().sink_inputs[0].volume.clone()).pct() == 30);
    assert!(ch.mixer);
    link.set_flyout_open(false);
    pump(&mut link, |_| srv.log().iter().filter(|l| l.starts_with("subscribe")).count() >= 3);
    assert_eq!(srv.log().iter().rfind(|l| l.starts_with("subscribe")).unwrap(), "subscribe 0x8b");
}

/// Against an isolated pipewire-pulse (never the user's): `THANKSOS_PULSE_CONFORMANCE` names its
/// socket. The tray follows a volume set by another client, a new stream of a routed app is
/// moved to its remembered output.
#[test]
#[ignore]
fn conformance_with_isolated_pipewire_pulse() {
    let Some(sock) = std::env::var_os("THANKSOS_PULSE_CONFORMANCE").map(PathBuf::from) else { return };
    let d = dir("conf");
    let routes = d.path().join("app-routing.json");
    let mut probe = pulse::Client::connect(&sock, "probe", "probe").unwrap();
    let snap = probe.snapshot().unwrap();
    let other_sink = snap.sinks.iter().find(|s| s.name != snap.server.default_sink).unwrap().name.clone();
    routing::remember(&routes, "pacat", Some(&other_sink)).unwrap();
    let mut link = AudioLink::with_paths(Some(sock.clone()), routes, vec![]);
    pump(&mut link, |l| l.master().is_some());
    let def = snap.server.default_sink.clone();
    probe.act(Request::SetSinkVolume(Target::Name(def), Vol::flat(2, 33).0)).unwrap();
    pump(&mut link, |l| l.master().map(|m| m.0) == Some(33));
    // A new stream of the routed app (pacat) lands on its remembered output.
    let mut child = std::process::Command::new("pacat")
        .args(["--playback", "/dev/zero"])
        .env("PULSE_SERVER", format!("unix:{}", sock.display()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let target = snap.sinks.iter().find(|s| s.name == other_sink).unwrap().index;
    pump(&mut link, |_| {
        probe.sink_inputs().unwrap().iter().any(|si| si.props.get("application.process.binary") == Some("pacat") && si.sink == target)
    });
    eprintln!("conformance: master {:?}, pacat routed to {other_sink}", link.master());
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn missing_server_waits_with_a_watch_and_a_retry() {
    let d = dir("missing");
    let mut link = AudioLink::with_path(Some(d.path().join("native")), vec![]);
    assert!(!link.connected());
    assert!(link.watch_fd() >= 0);
    assert!(link.retry_timeout_ms().is_some_and(|ms| ms <= 250));
    assert_eq!(link.master(), None);
    // Actions without a server do nothing and do not panic.
    link.set_master(10, true);
    link.set_mic_mute(true);
    link.route_app("x", None);
    let srv = FakeServer::start(&d.path().join("native"), FakeState::typical()).unwrap();
    pump(&mut link, |l| l.connected() && l.master().is_some());
    drop(srv);
    let none = AudioLink::with_path(None, vec![]);
    assert!(!none.connected() && none.watch_fd() < 0 && none.retry_timeout_ms().is_none());
}
