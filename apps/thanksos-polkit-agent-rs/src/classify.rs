//! Action classification, identity resolution, and detail formatting for PolicyKit prompts.
//!
//! Direct 1:1 port of `thanksos_polkit_agent/classify.py`.

use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::path::{Component, Path};

use thanksos_common_rs::i18n;

use crate::local_tr;

pub const DESTRUCTIVE_KEYWORDS: &[&str] = &[
    "udisks2.modify-device",
    "udisks2.filesystem",
    "udisks2.format",
    "udisks2.partition",
    "udisks2.encrypted",
    "udisks2.ata-",
    "udisks2.nvme-",
    "diskmgmt",
    "thanksos.diskmgmt",
    "thanksos.restore",
    "thanksos.devmgr",
    "thanksos.sysprop",
    "cpu-power-unlock",
    "intel-psr",
    "cleanup.kernels",
    "sharing.security",
    "gparted",
    "parted",
    "mkfs",
    "format",
    "partition",
    "wipe",
    "erase",
    "shred",
    "grub",
    "bootloader",
    "luks",
    "cryptsetup",
    "lvresize",
    "lvremove",
    "vgremove",
    "pvremove",
    "uninstall",
    "purge",
];

pub const DESTRUCTIVE_DETAIL_KEYS: &[&str] = &["drive", "device", "block_device", "partition"];

/// PID keys polkitd itself writes into the details it hands to the agent (overwriting anything a
/// caller passed under the same name), each with the start-time key that belongs to it. Only
/// these can identify the requester; the subject comes first.
pub const AUTHORITY_PID_KEYS: &[(&str, &str)] = &[
    ("polkit.subject-pid", "polkit.subject-start-time"),
    ("polkit.caller-pid", "polkit.caller-start-time"),
];

/// PID keys the requesting app puts into the details itself. Shown as a claim, never verified,
/// never preferred over [`AUTHORITY_PID_KEYS`].
pub const CLAIMED_PID_KEYS: &[&str] = &[
    "thanksos.caller.pid",
    "polkit.requester-pid",
    "requester-pid",
    "requester_pid",
    "pid",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequesterInfo {
    /// PID from polkitd ([`AUTHORITY_PID_KEYS`]).
    pub pid: Option<u32>,
    /// PID only the app claims (no authority PID, or a different one). Never resolved.
    pub claimed_pid: Option<u32>,
    pub exe: String,
    pub comm: String,
    pub program: String,
    pub command_line: String,
    pub unverified: bool,
    /// The command text came from a root caller (see [`root_caller_vouches`]) and the requester
    /// it describes was verified.
    pub command_verified: bool,
}

/// A strictly decimal, non-zero PID.
fn parse_pid(raw: &str) -> Option<u32> {
    let t = raw.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<u32>().ok().filter(|&n| n > 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawIdentity {
    UnixUser(u32),
    UnixGroup(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIdentity {
    pub kind: &'static str,
    pub id: u32,
    pub username: String,
    pub display: String,
    pub is_current: bool,
}

fn split_cmdline(cmdline: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut has_token = false;

    for ch in cmdline.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            has_token = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                escape = true;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '\\' => {
                escape = true;
                has_token = true;
            }
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    out.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if in_single || in_double || escape {
        // Fallback to simple whitespace split on malformed quoting (mirrors Python shlex fallback)
        return cmdline.split_whitespace().map(ToString::to_string).collect();
    }
    if has_token {
        out.push(cur);
    }
    out
}

fn basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

/// Return `(first_non_env_token, split_string_warning)` from a `pkexec env ...` command line.
///
/// Never skips `-S` / `--split-string` payloads: parses the payload as the executed command and
/// flags `split_string_warning = true` so the UI shows an amber warning.
pub fn unwrap_env_command_checked(cmdline: &str) -> (String, bool) {
    let tokens = split_cmdline(cmdline);
    if tokens.is_empty() {
        return (String::new(), false);
    }
    let mut idx = 0usize;
    if basename(&tokens[0]) == "env" {
        idx = 1;
    }
    let mut skip_next = false;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        idx += 1;
        if skip_next {
            skip_next = false;
            continue;
        }
        if tok == "--" {
            return (tokens.get(idx).cloned().unwrap_or_default(), false);
        }
        if matches!(tok.as_str(), "-S" | "--split-string") {
            let payload = tokens.get(idx).map(String::as_str).unwrap_or("");
            let (inner, _) = unwrap_env_command_checked(payload);
            let cmd = if inner.is_empty() {
                payload.to_string()
            } else {
                inner
            };
            return (cmd, true);
        }
        if let Some(payload) = tok
            .strip_prefix("--split-string=")
            .or_else(|| tok.strip_prefix("-S").filter(|s| !s.is_empty()))
        {
            let (inner, _) = unwrap_env_command_checked(payload);
            let cmd = if inner.is_empty() {
                payload.to_string()
            } else {
                inner
            };
            return (cmd, true);
        }
        if matches!(tok.as_str(), "-u" | "--unset" | "-C" | "--chdir") {
            skip_next = true;
            continue;
        }
        if tok.starts_with('-') {
            continue;
        }
        if tok.contains('=') && !tok.starts_with('/') {
            continue;
        }
        return (tok.clone(), false);
    }
    (tokens[0].clone(), false)
}

/// Return the first non-`env` executable token from a `pkexec env ...` command line.
#[allow(dead_code)]
pub fn unwrap_env_command(cmdline: &str) -> String {
    unwrap_env_command_checked(cmdline).0
}

/// Read the command line from either `command_line` (`pkexec`) or `command-line`.
pub fn detail_command_line(details: &HashMap<String, String>) -> &str {
    ["command_line", "command-line"]
        .into_iter()
        .filter_map(|k| details.get(k).map(|s| s.trim()))
        .find(|s| !s.is_empty())
        .unwrap_or("")
}

fn proc_stat_start_time(pdir: &Path) -> Option<u64> {
    let raw = fs::read(pdir.join("stat")).ok()?;
    let pos = raw.iter().rposition(|&b| b == b')')?;
    let after = &raw[pos.saturating_add(2).min(raw.len())..];
    let text = String::from_utf8_lossy(after);
    text.split_whitespace().nth(19)?.parse::<u64>().ok()
}

/// PID and start time a root caller (thanksos-helperd) passes for the app it asks for.
const ROOT_CALLER_PID_KEY: &str = "thanksos.caller.pid";
const ROOT_CALLER_START_KEY: &str = "thanksos.caller.start_time";

/// `(real, effective, saved, fs)` uids from `<pdir>/status`.
fn proc_status_uids(pdir: &Path) -> Option<[u32; 4]> {
    let text = fs::read_to_string(pdir.join("status")).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    let mut ids = line.split_whitespace().map(|v| v.parse::<u32>().ok());
    Some([ids.next()??, ids.next()??, ids.next()??, ids.next()??])
}

/// Now, in clock ticks since boot (the unit of `/proc/<pid>/stat` start times), from
/// `<proc_root>/uptime`.
fn now_ticks(proc_root: &Path) -> Option<u64> {
    let text = fs::read_to_string(proc_root.join("uptime")).ok()?;
    let secs: f64 = text.split_whitespace().next()?.parse().ok()?;
    // SAFETY: `sysconf` takes no pointers.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    (secs.is_finite() && secs >= 0.0 && hz > 0).then_some((secs * hz as f64) as u64)
}

/// True when the `thanksos.caller.*` details were written by a root process that asked polkitd
/// itself. polkitd only takes details from uid-0 callers (or the action's owner) and adds the
/// caller's PID as `polkit.caller-pid`, so with a root caller they are as good as polkitd's own.
///
/// All of these must hold: `polkit.caller-pid` is there; that process still exists and its real,
/// effective, saved and filesystem uids are all 0 (a setuid program such as pkexec has a user's
/// real uid and does not count); it started no later than now (a PID reused after the request
/// does not count); and the app PID it names agrees with `polkit.subject-pid` when polkitd
/// added one.
pub fn root_caller_vouches(details: &HashMap<String, String>, proc_root: &Path) -> bool {
    let Some(caller) = details.get("polkit.caller-pid").and_then(|r| parse_pid(r)) else {
        return false;
    };
    let Some(claimed) = details.get(ROOT_CALLER_PID_KEY).and_then(|r| parse_pid(r)) else {
        return false;
    };
    if let Some(subject) = details.get("polkit.subject-pid") {
        if parse_pid(subject) != Some(claimed) {
            return false;
        }
    }
    let cdir = proc_root.join(caller.to_string());
    let st_before = proc_stat_start_time(&cdir);
    let uids = proc_status_uids(&cdir);
    let st_after = proc_stat_start_time(&cdir);
    if uids != Some([0, 0, 0, 0]) {
        return false;
    }
    match (st_before, st_after) {
        // Same process before and after reading its uids; fail closed if /proc/<pid>/stat
        // start time cannot be verified.
        (Some(a), Some(b)) if a == b => {
            // Started no later than the dialog (equal = same clock tick).
            if now_ticks(proc_root).is_some_and(|now| a > now) {
                return false;
            }
        }
        _ => return false,
    }
    true
}

/// Resolve requester PID, `/proc/<pid>/exe` path, and command metadata from Polkit details.
///
/// Only polkitd's own PID keys ([`AUTHORITY_PID_KEYS`]) and the start time paired with the key
/// that was used can make the requester verified, plus `thanksos.caller.pid` / `.start_time` when a
/// root caller vouches for them ([`root_caller_vouches`]). Other PIDs and start times the app
/// supplies (`pid`, `start-time`, ...) never override them and are kept only as an unverified
/// claim; no PID polkitd or a root caller stands behind means unverified.
pub fn resolve_requester(details: &HashMap<String, String>, proc_root: &Path) -> RequesterInfo {
    let mut pid: Option<u32> = None;
    let mut start_key: Option<&str> = None;
    let root_vouched = root_caller_vouches(details, proc_root);
    if root_vouched {
        pid = details.get(ROOT_CALLER_PID_KEY).and_then(|raw| parse_pid(raw));
        start_key = Some(ROOT_CALLER_START_KEY);
    } else {
        for (pid_key, st_key) in AUTHORITY_PID_KEYS {
            if let Some(n) = details.get(*pid_key).and_then(|raw| parse_pid(raw)) {
                pid = Some(n);
                start_key = Some(st_key);
                break;
            }
        }
    }
    let claimed_pid = CLAIMED_PID_KEYS
        .iter()
        .find_map(|k| details.get(*k).and_then(|raw| parse_pid(raw)))
        .filter(|c| Some(*c) != pid);

    let expected_start_time: Option<u64> = start_key
        .and_then(|k| details.get(k))
        .and_then(|raw| raw.trim().parse::<u64>().ok());

    let mut exe = String::new();
    let mut comm = String::new();
    let mut unverified = pid.is_none();
    if let Some(p) = pid {
        let pdir = proc_root.join(p.to_string());
        if !pdir.exists() {
            unverified = true;
        } else {
            let st_before = proc_stat_start_time(&pdir);
            if let Ok(target) = fs::read_link(pdir.join("exe")) {
                exe = target.to_string_lossy().into_owned();
            }
            if let Ok(raw) = fs::read(pdir.join("comm")) {
                comm = String::from_utf8_lossy(&raw).trim().to_string();
            }
            let st_after = proc_stat_start_time(&pdir);
            let start_changed = match (st_before, st_after) {
                (Some(a), Some(b)) => a != b,
                (Some(_), None) => true,
                _ => false,
            };
            let expected_mismatch = match (expected_start_time, st_after.or(st_before)) {
                (Some(exp), Some(actual)) => exp != actual,
                (Some(_), None) => true,
                _ => false,
            };
            if start_changed || expected_mismatch {
                exe.clear();
                comm.clear();
                unverified = true;
            } else if exe.is_empty() || expected_start_time.is_none() {
                unverified = true;
            }
        }
    }

    RequesterInfo {
        pid,
        claimed_pid,
        exe,
        comm,
        program: details
            .get("program")
            .map(|s| s.trim().to_string())
            .unwrap_or_default(),
        command_line: detail_command_line(details).to_string(),
        command_verified: root_vouched && !unverified,
        unverified,
    }
}

/// Return `true` when the Polkit request represents a destructive or disk-write action.
pub fn is_destructive(action_id: &str, message: &str, details: &HashMap<String, String>) -> bool {
    let aid = action_id.to_ascii_lowercase();
    let polkit_msg = details
        .get("polkit.message")
        .map(String::as_str)
        .unwrap_or("");
    let msg = format!("{message} {polkit_msg}").to_ascii_lowercase();

    if DESTRUCTIVE_KEYWORDS.iter().any(|tok| aid.contains(tok)) {
        return true;
    }
    const MSG_WORDS: &[&str] = &[
        "format ",
        "erase ",
        "wipe ",
        "partition",
        "delete all",
        "destroy",
        "reclaim",
    ];
    if MSG_WORDS.iter().any(|w| msg.contains(w)) {
        return true;
    }
    const WRITE_VERBS: &[&str] = &["modify", "write", "format", "delete", "resize", "mount-system"];
    for (k, v) in details {
        let kl = k.to_ascii_lowercase();
        let vl = v.to_ascii_lowercase();
        if DESTRUCTIVE_DETAIL_KEYS.contains(&kl.as_str())
            && (vl.contains("/dev/") || vl.contains("format") || vl.contains("wipe"))
            && WRITE_VERBS.iter().any(|w| aid.contains(w) || msg.contains(w))
        {
            return true;
        }
    }
    false
}

fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut new_word = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            out.push(ch);
            new_word = true;
        } else if new_word {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            new_word = false;
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

/// Title of the shell app an action of ours belongs to. Only the action ID counts: it is registered
/// by root, while a requester can put any text into the details.
pub fn shell_app_title(action_id: &str) -> Option<&'static str> {
    let part = action_id.trim().strip_prefix("io.github.thanksos.")?.split('.').next()?;
    let en = match part {
        "accounts" => "User Accounts",
        "cleanup" => "Disk Cleanup",
        "devmgr" => "Device Manager",
        "diskmgmt" => "Disk Management",
        "firewall" => "Firewall",
        "games" => "Games",
        "gpu" => "Graphics Settings",
        "install" => "System Helper",
        "locale" => "Language Settings",
        "restore" => "System Restore",
        "settings" => "Settings",
        "sharing" => "Folder Sharing",
        "sysprop" => "System Properties",
        _ => return None,
    };
    Some(i18n::tr(en))
}

fn is_trusted_system_bin(prog: &str) -> bool {
    const PREFIXES: &[&str] = &["/usr/bin/", "/usr/sbin/", "/usr/libexec/", "/usr/lib/"];
    if !PREFIXES.iter().any(|p| prog.starts_with(p)) {
        return false;
    }
    Path::new(prog)
        .components()
        .all(|c| !matches!(c, Component::ParentDir))
}

fn display_program_checked(prog: &str) -> (String, bool) {
    if is_trusted_system_bin(prog) {
        (basename(prog).to_string(), false)
    } else {
        (prog.to_string(), true)
    }
}

/// Derive a clean human-readable application/component name from Polkit metadata, plus a flag
/// indicating whether an amber warning should be shown (e.g. `env -S` or non-system binary path).
pub fn friendly_app_name_checked(
    action_id: &str,
    details: &HashMap<String, String>,
) -> (String, bool) {
    if let Some(title) = shell_app_title(action_id) {
        return (title.to_string(), false);
    }
    let cmdline = detail_command_line(details);
    let prog = details.get("program").map(|s| s.trim()).unwrap_or("");
    if !prog.is_empty() {
        let base = basename(prog);
        if base == "env" && !cmdline.is_empty() {
            let (unwrapped, split_warn) = unwrap_env_command_checked(cmdline);
            if !unwrapped.is_empty() {
                let (name, path_warn) = display_program_checked(&unwrapped);
                return (name, split_warn || path_warn || !is_trusted_system_bin(prog));
            }
        }
        return display_program_checked(prog);
    }
    for key in ["polkit.app_name", "command_line", "command-line", "unit", "service"] {
        if let Some(val) = details.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if key == "command_line" || key == "command-line" {
                let (cmd, split_warn) = unwrap_env_command_checked(val);
                if !cmd.is_empty() {
                    let (name, path_warn) = display_program_checked(&cmd);
                    return (name, split_warn || path_warn);
                }
                let first = val.split_whitespace().next().unwrap_or(val);
                return display_program_checked(first);
            }
            return (val.to_string(), false);
        }
    }
    let aid = action_id.trim();
    if aid.is_empty() {
        return (i18n::tr("System Action").to_string(), false);
    }
    let parts: Vec<&str> = aid.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        if matches!(parts[0], "io" | "org" | "com" | "net") && parts.len() >= 3 {
            let domain_app = parts[2];
            if domain_app == "thanksos" && parts.len() >= 4 {
                let cleaned = parts[3].replace(['-', '_'], " ");
                return (format!("THANKSOS {}", title_case(&cleaned)), false);
            }
            let cleaned = domain_app.replace(['-', '_'], " ");
            return (title_case(&cleaned), false);
        }
        let cleaned = parts[parts.len() - 2].replace(['-', '_'], " ");
        return (title_case(&cleaned), false);
    }
    (aid.to_string(), false)
}

/// Derive a clean human-readable application/component name from Polkit metadata.
#[allow(dead_code)]
pub fn friendly_app_name(action_id: &str, details: &HashMap<String, String>) -> String {
    friendly_app_name_checked(action_id, details).0
}

/// Safe `getpwuid_r` wrapper returning `(username, gecos_full_name)`.
pub fn lookup_user(uid: u32) -> Option<(String, String)> {
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buf = vec![0u8; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: `getpwuid_r` writes into our stack `passwd` and heap `buf`.
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            pwd.as_mut_ptr(),
            buf.as_mut_ptr().cast::<libc::c_char>(),
            buf.len(),
            &mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    // SAFETY: `result` is non-null and initialized by `getpwuid_r`.
    let pw = unsafe { &*result };
    let name = if pw.pw_name.is_null() {
        uid.to_string()
    } else {
        // SAFETY: `pw_name` is a valid NUL-terminated C string inside `buf`.
        unsafe { CStr::from_ptr(pw.pw_name) }
            .to_string_lossy()
            .into_owned()
    };
    let gecos = if pw.pw_gecos.is_null() {
        String::new()
    } else {
        // SAFETY: `pw_gecos` is a valid NUL-terminated C string inside `buf`.
        unsafe { CStr::from_ptr(pw.pw_gecos) }
            .to_string_lossy()
            .split(',')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    };
    Some((name, gecos))
}

/// `getgrgid_r` wrapper returning `(group_name, member_user_names)`. Retries with a bigger
/// buffer on `ERANGE` (large groups), up to 1 MiB.
fn lookup_group(gid: u32) -> Option<(String, Vec<String>)> {
    let mut size = 4096usize;
    loop {
        let mut grp = std::mem::MaybeUninit::<libc::group>::uninit();
        let mut buf = vec![0u8; size];
        let mut result: *mut libc::group = std::ptr::null_mut();
        // SAFETY: `getgrgid_r` writes into our stack `group` and heap `buf`.
        let rc = unsafe {
            libc::getgrgid_r(
                gid,
                grp.as_mut_ptr(),
                buf.as_mut_ptr().cast::<libc::c_char>(),
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE && size < (1 << 20) {
            size *= 4;
            continue;
        }
        if rc != 0 || result.is_null() {
            return None;
        }
        // SAFETY: `result` is non-null and initialized by `getgrgid_r`.
        let g = unsafe { &*result };
        if g.gr_name.is_null() {
            return None;
        }
        // SAFETY: `gr_name` is a valid NUL-terminated C string inside `buf`.
        let name = unsafe { CStr::from_ptr(g.gr_name) }.to_string_lossy().into_owned();
        let mut members = Vec::new();
        if !g.gr_mem.is_null() {
            for i in 0..4096usize {
                // SAFETY: `gr_mem` is a NULL-terminated array of C strings inside `buf`.
                let p = unsafe { *g.gr_mem.add(i) };
                if p.is_null() {
                    break;
                }
                // SAFETY: Each entry is a valid NUL-terminated C string inside `buf`.
                members.push(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
            }
        }
        return Some((name, members));
    }
}

/// `getpwnam_r` wrapper: uid of the account `name`.
fn lookup_uid_by_name(name: &str) -> Option<u32> {
    let cname = std::ffi::CString::new(name).ok()?;
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buf = vec![0u8; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: `getpwnam_r` with a NUL-terminated name, our stack `passwd` and heap `buf`.
    let rc = unsafe {
        libc::getpwnam_r(
            cname.as_ptr(),
            pwd.as_mut_ptr(),
            buf.as_mut_ptr().cast::<libc::c_char>(),
            buf.len(),
            &mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    // SAFETY: `result` is non-null and initialized by `getpwnam_r`.
    Some(unsafe { (*result).pw_uid })
}

/// Expand polkit identities into the unix users that can actually authenticate. A
/// `unix-group` identity becomes its member accounts (what polkitd itself and other agents do):
/// the helper only takes a user name, so passing a group name would try to authenticate an
/// account that does not exist or, worse, an unrelated account with the same name.
pub fn expand_identities(
    raw: &[RawIdentity],
    group_members: impl Fn(u32) -> Vec<String>,
    uid_of: impl Fn(&str) -> Option<u32>,
) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for ident in raw {
        match *ident {
            RawIdentity::UnixUser(uid) => {
                if !out.contains(&uid) {
                    out.push(uid);
                }
            }
            RawIdentity::UnixGroup(gid) => {
                for name in group_members(gid).iter().take(256) {
                    if let Some(uid) = uid_of(name) {
                        if !out.contains(&uid) {
                            out.push(uid);
                        }
                    }
                }
            }
        }
        if out.len() >= 256 {
            break;
        }
    }
    out
}

pub fn current_uid() -> u32 {
    // SAFETY: `getuid()` is always safe to call.
    unsafe { libc::getuid() }
}

/// Convert raw Polkit identities into sorted display records, preferring the active user first.
pub fn resolve_identities(raw: &[RawIdentity]) -> Vec<ResolvedIdentity> {
    let cur_uid = current_uid();
    let mut items = Vec::new();
    let uids = expand_identities(
        raw,
        |gid| lookup_group(gid).map(|(_, m)| m).unwrap_or_default(),
        lookup_uid_by_name,
    );

    for uid in uids {
        let (username, gecos) =
            lookup_user(uid).unwrap_or_else(|| (uid.to_string(), String::new()));
        let display = if !gecos.is_empty() && gecos != username {
            format!("{gecos} ({username})")
        } else {
            username.clone()
        };
        items.push(ResolvedIdentity {
            kind: "unix-user",
            id: uid,
            username,
            display,
            is_current: uid == cur_uid,
        });
    }

    if items.is_empty() {
        let (username, gecos) =
            lookup_user(cur_uid).unwrap_or_else(|| (cur_uid.to_string(), String::new()));
        let display = if !gecos.is_empty() && gecos != username {
            format!("{gecos} ({username})")
        } else {
            username.clone()
        };
        items.push(ResolvedIdentity {
            kind: "unix-user",
            id: cur_uid,
            username,
            display,
            is_current: true,
        });
    }

    items.sort_by_key(|x| !x.is_current);
    items
}

/// Label prefix of every Details row whose label and value come from the requesting app.
pub const APP_ROW_MARK: &str = "› ";

/// Labels of the rows the agent writes itself (English; translations are checked too). An app
/// row whose label reads like one of them is dropped.
const SYSTEM_ROW_LABELS: &[&str] = &[
    "Action ID",
    "Requester",
    "Requested by",
    "Command",
    "Subject Pid",
    "Caller Pid",
    "Unverified",
];

/// Comparison form of a label: lowercase, without spaces, colons and invisible characters.
fn label_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !c.is_control() && *c != ':' && !is_invisible(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

/// True when an app-supplied `label` would read like one of the agent's own rows, in English or
/// in the active language.
pub fn is_reserved_label(label: &str) -> bool {
    let k = label_key(label);
    if k.is_empty() {
        return false;
    }
    SYSTEM_ROW_LABELS
        .iter()
        .any(|en| label_key(en) == k || label_key(&i18n::tr_dyn(en)) == k)
}

/// Return clean `(label, value)` rows for the expandable Details section, plus whether an app
/// row was dropped because it tried to look like a system row.
///
/// The agent's own rows come first (action, requester, the PIDs polkitd adds). Everything else
/// the app sent follows under an "Unverified" note, each label prefixed with [`APP_ROW_MARK`].
pub fn format_details(
    action_id: &str,
    details: &HashMap<String, String>,
    requester: &RequesterInfo,
) -> (Vec<(String, String)>, bool) {
    let req_lbl = i18n::tr("Requester").to_string();
    let mut rows = vec![(
        i18n::tr("Action ID").to_string(),
        if action_id.is_empty() {
            "—".to_string()
        } else {
            action_id.to_string()
        },
    )];

    if !requester.exe.is_empty() {
        let val = match (requester.pid, requester.unverified) {
            (Some(pid), true) => format!(
                "{} (PID {pid}, {})",
                requester.exe,
                i18n::tr("could not be verified")
            ),
            (Some(pid), false) => format!("{} (PID {pid})", requester.exe),
            (None, true) => format!("{} ({})", requester.exe, i18n::tr("could not be verified")),
            (None, false) => requester.exe.clone(),
        };
        rows.push((req_lbl, val));
    } else if !requester.comm.is_empty() {
        if let Some(pid) = requester.pid {
            let val = if requester.unverified {
                format!(
                    "{} (PID {pid}, {})",
                    requester.comm,
                    i18n::tr("could not be verified")
                )
            } else {
                format!("{} (PID {pid})", requester.comm)
            };
            rows.push((req_lbl, val));
        } else if requester.unverified {
            rows.push((
                req_lbl,
                format!("{} ({})", requester.comm, i18n::tr("could not be verified")),
            ));
        }
    } else if requester.unverified {
        let val = match requester.pid.or(requester.claimed_pid) {
            Some(pid) => format!("PID {pid} ({})", i18n::tr("could not be verified")),
            None => i18n::tr("could not be verified").to_string(),
        };
        rows.push((req_lbl, val));
    }

    let pretty = |k: &str| -> String {
        let stripped = k.replace("polkit.", "").replace(['_', '-'], " ");
        i18n::tr_dyn(&title_case(stripped.trim())).into_owned()
    };
    let is_authority_key = |k: &str| AUTHORITY_PID_KEYS.iter().any(|(pk, _)| *pk == k);

    for (pid_key, _) in AUTHORITY_PID_KEYS {
        if let Some(v) = details
            .get(*pid_key)
            .map(|s| s.trim())
            .filter(|v| !v.is_empty())
        {
            rows.push((pretty(pid_key), v.to_string()));
        }
    }

    let mut keys: Vec<&String> = details.keys().filter(|k| !is_authority_key(k)).collect();
    keys.sort();
    let mut app_rows = Vec::new();
    let mut rejected = false;
    for k in keys {
        let v = details.get(k).map(|s| s.trim()).unwrap_or("");
        if v.is_empty() {
            continue;
        }
        let label = pretty(k);
        if is_reserved_label(&label) || is_reserved_label(k) {
            rejected = true;
            continue;
        }
        app_rows.push((format!("{APP_ROW_MARK}{label}"), v.to_string()));
    }
    if !app_rows.is_empty() {
        rows.push((
            i18n::tr("Unverified").to_string(),
            local_tr::tr(local_tr::APP_ROWS_NOTE).to_string(),
        ));
        rows.extend(app_rows);
    }
    (rows, rejected)
}

/// Format the requester subtitle line displayed inside the action card (if any).
///
/// Always shows the real executable path; marks bus CLI wrappers (`gdbus`, `busctl`, `dbus-send`)
/// explicitly with `(via <tool>, PID n)` alongside the resolved path, and flags exited or changed
/// requesters as `"could not be verified"`.
pub fn requester_card_line(action_id: &str, req: &RequesterInfo) -> Option<String> {
    let prefix = if i18n::current_locale() == "en" {
        "Requested by".to_string()
    } else {
        i18n::tr("Requester").to_string()
    };
    let unverified_lbl = i18n::tr("could not be verified");
    if req.unverified {
        if !req.exe.is_empty() {
            if let Some(pid) = req.pid {
                return Some(format!("{prefix}: {} (PID {pid}, {unverified_lbl})", req.exe));
            }
            return Some(format!("{prefix}: {} ({unverified_lbl})", req.exe));
        }
        if let Some(pid) = req.pid.or(req.claimed_pid) {
            if !req.comm.is_empty() {
                return Some(format!("{prefix}: {} (PID {pid}, {unverified_lbl})", req.comm));
            }
            return Some(format!("{prefix}: PID {pid} ({unverified_lbl})"));
        }
        return Some(format!("{prefix}: {unverified_lbl}"));
    }
    let clean_exe = req.exe.strip_suffix(" (deleted)").unwrap_or(&req.exe);
    let is_bus_tool = matches!(
        clean_exe,
        "/usr/bin/gdbus" | "/usr/bin/busctl" | "/usr/bin/dbus-send"
    );
    if let Some(title) = shell_app_title(action_id).filter(|_| is_bus_tool) {
        let tool = basename(clean_exe);
        if let Some(pid) = req.pid {
            return Some(format!(
                "{prefix}: {title} (via {tool}, PID {pid}) — {}",
                req.exe
            ));
        }
        return Some(format!("{prefix}: {title} (via {tool}) — {}", req.exe));
    }
    let exe_is_multicall = req.exe.ends_with("/thanksos-shell-bin")
        || req.exe.ends_with("/thanksos-shell-bin (deleted)")
        || req.exe == "thanksos-shell-bin";
    if exe_is_multicall && !req.comm.is_empty() {
        if let Some(pid) = req.pid {
            return Some(format!("{prefix}: {} ({}, PID {pid})", req.comm, req.exe));
        }
        return Some(format!("{prefix}: {} ({})", req.comm, req.exe));
    }
    if !req.exe.is_empty() {
        if let Some(pid) = req.pid {
            return Some(format!("{prefix}: {} (PID {pid})", req.exe));
        }
        return Some(format!("{prefix}: {}", req.exe));
    }
    if !req.comm.is_empty() {
        if let Some(pid) = req.pid {
            return Some(format!("{prefix}: {} (PID {pid})", req.comm));
        }
    }
    if let Some(pid) = req.pid {
        return Some(format!("{prefix}: PID {pid}"));
    }
    None
}

/// Select the primary action message and optional secondary `polkit.message` line.
///
/// Always keeps `polkitd`'s authoritative `raw_message` visible alongside `polkit.message` so a
/// caller-controlled `polkit.message` can never hide the policy message.
pub fn primary_and_secondary_message(
    raw_message: &str,
    details: &HashMap<String, String>,
) -> (String, Option<String>) {
    let raw = raw_message.trim();
    let polkit_msg = details
        .get("polkit.message")
        .map(|s| s.trim())
        .unwrap_or("");
    if !raw.is_empty() {
        let primary = i18n::tr_dyn(raw).into_owned();
        let secondary = if !polkit_msg.is_empty() && polkit_msg != raw {
            Some(i18n::tr_dyn(polkit_msg).into_owned())
        } else {
            None
        };
        (primary, secondary)
    } else if !polkit_msg.is_empty() {
        (i18n::tr_dyn(polkit_msg).into_owned(), None)
    } else {
        (
            i18n::tr("Authentication is required to perform this action.").to_string(),
            None,
        )
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/classify__tests.rs"]
mod tests;
