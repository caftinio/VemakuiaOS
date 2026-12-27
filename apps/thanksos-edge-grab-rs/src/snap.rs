//! Snap Assist reporter: sends `snap <client> <area> <wx> <wy> <ww> <wh>\n`
//! to `thanksos-alttab`'s Unix domain socket when a window lands in a half/quarter tile.

use std::env;
use std::ffi::CString;
use std::mem;
use std::path::Path;

use x11rb::protocol::xproto::Window;

use crate::geometry::TileArea;
use crate::settings::normalize_display;

pub struct SnapAssist {
    pub enabled: bool,
    pub sock_path: String,
    seen: [(Window, Option<TileArea>); 128],
    seen_next: usize,
    pub candidate: Option<Window>,
    pub check_ms: f64,
}

impl SnapAssist {
    pub fn new(display_str: &str) -> Self {
        let enabled = env::var("EDGE_GRAB_SNAP")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .map(|n| n != 0)
            .unwrap_or(true);

        let sock_path = if !enabled {
            String::new()
        } else if let Ok(p) = env::var("EDGE_GRAB_SNAP_SOCKET") {
            if !p.is_empty() {
                p
            } else {
                default_snap_socket(display_str)
            }
        } else {
            default_snap_socket(display_str)
        };

        Self {
            enabled,
            sock_path,
            seen: [(0, None); 128],
            seen_next: 0,
            candidate: None,
            check_ms: 0.0,
        }
    }

    pub fn seen_area(&mut self, frame: Window, area: Option<TileArea>, store: bool) -> Option<TileArea> {
        for slot in &mut self.seen {
            if slot.0 == frame {
                let prev = slot.1;
                if store {
                    slot.1 = area;
                }
                return prev;
            }
        }
        if store {
            self.seen[self.seen_next] = (frame, area);
            self.seen_next = (self.seen_next + 1) % self.seen.len();
        }
        None
    }

    pub fn send_line(&self, line: &str, debug: i32) -> bool {
        if self.sock_path.is_empty() {
            return false;
        }
        let ok = send_unix_nonblock(&self.sock_path, line.as_bytes());
        if !ok && debug > 0 {
            eprintln!("snap assist: nobody on {}", self.sock_path);
        }
        ok
    }
}

fn is_private_runtime_dir(path: &Path, uid: u32) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.file_type().is_dir() {
        return false;
    }
    use std::os::unix::fs::MetadataExt;
    meta.uid() == uid && (meta.mode() & 0o777) == 0o700
}

fn default_snap_socket_with(display_str: &str, xdg_runtime: Option<&str>, uid: u32) -> String {
    let norm = normalize_display(display_str).replace('/', "_");
    if let Some(rt) = xdg_runtime.filter(|s| !s.is_empty()) {
        if is_private_runtime_dir(Path::new(rt), uid) {
            return format!("{rt}/thanksos-alttab{norm}.sock");
        }
    }
    let run_user = format!("/run/user/{uid}");
    if is_private_runtime_dir(Path::new(&run_user), uid) {
        return format!("{run_user}/thanksos-alttab{norm}.sock");
    }
    // Never fall back to world-writable `/tmp`: disable Snap Assist IPC when no private 0700 runtime dir exists.
    String::new()
}

pub fn default_snap_socket(display_str: &str) -> String {
    let uid = unsafe { libc::geteuid() };
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    default_snap_socket_with(display_str, xdg.as_deref(), uid)
}

/// Non-blocking `AF_UNIX` connect + write, transparently falling back to `/proc/self/fd/<dfd>/<file>`
/// when `sock_path` exceeds `sun_path` capacity (e.g. inside deep temporary test directories).
pub fn send_unix_nonblock(sock_path: &str, payload: &[u8]) -> bool {
    unsafe {
        let fd = libc::socket(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        );
        if fd < 0 {
            return false;
        }

        let mut sa: libc::sockaddr_un = mem::zeroed();
        sa.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let max_len = sa.sun_path.len();

        let mut dfd: libc::c_int = -1;
        let target_bytes: Vec<u8> = if sock_path.len() < max_len {
            sock_path.as_bytes().to_vec()
        } else {
            let p = Path::new(sock_path);
            let Some(parent) = p.parent().and_then(|d| d.to_str()) else {
                libc::close(fd);
                return false;
            };
            let Some(file) = p.file_name().and_then(|f| f.to_str()) else {
                libc::close(fd);
                return false;
            };
            let Ok(c_dir) = CString::new(parent) else {
                libc::close(fd);
                return false;
            };
            dfd = libc::open(c_dir.as_ptr(), libc::O_PATH | libc::O_CLOEXEC);
            if dfd < 0 {
                libc::close(fd);
                return false;
            }
            let short = format!("/proc/self/fd/{dfd}/{file}");
            if short.len() >= max_len {
                libc::close(dfd);
                libc::close(fd);
                return false;
            }
            short.into_bytes()
        };

        for (i, &b) in target_bytes.iter().enumerate() {
            sa.sun_path[i] = b as libc::c_char;
        }
        sa.sun_path[target_bytes.len()] = 0;

        let rc = libc::connect(
            fd,
            (&sa as *const libc::sockaddr_un).cast::<libc::sockaddr>(),
            mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
        );
        if dfd >= 0 {
            libc::close(dfd);
        }
        let ok = rc == 0;
        if ok {
            // MSG_NOSIGNAL: a listener that closes early must never SIGPIPE the daemon.
            let _ = libc::send(
                fd,
                payload.as_ptr().cast::<libc::c_void>(),
                payload.len(),
                libc::MSG_NOSIGNAL,
            );
            libc::shutdown(fd, libc::SHUT_WR);
        }
        libc::close(fd);
        ok
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/snap__tests.rs"]
mod tests;
