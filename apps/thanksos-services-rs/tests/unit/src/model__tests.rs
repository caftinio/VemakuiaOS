// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_service_columns_and_allowed() {
    let mut s = Service::new(Scope::System, "cups.service".into());
    s.description = "CUPS Scheduler".into();
    s.display = "CUPS Scheduler".into();
    s.load = "loaded".into();
    s.active = "active".into();
    s.sub = "running".into();
    s.file_state = "enabled".into();
    s.can_freeze = true;
    s.deps
        .insert("TriggeredBy".into(), vec!["cups.socket".into()]);

    assert_eq!(s.status(), "Running");
    assert_eq!(s.startup(), "Automatic (Trigger Start)");
    assert_eq!(s.logon(), "Local System");

    let al = s.allowed();
    assert!(!al["start"].0);
    assert!(al["stop"].0);
    assert!(al["restart"].0);
    assert!(al["pause"].0);
    assert!(!al["resume"].0);
    assert!(al["startup"].0);
    assert!(al["recovery"].0);
}

#[test]
fn test_lightdm_hard_block_and_typed_warning() {
    let mut s = Service::new(Scope::System, "lightdm.service".into());
    s.display = "Light Display Manager".into();
    s.load = "loaded".into();
    s.active = "active".into();
    s.file_state = "static".into();
    s.protected = protect::warning_reason(Scope::System, "lightdm.service", None);
    s.blocks = protect::hard_blocks(Scope::System, "lightdm.service");
    s.critical = protect::is_critical(Scope::System, "lightdm.service");

    let al = s.allowed();
    assert!(!al["stop"].0);
    assert!(!al["restart"].0);
    assert!(!al["pause"].0);
    assert!(al["startup"].0);

    let w = s.warning("startup", Some("Disabled")).unwrap();
    assert_eq!(w.typed.as_deref(), Some("lightdm"));
    assert!(w
        .recovery_cmd
        .as_deref()
        .unwrap()
        .contains("unmask lightdm.service"));
}

#[test]
fn test_dropin_formatting() {
    let s = Service::new(Scope::User, "syncthing.service".into());
    let rec = RecoveryConfig {
        restart: "on-failure".into(),
        restart_sec: 5.0,
        burst: 3,
        interval_sec: 60.0,
        ours: false,
    };
    let txt = format_dropin_text(&s, &rec).unwrap();
    assert!(txt.contains("Restart=on-failure"));
    assert!(txt.contains("RestartSec=5"));
    assert!(txt.contains("StartLimitBurst=3"));
    assert!(txt.contains("StartLimitIntervalSec=60"));
}

#[test]
fn test_dependents_transitive() {
    let mut cups = Service::new(Scope::System, "cups.service".into());
    cups.active = "active".into();
    cups.deps
        .insert("RequiredBy".into(), vec!["cups-browsed.service".into()]);
    let mut browsed = Service::new(Scope::System, "cups-browsed.service".into());
    browsed.display = "Make remote CUPS printers available locally".into();
    browsed.active = "active".into();
    let all = vec![cups.clone(), browsed];
    let deps = running_dependents(&all, &cups);
    assert_eq!(deps.len(), 1);
    assert_eq!(deps[0].name, "cups-browsed.service");
}

#[test]
fn test_alias_names_and_conflict_hard_blocks() {
    let mut s = Service::new(Scope::System, "dbus-org.freedesktop.alias.service".into());
    s.names = vec![
        "dbus-org.freedesktop.alias.service".into(),
        "systemd-logind.service".into(),
    ];
    let all = s.all_names();
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    s.blocks = protect::hard_blocks_for(Scope::System, &refs);
    assert!(s.blocks.contains_key("stop"));
    assert!(s.blocks.contains_key("restart"));
    assert!(protect::is_critical_for(Scope::System, &refs));

    let mut pq = Service::new(Scope::System, "plymouth-quit.service".into());
    pq.deps
        .insert("ConflictedBy".into(), vec!["lightdm.service".into()]);
    let found_stop: Option<String> = pq
        .dep_list("Conflicts")
        .iter()
        .chain(pq.dep_list("ConflictedBy"))
        .find_map(|c| protect::hard_blocks(Scope::System, c).get("stop").cloned());
    if let Some(why) = found_stop {
        pq.blocks.insert("start".into(), why.clone());
        pq.blocks.insert("restart".into(), why);
    }
    let al = pq.allowed();
    assert!(!al["start"].0);
    assert!(!al["restart"].0);
}
