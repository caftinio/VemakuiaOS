// Tests moved from src/gate.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_gate_readonly_and_harness_and_test_bus() {
    let mut e = HashMap::new();
    assert_eq!(gate_with_env(&e, false), None);

    e.insert("THANKSOS_NETWORK_READONLY".into(), "1".into());
    assert_eq!(gate_with_env(&e, false).as_deref(), Some(READONLY_GATE));

    e.clear();
    e.insert("THANKSOS_HARNESS".into(), "1".into());
    assert_eq!(gate_with_env(&e, false).as_deref(), Some(HARNESS_GATE));
    assert!(real_bus_refused_env(&e).is_some());

    e.insert("THANKSOS_NETWORK_TEST_BUS".into(), "1".into());
    e.insert("W".into(), "/tmp/testdir".into());
    e.insert(
        "DBUS_SYSTEM_BUS_ADDRESS".into(),
        "unix:path=/tmp/testdir/bus".into(),
    );
    assert_eq!(gate_with_env(&e, false), None);
    assert_eq!(real_bus_refused_env(&e), None);
}

#[test]
fn test_gate_automation_env() {
    let mut e = HashMap::new();
    e.insert("CLAUDECODE".into(), "1".into());
    assert_eq!(gate_with_env(&e, false).as_deref(), Some(AUTOMATION_GATE));
}
