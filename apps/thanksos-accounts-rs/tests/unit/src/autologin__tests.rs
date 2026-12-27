// Tests moved from src/autologin.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_autologin_parser_and_blockers() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-autologin-{}", std::process::id()));
    let conf_d = dir.join("lightdm.conf.d");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        conf_d.join("50-local.conf"),
        "[Seat:*]\nautologin-user=alice\nautologin-session=xfce\n",
    )
    .unwrap();
    fs::write(dir.join("lightdm.conf"), "[SeatDefaults]\nautologin-user=bob\n").unwrap();

    env::set_var("THANKSOS_ACCOUNTS_LIGHTDM_DIR", &dir);
    let eff = effective();
    assert_eq!(eff.user, "bob");
    assert_eq!(eff.session, "xfce");
    assert_eq!(blockers().len(), 1);
    assert!(can_turn_off().is_err());
    assert!(migration_command().contains("50-local.conf"));

    // `[Seat:*]` in `lightdm.conf` itself MUST also be detected as a blocker.
    let _ = fs::remove_file(conf_d.join("50-local.conf"));
    fs::write(
        dir.join("lightdm.conf"),
        "[Seat:*]\nautologin-user=bob\n[SeatDefaults]\nautologin-user=\n",
    )
    .unwrap();
    let b2 = blockers();
    assert_eq!(b2.len(), 1);
    assert!(b2[0].ends_with("lightdm.conf"));
    assert!(can_turn_off().is_err());

    // Plaintext vs encrypted login.keyring detection.
    let kdir = dir.join("home/.local/share/keyrings");
    fs::create_dir_all(&kdir).unwrap();
    fs::write(kdir.join("login.keyring"), "[keyring]\ndisplay-name=Login\n").unwrap();
    assert!(has_plaintext_login_keyring(&dir.join("home")));
    fs::write(kdir.join("login.keyring"), b"GnomeKeyring\n\r\0\n\x00\x00").unwrap();
    assert!(!has_plaintext_login_keyring(&dir.join("home")));

    // thanksos-dm.conf* takes precedence over LightDM and is reported as a blocker.
    let thanksos_dm = dir.join("thanksos-dm");
    let thanksos_d = thanksos_dm.join("thanksos-dm.conf.d");
    fs::create_dir_all(&thanksos_d).unwrap();
    fs::write(
        thanksos_dm.join("thanksos-dm.conf"),
        "[Seat:*]\nautologin-user=carol\nautologin-session=thanksos-rust\n",
    )
    .unwrap();
    env::set_var("THANKSOS_ACCOUNTS_THANKSOS_DM_DIR", &thanksos_dm);
    let eff_dm = effective();
    assert_eq!(eff_dm.user, "carol");
    assert_eq!(eff_dm.session, "thanksos-rust");
    assert!(blockers().iter().any(|b| b.ends_with("thanksos-dm.conf")));
    // Drop-in overrides thanksos-dm.conf (matching thanksos-dm-rs/src/config.rs).
    fs::write(thanksos_d.join("99-override.conf"), "[Seat:*]\nautologin-user=dave\n").unwrap();
    assert_eq!(effective().user, "dave");
    env::remove_var("THANKSOS_ACCOUNTS_THANKSOS_DM_DIR");

    env::remove_var("THANKSOS_ACCOUNTS_LIGHTDM_DIR");
    let _ = fs::remove_dir_all(&dir);
}
