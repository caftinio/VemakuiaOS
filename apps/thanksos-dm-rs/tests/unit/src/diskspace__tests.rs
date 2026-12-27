// Tests moved from src/diskspace.rs (module `tests`). Compiled only in test builds.
use super::*;

fn st(avail_mib: u64, root_mib: u64, ro: bool) -> Option<FsState> {
    Some(FsState { avail: avail_mib << 20, free_root: root_mib << 20, readonly: ro })
}

#[test]
fn test_low_space_rules() {
    assert!(!st(500, 600, false).unwrap().low_for_user());
    assert!(st(0, 600, false).unwrap().low_for_user(), "user blocks gone, root reserve left");
    assert!(!st(0, 600, false).unwrap().low_for_root());
    assert!(st(0, 0, false).unwrap().low_for_root());
    assert!(st(900, 900, true).unwrap().low_for_root(), "read-only is full for writing");
}

#[test]
fn test_xorg_logfile_falls_back_to_runtime_dir() {
    let run = Path::new("/run/thanksos-dm");
    assert_eq!(xorg_log_fallback(st(0, 0, false), run, 0), Some(run.join("Xorg.0.log")));
    assert_eq!(xorg_log_fallback(st(0, 0, true), run, 7), Some(run.join("Xorg.7.log")));
    assert_eq!(xorg_log_fallback(st(10, 4096, false), run, 0), None);
    // statvfs failed: never guessed as full.
    assert_eq!(xorg_log_fallback(None, run, 0), None);

    let mut args = vec![":0".to_string()];
    assert!(add_logfile_arg(&mut args, Some(Path::new("/run/thanksos-dm/Xorg.0.log"))));
    assert_eq!(args[1..], ["-logfile".to_string(), "/run/thanksos-dm/Xorg.0.log".to_string()]);
    // A configured -logfile wins.
    let mut args = vec![":0".to_string(), "-logfile".into(), "/x.log".into()];
    assert!(!add_logfile_arg(&mut args, Some(Path::new("/run/thanksos-dm/Xorg.0.log"))));
    assert_eq!(args.len(), 3);
    assert!(!add_logfile_arg(&mut args, None));
}

#[test]
fn test_messages_name_the_full_places() {
    let d = describe_low(&[("/tmp", st(0, 0, false)), ("/var/log", st(900, 900, true)), ("/x", None)], true);
    assert_eq!(d.as_deref(), Some("/tmp: 0 MiB free, /var/log: read-only"));
    assert_eq!(describe_low(&[("/", st(4096, 4096, false))], false), None);
    assert_eq!(describe_low(&[("/home", st(1, 600, false))], false).as_deref(), Some("/home: 1 MiB free"));
    assert!(greeter_notice("/: 0 MiB free").contains("Ctrl+Alt+F3"));
    let c = console_text("/tmp: 0 MiB free");
    assert!(c.contains("/tmp: 0 MiB free") && c.contains("systemctl restart thanksos-dm"));
}

#[test]
fn test_fs_state_reads_a_real_filesystem() {
    let s = fs_state(&std::env::temp_dir()).expect("statvfs of the temp dir");
    assert!(s.free_root >= s.avail);
    assert!(fs_state(Path::new("/nonexistent/thanksos-dm-diskspace")).is_none());
}
