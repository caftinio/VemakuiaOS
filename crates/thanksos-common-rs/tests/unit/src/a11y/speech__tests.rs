// Tests moved from src/a11y/speech.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static SOCK_SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn test_ssip_sanitization_strips_controls_and_escapes_dots() {
    assert_eq!(sanitize_ssip_text("  hello\r\n.\nQUIT\x07\x1b  "), "hello . QUIT");
    assert_eq!(sanitize_ssip_text("."), "..");
    assert_eq!(sanitize_ssip_text(".leading dot"), "..leading dot");
    assert_eq!(sanitize_ssip_text("\x00\x01\t\n  "), "");

    let lines = format_ssip_speak_lines("Volume\n.\n80%\x07");
    assert_eq!(lines, vec!["SPEAK", "Volume . 80%", "."]);
    assert!(format_ssip_speak_lines("\n\t\x1b").is_empty());
}

#[ignore = "locale pack cut"]
#[test]
fn test_ssip_language_never_allows_russian() {
    assert_ne!(sanitize_ssip_language(Some("ru")), "ru");
    assert_ne!(sanitize_ssip_language(Some("ru_RU.UTF-8")), "ru");
    assert_eq!(sanitize_ssip_language(Some("uk-UA")), "uk");
    assert_eq!(sanitize_ssip_language(Some("de")), "de");
}

#[test]
fn test_speech_client_test_mode_records_exact_ssip_commands() {
    let mut client = SpeechClient::new_test("thanksos-settings");
    client.set_language(Some("uk-UA"));
    client.set_rate(25);
    client.speak("Dark, radio button, checked").unwrap();
    client.speak("Volume, slider, 80%").unwrap();
    client.cancel().unwrap();

    assert_eq!(
        client.recorded_commands(),
        &[
            "SET SELF CLIENT_NAME thanksos:thanksos-settings:main",
            "SET SELF LANGUAGE uk",
            "SET SELF RATE 25",
            "SPEAK",
            "Dark, radio button, checked",
            ".",
            "SPEAK",
            "Volume, slider, 80%",
            ".",
            "CANCEL SELF",
        ]
    );
}

#[ignore = "locale pack cut"]
#[test]
fn test_ssip_unix_socket_roundtrip_against_local_listener() {
    let seq = SOCK_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("thanksos-ssip-test-{}-{seq}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("speechd.sock");

    let listener = UnixListener::bind(&sock_path).unwrap();
    let server = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        let mut received = Vec::new();
        let mut in_data = false;

        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            if n == 0 {
                break;
            }
            let clean = line.trim_end_matches(['\r', '\n']).to_string();
            received.push(clean.clone());

            if in_data {
                if clean == "." {
                    in_data = false;
                    conn.write_all(b"225 OK MESSAGE QUEUED\r\n").unwrap();
                }
            } else if clean == "SPEAK" {
                in_data = true;
                conn.write_all(b"230 OK RECEIVING DATA\r\n").unwrap();
            } else if clean == "QUIT" {
                let _ = conn.write_all(b"231 HAPPY HACKING\r\n");
                break;
            } else {
                conn.write_all(b"200 OK\r\n").unwrap();
            }
        }
        received
    });

    let mut client = SpeechClient::with_socket("thanksos-setup", sock_path.clone());
    client.set_allow_spd_say_fallback(false);
    client.set_language(Some("uk"));
    client.set_rate(-15);
    client.speak("Accent colour, button").unwrap();
    client.cancel().unwrap();
    client.close();

    let wire = server.join().unwrap();
    assert_eq!(
        wire,
        vec![
            "SET SELF CLIENT_NAME thanksos:thanksos-setup:main",
            "SET SELF LANGUAGE uk",
            "SET SELF RATE -15",
            "SPEAK",
            "Accent colour, button",
            ".",
            "CANCEL SELF",
            "QUIT",
        ]
    );

    let _ = fs::remove_dir_all(&dir);
}
