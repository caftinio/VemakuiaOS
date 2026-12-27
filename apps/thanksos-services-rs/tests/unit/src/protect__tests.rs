// Tests moved from src/protect.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_glob_match() {
    assert!(glob_match("NetworkManager.service", "NetworkManager*.service"));
    assert!(glob_match("NetworkManager-wait-online.service", "NetworkManager*.service"));
    assert!(glob_match("gdm3.service", "gdm*.service"));
    assert!(!glob_match("cups.service", "gdm*.service"));
    assert!(glob_match("user@1000.service", "user@*.service"));
}

#[test]
fn test_hard_blocks_and_critical() {
    let b = hard_blocks(Scope::System, "lightdm.service");
    assert!(b.contains_key("stop"));
    assert!(b.contains_key("restart"));
    assert!(b.contains_key("pause"));
    assert!(!b.contains_key("disabled"));
    assert!(is_critical(Scope::System, "lightdm.service"));

    let bdm = hard_blocks(Scope::System, "thanksos-dm.service");
    assert!(bdm.contains_key("stop"));
    assert!(bdm.contains_key("restart"));
    assert!(bdm.contains_key("pause"));
    assert!(!bdm.contains_key("disabled"));
    assert!(is_critical(Scope::System, "thanksos-dm.service"));
    assert!(warning_reason(Scope::System, "thanksos-dm.service", None).is_some());

    let bj = hard_blocks(Scope::System, "systemd-journald.service");
    assert!(bj.contains_key("pause"));
    assert!(!bj.contains_key("stop"));

    let bu = hard_blocks(Scope::User, "dbus.service");
    assert!(bu.contains_key("stop"));
    assert!(is_critical(Scope::User, "dbus.service"));

    assert!(hard_blocks(Scope::System, "cups.service").is_empty());
    assert!(!is_critical(Scope::System, "cups.service"));
}

#[test]
fn test_warnings() {
    assert!(warning_reason(Scope::System, "NetworkManager.service", None).is_some());
    assert!(warning_reason(Scope::System, "cups.service", None).is_none());
    let w = warning_reason(Scope::User, "thanksos-search.service", Some("search")).unwrap();
    assert!(w.contains("thanksos-shell --restart search"));
}

#[test]
fn test_fake_bypasses_gate() {
    assert!(change_gate(true).is_none());
    let alias_blocks = hard_blocks_for(
        Scope::System,
        &["dbus-org.freedesktop.foo.service", "systemd-logind.service"],
    );
    assert!(alias_blocks.contains_key("stop"));
    assert!(alias_blocks.contains_key("restart"));
    assert!(is_critical_for(
        Scope::System,
        &["dbus-org.freedesktop.foo.service", "systemd-logind.service"],
    ));
}
