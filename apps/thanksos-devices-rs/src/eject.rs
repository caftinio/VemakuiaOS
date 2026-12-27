//! Safe eject: flush, unmount every volume, lock unlocked containers, power the drive off, tell
//! the user. Only drives found by [`removable::scan`] are ever touched.

use crate::removable::{self, RemovableDrive};
use crate::{dbus_ops, gate, hwwatch};
use std::collections::BTreeSet;
use std::fs;
use std::time::Duration;

const DONE_TITLE: &str = "Safe To Remove Hardware";
const FAIL_TITLE: &str = "Problem Ejecting Hardware";
/// Flushing a slow stick can take minutes; give up only when it is clearly stuck.
const STEP_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub argv: Vec<String>,
    /// Mount points to look for open files in when this step fails.
    pub mounts: Vec<String>,
}

fn step(argv: &[&str], mounts: &[String]) -> Step {
    Step {
        argv: argv.iter().map(|s| (*s).to_string()).collect(),
        mounts: mounts.to_vec(),
    }
}

pub fn steps(d: &RemovableDrive) -> Vec<Step> {
    const QUIET: &str = "--no-user-interaction";
    let mut out = vec![step(&["sync"], &[])];
    for p in &d.partitions {
        // A volume mounted in several places needs one unmount per place.
        for _ in &p.mount_points {
            out.push(step(
                &["udisksctl", "unmount", QUIET, "-b", &p.mounted_dev],
                &p.mount_points,
            ));
        }
    }
    for p in d.partitions.iter().filter(|p| p.unlocked) {
        out.push(step(&["udisksctl", "lock", QUIET, "-b", &p.dev_path], &[]));
    }
    out.push(step(&["udisksctl", "power-off", QUIET, "-b", &d.dev_path], &[]));
    out
}

/// Run all steps with `run`, stopping at the first failure. `Err` holds the text for the user.
pub fn eject_with(
    d: &RemovableDrive,
    run: &mut dyn FnMut(&[String]) -> Result<(), String>,
    holders: &dyn Fn(&str) -> Vec<String>,
) -> Result<String, String> {
    for s in steps(d) {
        if let Err(why) = run(&s.argv) {
            let users: BTreeSet<String> = s.mounts.iter().flat_map(|m| holders(m)).collect();
            let users: Vec<String> = users.into_iter().collect();
            return Err(if !users.is_empty() {
                format!(
                    "{} is in use by {}. Close it and try again.",
                    d.name,
                    users.join(", ")
                )
            } else if why.to_lowercase().contains("busy") {
                format!("{} is in use. Close its open files and try again.", d.name)
            } else {
                format!("{} could not be ejected: {why}", d.name)
            });
        }
    }
    Ok(format!(
        "Safe to remove {} — you can unplug the device now",
        d.name
    ))
}

/// Names of the user's processes with an open file or working folder below `mount`.
fn holders_of(mount: &str) -> Vec<String> {
    let inside = |p: std::path::PathBuf| p.starts_with(mount);
    let mut out = BTreeSet::new();
    for ent in fs::read_dir("/proc").into_iter().flatten().flatten() {
        if !ent.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let base = ent.path();
        let busy = fs::read_link(base.join("cwd")).is_ok_and(inside)
            || fs::read_dir(base.join("fd"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|f| fs::read_link(f.path()).is_ok_and(inside));
        if busy {
            if let Ok(comm) = fs::read_to_string(base.join("comm")) {
                out.insert(comm.trim().to_string());
            }
        }
    }
    out.into_iter().collect()
}

/// Accept the disk itself or one of its partitions.
pub fn find<'a>(drives: &'a [RemovableDrive], dev: &str) -> Option<&'a RemovableDrive> {
    drives
        .iter()
        .find(|d| d.dev_path == dev || d.partitions.iter().any(|p| p.dev_path == dev))
}

/// `--eject DEV [--dry-run]`
pub fn run_cli(args: &[String]) -> i32 {
    let dry = args.iter().any(|a| a == "--dry-run");
    let Some(dev) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("--eject /dev/sdX [--dry-run]");
        return 2;
    };
    // Scan again right now: a name seen earlier may belong to another disk by now.
    let drives = removable::scan();
    let Some(d) = find(&drives, dev) else {
        eprintln!("{dev} is not a removable USB drive; nothing is changed");
        return 1;
    };
    if dry {
        for s in steps(d) {
            println!("{}", s.argv.join(" "));
        }
        return 0;
    }
    if let Some(why) = refusal() {
        eprintln!("{why}");
        return 1;
    }
    let mut run = |argv: &[String]| match hwwatch::run_limited(argv, STEP_TIMEOUT) {
        Ok((true, _)) => Ok(()),
        Ok((false, text)) => Err(text),
        Err(e) => Err(e),
    };
    match eject_with(d, &mut run, &holders_of) {
        Ok(text) => {
            dbus_ops::send_notification_plain(DONE_TITLE, &text);
            println!("{text}");
            0
        }
        Err(text) => {
            dbus_ops::send_notification_plain(FAIL_TITLE, &text);
            eprintln!("{text}");
            1
        }
    }
}

/// Why this process may not change real hardware (`None` = it may).
pub fn refusal() -> Option<String> {
    if cfg!(test) {
        return Some("unit tests never change real hardware".into());
    }
    if thanksos_common_rs::paths::in_automation() || thanksos_common_rs::paths::in_test() {
        return Some("automation or test session: nothing is changed".into());
    }
    gate::check(false)
}

#[cfg(test)]
#[path = "../tests/unit/src/eject__tests.rs"]
mod tests;
