// Tests moved from src/lib.rs (module `bus_signal_tests`). Compiled only in test builds.
use super::*;

#[test]
fn only_service_unit_changes_trigger_a_rescan() {
    assert!(bus_signal_wants_rescan("UnitFilesChanged", "/org/freedesktop/systemd1", ""));
    assert!(bus_signal_wants_rescan("Reloading", "/org/freedesktop/systemd1", ""));
    assert!(bus_signal_wants_rescan("JobRemoved", "/org/freedesktop/systemd1", "cups.service"));
    assert!(!bus_signal_wants_rescan("JobRemoved", "/org/freedesktop/systemd1", "fstrim.timer"));
    assert!(!bus_signal_wants_rescan("UnitNew", "/org/freedesktop/systemd1", "session-3.scope"));
    assert!(bus_signal_wants_rescan("UnitRemoved", "/org/freedesktop/systemd1", ""));
    assert!(bus_signal_wants_rescan(
        "PropertiesChanged",
        "/org/freedesktop/systemd1/unit/cups_2eservice",
        ""
    ));
    assert!(!bus_signal_wants_rescan(
        "PropertiesChanged",
        "/org/freedesktop/systemd1/unit/dev_2dsda_2edevice",
        ""
    ));
    assert!(!bus_signal_wants_rescan("StartupFinished", "/org/freedesktop/systemd1", ""));
    assert!(!bus_signal_wants_rescan("", "", ""));
}
