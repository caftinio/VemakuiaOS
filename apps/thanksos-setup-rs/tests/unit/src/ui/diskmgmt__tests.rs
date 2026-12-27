// Tests moved from src/ui/diskmgmt.rs (module `tests`). Compiled only in test builds.
use super::*;

const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\nnobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\nlive:x:1000:1000:Live session user,,,:/home/live:/bin/bash\nbroken line\n";

fn env(euid: u32, sudo: Option<&str>, pk: Option<u32>) -> LaunchEnv {
    LaunchEnv { euid, sudo_user: sudo.map(String::from), pkexec_uid: pk, display: Some(":7".into()), xauthority: None }
}

#[test]
fn root_with_sudo_user() {
    let e = env(0, Some("live"), None);
    let u = live_user(&e, PASSWD);
    assert_eq!(u, Some(LiveUser { name: "live".into(), uid: 1000, home: "/home/live".into() }));
    assert_eq!(
        diskmgmt_command(&e, u.as_ref()),
        [
            "runuser",
            "-u",
            "live",
            "--",
            "env",
            "DISPLAY=:7",
            "XAUTHORITY=/home/live/.Xauthority",
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus",
            "XDG_RUNTIME_DIR=/run/user/1000",
            DISKMGMT_BIN,
        ]
    );
    // an unreadable / missing / root authority file falls back to ~/.Xauthority;
    // a real file readable by u.uid is kept
    let e_missing = LaunchEnv { xauthority: Some("/run/user/1000/nonexistent_xauth_abc".into()), ..e.clone() };
    assert!(diskmgmt_command(&e_missing, u.as_ref()).contains(&"XAUTHORITY=/home/live/.Xauthority".to_string()));
    let e3 = LaunchEnv { xauthority: Some("/root/.Xauthority".into()), ..e.clone() };
    assert!(diskmgmt_command(&e3, u.as_ref()).contains(&"XAUTHORITY=/home/live/.Xauthority".to_string()));

    // Create a real temp xauthority file owned by current uid and verify readability check
    let my_uid = unsafe { libc::geteuid() };
    let tmp_path = std::env::temp_dir().join(format!("thanksos-setup-xauth-test-{}", std::process::id()));
    std::fs::write(&tmp_path, b"xauth").unwrap();
    let u_me = LiveUser { name: "live".into(), uid: my_uid, home: "/home/live".into() };
    let e_real = LaunchEnv { xauthority: Some(tmp_path.to_string_lossy().into_owned()), ..e.clone() };
    assert!(diskmgmt_command(&e_real, Some(&u_me)).contains(&format!("XAUTHORITY={}", tmp_path.display())));
    // Make it unreadable by other uids (0600) and verify another uid falls back
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
        let u_other = LiveUser { name: "other".into(), uid: my_uid.wrapping_add(12345), home: "/home/other".into() };
        assert!(diskmgmt_command(&e_real, Some(&u_other)).contains(&"XAUTHORITY=/home/other/.Xauthority".to_string()));
    }
    let _ = std::fs::remove_file(&tmp_path);
}

#[test]
fn root_with_pkexec_uid() {
    let e = LaunchEnv { display: None, ..env(0, None, Some(1000)) };
    let u = live_user(&e, PASSWD);
    assert_eq!(u.as_ref().map(|u| u.name.as_str()), Some("live"));
    let argv = diskmgmt_command(&e, u.as_ref());
    assert_eq!(&argv[..5], ["runuser", "-u", "live", "--", "env"]);
    assert!(!argv.iter().any(|a| a.starts_with("DISPLAY=")), "no display is invented");
    assert!(argv.contains(&"DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus".to_string()));
    assert!(argv.contains(&"XDG_RUNTIME_DIR=/run/user/1000".to_string()));
    assert_eq!(argv.last().map(String::as_str), Some(DISKMGMT_BIN));
}

#[test]
fn plain_command_without_a_live_user() {
    // not root: start it directly
    let e = env(1000, Some("live"), None);
    assert_eq!(diskmgmt_command(&e, live_user(&e, PASSWD).as_ref()), [DISKMGMT_NAME]);
    // root, but started from a root shell or by an unknown user
    for e in [env(0, None, None), env(0, Some("root"), None), env(0, None, Some(0)), env(0, Some("ghost"), None), env(0, None, Some(4242))] {
        assert_eq!(live_user(&e, PASSWD), None, "{e:?}");
        assert_eq!(diskmgmt_command(&e, None), [DISKMGMT_NAME]);
    }
}
