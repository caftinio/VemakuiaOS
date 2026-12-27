// Tests moved from src/settings.rs (module `test_fence`). Compiled only in test builds.
use super::*;
use std::sync::OnceLock;

const PREFIX: &str = "thanksos-lockscreen-unit-";

/// True for a local hidden test display (`:100` and up, optional `.screen`). The real screen
/// (`:0`), the display manager range and remote displays never qualify.
pub fn is_hidden_test_display(raw: &str) -> bool {
    let Some(rest) = raw.trim().strip_prefix(':') else {
        return false;
    };
    let num = rest.split('.').next().unwrap_or("");
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) && num.parse::<u32>().is_ok_and(|n| n >= 100)
}

/// Private per-process root for everything a unit test may write.
pub fn base_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        sweep_stale();
        let base = PathBuf::from("/tmp").join(format!("{PREFIX}{}", std::process::id()));
        for sub in ["run", "state"] {
            let _ = fs::create_dir_all(base.join(sub));
            let _ = fs::set_permissions(base.join(sub), fs::Permissions::from_mode(0o700));
        }
        let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
        base
    })
    .clone()
}

pub fn runtime_dir() -> PathBuf {
    base_dir().join("run")
}

pub fn state_dir() -> PathBuf {
    base_dir().join("state")
}

/// Variables that point a process at the live session or at test-only overrides.
pub const SCRUBBED_ENV: &[&str] = &[
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "THANKSOS_LOCK_UI_SOCK",
    "THANKSOS_LOCKSCREEN_RUNTIME_DIR",
    "THANKSOS_LOCKSCREEN_SOCKET",
    "THANKSOS_LOCKSCREEN_LOCKER_CMD",
];

/// Runs before `main`, while the test process is still single-threaded: it never carries
/// the live session's display, X authority, session bus or runtime directory, and GIO keeps
/// its local VFS (the gvfs module would dial the session bus just to read a wallpaper).
#[used]
#[link_section = ".init_array"]
static SCRUB_LIVE_SESSION_ENV: extern "C" fn() = scrub_live_session_env;

extern "C" fn scrub_live_session_env() {
    use std::ffi::CString;
    let set = |k: &str, v: &str| {
        if let (Ok(k), Ok(v)) = (CString::new(k), CString::new(v)) {
            // SAFETY: called from `.init_array` before any thread exists; both strings are
            // NUL-terminated and live across the call.
            unsafe { libc::setenv(k.as_ptr(), v.as_ptr(), 1) };
        }
    };
    for k in SCRUBBED_ENV {
        if let Ok(k) = CString::new(*k) {
            // SAFETY: as above, single-threaded and NUL-terminated.
            unsafe { libc::unsetenv(k.as_ptr()) };
        }
    }
    set("XDG_RUNTIME_DIR", &runtime_dir().to_string_lossy());
    set("GIO_USE_VFS", "local");
    // SAFETY: registering a plain `extern "C"` function; it runs once at process exit.
    unsafe { libc::atexit(remove_base_dir) };
}

/// The test process leaves nothing behind in `/tmp`.
extern "C" fn remove_base_dir() {
    let _ = fs::remove_dir_all(base_dir());
}

/// The display a test would connect to (`display`, else inherited `DISPLAY`) is hidden.
pub fn hidden_display(display: Option<&str>) -> bool {
    let raw = display.map(str::to_string).or_else(|| env::var("DISPLAY").ok()).unwrap_or_default();
    is_hidden_test_display(&raw)
}

/// Remove fence directories left by earlier test processes that are gone.
fn sweep_stale() {
    let Ok(rd) = fs::read_dir("/tmp") else { return };
    let uid = paths::effective_uid();
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix(PREFIX)).and_then(|p| p.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(md) = fs::symlink_metadata(e.path()) else { continue };
        use std::os::unix::fs::MetadataExt;
        if md.is_dir() && md.uid() == uid && !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}
