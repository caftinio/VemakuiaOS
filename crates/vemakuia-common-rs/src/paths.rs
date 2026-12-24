//! XDG path helpers mirroring `vemakuia_common.paths`.
//!
//! All VemakuiaOS app files live under `<XDG_*_HOME>/vemakuia/<app>`, and shell-wide
//! settings (`theme.json`, `fonts.json`, `scale.json`) live under
//! `<XDG_CONFIG_HOME>/vemakuia/shell/`.

use std::env;
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Top-level folder under every XDG base directory.
pub const ROOT: &str = "vemakuia";
/// App folder for shell-wide settings (`theme.json`, `fonts.json`, ...).
pub const SHELL: &str = "shell";

/// XDG base category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XdgKind {
    Config,
    Data,
    Cache,
    State,
    Runtime,
}

/// Convert an app name and suffix into its conventional override env var.
/// Example: `env_name("vemakuia-osd", "CONFIG")` -> `"VEMAKUIA_OSD_CONFIG"`.
pub fn env_name(app: &str, what: &str) -> String {
    let prefix: String = app
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("{prefix}_{what}")
}

/// Validate a bare app folder name (alphanumeric + `. _ -`, no slashes or dots).
pub fn is_valid_app_name(app: &str) -> bool {
    if app.is_empty() || app == "." || app == ".." {
        return false;
    }
    let mut chars = app.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Returns true when running inside a test harness (`VEMAKUIA_HARNESS` or `VEMAKUIA_HIDDEN_DISPLAY`).
pub fn in_test() -> bool {
    env::var("VEMAKUIA_HARNESS")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
        || env::var("VEMAKUIA_HIDDEN_DISPLAY")
            .map(|v| !v.is_empty())
            .unwrap_or(false)
}

fn read_small_regular(path: &Path, max_bytes: usize) -> io::Result<String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let meta = f.metadata()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes as u64 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a small regular file"));
    }
    let mut buf = Vec::new();
    f.take((max_bytes as u64) + 1).read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file exceeds cap"));
    }
    String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub(crate) fn in_automation_with<I>(vars: I, extra_files: &[PathBuf]) -> bool
where
    I: IntoIterator<Item = (String, String)>,
{
    let entries: Vec<(String, String)> = vars.into_iter().collect();
    if entries
        .iter()
        .any(|(k, v)| crate::agent_gate::is_agent_env_pair(k.as_bytes(), v.as_bytes()))
    {
        return true;
    }
    let mut prefixes: Vec<String> = Vec::new();
    for cand in extra_files {
        if let Ok(text) = read_small_regular(cand, 64 * 1024) {
            for line in text.lines() {
                let body = line.split('#').next().unwrap_or("").trim();
                if let Some(rest) = body.strip_prefix("prefix ") {
                    let p = rest.trim();
                    if !p.is_empty() && !prefixes.iter().any(|x| x == p) {
                        prefixes.push(p.to_string());
                    }
                }
            }
        }
    }
    entries.iter().any(|(k, v)| {
        !v.is_empty() && prefixes.iter().any(|p| k.starts_with(p.as_str()))
    })
}

/// Returns true when started from an automated agent session (honouring `VEMAKUIA_AGENT_READONLY`,
/// `VEMAKUIA_AUTOMATION`, the built-in hashed prefixes of [`crate::agent_gate`], and any extra
/// prefixes from `$VEMAKUIA_AUTOMATION_FILE` or `/usr/share/vemakuia/automation.txt`).
pub fn in_automation() -> bool {
    let mut candidates = Vec::new();
    if let Ok(over) = env::var("VEMAKUIA_AUTOMATION_FILE") {
        if !over.is_empty() {
            candidates.push(PathBuf::from(over));
        }
    }
    candidates.push(PathBuf::from("/usr/share/vemakuia/automation.txt"));
    in_automation_with(env::vars(), &candidates)
}

/// Verify `path` exists as a real (non-symlink) directory owned by `uid` with mode `0700`
/// (no group/other access).
pub fn verify_private_dir(path: &Path, uid: u32) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    meta.file_type().is_dir()
        && meta.uid() == uid
        && (meta.permissions().mode() & 0o077) == 0
}

fn ensure_private_dir(path: &Path, uid: u32) -> bool {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return false,
    }
    let Ok(dir_fd) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return false;
    };
    let Ok(meta) = dir_fd.metadata() else {
        return false;
    };
    if !meta.file_type().is_dir() || meta.uid() != uid {
        return false;
    }
    if (meta.permissions().mode() & 0o777) != 0o700
        && dir_fd.set_permissions(fs::Permissions::from_mode(0o700)).is_err()
    {
        return false;
    }
    verify_private_dir(path, uid)
}

fn create_mkdtemp_private(tag: &str, uid: u32) -> Option<PathBuf> {
    let tmpl_str = format!("/tmp/vemakuia-{tag}-{uid}-XXXXXX");
    let c_tmpl = CString::new(tmpl_str).ok()?;
    let mut buf = c_tmpl.into_bytes_with_nul();
    // SAFETY: `buf` is a NUL-terminated mutable path ending in six `X` bytes.
    let ptr = unsafe { libc::mkdtemp(buf.as_mut_ptr().cast()) };
    if ptr.is_null() {
        return None;
    }
    buf.pop();
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(&buf));
    if verify_private_dir(&path, uid) {
        Some(path)
    } else {
        let _ = fs::remove_dir(&path);
        None
    }
}

/// Create and verify a private `0700` fallback directory under `/tmp/vemakuia-<tag>-<uid>`
/// owned by the current user (`libc::getuid()` / effective UID). Never returns an unverified
/// directory, never trusts a symlink or another user's directory, and uses `mkdtemp(3)` when
/// the deterministic path is contested.
pub fn safe_tmp_dir(tag: &str) -> PathBuf {
    let clean_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_tag = if clean_tag.is_empty() {
        "tmp"
    } else {
        clean_tag.as_str()
    };
    let ruid = real_uid();
    let euid = effective_uid();
    let owner_uid = if euid != ruid { euid } else { ruid };
    let primary = PathBuf::from(format!("/tmp/vemakuia-{safe_tag}-{owner_uid}"));
    if ensure_private_dir(&primary, owner_uid) {
        return primary;
    }
    for _ in 0..8 {
        if let Some(dir) = create_mkdtemp_private(safe_tag, owner_uid) {
            return dir;
        }
    }
    panic!("safe_tmp_dir: could not create a verified private directory in /tmp");
}

/// Current effective user home directory (`$HOME`, else private `/tmp/vemakuia-home-<uid>`).
pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| safe_tmp_dir("home"))
}

/// Return the XDG base directory for `kind`.
pub fn xdg_base(kind: XdgKind) -> PathBuf {
    match kind {
        XdgKind::Config => env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config")),
        XdgKind::Data => env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("share")),
        XdgKind::Cache => env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".cache")),
        XdgKind::State => env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("state")),
        XdgKind::Runtime => runtime_dir(),
    }
}

fn is_sane_runtime_dir(path: &Path, uid: u32) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut normalized = Vec::new();
    for comp in path.components() {
        match comp {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => return false,
            Component::Normal(s) => normalized.push(s.as_bytes()),
        }
    }
    if matches!(
        normalized.as_slice(),
        [] | [b"tmp"] | [b"var", b"tmp"] | [b"dev", b"shm"]
    ) {
        return false;
    }
    verify_private_dir(path, uid)
}

/// `$XDG_RUNTIME_DIR` if set, safe, and passing [`verify_private_dir`], else private `/tmp/vemakuia-runtime-<uid>`.
pub fn runtime_dir() -> PathBuf {
    let owner_uid = effective_uid();
    if let Some(p) = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        if is_sane_runtime_dir(&p, owner_uid) {
            return p;
        }
    }
    safe_tmp_dir("runtime")
}

/// How the running VEMAKUIA binary was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    System,
    User,
    Dev,
}

fn clean_exe_path(path: PathBuf) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(stripped) = s.strip_suffix(" (deleted)") {
            return PathBuf::from(stripped);
        }
    }
    path
}

fn install_kind_for_path(exe: &Path, home: &Path) -> InstallKind {
    const SYSTEM_PREFIXES: &[&str] = &[
        "/usr/lib/vemakuia-os",
        "/usr/lib/vemakuia",
        "/usr/libexec/vemakuia",
        "/usr/bin",
    ];
    if SYSTEM_PREFIXES.iter().any(|p| exe.starts_with(p)) {
        return InstallKind::System;
    }
    let user_libexec = home.join(".local").join("libexec").join("vemakuia");
    let user_bin = home.join(".local").join("bin");
    if exe.starts_with(&user_libexec) || exe.starts_with(&user_bin) {
        return InstallKind::User;
    }
    InstallKind::Dev
}

/// Classify whether the current executable is a `System` package, `User` install, or `Dev` build.
pub fn install_kind() -> InstallKind {
    let Ok(raw) = env::current_exe() else {
        return InstallKind::Dev;
    };
    let exe = clean_exe_path(raw);
    let home = home_dir();
    let kind = install_kind_for_path(&exe, &home);
    if kind != InstallKind::Dev {
        return kind;
    }
    if let Ok(canon) = fs::canonicalize(&exe) {
        let canon = clean_exe_path(canon);
        let canon_home = fs::canonicalize(&home).unwrap_or(home);
        return install_kind_for_path(&canon, &canon_home);
    }
    InstallKind::Dev
}

fn self_applet_name_from(env_applet: Option<&str>, arg0: Option<&str>) -> Option<String> {
    if let Some(v) = env_applet {
        let trimmed = v.trim();
        if !trimmed.is_empty() && trimmed != "vemakuia-shell-bin" {
            return Some(trimmed.to_string());
        }
    }
    let a0 = arg0?;
    let base = Path::new(a0).file_name()?.to_str()?;
    if base.starts_with("vemakuia-") && base != "vemakuia-shell-bin" {
        Some(base.to_string())
    } else {
        None
    }
}

/// Return the active VEMAKUIA applet name (`VEMAKUIA_SHELL_APPLET` or `argv[0]` basename if `vemakuia-*`
/// and not `vemakuia-shell-bin`).
pub fn self_applet_name() -> Option<String> {
    let env_val = env::var("VEMAKUIA_SHELL_APPLET").ok();
    let arg0_os = env::args_os().next();
    let arg0_str = arg0_os.as_deref().and_then(|s| s.to_str());
    self_applet_name_from(env_val.as_deref(), arg0_str)
}

fn candidate_exists(p: &Path) -> bool {
    p.is_file()
}

fn resolve_applet_bin_with(
    applet: &str,
    kind: InstallKind,
    home: &Path,
    path_var: Option<&std::ffi::OsStr>,
    sys_bin: &Path,
    fallback_exe: Option<&Path>,
) -> PathBuf {
    let user_cand = home.join(".local").join("bin").join(applet);
    let sys_cand = sys_bin.join(applet);

    if kind == InstallKind::System {
        if candidate_exists(&sys_cand) {
            return sys_cand;
        }
        if let Some(pv) = path_var {
            for dir in env::split_paths(pv) {
                let c = dir.join(applet);
                if candidate_exists(&c) {
                    return c;
                }
            }
        }
        if candidate_exists(&user_cand) {
            return user_cand;
        }
    } else {
        if candidate_exists(&user_cand) {
            return user_cand;
        }
        if let Some(pv) = path_var {
            for dir in env::split_paths(pv) {
                let c = dir.join(applet);
                if candidate_exists(&c) {
                    return c;
                }
            }
        }
        if candidate_exists(&sys_cand) {
            return sys_cand;
        }
    }

    fallback_exe
        .map(|p| clean_exe_path(p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from(applet))
}

/// Resolve the executable path for an VEMAKUIA `applet` according to [`install_kind`]:
/// - `System`: `/usr/bin/<applet>` -> `$PATH` -> `~/.local/bin/<applet>`
/// - `User` / `Dev`: `~/.local/bin/<applet>` -> `$PATH` -> `/usr/bin/<applet>`
/// - Fallback: cleaned `current_exe()` (stripping any `" (deleted)"` suffix).
pub fn resolve_applet_bin(applet: &str) -> PathBuf {
    let kind = install_kind();
    let home = home_dir();
    let path_var = env::var_os("PATH");
    let exe = env::current_exe().ok().map(clean_exe_path);
    resolve_applet_bin_with(
        applet,
        kind,
        &home,
        path_var.as_deref(),
        Path::new("/usr/bin"),
        exe.as_deref(),
    )
}

/// Build a [`Command`] to launch an VEMAKUIA `applet` safely across both symlinked and multi-call
/// `vemakuia-shell-bin` layouts (setting `argv[0] = applet` when dispatching via `vemakuia-shell-bin`,
/// and clearing `VEMAKUIA_SHELL_APPLET` / `VEMAKUIA_SHELL_APPLET_PID` so child env never leaks).
pub fn applet_command(applet: &str) -> Command {
    let bin = resolve_applet_bin(applet);
    let mut cmd = Command::new(&bin);
    if bin.file_name().and_then(|s| s.to_str()) == Some("vemakuia-shell-bin") {
        cmd.arg0(applet);
    }
    cmd.env_remove("VEMAKUIA_SHELL_APPLET")
        .env_remove("VEMAKUIA_SHELL_APPLET_PID");
    cmd
}

/// Build a [`Command`] to re-launch the current applet (using [`self_applet_name`] or
/// `default_applet`).
pub fn self_command(default_applet: &str) -> Command {
    let applet = self_applet_name().unwrap_or_else(|| default_applet.to_string());
    applet_command(&applet)
}

fn self_exec_argv_with(
    applet: &str,
    kind: InstallKind,
    home: &Path,
    sys_bin: &Path,
    current_exe: Option<&Path>,
) -> Vec<String> {
    let user_cand = home.join(".local").join("bin").join(applet);
    let sys_cand = sys_bin.join(applet);
    let ordered = if kind == InstallKind::System {
        [&sys_cand, &user_cand]
    } else {
        [&user_cand, &sys_cand]
    };
    for cand in ordered {
        if candidate_exists(cand) {
            return vec![cand.to_string_lossy().into_owned()];
        }
    }
    if let Some(raw) = current_exe {
        let clean = clean_exe_path(raw.to_path_buf());
        let exe_str = clean.to_string_lossy().into_owned();
        if clean.file_name().and_then(|s| s.to_str()) == Some("vemakuia-shell-bin") {
            return vec![exe_str, applet.to_string()];
        }
        return vec![exe_str];
    }
    vec![applet.to_string()]
}

/// Return an `argv` vector suitable for persisted `systemd-run`, systemd units, `/bin/sh -c`,
/// `xsecurelock`, autostart `.desktop` entries, and Steam launch wrappers.
///
/// Prefers the installed symlink (`/usr/bin/<applet>` or `~/.local/bin/<applet>` matching
/// [`install_kind`]); otherwise returns `[vemakuia-shell-bin, <applet>]` when running from the
/// multi-call binary, or `[<current_exe>]` for standalone binaries.
pub fn self_exec_argv(default_applet: &str) -> Vec<String> {
    let applet = self_applet_name().unwrap_or_else(|| default_applet.to_string());
    let kind = install_kind();
    let home = home_dir();
    let exe = env::current_exe().ok().map(clean_exe_path);
    self_exec_argv_with(&applet, kind, &home, Path::new("/usr/bin"), exe.as_deref())
}

/// Spawn `cmd` without leaking `VEMAKUIA_SHELL_APPLET` / `VEMAKUIA_SHELL_APPLET_PID` to the child
/// and detach a lightweight reaper thread so finished children never become zombies.
/// Returns the spawned child PID on success.
pub fn spawn_reaped(cmd: &mut Command) -> io::Result<u32> {
    cmd.env_remove("VEMAKUIA_SHELL_APPLET")
        .env_remove("VEMAKUIA_SHELL_APPLET_PID");
    let mut child = cmd.spawn()?;
    let pid = child.id();
    let _ = std::thread::Builder::new()
        .name(format!("vemakuia-reap-{pid}"))
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(pid)
}

/// `<XDG base>/vemakuia/<app>` (does not create on disk).
pub fn app_dir(kind: XdgKind, app: &str) -> io::Result<PathBuf> {
    if !is_valid_app_name(app) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid app name: {app:?}"),
        ));
    }
    Ok(xdg_base(kind).join(ROOT).join(app))
}

/// `<XDG base>/vemakuia/<app>`, creating the directory with mode `0700` if missing.
pub fn ensure_app_dir(kind: XdgKind, app: &str) -> io::Result<PathBuf> {
    let dir = app_dir(kind, app)?;
    create_dir_0700(&dir)?;
    Ok(dir)
}

/// Create a private (`0700`) directory (creating missing parents with `0700`), refusing
/// symlinks, non-directories, or foreign-owned directories, and explicitly enforcing mode
/// `0700` even if the directory already existed with looser permissions.
pub fn create_dir_0700(path: &Path) -> io::Result<()> {
    let target: PathBuf = path.components().collect();
    if target.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty directory path",
        ));
    }
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "refusing symlink directory",
                ));
            }
            if !meta.file_type().is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "path exists and is not a directory",
                ));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = target.parent() {
                if !parent.as_os_str().is_empty() && !parent.exists() {
                    fs::DirBuilder::new()
                        .recursive(true)
                        .mode(0o700)
                        .create(parent)?;
                }
            }
        }
        Err(e) => return Err(e),
    }
    if !ensure_private_dir(&target, effective_uid()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("could not ensure private 0700 directory: {}", target.display()),
        ));
    }
    Ok(())
}

/// `~/.config/vemakuia/<app>`.
pub fn config_dir(app: &str) -> io::Result<PathBuf> {
    app_dir(XdgKind::Config, app)
}

/// `~/.cache/vemakuia/<app>`.
pub fn cache_dir(app: &str) -> io::Result<PathBuf> {
    app_dir(XdgKind::Cache, app)
}

/// `$XDG_RUNTIME_DIR/vemakuia/<app>`.
pub fn runtime_app_dir(app: &str) -> io::Result<PathBuf> {
    app_dir(XdgKind::Runtime, app)
}

/// `~/.config/vemakuia/shell`.
pub fn shell_config_dir() -> PathBuf {
    xdg_base(XdgKind::Config).join(ROOT).join(SHELL)
}

/// `~/.config/vemakuia/shell/<name>`.
pub fn shell_file(name: &str) -> PathBuf {
    shell_config_dir().join(name)
}

/// Return current effective UID.
pub fn effective_uid() -> u32 {
    // SAFETY: `geteuid` is always safe and has no preconditions.
    unsafe { libc::geteuid() }
}

/// Return current real UID.
pub fn real_uid() -> u32 {
    // SAFETY: `getuid` is always safe and has no preconditions.
    unsafe { libc::getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_env_name_formatting() {
        assert_eq!(env_name("vemakuia-osd", "CONFIG"), "VEMAKUIA_OSD_CONFIG");
        assert_eq!(env_name("vemakuia-osd", "SERVER"), "VEMAKUIA_OSD_SERVER");
        assert_eq!(env_name("vemakuia.app-1", "SCALE"), "VEMAKUIA_APP_1_SCALE");
    }

    #[test]
    fn test_app_name_validation() {
        assert!(is_valid_app_name("osd"));
        assert!(is_valid_app_name("vemakuia-osd"));
        assert!(is_valid_app_name("app_1.2"));
        assert!(!is_valid_app_name(""));
        assert!(!is_valid_app_name("."));
        assert!(!is_valid_app_name(".."));
        assert!(!is_valid_app_name("../escape"));
        assert!(!is_valid_app_name("a/b"));
        assert!(!is_valid_app_name("-leading-dash"));
    }

    #[test]
    fn test_shell_file_suffix() {
        let f = shell_file("theme.json");
        assert!(f.ends_with("vemakuia/shell/theme.json"));
    }

    #[test]
    fn test_app_dir_rejects_bad_names() {
        assert!(config_dir("../bad").is_err());
        let ok = config_dir("osd").unwrap();
        assert!(ok.ends_with("vemakuia/osd"));
    }

    #[test]
    fn test_in_automation_builtin_prefixes_and_extra_file() {
        let no_files: &[PathBuf] = &[];
        let clean: Vec<(String, String)> = vec![("HOME".into(), "/home/test".into())];
        assert!(!in_automation_with(clean, no_files));

        // Built-in prefixes must fire even when /usr/share/vemakuia/automation.txt is absent
        assert!(in_automation_with(
            vec![("CLAUDE_TEST".into(), "1".into())],
            no_files
        ));
        assert!(in_automation_with(
            vec![("ANTIGRAVITY_TEST".into(), "1".into())],
            no_files
        ));
        assert!(in_automation_with(
            vec![("AGY_TEST".into(), "1".into())],
            no_files
        ));

        // Empty value must not trigger
        assert!(!in_automation_with(
            vec![
                ("CLAUDE_TEST".into(), "".into()),
                ("VEMAKUIA_AUTOMATION".into(), "0".into()),
            ],
            no_files
        ));
        assert!(in_automation_with(
            vec![("VEMAKUIA_AUTOMATION".into(), "1".into())],
            no_files
        ));

        // Extra prefixes merged from automation file
        let tmp = env::temp_dir().join(format!("vemakuia-auto-test-{}.txt", std::process::id()));
        fs::write(&tmp, "# comment\nprefix CUSTOM_AGENT_\n").unwrap();
        assert!(in_automation_with(
            vec![("CUSTOM_AGENT_ID".into(), "42".into())],
            std::slice::from_ref(&tmp)
        ));
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_install_kind_and_clean_exe() {
        let home = Path::new("/home/tester");
        assert_eq!(
            install_kind_for_path(Path::new("/usr/lib/vemakuia-os/vemakuia-shell-bin"), home),
            InstallKind::System
        );
        assert_eq!(
            install_kind_for_path(Path::new("/usr/lib/vemakuia/vemakuia-shell-bin"), home),
            InstallKind::System
        );
        assert_eq!(
            install_kind_for_path(Path::new("/usr/libexec/vemakuia/vemakuia-shell-bin"), home),
            InstallKind::System
        );
        assert_eq!(
            install_kind_for_path(Path::new("/usr/bin/vemakuia-taskbar"), home),
            InstallKind::System
        );
        assert_eq!(
            install_kind_for_path(Path::new("/home/tester/.local/libexec/vemakuia/vemakuia-shell-bin"), home),
            InstallKind::User
        );
        assert_eq!(
            install_kind_for_path(Path::new("/home/tester/.local/bin/vemakuia-taskbar"), home),
            InstallKind::User
        );
        assert_eq!(
            install_kind_for_path(Path::new("/opt/build/target/release/vemakuia-shell-bin"), home),
            InstallKind::Dev
        );
        assert_eq!(
            clean_exe_path(PathBuf::from("/usr/lib/vemakuia-os/vemakuia-shell-bin (deleted)")),
            PathBuf::from("/usr/lib/vemakuia-os/vemakuia-shell-bin")
        );
    }

    #[test]
    fn test_self_applet_name_and_resolve_and_exec_argv() {
        assert_eq!(
            self_applet_name_from(Some("vemakuia-calc"), Some("/usr/lib/vemakuia-os/vemakuia-shell-bin")).as_deref(),
            Some("vemakuia-calc")
        );
        assert_eq!(
            self_applet_name_from(None, Some("/usr/bin/vemakuia-taskbar")).as_deref(),
            Some("vemakuia-taskbar")
        );
        assert_eq!(
            self_applet_name_from(None, Some("/usr/lib/vemakuia-os/vemakuia-shell-bin")),
            None
        );

        let root = env::temp_dir().join(format!("vemakuia-resolve-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let fake_home = root.join("home");
        let user_bin = fake_home.join(".local/bin");
        let sys_bin = root.join("usr/bin");
        let path_bin = root.join("extra/bin");
        fs::create_dir_all(&user_bin).unwrap();
        fs::create_dir_all(&sys_bin).unwrap();
        fs::create_dir_all(&path_bin).unwrap();

        let u_calc = user_bin.join("vemakuia-calc");
        let s_calc = sys_bin.join("vemakuia-calc");
        fs::write(&u_calc, b"").unwrap();
        fs::write(&s_calc, b"").unwrap();

        // System prefers sys_bin; User/Dev prefers user_bin
        assert_eq!(
            resolve_applet_bin_with("vemakuia-calc", InstallKind::System, &fake_home, None, &sys_bin, None),
            s_calc
        );
        assert_eq!(
            resolve_applet_bin_with("vemakuia-calc", InstallKind::User, &fake_home, None, &sys_bin, None),
            u_calc
        );
        assert_eq!(
            resolve_applet_bin_with("vemakuia-calc", InstallKind::Dev, &fake_home, None, &sys_bin, None),
            u_calc
        );

        // Missing applet falls back to cleaned current_exe
        let multi_exe = Path::new("/opt/vemakuia/vemakuia-shell-bin (deleted)");
        assert_eq!(
            resolve_applet_bin_with(
                "vemakuia-missing",
                InstallKind::Dev,
                &fake_home,
                None,
                &sys_bin,
                Some(multi_exe)
            ),
            PathBuf::from("/opt/vemakuia/vemakuia-shell-bin")
        );

        // self_exec_argv: installed symlink vs multi-call fallback vs standalone fallback
        assert_eq!(
            self_exec_argv_with("vemakuia-calc", InstallKind::System, &fake_home, &sys_bin, Some(multi_exe)),
            vec![s_calc.to_string_lossy().into_owned()]
        );
        assert_eq!(
            self_exec_argv_with("vemakuia-missing", InstallKind::Dev, &fake_home, &sys_bin, Some(multi_exe)),
            vec!["/opt/vemakuia/vemakuia-shell-bin".to_string(), "vemakuia-missing".to_string()]
        );
        assert_eq!(
            self_exec_argv_with(
                "vemakuia-missing",
                InstallKind::Dev,
                &fake_home,
                &sys_bin,
                Some(Path::new("/opt/vemakuia/vemakuia-calc-rs"))
            ),
            vec!["/opt/vemakuia/vemakuia-calc-rs".to_string()]
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_spawn_reaped_and_safe_tmp_dir() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            "test -z \"$VEMAKUIA_SHELL_APPLET\" && test -z \"$VEMAKUIA_SHELL_APPLET_PID\"",
        ]);
        let pid = spawn_reaped(&mut cmd).expect("spawn_reaped /bin/sh");
        assert!(pid > 0);

        let tag = format!("unit-{}", std::process::id());
        let dir = safe_tmp_dir(&tag);
        assert!(dir.is_dir());
        assert!(verify_private_dir(&dir, effective_uid()));
        let mode = fs::symlink_metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn test_runtime_dir_rejects_tmp_and_symlink_and_safe_tmp_dir_handles_contested() {
        use std::os::unix::fs::symlink;

        let uid = effective_uid();
        assert!(!is_sane_runtime_dir(Path::new("/tmp"), uid));
        assert!(!is_sane_runtime_dir(Path::new("/var/tmp"), uid));
        assert!(!is_sane_runtime_dir(Path::new("/dev/shm"), uid));
        assert!(!is_sane_runtime_dir(Path::new("relative/dir"), uid));
        assert!(!is_sane_runtime_dir(Path::new("/tmp/../tmp"), uid));

        let real_sub = env::temp_dir().join(format!("vemakuia-rt-real-{}", std::process::id()));
        let _ = fs::remove_dir_all(&real_sub);
        fs::DirBuilder::new().mode(0o700).create(&real_sub).unwrap();
        assert!(is_sane_runtime_dir(&real_sub, uid));
        let sym_sub = env::temp_dir().join(format!("vemakuia-rt-sym-{}", std::process::id()));
        let _ = fs::remove_file(&sym_sub);
        symlink(&real_sub, &sym_sub).unwrap();
        assert!(!is_sane_runtime_dir(&sym_sub, uid));
        let _ = fs::remove_file(&sym_sub);
        let _ = fs::remove_dir_all(&real_sub);

        // If the primary deterministic `/tmp/vemakuia-<tag>-<uid>` path is pre-planted as a symlink,
        // `safe_tmp_dir` falls back via `mkdtemp(3)` to a verified private directory.
        let tag = format!("contested-{}", std::process::id());
        let primary = PathBuf::from(format!("/tmp/vemakuia-{tag}-{uid}"));
        let _ = fs::remove_dir_all(&primary);
        let _ = fs::remove_file(&primary);
        symlink("/tmp", &primary).unwrap();
        let chosen = safe_tmp_dir(&tag);
        assert_ne!(chosen, primary);
        assert!(verify_private_dir(&chosen, uid));
        let _ = fs::remove_file(&primary);
        let _ = fs::remove_dir(&chosen);
    }

    #[test]
    fn test_create_dir_0700_refuses_symlinks_and_tightens_existing_mode() {
        use std::os::unix::fs::symlink;

        let root = env::temp_dir().join(format!("vemakuia-cdir700-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        // Creates nested directories with 0700 leaf
        let nested = root.join("a/b/c");
        create_dir_0700(&nested).expect("create nested 0700");
        assert_eq!(
            fs::symlink_metadata(&nested).unwrap().permissions().mode() & 0o777,
            0o700
        );

        // Tightens an existing directory with looser 0755 permissions to 0700
        let loose = root.join("loose");
        fs::DirBuilder::new().mode(0o755).create(&loose).unwrap();
        fs::set_permissions(&loose, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            fs::symlink_metadata(&loose).unwrap().permissions().mode() & 0o777,
            0o755
        );
        create_dir_0700(&loose).expect("tighten existing dir");
        assert_eq!(
            fs::symlink_metadata(&loose).unwrap().permissions().mode() & 0o777,
            0o700
        );

        // Refuses symlink to directory and leaves target untouched
        let target = root.join("target");
        fs::DirBuilder::new().mode(0o755).create(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        let link = root.join("link");
        symlink(&target, &link).unwrap();
        assert!(create_dir_0700(&link).is_err());
        assert_eq!(
            fs::symlink_metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );

        // Refuses regular file
        let reg = root.join("file");
        fs::write(&reg, b"x").unwrap();
        assert!(create_dir_0700(&reg).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
