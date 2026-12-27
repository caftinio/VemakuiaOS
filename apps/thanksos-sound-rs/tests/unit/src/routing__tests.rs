// Tests moved from src/routing.rs (module `tests`). Compiled only in test builds.
use super::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        let d = env::temp_dir().join(format!("thanksos-routing-{tag}-{}", std::process::id()));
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

fn stream(index: i64, sink: i64, binary: &str, name: &str) -> Value {
    json!({"index": index, "sink": sink, "properties": {
        "application.process.binary": binary, "application.name": name}})
}

fn sinks() -> Value {
    json!([{"index": 1, "name": "speakers"}, {"index": 2, "name": "headphones"}])
}

fn stand_in(dir: &Path) -> PathBuf {
    fs::write(
        dir.join("streams.json"),
        json!([
            stream(10, 1, "voice-app", "Voice"),
            stream(11, 1, "browser", "Browser"),
            stream(12, 1, "browser", "Browser")
        ])
        .to_string(),
    )
    .unwrap();
    fs::write(dir.join("sinks.json"), sinks().to_string()).unwrap();
    let exe = dir.join("pactl");
    fs::write(
        &exe,
        format!(
            "#!/bin/sh\nD='{}'\ncase \"$*\" in\n  *'list sink-inputs') cat \"$D/streams.json\";;\n  *'list sinks') cat \"$D/sinks.json\";;\n  *) echo \"$*\" >> \"$D/calls\";;\nesac\n",
            dir.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    exe
}

#[test]
fn app_keys_are_stable_and_skip_shared_runtimes() {
    assert_eq!(app_key("/opt/x/Voice-App (deleted)", "ignored", ""), "voice-app");
    assert_eq!(app_key("python3.14", "My  Player", ""), "my player");
    assert_eq!(app_key("wine64-preloader", "game.exe", ""), "game.exe");
    assert_eq!(app_key("", "", "node-1"), "node-1");
    assert_eq!(app_key("python3", "", ""), "python3");
    assert_eq!(app_key("pythonista", "x", ""), "pythonista");
    assert_eq!(app_key("", " ", ""), "");
}

#[test]
fn routes_file_round_trip_keeps_dots_and_recovers_from_damage() {
    let t = Tmp::new("file");
    let f = t.0.join("sub/app-routing.json");
    assert!(load(&f).is_empty());
    remember(&f, "game.exe", Some("headphones")).unwrap();
    remember(&f, "browser", Some("speakers")).unwrap();
    let raw: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(raw, json!({"game.exe": "headphones", "browser": "speakers"}));
    remember(&f, "game.exe", None).unwrap();
    assert_eq!(load(&f), Routes::from([("browser".into(), "speakers".into())]));
    assert!(remember(&f, "", Some("speakers")).is_err());

    fs::write(&f, "{broken").unwrap();
    assert!(load(&f).is_empty());
    remember(&f, "browser", Some("headphones")).unwrap();
    assert_eq!(load(&f)["browser"], "headphones");
    assert!(t.0.join("sub/app-routing.json.broken").is_file());
}

#[test]
fn plan_skips_missing_sinks_and_streams_already_there() {
    let streams = json!([
        stream(10, 1, "voice-app", ""),
        stream(11, 2, "voice-app", ""),
        stream(12, 1, "browser", ""),
        stream(13, 1, "other", "")
    ]);
    let routes = Routes::from([
        ("voice-app".into(), "headphones".into()),
        ("browser".into(), "unplugged".into()),
    ]);
    let want = vec![Move { index: 10, sink: "headphones".into() }];
    let plan = |st: &Value, sk: &Value, only| plan_refs(&routes, &json_streams(st), &json_sinks(sk), only);
    assert_eq!(plan(&streams, &sinks(), None), want);
    assert_eq!(plan(&streams, &sinks(), Some(10)), want);
    assert!(plan(&streams, &sinks(), Some(13)).is_empty());
    assert!(plan(&Value::Null, &Value::Null, None).is_empty());
}

#[test]
fn reapply_and_move_app_call_only_the_given_pactl() {
    let t = Tmp::new("apply");
    let exe = stand_in(&t.0);
    let calls = || fs::read_to_string(t.0.join("calls")).unwrap_or_default();

    assert_eq!(reapply(&exe, &Routes::new(), None), 0);
    let gone = Routes::from([("browser".into(), "unplugged".into())]);
    assert_eq!(reapply(&exe, &gone, None), 0);
    assert_eq!(calls(), "");

    let routes = Routes::from([("voice-app".into(), "headphones".into())]);
    assert_eq!(reapply(&exe, &routes, None), 1);
    assert_eq!(move_app(&exe, "browser", DEFAULT_SINK), Ok(2));
    assert_eq!(
        calls(),
        "move-sink-input 10 headphones\nmove-sink-input 11 @DEFAULT_SINK@\nmove-sink-input 12 @DEFAULT_SINK@\n"
    );
    assert!(move_app(Path::new("/nonexistent/pactl"), "browser", "speakers").is_err());
}

#[test]
fn native_ops_route_through_the_stand_in_server() {
    use thanksos_common_rs::pulse::fake::{FakeServer, FakeState};
    let t = Tmp::new("native");
    let mut st = FakeState::typical();
    st.add_sink_input(10, "Voice", "voice-app", 1, 50);
    st.add_sink_input(11, "Browser", "browser", 1, 50);
    st.add_sink_input(12, "Browser", "browser", 1, 50);
    let srv = FakeServer::start(&t.0.join("native"), st).unwrap();
    let mut c = pulse::Client::connect(srv.path(), "t", "t").unwrap();
    let routes = Routes::from([("voice-app".into(), "hp".into())]);
    assert_eq!(reapply_with(&mut NativeOps(&mut c), &routes, None), 1);
    assert_eq!(reapply_with(&mut NativeOps(&mut c), &routes, None), 0, "already there");
    assert_eq!(move_app_with(&mut NativeOps(&mut c), "browser", DEFAULT_SINK), Ok(2));
    assert_eq!(
        srv.log(),
        ["move-sink-input 10 hp", "move-sink-input 11 @DEFAULT_SINK@", "move-sink-input 12 @DEFAULT_SINK@"]
    );
    assert_eq!(srv.state().sink_inputs[0].sink, 2);
    let props = Proplist::from_pairs(&[("application.process.binary", "/usr/bin/Game.exe")]);
    assert_eq!(stream_key_props(&props), "game.exe");
}
