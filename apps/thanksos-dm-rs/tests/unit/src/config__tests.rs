// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::env;

fn mk_tmp(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("thanksos-dm-cfg-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_config_precedence_thanksos_over_lightdm_over_accounts() {
    let root = mk_tmp("prec");
    fs::create_dir_all(root.join("var/lib/AccountsService/users")).unwrap();
    fs::create_dir_all(root.join("usr/share/lightdm/lightdm.conf.d")).unwrap();
    fs::create_dir_all(root.join("etc/lightdm/lightdm.conf.d")).unwrap();
    fs::create_dir_all(root.join("etc/thanksos-dm/thanksos-dm.conf.d")).unwrap();

    // Layer 1: AccountsService
    fs::write(
        root.join("var/lib/AccountsService/users/alice"),
        "[User]\nAutomaticLogin=true\nXSession=other-desktop\nIcon=/home/alice/.face\nLoginTime=1700000000\n",
    )
    .unwrap();

    let c1 = DmConfig::load_from_root(&root);
    assert_eq!(c1.autologin_user, "alice");
    assert_eq!(c1.autologin_session, "other-desktop");

    // Layer 2: /etc/lightdm/lightdm.conf overrides AccountsService
    fs::write(
        root.join("etc/lightdm/lightdm.conf"),
        "[LightDM]\nminimum-vt=8\n[SeatDefaults]\nautologin-user=bob\nuser-session=other-desktop\ngreeter-hide-users=true\n",
    )
    .unwrap();
    let c2 = DmConfig::load_from_root(&root);
    assert_eq!(c2.autologin_user, "bob");
    assert_eq!(c2.user_session, "other-desktop");
    assert!(c2.greeter_hide_users);
    assert_eq!(c2.minimum_vt, 8);

    // Layer 3: /etc/lightdm/lightdm.conf.d/*.conf overrides lightdm.conf
    fs::write(
        root.join("etc/lightdm/lightdm.conf.d/50-local.conf"),
        "[Seat:*]\nuser-session=thanksos-rust\ngreeter-hide-users=false\nautologin-user=carol\nautologin-user-timeout=5\n",
    )
    .unwrap();
    let c3 = DmConfig::load_from_root(&root);
    assert_eq!(c3.user_session, "thanksos-rust");
    assert!(!c3.greeter_hide_users);
    assert_eq!(c3.autologin_user, "carol");
    assert_eq!(c3.autologin_user_timeout, 5);

    // Layer 4: /etc/thanksos-dm/thanksos-dm.conf overrides lightdm.conf.d
    fs::write(
        root.join("etc/thanksos-dm/thanksos-dm.conf"),
        "[Seat:*]\nautologin-user=dave\nautologin-session=thanksos-rust\ngreeter-show-manual-login=true\nxserver-command=/usr/lib/xorg/Xorg -keeptty\nminimum-vt=9\n",
    )
    .unwrap();
    let c4 = DmConfig::load_from_root(&root);
    assert_eq!(c4.autologin_user, "dave");
    assert_eq!(c4.autologin_session, "thanksos-rust");
    assert!(c4.greeter_show_manual_login);
    assert_eq!(c4.xserver_command, "/usr/lib/xorg/Xorg -keeptty");
    assert_eq!(c4.minimum_vt, 9);

    // Layer 5: /etc/thanksos-dm/thanksos-dm.conf.d/99-override.conf overrides thanksos-dm.conf (including clearing autologin)
    fs::write(
        root.join("etc/thanksos-dm/thanksos-dm.conf.d/99-override.conf"),
        "[Seat:*]\nautologin-user=\nminimum-vt=7\n",
    )
    .unwrap();
    let c5 = DmConfig::load_from_root(&root);
    assert_eq!(c5.autologin_user, "");
    assert_eq!(c5.minimum_vt, 7);

    let _ = fs::remove_dir_all(&root);
}
