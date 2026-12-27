// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn defaults_and_overrides() {
    let empty = SessionConfig::from_map(&Map::new());
    assert_eq!(empty.text("cursor_theme"), "THANKSOS-Cursors");
    assert!(!empty.flag("animations"), "animations opt-in by default");
    assert_eq!(empty.int("restart_limit"), 8);
    assert_eq!(empty.numlock(), None);
    assert!(empty.services.is_empty());
    assert_eq!(empty.key_repeat().delay, 250, "snappy key repeat delay by default");
    assert_eq!(empty.key_repeat().rate, 40, "snappy key repeat rate by default");

    let raw = json!({
        "animations": true,
        "cursor_size": 48,
        "numlock": "on",
        "xft_rgba": "nonsense",
        "services": [
            {"name": "thanksos-osd", "enabled": false},
            {"name": "helper", "command": "helper --run", "restart": "always"},
            {"name": "../bad"},
            {"command": "no name"}
        ]
    });
    let cfg = SessionConfig::from_map(raw.as_object().unwrap());
    assert!(cfg.flag("animations"));
    assert_eq!(cfg.int("cursor_size"), 48);
    assert_eq!(cfg.numlock(), Some(true));
    assert_eq!(cfg.text("xft_rgba"), "none");
    assert_eq!(cfg.services.len(), 2);
    assert!(!cfg.services[0].enabled);
    assert_eq!(cfg.services[1].restart, Some(Restart::Always));
}

#[test]
fn window_manager_is_allowlisted() {
    let bad = json!({"window_manager": "/tmp/evil --shell"});
    let cfg_bad = SessionConfig::from_map(bad.as_object().unwrap());
    assert_eq!(cfg_bad.text("window_manager"), "");

    for ok in ["", "thanksos-wm", "xfwm4"] {
        let v = json!({"window_manager": ok});
        let c = SessionConfig::from_map(v.as_object().unwrap());
        assert_eq!(c.text("window_manager"), ok);
    }
}
