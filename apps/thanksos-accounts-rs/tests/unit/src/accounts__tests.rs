// Tests moved from src/accounts.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_closing_session_powerful_groups_and_proc_uid_detection() {
    assert!(is_active_user_session("user", "closing"));
    assert!(is_active_user_session("user-early", "closing"));
    assert!(!is_active_user_session("greeter", "active"));

    for g in [
        "nopasswdlogin",
        "input",
        "incus-admin",
        "systemd-journal",
        "kmem",
        "wheel",
    ] {
        assert!(POWERFUL_GROUPS.contains(&g), "missing powerful group: {g}");
        assert!(!group_word(g).is_empty(), "missing description for: {g}");
    }

    assert!(is_real_bus("unix:path=/run/dbus/system_bus_socket"));
    assert!(is_real_bus(
        "unix:guid=1234,path=/run/dbus/system_bus_socket"
    ));
    assert!(is_real_bus("unix:path=/var/run/dbus/system_bus_socket"));
    assert!(!is_real_bus("unix:path=/tmp/fake-standin-bus"));

    let tmp = PathBuf::from(format!("/tmp/thanksos-acc-proc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("4321")).unwrap();
    fs::write(
        tmp.join("4321/status"),
        "Name:\tbash\nUid:\t1002\t1002\t1002\t1002\n",
    )
    .unwrap();
    assert!(user_has_running_processes_in(1002, &tmp));
    assert!(!user_has_running_processes_in(1003, &tmp));
    let _ = fs::remove_dir_all(&tmp);
}
