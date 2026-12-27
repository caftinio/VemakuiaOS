// Tests moved from src/sounds.rs (module `session_tests`). Compiled only in test builds.
use super::*;

#[test]
fn own_session_gets_the_values_without_xfconf_query() {
    let dir = env::temp_dir().join(format!("thanksos-sound-session-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let conf = dir.join("config.json");
    let own = session::Facts { sessiond: true, thanksos_desktop: true, ..Default::default() };
    let never = |a: &[&str]| -> bool { panic!("xfconf-query {a:?}") };

    sync_session_for(own, None, Some("custom"), &conf, never);
    assert!(!conf.exists(), "nothing to tell");
    sync_session_for(session::Facts::default(), Some(true), None, &conf, never);
    assert!(!conf.exists(), "a foreign session is left alone");

    fs::create_dir_all(&dir).unwrap();
    fs::write(&conf, r#"{"cursor_size": 48, "xsettings_extra": {"Gtk/MenuImages": true}}"#).unwrap();
    sync_session_for(own, Some(false), Some("freedesktop"), &conf, never);
    let now = config::read(&conf);
    assert_eq!(now["cursor_size"], 48);
    let extra = &now["xsettings_extra"];
    assert_eq!(extra["Gtk/MenuImages"], true);
    assert_eq!(extra["Net/EnableEventSounds"], false);
    assert_eq!(extra["Net/SoundThemeName"], "freedesktop");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn old_session_still_uses_its_store() {
    let mut calls = Vec::new();
    let old = session::Facts { old_session: true, ..Default::default() };
    sync_session_for(old, Some(true), None, Path::new("/nonexistent/x"), |a| {
        calls.push(a.join(" "));
        false
    });
    assert_eq!(
        calls,
        [
            "-c xsettings -p /Net/EnableEventSounds -s true",
            "-c xsettings -p /Net/EnableEventSounds -n -t bool -s true",
        ]
    );
}
