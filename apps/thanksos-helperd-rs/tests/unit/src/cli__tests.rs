// Tests moved from src/cli.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::temp_root;

#[test]
fn bad_command_lines_are_refused() {
    let run = |a: &[&str]| run(a.iter().map(|s| s.to_string()).collect());
    assert_eq!(run(&[]), 2);
    assert_eq!(run(&["--service"]), 2);
    assert_eq!(run(&["--service", "nothing"]), 2);
    assert_eq!(run(&["--service", "all", "--status"]), 2);
    assert_eq!(run(&["--state-dir", "relative"]), 2);
    assert_eq!(run(&["--root", "/x"]), 2);
    assert_eq!(run(&["--version"]), 0);
    assert_eq!(run(&["--restore-boot", "--restore-scheduled"]), 2);
    assert_eq!(run(&["--restore-boot", "--service", "all"]), 2);
    assert_eq!(run(&["--status", "--root", "/tmp"]), 2);
    assert_eq!(run(&["--restore-boot", "--root", "/"]), 2);
    assert_eq!(run(&["--restore-boot", "--root", "relative"]), 2);
    // The boot job of the card takes no test root and no other mode (never runs the real tool here).
    assert_eq!(run(&["--gpu-boot-apply", "--root", "/tmp"]), 2);
    assert_eq!(run(&["--gpu-boot-apply", "--status"]), 2);
    assert_eq!(run(&["--gpu-boot-apply", "--service", "gpu"]), 2);
    // The same for the processor and charge limit jobs.
    assert_eq!(run(&["--cpu-boot-apply", "--root", "/tmp"]), 2);
    assert_eq!(run(&["--cpu-boot-apply", "--gpu-boot-apply"]), 2);
    assert_eq!(run(&["--cpu-boot-apply", "--service", "gpu"]), 2);
    assert_eq!(run(&["--cpu-boot-apply", "--state-dir", "relative"]), 2);
    assert_eq!(run(&["--chargelimit-boot", "--root", "/tmp"]), 2);
    assert_eq!(run(&["--chargelimit-boot", "--status"]), 2);
    assert_eq!(run(&["--chargelimit-boot", "--service", "chargelimit"]), 2);
    assert_eq!(run(&["--chargelimit-boot", "--state-dir", "relative"]), 2);
    assert_eq!(run(&["--firewall-apply", "--root", "/tmp"]), 2);
    assert_eq!(run(&["--firewall-apply", "--status"]), 2);
    assert_eq!(run(&["--firewall-apply", "--service", "firewall"]), 2);
    assert_eq!(run(&["--firewall-apply", "--state-dir", "relative"]), 2);
}

#[test]
#[ignore]
fn restore_jobs_with_nothing_to_do_exit_at_once() {
    let r = temp_root("cli-jobs");
    let root = r.path("/").to_string_lossy().into_owned();
    let state = r.path("/state").to_string_lossy().into_owned();
    let run = |a: &[&str]| run(a.iter().map(|s| s.to_string()).collect());
    // Nothing pending; no settings file = protection off: nothing is read from or written to /.
    assert_eq!(run(&["--restore-boot", "--root", &root, "--state-dir", &state]), 0);
    assert_eq!(run(&["--restore-scheduled", "--root", &root, "--state-dir", &state]), 0);
    assert!(!r.path("/state/thanksos-restore/job.lock").exists());
}

#[test]
fn status_reads_only_the_given_root() {
    let r = temp_root("status");
    let v: serde_json::Value = serde_json::from_str(&status(&r.config())).unwrap();
    assert_eq!(v["services"].as_array().unwrap().len(), 11);
    assert_eq!(v["services"][0]["activation_file"], false);
    r.write(
        "/usr/share/dbus-1/system-services/io.github.thanksos.Firewall1.service",
        "[D-BUS Service]\nExec=/usr/libexec/thanksos/thanksos-helperd --service firewall\n",
    );
    let v: serde_json::Value = serde_json::from_str(&status(&r.config())).unwrap();
    assert_eq!(v["services"][0]["served_by_thanksos_helperd"], true);
}
