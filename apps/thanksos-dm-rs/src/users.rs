//! Local user enumeration (`/etc/passwd` + AccountsService) and X11 session discovery
//! (`/usr/share/xsessions/*.desktop`).

use std::collections::{BTreeMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{load_accounts_service, AccountsUserMeta};

const MIN_HUMAN_UID: u32 = 1000;
const MAX_HUMAN_UID: u32 = 65533;

const EXCLUDED_USERS: &[&str] = &["nobody", "lightdm", "thanksos-dm", "_thanksos-dm", "gdm", "sddm"];

/// A loginable user record presented to the greeter and used for session setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmUser {
    pub name: String,
    pub display_name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: String,
    pub shell: String,
    pub image: String,
    pub session: String,
    pub logged_in: bool,
    pub login_time: u64,
}

/// Alias for passwd-resolved user records (used by greeter/session account resolution).
pub type PasswdUser = DmUser;

/// Pre-resolve all supplementary group IDs for `username` (plus `primary_gid`) via
/// `libc::getgrouplist` in the parent BEFORE `fork()` so `pre_exec` stays 100% async-signal-safe.
pub fn resolve_supplementary_groups(
    username: &str,
    primary_gid: u32,
) -> Result<Vec<libc::gid_t>, String> {
    let c_user = CString::new(username).map_err(|e| format!("invalid username for groups: {e}"))?;
    let mut ngroups: libc::c_int = 32;
    let mut groups = vec![0 as libc::gid_t; ngroups as usize];

    for _ in 0..4 {
        let rc = unsafe {
            libc::getgrouplist(
                c_user.as_ptr(),
                primary_gid as libc::gid_t,
                groups.as_mut_ptr(),
                &mut ngroups,
            )
        };
        if rc >= 0 {
            let count = (rc as usize).min(groups.len());
            groups.truncate(count);
            if groups.is_empty() {
                groups.push(primary_gid as libc::gid_t);
            }
            return Ok(groups);
        }
        if ngroups <= 0 || ngroups > 65536 {
            return Err(format!("getgrouplist({username}) returned invalid count {ngroups}"));
        }
        groups.resize(ngroups as usize, 0);
    }
    Err(format!("getgrouplist({username}) failed to converge"))
}

/// An X11 desktop session parsed from `/usr/share/xsessions/*.desktop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XSession {
    pub key: String,
    pub name: String,
    pub exec: String,
    pub try_exec: String,
    pub desktop_names: String,
}

fn is_nologin_shell(shell: &str) -> bool {
    let s = shell.trim();
    s.is_empty()
        || s.ends_with("/nologin")
        || s.ends_with("/false")
        || s == "/bin/sync"
        || s == "/usr/bin/sync"
}

fn active_logged_in_users(root: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    let dir = root.join("run/systemd/sessions");
    let Ok(rd) = fs::read_dir(&dir) else {
        return set;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        if !path.is_file() {
            continue;
        }
        let Ok(txt) = fs::read_to_string(&path) else {
            continue;
        };
        let mut user = None;
        let mut class_user = false;
        let mut state_active = false;
        for line in txt.lines() {
            if let Some(u) = line.strip_prefix("USER=") {
                user = Some(u.trim().to_string());
            } else if let Some(c) = line.strip_prefix("CLASS=") {
                class_user = c.trim() == "user";
            } else if let Some(st) = line.strip_prefix("STATE=") {
                state_active = matches!(st.trim(), "active" | "online");
            }
        }
        if class_user && state_active {
            if let Some(u) = user {
                set.insert(u);
            }
        }
    }
    set
}

/// Safely check whether `<home>/.face` is a real regular file owned by `expected_uid`,
/// without ever following symlinks or blocking on FIFOs/FUSE devices as root.
pub fn safe_user_face_path(home: &str, expected_uid: u32) -> Option<String> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    if !home.starts_with('/') || home.as_bytes().contains(&0) {
        return None;
    }
    let home_c = CString::new(home.as_bytes()).ok()?;
    // SAFETY: NUL-terminated path; O_PATH | O_DIRECTORY | O_NOFOLLOW avoids traversing symlinks.
    let raw_dir = unsafe {
        libc::open(
            home_c.as_ptr(),
            libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if raw_dir < 0 {
        return None;
    }
    // SAFETY: `raw_dir` is a valid newly-opened file descriptor.
    let dir_fd = unsafe { OwnedFd::from_raw_fd(raw_dir) };

    let face_c = CString::new(".face").ok()?;
    // SAFETY: `dir_fd` is valid; O_NOFOLLOW rejects symlinks, O_NONBLOCK prevents FIFO blocking.
    let raw_face = unsafe {
        libc::openat(
            dir_fd.as_raw_fd(),
            face_c.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if raw_face < 0 {
        return None;
    }
    // SAFETY: `raw_face` is a valid newly-opened file descriptor.
    let face_fd = unsafe { OwnedFd::from_raw_fd(raw_face) };

    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid fd and writable stat struct.
    if unsafe { libc::fstat(face_fd.as_raw_fd(), &mut st) } != 0 {
        return None;
    }
    if (st.st_mode & libc::S_IFMT) != libc::S_IFREG {
        return None;
    }
    if st.st_uid != expected_uid {
        return None;
    }
    Some(PathBuf::from(home).join(".face").to_string_lossy().into_owned())
}

/// Parse `/etc/passwd` entries combined with AccountsService metadata.
pub fn parse_passwd_users(
    passwd_content: &str,
    accounts: &BTreeMap<String, AccountsUserMeta>,
    logged_in_set: &HashSet<String>,
) -> Vec<DmUser> {
    let mut out = Vec::new();
    for line in passwd_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() < 7 {
            continue;
        }
        let name = parts[0].trim();
        if name.is_empty() || EXCLUDED_USERS.contains(&name) {
            continue;
        }
        let Ok(uid) = parts[2].parse::<u32>() else {
            continue;
        };
        let Ok(gid) = parts[3].parse::<u32>() else {
            continue;
        };
        if !(MIN_HUMAN_UID..=MAX_HUMAN_UID).contains(&uid) {
            continue;
        }
        let shell = parts[6].trim();
        if is_nologin_shell(shell) {
            continue;
        }
        let acct = accounts.get(name);
        if acct.is_some_and(|a| a.system_account) {
            continue;
        }
        let gecos_full = parts[4].split(',').next().unwrap_or("").trim();
        let display_name = if gecos_full.is_empty() {
            name.to_string()
        } else {
            gecos_full.to_string()
        };
        let home = parts[5].trim().to_string();
        let image = acct
            .map(|a| a.icon.clone())
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| safe_user_face_path(&home, uid).unwrap_or_default());
        let session = acct.map(|a| a.xsession.clone()).unwrap_or_default();
        let login_time = acct.map(|a| a.login_time).unwrap_or(0);
        out.push(DmUser {
            name: name.to_string(),
            display_name,
            uid,
            gid,
            home,
            shell: shell.to_string(),
            image,
            session,
            logged_in: logged_in_set.contains(name),
            login_time,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Enumerate human login users from `<root>/etc/passwd` and `<root>/var/lib/AccountsService/users`.
pub fn enumerate_users(root: &Path) -> Vec<DmUser> {
    let passwd_path = root.join("etc/passwd");
    let Ok(passwd) = fs::read_to_string(&passwd_path) else {
        return Vec::new();
    };
    let accounts = load_accounts_service(root);
    let logged_in = active_logged_in_users(root);
    parse_passwd_users(&passwd, &accounts, &logged_in)
}

/// Look up any user (including system users like `_thanksos-dm` or `nobody`) in `<root>/etc/passwd`.
pub fn lookup_passwd_user(root: &Path, username: &str) -> Option<DmUser> {
    let passwd = fs::read_to_string(root.join("etc/passwd")).ok()?;
    for line in passwd.lines() {
        let parts: Vec<&str> = line.trim().split(':').collect();
        if parts.len() < 7 || parts[0] != username {
            continue;
        }
        let uid = parts[2].parse::<u32>().ok()?;
        let gid = parts[3].parse::<u32>().ok()?;
        let gecos_full = parts[4].split(',').next().unwrap_or("").trim();
        let display_name = if gecos_full.is_empty() {
            username.to_string()
        } else {
            gecos_full.to_string()
        };
        return Some(DmUser {
            name: username.to_string(),
            display_name,
            uid,
            gid,
            home: parts[5].trim().to_string(),
            shell: parts[6].trim().to_string(),
            image: String::new(),
            session: String::new(),
            logged_in: false,
            login_time: 0,
        });
    }
    None
}

/// Parse a single `.desktop` file from `/usr/share/xsessions`.
pub fn parse_xsession_desktop(key: &str, content: &str) -> Option<XSession> {
    let mut in_entry = false;
    let mut name = String::new();
    let mut exec = String::new();
    let mut try_exec = String::new();
    let mut desktop_names = String::new();
    let mut hidden = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let sec = trimmed[1..trimmed.len() - 1].trim();
            in_entry = sec == "Desktop Entry";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "Name" => name = v.to_string(),
            "Exec" => exec = v.to_string(),
            "TryExec" => try_exec = v.to_string(),
            "DesktopNames" => desktop_names = v.to_string(),
            "Hidden" | "NoDisplay" if v.eq_ignore_ascii_case("true") => {
                hidden = true;
            }
            _ => {}
        }
    }

    if hidden || exec.is_empty() {
        return None;
    }
    if name.is_empty() {
        name = key.to_string();
    }
    Some(XSession {
        key: key.to_string(),
        name,
        exec,
        try_exec,
        desktop_names,
    })
}

fn try_exec_available(cmd: &str) -> bool {
    if cmd.is_empty() {
        return true;
    }
    let p = Path::new(cmd);
    if p.is_absolute() {
        return p.is_file();
    }
    let path_env = std::env::var("PATH")
        .unwrap_or_else(|_| "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
    for dir in path_env.split(':') {
        if Path::new(dir).join(cmd).is_file() {
            return true;
        }
    }
    false
}

/// Discover X11 sessions from `<root>/usr/share/xsessions/*.desktop`.
pub fn discover_xsessions(root: &Path, check_try_exec: bool) -> Vec<XSession> {
    let dir = root.join("usr/share/xsessions");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("desktop"))
        .collect();
    files.sort();

    let mut out = Vec::new();
    for path in files {
        let Some(key) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(sess) = parse_xsession_desktop(key, &content) {
            if !check_try_exec || try_exec_available(&sess.try_exec) {
                out.push(sess);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/users__tests.rs"]
mod tests;
