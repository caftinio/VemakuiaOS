// Tests moved from src/client.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn event_lines_are_capped() {
    let mut buf = Vec::new();
    let mut r = io::Cursor::new(b"{\"ev\":\"a\"}\n{\"ev\":\"b\"}".to_vec());
    assert!(read_event(&mut r, &mut buf, 64).unwrap().is_some());
    assert_eq!(buf, b"{\"ev\":\"a\"}");
    assert!(read_event(&mut r, &mut buf, 64).unwrap().is_some(), "last line without newline");
    assert!(read_event(&mut r, &mut buf, 64).unwrap().is_none());
    let long = vec![b'x'; 100];
    assert!(read_event(&mut io::Cursor::new(long), &mut buf, 64).is_err());
}

#[test]
fn path_errors_do_not_repeat_the_path() {
    use std::os::unix::ffi::OsStrExt;
    assert_eq!(path_str(Path::new("/a/b.zip")), Ok("/a/b.zip"));
    assert_eq!(path_str(Path::new("b.zip")), Err("not an absolute path".to_string()));
    let bad = Path::new(std::ffi::OsStr::from_bytes(b"/a/\xff.zip"));
    assert_eq!(path_str(bad), Err("the path is not valid UTF-8".to_string()));
}

#[test]
fn the_worker_gets_no_sandbox_switches() {
    assert!(KEEP_ENV.iter().all(|k| !k.starts_with("THANKSOS_ARCWORKER")), "{KEEP_ENV:?}");
}

#[test]
fn missing_worker_is_an_error_not_a_hang() {
    let ctl = JobControl::new();
    let r = run(&Worker::program("/nonexistent/thanksos-arcworker"), &json!({"op": "list"}), None, None, &ctl, &mut |_| None);
    assert!(r.is_err());
}
