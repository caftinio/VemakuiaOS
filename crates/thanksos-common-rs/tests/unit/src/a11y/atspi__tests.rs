// Tests moved from src/a11y/atspi.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::a11y::tree::A11yBounds;
use std::fs;
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicU64, Ordering};

static BUS_SEQ: AtomicU64 = AtomicU64::new(0);

fn encode_dbus_method_return(reply_serial: u32, payload: &str) -> Vec<u8> {
    let mut body = Vec::new();
    write_dbus_string(&mut body, payload);

    let mut fields = Vec::new();
    pad_to(&mut fields, 8);
    fields.push(5); // REPLY_SERIAL
    write_dbus_sig(&mut fields, "u");
    pad_to(&mut fields, 4);
    fields.extend_from_slice(&reply_serial.to_le_bytes());

    pad_to(&mut fields, 8);
    fields.push(8); // SIGNATURE
    write_dbus_sig(&mut fields, "g");
    write_dbus_sig(&mut fields, "s");

    let fields_len = fields.len() as u32;
    let body_len = body.len() as u32;
    let mut msg = vec![b'l', 2, 0, 1];
    msg.extend_from_slice(&body_len.to_le_bytes());
    msg.extend_from_slice(&reply_serial.to_le_bytes());
    msg.extend_from_slice(&fields_len.to_le_bytes());
    msg.extend_from_slice(&fields);
    pad_to(&mut msg, 8);
    msg.extend_from_slice(&body);
    msg
}

#[test]
fn test_bus_address_resolution_and_mock_get_address_rpc() {
    // Explicit AT_SPI_BUS_ADDRESS short-circuits immediately.
    let direct = resolve_bus_address_with(
        Some("unix:path=/tmp/mock-atspi-bus"),
        Some("unix:path=/should/not/connect"),
        false,
    );
    assert_eq!(direct.as_deref(), Some("unix:path=/tmp/mock-atspi-bus"));

    // Abstract socket parsing works cleanly.
    assert_eq!(
        parse_dbus_unix_address("unix:abstract=/tmp/dbus-abc123,guid=deadbeef"),
        Some(DbusUnixTarget::Abstract("/tmp/dbus-abc123".to_string()))
    );

    // Guarded when allow_session_query = false.
    assert_eq!(
        resolve_bus_address_with(None, Some("unix:path=/tmp/unused"), false),
        None
    );

    // Real D-Bus SASL EXTERNAL + Hello + org.a11y.Bus.GetAddress against mock /tmp UnixListener.
    let seq = BUS_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("thanksos-atspi-bus-test-{}-{seq}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("session.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let server = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut buf = [0u8; 256];
        let n = conn.read(&mut buf).unwrap();
        let auth_req = String::from_utf8_lossy(&buf[..n]);
        assert!(auth_req.contains("AUTH EXTERNAL"));
        assert!(auth_req.contains("BEGIN"));
        conn.write_all(b"OK 0123456789abcdef\r\n").unwrap();

        // Read Hello call and respond with unique name.
        let (mt1, _) = read_dbus_message(&mut conn).unwrap();
        assert_eq!(mt1, 1);
        conn.write_all(&encode_dbus_method_return(1, ":1.77")).unwrap();

        // Read GetAddress call and respond with accessibility bus path.
        let (mt2, _) = read_dbus_message(&mut conn).unwrap();
        assert_eq!(mt2, 1);
        conn.write_all(&encode_dbus_method_return(2, "unix:path=/tmp/a11y-mock-bus"))
            .unwrap();
    });

    let session_addr = format!("unix:path={}", sock_path.display());
    let resolved = resolve_bus_address_with(None, Some(&session_addr), true);
    server.join().unwrap();
    assert_eq!(resolved.as_deref(), Some("unix:path=/tmp/a11y-mock-bus"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_xml_introspection_contains_required_atspi_interfaces_and_paths() {
    let mut tree = A11yTree::with_frame(
        "thanksos-settings",
        "Settings",
        A11yBounds::new(0, 0, 800, 600),
    );
    tree.push_widget(
        "btn:apply",
        A11yRole::Button,
        "Apply",
        A11yBounds::new(10, 20, 100, 32),
        default_interactive_state(),
    );

    assert_eq!(tree.object_path("root"), ATSPI_ROOT_PATH);
    assert_eq!(
        tree.object_path("btn:apply"),
        "/org/a11y/atspi/accessible/btn_3aapply"
    );

    let root_xml = introspect_xml(&tree, "root").unwrap();
    for required in [
        "org.a11y.atspi.Accessible",
        "org.a11y.atspi.Component",
        "org.a11y.atspi.Action",
        "org.a11y.atspi.Value",
        "org.a11y.atspi.Application",
        "<node name=\"frame\"/>",
    ] {
        assert!(root_xml.contains(required), "missing {required} in root XML");
    }
    assert!(full_introspection_xml().contains("org.a11y.atspi.Value"));
}

#[test]
fn test_bridge_noop_when_inactive_and_emits_signals_when_active() {
    let _guard = crate::a11y::lock_gate_for_test();
    let prev = crate::a11y::is_a11y_active();

    crate::a11y::set_a11y_active(false);
    let mut inactive_bridge = A11yBridge::new_test("thanksos-settings");
    inactive_bridge.attach_speech(SpeechClient::new_test("thanksos-settings"));
    let mut tree = A11yTree::with_frame(
        "thanksos-settings",
        "Settings",
        A11yBounds::new(0, 0, 800, 600),
    );
    tree.push_widget(
        "mode:dark",
        A11yRole::RadioButton,
        "Dark",
        A11yBounds::new(20, 40, 120, 32),
        A11yState::interactive() | A11yState::CHECKED | A11yState::FOCUSED,
    );

    inactive_bridge.publish_tree(&tree);
    inactive_bridge.announce("Saved", true);
    inactive_bridge.notify_focus(tree.get("mode:dark").unwrap());
    assert!(inactive_bridge.recorded_events().is_empty());
    assert!(inactive_bridge.last_tree().is_none());
    assert!(inactive_bridge
        .speech()
        .unwrap()
        .recorded_commands()
        .is_empty());

    // Now test active bridge using isolated override.
    let mut active_bridge = A11yBridge::new_test("thanksos-settings");
    active_bridge.set_active_override_for_test(Some(true));
    active_bridge.attach_speech(SpeechClient::new_test("thanksos-settings"));
    active_bridge.publish_tree(&tree);
    active_bridge.announce("Applied changes", true);

    let recs = active_bridge.recorded_events();
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].interface, IFACE_EVENT_FOCUS);
    assert_eq!(recs[0].path, "/org/a11y/atspi/accessible/mode_3adark");
    assert_eq!(recs[0].wire_bytes[0], b'l');
    assert_eq!(recs[0].wire_bytes[1], 4); // D-Bus SIGNAL
    assert_eq!(recs[0].wire_bytes[3], 1); // D-Bus protocol v1
    let body_len = u32::from_le_bytes(recs[0].wire_bytes[4..8].try_into().unwrap()) as usize;
    let fields_len = u32::from_le_bytes(recs[0].wire_bytes[12..16].try_into().unwrap()) as usize;
    let body_offset = 16 + ((fields_len + 7) & !7);
    assert_eq!(body_offset + body_len, recs[0].wire_bytes.len());
    assert_eq!(recs[1].path, ATSPI_ROOT_PATH);
    assert_eq!(recs[1].member, "Announcement");
    assert_eq!(recs[1].detail, "assertive");

    let spoken = active_bridge.speech().unwrap().recorded_commands();
    assert!(spoken.iter().any(|l| l == "Dark, radio button, checked"));
    assert!(spoken.iter().any(|l| l == "CANCEL SELF"));
    assert!(spoken.iter().any(|l| l == "Applied changes"));

    crate::a11y::set_a11y_active(prev);
}
