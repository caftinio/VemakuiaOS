// Tests moved from src/micfx.rs (module `tests`). Compiled only in test builds.
use super::*;

#[ignore = "locale pack cut"]
#[test]
fn filter_device_names_in_both_languages() {
    for m in [Mode::Gate, Mode::Suppression] {
        assert_eq!(Mode::from_source_node(m.source_node()), Some(m));
        assert_eq!(m.device_label("en"), m.device_description());
        let uk = m.device_label("uk");
        assert_ne!(uk, m.device_description());
        assert!(uk.starts_with("Мікрофон ("), "{uk}");
        // No letters that exist only in Russian.
        assert!(!uk.chars().any(|c| "\u{44b}\u{44d}\u{451}\u{44a}\u{42b}\u{42d}\u{401}\u{42a}".contains(c)), "{uk}");
        // The config names the device exactly as the label table expects.
        let conf = conf_text(&Settings { mode: m, ..Settings::default() }, "alsa_input.mic").unwrap();
        assert!(conf.contains(&format!("node.description = \"{}\"", m.device_description())), "{conf}");
    }
    assert_eq!(Mode::from_source_node("alsa_input.mic"), None);
}

#[test]
fn levels_and_names() {
    assert!((db_to_linear(-45.0) - 0.005_623).abs() < 1e-5);
    assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
    assert_eq!(db_to_linear(20.0), 1.0);
    assert_eq!(conf_safe("alsa_input.usb-Mic_123-00.mono-fallback"), Some("alsa_input.usb-Mic_123-00.mono-fallback"));
    assert_eq!(conf_safe("bad\" } ]"), None);
    assert_eq!(conf_safe(""), None);
}

#[test]
fn configs_pin_the_microphone_and_name_the_new_input() {
    let gate = conf_text(&Settings::default(), "alsa_input.mic").unwrap();
    assert!(gate.contains("label = noisegate"));
    assert!(gate.contains("\"Open Threshold\" = 0.005623"));
    assert!(gate.contains("\"Close Threshold\" = 0.003162"));
    assert!(gate.contains("target.object = \"alsa_input.mic\""));
    assert!(gate.contains("node.name = \"thanksos_mic_gate.source\""));
    assert!(gate.contains("node.passive = true"));
    let ns = conf_text(&Settings { mode: Mode::Suppression, ..Default::default() }, "alsa_input.mic").unwrap();
    assert!(ns.contains("webrtc.noise_suppression = true"));
    assert!(ns.contains("monitor.mode = true"), "no extra output device");
    assert!(ns.contains("node.name = \"thanksos_mic_ns.source\""));
    assert!(conf_text(&Settings::default(), "x\" } ] { evil").is_none());
}

#[test]
fn settings_round_trip_and_runner_stays_on_stand_ins() {
    let tmp = thanksos_common_rs::pulse::fake::TestDir::new("micfx").unwrap();
    let dir = tmp.path().join("cfg");
    assert_eq!(load(&dir), Settings::default());
    let s = Settings {
        mode: Mode::Suppression,
        open_db: -40.0,
        close_db: -48.0,
        previous_source: Some("alsa_input.mic".into()),
    };
    save(&dir, &s).unwrap();
    assert_eq!(load(&dir), s);
    if env::var_os(RUNNER_STANDIN).is_none() {
        assert_eq!(Runner::find(true), None, "tests never run the real systemd-run");
    }

    // Stand-in programs log their arguments.
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for p in ["systemd-run", "systemctl"] {
        let f = bin.join(p);
        fs::write(&f, format!("#!/bin/sh\necho \"{p} $*\" >> '{}'\n", dir.join("calls").display())).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let r = Runner::with_programs(bin.join("systemd-run"), bin.join("systemctl"));
    assert_eq!(r.start(&dir, &s, "alsa_input.mic").unwrap(), "thanksos-mic-ns.service");
    r.stop(Mode::Suppression).unwrap();
    let calls = fs::read_to_string(dir.join("calls")).unwrap();
    let conf = dir.join("mic-ns.conf");
    assert!(conf.is_file());
    assert_eq!(
        calls,
        format!(
            "systemctl --user stop thanksos-mic-ns.service\nsystemctl --user reset-failed thanksos-mic-ns.service\nsystemd-run --user --collect --quiet --expand-environment=no --unit=thanksos-mic-ns.service -p Restart=no -- pipewire -c {}\nsystemctl --user stop thanksos-mic-ns.service\nsystemctl --user reset-failed thanksos-mic-ns.service\n",
            conf.display()
        )
    );
    assert!(r.start(&dir, &s, "bad name\"").is_err());
}

/// A stand-in sound server: lists the filter's device after `appears_after` checks (never
/// with `None`), and accepts or refuses it as the default.
struct Srv {
    checks: u32,
    appears_after: Option<u32>,
    refuse: bool,
    default: Option<String>,
}

impl Sources for Srv {
    fn has_source(&mut self, _: &str) -> bool {
        self.checks += 1;
        self.appears_after.is_some_and(|n| self.checks > n)
    }

    fn make_default(&mut self, name: &str) -> Result<(), String> {
        if self.refuse {
            return Err("refused".into());
        }
        self.default = Some(name.to_string());
        Ok(())
    }
}

fn calls_of(c: &Calls) -> Vec<String> {
    c.lock().unwrap().clone()
}

#[test]
fn a_filter_that_never_shows_up_is_stopped_again() {
    let tmp = thanksos_common_rs::pulse::fake::TestDir::new("micfx-ready").unwrap();
    let dir = tmp.path().to_path_buf();
    let s = Settings::default();
    let stop = "systemctl --user stop thanksos-mic-gate.service".to_string();

    let (r, calls) = Runner::recording();
    let mut srv = Srv { checks: 0, appears_after: None, refuse: false, default: None };
    let err = r.start_ready(&dir, &s, "alsa_input.mic", &mut srv, 5, Duration::ZERO).unwrap_err();
    assert!(err.contains("thanksos_mic_gate.source"), "{err}");
    assert_eq!(srv.checks, 5);
    let log = calls_of(&calls);
    assert!(log.iter().any(|c| c.starts_with("systemd-run ") && c.contains("--unit=thanksos-mic-gate.service")));
    assert_eq!(log[log.len() - 2..], [stop.clone(), "systemctl --user reset-failed thanksos-mic-gate.service".into()]);

    // Shows up but cannot become the default: stopped too.
    let (r, calls) = Runner::recording();
    let mut srv = Srv { checks: 0, appears_after: Some(2), refuse: true, default: None };
    assert!(r.start_ready(&dir, &s, "alsa_input.mic", &mut srv, 5, Duration::ZERO).is_err());
    assert_eq!(calls_of(&calls).iter().rev().nth(1), Some(&stop));

    // Shows up: the default, and still running.
    let (r, calls) = Runner::recording();
    let mut srv = Srv { checks: 0, appears_after: Some(2), refuse: false, default: None };
    r.start_ready(&dir, &s, "alsa_input.mic", &mut srv, 5, Duration::ZERO).unwrap();
    assert_eq!(srv.default.as_deref(), Some("thanksos_mic_gate.source"));
    assert!(calls_of(&calls).last().unwrap().starts_with("systemd-run "));

    // Off stops both units by name, whether or not their device is visible.
    let (r, calls) = Runner::recording();
    r.stop_all(&[]).unwrap();
    let log = calls_of(&calls);
    assert!(log.contains(&stop));
    assert!(log.contains(&"systemctl --user stop thanksos-mic-ns.service".to_string()));
}
