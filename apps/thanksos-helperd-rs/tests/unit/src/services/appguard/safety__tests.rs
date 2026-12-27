// Tests moved from src/services/appguard/safety.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn system_programs_need_a_warning() {
    for p in [
        "/usr/lib/systemd/systemd-resolved",
        "/lib/systemd/systemd-timesyncd",
        "/usr/lib/apt/methods/https",
        "/usr/sbin/NetworkManager",
        "/usr/libexec/thanksos/thanksos-helperd",
        "/home/u/.local/share/Steam/ubuntu12_32/steam",
        "/usr/games/steam",
    ] {
        assert!(critical(p).is_some(), "{p}");
    }
    for p in ["/usr/bin/firefox", "/opt/discord/Discord", "/usr/lib/apt/apt-helper", "/home/u/steamy/x"] {
        assert!(critical(p).is_none(), "{p}");
    }
    assert!(untouchable("/usr/lib/systemd/systemd"));
    assert!(untouchable("/lib/systemd/systemd"));
    assert!(untouchable("/sbin/init"));
    assert!(!untouchable("/usr/bin/curl"));
}

#[test]
fn merged_usr_aliases_are_critical_too() {
    for p in ["/bin/ssh", "/sbin/NetworkManager", "/sbin/sshd", "/lib/apt/methods/http", "/sbin/dhclient"] {
        assert!(critical(p).is_some(), "{p}");
    }
    assert_eq!(merged_usr("/lib64/ld-linux-x86-64.so.2"), "/usr/lib64/ld-linux-x86-64.so.2");
    assert_eq!(merged_usr("/opt/x"), "/opt/x");
    assert!(critical_files().all(|p| p.starts_with('/') && !p.ends_with('/')));
}

#[test]
fn critical_services_and_users() {
    for u in ["ssh.service", "sshd.service", "NetworkManager.service", "systemd-resolved.service", "ssh@1-2.service", "thanksos-firewall.service"] {
        assert!(critical_unit(u).is_some(), "{u}");
    }
    for u in ["apt-daily.service", "cups.service", "sshfs.service"] {
        assert!(critical_unit(u).is_none(), "{u}");
    }
    assert!(critical_user("root", Some(0)).is_some());
    assert!(critical_user("0", Some(0)).is_some());
    assert!(critical_user("toor", Some(0)).is_some(), "any name of uid 0");
    assert!(critical_user("systemd-resolve", Some(991)).is_some());
    assert!(critical_user("_apt", None).is_some());
    assert!(critical_user("games", Some(5)).is_none());
    let c = critical_unit("ssh.service").unwrap();
    assert!(!c.uk.chars().any(|ch| "ыэъё".contains(ch)));
}

#[test]
fn interpreters_are_named() {
    assert_eq!(interpreter("/usr/bin/python3.12").unwrap().kind, "python");
    assert_eq!(interpreter("/usr/bin/python3").unwrap().kind, "python");
    assert_eq!(interpreter("/usr/bin/node").unwrap().kind, "javascript");
    assert_eq!(interpreter("/usr/bin/bash").unwrap().kind, "shell");
    assert_eq!(interpreter("/usr/lib/wine/wine64-preloader").unwrap().kind, "wine");
    assert_eq!(interpreter("/lib64/ld-linux-x86-64.so.2").unwrap().kind, "loader");
    assert!(interpreter("/usr/bin/firefox").is_none());
    let w = interpreter("/usr/bin/python3").unwrap();
    assert!(w.en.contains("every Python program"));
    assert!(w.uk.contains("Python"));
}
