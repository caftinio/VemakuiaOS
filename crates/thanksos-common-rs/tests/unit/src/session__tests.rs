// Tests moved from src/session.rs (module `tests`). Compiled only in test builds.
use super::*;

fn argv(how: Leave, f: Facts) -> String {
    leave_argv_for(how, f).join(" ")
}

#[test]
fn our_session_daemon_comes_first() {
    let socket = Facts { sessiond: true, ..Facts::default() };
    assert_eq!(argv(Leave::Logout, socket), "thanksos-sessiond --logout");
    assert_eq!(argv(Leave::Reboot, socket), "thanksos-sessiond --reboot");
    assert_eq!(argv(Leave::Poweroff, socket), "thanksos-sessiond --poweroff");
    let both = Facts { old_session: true, ..socket };
    assert_eq!(argv(Leave::Logout, both), "thanksos-sessiond --logout");
    let named = Facts { thanksos_desktop: true, ..Facts::default() };
    assert_eq!(argv(Leave::Poweroff, named), "thanksos-sessiond --poweroff");
}

#[test]
fn the_old_one_only_while_it_runs() {
    let old = Facts { old_session: true, ..Facts::default() };
    assert_eq!(argv(Leave::Logout, old), "xfce4-session-logout --logout --fast");
    assert_eq!(argv(Leave::Reboot, old), "xfce4-session-logout --reboot --fast");
    assert_eq!(argv(Leave::Poweroff, old), "xfce4-session-logout --halt --fast");
    // A daemon that only serves XSETTINGS cannot end that session.
    let helper = Facts { sessiond: true, xsettings_only: true, ..old };
    assert_eq!(argv(Leave::Logout, helper), "xfce4-session-logout --logout --fast");
    for f in [Facts::default(), Facts { sessiond: true, ..Facts::default() }] {
        for how in [Leave::Logout, Leave::Reboot, Leave::Poweroff] {
            assert!(!argv(how, f).contains("xfce"), "{f:?}");
        }
    }
    assert_eq!(argv(Leave::Reboot, Facts::default()), "systemctl reboot");
}

#[test]
fn only_a_file_of_roots_releases_the_security_keys() {
    let dir = std::env::temp_dir().join(format!("thanksos-cad-rule-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (own, link) = (dir.join("own"), dir.join("link"));
    assert!(!root_owned_file(&own), "missing");
    fs::write(&own, "").unwrap();
    assert_eq!(root_owned_file(&own), paths::effective_uid() == 0);
    std::os::unix::fs::symlink("/etc/passwd", &link).unwrap();
    assert!(!root_owned_file(&link));
    assert!(!root_owned_file(Path::new("/etc")), "a folder");
    assert!(root_owned_file(Path::new("/etc/passwd")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn desktop_names_and_processes() {
    assert!(names_thanksos("THANKSOS") && names_thanksos("X-Other:thanksos"));
    assert!(!names_thanksos("") && !names_thanksos("XFCE"));
    let me = fs::read_to_string("/proc/self/comm").unwrap();
    assert!(process_running(me.trim_end()));
    assert!(!process_running("no-such-program"));
    assert_eq!(program("no-such-program"), PathBuf::from("no-such-program"));
}
