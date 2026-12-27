// Tests moved from src/sysbus.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_unit_object_path_escaping() {
    assert_eq!(
        unit_object_path("cups.service"),
        "/org/freedesktop/systemd1/unit/cups_2eservice"
    );
    assert_eq!(
        unit_object_path("user@1000.service"),
        "/org/freedesktop/systemd1/unit/user_401000_2eservice"
    );
    assert_eq!(
        unit_object_path("1foo.service"),
        "/org/freedesktop/systemd1/unit/_31foo_2eservice"
    );
}

#[test]
fn test_root_dropin_path_validation() {
    assert!(is_valid_root_dropin_path(
        "/etc/systemd/system/cups.service.d/90-thanksos-services.conf"
    ));
    assert!(!is_valid_root_dropin_path(
        "/etc/systemd/system/cups.service.d/other.conf"
    ));
    assert!(!is_valid_root_dropin_path(
        "/etc/systemd/system/../passwd"
    ));
    assert!(!is_valid_root_dropin_path(
        "/tmp/cups.service.d/90-thanksos-services.conf"
    ));
}

#[test]
fn test_base64_encode() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"[Service]\nRestart=on-failure\n"), "W1NlcnZpY2VdClJlc3RhcnQ9b24tZmFpbHVyZQo=");
}

#[test]
fn test_stand_in_address_validation_blocks_real_bus_and_symlinks() {
    let uid = unsafe { libc::geteuid() };
    assert!(validate_stand_in_address("unix:path=/run/dbus/system_bus_socket").is_err());
    assert!(validate_stand_in_address("unix:path=/var/run/dbus/system_bus_socket").is_err());
    assert!(validate_stand_in_address(&format!("unix:path=/run/user/{uid}/bus")).is_err());
    assert!(validate_stand_in_address("unix:path=/tmp/ok.sock;unix:path=/run/dbus/system_bus_socket").is_err());
    assert!(validate_stand_in_address("unix:path=/tmp/%2frun%2fdbus").is_err());
    assert!(validate_stand_in_address("unix:abstract=/tmp/fake").is_err());

    let tmp = std::env::temp_dir().join(format!("thanksos-svc-bus-{}-{}", std::process::id(), line!()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let sock = tmp.join("fake.sock");
    assert!(validate_stand_in_address(&format!("unix:path={}", sock.display())).is_ok());
    let link = tmp.join("evil-link.sock");
    let _ = std::os::unix::fs::symlink("/run/dbus/system_bus_socket", &link);
    assert!(validate_stand_in_address(&format!("unix:path={}", link.display())).is_err());

    // Attempting to point THANKSOS_SERVICES_SYSTEM_ADDRESS at the real system bus socket
    // must NOT mark Manager as fake or disable change_gate().
    env::set_var("THANKSOS_SERVICES_SYSTEM_ADDRESS", "unix:path=/run/dbus/system_bus_socket");
    env::set_var("THANKSOS_SERVICES_READONLY", "1");
    let m = Manager::new(Scope::System);
    assert!(!m.is_fake());
    assert!(protect::change_gate(m.is_fake()).is_some());
    env::remove_var("THANKSOS_SERVICES_SYSTEM_ADDRESS");
    env::remove_var("THANKSOS_SERVICES_READONLY");

    let _ = fs::remove_dir_all(&tmp);
}
