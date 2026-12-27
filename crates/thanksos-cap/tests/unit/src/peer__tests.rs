// Tests moved from src/peer.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::net::UnixStream;

#[test]
fn unix_socketpair_returns_peer_cred_and_identity() {
    let (a, _b) = UnixStream::pair().expect("socketpair");
    let cred = peer_cred(a.as_raw_fd()).expect("peer_cred");
    assert_eq!(cred.pid, std::process::id());
    assert_eq!(cred.uid, unsafe { libc::geteuid() });
    assert_eq!(cred.gid, unsafe { libc::getegid() });
    assert!(cred.is_alive());
    let id = cred.resolve_identity().expect("resolve_identity");
    assert_eq!(id.pid, std::process::id());
    assert!(id.exe_dev_ino.is_some());
}
