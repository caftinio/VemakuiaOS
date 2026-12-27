// Tests moved from src/bus.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::PathBuf;

#[test]
fn test_unix_socket_of_address() {
    assert_eq!(
        unix_socket_of_address("unix:path=/run/user/1000/bus"),
        Some(UnixSocket::File(PathBuf::from("/run/user/1000/bus")))
    );
    assert_eq!(
        unix_socket_of_address("unix:abstract=/tmp/dbus-x,guid=0123456789abcdef0123456789abcdef"),
        Some(UnixSocket::Abstract("/tmp/dbus-x".into()))
    );
    assert_eq!(unix_socket_of_address("tcp:host=127.0.0.1,port=1"), None);
    assert_eq!(unix_socket_of_address("unix:tmpdir=/tmp"), None);
    assert_eq!(unix_socket_of_address("unix:path=/a;unix:path=/b"), None);
    assert_eq!(unix_socket_of_address("nonsense"), None);
}

#[test]
fn test_pool_free_connect_starts_no_blocking_thread() {
    // A refused Unix connect fails on the calling thread: no pool thread may appear.
    let dir = env::temp_dir().join(format!("thanksos-tm-bus-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let missing = format!("unix:path={}", dir.join("absent").display());
    assert!(builder_for_address(&missing).is_err());
    let pool = std::fs::read_dir("/proc/self/task")
        .map(|d| {
            d.flatten()
                .filter(|e| {
                    std::fs::read_to_string(e.path().join("comm"))
                        .map(|c| c.starts_with("blocking-"))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0);
    assert_eq!(pool, 0, "zbus blocking pool thread was started");
    let _ = std::fs::remove_dir_all(&dir);
}
