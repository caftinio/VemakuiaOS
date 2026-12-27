// Tests moved from src/accessx.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use serde_json::json;

    fn cfg(v: serde_json::Value) -> SessionConfig {
        SessionConfig::from_map(v.as_object().unwrap())
    }

    fn all() -> BoolCtrl {
        BoolCtrl::ACCESS_X_KEYS
            | BoolCtrl::STICKY_KEYS
            | BoolCtrl::SLOW_KEYS
            | BoolCtrl::BOUNCE_KEYS
            | BoolCtrl::ACCESS_X_TIMEOUT_MASK
    }

    #[test]
    fn by_default_all_five_are_cleared() {
        let p = AccessxPrefs::from_config(&cfg(json!({})), &|_| None);
        assert_eq!(p, AccessxPrefs::default());
        assert_eq!(p.clear_mask(), all());
        assert_eq!(names(p.clear_mask()).len(), 5);
        // "off" everywhere is the same.
        let off = json!({"a11y_sticky_keys": "off", "a11y_slow_keys": "off", "a11y_bounce_keys": "off", "a11y_shortcut_keys": "off"});
        assert_eq!(AccessxPrefs::from_config(&cfg(off), &|_| Some(true)).clear_mask(), all());
        // Mouse keys and the rest of the controls are never touched.
        assert!(!all().contains(BoolCtrl::MOUSE_KEYS) && !all().contains(BoolCtrl::REPEAT_KEYS));
    }

    #[test]
    fn what_the_user_switched_on_is_kept() {
        let p = AccessxPrefs::from_config(&cfg(json!({"a11y_sticky_keys": "on"})), &|_| None);
        assert_eq!(p.clear_mask(), BoolCtrl::ACCESS_X_KEYS | BoolCtrl::SLOW_KEYS | BoolCtrl::BOUNCE_KEYS | BoolCtrl::ACCESS_X_TIMEOUT_MASK);
        let p = AccessxPrefs::from_config(&cfg(json!({"a11y_slow_keys": "on", "a11y_bounce_keys": "on"})), &|_| None);
        assert_eq!(p.clear_mask(), BoolCtrl::ACCESS_X_KEYS | BoolCtrl::STICKY_KEYS | BoolCtrl::ACCESS_X_TIMEOUT_MASK);
        let p = AccessxPrefs::from_config(&cfg(json!({"a11y_shortcut_keys": "on"})), &|_| None);
        assert_eq!(p.clear_mask(), BoolCtrl::STICKY_KEYS | BoolCtrl::SLOW_KEYS | BoolCtrl::BOUNCE_KEYS);
        let every = json!({"a11y_sticky_keys": "on", "a11y_slow_keys": "on", "a11y_bounce_keys": "on", "a11y_shortcut_keys": "on"});
        let p = AccessxPrefs::from_config(&cfg(every), &|_| None);
        assert_eq!(p.clear_mask(), BoolCtrl::default());
        // Nothing to clear needs no display at all.
        assert_eq!(p.apply().unwrap(), None);
    }

    #[test]
    fn auto_follows_the_desktop_accessibility_channel() {
        let legacy = |p: &str| match p {
            "StickyKeys" => Some(true),
            "AccessXKeys" => Some(true),
            _ => Some(false),
        };
        let p = AccessxPrefs::from_config(&cfg(json!({"a11y_slow_keys": "auto"})), &legacy);
        assert_eq!((p.sticky, p.slow, p.shortcut_keys), (Some(true), Some(false), Some(true)));
        assert_eq!(p.clear_mask(), BoolCtrl::SLOW_KEYS | BoolCtrl::BOUNCE_KEYS);
        // config.json wins over the channel.
        let p = AccessxPrefs::from_config(&cfg(json!({"a11y_sticky_keys": "off"})), &legacy);
        assert!(p.clear_mask().contains(BoolCtrl::STICKY_KEYS));
    }

    #[test]
    fn channel_files_are_read_without_a_program() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- <property name="StickyKeys" type="bool" value="true"/> in a comment -->
<channel name="accessibility" version="1.0">
  <property name="Nested" type="empty">
    <property name="StickyKeys" type="bool" value="true"/>
  </property>
  <property name="AccessXKeys" type="bool" value="false"/>
  <property name="StickyKeys" type="bool" value="true"/>
  <property name="SlowKeys" type="string" value="maybe"/>
</channel>"#;
        assert_eq!(channel_bool(xml, "StickyKeys"), Some(true));
        assert_eq!(channel_bool(xml, "AccessXKeys"), Some(false));
        assert_eq!(channel_bool(xml, "SlowKeys"), None);
        assert_eq!(channel_bool(xml, "BounceKeys"), None);
        assert_eq!(channel_bool("<broken", "StickyKeys"), None);
        let dir = std::env::temp_dir().join(format!("thanksos-accessx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (user, system) = (dir.join("user.xml"), dir.join("system.xml"));
        std::fs::write(&user, "<channel><property name=\"SlowKeys\" type=\"bool\" value=\"true\"/></channel>").unwrap();
        std::fs::write(&system, xml).unwrap();
        let files = [dir.join("missing.xml"), user, system];
        assert_eq!(legacy_value(&files, "SlowKeys"), Some(true));
        assert_eq!(legacy_value(&files, "StickyKeys"), Some(true));
        assert_eq!(legacy_value(&files, "BounceKeys"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn automation_never_touches_a_real_display() {
        let auto = |k: &str| k == AGENT_SESSION;
        let plain = |_: &str| false;
        assert!(gated("", &plain).is_some());
        assert!(gated(":0", &auto).is_some());
        assert!(gated(":0.0", &auto).is_some());
        assert!(gated("localhost:10.0", &auto).is_some());
        assert!(gated(":100", &auto).is_none());
        assert!(gated(":0", &plain).is_none());
    }
