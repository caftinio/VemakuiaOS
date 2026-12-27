//! Safety gate enforcing the THANKSOS full-control rule:
//! - User clicks in a desktop session may change Bluetooth, USB storage, CUPS, and printing units.
//! - Agent / automation sessions (marker env vars in this process or any ancestor) are read-only.
//! - Test harnesses may mutate stand-ins only, never real system services.
//! - `$THANKSOS_DEVICES_READONLY` forces read-only mode.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Agent-session, vendor-agent or tool-family key (hashed prefixes, see `agent_gate`).
fn is_automation_key(key: &[u8]) -> bool {
    use thanksos_common_rs::agent_gate::{is_family_env_key, is_secret_env_key};
    is_secret_env_key(key) || is_family_env_key(key)
}
const HARNESS_VARS: &[&str] = &[
    "THANKSOS_HARNESS",
    "THANKSOS_COMMON_RESTART_TEST",
    "THANKSOS_HIDDEN_DISPLAY",
    "THANKSOS_TEST_NO_ROOT",
];

fn has_automation_key_in_env() -> bool {
    env::vars_os().any(|(k, v)| {
        if v.is_empty() {
            return false;
        }
        is_automation_key(k.as_encoded_bytes())
            || thanksos_common_rs::agent_gate::is_agent_env_pair(k.as_encoded_bytes(), v.as_encoded_bytes())
    })
}

fn has_automation_key_in_raw(raw: &[u8]) -> bool {
    for entry in raw.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        if let Some(eq) = entry.iter().position(|&b| b == b'=') {
            if eq + 1 >= entry.len() {
                continue;
            }
            if is_automation_key(&entry[..eq])
                || thanksos_common_rs::agent_gate::is_agent_env_pair(&entry[..eq], &entry[eq + 1..])
            {
                return true;
            }
        }
    }
    false
}

/// Returns `"pid (name)"` of the first process (self or ancestor) carrying an automation marker,
/// or `None` if clean. Fails closed on unreadable or malformed own-user `/proc` entries.
pub fn automation_in_chain(start_pid: Option<u32>, proc_root: &Path) -> Option<String> {
    let mut pid = match start_pid {
        None => {
            if has_automation_key_in_env() {
                return Some(format!("{} (this process)", std::process::id()));
            }
            // SAFETY: `getppid` is always safe and returns the parent PID.
            let ppid = unsafe { libc::getppid() };
            if ppid <= 0 {
                return Some(format!("{ppid} (invalid ppid)"));
            }
            ppid as u32
        }
        Some(0) => return Some("0 (invalid pid)".to_string()),
        Some(p) => p,
    };

    // SAFETY: `geteuid` is always safe.
    let uid = unsafe { libc::geteuid() };
    let mut seen: HashSet<u32> = HashSet::new();

    while pid > 1 {
        if seen.contains(&pid) || seen.len() >= 64 {
            return Some(format!("{pid} (unreadable process tree)"));
        }
        seen.insert(pid);

        let base = proc_root.join(pid.to_string());
        match fs::read(base.join("environ")) {
            Ok(raw) => {
                if has_automation_key_in_raw(&raw) {
                    let comm = fs::read_to_string(base.join("comm"))
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "?".to_string());
                    return Some(format!("{pid} ({comm})"));
                }
            }
            Err(_) => {
                if uid != 0 && is_user_systemd(&base) {
                    return None;
                }
                match fs::metadata(&base) {
                    Ok(meta) => {
                        if uid == 0 || meta.uid() == uid {
                            return Some(format!("{pid} (unreadable environ)"));
                        }
                    }
                    Err(_) => return Some(format!("{pid} (unreadable environ)")),
                }
            }
        }

        let stat = match fs::read_to_string(base.join("stat")) {
            Ok(s) => s,
            Err(_) => return Some(format!("{pid} (unreadable stat)")),
        };
        let Some((_, after)) = stat.rsplit_once(')') else {
            return Some(format!("{pid} (unreadable stat)"));
        };
        let ppid = match after
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<i64>().ok())
        {
            Some(v) if v > 0 => v as u32,
            _ => return Some(format!("{pid} (invalid ppid)")),
        };
        pid = ppid;
    }

    None
}

fn is_user_systemd(base: &Path) -> bool {
    let Ok(stat) = fs::read_to_string(base.join("stat")) else {
        return false;
    };
    let Some((comm_part, after)) = stat.rsplit_once(')') else {
        return false;
    };
    let comm = comm_part.split_once('(').map(|(_, c)| c).unwrap_or("");
    let ppid = after
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    if ppid != 1 || comm != "systemd" {
        return false;
    }
    let Ok(cmd) = fs::read(base.join("cmdline")) else {
        return false;
    };
    let args: Vec<&[u8]> = cmd.split(|&b| b == 0).collect();
    args.len() >= 2
        && (args[0] == b"/usr/lib/systemd/systemd" || args[0] == b"/lib/systemd/systemd")
        && args[1] == b"--user"
}

/// True when running inside a test harness environment.
pub fn in_harness() -> bool {
    HARNESS_VARS
        .iter()
        .any(|k| env::var(k).map(|v| !v.is_empty()).unwrap_or(false))
}

/// Check whether this process is allowed to mutate the target (`fake == true` means stand-in).
/// Returns `None` when allowed, or a user-facing refusal sentence.
pub fn check(fake: bool) -> Option<String> {
    if env::var("THANKSOS_DEVICES_READONLY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
    {
        return Some("read-only mode ($THANKSOS_DEVICES_READONLY): nothing is changed".to_string());
    }
    if fake {
        if in_harness() {
            return None;
        }
        return Some("stand-ins may only be mutated inside a test harness".to_string());
    }
    if let Some(who) = automation_in_chain(None, Path::new("/proc")) {
        return Some(format!(
            "started from an agent session (agent-session variables in process {who}): this window \
             only shows devices there; open Devices and Printers from the desktop to change something"
        ));
    }
    if in_harness() {
        return Some("inside a test harness only stand-ins may be changed".to_string());
    }
    None
}

#[cfg(test)]
#[path = "../tests/unit/src/gate__tests.rs"]
mod tests;
