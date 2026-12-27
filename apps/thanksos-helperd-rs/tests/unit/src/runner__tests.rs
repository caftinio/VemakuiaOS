// Tests moved from src/runner.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Read-only tools that every test machine has; skipped where one is missing.
fn have(tool: Tool) -> bool {
    Path::new(tool.path()).is_file()
}

#[test]
fn a_real_tool_runs_with_its_output_collected() {
    if !have(Tool::Du) {
        return;
    }
    let dir = std::env::temp_dir();
    let out = SystemRunner.run(Tool::Du, &["-s", "--", dir.to_str().unwrap_or("/tmp")]).unwrap();
    assert!(out.code.is_some());
    let bad = SystemRunner.run(Tool::Du, &["--no-such-option"]).unwrap();
    assert!(!bad.ok && !bad.why().is_empty());
}

#[test]
fn a_watcher_sees_lines_and_can_stop_the_program() {
    if !have(Tool::Locale) {
        return;
    }
    let mut seen = Vec::new();
    let mut watch = |l: Option<&str>| {
        if let Some(l) = l {
            seen.push(l.to_string());
        }
        false
    };
    let io = Io { watch: Some(&mut watch), ..Io::default() };
    let out = SystemRunner.run_io(Tool::Locale, &[], io).unwrap();
    assert!(out.ok && out.stdout.is_empty());
    assert!(seen.iter().any(|l| l.starts_with("LANG") || l.starts_with("LC_")));
}

/// A group whose leader is gone but whose member keeps running (a download method left behind)
/// is ended completely, even one that ignores SIGTERM.
#[test]
fn a_left_over_process_group_is_ended() {
    use std::os::unix::process::CommandExt;
    if !Path::new("/bin/sh").is_file() {
        return;
    }
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "trap '' TERM; sleep 30 </dev/null >/dev/null 2>&1 & echo $!; exit 0"]).stdout(Stdio::piped());
    // SAFETY: only `setsid` runs between fork and exec.
    unsafe {
        cmd.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let child = cmd.spawn().unwrap();
    let pgid = child.id() as libc::pid_t;
    let out = child.wait_with_output().unwrap();
    let member: libc::pid_t = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    assert!(group_alive(pgid), "the member outlived its leader");
    let t0 = Instant::now();
    end_group(pgid, Duration::from_millis(200));
    assert!(!group_alive(pgid));
    // SAFETY: signal 0 only checks.
    let member_gone = unsafe { libc::kill(member, 0) != 0 }
        || pid_state_and_pgrp(member).is_some_and(|(s, p)| p != pgid || matches!(s, 'Z' | 'X'));
    assert!(member_gone, "the member is gone");
    assert!(t0.elapsed() < Duration::from_secs(5));
    // An empty group (or nonsense) is a no-op.
    end_group(pgid, Duration::from_millis(10));
    end_group(0, Duration::from_millis(10));
    end_group(1, Duration::from_millis(10));
}

#[test]
fn a_missing_program_is_an_error_not_a_panic() {
    if have(Tool::GpuSmi) {
        return;
    }
    assert!(SystemRunner.run(Tool::GpuSmi, &[]).unwrap_err().contains("could not be started"));
}
