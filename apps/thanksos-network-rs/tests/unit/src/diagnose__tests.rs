// Tests moved from src/diagnose.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_ping_argv_interface_binding() {
    let a4 = ping_argv("192.0.2.1", "eth0", 2);
    assert!(a4.contains(&"-I".to_string()));
    assert!(a4.contains(&"eth0".to_string()));
    assert_eq!(a4.last().map(|s| s.as_str()), Some("192.0.2.1"));

    let a6 = ping_argv("fe80::1", "eth1", 2);
    assert_eq!(a6.last().map(|s| s.as_str()), Some("fe80::1%eth1"));
}

#[test]
fn test_verdict() {
    let ok_rows = vec![row("NetworkManager", "ok", "NetworkManager is running.", "")];
    assert_eq!(verdict(&ok_rows), ("ok", "No problem found.".to_string()));
}
