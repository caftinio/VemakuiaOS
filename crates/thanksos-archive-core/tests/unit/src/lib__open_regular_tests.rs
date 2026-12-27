// Tests moved from src/lib.rs (module `open_regular_tests`). Compiled only in test builds.
use super::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(tag: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("thanksos-arc-regular-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Tmp(d)
}

pub(crate) fn mkfifo(p: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
    // SAFETY: valid C string.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "mkfifo");
}

/// Runs `f` on a thread and fails the test if it takes longer than `limit` (a hang would
/// otherwise block the whole test run).
pub(crate) fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).expect("hung instead of failing fast")
}

#[test]
fn regular_files_open_in_blocking_mode() {
    let t = tmp("file");
    let p = t.0.join("a.zip");
    std::fs::write(&p, b"PK\x05\x06").unwrap();
    let f = open_regular(&p).unwrap();
    use std::os::fd::AsRawFd;
    // SAFETY: plain fcntl.
    let fl = unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETFL) };
    assert_eq!(fl & libc::O_NONBLOCK, 0, "reads block normally again");
    // SAFETY: plain fcntl.
    assert_ne!(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETFD) } & libc::FD_CLOEXEC, 0);
}

#[test]
fn fifo_device_socket_and_folder_are_refused_at_once() {
    let t = tmp("special");
    let fifo = t.0.join("fifo.zip");
    mkfifo(&fifo);
    let sock = t.0.join("sock.zip");
    let _l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let link = t.0.join("link-to-fifo.zip");
    std::os::unix::fs::symlink(&fifo, &link).unwrap();
    for (p, want) in [
        (fifo.clone(), "named pipe"),
        (link, "named pipe"),
        (sock, "socket"),
        (PathBuf::from("/dev/null"), "device"),
        (PathBuf::from("/dev/zero"), "device"),
        (t.0.clone(), "folder"),
    ] {
        let started = Instant::now();
        let e = within(Duration::from_secs(5), move || open_regular(&p).map(|_| ()).unwrap_err());
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{e}");
        assert!(e.to_string().contains(want), "{e}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    assert_eq!(open_regular(&t.0.join("missing.zip")).unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn list_test_and_extract_of_a_fifo_fail_fast() {
    let t = tmp("jobs");
    let fifo = t.0.join("fifo.txt");
    mkfifo(&fifo);
    let f = fifo.clone();
    let e = within(Duration::from_secs(5), move || job::list(&f, None).unwrap_err());
    assert!(e.to_string().contains("named pipe"), "{e}");
    let f = fifo.clone();
    let e = within(Duration::from_secs(5), move || job::test(&f, None, &JobControl::new()).unwrap_err());
    assert!(e.to_string().contains("named pipe"), "{e}");
    let f = fifo.clone();
    let e = within(Duration::from_secs(5), move || detect::detect(&f).unwrap_err());
    assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    let f = fifo.clone();
    let e = within(Duration::from_secs(5), move || zip::ZipArchive::open(&f).err().unwrap());
    assert!(e.to_string().contains("named pipe"), "{e}");
    let (f, dest) = (fifo.clone(), t.0.join("stage"));
    std::fs::create_dir(&dest).unwrap();
    let e = within(Duration::from_secs(5), move || {
        let stage: std::os::fd::OwnedFd = std::fs::File::open(&dest).unwrap().into();
        let j = job::ExtractJob {
            archive: f.clone(),
            dest: dest.clone(),
            password: None,
            symlinks: sink::SymlinkPolicy::Skip,
            threads: 1,
            limits: budget::Limits::default(),
        };
        job::extract_into(&f, stage, &j, &JobControl::new(), &mut |_| job::Answer::Abort).unwrap_err()
    });
    assert!(e.to_string().contains("named pipe"), "{e}");
    let e = within(Duration::from_secs(5), || job::list(Path::new("/dev/zero"), None).unwrap_err());
    assert!(e.to_string().contains("device"), "{e}");
}
