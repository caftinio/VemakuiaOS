// Tests moved from src/pa.rs (module `tests`). Compiled only in test builds.
use super::*;

fn test_rec_device(name: &str) -> Device {
    Device {
        index: Some(1),
        direction: Direction::Recording,
        name: name.to_string(),
        description: "Mic".to_string(),
        node_nick: None,
        device_description: None,
        form_factor: None,
        mute: false,
        channels: Vec::new(),
        spec: String::new(),
        state: "IDLE".to_string(),
        ports: Vec::new(),
        active_port: String::new(),
        monitor: String::new(),
        card_name: None,
        disabled: false,
        default: false,
    }
}

#[test]
fn test_modarg_safe_and_listen_on_validation() {
    for ok in [
        "alsa_input.pci-0000_00_1f.3.analog-stereo",
        "bluez_output.AA_BB_CC_DD_EE_FF.1",
        "@DEFAULT_SINK@",
    ] {
        assert_eq!(modarg_safe(ok).unwrap(), ok);
    }
    for bad in [
        "",
        "mic one",
        "mic\tsink=foo",
        "mic\nsink=foo",
        "mic\rsink=foo",
        "mic\0sink",
        "mic'evil",
        "mic\"evil",
        "mic\\evil",
    ] {
        assert!(modarg_safe(bad).is_err(), "{bad:?} must be refused");
    }

    let bad_dev = test_rec_device("alsa_input.mic evil=1");
    assert!(listen_on(&bad_dev, None).is_err());

    let good_dev = test_rec_device("alsa_input.mic");
    assert!(listen_on(&good_dev, Some("sink \"injected\"")).is_err());
}

#[test]
fn test_play_args_inserts_double_dash_before_path() {
    let args = play_args("--verbose-flag.wav", Some("alsa_output.main"), Some("front-left"));
    let dash_pos = args.iter().position(|a| a == "--").expect("missing -- separator");
    assert_eq!(args.get(dash_pos + 1).map(String::as_str), Some("--verbose-flag.wav"));
    assert_eq!(dash_pos + 2, args.len());
}

#[test]
fn test_sandbox_config_root_scoping_and_guards() {
    let tmp = env::temp_dir().join(format!("thanksos-sound-sb-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("home/.config")).unwrap();
    let real_home = PathBuf::from("/home/tester");
    let real_xdg = real_home.join(".config");

    // No sandbox: resolves to None cleanly.
    assert_eq!(
        resolve_sandbox_config_root_with(None, &real_xdg, Some(&real_home)).unwrap(),
        None
    );

    // Unconfigured sentinel sandbox: fails closed.
    assert!(resolve_sandbox_config_root_with(
        Some(Path::new("/nonexistent-sandbox")),
        &real_xdg,
        Some(&real_home),
    )
    .is_err());

    // Real home or system directories cannot be used to bypass automation guards.
    for unsafe_sb in [
        real_home.as_path(),
        real_xdg.as_path(),
        Path::new("/home"),
        Path::new("/"),
    ] {
        assert!(
            resolve_sandbox_config_root_with(Some(unsafe_sb), &real_xdg, Some(&real_home)).is_err(),
            "{} must be rejected",
            unsafe_sb.display()
        );
    }

    // Valid sandbox with unoverridden XDG_CONFIG_HOME scopes inside sandbox root, never real home.
    let scoped = resolve_sandbox_config_root_with(Some(&tmp), &real_xdg, Some(&real_home))
        .unwrap()
        .unwrap();
    let tmp_canon = fs::canonicalize(&tmp).unwrap();
    assert_eq!(scoped, tmp_canon.join("config"));
    assert!(scoped.starts_with(&tmp_canon));

    // Valid sandbox with XDG_CONFIG_HOME already inside sandbox keeps it inside sandbox.
    let sb_xdg = tmp.join("home/.config");
    let inside = resolve_sandbox_config_root_with(Some(&tmp), &sb_xdg, Some(&real_home))
        .unwrap()
        .unwrap();
    assert_eq!(inside, fs::canonicalize(&sb_xdg).unwrap());

    let _ = fs::remove_dir_all(&tmp);
}
